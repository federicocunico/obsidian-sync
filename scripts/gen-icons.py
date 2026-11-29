"""Generate the placeholder app icon source and the tray state icons.

Run: python3 scripts/gen-icons.py && npx tauri icon src-tauri/icons/app-icon.png
"""
from PIL import Image, ImageDraw

OUT = "src-tauri/icons"
PURPLE = (124, 58, 237, 255)


def gem(draw, box, fill):
    x0, y0, x1, y1 = box
    cx = (x0 + x1) / 2
    draw.polygon([(cx, y0), (x1, y0 + (y1 - y0) * 0.38), (cx + (x1 - cx) * 0.55, y1),
                  (x0 + (cx - x0) * 0.45, y1), (x0, y0 + (y1 - y0) * 0.38)], fill=fill)


def app_icon():
    size = 1024
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([40, 40, size - 40, size - 40], radius=200, fill=(30, 27, 46, 255))
    gem(d, (262, 190, 762, 834), PURPLE)
    # sync arrows hint
    d.arc([180, 180, 844, 844], start=200, end=320, fill=(255, 255, 255, 255), width=40)
    d.arc([180, 180, 844, 844], start=20, end=140, fill=(255, 255, 255, 255), width=40)
    im.save(f"{OUT}/app-icon.png")


def tray(name, dot, template):
    size = 64
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    color = (0, 0, 0, 255) if template else PURPLE
    gem(d, (10, 4, 54, 60), color)
    if dot is not None:
        # badge: on template icons we cut a hole + small mark so it stays monochrome
        if template:
            d.ellipse([34, 34, 64, 64], fill=(0, 0, 0, 0))
            d.ellipse([39, 39, 59, 59], fill=(0, 0, 0, 255))
        else:
            d.ellipse([34, 34, 64, 64], fill=(255, 255, 255, 255))
            d.ellipse([38, 38, 60, 60], fill=dot)
    suffix = "-template" if template else ""
    im.save(f"{OUT}/tray-{name}{suffix}.png")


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
