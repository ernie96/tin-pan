"""
Draws Tin Pan's icon and writes it in each system's format:

    python -I v2/packaging/icon/make-icons.py

Run it again after changing the drawing here. The results are kept in the repository, so a build needs neither Python
nor Pillow. The Android icon (android/app/src/main/res/drawable/ic_launcher_foreground.xml) and the Linux one
(packaging/linux/tinpan.svg) are vector files with the same shapes, changed by hand.
"""
import json
import os

from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
V2 = os.path.dirname(os.path.dirname(HERE))
TOP, BOTTOM = (0x2A, 0x7F, 0x86), (0x17, 0x4C, 0x51)
RIM, NOTE = (0xF2, 0xC1, 0x4E), (0xFF, 0xFF, 0xFF)
# Drawn this many times larger, then made smaller, for smooth edges.
FINER = 8
# The drawing's own units: a square this wide.
UNITS = 108


def background(size, square):
    """The teal square, darker towards the bottom, with round corners unless the system rounds them itself."""
    shade = Image.new('RGB', (1, size))
    for y in range(size):
        part = y / max(1, size - 1)
        shade.putpixel((0, y), tuple(round(a + (b - a) * part) for a, b in zip(TOP, BOTTOM)))
    image = shade.resize((size, size)).convert('RGBA')
    if not square:
        mask = Image.new('L', (size, size), 0)
        ImageDraw.Draw(mask).rounded_rectangle((0, 0, size - 1, size - 1), radius=size * 0.21, fill=255)
        image.putalpha(mask)
    return image


def note(draw, scale, middle, larger):
    """Two joined notes, `larger` times the size they have in the Android icon."""
    # The middle of the notes in the Android icon.
    across, down = 55, 52.5

    def at(x, y):
        return (middle + (x - across) * larger) * scale, (middle + (y - down) * larger) * scale

    draw.polygon([at(46, 34), at(74, 28), at(74, 64), at(68, 64), at(68, 40), at(52, 43.4), at(52, 70), at(46, 70)], fill=NOTE)
    for x, y in ((66, 64), (44, 70)):
        draw.ellipse((*at(x - 8, y - 7), *at(x + 8, y + 7)), fill=NOTE)


def icon(size, square=False, margin=0.0):
    """The icon at this size in pixels. Small ones leave out the pan's rim, which would only blur the notes."""
    inside = round(size * (1 - 2 * margin))
    large = inside * FINER
    image = background(large, square)
    draw = ImageDraw.Draw(image)
    scale = large / UNITS
    if size >= 40:
        reach, thick = 43, 5
        middle = UNITS / 2
        draw.ellipse([(middle - reach) * scale] * 2 + [(middle + reach) * scale] * 2, outline=RIM, width=round(thick * scale))
        note(draw, scale, middle, 1.08)
    else:
        note(draw, scale, UNITS / 2, 1.65)
    image = image.resize((inside, inside), Image.LANCZOS)
    if inside == size:
        return image
    whole = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    whole.paste(image, ((size - inside) // 2,) * 2)
    return whole


def main():
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    images = [icon(size) for size in sizes]
    images[-1].save(os.path.join(HERE, 'tinpan.ico'), sizes=[(size, size) for size in sizes], append_images=images[:-1])
    # The window's icon on Linux: nothing but the pixels, red, green, blue and opacity, 64 across.
    with open(os.path.join(HERE, 'tinpan-64.rgba'), 'wb') as file:
        file.write(icon(64).tobytes())
    # macOS leaves room around the shape for its shadow, as the icons beside it do.
    mac = [icon(size, margin=0.098) for size in (16, 32, 64, 128, 256, 512, 1024)]
    mac[-1].save(os.path.join(HERE, 'tinpan.icns'), append_images=mac[:-1])
    # The iPhone rounds the corners itself, and takes no transparency.
    catalog = os.path.join(V2, 'ios', 'TinPan', 'Assets.xcassets')
    appicon = os.path.join(catalog, 'AppIcon.appiconset')
    os.makedirs(appicon, exist_ok=True)
    icon(1024, square=True).convert('RGB').save(os.path.join(appicon, 'icon-1024.png'), optimize=True)
    info = {'author': 'xcode', 'version': 1}
    entry = {'filename': 'icon-1024.png', 'idiom': 'universal', 'platform': 'ios', 'size': '1024x1024'}
    for folder, contents in ((catalog, {'info': info}), (appicon, {'images': [entry], 'info': info})):
        with open(os.path.join(folder, 'Contents.json'), 'w', encoding='utf-8', newline='\n') as file:
            json.dump(contents, file, indent=2)
            file.write('\n')


if __name__ == '__main__':
    main()
