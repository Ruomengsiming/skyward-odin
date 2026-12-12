//! Magisk as it sits on the phone: the build installed under /data/adb,
//! and the modules beside it. The recovery reads what the system left
//! there; enabling or removing a module is a file the Magisk in the
//! system acts on at its next start.

use anyhow::{bail, ensure, Context, Result};
use skyward_vab::Slot;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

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
}

/// What a slot's boot image holds: Skyward, a Magisk-patched system, or
/// a stock system boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BootKind {
    Skyward,
    Magisk,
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
        return Ok(BootKind::Magisk);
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
        return Ok(BootKind::Magisk);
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
    let boot = magiskboot()?;
    let path = boot_path(slot);
    let work = Path::new("/skyward/run/restore-stock");
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let image = work.join("boot.img");
    copy_device(&path, &image)?;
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
/// Skyward. Seeds `magisk.db` so shell (and MMRL) get root without a prompt.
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
    } else if kind_a == BootKind::Magisk {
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

    // A = system (stock first), then patch Magisk onto it.
    let stock = stock_src.expect("a stock boot was found above");
    copy_device(&stock, &a)?;
    notes.push("system boot placed on A".into());
    if detect_boot(&a)? != BootKind::Magisk {
        notes.push(patch_boot(&a, channel)?);
    }

    // B = Skyward.
    if detect_boot(&b)? != BootKind::Skyward {
        copy_device(&skyward_tmp, &b)?;
        notes.push("Skyward placed on B".into());
    }
    let _ = fs::remove_file(&skyward_tmp);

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

/// Patch `boot` in place with Magisk tools for `channel`.
fn patch_boot(boot: &Path, channel: Channel) -> Result<String> {
    let tools = Path::new(channel.tools());
    let script = tools.join("boot_patch.sh");
    ensure_script(&script)?;
    let work = Path::new("/skyward/run/magisk-patch");
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let image = work.join("magisk-boot.img");
    copy_device(boot, &image)?;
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
    skyward_install::image::flash(&mut file, len, &[boot.to_path_buf()], &mut |_, _| {})?;
    let _ = fs::remove_file(&patched);
    let _ = fs::remove_dir_all(work);
    Ok(said
        .lines()
        .find(|l| l.contains("Magisk") || l.contains("Patching") || l.contains("Done"))
        .unwrap_or("Magisk patched the system slot's boot")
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
        if detect_boot(&boot_path(slot))? == BootKind::Magisk {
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
}
