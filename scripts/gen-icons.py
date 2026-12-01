"""Generate the Obsidian Manager app icon source and the tray state icons.

Mark: three stacked layers (vaults kept in sync) on a teal tile — original, nothing borrowed
from Obsidian's logo. Matches the approved AppIcon mockup.

Run: python3 scripts/gen-icons.py && npx tauri icon src-tauri/icons/app-icon.png
"""
from PIL import Image, ImageDraw

OUT = "src-tauri/icons"
TEAL = (15, 118, 110, 255)
WHITE = (255, 255, 255, 255)
BLACK = (0, 0, 0, 255)

# The mark in a 24-unit box (same geometry as the mockup's SVG).
TOP = [(3, 7.5), (12, 3), (21, 7.5), (12, 12), (3, 7.5)]
MID = [(3, 12), (12, 16.5), (21, 12)]
LOW = [(3, 16.5), (12, 21), (21, 16.5)]


def layers(draw, ox, oy, scale, width, color):
    for path in (TOP, MID, LOW):
        pts = [(ox + x * scale, oy + y * scale) for x, y in path]
        draw.line(pts, fill=color, width=round(width), joint="curve")
        r = width / 2
        for x, y in pts:  # round caps and joins
            draw.ellipse([x - r, y - r, x + r, y + r], fill=color)


def app_icon():
    ss = 4  # supersampling for smooth edges
    size = 1024 * ss
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    pad = 40 * ss
    d.rounded_rectangle([pad, pad, size - pad, size - pad], radius=230 * ss, fill=TEAL)
    mark = 600 * ss  # 150/256 of the tile, as in the mockup
    o = (size - mark) / 2
    layers(d, o, o, mark / 24, 1.6 * mark / 24, WHITE)
    im.resize((1024, 1024), Image.LANCZOS).save(f"{OUT}/app-icon.png")


def tray(name, dot, template):
    ss = 8
    size = 64 * ss
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    color = BLACK if template else TEAL
    s = size / 24
    layers(d, 0, 0, s, 2.4 * s, color)
    if dot is not None:
        c0, c1 = 34 * ss, 64 * ss
        if template:
            # Monochrome badge: cut a ring, then a filled dot.
            d.ellipse([c0, c0, c1, c1], fill=(0, 0, 0, 0))
            d.ellipse([39 * ss, 39 * ss, 59 * ss, 59 * ss], fill=BLACK)
        else:
            d.ellipse([c0, c0, c1, c1], fill=WHITE)
            d.ellipse([38 * ss, 38 * ss, 60 * ss, 60 * ss], fill=dot)
    suffix = "-template" if template else ""
    im.resize((64, 64), Image.LANCZOS).save(f"{OUT}/tray-{name}{suffix}.png")


app_icon()
STATES = {
    "ok": None,
    "syncing": (59, 130, 246, 255),
    "warning": (245, 158, 11, 255),
    "error": (220, 38, 38, 255),
}
for n, c in STATES.items():
    tray(n, c, False)
    tray(n, c, True)
