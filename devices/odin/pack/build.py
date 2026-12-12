#!/usr/bin/env python3
"""Build the Skyward recovery image for Xiaomi MIX 4 (odin).

Inputs that live in this tree:
    devices/odin/odin.toml       device description
    devices/odin/libs/           system .so snapshot decryption and Wi-Fi need
    devices/odin/magisk/         Magisk stable boot-patch tools
    devices/odin/magisk-alpha/   Magisk alpha boot-patch tools
    resources/fonts/             typefaces
    crates/skyward-pack/src/     task profiles, mtp.rc
    target/.../release/skyward   the recovery binary (cargo ndk …)

Inputs that come from the phone itself (not in git):
    SKYWARD_ODIN_STOCK   stock boot.img (payload dump), required

Environment:
    SKYWARD_ODIN_STOCK   default: E:/小米MIX4刷机/payload-dumper-go_64/img/boot.img
    SKYWARD_ODIN_LIBS    default: devices/odin/libs (override to use another snapshot)
    SKYWARD_ODIN_OUT     default: <repo>/out/skyward-odin.img

Run from anywhere:
    python devices/odin/pack/build.py
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ODIN = os.path.dirname(HERE)  # devices/odin
ROOT = os.path.dirname(os.path.dirname(ODIN))  # skyward repo root
sys.path.insert(0, HERE)

STOCK = os.environ.get(
    "SKYWARD_ODIN_STOCK",
    r"E:\小米MIX4刷机\payload-dumper-go_64\img\boot.img",
)
# The bundled snapshot ships with the repo; the environment variable only
# overrides it when a build host keeps its libraries somewhere else.
LIBS = os.environ.get("SKYWARD_ODIN_LIBS") or os.path.join(ODIN, "libs")
if not os.path.isdir(LIBS):
    legacy = os.path.join(ROOT, "odin-libs")
    if os.path.isdir(legacy):
        LIBS = legacy
OUT = os.environ.get("SKYWARD_ODIN_OUT", os.path.join(ROOT, "out", "skyward-odin.img"))
os.makedirs(os.path.dirname(OUT), exist_ok=True)

BINARY = os.path.join(ROOT, "target", "aarch64-linux-android", "release", "skyward")
SYSTEM_INIT = os.path.join(ROOT, "target", "system-init", "aarch64-linux-android", "release", "system-init")

ARGS = [
    "odin_pack.py",
    "--stock", STOCK,
    "--binary", BINARY,
    "--system-init", SYSTEM_INIT,
    "--config", os.path.join(ODIN, "odin.toml"),
    "--font", os.path.join(ROOT, "resources", "fonts", "MiSansVF.ttf"),
    "--mono", os.path.join(ROOT, "resources", "fonts", "KirkMono-Regular.ttf"),
    "--mono-license", os.path.join(ROOT, "resources", "fonts", "KirkMono-OFL.txt"),
    "--task-profiles", os.path.join(ROOT, "crates", "skyward-pack", "src", "task_profiles.json"),
    "--mtp-rc", os.path.join(ROOT, "crates", "skyward-pack", "src", "mtp.rc"),
    "--libs-dir", LIBS,
    "--magisk-dir", os.path.join(ODIN, "magisk"),
    "--magisk-alpha-dir", os.path.join(ODIN, "magisk-alpha"),
    "--partition", "boot",
    "--out", OUT,
]

for flag, path in zip(ARGS[1::2], ARGS[2::2]):
    if flag not in ("--partition", "--out") and not os.path.exists(path):
        raise SystemExit("missing input for %s: %s" % (flag, path))

print("stock : %s" % STOCK)
print("libs  : %s" % LIBS)
print("binary: %s (%d bytes)" % (BINARY, os.path.getsize(BINARY)))
print("out   : %s" % OUT)

sys.argv = ARGS
import odin_pack

sys.exit(odin_pack.main() or 0)
