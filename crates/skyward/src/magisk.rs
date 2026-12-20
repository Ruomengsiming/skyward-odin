//! Magisk as it sits on the phone: the build installed under /data/adb,
//! and the modules beside it. The recovery reads what the system left
//! there; enabling or removing a module is a file the Magisk in the
//! system acts on at its next start.
//!
//! The build is one the recovery can also change: [`install_one_click`]
//! patches a slot with the tools the ramdisk carries, and
//! [`update_one_click`] patches one with a newer build downloaded from the
//! channel the installed build belongs to.

use anyhow::{bail, ensure, Context, Result};
use skyward_vab::Slot;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Where Magisk keeps itself and its modules.
pub const ADB: &str = "/data/adb";
/// The Magisk installation the system boots with.
pub const MAGISK: &str = "/data/adb/magisk";
/// The modules installed, each a folder of its own.
pub const MODULES: &str = "/data/adb/modules";

/// The Magisk build the system carries, as its own scripts name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// Its version name, such as 28.1 or 0972f67d-alpha.
    pub version: String,
    /// Its version code, which orders builds across channels.
    pub version_code: i64,
}

/// One Magisk module as its module.prop describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// The folder's name, which Magisk names the module by.
    pub id: String,
    pub name: String,
    pub version: String,
    pub version_code: i64,
    pub description: String,
    /// Whether Magisk will load it: off while a `disable` file sits in
    /// its folder.
    pub enabled: bool,
    /// Where the module asks to be told of a newer build, if it says.
    pub update_json: Option<String>,
}

/// The Magisk build installed, read from the scripts it ships with. A
/// phone without Magisk gives an error naming what was missing.
pub fn installed() -> Result<Installed> {
    let script = Path::new(MAGISK).join("util_functions.sh");
    let text = fs::read_to_string(&script).with_context(|| format!("read {}", script.display()))?;
    let mut version = None;
    let mut version_code = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("MAGISK_VER=") {
            version = Some(v.trim_matches(|c| c == '\'' || c == '"').to_string());
        }
        if let Some(v) = line.strip_prefix("MAGISK_VER_CODE=") {
            version_code = v.trim().parse::<i64>().ok();
        }
    }
    let version = version.context("Magisk's scripts name no MAGISK_VER")?;
    let version_code = version_code.context("Magisk's scripts name no MAGISK_VER_CODE")?;
    Ok(Installed { version, version_code })
}

/// The modules installed, each read from its own module.prop, strongest
/// name first among those that name no version code.
pub fn modules() -> Result<Vec<Module>> {
    let at = Path::new(MODULES);
    let entries = match fs::read_dir(at) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("list {}", at.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("list {}", at.display()))?;
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        let Ok(prop) = fs::read_to_string(path.join("module.prop")) else { continue };
        let field = |key: &str| {
            prop.lines()
                .find_map(|l| l.strip_prefix(&format!("{key}=")))
                .map(|v| v.trim().to_string())
                .unwrap_or_default()
        };
        let id = field("id");
        if id.is_empty() {
            continue;
        }
        out.push(Module {
            name: field("name"),
            version: field("version"),
            version_code: field("versionCode").parse().unwrap_or(0),
            description: field("description"),
            enabled: !path.join("disable").exists(),
            update_json: {
                let u = field("updateJson");
                (!u.is_empty()).then_some(u)
            },
            id,
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// Turn the module `id` on or off for the system's next start: Magisk
/// reads a `disable` file in the module's folder as "do not load me".
pub fn set_enabled(id: &str, enabled: bool) -> Result<()> {
    let folder = module_folder(id)?;
    let disable = folder.join("disable");
    match enabled {
        true => {
            if disable.exists() {
                fs::remove_file(&disable).with_context(|| format!("remove {}", disable.display()))?;
            }
        }
        false => {
            if !disable.exists() {
                fs::write(&disable, "").with_context(|| format!("write {}", disable.display()))?;
            }
        }
    }
    Ok(())
}

/// Ask Magisk to take the module `id` away at the system's next start:
/// a `remove` file in its folder is what Magisk acts on. Removing the
/// folder at once would leave scripts Magisk may still run half-gone.
pub fn mark_remove(id: &str) -> Result<()> {
    let folder = module_folder(id)?;
    let remove = folder.join("remove");
    fs::write(&remove, "").with_context(|| format!("write {}", remove.display()))?;
    Ok(())
}

/// Where the recovery keeps Magisk's boot-patch tools, as the packer
/// puts them in the ramdisk: the stable build, and the alpha one.
pub const TOOLS: &str = "/system/bin/magisk";
pub const TOOLS_ALPHA: &str = "/system/bin/magisk-alpha";

/// Where the packer puts the runtime a system patched with Magisk needs,
/// beside the tools the recovery patches with. It is the alpha build's
/// tools with the files its boot patch leaves to the system to find —
/// magisk32, magiskpolicy, busybox and bootctl — so it is alpha's alone: a
/// stable-patched system is given its own tools instead, which are the
/// build its ramdisk carries.
pub const RUNTIME: &str = "/system/bin/magisk-runtime";

/// The data partition, which has to be open before Magisk's files in it
/// can be reached.
const DATA: &str = "/data";

/// What a system patched with Magisk needs under [`MAGISK`] to run: the
/// tools its boot was patched with, and the four magiskd cannot write for
/// itself at the system's first start — magisk32, magiskpolicy, busybox
/// and bootctl. A ramdisk that carries only the tools leaves the system
/// asking for a repair of its runtime.
///
/// Both builds' magiskd name the same paths under [`MAGISK`] at their
/// start, so the same list is asked of either. A channel whose own folder
/// carries fewer of them has the rest said in the note rather than filled
/// from another build: half of one build's runtime beside another's magisk
/// is the mismatch this list is here to keep away.
const RUNTIME_FILES: [&str; 10] = [
    "magisk",
    "magisk32",
    "magiskinit",
    "magiskpolicy",
    "magiskboot",
    "busybox",
    "bootctl",
    "init-ld",
    "util_functions.sh",
    "boot_patch.sh",
];

/// Which Magisk build the recovery patches the boot with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Alpha,
}

impl Channel {
    /// The folder the packer put this channel's tools in.
    fn tools(self) -> &'static str {
        match self {
            Channel::Stable => TOOLS,
            Channel::Alpha => TOOLS_ALPHA,
        }
    }

    /// The folder this channel's runtime is placed from: what a system
    /// whose boot this channel patched has to find under [`MAGISK`].
    ///
    /// Stable's is its own tools, the very files its `boot_patch.sh`
    /// patched the boot with, so the system runs the build its ramdisk
    /// carries. Alpha's `boot_patch.sh` leaves magisk and init-ld in the
    /// ramdisk and nothing else, and its magiskd writes nothing for
    /// itself, so the rest comes from the runtime folder beside the tools.
    fn runtime(self) -> &'static str {
        match self {
            Channel::Stable => TOOLS,
            Channel::Alpha => RUNTIME,
        }
    }

    /// What this channel is called in a note to the user.
    fn name(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Alpha => "alpha",
        }
    }
}

/// Which channel the build under [`MAGISK`] is: an alpha build names
/// itself with a suffix the stable ones do not, `0972f67d-alpha` against
/// `30.7`.
///
/// Where the build cannot be read — the data partition closed, or no
/// Magisk on the phone — alpha is the answer, as it was when the recovery
/// placed alpha's runtime whatever was there: the runtime is then placed
/// for the build this phone runs rather than not placed at all.
pub fn installed_channel() -> Channel {
    match installed() {
        Ok(build) if build.version.ends_with("-alpha") => Channel::Alpha,
        Ok(_) => Channel::Stable,
        Err(_) => Channel::Alpha,
    }
}

/// What a slot's boot image holds: Skyward, a Magisk-patched system, or
/// a stock system boot.
///
/// A patched system also says which channel patched it, where the boot
/// image can be asked: the channel is what the runtime under [`MAGISK`]
/// has to be, so a slot on the other channel is patched again rather than
/// left under a runtime it was not built for (see [`install_one_click`]).
/// `None` is a patched slot whose ramdisk names no channel, which is
/// answered as "not this one" rather than guessed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BootKind {
    Skyward,
    Magisk(Option<Channel>),
    Stock,
}

fn boot_path(slot: Slot) -> PathBuf {
    Path::new("/dev/block/by-name").join(format!("boot{}", slot.suffix()))
}

/// Tell a slot's boot image apart by the markers each kind leaves in it.
fn detect_boot(path: &Path) -> Result<BootKind> {
    // magiskboot unpacks the ramdisk and answers cpio queries reliably;
    // a raw window over the boot file misses markers inside gzip.
    match detect_with_magiskboot(path) {
        Ok(kind) => {
            let _ = skyward_sys::kmsg(&format!("detect {}: {kind:?}", path.display()));
            return Ok(kind);
        }
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("detect {} via magiskboot: {e:#}", path.display()));
        }
    }
    // Fallback: a raw scan of a large window (uncompressed markers only).
    let mut file = fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut head = vec![0u8; 64 << 20];
    let n = file.read(&mut head).with_context(|| format!("read {}", path.display()))?;
    head.truncate(n);
    if contains(&head, b"skyward/device.toml") {
        return Ok(BootKind::Skyward);
    }
    if contains(&head, b"overlay.d/sbin/magisk.xz") || contains(&head, b".backup/.magisk") {
        // The scan cannot tell the two builds' patches apart, so this
        // path names no channel; only magiskboot's cpio index can.
        return Ok(BootKind::Magisk(None));
    }
    Ok(BootKind::Stock)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn detect_with_magiskboot(path: &Path) -> Result<BootKind> {
    let boot = magiskboot()?;
    let work = Path::new("/skyward/run/detect");
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let copy = work.join("boot.img");
    copy_device(path, &copy)?;
    let run = |args: &[&str]| -> std::process::Output {
        std::process::Command::new(&boot)
            .args(args)
            .current_dir(work)
            .output()
            .unwrap_or_else(|e| panic!("magiskboot {}: {e}", args.join(" ")))
    };
    let unpack = run(&["unpack", "boot.img"]);
    if !unpack.status.success() {
        bail!("magiskboot unpack failed: {}", String::from_utf8_lossy(&unpack.stderr));
    }
    let cpio = work.join("ramdisk.cpio");
    if !cpio.exists() {
        return Ok(BootKind::Stock);
    }
    // cpio test: 0 stock-like, 1 Magisk-patched.
    let test = run(&["cpio", "ramdisk.cpio", "test"]);
    if test.status.code() == Some(1) {
        return Ok(BootKind::Magisk(patched_channel(&work, &run)));
    }
    // Skyward's ramdisk holds skyward/device.toml; magiskboot's exists
    // answers 0 when the entry is there.
    let exists = run(&["cpio", "ramdisk.cpio", "exists", "skyward/device.toml"]);
    if exists.status.success() {
        return Ok(BootKind::Skyward);
    }
    let raw = fs::read(&cpio).with_context(|| format!("read {}", cpio.display()))?;
    if contains(&raw, b"skyward/device.toml") || contains(&raw, b"\x00skyward\x00") {
        return Ok(BootKind::Skyward);
    }
    Ok(BootKind::Stock)
}

/// Which channel patched the ramdisk magiskboot has just unpacked, read
/// from what the patch itself left in it.
///
/// The stronger mark is stable's `overlay.d/sbin/stub.xz`: stable's
/// `boot_patch.sh` adds that entry and alpha's adds only magisk.xz and
/// init-ld.xz, so its presence is the patch's own signature and no other
/// file has to be read for it. It is asked of magiskboot's cpio index
/// rather than scanned for in the bytes, which the ramdisk's compression
/// hides. The second mark is the size of `/init`, which the patch copies
/// from the channel's magiskinit — 199960 bytes for stable's and 184368
/// for alpha's — so it names the build too, and the two marks are asked
/// to agree: a ramdisk carrying stable's stub but alpha's `/init` is a
/// ramdisk no build of either channel is known to make.
fn patched_channel(work: &Path, run: &dyn Fn(&[&str]) -> std::process::Output) -> Option<Channel> {
    let carries_stub = run(&["cpio", "ramdisk.cpio", "exists", "overlay.d/sbin/stub.xz"]).status.success();
    let probe = work.join("init.probe");
    let _ = fs::remove_file(&probe);
    let init_of = match run(&["cpio", "ramdisk.cpio", "extract", "init", "init.probe"]).status.success() {
        true => fs::metadata(&probe).ok().and_then(|meta| {
            let size = meta.len();
            [Channel::Stable, Channel::Alpha]
                .into_iter()
                .find(|c| fs::metadata(Path::new(c.tools()).join("magiskinit")).is_ok_and(|m| m.len() == size))
        }),
        false => None,
    };
    let _ = fs::remove_file(&probe);
    channel_from_marks(carries_stub, init_of)
}

/// The channel two marks of a patched ramdisk name together, or `None`
/// where they name none or disagree: an unreadable or contradicted
/// ramdisk is not one to put a channel's runtime under.
fn channel_from_marks(carries_stub: bool, init_of: Option<Channel>) -> Option<Channel> {
    match (carries_stub, init_of) {
        // Stable's patch is the only one that leaves its stub in the
        // ramdisk; alpha's `/init` cannot stand beside it.
        (true, None) | (true, Some(Channel::Stable)) => Some(Channel::Stable),
        // Alpha's patch leaves no stub, and alpha's magiskinit is what
        // tells it apart from a ramdisk neither build patched.
        (false, Some(Channel::Alpha)) => Some(Channel::Alpha),
        // The marks disagree, or only one is there and it does not name a
        // channel on its own.
        _ => None,
    }
}

fn magiskboot() -> Result<PathBuf> {
    for dir in [TOOLS, TOOLS_ALPHA] {
        let p = Path::new(dir).join("magiskboot");
        if p.is_file() {
            return Ok(p);
        }
    }
    bail!("the recovery carries no magiskboot")
}

/// Stream a whole boot partition or file. Block devices are opened for
/// write only; regular files are created/truncated.
fn copy_device(src: &Path, dst: &Path) -> Result<()> {
    use std::os::unix::fs::FileTypeExt;
    let mut from = fs::File::open(src).with_context(|| format!("open {}", src.display()))?;
    let is_block = fs::metadata(dst)
        .map(|m| m.file_type().is_block_device())
        .unwrap_or(false)
        || dst.starts_with("/dev/");
    let mut to = if is_block {
        fs::OpenOptions::new()
            .write(true)
            .open(dst)
            .with_context(|| format!("open {}", dst.display()))?
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(dst)
            .with_context(|| format!("create {}", dst.display()))?
    };
    std::io::copy(&mut from, &mut to).with_context(|| format!("copy {} to {}", src.display(), dst.display()))?;
    to.flush().ok();
    Ok(())
}

/// Where the stock system boot is kept across the clean chain, so
/// installing Magisk again does not need a dump from the computer.
const STOCK_BOOT: &str = "/data/skyward/system-boot.img";

/// Put the stock system boot back into `slot` from the backup Magisk
/// left in its ramdisk.
fn restore_stock(slot: Slot) -> Result<String> {
    let path = boot_path(slot);
    let work = Path::new("/skyward/run/restore-stock");
    let stock = unpatched(&path, work)?;
    let len = fs::metadata(&stock)?.len();
    let mut file = fs::File::open(&stock).with_context(|| format!("open {}", stock.display()))?;
    skyward_install::image::flash(&mut file, len, &[path.clone()], &mut |_, _| {})?;
    // Keep a copy for the next Magisk install after both slots are Skyward.
    if let Some(parent) = Path::new(STOCK_BOOT).parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::copy(&stock, STOCK_BOOT);
    }
    let _ = fs::remove_dir_all(work);
    Ok(format!("slot {} restored to stock boot", slot.letter()))
}

/// The stock system boot a Magisk-patched boot image carries the backup
/// of, written to a file of its own under `work` and left there for the
/// caller: nothing is written to a partition, so a caller that means to
/// write somewhere other than `from` — an update writes the slot this
/// recovery is not running from — gets a copy it can flash itself.
fn unpatched(from: &Path, work: &Path) -> Result<PathBuf> {
    let boot = magiskboot()?;
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let image = work.join("boot.img");
    copy_device(from, &image)?;
    let run = |args: &[&str]| -> Result<String> {
        let out = std::process::Command::new(&boot)
            .args(args)
            .current_dir(work)
            .output()
            .with_context(|| format!("magiskboot {}", args.join(" ")))?;
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            bail!("magiskboot {} failed:\n{}", args.join(" "), said.trim());
        }
        Ok(said)
    };
    run(&["unpack", "boot.img"])?;
    run(&["cpio", "ramdisk.cpio", "restore"])?;
    run(&["repack", "boot.img"])?;
    let stock = work.join("new-boot.img");
    ensure!(stock.is_file(), "magiskboot wrote no new-boot.img");
    Ok(stock)
}

/// Have the bootloader start `slot` next.
fn set_active(slot: Slot) -> Result<()> {
    let binder = skyward_binder::driver::Binder::open()?;
    let hardware = skyward_binder::driver::Binder::hardware()?;
    let control = skyward_vab::boot::BootControl::open(&binder, &hardware)?;
    control.set_active(slot)
}

/// Where Skyward itself runs from: the slot this recovery booted.
fn skyward_slot_now() -> Result<Slot> {
    skyward_vab::current_slot()?.context("the phone says no slot runs from it")
}

/// Install Magisk: A becomes the Magisk system (default start), B stays
/// Skyward. The runtime the patched system needs under [`MAGISK`] is put in
/// place before A is set to start, so the system has root from its first
/// start; `magisk.db` is seeded so shell (and MMRL) get root without a
/// prompt.
///
/// A is patched with the channel asked for, and patched again where it
/// already carried the other one: the runtime placed is the requested
/// channel's alone, so a slot patched by the other channel would be left
/// asking for a repair of the runtime it was not built for. There is one
/// [`MAGISK`] for both slots, so where the slot beside A carries the other
/// channel — which is what the packer makes of B, Skyward patched with
/// alpha — the two cannot both be satisfied, and the note says so instead
/// of the runtime being rewritten at every start for whichever slot boots.
pub fn install_one_click(channel: Channel) -> Result<String> {
    let a = boot_path(Slot::A);
    let b = boot_path(Slot::B);
    ensure!(a.exists() && b.exists(), "both boot slots are needed");
    let kind_a = detect_boot(&a)?;
    let kind_b = detect_boot(&b)?;
    let mut notes = Vec::new();

    let work = Path::new("/skyward/run/chain");
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;

    // Find a stock system boot: the saved copy, or whichever slot still has one.
    // Every branch below assigns it, and the last bails, so it is set by here.
    let stock_src: Option<PathBuf>;
    if Path::new(STOCK_BOOT).is_file() {
        stock_src = Some(PathBuf::from(STOCK_BOOT));
        notes.push("using saved stock system boot".into());
    } else if kind_a == BootKind::Stock {
        stock_src = Some(a.clone());
        notes.push("A already holds the stock system boot".into());
    } else if kind_b == BootKind::Stock {
        stock_src = Some(b.clone());
        notes.push("B holds the stock system boot".into());
    } else if matches!(kind_a, BootKind::Magisk(_)) {
        // Restore Magisk off A to get stock, then patch it again below.
        notes.push(restore_stock(Slot::A)?);
        stock_src = Some(a.clone());
    } else {
        bail!("no stock system boot to patch: save one or re-flash the system");
    }

    // Save Skyward from wherever it is before we overwrite A.
    let skyward_now = match (kind_a, kind_b) {
        (BootKind::Skyward, _) => Some(Slot::A),
        (_, BootKind::Skyward) => Some(Slot::B),
        _ => None,
    };
    let skyward_tmp = work.join("skyward.img");
    if let Some(s) = skyward_now {
        copy_device(&boot_path(s), &skyward_tmp)?;
        notes.push(format!("saved Skyward from {}", s.letter()));
    } else {
        // Running Skyward: copy the slot we booted from.
        let now = skyward_slot_now()?;
        copy_device(&boot_path(now), &skyward_tmp)?;
        notes.push(format!("saved running Skyward from {}", now.letter()));
    }

    // A = system (stock first), then patch Magisk onto it. A slot already
    // patched with the other channel is patched again rather than left as
    // it is: what the runtime below is written from is this channel's
    // tools, and the other channel's boot image under them is a system
    // whose root never comes up. A slot whose patch names no channel is
    // patched again for the same reason.
    let stock = stock_src.expect("a stock boot was found above");
    copy_device(&stock, &a)?;
    notes.push("system boot placed on A".into());
    match detect_boot(&a)? {
        BootKind::Magisk(Some(same)) if same == channel => {
            notes.push(format!("A already carries {} Magisk; left as it is", same.name()));
        }
        BootKind::Magisk(Some(other)) => {
            notes.push(format!("A carried {} Magisk; patched again with {}", other.name(), channel.name()));
            notes.push(patch_boot(&a, &a, Path::new(channel.tools()))?);
        }
        BootKind::Magisk(None) => {
            notes.push("A carried Magisk of no channel the boot image names; patched again".into());
            notes.push(patch_boot(&a, &a, Path::new(channel.tools()))?);
        }
        _ => notes.push(patch_boot(&a, &a, Path::new(channel.tools()))?),
    }

    // B = Skyward, and what it carries afterwards: the Skyward image the
    // packer makes is Magisk-patched with alpha, so a stable install
    // leaves the two slots on different channels.
    let mut kind_b = detect_boot(&b)?;
    if kind_b != BootKind::Skyward {
        copy_device(&skyward_tmp, &b)?;
        notes.push("Skyward placed on B".into());
        kind_b = detect_boot(&b)?;
    }
    let _ = fs::remove_file(&skyward_tmp);

    // The runtime the patched system runs from is put in place now, before
    // the slot holding it is set to start: a boot image patched here cannot
    // write it for itself, so a system started without it asks for a repair
    // of its runtime and has no root until one is made. Said in the note
    // rather than failing the install, which has patched the boot either
    // way; a data partition left closed places it at the recovery's next
    // start instead.
    notes.push(match ensure_environment(channel) {
        Ok(note) => note,
        Err(e) => format!("Magisk's runtime not put in place: {e:#}"),
    });

    // One directory serves both slots, so the runtime just placed is one
    // channel's and the slot beside A carrying the other channel's Magisk
    // asks for a repair of its runtime when it is started. The install
    // goes through and says so: on this phone B is alpha by the packer's
    // own hand, so refusing a stable install would refuse every one of
    // them. What is not done is rewriting the runtime to suit whichever
    // slot boots — that is a write at every start for ever, and root that
    // comes and goes with it.
    if let BootKind::Magisk(Some(other)) = kind_b {
        if other != channel {
            let (other, now) = (other.name(), channel.name());
            notes.push(format!(
                "the other slot (B) carries {other} Magisk and {MAGISK} now holds {now}'s runtime: starting B asks Magisk for a repair of its runtime, so run this install with {other} to satisfy B instead"
            ));
        }
    }

    // Default next boot: the system on A.
    set_active(Slot::A).context("set A to start next")?;
    notes.push("slot A starts next (system)".into());

    match seed_magisk_db() {
        Ok(()) => notes.push("shell root pre-granted in magisk.db".into()),
        Err(e) => notes.push(format!("magisk.db seed: {e:#}")),
    }

    let slot = ensure_slot_module().unwrap_or_else(|e| format!("slot module: {e:#}"));
    notes.push(slot);
    let _ = fs::remove_dir_all(work);
    Ok(notes.join("; "))
}

/// Patch the boot image `from` with the Magisk tools in `tools` and write
/// the result to `to`. Where the two are one path the patch is made on a
/// copy first, so a patch that fails leaves the partition it was to write
/// as it was.
fn patch_boot(from: &Path, to: &Path, tools: &Path) -> Result<String> {
    let script = tools.join("boot_patch.sh");
    ensure_script(&script)?;
    let work = Path::new("/skyward/run/magisk-patch");
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let image = work.join("magisk-boot.img");
    copy_device(from, &image)?;
    let out = std::process::Command::new("/system/bin/sh")
        .arg("boot_patch.sh")
        .arg(&image)
        .current_dir(tools)
        .output()
        .context("run boot_patch.sh")?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        bail!("boot_patch.sh failed:\n{}", said.trim());
    }
    let patched = tools.join("new-boot.img");
    if !patched.exists() {
        bail!("boot_patch.sh wrote no new-boot.img:\n{}", said.trim());
    }
    let len = fs::metadata(&patched)?.len();
    let mut file = fs::File::open(&patched).with_context(|| format!("open {}", patched.display()))?;
    skyward_install::image::flash(&mut file, len, &[to.to_path_buf()], &mut |_, _| {})?;
    let _ = fs::remove_file(&patched);
    let _ = fs::remove_dir_all(work);
    Ok(said
        .lines()
        .find(|l| l.contains("Magisk") || l.contains("Patching") || l.contains("Done"))
        .unwrap_or("Magisk patched the boot image")
        .trim()
        .to_string())
}

/// Write a magisk.db that allows shell and MMRL root without a prompt.
fn seed_magisk_db() -> Result<()> {
    const TEMPLATE: &[u8] = include_bytes!("../../../devices/odin/magisk/magisk.db.template");
    let dir = Path::new(ADB);
    fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    let db = dir.join("magisk.db");
    // Only seed when missing or empty: Magisk may already have policies.
    let write = match fs::metadata(&db) {
        Ok(m) if m.len() > 0 => false,
        _ => true,
    };
    if write {
        fs::write(&db, TEMPLATE).with_context(|| format!("write {}", db.display()))?;
    }
    Ok(())
}

/// Put the `skyward_slot` Magisk module in place if it is missing: the
/// system image is erofs and cannot host an init service, so Magisk is
/// what runs the slot watcher after the system starts.
fn ensure_slot_module() -> Result<String> {
    let folder = Path::new(MODULES).join("skyward_slot");
    let bin = folder.join("system/bin/skyward");
    if folder.join("module.prop").is_file() && bin.is_file() {
        return Ok("skyward_slot already present".into());
    }
    fs::create_dir_all(folder.join("system/bin")).with_context(|| format!("make {}", folder.display()))?;
    let prop = "id=skyward_slot\nname=Skyward Slot Switch\nversion=1.0\nversionCode=1\nauthor=Skyward\n\
                description=Switches to the Skyward recovery slot before rebooting to recovery\n";
    fs::write(folder.join("module.prop"), prop).context("write module.prop")?;
    // Launch the watcher early and again as a late fallback, as the
    // module that shipped with earlier builds did.
    let launch = r#"#!/system/bin/sh
MODDIR=${0%/*}
LOG="$MODDIR/slot_switch.log"
BIN="$MODDIR/system/bin/skyward"
if [ -f "$MODDIR/watcher.pid" ] && kill -0 "$(cat "$MODDIR/watcher.pid")" 2>/dev/null; then
  exit 0
fi
if [ -e /dev/block/by-name/recovery_a ] && [ -e /dev/block/by-name/recovery_b ]; then
  exit 0
fi
if [ ! -x "$BIN" ]; then
  exit 0
fi
echo "$(date '+%H:%M:%S') launching slot-watch" >> "$LOG" 2>/dev/null
"$BIN" slot-watch >> "$LOG" 2>&1 &
echo $! > "$MODDIR/watcher.pid"
exit 0
"#;
    fs::write(folder.join("post-fs-data.sh"), launch).context("write post-fs-data.sh")?;
    fs::write(folder.join("service.sh"), launch).context("write service.sh")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in ["post-fs-data.sh", "service.sh"] {
            fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755)).ok();
        }
    }
    // The watcher is this recovery binary: `skyward-slot slot-watch`.
    let exe = std::env::current_exe().context("find the running recovery binary")?;
    fs::copy(&exe, &bin).with_context(|| format!("copy {} to {}", exe.display(), bin.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).ok();
    }
    Ok("skyward_slot installed".into())
}

/// Whether `dir` takes a file written to it: the data partition is
/// mounted read only while the system was left in the middle of an update.
fn writable(dir: &Path) -> bool {
    let probe = dir.join(".skyward-write-check");
    let written = fs::write(&probe, b"").is_ok();
    if written {
        let _ = fs::remove_file(&probe);
    }
    written
}

/// Give `path` to root, as Magisk's own files are, and the mode Magisk
/// runs it with.
fn own_root(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::os::unix::fs::chown(path, Some(0), Some(0)).with_context(|| format!("give {} to root", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).with_context(|| format!("set the mode of {}", path.display()))
}

/// Whether [`MAGISK`] is not yet the runtime `channel` patched the boot
/// with: one of the files the system needs is missing there, or is of
/// another size.
///
/// The question is asked of the phone rather than of any run of
/// [`ensure_environment`], so that what is still to be put in place is
/// known even where no run was watched: a start whose data was closed, a
/// run that never began, and one cut short all leave the same answer.
///
/// The channel is the one the installed build names, so the answer turns
/// false once that build's own files are in place and stays false. Asked
/// of another channel's files it would never be answered for a system
/// patched with this one — the sizes of the two builds never agree — and
/// the runtime would then be written over at every ask, for ever.
pub fn runtime_wanted(channel: Channel) -> bool {
    let from = Path::new(channel.runtime());
    let to = Path::new(MAGISK);
    RUNTIME_FILES.iter().any(|name| {
        let want = match fs::metadata(from.join(name)) {
            Ok(meta) => meta.len(),
            // The ramdisk carries no such file: there is nothing to place.
            Err(_) => return false,
        };
        !fs::metadata(to.join(name)).is_ok_and(|meta| meta.len() == want)
    })
}

/// Put Magisk's runtime under [`MAGISK`], from the copy the ramdisk
/// carries for `channel` (see [`Channel::runtime`]): a system patched with
/// the tools this recovery patches with then starts with no repair asked
/// for, as magiskd cannot write magisk32, magiskpolicy, busybox and bootctl
/// itself from the ramdisk the patch left.
///
/// The channel's own build is placed and no other's: a stable-patched
/// boot filled with alpha's files is the repair-asked-for state in another
/// shape. What the channel's folder does not carry is named in the note
/// and left alone, rather than taken from the other build.
///
/// Meant to be run at every start of the recovery and after the data
/// partition is opened: a file already there with the size of the one the
/// ramdisk carries is left as it is, so a run that finds the runtime in
/// place writes nothing, and one cut short only leaves a file to write
/// again. Nothing but Magisk's own is touched: the modules of others, and
/// the folders other roots keep under /data/adb, stay as they are.
///
/// Says what it did in words for the kernel log, and where the data
/// partition is not open yet says that instead: the runtime then waits for
/// a later run rather than failing.
pub fn ensure_environment(channel: Channel) -> Result<String> {
    place_runtime(Path::new(channel.runtime()), channel.name())
}

/// [`ensure_environment`] from the copy of the tools that `from` holds,
/// which is where the build `build` names keeps them: the ramdisk's own
/// folder for a channel's build, and the folder an update took out of the
/// release it downloaded for the build that release carries. Both the
/// boot and the runtime come from one folder, so a system patched with a
/// build is given that build's files under [`MAGISK`] and no other's.
fn place_runtime(from: &Path, build: &str) -> Result<String> {
    // A start and a decryption may ask at the same moment; the second run
    // then finds what the first wrote and skips it.
    static RUNNING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let data = Path::new(DATA);
    if !skyward_block::mount::is_mount_point(data).unwrap_or(false) || !writable(data) {
        let note = format!("{DATA} is not open and writable, so Magisk's runtime waits for it");
        let _ = skyward_sys::kmsg(&format!("magisk runtime: {note}"));
        return Ok(note);
    }
    let to = Path::new(MAGISK);
    let mut written = 0;
    let mut skipped = 0;
    let mut missing = Vec::new();
    for name in RUNTIME_FILES {
        let source = from.join(name);
        let target = to.join(name);
        let want = match fs::metadata(&source) {
            Ok(meta) => meta.len(),
            Err(_) => {
                missing.push(name);
                continue;
            }
        };
        // The size is Magisk's own answer too: a build patched in afresh
        // is another size, and is written over what is there.
        if fs::metadata(&target).is_ok_and(|meta| meta.len() == want) {
            skipped += 1;
            continue;
        }
        fs::create_dir_all(to).with_context(|| format!("make {}", to.display()))?;
        // Written beside the file and moved over it whole, so a run cut
        // short leaves the file that was there rather than half a program.
        let writing = target.with_extension("skyward-new");
        fs::copy(&source, &writing).with_context(|| format!("copy {} to {}", source.display(), writing.display()))?;
        own_root(&writing)?;
        fs::rename(&writing, &target).with_context(|| format!("move {} over {}", writing.display(), target.display()))?;
        let _ = skyward_sys::kmsg(&format!("magisk runtime: wrote {name} ({} bytes)", want));
        written += 1;
    }
    let db = Path::new(ADB).join("magisk.db");
    let had_db = fs::metadata(&db).is_ok_and(|meta| meta.len() > 0);
    let db_note = match seed_magisk_db() {
        Ok(()) if had_db => "magisk.db kept".to_string(),
        Ok(()) => "magisk.db seeded".to_string(),
        Err(e) => format!("magisk.db not written: {e:#}"),
    };
    let module = ensure_slot_module().unwrap_or_else(|e| format!("skyward_slot: {e:#}"));
    let absent = match missing.is_empty() {
        true => String::new(),
        false => format!("; the ramdisk carries no {}", missing.join(", ")),
    };
    let note = format!(
        "Magisk's {build} runtime: {written} written, {skipped} already in place of {}{absent}; {db_note}; {module}",
        RUNTIME_FILES.len()
    );
    let _ = skyward_sys::kmsg(&format!("magisk runtime: {note}"));
    Ok(note)
}

/// Do [`ensure_environment`] on a thread of its own, so a page comes up
/// without waiting on it. What it did is in the kernel log; a run that
/// failed is only that, and the system starts as it would have.
pub fn ensure_environment_soon(channel: Channel) {
    let _ = std::thread::Builder::new().name("magisk-runtime".into()).spawn(move || {
        if let Err(e) = ensure_environment(channel) {
            let _ = skyward_sys::kmsg(&format!("magisk runtime: not done: {e:#}"));
        }
    });
}

/// A newer Magisk build, as the channel that carries it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// Its version name, such as 0972f67d-alpha or 30.6.
    pub version: String,
    /// Its version code, which ordered it against the build installed.
    pub version_code: i64,
    /// Where the release hands the artefact out.
    pub url: String,
    /// The SHA-256 the release publishes of that artefact, where it
    /// publishes one: `None` is that there is nothing to check the
    /// download against, and is said as much in the note.
    pub sha256: Option<String>,
}

/// Where an update keeps the release it downloaded, the tools it took out
/// of it and the boot image it patches, until it is done with them.
const UPDATE_WORK: &str = "/skyward/run/magisk-update";

/// The slot an update writes: the one this recovery is not running from.
///
/// A boot partition is written whole, and nothing the recovery can do
/// afterwards takes a write back. Writing the slot the phone is not
/// executing leaves the one it is — this recovery — able to start again and
/// patch the other slot with another build, which is the only way back from
/// an image that does not start.
fn update_slot(running: Slot) -> Slot {
    running.other()
}

/// Refuse a write to the slot this recovery runs from.
///
/// Asked of the phone at the write rather than carried from the choice, so
/// a slot told to start between the two — the slot page sets one — is
/// refused instead of written.
fn writable_slot(target: Slot, running: Slot) -> Result<()> {
    ensure!(target != running, "slot {} is the one this recovery runs from, and an update does not write it", target.letter());
    Ok(())
}

/// Update Magisk to `build`: download the release's artefact, check it
/// where the release publishes something to check it against, take the
/// tools out of it, patch the boot image of the slot this recovery is not
/// running from, and put the runtime the patched system needs under
/// [`MAGISK`].
///
/// `confirmed` is that the page's swipe was made. What is written here is a
/// boot partition, which nothing the recovery can do afterwards takes back,
/// so nothing runs without it: the page runs this from the swipe and from
/// nowhere else, and the parameter is that having happened.
///
/// What is claimed, and what is not: a release that publishes a SHA-256 has
/// the download held against it before a byte of it is used, and one that
/// publishes none says so, with the digest of what was downloaded, rather
/// than being called verified. No signature is checked of either, as
/// Magisk's releases carry none that a recovery can check without Magisk's
/// own keys.
pub fn update_one_click(agent: &ureq::Agent, build: &Build, confirmed: bool) -> Result<String> {
    ensure!(confirmed, "an update writes a boot partition, and is run only from the swipe that confirms it");
    let mut notes = Vec::new();
    let running = skyward_slot_now()?;
    let target = update_slot(running);
    notes.push(format!(
        "slot {} is written, because this recovery runs from slot {} and the slot it runs from is never written",
        target.letter(),
        running.letter()
    ));

    let work = Path::new(UPDATE_WORK);
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let artefact = work.join(artefact_name(&build.url));
    let stop = AtomicBool::new(false);
    match &build.sha256 {
        Some(sum) => {
            let sum = skyward_net::download::Sum::Sha256(sum.clone());
            skyward_net::download::fetch(agent, &build.url, &artefact, &sum, None, &stop, &mut |_| {})?;
            notes.push(format!("Magisk {} downloaded, and held against the SHA-256 its release publishes", build.version));
        }
        None => {
            let got = skyward_net::download::fetch_unchecked(agent, &build.url, &artefact, None, &stop, &mut |_| {})?;
            notes.push(format!(
                "Magisk {} downloaded; its release publishes no checksum, so nothing was verified against it, and the SHA-256 of what came is {got}",
                build.version
            ));
        }
    }

    let tools = work.join("tools");
    let missing = extract_tools(&artefact, &tools)?;
    ensure!(
        missing.is_empty(),
        "the release carries no {}: a boot cannot be patched with it, and nothing was written",
        missing.join(", ")
    );
    ensure!(
        !wants_stub(&tools) || tools.join("stub.apk").is_file(),
        "the release's boot_patch.sh patches the ramdisk with stub.apk, and the release carries none: nothing was written"
    );
    notes.push(format!("{} tools taken out of it", RUNTIME_FILES.len()));

    let (stock, from) = stock_boot(target, work)?;
    notes.push(format!("patching {from}"));
    // The slot that runs is asked of the phone again here, at the write.
    writable_slot(target, skyward_slot_now()?)?;
    notes.push(patch_boot(&stock, &boot_path(target), &tools)?);
    notes.push(format!("slot {}'s boot patched with Magisk {}", target.letter(), build.version));

    // The system that starts from that boot finds its runtime waiting: a
    // boot image patched in the recovery cannot write one for itself.
    notes.push(place_runtime(&tools, &build.version)?);
    // The slot this recovery runs from is patched with a build of its own,
    // and one runtime serves both slots, so starting it now asks for a
    // repair where the two builds are not the same one.
    if let BootKind::Magisk(_) = detect_boot(&boot_path(running))? {
        notes.push(format!(
            "the slot this recovery runs from ({}) carries a Magisk patch of its own, and {MAGISK} now holds {}'s runtime: starting it asks Magisk for a repair of its runtime",
            running.letter(),
            build.version
        ));
    }

    set_active(target).context("set the patched slot to start next")?;
    notes.push(format!("slot {} starts next and starts Magisk {}: a reboot is needed", target.letter(), build.version));
    let _ = fs::remove_dir_all(work);
    let _ = skyward_sys::kmsg(&format!("magisk update: {}", notes.join("; ")));
    Ok(notes.join("; "))
}

/// The stock system boot an update patches: the copy an earlier install
/// kept where it can be found again, the stock boot the target slot holds,
/// or the system boot the target slot carried before it was patched.
fn stock_boot(target: Slot, work: &Path) -> Result<(PathBuf, String)> {
    let saved = Path::new(STOCK_BOOT);
    if saved.is_file() {
        return Ok((saved.to_path_buf(), "the stock system boot saved under /data/skyward".into()));
    }
    let boot = boot_path(target);
    match detect_boot(&boot)? {
        BootKind::Stock => {
            let copy = work.join("stock.img");
            copy_device(&boot, &copy)?;
            Ok((copy, format!("the stock boot slot {} holds", target.letter())))
        }
        BootKind::Magisk(_) => {
            let stock = unpatched(&boot, &work.join("unpatched"))?;
            Ok((stock, format!("the system boot slot {} carried before Magisk", target.letter())))
        }
        BootKind::Skyward => bail!(
            "slot {} carries Skyward, and holds no system boot to patch: an update writes the slot the system is in",
            target.letter()
        ),
    }
}

/// The name an artefact is downloaded under, taken from its address: the
/// last part of it, and nothing in it that could climb out of the folder it
/// is written in.
fn artefact_name(url: &str) -> String {
    let last = url.split(['?', '#']).next().unwrap_or_default().rsplit('/').next().unwrap_or_default();
    let name: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    match name.is_empty() || name.starts_with('.') {
        true => "magisk-release.zip".into(),
        false => name,
    }
}

/// Where `name` may sit in an artefact, in the order to look.
///
/// The Magisk app's own APK is the artefact both channels hand out, and it
/// is also the zip its installer flashes: its binaries are the libraries of
/// each architecture, its scripts are assets, and it names them all
/// differently from the tools they become. The 32-bit magisk is the app's
/// 32-bit build of itself; bootctl sits among the libraries from Magisk 31
/// and among the assets before it. A folder of the tools zipped as they are
/// — the shape the packer keeps them in — is read last, under the names
/// [`RUNTIME_FILES`] gives.
fn artefact_paths(name: &str) -> Vec<String> {
    match name {
        "magisk32" => vec!["lib/armeabi-v7a/libmagisk.so".into(), "magisk32".into(), "armeabi-v7a/magisk".into()],
        "bootctl" => vec!["lib/arm64-v8a/libbootctl.so".into(), "assets/bootctl".into(), "bootctl".into()],
        name if name.ends_with(".sh") => vec![format!("assets/{name}"), name.into(), format!("arm64/{name}")],
        name => vec![format!("lib/arm64-v8a/lib{name}.so"), name.into(), format!("arm64/{name}")],
    }
}

/// Write the files [`RUNTIME_FILES`] names out of the artefact at
/// `artefact` into `into` — the folder `boot_patch.sh` runs in and the one
/// the runtime is placed from — and say which the artefact does not carry.
/// The stub app is written beside them where the artefact has one.
fn extract_tools(artefact: &Path, into: &Path) -> Result<Vec<&'static str>> {
    let file = fs::File::open(artefact).with_context(|| format!("open {}", artefact.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::with_capacity(1 << 20, file))
        .with_context(|| format!("read {} as a zip, which is what a Magisk release is", artefact.display()))?;
    fs::create_dir_all(into).with_context(|| format!("make {}", into.display()))?;
    let mut missing = Vec::new();
    for name in RUNTIME_FILES {
        if !take_entry(&mut zip, &artefact_paths(name), into, name)? {
            missing.push(name);
        }
    }
    // A build before Magisk 31 patches the ramdisk with the stub app, which
    // is one of its assets; a build after it does not, and has none.
    take_entry(&mut zip, &["assets/stub.apk".to_string(), "stub.apk".to_string()], into, "stub.apk")?;
    Ok(missing)
}

/// Write the first of `paths` the zip carries into `into`, under `name`,
/// and say whether it was there at all.
fn take_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, paths: &[String], into: &Path, name: &str) -> Result<bool> {
    for path in paths {
        let Ok(mut entry) = zip.by_name(path) else { continue };
        let target = into.join(name);
        let mut file = fs::File::create(&target).with_context(|| format!("create {}", target.display()))?;
        std::io::copy(&mut entry, &mut file).with_context(|| format!("write {}", target.display()))?;
        return Ok(true);
    }
    Ok(false)
}

/// Whether the build's own `boot_patch.sh` patches the ramdisk with the
/// stub app, which is how a build that carries one is told apart from a
/// build that needs none.
fn wants_stub(tools: &Path) -> bool {
    fs::read_to_string(tools.join("boot_patch.sh")).is_ok_and(|script| script.contains("stub.apk"))
}

fn ensure_script(script: &Path) -> Result<()> {
    ensure!(script.is_file(), "the recovery carries no Magisk tools at {}", script.display());
    Ok(())
}

/// Uninstall Magisk and put Skyward on **both** slots: whichever slot
/// the bootloader picks, Skyward starts — no slot-watch, no computer.
/// The stock system boot is saved under /data/skyward so the next
/// Magisk install can put a system back on A. Magisk's files under
/// /data/adb go away.
pub fn uninstall_one_click() -> Result<String> {
    let a = boot_path(Slot::A);
    let b = boot_path(Slot::B);
    ensure!(a.exists() && b.exists(), "both boot slots are needed");
    let mut notes = Vec::new();

    // If either slot still holds Magisk, restore it to stock first and
    // keep a copy for the next install.
    for slot in [Slot::A, Slot::B] {
        if matches!(detect_boot(&boot_path(slot))?, BootKind::Magisk(_)) {
            notes.push(restore_stock(slot)?);
        }
    }

    // Find a stock system boot to remember (for reinstalling Magisk later).
    let kind_a = detect_boot(&a)?;
    let kind_b = detect_boot(&b)?;
    let stock = match (kind_a, kind_b) {
        (BootKind::Stock, _) => Some(a.clone()),
        (_, BootKind::Stock) => Some(b.clone()),
        _ => None,
    };
    if let Some(src) = stock {
        if let Some(parent) = Path::new(STOCK_BOOT).parent() {
            let _ = fs::create_dir_all(parent);
            match fs::copy(&src, STOCK_BOOT) {
                Ok(_) => notes.push("stock system boot saved for reinstall".into()),
                Err(e) => notes.push(format!("save stock boot: {e}")),
            }
        }
    } else if !Path::new(STOCK_BOOT).is_file() {
        notes.push("warning: no stock system boot saved; Magisk install will need one".into());
    }

    // Skyward image: prefer whichever slot already has it, else the one
    // this recovery is running from.
    let skyward = match (detect_boot(&a)?, detect_boot(&b)?) {
        (BootKind::Skyward, _) => Some(a.clone()),
        (_, BootKind::Skyward) => Some(b.clone()),
        _ => skyward_slot_now().ok().map(|s| boot_path(s)),
    };
    let skyward = skyward.context("no Skyward boot image found to mirror")?;
    let tmp = Path::new("/skyward/run/skyward.img");
    if let Some(parent) = tmp.parent() {
        fs::create_dir_all(parent).ok();
    }
    copy_device(&skyward, tmp)?;

    // Both slots become Skyward: any active slot starts Skyward.
    copy_device(tmp, &a)?;
    copy_device(tmp, &b)?;
    let _ = fs::remove_file(tmp);
    notes.push("Skyward written to both A and B".into());

    set_active(Slot::A).context("set A to start next")?;
    notes.push("slot A starts next (Skyward)".into());

    // Full Magisk removal.
    for gone in [
        ADB.to_string() + "/magisk",
        ADB.to_string() + "/magisk.db",
        ADB.to_string() + "/magisk.db-wal",
        ADB.to_string() + "/magisk.db-shm",
        MODULES.to_string(),
    ] {
        let path = Path::new(&gone);
        let result = if path.is_dir() {
            fs::remove_dir_all(path).map_err(|e| format!("{gone}: {e}"))
        } else if path.is_file() {
            fs::remove_file(path).map_err(|e| format!("{gone}: {e}"))
        } else {
            Ok(())
        };
        if let Err(why) = result {
            notes.push(why);
        }
    }

    let mut note = format!("Magisk removed; {}", notes.join("; "));
    note.push_str("; both slots start Skyward — install Magisk again to put the system back on A");
    Ok(note)
}

/// The module `id`'s own folder, where a module of that name is installed.
fn module_folder(id: &str) -> Result<PathBuf> {
    // A module name is a folder name Magisk itself accepted; refuse
    // anything that could climb out of the modules folder.
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
        bail!("{id:?} is not a module name");
    }
    let folder = Path::new(MODULES).join(id);
    if !folder.is_dir() {
        bail!("no module named {id} is installed");
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_name_that_climbs_out_is_refused() {
        assert!(set_enabled("../..", true).is_err());
        assert!(set_enabled("a/b", false).is_err());
        assert!(mark_remove("").is_err());
    }

    /// The ramdisk's two marks name one channel, or none at all: a slot is
    /// patched again on `None` rather than trusted, so the guessing cases
    /// are the ones worth pinning down.
    #[test]
    fn the_marks_of_a_patched_ramdisk_name_one_channel_or_none() {
        assert_eq!(channel_from_marks(true, None), Some(Channel::Stable));
        assert_eq!(channel_from_marks(true, Some(Channel::Stable)), Some(Channel::Stable));
        assert_eq!(channel_from_marks(false, Some(Channel::Alpha)), Some(Channel::Alpha));
        assert_eq!(channel_from_marks(true, Some(Channel::Alpha)), None);
        assert_eq!(channel_from_marks(false, Some(Channel::Stable)), None);
        assert_eq!(channel_from_marks(false, None), None);
    }

    /// An update writes the slot the phone is not running from, and refuses
    /// to write the one it is: the running slot is the way back from an
    /// image that does not start.
    #[test]
    fn an_update_writes_the_slot_this_recovery_does_not_run_from() {
        assert_eq!(update_slot(Slot::A), Slot::B);
        assert_eq!(update_slot(Slot::B), Slot::A);
        for running in [Slot::A, Slot::B] {
            let target = update_slot(running);
            assert_ne!(target, running);
            assert!(writable_slot(target, running).is_ok());
            assert!(writable_slot(running, running).is_err(), "the slot that runs is never written");
        }
        assert_eq!(
            writable_slot(Slot::A, Slot::A).unwrap_err().to_string(),
            "slot A is the one this recovery runs from, and an update does not write it"
        );
    }

    /// The tools are looked for where a Magisk release puts them, which is
    /// not the names they go by once they are out of it.
    #[test]
    fn the_tools_are_looked_for_where_the_release_puts_them() {
        assert_eq!(artefact_paths("magiskboot")[0], "lib/arm64-v8a/libmagiskboot.so");
        assert_eq!(artefact_paths("magisk32")[0], "lib/armeabi-v7a/libmagisk.so", "the app's 32-bit build of itself");
        assert_eq!(artefact_paths("bootctl"), ["lib/arm64-v8a/libbootctl.so", "assets/bootctl", "bootctl"]);
        assert_eq!(artefact_paths("boot_patch.sh")[0], "assets/boot_patch.sh");
        assert_eq!(artefact_paths("util_functions.sh")[1], "util_functions.sh", "a folder of the tools zipped as they are");
        for name in RUNTIME_FILES {
            assert!(artefact_paths(name).iter().any(|path| path == name), "{name} is looked for under its own name too");
        }
    }

    /// A release is read as a zip, written out under the names the patch
    /// runs the tools by, and what it does not carry is named rather than
    /// taken from another build.
    #[test]
    fn what_the_release_carries_is_taken_out_of_it() {
        let dir = std::env::temp_dir().join(format!("skyward-magisk-release-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let artefact = dir.join("app-release.apk");
        {
            let mut zip = zip::ZipWriter::new(fs::File::create(&artefact).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            for name in ["magisk", "magiskinit", "magiskboot", "magiskpolicy", "busybox", "init-ld", "bootctl"] {
                zip.start_file(format!("lib/arm64-v8a/lib{name}.so"), options).unwrap();
                zip.write_all(name.as_bytes()).unwrap();
            }
            zip.start_file("lib/armeabi-v7a/libmagisk.so", options).unwrap();
            zip.write_all(b"magisk32").unwrap();
            zip.start_file("assets/boot_patch.sh", options).unwrap();
            zip.write_all(b"./magiskboot unpack \"$1\"\n").unwrap();
            zip.start_file("assets/util_functions.sh", options).unwrap();
            zip.write_all(b"MAGISK_VER='0972f67d-alpha'\n").unwrap();
            zip.finish().unwrap();
        }
        let into = dir.join("tools");
        let missing = extract_tools(&artefact, &into).unwrap();
        assert!(missing.is_empty(), "the release carries every file the patch and the runtime need: {missing:?}");
        assert_eq!(fs::read(into.join("magisk32")).unwrap(), b"magisk32".to_vec(), "under the name the patch runs it by");
        assert_eq!(
            fs::read(into.join("boot_patch.sh")).unwrap(),
            b"./magiskboot unpack \"$1\"\n".to_vec(),
            "as it was written, byte for byte"
        );
        assert!(!wants_stub(&into), "a build whose patch names no stub app needs none");
        assert!(!into.join("stub.apk").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// What is downloaded is named after its address, and a name that would
    /// climb out of the folder it is written in is not taken from it.
    #[test]
    fn a_release_is_downloaded_under_a_name_of_its_own() {
        assert_eq!(artefact_name("https://github.com/vvb2060/Magisk/releases/download/31100/app-release.apk"), "app-release.apk");
        assert_eq!(artefact_name("https://example.com/a.zip?sig=1#frag"), "a.zip");
        assert_eq!(artefact_name("https://example.com/"), "magisk-release.zip");
        assert_eq!(artefact_name("https://example.com/a/../../b"), "b", "the last of the address, and nothing above it");
    }
}
