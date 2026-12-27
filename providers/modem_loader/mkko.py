#!/usr/bin/env python3
"""Wrap a relocatable .o into a loadable Linux .ko for odin 5.4.259."""
import struct
import sys
from pathlib import Path

VERMAGIC = b"5.4.259-g8cc268997371 SMP preempt mod_unload modversions aarch64"
CRC_SUBSYSTEM_GET_WITH_FWNAME = 0x212D5362
CRC_MODULE_LAYOUT = 0x1E5B7AB7


def ver(crc: int, name: str) -> bytes:
    return (struct.pack("<Q", crc) + name.encode()).ljust(64, b"\x00")


def build_ko(src_o: Path, dst_ko: Path) -> None:
    data = bytearray(src_o.read_bytes())
    assert data[:4] == b"\x7fELF"
    e_shoff = struct.unpack_from("<Q", data, 40)[0]
    e_shentsize = struct.unpack_from("<H", data, 58)[0]
    e_shnum = struct.unpack_from("<H", data, 60)[0]
    e_shstrndx = struct.unpack_from("<H", data, 62)[0]

    def shdr(i: int):
        o = e_shoff + i * e_shentsize
        return list(struct.unpack_from("<IIQQQQIIQQ", data, o))

    shstr = shdr(e_shstrndx)
    strtab = bytes(data[shstr[4] : shstr[4] + shstr[5]])

    def sec_name(sh) -> str:
        n = sh[0]
        return strtab[n : strtab.index(b"\x00", n)].decode()

    sections = {}
    for i in range(e_shnum):
        sh = shdr(i)
        sections[sec_name(sh)] = sh

    def sec_data(sh) -> bytes:
        return bytes(data[sh[4] : sh[4] + sh[5]])

    text = sec_data(sections[".text"])
    rodata = sec_data(sections[".rodata"])
    rela_text = sec_data(sections[".rela.text"])
    symtab = sec_data(sections[".symtab"])
    sym_sh = sections[".symtab"]
    sym_str = sec_data(shdr(sym_sh[6]))

    modinfo = (
        b"license=GPL v2\x00"
        b"name=modem_loader\x00"
        b"description=Load modem PIL subsystem\x00"
        b"vermagic=" + VERMAGIC + b"\x00"
        b"depends=subsystem_restart\x00"
    )
    versions = ver(CRC_MODULE_LAYOUT, "module_layout") + ver(
        CRC_SUBSYSTEM_GET_WITH_FWNAME, "subsystem_get_with_fwname"
    )

    this_mod = bytearray(0x380)
    this_mod[24:36] = b"modem_loader\x00"

    # shstrtab names (index = byte offset of first char)
    shstrtab = (
        b"\x00.plt\x00.init.plt\x00.modinfo\x00__versions\x00.text\x00"
        b".rodata\x00.rela.text\x00.gnu.linkonce.this_module\x00"
        b".rela.gnu.linkonce.this_module\x00.symtab\x00.strtab\x00.shstrtab\x00"
    )
    names = {}
    i = 0
    while i < len(shstrtab):
        if shstrtab[i] == 0:
            i += 1
            continue
        end = shstrtab.index(b"\x00", i)
        names[shstrtab[i:end].decode()] = i
        i = end + 1

    # section order / new indices
    # 0 null, 1 .plt, 2 .init.plt, 3 .modinfo, 4 __versions,
    # 5 .text, 6 .rodata, 7 .rela.text, 8 .gnu.linkonce.this_module,
    # 9 .rela.gnu.linkonce.this_module, 10 .symtab, 11 .strtab, 12 .shstrtab
    order = [
        None,
        ".plt",
        ".init.plt",
        ".modinfo",
        "__versions",
        ".text",
        ".rodata",
        ".rela.text",
        ".gnu.linkonce.this_module",
        ".rela.gnu.linkonce.this_module",
        ".symtab",
        ".strtab",
        ".shstrtab",
    ]
    new_idx = {n: i for i, n in enumerate(order) if n}

    old_sec_names = {}
    for i in range(e_shnum):
        old_sec_names[i] = ".shstrtab" if i == e_shstrndx else sec_name(shdr(i))

    src_syms = []
    for off in range(0, len(symtab), 24):
        st_name, st_info, st_other, st_shndx, st_value, st_size = struct.unpack_from(
            "<IBBHQQ", symtab, off
        )
        src_syms.append((st_name, st_info, st_other, st_shndx, st_value, st_size))

    def sname(st_name: int) -> str:
        if st_name == 0:
            return ""
        return sym_str[st_name : sym_str.index(b"\x00", st_name)].decode(errors="replace")

    # Keep only symbols the loader needs: null, init/cleanup, UND imports,
    # and locals that still map to a kept section. Drop $x/$d/FILE and
    # anything whose section disappeared (those became UND and break resolve).
    new_syms = [(0, 0, 0, 0, 0, 0)]
    for st_name, st_info, st_other, st_shndx, st_value, st_size in src_syms[1:]:
        bind = (st_info >> 4) & 0xF
        typ = st_info & 0xF
        nm = sname(st_name)
        if st_shndx in (0xFFF1, 0xFFF2):  # ABS / COMMON
            new_syms.append((st_name, st_info, st_other, st_shndx, st_value, st_size))
            continue
        if st_shndx == 0:  # UND — keep real imports only
            if nm and not nm.startswith("$"):
                new_syms.append((st_name, st_info, st_other, 0, st_value, st_size))
            continue
        if typ == 4 or nm.startswith("$") or nm.endswith(".c"):  # FILE / mapping
            continue
        mapped = new_idx.get(old_sec_names.get(st_shndx, ""))
        if mapped is None:
            continue
        new_syms.append((st_name, st_info, st_other, mapped, st_value, st_size))

    first_global = 1
    for i, s in enumerate(new_syms):
        if ((s[1] >> 4) & 0xF) == 1:
            first_global = i
            break
    new_symtab = b"".join(struct.pack("<IBBHQQ", *s) for s in new_syms)

    # Map old symtab index → new symtab index for rela.text rewrite
    # Build in the same order as new_syms was filled (skip dropped symbols)
    old_to_new = {}
    new_i = 0  # index into new_syms (starts with null)
    # We filled new_syms sequentially from src_syms[1:]; rebuild the map
    new_i = 1  # new_syms[0] is null
    for si, (st_name, st_info, st_other, st_shndx, st_value, st_size) in enumerate(src_syms[1:], start=1):
        typ = st_info & 0xF
        nm = sname(st_name)
        keep = True
        if st_shndx in (0, 0xFFF1, 0xFFF2):
            if st_shndx == 0 and (not nm or nm.startswith("$")):
                keep = False
        elif typ == 4 or nm.startswith("$") or nm.endswith(".c"):
            keep = False
        elif new_idx.get(old_sec_names.get(st_shndx, "")) is None:
            keep = False
        if keep:
            old_to_new[si] = new_i
            new_i += 1

    # Rewrite rela.text: Elf64_Rela r_offset, r_info, r_addend
    # r_info = (sym << 32) | type
    new_rela_text = bytearray()
    for off in range(0, len(rela_text), 24):
        r_offset, r_info, r_addend = struct.unpack_from("<QQq", rela_text, off)
        old_sym = r_info >> 32
        rtype = r_info & 0xFFFFFFFF
        new_sym = old_to_new.get(old_sym, 0)
        new_rela_text += struct.pack("<QQq", r_offset, (new_sym << 32) | rtype, r_addend)
    rela_text = bytes(new_rela_text)

    # find init_module / cleanup_module symbol indices for this_module relocs
    init_sym = cleanup_sym = None
    for i, s in enumerate(new_syms):
        nm = sname(s[0])
        if nm == "init_module":
            init_sym = i
        elif nm == "cleanup_module":
            cleanup_sym = i
    if init_sym is None:
        raise SystemExit("init_module symbol missing")
    # R_AARCH64_ABS64 = 257; r_info = (sym << 32) | type
    # this_module.init @ 0x178, this_module.exit @ 0x338 (kernel 5.4 arm64)
    rela_this = b""
    rela_this += struct.pack("<QQq", 0x178, (init_sym << 32) | 257, 0)
    if cleanup_sym is not None:
        rela_this += struct.pack("<QQq", 0x338, (cleanup_sym << 32) | 257, 0)

    data_map = {
        ".plt": b"\x00",
        ".init.plt": b"\x00",
        ".modinfo": modinfo,
        "__versions": versions,
        ".text": text,
        ".rodata": rodata,
        ".rela.text": rela_text,
        ".gnu.linkonce.this_module": bytes(this_mod),
        ".rela.gnu.linkonce.this_module": rela_this,
        ".symtab": new_symtab,
        ".strtab": sym_str,
        ".shstrtab": shstrtab,
    }
    meta = {
        # name: (type, flags, link, info, align, entsize)
        ".plt": (1, 0x6, 0, 0, 16, 0),
        ".init.plt": (1, 0x6, 0, 0, 1, 0),
        ".modinfo": (1, 0x2, 0, 0, 1, 0),
        "__versions": (1, 0x2, 0, 0, 8, 0),
        ".text": (1, 0x6, 0, 0, 4, 0),
        ".rodata": (1, 0x2, 0, 0, 1, 0),
        ".rela.text": (4, 0x40, 10, 5, 8, 24),  # link=symtab, info=text
        ".gnu.linkonce.this_module": (1, 0x3, 0, 0, 64, 0),
        ".rela.gnu.linkonce.this_module": (4, 0x40, 10, 8, 8, 24),  # info=this_module
        ".symtab": (2, 0x0, 11, first_global, 8, 24),  # link=strtab
        ".strtab": (3, 0x0, 0, 0, 1, 0),
        ".shstrtab": (3, 0x0, 0, 0, 1, 0),
    }

    parts = []
    for name in order:
        if name is None:
            parts.append((None, 0, 0, 0, 0, 0, 0, b""))
            continue
        typ, flags, link, info, align, entsize = meta[name]
        parts.append((name, typ, flags, link, info, align, entsize, data_map[name]))

    ehdr_size = 64
    body = bytearray(b"\x00" * ehdr_size)
    sec_offs = []
    for name, typ, flags, link, info, align, entsize, d in parts:
        if name is None:
            sec_offs.append(0)
            continue
        while len(body) % max(align, 1):
            body.append(0)
        sec_offs.append(len(body))
        body += d
    while len(body) % 8:
        body.append(0)
    shoff = len(body)
    for i, (name, typ, flags, link, info, align, entsize, d) in enumerate(parts):
        if name is None:
            body += struct.pack("<IIQQQQIIQQ", 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
            continue
        body += struct.pack(
            "<IIQQQQIIQQ",
            names[name],
            typ,
            flags,
            0,
            sec_offs[i],
            len(d),
            link,
            info,
            align,
            entsize,
        )

    ehdr = bytearray(64)
    ehdr[0:4] = b"\x7fELF"
    ehdr[4] = 2
    ehdr[5] = 1
    ehdr[6] = 1
    struct.pack_into(
        "<HHIQQQIHHHHHH",
        ehdr,
        16,
        1,
        0xB7,
        1,
        0,
        0,
        shoff,
        0,
        64,
        0,
        0,
        64,
        len(parts),
        order.index(".shstrtab"),
    )
    body[0:64] = ehdr
    dst_ko.write_bytes(bytes(body))
    print(f"wrote {dst_ko} ({len(body)} bytes) sections={len(parts)}")


if __name__ == "__main__":
    build_ko(Path(sys.argv[1]), Path(sys.argv[2]))
