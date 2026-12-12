#!/usr/bin/env python3
"""Verify speaker ABI without depending on host readelf or third-party packages."""
import argparse
import json
from pathlib import Path
import struct


def inspect(path):
    data = Path(path).read_bytes()
    if data[:6] == b"\x7fELF\x02\x01":
        header = struct.unpack_from("<HHIQQQIHHHHHH", data, 16)
        elf_type, machine, _, _, phoff, _, _, _, phsize, phnum, *_ = header
        if elf_type not in (2, 3) or machine != 183:
            raise ValueError("expected AArch64 executable")
        segments = [struct.unpack_from("<IIQQQQQQ", data, phoff + index * phsize) for index in range(phnum)]
        if any(seg[0] in (2, 3) for seg in segments):
            raise ValueError("AArch64 package must be static, without interpreter or dynamic section")
        return {"elf_class": 64, "machine": "AArch64", "static": True, "needed": [], "hardware_verified": False}
    if data[:6] != b"\x7fELF\x01\x01":
        raise ValueError("expected 32-bit little-endian ELF")
    header = struct.unpack_from("<HHIIIIIHHHHHH", data, 16)
    elf_type, machine, _, _, phoff, _, flags, _, phsize, phnum, *_ = header
    if elf_type not in (2, 3) or machine != 40 or not flags & 0x400 or flags >> 24 != 5:
        raise ValueError("expected ARM EABI hard-float executable")
    segments = [struct.unpack_from("<IIIIIIII", data, phoff + index * phsize) for index in range(phnum)]
    interpreter = next((data[s[1]:s[1]+s[4]].rstrip(b"\0").decode() for s in segments if s[0] == 3), None)
    if interpreter != "/lib/ld-linux-armhf.so.3":
        raise ValueError(f"unexpected dynamic interpreter: {interpreter}")

    def file_offset(address):
        for seg in segments:
            if seg[0] == 1 and seg[2] <= address < seg[2] + seg[4]:
                return seg[1] + address - seg[2]
        raise ValueError(f"unmapped ELF virtual address: {address:#x}")

    dynamic = next((s for s in segments if s[0] == 2), None)
    if dynamic is None:
        raise ValueError("missing dynamic section")
    tags = {}
    for offset in range(dynamic[1], dynamic[1] + dynamic[4], 8):
        tag, value = struct.unpack_from("<II", data, offset)
        if tag == 0:
            break
        tags.setdefault(tag, []).append(value)
    string_table = file_offset(tags[5][0])

    def string(index):
        offset = string_table + index
        return data[offset:data.index(b"\0", offset)].decode()

    needed = [string(index) for index in tags.get(1, [])]
    unexpected = set(needed) - {"libc.so.6", "libm.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libgcc_s.so.1"}
    if unexpected:
        raise ValueError(f"unexpected dynamic dependencies: {sorted(unexpected)}")
    versions = []
    if 0x6ffffffe in tags:
        offset = file_offset(tags[0x6ffffffe][0])
        for _ in range(tags.get(0x6fffffff, [0])[0]):
            _, count, _, aux, next_offset = struct.unpack_from("<HHIII", data, offset)
            aux_offset = offset + aux
            for _ in range(count):
                _, _, _, name, next_aux = struct.unpack_from("<IHHII", data, aux_offset)
                version = string(name)
                if version.startswith("GLIBC_"):
                    number = tuple(map(int, version[6:].split(".")))
                    if number > (2, 25):
                        raise ValueError(f"requires {version}, exceeds firmware glibc 2.25")
                    versions.append(version)
                aux_offset += next_aux
            if not next_offset:
                break
            offset += next_offset
    return {"elf_class": 32, "machine": "ARM", "hard_float": True, "interpreter": interpreter, "needed": needed, "glibc_versions": sorted(set(versions)), "glibc_ceiling": "2.25", "hardware_verified": False}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    args = parser.parse_args()
    print(json.dumps(inspect(args.binary), indent=2))
