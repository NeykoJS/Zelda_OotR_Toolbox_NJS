"""Draw the gold textures of unchecked pots, crates, bushes… (assets/source_textures).

Original pictures, computed from noise only: nothing is read from the game. Each one is a
plain gold material without any drawing tied to the shape of a model, because the player's
own game keeps the shapes. The size, format and block layout of each file stay fixed: the
existing .bntx is used as a container, its pixels are entirely replaced.

    pip install numpy pillow zstandard astc-encoder-py texture2ddecoder
    python tools/source_textures/make_gold_textures.py [preview.png]
"""
import io
import struct
import sys
from pathlib import Path

import astc_encoder as astc
import numpy as np
import texture2ddecoder
import zstandard
from PIL import Image

FOLDER = Path(__file__).resolve().parents[2] / 'assets' / 'source_textures'
FORMATS = {0x1A: (4, 4, 8), 0x31: (6, 6, 16), 0x33: (8, 6, 16), 0x34: (8, 8, 16), 0x38: (10, 10, 16)}
DARK, MID, LIGHT = (122, 74, 8), (226, 158, 26), (255, 224, 112)
HONEY = (96, 48, 6), (214, 128, 18), (255, 206, 92)


def noise(w, h, cells_x, cells_y, seed):
    """Smooth noise in 0..1 that tiles."""
    grid = np.random.default_rng(seed).integers(0, 256, (cells_y, cells_x), dtype=np.uint8)
    grid = np.pad(grid, 2, mode='wrap')
    big = Image.fromarray(grid).resize((w * (cells_x + 4) // cells_x, h * (cells_y + 4) // cells_y), Image.BICUBIC)
    left, top = 2 * w // cells_x, 2 * h // cells_y
    return np.asarray(big.crop((left, top, left + w, top + h)), dtype=np.float32) / 255


def layers(w, h, scales, seed):
    total = sum(weight for *_, weight in scales)
    return sum(noise(w, h, cx, cy, seed + i) * weight for i, (cx, cy, weight) in enumerate(scales)) / total


def cracks(field, width):
    """Thin dark veins where the noise crosses its middle."""
    return np.clip(np.abs(field - 0.5) / width, 0, 1)


def paint(level, palette=(DARK, MID, LIGHT)):
    level = np.clip(level, 0, 1)[..., None]
    dark, mid, light = (np.array(c, dtype=np.float32) for c in palette)
    low = dark + (mid - dark) * np.clip(level * 2, 0, 1)
    out = low + (light - mid) * np.clip(level * 2 - 1, 0, 1)
    return np.dstack([out, np.full(level.shape[:2], 255)]).round().astype(np.uint8)


def draw(name, w, h):
    if 'pot' in name:  # beaten metal
        return paint(0.28 + 0.5 * layers(w, h, [(5, 5, 2), (22, 22, 2), (70, 70, 1)], 10))
    if 'crate' in name:  # brushed metal
        return paint(0.05 + 0.85 * layers(w, h, [(3, 40, 2), (6, 130, 2), (4, 4, 1)], 20))
    if 'rock' in name:  # gold ore
        body = layers(w, h, [(6, 6, 3), (18, 18, 2), (60, 60, 1)], 30)
        return paint((0.1 + 0.75 * body) * (0.35 + 0.65 * cracks(noise(w, h, 7, 7, 39), 0.06)))
    if 'trunk' in name:  # bark
        body = layers(w, h, [(40, 6, 3), (90, 14, 2), (5, 5, 1)], 40)
        return paint((0.05 + 0.85 * body) * (0.45 + 0.55 * cracks(noise(w, h, 34, 5, 49), 0.1)))
    if 'beehive' in name:
        return paint(0.12 + 0.75 * layers(w, h, [(4, 14, 2), (10, 46, 2), (50, 50, 1)], 50), HONEY)
    return paint(0.35 + 0.5 * layers(w, h, [(30, 6, 2), (80, 14, 1), (5, 5, 1)], 60))  # leaves


def encode(rgba, fmt):
    h, w = rgba.shape[:2]
    bw, bh, _ = FORMATS[fmt]
    if fmt == 0x1A:
        file = io.BytesIO()
        padded = np.pad(rgba, ((0, -h % 4), (0, -w % 4), (0, 0)), mode='edge')
        Image.fromarray(padded).convert('RGB').save(file, 'DDS', pixel_format='DXT1')
        return file.getvalue()[128:]
    config = astc.ASTCConfig(astc.ASTCProfile.LDR_SRGB, bw, bh, 1, 60)
    image = astc.ASTCImage(astc.ASTCType.U8, w, h, 1, rgba.tobytes())
    return astc.ASTCContext(config).compress(image, astc.ASTCSwizzle.from_str('RGBA'))


def addresses(wb, hb, size, gob_h):
    """Place of each block in the console's block-linear layout."""
    y, x = np.mgrid[0:hb, 0:wb]
    bx = x * size
    gobs = -(-wb * size // 64)
    return ((y // (8 * gob_h)) * 512 * gob_h * gobs + (y % (8 * gob_h)) // 8 * 512 + bx // 64 * 512 * gob_h
            + (bx >> 5 & 1) * 256 + (y >> 2 & 1) * 128 + (bx >> 4 & 1) * 64 + (y >> 1 & 1) * 32 + (y & 1) * 16 + (bx & 15))


def levels(data):
    """(offset, width, height, wb, hb, gob height) of every mip level."""
    at = data.find(b'BRTI')
    fmt = struct.unpack_from('<I', data, at + 0x1C)[0] >> 8
    w, h = struct.unpack_from('<II', data, at + 0x24)
    layout = struct.unpack_from('<I', data, at + 0x34)[0] & 7
    table = struct.unpack_from('<Q', data, at + 0x70)[0]
    bw, bh, size = FORMATS[fmt]
    for level in range(struct.unpack_from('<H', data, at + 0x16)[0]):
        lw, lh = max(1, w >> level), max(1, h >> level)
        wb, hb, gob_h = -(-lw // bw), -(-lh // bh), 1 << layout
        while gob_h > 1 and hb <= 4 * gob_h:
            gob_h //= 2
        yield fmt, struct.unpack_from('<Q', data, table + 8 * level)[0], lw, lh, wb, hb, size, gob_h


def rebuild(name, data):
    out, picture = bytearray(data), None
    for fmt, offset, w, h, wb, hb, size, gob_h in levels(data):
        if picture is None:
            picture = draw(name, w, h)
            end = data.find(b'_RLT', offset)
            out[offset:end] = bytes(end - offset)
        rgba = np.asarray(Image.fromarray(picture).resize((w, h), Image.BOX))
        blocks = np.frombuffer(encode(rgba, fmt), dtype=np.uint8).reshape(-1, size)[:wb * hb]
        where = addresses(wb, hb, size, gob_h).reshape(-1, 1) + np.arange(size) + offset
        array = np.frombuffer(out, dtype=np.uint8)
        array[where] = blocks
    return bytes(out)


def decode(data, level=0):
    fmt, offset, w, h, wb, hb, size, gob_h = list(levels(data))[level]
    where = addresses(wb, hb, size, gob_h).reshape(-1, 1) + np.arange(size) + offset
    raw = np.frombuffer(data, dtype=np.uint8)[where].tobytes()
    px = texture2ddecoder.decode_bc1(raw, w, h) if fmt == 0x1A else texture2ddecoder.decode_astc(raw, w, h, *FORMATS[fmt][:2])
    return Image.frombytes('RGBA', (w, h), px, 'raw', 'BGRA').convert('RGB')


def main():
    files = sorted(FOLDER.glob('*.bntx.zstd'))
    sheet = Image.new('RGB', (260 * len(files), 390))
    for i, file in enumerate(files):
        data = zstandard.ZstdDecompressor().decompressobj().decompress(file.read_bytes())
        made = rebuild(file.name, data)
        assert len(made) == len(data)
        file.write_bytes(zstandard.ZstdCompressor(level=19).compress(made))
        sheet.paste(decode(made).resize((256, 256)), (260 * i, 0))
        sheet.paste(decode(made, 2).resize((128, 128)), (260 * i, 260))
    if len(sys.argv) > 1:
        sheet.save(sys.argv[1])


if __name__ == '__main__':
    main()
