"""The icons of the sections that came after the first ones, from Fluent System Icons (MIT, Microsoft).

    python train/icons.py <folder with FluentSystemIcons-Regular.ttf and .json>

Writes crates/app/assets/icons.ttf for Windows, where the older sections keep the icons of the system
font, and puts the same glyphs into linux/symbols.ttf. Needs fontTools. The source:
https://github.com/microsoft/fluentui-system-icons/tree/main/fonts
"""
import json
import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
# Our code point: the icon. Those of the system icon font whose place they take.
ICONS = {
    0xE75F: 'keyboard_shift', 0xE71D: 'apps', 0xE8A1: 'paint_brush', 0xE81E: 'layer', 0xE8B0: 'cursor_click',
    0xE9E9: 'shapes', 0xE771: 'color', 0xE91B: 'image', 0xE790: 'sparkle', 0xEC4A: 'gauge', 0xE74E: 'bookmark',
}


def main(folder):
    font = TTFont(folder / 'FluentSystemIcons-Regular.ttf')
    table = json.loads((folder / 'FluentSystemIcons-Regular.json').read_text())
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    found = {}
    for code, name in ICONS.items():
        glyph = glyphs[cmap[table[f'ic_fluent_{name}_24_regular']]]
        pen = BoundsPen(glyphs)
        glyph.draw(pen)
        found[code] = glyph, pen.bounds, glyph.width
    # One factor for all of them: their ink becomes as large as that of the icons beside them.
    sizes = sorted(max(b[2] - b[0], b[3] - b[1]) / w for _, b, w in found.values())
    factor = min(0.92 / sizes[len(sizes) // 2], 0.99 / sizes[-1])

    def draw(code, em, centre):
        glyph, b, w = found[code]
        s = factor * em / w
        pen = TTGlyphPen(None)
        move = (s, 0, 0, s, em / 2 - (b[0] + b[2]) / 2 * s, centre - (b[1] + b[3]) / 2 * s)
        glyph.draw(TransformPen(Cu2QuPen(pen, 1.0, reverse_direction=False), move))
        return pen.glyph()

    # Windows: the measures of Segoe Fluent Icons, a square of 2048 standing on the line.
    names = {code: 'ax_' + name for code, name in ICONS.items()}
    order = ['.notdef', *names.values()]
    out = {'.notdef': TTGlyphPen(None).glyph(), **{names[c]: draw(c, 2048, 1024) for c in ICONS}}
    build = FontBuilder(2048, isTTF=True)
    build.setupGlyphOrder(order)
    build.setupCharacterMap(names)
    build.setupGlyf(out)
    build.setupHorizontalMetrics({g: (2048, getattr(out[g], 'xMin', 0)) for g in order})
    build.setupHorizontalHeader(ascent=2048, descent=0)
    build.setupNameTable({'familyName': 'Axel Keys Icons', 'styleName': 'Regular',
                          'copyright': 'Glyphs: Fluent System Icons, (c) Microsoft Corporation, MIT License'})
    build.setupOS2(sTypoAscender=2048, sTypoDescender=0, usWinAscent=2048, usWinDescent=0)
    build.setupPost()
    build.save(ROOT / 'crates' / 'app' / 'assets' / 'icons.ttf')

    # Linux: the other icons there sit around 640 of 1792 above the line, these go to the same height.
    symbols = TTFont(ROOT / 'linux' / 'symbols.ttf', recalcTimestamp=False)
    order = symbols.getGlyphOrder()
    for code, name in names.items():
        glyph = draw(code, 1792, 640)
        if name not in order:
            order.append(name)
            symbols.setGlyphOrder(order)
        symbols['glyf'].glyphOrder = order
        symbols['glyf'][name] = glyph
        glyph.recalcBounds(symbols['glyf'])
        symbols['hmtx'][name] = (1792, glyph.xMin)
        for sub in symbols['cmap'].tables:
            if sub.isUnicode():
                sub.cmap[code] = name
    symbols['maxp'].numGlyphs = len(order)
    symbols['post'].formatType = 3.0
    symbols.save(ROOT / 'linux' / 'symbols.ttf')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
