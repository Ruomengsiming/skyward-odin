#!/usr/bin/env python3
"""Build the Skyward recovery image for Xiaomi MIX 4 (odin).

Inputs that live in this tree:
    devices/odin/odin.toml       device description
    devices/odin/libs/           system .so snapshot decryption and Wi-Fi need
    devices/odin/magisk/         Magisk stable boot-patch tools
    devices/odin/magisk-alpha/   Magisk alpha boot-patch tools, patched into the image
    devices/odin/magisk-runtime/ the Magisk runtime the recovery copies into /data/adb
    resources/fonts/             typefaces
    crates/skyward-pack/src/     task profiles, mtp.rc
    target/.../release/skyward   the recovery binary (cargo ndk …)

The stock boot image: taken out of the full update package the device
    configuration names under [stock], as the other phones' recoveries are
    taken out of theirs, this one out of the boot partition. Given by hand
    with SKYWARD_ODIN_STOCK, which wins.

Environment:
    SKYWARD_ODIN_STOCK         the stock boot.img to build on; unset takes it
                               out of the [stock] package instead
    SKYWARD_ODIN_PACKAGE       a copy of that package already on this machine,
                               read rather than downloaded
    SKYWARD_ODIN_LIBS          default: devices/odin/libs (override to use another snapshot)
    SKYWARD_ODIN_OUT           default: <repo>/out/skyward-odin.img
    SKYWARD_ODIN_PROVIDER      the cellular provider binary to pack; none packed when unset
    SKYWARD_ODIN_MODEM_LOADER  the module the provider loads; packed only when set.
                               The recovery's own dial needs no module — it holds
                               /dev/subsys_modem open instead — so a pure Rust
                               build sets nothing and ships no modem_loader.ko.
    SKYWARD_ODIN_MODEM_LOADER  the module the provider loads; default: devices/odin/modem_loader.ko
    SKYWARD_ODIN_QEMU          the static qemu that runs the aarch64 magiskboot

Run from anywhere:
    python devices/odin/pack/build.py
"""
import hashlib
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ODIN = os.path.dirname(HERE)  # devices/odin
ROOT = os.path.dirname(os.path.dirname(ODIN))  # skyward repo root
sys.path.insert(0, HERE)

CONFIG = os.path.join(ODIN, "odin.toml")
# The bundled snapshot ships with the repo; the environment variable only
# overrides it when a build host keeps its libraries somewhere else.
LIBS = os.environ.get("SKYWARD_ODIN_LIBS") or os.path.join(ODIN, "libs")
if not os.path.isdir(LIBS):
    legacy = os.path.join(ROOT, "odin-libs")
    if os.path.isdir(legacy):
        LIBS = legacy
OUT = os.environ.get("SKYWARD_ODIN_OUT", os.path.join(ROOT, "out", "skyward-odin.img"))
os.makedirs(os.path.dirname(OUT), exist_ok=True)


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def stock_take():
    """The stock boot image, taken out of the package [stock] names: a build
    host keeps no boot image of its own, so the image comes off the phone
    maker's server as the other phones' recoveries do, this one out of the
    boot partition. `SKYWARD_ODIN_PACKAGE` points at a copy of the package
    already on this machine, which is read rather than downloaded.
    """
    with open(CONFIG, "rb") as handle:
        import tomllib
        stock = tomllib.load(handle).get("stock") or {}
    partition = "boot"   # this phone's recovery is its boot
    out = os.path.join(os.path.dirname(OUT) or ".", "stock-boot-odin.img")
    package = os.environ.get("SKYWARD_ODIN_PACKAGE")
    packer = None if package else next(
        (path for path in (os.path.join(ROOT, "tools", "skyward-pack"),
                           os.path.join(ROOT, "target", "release", "skyward-pack.exe"),
                           os.path.join(ROOT, "target", "release", "skyward-pack"))
         if os.path.isfile(path)), None)
    if packer:
        command = [packer, "stock", "--config", CONFIG, "--partition", partition,
                   "--out", out]
        source = stock.get("package", "(see [stock] package)")
    else:
        package = package or stock.get("package")
        if not package:
            raise SystemExit("[stock] names no package, and nothing here to take "
                             "the stock out of: set SKYWARD_ODIN_STOCK")
        command = [sys.executable, os.path.join(HERE, "payload.py"), package,
                   partition, out]
        source = package
    print("stock : %s, taking the %s partition out of %s"
          % (os.path.basename(out), partition, source))
    run = subprocess.run(command)
    if run.returncode != 0 or not os.path.isfile(out):
        raise SystemExit("%s left no stock image" % " ".join(command))
    expected = stock.get("recovery")
    got = sha256_of(out)
    if expected and got != expected:
        raise SystemExit("the %s partition of %s has the SHA-256 %s, where [stock] "
                         "names %s" % (partition, source, got, expected))
    return out


STOCK = os.environ.get("SKYWARD_ODIN_STOCK")
if STOCK:
    if not os.path.isfile(STOCK):
        raise SystemExit("SKYWARD_ODIN_STOCK names %s, which is not there" % STOCK)
else:
    STOCK = stock_take()

# The cellular provider and the module it loads are the working area's, not
# the repo's: another build owns the provider binary, so it is named from the
# environment rather than pinned here. The module is packed only where it is
# named: the provider loads it itself (session.cpp:531), while the recovery's
# own dial holds /dev/subsys_modem open and needs no module at all.
PROVIDER = os.environ.get("SKYWARD_ODIN_PROVIDER")
MODEM_LOADER = os.environ.get("SKYWARD_ODIN_MODEM_LOADER")
QEMU = os.environ.get("SKYWARD_ODIN_QEMU")

BINARY = os.path.join(ROOT, "target", "aarch64-linux-android", "release", "skyward")
SYSTEM_INIT = os.path.join(ROOT, "target", "system-init", "aarch64-linux-android", "release", "system-init")

ARGS = [
    "odin_pack.py",
    "--stock", STOCK,
    "--binary", BINARY,
    "--system-init", SYSTEM_INIT,
    "--config", CONFIG,
    "--font", os.path.join(ROOT, "resources", "fonts", "MiSansVF.ttf"),
    "--mono", os.path.join(ROOT, "resources", "fonts", "KirkMono-Regular.ttf"),
    "--mono-license", os.path.join(ROOT, "resources", "fonts", "KirkMono-OFL.txt"),
    "--task-profiles", os.path.join(ROOT, "crates", "skyward-pack", "src", "task_profiles.json"),
    "--mtp-rc", os.path.join(ROOT, "crates", "skyward-pack", "src", "mtp.rc"),
    "--libs-dir", LIBS,
    "--magisk-dir", os.path.join(ODIN, "magisk"),
    "--magisk-alpha-dir", os.path.join(ODIN, "magisk-alpha"),
    # The runtime a system patched with Magisk looks for under
    # /data/adb/magisk, and the alpha channel's tools patched into the image.
    # RECOVERYMODE must be false here: true makes magiskinit chain-load
    # system/bin/recovery on a normal boot, and this phone's recovery is
    # Skyward, so Android would never start.
    "--magisk-runtime-dir", os.path.join(ODIN, "magisk-runtime"),
    "--patch-magisk", os.path.join(ODIN, "magisk-alpha"),
    "--magisk-recoverymode", "false",
    "--partition", "boot",
    "--out", OUT,
]

if PROVIDER:
    ARGS += ["--provider", PROVIDER]
if MODEM_LOADER:
    ARGS += ["--modem-loader", MODEM_LOADER]
if QEMU:
    ARGS += ["--magisk-qemu", QEMU]

# A flag whose value is not a path: the footer's partition name, the output
# image (written, not read) and Magisk's RECOVERYMODE. Pairing the arguments
# blindly would read "--magisk-recoverymode" "false" as a flag and a path and
# abort the build on the value.
NOT_A_PATH = ("--partition", "--out", "--magisk-recoverymode")

for i in range(1, len(ARGS) - 1, 2):
    flag, value = ARGS[i], ARGS[i + 1]
    if flag not in NOT_A_PATH and not os.path.exists(value):
        raise SystemExit("missing input for %s: %s" % (flag, value))

print("stock : %s" % STOCK)
print("libs  : %s" % LIBS)
print("provider: %s" % (PROVIDER or "none"))
print("binary: %s (%d bytes)" % (BINARY, os.path.getsize(BINARY)))
print("out   : %s" % OUT)

sys.argv = ARGS
import odin_pack

sys.exit(odin_pack.main() or 0)
