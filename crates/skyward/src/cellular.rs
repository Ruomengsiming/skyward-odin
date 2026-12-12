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
const REPLY: Duration = Duration::from_millis(800);

/// How long to wait for the modem to register after its PIN is entered.
const REGISTER: Duration = Duration::from_secs(20);

/// Name the QMI step that failed, so a timeout says which service was
/// silent rather than only that some call timed out.
fn wrap(e: io::Error, what: &str) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e}"))
}

/// The modem, once its QRTR node is known.
pub struct Modem {
    sock: Socket,
    node: u32,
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
    /// Open the QRTR socket and find the modem's node by probing.
    pub fn open() -> io::Result<Self> {
        let sock = Socket::open()?;
        let node = qmi::find_modem(&sock)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no modem on the QRTR bus"))?;
        Ok(Self { sock, node })
    }

    fn endpoint(&self, port: u32) -> Endpoint {
        Endpoint { node: self.node, port }
    }

    /// Ask the modem's UIM service what the card needs.
    pub fn sim(&self) -> io::Result<Sim> {
        let mut c = Client::new(&self.sock, service::UIM);
        let body = c.request(self.endpoint(service::UIM as u32), 0x0010, &[], REPLY).map_err(|e| wrap(e, "UIM GetSIMStatus"))?;
        // GetSIMStatus carries the card state as a TLV; absent/ready/pin/puk
        // are the values that matter here.
        for (t, v) in qmi::tlvs(&body) {
            if t == 0x10 && !v.is_empty() {
                return Ok(match v[0] {
                    0 | 1 => Sim::Ready,       // ABSENT handled below
                    2 | 3 => Sim::PinRequired, // PIN1/PUK1 required
                    4 | 5 => Sim::PukRequired,
                    _ => Sim::Absent,
                });
            }
        }
        // No state TLV: treat a successful result as ready.
        Ok(if qmi::result_ok(&body) { Sim::Ready } else { Sim::Absent })
    }

    /// Enter the SIM's PIN so the card will serve the network.
    pub fn enter_pin(&self, pin: &str) -> io::Result<()> {
        // The PIN is four to eight decimal digits, sent as its ASCII bytes
        // inside a QMI_UIM_PIN (0x01) TLV: slot(1) pin_len(1) pin(8).
        let mut content = Vec::with_capacity(10);
        content.push(0x01); // TLV: PIN
        let bytes = pin.as_bytes();
        let len = (2 + bytes.len()) as u16;
        content.extend_from_slice(&len.to_be_bytes());
        content.push(0x00); // slot 1 (the first card)
        content.push(bytes.len() as u8);
        content.extend_from_slice(bytes);

        let mut c = Client::new(&self.sock, service::UIM);
        let body = c.request(self.endpoint(service::UIM as u32), 0x0011, &content, REPLY).map_err(|e| wrap(e, "UIM EnterPIN"))?;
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
        // IP family preference as a byte TLV (0x19, 0x04 = IPv4).
        let mut content = Vec::new();
        let apn_b = apn.as_bytes();
        content.push(0x14);
        content.extend_from_slice(&((apn_b.len() + 1) as u16).to_be_bytes());
        content.extend_from_slice(apn_b);
        content.push(0x00); // NUL-terminated
        content.push(0x19);
        content.extend_from_slice(&1u16.to_be_bytes());
        content.push(0x04); // IPv4

        let mut c = Client::new(&self.sock, service::WDS);
        let body = c.request(self.endpoint(service::WDS as u32), 0x0020, &content, REPLY).map_err(|e| wrap(e, "WDS StartNetworkInterface"))?;
        if !qmi::result_ok(&body) {
            return Err(io::Error::new(io::ErrorKind::Other, "the modem refused the data call"));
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
    pub fn address(&self, ifname: &str) -> io::Result<()> {
        // WDS GetCurrentSettings (0x002D) returns the address, mask, gateway
        // and DNS the modem assigned; IPv4 only for now.
        let mut c = Client::new(&self.sock, service::WDS);
        let mut content = Vec::new();
        content.push(0x10); // TLV: request mask — address + gateway + DNS
        content.extend_from_slice(&4u16.to_be_bytes());
        content.push(0x00); // IPv4
        let body = c.request(self.endpoint(service::WDS as u32), 0x002D, &content, REPLY).map_err(|e| wrap(e, "WDS GetCurrentSettings"))?;
        if !qmi::result_ok(&body) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no settings from the modem"));
        }
        let (addr, mask, router, dns) = parse_ipv4(&body)?;
        let bad = |e: std::net::AddrParseError| io::Error::new(io::ErrorKind::InvalidData, e.to_string());
        let addr: std::net::Ipv4Addr = addr.parse().map_err(bad)?;
        let mask: std::net::Ipv4Addr = mask.parse().map_err(bad)?;
        let router: std::net::Ipv4Addr = router.parse().map_err(bad)?;
        let any = |e: anyhow::Error| io::Error::new(io::ErrorKind::Other, e.to_string());
        iface::set_up(ifname, true).map_err(any)?;
        iface::configure(ifname, addr, mask, Some(router)).map_err(any)?;
        // The DNS the modem reports goes where the rest of the recovery's
        // resolvers look for it.
        let _ = std::fs::write("/run/wlan-dns", format!("{dns}\n"));
        Ok(())
    }
}

/// Pull the IPv4 address, mask, gateway and DNS out of a WDS settings reply.
fn parse_ipv4(body: &[u8]) -> io::Result<(String, String, String, String)> {
    let mut addr = None;
    let mut mask = None;
    let mut router = None;
    let mut dns = None;
    for (t, v) in qmi::tlvs(body) {
        // Each IPv4 field is four bytes, big-endian.
        let ip = |b: &[u8]| {
            if b.len() >= 4 {
                Some(format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]))
            } else {
                None
            }
        };
        match t {
            0x1E => addr = ip(&v),        // IPv4 address
            0x1F => mask = ip(&v),        // IPv4 subnet mask
            0x20 => router = ip(&v),      // IPv4 gateway
            0x15 => dns = ip(&v),         // IPv4 primary DNS
            _ => {}
        }
    }
    let need = |x: Option<String>, what: &str| {
        x.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, what))
    };
    Ok((
        need(addr, "no address")?,
        need(mask, "no mask")?,
        need(router, "no gateway")?,
        need(dns, "no dns")?,
    ))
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

    let ifname = modem.dial(apn, sim)?;
    modem.address(&ifname)?;
    Ok(ifname)
}
