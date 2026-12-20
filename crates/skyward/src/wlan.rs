//! The phone's WLAN inside the recovery, on a thread of its own: the driver
//! brought up, the phone's own wpa_supplicant joining networks, and an
//! address asked for over DHCP and kept. The screen is told how things
//! stand each time that changes, and what a network was joined with once
//! it is joined. The first network found to reach the internet is asked
//! the time, which the system clock is set to.
//!
//! What a network is joined with is kept in two files, since the two are not
//! readable at the same time: `/data/misc/wifi/skyward/wifi`, beside the
//! networks the phone's own system keeps and with the mode and owner that
//! system's own `WifiConfigStore` keeps them with, which is written only once
//! that partition is unlocked; and `skyward-wifi` on persist, which is
//! mounted before the data partition can be read. The second is what lets a
//! recovery whose data is still locked join a network by itself, with no page
//! touched and no lock screen password given, which is the whole point of a
//! recovery whose data is encrypted and stays that way. It is also the price
//! of that: a password stands in the clear on a partition that is not
//! encrypted, where a reboot and erasing the user's data leave it, and
//! whoever takes the phone apart reads it. The `remember` switch of the
//! configuration turns that price off, at the cost of the WLAN coming up on
//! nothing by itself.

use anyhow::{bail, ensure, Context, Result};
use skyward_config::{Firmware, Wlan as Config};
use skyward_net::dhcp::{self, Kept, Lease};
use skyward_net::http::Servers;
use skyward_net::iface;
use skyward_net::reach::{self, Reach};
use skyward_net::saved::{Saved, Secret};
use skyward_net::sntp::{self, Sought, Time};
use skyward_net::supplicant::{self, Bss, Control, Event as Told, Security};
use skyward_net::wlan::{self, Joined, Link, Next, Power, Stage, Traffic, Wlan};
use skyward_sys::worker::{self, Teller};
use std::fs;
use std::io::Write;
use std::net::Ipv4Addr;
use std::os::fd::RawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The first folder the firmware loader looks in that a recovery can
/// write.
const FIRMWARE: &str = "/etc/firmware";

/// Where a partition a firmware file is read from is mounted meanwhile.
const PARTITIONS: &str = "/skyward/wlan";

/// The supplicant's settings, and the folder of its control socket, in the
/// recovery service's own folder.
const HOME: &str = "/skyward/run/supplicant";

/// The user the supplicant takes on as it starts, who has to be able to
/// make its socket.
const WIFI: u32 = 1010;

/// The mode both files the passwords are kept in are given: their owner's
/// alone to read and to write, since what they hold is a password for each
/// network joined, and the one on persist stands where erasing the user's
/// data leaves it.
const PASSWORDS_MODE: u32 = 0o600;

/// The data partition, which the ramdisk stands an empty folder of until the
/// real one is mounted, so that a folder that exists there says nothing about
/// whether it is the partition.
const DATA: &str = "/data";

/// The folder the passwords are kept in on the data partition, and the file
/// in it: beside the networks the phone's own system keeps, with the mode and
/// owner its own `WifiConfigStore` keeps them with, so that a password kept
/// here is kept as well as one kept there. It can be written only once that
/// partition is unlocked.
const SAFE: &str = "/data/misc/wifi/skyward";

/// The file in that folder: the shape is this recovery's own, which no other
/// process reads, so the folder and what it stands in say all there is to say
/// about it.
const SAFE_FILE: &str = "wifi";

/// The file the passwords are kept in on the persist partition, which is
/// mounted before the data partition can be read: the one a start whose data
/// is still locked joins its networks from.
const KEPT: &str = "skyward-wifi";

/// The persist partition, mounted where it can be written.
fn persist() -> Result<PathBuf> {
    let at = Path::new("/skyward/persist");
    if !skyward_block::mount::is_mount_point(at)? {
        std::fs::create_dir_all(at).with_context(|| format!("make {}", at.display()))?;
        skyward_block::mount::mount(&Path::new("/dev/block/by-name/persist"), at, "ext4", &[])?;
    }
    Ok(at.to_path_buf())
}

/// The passwords kept in the store at `path`, by the network's name, one per
/// line as the network's name in hex, a tab and then the password. A file
/// that will not read gives none: a store on a partition that is not
/// unlocked yet is not a fault to fail the page that shows the networks.
fn read_passwords(path: PathBuf) -> std::collections::HashMap<Vec<u8>, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(text) = fs::read_to_string(&path) else { return out };
    for line in text.lines() {
        let Some((name, password)) = line.split_once('\t') else { continue };
        if let Ok(ssid) = hex::decode(name) {
            out.insert(ssid, password.to_string());
        }
    }
    out
}

/// Write `saved` into the store at `file`: a new file is written beside the
/// old one, synced, and moved over it, and made with a mode no one but its
/// owner reads, since what it holds is a password for each network joined.
fn write_passwords(file: &Path, saved: &std::collections::HashMap<Vec<u8>, String>) -> Result<()> {
    let at = file.parent().context("a store of passwords is a file in a folder")?;
    fs::create_dir_all(at).with_context(|| format!("make {}", at.display()))?;
    let mut text = String::new();
    for (name, password) in saved {
        text.push_str(&hex::encode(name));
        text.push('\t');
        text.push_str(password);
        text.push('\n');
    }
    let name = file.file_name().expect("a store of passwords is a file").to_string_lossy().into_owned();
    let writing = at.join(format!("{name}.new"));
    match fs::remove_file(&writing) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).with_context(|| format!("take away {}", writing.display())),
        _ => {}
    }
    let mut made = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PASSWORDS_MODE)
        .open(&writing)
        .with_context(|| format!("make {}", writing.display()))?;
    made.write_all(text.as_bytes()).with_context(|| format!("write {}", writing.display()))?;
    made.sync_all().with_context(|| format!("write {}", writing.display()))?;
    fs::rename(&writing, file).with_context(|| format!("move {} over {}", writing.display(), file.display()))
}

/// The store the passwords are kept in on the data partition, where that
/// partition can be written, and `None` while it is still locked.
///
/// Whether it can be written is asked rather than whether its folder is
/// there: the folder stands in the image before the partition is unlocked,
/// and a write into it fails until then, so a folder that exists says
/// nothing about whether the passwords can be kept in it. A file is made
/// beside the store and taken away again, and what that answers is the
/// answer.
///
/// The partition being mounted is asked first, since writing into the folder
/// answers nothing while the ramdisk's own empty `/data` stands there: that
/// one takes the folder and the file both, so a probe finds the store
/// writable and the passwords are written where the real partition then
/// covers them up. A start whose data is still closed says so by `/data` not
/// being a mount point, and gets none.
fn safe_store() -> Option<PathBuf> {
    if !skyward_block::mount::is_mount_point(Path::new(DATA)).unwrap_or(false) {
        return None;
    }
    let at = Path::new(SAFE);
    fs::create_dir_all(at).ok()?;
    let probe = at.join(".probe");
    let wrote = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(PASSWORDS_MODE)
        .open(&probe)
        .and_then(|mut made| made.write_all(b"\n"));
    let _ = fs::remove_file(&probe);
    wrote.ok()?;
    Some(at.join(SAFE_FILE))
}

/// The passwords saved for networks, by the network's name, read from both
/// stores: the one on the data partition first, which is written once the
/// phone is unlocked and so is the newer of the two, and the one on persist
/// for the networks it has not got. A partition that will not read gives
/// none rather than failing the page that shows the networks.
pub fn saved_passwords() -> std::collections::HashMap<Vec<u8>, String> {
    let mut out = read_passwords(Path::new(SAFE).join(SAFE_FILE));
    let Ok(at) = persist() else { return out };
    for (ssid, password) in read_passwords(at.join(KEPT)) {
        out.entry(ssid).or_insert(password);
    }
    out
}

/// Remember `password` for the network called `ssid`, so that joining it
/// again does not ask for it again, and so that the WLAN comes up on it by
/// itself at the next start. Both stores are written where they can be: the
/// one on persist always, since that is what a start whose data is still
/// locked joins from, and the one on the data partition beside the networks
/// the phone's own system keeps, where that partition is unlocked, so that
/// the password is kept the way that system keeps its own. Where the
/// configuration says no password is to be kept, both are taken away instead
/// and nothing is written.
pub fn remember_password(ssid: &[u8], password: &str, remember: bool) -> Result<()> {
    if !remember {
        forget_passwords()?;
        return Ok(());
    }
    let at = persist()?;
    let file = at.join(KEPT);
    let mut saved = read_passwords(file.clone());
    saved.insert(ssid.to_vec(), password.to_string());
    write_passwords(&file, &saved)?;
    // One an earlier build wrote is as open as it was made: the file the
    // passwords are in is root's alone from here on.
    lock_passwords()?;
    if let Some(safe) = safe_store() {
        // A store that will not take the password is not a password lost,
        // since persist has it: it is the one the next start reads either
        // way, and this one is where a phone that stays unlocked finds it.
        let kept = (|| -> Result<()> {
            let mut saved = read_passwords(safe.clone());
            saved.insert(ssid.to_vec(), password.to_string());
            write_passwords(&safe, &saved)?;
            give_to_wifi(&safe)
        })();
        if let Err(e) = kept {
            let _ = skyward_sys::kmsg(&format!("the password for the network is kept on persist alone: {e:#}"));
        }
    }
    Ok(())
}

/// What the passwords kept for networks are worth at a start, and again the
/// moment the data partition comes open: whether any are kept at all, which
/// the configuration may say they are not, and the ones persist holds kept
/// where the phone's own system looks for them as well, which can be done
/// only once the data partition is unlocked. Where the switch says none is
/// kept, the ones kept before are taken away instead. Nothing is said where
/// there was nothing to do, since this is asked at every start and at every
/// opening of the partition; what fails says why in the kernel log and comes
/// back as an error as well, for a caller that runs once to tell of. How many
/// passwords were kept, or how many files taken away.
pub fn keep_passwords(remember: bool) -> Result<usize> {
    if !remember {
        return match forget_passwords() {
            Ok(0) => Ok(0),
            Ok(n) => {
                let _ = skyward_sys::kmsg(&format!("wlan: remember is off; the passwords kept before are taken away, in {n} file(s)"));
                Ok(n)
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("the passwords kept for networks are not taken away: {e:#}"));
                Err(e)
            }
        };
    }
    match move_passwords() {
        Ok(0) => Ok(0),
        Ok(n) => {
            let _ = skyward_sys::kmsg(&format!("wlan: {n} password(s) kept on persist are kept on the data partition too"));
            Ok(n)
        }
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("the passwords kept on persist are not kept on the data partition: {e:#}"));
            Err(e)
        }
    }
}

/// Take away the passwords kept for networks, from both stores: what the
/// switch that says none is to be kept leaves to be done, here and at each
/// start. How many files were taken away.
fn forget_passwords() -> Result<usize> {
    let mut files = vec![Path::new(SAFE).join(SAFE_FILE)];
    if let Ok(at) = persist() {
        files.push(at.join(KEPT));
    }
    let mut gone = 0;
    for file in files {
        match fs::remove_file(&file) {
            Ok(()) => gone += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("take away {}", file.display())),
        }
    }
    Ok(gone)
}

/// Give a file on the data partition, and the folder it stands in, to the
/// user the phone's own WLAN stack runs as: the folder is that stack's, and a
/// file standing in it is kept to the same owner as the networks it keeps
/// there itself.
fn give_to_wifi(file: &Path) -> Result<()> {
    if let Some(at) = file.parent() {
        std::os::unix::fs::chown(at, Some(WIFI), Some(WIFI)).with_context(|| format!("give {} to wifi", at.display()))?;
    }
    std::os::unix::fs::chown(file, Some(WIFI), Some(WIFI)).with_context(|| format!("give {} to wifi", file.display()))
}

/// Keep the passwords that persist holds in the store on the data partition
/// too, where that partition can be written and has not got them yet: once
/// the phone is unlocked they belong where its own system keeps its
/// networks. What persist holds stays, since the next start may be one whose
/// data partition is still locked. How many were kept.
fn move_passwords() -> Result<usize> {
    let Some(safe) = safe_store() else { return Ok(0) };
    let Ok(at) = persist() else { return Ok(0) };
    let mut kept = read_passwords(safe.clone());
    let mut moved = 0;
    for (ssid, password) in read_passwords(at.join(KEPT)) {
        if !kept.contains_key(&ssid) {
            kept.insert(ssid, password);
            moved += 1;
        }
    }
    if moved > 0 {
        write_passwords(&safe, &kept)?;
        give_to_wifi(&safe)?;
    }
    Ok(moved)
}

/// Give the file the passwords are kept in on persist a mode no one but root
/// reads, where an earlier build wrote it open to every user of the phone.
/// The one on the data partition needs no such looking after: it is made
/// anew with that mode each time it is written.
fn lock_passwords() -> Result<()> {
    let at = persist()?;
    let file = at.join(KEPT);
    if !file.exists() {
        return Ok(());
    }
    let mode = fs::metadata(&file).with_context(|| format!("look at {}", file.display()))?.permissions().mode();
    if mode & 0o077 == 0 {
        return Ok(());
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(PASSWORDS_MODE)).with_context(|| format!("keep {} to root", file.display()))?;
    skyward_sys::kmsg(&format!("the passwords for networks are kept to root: {} was {:o}, is {:o}", file.display(), mode, PASSWORDS_MODE))
}

/// How long the driver may take to make its interface, the chip's firmware
/// loading meanwhile.
const INTERFACE_WAIT: Duration = Duration::from_secs(20);

/// How often the interface is looked for, and asked to be taken up.
const INTERFACE_POLL: Duration = Duration::from_millis(100);

/// How long the supplicant may take to open its control socket.
const SOCKET_WAIT: Duration = Duration::from_secs(10);

/// How long the supplicant gets to end once asked to.
const END_WAIT: Duration = Duration::from_secs(3);

/// How often a network joined is read for its signal.
const POLL: Duration = Duration::from_secs(5);

/// How often what went over the interface is counted, for how fast it
/// goes.
const TRAFFIC: Duration = Duration::from_secs(1);

/// How long after the network gave no address it is asked again.
const RETRY: Duration = Duration::from_secs(10);

/// How long after a scan left no network joined the WLAN scans again: the
/// one the phone is to be on may not be in range yet, and a cold driver may
/// have read none the first time. The wait rises and stays at its longest,
/// so that a phone left out of range says so once a minute rather than once
/// a scan.
const RETRIES: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(30)];

/// What the screen asks of the WLAN.
pub enum Command {
    On,
    Off,
    Scan,
    /// The networks every scan from here on asks for by name: those that
    /// hide their names, which no scan finds otherwise.
    Named(Vec<Vec<u8>>),
    /// The networks the pages keep, with what they were joined with: the
    /// ones this thread joins by itself where the file on persist does not
    /// have them, as after a start whose pages were given them back.
    Kept(Vec<Saved>),
    /// Join a network, one `hidden` from the scans as it was joined
    /// before among them.
    Join { ssid: Vec<u8>, name: String, security: Security, password: String, hidden: bool },
    Leave,
}

/// What comes to the thread: a command, how asking for an address went,
/// how far the network joined reaches, the time the servers on the
/// internet gave or why they gave none, or that the screen has let the
/// thread go.
enum Inbox {
    Command(Command),
    Address(u64, Result<Asked>),
    Reach(u64, Reach),
    Time(Result<Time>),
    End,
}

enum Asked {
    Got(Lease),
    Kept(Kept),
}

/// What the thread tells the screen: how the WLAN stands, how fast data
/// went over it in the last second, that the network asked for is joined,
/// with what it was joined with, or that the system clock was set to the
/// time a server gave.
enum Report {
    Wlan(Wlan),
    Traffic(Traffic),
    Joined(Saved),
    Clock,
}

/// What the thread told since it was last asked.
#[derive(Default)]
pub struct Said {
    /// How the WLAN stands now.
    pub wlan: Option<Wlan>,
    /// How fast data went over it in the last second.
    pub traffic: Option<Traffic>,
    /// The networks joined, in the order they were, each with what it was
    /// joined with.
    pub joined: Vec<Saved>,
    /// Whether the system clock was set.
    pub clock_set: bool,
}

pub struct Worker {
    /// What the thread is asked, each of which wakes it.
    inbox: Teller<Inbox>,
    /// What the screen is told. The thread is waited for once it has been
    /// asked to end.
    worker: worker::Worker<Report>,
}

impl Worker {
    /// Start the thread, with the WLAN off. `modules` are the folders the
    /// driver's modules are found in, `libraries` the bundle of the vendor
    /// interface's libraries, and `servers` where the DNS servers the
    /// network gives are kept for whoever looks names up.
    pub fn start(cfg: Config, modules: Vec<PathBuf>, libraries: Option<PathBuf>, servers: Servers) -> Result<Worker> {
        let (inbox, asked) = worker::telling().context("make the WLAN thread's inbox")?;
        let back = inbox.clone();
        let worker = worker::Worker::start("wlan", move |tell| {
            let mut s = Station {
                cfg,
                modules,
                libraries,
                servers,
                state: Wlan::default(),
                running: None,
                sought: Sought::default(),
                named: Vec::new(),
                trying: None,
                tries: 0,
                scan_at: None,
                kept: Vec::new(),
                back,
                tell,
            };
            s.run(&asked);
        })?;
        Ok(Worker { inbox, worker })
    }

    pub fn send(&self, c: Command) {
        self.inbox.tell(Inbox::Command(c));
    }

    /// Readable while the screen has something to be told.
    pub fn fd(&self) -> RawFd {
        self.worker.fd()
    }

    /// What the thread told since the last call.
    pub fn told(&self) -> Said {
        let mut said = Said::default();
        for report in self.worker.events() {
            match report {
                Report::Wlan(w) => said.wlan = Some(w),
                Report::Traffic(t) => said.traffic = Some(t),
                Report::Joined(network) => said.joined.push(network),
                Report::Clock => said.clock_set = true,
            }
        }
        said
    }
}

impl Drop for Worker {
    /// The WLAN goes off with the thread.
    fn drop(&mut self) {
        self.inbox.tell(Inbox::End);
    }
}

/// The supplicant running, and the address the network gave.
struct Running {
    /// The supplicant this thread started, or `None` when it adopted one
    /// another process left up.
    child: Option<Child>,
    control: Control,
    monitor: Control,
    mac: [u8; 6],
    found: Vec<Bss>,
    lease: Option<Held>,
    /// The thread asking for an address or to keep one, and its number;
    /// what an earlier one answers is let go.
    asking: Option<(u64, Arc<AtomicBool>)>,
    asked: u64,
    /// The number of the last look at how far the network reaches; what an
    /// earlier one finds is let go.
    probed: u64,
    /// When to ask for an address again after the network gave none.
    retry_at: Option<Instant>,
    polled_at: Instant,
    /// What had gone over the interface when last counted, while it has an
    /// address.
    counted: Option<Counted>,
}

/// The interface's totals in and out, in bytes, and when they were read.
#[derive(Clone, Copy)]
struct Counted {
    at: Instant,
    rx: u64,
    tx: u64,
}

/// A lease, when it was given, and how far keeping it has come: 0 asks its
/// server at the renewal time, 1 any server at the rebinding time, 2 lets
/// it go when it runs out.
struct Held {
    lease: Lease,
    at: Instant,
    phase: u8,
}

impl Held {
    fn due(&self) -> Instant {
        let after = match self.phase {
            0 => self.lease.renew,
            1 => self.lease.rebind,
            _ => self.lease.seconds,
        };
        self.at + Duration::from_secs(after.into())
    }
}

struct Station {
    cfg: Config,
    modules: Vec<PathBuf>,
    libraries: Option<PathBuf>,
    servers: Servers,
    state: Wlan,
    running: Option<Running>,
    /// Whether the system clock has been set from the network, which a
    /// WLAN turned off and on again does not undo.
    sought: Sought,
    /// The networks each scan asks for by name.
    named: Vec<Vec<u8>>,
    /// What the network chosen is being joined with, until it is joined
    /// and the screen is told so, or it refuses the password.
    trying: Option<Saved>,
    /// How many scans in a row left no network joined, and when the next
    /// one is due.
    tries: usize,
    scan_at: Option<Instant>,
    /// The networks the pages keep, which this thread joins by itself beside
    /// those the file on persist holds.
    kept: Vec<Saved>,
    /// What a thread asking for an address, looking how far the network
    /// reaches, or asking the time, answers to: the thread's own inbox.
    back: Teller<Inbox>,
    tell: Teller<Report>,
}

impl Station {
    fn run(&mut self, asked: &worker::Told<Inbox>) {
        let mut told = self.state.clone();
        loop {
            let mut fds = vec![libc::pollfd { fd: asked.fd(), events: libc::POLLIN, revents: 0 }];
            if let Some(r) = &self.running {
                fds.push(libc::pollfd { fd: r.monitor.fd(), events: libc::POLLIN, revents: 0 });
            }
            let timeout = self.next().map_or(-1, |at| at.saturating_duration_since(Instant::now()).as_millis().min(60_000) as i32);
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) } < 0 {
                let e = std::io::Error::last_os_error();
                assert_eq!(e.kind(), std::io::ErrorKind::Interrupted, "poll the WLAN thread's inputs: {e}");
            }
            for message in asked.take() {
                match message {
                    Inbox::Command(c) => self.command(c),
                    Inbox::Address(n, answer) => self.addressed(n, answer),
                    Inbox::Reach(n, reach) => self.reached(n, reach),
                    Inbox::Time(answer) => self.timed(answer),
                    Inbox::End => return self.off(),
                }
            }
            self.listen();
            self.timers();
            if self.state != told {
                told = self.state.clone();
                self.tell.tell(Report::Wlan(told.clone()));
            }
        }
    }

    /// The soonest a timer is due.
    fn next(&self) -> Option<Instant> {
        let r = self.running.as_ref()?;
        let poll = matches!(self.state.joined, Some(Joined { stage: Stage::Connected(_), .. })).then(|| r.polled_at + POLL);
        let count = r.lease.as_ref().map(|_| r.counted.map_or_else(Instant::now, |c| c.at + TRAFFIC));
        [r.lease.as_ref().filter(|_| r.asking.is_none()).map(Held::due), r.retry_at, poll, count, self.scan_at].into_iter().flatten().min()
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::On => self.on(),
            Command::Off => self.off(),
            Command::Scan => {
                if let Some(r) = &self.running {
                    // A scan under way answers FAIL-BUSY, and its results
                    // come all the same.
                    match r.control.ask(&supplicant::scan_command(&self.named)) {
                        Ok(answer) if matches!(answer.trim_end(), "OK" | "FAIL-BUSY") => {}
                        Ok(answer) => {
                            let _ = skyward_sys::kmsg(&format!("wpa_supplicant did not scan: {}", answer.trim_end()));
                        }
                        Err(e) => self.lost(e),
                    }
                }
            }
            Command::Named(named) => self.named = named,
            Command::Kept(networks) => {
                let again = self.kept.is_empty() && !networks.is_empty();
                self.kept = networks;
                // The first networks the pages keep are looked for at once:
                // one of them may be the one the phone is to be on, and no
                // scan has found it since it was kept.
                if again && self.running.is_some() && self.state.joined.is_none() {
                    self.command(Command::Scan);
                }
            }
            Command::Join { ssid, name, security, password, hidden } => {
                self.unaddress();
                // One the last scan did not see may hide its name, as one
                // added by hand may; one that hid it before still does,
                // though a scan that asked for it by name has found it.
                let seen = self.running.as_ref().is_some_and(|r| r.found.iter().any(|b| b.ssid == ssid));
                let with = Saved { ssid: ssid.clone(), security, password: Secret(password), hidden: hidden || !seen };
                let mut joined = Joined { ssid, name, security, stage: Stage::Joining };
                self.trying = match self.join(&with) {
                    Ok(()) => Some(with),
                    Err(e) => {
                        let _ = skyward_sys::kmsg(&format!("joining {} failed: {e:#}", joined.name));
                        joined.stage = Stage::Failed;
                        None
                    }
                };
                self.state.joined = Some(joined);
            }
            Command::Leave => {
                self.unaddress();
                if let Some(r) = &self.running
                    && let Err(e) = r.control.order("REMOVE_NETWORK all")
                {
                    self.lost(e);
                }
                self.trying = None;
                self.state.joined = None;
            }
        }
    }

    fn on(&mut self) {
        if self.running.is_some() {
            return;
        }
        // The file the passwords are kept in is corrected where an earlier
        // build wrote it open to every user of the phone, whether or not a
        // network is joined at this start.
        if let Err(e) = lock_passwords() {
            let _ = skyward_sys::kmsg(&format!("the passwords for networks are not kept to root: {e:#}"));
        }
        self.keep();
        self.state.power = Power::Starting;
        self.tell.tell(Report::Wlan(self.state.clone()));
        match self.start() {
            Ok(r) => {
                self.running = Some(r);
                self.state.power = Power::On;
                self.command(Command::Scan);
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("the WLAN did not come up: {e:#}"));
                self.state.power = Power::Failed(format!("{e:#}"));
            }
        }
    }

    /// What the passwords kept for networks are worth at this start: what
    /// [`keep_passwords`] says of them, said once here since what it says of
    /// the stores stands until the next one. The pages ask the same of it
    /// again when the data partition comes open.
    fn keep(&self) {
        let _ = keep_passwords(self.cfg.remember);
    }

    fn start(&self) -> Result<Running> {
        bring_up(&self.cfg, &self.modules)?;
        let socket = Path::new(HOME).join("sockets").join(&self.cfg.interface);
        // Adopt a supplicant another process left up (`recovery wlan
        // --keep`): a second one would take the network down with it.
        if socket.exists() {
            let existing = (|| -> Result<(Control, Control)> {
                let control = Control::open(&socket)?;
                ensure!(control.ask("PING")?.trim_end() == "PONG", "wpa_supplicant does not answer PING");
                let monitor = Control::open(&socket)?;
                monitor.attach()?;
                Ok((control, monitor))
            })();
            if let Ok((control, monitor)) = existing {
                if let Ok(mac) = iface::hardware_address(&self.cfg.interface) {
                    return Ok(Running {
                        child: None,
                        control,
                        monitor,
                        mac,
                        found: Vec::new(),
                        lease: None,
                        asking: None,
                        asked: 0,
                        probed: 0,
                        retry_at: None,
                        polled_at: Instant::now(),
                        counted: None,
                    });
                }
            }
        }
        let mut child = start_supplicant(&self.cfg, self.libraries.as_deref())?;
        let connected = (|| -> Result<(Control, Control)> {
            let control = Control::open(&socket)?;
            ensure!(control.ask("PING")?.trim_end() == "PONG", "wpa_supplicant does not answer PING");
            let monitor = Control::open(&socket)?;
            monitor.attach()?;
            Ok((control, monitor))
        })();
        let (control, monitor) = match connected {
            Ok(both) => both,
            Err(e) => {
                end(&mut child, None);
                return Err(e);
            }
        };
        let mac = iface::hardware_address(&self.cfg.interface)?;
        Ok(Running {
            child: Some(child),
            control,
            monitor,
            mac,
            found: Vec::new(),
            lease: None,
            asking: None,
            asked: 0,
            probed: 0,
            retry_at: None,
            polled_at: Instant::now(),
            counted: None,
        })
    }

    fn off(&mut self) {
        self.unaddress();
        self.tries = 0;
        self.scan_at = None;
        if let Some(mut r) = self.running.take() {
            match r.child.take() {
                Some(mut child) => end(&mut child, Some(&r.control)),
                // Adopted from another process: only this screen's hold
                // on it goes; TERMINATE would take the network the UI
                // just adopted down with it.
                None => {}
            }
        }
        if let Err(e) = iface::set_up(&self.cfg.interface, false) {
            let _ = skyward_sys::kmsg(&format!("{e:#}"));
        }
        self.trying = None;
        self.state = Wlan::default();
        let _ = fs::remove_file(state_path());
    }

    /// The supplicant no longer answers: the WLAN is off, and why is said.
    fn lost(&mut self, e: anyhow::Error) {
        let _ = skyward_sys::kmsg(&format!("the WLAN went away: {e:#}"));
        self.off();
        self.state.power = Power::Failed(format!("{e:#}"));
    }

    fn join(&self, with: &Saved) -> Result<()> {
        let r = self.running.as_ref().context("the WLAN is off")?;
        r.control.order("REMOVE_NETWORK all")?;
        let id: u32 = r.control.ask("ADD_NETWORK")?.trim().parse().context("wpa_supplicant numbered the network with no number")?;
        for c in supplicant::network_commands(id, &with.ssid, with.security, &with.password.0, with.hidden)? {
            r.control.order(&c)?;
        }
        r.control.order(&format!("SELECT_NETWORK {id}"))
    }

    /// Read what the supplicant has told.
    fn listen(&mut self) {
        let Some(r) = &self.running else { return };
        let messages = match r.monitor.messages() {
            Ok(m) => m,
            Err(e) => return self.lost(e),
        };
        for m in messages {
            let Some(told) = supplicant::event(&m) else { continue };
            match told {
                Told::ScanResults => {
                    if let Err(e) = self.read_scan() {
                        return self.lost(e);
                    }
                }
                Told::ScanFailed => {}
                Told::Terminating => return self.lost(anyhow::anyhow!("wpa_supplicant ended")),
                other => self.joining(&other),
            }
        }
    }

    fn read_scan(&mut self) -> Result<()> {
        let mut found = Vec::new();
        let mut first = 0;
        loop {
            let r = self.running.as_mut().expect("scan results come from a supplicant running");
            let page = supplicant::bss_list(&r.control.ask(&supplicant::bss_command(first))?)?;
            let Some(last) = page.last() else { break };
            first = last.id + 1;
            found.extend(page);
        }
        self.state.networks = wlan::networks(&found);
        if let Some(r) = &mut self.running {
            r.found = found;
        }
        // Reach a saved network without the page being used: the first
        // scan after the WLAN comes up joins the strongest whose password
        // is kept.
        self.auto_join();
        self.schedule_scan();
        Ok(())
    }

    /// Look again after a while, where the scan left no network joined or
    /// the join failed: the network the phone is to be on may come into
    /// range, and a cold driver may read none the first time. A password
    /// kept for nothing at all is not looked again for: the pages' own scan
    /// and their joins come through the inbox either way.
    fn schedule_scan(&mut self) {
        let settled = matches!(&self.state.joined, Some(j) if !matches!(j.stage, Stage::Failed | Stage::NotFound));
        let none_given = self.cfg.networks.is_empty() && saved_passwords().is_empty() && self.kept.iter().all(|n| n.password.0.is_empty());
        if settled || none_given {
            self.tries = 0;
            self.scan_at = None;
            return;
        }
        let wait = RETRIES[self.tries.min(RETRIES.len() - 1)];
        // Said once, where the network last joined went away: what follows
        // looks again every half minute until one is joined, and a phone
        // left out of range says nothing more of it.
        if self.tries == 0 {
            let _ = skyward_sys::kmsg(&format!("wlan: no network joined yet; scanning again in {} s", wait.as_secs()));
        }
        self.tries += 1;
        self.scan_at = Some(Instant::now() + wait);
    }

    /// Join the strongest network whose password is already saved, when
    /// none is joined yet or the last try found nothing. A network the
    /// scan did not see is probed as hidden, which is how an access point
    /// that hides its name answers; a password that does not work is not
    /// tried again each scan.
    fn auto_join(&mut self) {
        // A try that failed to find the network or the supplicant is worth
        // repeating on the next scan; a wrong password is not.
        match &self.state.joined {
            Some(j) if matches!(j.stage, Stage::Failed | Stage::NotFound) => {
                if self.tries == 0 {
                    let _ = skyward_sys::kmsg(&format!("auto-join: retrying after {:?}", j.stage));
                }
                self.state.joined = None;
            }
            Some(_) => return,
            None => {}
        }
        let mut saved = saved_passwords();
        // The networks the configuration gives a password for are joined as
        // ones joined on the page are, so that a recovery comes up on a
        // network nothing has joined yet.
        for preset in &self.cfg.networks {
            saved.entry(preset.ssid.as_bytes().to_vec()).or_insert_with(|| preset.password.clone());
        }
        // So are the networks the pages keep, where the file on persist has
        // none of them: the pages and this thread are one fact, not two.
        for network in &self.kept {
            if !network.password.0.is_empty() {
                saved.entry(network.ssid.clone()).or_insert_with(|| network.password.0.clone());
            }
        }
        if saved.is_empty() {
            let _ = skyward_sys::kmsg("auto-join: no saved passwords");
            return;
        }
        // A network the scan saw comes first, strongest first; the one the
        // configuration names ahead of those, while it is in range and its
        // password is kept. One the scan did not see is still worth a hidden
        // probe, as the page does by hand.
        let prefer = self.cfg.prefer.as_ref().map(|name| name.as_bytes().to_vec()).filter(|name| saved.contains_key(name));
        let seen = prefer
            .as_ref()
            .and_then(|name| self.state.networks.iter().find(|n| &n.ssid == name))
            .or_else(|| self.state.networks.iter().find(|n| saved.contains_key(&n.ssid)))
            .cloned();
        if let (Some(name), Some(found)) = (&prefer, &seen)
            && &found.ssid != name
        {
            let _ = skyward_sys::kmsg(&format!("wlan: {} is not in range; joining {}", String::from_utf8_lossy(name), found.name));
        }
        let target = match seen {
            Some(n) => Some((n.ssid, n.name, n.security, false)),
            None => match saved.keys().find(|ssid| !self.state.networks.iter().any(|n| &n.ssid == *ssid)).cloned() {
                Some(unseen) => {
                    let name = String::from_utf8_lossy(&unseen).into_owned();
                    // A network the pages keep says how it is protected, and
                    // whether it hides its name; the file on persist holds
                    // nothing but the password.
                    let page = self.kept.iter().find(|n| n.ssid == unseen);
                    Some((unseen, name, page.map_or(Security::Psk, |n| n.security), page.is_none_or(|n| n.hidden)))
                }
                None => None,
            },
        };
        let Some((ssid, name, security, hidden)) = target else {
            let seen: Vec<String> = self.state.networks.iter().map(|n| n.name.clone()).collect();
            let kept: Vec<String> = saved.keys().map(|k| String::from_utf8_lossy(k).into_owned()).collect();
            if self.tries == 0 {
                let _ = skyward_sys::kmsg(&format!("auto-join: none of {seen:?} is in {kept:?}"));
            }
            return;
        };
        let Some(password) = saved.get(&ssid).cloned() else { return };
        let record = Saved { ssid: ssid.clone(), security, password: Secret(password), hidden };
        let mut joined = Joined { ssid, name, security, stage: Stage::Joining };
        // What the network is joined with is told to the screen once the keys
        // are agreed, as a join asked for on the page is: that is what keeps
        // the network for the start after this one, in the file the pages
        // keep theirs in. Without it the WLAN comes up, joins, and is gone
        // again at the next start.
        self.trying = match self.join(&record) {
            Ok(()) => {
                let _ = skyward_sys::kmsg(&format!("auto-joining {}{}", joined.name, if hidden { " (hidden)" } else { "" }));
                Some(record)
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("auto-joining {} failed: {e:#}", joined.name));
                joined.stage = Stage::Failed;
                None
            }
        };
        self.state.joined = Some(joined);
    }

    fn joining(&mut self, told: &Told) {
        let Some(j) = &mut self.state.joined else { return };
        match j.on(told) {
            Next::Show => {}
            // The keys are agreed, so the password is the network's: the
            // screen is told what joined it, once for each time it was
            // asked for.
            Next::Address => {
                if let Some(with) = self.trying.take() {
                    self.tell.tell(Report::Joined(with));
                }
                self.ask_address()
            }
            Next::Unaddress => self.unaddress(),
            Next::Forget => {
                self.trying = None;
                if let Some(r) = &self.running
                    && let Err(e) = r.control.order("REMOVE_NETWORK all")
                {
                    self.lost(e);
                }
            }
        }
    }

    /// Ask the network for an address, on a thread of its own.
    fn ask_address(&mut self) {
        let interface = self.cfg.interface.clone();
        let back = self.back.clone();
        let Some(r) = &mut self.running else { return };
        r.retry_at = None;
        if let Some((_, stop)) = r.asking.take() {
            stop.store(true, Ordering::Relaxed);
        }
        r.asked += 1;
        let n = r.asked;
        let stop = Arc::new(AtomicBool::new(false));
        r.asking = Some((n, stop.clone()));
        let mac = r.mac;
        let keeping = r.lease.as_ref().map(|h| (h.lease.clone(), h.phase));
        thread::spawn(move || {
            let answer = match keeping {
                None => dhcp::obtain(&interface, mac, &stop).map(Asked::Got),
                Some((lease, phase)) => dhcp::keep(&interface, mac, &lease, phase > 0, &stop).map(Asked::Kept),
            };
            back.tell(Inbox::Address(n, answer));
        });
    }

    fn addressed(&mut self, n: u64, answer: Result<Asked>) {
        let Some(r) = &mut self.running else { return };
        if r.asking.as_ref().map(|(m, _)| *m) != Some(n) {
            return;
        }
        r.asking = None;
        let lease = match answer {
            Ok(Asked::Got(lease)) | Ok(Asked::Kept(Kept::Kept(lease))) => lease,
            Ok(Asked::Kept(Kept::Unanswered)) => {
                if let Some(h) = &mut r.lease {
                    h.phase += 1;
                }
                return;
            }
            Ok(Asked::Kept(Kept::Refused)) => {
                self.unaddress();
                return self.ask_address();
            }
            Err(e) if e.is::<skyward_net::Stopped>() => return,
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("no address: {e:#}"));
                r.retry_at = Some(Instant::now() + RETRY);
                if let Some(j) = &mut self.state.joined {
                    j.stage = Stage::NoAddress(format!("{e:#}"));
                }
                return;
            }
        };
        let same = r.lease.as_ref().is_some_and(|h| (h.lease.address, h.lease.mask, h.lease.router) == (lease.address, lease.mask, lease.router));
        if !same
            && let Err(e) = iface::configure(&self.cfg.interface, lease.address, lease.mask, lease.router)
        {
            let _ = skyward_sys::kmsg(&format!("{e:#}"));
            r.retry_at = Some(Instant::now() + RETRY);
            if let Some(j) = &mut self.state.joined {
                j.stage = Stage::NoAddress(format!("{e:#}"));
            }
            return;
        }
        let _ = skyward_sys::kmsg(&format!(
            "{} has {} ({}) through {:?} for {} s, kept again after {} s",
            self.cfg.interface, lease.address, lease.mask, lease.router, lease.seconds, lease.renew
        ));
        // One line for whoever reads the kernel log to find: the network
        // joined, and what it gave.
        if let Some(Joined { name, .. }) = &self.state.joined {
            let _ = skyward_sys::kmsg(&format!(
                "wlan: joined {} ip={} gw={} dns={}",
                name,
                lease.address,
                lease.router.map(|r| r.to_string()).unwrap_or_else(|| "none".into()),
                lease.dns.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(",")
            ));
        }
        *self.servers.lock().expect("the DNS servers are not held by a thread that panicked") = lease.dns.clone();
        // Left for other processes (recovery magisk --check) that cannot
        // see this worker's memory.
        let dns_file = std::path::Path::new(skyward_sys::RUN).join("wlan-dns");
        let _ = std::fs::create_dir_all(skyward_sys::RUN);
        let _ = std::fs::write(
            &dns_file,
            lease
                .dns
                .iter()
                .map(|ip| ip.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let mut link = Link::new(&lease, r.mac);
        // An address kept keeps how far its network was found to reach; a
        // new one has it looked at.
        link.reach = match &self.state.joined {
            Some(Joined { stage: Stage::Connected(had), .. }) if same => had.reach.clone(),
            _ => None,
        };
        let look = link.reach.is_none().then(|| lease.dns.clone());
        r.lease = Some(Held { lease, at: Instant::now(), phase: 0 });
        if let Some(j) = &mut self.state.joined {
            j.stage = Stage::Connected(link.clone());
            save_state(j);
        }
        if let Some(dns) = look {
            self.probe(dns);
        }
        self.poll_link();
        if let Some(Joined { stage: Stage::Connected(_), .. }) = &self.state.joined {
            if let Some(j) = &self.state.joined {
                save_state(j);
            }
        }
    }

    /// Look how far the network joined reaches, on a thread of its own, the
    /// page's name looked up in the network's own DNS servers, `dns`.
    fn probe(&mut self, dns: Vec<Ipv4Addr>) {
        let (page, back) = (self.cfg.probe.clone(), self.back.clone());
        let Some(r) = &mut self.running else { return };
        r.probed += 1;
        let n = r.probed;
        thread::spawn(move || {
            let reach = reach::probe(&page, &dns);
            back.tell(Inbox::Reach(n, reach));
        });
    }

    fn reached(&mut self, n: u64, reach: Reach) {
        if self.running.as_ref().is_none_or(|r| r.probed != n) {
            return;
        }
        let Some(Joined { stage: Stage::Connected(link), .. }) = &mut self.state.joined else { return };
        let _ = skyward_sys::kmsg(&format!("the network on {} {reach}", self.cfg.interface));
        let online = reach == Reach::Online;
        link.reach = Some(reach);
        if online {
            self.ask_time();
        }
    }

    /// Whether the network joined was found to reach the internet.
    fn online(&self) -> bool {
        matches!(&self.state.joined, Some(Joined { stage: Stage::Connected(link), .. }) if link.reach == Some(Reach::Online))
    }

    /// The network joined reaches the internet: unless the system clock
    /// was set from it already, or the servers are being asked, ask them
    /// the time on a thread of its own, their names looked up in the
    /// network's own DNS servers.
    fn ask_time(&mut self) {
        let Some(dns) = self.running.as_ref().and_then(|r| r.lease.as_ref()).map(|h| h.lease.dns.clone()) else { return };
        if !self.sought.online() {
            return;
        }
        let back = self.back.clone();
        thread::spawn(move || back.tell(Inbox::Time(sntp::query(&dns))));
    }

    /// The servers gave the time, which the system clock is set to and
    /// the screen told of, or gave none: they are asked again when a
    /// network is next found to reach the internet, and at once where one
    /// was while they were being asked. A time got is the time whatever
    /// has become of the network since.
    fn timed(&mut self, answer: Result<Time>) {
        let set = answer.and_then(|time| {
            let stood = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let now = time.now();
            skyward_sys::clock::set(now)?;
            Ok(format!("clock set to {} ms, as {} at stratum {} gave it; it stood at {} ms", now.as_millis(), time.server, time.stratum, stood.as_millis()))
        });
        match set {
            Ok(done) => {
                let _ = skyward_sys::kmsg(&done);
                self.sought.set();
                self.tell.tell(Report::Clock);
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("clock not set from the network: {e:#}"));
                if self.sought.failed() && self.online() {
                    self.ask_time();
                }
            }
        }
    }

    /// Give the address back, and stop asking for one or keeping it.
    fn unaddress(&mut self) {
        let Some(r) = &mut self.running else { return };
        r.retry_at = None;
        if let Some((_, stop)) = r.asking.take() {
            stop.store(true, Ordering::Relaxed);
        }
        if r.lease.take().is_some()
            && let Err(e) = iface::unconfigure(&self.cfg.interface)
        {
            let _ = skyward_sys::kmsg(&format!("{e:#}"));
        }
        // Nothing goes over a network left, and counting starts afresh on
        // the next one.
        if r.counted.take().is_some() {
            self.tell.tell(Report::Traffic(Traffic::default()));
        }
        self.servers.lock().expect("the DNS servers are not held by a thread that panicked").clear();
        // The file that stands in for those servers goes with them: a reader
        // that found the WLAN's old servers there would go on asking a
        // resolver nothing reaches any more, and never fall through to the
        // cellular data call's own.
        let _ = fs::remove_file(Path::new(skyward_sys::RUN).join("wlan-dns"));
    }

    fn timers(&mut self) {
        let now = Instant::now();
        // The last scan left no network joined: look again, as the page
        // would where its scan button was touched.
        if self.scan_at.is_some_and(|at| now >= at) {
            self.scan_at = None;
            if self.running.is_some() {
                self.command(Command::Scan);
            }
        }
        let Some(r) = &mut self.running else { return };
        if r.retry_at.is_some_and(|at| now >= at) {
            r.retry_at = None;
            return self.ask_address();
        }
        if r.asking.is_none()
            && let Some(h) = &r.lease
            && now >= h.due()
        {
            if h.phase >= 2 {
                // The lease ran out with no server to keep it.
                self.unaddress();
                if let Some(j) = &mut self.state.joined {
                    j.stage = Stage::Addressing;
                }
            }
            return self.ask_address();
        }
        if now >= r.polled_at + POLL {
            self.poll_link();
        }
        if let Some(r) = &self.running
            && r.lease.is_some()
            && r.counted.is_none_or(|c| now >= c.at + TRAFFIC)
        {
            self.count(now);
        }
    }

    /// Read what has gone over the interface, and tell how fast it went
    /// since the last reading.
    fn count(&mut self, now: Instant) {
        let stats = Path::new("/sys/class/net").join(&self.cfg.interface).join("statistics");
        let read = |name: &str| -> Result<u64> {
            let path = stats.join(name);
            let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
            text.trim().parse().with_context(|| format!("{} holds no count", path.display()))
        };
        let (rx, tx) = match (read("rx_bytes"), read("tx_bytes")) {
            (Ok(rx), Ok(tx)) => (rx, tx),
            (Err(e), _) | (_, Err(e)) => return self.lost(e),
        };
        let Some(r) = &mut self.running else { return };
        if let Some(c) = r.counted {
            let secs = now.duration_since(c.at).as_secs_f64();
            let rate = |total: u64, before: u64| (total.saturating_sub(before) as f64 / secs).round() as u64;
            self.tell.tell(Report::Traffic(Traffic { rx: rate(rx, c.rx), tx: rate(tx, c.tx) }));
        }
        r.counted = Some(Counted { at: now, rx, tx });
    }

    /// Read the network joined for its signal and speed.
    fn poll_link(&mut self) {
        let Some(r) = &mut self.running else { return };
        r.polled_at = Instant::now();
        let Some(Joined { stage: Stage::Connected(link), .. }) = &mut self.state.joined else { return };
        // A plain STATUS has Android's supplicant tell every listener again
        // that the network is connected; this one leaves that out.
        let (signal, status) = match (r.control.ask("SIGNAL_POLL"), r.control.ask("STATUS-NO_EVENTS")) {
            (Ok(signal), Ok(status)) => (signal, status),
            (Err(e), _) | (_, Err(e)) => return self.lost(e),
        };
        let fields = supplicant::fields(&signal);
        if let Some(rssi) = fields.get("RSSI").and_then(|v| v.parse().ok()) {
            link.signal = rssi;
        }
        if let Some(f) = fields.get("FREQUENCY").and_then(|v| v.parse().ok()) {
            link.frequency = f;
        }
        link.speed = fields.get("LINKSPEED").and_then(|v| v.parse().ok());
        link.generation = supplicant::fields(&status).get("wifi_generation").and_then(|v| v.parse().ok());
    }
}

/// Load the driver where its interface is not there yet, and bring the
/// interface up.
fn bring_up(cfg: &Config, modules: &[PathBuf]) -> Result<()> {
    let net = Path::new("/sys/class/net").join(&cfg.interface);
    if !net.exists() {
        for file in &cfg.firmware {
            place(file)?;
        }
        if !cfg.pre_modules.is_empty() {
            for path in skyward_modules::load(modules, &cfg.pre_modules)? {
                skyward_sys::kmsg(&format!("loaded {}", path.display()))?;
            }
            for w in &cfg.pre_writes {
                fs::write(&w.path, &w.value).with_context(|| format!("write {} to {}", w.value, w.path))?;
            }
        }
        for path in skyward_modules::load(modules, &cfg.modules)? {
            skyward_sys::kmsg(&format!("loaded {}", path.display()))?;
        }
        for w in &cfg.writes {
            fs::write(&w.path, &w.value).with_context(|| format!("write {} to {}", w.value, w.path))?;
        }
    }
    let until = Instant::now() + INTERFACE_WAIT;
    while !net.exists() {
        ensure!(Instant::now() < until, "the driver made no {} in {} seconds", cfg.interface, INTERFACE_WAIT.as_secs());
        thread::sleep(INTERFACE_POLL);
    }
    // The driver makes its interface before it will take it up: on a cold
    // start it is still handing the chip its firmware, and the open answers
    // busy until that ends, seconds after the interface appears. Waiting
    // for the interface alone left the first try to fail, and the screen to
    // say so until the WLAN was asked for a second time.
    loop {
        match iface::set_up(&cfg.interface, true) {
            Ok(()) => return Ok(()),
            Err(e) if !still_coming_up(&e) || Instant::now() >= until => return Err(e),
            Err(_) => thread::sleep(INTERFACE_POLL),
        }
    }
}

/// Whether what the driver answered says it has the interface but is not
/// ready to have it taken up yet.
fn still_coming_up(e: &anyhow::Error) -> bool {
    e.chain().filter_map(|c| c.downcast_ref::<std::io::Error>()).any(|io| io.raw_os_error() == Some(libc::EBUSY))
}

/// Put a file the driver asks for where the firmware loader looks. One the
/// phone may be without is passed over where the phone has none, and the
/// loader then tells the driver so, as it does in the phone's own system.
fn place(file: &Firmware) -> Result<()> {
    let to = Path::new(FIRMWARE).join(&file.name);
    let dir = to.parent().expect("a firmware file is in a folder");
    fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    let held = |path: &Path| match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if file.optional && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let bytes = match &file.partition {
        None => held(Path::new(&file.path)).with_context(|| format!("read {}", file.path))?,
        Some(partition) => {
            let at = Path::new(PARTITIONS).join(partition);
            fs::create_dir_all(&at).with_context(|| format!("make {}", at.display()))?;
            skyward_block::mount::mount_ro(&Path::new(skyward_block::BY_NAME).join(partition), &at)?;
            let read = held(&at.join(&file.path)).with_context(|| format!("read {} on {partition}", file.path));
            skyward_block::mount::umount(&at)?;
            read?
        }
    };
    match bytes {
        Some(bytes) => fs::write(&to, bytes).with_context(|| format!("write {}", to.display())),
        None => skyward_sys::kmsg(&format!("the phone has no {}, and the driver starts without it", file.path)),
    }
}

/// Start the supplicant on the interface, and wait for its control socket.
fn start_supplicant(cfg: &Config, libraries: Option<&Path>) -> Result<Child> {
    let home = Path::new(HOME);
    let sockets = home.join("sockets");
    fs::create_dir_all(&sockets).with_context(|| format!("make {}", sockets.display()))?;
    fs::set_permissions(home, fs::Permissions::from_mode(0o755)).with_context(|| format!("open {} to the supplicant", home.display()))?;
    std::os::unix::fs::chown(&sockets, Some(WIFI), Some(WIFI)).with_context(|| format!("give {} to the supplicant", sockets.display()))?;
    fs::set_permissions(&sockets, fs::Permissions::from_mode(0o770)).with_context(|| format!("keep {} to the supplicant", sockets.display()))?;
    let settings = home.join("wpa_supplicant.conf");
    fs::write(&settings, format!("ctrl_interface={}\nupdate_config=0\np2p_disabled=1\npmf=1\nsae_pwe=2\n", sockets.display()))
        .with_context(|| format!("write {}", settings.display()))?;
    fs::set_permissions(&settings, fs::Permissions::from_mode(0o644)).with_context(|| format!("open {} to the supplicant", settings.display()))?;
    let socket = sockets.join(&cfg.interface);
    // One an earlier run left would answer nothing.
    if socket.exists() {
        fs::remove_file(&socket).with_context(|| format!("take away {}", socket.display()))?;
    }
    let mut path: Vec<String> = cfg.libraries.clone();
    if let Some(dir) = libraries {
        path.push(dir.to_string_lossy().into_owned());
    }
    let mut cmd = Process::new(&cfg.supplicant);
    cmd.args(["-i", &cfg.interface, "-D", "nl80211", "-c"])
        .arg(&settings)
        .env("LD_LIBRARY_PATH", path.join(":"))
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Own session: `recovery wlan --keep` leaves the supplicant running
    // after the command's process exits, so the UI can adopt it.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().with_context(|| format!("start {}", cfg.supplicant))?;
    let until = Instant::now() + SOCKET_WAIT;
    while !socket.exists() {
        if let Some(status) = child.try_wait().context("look at wpa_supplicant")? {
            bail!("wpa_supplicant ended as it started: {status}");
        }
        if Instant::now() >= until {
            end(&mut child, None);
            bail!("wpa_supplicant opened no control socket in {} seconds", SOCKET_WAIT.as_secs());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(child)
}

/// End the supplicant: asked to, where it can be, and killed after a while.
fn end(child: &mut Child, control: Option<&Control>) {
    if let Some(c) = control {
        let _ = c.ask("TERMINATE");
        let until = Instant::now() + END_WAIT;
        while Instant::now() < until {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Where a join that is up is left for the screen to adopt when its own
/// thread did not see it — as after `recovery wlan --keep`.
fn state_path() -> PathBuf {
    Path::new(skyward_sys::RUN).join("wlan-joined")
}

/// Leave how the network stands, for whoever looks next.
fn save_state(joined: &Joined) {
    let Stage::Connected(link) = &joined.stage else { return };
    let mut text = String::new();
    text.push_str(&joined.name);
    text.push('\n');
    text.push_str(&link.address.to_string());
    text.push('\n');
    text.push_str(&link.mask.to_string());
    text.push('\n');
    text.push_str(&link.router.map(|r| r.to_string()).unwrap_or_default());
    text.push('\n');
    text.push_str(
        &link
            .dns
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join(","),
    );
    text.push('\n');
    text.push_str(&link.mac);
    text.push('\n');
    text.push_str(&link.signal.to_string());
    text.push('\n');
    text.push_str(&link.frequency.to_string());
    let _ = fs::create_dir_all(skyward_sys::RUN);
    let _ = fs::write(state_path(), text);
}

/// A join left by another process, if the interface still holds it.
pub fn load_state() -> Option<Wlan> {
    let text = fs::read_to_string(state_path()).ok()?;
    let mut lines = text.lines();
    let name = lines.next()?.to_string();
    let address: std::net::Ipv4Addr = lines.next()?.parse().ok()?;
    let mask: std::net::Ipv4Addr = lines.next()?.parse().ok()?;
    let router = lines.next().and_then(|s| s.parse().ok());
    let dns = lines
        .next()?
        .split(',')
        .filter_map(|s| s.parse().ok())
        .collect();
    let mac = lines.next()?.to_string();
    let signal: i32 = lines.next()?.parse().ok()?;
    let frequency: u32 = lines.next()?.parse().ok()?;
    // The interface must still be up; a leave tore the file away anyway.
    if fs::read_to_string(format!("/sys/class/net/{}/operstate", "wlan0")).ok()?.trim() != "up" {
        return None;
    }
    let link = Link {
        address,
        mask,
        router,
        dns,
        signal,
        frequency,
        speed: None,
        generation: None,
        mac,
        reach: Some(Reach::Online),
    };
    Some(Wlan {
        power: Power::On,
        networks: Vec::new(),
        joined: Some(Joined {
            ssid: name.as_bytes().to_vec(),
            name,
            security: Security::Psk,
            stage: Stage::Connected(link),
        }),
    })
}
