#!/usr/bin/env python3
"""Make tests/fonts/KantorHan*.ttf: tiny fonts for East Asian fallback tests.

Every glyph is a plain box drawn here, so nothing is taken from another font.
What matters is which characters each font has: like the fonts a real system
ships, each one covers its own language and lacks some of the others'.

Needs fontTools:

    uv run --with fonttools python3 scripts/fonts/make_east_asian_fixtures.py
"""

import os

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

OUT = os.path.join(os.path.dirname(__file__), "..", "..", "tests", "fonts")
PUNCTUATION = "、。，（）「」\u3000"
KANA = "あいうえおかのはをアイウカタテストナー"
FONTS = {
    # Has 售 and 告 but not the simplified 销 and 报, as Japanese fonts do.
    "KantorHanJa": "中文売售告日本語東京概要第章報" + KANA + PUNCTUATION,
    "KantorHanSc": "中文销售报告日本语东京概要第章" + KANA + PUNCTUATION,
    "KantorHanTc": "中文銷售報告日本語東京概要第章" + PUNCTUATION,
    "KantorHanKo": "한국어보고서中文日本" + PUNCTUATION,
    # Characters no everyday font has.
    "KantorHanRare": "龘\U00020bb7",
}


def box(width: int, height: int):
    pen = TTGlyphPen(None)
    pen.moveTo((60, 0))
    pen.lineTo((60, height))
    pen.lineTo((width - 60, height))
    pen.lineTo((width - 60, 0))
    pen.closePath()
    return pen.glyph()


def main() -> None:
    for name, chars in FONTS.items():
        cmap = {ord(c): f"u{ord(c):04X}" for c in chars}
        order = [".notdef"] + [cmap[c] for c in sorted(cmap)]
        fb = FontBuilder(1000, isTTF=True)
        fb.setupGlyphOrder(order)
        fb.setupCharacterMap(cmap)
        # Heights differ, so no two glyphs are the same shape.
        fb.setupGlyf({g: box(1000, 500 + 5 * i) for i, g in enumerate(order)})
        fb.setupHorizontalMetrics({g: (1000, 60) for g in order})
        fb.setupHorizontalHeader(ascent=880, descent=-120)
        family = "Kantor Han " + name.removeprefix("KantorHan")
        fb.setupNameTable(
            {
                "familyName": family,
                "styleName": "Regular",
                "uniqueFontIdentifier": name,
                "fullName": family,
                "psName": name,
                "version": "Version 1.000",
                "copyright": "Kantor project, AGPL-3.0-or-later",
            }
        )
        fb.setupOS2(sTypoAscender=880, sTypoDescender=-120, usWinAscent=880, usWinDescent=120)
        fb.setupPost()
        fb.font["head"].created = fb.font["head"].modified = 3_800_000_000
        fb.font.recalcTimestamp = False
        fb.save(os.path.join(OUT, f"{name}.ttf"))


if __name__ == "__main__":
    main()
