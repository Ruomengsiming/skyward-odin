//! Magisk as it sits on the phone: the build installed under /data/adb,
//! and the modules beside it. The recovery reads what the system left
//! there; enabling or removing a module is a file the Magisk in the
//! system acts on at its next start.

use anyhow::{bail, ensure, Context, Result};
use std::fs;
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

/// Install Magisk in one step: patch a copy of the system slot's boot
/// image with the tools the recovery carries for `channel`, then write it
/// back. The tools live beside `boot_patch.sh`, which runs them by
/// relative name, so the work is done in that folder.
pub fn install_one_click(channel: Channel) -> Result<String> {
    let tools = Path::new(channel.tools());
    let script = tools.join("boot_patch.sh");
    ensure_script(&script)?;
    let boot = Path::new("/dev/block/by-name/boot_a");
    ensure!(boot.exists(), "{} is not there to patch", boot.display());
    let work = Path::new("/skyward/run");
    fs::create_dir_all(work).with_context(|| format!("make {}", work.display()))?;
    let image = work.join("magisk-boot.img");
    // fs::copy refuses a block device; read the partition and write the file.
    let mut from = fs::File::open(boot).with_context(|| format!("open {}", boot.display()))?;
    let mut to = fs::File::create(&image).with_context(|| format!("create {}", image.display()))?;
    std::io::copy(&mut from, &mut to).with_context(|| format!("copy {} to {}", boot.display(), image.display()))?;
    // boot_patch.sh runs ./magiskboot and writes new-boot.img beside itself.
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
    // Write the patched image back into the system slot's boot.
    let len = fs::metadata(&patched)?.len();
    let mut file = fs::File::open(&patched).with_context(|| format!("open {}", patched.display()))?;
    let device = Path::new("/dev/block/by-name/boot_a");
    skyward_install::image::flash(&mut file, len, &[device.to_path_buf()], &mut |_, _| {})?;
    let _ = fs::remove_file(&patched);
    let _ = fs::remove_file(&image);
    // Summarise what the script said, one line for the screen.
    let note = said
        .lines()
        .find(|l| l.contains("Magisk") || l.contains("Patching") || l.contains("Done"))
        .unwrap_or("Magisk installed into the system slot's boot")
        .trim()
        .to_string();
    Ok(note)
}

fn ensure_script(script: &Path) -> Result<()> {
    ensure!(script.is_file(), "the recovery carries no Magisk tools at {}", script.display());
    Ok(())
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
