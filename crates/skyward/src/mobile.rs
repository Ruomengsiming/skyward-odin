//! Mobile data as the provider outside the recovery keeps it: the status file
//! it writes and the socket it takes commands over.
//!
//! Where no provider holds the modem, the recovery's own dial is the one that
//! made the call, and its status is read from what that dial left: the link
//! file it writes beside the DNS, judged live by the interface and the route
//! still being there rather than by a process, since that dial is one-shot.

use anyhow::{Context, Result, anyhow};
use skyward_ui::app::{Cellular, Link};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::time::Duration;

/// The socket the provider listens on, which only root is let talk to it.
const SOCKET: &str = "/dev/socket/aera-cellular";

/// The status the provider keeps, written whole and put in place of the one
/// before it, so that a reader never sees half of one.
const STATUS: &str = "/tmp/aera-cellular/status.json";

/// The call the recovery's own dial left, written whole the same way: what
/// the mobile data page reads where no provider holds the modem.
const LINK: &str = "/skyward/run/cellular-link";

/// The sign that a dial of the recovery's own is under way: written while
/// the call is being placed and taken away when it stands or fails, so the
/// pages can show the call starting the way they show the provider's.
const DIALING: &str = "/skyward/run/cellular-dialing";

/// Where the modem subsystem keeps the radio's own state.
const MODEM: &str = "/sys/bus/msm_subsys/devices/subsys8/state";

/// How long a command waits to be answered. All four the provider takes are
/// answered at once; the one that waits for the modem to stop holds its caller
/// for up to a minute and is never sent from here.
const ANSWER: Duration = Duration::from_millis(500);

/// The provider's status, as its file holds it: none where the file is not
/// there, where it is not one this build reads, or where the provider that
/// wrote it is no longer the one running now.
///
/// Where no provider holds the modem, the recovery's own dial's status takes
/// its place: the link it wrote, still live. A provider that is merely not
/// up yet is waited on rather than answered for, since it owns the modem and
/// its file is the only truth while it runs.
pub fn status() -> Option<Cellular> {
    if let Ok(text) = std::fs::read_to_string(STATUS)
        && let Some(mut status) = skyward_ui::app::cellular_status(&text)
    {
        status.modem = radio();
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        let alive = Path::new(&format!("/proc/{}", status.pid)).exists();
        if status.running(boot.trim(), alive) {
            return Some(status);
        }
    }
    // The socket existing means the provider owns the modem, up or not: its
    // file is the truth to wait for, and a status of the recovery's own dial
    // beside it would be a second voice of the same modem.
    if crate::cellular::daemon_present() {
        return None;
    }
    own_status()
}

/// The call the recovery's own dial left, as its link file holds it, live
/// where the interface and the default route through it are still there.
///
/// None where the modem subsystem cannot be read, which is a phone no dial
/// runs on and a page there would have nothing behind it.
fn own_status() -> Option<Cellular> {
    let modem = radio()?;
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    let boot = boot.trim().to_string();
    let text = std::fs::read_to_string(LINK).unwrap_or_default();
    let field = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .map(str::to_string)
    };
    let same_boot = field("boot").is_some_and(|seen| seen == boot);
    let interface = same_boot.then(|| field("interface")).flatten();
    let present = interface.as_deref().is_some_and(|name| Path::new(&format!("/sys/class/net/{name}")).exists());
    let interface = present.then_some(interface).flatten();
    let routed = interface.as_deref().is_some_and(|name| {
        std::fs::read_to_string("/proc/net/route")
            .map(|table| {
                table.lines().skip(1).any(|line| {
                    let mut fields = line.split_whitespace();
                    fields.next() == Some(name) && fields.next() == Some("00000000")
                })
            })
            .unwrap_or(false)
    });
    let connected = interface.is_some() && routed;
    let dns = field("dns")
        .unwrap_or_default()
        .split(',')
        .filter(|server| !server.is_empty())
        .map(str::to_string)
        .collect();
    let apn = field("apn").unwrap_or_default();
    let dialling = Path::new(DIALING).exists();
    let bars = field("bars").and_then(|bars| bars.parse::<i32>().ok());
    let dbm = field("dbm").and_then(|dbm| dbm.parse::<i32>().ok());
    let technology = field("rat").unwrap_or_default();
    let link = present.then(|| Link {
        address: field("address").unwrap_or_default(),
        gateway: field("gateway").unwrap_or_default(),
        dns,
        mtu: field("mtu").and_then(|mtu| mtu.parse().ok()),
        interface: interface.clone().unwrap_or_default(),
        apn: apn.clone(),
    });
    Some(Cellular {
        available: true,
        enabled: connected || dialling,
        connected,
        state: if connected {
            "connected".to_string()
        } else if dialling {
            "initializing".to_string()
        } else {
            "off".to_string()
        },
        message: String::new(),
        modem: Some(modem),
        bars,
        dbm,
        technology,
        link,
        boot_id: boot,
        pid: 0,
        apn: apn.clone(),
        effective_apn: apn,
        apn_source: String::new(),
        subscription: 1,
        ..Cellular::default()
    })
}

/// Sign that a dial of the recovery's own is under way, so the pages show
/// the call starting rather than standing still off.
pub fn mark_dialling() {
    let _ = std::fs::write(DIALING, "1\n");
}

/// Take the sign away: the call stands, failed, or was ended.
pub fn clear_dialling() {
    let _ = std::fs::remove_file(DIALING);
}

/// Whether the link the recovery's own dial left still carries traffic: one
/// real ping out and back, the same question `net_verify` asks. The carrier's
/// gateway never answers ICMP here, so the public resolver is the target —
/// the link is alive when it replies.
pub fn link_alive() -> bool {
    std::process::Command::new("toybox")
        .args(["ping", "-c", "1", "-W", "2", "223.5.5.5"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// End the call the recovery's own dial made as the pages show it: its link
/// goes down, and the routes through it with it. The modem's bearer is left
/// as it stands — the thread that dialled still holds the clients — so a
/// later switch brings the link back with [`resume_own`] rather than dialling
/// a second call.
pub fn disconnect_own() -> Result<()> {
    let interface = own_interface().context("the recovery dialled no call to end")?;
    skyward_net::iface::set_up(&interface, false).context("take the data link down")?;
    Ok(())
}

/// Whether the recovery's own dial left a link to bring back: its file is
/// there and the interface it named still exists. The default route is not
/// asked for — taking the link down takes the route with it, which is what
/// [`resume_own`] puts back.
pub fn link_exists() -> bool {
    own_interface().is_some_and(|interface| Path::new(&format!("/sys/class/net/{interface}")).exists())
}

/// Bring the recovery's own link back up: the interface, and the default
/// route through it that taking the link down took with it. The call itself
/// was never ended — its modem is still held — so the traffic stands again
/// with the route.
pub fn resume_own() -> Result<()> {
    let text = std::fs::read_to_string(LINK).unwrap_or_default();
    let field = |key: &str| text.lines().find_map(|line| line.strip_prefix(&format!("{key}="))).map(str::to_string);
    let interface = field("interface").context("the recovery dialled no call to resume")?;
    let gateway: std::net::Ipv4Addr = field("gateway")
        .context("the call the recovery dialled named no gateway")?
        .parse()
        .map_err(|e| anyhow!("the gateway the call was given is not one: {e}"))?;
    skyward_net::iface::set_up(&interface, true).context("bring the data link up")?;
    skyward_net::iface::add_default_route(&interface, gateway, 30000).context("put the default route back")?;
    Ok(())
}

/// The interface the recovery's own dial named, from its link file: none
/// where no dial has written one.
fn own_interface() -> Option<String> {
    std::fs::read_to_string(LINK)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("interface="))
        .map(str::to_string)
}

/// The name servers the provider reports for the data call it keeps up, each
/// once and in the order it names them: none where it holds no call, and none
/// where the status file is not one this build trusts.
///
/// This is where the data call's servers are on this phone. The provider
/// writes `/etc/resolv.conf` and this status file, and no `cellular-dns`: the
/// file beside the WLAN's is left by the recovery's own dial, which the
/// provider's call replaces, so a list built from the files alone has no
/// server at all while the provider holds the modem.
pub fn dns() -> Vec<std::net::Ipv4Addr> {
    let Some(link) = status().and_then(|status| status.link) else { return Vec::new() };
    link.dns.iter().filter_map(|server| server.parse().ok()).collect()
}

/// The modem subsystem's own state, as its file writes it: none where it
/// cannot be read.
fn radio() -> Option<String> {
    let state = std::fs::read_to_string(MODEM).ok()?;
    let state = state.trim();
    (!state.is_empty()).then(|| state.to_string())
}

/// Ask the provider for a data call on `apn` and on the subscription given.
///
/// An empty `apn` names none, which is the ordinary case: the APN follows the
/// SIM, and the provider asks the modem for its own default settings and dials
/// what it answers. The provider lets an empty name through, since its test is
/// of the characters the name holds and an empty one holds none to fail.
pub fn connect(apn: &str, subscription: u8) -> Result<()> {
    ask(&format!(r#"connect {{"apn":{},"subscription":{subscription}}}"#, quoted(apn)))
}

/// Ask the provider to end the data call. The call ends behind the answer,
/// which is what the page then shows; the provider's own command that waits
/// for it to end is not the one sent, since it holds its caller for a minute.
pub fn disconnect_async() -> Result<()> {
    ask("disconnect-async")
}

/// Give the provider the PIN its SIM waits for, with the request it is waiting
/// on and the SIM it was asked of: it turns down a PIN without either.
pub fn verify_pin(pin: &str, request: &str, id: &str) -> Result<()> {
    ask(&format!(r#"verify-pin {{"pin":{},"request":{},"id":{}}}"#, quoted(pin), quoted(request), quoted(id)))
}

/// Send `command` and hold what the provider answers: `OK` where it did as it
/// was asked, and its own words where it would not.
fn ask(command: &str) -> Result<()> {
    let reply = request(command).context("the mobile data provider did not answer")?;
    match reply.as_str() {
        "OK" => Ok(()),
        why => Err(anyhow!("{why}")),
    }
}

/// Send `command` as one message over the provider's socket, and hold the one
/// message it answers with, waiting no longer than [`ANSWER`].
fn request(command: &str) -> io::Result<String> {
    let socket = socket()?;
    connect_to(&socket)?;
    let fd = socket.as_raw_fd();
    let sent = unsafe { libc::send(fd, command.as_ptr().cast(), command.len(), libc::MSG_NOSIGNAL) };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    if sent as usize != command.len() {
        return Err(io::Error::from(io::ErrorKind::WriteZero));
    }
    let mut polls = [libc::pollfd { fd, events: libc::POLLIN, revents: 0 }];
    let ready = unsafe { libc::poll(polls.as_mut_ptr(), 1, ANSWER.as_millis() as i32) };
    match ready {
        0 => return Err(io::Error::from(io::ErrorKind::TimedOut)),
        n if n < 0 => return Err(io::Error::last_os_error()),
        _ => {}
    }
    let mut answer = [0u8; 1024];
    let read = unsafe { libc::recv(fd, answer.as_mut_ptr().cast(), answer.len(), 0) };
    if read < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf8_lossy(&answer[..read as usize]).into_owned())
}

fn socket() -> io::Result<OwnedFd> {
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn connect_to(socket: &OwnedFd) -> io::Result<()> {
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let path = SOCKET.as_bytes();
    if path.len() >= address.sun_path.len() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    for (slot, byte) in address.sun_path.iter_mut().zip(path) {
        *slot = *byte as libc::c_char;
    }
    let size = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    let done = unsafe { libc::connect(socket.as_raw_fd(), (&address as *const libc::sockaddr_un).cast(), size) };
    match done {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// `text` as the provider reads it, which parses these commands as JSON: what
/// it sends back is text of its own, and what it is sent may hold a SIM's
/// identity, which is the modem's to name and not the pages'.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
