"""Verify the self-contained x86-64 ELF contract used by the Limine loader."""
from pathlib import Path
import struct
import sys


def verify(path):
    data = path.read_bytes()
    ident, kind, machine, version, entry, phoff, _, _, _, stride, count = struct.unpack_from(
        "<16sHHIQQQIHHH", data)
    if ident[:7] != b"\x7fELF\x02\x01\x01" or (kind, machine, version, stride) != (3, 62, 1, 56):
        raise ValueError("expected a relocatable ELF64 x86-64 kernel")
    loads = []
    dynamic = None
    for i in range(count):
        typ, flags, offset, addr, _, size, mem, align = struct.unpack_from(
            "<II6Q", data, phoff + i * stride)
        if size > mem or offset + size > len(data):
            raise ValueError("segment outside image")
        if typ == 1:  # PT_LOAD
            if not mem or addr % 4096 or offset % 4096 or align != 4096:
                raise ValueError("invalid load alignment")
            if loads and loads[-1][0] + loads[-1][1] > addr:
                raise ValueError("overlapping load segments")
            loads.append((addr, mem, flags, offset, size))
        elif typ == 2 and dynamic is None and flags == 4:
            dynamic = data[offset:offset+size]
        else:
            raise ValueError("unexpected program header")
    if [row[2] for row in loads] != [6, 5, 4, 6] or dynamic is None:
        raise ValueError("expected requests/RX/RO/RW data and PT_DYNAMIC")
    if not loads[1][0] <= entry < loads[1][0] + loads[1][4]:
        raise ValueError("entry outside code")
    tags = {}
    for tag, value in struct.iter_unpack("<QQ", dynamic):
        if not tag:
            break
        if tag in (1, 17, 22, 23, 36):  # NEEDED, REL, TEXTREL, JMPREL, RELR
            raise ValueError("unsupported runtime dependency or relocation")
        tags[tag] = value
    ro, _, _, pos, size = loads[2]
    start, length = tags[7] - ro, tags[8]
    if tags[9] != 24 or start < 0 or not length or start + length > size:
        raise ValueError("missing or misplaced RELA table")
    for target, info, _ in struct.iter_unpack("<QQQ", data[pos+start:pos+start+length]):
        if info != 8 or not any(base <= target <= base + n - 8
                                for base, n, *_ in loads[2:]):
            raise ValueError(f"unsupported relocation {info:#x} at {target:#x}")
    print(f"Limine: ET_DYN, four W^X segments, {length // 24} relative relocations")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
