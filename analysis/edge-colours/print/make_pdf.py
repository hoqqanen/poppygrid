#!/usr/bin/env python3
"""Print-and-cut sheets for an edge-colour deck. No dependencies: writes the PDF by hand.

Each card is four triangles meeting at the centre, coloured by its edge (top, right, bottom, left).
Cards butt against each other with no gutters, so every cut line is shared by two cards. On US Letter,
a 4 x 3 grid of 1.95" x 3.2" cards fits 12 per sheet. Stack the sheets, make 4 horizontal cuts, stack
the strips, then make 5 vertical cuts: 9 cuts for the whole deck.

usage: make_pdf.py deck.csv out.pdf
"""
import csv
import sys

PT = 72.0
PAGE_W, PAGE_H = 8.5 * PT, 11 * PT
CARD_W, CARD_H = 1.95 * PT, 3.2 * PT
COLS, ROWS = 4, 3
# Okabe-Ito colours (stay distinguishable for the common forms of colour blindness)
# Long edges (left/right) use colours 0-5 and short edges (top/bottom) use 2-7; the two kinds of edge
# never touch, so a colour only has to be told apart from colours on the same kind of edge.
# Orange/vermillion are split across the axes so they never have to be told apart. The deep purple and
# dark navy are far enough in lightness from pink and sky blue that they can share an edge type with them.
# (Mid blue isn't used: it printed too close to sky blue.)
COLOURS = [(230, 159, 0), (106, 61, 154),                                     # long edges only
           (86, 180, 233), (0, 158, 115), (240, 228, 66), (204, 121, 167),    # both
           (213, 94, 0), (27, 42, 107)]                                       # short edges only
NAMES = ["orange", "purple", "sky blue", "green", "yellow", "pink", "vermillion", "navy"]
INSET = 2.5      # pt of white inside each card edge, so a slightly-off cut never shows the neighbour's colour
DIVIDER = 1.2    # pt width of the white X between the four triangles (0 for none)


def card_ops(x0, y0, edges):
    """PDF drawing ops for one card with its lower-left corner at (x0, y0). edges = top, right, bottom, left."""
    x1, y1 = x0 + CARD_W - INSET, y0 + CARD_H - INSET
    x0, y0 = x0 + INSET, y0 + INSET
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    tris = [((x0, y1), (x1, y1)), ((x1, y1), (x1, y0)), ((x1, y0), (x0, y0)), ((x0, y0), (x0, y1))]
    ops = [f"q {x0:.2f} {y0:.2f} {x1 - x0:.2f} {y1 - y0:.2f} re W n"]  # clip to the coloured area
    for (a, b), e in zip(tris, edges):
        r, g, bl = (c / 255 for c in COLOURS[e])
        # stroke in the fill colour so no hairline seams show along the diagonals
        ops.append(f"{r:.3f} {g:.3f} {bl:.3f} rg {r:.3f} {g:.3f} {bl:.3f} RG 0.8 w 1 j "
                   f"{a[0]:.2f} {a[1]:.2f} m {b[0]:.2f} {b[1]:.2f} l {cx:.2f} {cy:.2f} l h B")
    if DIVIDER > 0:
        ops.append(f"1 1 1 RG {DIVIDER} w {x0:.2f} {y0:.2f} m {x1:.2f} {y1:.2f} l S {x0:.2f} {y1:.2f} m {x1:.2f} {y0:.2f} l S")
    ops.append("Q")
    return ops


def page_ops(cards, sheet, sheets):
    gw, gh = COLS * CARD_W, ROWS * CARD_H
    left, bottom = (PAGE_W - gw) / 2, (PAGE_H - gh) / 2
    top, right = bottom + gh, left + gw
    ops = []
    for i, edges in enumerate(cards):
        r, c = divmod(i, COLS)
        ops += card_ops(left + c * CARD_W, top - (r + 1) * CARD_H, edges)
    # crop marks in the margins, on every cut line
    ops.append("0 0 0 RG 0.5 w")
    for c in range(COLS + 1):
        x = left + c * CARD_W
        ops.append(f"{x:.2f} {top + 6:.2f} m {x:.2f} {top + 30:.2f} l S {x:.2f} {bottom - 6:.2f} m {x:.2f} {bottom - 30:.2f} l S")
    m = left - 4  # side margins are narrow; keep the marks inside them
    for r in range(ROWS + 1):
        y = bottom + r * CARD_H
        ops.append(f"{m:.2f} {y:.2f} m {max(m - 16, 2):.2f} {y:.2f} l S {right + 4:.2f} {y:.2f} m {min(right + 20, PAGE_W - 2):.2f} {y:.2f} l S")
    label = f"Sheet {sheet} of {sheets}  -  print at 100% (no scaling), cut on the crop marks"
    ops.append(f"BT /F1 7 Tf 0 g {left:.2f} 10 Td ({label}) Tj ET")
    return "\n".join(ops)


def write_pdf(pages, path):
    objs = [None, "<< /Type /Catalog /Pages 2 0 R >>", None,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    kids = []
    for content in pages:
        data = content.encode("latin-1")
        objs.append(f"<< /Length {len(data)} >>\nstream\n{content}\nendstream")
        cid = len(objs) - 1
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W:.0f} {PAGE_H:.0f}] "
                    f"/Resources << /Font << /F1 3 0 R >> >> /Contents {cid} 0 R >>")
        kids.append(len(objs) - 1)
    objs[2] = f"<< /Type /Pages /Kids [{' '.join(f'{k} 0 R' for k in kids)}] /Count {len(kids)} >>"
    out = bytearray(b"%PDF-1.4\n")
    offsets = []
    for i in range(1, len(objs)):
        offsets.append(len(out))
        out += f"{i} 0 obj\n{objs[i]}\nendobj\n".encode("latin-1")
    xref = len(out)
    out += f"xref\n0 {len(objs)}\n0000000000 65535 f \n".encode()
    for o in offsets:
        out += f"{o:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size {len(objs)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    open(path, "wb").write(out)


def main():
    src, dst = sys.argv[1], sys.argv[2]
    rows = list(csv.DictReader(open(src)))
    cards = [tuple(int(r[k]) for k in ("top", "right", "bottom", "left")) for r in rows]
    per = COLS * ROWS
    sheets = (len(cards) + per - 1) // per
    pages = [page_ops(cards[i * per:(i + 1) * per], i + 1, sheets) for i in range(sheets)]
    write_pdf(pages, dst)
    print(f"{len(cards)} cards on {sheets} sheets -> {dst}")


if __name__ == "__main__":
    main()
