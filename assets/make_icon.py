#!/usr/bin/env python3
"""Draws the factory tester icon (no dependencies): a keycap with a green
check mark on a dark tile. Writes icon.png (256 px) and icon.ico (16-256 px).

    python3 factory-tester/assets/make_icon.py
"""
import math, os, struct, zlib

DARK = (40, 44, 52)
CAP_TOP = (246, 247, 249)
CAP_SIDE = (196, 200, 208)
GREEN = (52, 168, 83)
SS = 4  # supersampling per axis


def rrect(px, py, x0, y0, x1, y1, r):
    """Signed distance to a rounded rectangle (negative inside)."""
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r
    dx, dy = abs(px - cx) - hx, abs(py - cy) - hy
    out = math.hypot(max(dx, 0), max(dy, 0))
    return out + min(max(dx, dy), 0) - r


def seg(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    t = max(0, min(1, ((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - ax - t * vx, py - ay - t * vy)


def shade(u, v, small):
    """Colour (r,g,b,a) at unit coordinates u, v in [0,1]."""
    if rrect(u, v, 0.02, 0.02, 0.98, 0.98, 0.20) > 0:
        return (0, 0, 0, 0)
    col = DARK
    # keycap: side (lip) then top face, offset up
    if rrect(u, v, 0.16, 0.18, 0.84, 0.86, 0.12) <= 0:
        col = CAP_SIDE
    top = (0.16, 0.14, 0.84, 0.76) if not small else (0.16, 0.14, 0.84, 0.80)
    if rrect(u, v, *top, 0.11) <= 0:
        col = CAP_TOP
    # check mark
    w = 0.075 if not small else 0.10
    d = min(seg(u, v, 0.31, 0.46, 0.45, 0.60), seg(u, v, 0.45, 0.60, 0.70, 0.33))
    if d <= w:
        col = GREEN
    return col + (255,)


def render(n):
    small = n <= 24
    rows = []
    for y in range(n):
        row = bytearray([0])
        for x in range(n):
            acc = [0, 0, 0, 0]
            for sy in range(SS):
                for sx in range(SS):
                    r, g, b, a = shade((x + (sx + 0.5) / SS) / n, (y + (sy + 0.5) / SS) / n, small)
                    acc[0] += r * a; acc[1] += g * a; acc[2] += b * a; acc[3] += a
            a = acc[3]
            row += bytes([round(acc[0] / a), round(acc[1] / a), round(acc[2] / a), round(a / SS / SS)] if a else [0, 0, 0, 0])
        rows.append(bytes(row))
    raw = b"".join(rows)
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


here = os.path.dirname(os.path.abspath(__file__))
sizes = [16, 24, 32, 48, 64, 128, 256]
pngs = {n: render(n) for n in sizes}
open(os.path.join(here, "icon.png"), "wb").write(pngs[256])
# ICO with PNG-compressed entries (Windows Vista and later)
head = struct.pack("<HHH", 0, 1, len(sizes))
off = 6 + 16 * len(sizes)
dirs, data = b"", b""
for n in sizes:
    p = pngs[n]
    dirs += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), off + len(data))
    data += p
open(os.path.join(here, "icon.ico"), "wb").write(head + dirs + data)
print("wrote icon.png, icon.ico")
