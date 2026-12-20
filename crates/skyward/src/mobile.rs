//! Mobile data as the provider outside the recovery keeps it: the status file
//! it writes and the socket it takes commands over.
//!
//! The provider owns the modem. Nothing here opens it, and nothing here reads
//! its state except through what the provider writes: the recovery's own dial
//! would take the same services a second time, which the provider turns down
//! as it starts.

use anyhow::{Context, Result, anyhow};
use skyward_ui::app::Cellular;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::time::Duration;

/// The socket the provider listens on, which only root is let talk to it.
const SOCKET: &str = "/dev/socket/aera-cellular";

/// The status the provider keeps, written whole and put in place of the one
/// before it, so that a reader never sees half of one.
const STATUS: &str = "/tmp/aera-cellular/status.json";

/// Where the modem subsystem keeps the radio's own state.
const MODEM: &str = "/sys/bus/msm_subsys/devices/subsys8/state";

/// How long a command waits to be answered. All four the provider takes are
/// answered at once; the one that waits for the modem to stop holds its caller
/// for up to a minute and is never sent from here.
const ANSWER: Duration = Duration::from_millis(500);

/// The provider's status, as its file holds it: none where the file is not
/// there, where it is not one this build reads, or where the provider that
/// wrote it is no longer the one running now.
pub fn status() -> Option<Cellular> {
    let text = std::fs::read_to_string(STATUS).ok()?;
    let mut status = skyward_ui::app::cellular_status(&text)?;
    status.modem = radio();
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    let alive = Path::new(&format!("/proc/{}", status.pid)).exists();
    status.running(boot.trim(), alive).then_some(status)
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
