#!/usr/bin/env python3
"""Генератор иконки PlayDeck (превью и .ico) на PIL.

Тот же знак рисуется кодом в src/icon.rs и встраивается в exe при
сборке на Windows (build.rs + winres), поэтому бинарная .ico в
репозиторий не коммитится. Этот скрипт нужен для превью/дизайна:
    python3 tools/make_icon.py            # docs/icon.png + mono + favicon + SVG
    python3 tools/make_icon.py --ico      # + assets/icon.ico

Монохромный знак (один цвет, Play и кольцо вырезаны прозрачностью)
тот же, что рисует src/icon.rs::render_mono для топбара; SVG —
текстовый близнец mono_svg из того же модуля, для README.
"""
import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SS = 4  # суперсэмплинг


def mix(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def render(size: int) -> Image.Image:
    big = size * SS
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    px = img.load()
    deep, violet, electric = (8, 12, 34), (88, 40, 168), (38, 140, 255)
    for y in range(big):
        v = y / big
        for x in range(big):
            u = x / big
            cx, cy = u - 0.5, v - 0.5
            half, radius = 0.47, 0.21
            qx, qy = abs(cx) - (half - radius), abs(cy) - (half - radius)
            sdf = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - radius
            if sdf > 0:
                continue
            t = min(1.0, u * 0.65 + (1 - v) * 0.55)
            col = mix(deep, violet, t / 0.55) if t < 0.55 else mix(
                violet, electric, (t - 0.55) / 0.45)
            glow = (1 - min(1.0, math.hypot(u - 0.82, v - 0.14) / 0.75)) ** 2 * 90
            col = (col[0] + glow * 0.55, col[1] + glow * 0.75, col[2] + glow)
            if abs(math.hypot(cx, cy) - 0.335) < 0.008:
                col = mix(col, (190, 220, 255), 0.55)
            px[x, y] = tuple(min(255, int(c)) for c in col) + (255,)
    draw = ImageDraw.Draw(img)
    # Треугольник Play со скруглёнными углами.
    tri = [(0.355 * big, 0.335 * big), (0.355 * big, 0.665 * big),
           (0.685 * big, 0.5 * big)]
    draw.polygon(tri, fill=(248, 251, 255, 255))
    draw.line(tri + [tri[0]], fill=(248, 251, 255, 255),
              width=int(0.056 * big), joint="curve")
    return img.resize((size, size), Image.LANCZOS)


def render_mono(size: int, fg=(255, 255, 255)) -> Image.Image:
    """Монохромный знак: скруглённый квадрат одного цвета,
    треугольник Play и кольцо вырезаны прозрачностью."""
    big = size * SS
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    px = img.load()
    for y in range(big):
        v = y / big
        for x in range(big):
            u = x / big
            cx, cy = u - 0.5, v - 0.5
            half, radius = 0.47, 0.21
            qx, qy = abs(cx) - (half - radius), abs(cy) - (half - radius)
            sdf = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - radius
            if sdf > 0:
                continue
            if abs(math.hypot(cx, cy) - 0.335) < 0.009:
                continue  # кольцо вырезано
            px[x, y] = fg + (255,)
    draw = ImageDraw.Draw(img)
    tri = [(0.355 * big, 0.335 * big), (0.355 * big, 0.665 * big),
           (0.685 * big, 0.5 * big)]
    draw.polygon(tri, fill=(0, 0, 0, 0))
    draw.line(tri + [tri[0]], fill=(0, 0, 0, 0),
              width=int(0.056 * big), joint="curve")
    return img.resize((size, size), Image.LANCZOS)


def mono_svg(fg: str = "#ffffff") -> str:
    """Текстовый SVG моно-знака (тот же, что icon::mono_svg):
    кольцо и Play вырезаны маской, цвет один."""
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
        '<defs><mask id="cut">'
        '<rect x="3" y="3" width="94" height="94" rx="21" fill="#fff"/>'
        '<circle cx="50" cy="50" r="33.5" fill="none" stroke="#000" '
        'stroke-width="1.8"/>'
        '<path d="M38 34 L38 66 L69 50 Z" fill="#000" stroke="#000" '
        'stroke-width="5" stroke-linejoin="round"/>'
        "</mask></defs>"
        f'<rect x="3" y="3" width="94" height="94" rx="21" fill="{fg}" '
        'mask="url(#cut)"/></svg>
'
    )


def main() -> None:
    icon = render(1024)
    docs = ROOT / "docs"
    docs.mkdir(exist_ok=True)
    out = docs / "icon.png"
    icon.save(out)
    print(f"saved {out}")
    # Монохромная версия и favicon для README.
    mono = render_mono(512)
    mono.save(docs / "icon-mono.png")
    print(f"saved {docs / 'icon-mono.png'}")
    render(64).save(docs / "favicon.png")
    print(f"saved {docs / 'favicon.png'}")
    (docs / "icon.svg").write_text(mono_svg("#4d8dff"), encoding="utf-8")
    print(f"saved {docs / 'icon.svg'}")
    if "--ico" in sys.argv:
        ico = ROOT / "assets" / "icon.ico"
        icon.save(ico, sizes=[(16, 16), (24, 24), (32, 32), (48, 48),
                              (64, 64), (128, 128), (256, 256)])
        print(f"saved {ico}")


if __name__ == "__main__":
    main()
