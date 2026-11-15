"""Writes a copy of a TrueType font with tabular figures: every digit as wide as the next, so numbers in a column
line up.

egui shapes text with HarfRust but has no way to ask a font for an optional OpenType feature, so Inter's `tnum`
can't be switched on at run time. The copy has it frozen in for the digits: its character map sends 0 to 9 to the
glyphs `tnum` substitutes for them (Inter's zero.tf to nine.tf). Everything else stays as it is, including the
punctuation `tnum` would also change (Inter's makes the hyphen as wide as a digit), so a date or an identifier set
in the copy keeps its usual hyphen and space. Glyph outlines, metrics and every other table are untouched; the
copy is written next to the font as <name>-tnum.ttf and the font itself is left alone. Standard library only;
the table helpers come from strip_private_use.py next to this file.

    python tools/fonts/freeze_tabular.py data/fonts/inter/Inter-Regular.ttf [...]
"""
import os
import struct
import sys

from strip_private_use import build, cmap_table, parse_tables, read_cmap

DIGITS = [chr(c) for c in range(0x30, 0x3A)]
NAMES = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"]


def u16(b, o):
    return struct.unpack(">H", b[o:o + 2])[0]


def coverage(t, o):
    """The glyph ids of the OpenType coverage table at offset `o` of `t`, in coverage order."""
    fmt, n = struct.unpack(">HH", t[o:o + 4])
    if fmt == 1:
        return list(struct.unpack(">%dH" % n, t[o + 4:o + 4 + 2 * n]))
    glyphs = []
    for k in range(n):
        start, end, _index = struct.unpack(">HHH", t[o + 4 + 6 * k:o + 10 + 6 * k])
        glyphs.extend(range(start, end + 1))
    return glyphs


def single_substitutions(gsub, tag):
    """{glyph: substitute} from the lookups of the GSUB feature `tag` (every script and language). Each must be a
    single substitution (type 1, or type 7 wrapping one): anything else raises."""
    features, lookups = u16(gsub, 6), u16(gsub, 8)
    indices = set()
    for i in range(u16(gsub, features)):
        record = features + 2 + 6 * i
        if gsub[record:record + 4] == tag:
            feature = features + u16(gsub, record + 4)
            count = u16(gsub, feature + 2)
            indices.update(struct.unpack(">%dH" % count, gsub[feature + 4:feature + 4 + 2 * count]))
    subs = {}
    for index in sorted(indices):
        lookup = lookups + u16(gsub, lookups + 2 + 2 * index)
        kind, _flag, count = struct.unpack(">HHH", gsub[lookup:lookup + 6])
        for offset in struct.unpack(">%dH" % count, gsub[lookup + 6:lookup + 6 + 2 * count]):
            table, t = lookup + offset, kind
            if t == 7:
                t, extension = struct.unpack(">HI", gsub[table + 2:table + 8])
                table += extension
            if t != 1:
                raise ValueError("lookup %d of %s is of type %d, not a single substitution" % (index, tag.decode(), t))
            fmt, cov = struct.unpack(">HH", gsub[table:table + 4])
            glyphs = coverage(gsub, table + cov)
            if fmt == 1:
                delta = struct.unpack(">h", gsub[table + 4:table + 6])[0]
                subs.update({g: (g + delta) & 0xFFFF for g in glyphs})
            else:
                n = u16(gsub, table + 4)
                subs.update(zip(glyphs, struct.unpack(">%dH" % n, gsub[table + 6:table + 6 + 2 * n])))
    return subs


def glyph_names(post):
    """Glyph names from a format 2 `post` table, None for any other format. The 258 standard Macintosh names
    aren't needed here, so they come out as their number."""
    if struct.unpack(">I", post[:4])[0] != 0x00020000:
        return None
    n = u16(post, 32)
    index = struct.unpack(">%dH" % n, post[34:34 + 2 * n])
    custom, pos = [], 34 + 2 * n
    while pos < len(post):
        length = post[pos]
        custom.append(post[pos + 1:pos + 1 + length].decode("latin-1"))
        pos += 1 + length
    return [("#%d" % i) if i < 258 else custom[i - 258] for i in index]


def advance(tables, glyph):
    """A glyph's advance width in font units (hmtx)."""
    long_metrics = u16(tables[b"hhea"], 34)
    return u16(tables[b"hmtx"], 4 * min(glyph, long_metrics - 1))


def tabular_digits(tables):
    """{digit's code point: its tabular glyph}, checked: by name where the font names its glyphs, and by width."""
    mapping = read_cmap(tables[b"cmap"])
    subs = single_substitutions(tables[b"GSUB"], b"tnum")
    names = glyph_names(tables[b"post"])
    digits = {}
    for digit, name in zip(DIGITS, NAMES):
        glyph = subs.get(mapping.get(ord(digit)))
        if glyph is None:
            raise ValueError("tnum has no substitute for %r" % digit)
        if names is not None and names[glyph] != name + ".tf":
            raise ValueError("tnum turns %r into %s, not %s.tf" % (digit, names[glyph], name))
        digits[ord(digit)] = glyph
    widths = {advance(tables, g) for g in digits.values()}
    if len(widths) != 1:
        raise ValueError("the tabular digits differ in width: %s" % sorted(widths))
    return digits


def freeze(path):
    tables = parse_tables(open(path, "rb").read())
    by_tag = {tag: blob for tag, blob in tables}
    mapping = read_cmap(by_tag[b"cmap"])
    digits = tabular_digits(by_tag)
    frozen = {**mapping, **digits}
    new = cmap_table(frozen)
    assert read_cmap(new) == frozen, "round trip"
    for t in tables:
        if t[0] == b"cmap":
            t[1] = new
    out = os.path.splitext(path)[0] + "-tnum.ttf"
    open(out, "wb").write(build(tables))
    width = advance(by_tag, next(iter(digits.values())))
    print("%s: digits 0-9 now tabular (%d units each), %d other mappings unchanged" % (out, width, len(mapping) - len(digits)))


if __name__ == "__main__":
    for p in sys.argv[1:]:
        freeze(p)
