#!/usr/bin/env python3
"""Generate the crisp multi-resolution caption-assistant icon (Teams logo with bold CC).

Design: keep both purple-blue people silhouettes and blue square outer shape/gradient;
replace 'T' with large bold sans-serif 'CC' (~70% square width).
Sharpness: .ico embeds 8 native resolutions (16/20/24/32/40/48/64/256) so Windows loads
a native pixel bitmap instead of scaling one 256px image; small sizes use binary stroke
thresholding (pure white #FFFFFF strokes on smooth square gradient -> zero grey AA halo).

Outputs (committed so Rust builds do not require Python/Pillow/fonts):
  - assets/teams_256_cc.png : 256x256 RGBA master (smooth AA)
  - assets/teams.ico        : multi-resolution .ico (DIB entries + 256 PNG entry)
  - assets/teams_32.bgra    : 32x32 premultiplied BGRA fallback pixels (crisp 32 native)
"""
import io
import os
import struct
import sys
from PIL import Image, ImageChops, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'assets', 'teams_source_256.png')  # extract a local Teams 256px icon and pass its path
DST_PNG = os.path.join(ROOT, 'assets', 'teams_256_cc.png')
DST_ICO = os.path.join(ROOT, 'assets', 'teams.ico')
DST_BGRA = os.path.join(ROOT, 'assets', 'teams_32.bgra')

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
FONT_CANDIDATES = [
    '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf',
    '/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf',
    r'C:\Windows\Fonts\arialbd.ttf',
    r'C:\Windows\Fonts\segoeuib.ttf',
]
S = 8


def pick_font():
    for p in FONT_CANDIDATES:
        if os.path.exists(p):
            return p
    raise FileNotFoundError('No bold sans-serif font found')


def solve_plane(pts, ci):
    M = [[0.0] * 3 for _ in range(3)]
    v = [0.0] * 3
    for x, y, r, g, b in pts:
        ch = (r, g, b)[ci]
        row = [float(x), float(y), 1.0]
        for i in range(3):
            for j in range(3):
                M[i][j] += row[i] * row[j]
            v[i] += row[i] * ch
    for i in range(3):
        piv = M[i][i]
        for k in range(i, 3):
            M[i][k] /= piv
        v[i] /= piv
        for r in range(3):
            if r != i:
                f = M[r][i]
                for k in range(i, 3):
                    M[r][k] -= f * M[i][k]
                v[r] -= f * v[i]
    return v


def dib_ico_entry(img):
    """Encode RGBA square image as BMP-DIB ICON entry (bottom-up BGRA + 1bpp AND mask)."""
    n = img.size[0]
    assert img.size == (n, n) and n < 256
    px = img.load()
    and_stride = ((n + 31) // 32) * 4
    xor = bytearray()
    for y in range(n - 1, -1, -1):
        for x in range(n):
            r, g, b, a = px[x, y]
            xor.extend((b, g, r, a))
    andb = bytearray()
    for y in range(n - 1, -1, -1):
        row = bytearray(and_stride)
        for x in range(n):
            if px[x, y][3] == 0:
                row[x // 8] |= 1 << (7 - (x % 8))
        andb.extend(row)
    bi_size_image = len(xor) + len(andb)
    hdr = struct.pack('<IiiHHIIiiII', 40, n, n * 2, 1, 32, 0, bi_size_image, 0, 0, 0, 0)
    return hdr + bytes(xor) + bytes(andb)


def main():
    im = Image.open(SRC).convert('RGBA')
    assert im.size == (256, 256)

    x_left = next(x for x in range(0, 120) if im.getpixel((x, 170))[3] > 250)
    x_right = 102.0
    y_top = next(y for y in range(90, 170) if im.getpixel((x_left + 20, y))[3] > 250 and im.getpixel((x_left + 20, y))[0] < 200)
    y_bot = next(y for y in range(250, 160, -1) if im.getpixel((x_left + 20, y))[3] > 250 and im.getpixel((x_left + 20, y))[0] < 200)
    sq_cx, sq_cy = (x_left + x_right) / 2.0, (y_top + y_bot) / 2.0

    pts = []
    for y in range(int(y_top) + 8, int(y_bot) - 8):
        for x in range(x_left + 8, int(x_right) - 8):
            p = im.getpixel((x, y))
            if not (p[0] > 200 and p[1] > 200 and p[2] > 215):
                pts.append((x, y, p[0], p[1], p[2]))
    planes = [solve_plane(pts, ci) for ci in range(3)]

    bg_clean = im.copy()
    bop = bg_clean.load()
    for y in range(133, 211):
        for x in range(22, 81):
            bop[x, y] = tuple(round(max(0, min(255, planes[c][0] * x + planes[c][1] * y + planes[c][2]))) for c in range(3)) + (255,)

    c_w, c_h, gap = 32.0, 54.0, 8.0
    font = ImageFont.truetype(pick_font(), 120)
    tmp = Image.new('L', (300 * S, 300 * S), 0)
    td = ImageDraw.Draw(tmp)
    bb = td.textbbox((0, 0), 'C', font=font)
    td.text((-bb[0] + 10, -bb[1] + 10), 'C', font=font, fill=255)
    g = tmp.crop(tmp.getbbox()).resize((round(c_w * S), round(c_h * S)), Image.Resampling.LANCZOS)
    M256 = Image.new('L', (256 * S, 256 * S), 0)
    tw = c_w * 2 + gap
    xl = sq_cx - tw / 2.0
    for ox in (xl, xl + c_w + gap):
        layer = Image.new('L', M256.size, 0)
        layer.paste(g, (round(ox * S), round((sq_cy - c_h / 2.0) * S)))
        M256 = ImageChops.lighter(M256, layer)

    def render_at(size):
        bg = bg_clean.resize((size, size), Image.Resampling.LANCZOS)
        if size == 256:
            ms = M256.resize((256, 256), Image.Resampling.LANCZOS)
        else:
            cov = M256.resize((size, size), Image.Resampling.BOX)
            if size <= 32:
                ms = cov.point(lambda v: 255 if v >= 95 else 0, mode='L')
            elif size == 40:
                ms = cov.point(lambda v: 255 if v >= 100 else 0, mode='L')
            else:
                ms = cov
        out = bg.copy()
        out.paste((255, 255, 255, 255), (0, 0), ms)
        return out

    rendered = {sz: render_at(sz) for sz in SIZES}
    rendered[256].save(DST_PNG)

    entries = []
    blobs = []
    offset = 6 + 16 * len(SIZES)
    for sz in SIZES:
        if sz == 256:
            buf = io.BytesIO()
            rendered[sz].save(buf, format='PNG')
            data = buf.getvalue()
        else:
            data = dib_ico_entry(rendered[sz])
        entries.append(struct.pack('<BBBBHHII', sz if sz < 256 else 0, sz if sz < 256 else 0, 0, 0, 1, 32, len(data), offset))
        blobs.append(data)
        offset += len(data)
    with open(DST_ICO, 'wb') as f:
        f.write(struct.pack('<HHH', 0, 1, len(SIZES)))
        f.write(b''.join(entries))
        f.write(b''.join(blobs))

    b32 = rendered[32]
    raw = bytearray()
    for y in range(32):
        for x in range(32):
            r, g_, b, a = b32.getpixel((x, y))
            raw.extend(((b * a + 127) // 255, (g_ * a + 127) // 255, (r * a + 127) // 255, a))
    with open(DST_BGRA, 'wb') as f:
        f.write(raw)

    mid_grey = 0
    for yy in range(17, 26):
        for xx in range(1, 11):
            r, g_, b, _ = b32.getpixel((xx, yy))
            l = (r + g_ + b) / 3.0
            if 150 < l < 230:
                mid_grey += 1
    px32 = b32.load()
    print('ICO entries:', SIZES, 'ico bytes=', os.path.getsize(DST_ICO), 'mid_grey_in_CC_band=', mid_grey)
    print('32x32 row y=21 luma x=0..12:', [(x, round(sum(px32[x, 21][:3]) / 3.0)) for x in range(13)])


if __name__ == '__main__':
    main()
