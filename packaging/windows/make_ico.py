#!/usr/bin/env python3
"""Fabrique un .ico (PNG intégrés) à partir de PNG : make_ico.py sortie.ico a.png b.png …"""
import struct
import sys

out, pngs = sys.argv[1], sys.argv[2:]
datas = [open(p, "rb").read() for p in pngs]
header = struct.pack("<HHH", 0, 1, len(datas))
offset = 6 + 16 * len(datas)
entries = b""
for d in datas:
    w, h = struct.unpack(">II", d[16:24])
    entries += struct.pack("<BBBBHHII", w % 256, h % 256, 0, 0, 1, 32, len(d), offset)
    offset += len(d)
with open(out, "wb") as f:
    f.write(header + entries + b"".join(datas))
