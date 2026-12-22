"""Draw the title screen badge of Archipelago seeds (``assets/title_badge_ap.rgba.zlib``).

Run once by hand (needs Pillow and TeX Gyre Pagella Bold, a free Palatino: Debian/Ubuntu
package fonts-texgyre); the Toolbox only reads the result: width and height as u16, then
the RGBA pixels, zlib-compressed. Same look and same size as the RANDOMIZER badge
(708x72): both cover the same blocks of the logo, whose original bytes are checked.

    python tools/title_badge/make_archipelago_badge.py [preview.png]
"""
import struct
import sys
import zlib
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

FONT = '/usr/share/texmf/fonts/opentype/public/tex-gyre/texgyrepagella-bold.otf'
WORD = 'ARCHIPELAGO'
SIZE, TRACKING = 62, 7
LOGO, GAP = 58, 14
WIDTH, HEIGHT = 708, 72
ASSETS = Path(__file__).resolve().parents[2] / 'assets'
OUT = ASSETS / 'title_badge_ap.rgba.zlib'
GOLD_TOP, GOLD_BOTTOM = (255, 232, 140), (196, 132, 30)
OUTLINE = (40, 22, 4)


def text_mask():
    font = ImageFont.truetype(FONT, SIZE)
    boxes = [font.getbbox(c) for c in WORD]
    width = sum(b[2] - b[0] for b in boxes) + TRACKING * (len(WORD) - 1)
    mask = Image.new('L', (width + 4, sum(font.getmetrics())), 0)
    draw = ImageDraw.Draw(mask)
    x = 0
    for c, b in zip(WORD, boxes):
        draw.text((x - b[0], 0), c, font=font, fill=255)
        x += b[2] - b[0] + TRACKING
    return mask.crop(mask.getbbox())


def badge():
    text = text_mask()
    logo = Image.open(ASSETS / 'ap_logo.png').convert('RGBA')
    logo = logo.crop(logo.getchannel('A').getbbox())
    logo = logo.resize((LOGO, round(LOGO * logo.height / logo.width)), Image.LANCZOS)
    left = (WIDTH - (2 * logo.width + 2 * GAP + text.width)) // 2
    top_text, top_logo = (HEIGHT - text.height) // 2, (HEIGHT - logo.height) // 2
    assert left >= 6 and top_logo >= 4
    letters = Image.new('L', (WIDTH, HEIGHT), 0)
    letters.paste(text, (left + logo.width + GAP, top_text))
    logos = Image.new('RGBA', (WIDTH, HEIGHT), (0, 0, 0, 0))
    for x in (left, left + logo.width + 2 * GAP + text.width):
        logos.paste(logo, (x, top_logo))
    gradient = Image.new('RGB', (1, HEIGHT))
    for y in range(HEIGHT):
        t = min(max((y - top_text) / text.height, 0), 1)
        gradient.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(GOLD_TOP, GOLD_BOTTOM)))
    outline = ImageChops.lighter(letters, logos.getchannel('A')).filter(ImageFilter.MaxFilter(5))
    shadow = ImageChops.offset(outline.filter(ImageFilter.GaussianBlur(3)).point(lambda v: v * 0.7), 2, 3)
    image = Image.new('RGBA', (WIDTH, HEIGHT), OUTLINE + (0,))
    image.putalpha(ImageChops.lighter(outline, shadow))
    image.paste(gradient.resize((WIDTH, HEIGHT)), (0, 0), letters)
    image.alpha_composite(logos)
    return image


def main(argv):
    image = badge()
    OUT.write_bytes(zlib.compress(struct.pack('<HH', *image.size) + image.tobytes(), 9))
    print(OUT, image.size)
    if argv:
        preview = Image.new('RGBA', image.size, (40, 60, 120, 255))
        preview.alpha_composite(image)
        preview.save(argv[0])


if __name__ == '__main__':
    main(sys.argv[1:])
