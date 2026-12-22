![Skyward Recovery](assets/hero.jpg)

# Skyward

English | [简体中文](README.zh-CN.md)

Skyward is a recovery written in Rust, from scratch.

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

## Features

### Dual boot

![One phone holds two systems](slides/en/out/01-dual-boot.png)

![A switch rewrites only two partitions](slides/en/out/02-dual-boot-partitions.png)

How a second system is packaged and started is in
[How dual boot works](#how-dual-boot-works).

### Decryption

![Decrypt data with the screen lock](slides/en/out/03-decrypt.png)

### Installing

![Four kinds of packages from three places](slides/en/out/04-install.png)

Install scripts get `7za` and `zstd`, which ROMs with a super image compressed by
zstd use to flash it, and an `unzip` whose `-p` streams the image as it reads it.
They also get `avbctl` and `resetprop`, to turn off verified boot's checks and to
read and set properties.

A partition image is told by what it holds. Images of boot, init_boot,
vendor_boot, recovery, dtbo, vbmeta and of a whole super each go to their own
partition. One that holds an erofs, ext4 or f2fs filesystem goes to any logical
partition the running slot has in super, which is first made as large as the
image, as fastbootd makes it. An image that tells nothing of itself goes to the
partition its file is named after, as `modem.img` goes to modem, where the phone
has that partition in both slots or as a logical one in super. The name is read
up to its first dot and without a slot's suffix, so `system_a.sparse.img` is
named after system. An image adb sideload sends has no file name: where what it
holds does not tell its partition, the page lists every partition it can go to,
and it goes to the one you choose. The page shows the room each partition has
for the image, and a partition the image does not fit in can't be chosen. An
image in the sparse format is expanded as it is written. While a system update
waits to be merged, super and the logical partitions in it are not flashed.

### Online updates

![Update the system and Skyward online](slides/en/out/05-updates.png)

### Backup and restore

![Back up the system, apps, photos and IMEI](slides/en/out/06-backup.png)

### File manager

![Manage the phone's files in Skyward](slides/en/out/07-files.png)

### Terminal

![Run a root shell right on the phone](slides/en/out/08-terminal.png)

### Connecting a computer

![Move files and flash partitions over USB](slides/en/out/09-computer.png)

### Wiping data

![Every choice says what it wipes](slides/en/out/10-wipe.png)

### Replacing the stock recovery

![Skyward does what the system asks](slides/en/out/11-requests.png)

### Search

![Type a few letters to find a feature](slides/en/out/12-search.png)

### Advanced

![When something breaks, fix it here first](slides/en/out/13-tools.png)

### About phone

![Check battery health and charge cycles](slides/en/out/14-specs.png)

### Other features

- Reboot to system, recovery, fastboot, bootloader or EDL, and switch slots
- Light and dark themes
- 15 languages: 简体中文, 繁體中文, English, Türkçe, Русский, Українська, Español,
  Português (Brasil), Bahasa Indonesia, Tiếng Việt, Deutsch, Français, Italiano,
  Polski and 日本語. Skyward starts in the system's language where it speaks it,
  and in English otherwise

### Without a system

![Skyward starts even without a system](slides/en/out/15-no-system.png)

## Supported devices

| Device | Codename | Tested system version |
| --- | --- | --- |
| Xiaomi MIX 4 | `odin` | OS1.0.8.0.UKMCNXM (Android 14) |
| Xiaomi 17 Ultra | `nezha` | OS4.0.4.0.XPACNXM (Android 17) |
| Xiaomi 13 Ultra | `ishtar` | OS3.0.308.0.WMACNXM (Android 16) |
| REDMI K60 Pro | `socrates` | OS4.0.0.24.XMKCNXM (Android 17) |
| Xiaomi 15 Pro | `haotian` | OS3.0.309.0.WOBCNXM (Android 16) |

### 🚧 Under construction

These images are built from each phone's stock firmware and have not been tried
on the phone. They set up the screen, touch, Wi-Fi and vibration. The programs that
decrypting the data partition takes are read on the phone from the installed
system's own init scripts and service descriptions; what is read has been checked
against each model's stock firmware, and how those programs run on these models has
not been verified.

| Device | Codename | Built on |
| --- | --- | --- |
| 🚧 Xiaomi 13 | `fuxi` | OS3.0.309.0.WMCCNXM (Android 16) |
| 🚧 Xiaomi 13 Pro | `nuwa` | OS3.0.312.0.WMBCNXM (Android 16) |
| 🚧 Xiaomi 14 | `houji` | OS4.0.2.0.XNCCNXM (Android 17) |
| 🚧 Xiaomi 14 Pro | `shennong` | OS3.0.309.0.WNBCNXM (Android 16) |
| 🚧 Xiaomi 14 Ultra | `aurora` | OS3.0.308.0.WNACNXM (Android 16) |
| 🚧 Xiaomi 15 | `dada` | OS4.0.4.0.XOCCNXM (Android 17) |
| 🚧 Xiaomi 15 Ultra | `xuanyuan` | OS3.0.314.0.WOACNXM (Android 16) |
| 🚧 Xiaomi 17 | `pudding` | OS4.0.4.0.XPCCNXM (Android 17) |
| 🚧 Xiaomi 17 Pro | `pandora` | OS4.0.4.0.XBLCNXM (Android 17) |
| 🚧 Xiaomi 17 Pro Max | `popsicle` | OS4.0.4.0.XPBCNXM (Android 17) |
| 🚧 Xiaomi 17 Max | `byron` | OS3.0.310.0.WAFCNXM (Android 16) |
| 🚧 REDMI K80 | `zorn` | OS3.0.309.0.WOKCNXM (Android 16) |
| 🚧 REDMI K80 Pro | `miro` | OS3.0.305.0.WOMCNXM (Android 16) |
| 🚧 REDMI K90 | `annibale` | OS3.0.307.0.WPKCNXM (Android 16) |
| 🚧 REDMI K90 Pro Max | `myron` | OS4.0.4.0.XPMCNXM (Android 17) |
| 🚧 REDMI K90 Ultra | `warsaw` | OS3.0.309.0.WHPCNXM (Android 16) |
| 🚧 REDMI K100 Pro | `athens` | OS4.0.4.0.XPICNXM (Android 17) |
| 🚧 REDMI K100 Pro Max | `songyuan` | OS4.0.4.0.XGNCNXM (Android 17) |

## What this fork adds

This fork carries a complete adaptation of Skyward for Xiaomi MIX 4 (`odin`),
tested end to end on the phone:

- **Decryption on Keymaster HIDL phones.** Upstream Skyward speaks KeyMint AIDL
  only, which phones from Xiaomi 13 / REDMI K60 Pro on ship. Older phones
  (Xiaomi 12 and earlier, including MIX 4) still have Keymaster 4.1 HIDL in
  their vendor partition; `keymaster_hidl.rs` and `keyservice.rs` add that path
  and pick it from the phone's VINTF manifest automatically. DE and CE both
  unlock on it.
- **Magisk dual-slot chain.** MIX 4 has no recovery partition
  (recovery-as-boot): boot_a holds the system with Magisk, boot_b holds
  Skyward. One-click install and uninstall (stable and alpha channels, shell
  pre-authorized in `magisk.db`) keep the pair consistent, and the bundled
  `skyward_slot` module switches to boot_b when the system reboots to recovery.
- **MIX 4 hardware bring-up**: WLAN firmware (`amss.bin` and the rest — without
  them loading Wi-Fi panics the kernel), AW8697 haptics, the USB
  input-current charging fix, `fstab.default` and the gatekeeper service.
- **Cellular data — end-to-end verified on device (2026-12-20).**
  The `aera-cellular-provider` daemon (`mobile_data_odin/`) owns the modem,
  QMI, the data call and `rmnet_aera`. On first connect it loads
  `system/bin/modem_loader.ko` to bring the MSS subsystem to `ONLINE`, then
  runs a WDS IPv4 session, creates `rmnet_ipa0` → `rmnet_aera` (mux 1) and
  configures address/gateway/DNS. Acceptance A2/A4/A5/A7 all pass:
  `status.json` reports `connected:true` on 4G with APN `ctnet`;
  with WLAN down, `toybox ping -c 5 223.5.5.5` returns **5/5, 0% loss**
  and `rmnet_aera` `rx_bytes` grows; both default routes coexist
  (wlan0 metric 0, `rmnet_aera` metric 30000) so Wi-Fi stays preferred.
  Control socket: `/dev/socket/aera-cellular`; status:
  `/tmp/aera-cellular/status.json`. The `recovery cellular` CLI correctly
  refuses to dial while the provider is running. The older Skyward-native
  QMI path's registration/firmware-crash notes remain in
  [`docs/CELLULAR_HANDOFF.md`](docs/CELLULAR_HANDOFF.md) — **the delivery
  path is the provider, not that CLI**. Full protocol and acceptance
  details: [`docs/CELLULAR.md`](docs/CELLULAR.md). The mobile-data page names
  the carrier from the serving network's PLMN (`46011` → China Telecom), not
  from the modem's own operator text, which is not valid UTF-8 on this modem;
  the SIM's `EF_SPN` is read first when the provider can, but this modem
  refuses the UIM file read (QMI 48), so the name shown is the PLMN's. The
  PLMN and the access technology survive a data off→on cycle (they name what
  the serving cell is, which closing the call does not change).
- **Adaptation guide**: [`docs/ADAPT_PROMPT.md`](docs/ADAPT_PROMPT.md) — a
  probe-first checklist that turns a device model plus an ADB connection into a
  `devices/<codename>.toml`: KernelSU on GKI 5.10+ phones (Magisk as the
  fallback elsewhere), KeyMint vs Keymaster HIDL decided from the VINTF
  manifest, and the full feature checklist with acceptance tests.
- **Self-contained build**: the 20 system libraries decryption and Wi-Fi need
  ship in `devices/odin/libs/` (all AOSP-licensed), so a clone produces an
  image with only one external input left — the stock `boot.img`.

### On the phone

Screenshots from the phone, not renders of its pages:

<p align="center">
  <img src="assets/odin/home.png" width="22%" alt="Home page: Skyward's features on the Xiaomi MIX 4, with mobile data connected">
  <img src="assets/odin/mobile-data.png" width="22%" alt="The mobile data page: carrier, signal, APN and address">
  <img src="assets/odin/magisk.png" width="22%" alt="The Magisk page: the build under /data/adb and its modules, each with a switch">
</p>

The home page names the phone it is running on — Xiaomi MIX 4, `odin`, on
OS1.0.8.0.UKMCNXM — with WLAN connected and **mobile data** connected, and its
features under the search field: install, backup, restore, mount, decrypt, wipe,
advanced and settings. The mobile-data page is the link the fork adds in recovery:
connected on 4G to China Telecom, signal, APN `ctnet` and the address, gateway
and DNS it was given. Wi-Fi stays up alongside it. The Magisk page is where the
fork manages root: the build under `/data/adb` (here an alpha build that its
channel already calls newest), the one-click installs beside it and a way to take
Magisk away, then the modules it carries — ADB & Fastboot for Android NDK, LSPosed,
Shamiko and Skyward Slot Switch — each with its own switch. Turning one off takes
hold at its next boot, not on the touch.

## Building with a GitHub token

`skyward-net` sends an `Authorization: Bearer` header on its GitHub requests
when the build carries `SKYWARD_GITHUB_TOKEN`, so a phone behind a shared
carrier address does not spend that address's unauthenticated rate limit:

```sh
SKYWARD_GITHUB_TOKEN=ghp_… cargo build --release -p skyward
```

The token is read at **compile time** (`crates/skyward-net/src/http.rs`,
`option_env!("SKYWARD_GITHUB_TOKEN")`) and lives only in the binary the build
produces. It is never a secret of this repository and never reaches CI: the
workflow does not set it, and a gate step scans the built binaries and refuses
the build if one carries a token, so a token build stays a local build. Do not
commit a build artifact or any file that holds a token value.

## Installing Skyward

Skyward needs an unlocked bootloader. Download the zip for your phone from
[Releases](https://github.com/kirklin/skyward/releases), where each shows as the
phone's model and codename, such as Xiaomi 17 Ultra (nezha). Check it against
`SHA256SUMS`, unzip it, and flash the image inside to the recovery partition of
the slot the phone runs from, with the phone in fastboot mode:

```sh
unzip skyward-v0.6.1-nezha-OS4.0.4.0.XPACNXM.zip
fastboot flash recovery skyward-v0.6.1-nezha-OS4.0.4.0.XPACNXM.img
fastboot reboot recovery
```

Xiaomi MIX 4 (`odin`) has no recovery partition — Skyward is a whole boot
image and goes to the slot that is not running the system (normally `boot_b`):

```sh
fastboot flash boot_b skyward-odin.img
fastboot set_active b
fastboot reboot recovery
```

Afterwards Skyward updates itself over Wi-Fi from its newest release, on the
Skyward update page in Settings; a newer image, unzipped, also installs from its own
Install page. With **Flash Skyward again** on, a system update or zip that writes
over the recovery partitions gets Skyward back in them.

adb in Skyward is a root shell that needs no authorization on the phone: anyone
with the phone and a cable can reach its storage while it is in recovery. **adb
debugging** in Settings turns it off, and it stays off across restarts until it is
turned on again; `adb sideload`, file transfer and fastboot work either way.

## How dual boot works

Skyward installs a second system beside the one in the phone's own partitions,
whether that is HyperOS or a custom ROM, and switches between them from **Dual boot**
on its home page. The second system's root is a file in the data partition that the
filesystem may neither move nor delete, read and written through the partition
itself; the boot images of both systems are kept in another such file. A switch
writes only the boot and init_boot partitions of the slot that starts next, and
keeps each step on /metadata first, so a switch cut off by a loss of power is
finished when Skyward next starts. vendor_boot, dtbo, recovery, vbmeta, the firmware
and super stay as they are, and the second system starts with the installed
system's vendor_boot and dtbo.

Before anything else writes the boot partitions, Skyward puts the installed system's
boot images back: an install, a slot switch, fastboot, a factory reset, and a backup
or restore of the boot partitions. The second system waits while a system update is
still to be merged, and backups of the data partition leave it out.

A second system installs from a zip on the Install page, as any other package does:

| File | What it holds |
| --- | --- |
| `system.toml` | `id`, `name`, `version` and `filesystem`; `init`, the program the root starts with, `/sbin/init` unless given; `minimum`, the least room the root takes, in bytes |
| `boot.img` | The kernel the bootloader starts |
| `rootfs.img` | The root filesystem's image, of the `filesystem` named |
| `init_boot.img` | Only for a system with a first ramdisk of its own |

A system without an init_boot image of its own starts from one Skyward makes. Its
program loads the installed system's first-stage kernel modules the way that
system's first stage loads them, with their soft dependencies and the settings the
kernel command line gives them, finds the root in the data partition, mounts it and
starts `init` there. If anything stops it, it brings Skyward up, as a failed start
of the installed system ends in the recovery: it leaves the reason in misc, unpacks
the ramdisk of the slot's recovery partition over its own, as the kernel unpacks it
when the bootloader starts the recovery, and hands over to Skyward's first program,
so Skyward comes up however the bootloader treats a restart. Skyward shows why, and
the second system still starts next until the user switches on Dual boot. A start
that stops moving restarts into the recovery instead, and a phone restarted before
the hand-over finds the same request in misc at its next start, which brings
Skyward up before anything else. Where Skyward comes up neither way, the phone stays
where it stopped, and never starts the same again and again. A system with a first
ramdisk of its own finds Skyward's program at `/skyward/map`, which lays the root
out as a block device and prints its node. Each switch to the second system writes
its init_boot image with the program of the Skyward that switches, so an updated
Skyward starts it with the new program.

A running system switches by writing `boot-recovery` with
`--switch_system=installed`, or `--switch_system=` and the second system's `id`, to
misc, and restarting into recovery. Where the bootloader starts the slot again, as
the 13 Ultra's can with a USB cable in, Skyward's program finds the request in misc
at the next start and brings Skyward up before anything else.

## Building

Skyward builds with the version of Rust that `rust-toolchain.toml` names, with its
`aarch64-linux-android` target, the Android NDK r29 and
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk). The recovery service is built for
the phone, and the packer for the computer:

```sh
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward
cargo build --release -p skyward-pack
```

The second system's first program runs before any library is there to load, so it
is built as a static program:

```sh
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

The packer takes the stock recovery partition out of the build's full update
package on Xiaomi's server, reading only the part of the package the partition is
in, and checks its SHA-256 against the device file:

```sh
target/release/skyward-pack stock --config devices/nezha.toml --out target/stock/nezha/recovery.img
```

Then it builds the image on top of it:

```sh
target/release/skyward-pack recovery \
  --stock target/stock/nezha/recovery.img \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/nezha.toml \
  --font resources/fonts/MiSansVF.ttf \
  --mono resources/fonts/KirkMono-Regular.ttf \
  --mono-license resources/fonts/KirkMono-OFL.txt \
  --out target/skyward-nezha.img
```

Tests and lints run on the computer; what runs only on the phone is linted for it:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --workspace --all-targets -- -D warnings
```

The tests whose names start with `on_the_phone` make filesystems, mount them and
set encryption keys, which only a phone does. With a phone in Skyward attached over
adb, its data partition open, `cargo ndk` pushes each test program to the phone and
runs it there, one test at a time:

```sh
cargo ndk -t arm64-v8a --platform 30 test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab on_the_phone -- --test-threads=1
```

`skyward-preview` draws the pages on the computer, as PNG files, without a phone:
each page whole, as a long screenshot shows it, in the states it can be in, and the
screen at moments of touches and motion. `--lang` picks the language by a locale
such as `en` or `zh-TW`:

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### Translations

Each language's texts are one file in `crates/skyward-ui/locales`, named by its
locale: `tr.toml`, `pt-BR.toml`. `en.toml` is the reference, with a comment on
where each text shows. The build reads every file and stops on a text that is
missing, or that names a value in braces the English text does not.

To correct a translation, change its text in the language's file. To check how it
looks, draw the pages in that language with `skyward-preview --lang`. With each
page, it says which texts did not fit their place: `cut short in` for a text that
ends in an ellipsis, `set at 80% in` for a label set smaller to fit its key, button
or slider, `past the edge in` for a text that runs off the screen, and `overlap in`
for two texts that run into each other.

## License

[AGPL-3.0-or-later](LICENSE)
