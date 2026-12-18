//! Bringing the cellular data call up: discover the modem, mind the SIM
//! card's PIN, dial with QMI WDS, and give the interface its address.
//!
//! The transport lives in [`skyward_net::qmi`]; this module is the policy —
//! which service to talk to, in what order, and what to do when the modem
//! answers with something other than success.
//!
//! The dial is the recovery's counterpart of what the system's RIL does:
//! find the modem's QRTR node, ask UIM whether the card needs its PIN
//! (小米"SIM 卡安全防护" and any SIM lock land here), enter it, start a WDS
//! network interface with the carrier's APN, then take the address the modem
//! hands back and put it on the rmnet interface.

use std::io;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

use skyward_net::iface;
use skyward_net::qmi::{self, service, Client, Endpoint, Socket};

/// How long to wait for a QMI reply before calling the service absent.
/// StartNetworkInterface can take >1 s while the modem is still attaching.
const REPLY: Duration = Duration::from_millis(3000);

/// How long to wait for the modem to register after its PIN is entered.
const REGISTER: Duration = Duration::from_secs(45);

/// `QMI_ERR_NOT_YET_AVAILABLE`: the service is up but its state is not yet,
/// which a poll must wait through instead of treating as a refusal.
const QMI_NOT_YET: u16 = 74;

/// `SYS_finit_module` on aarch64 Linux, for loading a kernel module by fd.
const SYS_FINIT_MODULE: libc::c_long = 275;

/// The IPA control ioctl, which asks the driver for the channel it holds.
const IPA_IOCTL: libc::c_int = 0x89fd;
/// IPA's command for the endpoint and pipe ids it reports for data.
const IPA_REPORT: u32 = 3;

/// The system RIL's own pre-dial QMI sequence, captured on a working boot.
///
/// One step per line: `<delay_ms> <service> <msg_id_hex> <payload_hex>`.
/// The recovery skips exactly this bring-up, which is why its dial is
/// refused: the UIM EF reads activate the SIM application, the NAS 0x6C/0x02/
/// 0x70/0x03/0x75/0xCC cluster is the ARM handshake that brings the serving
/// system up, and the final WDS 0x00A2 selects the data path. The delays
/// are the ones the RIL's own trace showed.
const PROVISION_SPEC: &str = r#"0 DMS 0003 12010001
41 DMS 002d
136 UIM 0076 01010000
156 UIM 002e 01040097080000
196 WDS 00af 01040002000000
216 UIM 002a 010200070002040001000000
764 WDS 00af 01040001000000
800 UIM 0020 0102000600020500e22f02003f03040000000000
820 UIM 0039 0112000110a0000003431002ff86ff0389ffffffff
840 UIM 0024 0102000000020900304f06003f107f3a5f
860 UIM 0039 0112000110a0000000871002ff86ff0389ffffffff
880 UIM 002a 0102000100029e0001001600076f04003fff7f116f04003fff7f126f04003fff7f136f04003fff7f146f04003fff7f156f04003fff7f176f04003fff7f186f04003fff7f196f04003fff7f3b6f04003fff7f3c6f04003fff7f406f04003fff7f466f04003fff7fc56f04003fff7fc66f04003fff7fc76f04003fff7fcb6f04003fff7f3a6f04003f107f3b6f04003f107f3c6f04003f107f406f04003f107f4a6f04003f107f
900 UIM 002a 010200060002040001000000
920 UIM 0039 0112000110a0000003431002ff86ff0389ffffffff
940 UIM 0039 0112000110a0000000871002ff86ff0389ffffffff
960 NAS 0045 01010001
980 UIM 0021 0102000000020900304f06003f107f3a5f03040001004000
1000 UIM 0020 0102000000020700ad6f04003fff7f03040000000000
1020 UIM 0020 0102000000020700ad6f04003fff7f03040000000000
1040 UIM 0020 0102000000020700076f04003fff7f03040000000000
1060 UIM 0021 0102000000020900304f06003f107f3a5f03040002004000
1080 UIM 0020 0102000000020700076f04003fff7f03040000000000
1100 UIM 002a 010200000002b40101003800076f04003f207f116f04003f207f126f04003f207f136f04003f207f146f04003f207f156f04003f207f176f04003f207f186f04003f207f196f04003f207f466f04003f207fc56f04003f207fc66f04003f207fc76f04003f207fcb6f04003f207f076f04003fff7f116f04003fff7f126f04003fff7f136f04003fff7f146f04003fff7f156f04003fff7f176f04003fff7f186f04003fff7f196f04003fff7f3b6f04003fff7f3c6f04003fff7f406f04003fff7f466f04003fff7fc56f04003fff7fc66f04003fff7fc76f04003fff7fcb6f04003fff7f3a6f04003f107f3b6f04003f107f3c6f04003f107f406f04003f107f4a6f04003f107f3a4f06003f107f3a5f334f06003f107f3a5f094f06003f107f3a5f114f06003f107f3a5f254f06003f107f3a5f314f06003f107f3a5f504f06003f107f3a5f4a4f06003f107f3a5f4b4f06003f107f3a5f4c4f06003f107f3a5f3b4f06003f107f3a5f344f06003f107f3a5f0a4f06003f107f3a5f134f06003f107f3a5f264f06003f107f3a5f324f06003f107f3a5f504f06003f107f3a5f4a4f06003f107f3a5f4b4f06003f107f3a5f4c4f06003f107f3a5f
1120 UIM 0020 0102000700020500e22f02003f03040000000000
1140 NAS 0045 01010000
1160 NAS 0034
1180 DMS 002d
1200 NAS 006c 110200ffff1302000a00150200ffff1702000a0019020001001d0200ffff1f0200ffff2102000a00230200ffff250200280027020014002902003c002a020003052c020028002e04000000a0403004000000803f3204000000803f34020028003602003c003702000305
1220 NAS 0002 12010001
1240 NAS 0070 0108000000000000000000
1260 NAS 0003 100100011301000014010001150100011701000118010001190100011a0100011e0100011f0100012201000024010001270100012c01000130010001380100014c0100014d010001
1280 NAS 0075 01010001
1300 NAS 00cc
1320 WDS 00a2 100800040000000100000011010001"#;

/// Name the QMI step that failed, so a timeout says which service was
/// silent rather than only that some call timed out.
fn wrap(e: io::Error, what: &str) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// One QMI TLV: its type, its little-endian length, its bytes.
fn tlv(out: &mut Vec<u8>, tag: u8, value: &[u8]) {
    out.push(tag);
    out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    out.extend_from_slice(value);
}

/// The rmnet IPA data link the modem's driver owns, if the recovery has one.
///
/// The IPA driver names its link `rmnet_ipa0`..`rmnet_ipa3` depending on the
/// boot; on this device the recovered link is `rmnet_ipa3`, so every one is
/// tried rather than only the first two.
fn ipa_link() -> Option<&'static str> {
    for name in ["rmnet_ipa0", "rmnet_ipa1", "rmnet_ipa2", "rmnet_ipa3"] {
        if std::path::Path::new(&format!("/sys/class/net/{name}")).exists() {
            return Some(name);
        }
    }
    None
}

/// Ask the IPA driver what it has set up for data.
///
/// The reply's six words carry the endpoint and pipe ids that WDS's data-path
/// bind needs; the answer the modem's own RIL reads off here.
fn ipa(command: u32) -> io::Result<[u32; 6]> {
    let name = ipa_link()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no rmnet_ipa link for the IPA setup"))?;
    // SAFETY: an AF_INET datagram socket is a plain fd the kernel hands back.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut r: libc::ifreq = unsafe { std::mem::zeroed() };
    for (to, from) in r.ifr_name.iter_mut().zip(name.bytes()) {
        *to = from as libc::c_char;
    }
    let mut data = [0u32; 6];
    data[0] = command;
    // SAFETY: data lives until the ioctl returns and is the size the driver reads.
    r.ifr_ifru.ifru_data = data.as_mut_ptr().cast();
    // SAFETY: r and data are valid for the ioctl, both alive until it returns.
    if unsafe { libc::ioctl(fd, IPA_IOCTL, &mut r as *mut libc::ifreq as *mut libc::c_void) } != 0 {
        let e = io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(e);
    }
    unsafe { libc::close(fd) };
    Ok(data)
}

/// Load a kernel module the recovery's boot has not loaded, if it has one.
fn load_module(name: &str) -> io::Result<()> {
    if std::path::Path::new(&format!("/sys/module/{name}")).exists() {
        return Ok(());
    }
    for root in ["/tmp/vendor_dlkm/lib/modules", "/vendor_dlkm/lib/modules", "/vendor/lib/modules", "/lib/modules"] {
        let file = match std::fs::File::open(format!("{root}/{name}.ko")) {
            Ok(f) => f,
            Err(_) => continue,
        };
        // SAFETY: the module is opened by fd and no name or flags are given.
        let n = unsafe {
            libc::syscall(SYS_FINIT_MODULE, file.as_raw_fd(), std::ptr::null::<libc::c_char>(), 0usize)
        };
        if n == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(libc::EEXIST) {
            return Ok(());
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, format!("no kernel module named {name}")))
}

/// The modem, once each service's node and port are known.
pub struct Modem {
    sock: Socket,
    dms: Endpoint,
    nas: Endpoint,
    uim: Endpoint,
    wds: Endpoint,
}

/// What the SIM card reports about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sim {
    /// The card is ready; no PIN stands between it and the network.
    Ready,
    /// The card wants its PIN; the dial must ask for it first.
    PinRequired,
    /// The card wants its PUK; too many wrong PINs have locked it.
    PukRequired,
    /// The card is absent, or its state could not be read.
    Absent,
}

impl Modem {
    /// Open the QRTR socket and resolve the modem's node and service ports.
    ///
    /// The modem assigns a port per service instance, and it changes across
    /// subsystem restarts, so the nameserver is asked rather than assuming
    /// each service sits on the port its id names.
    pub fn open() -> io::Result<Self> {
        let sock = Socket::open()?;
        let found = qmi::discover(
            &sock,
            &[service::WDS, service::DMS, service::NAS, service::UIM],
            Duration::from_millis(600),
        );
        let pick = |svc: u16| -> io::Result<Endpoint> {
            found
                .iter()
                .find(|s| s.service == svc)
                .map(|s| s.ep)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, format!("no QMI service {svc:#04x} on the bus"))
                })
        };
        let dms = pick(service::DMS)?;
        Ok(Self {
            sock,
            dms,
            nas: pick(service::NAS)?,
            uim: pick(service::UIM)?,
            wds: pick(service::WDS)?,
        })
    }

    /// Like [`open`], but wait for the modem's QMI services to appear.
    ///
    /// The modem's QMI layer comes up a few seconds after the PIL boot reports
    /// ONLINE, and the QRTR nameserver only names a service once it has
    /// registered. A single short look at the bus therefore misses services
    /// that are still coming up; the lookups are re-armed until all four
    /// appear or `budget` runs out. The first service found is used as soon
    /// as it is there, so the data call can start before a later modem crash.
    pub fn open_wait(budget: Duration) -> io::Result<Self> {
        let sock = Socket::open()?;
        let start = Instant::now();
        let until = start + budget;
        let pick = |found: &[qmi::Service], svc: u16| -> Option<Endpoint> {
            found.iter().find(|s| s.service == svc).map(|s| s.ep)
        };
        let mut last = String::new();
        loop {
            let found = qmi::discover(
                &sock,
                &[service::WDS, service::DMS, service::NAS, service::UIM],
                Duration::from_millis(700),
            );
            let wds = pick(&found, service::WDS);
            let dms = pick(&found, service::DMS);
            let nas = pick(&found, service::NAS);
            let uim = pick(&found, service::UIM);
            if let (Some(wds), Some(dms), Some(nas), Some(uim)) = (wds, dms, nas, uim) {
                let _ = skyward_sys::kmsg(&format!(
                    "cellular: modem services up after {:.1}s (dms={}/{} nas={}/{} uim={}/{} wds={}/{})",
                    start.elapsed().as_secs_f32(),
                    dms.node, dms.port,
                    nas.node, nas.port,
                    uim.node, uim.port,
                    wds.node, wds.port,
                ));
                return Ok(Self { sock, dms, nas, uim, wds });
            }
            let seen = format!(
                "wds={} dms={} nas={} uim={}",
                wds.is_some(),
                dms.is_some(),
                nas.is_some(),
                uim.is_some()
            );
            if seen != last {
                let _ = skyward_sys::kmsg(&format!(
                    "cellular: waiting for the modem's QMI services ({seen}) after {:.1}s",
                    start.elapsed().as_secs_f32(),
                ));
                last = seen.clone();
            }
            if Instant::now() >= until {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the modem's QMI services never all appeared on the bus ({seen})"),
                ));
            }
        }
    }

    /// Ask the modem what the card needs.
    ///
    /// The card's state lives in DMS GetSIMStatus (0x31) on this modem: UIM
    /// has no GetSIMStatus message it answers (the card status there is a
    /// different, richer structure). The 0x01 TLV's first octet is the state.
    pub fn sim(&self) -> io::Result<Sim> {
        let mut c = Client::new(&self.sock);
        let body = c.request(self.dms, 0x0031, &[], REPLY).map_err(|e| wrap(e, "DMS GetSIMStatus"))?;
        for (t, v) in qmi::tlvs(&body) {
            if t == 0x01 && !v.is_empty() {
                return Ok(match v[0] {
                    0x00 => Sim::Absent,       // ABSENT
                    0x01 => Sim::Ready,        // PRESENT
                    0x02 => Sim::PinRequired,  // PIN1_REQUIRED
                    0x03 => Sim::PukRequired,  // PUK1_REQUIRED
                    0x04 | 0x05 => Sim::Ready, // PIN1_VERIFIED / UNKNOWN: card is in
                    0x06 | 0x07 => Sim::PukRequired, // PIN1/PUK1 blocked
                    _ => Sim::Absent,
                });
            }
        }
        // No state TLV: treat a successful result as ready.
        Ok(if qmi::result_ok(&body) { Sim::Ready } else { Sim::Absent })
    }

    /// Set DMS operating mode (0 = ONLINE) with qcril's 12-byte payload
    /// (mode u8 + TLV 0x10 five zero bytes). Needed before a data call:
    /// the modem sits in mode 5 after bring-up and will not register.
    pub fn set_online(&self) -> io::Result<()> {
        // qcril's exact 12-byte ONLINE payload: mode=0 + TLV 0x10 (5 zero bytes)
        let content = [
            0x01, 0x01, 0x00, 0x00, // mode ONLINE
            0x10, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut c = Client::new(&self.sock);
        let body = c
            .request(self.dms, 0x002e, &content, REPLY)
            .map_err(|e| wrap(e, "DMS SetOperatingMode"))?;
        if qmi::result_ok(&body) {
            Ok(())
        } else {
            Err(refused("the modem refused ONLINE", &body))
        }
    }

    /// Poll NAS GetSystemInfo until registration state is REGISTERED (1)
    /// or REGISTERED_ROAMING (5), or the deadline passes.
    pub fn wait_registered(&self, max: Duration) -> io::Result<String> {
        let until = Instant::now() + max;
        let mut last = String::from("unknown");
        loop {
            last = self.registration().unwrap_or_else(|e| format!("refused: {e}"));
            if last.starts_with("REGISTERED") {
                return Ok(last);
            }
            if Instant::now() >= until {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("not registered in time: {last}"),
                ));
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Ask the modem where it stands with the network.
    ///
    /// A data call cannot start until the modem is registered, and the WDS
    /// refusal says nothing about why. The registration state names the
    /// failure: searching means the RF is on and the network is out of reach,
    /// not registered means no cell at all, unknown means the operating mode
    /// is stuck.
    ///
    /// The state lives in NAS GetSystemInfo (0x24) on this modem: DMS has no
    /// registration-state message (it answers QMI_ERR_NOT_FOUND for 0x32), and
    /// the serving-system TLV (0x01) carries the state and the network type.
    pub fn registration(&self) -> io::Result<String> {
        let mut c = Client::new(&self.sock);
        let body = c
            .request(self.nas, 0x0024, &[], REPLY)
            .map_err(|e| wrap(e, "NAS GetSystemInfo"))?;
        if !qmi::result_ok(&body) {
            let code = qmi::error_code(&body);
            // Not-yet-available is the service still coming up; a poll must
            // wait it out rather than report a refusal.
            if code == QMI_NOT_YET {
                return Ok("REGISTERING".to_string());
            }
            let hex: String = body.iter().take(48).map(|b| format!("{b:02x}")).collect();
            return Err(io::Error::new(io::ErrorKind::Other, format!("NAS refused GetSystemInfo: QMI_ERR_{code} body={hex}")));
        }
        let mut state: Option<u16> = None;
        let mut rat: Option<u8> = None;
        for (t, v) in qmi::tlvs(&body) {
            match t {
                // Serving system: registration state first octet, network
                // type second (CDMA voice/data and LTE alike).
                0x01 if v.len() >= 2 => {
                    state = Some(u16::from(v[0]));
                    rat = Some(v[1]);
                }
                _ => {}
            }
        }
        let state = match state {
            Some(n) => registration_name(n),
            None => "no-state-TLV".to_string(),
        };
        let rat = match rat {
            Some(r) => network_type_name(r),
            None => "rat=none".to_string(),
        };
        Ok(format!("{state} {rat}"))
    }

    /// Enter the SIM's PIN so the card will serve the network.
    pub fn enter_pin(&self, pin: &str) -> io::Result<()> {
        // The PIN is four to eight decimal digits, sent as its ASCII bytes
        // inside a QMI_UIM_PIN (0x01) TLV: slot(1) pin_len(1) pin(8).
        let mut content = Vec::with_capacity(10);
        content.push(0x01); // TLV: PIN
        let bytes = pin.as_bytes();
        let len = (2 + bytes.len()) as u16;
        content.extend_from_slice(&len.to_le_bytes());
        content.push(0x00); // slot 1 (the first card)
        content.push(bytes.len() as u8);
        content.extend_from_slice(bytes);

        let mut c = Client::new(&self.sock);
        let body = c.request(self.uim, 0x0011, &content, REPLY).map_err(|e| wrap(e, "UIM EnterPIN"))?;
        if qmi::result_ok(&body) {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "the PIN was refused"))
        }
    }

    /// Start a WDS data call and wait for it to register.
    ///
    /// The system's own successful dial on this CT modem is the CDMA NON_PDP
    /// profile call: **no APN TLV**, auth off (0x16=0), IPv4 (0x19=4), and the
    /// 0x35/0x39/0x3d/0x3e preference + ipcfg TLVs (§6.20q Dial B). The APN
    /// is carried in the profile, not the dial. The data path must be bound
    /// (0x00a2, data service 4) and set to IPv4 (0x004d) before the call.
    ///
    /// `apn` names the call in the log only; the profile carries it.
    ///
    /// Returns the rmnet interface the call rides on.
    pub fn dial(&self, _apn: &str, sim: Sim) -> io::Result<String> {
        if sim == Sim::PinRequired || sim == Sim::PukRequired {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the SIM wants its PIN"));
        }
        // The rmnet modules must be loaded for the link and the data path.
        for module in ["rmnet_ctl", "ipanetm", "rmnet_core"] {
            if let Err(e) = load_module(module) {
                eprintln!("cellular: {e}");
            }
        }
        // The IPA driver reports the endpoint the bind rides on; the system
        // RIL's own 0x00a2 uses 1 on this device, so that is the fallback.
        let endpoint = ipa(IPA_REPORT).map(|d| d[1]).unwrap_or(1);
        eprintln!("cellular: data path endpoint {endpoint}");
        // The path bind is what the dial needs; a refusal is not fatal by
        // itself — the dial's own answer is the signal to read.
        if let Err(e) = self.data_path(endpoint) {
            eprintln!("cellular: {e}");
        }

        // WDS StartNetworkInterface (0x0020), the system's CDMA NON_PDP dial:
        // no APN — auth(0x16)=0, IPv4(0x19)=4, pref(0x35/0x39/0x3d)=1, and the
        // ipcfg 0x3e = 02 00 00 00 00 00 00 00. Byte-identical to §6.20q Dial B.
        let mut content = Vec::new();
        tlv(&mut content, 0x16, &[0x00]);
        tlv(&mut content, 0x19, &[0x04]);
        tlv(&mut content, 0x35, &[0x01]);
        tlv(&mut content, 0x39, &[0x01]);
        tlv(&mut content, 0x3d, &[0x01]);
        tlv(&mut content, 0x3e, &[0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);

        let mut c = Client::new(&self.sock);
        let body = c.request(self.wds, 0x0020, &content, REPLY).map_err(|e| wrap(e, "WDS StartNetworkInterface"))?;
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the data call", &body));
        }
        // The call is up; make or find the rmnet interface it rides on.
        self.create_interface()
    }

    /// The rmnet interface the modem is using for data, if it has one.
    pub fn interface(&self) -> Option<String> {
        for name in ["rmnet_data0", "rmnet_data1", "rmnet_data2", "rmnet_data3"] {
            if std::path::Path::new(&format!("/sys/class/net/{name}")).exists() {
                return Some(name.to_string());
            }
        }
        None
    }

    /// The rmnet interface to dial with, creating it if the modem has not.
    ///
    /// The system RIL makes `rmnet_data*` children of the IPA link; in the
    /// recovery none are made, so AERA's dial creates its own. The existing
    /// name is preferred (the kernel may have made one on attach), then the
    /// AERA-named link is attempted, under whichever IPA link the modem owns.
    pub fn create_interface(&self) -> io::Result<String> {
        if let Some(name) = self.interface() {
            return Ok(name);
        }
        let name = "rmnet_aera";
        let parent = ipa_link()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no rmnet_ipa link to carry the data"))?;
        iface::create_rmnet_link(name, parent)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("create {name}: {e}")))?;
        Ok(name.to_string())
    }

    /// Tell the modem which data subscription the call is for.
    ///
    /// The WDS bind (0x00af) is checked by reading it back (0x00b0); the NAS
    /// side takes its own bind (0x0045), which the WDS one does not cover. A
    /// default WDS binding (0xff) does not select the subscription whose UIM
    /// application was activated, so both are set explicitly.
    pub fn bind_subscription(&self, sub: u8) -> io::Result<()> {
        if sub != 1 && sub != 2 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid data subscription"));
        }
        let mut c = Client::new(&self.sock);
        let mut content = Vec::new();
        tlv(&mut content, 0x01, &(sub as u32).to_le_bytes());
        let body = c.request(self.wds, 0x00af, &content, REPLY).map_err(|e| wrap(e, "WDS SetDataService"))?;
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the data subscription", &body));
        }
        let bound = c.request(self.wds, 0x00b0, &[], REPLY).map_err(|e| wrap(e, "WDS GetDataService"))?;
        let selected = qmi::tlvs(&bound).iter().any(|(t, v)| {
            *t == 0x10 && v.len() == 4 && u32::from_le_bytes(v[..4].try_into().expect("4 bytes")) == sub as u32
        });
        if !selected {
            return Err(io::Error::new(io::ErrorKind::Other, "the modem did not select the requested data SIM"));
        }
        let mut nas_content = Vec::new();
        tlv(&mut nas_content, 0x01, &[sub - 1]);
        let body = c.request(self.nas, 0x0045, &nas_content, REPLY).map_err(|e| wrap(e, "NAS SetSubscription"))?;
        if qmi::result_ok(&body) { Ok(()) } else { Err(refused("the modem refused the NAS subscription", &body)) }
    }

    /// Bind the data path the modem's driver will move the call over.
    ///
    /// AERA's dial: the WDS data-path bind (0x00a2) is refused with
    /// QMI_ERR_NO_MEMORY until the IPA endpoint is set up first. This modem's
    /// system RIL sends the same 0x00a2; `endpoint` is the value the IPA
    /// driver reports (or 1, which the system RIL uses on this device).
    ///
    /// The TLV 0x11 octet is the data service the bind is for. The system's
    /// successful dial binds data service 4 (the CT CDMA/PS path), not 1.
    pub fn data_path(&self, endpoint: u32) -> io::Result<()> {
        let mut c = Client::new(&self.sock);
        let mut content = Vec::new();
        let mut ep = Vec::new();
        ep.extend_from_slice(&4u32.to_le_bytes());
        ep.extend_from_slice(&endpoint.to_le_bytes());
        tlv(&mut content, 0x10, &ep);
        tlv(&mut content, 0x11, &[4]);
        let body = c.request(self.wds, 0x00a2, &content, REPLY).map_err(|e| wrap(e, "WDS BindDataPath"))?;
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the data path", &body));
        }
        let family = [0x01, 0x01, 0x00, 0x04];
        let body = c.request(self.wds, 0x004d, &family, REPLY).map_err(|e| wrap(e, "WDS SetDataFormat"))?;
        if qmi::result_ok(&body) { Ok(()) } else { Err(refused("the modem refused the data format", &body)) }
    }

    /// Read the address the modem gave the interface and put it there.
    ///
    /// Both families, when the call has both: each gets its own address and
    /// router, and the DNS of both goes to the file the resolvers read.
    pub fn address(&self, ifname: &str) -> io::Result<()> {
        // WDS GetCurrentSettings (0x002D). The requested-settings mask asks
        // for every field the modem holds, IPv4's and IPv6's alike.
        let mut c = Client::new(&self.sock);
        let mut content = Vec::new();
        content.push(0x10); // TLV: requested settings
        content.extend_from_slice(&4u16.to_le_bytes());
        content.extend_from_slice(&u32::MAX.to_le_bytes());
        let body = c.request(self.wds, 0x002D, &content, REPLY).map_err(|e| wrap(e, "WDS GetCurrentSettings"))?;
        if !qmi::result_ok(&body) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no settings from the modem"));
        }
        let s = parse_settings(&body)?;
        let any = |e: anyhow::Error| io::Error::new(io::ErrorKind::Other, e.to_string());
        iface::set_up(ifname, true).map_err(any)?;

        // The route keeps WiFi's: at rt_metric 601 (the metric plus one)
        // cellular loses to the WiFi link's own default route, so dialing
        // does not take the traffic the WLAN was carrying — nor its DNS,
        // which the WLAN keeps in a file of its own.
        if let (Some(addr), Some(mask), Some(router)) = (s.addr4, s.mask4, s.route4) {
            iface::configure_metric(ifname, addr, mask, Some(router), 601).map_err(any)?;
        }
        // IPv6 lives in rtnetlink, which the ioctl above does not speak.
        if let (Some(addr), Some(router)) = (s.addr6, s.route6) {
            iface::add_ipv6(ifname, addr, s.prefix6).map_err(any)?;
            iface::add_ipv6_route(ifname, router, 600).map_err(any)?;
        }
        if s.addr4.is_none() && s.addr6.is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the modem named no address"));
        }

        // The DNS the modem reports goes where the recovery's resolvers
        // look for a link's own, beside the WLAN's rather than over it.
        let mut text = String::new();
        for ip in &s.dns {
            text.push_str(&ip.to_string());
            text.push('\n');
        }
        let _ = std::fs::write("/run/cellular-dns", text);
        Ok(())
    }

    /// Replay the modem's own pre-dial QMI bring-up, verbatim.
    ///
    /// The system's RIL runs [`PROVISION_SPEC`] before it dials; the recovery
    /// skips it, and the pieces it sets up are exactly what the data call
    /// needs (the SIM application, the ARM handshake, the data path). Each
    /// step's delay is honoured, then the request is sent and the reply
    /// logged. A step that fails is logged and the sequence continues, so a
    /// refusal names the step rather than aborting the whole dial.
    pub fn provision(&self) {
        let mut c = Client::new(&self.sock);
        for line in PROVISION_SPEC.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut it = line.split_whitespace();
            let Some(delay) = it.next().and_then(|d| d.parse::<u64>().ok()) else {
                continue;
            };
            let Some(service) = it.next() else { continue };
            let Some(msg_id) = it.next().and_then(|m| u16::from_str_radix(m, 16).ok()) else {
                continue;
            };
            let payload = match it.next() {
                Some(hexstr) => match hex::decode(hexstr) {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = skyward_sys::kmsg(&format!(
                            "cellular: provision bad hex ({service} {msg_id:#06x}): {e}"
                        ));
                        continue;
                    }
                },
                None => Vec::new(),
            };
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            let ep = match service {
                "DMS" => self.dms,
                "UIM" => self.uim,
                "NAS" => self.nas,
                "WDS" => self.wds,
                _ => {
                    let _ = skyward_sys::kmsg(&format!("cellular: provision unknown service {service}"));
                    continue;
                }
            };
            match c.request(ep, msg_id, &payload, REPLY) {
                Ok(body) => {
                    if qmi::result_ok(&body) {
                        let _ = skyward_sys::kmsg(&format!("cellular: provision {service} {msg_id:#06x} ok"));
                    } else {
                        let code = qmi::error_code(&body);
                        let hex: String = body.iter().take(48).map(|b| format!("{b:02x}")).collect();
                        let _ = skyward_sys::kmsg(&format!(
                            "cellular: provision {service} {msg_id:#06x} refused QMI_ERR_{code} body={hex}"
                        ));
                    }
                }
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: provision {service} {msg_id:#06x} {e}"));
                }
            }
        }
    }
}

/// What the modem named for the call: the address, mask and router of each
/// family it gave, and every DNS server it listed, either family's.
struct Settings {
    addr4: Option<std::net::Ipv4Addr>,
    mask4: Option<std::net::Ipv4Addr>,
    route4: Option<std::net::Ipv4Addr>,
    addr6: Option<std::net::Ipv6Addr>,
    /// How much of the address is the network's, as the modem said it.
    prefix6: u8,
    route6: Option<std::net::Ipv6Addr>,
    dns: Vec<std::net::IpAddr>,
}

/// Pull the addresses, routers and DNS out of a WDS settings reply, both
/// families' fields as they come.
fn parse_settings(body: &[u8]) -> io::Result<Settings> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "a field the modem gave is short");
    let mut s = Settings {
        addr4: None,
        mask4: None,
        route4: None,
        addr6: None,
        prefix6: 64,
        route6: None,
        dns: Vec::new(),
    };
    for (t, v) in qmi::tlvs(body) {
        match t {
            // IPv4: four octets in the order the wire carries them. The
            // mask is 0x21, which the modem that supplies 0x1F is not.
            0x1E if v.len() >= 4 => s.addr4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x20 if v.len() >= 4 => s.route4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x21 if v.len() >= 4 => s.mask4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x1F if v.len() >= 4 && s.mask4.is_none() => s.mask4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x15 if v.len() >= 4 => s.dns.push(std::net::IpAddr::V4(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3]))),
            // IPv6: sixteen octets, and for the address and the router a
            // prefix length after them.
            0x25 if v.len() >= 16 => {
                s.addr6 = Some(octets16(&v[..16])?);
                if v.len() >= 17 {
                    s.prefix6 = v[16];
                }
            }
            0x26 if v.len() >= 16 => s.route6 = Some(octets16(&v[..16])?),
            0x27 if v.len() >= 16 => s.dns.push(std::net::IpAddr::V6(octets16(&v[..16])?)),
            _ => {}
        }
    }
    if s.addr4.is_none() && s.addr6.is_none() {
        return Err(bad());
    }
    Ok(s)
}

/// The sixteen octets of an IPv6 address, in the order they came.
fn octets16(b: &[u8]) -> io::Result<std::net::Ipv6Addr> {
    let a: [u8; 16] = b[..16].try_into().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "an IPv6 field is short"))?;
    Ok(std::net::Ipv6Addr::from(a))
}

/// Name the modem's registration state from DMS's code for it.
fn registration_name(state: u16) -> String {
    match state {
        0 => "NOT_REGISTERED".to_string(),
        1 => "REGISTERED".to_string(),
        2 => "SEARCHING".to_string(),
        3 => "REGISTRATION_DENIED".to_string(),
        4 => "UNKNOWN".to_string(),
        5 => "REGISTERED_ROAMING".to_string(),
        _ => format!("STATE_{state}"),
    }
}

/// Name the network type byte the serving-system TLV reports.
///
/// This device is China Telecom's CDMA+LTE ("genma1x") modem, so the CDMA and
/// EVDO values are the ones that turn up; LTE is what the ctnet APN wants.
fn network_type_name(rat: u8) -> String {
    match rat {
        0x00 => "UNKNOWN".to_string(),
        0x01 => "CDMA_1X".to_string(),
        0x02 => "CDMA_1X_EVDO".to_string(),
        0x03 => "CDMA_1X_EVDO_REV0".to_string(),
        0x04 => "CDMA_1X_EVDO_REVA".to_string(),
        0x05 => "CDMA_1X_EVDO_REVB".to_string(),
        0x06 => "CDMA_1X_EVDO_REVC".to_string(),
        0x07 => "CDMA_1X_EVDO_REVD".to_string(),
        0x08 => "GSM".to_string(),
        0x09 => "EDGE".to_string(),
        0x0a => "WCDMA".to_string(),
        0x0b => "HSDPA".to_string(),
        0x0c => "HSUPA".to_string(),
        0x0d => "LTE".to_string(),
        0x0e => "LTE_CA".to_string(),
        _ => format!("RAT_{rat:#04x}"),
    }
}

/// Report where the modem stands with the network, without dialing.
///
/// A one-shot diagnostic for the "the call refused, why" case: find the
/// modem and print what DMS says about its registration and access
/// technology. Does not touch the SIM or start any data call.
pub fn probe_registration() -> io::Result<String> {
    let modem = Modem::open()?;
    let sim = modem.sim().unwrap_or(Sim::Absent);
    // The reply's body is not always a well-formed TLV list; when it is not,
    // the raw packet is the clue the caller needs, so hand it back too.
    let mut c = Client::new(&modem.sock);
    let raw = c
        .raw(modem.nas, 0x0024, &[], REPLY)
        .map_err(|e| wrap(e, "NAS GetSystemInfo"))?;
    let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let reg = modem.registration().unwrap_or_else(|e| format!("refused: {e}"));
    // Which node and port each service lives on: the ports the modem
    // assigned this boot, so a stale port shows up right here.
    let ports = format!(
        "ports dms={}/{} nas={}/{} uim={}/{} wds={}/{}",
        modem.dms.node, modem.dms.port,
        modem.nas.node, modem.nas.port,
        modem.uim.node, modem.uim.port,
        modem.wds.node, modem.wds.port,
    );
    Ok(format!("sim={sim:?} {reg} {ports} raw={hex}"))
}

/// Name a refusal: the QMI error code the modem gave, plus its reply.
fn refused(what: &str, body: &[u8]) -> io::Error {
    let code = qmi::error_code(body);
    let hex: String = body.iter().take(96).map(|b| format!("{b:02x}")).collect();
    io::Error::new(io::ErrorKind::Other, format!("{what}: QMI_ERR_{code} body={hex}"))
}

/// Bring the data call up end to end: find the modem, mind the PIN, dial,
/// and give the interface its address.
///
/// `apn` is the carrier's; `pin` is offered when the card asks for it
/// (方案3: the caller supplies it once and it is used for this session).
pub fn connect(apn: &str, pin: Option<&str>) -> io::Result<String> {
    let modem = Modem::open_wait(Duration::from_secs(25))?;

    // The modem sits in mode 5 after its bring-up: it will not register and it
    // will not read the card until it is driven ONLINE, so that comes first,
    // then the system's own pre-dial sequence is replayed — the SIM
    // application, the ARM handshake and the data path it needs.
    match modem.set_online() {
        Ok(_) => {
            let _ = skyward_sys::kmsg("cellular: modem set ONLINE");
        }
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("cellular: set ONLINE refused: {e:#}"));
            let msg = e.to_string();
            // EAGAIN/timeout: already online or attach in flight — continue.
            // QMI error codes (0x…) on the other hand are real refusals.
            if !msg.contains("Try again") && !msg.contains("error 11") && !msg.contains("0x") {
                return Err(e);
            }
        }
    }
    modem.provision();

    // The card's application needs a moment after its EF reads.
    let mut sim = modem.sim().unwrap_or(Sim::Absent);
    for _ in 0..20 {
        if sim != Sim::Absent {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        sim = modem.sim().unwrap_or(Sim::Absent);
    }
    let _ = skyward_sys::kmsg(&format!("cellular: SIM {sim:?}"));
    let sim = if sim == Sim::PinRequired || sim == Sim::PukRequired {
        let pin = pin.ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "the SIM wants its PIN")
        })?;
        modem.enter_pin(pin)?;
        // After the PIN the card needs a moment to register with the network.
        let until = Instant::now() + REGISTER;
        loop {
            match modem.sim() {
                Ok(Sim::Ready) => break,
                Ok(Sim::Absent) | Ok(Sim::PinRequired) | Ok(Sim::PukRequired) => {
                    if Instant::now() >= until {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the SIM did not come ready after its PIN",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(_) => {
                    if Instant::now() >= until {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the modem stopped answering while waiting for the SIM",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
        Sim::Ready
    } else {
        sim
    };

    // Wait for REGISTERED before dialing — WDS returns QMI_ERR_70 while the
    // serving system is still SEARCHING or NOT_REGISTERED.
    let _ = modem.registration(); // best-effort warm-up
    match modem.wait_registered(Duration::from_secs(25)) {
        Ok(s) => {
            let _ = skyward_sys::kmsg(&format!("cellular: {s}"));
        }
        Err(e) => {
            // Still try one dial — SEARCHING sometimes accepts it after PLMN/arm.
            let _ = skyward_sys::kmsg(&format!("cellular: {e}; attempting dial anyway"));
        }
    }

    // Bind the data subscription the call is for; the WDS default (0xff)
    // does not select the SIM application that was activated.
    if let Err(e) = modem.bind_subscription(1) {
        let _ = skyward_sys::kmsg(&format!("cellular: {e}"));
    }

    let _ = skyward_sys::kmsg(&format!("cellular: dialing the {apn} call"));
    let ifname = modem.dial(apn, sim)?;
    let _ = skyward_sys::kmsg(&format!("cellular: dialed, interface {ifname}"));
    modem.address(&ifname)?;
    Ok(ifname)
}
