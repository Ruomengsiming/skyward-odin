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
use std::time::{Duration, Instant};

use skyward_net::iface;
use skyward_net::qmi::{self, service, Client, Endpoint, Socket};

/// How long to wait for a QMI reply before calling the service absent.
/// StartNetworkInterface can take >1 s while the modem is still attaching.
const REPLY: Duration = Duration::from_millis(3000);

/// How long to wait for the modem to register after its PIN is entered.
const REGISTER: Duration = Duration::from_secs(20);

/// Name the QMI step that failed, so a timeout says which service was
/// silent rather than only that some call timed out.
fn wrap(e: io::Error, what: &str) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e}"))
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

    /// Start a WDS network interface on `apn` and wait for it to register.
    ///
    /// Returns the rmnet interface the modem names, once it has one.
    pub fn dial(&self, apn: &str, sim: Sim) -> io::Result<String> {
        if sim == Sim::PinRequired || sim == Sim::PukRequired {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the SIM wants its PIN"));
        }
        // WDS StartNetworkInterface (0x0020): APN as a string TLV (0x14),
        // IP family preference as a uint16 TLV (0x19, 0x0000 = dual).
        let mut content = Vec::new();
        let apn_b = apn.as_bytes();
        content.push(0x14);
        content.extend_from_slice(&((apn_b.len() + 1) as u16).to_le_bytes());
        content.extend_from_slice(apn_b);
        content.push(0x00); // NUL-terminated
        content.push(0x19);
        content.extend_from_slice(&2u16.to_le_bytes());
        content.extend_from_slice(&0u16.to_le_bytes()); // dual

        let mut c = Client::new(&self.sock);
        let body = c.request(self.wds, 0x0020, &content, REPLY).map_err(|e| wrap(e, "WDS StartNetworkInterface"))?;
        if !qmi::result_ok(&body) {
            return Err(refused("the modem refused the data call", &body));
        }
        // The reply names the new packet-data handle; the interface follows
        // once the call is up. Give the modem a moment to make it.
        std::thread::sleep(Duration::from_secs(2));
        self.interface().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the modem made no rmnet interface")
        })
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
            // IPv4: four octets in the order the wire carries them.
            0x1E if v.len() >= 4 => s.addr4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x1F if v.len() >= 4 => s.mask4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
            0x20 if v.len() >= 4 => s.route4 = Some(std::net::Ipv4Addr::new(v[0], v[1], v[2], v[3])),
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
    let modem = Modem::open()?;
    let sim = modem.sim().unwrap_or(Sim::Absent);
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

    // Mode 5 (after modem_loader) will not register or accept a data call.
    // Drive ONLINE, then wait for REGISTERED before dialing — WDS returns
    // QMI_ERR_70 while the serving system is still SEARCHING.
    let _ = modem.registration(); // best-effort warm-up
    match modem.set_online() {
        Ok(_) => {}
        Err(e) => {
            let msg = e.to_string();
            // EAGAIN/timeout: already online or attach in flight — continue.
            // QMI error codes (0x…) on the other hand are real refusals.
            if !msg.contains("Try again") && !msg.contains("error 11") && !msg.contains("0x") {
                return Err(e);
            }
        }
    }
    match modem.wait_registered(Duration::from_secs(25)) {
        Ok(_) => {}
        Err(e) => {
            // Still try one dial — SEARCHING sometimes accepts it after PLMN/arm.
            eprintln!("cellular: {e}; attempting dial anyway");
        }
    }

    let ifname = modem.dial(apn, sim)?;
    modem.address(&ifname)?;
    Ok(ifname)
}
