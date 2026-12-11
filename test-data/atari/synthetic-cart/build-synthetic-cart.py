#!/usr/bin/env python3
"""Build a synthetic, fully-free Atari 7800 cartridge that proves the machine boots.

The 7800 declares no firmware: a cartridge is all it needs. So "does it
boot" can be answered with no commercial ROM, given a cartridge the project
is free to ship.

Companion to `test-data/sega/synthetic-cart/` and
`test-data/nintendo/synthetic-cart/`.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

# The 7800 pads anything up to 16 KB and maps it flat at $C000.
ROM_SIZE_7800 = 16 * 1024
ORIGIN_7800 = 0xC000

# MARIA's BACKGRND register. It shares the TIA's colour encoding and the
# same palette indexed by value >> 1.
BACKGRND = 0x20

# TIA colour registers hold (hue << 4) | luminance, and the palette is
# indexed by the value >> 1. $1C selects NTSC entry $0E — a bright shade
# nothing near black could be confused with. The TIA powers up at zero.
COLUBK_VALUE = 0x1C
EXPECTED_ARGB = 0xFFD4D478


def program_7800() -> bytes:
    """6502: write MARIA's background colour and spin.

    No display list. With DMA off — the power-on state — MARIA fills every
    line with BACKGRND, so the background register alone is a complete
    picture. A display list would test the DMA engine, which is a
    different claim from "this machine starts".
    """
    code = bytearray()
    code += bytes([0x78])  # sei
    code += bytes([0xD8])  # cld
    code += bytes([0xA2, 0xFF])  # ldx #$FF
    code += bytes([0x9A])  # txs
    code += bytes([0xA9, COLUBK_VALUE])  # lda #$1C
    code += bytes([0x85, BACKGRND])  # sta BACKGRND
    loop = ORIGIN_7800 + len(code)
    code += bytes([0x4C, loop & 0xFF, loop >> 8])  # jmp loop
    return bytes(code)


def build_7800() -> bytes:
    rom = bytearray(b"\xFF" * ROM_SIZE_7800)
    code = program_7800()
    rom[0 : len(code)] = code
    rom[0x3FFA:0x3FFC] = ORIGIN_7800.to_bytes(2, "little")
    rom[0x3FFC:0x3FFE] = ORIGIN_7800.to_bytes(2, "little")
    rom[0x3FFE:0x4000] = ORIGIN_7800.to_bytes(2, "little")
    return bytes(rom)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", type=Path, default=Path(__file__).parent)
    parser.add_argument(
        "--check",
        action="store_true",
        help="rebuild and compare instead of writing",
    )
    args = parser.parse_args()

    images = (("atari-7800.a78", build_7800()),)
    drifted = []
    for name, image in images:
        path = args.out_dir / name
        if args.check:
            if (path.read_bytes() if path.exists() else b"") != image:
                drifted.append(name)
        else:
            path.write_bytes(image)
            print(f"wrote {path} ({len(image)} bytes)")

    if drifted:
        print(f"cartridges have drifted: {', '.join(drifted)}", file=sys.stderr)
        print("Run `python3 build-synthetic-cart.py` and commit.", file=sys.stderr)
        return 1
    if args.check:
        print(f"cartridges are current ({len(images)})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
