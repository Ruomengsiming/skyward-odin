#!/usr/bin/env python3
"""Pack a Skyward recovery image.

A faithful port of skyward-pack's `recovery` subcommand
(F:\\DevCache\\skyward\\crates\\skyward-pack\\src\\main.rs, with avb.rs and the
ramdisk image code in crates\\skyward-bootimg), built for a device whose
recovery lives in the boot partition. Two changes from upstream, both forced by
that layout:

  1. The partition name in the AVB footer is a command-line argument. Upstream
     names it "recovery"; here it is the partition the image is flashed to.
  2. The ramdisk's compression is whatever the stock image carries, which here
     is gzip. Upstream decodes and packs LZ4 only. The kernel's initramfs
     unpacker reads either, and the stock choice is the one the phone's kernel
     has already unpacked.

Nothing else is reinterpreted: the kernel is carried over whole, the stock
ramdisk keeps its entries, and the AVB footer is laid out as avbtool's
`add_hash_footer --algorithm NONE` lays it out.
"""

import argparse
import gzip
import hashlib
import os
import shutil
import struct
import subprocess
import sys
import tempfile

PAGE = 4096
FOOTER_LEN = 64
VBMETA_HEADER_LEN = 256
BLOCK = 4096
RELEASE = b"skyward-pack"

# Ramdisk paths, as skyward-config::ramdisk names them.
RECOVERY = "system/bin/recovery"
SYSTEM_INIT = "skyward/system-init"
CONFIG = "skyward/device.toml"
FONT = "skyward/MiSansVF.ttf"
MONO = "skyward/KirkMono-Regular.ttf"
MONO_LICENSE = "skyward/KirkMono-OFL.txt"
COMMANDS = ["system/bin/7za", "system/bin/avbctl", "system/bin/resetprop",
            "system/bin/unzip", "system/bin/zstd"]
PROP_DEFAULT = "prop.default"
TASK_PROFILES = "system/etc/task_profiles.json"
MTP_RC = "system/etc/init/skyward-mtp.rc"
# Where the recovery finds the runtime it copies into /data/adb/magisk.
MAGISK_RUNTIME = "system/bin/magisk-runtime/"
# The cellular provider, its launcher and the module it loads to ask PIL for
# the modem.
PROVIDER = "system/bin/aera-cellular-provider"
PROVIDER_LAUNCH = "system/bin/aera-cellular-launch.sh"
MODEM_LOADER = "system/bin/modem_loader.ko"
BUILD_VERSION = [b"ro.build.version.release",
                b"ro.build.version.sdk",
                b"ro.build.version.security_patch",
                b"ro.vendor.build.security_patch"]

S_IFMT = 0o170000
S_IFREG = 0o100000
S_IFDIR = 0o040000
S_IFLNK = 0o120000
LINK_MODE = 0o755
TRAILER_NAME = b"TRAILER!!!"


class Entry:
    __slots__ = ("name", "mode", "uid", "gid", "mtime", "nlink",
                 "devmajor", "devminor", "rdevmajor", "rdevminor", "data")

    def __init__(self, name, mode, uid, gid, mtime, nlink,
                 devmajor, devminor, rdevmajor, rdevminor, data):
        self.name, self.mode, self.uid, self.gid = name, mode, uid, gid
        self.mtime, self.nlink = mtime, nlink
        self.devmajor, self.devminor, self.rdevmajor, self.rdevminor = (
            devmajor, devminor, rdevmajor, rdevminor)
        self.data = data

    def is_dir(self):
        return self.mode & S_IFMT == S_IFDIR


def root_entry(name, mode, data):
    """A root-owned entry: a folder takes the link count two."""
    return Entry(name, mode, 0, 0, 0, 2 if mode & S_IFMT == S_IFDIR else 1,
                 0, 0, 0, 0, data)


class Ramdisk:
    """An initramfs held in memory, so entries keep their owners, modes and
    device numbers exactly as the archive had them."""

    def __init__(self, entries):
        self.entries = entries

    @classmethod
    def decode(cls, compressed):
        if compressed[:2] == b"\x1f\x8b":
            data = gzip.decompress(compressed)
        elif compressed[:4] in (b"\x02\x21\x4c\x18", b"\x04\x22\x4d\x18"):
            raise SystemExit("an LZ4 ramdisk: this port packs and reads gzip, "
                              "as the stock image carries")
        else:
            raise SystemExit("the ramdisk is no compressed newc archive: %r"
                             % compressed[:8].hex())
        return cls(cpio_decode(data))

    def encode(self):
        """Pack as a newc archive, compressed as the stock image carried it."""
        return gzip.compress(self.archive(), compresslevel=9)

    def archive(self):
        out = bytearray()
        for i, e in enumerate(self.entries):
            name = e.name.encode("utf-8", "surrogateescape")
            if b"\x00" in name:
                raise SystemExit("a NUL in %s" % e.name)
            values = (300000 + i, e.mode, e.uid, e.gid, e.nlink, e.mtime,
                      len(e.data), e.devmajor, e.devminor, e.rdevmajor,
                      e.rdevminor, len(name) + 1, 0)
            out += b"070701"
            for value in values:
                out += ("%08x" % (value & 0xFFFFFFFF)).encode()
            out += name + b"\x00"
            out += b"\x00" * (-len(out) & 3)
            out += e.data
            out += b"\x00" * (-len(out) & 3)
        # The trailer: every field but the name's zero.
        out += b"070701"
        for _ in range(11):
            out += b"00000000"
        out += ("%08x" % (len(TRAILER_NAME) + 1)).encode()
        out += b"00000000"
        out += TRAILER_NAME + b"\x00"
        out += b"\x00" * (-len(out) & 3)
        return bytes(out)

    def find(self, name):
        for e in self.entries:
            if e.name == name:
                return e
        return None

    def replace(self, name, data):
        """Replace a regular file's contents, keeping its owner and mode."""
        for e in self.entries:
            if e.name == name:
                if e.mode & S_IFMT != S_IFREG:
                    raise SystemExit("%s is not a regular file" % name)
                e.data = data
                return
        raise SystemExit("%s is not in the ramdisk" % name)

    def add(self, name, mode, data):
        """Add a root-owned regular file, creating missing parent folders."""
        self.insert(name, S_IFREG | mode, data)

    def link(self, name, target):
        """Point `name` at `target`: a link already there is pointed anew."""
        data = target.encode()
        for e in self.entries:
            if e.name == name:
                if e.mode & S_IFMT != S_IFLNK:
                    raise SystemExit("%s is in the ramdisk and is not a link" % name)
                e.data = data
                return
        self.insert(name, S_IFLNK | LINK_MODE, data)

    def insert(self, name, mode, data):
        if self.find(name) is not None:
            raise SystemExit("%s is already in the ramdisk" % name)
        parts = name.split("/")
        parent = ""
        for part in parts[:-1]:
            parent = part if not parent else parent + "/" + part
            e = self.find(parent)
            if e is None:
                self.entries.append(root_entry(parent, S_IFDIR | 0o755, b""))
            elif not e.is_dir():
                raise SystemExit("%s is not a directory" % parent)
        self.entries.append(root_entry(name, mode, data))


def cpio_decode(data):
    entries = []
    off = 0
    size = len(data)
    while off + 110 <= size:
        header = data[off:off + 110]
        if header[:6] != b"070701":
            raise SystemExit("not a newc archive at %d: %r"
                             % (off, header[:6].hex()))
        (ino, mode, uid, gid, nlink, mtime, filesize, devmajor, devminor,
         rdevmajor, rdevminor, namesize, check) = [
            int(header[6 + 8 * i:14 + 8 * i], 16) for i in range(13)]
        name = data[off + 110:off + 110 + namesize - 1].decode(
            "utf-8", "surrogateescape")
        dstart = (off + 110 + namesize + 3) & ~3
        entry_data = data[dstart:dstart + filesize]
        off = (dstart + filesize + 3) & ~3
        if name == "TRAILER!!!":
            break
        entries.append(Entry(name, mode, uid, gid, mtime, nlink,
                             devmajor, devminor, rdevmajor, rdevminor,
                             entry_data))
    return entries


def boot_parse(data):
    """Split a boot image into its header, kernel and ramdisk: the header,
    padded to a page, the kernel, padded, the ramdisk, padded."""
    if data[:8] != b"ANDROID!":
        raise SystemExit("not an Android boot image")
    kernel_size = struct.unpack_from("<I", data, 8)[0]
    ramdisk_size = struct.unpack_from("<I", data, 12)[0]
    header_size = struct.unpack_from("<I", data, 20)[0]
    version = struct.unpack_from("<I", data, 40)[0]
    if version not in (0, 2, 3, 4):
        raise SystemExit("boot header version %d is unsupported" % version)
    header = data[:header_size]
    kernel_off = (header_size + PAGE - 1) & ~(PAGE - 1)
    ramdisk_off = (kernel_off + kernel_size + PAGE - 1) & ~(PAGE - 1)
    kernel = data[kernel_off:kernel_off + kernel_size]
    ramdisk = data[ramdisk_off:ramdisk_off + ramdisk_size]
    if len(kernel) != kernel_size:
        raise SystemExit("the kernel runs past the end of the image")
    if len(ramdisk) != ramdisk_size:
        raise SystemExit("the ramdisk runs past the end of the image")
    return header, kernel, ramdisk


def boot_bytes(header, kernel, ramdisk):
    """Reassemble with the sizes taken from the parts."""
    header = bytearray(header)
    struct.pack_into("<II", header, 8, len(kernel), len(ramdisk))
    out = bytearray(header)
    out += b"\x00" * (-len(out) & (PAGE - 1))
    out += kernel
    out += b"\x00" * (-len(out) & (PAGE - 1))
    out += ramdisk
    out += b"\x00" * (-len(out) & (PAGE - 1))
    return bytes(out)


def hash_descriptor(image_size, partition, salt, digest):
    """A descriptor saying the first `image_size` bytes of `partition`,
    salted with `salt`, hash to `digest` under SHA-256."""
    algorithm = bytearray(32)
    algorithm[:6] = b"sha256"
    d = bytearray()
    d += struct.pack(">Q", 2)                 # the descriptor's type
    d += struct.pack(">Q", 0)                 # how many bytes follow
    d += struct.pack(">Q", image_size)
    d += algorithm
    for length in (len(partition), len(salt), len(digest), 0):
        d += struct.pack(">I", length)
    d += b"\x00" * 60
    d += partition.encode()
    d += salt
    d += digest
    d += b"\x00" * (-len(d) & 7)
    d[8:16] = struct.pack(">Q", len(d) - 16)
    return bytes(d)


def vbmeta(descriptors, rollback_index):
    """An unsigned vbmeta image: its header, an empty authentication block
    and the descriptors as its auxiliary block."""
    aux = len(descriptors) + (-len(descriptors) & 63)
    v = bytearray()
    v += b"AVB0"
    v += struct.pack(">I", 1)                  # the libavb version it needs
    v += struct.pack(">I", 0)
    v += struct.pack(">Q", 0)                # no authentication block
    v += struct.pack(">Q", aux)
    v += struct.pack(">I", 0)                # no signing algorithm
    n = len(descriptors)
    for field in (0, 0, 0, 0, n, 0, n, 0, 0, n, rollback_index):
        v += struct.pack(">Q", field)
    v += struct.pack(">I", 0)                # the flags
    v += struct.pack(">I", 0)
    v += RELEASE
    v += b"\x00" * (VBMETA_HEADER_LEN - len(v))
    v += descriptors
    v += b"\x00" * (VBMETA_HEADER_LEN + aux - len(v))
    return bytes(v)


def footed(image, partition, partition_size, salt, rollback_index):
    """`image` grown to fill a `partition_size`-byte partition named
    `partition`: the image, its vbmeta image from the next block on, the
    footer locating that in the partition's last bytes, zeros between."""
    digest = hashlib.sha256(salt + image).digest()
    vb = vbmeta(hash_descriptor(len(image), partition, salt, digest),
                rollback_index)
    offset = len(image) + (-len(image) & (BLOCK - 1))
    end = offset + len(vb) + (-len(vb) & (BLOCK - 1))
    if end + BLOCK > partition_size:
        raise SystemExit("a %d-byte image and its vbmeta image do not fit a "
                         "%d-byte %s partition beside its footer"
                         % (len(image), partition_size, partition))
    out = bytearray(image)
    out += b"\x00" * (offset - len(out))
    out += vb
    out += b"\x00" * (partition_size - FOOTER_LEN - len(out))
    out += b"AVBf"
    out += struct.pack(">I", 1)
    out += struct.pack(">I", 0)
    for size in (len(image), offset, len(vb)):
        out += struct.pack(">Q", size)
    out += b"\x00" * (partition_size - len(out))
    return bytes(out)


def stock_rollback_index(stock, path):
    """The rollback index of the unsigned vbmeta image at the stock image's
    footer, which the built recovery carries on."""
    footer = len(stock) - FOOTER_LEN
    if footer < 0 or stock[footer:footer + 4] != b"AVBf":
        raise SystemExit("%s has no vbmeta image the rollback index is read of"
                         % path)
    offset = struct.unpack_from(">Q", stock, footer + 20)[0]
    if footer + 28 > len(stock) or offset + VBMETA_HEADER_LEN > len(stock):
        raise SystemExit("%s has no vbmeta image the rollback index is read of"
                         % path)
    if stock[offset:offset + 4] != b"AVB0":
        raise SystemExit("%s has no vbmeta image the rollback index is read of"
                         % path)
    return struct.unpack_from(">Q", stock, offset + 112)[0]


def without(props, names):
    """A property file without the lines that set any of `names`."""
    out = bytearray()
    for line in props.splitlines(True):
        key = line.split(b"=", 1)[0]
        if key not in names:
            out += line
    return bytes(out)


def shell(path):
    """`path` as one word of a shell's command line."""
    return "'" + path.replace("'", "'\\''") + "'"


def wsl_path(path):
    """`path` as a WSL shell sees it: a drive letter becomes /mnt/<letter>."""
    full = os.path.abspath(path)
    drive, rest = os.path.splitdrive(full)
    if not drive:
        return full.replace("\\", "/")
    return "/mnt/" + drive[0].lower() + rest.replace("\\", "/")


def elf_machine(path):
    """The host an ELF is built for, by its e_machine; None for no ELF."""
    with open(path, "rb") as f:
        head = f.read(20)
    if head[:4] != b"\x7fELF" or len(head) < 20:
        return None
    return {0x3E: "x86-64", 0xB7: "aarch64"}.get(
        struct.unpack_from("<H", head, 18)[0])


QEMU_CANDIDATES = [
    os.environ.get("SKYWARD_ODIN_QEMU") or "",
    os.path.join(os.path.dirname(os.path.abspath(__file__)),
                 "qemu-aarch64-static"),
    os.path.join(os.environ.get("TEMP") or "/tmp", "qemu-aarch64-static.exe"),
]


def find_qemu(given):
    """The static qemu that runs the aarch64 magiskboot the tools carry."""
    for path in ([given] if given else []) + QEMU_CANDIDATES:
        if path and os.path.isfile(path):
            return path
    raise SystemExit(
        "magiskboot is an aarch64 Linux program and no static qemu is here to "
        "run it: name one with --magisk-qemu, or set SKYWARD_ODIN_QEMU")


def magisk_patch(image, tools, recoverymode, qemu):
    """Patch Magisk into `image` (a boot image without its AVB footer) the way
    Skyward's own `magisk install` patches a slot: copy the image into a work
    folder, run the channel's boot_patch.sh over it and take the new-boot.img
    that magiskboot repacks.

    The footer is laid on the result, never on this, so magiskboot works on the
    bytes its digest covers. Nothing is written outside the work folder, and a
    failure raises before any image is produced, with all of magiskboot's and
    boot_patch.sh's own words in the message.
    """
    work = tempfile.mkdtemp(prefix="skyward-magisk-")
    try:
        copy = os.path.join(work, "tools")
        os.makedirs(copy)
        for name in sorted(os.listdir(tools)):
            path = os.path.join(tools, name)
            if not os.path.isfile(path):
                continue
            with open(path, "rb") as f:
                data = f.read()
            # The scripts are checked out with CRLF here, and a shell reads
            # "in\r" as a syntax error.
            if name.endswith(".sh"):
                data = data.replace(b"\r\n", b"\n")
            with open(os.path.join(copy, name), "wb") as f:
                f.write(data)
        boot = os.path.join(work, "magisk-boot.img")
        with open(boot, "wb") as f:
            f.write(image)
        # The channel's magiskboot is built for the phone; run it under a qemu
        # of this machine when it is not this machine's own program.
        tool = os.path.join(copy, "magiskboot")
        machine = elf_machine(tool)
        if machine == "aarch64":
            os.rename(tool, os.path.join(copy, "magiskboot.elf"))
            with open(tool, "wb") as f:
                f.write(b"#!/bin/sh\nexec " + wsl_path(find_qemu(qemu)).encode()
                        + b' "$(dirname "$0")/magiskboot.elf" "$@"\n')
        elif machine != "x86-64":
            raise SystemExit("%s is no program this runs" % tool)
        command = ("cd %s && KEEPVERITY=false KEEPFORCEENCRYPT=false "
                   "PATCHVBMETAFLAG=false RECOVERYMODE=%s sh ./boot_patch.sh %s"
                   % (shell(wsl_path(copy)), recoverymode, shell(wsl_path(boot))))
        # On Windows the tools run under WSL; elsewhere a shell runs them
        # directly. Either way `wsl_path` makes the paths that shell reads.
        if sys.platform == "win32":
            run = subprocess.run(["wsl.exe", "-e", "bash", "-c", command],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        else:
            run = subprocess.run(["bash", "-c", command],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        said = run.stdout.decode("utf-8", "replace").strip()
        patched = os.path.join(copy, "new-boot.img")
        if run.returncode != 0 or not os.path.isfile(patched):
            raise SystemExit("boot_patch.sh left no patched image (exit %d):\n%s"
                             % (run.returncode, said))
        with open(patched, "rb") as f:
            out = f.read()
        if out[:8] != b"ANDROID!":
            raise SystemExit("magiskboot's new-boot.img is no boot image:\n%s"
                             % said)
        print(said)
        print("magiskboot repacked the patched boot image: %d bytes, "
              "RECOVERYMODE=%s" % (len(out), recoverymode))
        return out
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description="Pack a Skyward recovery image.")
    ap.add_argument("--stock", required=True,
                    help="the stock image: the whole partition, as the phone "
                         "or a full update package holds it, ending in its AVB footer")
    ap.add_argument("--binary", required=True, help="Skyward built for the device")
    ap.add_argument("--system-init", required=True,
                    help="system-init, built for the device and linked statically")
    ap.add_argument("--config", required=True, help="devices/<codename>.toml")
    ap.add_argument("--font", required=True, help="the UI typeface")
    ap.add_argument("--mono", required=True, help="the terminal's typeface")
    ap.add_argument("--mono-license", required=True, help="the typeface's licence")
    ap.add_argument("--task-profiles", required=True,
                    help="the scheduling profiles a recovery's programs look up")
    ap.add_argument("--mtp-rc", required=True,
                    help="the init rules that give file transfer beside adb")
    ap.add_argument("--libs-dir", default=None,
                    help="a folder of .so files the installed system needs; "
                         "only those the ramdisk lacks are added")
    ap.add_argument("--magisk-dir", default=None,
                    help="a folder of Magisk's boot-patch tools (magiskboot, "
                         "boot_patch.sh, …); added under system/bin/magisk/")
    ap.add_argument("--magisk-alpha-dir", default=None,
                    help="a folder of Magisk alpha's boot-patch tools; added "
                         "under system/bin/magisk-alpha/")
    ap.add_argument("--magisk-runtime-dir", default=None,
                    help="a folder of the Magisk runtime a patched system needs "
                         "(magisk, magisk32, magiskpolicy, busybox, bootctl, …); "
                         "added under system/bin/magisk-runtime/, which the "
                         "recovery copies into /data/adb/magisk at its start")
    ap.add_argument("--patch-magisk", default=None, metavar="DIR",
                    help="a folder of Magisk's boot-patch tools (magisk-alpha's "
                         "boot_patch.sh, magiskboot, …): patch Magisk into the "
                         "boot image, as the recovery's own magisk install does, "
                         "before the AVB footer is laid on the result")
    ap.add_argument("--magisk-recoverymode", choices=("true", "false"),
                    default="false",
                    help="RECOVERYMODE for --patch-magisk: true has magiskinit "
                         "chain-load system/bin/recovery on a normal boot, which "
                         "here is Skyward, so the phone would never start "
                         "Android; false boots the system's own init (default: "
                         "false)")
    ap.add_argument("--magisk-qemu", default=None,
                    help="the static qemu that runs the aarch64 magiskboot the "
                         "Magisk tools carry (default: SKYWARD_ODIN_QEMU, then "
                         "a qemu-aarch64-static beside this program)")
    ap.add_argument("--provider", default=None, metavar="PATH",
                    help="the cellular provider binary, added at "
                         "system/bin/aera-cellular-provider with its launcher "
                         "beside it; the device config is packed as usual")
    ap.add_argument("--modem-loader", default=None, metavar="PATH",
                    help="the kernel module the provider loads to ask PIL for "
                         "the modem; added at system/bin/modem_loader.ko")
    ap.add_argument("--partition", default="recovery",
                    help="the partition's name, for the footer (default: recovery)")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()

    stock = open(a.stock, "rb").read()
    partition_size = len(stock)
    if stock[-FOOTER_LEN:-FOOTER_LEN + 4] != b"AVBf":
        raise SystemExit("%s does not end in an AVB footer; give the whole "
                         "partition, as the phone or a full update package holds it"
                         % a.stock)

    header, kernel, ramdisk = boot_parse(stock)
    rd = Ramdisk.decode(ramdisk)
    # A stock ramdisk has no third-party tree; refuse to build on top of
    # another custom recovery.
    for e in rd.entries:
        if e.name == "FFiles" or e.name.startswith("twres"):
            raise SystemExit("%s holds %s, which is not a stock recovery"
                             % (a.stock, e.name))

    def read(path):
        return open(path, "rb").read()

    rd.replace(RECOVERY, read(a.binary))
    # Install scripts look for the commands a stock recovery lacks among its
    # programs, and its unzip there too, a link to ziptool until it points
    # here; the recovery binary is each of them.
    target = RECOVERY.rsplit("/", 1)[1]
    for command in COMMANDS:
        rd.link(command, target)
    rd.add(SYSTEM_INIT, 0o755, read(a.system_init))
    rd.add(CONFIG, 0o644, read(a.config))
    rd.add(FONT, 0o644, read(a.font))
    rd.add(MONO, 0o644, read(a.mono))
    rd.add(MONO_LICENSE, 0o644, read(a.mono_license))
    # A stock ramdisk may run logd without any scheduling profiles, and logd
    # stops as soon as it cannot find the one it asks for.
    if rd.find(TASK_PROFILES) is None:
        rd.add(TASK_PROFILES, 0o644, read(a.task_profiles))
    rd.add(MTP_RC, 0o644, read(a.mtp_rc))

    # Magisk's boot-patch tools, so the recovery can install Magisk without
    # a zip: the Magisk page runs boot_patch.sh against a copy of boot_a.
    def add_magisk_tools(folder, prefix):
        if not folder:
            return
        for name in sorted(os.listdir(folder)):
            path = os.path.join(folder, name)
            if not os.path.isfile(path):
                continue
            mode = 0o755 if name in ("magiskboot", "magiskinit", "magisk",
                                     "init-ld", "boot_patch.sh",
                                     "util_functions.sh") else 0o644
            data = read(path)
            # These are checked out with CRLF here, and the phone's shell reads
            # "in\r" as a syntax error: boot_patch.sh would not run on the
            # recovery it is put in for.
            if name.endswith(".sh"):
                data = data.replace(b"\r\n", b"\n")
            rd.add(prefix + name, mode, data)

    add_magisk_tools(a.magisk_dir, "system/bin/magisk/")
    add_magisk_tools(a.magisk_alpha_dir, "system/bin/magisk-alpha/")

    # The runtime a system patched with Magisk needs under /data/adb/magisk.
    # magiskd cannot write magisk32, magiskpolicy, busybox and bootctl for
    # itself from the ramdisk a patch leaves, so a system booted from such a
    # ramdisk alone asks to have its runtime repaired at its first start. The
    # recovery copies these in at its own start, and after the data partition
    # is opened, so the system finds them where it looks for them.
    if a.magisk_runtime_dir:
        for name in sorted(os.listdir(a.magisk_runtime_dir)):
            path = os.path.join(a.magisk_runtime_dir, name)
            if not os.path.isfile(path):
                continue
            data = read(path)
            # Magisk runs the scripts itself, and a CR before the newline is a
            # syntax error to the phone's shell.
            if name.endswith(".sh"):
                data = data.replace(b"\r\n", b"\n")
            rd.add(MAGISK_RUNTIME + name, 0o755, data)

    # The cellular provider, which owns the modem. Its daemon returns at once
    # unless ro.aera.boot reads 1, so the property is set first and the shell
    # is then replaced by the daemon.
    if a.provider:
        rd.add(PROVIDER, 0o755, read(a.provider))
        rd.add(PROVIDER_LAUNCH, 0o755,
               b"#!/system/bin/sh\nsetprop ro.aera.boot 1\n"
               b"exec /system/bin/aera-cellular-provider\n")
    else:
        # The service definition is in the device configuration either way,
        # and a launcher that is not there makes the phone's device bring-up
        # report it as failed at every start. Without a provider there is
        # nothing to launch: a script that exits at once keeps the service
        # honest and the log quiet, and the recovery's own dial — which needs
        # no launcher — is what carries the call.
        rd.add(PROVIDER_LAUNCH, 0o755, b"#!/system/bin/sh\nexit 0\n")
    # Loaded by the provider (not executed), so it needs no execute bit.
    if a.modem_loader:
        rd.add(MODEM_LOADER, 0o644, read(a.modem_loader))

    # The stock recovery's own service managers cannot run: they are built
    # against a libvintf the installed system does not ship. Use the
    # installed system's managers and libraries instead, which are one
    # coherent build, as TWRP does with its own copy of them.
    for rc, name in (("system/etc/init/hwservicemanager.rc", "hwservicemanager"),
                     ("system/etc/init/servicemanager.rc", "servicemanager")):
        entry = rd.find(rc)
        if entry is None:
            continue
        text = entry.data.decode("utf-8", "replace")
        if "/mnt/system/system/bin/" in text:
            continue
        lines = text.splitlines(True)
        out = []
        for line in lines:
            stripped = line.lstrip()
            if stripped.startswith("service ") and stripped.split()[1] == name:
                indent = line[:len(line) - len(stripped)]
                out.append(indent + "service " + name + " /mnt/system/system/bin/" + name + "\n")
                out.append(indent + "    setenv LD_LIBRARY_PATH /mnt/system/system/lib64:/system/lib64:/vendor/lib64\n")
            elif "LD_PRELOAD" in line:
                continue
            else:
                out.append(line)
        rd.replace(rc, "".join(out).encode("utf-8"))
        print("use the installed system service manager for", rc)
    # Libraries the installed system needs beside the recovery own:
    # only what the ramdisk does not already hold is added. What the
    # recovery runs itself, adbd and its logd among them, is linked
    # against the copy its own build carries, and putting the installed
    # system copy over it is what takes the port away from adbd.
    if a.libs_dir:
        added = 0
        # Never replace the recovery's libhidlbase/libbase/etc: that
        # crashes adbd and the recovery itself. The keymaster@*.so from
        # the installed system ARE added (the ramdisk's old copies are
        # removed first) so the default linker namespace can find them;
        # the matching system libhidlbase is forced at runtime with
        # LD_PRELOAD on the keymaster/qseecomd services only.
        for stale in (
            "system/lib64/android.hardware.keymaster@4.0.so",
            "system/lib64/android.hardware.keymaster@4.1.so",
            "system/lib64/android.hardware.keymaster@3.0.so",
        ):
            if rd.find(stale) is not None:
                rd.remove(stale)
        for lib_file in sorted(os.listdir(a.libs_dir)):
            if not lib_file.endswith(".so"):
                continue
            dest = "system/lib64/" + lib_file
            if rd.find(dest) is not None:
                continue
            rd.add(dest, 0o644, read(os.path.join(a.libs_dir, lib_file)))
            added += 1
        print("added %d libraries of the installed system" % added)

    props = rd.find(PROP_DEFAULT)
    if props is None:
        raise SystemExit("%s is not in the ramdisk" % PROP_DEFAULT)
    new_props = without(props.data, BUILD_VERSION)
    new_props += (b"\nro.secure=0\nro.adb.secure=0\nro.debuggable=1\n"
                  b"ro.ota.allow_downgrade=true\n")
    # Disable the stock wait_for_keymaster service, which fails in recovery
    # because libbinder.so is unavailable. Skyward starts its own keymaster
    # services at runtime from the [services] section of device.toml.
    new_props += b"\nservice.wait_for_keymaster.disabled=1\n"
    rd.replace(PROP_DEFAULT, new_props)

    ramdisk = rd.encode()
    image = boot_bytes(header, kernel, ramdisk)
    # Magisk is patched into the boot image, and the footer is laid on what
    # the patch left: magiskboot rewrites the header, the kernel and the
    # ramdisk, so a footer laid before it would name the wrong sizes and
    # cover the wrong bytes.
    if a.patch_magisk:
        image = magisk_patch(image, a.patch_magisk, a.magisk_recoverymode,
                             a.magisk_qemu)
    rollback = stock_rollback_index(stock, a.stock)
    # The salt is the image's own digest, as upstream salts it.
    out = footed(image, a.partition, partition_size,
                 hashlib.sha256(image).digest(), rollback)
    open(a.out, "wb").write(out)
    print("wrote %s (%d bytes kernel, %d bytes ramdisk, %d bytes in all)"
          % (a.out, len(kernel), len(ramdisk), len(out)))


if __name__ == "__main__":
    sys.exit(main())





