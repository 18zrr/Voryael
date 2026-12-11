#!/usr/bin/env python3
"""Build a Limine ISO9660 image, with optional UEFI El Torito support."""
import os
import sys

import pycdlib


def build(output, files):
    iso = pycdlib.PyCdlib()
    iso.new(interchange_level=4, sys_ident="VORYAEL", vol_ident="VORYAEL")

    for name, path in files:
        iso.add_file(path, "/" + name.upper() + ";1")

    names = {name for name, _ in files}
    if "limine-bios-cd.bin" not in names:
        raise RuntimeError("limine-bios-cd.bin not provided")

    # Limine's stage-1 loader loads the rest of itself from the CD; xorriso
    # does this with -no-emul-boot -boot-load-size 4 -boot-info-table.
    iso.add_eltorito(
        "/LIMINE-BIOS-CD.BIN;1",
        media_name="noemul",
        boot_load_size=4,
        boot_info_table=True,
        platform_id=0,
    )
    if "limine-uefi-cd.bin" in names:
        iso.add_eltorito("/LIMINE-UEFI-CD.BIN;1", efi=True)
    iso.write(output)
    iso.close()

    # Supply spare trailing sectors for BIOS CD reads. Keep the usual 16 MiB
    # desktop ISO; round larger module images UP, never truncate their data.
    size = os.path.getsize(output)
    with open(output, "ab") as handle:
        handle.truncate(max(16 << 20, 1 << size.bit_length()))
    print(f"wrote {output} ({os.path.getsize(output)} bytes)")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        print("usage: make_iso.py OUTPUT NAME=PATH ...", file=sys.stderr)
        sys.exit(1)
    pairs = []
    for argument in sys.argv[2:]:
        name, path = argument.split("=", 1)
        pairs.append((name, path))
    build(sys.argv[1], pairs)
