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

/// Give the interface its MTU, the frame size it carries. AERA's working dial
/// sets it from the modem's own settings before the link is taken up, and the
/// rmnet child left at the default carries less than the call reports.
pub fn set_mtu(interface: &str, mtu: u32) -> Result<()> {
    let fd = socket()?;
    let mut r = request(interface)?;
    r.ifr_ifru.ifru_mtu = mtu as libc::c_int;
    ioctl(&fd, libc::SIOCSIFMTU as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("give {interface} the MTU {mtu}"))
}

/// Add the default route through `router` on `interface`, carrying
/// `rt_metric` the way [`configure_metric`] carries it.
pub fn add_default_route(interface: &str, router: Ipv4Addr, rt_metric: libc::c_short) -> Result<()> {
    let fd = socket()?;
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
    // A default route left from an earlier dial goes first; the kernel keeps
    // only one.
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

/// Turn on the interface's `rx-gro-hw` feature, the IPA driver's
/// coalescing path.
///
/// The rmnet-IPA driver's `handle3_ingress_format` only tells the modem
/// which pipe to send downlink data on when the coalescing bit is set on
/// the netdev (`NETIF_F_GRO_HW`), or when the low-latency pipes are up:
/// `ipa_send_wan_pipe_ind_to_modem` reads `ingress_eps_mask`'s `COALS` and
/// `LOW_LAT` bits and sends the QMI endpoint-descriptor only if one of
/// them is set. The driver adds `NETIF_F_GRO_HW` to `hw_features` after
/// registering the netdev but never to `features`, so nothing turns it on
/// and the modem is left with no downlink pipe to deliver to — the call
/// reports connected and uplink works, and nothing ever comes back.
///
/// The bit index is this kernel's `NETIF_F_GRO_HW_BIT` in
/// `linux/netdev_features.h`; the feature words the ethtool ioctl speaks
/// are asked for rather than assumed, so a kernel with a different count
/// still reaches the right bit.
pub fn enable_gro_hw(interface: &str) -> Result<()> {
    const SIOCETHTOOL: libc::c_ulong = 0x8946;
    const ETHTOOL_GFEATURES: u32 = 0x3a;
    const ETHTOOL_SFEATURES: u32 = 0x3b;
    const NETIF_F_GRO_HW_BIT: u32 = 55;
    const NETIF_F_RXCSUM_BIT: u32 = 40;

    let fd = socket()?;
    let mut r = request(interface)?;

    // Ask the kernel how many 32-bit words of features it carries. The
    // request names a capacity; the reply's own `size` is the real count.
    // Each word of the reply is a 16-byte {available, requested, active,
    // never_changed} block.
    let mut gbuf = vec![0u8; 8 + 16 * 16];
    gbuf[0..4].copy_from_slice(&ETHTOOL_GFEATURES.to_ne_bytes());
    gbuf[4..8].copy_from_slice(&16u32.to_ne_bytes());
    r.ifr_ifru.ifru_data = gbuf.as_mut_ptr().cast();
    ioctl(&fd, SIOCETHTOOL as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("read the features of {interface}"))?;
    let words = u32::from_ne_bytes(gbuf[4..8].try_into().expect("4 bytes")) as usize;

    let word = (NETIF_F_GRO_HW_BIT / 32) as usize;
    let bit = NETIF_F_GRO_HW_BIT % 32;
    ensure!(word < words, "{interface} has no hardware receive offload to turn on");

    // Report what the kernel says about the feature: whether it is
    // available to set at all, and whether it can be changed.
    let at = 8 + word * 16;
    let available = u32::from_ne_bytes(gbuf[at..at + 4].try_into().expect("4 bytes"));
    let never_changed = u32::from_ne_bytes(gbuf[at + 12..at + 16].try_into().expect("4 bytes"));
    eprintln!(
        "cellular: ethtool {interface} word{word} avail={available:#010x} never={never_changed:#010x} gro_hw_bit={bit}"
    );

    // Set the bit in the word that holds it: each word of the request is
    // an 8-byte {valid, requested} pair, and the bits outside `valid` are
    // left as they are. GRO_HW and RXCSUM go together: the kernel's
    // netdev_fix_features adds RXCSUM when GRO_HW is set, and a wanted set
    // that names only one may be refused.
    let mut sbuf = vec![0u8; 8 + words * 8];
    sbuf[0..4].copy_from_slice(&ETHTOOL_SFEATURES.to_ne_bytes());
    sbuf[4..8].copy_from_slice(&(words as u32).to_ne_bytes());
    let mask = (1u32 << bit) | (1u32 << (NETIF_F_RXCSUM_BIT % 32));
    let at = 8 + word * 8;
    sbuf[at..at + 4].copy_from_slice(&mask.to_ne_bytes());
    sbuf[at + 4..at + 8].copy_from_slice(&mask.to_ne_bytes());
    r.ifr_ifru.ifru_data = sbuf.as_mut_ptr().cast();
    ioctl(&fd, SIOCETHTOOL as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("turn on the hardware receive offload of {interface}"))
}

/// Read whether the interface's `rx-gro-hw` feature is active.
///
/// Returns `Ok(true)` when the bit is in the kernel's *active* feature set
/// (word 2 of each 16-byte [`ETHTOOL_GFEATURES`] block), `Ok(false)` when
/// it is not, and `Err` when the kernel will not say.
pub fn gro_hw_active(interface: &str) -> Result<bool> {
    const SIOCETHTOOL: libc::c_ulong = 0x8946;
    const ETHTOOL_GFEATURES: u32 = 0x3a;
    const NETIF_F_GRO_HW_BIT: u32 = 55;

    let fd = socket()?;
    let mut r = request(interface)?;
    let mut gbuf = vec![0u8; 8 + 16 * 16];
    gbuf[0..4].copy_from_slice(&ETHTOOL_GFEATURES.to_ne_bytes());
    gbuf[4..8].copy_from_slice(&16u32.to_ne_bytes());
    r.ifr_ifru.ifru_data = gbuf.as_mut_ptr().cast();
    ioctl(&fd, SIOCETHTOOL as libc::c_int, (&mut r as *mut libc::ifreq).cast(), &format!("read the features of {interface}"))?;
    let words = u32::from_ne_bytes(gbuf[4..8].try_into().expect("4 bytes")) as usize;
    let word = (NETIF_F_GRO_HW_BIT / 32) as usize;
    let bit = NETIF_F_GRO_HW_BIT % 32;
    if word >= words {
        return Ok(false);
    }
    // Each 16-byte block: {available(4), requested(4), active(4), never_changed(4)}.
    let at = 8 + word * 16;
    let active = u32::from_ne_bytes(gbuf[at + 8..at + 12].try_into().expect("4 bytes"));
    Ok(active & (1u32 << bit) != 0)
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
const IFLA_LINK: u16 = 5;
const IFLA_IFNAME: u16 = 3;
/// `IFLA_LINKINFO` is 18 in `if_link.h`, not 2. Two is `IFLA_BROADCAST`, a
/// binary attribute capped at 32 bytes: sending the link-info under that
/// type makes the kernel measure it against that cap instead of looking up
/// the kind, so the nested `rmnet` kind is never read. A payload over the cap
/// is refused with `ERANGE`, one at or under it is refused with `EOPNOTSUPP`
/// as an unknown link kind.
const IFLA_LINKINFO: u16 = 18;
const IFLA_INFO_KIND: u16 = 1;
const IFLA_INFO_DATA: u16 = 2;
const IFLA_RMNET_MUX_ID: u16 = 1;
const IFLA_RMNET_FLAGS: u16 = 2;
/// `NLA_F_NESTED` is `1 << 15`: the kernel masks it off before matching the
/// attribute's type, so a wrong value makes the whole `IFLA_LINKINFO` fall
/// through and the link kind read as unknown (`EOPNOTSUPP`).
const NLA_F_NESTED: u16 = 0x8000;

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
    // the negated errno. The kernel appends an extended acknowledgement to the
    // same message when it has one to say (every request carries NLM_F_EXCL,
    // which shares the bit NLM_F_ACK_TLVS uses to request it); the extack's
    // NLMSGERR_ATTR_MSG holds the reason in the kernel's own words.
    let mut buf = [0u8; 4096];
    // SAFETY: buf is a valid buffer of the size we pass.
    let got = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0) };
    ensure!(got >= 20, "read rtnetlink: {}", std::io::Error::last_os_error());
    let ty = u16::from_ne_bytes([buf[4], buf[5]]);
    if ty == 2 { // NLMSG_ERROR
        let code = i32::from_ne_bytes([buf[16], buf[17], buf[18], buf[19]]);
        if code != 0 {
            // Diagnostic: show the whole ACK so the extack attribute bytes are
            // readable even when the parser below misses them.
            eprint!("cellular: raw ack ({}B) code {}:", got, code);
            for b in &buf[..got as usize] {
                eprint!(" {:02x}", b);
            }
            eprintln!();
            let mut explanation = String::new();
            // The extack attributes follow the 16-byte header and the
            // struct nlmsgerr (4-byte error + echoed 16-byte request header).
            let end = (u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize).min(got as usize);
            let mut off = 36usize;
            while off + 4 <= end {
                let alen = u16::from_ne_bytes([buf[off], buf[off + 1]]) as usize;
                let atype = u16::from_ne_bytes([buf[off + 2], buf[off + 3]]);
                if alen < 4 || off + alen > end {
                    break;
                }
                if atype == 1 { // NLMSGERR_ATTR_MSG
                    explanation = String::from_utf8_lossy(&buf[off + 4..off + alen])
                        .trim_end_matches('\0')
                        .to_string();
                    break;
                }
                off += (alen + 3) & !3;
            }
            let err = std::io::Error::from_raw_os_error(-code);
            if explanation.is_empty() {
                bail!("rtnetlink refused: {err}");
            } else {
                bail!("rtnetlink refused: {err} ({explanation})");
            }
        }
    }
    Ok(())
}

/// Append `address` to `interface` with `prefix` bits of it set, the way a
/// dial-up link is given its own address.
pub fn add_ipv6(interface: &str, address: Ipv6Addr, prefix: u8) -> Result<()> {
    let index = ifindex(interface)?;
    let mut body = vec![libc::AF_INET6 as u8, prefix, 0, 0]; // ifa_family, ifa_prefixlen, ifa_flags, ifa_scope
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
    // rtm_family, rtm_dst_len (a default route), rtm_src_len, rtm_tos,
    // then the table, protocol, scope and type the route takes.
    let mut body = vec![libc::AF_INET6 as u8, 0, 0, 0, RT_TABLE_MAIN, RTPROT_BOOT, RT_SCOPE_UNIVERSE, RTN_UNICAST];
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
/// One netlink attribute: its length, its type, its value, then the padding
/// that keeps the next one on a four-byte boundary.
///
/// The kernel's parser steps by `NLA_ALIGN`, so an attribute without that
/// padding makes everything after it read as a different type — a nested
/// `IFLA_LINKINFO` then reads as no kind at all and the link is refused with
/// `EOPNOTSUPP` ("unknown device type").
fn attr(out: &mut Vec<u8>, ty: u16, value: &[u8]) {
    out.extend_from_slice(&((4 + value.len()) as u16).to_ne_bytes());
    out.extend_from_slice(&ty.to_ne_bytes());
    out.extend_from_slice(value);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// The rtnetlink message that asks the kernel for an `rmnet` link, with the
/// mux id and ingress format the driver reads from the link-info data.
fn link_body(parent_index: u32, name: &str, mux: &[u8], flags: Option<&[u8]>, nested_data: bool) -> Vec<u8> {
    let mut body = Vec::new();
    // struct ifinfomsg: family(1) pad(1) type(2) index(4) flags(4) change(4).
    body.extend_from_slice(&[0u8; 16]);
    body[0] = libc::AF_UNSPEC as u8;
    // IFLA_LINK: the parent's ifindex, the link we hang under.
    attr(&mut body, IFLA_LINK, &parent_index.to_ne_bytes());
    // IFLA_IFNAME: the new link's name, NUL-terminated.
    let mut a = name.as_bytes().to_vec();
    a.push(0);
    attr(&mut body, IFLA_IFNAME, &a);
    // IFLA_LINKINFO (nested): the link type is "rmnet"; the driver reads the
    // mux id and the ingress format from the data it holds.
    let mut info = Vec::new();
    let mut kind = b"rmnet".to_vec();
    kind.push(0);
    attr(&mut info, IFLA_INFO_KIND, &kind);
    let mut data = Vec::new();
    attr(&mut data, IFLA_RMNET_MUX_ID, mux);
    if let Some(flags) = flags {
        attr(&mut data, IFLA_RMNET_FLAGS, flags);
    }
    let data_type = if nested_data { IFLA_INFO_DATA | NLA_F_NESTED } else { IFLA_INFO_DATA };
    attr(&mut info, data_type, &data);
    attr(&mut body, IFLA_LINKINFO | NLA_F_NESTED, &info);
    body
}

pub fn create_rmnet_link(name: &str, parent: &str) -> Result<()> {
    // The netdev outlives the process that made it, so a dial later in the same
    // boot finds the one the first made. Asking the kernel for it again is
    // refused with EEXIST, which is the link being there and not a failure.
    if ifindex(name).is_ok() {
        eprintln!("cellular: the rmnet link {name} is already there");
        return Ok(());
    }
    let parent_index = ifindex(parent)?;
    let mut flags = Vec::new();
    flags.extend_from_slice(&0xbc00_0071u32.to_ne_bytes());
    flags.extend_from_slice(&0xffff_ffffu32.to_ne_bytes());
    let body = link_body(parent_index, name, &1u16.to_ne_bytes(), Some(flags.as_slice()), true);
    rtnetlink(RTM_NEWLINK, NLM_F_CREATE | NLM_F_EXCL, &body)
        .with_context(|| format!("create the rmnet link {name} under {parent}"))
}
