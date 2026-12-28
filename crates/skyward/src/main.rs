use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use skyward_config::{ramdisk, DeviceConfig};
#[cfg(target_os = "android")]
use skyward_programs::secure::Started;
use skyward_sys::{bcb, Power};
use skyward_vab::SnapshotState;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

#[cfg(target_os = "android")]
mod backup;
#[cfg(target_os = "android")]
mod cellular;
#[cfg(target_os = "android")]
mod decrypt;
#[cfg(target_os = "android")]
mod filework;
#[cfg(target_os = "android")]
mod haptics;
#[cfg(target_os = "android")]
mod input;
#[cfg(target_os = "android")]
mod keys;
mod magisk;
#[cfg(target_os = "android")]
mod merge;
#[cfg(target_os = "android")]
mod mobile;
#[cfg(target_os = "android")]
mod partwork;
#[cfg(target_os = "android")]
mod pty;
#[cfg(target_os = "android")]
mod readings;
#[cfg(target_os = "android")]
mod relabel;
#[cfg(any(target_os = "android", test))]
mod reset;
#[cfg(target_os = "android")]
mod secure;
#[cfg(target_os = "android")]
mod services;
#[cfg(target_os = "android")]
mod settings;
#[cfg(target_os = "android")]
mod systems;
#[cfg(target_os = "android")]
mod ui;
#[cfg(target_os = "android")]
mod updates;
#[cfg(any(target_os = "android", test))]
mod waveform;
#[cfg(target_os = "android")]
mod wipe;
#[cfg(target_os = "android")]
mod wlan;

#[derive(Parser)]
#[command(name = "skyward", version, about = "Skyward recovery")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print what the About page shows, plus a partition summary.
    Info {
        /// Device configuration, e.g. devices/nezha.toml.
        #[arg(long)]
        config: String,
    },
    /// Print the suffix of the slot the phone runs from and, where the
    /// phone's boot control runs, what it holds of each slot; or switch
    /// to the slot named, so that the phone boots the other one next.
    Slot {
        /// The slot to start next, a or b; with none, only print.
        slot: Option<String>,
    },
    /// Stay resident with the boot control open and switch to the
    /// recovery slot the instant sys.powerctl asks for a reboot to
    /// recovery: a watcher that opens the HAL after the property is set
    /// finds it already torn down with the reboot.
    #[cfg(target_os = "android")]
    SlotWatch,
    /// List modules in dependency load order from a source directory.
    Modules {
        #[arg(long, default_value = "/vendor/lib/modules")]
        source: String,
    },
    /// Load kernel modules and their dependencies from the configured
    /// sources; with no names, the configuration's own list.
    Load {
        #[arg(long, default_value = "/skyward/device.toml")]
        config: String,
        names: Vec<String>,
    },
    /// Show the Magisk build the system carries and its modules; with a
    /// module name, turn it on or off, or ask Magisk to remove it; with
    /// --ensure, put the runtime the ramdisk carries under /data/adb.
    Magisk {
        /// The module to change, by the name of its folder.
        #[arg(long)]
        module: Option<String>,
        /// Let Magisk load the module at its next start.
        #[arg(long, conflicts_with_all = ["disable", "remove"])]
        enable: bool,
        /// Keep Magisk from loading the module at its next start.
        #[arg(long, conflicts_with_all = ["enable", "remove"])]
        disable: bool,
        /// Ask Magisk to take the module away at its next start.
        #[arg(long, conflicts_with_all = ["enable", "disable"])]
        remove: bool,
        /// Ask Magisk's channel whether a newer build exists.
        #[arg(long)]
        check: bool,
        /// Patch the system slot's boot with the stable Magisk tools the
        /// recovery carries and write it back: the one-click install.
        #[arg(long, conflicts_with_all = ["install_alpha", "uninstall"])]
        install: bool,
        /// The same with the alpha Magisk tools instead.
        #[arg(long, conflicts_with_all = ["uninstall"])]
        install_alpha: bool,
        /// Clean Magisk's extra modules, keeping skyward_slot so a reboot
        /// to recovery still starts Skyward (the system image is erofs).
        #[arg(long)]
        uninstall: bool,
        /// Put the Magisk runtime the ramdisk carries under /data/adb/magisk,
        /// so a system patched by this recovery starts with no repair of its
        /// runtime asked for; says that instead where /data is still closed.
        #[arg(long, conflicts_with_all = ["enable", "disable", "remove", "check", "install", "install_alpha", "uninstall"])]
        ensure: bool,
    },
    /// Bring the WLAN up, join a saved network if one is in range, and
    /// print how it stands: a check that the driver and auto-join work.
    #[cfg(target_os = "android")]
    Wlan {
        /// How long to wait for a join, in seconds.
        #[arg(long, default_value = "45")]
        wait: u64,
        /// Leave the WLAN up when done instead of taking it down.
        #[arg(long)]
        keep: bool,
        /// Join this SSID with the password saved for it, probing it as
        /// hidden when the scan does not show it.
        #[arg(long)]
        ssid: Option<String>,
    },
    /// Bring the cellular data call up: find the modem, mind the SIM's PIN,
    /// dial the carrier's APN, and give the rmnet interface its address.
    #[cfg(target_os = "android")]
    Cellular {
        /// The carrier's access point name. Left empty, nothing names one: the
        /// APN follows the SIM, and the mobile data provider resolves it from
        /// the modem's own default settings. Given, it is dialled as it stands.
        #[arg(long, default_value = "")]
        apn: String,
        /// The SIM's PIN, when the card asks for one.
        #[arg(long)]
        pin: Option<String>,
        /// Just report where the modem stands with the network and stop.
        #[arg(long)]
        regstate: bool,
        /// Just report the fields the dial is gated on and stop: the serving
        /// system's registration, CS and PS attach states and radio, then the
        /// packet domain's own view of itself.
        #[arg(long)]
        attach: bool,
        /// Send one of the probe SETs the device tests used and stop: `usim`
        /// (UIM 0x38), `rat` (NAS 0x33) or `plmn` (NAS 0x44).
        #[arg(long, value_name = "STEP")]
        probe: Option<String>,
    },
    /// Dump what the phone's programs logged, as the log page exports it.
    #[cfg(target_os = "android")]
    Logcat,
    /// Run as the recovery service (what init starts as /system/bin/recovery).
    Recovery,
    /// Reboot through init: system, recovery, fastboot, bootloader, edl, or
    /// off.
    Reboot { target: String },
    /// Print the bootloader control block in misc.
    Bcb,
    /// Print the logical partition metadata in super.
    Lp {
        /// The super partition, or an image of its start.
        #[arg(long = "super", default_value = "/dev/block/by-name/super")]
        super_dev: PathBuf,
        /// Metadata slot: 0 for _a, 1 for _b. Defaults to the booted slot.
        #[arg(long)]
        slot: Option<u32>,
    },
    /// Tell what a package or image is, the way the installer reads it.
    Identify { file: PathBuf },
    /// Discard all a block device holds and write zeros over its start, as
    /// a factory reset erases the data partition.
    #[cfg(target_os = "android")]
    Discard { device: PathBuf },
    /// Make a filesystem on a block device, f2fs or ext4, as a factory
    /// reset makes /metadata afresh.
    #[cfg(target_os = "android")]
    Mkfs { device: PathBuf, filesystem: String },
    /// Map the booted slot's partitions from super and mount them read-only.
    Mount,
    /// Unmount what `mount` mounted and remove its device-mapper devices.
    Umount,
    /// Print where an update stands: its state, the slot it came from, each
    /// snapshot as libsnapshot keeps it and as the kernel maps it, and the
    /// kernel's snapshot targets.
    Update,
    /// Merge the update into the slot the phone runs from, starting the
    /// merge where it has not begun, and follow it to its end.
    #[cfg(target_os = "android")]
    Merge,
    /// Keep the configuration's programs that this phone runs, and those
    /// its partitions name for its keys, going until stopped.
    #[cfg(target_os = "android")]
    Services {
        #[arg(long, default_value = "/skyward/device.toml")]
        config: String,
    },
    /// Print what the installed system's partitions say to do to use the
    /// phone's keys, in order, and do none of it. A build of the hardware
    /// the phone's init names as the phone starts is named first where it
    /// has no name yet.
    #[cfg(target_os = "android")]
    Keys,
    /// List the display connectors, their modes, CRTCs and planes.
    #[cfg(target_os = "android")]
    Kms {
        #[arg(long, default_value = "/dev/dri/card0")]
        card: String,
    },
    /// Play the vibration motor's click once, or the ticks of the screen
    /// going off by the power key, saying how strongly and for how long.
    #[cfg(target_os = "android")]
    Haptic {
        #[arg(long, default_value = "/skyward/device.toml")]
        config: String,
        /// Where on the strength slider, from 0 at its left end to 1 at its
        /// right.
        #[arg(long, default_value_t = skyward_ui::app::SLIDER_START)]
        position: f32,
        /// Play the ticks of the screen going off instead of the click.
        #[arg(long)]
        ticks: bool,
    },
    /// Save what the panel shows, as raw RGBA files cap-000.rgba onwards.
    #[cfg(target_os = "android")]
    Capture {
        out: PathBuf,
        #[arg(long, default_value_t = 1)]
        count: u32,
        /// Pause between captures, in milliseconds.
        #[arg(long, default_value_t = 100)]
        interval: u64,
        #[arg(long, default_value = "/dev/dri/card0")]
        card: String,
    },
    /// Set the system clock from the RTC and the offset Android keeps on
    /// persist, as the recovery does when it starts, and print the time in
    /// China, whose zone the clock keeps until the installed system's is
    /// known or another is chosen.
    #[cfg(target_os = "android")]
    Clock,
    /// Say whether a service has registered with the phone's service
    /// directory, such as android.hardware.security.keymint.IKeyMintDevice/default.
    #[cfg(target_os = "android")]
    Service { name: String },
    /// Report the phone's key service and, given a key directory Android
    /// wrote, unwrap the key it holds and say how long it is.
    #[cfg(target_os = "android")]
    Keymint {
        #[arg(long, default_value = "/metadata/vold/metadata_encryption/key")]
        key: PathBuf,
        /// Report instead what the key service keeps under this name, such
        /// as profile_key_name_decrypt_999.
        #[arg(long)]
        alias: Option<String>,
    },
    /// Report what the phone's older key service says of the key directory
    /// Android wrote, and whether it will unwrap the key it holds: the
    /// characteristics say whether the key is recognised, which is where
    /// the newer path's refusal to open the data partition comes from.
    #[cfg(target_os = "android")]
    Kmhidl {
        #[arg(long, default_value = "/metadata/vold/metadata_encryption/key")]
        key: PathBuf,
    },
    /// Make a key with the secure world and read it back, which says
    /// whether the path to that world is open at all: a key made now owes
    /// nothing to any key the phone already holds, so whether it can be
    /// made and then used says where the trouble with the phone's own key
    /// lies.
    #[cfg(target_os = "android")]
    Kmgen {
        /// What the key is bound to, which the secure world has to be
        /// given again for any key it will use.
        #[arg(long, default_value = "skyward-recovery")]
        app: String,
    },
    /// Say what the phone's credential service answers, which takes no
    /// credential and changes nothing.
    #[cfg(target_os = "android")]
    Gatekeeper,
    /// Say what the phone's weaver says of itself, which reads no slot and
    /// changes nothing.
    #[cfg(target_os = "android")]
    Weaver,
    /// Open the data partition with the key the phone keeps for it, check
    /// it and mount it writable as the phone does, and open each user's
    /// files that open; the owner's shared storage then shows at /sdcard.
    #[cfg(target_os = "android")]
    Data {
        /// What a user would type at their screen lock, where one is set.
        /// A wrong one is counted against that user by the phone's secure
        /// world, the same as a wrong try on the screen itself.
        #[arg(long)]
        credential: Option<String>,
        /// Close the data partition instead, as a factory reset does before
        /// it erases it: every other program holding it ends first.
        #[arg(long, conflicts_with = "credential")]
        close: bool,
    },
    /// Drive the panel and touchscreen with the recovery UI.
    #[cfg(target_os = "android")]
    Ui {
        #[arg(long, default_value = "/skyward/device.toml")]
        config: std::path::PathBuf,
        #[arg(long, default_value = "/skyward/MiSansVF.ttf")]
        font: std::path::PathBuf,
        /// The terminal's monospaced typeface.
        #[arg(long, default_value = "/skyward/KirkMono-Regular.ttf")]
        mono: std::path::PathBuf,
        /// Open on the unlock page instead of the home page.
        #[arg(long)]
        unlock: bool,
        /// After each frame, also write it as raw RGBA to this file.
        #[arg(long)]
        dump: Option<std::path::PathBuf>,
    },
}

/// Whether the binary was started by init as the recovery service rather
/// than as a CLI invocation (such as `/system/bin/recovery weaver` or
/// `/system/bin/recovery --help`). Stock init scripts invoke `recovery`
/// either with no arguments or with a recovery flag such as
/// `--wipe_data_skip_preinstall`.
fn starts_as_recovery(name: &std::ffi::OsStr, args: &[std::ffi::OsString]) -> bool {
    if name != "recovery" {
        return false;
    }
    match args.first().and_then(|arg| arg.to_str()) {
        None => true,
        Some("-h" | "--help" | "-V" | "--version") => false,
        Some(arg) => arg.starts_with("--"),
    }
}

fn main() -> Result<()> {
    // init starts the recovery service by path with no arguments (or a stock
    // recovery flag); subcommands such as `/system/bin/recovery weaver` run
    // through the CLI instead of starting a second recovery service.
    let started_as = std::env::args_os().next().unwrap_or_default();
    let name = Path::new(&started_as).file_name().unwrap_or_default();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if starts_as_recovery(name, &args) {
        return recovery();
    }
    // Install scripts run the commands linked to this binary by their names.
    if let Some(code) = skyward_install::commands::run(name, &args) {
        std::process::exit(code);
    }
    match Cli::parse().cmd {
        Cmd::Info { config } => info(&config),
        Cmd::Slot { slot: which } => slot(which.as_deref()),
        #[cfg(target_os = "android")]
        Cmd::SlotWatch => slot_watch(),
        Cmd::Modules { source } => modules(&source),
        Cmd::Load { config, names } => {
            let cfg = DeviceConfig::load(&config)?;
            let names = if names.is_empty() { cfg.modules.load.clone() } else { names };
            for path in load_modules(&cfg, &names)? {
                println!("{}", path.display());
            }
            Ok(())
        }
        Cmd::Magisk { module, enable, disable, remove, check, install, install_alpha, uninstall, ensure } => {
            magisk_cmd(module.as_deref(), enable, disable, remove, check, install, install_alpha, uninstall, ensure)
        }
        #[cfg(target_os = "android")]
        Cmd::Wlan { wait, keep, ssid } => wlan_cmd(wait, keep, ssid.as_deref()),
        #[cfg(target_os = "android")]
        Cmd::Cellular { apn, pin, regstate, attach, probe } => {
            cellular_cmd(&apn, pin.as_deref(), regstate, attach, probe.as_deref())
        }
        #[cfg(target_os = "android")]
        Cmd::Logcat => {
            let bytes = ui::logcat_dump()?;
            print!("{}", String::from_utf8_lossy(&bytes));
            Ok(())
        }
        Cmd::Recovery => recovery(),
        Cmd::Reboot { target } => {
            let p = Power::parse(&target).ok_or_else(|| anyhow!("unknown target {target:?}"))?;
            if p == Power::System {
                // On a phone without a recovery partition the system is in
                // the other slot's boot; a plain reboot would come back here.
                skyward_vab::boot::start_system().context("switch to the system's slot")?;
            }
            skyward_sys::power(p)
        }
        Cmd::Bcb => {
            let b = bcb::read(&bcb::misc())?;
            println!("command = {:?}", b.command);
            println!("args    = {:?}", b.args);
            println!("request = {:?}", b.request());
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Discard { device } => skyward_block::erase::discard(&device),
        #[cfg(target_os = "android")]
        Cmd::Mkfs { device, filesystem } => skyward_block::erase::make(&device, &filesystem, &[], false),
        Cmd::Lp { super_dev, slot } => lp(&super_dev, slot),
        Cmd::Update => update(),
        #[cfg(target_os = "android")]
        Cmd::Merge => {
            let slot = booted_slot()?;
            let start = skyward_vab::standing(slot)? == skyward_vab::Standing::Waiting;
            let end = merge::run(slot, start, &mut |m| println!("{m:?}"))?;
            println!("ended {end:?}");
            Ok(())
        }
        Cmd::Identify { file } => identify(&file),
        Cmd::Mount => {
            let mounts = skyward_vab::mount_partitions(booted_slot()?)?;
            for d in &mounts.damaged {
                println!("damaged: {d}");
            }
            for m in &mounts.partitions {
                println!("{:<14} {:<16} {:<18} {}", m.partition, m.device.display(), m.mount_point.display(), m.filesystem);
            }
            Ok(())
        }
        Cmd::Umount => skyward_vab::unmount_partitions(booted_slot()?),
        #[cfg(target_os = "android")]
        Cmd::Services { config } => {
            let slot = booted_slot()?;
            let props = skyward_info::installed_props(slot)?;
            let cfg = DeviceConfig::load(&config)?;
            let services: Vec<Started> = cfg.services.iter().filter(|s| s.runs_on(&props)).cloned().map(Started::from).collect();
            let libraries = secure::libraries()?;
            services::start(&services, libraries.as_deref())?;
            keys::start(&keys::found(slot, libraries.as_deref())?.steps?, &module_folders(&cfg)?)?;
            loop {
                std::thread::park();
            }
        }
        #[cfg(target_os = "android")]
        Cmd::Keys => {
            for line in keys::describe(&keys::found(booted_slot()?, secure::libraries()?.as_deref())?.steps?) {
                println!("{line}");
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Kms { card } => {
            print!("{}", skyward_ui::surface::kms::report(&card)?);
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Haptic { config, position, ticks } => {
            let haptics = DeviceConfig::load(&config)?.haptics.context("the configuration describes no vibration motor")?;
            haptics::probe(&haptics, position, ticks)
        }
        #[cfg(target_os = "android")]
        Cmd::Capture { out, count, interval, card } => {
            std::fs::create_dir_all(&out).with_context(|| format!("create {}", out.display()))?;
            for i in 0..count {
                let t0 = std::time::Instant::now();
                let c = skyward_ui::surface::kms::capture(&card)?;
                let path = out.join(format!("cap-{i:03}.rgba"));
                std::fs::write(&path, &c.data).with_context(|| format!("write {}", path.display()))?;
                println!("{} {}x{} in {} ms", path.display(), c.w, c.h, t0.elapsed().as_millis());
                std::thread::sleep(std::time::Duration::from_millis(interval));
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Clock => {
            let ms = skyward_sys::clock::set_from_rtc()?;
            let china = skyward_ui::app::listed(skyward_ui::app::FIRST_ZONE).context("the first zone is one listed")?;
            println!("{}", skyward_ui::fmt::datetime(skyward_ui::Lang::En, (ms / 1000) as i64, skyward_ui::fmt::rules(china)));
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Service { name } => {
            let binder = skyward_binder::driver::Binder::open()?;
            let described = if skyward_binder::service::declared(&binder, &name)? { "described" } else { "not described" };
            let running = match skyward_binder::service::find(&binder, &name)? {
                Some(_) => "registered",
                None => "not registered",
            };
            println!("{name} is {described} and {running}");
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Keymint { key, alias } => {
            let binder = skyward_binder::driver::Binder::open()?;
            let service = skyward_crypto::keymint::KeyMint::open(&binder)?;
            let hw = service.hardware()?;
            println!("keymint {} version {} at security level {} by {}", hw.name, hw.version, hw.security_level, hw.author);
            if let Some(alias) = alias {
                let held = skyward_crypto::keystore2::key_blob(Path::new(skyward_crypto::keystore2::DATABASE), &alias)?;
                println!("{alias} is a key of {} bytes", held.len());
                for (tag, value) in service.authorizations(&held, &[])? {
                    println!("  tag {tag} = {value} ({value:#x})");
                }
                match service.usable(&held, &[]) {
                    Ok(()) => println!("the key service unwraps it and will use it"),
                    Err(e) => println!("the key service will not use it: {e:#}"),
                }
                return Ok(());
            }
            let stored = skyward_crypto::keystore::StoredKey::load(&key)?;
            for (tag, value) in stored.authorizations(&service)? {
                println!("  tag {tag} = {value}");
            }
            let raw = stored.unwrap(skyward_crypto::keystore::Unwrap::Hardware(&service))?;
            println!("{} holds a key of {} bytes", key.display(), raw.len());
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Kmhidl { key } => {
            let (binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
            // Which kind the phone describes, so it is clear which path the
            // data partition takes: the newer kind, where one is described,
            // or the older kind through the hardware services.
            let described = match skyward_binder::service::declared(&binder, skyward_crypto::keymint::SERVICE) {
                Ok(true) => "described",
                Ok(false) => "not described",
                Err(why) => {
                    println!("could not ask about the newer key service: {why:#}");
                    "unknown"
                }
            };
            println!("the newer key service is {described}");
            let service = skyward_crypto::keymaster_hidl::KeymasterHidl::open(&hardware)?;
            match service.early_boot_ended() {
                Ok(()) => println!("the secure world was told the early boot is over"),
                Err(e) => println!("could not tell the secure world the early boot is over: {e:#}"),
            }
            // A call the service always answers, so it says whether a call
            // goes through at all before the harder ones are read.
            match service.hardware_info() {
                Ok((error, answer)) => println!("it answers for itself with code {error}: {answer:02x?}"),
                Err(e) => println!("it will not answer for itself: {e:#}"),
            }
            let stored = skyward_crypto::keystore::StoredKey::load(&key)?;
            let binding = stored.binding();
            let record = stored.key_blob().context("this key is wrapped by a secret")?.to_vec();
            println!("the key is bound to {} bytes: {binding:02x?}", binding.len());
            println!("its record is {} bytes", record.len());
            // Whether the key is one the service knows by what it is bound
            // to, or one bound to nothing at all: a record with no
            // application id of its own is refused for being given one, so
            // both are asked for, and the one the service accepts is the
            // one the phone actually uses.
            // Which of the two the service is told — the client id and the
            // application data — the record was made with: a record with
            // neither must be given neither, and one made with either must
            // be given it in the slot it was made for, or the service
            // counts the one given as a mismatch it will not load past.
            let asked = [
                ("client id bound", binding.as_slice(), &[][..]),
                ("application data bound", &[][..], binding.as_slice()),
                ("both bound", binding.as_slice(), binding.as_slice()),
                ("neither bound", &[][..], &[][..]),
            ];
            let mut known: Option<(&str, &[u8], &[u8])> = None;
            for (said, client_id, app_data) in asked {
                if known.is_some() {
                    break;
                }
                println!("asking with the {said}:");
                match service.authorizations_parts(&record, client_id, app_data) {
                    Ok(tags) => {
                        for (tag, value) in &tags {
                            match value {
                                skyward_crypto::keymaster_hidl::TagValue::Number(n) => println!("  tag {tag} = {n} ({n:#x})"),
                                skyward_crypto::keymaster_hidl::TagValue::Bytes(bytes) => {
                                    println!("  tag {tag} = {} bytes", bytes.len());
                                    if *tag == skyward_crypto::keymaster_hidl::TAG_APPLICATION_ID {
                                        println!("    application id {bytes:02x?}");
                                    }
                                }
                            }
                        }
                        println!("the key service knows the key with the {said}");
                        known = Some((said, client_id, app_data));
                    }
                    Err(e) => println!("the key service does not know it with the {said}: {e:#}"),
                }
            }
            // What the key is bound to is one thing the service is told,
            // and what a decryption is opened with is another: a record
            // with no application id of its own must be opened without
            // one, or the service counts the one given as a mismatch.
            let mut opened = false;
            for (said, client_id, app_data) in asked {
                if opened {
                    break;
                }
                match service.usable(&record, client_id, app_data) {
                    Ok(()) => {
                        println!("the key service will unwrap it and use it with the {said}");
                        opened = true;
                        match service.upgrade(&record, client_id, &[0; 12]) {
                            Ok(renewed) => println!("it renewed the key for the firmware running now: {} bytes", renewed.len()),
                            Err(e) => println!("it will not renew the key: {e:#}"),
                        }
                    }
                    Err(e) => println!("the key service will not use it with the {said}: {e:#}"),
                }
            }
            if !opened {
                // A key made for an older build of the firmware is renewed
                // for the one running now, which is the way the phone fixes
                // exactly that; tried anyway, as it takes no decryption.
                match service.upgrade(&record, &binding, &[0; 12]) {
                    Ok(renewed) => {
                        println!("it renewed the key for the firmware running now: {} bytes", renewed.len());
                        // What the renewed key is worth: whether it now opens
                        // a decryption at all, which the unrenewed one would not.
                        match service.usable(&renewed, &binding, &[]) {
                            Ok(()) => println!("the renewed key opens a decryption"),
                            Err(e) => println!("the renewed key will not open a decryption: {e:#}"),
                        }
                    }
                    Err(e) => println!("it will not renew the key: {e:#}"),
                }
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Kmgen { app } => {
            let (_binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
            let service = skyward_crypto::keymaster_hidl::KeymasterHidl::open(&hardware)?;
            // What the secure world has to be told before a key made while
            // the phone was unlocked will be used at all.
            match service.early_boot_ended() {
                Ok(()) => println!("the secure world was told the early boot is over"),
                Err(e) => println!("could not tell the secure world the early boot is over: {e:#}"),
            }
            let app_id = app.as_bytes();
            let made = match service.generate(app_id) {
                Ok(blob) => {
                    println!("the secure world made a key of {} bytes", blob.len());
                    blob
                }
                Err(e) => {
                    println!("the secure world will not make a key: {e:#}");
                    return Ok(());
                }
            };
            // What it says of that key, and whether it will use it: both ask
            // about a key it has just made, so neither can fail for want of
            // a key the phone already held.
            match service.characteristics_raw(&made, app_id) {
                Ok(raw) => println!("it answers for the new key with {} bytes", raw.len()),
                Err(e) => println!("it will not answer for the new key: {e:#}"),
            }
            match service.authorizations(&made, app_id) {
                Ok(tags) => {
                    println!("the new key's settings:");
                    for (tag, value) in &tags {
                        match value {
                            skyward_crypto::keymaster_hidl::TagValue::Number(n) => println!("  tag {tag} = {n} ({n:#x})"),
                            skyward_crypto::keymaster_hidl::TagValue::Bytes(bytes) => println!("  tag {tag} = {} bytes", bytes.len()),
                        }
                    }
                }
                Err(e) => println!("it will not say what the new key is for: {e:#}"),
            }
            match service.usable(&made, app_id, &[]) {
                Ok(()) => println!("the secure world will use the new key"),
                Err(e) => println!("the secure world will not use the new key: {e:#}"),
            }
            // A whole decryption opened and closed on the new key, which is
            // how the data partition's record is read: the body offered here
            // is not the right one, so the service is expected to refuse it
            // at the close. What is read is whether it refuses for the body
            // or for the note that rides along with update and finish — the
            // same note the call that tells the device unlocked sends.
            let body = [0u8; 32];
            match service.gcm_decrypt(&made, app_id, &[0u8; 12], &body, None) {
                Ok(plain) => println!("it decrypted {} bytes out of the new key", plain.len()),
                Err(e) => println!("it will not decrypt with the new key: {e:#}"),
            }
            match service.delete_key(&made) {
                Ok(()) => println!("the new key is dropped"),
                Err(e) => println!("the new key is not dropped: {e:#}"),
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Gatekeeper => {
            let (binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
            let gatekeeper = skyward_crypto::gatekeeper::Gatekeeper::open(&binder, &hardware)?;
            println!("the credential service answers for {}", gatekeeper.serves()?);
            match gatekeeper.version() {
                Ok(Some(version)) => println!("it serves version {version} of that interface"),
                Ok(None) => println!("it numbers its version in its own name"),
                Err(e) => println!("it will not say which version it serves: {e:#}"),
            }
            // A credential belonging to no one, which the secure world
            // cannot recognise and counts against nobody. What comes back
            // says whether the service takes a check at all, apart from
            // whether it recognises what it is given.
            match gatekeeper.verify(NOBODY, &[], &[]) {
                Ok(_) => println!("it took a credential belonging to no one"),
                Err(e) => println!("asked about a credential belonging to no one it says: {e:#}"),
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Weaver => {
            let binder = skyward_binder::driver::Binder::open()?;
            let c = skyward_crypto::weaver::Weaver::open(&binder)?.config()?;
            println!("the weaver has {} slots, keeps keys of {} bytes and values of {} bytes", c.slots, c.key_bytes, c.value_bytes);
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Data { close: true, .. } => {
            wipe::release_data()?;
            println!("the data partition is closed");
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Data { credential, close: false } => {
            use skyward_crypto::data;
            let (binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
            // A partition the phone's table has encrypted in no way opens
            // with no key service.
            let service = match data::keyed()? {
                true => Some(skyward_crypto::keyservice::KeyService::open(&binder, &hardware)?),
                false => None,
            };
            let opening = data::open_without_credential(service.as_ref())?;
            match &opening.mounted {
                Some(mounted) => {
                    if let Some(checked) = &mounted.checked {
                        print!("{}", checked.said);
                        println!("the check of {} ended with {}", mounted.mapped.display(), checked.status);
                    }
                    println!("{} holds {} at {}", mounted.mapped.display(), mounted.filesystem, data::MOUNT);
                }
                None => println!("{} is mounted already", data::MOUNT),
            }
            let mut closed = opening.closed;
            let asked = closed.iter().find(|c| !c.made_up).map(|c| c.user);
            if let (Some(credential), Some(user), Some(service)) = (&credential, asked, &service) {
                closed = data::unlock(service, &closed, user, credential.as_bytes())?;
            }
            for c in &closed {
                match &c.why {
                    Some(why) => println!("user {}'s own files stay closed: {why}", c.user),
                    None => println!("user {}'s own files stay closed", c.user),
                }
            }
            if closed.is_empty() {
                println!("every user's own files can be read");
            }
            Ok(())
        }
        #[cfg(target_os = "android")]
        Cmd::Ui { config, font, mono, unlock, dump } => {
            let cfg = DeviceConfig::load(&config)?;
            let start = if unlock { skyward_ui::app::Screen::Decrypt } else { skyward_ui::app::Screen::Home };
            // The programs the recovery service started for the phone's
            // keys are read from the partitions again, as it read them;
            // where they do not show, it started none.
            let mut programs = cfg.services.clone();
            match booted_slot().and_then(|slot| keys::found(slot, secure::libraries()?.as_deref())?.steps) {
                Ok(steps) => programs.extend(keys::programs(&steps)),
                Err(e) => eprintln!("the programs of the phone's keys are not known: {e:#}"),
            }
            let kept = settings::read()?;
            skyward_sys::usb::set_adb(kept.adb());
            ui::run(&cfg, &programs, &font, &mono, kept, bcb::Request::default(), start, dump.as_deref())
        }
    }
}

fn booted_slot() -> Result<skyward_vab::Slot> {
    skyward_vab::current_slot()?.context("not an A/B device")
}

/// The slot holding the installed system, whose partitions the phone's own
/// programs run from. On a phone without recovery partitions the recovery
/// runs from a boot partition of its own, and the system is in the other
/// slot's boot, as [`skyward_vab::boot::start_system`] takes it: where the
/// boot control cannot say which slot starts next, the recovery's own slot
/// is the one running. What the installed system made of its keys it made
/// with its own vendor, so that is the vendor the key service runs from.
/// A phone with recovery partitions runs its recovery from the slot it
/// boots the system from, which is the slot that is booted.
fn system_slot() -> Result<skyward_vab::Slot> {
    let suffix = skyward_block::system_slot_suffix()?.context("not an A/B device")?;
    skyward_vab::Slot::from_suffix(&suffix).with_context(|| format!("slot suffix {suffix:?}"))
}

fn lp(super_dev: &Path, slot: Option<u32>) -> Result<()> {
    let slot = match slot {
        Some(n) => n,
        None => booted_slot()?.number(),
    };
    let md = skyward_lp::read(super_dev, slot)?;
    let g = md.geometry;
    println!("slot {slot}: version {}.{}, flags {:#x}", md.major_version, md.minor_version, md.header_flags);
    println!(
        "geometry: {} metadata slots of {} bytes, logical block {} bytes",
        g.metadata_slot_count, g.metadata_max_size, g.logical_block_size
    );
    for d in &md.damaged {
        println!("damaged: {d}");
    }
    for d in &md.block_devices {
        println!(
            "device {}: first sector {}, {} bytes, alignment {} offset {}",
            d.partition_name, d.first_logical_sector, d.size, d.alignment, d.alignment_offset
        );
    }
    for gr in &md.groups {
        println!("group {}: max {} bytes", gr.name, gr.maximum_size);
    }
    for p in &md.partitions {
        println!(
            "partition {} group {} attributes {:#x}, {} bytes",
            p.name, md.groups[p.group].name, p.attributes, p.bytes()
        );
        let mut start = 0;
        for e in &p.extents {
            let end = start + e.sectors() - 1;
            match *e {
                skyward_lp::Extent::Linear { device, sector, .. } => {
                    println!("  {start} .. {end} linear {} {sector}", md.block_devices[device].partition_name)
                }
                skyward_lp::Extent::Zero { .. } => println!("  {start} .. {end} zero"),
            }
            start = end + 1;
        }
    }
    Ok(())
}

/// The folders of the module sources the configuration lists, in the
/// order a module is looked for in them.
fn module_folders(cfg: &DeviceConfig) -> Result<Vec<PathBuf>> {
    cfg.modules.sources.iter().map(|s| skyward_modules::source_dir(s)).collect()
}

/// Load `names` from the module sources the configuration lists.
fn load_modules(cfg: &DeviceConfig, names: &[String]) -> Result<Vec<PathBuf>> {
    skyward_modules::load(&module_folders(cfg)?, names)
}

/// Start the recovery's own logd where it needs libraries of the installed
/// system, make the phone's firmware reachable to its drivers, mount the
/// partitions its own programs and drivers use where it mounts them, load
/// the configured kernel modules, hand the files the phone's init hands
/// over as it boots to their accounts, and start the phone's own programs,
/// read from the partitions just mounted: on the 13 Ultra, the touchscreen
/// driver and the touch processing. Of the programs the configuration
/// names, only those this phone's build of the hardware runs are started.
/// The programs that use the phone's keys come after them, as `found`
/// among the phone's partitions: where what the partitions say could not
/// be made out, the phone's devices are up before that is said.
#[cfg(target_os = "android")]
fn bring_up(cfg: &DeviceConfig, slot: skyward_vab::Slot, found: Result<keys::Found>) -> Result<()> {
    let nodes = skyward_sys::ueventd::apply()?;
    skyward_sys::kmsg(&format!("{nodes} device nodes given the owner their phone describes"))?;
    let props = skyward_info::installed_props(slot)?;
    adopt_installed_version(&props)?;
    // Without logd the phone's own programs still run, and only what they
    // log is lost, so why it did not start goes to the kernel log.
    if let Some(logd) = &cfg.logd
        && let Err(e) = start_logd(logd)
    {
        skyward_sys::kmsg(&format!("logd not started: {e:#}"))?;
    }
    let services: Vec<Started> = cfg.services.iter().filter(|s| s.runs_on(&props)).cloned().map(Started::from).collect();
    // The drivers ask for their firmware by name, and the kernel looks only
    // in folders of its own unless told to pass on what it does not find
    // there to ueventd, which looks in the recovery's firmware folders.
    std::fs::write(FIRMWARE_FALLBACK, "1").with_context(|| format!("write 1 to {FIRMWARE_FALLBACK}"))?;
    if let Some(firmware) = &cfg.firmware {
        mount_firmware(&firmware.partition)?;
    }
    for name in &cfg.partitions.mounted {
        let at = skyward_block::fstab::mount(name)?;
        skyward_sys::kmsg(&format!("{name} is mounted on {}", at.display()))?;
    }
    for path in load_modules(cfg, &cfg.modules.load)? {
        skyward_sys::kmsg(&format!("loaded {}", path.display()))?;
    }
    setup_binder()?;
    if !cfg.owners.is_empty() {
        let handed = hand_over(&cfg.owners)?;
        skyward_sys::kmsg(&format!("{handed} of the phone's own files handed to the accounts its init gives them"))?;
    }
    // libxml2 on the installed system needs libandroidicu from the i18n
    // bundle; without it qseecomd (and so keymasterd) cannot link.
    match secure::bundle("com.android.i18n") {
        Ok(Some(at)) => skyward_sys::kmsg(&format!("the i18n bundle is at {}", at.display()))?,
        Ok(None) => skyward_sys::kmsg("the phone carries no i18n bundle")?,
        Err(e) => skyward_sys::kmsg(&format!("the i18n bundle did not open: {e:#}"))?,
    }
    // The programs that use the phone's keys are linked against libraries
    // the recovery's own folder does not hold, so these are in place before
    // any of them starts.
    if let Some(libraries) = &cfg.libraries {
        place_libraries(libraries)?;
    }
    // What the phone describes is known wherever its partitions could be
    // read at all; what they say of its keys may still not be.
    let (described, found) = match found {
        Ok(found) => (found.described, found.steps),
        Err(e) => (Vec::new(), Err(e)),
    };
    // What either service directory has to know of, it has to know before
    // anything registers with it, so both are told of the configuration's
    // programs and of those that use the phone's keys together.
    let key_programs = found.as_deref().map(keys::programs).unwrap_or_default();
    let programs = || services.iter().map(|p| &p.service).chain(&key_programs);
    let hardware: Vec<String> = programs().filter_map(|s| s.ready_hardware_service.clone()).collect();
    if !hardware.is_empty() {
        secure::prepare_hardware_directory(&hardware)?;
        skyward_sys::kmsg("the directory for the phone's hardware services can run")?;
    }
    // A program that registers with the service directory needs the
    // directory to know the phone describes what it registers, and so does
    // the secure element service where the recovery serves it. The WLAN's
    // supplicant registers whenever the WLAN is turned on, and the
    // directory can no longer start again by then: the key service
    // registers with it below, and nothing would register that again.
    let mut registering: Vec<String> = programs().flat_map(|s| s.ready_service.iter().chain(&s.registers).cloned()).collect();
    if found.as_deref().is_ok_and(keys::serves_elements) {
        registering.push(skyward_omapi::SERVICE.to_string());
    }
    registering.extend(cfg.wlan.iter().map(|w| w.service.clone()));
    // A program may register more than the recovery waits for, as the
    // WLAN's supplicant registers its maker's own service beside
    // Android's, and ends where the directory turns one of them away. So
    // the directory is told of all the phone describes, as the phone's
    // own is.
    let mut told = registering.clone();
    told.extend(described.into_iter().filter(|name| !registering.contains(name)));
    secure::start_directories()?;
    if !told.is_empty() {
        secure::publish_descriptions(&told)?;
        skyward_sys::kmsg(&format!("the service directory is told of {} of the phone's own services", told.len()))?;
    }
    let libraries = secure::libraries()?;
    if let Some(dir) = &libraries {
        skyward_sys::kmsg(&format!("the phone's own libraries are at {}", dir.display()))?;
    }
    // A recovery that runs from a boot partition of its own boots the other
    // slot's, and init mounted the slotselect partitions from it. The
    // system's firmware is the system slot's, whose keymaster app the
    // secure world's loader is to use, so the mounts are made from it
    // before the phone's own programs (the keymaster among them) start.
    if let Err(e) = skyward_block::fstab::mount_system_slotselect() {
        skyward_sys::kmsg(&format!("the system slot's firmware mounts did not all come up: {e:#}"))?;
    }
    // The modem and IPA firmware subsystems: the bootloader loads them when
    // the system boots but not when the recovery does, so the recovery asks
    // again once the firmware is mounted. Their PIL requests do not honor
    // firmware_class.path (the 5.4 fw_path is one-shot, and subsys-pil-tz
    // requests through a per-device path), so the firmware is placed where
    // the standard loader searches — /etc/firmware, where the WLAN firmware
    // lives — before the IPA is asked for. This runs after the mounts above:
    // init leaves the modem partition bound on /vendor/firmware, hiding the
    // vendor's own firmware directory, and taking it down is what shows
    // the ipa_fws files the vendor keeps there.
    if let Some(modem) = &cfg.modem {
        // The modem's PIL bring-up may belong to another program, while the
        // userspace its QMI framework reaches for stays the recovery's. This
        // asks nothing of PIL, so it is safe to do without re-probing.
        if modem.helpers {
            start_modem_helpers();
        }
        for device in &modem.reprobe {
            if device == "soc:qcom,ipa_fws" {
                // A copy fails for a folder not there: /etc/firmware is made
                // by whoever first places a file for the loader, and on a
                // recovery nothing does that until the WLAN is asked for.
                std::fs::create_dir_all("/etc/firmware")
                    .with_context(|| "make /etc/firmware")?;
                for name in [
                    "ipa_fws.mdt", "ipa_fws.elf",
                    "ipa_fws.b00", "ipa_fws.b01", "ipa_fws.b02", "ipa_fws.b03", "ipa_fws.b04",
                ] {
                    let from = format!("/vendor/firmware/{name}");
                    let to = format!("/etc/firmware/{name}");
                    let placed = std::fs::read(&from)
                        .map_err(|e| anyhow!("read {from}: {e}"))
                        .and_then(|held| std::fs::write(&to, held).map_err(|e| anyhow!("write {to}: {e}")));
                    match placed {
                        Ok(()) => skyward_sys::kmsg(&format!("placed {name} for the IPA firmware"))?,
                        Err(e) => skyward_sys::kmsg(&format!("did not place {name}: {e:#}"))?,
                    }
                }
                // Writing 1 to /dev/ipa makes the IPA driver call
                // subsystem_get("ipa_fws"), which loads the firmware and
                // brings up rmnet_ipa0. (Unbind/bind of soc:qcom,ipa_fws does
                // not request the firmware; only the /dev/ipa trigger does.)
                match std::fs::write("/dev/ipa", "1") {
                    Ok(()) => skyward_sys::kmsg("IPA firmware subsystem powered up")?,
                    Err(e) => skyward_sys::kmsg(&format!("IPA firmware subsystem did not power up: {e:#}"))?,
                }
            } else if device == "4080000.qcom,mss" {
                // The modem's QMI framework reads its EFS and NV through the
                // phone's own rmt_storage (with tftp_server serving firmware
                // it may ask for again) and loads the carrier NV from persist.
                // The recovery starts neither, so the modem comes ONLINE (PIL
                // boots, QMI Readiness arrives) but its QMI services never
                // register. Bring the userspace helpers up before the boot.
                // With `helpers` set they were started before this loop, and
                // each start forks the daemons anew.
                if !modem.helpers {
                    start_modem_helpers();
                }
                // The modem's PIL firmware lives on the modem partition, which
                // mount_system_slotselect remounts at /vendor/firmware_mnt
                // (under image/). The loader searches /etc/firmware (the same
                // sysfs-fallback path the WLAN and ipa_fws use), so the modem
                // files are placed there before the subsystem is asked for.
                std::fs::create_dir_all("/etc/firmware")
                    .with_context(|| "make /etc/firmware")?;
                let mut placed = 0usize;
                if let Ok(entries) = std::fs::read_dir("/vendor/firmware_mnt/image") {
                    for entry in entries.flatten() {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        if !name.starts_with("modem") {
                            continue;
                        }
                        let from = entry.path();
                        let to = std::path::Path::new("/etc/firmware").join(name.as_ref());
                        match std::fs::read(&from)
                            .map_err(|e| anyhow!("read {from:?}: {e}"))
                            .and_then(|held| std::fs::write(&to, held).map_err(|e| anyhow!("write {to:?}: {e}")))
                        {
                            Ok(()) => placed += 1,
                            Err(e) => skyward_sys::kmsg(&format!("did not place {name}: {e:#}"))?,
                        }
                    }
                }
                if placed > 0 {
                    skyward_sys::kmsg(&format!("placed {placed} modem firmware files for the PIL loader"))?;
                }
                // The modem's QMI framework reads its EFS and NV through the
                // phone's own rmt_storage (with tftp_server serving firmware
                // it may ask for again). Both register on QRTR as they come
                // up; the verified provider bring-up waits until the two
                // vendor storage services (RMTFS 14, TFTP 4096) are published
                // before the modem is started, so the modem never boots
                // against a storage channel that is not serving yet.
                let mut storage_ready = false;
                if let Ok(sock) = skyward_net::qmi::Socket::open() {
                    for _ in 0..10 {
                        let found = skyward_net::qmi::discover(&sock, &[14, 4096], std::time::Duration::from_millis(200));
                        let has = |svc: u16| found.iter().any(|e| e.service == svc);
                        if has(14) && has(4096) {
                            storage_ready = true;
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                }
                if storage_ready {
                    skyward_sys::kmsg("QRTR storage services rmtfs(14) and tftp(4096) are published")?;
                } else {
                    skyward_sys::kmsg("QRTR storage services were not ready before the modem start")?;
                }
                // The AERA provider starts the modem itself via
                // modem_loader.ko (session.cpp:529-531). Starting it here
                // too makes the provider see a modem it did not boot and
                // refuse to take over (session.cpp:497). Skip the modem
                // start entirely when the provider is packed in.
                if std::path::Path::new("/system/bin/aera-cellular-provider").exists() {
                    skyward_sys::kmsg("AERA provider is present; it starts the modem itself")?;
                } else {
                // Load modem_loader.ko first: its init_module calls
                // subsystem_get_with_fwname("modem", NULL), the same PIL
                // entry the system's own loader uses. AERA's working dial
                // starts the modem this way (session.cpp:529-531), and the
                // /dev/subsys_modem fallback below may not wire the IPA data
                // path the same way.
                let mut loaded = false;
                for root in ["/system/bin", "/vendor/lib/modules", "/lib/modules"] {
                    let path = format!("{root}/modem_loader.ko");
                    if let Ok(f) = std::fs::File::open(&path) {
                        // SAFETY: finit_module is a plain syscall on a valid fd.
                        // The second argument is module parameters; AERA
                        // passes "" (not NULL — that is EFAULT on this kernel).
                        let r = unsafe {
                            libc::syscall(libc::SYS_finit_module, f.as_raw_fd(), c"".as_ptr(), 0i32)
                        };
                        if r == 0 {
                            skyward_sys::kmsg("modem_loader: init_module called subsystem_get_with_fwname")?;
                            loaded = true;
                            break;
                        }
                        let e = std::io::Error::last_os_error();
                        if e.raw_os_error() == Some(libc::EEXIST) {
                            skyward_sys::kmsg("modem_loader: already loaded")?;
                            loaded = true;
                            break;
                        }
                        skyward_sys::kmsg(&format!("modem_loader: {path}: {e:#}"))?;
                    }
                }
                if !loaded {
                    // Fall back to /dev/subsys_modem: opening it calls
                    // subsystem_get on the modem and holds a subsystem
                    // reference. Without a held reference the modem's PIL
                    // boot completes and is then torn down a moment later
                    // (refcnt reaches zero -> subsystem_restart_dev). The fd
                    // is leaked on purpose so the modem stays ONLINE for the
                    // life of the recovery.
                    match std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open("/dev/subsys_modem")
                    {
                        Ok(handle) => {
                            skyward_sys::kmsg("holding the modem subsystem open")?;
                            std::mem::forget(handle);
                        }
                        Err(e) => skyward_sys::kmsg(&format!("could not hold the modem subsystem open: {e:#}"))?,
                    }
                }
                } // end of "no AERA provider" branch
            } else {
                skyward_sys::kmsg(&format!("modem subsystem {device} is left as the kernel left it"))?;
            }
        }
        // With the modem and IPA up, dial the data call the recovery is set
        // to bring up, as the system's RIL would. The modem's QMI services
        // take a moment to register after the PIL boot, so the dial waits for
        // them; a refusal is logged and the recovery carries on.
        if let Some(apn) = &modem.auto_dial {
            match cellular::connect(apn, None) {
                Ok(ifname) => skyward_sys::kmsg(&format!("cellular: dialed the {apn} call, interface {ifname}"))?,
                Err(e) => skyward_sys::kmsg(&format!("cellular: the {apn} dial was refused: {e:#}"))?,
            }
        }
    }
    services::start(&services, libraries.as_deref())?;
    let steps = found.context("make out from the phone's partitions how its keys are used")?;
    for line in keys::describe(&steps) {
        skyward_sys::kmsg(&format!("for the phone's keys: {}", line.replace("\n  ", ", ")))?;
    }
    keys::start(&steps, &module_folders(cfg)?)?;
    agree_on_the_notes_key(&registering)
}

/// How long a file handed over may take to be there once the modules are
/// loaded: a driver makes its files as it takes its device up, and ueventd
/// makes the device's node once the kernel has told it of the device,
/// either of which may come after the load of the module returns.
#[cfg(target_os = "android")]
const FILES_MADE: std::time::Duration = std::time::Duration::from_secs(5);

/// Give each file the phone's own init hands over as it boots to the
/// account it names, with the mode it gives, as its chown and chmod lines
/// do. The files are the ones the modules just loaded make, which the
/// phone's own programs open as those accounts; one not there yet is
/// waited for.
#[cfg(target_os = "android")]
fn hand_over(owners: &[skyward_config::Owners]) -> Result<usize> {
    use skyward_sys::ueventd;
    use std::os::unix::fs::PermissionsExt;
    let known = ueventd::accounts(&ueventd::PASSWD_FILES.iter().chain(&ueventd::GROUP_FILES).copied().collect::<Vec<_>>());
    let id = |name: &str| ueventd::account(&known, name).with_context(|| format!("the phone has no account named {name}"));
    let mut handed = 0;
    for run in owners {
        let (uid, gid) = (id(&run.user)?, id(&run.group)?);
        for path in &run.paths {
            skyward_sys::wait_file(Path::new(path), FILES_MADE).context("wait for a file the modules just loaded make")?;
            std::os::unix::fs::chown(path, Some(uid), Some(gid)).with_context(|| format!("give {path} to {}:{}", run.user, run.group))?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(run.mode))
                .with_context(|| format!("give {path} the mode {:o}", run.mode))?;
            handed += 1;
        }
    }
    Ok(handed)
}

/// The folder the recovery's own programs load their libraries from.
#[cfg(target_os = "android")]
const RECOVERY_LIBRARIES: &str = "/system/lib64";

/// How long logd may take to say it is ready once started.
#[cfg(target_os = "android")]
const LOGD_READY: std::time::Duration = std::time::Duration::from_secs(5);

/// Give the recovery's own logd the libraries of the installed system it
/// loads, and start it at once rather than on init's next try, so that it
/// keeps what the phone's own programs log from their start. Each library
/// is copied beside the recovery's own under a name of its own and then
/// renamed into place, so a logd an earlier run of the recovery service
/// started keeps the copy it has open.
#[cfg(target_os = "android")]
fn start_logd(logd: &skyward_config::Logd) -> Result<()> {
    for library in &logd.libraries {
        services::place(Path::new(library), Path::new(RECOVERY_LIBRARIES))?;
    }
    skyward_sys::set_prop("ctl.start", "logd")?;
    skyward_sys::wait_prop("logd.ready", "true", LOGD_READY)?;
    skyward_sys::kmsg(&format!("logd runs with {} libraries of the installed system", logd.libraries.len()))
}

/// Put the libraries the phone keeps where a recovery's loader does not
/// look beside the recovery's own, and say how many are there: the programs
/// that use the phone's keys are linked against them, and on a phone whose
/// partitions were built against no bundle of libraries that the recovery
/// carries, nothing else puts them within reach.
#[cfg(target_os = "android")]
/// Mount the binder filesystem and point the nodes the phone's own
/// programs open at it: a recovery uses none of binder itself and leaves
/// none of its nodes in place, while the secure world's services
/// register with the service directory over `/dev/binder` and reach the
/// hardware over `/dev/hwbinder`.
#[cfg(target_os = "android")]
fn setup_binder() -> Result<()> {
    use std::ffi::CString;
    use std::os::unix::fs::symlink;
    const BINDERFS: &str = "/dev/binderfs";
    let root = Path::new(BINDERFS);
    if !root.join("binder").exists() {
        std::fs::create_dir_all(root).with_context(|| format!("make {BINDERFS}"))?;
        let (source, target, fs) = (CString::new("binder")?, CString::new(BINDERFS)?, CString::new("binder")?);
        if unsafe { libc::mount(source.as_ptr(), target.as_ptr(), fs.as_ptr(), 0, std::ptr::null()) } != 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::EBUSY) {
                return Err(e).with_context(|| format!("mount binder at {BINDERFS}"));
            }
        }
    }
    let mut made = 0;
    for name in ["binder", "hwbinder", "vndbinder"] {
        let to = root.join(name);
        let link = Path::new("/dev").join(name);
        if !link.exists() && to.exists() {
            symlink(&to, &link).with_context(|| format!("point {} at {}", link.display(), to.display()))?;
            made += 1;
        }
        // The system's own init opens the binder to every program; a
        // recovery's, which uses none of it, leaves it root's alone, and
        // the directory and the services that register with it run as the
        // users their init scripts name.
        if to.exists() {
            std::fs::set_permissions(&to, std::os::unix::fs::PermissionsExt::from_mode(0o666))
                .with_context(|| format!("open {} to every program", to.display()))?;
        }
    }
    skyward_sys::kmsg(&format!("the secure world's binder is at {BINDERFS}, with {made} nodes pointed at it"))
}

fn place_libraries(libraries: &skyward_config::Libraries) -> Result<()> {
    // Only what the recovery's own folder lacks is put there. What the
    // recovery runs itself, adbd and its logd among them, is linked
    // against the copy its own build carries, and putting the installed
    // system's over it is what takes the port away from adbd.
    let mut placed = 0;
    for library in &libraries.paths {
        let name = Path::new(library).file_name().context("a library names no file")?;
        if Path::new(RECOVERY_LIBRARIES).join(name).exists() {
            continue;
        }
        services::place(Path::new(library), Path::new(RECOVERY_LIBRARIES))?;
        placed += 1;
    }
    skyward_sys::kmsg(&format!("{placed} of the phone's own libraries put beside the recovery's, where the recovery lacked them"))
}

/// Have the parts of the secure world that keep keys agree on the key they
/// sign their notes with, where the phone has any that do. Android's key
/// service has them agree as the phone starts; until they have, the
/// credential service cannot write a note the key service will take, and
/// the keys the phone guards behind a screen lock stay unusable.
#[cfg(target_os = "android")]
fn agree_on_the_notes_key(registered: &[String]) -> Result<()> {
    let interface = format!("{}/", skyward_crypto::sharedsecret::INTERFACE);
    let names: Vec<String> = registered.iter().filter(|n| n.starts_with(&interface)).cloned().collect();
    if names.is_empty() {
        return Ok(());
    }
    let binder = skyward_binder::driver::Binder::open()?;
    let agreed = skyward_crypto::sharedsecret::agree(&binder, &names)?;
    skyward_sys::kmsg(&format!("{agreed} of the secure world agreed on the key it signs its notes with"))
}

/// A slot of the credential service that belongs to no user, which the
/// phone numbers its own from nothing upwards.
#[cfg(target_os = "android")]
const NOBODY: u32 = u32::MAX;

/// The switch that has the kernel pass the firmware requests it cannot
/// answer itself on to ueventd.
#[cfg(target_os = "android")]
const FIRMWARE_FALLBACK: &str = "/proc/sys/kernel/firmware_config/force_sysfs_fallback";

/// Where the firmware partition is shown as well: the recovery's own
/// ueventd looks in the image folder inside it.
#[cfg(target_os = "android")]
const FIRMWARE_SHOWN: &str = "/firmware";

/// Mount the partition holding the firmware images where and as the
/// phone's own table mounts it, which is where the loaders of the secure
/// world's apps look for theirs, and show it where the recovery's ueventd
/// looks for the rest. Both stay when the recovery service starts again.
#[cfg(target_os = "android")]
/// Raise every USB `input_current_limit` under the platform the charger
/// sits on, to `want` microamps. The value the driver had is returned.
/// A phone whose charger leaves the limit at a floor that only covers the
/// recovery's own load charges the battery not at all until this runs.
#[cfg(target_os = "android")]
fn raise_usb_input_current(want: u64) -> Result<u64> {
    fn find(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        if depth == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.file_name().is_some_and(|n| n == "input_current_limit") {
                out.push(path.clone());
            } else if path.is_dir() && !path.is_symlink() {
                find(&path, depth - 1, out);
            }
        }
    }
    let mut found = Vec::new();
    find(Path::new("/sys/devices/platform"), 7, &mut found);
    if found.is_empty() {
        bail!("no USB input_current_limit is under /sys/devices/platform");
    }
    let mut was = 0u64;
    let mut wrote = 0;
    let mut last_err = None;
    for path in &found {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let old: u64 = text.trim().parse().unwrap_or(0);
        was = was.max(old);
        match std::fs::write(path, want.to_string()) {
            Ok(()) => wrote += 1,
            Err(e) => last_err = Some(format!("{}: {e}", path.display())),
        }
    }
    if wrote == 0 {
        bail!(
            "no input_current_limit accepted {want}{}",
            last_err.map(|e| format!(" ({e})")).unwrap_or_default()
        );
    }
    Ok(was)
}

/// Bring up the userspace the modem's QMI framework reaches for: rmt_storage
/// carries the modem's EFS (its own NV) over the AP's channel, tftp_server
/// serves firmware the modem may ask for again, and persist holds the
/// carrier NV the modem loads at boot, bound where its firmware path looks
/// for it. Without them the modem comes ONLINE (PIL boots, QMI Readiness is
/// received) but its QMI services never register with the QRTR nameserver.
/// Failures are logged; none may stop the recovery's boot.
fn start_modem_helpers() {
    for (program, libraries) in [
        ("/vendor/bin/rmt_storage", "/vendor/lib64:/system/lib64"),
        ("/vendor/bin/tftp_server", "/vendor/lib64:/system/lib64"),
    ] {
        match std::process::Command::new(program)
            .env("LD_LIBRARY_PATH", libraries)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => {
                let pid = child.id();
                std::thread::sleep(std::time::Duration::from_millis(1200));
                // A daemon may fork and let its parent exit; name it by the
                // process name, not the pid it was started with.
                let name = program.rsplit('/').next().unwrap_or(program);
                let alive = std::fs::read_dir("/proc")
                    .map(|entries| {
                        entries.filter_map(std::result::Result::ok).any(|e| {
                            std::fs::read_to_string(e.path().join("comm"))
                                .is_ok_and(|c| c.trim() == name)
                        })
                    })
                    .unwrap_or(false);
                let _ = skyward_sys::kmsg(&format!(
                    "{program} pid={pid} {}",
                    if alive { "is running" } else { "exited" }
                ));
                // The daemon is not waited for; keep it running past the
                // recovery's own end by dropping the handle unread.
                std::mem::forget(child);
            }
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("could not start {program}: {e:#}"));
            }
        }
    }
    // Persist, mounted where the recovery keeps it and bound where the modem
    // looks for it; already a mount point, or left where it is.
    let at = Path::new("/skyward/persist");
    if skyward_block::mount::is_mount_point(at).unwrap_or(false) {
        let _ = skyward_sys::kmsg("persist already mounted");
    } else {
        let made = std::fs::create_dir_all(at);
        let mounted = match made {
            Ok(()) => skyward_block::mount::mount(
                Path::new("/dev/block/by-name/persist"),
                at,
                "ext4",
                &[],
            ),
            Err(e) => {
                let _ = skyward_sys::kmsg(&format!("could not make {}: {e:#}", at.display()));
                return;
            }
        };
        if let Err(e) = mounted {
            let _ = skyward_sys::kmsg(&format!("could not mount persist: {e:#}"));
        }
    }
    let into = Path::new("/mnt/vendor/persist");
    if std::fs::create_dir_all(into).is_ok() {
        let src = std::ffi::CString::new(at.to_string_lossy().as_bytes());
        let dst = std::ffi::CString::new(into.to_string_lossy().as_bytes());
        if let (Ok(src), Ok(dst)) = (src, dst) {
            let bound = unsafe {
                libc::mount(src.as_ptr(), dst.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null())
            };
            if bound != 0 {
                let _ = skyward_sys::kmsg(&format!(
                    "could not bind persist: {}",
                    std::io::Error::last_os_error()
                ));
            }
        }
    }
}

fn mount_firmware(partition: &str) -> Result<()> {
    let shown = Path::new(FIRMWARE_SHOWN);
    if skyward_block::mount::is_mount_point(shown)? {
        return Ok(());
    }
    let at = skyward_block::fstab::mount(partition)?;
    std::fs::create_dir_all(shown).with_context(|| format!("make {}", shown.display()))?;
    skyward_block::mount::bind(&at, shown)?;
    skyward_sys::kmsg(&format!("{partition} is mounted on {}, shown at {}", at.display(), shown.display()))
}

/// What the phone's own secure services read to tell the secure world which
/// build is running: the system's version and patch level, and the vendor
/// partition's patch level. A recovery image carries its own, older build's
/// values; the secure world then sees keys the installed system made as
/// made under a build it does not know, and refuses them. The recovery's
/// property files leave these out so that they can be set here instead.
///
/// The patch levels are set to [`RECOVERY_PATCH`] rather than to the
/// installed system's. The secure world renews a key only when the numbers
/// it is told differ from the ones the key carries; being told the system's
/// own numbers leaves the key as the system made it, and the recovery's
/// secure world then cannot verify the system's signature over it — it
/// answers `INVALID_KEY_BLOB` where the phone's own recovery answers
/// `KEY_REQUIRES_UPGRADE` and renews. The recovery carries no patch level
/// of its own, and reports none, which is what makes it renew. The two
/// properties also have to exist at all: the key service waits for them
/// before it registers, so leaving them unset keeps it from coming up.
#[cfg(target_os = "android")]
const BUILD_VERSION: [&str; 4] = ["ro.build.version.release", "ro.build.version.sdk", "ro.build.version.security_patch", "ro.vendor.build.security_patch"];

/// The patch level the recovery reports: no real one. Any level past the
/// installed system's makes the secure world renew the keys that system
/// made, and a date far enough out is one no system will have reached.
#[cfg(target_os = "android")]
const RECOVERY_PATCH: &str = "2099-12-31";

/// Set each of [`BUILD_VERSION`] to the installed system's value, except the
/// patch levels, which are set to [`RECOVERY_PATCH`]. An earlier run of the
/// recovery service may have set it already, and init sets such
/// a property only once.
#[cfg(target_os = "android")]
fn adopt_installed_version(props: &std::collections::HashMap<String, String>) -> Result<()> {
    for name in BUILD_VERSION {
        let value = if name.ends_with("security_patch") {
            RECOVERY_PATCH.to_string()
        } else {
            props.get(name)
                .with_context(|| format!("the installed system says no {name}"))?
                .clone()
        };
        if skyward_sys::prop(name).as_ref() != Some(&value) {
            skyward_sys::set_prop(name, &value)?;
        }
        skyward_sys::kmsg(&format!("{name} is {value}"))?;
    }
    Ok(())
}

/// The recovery service. Its own folder is made and its log kept there from
/// the start. The settings kept are read next, for whether adb is on, and
/// where it is adb comes up before anything else, so a failure later on
/// can be inspected; file transfer joins the port once the screen starts.
/// Then the boot request in misc is read. A request whose work
/// goes on stays in misc until the work is done; any other is cleared at
/// once, so that any reboot from here boots the system. Failures go to the
/// kernel log and still end the process, which init then starts again.
fn recovery() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let run = || -> Result<()> {
        // Open to the programs the recovery runs as other users, the
        // supplicant among them, whatever the umask.
        std::fs::create_dir_all(skyward_sys::RUN).with_context(|| format!("make {}", skyward_sys::RUN))?;
        std::fs::set_permissions(skyward_sys::RUN, std::fs::Permissions::from_mode(0o755))
            .with_context(|| format!("open {} to the recovery's other users", skyward_sys::RUN))?;
        skyward_sys::keep_log(Path::new(skyward_sys::LOG))?;
        // adb is on unless its switch was turned off: with no settings kept,
        // or none that can be read, a computer can still look into the
        // phone. Turned off, adbd is never started, as init starts it only
        // for a port that offers adb.
        #[cfg(target_os = "android")]
        let kept = settings::read()?;
        #[cfg(target_os = "android")]
        skyward_sys::usb::set_adb(kept.adb());
        let rest = skyward_sys::usb::resting();
        // A recovery that ended with a function of its own in the port took
        // the port with it; going through "none" takes that function off.
        if skyward_sys::prop("sys.usb.state").is_some_and(|s| s != rest) {
            skyward_sys::usb::set("none", std::time::Duration::from_secs(5))?;
        }
        if rest != "none" {
            skyward_sys::set_prop("sys.usb.config", rest)?;
        }
        let misc = bcb::misc();
        let message = bcb::read(&misc)?;
        let request = message.request();
        if !request.work.lasts() {
            bcb::clear(&misc)?;
        }
        let cfg = DeviceConfig::load(Path::new("/").join(ramdisk::CONFIG))?;
        skyward_sys::kmsg(&format!(
            "{} {} recovery up, misc command {:?} args {:?}, asking for {:?}",
            cfg.device.codename,
            skyward_info::VERSION,
            message.command,
            message.args,
            request.work
        ))?;
        if !request.unknown.is_empty() {
            skyward_sys::kmsg(&format!("misc arguments this recovery does not know: {:?}", request.unknown))?;
        }
        if request.work == bcb::Work::Exit {
            // The system that asked for this left the active slot on itself
            // (an update switched to it); the boot control is not up yet here
            // to say so, and a switch would fail. On a phone without a
            // recovery partition the UI's own reboot to system switches.
            return skyward_sys::power(if request.shutdown_after { Power::Off } else { Power::System });
        }
        // An update the system asked for starts counting its starts in misc,
        // as Android's own recovery counts them, so that one a restart cuts
        // off is taken up again as a retry; one that follows the kernel
        // stopping is not started at all.
        #[cfg(target_os = "android")]
        if let bcb::Work::Update(update) = &request.work
            && update.retry == 0
            && !ui::panicked()
        {
            bcb::write(&misc, &message.with_retry(1))?;
        }
        // The kernel starts the clock from the RTC, days after 1970 on these
        // phones; the screen and the files written still work without the
        // real time, so a failure goes to the kernel log. The WLAN sets it
        // again from the first network that reaches the internet.
        #[cfg(target_os = "android")]
        match skyward_sys::clock::set_from_rtc() {
            Ok(ms) => skyward_sys::kmsg(&format!("clock set to {} ms from the RTC and persist", ms))?,
            Err(e) => skyward_sys::kmsg(&format!("clock not set: {e:#}"))?,
        }
        // The kernel starts every core at its top frequency, and keeps idle
        // ones from powering down, until the phone's own system boots and
        // changes that; left so, the phone drains its battery with the
        // screen off. The recovery works either way, so a failure goes to
        // the kernel log.
        #[cfg(target_os = "android")]
        match skyward_sys::cpu::run_as_system() {
            Ok(done) => skyward_sys::kmsg(&format!("the CPUs run as the system runs them: {}", done.join(", ")))?,
            Err(e) => skyward_sys::kmsg(&format!("the CPUs run as the kernel started them: {e:#}"))?,
        }
        #[cfg(target_os = "android")]
        {
            use skyward_ui::app::Screen;
            // fastbootd rewrites super, which it cannot do while the slot's
            // partitions are mapped and mounted, so fastboot runs without
            // them and without what runs from them. So does work on whole
            // partitions the system asks for, as in Android's own recovery:
            // erasing them, which may take super with them, and undoing
            // shared blocks, which writes to the slot's own.
            let mut programs = cfg.services.clone();
            if !matches!(request.work, bcb::Work::Fastboot | bcb::Work::WipeAb { .. } | bcb::Work::UnshareBlocks) {
                programs.extend(prepare(&cfg, system_slot()?)?);
            }
            // After prepare: the boot control service is up. Keep this
            // recovery's slot the one that starts, and tell the bootloader
            // it started — a slot that only ever runs recovery never gets
            // Android's mark, and an unmarked slot can be switched away
            // from so a reboot finds the system instead of Skyward.
            if let Some(current) = skyward_vab::current_slot().ok().flatten() {
                std::thread::sleep(std::time::Duration::from_millis(200));
                match (skyward_binder::driver::Binder::open(), skyward_binder::driver::Binder::hardware()) {
                    (Ok(binder), Ok(hardware)) => {
                        if let Ok(control) = skyward_vab::boot::BootControl::open(&binder, &hardware) {
                            if control.active().ok() != Some(current) {
                                match control.set_active(current) {
                                    Ok(()) => {
                                        let _ = skyward_sys::kmsg(&format!("recovery pinned slot {} to start", current.suffix()));
                                    }
                                    Err(e) => {
                                        let _ = skyward_sys::kmsg(&format!("pin recovery slot: {e:#}"));
                                    }
                                }
                            }
                            match control.mark_successful() {
                                Ok(()) => {
                                    let _ = skyward_sys::kmsg(&format!("slot {} marked successful", current.suffix()));
                                }
                                Err(e) => {
                                    let _ = skyward_sys::kmsg(&format!("mark slot {} successful: {e:#}", current.suffix()));
                                }
                            }
                        }
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let _ = skyward_sys::kmsg(&format!("boot control not up to pin the recovery slot: {e:#}"));
                    }
                }
            }
            // The charger driver may leave the USB input current at a
            // floor that only holds the phone's own load: raise it as the
            // configuration asks, so the battery actually charges. The
            // charger re-inits after the services start and puts the
            // limit back, so it is raised again once things have settled.
            if let Some(charging) = &cfg.charging {
                let want = charging.input_current_limit;
                match raise_usb_input_current(want) {
                    Ok(was) => {
                        let _ = skyward_sys::kmsg(&format!("charging: USB input current limit {want} µA (was {was})"));
                    }
                    Err(e) => {
                        let _ = skyward_sys::kmsg(&format!("charging: raise USB input current: {e:#}"));
                    }
                }
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    match raise_usb_input_current(want) {
                        Ok(was) => {
                            let _ = skyward_sys::kmsg(&format!("charging: USB input current limit again {want} µA (was {was})"));
                        }
                        Err(e) => {
                            let _ = skyward_sys::kmsg(&format!("charging: raise USB input current again: {e:#}"));
                        }
                    }
                });
            }
            let root = Path::new("/");
            ui::run(&cfg, &programs, &root.join(ramdisk::FONT), &root.join(ramdisk::MONO), kept, request, Screen::Home, None)
        }
        #[cfg(not(target_os = "android"))]
        {
            anyhow::bail!("the recovery service runs only on Android")
        }
    };
    run().inspect_err(|e| {
        let _ = skyward_sys::kmsg(&format!("recovery failed: {e:#}"));
    })
}

/// Map and mount the slot's partitions from super, then bring up what runs
/// from them, and give the programs the partitions name for the phone's
/// keys, which the recovery keeps running from then on. Recovery has to
/// stay usable when super cannot be mounted, as after it is wiped, so the
/// reason goes to the kernel log instead.
#[cfg(target_os = "android")]
fn prepare(cfg: &DeviceConfig, slot: skyward_vab::Slot) -> Result<Vec<skyward_config::Service>> {
    match skyward_vab::mount_partitions(slot) {
        Ok(mounts) => {
            for d in &mounts.damaged {
                skyward_sys::kmsg(&format!("super: {d}"))?;
            }
            for m in &mounts.partitions {
                skyward_sys::kmsg(&format!("mounted {} on {} ({})", m.partition, m.mount_point.display(), m.filesystem))?;
            }
            let found = secure::libraries().and_then(|libraries| keys::found(slot, libraries.as_deref()));
            let steps = found.as_ref().ok().and_then(|found| found.steps.as_deref().ok());
            let programs = steps.map(keys::programs).unwrap_or_default();
            // Without them the screen still shows and the keys still work,
            // so this reason goes to the kernel log as well.
            if let Err(e) = bring_up(cfg, slot, found) {
                skyward_sys::kmsg(&format!("devices not brought up: {e:#}"))?;
            }
            Ok(programs)
        }
        Err(e) => {
            skyward_sys::kmsg(&format!("partitions not mounted: {e:#}"))?;
            Ok(Vec::new())
        }
    }
}

fn info(config: &str) -> Result<()> {
    let cfg = DeviceConfig::load(config)?;
    let i = skyward_info::collect(&cfg)?;
    println!("model         = {} ({})", i.model, i.codename);
    println!("soc           = {:?}", i.soc);
    println!("cpu           = {:?}", i.cpu);
    println!("ram           = {:?} KiB", i.ram_kib);
    println!("panel         = {:?}", i.panel);
    println!("screen        = {:?} in", i.screen);
    println!("os_version    = {:?}", i.os_version);
    println!("android       = {:?}", i.android);
    println!("patch         = {:?}", i.security_patch);
    println!("kernel        = {:?}", i.kernel);
    println!("storage       = {:?}", i.storage);
    println!("battery       = {:?}", i.battery);
    println!("boot          = {:?}", i.boot);
    println!("recovery      = {}", skyward_info::VERSION);
    match i.slot {
        Some(s) => println!("current_slot  = {}", s.suffix()),
        None => println!("current_slot  = (not A/B)"),
    }
    let snap = i.snapshot;
    println!("snapshot      = {snap:?}");
    match snap {
        SnapshotState::None => {}
        SnapshotState::Unknown => println!("  -> /metadata is not mounted; dynamic-partition writes stay refused"),
        _ => println!("  -> dynamic-partition writes are refused while a snapshot is outstanding"),
    }
    let parts = skyward_block::list_by_name(skyward_block::BY_NAME)?;
    println!("partitions    = {} under {}", parts.len(), skyward_block::BY_NAME);
    Ok(())
}

fn identify(path: &Path) -> Result<()> {
    use skyward_install::package::{self, Package};
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    match package::identify(std::io::BufReader::new(file))? {
        Package::Update(u) => {
            println!("an A/B update to {}", u.version().unwrap_or("an unnamed version"));
            println!("payload.bin at byte {}, {} bytes", u.payload_offset, u.payload_size);
            for key in ["ota-type", "pre-device", "post-build", "post-timestamp", "post-security-patch-level", "pre-build"] {
                if let Some(v) = u.metadata.get(key) {
                    println!("{key:<26} {v}");
                }
            }
            if u.wipes() {
                println!("all user data is erased once it is in, after the user agrees");
            }
        }
        Package::Image(image) => {
            let how = if image.layout.sparse { ", in the sparse format" } else { "" };
            println!("an image of {:?}, {} bytes in its partition{how}", image.kind, image.layout.size);
            #[cfg(target_os = "android")]
            {
                use skyward_install::image::{named, targets};
                let name = path.file_name().and_then(|name| name.to_str()).map(named);
                let logical = skyward_vab::slot_names(booted_slot()?)?;
                for target in targets(image.kind, name, Path::new(skyward_block::BY_NAME), &logical)? {
                    println!("for {}, {:?}", target.name, target.place);
                }
            }
        }
        Package::Script => println!("a zip that installs itself with a script"),
        Package::System(c) => {
            println!("the system {} {} ({}), to install beside the installed one", c.manifest.name, c.manifest.version, c.manifest.id);
            println!("a boot image of {} bytes, a root image of {} bytes ({}), starting {}", c.boot, c.root, c.manifest.filesystem, c.manifest.init);
            println!("its root takes at least {} bytes", c.least());
            if c.init_boot {
                println!("it brings its own init_boot image");
            }
        }
        Package::Unknown => println!("nothing this recovery installs"),
    }
    Ok(())
}

fn slot(set: Option<&str>) -> Result<()> {
    match skyward_vab::current_slot()? {
        Some(s) => println!("{}", s.suffix()),
        None => println!("(not A/B)"),
    }
    #[cfg(target_os = "android")]
    {
        use skyward_vab::boot::BootControl;
        let (binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
        let opened = BootControl::open(&binder, &hardware);
        match opened {
            Ok(control) => {
                if let Some(name) = set {
                    let target = match name {
                        "a" | "A" => skyward_vab::Slot::A,
                        "b" | "B" => skyward_vab::Slot::B,
                        other => return Err(anyhow!("the slot {other:?} is not a or b")),
                    };
                    control.set_active(target)?;
                    println!("the bootloader will start slot {}", target.suffix());
                    return Ok(());
                }
                let slots = control.slots();
                match slots {
                    Ok(slots) => {
                        println!("next {}", slots.active.suffix());
                        for slot in [skyward_vab::Slot::A, skyward_vab::Slot::B] {
                            let k = slot.number() as usize;
                            println!("{} bootable {} successful {}", slot.suffix(), slots.bootable[k], slots.successful[k]);
                        }
                    }
                    // A phone whose boot control is of a version that does
                    // not tell which slot starts next cannot say so, though
                    // it still switches between them.
                    Err(e) => println!("{e:#}"),
                }
                println!("update {:?}", control.merge_status()?);
            }
            Err(e) => println!("{e:#}"),
        }
    }
    Ok(())
}

/// Stay resident with the boot control HAL already open, and switch to
/// the recovery slot the instant sys.powerctl asks for a reboot to
/// recovery. A watcher that opens the HAL after the property is set
/// finds it already torn down with the reboot ("the other side is
/// gone"); this keeps the binder connection warm and calls set_active
/// on it before init finishes killing services.
#[cfg(target_os = "android")]
fn slot_watch() -> Result<()> {
    use skyward_vab::boot::BootControl;
    use skyward_vab::Slot;
    use std::time::Duration;

    // Phones with a real recovery partition keep the system in the boot
    // partitions of whichever slot starts; nothing to switch.
    let by_name = std::path::Path::new(skyward_block::BY_NAME);
    if by_name.join("recovery_a").try_exists().unwrap_or(false) && by_name.join("recovery_b").try_exists().unwrap_or(false) {
        return Ok(());
    }
    if skyward_vab::current_slot()?.is_none() {
        return Ok(());
    }

    let (binder, hardware) = (skyward_binder::driver::Binder::open()?, skyward_binder::driver::Binder::hardware()?);
    let control = BootControl::open(&binder, &hardware)?;
    // Warm the connection with a no-op call so the first real one is fast.
    let _ = control.active();

    let log = |msg: &str| {
        let _ = skyward_sys::kmsg(msg);
    };
    log("slot-watch: boot control open, watching sys.powerctl");

    loop {
        let p = skyward_sys::prop("sys.powerctl").unwrap_or_default();
        if p.contains("recovery") {
            // The HAL is still up: we opened it before the property was set.
            match control.set_active(Slot::B) {
                Ok(()) => log("slot-watch: switched to slot B for recovery"),
                Err(e) => {
                    let _ = skyward_sys::kmsg(&format!("slot-watch: set_active failed: {e:#}"));
                }
            }
            // Stay a moment in case init re-asserts the property.
            std::thread::sleep(Duration::from_millis(200));
            return Ok(());
        }
        if p == "reboot," || p == "shutdown," || p.starts_with("reboot,bootloader") || p.starts_with("reboot,fastboot") || p.starts_with("reboot,edl") {
            // Normal reboot/shutdown: leave the active slot alone.
            return Ok(());
        }
        // Tight poll: the window between property set and service teardown
        // is short. 5ms is enough and cheap for a resident watcher.
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn update() -> Result<()> {
    let slot = booted_slot()?;
    println!("standing {:?}", skyward_vab::standing(slot)?);
    for kind in ["snapshot", "snapshot-merge", "user"] {
        println!("target {kind} {:?}", skyward_block::dm::target_version(kind)?);
    }
    let Some(snaps) = skyward_vab::snapshots::Snapshots::lock(false)? else {
        println!("no update was ever applied");
        return Ok(());
    };
    let u = snaps.update()?;
    println!("state {:?} phase {:?} failure {:?}", snaps.state()?, u.merge_phase, u.merge_failure_code);
    println!("snapuserd {} userspace {} allocated {} total {} metadata {}", u.using_snapuserd, u.userspace_snapshots, u.sectors_allocated, u.total_sectors, u.metadata_sectors);
    println!("from {:?}, {:?} for {}, built {:?}", snaps.source()?, snaps.side(slot)?, slot.suffix(), u.source_build_fingerprint);
    println!("needed {}", snaps.needed(slot)?);
    for name in snaps.list()? {
        let s = snaps.status(&name)?;
        println!(
            "{name}: {:?} device {} snapshot {} cow {} + {} allocated {} metadata {} snapuserd {} old {}",
            s.part_state()?,
            s.device_size,
            s.snapshot_size,
            s.cow_partition_size,
            s.cow_file_size,
            s.sectors_allocated,
            s.metadata_sectors,
            s.using_snapuserd,
            s.old_partition_size
        );
        for dev in [name.clone(), format!("{name}-base"), format!("{name}-cow"), format!("{name}-cow-img")] {
            if skyward_block::dm::status(&dev)?.is_some() {
                for line in skyward_block::dm::table_status(&dev)? {
                    println!("  {dev}: {} {}+{} {}", line.kind, line.start, line.sectors, line.text);
                }
            }
        }
    }
    Ok(())
}

/// Ask the phone's update server for the newest system, as the update page
/// does; `None` where the server says this system is already the newest.
#[cfg(target_os = "android")]
fn system_update_check(cfg: &DeviceConfig, agent: &ureq::Agent) -> Result<Option<skyward_net::release::Release>> {
    let server = cfg.update.as_ref().context("the phone's update server is not known")?.server.clone();
    // The recovery runs from its own slot; the system is the other one's.
    let booted = skyward_vab::current_slot()?.context("only an A/B phone is updated")?;
    let slot = match skyward_block::system_slot_suffix()?.as_deref() {
        Some("_a") => skyward_vab::Slot::A,
        Some("_b") => skyward_vab::Slot::B,
        _ => booted.other(),
    };
    let props = skyward_info::installed_props(slot)?;
    let get = |name: &str| props.get(name).cloned().with_context(|| format!("the installed system says no {name}"));
    let device = props
        .get("ro.product.mod_device")
        .or_else(|| props.get("ro.product.vendor.device"))
        .or_else(|| props.get("ro.product.device"))
        .cloned()
        .unwrap_or_else(|| cfg.device.codename.clone());
    let version = props
        .get(&cfg.device.os_version_prop)
        .or_else(|| props.get("ro.build.version.incremental"))
        .cloned()
        .with_context(|| format!("the installed system says no {}", cfg.device.os_version_prop))?;
    let installed = skyward_net::release::Installed {
        device,
        version,
        android: get("ro.build.version.release")?,
        unlocked: skyward_block::boot_param("androidboot.flash.locked")?.as_deref() == Some("0"),
    };
    skyward_net::release::ask(agent, &server, &installed)
}

/// Bring the WLAN up the way the page does, wait for a join if a saved
/// network is in range, and print how it stands. `ssid` forces a join of
/// that name with its saved password, as a hidden network when the scan
/// does not show it.
#[cfg(target_os = "android")]
fn wlan_cmd(wait_secs: u64, keep: bool, ssid: Option<&str>) -> Result<()> {
    use skyward_net::http::Servers;
    let cfg = DeviceConfig::load("/skyward/device.toml")?;
    let wlan = cfg.wlan.as_ref().context("this phone's configuration brings no WLAN up")?;
    let modules = cfg.modules.sources.iter().map(|s| skyward_modules::source_dir(s)).collect::<Result<Vec<_>>>()?;
    let libraries = secure::libraries().unwrap_or_else(|e| {
        let _ = skyward_sys::kmsg(&format!("the vendor interface's libraries are not open: {e:#}"));
        None
    });
    let worker = wlan::Worker::start(wlan.clone(), modules, libraries, Servers::default())?;
    worker.send(wlan::Command::On);
    // Give the driver and supplicant a moment before joining by hand.
    let warm = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while std::time::Instant::now() < warm {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let _ = worker.told();
    }
    if let Some(name) = ssid {
        let password = wlan::saved_passwords()
            .into_iter()
            .find(|(k, _)| String::from_utf8_lossy(k) == name)
            .map(|(_, p)| p)
            .with_context(|| format!("no password is saved for {name}"))?;
        worker.send(wlan::Command::Join {
            ssid: name.as_bytes().to_vec(),
            name: name.to_string(),
            security: skyward_net::supplicant::Security::Psk,
            password,
            hidden: false,
        });
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(wait_secs);
    let mut last = None;
    while std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if let Some(w) = worker.told().wlan {
            last = Some(w);
        }
        if let Some(w) = &last {
            let names: Vec<String> = w.networks.iter().map(|n| format!("{}({:?})", n.name, n.security)).collect();
            println!("power={:?} networks={:?} joined={:?}", w.power, names, w.joined.as_ref().map(|j| (&j.name, &j.stage)));
            if let Some(skyward_net::wlan::Stage::Connected(link)) = w.joined.as_ref().map(|j| &j.stage) {
                // While the link is up, answer whether Magisk's channel
                // has a newer build: the process that holds the WLAN is
                // the one that can ask, with the DNS the lease gave.
                let dns: Servers = Default::default();
                *dns.lock().expect("dns not held by a panicked thread") = link.dns.clone();
                let running = crate::magisk::installed().map(|i| i.version_code).unwrap_or(0);
                let agent = skyward_net::http::agent(dns.clone());
                match skyward_net::magisk::ask(&agent, running) {
                    Ok(n) if n.newer => println!("magisk-channel: newer {} ({}) at {}", n.version, n.version_code, n.url),
                    Ok(n) => println!("magisk-channel: up to date against stable ({})", n.version),
                    Err(e) => println!("magisk-channel: {e:#}"),
                }
                // The system update server, as the update page asks it.
                match system_update_check(&cfg, &agent) {
                    Ok(Some(r)) => println!("system-update: {} ({})", r.version, r.name),
                    Ok(None) => println!("system-update: this system is the newest the server knows"),
                    Err(e) => println!("system-update: {e:#}"),
                }
                break;
            }
            if matches!(w.power, skyward_net::wlan::Power::Failed(_)) {
                break;
            }
        }
    }
    if keep {
        // Leave the supplicant and its thread up for the UI to adopt:
        // Drop would otherwise send End and take the network down with
        // this command's process.
        std::mem::forget(worker);
    } else {
        worker.send(wlan::Command::Off);
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    match last {
        Some(w) => {
            println!("final power={:?} joined={:?}", w.power, w.joined);
            Ok(())
        }
        None => bail!("the WLAN told nothing in {wait_secs} seconds"),
    }
}

/// Bring the cellular data call up the way the page does: find the modem,
/// mind the SIM's PIN when the card asks for one, dial the APN, and give
/// the rmnet interface the address the modem hands back.
///
/// `probe` sends one of the single QMI SETs the device tests used instead:
/// the modem accepts each and nothing about the packet domain changes, so
/// they are kept out of the dial and reachable only this way.
#[cfg(target_os = "android")]
fn cellular_cmd(apn: &str, pin: Option<&str>, regstate: bool, attach: bool, probe: Option<&str>) -> Result<()> {
    if let Some(step) = probe {
        println!("{}", cellular::probe(step).map_err(|e| anyhow!("{e}"))?);
        return Ok(());
    }
    if attach {
        println!("{}", cellular::probe_attach().map_err(|e| anyhow!("{e}"))?);
        return Ok(());
    }
    if regstate {
        println!("{}", cellular::probe_registration().map_err(|e| anyhow!("{e}"))?);
        return Ok(());
    }
    println!("apn={apn} dialing…");
    let ifname = cellular::connect(apn, pin).map_err(|e| anyhow!("{e}"))?;
    println!("connected on {ifname}");
    let text = std::fs::read_to_string(format!("/sys/class/net/{ifname}/address"))
        .unwrap_or_default();
    println!("mac={}", text.trim());
    Ok(())
}

fn modules(source: &str) -> Result<()> {
    let graph = skyward_modules::parse_dep(source)?;
    let order = graph.load_order(&[]);
    println!("{} modules in dependency order", order.len());
    for m in &order {
        println!("  {m}");
    }
    Ok(())
}

/// The DNS servers a request may be sent through, in the order they are
/// asked: those the WLAN's lease left, those the recovery's own dial left,
/// and then those the provider that holds the modem reports for its call.
///
/// The two files come first because a live WLAN lease is the link the phone
/// should be asking, and the provider's addresses belong to the data call:
/// adding them after cannot displace the WLAN's, and where the WLAN left none
/// they are what is asked. Each server is listed once, since the net layer
/// asks them in turn and the same one twice only costs another wait.
///
/// An empty list means the phone has no resolver at all: nothing to ask, and
/// no call or lease that could have given one. The caller says so rather than
/// let the request fail as though a server that was asked had not answered.
fn network_servers() -> Vec<std::net::Ipv4Addr> {
    let mut servers: Vec<std::net::Ipv4Addr> = Vec::new();
    for name in ["wlan-dns", "cellular-dns"] {
        let Ok(text) = std::fs::read_to_string(std::path::Path::new(skyward_sys::RUN).join(name)) else { continue };
        for line in text.lines() {
            if let Ok(ip) = line.trim().parse::<std::net::Ipv4Addr>()
                && !servers.contains(&ip)
            {
                servers.push(ip);
            }
        }
    }
    for ip in provider_servers() {
        if !servers.contains(&ip) {
            servers.push(ip);
        }
    }
    servers
}

/// The servers the provider that holds the modem reports for the call it
/// keeps up. Only the Android build has that provider, and a build for the
/// host has no modem for one to hold.
#[cfg(target_os = "android")]
fn provider_servers() -> Vec<std::net::Ipv4Addr> {
    mobile::dns()
}

#[cfg(not(target_os = "android"))]
fn provider_servers() -> Vec<std::net::Ipv4Addr> {
    Vec::new()
}

/// Show Magisk's build and modules, change one module, ask its channel
/// whether a newer build exists, patch the system slot's boot in place, or
/// put the runtime the ramdisk carries under /data/adb/magisk.
#[allow(clippy::too_many_arguments)]
fn magisk_cmd(
    module: Option<&str>,
    enable: bool,
    disable: bool,
    remove: bool,
    check: bool,
    install: bool,
    install_alpha: bool,
    uninstall: bool,
    ensure: bool,
) -> Result<()> {
    use skyward_net::http::Servers;
    if ensure {
        let note = magisk::ensure_environment(magisk::installed_channel())?;
        println!("{note}");
        return Ok(());
    }
    if uninstall {
        let note = magisk::uninstall_one_click()?;
        println!("{note}");
        println!("Reboot to the system when ready; reboot to recovery still starts Skyward");
        return Ok(());
    }
    if install || install_alpha {
        let channel = if install_alpha { magisk::Channel::Alpha } else { magisk::Channel::Stable };
        let note = magisk::install_one_click(channel)?;
        println!("{note}");
        println!("Magisk was written into the system slot's boot; reboot to the system to use it");
        return Ok(());
    }
    if let Some(id) = module {
        if enable {
            magisk::set_enabled(id, true)?;
            println!("{id} will load at the system's next start");
            return Ok(());
        }
        if disable {
            magisk::set_enabled(id, false)?;
            println!("{id} will not load at the system's next start");
            return Ok(());
        }
        if remove {
            magisk::mark_remove(id)?;
            println!("{id} will be removed at the system's next start");
            return Ok(());
        }
        bail!("--module needs --enable, --disable, or --remove");
    }
    match magisk::installed() {
        Ok(i) => println!("Magisk {} (version code {})", i.version, i.version_code),
        Err(e) => println!("no Magisk build: {e:#}"),
    }
    for m in magisk::modules()? {
        let state = match m.enabled {
            true => "on",
            false => "off",
        };
        println!("  [{state}] {} {} — {}", m.id, m.version, m.description);
    }
    if check {
        let running = magisk::installed().map(|i| i.version_code).unwrap_or(0);
        // The DNS the network gave, left by the process that joined it: this
        // process has no lease of its own. The WLAN's own servers, then the
        // call's, from the files each link keeps and from the provider that
        // holds the modem, which writes no file of its own for them.
        let servers = network_servers();
        if servers.is_empty() {
            println!("no DNS server to ask: join Wi-Fi or turn mobile data on first, then check again");
            return Ok(());
        }
        let dns: Servers = Default::default();
        *dns.lock().expect("dns not held by a panicked thread") = servers;
        let agent = skyward_net::http::agent(dns);
        match skyward_net::magisk::ask(&agent, running) {
            Ok(newest) => {
                if newest.newer {
                    println!("newer Magisk available: {} (version code {})", newest.version, newest.version_code);
                    println!("  {}", newest.url);
                } else {
                    println!("Magisk is up to date against the stable channel ({})", newest.version);
                }
            }
            Err(e) => println!("the Magisk channel did not answer: {e:#}"),
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::starts_as_recovery;
    use std::ffi::{OsStr, OsString};

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn recovery_runs_as_service_only_for_init_invocations() {
        assert!(starts_as_recovery(OsStr::new("recovery"), &os(&[])));
        assert!(starts_as_recovery(OsStr::new("recovery"), &os(&["--wipe_data_skip_preinstall"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["weaver"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["info", "--config", "/skyward/device.toml"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["--help"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["-h"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["--version"])));
        assert!(!starts_as_recovery(OsStr::new("recovery"), &os(&["-V"])));
        assert!(!starts_as_recovery(OsStr::new("skyward"), &os(&[])));
        assert!(!starts_as_recovery(OsStr::new("7za"), &os(&[])));
    }
}
