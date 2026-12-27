//! QMI over QRTR: the transport and framing the cellular dial needs.
//!
//! The modem's QMI services live on a QRTR node (found by probing); this
//! module opens an `AF_QIPCRTR` socket, frames QMI requests, and waits for
//! the matching reply. It is interface-agnostic: the caller decides which
//! service and message to use.
//!
//! Verified on odin in recovery: the socket opens, node 5 answers DMS and
//! NAS, and the QMI framing round-trips (tx_id echoed in the reply).

use std::io;
use std::time::{Duration, Instant};

use libc::{c_int, sockaddr, sockaddr_storage, socket, SOCK_DGRAM};

/// `AF_QIPCRTR` is not in every libc crate version. Android's bionic
/// header (`sys/socket.h`) carries it as 42 — 43 is `AF_SMC` — and that
/// is the number the kernel here wants.
const AF_QIPCRTR: c_int = 42;

/// QMI service ids the dial path uses.
///
/// These name the service, not the port: the modem assigns a port per
/// service instance, and the port changes with every subsystem restart, so
/// the caller must look the port up (via [`discover`]) rather than assume
/// the service sits on the port its id names.
pub mod service {
    pub const CTL: u16 = 0x00;
    pub const WDS: u16 = 0x01;
    pub const DMS: u16 = 0x02;
    pub const NAS: u16 = 0x03;
    pub const UIM: u16 = 0x0b;
    pub const WDA: u16 = 0x1a;
    pub const DPM: u16 = 0x2f;
}

/// The QRTR nameserver listens here, not on port 0.
const QRTR_PORT_CTRL: u32 = 0xffff_fffe;
/// Ask the nameserver which node and port host a service.
const QRTR_TYPE_NEW_LOOKUP: u32 = 10;
/// The nameserver's answer to a lookup: a new-server record.
const QRTR_TYPE_NEW_SERVER: u32 = 4;
/// One nameserver build numbers the same record differently.
const QRTR_NS_CMD_NEW_SERVER: u32 = 3;

/// A QRTR endpoint: one node id plus one port (a QMI service).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub node: u32,
    pub port: u32,
}

/// A resolved QMI service: which node and port host it.
#[derive(Debug, Clone, Copy)]
pub struct Service {
    pub service: u16,
    pub ep: Endpoint,
}

/// Ask the QRTR nameserver which node and port host each of `services`.
///
/// The modem does not put its services on the ports their ids name: the
/// nameserver assigns one port per instance, and it changes across
/// subsystem restarts. This sends a lookup per service and collects the
/// server records the nameserver answers with, so a modem reboot does not
/// leave us talking to ports the old modem held.
pub fn discover(sock: &Socket, services: &[u16], timeout: Duration) -> Vec<Service> {
    // The nameserver is node-local; the records it answers with name the
    // node and port the service actually lives on.
    let ctl = Endpoint { node: sock.local_node(), port: QRTR_PORT_CTRL };
    for &svc in services {
        let mut pkt = [0u8; 20];
        pkt[0..4].copy_from_slice(&QRTR_TYPE_NEW_LOOKUP.to_le_bytes());
        // The record's service-id field is a u32, not the 16-bit id we looked up by.
        pkt[4..8].copy_from_slice(&u32::from(svc).to_le_bytes());
        let _ = sock.send_to(ctl, &pkt);
    }

    let mut out = Vec::new();
    let deadline = Instant::now() + timeout;
    let mut rbuf = [0u8; 256];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let (_, n) = match sock.recv_from(&mut rbuf, left) {
            Ok(v) => v,
            Err(_) => break,
        };
        if n < 20 {
            continue;
        }
        let cmd = u32::from_le_bytes(rbuf[0..4].try_into().expect("4 bytes"));
        if cmd != QRTR_TYPE_NEW_SERVER && cmd != QRTR_NS_CMD_NEW_SERVER {
            continue;
        }
        let svc = u16::from_le_bytes(rbuf[4..6].try_into().expect("2 bytes"));
        if !services.contains(&svc) {
            continue;
        }
        let node = u32::from_le_bytes(rbuf[12..16].try_into().expect("4 bytes"));
        let port = u32::from_le_bytes(rbuf[16..20].try_into().expect("4 bytes"));
        out.push(Service { service: svc, ep: Endpoint { node, port } });
    }
    out
}

/// A QRTR socket bound to a local port, able to send to any endpoint.
pub struct Socket {
    fd: c_int,
    local_node: u32,
    local_port: u32,
}

// The fd is owned here; closing it on drop is the whole cleanup.
unsafe impl Send for Socket {}

impl Socket {
    /// Open an `AF_QIPCRTR` datagram socket and learn the local node/port.
    pub fn open() -> io::Result<Self> {
        // SAFETY: a fresh socket fd, checked for failure below.
        let fd = unsafe { socket(AF_QIPCRTR, SOCK_DGRAM, 0) };
        if fd < 0 {
            let e = io::Error::last_os_error();
            return Err(io::Error::new(
                e.kind(),
                format!("socket(AF_QIPCRTR={AF_QIPCRTR}, SOCK_DGRAM={SOCK_DGRAM}): {e}"),
            ));
        }
        let mut ss: sockaddr_storage = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<sockaddr_storage>() as u32;
        // SAFETY: ss is a valid buffer of the size we pass.
        let r = unsafe {
            libc::getsockname(
                fd,
                &mut ss as *mut sockaddr_storage as *mut sockaddr,
                &mut len,
            )
        };
        if r < 0 {
            let e = io::Error::last_os_error();
            // SAFETY: fd was opened above and is ours to close.
            unsafe { libc::close(fd) };
            return Err(io::Error::new(e.kind(), format!("getsockname: {e}")));
        }
        // The QRTR address layout with natural alignment: family(u16) at 0,
        // two bytes of padding, node(u32) at 4, port(u32) at 8.
        // SAFETY: ss is filled by getsockname and large enough for 12 bytes.
        let raw = unsafe { std::slice::from_raw_parts(&ss as *const _ as *const u8, 12) };
        let node = u32::from_ne_bytes(raw[4..8].try_into().expect("4 bytes"));
        let port = u32::from_ne_bytes(raw[8..12].try_into().expect("4 bytes"));
        Ok(Self { fd, local_node: node, local_port: port })
    }

    pub fn local_node(&self) -> u32 {
        self.local_node
    }

    pub fn local_port(&self) -> u32 {
        self.local_port
    }

    /// Send raw bytes to a QRTR endpoint.
    pub fn send_to(&self, ep: Endpoint, bytes: &[u8]) -> io::Result<usize> {
        // sockaddr_qipcrtr with natural alignment: family(u16) at 0, two
        // bytes of padding, node(u32) at 4, port(u32) at 8.
        let mut ss: sockaddr_storage = unsafe { std::mem::zeroed() };
        // SAFETY: ss is zeroed and large enough; we fill only the first 12 bytes.
        let raw = unsafe { std::slice::from_raw_parts_mut(&mut ss as *mut _ as *mut u8, 12) };
        raw[0] = AF_QIPCRTR as u8;
        raw[1] = 0;
        raw[2] = 0;
        raw[3] = 0;
        raw[4..8].copy_from_slice(&ep.node.to_ne_bytes());
        raw[8..12].copy_from_slice(&ep.port.to_ne_bytes());
        // SAFETY: ss holds a complete sockaddr_qipcrtr for sendto.
        let n = unsafe {
            libc::sendto(
                self.fd,
                bytes.as_ptr() as *const libc::c_void,
                bytes.len(),
                0,
                &ss as *const sockaddr_storage as *const sockaddr,
                std::mem::size_of::<sockaddr_storage>() as u32,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            return Err(io::Error::new(
                e.kind(),
                format!("sendto node={} port={}: {e}", ep.node, ep.port),
            ));
        }
        Ok(n as usize)
    }

    /// Receive raw bytes, with a deadline. Returns the sender and payload.
    pub fn recv_from(&self, buf: &mut [u8], timeout: Duration) -> io::Result<(Endpoint, usize)> {
        // Set the receive timeout for this call.
        let tv = libc::timeval {
            tv_sec: timeout.as_secs() as libc::time_t,
            tv_usec: timeout.subsec_micros() as libc::suseconds_t,
        };
        // SAFETY: tv is a valid timeval for the option we pass.
        unsafe {
            libc::setsockopt(
                self.fd,
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                &tv as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::timeval>() as u32,
            );
        }
        let mut ss: sockaddr_storage = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<sockaddr_storage>() as u32;
        // SAFETY: buf is valid for its length; ss is a valid address buffer.
        let n = unsafe {
            libc::recvfrom(
                self.fd,
                buf.as_mut_ptr() as *mut libc::c_void,
                buf.len(),
                0,
                &mut ss as *mut sockaddr_storage as *mut sockaddr,
                &mut len,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let ep = unsafe {
            let p = &ss as *const sockaddr_storage as *const u8;
            // family(2) + pad(2) puts node at 4 and port at 8.
            let node = u32::from_ne_bytes(*p.add(4).cast::<[u8; 4]>());
            let port = u32::from_ne_bytes(*p.add(8).cast::<[u8; 4]>());
            Endpoint { node, port }
        };
        Ok((ep, n as usize))
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: fd was opened in open() and is not closed elsewhere.
        unsafe { libc::close(self.fd) };
    }
}

/// One QMI request/response exchange over a socket.
pub struct Client<'a> {
    sock: &'a Socket,
    tx: u16,
}

impl<'a> Client<'a> {
    pub fn new(sock: &'a Socket) -> Self {
        Self { sock, tx: 0 }
    }

    /// Send a QMI request and wait for any reply from the same endpoint.
    ///
    /// The reply's own header is not parsed here: callers that need the
    /// body use [`Client::request`], which matches the transaction.
    fn request_raw(
        &mut self,
        ep: Endpoint,
        msg_id: u16,
        content: &[u8],
        timeout: Duration,
        only_reply: bool,
    ) -> io::Result<Vec<u8>> {
        self.tx = self.tx.wrapping_add(1);
        let tx = self.tx;
        // The standard QMI header (kernel qmi.h `struct qmi_header`) is
        // seven octets: type(1) | txn_id_le(2) | msg_id_le(2) | len_le(2).
        // It is little-endian, and carries no service id.
        let mut buf = Vec::with_capacity(7 + content.len());
        buf.push(0x00); // type: request
        buf.extend_from_slice(&tx.to_le_bytes());
        buf.extend_from_slice(&msg_id.to_le_bytes());
        buf.extend_from_slice(&(content.len() as u16).to_le_bytes());
        buf.extend_from_slice(content);

        self.sock.send_to(ep, &buf)?;

        let deadline = Instant::now() + timeout;
        let mut rbuf = [0u8; 2048];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "qmi reply timeout"));
            }
            let (from, n) = self.sock.recv_from(&mut rbuf, left)?;
            if from.node != ep.node || from.port != ep.port {
                continue; // not ours; keep waiting
            }
            if n < 7 {
                continue;
            }
            if only_reply {
                // The port also carries the service's own indications (type 0x04)
                // and late replies to earlier transactions; neither is this
                // request's answer, so keep waiting for the one that is.
                let r_type = rbuf[0];
                let r_tx = u16::from_le_bytes([rbuf[1], rbuf[2]]);
                if r_type != 0x02 || r_tx != tx {
                    continue;
                }
            }
            return Ok(rbuf[..n].to_vec());
        }
    }

    /// Send a QMI request and return the raw reply packet, header included.
    ///
    /// A diagnostic for the "the reply does not parse" case: the caller gets
    /// every byte the modem sent, so a malformed or unexpected reply can be
    /// decoded by hand instead of being swallowed by [`Client::request`].
    pub fn raw(&mut self, ep: Endpoint, msg_id: u16, content: &[u8], timeout: Duration) -> io::Result<Vec<u8>> {
        self.request_raw(ep, msg_id, content, timeout, false)
    }

    /// Send a QMI request and wait for the reply with the same tx id.
    ///
    /// `msg_id` is the service's message number; `content` is the TLV body
    /// (empty for requests with no parameters). The reply's QMI body is
    /// returned (service, message id and TLVs already stripped of the
    /// framing header).
    pub fn request(
        &mut self,
        ep: Endpoint,
        msg_id: u16,
        content: &[u8],
        timeout: Duration,
    ) -> io::Result<Vec<u8>> {
        let raw = self.request_raw(ep, msg_id, content, timeout, true)?;
        // The reply carries the transaction id we sent; request_raw already
        // skipped everything that was not that reply.
        if raw.len() >= 3 {
            let r_tx = u16::from_le_bytes([raw[1], raw[2]]);
            if r_tx != self.tx {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "qmi tx mismatch"));
            }
        }
        // The reply's body follows the seven-octet header.
        if raw.len() < 7 {
            return Ok(raw);
        }
        Ok(raw[7..].to_vec())
    }
}

/// Parse a QMI TLV list into (type, value) pairs.
///
/// A TLV is type(1) then its little-endian length(2) then the value.
pub fn tlvs(body: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= body.len() {
        let t = body[i];
        let len = u16::from_le_bytes([body[i + 1], body[i + 2]]) as usize;
        i += 3;
        if i + len > body.len() {
            break;
        }
        out.push((t, body[i..i + len].to_vec()));
        i += len;
    }
    out
}

/// The QMI result TLV (type 0x02): result(2) then error code(2) if failure.
pub fn result_ok(body: &[u8]) -> bool {
    for (t, v) in tlvs(body) {
        if t == 0x02 && v.len() >= 2 {
            return u16::from_le_bytes([v[0], v[1]]) == 0;
        }
    }
    false
}

/// Name the QMI error the modem gave in a refusal, if it gave one.
///
/// The result TLV (0x02) is result(2) then the error code(2); naming it
/// says which refusal this was instead of only that the modem refused.
pub fn error_code(body: &[u8]) -> u16 {
    tlvs(body)
        .iter()
        .find(|(t, v)| *t == 0x02 && v.len() >= 4)
        .map(|(_, v)| u16::from_le_bytes([v[2], v[3]]))
        .unwrap_or(0)
}
