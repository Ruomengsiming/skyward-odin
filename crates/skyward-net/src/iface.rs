//! A network interface's own settings: up or down, its address, and the
//! default route through it, set the way ifconfig and route set them.

use anyhow::{bail, ensure, Context, Result};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

/// The kernel's `struct rtentry`, which the C library of a phone does not
/// describe.
#[repr(C)]
struct Route {
    pad1: libc::c_ulong,
    dst: libc::sockaddr,
    gateway: libc::sockaddr,
    genmask: libc::sockaddr,
    flags: libc::c_ushort,
    pad2: libc::c_short,
    pad3: libc::c_ulong,
    pad4: *mut libc::c_void,
    /// The route's metric plus one.
    metric: libc::c_short,
    dev: *mut libc::c_char,
    mtu: libc::c_ulong,
    window: libc::c_ulong,
    irtt: libc::c_ushort,
}

const RTF_UP: libc::c_ushort = 0x1;
const RTF_GATEWAY: libc::c_ushort = 0x2;

fn socket() -> Result<OwnedFd> {
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error()).context("make a socket to set an interface with");
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn request(interface: &str) -> Result<libc::ifreq> {
    let mut r: libc::ifreq = unsafe { std::mem::zeroed() };
    anyhow::ensure!(interface.len() < r.ifr_name.len(), "{interface} is too long a name for an interface");
    for (to, from) in r.ifr_name.iter_mut().zip(interface.bytes()) {
        *to = from as libc::c_char;
    }
    Ok(r)
}

fn ioctl(fd: &OwnedFd, what: libc::c_int, arg: *mut libc::c_void, doing: &str) -> Result<()> {
    if unsafe { libc::ioctl(fd.as_raw_fd(), what, arg) } != 0 {
        return Err(std::io::Error::last_os_error()).context(doing.to_string());
    }
    Ok(())
}

fn sockaddr(address: Ipv4Addr) -> libc::sockaddr {
    let inet = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 0,
        sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(address.octets()) },
        sin_zero: [0; 8],
    };
    unsafe { std::mem::transmute::<libc::sockaddr_in, libc::sockaddr>(inet) }
}

/// The interface's hardware address.
pub fn hardware_address(interface: &str) -> Result<[u8; 6]> {
    let fd = socket()?;
    let mut r = request(interface)?;
    ioctl(&fd, libc::SIOCGIFHWADDR as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("read the hardware address of {interface}"))?;
    let data = unsafe { r.ifr_ifru.ifru_hwaddr.sa_data };
    let mut mac = [0u8; 6];
    // A C char is signed on some phones and not on others.
    for (to, from) in mac.iter_mut().zip(data) {
        *to = from.to_ne_bytes()[0];
    }
    Ok(mac)
}

/// Bring the interface up, or take it down.
pub fn set_up(interface: &str, up: bool) -> Result<()> {
    let fd = socket()?;
    let mut r = request(interface)?;
    ioctl(&fd, libc::SIOCGIFFLAGS as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("read how {interface} stands"))?;
    unsafe {
        if up {
            r.ifr_ifru.ifru_flags |= libc::IFF_UP as libc::c_short;
        } else {
            r.ifr_ifru.ifru_flags &= !(libc::IFF_UP as libc::c_short);
        }
    }
    let doing = if up { format!("bring {interface} up") } else { format!("take {interface} down") };
    ioctl(&fd, libc::SIOCSIFFLAGS as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &doing)
}

/// Give the interface `address` in a network of `mask`; what is sent to
/// any other goes through `router`.
pub fn configure(interface: &str, address: Ipv4Addr, mask: Ipv4Addr, router: Option<Ipv4Addr>) -> Result<()> {
    configure_metric(interface, address, mask, router, 1)
}

/// Like [`configure`], but the default route it adds carries `rt_metric`
/// rather than the lowest one. The kernel's `rt_metric` is the metric plus
/// one, so 1 is the floor and a bigger number loses: a link the recovery
/// would rather keep — WiFi over cellular — holds the traffic when both
/// are up, and neither's route is taken away by the other's.
pub fn configure_metric(
    interface: &str,
    address: Ipv4Addr,
    mask: Ipv4Addr,
    router: Option<Ipv4Addr>,
    rt_metric: libc::c_short,
) -> Result<()> {
    let fd = socket()?;
    let mut r = request(interface)?;
    r.ifr_ifru.ifru_addr = sockaddr(address);
    ioctl(&fd, libc::SIOCSIFADDR as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("give {interface} the address {address}"))?;
    r.ifr_ifru.ifru_netmask = sockaddr(mask);
    ioctl(&fd, libc::SIOCSIFNETMASK as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("give {interface} the mask {mask}"))?;
    let Some(router) = router else { return Ok(()) };
    let mut name: Vec<libc::c_char> = interface.bytes().map(|b| b as libc::c_char).chain([0]).collect();
    let mut route = Route {
        pad1: 0,
        dst: sockaddr(Ipv4Addr::UNSPECIFIED),
        gateway: sockaddr(router),
        genmask: sockaddr(Ipv4Addr::UNSPECIFIED),
        flags: RTF_UP | RTF_GATEWAY,
        pad2: 0,
        pad3: 0,
        pad4: std::ptr::null_mut(),
        metric: rt_metric,
        dev: name.as_mut_ptr(),
        mtu: 0,
        window: 0,
        irtt: 0,
    };
    // A default route left from an earlier address goes first; the kernel
    // keeps only one.
    if unsafe { libc::ioctl(fd.as_raw_fd(), libc::SIOCDELRT as libc::c_int, (&mut route as *mut Route).cast::<libc::c_void>()) } != 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ESRCH) {
            return Err(e).with_context(|| format!("take away the default route through {interface}"));
        }
    }
    ioctl(&fd, libc::SIOCADDRT as libc::c_int, (&mut route as *mut Route).cast(), &format!("route through {router} on {interface}"))
}

/// Take the interface's address away, and the routes through it with it.
pub fn unconfigure(interface: &str) -> Result<()> {
    let fd = socket()?;
    let mut r = request(interface)?;
    r.ifr_ifru.ifru_addr = sockaddr(Ipv4Addr::UNSPECIFIED);
    ioctl(&fd, libc::SIOCSIFADDR as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("take the address of {interface} away"))
}

// The ioctl above is all IPv4: the kernel keeps IPv6 addresses and routes
// in rtnetlink, which is what the two calls below speak.

const NETLINK_ROUTE: libc::c_int = 0;
const RTM_NEWADDR: u16 = 20;
const RTM_NEWROUTE: u16 = 24;
const NLM_F_REQUEST: u16 = 0x01;
const NLM_F_ACK: u16 = 0x04;
const NLM_F_CREATE: u16 = 0x400;
const NLM_F_EXCL: u16 = 0x200;
const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const RTA_GATEWAY: u16 = 5;
const RTA_OIF: u16 = 4;
const RT_TABLE_MAIN: u8 = 254;
const RTPROT_BOOT: u8 = 3;
const RT_SCOPE_UNIVERSE: u8 = 0;
const RTN_UNICAST: u8 = 1;
const RTM_NEWLINK: u16 = 16;
const IFLA_LINK: u16 = 4;
const IFLA_IFNAME: u16 = 3;
const IFLA_LINKINFO: u16 = 2;
const IFLA_INFO_KIND: u16 = 1;
const IFLA_INFO_DATA: u16 = 2;
const IFLA_RMNET_MASTER: u16 = 1;
const IFLA_RMNET_MUX_ID: u16 = 2;
const NLA_F_NESTED: u16 = 0x800;

/// The kernel's number for `interface`, which rtnetlink asks for by.
fn ifindex(interface: &str) -> Result<u32> {
    let name: Vec<libc::c_char> = interface.bytes().map(|b| b as libc::c_char).chain([0]).collect();
    let n = unsafe { libc::if_nametoindex(name.as_ptr()) };
    ensure!(n != 0, "no interface named {interface}");
    Ok(n)
}

/// Put one rtnetlink message before the kernel and read back what it says:
/// an error code when it refused, nothing at all when it took the message.
fn rtnetlink(ty: u16, flags: u16, body: &[u8]) -> Result<()> {
    // SAFETY: NETLINK_ROUTE is a protocol socket() takes, and the fd is
    // checked below.
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, NETLINK_ROUTE) };
    ensure!(fd >= 0, "open rtnetlink: {}", std::io::Error::last_os_error());
    // SAFETY: fd is open and ours; OwnedFd closes it on every path below.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };

    let mut msg = Vec::with_capacity(16 + body.len());
    msg.extend_from_slice(&((16 + body.len()) as u32).to_ne_bytes()); // nlmsg_len
    msg.extend_from_slice(&ty.to_ne_bytes()); // nlmsg_type
    msg.extend_from_slice(&(NLM_F_REQUEST | flags | NLM_F_ACK).to_ne_bytes()); // nlmsg_flags
    msg.extend_from_slice(&1u32.to_ne_bytes()); // nlmsg_seq
    msg.extend_from_slice(&0u32.to_ne_bytes()); // nlmsg_pid
    msg.extend_from_slice(body);

    // SAFETY: fd is a valid netlink socket and msg is the whole message.
    let sent = unsafe {
        libc::send(fd.as_raw_fd(), msg.as_ptr() as *const libc::c_void, msg.len(), 0)
    };
    ensure!(sent == msg.len() as isize, "send rtnetlink: {}", std::io::Error::last_os_error());

    // The answer is an NLMSG_ERROR: zero when it took the message, else
    // the negated errno.
    let mut buf = [0u8; 4096];
    // SAFETY: buf is a valid buffer of the size we pass.
    let got = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0) };
    ensure!(got >= 20, "read rtnetlink: {}", std::io::Error::last_os_error());
    let ty = u16::from_ne_bytes([buf[4], buf[5]]);
    if ty == 2 { // NLMSG_ERROR
        let code = i32::from_ne_bytes([buf[16], buf[17], buf[18], buf[19]]);
        if code != 0 {
            bail!("rtnetlink refused: {}", std::io::Error::from_raw_os_error(-code));
        }
    }
    Ok(())
}

/// Append `address` to `interface` with `prefix` bits of it set, the way a
/// dial-up link is given its own address.
pub fn add_ipv6(interface: &str, address: Ipv6Addr, prefix: u8) -> Result<()> {
    let index = ifindex(interface)?;
    let mut body = Vec::new();
    body.push(libc::AF_INET6 as u8); // ifa_family
    body.push(prefix); // ifa_prefixlen
    body.push(0); // ifa_flags
    body.push(0); // ifa_scope
    body.extend_from_slice(&index.to_ne_bytes()); // ifa_index
    // The address under both names the kernel reads it by.
    for ty in [IFA_ADDRESS, IFA_LOCAL] {
        body.extend_from_slice(&20u16.to_ne_bytes()); // rtattr_len: 4 + 16
        body.extend_from_slice(&ty.to_ne_bytes());
        body.extend_from_slice(&address.octets());
    }
    rtnetlink(RTM_NEWADDR, NLM_F_CREATE | NLM_F_EXCL, &body)
        .with_context(|| format!("give {interface} the address {address}"))
}

/// Send the default route through `gateway` on `interface`, losing to a
/// link that holds a route of its own: rtnetlink takes the metric the
/// same way the ioctl above does, as one more than it means.
pub fn add_ipv6_route(interface: &str, gateway: Ipv6Addr, metric: u32) -> Result<()> {
    let index = ifindex(interface)?;
    let mut body = Vec::new();
    body.push(libc::AF_INET6 as u8); // rtm_family
    body.push(0); // rtm_dst_len: a default route
    body.push(0); // rtm_src_len
    body.push(0); // rtm_tos
    body.push(RT_TABLE_MAIN);
    body.push(RTPROT_BOOT);
    body.push(RT_SCOPE_UNIVERSE);
    body.push(RTN_UNICAST);
    body.extend_from_slice(&0u32.to_ne_bytes()); // rtm_flags
    // RTA_GATEWAY: the router the modem named.
    body.extend_from_slice(&20u16.to_ne_bytes());
    body.extend_from_slice(&RTA_GATEWAY.to_ne_bytes());
    body.extend_from_slice(&gateway.octets());
    // RTA_OIF: the interface to send it out of.
    body.extend_from_slice(&8u16.to_ne_bytes());
    body.extend_from_slice(&RTA_OIF.to_ne_bytes());
    body.extend_from_slice(&index.to_ne_bytes());
    // RTA_PRIORITY: the metric, as rtnetlink means it.
    body.extend_from_slice(&8u16.to_ne_bytes());
    body.extend_from_slice(&6u16.to_ne_bytes()); // RTA_PRIORITY
    body.extend_from_slice(&metric.to_ne_bytes());
    rtnetlink(RTM_NEWROUTE, NLM_F_CREATE | NLM_F_EXCL, &body)
        .with_context(|| format!("route through {gateway} on {interface}"))
}

/// Create an `rmnet` link named `name` under the netdev `parent`.
///
/// The modem's data path is carried by an rmnet child of the IPA link; AERA's
/// dial makes it itself rather than waiting for the RIL to. The kernel must
/// have the rmnet link type loaded (see the rmnet_ctl/rmnet_core modules) for
/// the kernel to take the message.
pub fn create_rmnet_link(name: &str, parent: &str) -> Result<()> {
    let parent_index = ifindex(parent)?;
    let mut body = Vec::new();
    // struct ifinfomsg: family(1) pad(1) type(2) index(4) flags(4) change(4).
    body.extend_from_slice(&[0u8; 16]);
    body[0] = libc::AF_UNSPEC as u8;
    // IFLA_LINK: the parent's ifindex, the link we hang under.
    body.extend_from_slice(&8u16.to_ne_bytes());
    body.extend_from_slice(&IFLA_LINK.to_ne_bytes());
    body.extend_from_slice(&parent_index.to_ne_bytes());
    // IFLA_IFNAME: the new link's name, NUL-terminated.
    let mut a = name.as_bytes().to_vec();
    a.push(0);
    body.extend_from_slice(&((4 + a.len()) as u16).to_ne_bytes());
    body.extend_from_slice(&IFLA_IFNAME.to_ne_bytes());
    body.extend_from_slice(&a);
    // IFLA_LINKINFO (nested): the link type is "rmnet", and the rmnet driver
    // reads its own master and mux ids from the data it holds.
    let mut info = Vec::new();
    let mut kind = b"rmnet".to_vec();
    kind.push(0);
    info.extend_from_slice(&((4 + kind.len()) as u16).to_ne_bytes());
    info.extend_from_slice(&IFLA_INFO_KIND.to_ne_bytes());
    info.extend_from_slice(&kind);
    let mut data = Vec::new();
    data.extend_from_slice(&6u16.to_ne_bytes());
    data.extend_from_slice(&IFLA_RMNET_MASTER.to_ne_bytes());
    data.extend_from_slice(&1u16.to_ne_bytes());
    data.extend_from_slice(&12u16.to_ne_bytes());
    data.extend_from_slice(&IFLA_RMNET_MUX_ID.to_ne_bytes());
    data.extend_from_slice(&0xbc00_0071u32.to_ne_bytes());
    data.extend_from_slice(&0xffff_ffffu32.to_ne_bytes());
    info.extend_from_slice(&((4 + data.len()) as u16).to_ne_bytes());
    info.extend_from_slice(&(IFLA_INFO_DATA | NLA_F_NESTED).to_ne_bytes());
    info.extend_from_slice(&data);
    body.extend_from_slice(&((4 + info.len()) as u16).to_ne_bytes());
    body.extend_from_slice(&(IFLA_LINKINFO | NLA_F_NESTED).to_ne_bytes());
    body.extend_from_slice(&info);
    rtnetlink(RTM_NEWLINK, NLM_F_CREATE | NLM_F_EXCL, &body)
        .with_context(|| format!("create the rmnet link {name} under {parent}"))
}
