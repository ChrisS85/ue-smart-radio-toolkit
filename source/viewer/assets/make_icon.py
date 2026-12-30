# make_icon.py - draws the icon of Radio Viewer, the front of the radio in few parts: icon.png for the window, icon.ico, and icon.res, the same for the exe file (build.rs hands it to the linker)
"""Usage: python source\\viewer\\assets\\make_icon.py"""
import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
S = 2048 / 690                      # points of the drawing for one of src\front.rs; made small at the end


def mix(a, b, part):
    return tuple(round(x + (y - x) * part) for x, y in zip(a, b)) + (255,)


def gradient(size, colors):
    """From the top to the bottom through the colors."""
    out = Image.new("RGBA", (1, 256))
    for y in range(256):
        at = y / 255 * (len(colors) - 1)
        i = min(int(at), len(colors) - 2)
        out.putpixel((0, y), mix(colors[i], colors[i + 1], at - i))
    return out.resize(size)


def draw(small):
    image = Image.new("RGBA", (2048, 2048), (0, 0, 0, 0))
    left = 1024 - 280 * S

    def box(x, y, w, h):
        return [round(v) for v in (left + x * S, y * S, left + (x + w) * S, (y + h) * S)]

    def filled(place, radius, colors):
        size = (place[2] - place[0], place[3] - place[1])
        mask = Image.new("L", size, 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, size[0] - 1, size[1] - 1], round(radius * S), fill=255)
        image.paste(gradient(size, colors), place[:2], mask)

    filled(box(0, 0, 560, 690), 60, [(74, 82, 81), (24, 28, 28), (16, 19, 19)])
    # the parts are larger than on the radio, so that they are seen in the smallest icons
    filled(box(60, 50, 440, 320), 10, [(24, 190, 184), (12, 130, 128), (2, 40, 40)])
    if not small:
        for i in range(4):
            filled(box(90, 84 + 64 * i, 200 if i else 260, 26), 8, [(235, 240, 240), (225, 232, 232)])
    d = 250 if small else 230
    filled(box(280 - d / 2, 532 - d / 2, d, d), d / 2, [(150, 158, 160), (84, 92, 94)])
    if not small:
        filled(box(280 - 92, 532 - 92, 184, 184), 92, [(110, 118, 120), (62, 68, 70)])
        for x in (52, 440):
            filled(box(x, 440, 68, 68), 34, [(120, 128, 130), (70, 76, 78)])
            filled(box(x, 570, 68, 68), 34, [(120, 128, 130), (70, 76, 78)])
    return image


def bitmap(img):
    """A small size as a 32-bit bitmap (every Windows shows it), without the file header."""
    w, h = img.size
    px = img.load()
    rows = b"".join(struct.pack("4B", px[x, y][2], px[x, y][1], px[x, y][0], px[x, y][3]) for y in range(h - 1, -1, -1) for x in range(w))
    mask = b"\0" * (((w + 31) // 32) * 4 * h)
    return struct.pack("<IiiHHIIiiII", 40, w, h * 2, 1, 32, 0, len(rows) + len(mask), 0, 0, 0, 0) + rows + mask


def png(img):
    out = io.BytesIO()
    img.save(out, "PNG", optimize=True)
    return out.getvalue()


def resource(kind, name, data, flags):
    """One entry of a .res file: type and name as numbers, US English, padded to four bytes."""
    head = struct.pack("<II", len(data), 32) + struct.pack("<HHHH", 0xFFFF, kind, 0xFFFF, name) + struct.pack("<IHHII", 0, flags, 0x409, 0, 0)
    return head + data + b"\0" * (-len(data) % 4)


sized = {s: draw(s <= 32).resize((s, s), Image.LANCZOS) for s in SIZES}
sized[256].save(HERE / "icon.png", optimize=True)
images = [(s, png(i) if s == 256 else bitmap(i)) for s, i in sized.items()]
place, table = 6 + 16 * len(images), b""
for s, data in images:
    table += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), place)
    place += len(data)
(HERE / "icon.ico").write_bytes(struct.pack("<HHH", 0, 1, len(images)) + table + b"".join(d for _, d in images))
group = struct.pack("<HHH", 0, 1, len(images)) + b"".join(struct.pack("<BBBBHHIH", s % 256, s % 256, 0, 0, 1, 32, len(d), n) for n, (s, d) in enumerate(images, 1))
res = struct.pack("<IIHHHHIHHII", 0, 32, 0xFFFF, 0, 0xFFFF, 0, 0, 0, 0, 0, 0)
res += b"".join(resource(3, n, d, 0x1010) for n, (_, d) in enumerate(images, 1)) + resource(14, 1, group, 0x1030)
(HERE / "icon.res").write_bytes(res)
print("made icon.png, icon.ico and icon.res:", ", ".join(str(s) for s in SIZES))
