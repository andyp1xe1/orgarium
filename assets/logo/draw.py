"""Draw the Orgarium logos as SVG files.

The mark is an italic O drawn as a coil of wire, with an r woven through it:
the r's arm lies over the O, and the O's wires pass over the r's stem. The
letters are ETbb Italic and Bold Italic outlines, so the SVGs need no fonts.

Run from the repository root:

    python3 -m venv /tmp/logo-venv
    /tmp/logo-venv/bin/pip install fonttools
    /tmp/logo-venv/bin/python assets/logo/draw.py
"""
import math
import os

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))
FONTS = os.path.join(HERE, "..", "..", "crates", "page", "fonts")

CREAM = "#f3e6c8"
RUST = "#9b4a2c"
INK = "#1d1c1a"
ORANGE = "#d9825b"
# Org mode's logo colours.
ORG_TEAL = "#77aa99"
ORG_DARK = "#314b49"
ORG_MANE = "#d0764f"

# Layout in a 512 by 512 box.
O_CENTRE = (236, 250)
O_SIZE = 470
R_CENTRE = (322, 322)
R_SIZE = 440
SPIRAL_TURNS = 18
WIRE = 7       # width of a wire
EDGE = 6       # width of the O's own outline
GAP = 18       # band of background around the r
HALO = 3       # band of background around each wire where it passes over the r
# Where the O's wires pass over the r: the stem, below the join with the arm.
OVER = "190,512 300,512 322,372 330,325 270,325"


def glyph(font, char, centre, size):
    """The outline of one glyph as SVG path data, centred on centre."""
    f = TTFont(os.path.join(FONTS, font))
    glyphs = f.getGlyphSet()
    name = f.getBestCmap()[ord(char)]
    bounds = BoundsPen(glyphs)
    glyphs[name].draw(bounds)
    x0, y0, x1, y1 = bounds.bounds
    scale = size / f["head"].unitsPerEm
    ox = centre[0] - (x0 + x1) / 2 * scale
    oy = centre[1] + (y0 + y1) / 2 * scale
    pen = SVGPathPen(glyphs)
    glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, ox, oy)))
    return pen.getCommands()


def spiral(centre, r0, r1, turns, per_turn=8):
    """An Archimedean spiral as cubic curves, each following the spiral's tangent."""
    cx, cy = centre
    end = turns * 2 * math.pi
    k = (r1 - r0) / end
    n = int(turns * per_turn)
    h = end / n

    def point(a):
        r = r0 + k * a
        return cx + r * math.cos(a), cy + r * math.sin(a)

    def tangent(a):
        r = r0 + k * a
        return k * math.cos(a) - r * math.sin(a), k * math.sin(a) + r * math.cos(a)

    x, y = point(0)
    path = [f"M{x:.1f},{y:.1f}"]
    for i in range(n):
        a0, a1 = i * h, (i + 1) * h
        (x0, y0), (x1, y1) = point(a0), point(a1)
        (u0, v0), (u1, v1) = tangent(a0), tangent(a1)
        path.append(f"C{x0 + u0 * h / 3:.1f},{y0 + v0 * h / 3:.1f} "
                    f"{x1 - u1 * h / 3:.1f},{y1 - v1 * h / 3:.1f} {x1:.1f},{y1:.1f}")
    return " ".join(path)


O = glyph("ETbb-Italic.otf", "O", O_CENTRE, O_SIZE)
R = glyph("ETbb-BoldItalic.otf", "r", R_CENTRE, R_SIZE)
COIL = spiral(O_CENTRE, 4, 330, SPIRAL_TURNS)


def wires(colour, background, halo):
    """The O as wires: the coil inside the glyph plus the glyph's outline.
    With a halo, each wire first gets a band of background around it."""
    out = ""
    if halo:
        out += (f'<g clip-path="url(#o)"><path d="{COIL}" stroke="{background}" '
                f'stroke-width="{WIRE + 2 * halo}" fill="none"/></g>'
                f'<path d="{O}" fill="none" stroke="{background}" stroke-width="{EDGE + 2 * halo}"/>')
    out += (f'<g clip-path="url(#o)"><path d="{COIL}" stroke="{colour}" '
            f'stroke-width="{WIRE}" fill="none"/></g>'
            f'<path d="{O}" fill="none" stroke="{colour}" stroke-width="{EDGE}"/>')
    return out


def monogram(wire, background, letter):
    """The woven O and r on a given background colour."""
    return (f'<defs><clipPath id="o"><path d="{O}"/></clipPath>'
            f'<clipPath id="over"><polygon points="{OVER}"/></clipPath>'
            f'<mask id="under"><rect width="512" height="512" fill="#fff"/>'
            f'<polygon points="{OVER}" fill="#000"/></mask></defs>'
            + wires(wire, background, 0)
            # The r's gap is left out where the wires pass over it, so they run on across the stem.
            + f'<path d="{R}" fill="none" stroke="{background}" stroke-width="{GAP}" '
              f'stroke-linejoin="round" mask="url(#under)"/>'
            + f'<path d="{R}" fill="{letter}"/>'
            + f'<g clip-path="url(#over)">{wires(wire, background, HALO)}</g>')


def seal(disc):
    """The round logo. The O and the r stay cream; only the disc changes."""
    return (f'<circle cx="256" cy="256" r="240" fill="{disc}"/>'
            f'<circle cx="256" cy="256" r="222" fill="none" stroke="{CREAM}" '
            f'stroke-width="4" stroke-dasharray="2 9"/>'
            + monogram(CREAM, disc, CREAM))


def tile(background, wire):
    """The app icon: a rounded square."""
    return (f'<rect x="16" y="16" width="480" height="480" rx="108" fill="{background}"/>'
            + monogram(wire, background, CREAM))


def origin(font, char, centre, size):
    """Where `glyph` puts the pen for `char` centred on `centre`: its origin, baseline and scale."""
    f = TTFont(os.path.join(FONTS, font))
    glyphs = f.getGlyphSet()
    bounds = BoundsPen(glyphs)
    glyphs[f.getBestCmap()[ord(char)]].draw(bounds)
    x0, y0, x1, y1 = bounds.bounds
    scale = size / f["head"].unitsPerEm
    return centre[0] - (x0 + x1) / 2 * scale, centre[1] + (y0 + y1) / 2 * scale, scale


def word(font, text, x, baseline, scale):
    """`text` set from the pen at `x` on `baseline`, as SVG path data, and the bounds of its ink."""
    f = TTFont(os.path.join(FONTS, font))
    glyphs, cmap, advances = f.getGlyphSet(), f.getBestCmap(), f["hmtx"]
    pen, bounds = SVGPathPen(glyphs), BoundsPen(glyphs)
    for char in text:
        name = cmap[ord(char)]
        at = (scale, 0, 0, -scale, x, baseline)
        glyphs[name].draw(TransformPen(pen, at))
        glyphs[name].draw(TransformPen(bounds, at))
        x += advances[name][0] * scale
    return pen.getCommands(), bounds.bounds


def ink_bounds(font, char, centre, size):
    """The bounds of one glyph's ink, placed as `glyph` places it."""
    x, baseline, scale = origin(font, char, centre, size)
    return word(font, char, x, baseline, scale)[1]


def weave_rules():
    """The clips and masks the banner's layers share. Where `monogram` paints a band of background, these cut
    the band out, so each layer sits on any ground."""
    room = 'maskUnits="userSpaceOnUse" x="-2000" y="-2000" width="8000" height="6000"'
    whole = '<rect x="-2000" y="-2000" width="8000" height="6000" fill="#fff"/>'
    halos = (f'<g clip-path="url(#over)"><g clip-path="url(#o)"><path d="{COIL}" stroke="#000" '
             f'stroke-width="{WIRE + 2 * HALO}" fill="none"/></g>'
             f'<path d="{O}" fill="none" stroke="#000" stroke-width="{EDGE + 2 * HALO}"/></g>')
    return (f'<defs><clipPath id="o"><path d="{O}"/></clipPath>'
            f'<clipPath id="over"><polygon points="{OVER}"/></clipPath>'
            f'<mask id="clear-of-r" {room}>{whole}<path d="{R}" fill="#000" stroke="#000" '
            f'stroke-width="{GAP}" stroke-linejoin="round"/></mask>'
            f'<mask id="clear-of-wires" {room}>{whole}{halos}</mask></defs>')


def banner(rest="garium"):
    """The mark, then the rest of the name in the r's face from the r on: the logo begins the word.
    Returns the wires, drawn in `wire`, and the letters, drawn in `letters`, as functions of their colours,
    and the viewBox they share. The two never overlap, so a theme can colour each on its own."""
    x, baseline, scale = origin("ETbb-BoldItalic.otf", "r", R_CENTRE, R_SIZE)
    f = TTFont(os.path.join(FONTS, "ETbb-BoldItalic.otf"))
    x += f["hmtx"][f.getBestCmap()[ord("r")]][0] * scale
    text, (tx0, ty0, tx1, ty1) = word("ETbb-BoldItalic.otf", rest, x, baseline, scale)
    ox0, oy0, ox1, oy1 = ink_bounds("ETbb-Italic.otf", "O", O_CENTRE, O_SIZE)
    pad = EDGE + 4
    left, top = min(ox0, tx0) - pad, min(oy0, ty0) - pad
    right, bottom = max(ox1, tx1) + pad, max(oy1, ty1) + pad
    box = f"{left:.0f} {top:.0f} {right - left:.0f} {bottom - top:.0f}"

    def wire_layer(colour):
        return (f'<g mask="url(#clear-of-r)">{wires(colour, None, 0)}</g>'
                f'<g clip-path="url(#over)">{wires(colour, None, 0)}</g>')

    def letter_layer(colour):
        return (f'<path d="{R}" fill="{colour}" mask="url(#clear-of-wires)"/>'
                f'<path d="{text}" fill="{colour}"/>')

    return wire_layer, letter_layer, box


WIRE_LAYER, LETTER_LAYER, BANNER_BOX = banner()


def mark(edge=34, gap=40, halo=16):
    """The woven O and r drawn as an icon, with nothing behind them: the header's way to the dashboard. At icon
    sizes the coil would blur, so the O is one thick outline, still passing over the r's stem and under the rest of
    it, with gaps as much wider. Returns the shared clips and masks, the ring and the r as layers that never
    overlap, so the app can draw them grey at rest and in the logo's colours on hover, and a square viewBox."""
    ox0, oy0, ox1, oy1 = ink_bounds("ETbb-Italic.otf", "O", O_CENTRE, O_SIZE)
    rx0, ry0, rx1, ry1 = ink_bounds("ETbb-BoldItalic.otf", "r", R_CENTRE, R_SIZE)
    pad = edge / 2 + 4
    left, top = min(ox0, rx0) - pad, min(oy0, ry0) - pad
    side = max(max(ox1, rx1) + pad - left, max(oy1, ry1) + pad - top)
    room = 'maskUnits="userSpaceOnUse" x="-2000" y="-2000" width="8000" height="6000"'
    whole = '<rect x="-2000" y="-2000" width="8000" height="6000" fill="#fff"/>'
    ring = f'<path d="{O}" fill="none" stroke="#000" stroke-width="{edge}"/>'
    rules = (f'<defs><clipPath id="over"><polygon points="{OVER}"/></clipPath>'
             f'<mask id="ring-clear-of-r" {room}>{whole}<path d="{R}" fill="#000" stroke="#000" '
             f'stroke-width="{gap}" stroke-linejoin="round"/></mask>'
             f'<mask id="r-clear-of-ring" {room}>{whole}<g clip-path="url(#over)">'
             f'<path d="{O}" fill="none" stroke="#000" stroke-width="{edge + 2 * halo}"/></g></mask></defs>')
    wires = f'<g mask="url(#ring-clear-of-r)">{ring}</g><g clip-path="url(#over)">{ring}</g>'
    letter = f'<path d="{R}" fill="#000" mask="url(#r-clear-of-ring)"/>'
    return rules, wires, letter, f"{left:.0f} {top:.0f} {side:.0f} {side:.0f}"


MARK_RULES, MARK_WIRES, MARK_LETTER, MARK_BOX = mark()
# The app colours each layer from its theme: the wires as its accent, the letters as its ink.
BANNERS = {
    "banner-wires": weave_rules() + WIRE_LAYER("#000"),
    "banner-letters": weave_rules() + LETTER_LAYER("#000"),
    # Both at once in fixed colours, to look at and for the README.
    "banner-orange": weave_rules() + WIRE_LAYER(ORANGE) + LETTER_LAYER(INK),
}

LOGOS = {
    "seal-orange": seal(RUST),
    "seal-org-dark": seal(ORG_DARK),
    "tile-orange": tile(INK, ORANGE),
    "tile-org-teal": tile(INK, ORG_TEAL),
    "tile-org-dark": tile(ORG_DARK, ORG_TEAL),
    "tile-org-mane": tile(ORG_DARK, ORG_MANE),
}

if __name__ == "__main__":
    for name, body in LOGOS.items():
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" '
               f'viewBox="0 0 512 512">{body}</svg>\n')
        with open(os.path.join(HERE, name + ".svg"), "w") as f:
            f.write(svg)
    side = MARK_BOX.split()[2]
    for name, layer in (("mark-wires", MARK_WIRES), ("mark-letter", MARK_LETTER)):
        with open(os.path.join(HERE, name + ".svg"), "w") as f:
            f.write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" '
                    f'viewBox="{MARK_BOX}">{MARK_RULES}{layer}</svg>\n')
    for name, body in BANNERS.items():
        w, h = BANNER_BOX.split()[2:]
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" '
               f'viewBox="{BANNER_BOX}">{body}</svg>\n')
        with open(os.path.join(HERE, name + ".svg"), "w") as f:
            f.write(svg)
