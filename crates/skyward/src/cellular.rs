//! Bringing the cellular data call up: discover the modem, mind the SIM
//! card's PIN, dial with QMI WDS, and give the interface its address.
//!
//! The transport lives in [`skyward_net::qmi`]; this module is the policy 鈥?
//! which service to talk to, in what order, and what to do when the modem
//! answers with something other than success.
//!
//! The dial is the recovery's counterpart of what the system's RIL does:
//! find the modem's QRTR node, ask UIM whether the card needs its PIN
//! (灏忕背"SIM 鍗″畨鍏ㄩ槻鎶? and any SIM lock land here), enter it, start a WDS
//! network interface with the carrier's APN, then take the address the modem
//! hands back and put it on the rmnet interface.

use std::io;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

/// The hold that must stay up: a new call bumps the generation, and the
/// [`hold`] that captured the old one lets its modem go at the next poll 鈥?
/// how the pages ask for a fresh call without leaving the thread that holds
/// a dead one open beside it.
static HOLD_GEN: AtomicU64 = AtomicU64::new(0);
/// Whether a hold is running at all, so a first dial does not wait on a
/// release that has nothing to release.
static HOLD_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Set when the switch was turned off while a dial was under way: the dial
/// sees it when the call stands and lets the call go instead of bringing up
/// a link the switch no longer wants.
static DIAL_CANCEL: AtomicBool = AtomicBool::new(false);

/// The switch was turned off while a dial runs: the dial lets its call go.
pub fn cancel_dial() {
    DIAL_CANCEL.store(true, Ordering::SeqCst);
}

/// Whether a cancel was asked for, taking it: one off asks for one dial to
/// stop, and the next dial starts with a clean slate.
pub fn take_cancel() -> bool {
    DIAL_CANCEL.swap(false, Ordering::SeqCst)
}

/// Forget any off asked before this dial: the switch is on now, and an off
/// from before is not this dial's to answer.
pub fn clear_cancel() {
    DIAL_CANCEL.store(false, Ordering::SeqCst);
}

/// Ask the hold running to let its modem go, so a new call can take the
/// modem. The hold notices within one of its two-second polls.
pub fn release_hold() {
    HOLD_GEN.fetch_add(1, Ordering::SeqCst);
}

/// Whether a hold is running 鈥?whether there is a modem to let go.
pub fn holding() -> bool {
    HOLD_ACTIVE.load(Ordering::SeqCst)
}

/// `SYS_finit_module` on aarch64 Linux, for loading a kernel module by fd.
const SYS_FINIT_MODULE: libc::c_long = 275;

/// The IPA control ioctl, which asks the driver for the channel it holds.
const IPA_IOCTL: libc::c_int = 0x89fd;
/// IPA's command for the endpoint and pipe ids it reports for data.
const IPA_REPORT: u32 = 3;
/// IPA's command for the pipe ids the data channel rides on.
const IPA_PIPES: u32 = 0x10;

/// The mux id the WDS bind (0x00a2, TLV 0x11) names for the call's link.
///
/// One value for both senders, the captured bring-up's last step and
/// [`Modem::data_path`]. 1 is what the system's own capture binds on this
/// modem; the 4 that `data_path` used to send is the value the trace shows
/// for the other mux the RIL opens, not for this link.
const MUX_ID: u8 = 1;

/// The system RIL's own pre-dial QMI sequence, captured on a working boot.
///
/// One step per line: `<delay_ms> <service> <msg_id_hex> <payload_hex>`.
/// The recovery skips exactly this bring-up, which is why its dial is
/// refused: the UIM EF reads activate the SIM application, the NAS 0x6C/0x02/
/// 0x70/0x03/0x75/0xCC cluster is the ARM handshake that brings the serving
/// system up, and the final WDS 0x00A2 selects the data path. The delays
/// are the ones the RIL's own trace showed. That last step's TLV 0x11 is
/// [`MUX_ID`]; the two are changed together.
const PROVISION_SPEC: &str = r#"0 UIM 0047
300 UIM 002f"#;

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

/// The socket the mobile data daemon listens on, and the sign of it running.
///
/// While it is there the daemon owns the modem and the data call, so the dial
/// below is not the recovery's to make: it would take the same QMI services a
/// second time and could take down or reconfigure the link the daemon holds.
const DAEMON_SOCKET: &str = "/dev/socket/aera-cellular";

/// Whether the mobile data daemon is there to be talked to.
///
/// Its socket is the cheapest sign of it: the daemon makes it as it starts and
/// takes it away as it stops, so asking the filesystem costs nothing and waits
/// for nothing, where opening the socket to see whether it answers would cost
/// the wait a command takes. A socket a daemon that has gone left behind is
/// still read as its own, and refused: refusing a dial nothing needs is
/// cheaper than two dialers on one modem.
pub(crate) fn daemon_present() -> bool {
    std::path::Path::new(DAEMON_SOCKET).exists()
}

/// Ask the IPA driver what it has set up for data.
///
/// The reply's six words carry the endpoint and pipe ids that WDS's data-path
/// bind needs; the answer the modem's own RIL reads off here.
fn ipa(command: u32) -> io::Result<[u32; 6]> {
    ipa_program([command, 0, 0, 0, 0, 0])
}

/// Send a six-word IPA control request and read back the driver's words.
///
/// The op lives in word 0; the rest are the request's own (the aggregation
/// and formats for op 6/7, the mux id and interface name for op 5). The
/// driver echoes the words it actually took.
fn ipa_program(mut data: [u32; 6]) -> io::Result<[u32; 6]> {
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

/// Program the IPA data channel the call rides on, the way AERA's dial does.
///
/// Three requests, after the rmnet child exists: the aggregation size (op 6),
/// the egress/ingress formats (op 7), and the mux-to-netdev mapping (op 5)
/// that carries the mux's traffic to the interface the call dialed. Without
/// the mapping the driver has no netdev to deliver the mux's data to, and the
/// call the modem reports never carries a packet.
///
/// AERA treats a refusal from op 5 as fatal (runtime.cpp:321-326 throws):
/// a silently missing mux mapping is exactly the "UL works, DL=0" symptom.
/// Op 6/7 tolerate EINVAL ("already programmed"), matching AERA's handler.
fn ipa_channel(ifname: &str) -> io::Result<()> {
    match ipa_program([6, 0x1e, 0, 0, 0, 0]) {
        Ok(words) => {
            eprintln!("cellular: IPA aggregation took {words:?}");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA aggregation took {words:?}"));
        }
        Err(e) if e.raw_os_error() == Some(libc::EINVAL) => {
            eprintln!("cellular: IPA aggregation already programmed");
            let _ = skyward_sys::kmsg("cellular: IPA aggregation already programmed");
        }
        Err(e) => {
            eprintln!("cellular: IPA aggregation: {e}");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA aggregation: {e}"));
            return Err(e);
        }
    }
    match ipa_program([7, 0x3e, 16384, 32, 0, 0]) {
        Ok(words) => {
            eprintln!("cellular: IPA formats took {words:?}");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA formats took {words:?}"));
        }
        Err(e) if e.raw_os_error() == Some(libc::EINVAL) => {
            eprintln!("cellular: IPA formats already programmed");
            let _ = skyward_sys::kmsg("cellular: IPA formats already programmed");
        }
        Err(e) => {
            eprintln!("cellular: IPA formats: {e}");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA formats: {e}"));
            return Err(e);
        }
    }
    let mut mux = [0u32; 6];
    mux[0] = 5;
    mux[1] = u32::from(MUX_ID);
    let mut bytes = [0u8; 16];
    for (i, b) in ifname.bytes().chain(std::iter::once(0)).take(16).enumerate() {
        bytes[i] = b;
    }
    for (i, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        mux[2 + i] = u32::from_le_bytes(*chunk);
    }
    match ipa_program(mux) {
        Ok(_) => {
            eprintln!("cellular: IPA mux map for {ifname} took");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA mux map for {ifname} took"));
            Ok(())
        }
        Err(e) => {
            eprintln!("cellular: IPA mux map: {e}");
            let _ = skyward_sys::kmsg(&format!("cellular: IPA mux map FAILED: {e}"));
            Err(e)
        }
    }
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

/// Whether a profile name is one the carrier dedicates to a service that
/// carries no internet traffic: a data call on it connects and then drops
/// every packet.
fn dedicated_apn(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["IMS", "MMS", "XCAP", "SOS"].iter().any(|head| {
        upper == *head || upper.strip_prefix(head).is_some_and(|rest| rest.starts_with('.'))
    })
}

/// The APN a candidate name TLV carries, if it is one a data call can use.
///
/// The modem appends the realm after `@` (`ctnet@mycdma.cn` is dialled as
/// `ctnet`), a QMI string ends in a NUL that is the wire form and not the
/// name, and a name outside the characters a carrier uses is not one to put
/// in a QMI request.
fn usable_apn(value: &[u8]) -> Option<String> {
    let mut text = value;
    while let Some((last, rest)) = text.split_last() {
        if *last != 0 {
            break;
        }
        text = rest;
    }
    let name = text.split(|byte| *byte == b'@').next().unwrap_or(&[]);
    if name.is_empty() || name.len() > 100 {
        return None;
    }
    if !name.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')) {
        return None;
    }
    let name = std::str::from_utf8(name).ok()?.to_string();
    (!dedicated_apn(&name)).then_some(name)
}

/// The modem, once each service's node and port are known.
pub struct Modem {
    sock: Socket,
    dms: Endpoint,
    nas: Endpoint,
    uim: Endpoint,
    wds: Endpoint,
    wda: Endpoint,
    dpm: Endpoint,
    /// The call handle StartNetwork (0x20) returns, needed by
    /// GetPacketStatistics (0x25) and other per-call WDS queries.
    call_handle: std::sync::atomic::AtomicU32,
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

/// What the modem's system info says about the packet data domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attach {
    /// Whether the packet data domain is attached.
    pub attached: bool,
    /// The fields as the modem gave them, for the log.
    pub detail: String,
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
            &[service::WDS, service::DMS, service::NAS, service::UIM, service::WDA, service::DPM],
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
            wda: pick(service::WDA)?,
            dpm: pick(service::DPM)?,
            call_handle: std::sync::atomic::AtomicU32::new(0),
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
                &[service::WDS, service::DMS, service::NAS, service::UIM, service::WDA, service::DPM],
                Duration::from_millis(700),
            );
            let wds = pick(&found, service::WDS);
            let dms = pick(&found, service::DMS);
            let nas = pick(&found, service::NAS);
            let uim = pick(&found, service::UIM);
            let wda = pick(&found, service::WDA);
            let dpm = pick(&found, service::DPM);
            if let (Some(wds), Some(dms), Some(nas), Some(uim), Some(wda), Some(dpm)) =
                (wds, dms, nas, uim, wda, dpm)
            {
                let _ = skyward_sys::kmsg(&format!(
                    "cellular: modem services up after {:.1}s (dms={}/{} nas={}/{} uim={}/{} wds={}/{})",
                    start.elapsed().as_secs_f32(),
                    dms.node, dms.port,
                    nas.node, nas.port,
                    uim.node, uim.port,
                    wds.node, wds.port,
                ));
                return Ok(Self { sock, dms, nas, uim, wds, wda, dpm, call_handle: std::sync::atomic::AtomicU32::new(0) });
            }
            let seen = format!(
                "wds={} dms={} nas={} uim={} wda={} dpm={}",
                wds.is_some(),
                dms.is_some(),
                nas.is_some(),
                uim.is_some(),
                wda.is_some(),
                dpm.is_some()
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

    /// Set DMS operating mode (0 = ONLINE).
    ///
    /// The payload is exactly what AERA sends 鈥?`Tlv(0x01, {0})`, four bytes
    /// (`session.cpp:731,754`) 鈥?because this request is also what restarts
    /// network selection on odin: the first connect of a boot gets a free
    /// "restart network selection" from it (`session.cpp:837-841`). The
    /// twelve-byte qcril form with an extra TLV `0x10` was accepted without
    /// error and left the modem `SEARCHING` with `radio=NONE` whatever the
    /// wait, so the unexplained TLV is gone rather than kept "because qcril
    /// sends it". Needed before a data call: the modem sits in mode 5 after
    /// bring-up and will not register.
    pub fn set_online(&self) -> io::Result<()> {
        let mut content = Vec::new();
        tlv(&mut content, 0x01, &[0x00]); // mode ONLINE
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

    /// Leave ONLINE and come back to it, which restarts the network selection.
    ///
    /// The first connect of a boot gets this for free from the ONLINE request;
    /// a later one does not, and the modem then stays detached. ONLINE always
    /// follows the low-power step, so a refused step cannot leave the modem
    /// in low power.
    pub fn cycle_operating_mode(&self) -> io::Result<()> {
        let mut c = Client::new(&self.sock);
        let mut low = Vec::new();
        tlv(&mut low, 0x01, &[0x01]);
        if let Ok(body) = c.request(self.dms, 0x002e, &low, REPLY) {
            let _ = qmi::result_ok(&body);
        }
        std::thread::sleep(Duration::from_secs(1));
        let mut online = Vec::new();
        tlv(&mut online, 0x01, &[0x00]);
        let body = c
            .request(self.dms, 0x002e, &online, REPLY)
            .map_err(|e| wrap(e, "DMS SetOperatingMode"))?;
        if qmi::result_ok(&body) {
            Ok(())
        } else {
            Err(refused("the modem refused ONLINE after the cycle", &body))
        }
    }

    /// The APN the inserted card's subscription carries, asked of the modem.
    ///
    /// The APN belongs to the SIM, so it is not the recovery's to pin: WDS
    /// Get Default Settings (0x2c) answers for the current subscription, and
    /// the profile store (0x2a/0x2b) is the fallback for a modem that holds
    /// none there. The store on this device advertises an IMS profile that
    /// would connect without carrying a packet, so a dedicated profile is
    /// skipped by name before it is read.
    pub fn resolve_apn(&self) -> io::Result<String> {
        let mut c = Client::new(&self.sock);
        // The profile type is not enumerated in the local IDL, so the first
        // ask carries none 鈥?the modem then answers for the current
        // subscription 鈥?and the three documented types follow.
        for attempt in 0..4u8 {
            let mut content = Vec::new();
            if attempt > 0 {
                tlv(&mut content, 0x01, &[attempt - 1]);
            }
            let Ok(body) = c.request(self.wds, 0x002c, &content, REPLY) else {
                continue;
            };
            if !qmi::result_ok(&body) {
                continue;
            }
            let found = qmi::tlvs(&body)
                .into_iter()
                .find(|(tag, _)| *tag == 0x14)
                .and_then(|(_, value)| usable_apn(&value));
            if let Some(name) = found {
                let _ = skyward_sys::kmsg(&format!(
                    "cellular: APN {name} from the modem's default settings"
                ));
                return Ok(name);
            }
        }
        // The profile store, the family that carried this carrier's APN first.
        for profile_type in [1u8, 0u8] {
            let mut list = Vec::new();
            tlv(&mut list, 0x10, &[profile_type]);
            let Ok(body) = c.request(self.wds, 0x002a, &list, REPLY) else {
                continue;
            };
            if !qmi::result_ok(&body) {
                continue;
            }
            let Some(entries) = qmi::tlvs(&body)
                .into_iter()
                .find(|(tag, _)| *tag == 0x01)
                .map(|(_, value)| value)
            else {
                continue;
            };
            // Each entry is {profile type, profile index, NUL-terminated name}.
            let mut offset = 0usize;
            while offset + 2 < entries.len() {
                let (kind, index) = (entries[offset], entries[offset + 1]);
                let rest = &entries[offset + 2..];
                let Some(end) = rest.iter().position(|byte| *byte == 0) else {
                    break;
                };
                let name = String::from_utf8_lossy(&rest[..end]).into_owned();
                offset += 2 + end + 1;
                if dedicated_apn(&name) {
                    let _ = skyward_sys::kmsg(&format!(
                        "cellular: profile {kind}/{index} {name} skipped: a dedicated profile"
                    ));
                    continue;
                }
                let mut request = Vec::new();
                tlv(&mut request, 0x01, &[kind, index]);
                let Ok(body) = c.request(self.wds, 0x002b, &request, REPLY) else {
                    continue;
                };
                if !qmi::result_ok(&body) {
                    continue;
                }
                let found = qmi::tlvs(&body)
                    .into_iter()
                    .find(|(tag, _)| *tag == 0x14)
                    .and_then(|(_, value)| usable_apn(&value));
                if let Some(name) = found {
                    let _ = skyward_sys::kmsg(&format!(
                        "cellular: APN {name} from the modem's profile {kind}/{index}"
                    ));
                    return Ok(name);
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no APN: the card carries none the modem would name; name one with --apn",
        ))
    }

    /// Poll NAS GetServingSystem until registration state is REGISTERED (1)
    /// or REGISTERED_ROAMING (5), or the deadline passes.
    pub fn wait_registered(&self, max: Duration) -> io::Result<String> {
        let until = Instant::now() + max;
        let mut last;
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
    /// The state lives in NAS GetServingSystem (0x24) on this modem: DMS has
    /// no registration-state message (it answers QMI_ERR_NOT_FOUND for 0x32).
    /// Its serving-system TLV (0x01) is five fields in this order:
    /// registration state, CS attach state, PS attach state, the selected
    /// network (3GPP or 3GPP2), and the radio interfaces behind a count.
    pub fn registration(&self) -> io::Result<String> {
        let mut c = Client::new(&self.sock);
        let body = c
            .request(self.nas, 0x0024, &[], REPLY)
            .map_err(|e| wrap(e, "NAS GetServingSystem"))?;
        if !qmi::result_ok(&body) {
            let code = qmi::error_code(&body);
            // Not-yet-available is the service still coming up; a poll must
            // wait it out rather than report a refusal.
            if code == QMI_NOT_YET {
                return Ok("REGISTERING".to_string());
            }
            return Err(refused("NAS refused GetServingSystem", &body));
        }
        let Some(v) = qmi::tlvs(&body).into_iter().find(|(t, _)| *t == 0x01).map(|(_, v)| v) else {
            return Ok("no-serving-system-TLV".to_string());
        };
        if v.len() < 4 {
            return Ok("short-serving-system-TLV".to_string());
        }
        let count = usize::from(v.get(4).copied().unwrap_or(0));
        let radio = v.get(5..5 + count).unwrap_or(&[]);
        Ok(format!(
            "{} cs={} ps={} network={} radio={}",
            registration_name(u16::from(v[0])),
            attach_state(v[1]),
            attach_state(v[2]),
            selected_network(v[3]),
            radio_interfaces(radio),
        ))
    }

    /// Whether the packet data domain is attached: the dial's real gate.
    ///
    /// Two replies name it. The serving system (0x24) carries the PS attach
    /// state as the third field of its TLV 0x01, and the system info (0x4d)
    /// names the service domains: TLV 0x19 is `[Domain Valid][Domain][Service
    /// Capability Valid][Service Capability]`, and the domain byte is PS (2)
    /// or CS_PS (3) when data can ride it.
    ///
    /// TLV 0x14 is the LTE service status 鈥?`[Service Status][True Service
    /// Status][Preferred Data Path]` 鈥?with no attach bit in it, so it is
    /// reported and not gated on: this carrier's data is 5G, where the LTE
    /// fields say nothing.
    pub fn attach(&self) -> io::Result<Attach> {
        let mut c = Client::new(&self.sock);
        let serving = c
            .request(self.nas, 0x0024, &[], REPLY)
            .map_err(|e| wrap(e, "NAS GetServingSystem"))?;
        let info = c
            .request(self.nas, 0x004d, &[], REPLY)
            .map_err(|e| wrap(e, "NAS GetSystemInfo"))?;
        for body in [&serving, &info] {
            if qmi::result_ok(body) {
                continue;
            }
            let code = qmi::error_code(body);
            if code == QMI_NOT_YET {
                return Ok(Attach { attached: false, detail: "REGISTERING".to_string() });
            }
            return Err(refused("NAS refused the system info", body));
        }
        let tlv = |body: &[u8], want: u8| {
            qmi::tlvs(body).into_iter().find(|(t, _)| *t == want).map(|(_, v)| v)
        };
        let ss = tlv(&serving, 0x01);
        let (lte, domain, hdr) = (tlv(&info, 0x14), tlv(&info, 0x19), tlv(&info, 0x11));
        let ps = ss.as_deref().and_then(|v| v.get(2)).copied();
        // The serving system's first field is the registration state; only
        // REGISTERED (1) counts. AERA gates on exactly this and the PS attach
        // bit (session.cpp:804: `system[0]==1 && system[2]==1`) 鈥?the LTE
        // service check is its *fallback diagnosis* when neither holds
        // (session.cpp:878-880), never a third gate on top of them. Gating on
        // it here reported "never attached" while `ps=ATTACHED`, because this
        // carrier answers TLV 0x14 as `02 00 00` (service available, true
        // service not) at the very moment the packet domain is attached.
        let registered = ss.as_deref().is_some_and(|v| v.first() == Some(&1));
        // Only what the modem sent is judged: a reply without the domain TLV
        // is not a refusal on its own.
        let domain_ok =
            domain.as_deref().is_none_or(|v| v.len() >= 2 && v[0] == 1 && (v[1] == 2 || v[1] == 3));
        // Reported, not gated: AERA's LteServiceAvailable() (session.cpp:403)
        // reads the same two bytes, and it is what the caller falls back to
        // when the attach itself fails.
        let lte_ok = lte.as_deref().is_none_or(|v| v.len() >= 2 && v[0] == 2 && v[1] == 2);
        let hex = |f: Option<&Vec<u8>>| f.map(hex::encode).unwrap_or_else(|| "none".to_string());
        let lte_detail = hex(lte.as_ref());
        let _ = skyward_sys::kmsg(&format!(
            "cellular: NAS 0x4d lte={lte_detail} domain={} hdr={} registered={registered}",
            hex(domain.as_ref()),
            hex(hdr.as_ref()),
        ));
        Ok(Attach {
            attached: registered && ps == Some(1) && domain_ok,
            detail: format!(
                "registered={} ps={} domain={} lte={} lte_ok={lte_ok} hdr={}",
                if registered { "yes" } else { "no" },
                ps.map(attach_state).unwrap_or_else(|| "none".to_string()),
                hex(domain.as_ref()),
                lte_detail,
                hex(hdr.as_ref()),
            ),
        })
    }

    /// Poll [`attach`] until the packet data domain is up or `max` passes.
    pub fn wait_attached(&self, max: Duration) -> io::Result<Attach> {
        let until = Instant::now() + max;
        loop {
            let attach = self
                .attach()
                .unwrap_or_else(|e| Attach { attached: false, detail: format!("refused: {e}") });
            if attach.attached {
                return Ok(attach);
            }
            if Instant::now() >= until {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the packet data domain never attached: {}", attach.detail),
                ));
            }
            std::thread::sleep(Duration::from_millis(750));
        }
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
    /// 0x35/0x39/0x3d/0x3e preference + ipcfg TLVs (搂6.20q Dial B). The APN
    /// is carried in the profile, not the dial. The data path must be bound
    /// (0x00a2, under [`MUX_ID`]) and set to IPv4 (0x004d) before the call.
    ///
    /// `apn` names the call in the log only; the profile carries it. It is
    /// never empty here: [`connect`] turns an empty one away, since a call
    /// without an APN rides the profile the modem holds rather than the SIM's.
    ///
    /// Returns the rmnet interface the call rides on.
    pub fn dial(&self, apn: &str, sim: Sim) -> io::Result<String> {
        if sim == Sim::PinRequired || sim == Sim::PukRequired {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the SIM wants its PIN"));
        }
        // The rmnet modules must be loaded for the link and the data path.
        // This device carries no ipanetm; the set is the one its boot loads.
        for module in ["rmnet_ctl", "rmnet_core", "rmnet_offload", "rmnet_shs"] {
            if let Err(e) = load_module(module) {
                eprintln!("cellular: {e}");
            }
        }
        // The IPA driver reports the endpoint the bind rides on. AERA uses
        // the hardcoded values 1/2/20 and only logs the query result
        // (session.cpp:886 vs 894): this device's RIL always sends
        // endpoint=1, pipes 2/20, and a query mismatch would mean the
        // wrong mux binding. The query is kept for the log only.
        let query = ipa(IPA_REPORT).map(|d| d[1]).unwrap_or(1);
        let endpoint = 1u32;
        eprintln!("cellular: data path endpoint {endpoint} (query said {query})");
        let _ = skyward_sys::kmsg(&format!("cellular: data path endpoint {endpoint} (query said {query})"));
        // The hardware data port and the QMAP format are what the system RIL
        // sets up once per boot; without them the endpoint bind is refused
        // and the dial answers QMI_ERR_70. AERA hardcodes 2/20.
        let pipes = [0u32, 2, 20, 0, 0, 0];
        let _ = ipa(IPA_PIPES); // log-only, same as AERA
        self.open_data_port(endpoint, pipes[1], pipes[2])?;
        self.negotiate_qmap(endpoint)?;
        // The path bind (WDS 0x00a2) is what ties this call to the IPA
        // endpoint and mux the data channel is programmed for. AERA's
        // DataPath (session.cpp:932-935) treats a refusal as fatal 鈥?without
        // the bind the modem does not know which mux or endpoint to send
        // downlink on, and the call reports connected while carrying nothing.
        // The subscription re-bind here is the WDS half only (AERA
        // BindDataSubscription): NAS 0x45 stays a bring-up message.
        if let Err(e) = self.bind_data_subscription(1) {
            eprintln!("cellular: {e}");
            let _ = skyward_sys::kmsg(&format!("cellular: {e}"));
        }
        self.data_path(endpoint)?;

        // WDS StartNetworkInterface (0x0020) with the card's own APN (TLV
        // 0x14) and IPv4 (0x19), which is how the system's RIL and the
        // provider dial: a call with no APN rides whichever profile the
        // modem happens to hold, and its packet domain is then never
        // attached 鈥?the dial answers QMI_ERR_70.
        let mut content = Vec::new();
        tlv(&mut content, 0x14, apn.as_bytes());
        tlv(&mut content, 0x19, &[0x04]);

        let mut c = Client::new(&self.sock);
        // StartNetwork is the one call that may take tens of seconds: the
        // modem is opening the bearer with the network, and AERA waits 45
        // for it (session.cpp:1091). The common three-second reply budget
        // timed this out as `Try again` on the first dial of a boot, while
        // the call was still being accepted behind the timeout.
        let body = c
            .request(self.wds, 0x0020, &content, Duration::from_secs(45))
            .map_err(|e| wrap(e, "WDS StartNetworkInterface"))?;
        eprintln!("cellular: WDS 0x20 StartNetwork reply body={}", hex::encode(&body));
        let _ = skyward_sys::kmsg(&format!(
            "cellular: WDS 0x20 StartNetwork reply body={}",
            hex::encode(&body)
        ));
        if !qmi::result_ok(&body) {
            // The modem names why in its own TLVs, not in the result code;
            // when it leaves them out, that absence is the finding.
            let reason = call_reason(&body);
            let _ = skyward_sys::kmsg(&format!("cellular: the data call was refused: {reason}"));
            return Err(refused(&format!("the modem refused the data call: {reason}"), &body));
        }
        // The call handle (TLV 0x01) is what per-call WDS queries like
        // GetPacketStatistics (0x25) need.
        let handle = qmi::tlvs(&body)
            .into_iter()
            .find(|(t, _)| *t == 0x01)
            .and_then(|(_, v)| v.get(..4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes))
            .unwrap_or(0);
        self.call_handle.store(handle, std::sync::atomic::Ordering::Relaxed);
        eprintln!("cellular: call handle {handle:#010x}");
        let _ = skyward_sys::kmsg(&format!("cellular: call handle {handle:#010x}"));
        // The call is up. The rmnet interface is made in `address`, once the
        // session reports connected and the modem's settings are in hand:
        // AERA's working dial creates the link only after 0x22==2 and the
        // settings, and a link made before the session connects is up while
        // the modem has no endpoint to send to. The name is decided here so
        // the caller has it for the log.
        let ifname = self.interface().unwrap_or_else(|| "rmnet_aera".to_string());
        Ok(ifname)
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
    /// recovery none are made, so the dial here makes its own. The existing
    /// name is preferred (the kernel may have made one on attach), then a link
    /// under the recovery's own name, under whichever IPA link the modem owns.
    pub fn create_interface(&self) -> io::Result<String> {
        if let Some(name) = self.interface() {
            return Ok(name);
        }
        // The link name matches AERA's own (`rmnet_aera`): the IPA driver's
        // mux registration and QMAP header are keyed on the name, and the
        // working downlink on this device rides that exact name. The mobile
        // data daemon is not present in this recovery, so there is no
        // conflict to avoid.
        let name = "rmnet_aera";
        let parent = ipa_link()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no rmnet_ipa link to carry the data"))?;
        // AERA leaves the parent UP for the whole create, and so does the
        // xuanyuan port: taking `rmnet_ipa0` down for the child to be made under
        // it tears the IPA data path the boot set up 鈥?the pipes it opened for
        // the downlink are gone when it comes back up, and re-programming the
        // aggregation and the mux does not put them back. Make the child while
        // the parent is up, the way both working dials do.
        if let Err(e) = iface::set_up(parent, true) {
            eprintln!("cellular: {e}");
        }
        let created = iface::create_rmnet_link(name, parent)
            .map_err(|e| io::Error::other(format!("create {name}: {e:#}")));
        created.map(|_| name.to_string())
    }

    /// Tell the modem which data subscription the call is for.
    ///
    /// The WDS bind (0x00af) is checked by reading it back (0x00b0). This
    /// half is what a data call re-issues on every connect (AERA
    /// `BindDataSubscription`, session.cpp:438-446); the NAS half is
    /// bring-up only 鈥?AERA's own comment: Android never re-sends NAS 0x45
    /// after a data toggle because its NAS client was never released
    /// (session.cpp:435-437). Re-sending it here, after registration is
    /// already up, restarts network selection and drops the modem back to
    /// SEARCHING 鈥?the registration loss this dial used to show.
    pub fn bind_data_subscription(&self, sub: u8) -> io::Result<()> {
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
            return Err(io::Error::other("the modem did not select the requested data SIM"));
        }
        Ok(())
    }

    /// Full subscription bind: the WDS half plus NAS 0x45.
    ///
    /// Bring-up only (AERA `BindSubscription`, session.cpp:430-434): the
    /// NAS side names which subscription the modem registers with, and it
    /// is sent before the registration wait 鈥?never again at dial time.
    pub fn bind_subscription(&self, sub: u8) -> io::Result<()> {
        self.bind_data_subscription(sub)?;
        let mut c = Client::new(&self.sock);
        let mut nas_content = Vec::new();
        tlv(&mut nas_content, 0x01, &[sub - 1]);
        let body = c.request(self.nas, 0x0045, &nas_content, REPLY).map_err(|e| wrap(e, "NAS SetSubscription"))?;
        if qmi::result_ok(&body) { Ok(()) } else { Err(refused("the modem refused the NAS subscription", &body)) }
    }

    /// Open the hardware data port the modem's IPA channel rides on.
    ///
    /// DPM Open Data Port (0x20): TLV 0x11 is `{1}` followed by the four
    /// words the IPA driver reports 鈥?endpoint type 4, the endpoint and the
    /// two pipe ids. The system RIL does this once per boot; without it the
    /// WDS endpoint bind is refused with QMI_ERR_INTERNAL and the dial
    /// answers QMI_ERR_70.
    pub fn open_data_port(&self, endpoint: u32, pipes1: u32, pipes2: u32) -> io::Result<()> {
        let mut hardware = vec![0x01u8];
        for word in [4u32, endpoint, pipes1, pipes2] {
            hardware.extend_from_slice(&word.to_le_bytes());
        }
        let mut content = Vec::new();
        tlv(&mut content, 0x11, &hardware);
        let mut c = Client::new(&self.sock);
        let body = c
            .request(self.dpm, 0x0020, &content, REPLY)
            .map_err(|e| wrap(e, "DPM OpenDataPort"))?;
        if qmi::result_ok(&body) {
            Ok(())
        } else {
            Err(refused("the modem refused the data port", &body))
        }
    }

    /// Negotiate the QMAP data format the IPA channel carries.
    ///
    /// WDA Get Data Format (0x20): TLV 0x10 names the QMAP version, the
    /// pairs are the aggregation and checksum capabilities, and TLV 0x17
    /// names the endpoint. The reply must carry back the three fields the
    /// modem was asked for, or the format is not one this call can use.
    pub fn negotiate_qmap(&self, endpoint: u32) -> io::Result<()> {
        let mut content = Vec::new();
        tlv(&mut content, 0x10, &[0x00]);
        for (tag, value) in [
            (0x11u8, 2u32),
            (0x12, 9),
            (0x13, 9),
            (0x15, 32),
            (0x16, 16384),
            (0x1b, 32),
            (0x1c, 16384),
        ] {
            tlv(&mut content, tag, &value.to_le_bytes());
        }
        let mut ep = Vec::new();
        ep.extend_from_slice(&4u32.to_le_bytes());
        ep.extend_from_slice(&endpoint.to_le_bytes());
        tlv(&mut content, 0x17, &ep);
        let mut c = Client::new(&self.sock);
        let body = c
            .request(self.wda, 0x0020, &content, REPLY)
            .map_err(|e| wrap(e, "WDA GetDataFormat"))?;
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the QMAP format", &body));
        }
        for (tag, want) in [(0x11u8, 2u32), (0x12, 9), (0x13, 9)] {
            let got = qmi::tlvs(&body)
                .into_iter()
                .find(|(t, _)| *t == tag)
                .and_then(|(_, v)| v.try_into().ok().map(u32::from_le_bytes));
            if got != Some(want) {
                return Err(io::Error::other(
                    "the modem answered with an incompatible QMAP format",
                ));
            }
        }
        Ok(())
    }

    /// Bind the data path the modem's driver will move the call over.
    ///
    /// AERA's dial: the WDS bind (0x00a2, Bind Mux Data Port) is refused with
    /// QMI_ERR_NO_MEMORY until the IPA endpoint is set up first. This modem's
    /// system RIL sends the same 0x00a2; `endpoint` is the interface number
    /// the IPA driver reports (or 1, which the system RIL uses on this
    /// device). TLV 0x10 is `{Endpoint Type, Interface Number}`, TLV 0x11 the
    /// [`MUX_ID`] the same bind in the captured bring-up names.
    pub fn data_path(&self, endpoint: u32) -> io::Result<()> {
        let mut c = Client::new(&self.sock);
        let mut content = Vec::new();
        let mut ep = Vec::new();
        ep.extend_from_slice(&4u32.to_le_bytes());
        ep.extend_from_slice(&endpoint.to_le_bytes());
        tlv(&mut content, 0x10, &ep);
        tlv(&mut content, 0x11, &[MUX_ID]);
        let body = c.request(self.wds, 0x00a2, &content, REPLY).map_err(|e| wrap(e, "WDS BindMuxDataPort"))?;
        eprintln!("cellular: WDS 0x00a2 BindMuxDataPort reply body={}", hex::encode(&body));
        let _ = skyward_sys::kmsg(&format!(
            "cellular: WDS 0x00a2 BindMuxDataPort reply body={}",
            hex::encode(&body)
        ));
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the data path", &body));
        }
        // WDS Set IP Family (0x004d): TLV 0x01 is the preference, 4 IPv4.
        let family = [0x01, 0x01, 0x00, 0x04];
        let body = c.request(self.wds, 0x004d, &family, REPLY).map_err(|e| wrap(e, "WDS SetIPFamily"))?;
        eprintln!("cellular: WDS 0x004d SetIPFamily reply body={}", hex::encode(&body));
        let _ = skyward_sys::kmsg(&format!(
            "cellular: WDS 0x004d SetIPFamily reply body={}",
            hex::encode(&body)
        ));
        if qmi::result_ok(&body) { Ok(()) } else { Err(refused("the modem refused the IP family", &body)) }
    }

    /// Read the modem's own packet counters, the evidence of whether the
    /// uplink the AP sent ever arrived and whether the modem tried to answer.
    ///
    /// WDS GetPacketStatistics (0x0025): TLV 0x01 is a u32 **mask** naming the
    /// counters wanted, not the call handle 鈥?sending the handle (a value with
    /// bits no mask defines) is what the modem answers with `MALFORMED_MSG`
    /// (`result=1 error=1`, the `01000100` this used to log). The reply carries
    /// one TLV per counter; the raw reply is logged so the fields can be read
    /// off later. A second shape with no TLV at all is tried if the masked one
    /// is refused, so one run settles which the modem accepts.
    pub fn wds_stats(&self) {
        let mut c = Client::new(&self.sock);
        let mut masked = Vec::new();
        tlv(&mut masked, 0x01, &0x0000_00ffu32.to_le_bytes());
        let mut attempt = |label: &str, payload: &[u8]| -> Option<Vec<u8>> {
            match c.request(self.wds, 0x0025, payload, REPLY) {
                Ok(body) => {
                    if qmi::result_ok(&body) {
                        eprintln!("cellular: WDS 0x25 {label} ok body={}", hex::encode(&body));
                        let _ = skyward_sys::kmsg(&format!(
                            "cellular: WDS 0x25 {label} ok body={}",
                            hex::encode(&body)
                        ));
                        for (t, v) in qmi::tlvs(&body) {
                            eprintln!("cellular: WDS 0x25 TLV 0x{t:02x} len={} value={}", v.len(), hex::encode(&v));
                        }
                        return Some(body);
                    }
                    let code = qmi::error_code(&body);
                    eprintln!("cellular: WDS 0x25 {label} refused QMI_ERR_{code} body={}", hex::encode(&body));
                    let _ = skyward_sys::kmsg(&format!(
                        "cellular: WDS 0x25 {label} refused QMI_ERR_{code}"
                    ));
                    None
                }
                Err(e) => {
                    eprintln!("cellular: WDS 0x25 {label}: {e}");
                    let _ = skyward_sys::kmsg(&format!("cellular: WDS 0x25 {label}: {e}"));
                    None
                }
            }
        };
        if attempt("masked", &masked).is_none() {
            attempt("bare", &[]);
        }
    }

    /// Wait until the data session the modem is building reports connected.
    ///
    /// StartNetworkInterface (0x20) answers as soon as the call is accepted;
    /// the session itself takes a moment to assign the address and open the
    /// path, and GetCurrentSettings (0x2D) reads nothing until it does. The
    /// same WDS 0x22 link-state poll is what AERA's working dial waits on.
    fn wait_data_session(&self, budget: Duration) -> io::Result<()> {
        let mut c = Client::new(&self.sock);
        let start = Instant::now();
        let mut last_state = None;
        let mut polls = 0u32;
        loop {
            polls += 1;
            match c.request(self.wds, 0x0022, &[], REPLY) {
                Ok(body) => {
                    let state = qmi::tlvs(&body)
                        .into_iter()
                        .find(|(t, _)| *t == 0x01)
                        .and_then(|(_, v)| v.first().copied());
                    if state != last_state || polls <= 3 {
                        last_state = state;
                        eprintln!(
                            "cellular: WDS 0x22 poll {polls} ok={} packet-service state {:?} body={}",
                            qmi::result_ok(&body),
                            state,
                            hex::encode(&body)
                        );
                    }
                    if qmi::result_ok(&body) && state == Some(2) {
                        return Ok(());
                    }
                }
                Err(e) => {
                    if polls <= 3 {
                        eprintln!("cellular: WDS 0x22 poll {polls} failed: {e}");
                    }
                }
            }
            if start.elapsed() >= budget {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the data session did not report connected",
                ));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Read the address the modem gave the interface and put it there.
    ///
    /// Both families, when the call has both: each gets its own address and
    /// router, and the DNS of both goes to the file the resolvers read.
    ///
    /// `apn` names the call for `cellular-link` 鈥?the file the mobile data
    /// page reads when no provider holds the modem 鈥?beside the address,
    /// gateway, MTU and DNS this call was given.
    pub fn address(&self, apn: &str) -> io::Result<String> {
        // The call is accepted before its session is connected; the address
        // and the data path come up a moment later. Wait for connected first,
        // so GetCurrentSettings has something to report.
        self.wait_data_session(Duration::from_secs(60))?;
        // WDS GetCurrentSettings (0x002D). The requested-settings mask asks
        // for the fields the modem holds; 0x2310 is the set AERA's working
        // dial asked for on this modem.
        let mut c = Client::new(&self.sock);
        let mut content = Vec::new();
        content.push(0x10); // TLV: requested settings
        content.extend_from_slice(&4u16.to_le_bytes());
        content.extend_from_slice(&0x2310u32.to_le_bytes());
        let body = c.request(self.wds, 0x002D, &content, REPLY).map_err(|e| wrap(e, "WDS GetCurrentSettings"))?;
        eprintln!("cellular: WDS 0x2D GetCurrentSettings reply body={}", hex::encode(&body));
        for (t, v) in qmi::tlvs(&body) {
            eprintln!("cellular: WDS 0x2D TLV 0x{t:02x} len={} value={}", v.len(), hex::encode(&v));
        }
        if !qmi::result_ok(&body) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no settings from the modem"));
        }
        let s = parse_settings(&body)?;
        let any = |e: anyhow::Error| io::Error::other(e.to_string());

        // The rmnet link is made now that the session is connected and the
        // modem's settings are in hand, the order AERA's working dial uses
        // (CreateLink at session.cpp:1114, after 0x22==2 and 0x2d). A link
        // made while the call is still being accepted has no endpoint to
        // carry it, and the ingress side never learns where to deliver.
        let ifname = self.create_interface()?;
        // AERA takes the parent up again immediately before the IPA
        // programming (session.cpp:1115) 鈥?a parent that went down in
        // between takes the IPA pipes with it, and re-programming the
        // aggregation and the mux does not bring them back.
        let parent = ipa_link()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no rmnet_ipa link to carry the data"))?;
        iface::set_up(parent, true).map_err(any)?;
        // GRO_HW: kept behind SKYWARD_GRO=1 for experiments. AERA never
        // touches netdev features, and the dial that drops NAS registration
        // two seconds after StartNetwork was made with this enabled 鈥?it is
        // not on the AERA path, so it is off by default until proven needed.
        if std::env::var("SKYWARD_GRO").is_ok() {
            for link in [ifname.as_str(), parent] {
                let outcome = match iface::enable_gro_hw(link) {
                    Ok(()) => format!("{link} GRO_HW turned on"),
                    Err(e) => format!("{link} GRO_HW: {e}"),
                };
                eprintln!("cellular: {outcome}");
                let _ = skyward_sys::kmsg(&format!("cellular: {outcome}"));
            }
        }
        // The child carries the modem's own frame size, the way AERA sets it
        // ("link set <if> mtu <mtu> up" at session.cpp:1116): a child left at
        // the kernel's default MTU is not what the call reports.
        iface::set_mtu(&ifname, s.mtu).map_err(any)?;
        iface::set_up(&ifname, true).map_err(any)?;

        // The address goes on the link before the data channel is programmed,
        // the order AERA's working dial uses (addr 鈫?IPA 鈫?route).
        if let (Some(addr), Some(mask)) = (s.addr4, s.mask4) {
            iface::configure_metric(&ifname, addr, mask, None, 601).map_err(any)?;
        }
        // Program the IPA data channel for the mux the call bound, so the
        // driver has a netdev to deliver the mux's data to. This waits until
        // the session is connected and the address is on the link, the order
        // AERA's working dial and the xuanyuan port both use: programmed
        // before the session connects, the ingress (downlink) side ends up
        // with no pipe to deliver to and the call never carries a packet back.
        ipa_channel(&ifname)?;
        // WDS 0x25 GetPacketStatistics is off the AERA path (it never sends
        // it), the masked form is refused QMI_ERR_1 on this modem, and the
        // dial that lost NAS registration two seconds after StartNetwork
        // included it 鈥?diagnostics only, so it stays behind an env flag.
        if std::env::var("SKYWARD_STATS").is_ok() {
            self.wds_stats();
            match iface::gro_hw_active(&ifname) {
                Ok(active) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: {ifname} GRO_HW active={active}"));
                }
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: {ifname} GRO_HW readback: {e}"));
                }
            }
        }
        // The route comes after the IPA programming, the way AERA adds it
        // (session.cpp:1127). The metric is AERA's own 30000, which loses to
        // the WiFi link's default route the same way 601 does: dialing does
        // not take the traffic the WLAN was carrying.
        if let Some(router) = s.route4 {
            iface::add_default_route(&ifname, router, 30000).map_err(any)?;
        }
        // IPv6 is left alone: AERA's working dial configures IPv4 only
        // (session.cpp:1115-1130), and this path is being brought to its
        // exact parity 鈥?an extra address family on the link is one more
        // thing that differs from the sequence known to hold registration.
        if s.addr4.is_none() && s.addr6.is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the modem named no address"));
        }

        // AERA's Dns() (session.cpp:203-211) deletes any residual default
        // route through a carrier-down wlan0: its metric beats the cellular
        // one, so outbound traffic would ride a dead link and the replies
        // never come back 鈥?the same "UL works, DL=0" symptom.
        let wlan_carrier = std::fs::read_to_string("/sys/class/net/wlan0/carrier")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if wlan_carrier != "1" {
            let _ = std::process::Command::new("ip")
                .args(["route", "del", "default", "dev", "wlan0"])
                .output();
        }
        // The DNS the modem reports goes where the recovery's resolvers
        // look for a link's own: under [`skyward_sys::RUN`], which is where
        // the pages read `cellular-dns` from, and beside the WLAN's file
        // rather than over it. AERA also writes `/etc/resolv.conf`, and the
        // system's stub resolver reads that one, so both are written.
        let mut text = String::new();
        for ip in &s.dns {
            text.push_str(&ip.to_string());
            text.push('\n');
        }
        let _ = std::fs::create_dir_all(skyward_sys::RUN);
        let _ = std::fs::write(std::path::Path::new(skyward_sys::RUN).join("cellular-dns"), text.clone());
        // AERA writes the same DNS to /etc/resolv.conf (session.cpp Dns()).
        let mut resolv = String::new();
        for ip in &s.dns {
            resolv.push_str(&format!("nameserver {ip}\n"));
        }
        let _ = std::fs::write("/etc/resolv.conf", &resolv);
        // What the mobile data page reads when no provider holds the modem:
        // this call, whole, so the page can show it after this process ends.
        // The recovery's own status is judged by the interface and the route
        // still being there rather than by a pid, since this dial is one-shot.
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        let mut link = format!("boot={}\n", boot.trim());
        link.push_str(&format!("interface={ifname}\n"));
        if let Some(addr) = s.addr4 {
            link.push_str(&format!("address={addr}\n"));
        }
        if let Some(gateway) = s.route4 {
            link.push_str(&format!("gateway={gateway}\n"));
        }
        link.push_str(&format!("mtu={}\n", s.mtu));
        link.push_str(&format!("apn={apn}\n"));
        let dns = s.dns.iter().map(|ip| ip.to_string()).collect::<Vec<_>>().join(",");
        link.push_str(&format!("dns={dns}\n"));
        let _ = std::fs::write(std::path::Path::new(skyward_sys::RUN).join("cellular-link"), link);
        Ok(ifname)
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
    /// The frame size the call carries, as the modem said it.
    mtu: u32,
}

/// One of the modem's IPv4 fields: it carries the address as the u32 the
/// modem holds, little-endian, so the octet that comes first is the last of
/// the address. That is settled by the reply's own MTU field, which comes as
/// `dc050000` for 1500; read the other way it is 3,676,541,440. Read straight
/// across, the mask this call returns becomes 248.255.255.255 instead of
/// 255.255.255.248, and the address a public-looking one a carrier never
/// hands out.
fn field4(v: &[u8]) -> std::net::Ipv4Addr {
    std::net::Ipv4Addr::from(u32::from_le_bytes(v[..4].try_into().unwrap()))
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
        mtu: 1500,
    };
    for (t, v) in qmi::tlvs(body) {
        match t {
            // IPv4: four octets in the order the wire carries them. The
            // mask is 0x21, which the modem that supplies 0x1F is not.
            0x1E if v.len() >= 4 => s.addr4 = Some(field4(&v)),
            0x20 if v.len() >= 4 => s.route4 = Some(field4(&v)),
            0x21 if v.len() >= 4 => s.mask4 = Some(field4(&v)),
            0x1F if v.len() >= 4 && s.mask4.is_none() => s.mask4 = Some(field4(&v)),
            0x15 if v.len() >= 4 => s.dns.push(std::net::IpAddr::V4(field4(&v))),
            0x16 if v.len() >= 4 => s.dns.push(std::net::IpAddr::V4(field4(&v))),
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
            // The MTU the call carries, the same little-endian u32 the
            // address fields use.
            0x29 if v.len() >= 4 => {
                let mtu = u32::from_le_bytes(v[..4].try_into().expect("4 bytes"));
                if (576..=9000).contains(&mtu) {
                    s.mtu = mtu;
                }
            }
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

/// Name the modem's registration state from NAS's code for it.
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

/// Name a `QmiNasAttachState` byte: 1 is attached, 2 is detached.
fn attach_state(state: u8) -> String {
    match state {
        0x00 => "UNKNOWN".to_string(),
        0x01 => "ATTACHED".to_string(),
        0x02 => "DETACHED".to_string(),
        _ => format!("STATE_{state:#04x}"),
    }
}

/// Name the selected network byte of the serving-system TLV.
fn selected_network(network: u8) -> String {
    match network {
        0x00 => "UNKNOWN".to_string(),
        0x01 => "3GPP2".to_string(),
        0x02 => "3GPP".to_string(),
        _ => format!("NETWORK_{network:#04x}"),
    }
}

/// Name the radio interfaces the serving-system TLV lists.
fn radio_interfaces(list: &[u8]) -> String {
    if list.is_empty() {
        return "NONE".to_string();
    }
    list.iter().map(|r| radio_interface(*r)).collect::<Vec<_>>().join("+")
}

/// Name a `QmiNasRadioInterface` byte.
fn radio_interface(rat: u8) -> String {
    match rat {
        0x00 => "NONE".to_string(),
        0x01 => "CDMA_1X".to_string(),
        0x02 => "CDMA_1XEVDO".to_string(),
        0x03 => "AMPS".to_string(),
        0x04 => "GSM".to_string(),
        0x05 => "UMTS".to_string(),
        0x08 => "LTE".to_string(),
        0x09 => "TD_SCDMA".to_string(),
        0x0c => "5GNR".to_string(),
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
    // Which node and port each service lives on: the ports the modem
    // assigned this boot, so a stale port shows up right here.
    let ports = format!(
        "ports dms={}/{} nas={}/{} uim={}/{} wds={}/{}",
        modem.dms.node, modem.dms.port,
        modem.nas.node, modem.nas.port,
        modem.uim.node, modem.uim.port,
        modem.wds.node, modem.wds.port,
    );
    Ok(format!("sim={sim:?} {} {ports} raw={hex}", state_line(&modem)))
}

/// Report the fields the dial is gated on, without setting anything.
///
/// The one-shot answer to "why does the call refuse": the serving system's
/// registration, CS and PS attach states and the radio the modem camped on,
/// then the packet domain's own view of itself.
pub fn probe_attach() -> io::Result<String> {
    Ok(state_line(&Modem::open()?))
}

/// The serving system's fields and the packet domain's, on one line.
fn state_line(modem: &Modem) -> String {
    let serving = modem.registration().unwrap_or_else(|e| format!("refused: {e}"));
    // The serving state is the reference; the packet domain is the gate.
    let attach = modem
        .attach()
        .map(|a| format!("{}{}", if a.attached { "ATTACHED " } else { "DETACHED " }, a.detail))
        .unwrap_or_else(|e| format!("refused: {e}"));
    format!("{serving} ps={attach}")
}

/// The captured probe SETs the device tests left as their result.
///
/// Each was accepted by the modem and changed nothing about the packet
/// domain, so none of them belongs in the dial; they stay here to make those
/// tests repeatable.
const USIM_PROVISION: &str = "0102000001100e00010ca0000000871002ff86ff0389";
const SYSTEM_RAT_MODE: &str = "1d0800ffffffef00000000";
const CT_PLMN: &str = "010400cc010b001001000115010008";

/// Send one captured probe SET by name: `usim`, `rat` or `plmn`.
///
/// The names are the IDL's: 0x0033 is Set System Selection Preference, 0x0038
/// Change Provisioning Session, and 0x0044 carries no name in the published
/// NAS table, so the log says only what it is.
///
/// All three are SETs, and all three reconfigure services the mobile data
/// daemon holds when it is up 鈥?the same conflict the dial is refused for, so
/// the probes are refused on the same sign and in the same words.
pub fn probe(step: &str) -> io::Result<String> {
    // Said before the modem is opened, so nothing here is left half started.
    if daemon_present() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "the mobile data daemon owns the modem ({DAEMON_SOCKET} is there): use its socket commands instead of this probe, or stop it first"
            ),
        ));
    }
    let modem = Modem::open()?;
    match step {
        "usim" => captured(&modem.sock, modem.uim, 0x0038, USIM_PROVISION, "UIM ChangeProvisioningSession"),
        "rat" => captured(&modem.sock, modem.nas, 0x0033, SYSTEM_RAT_MODE, "NAS SetSystemSelectionPreference"),
        "plmn" => captured(&modem.sock, modem.nas, 0x0044, CT_PLMN, "NAS 0x0044 PLMN"),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("no probe named {other}: usim, rat or plmn"),
        )),
    }
}

/// Send one captured request and name what the modem answered.
fn captured(sock: &Socket, ep: Endpoint, msg_id: u16, payload: &str, what: &str) -> io::Result<String> {
    let bytes = hex::decode(payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{what}: {e}")))?;
    let mut c = Client::new(sock);
    let body = c.request(ep, msg_id, &bytes, REPLY).map_err(|e| wrap(e, what))?;
    Ok(if qmi::result_ok(&body) {
        format!("{what} {msg_id:#06x} {payload}: SUCCESS")
    } else {
        format!("{what} {msg_id:#06x} {payload}: QMI_ERR_{} body={}", qmi::error_code(&body), hex::encode(&body))
    })
}

/// The end reasons a WDS refusal carries, as the modem gave them.
///
/// Start Network Message (0x0020) says why in its own TLVs: 0x10 is the
/// call-end reason, one `guint16`, and 0x11 the verbose one, a reason type
/// then a signed reason. The modem leaves both out of the refusal this device
/// gives, and that absence is the finding, so it is named too.
fn call_reason(body: &[u8]) -> String {
    let tlv = |want: u8| qmi::tlvs(body).into_iter().find(|(t, _)| *t == want).map(|(_, v)| v);
    let (plain, verbose) = (tlv(0x10), tlv(0x11));
    if plain.is_none() && verbose.is_none() {
        return "no call-end reason (TLV 0x10 or 0x11)".to_string();
    }
    let plain = plain.map(|v| match v.len() {
        0 => "empty".to_string(),
        1 => format!("{:#06x}", v[0]),
        _ => format!("{:#06x}", u16::from_le_bytes([v[0], v[1]])),
    });
    format!(
        "call-end reason={} verbose={}",
        plain.unwrap_or_else(|| "none".to_string()),
        verbose.map(|v| hex::encode(&v)).unwrap_or_else(|| "none".to_string()),
    )
}

/// Name a refusal: the QMI error code the modem gave, plus its reply.
fn refused(what: &str, body: &[u8]) -> io::Error {
    let code = qmi::error_code(body);
    let hex: String = body.iter().take(96).map(|b| format!("{b:02x}")).collect();
    io::Error::other(format!("{what}: QMI_ERR_{code} body={hex}"))
}

/// Bring the data call up end to end: find the modem, mind the PIN, dial,
/// and give the interface its address.
///
/// `apn` is the carrier's, and has to be named here: this dial carries no APN
/// of its own, so an empty one would start a call on whatever profile the
/// modem happens to hold. `pin` is offered when the card asks for it
/// (鏂规3: the caller supplies it once and it is used for this session).
///
/// Where the mobile data daemon is up, nothing is dialed: it owns the modem
/// and the call, and this returns at once saying so.
pub fn connect(apn: &str, pin: Option<&str>) -> io::Result<String> {
    // The daemon owns the modem and the data call, so this dial is not the
    // recovery's to make beside it: both would take the same QMI services and
    // one link, and the daemon's is the one that carries the system's traffic.
    // When the provider is present, delegate to it: its dial is the verified
    // one (rx=5/5 on this device) and the recovery's own dial would take the
    // same QMI services a second time.
    if daemon_present() {
        let _ = skyward_sys::kmsg("cellular: AERA provider owns the modem; delegating the dial");
        crate::mobile::connect(apn, 1).map_err(|e| io::Error::other(e.to_string()))?;
        // The provider creates the link under its own name; report it.
        return Ok("rmnet_aera".to_string());
    }
    let (modem, ifname) = place_call(apn, pin)?;
    // SKYWARD_CELLULAR_HOLD=<secs> keeps this dial's modem alive after the
    // call stands, so a shell can ping while the QMI clients the call rides
    // on are still open; without it the clients close here and the call is
    // left to whatever the modem does with a client that has gone.
    let secs = std::env::var("SKYWARD_CELLULAR_HOLD")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(0);
    if secs > 0 {
        hold(modem, secs);
    }
    Ok(ifname)
}

/// Place the data call and hold the modem it rides on: everything [`connect`]
/// does short of letting go, returned so the caller can keep the QMI clients
/// the call stands on 鈥?the pages' own dial holds them for the life of the
/// recovery, the way AERA's daemon holds its (session.cpp:605-608).
///
/// Fails where the provider holds the modem: two dials on one modem cannot
/// stand, and the provider's is the one already up.
pub fn place_call(apn: &str, pin: Option<&str>) -> io::Result<(Modem, String)> {
    if daemon_present() {
        return Err(io::Error::other("the AERA provider holds the modem"));
    }
    // The APN belongs to the inserted card, so an empty one is asked of the
    // modem 鈥?its default settings first, then the profile store 鈥?instead of
    // being pinned here.
    let modem = Modem::open_wait(Duration::from_secs(25))?;
    let apn = if apn.is_empty() {
        modem.resolve_apn()?
    } else {
        apn.to_string()
    };

    // The modem sits in mode 5 after its bring-up: it will not register and it
    // will not read the card until it is driven ONLINE, so that comes first,
    // then the system's own pre-dial sequence is replayed 鈥?the SIM
    // application, the ARM handshake and the data path it needs.
    match modem.set_online() {
        Ok(_) => {
            let _ = skyward_sys::kmsg("cellular: modem set ONLINE");
        }
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("cellular: set ONLINE refused: {e:#}"));
            let msg = e.to_string();
            // EAGAIN/timeout: already online or attach in flight 鈥?continue.
            // QMI error codes (0x鈥? on the other hand are real refusals.
            if !msg.contains("Try again") && !msg.contains("error 11") && !msg.contains("0x") {
                return Err(e);
            }
        }
    }
    // The pre-dial bring-up replays the system RIL's own QMI: without it
    // the modem's QMI services never register. The early WDS 0x00a2 and
    // the dual subscription binds are left out 鈥?the dial below does its
    // own bind, and those extra messages leave the modem's mux/endpoint
    // state in a shape AERA's dial never produces.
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

    // The subscription bind names the PLMN and the IMSI NAS registers with.
    // AERA binds before it waits for registration (session.cpp:785); without
    // that bind NAS has no subscription to select a network for, so the modem
    // searches forever 鈥?`SEARCHING` with `radio=NONE` no matter how long the
    // wait, and the call that follows carries no bearer. The dial binds again
    // for the data path itself; this one is for the network.
    match modem.bind_subscription(1) {
        Ok(()) => {
            let _ = skyward_sys::kmsg("cellular: subscription bound; waiting for the network");
        }
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("cellular: subscription bind before registration: {e}"));
        }
    }

    // Wait for REGISTERED before dialing 鈥?WDS returns QMI_ERR_70 while the
    // serving system is still SEARCHING or NOT_REGISTERED. The CS state is
    // only the reference; the dial needs the packet data domain, which is a
    // separate field of the modem's system info.
    let _ = modem.registration(); // best-effort warm-up
    // Two budgets with a re-bind between them, the cadence AERA uses
    // (session.cpp:793-836): re-naming the subscription is the only step that
    // restarts network selection without tearing the modem down.
    let mut registered = false;
    for round in 0..2 {
        if round > 0 {
            match modem.bind_subscription(1) {
                Ok(()) => {
                    let _ = skyward_sys::kmsg("cellular: re-binding the subscription");
                }
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: subscription re-bind: {e}"));
                }
            }
        }
        match modem.wait_registered(Duration::from_secs(15)) {
            Ok(s) => {
                let _ = skyward_sys::kmsg(&format!("cellular: {s}"));
                registered = true;
                break;
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("cellular: {e} (round {}/2)", round + 1));
            }
        }
    }
    if !registered {
        // The modem does not re-register after a teardown; leaving ONLINE
        // and coming back restarts the network selection. Poll one more
        // budget, then dial anyway 鈥?a refusal names its own reason.
        let _ = skyward_sys::kmsg("cellular: cycling the modem's operating mode");
        match modem.cycle_operating_mode() {
            Ok(()) => match modem.wait_registered(Duration::from_secs(15)) {
                Ok(s) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: {s} after the mode cycle"));
                    registered = true;
                }
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("cellular: {e}; attempting dial anyway"));
                }
            },
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("cellular: {e}; attempting dial anyway"));
            }
        }
    }
    let _ = skyward_sys::kmsg(&format!(
        "cellular: network {}",
        if registered { "registered" } else { "still searching" }
    ));
    match modem.wait_attached(Duration::from_secs(15)) {
        Ok(a) => {
            let _ = skyward_sys::kmsg(&format!("cellular: PS attached ({})", a.detail));
        }
        Err(e) => {
            // The dial is still tried: its own refusal is the diagnostic.
            let _ = skyward_sys::kmsg(&format!("cellular: {e}; attempting dial anyway"));
        }
    }

    let _ = skyward_sys::kmsg(&format!("cellular: dialing the {apn} call"));
    let _ = modem.dial(&apn, sim)?;
    let ifname = modem.address(&apn)?;
    let _ = skyward_sys::kmsg(&format!("cellular: dialed, interface {ifname}"));
    Ok((modem, ifname))
}

/// Hold a dialled call's modem open for `secs`, logging registration and the
/// packet-service state as they stand 鈥?`u64::MAX` holds it for the life of
/// the process, which is how the pages' own dial keeps the call up: AERA's
/// daemon holds its NAS/WDS clients the same way, and its own comment says
/// the NAS client's binding is what keeps the modem registered
/// (session.cpp:605-608).
///
/// Every change is logged, and so is each of the first 40 polls and every
/// 30th after them: a test script reads the poll lines to time a window, and
/// a hold that runs for ever must not flood the kernel log with the state
/// staying the same.
pub fn hold(modem: Modem, secs: u64) {
    let forever = secs == u64::MAX;
    let epoch = HOLD_GEN.load(Ordering::SeqCst);
    HOLD_ACTIVE.store(true, Ordering::SeqCst);
    let until = (!forever).then(|| Instant::now() + Duration::from_secs(secs));
    let mut polls = 0u32;
    let mut last = String::new();
    loop {
        if HOLD_GEN.load(Ordering::SeqCst) != epoch {
            let _ = skyward_sys::kmsg("cellular: HOLD released so a new call can take the modem");
            break;
        }
        if until.is_some_and(|deadline| Instant::now() >= deadline) {
            break;
        }
        polls = polls.saturating_add(1);
        let reg = modem.registration().unwrap_or_else(|e| format!("refused: {e}"));
        let packet = {
            let mut c = Client::new(&modem.sock);
            match c.request(modem.wds, 0x0022, &[], REPLY) {
                Ok(body) if qmi::result_ok(&body) => {
                    let state = qmi::tlvs(&body)
                        .into_iter()
                        .find(|(t, _)| *t == 0x01)
                        .and_then(|(_, v)| v.first().copied());
                    format!("{state:?}")
                }
                Ok(body) => format!("0x22 refused {}", hex::encode(&body)),
                Err(e) => format!("0x22 {e}"),
            }
        };
        let line = format!("{reg} | packet={packet}");
        if line != last || polls <= 40 || polls.is_multiple_of(30) {
            let said = format!("cellular: HOLD poll {polls}: {line}");
            eprintln!("{said}");
            let _ = skyward_sys::kmsg(&said);
            last = line;
        }
        // The signal the status bar draws its fan from, sampled the way
        // AERA's SignalSample reads it (session.cpp:309-328): one read of
        // NAS GetSignalInfo every fifteenth poll, written into the link file
        // the pages read, since this thread is the one that holds the modem.
        if polls.is_multiple_of(15)
            && let Some((rat, dbm, bars)) = modem.signal_sample()
        {
            write_signal(&rat, dbm, bars);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if HOLD_GEN.load(Ordering::SeqCst) == epoch {
        HOLD_ACTIVE.store(false, Ordering::SeqCst);
    }
    let _ = skyward_sys::kmsg(&format!("cellular: HOLD ended after {secs}s ({polls} polls)"));
}

/// The signal as one sample names it: the technology the level was measured
/// on, the level in dBm, and the four steps the pages draw 鈥?none where the
/// modem measured nothing in range.
///
/// NAS GetSignalInfo (0x4f) carries one TLV per RAT and the modem fills
/// whichever it measured: LTE's strength is the i16 at offset 2 of TLV 0x14,
/// WCDMA and GSM the i8 at the start of 0x13 and 0x12. A value outside
/// -160..-20 dBm is not a measurement, so each falls through to the next 鈥?
/// the same chain AERA reads (session.cpp:309-328), without its NR branch,
/// which needs the system-info pair this sample does not take.
impl Modem {
    fn signal_sample(&self) -> Option<(String, i32, i32)> {
        let mut c = Client::new(&self.sock);
        let body = c.request(self.nas, 0x004f, &[], REPLY).ok()?;
        if !qmi::result_ok(&body) {
            return None;
        }
        let tlv = |tag: u8| qmi::tlvs(&body).into_iter().find(|(t, _)| *t == tag).map(|(_, v)| v);
        let measured = |value: i32| (-160..=-20).contains(&value);
        let lte = tlv(0x14).and_then(|v| (v.len() >= 4).then(|| i16::from_le_bytes([v[2], v[3]]) as i32));
        let wcdma = tlv(0x13).and_then(|v| (!v.is_empty()).then(|| i8::from_le_bytes([v[0]]) as i32));
        let gsm = tlv(0x12).and_then(|v| (!v.is_empty()).then(|| i8::from_le_bytes([v[0]]) as i32));
        // An active measurement first, then the LTE anchor, then 3G, then 2G:
        // a TLV absent or holding a sentinel falls through to the next, the
        // way AERA's sample reads it (session.cpp:313-320).
        let (rat, dbm) = match [lte, wcdma, gsm] {
            [Some(v), _, _] if measured(v) => ("4G", v),
            [_, Some(v), _] if measured(v) => ("3G", v),
            [_, _, Some(v)] if measured(v) => ("2G", v),
            _ => return None,
        };
        let rsrp = rat == "4G" || rat == "5G";
        let bars = if rsrp {
            match dbm {
                d if d >= -95 => 4,
                d if d >= -105 => 3,
                d if d >= -115 => 2,
                d if d >= -125 => 1,
                _ => 0,
            }
        } else {
            match dbm {
                d if d >= -75 => 4,
                d if d >= -85 => 3,
                d if d >= -95 => 2,
                d if d >= -105 => 1,
                _ => 0,
            }
        };
        Some((rat.to_string(), dbm, bars))
    }
}

/// Put the sample just taken into the link file the pages read, replacing
/// what an earlier one left: the file is this dial's own, written once when
/// the call stands and touched here only by the hold that owns the modem.
fn write_signal(rat: &str, dbm: i32, bars: i32) {
    let path = std::path::Path::new(skyward_sys::RUN).join("cellular-link");
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let mut kept: Vec<String> = text
        .lines()
        .filter(|line| !line.starts_with("bars=") && !line.starts_with("dbm=") && !line.starts_with("rat="))
        .map(str::to_string)
        .collect();
    kept.push(format!("bars={bars}"));
    kept.push(format!("dbm={dbm}"));
    kept.push(format!("rat={rat}"));
    let _ = std::fs::write(&path, format!("{}\n", kept.join("\n")));
}
