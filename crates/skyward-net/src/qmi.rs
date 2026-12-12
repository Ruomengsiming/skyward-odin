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
pub mod service {
    pub const CTL: u16 = 0x00;
    pub const DMS: u16 = 0x02;
    pub const NAS: u16 = 0x03;
    pub const UIM: u16 = 0x21;
    pub const WDS: u16 = 0x22;
}

/// A QRTR endpoint: one node id plus one port (a QMI service).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub node: u32,
    pub port: u32,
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
    service: u16,
    tx: u16,
}

impl<'a> Client<'a> {
    pub fn new(sock: &'a Socket, service: u16) -> Self {
        Self { sock, service, tx: 0 }
    }

    /// Send a request and report whether the endpoint answered at all.
    ///
    /// Used to find which node hosts a service: any reply — success, error
    /// or otherwise — proves the service is registered there, whatever the
    /// reply's own framing says.
    pub fn ping(&mut self, ep: Endpoint, msg_id: u16, content: &[u8], timeout: Duration) -> bool {
        match self.request_raw(ep, msg_id, content, timeout) {
            Ok(_) => true,
            Err(_) => false,
        }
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
    ) -> io::Result<Vec<u8>> {
        self.tx = self.tx.wrapping_add(1);
        let tx = self.tx;
        let mut buf = Vec::with_capacity(11 + content.len());
        buf.push(0x00); // flags: request
        buf.extend_from_slice(&tx.to_be_bytes());
        let body = (2 + 2 + 2 + content.len()) as u16;
        buf.extend_from_slice(&body.to_be_bytes());
        buf.extend_from_slice(&self.service.to_be_bytes());
        buf.extend_from_slice(&msg_id.to_be_bytes());
        buf.extend_from_slice(&(content.len() as u16).to_be_bytes());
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
            if n < 5 {
                continue;
            }
            return Ok(rbuf[..n].to_vec());
        }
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
        let raw = self.request_raw(ep, msg_id, content, timeout)?;
        // The reply carries the transaction id we sent; match it so an
        // earlier request's late reply is not taken for this one's.
        if raw.len() >= 3 {
            let r_tx = u16::from_be_bytes([raw[1], raw[2]]);
            if r_tx != self.tx {
                // A reply to another transaction: keep waiting is not an
                // option here (request_raw already returned), so treat a
                // mismatched id as a failure the caller can retry.
                return Err(io::Error::new(io::ErrorKind::InvalidData, "qmi tx mismatch"));
            }
        }
        // QMI response body starts at byte 5: svc(2) msg_id(2) len(2) tlvs
        if raw.len() < 11 {
            return Ok(raw);
        }
        let end = raw.len();
        Ok(raw[11..end].to_vec())
    }
}

/// Parse a QMI TLV list into (type, value) pairs.
pub fn tlvs(body: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= body.len() {
        let t = body[i];
        let len = u16::from_be_bytes([body[i + 1], body[i + 2]]) as usize;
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
            return u16::from_be_bytes([v[0], v[1]]) == 0;
        }
    }
    false
}

/// Find the modem's QRTR node by probing the QMI services on candidate nodes.
///
/// Returns the node that answers DMS — the modem is the only subsystem
/// that hosts it, and any reply proves the service is registered there.
pub fn find_modem(sock: &Socket) -> Option<u32> {
    let mut probe = Client::new(sock, service::DMS);
    for node in 1..=32u32 {
        if node == sock.local_node() {
            continue;
        }
        let ep = Endpoint { node, port: service::DMS as u32 };
        if probe.ping(ep, 0x0001, &[], Duration::from_millis(300)) {
            return Some(node);
        }
    }
    None
}
