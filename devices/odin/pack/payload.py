#!/usr/bin/env python3
"""Take one partition out of a full update package.

A full update package is a zip holding a `payload.bin`. The payload names
every partition and where the compressed bytes of each are; only those bytes
are read, so taking the boot partition out of a several-gigabyte package
reads the manifest and that partition's own data, and nothing else of it.

Given a package on the disk, the package reads it as a file; given an https
address, it reads it by range. In both cases the same bytes come out, so a
package kept on the build host and one the server hands over give one and
the same partition.

    python devices/odin/pack/payload.py <package> <partition> <out>

`package` is a path to a .zip on this disk, or an https address of one.
`partition` is the name the package gives it, "boot" on a phone whose
recovery is its boot.
"""
import hashlib
import os
import struct
import sys
import urllib.request

MAGIC = b"CrAU"
BLOCK_DEFAULT = 4096
PAGE = 4096


def read_range(source, start, end):
    """The bytes of `source` from `start` to `end`, inclusive: a range of a
    file, or one read off the server."""
    if source.startswith(("http://", "https://")):
        req = urllib.request.Request(
            source, headers={"Range": "bytes=%d-%d" % (start, end),
                             "User-Agent": "skyward/stock-extraction"})
        with urllib.request.urlopen(req, timeout=300) as reply:
            return reply.read()
    with open(source, "rb") as f:
        f.seek(start)
        return f.read(end - start + 1)


def size_of(source):
    if source.startswith(("http://", "https://")):
        req = urllib.request.Request(source, headers={"Range": "bytes=0-0",
                                                      "User-Agent": "skyward/stock-extraction"})
        with urllib.request.urlopen(req, timeout=60) as reply:
            try:
                return int(reply.headers.get("Content-Range").rsplit("/", 1)[1])
            except (AttributeError, ValueError, IndexError):
                return int(reply.headers["Content-Length"])
    return os.path.getsize(source)


def zip_entry(source, name):
    """Where the data of the `name` entry of a zip begins, as its compression
    kind: read only the ends of the archive and its own local header."""
    total = size_of(source)
    tail = read_range(source, max(total - 262144, 0), total - 1)
    eocd = tail.rfind(b"PK\x05\x06")
    if eocd < 0:
        raise SystemExit("%s has no end of central directory record" % source)
    cd_size = struct.unpack_from("<I", tail, eocd + 12)[0]
    cd_off = struct.unpack_from("<I", tail, eocd + 16)[0]
    if cd_size == 0xFFFFFFFF or cd_off == 0xFFFFFFFF:
        # A zip64 archive: its own record is pointed at from a locator that
        # sits beside the ordinary record.
        locator = tail[:eocd].rfind(b"PK\x06\x07")
        if locator < 0 or locator + 20 > len(tail):
            raise SystemExit("%s is a zip64 archive with no locator to read"
                              % source)
        z64 = struct.unpack_from("<Q", tail, locator + 8)[0]
        rec = read_range(source, z64, z64 + 56)
        if rec[:4] != b"PK\x06\x06":
            raise SystemExit("%s names no zip64 end of central directory"
                              % source)
        cd_size = struct.unpack_from("<Q", rec, 40)[0]
        cd_off = struct.unpack_from("<Q", rec, 48)[0]
    central = read_range(source, cd_off, cd_off + cd_size - 1)
    off = 0
    while off + 46 <= len(central):
        if central[off:off + 4] != b"PK\x01\x02":
            raise SystemExit("%s is not a central directory record at %d"
                              % (source, off))
        name_len = struct.unpack_from("<H", central, off + 28)[0]
        n = central[off + 46:off + 46 + name_len]
        header = struct.unpack_from("<H", central, off + 8)[0]
        lho = struct.unpack_from("<I", central, off + 42)[0]
        if n == name.encode():
            break
        off = off + 46 + name_len + struct.unpack_from("<H", central, off + 30)[0] + \
              struct.unpack_from("<H", central, off + 32)[0]
    else:
        raise SystemExit("%s holds no %s entry" % (source, name))
    # The entry's own header tells where its data starts.
    local = read_range(source, lho, lho + 29)
    if local[:4] != b"PK\x03\x04":
        raise SystemExit("%s has no local header for %s" % (source, name))
    method = struct.unpack_from("<H", local, 8)[0]
    lname = struct.unpack_from("<H", local, 26)[0]
    lextra = struct.unpack_from("<H", local, 28)[0]
    if method != 0:
        raise SystemExit("%s holds %s compressed in the archive; it cannot be "
                         "read by range without unpacking the whole archive"
                         % (source, name))
    return lho + 30 + lname + lextra


def varint(data, off):
    """A base-128 varint, and where the next field starts."""
    value = 0
    shift = 0
    while True:
        if off >= len(data):
            raise SystemExit("the manifest runs past its end")
        byte = data[off]
        off += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, off
        shift += 7


def fields(data):
    """Each field of a protobuf message: its number, wire type and value."""
    off = 0
    while off < len(data):
        key, off = varint(data, off)
        number, wire = key >> 3, key & 7
        if wire == 0:
            value, off = varint(data, off)
        elif wire == 2:
            length, off = varint(data, off)
            value = data[off:off + length]
            off += length
        elif wire == 1:
            value = data[off:off + 8]
            off += 8
        elif wire == 5:
            value = data[off:off + 4]
            off += 4
        else:
            raise SystemExit("a protobuf wire type %d this does not read" % wire)
        yield number, wire, value


def find_partition(data, wanted):
    """The block size, and the operations of the `wanted` partition of a
    payload manifest body. A partition's operations stand in field 8 of the
    partition's message; field 2 is kept as the older layout's home of them.
    """
    block_size = BLOCK_DEFAULT
    for number, wire, value in fields(data):
        if number == 3 and wire == 0:
            block_size = value
        elif number == 13 and wire == 2:
            name = None
            ops = []
            for n2, w2, v2 in fields(value):
                if n2 == 1 and w2 == 2:
                    name = v2.decode("utf-8", "replace")
                elif n2 in (2, 8) and w2 == 2:
                    ops.append(v2)
            if name == wanted:
                return block_size, ops
    return block_size, None


def operations(block_size, ops):
    """Each operation, as its type, its data in the payload, and where it
    lands in the partition."""
    out = []
    for body in ops:
        got = {}
        for number, wire, value in fields(body):
            got.setdefault(number, []).append((wire, value))
        dst = []
        for wire, extent in got.get(6, []):
            if wire != 2:
                continue
            start = 0
            for n2, w2, v2 in fields(extent):
                if n2 == 1:
                    start = v2
                elif n2 == 2:
                    dst.append((start, v2))
        def first(number, default=0):
            for wire, value in got.get(number, []):
                return value
            return default
        out.append((first(1), first(2), first(3), dst))
    return out


def decompress(kind, data):
    if kind == 0:
        return data
    if kind == 1:
        import bz2
        return bz2.decompress(data)
    if kind == 8:
        import lzma
        return lzma.decompress(data)
    if kind == 11:
        try:
            import zstandard
            return zstandard.ZstdDecompressor().decompress(data,
                                                           max_output_size=len(data) * 64 + 4096)
        except ImportError:
            pass
        try:
            import zstd
            return zstd.ZstdDecompressor().decompress(data)
        except ImportError:
            raise SystemExit("the payload keeps this partition in zstd and "
                             "nothing here unpacks it: install zstandard")
    raise SystemExit("an install operation of type %d this does not unpack" % kind)


def extract(source, wanted, out):
    """Take the `wanted` partition out of the package at `source`, writing it
    to `out`, and say its size and its SHA-256."""
    data_off = zip_entry(source, "payload.bin")
    head = read_range(source, data_off, data_off + 23)
    if head[:4] != MAGIC:
        raise SystemExit("%s is no payload archive: %r" % (source, head[:4]))
    manifest_size = struct.unpack_from(">Q", head, 12)[0]
    # The signature size stands before the manifest; the signature itself
    # follows it, and the data after both.
    signature_size = struct.unpack_from(">I", head, 20)[0]
    manifest = read_range(source, data_off + 24,
                          data_off + 23 + manifest_size)
    data_start = data_off + 24 + manifest_size + signature_size
    block_size, wanted_ops = find_partition(manifest, wanted)
    if wanted_ops is None:
        raise SystemExit("%s holds no %s partition" % (source, wanted))
    image = bytearray()
    end = 0
    for kind, offset, length, dst in operations(block_size, wanted_ops):
        if not dst:
            continue
        blob = decompress(kind, read_range(source, data_start + offset,
                                           data_start + offset + length - 1))
        for start, count in dst:
            at = start * block_size
            if len(blob) < count * block_size:
                raise SystemExit("the %s data of one operation is %d bytes, "
                                 "where %d blocks ask for %d"
                                 % (wanted, len(blob), count, count * block_size))
            if at + len(blob) > len(image):
                image.extend(bytes(at + len(blob) - len(image)))
            image[at:at + len(blob)] = blob
            end = max(end, at + len(blob))
    if not end:
        raise SystemExit("no %s data to put anywhere" % wanted)
    image = bytes(image[:end])
    directory = os.path.dirname(os.path.abspath(out))
    os.makedirs(directory, exist_ok=True)
    with open(out, "wb") as f:
        f.write(image)
    print("%s: %d bytes, SHA-256 %s" % (wanted, len(image),
                                        hashlib.sha256(image).hexdigest()))
    return len(image), hashlib.sha256(image).hexdigest()


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    extract(sys.argv[1], sys.argv[2], sys.argv[3])