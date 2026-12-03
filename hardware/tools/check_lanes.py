#!/usr/bin/env python3
"""
High-speed lane planarity on a placed board: every high-speed net's pads joined by straight lines (its ratsnest),
and every place where two of those lines cross.

A crossing between two lanes means one of them has to change layers there; a crossing between the two legs of one
pair means a P/N twist.  Both cost impedance and skew, so a placement for the switch boxes aims at none: the board
module lists its high-speed nets (HS_NETS, a regular expression) and this counts what the placement implies before
any copper exists.  It also reports each pair's straight-line length and the spread between the lanes of each link,
the floor the router's length matching starts from.

Run from hardware/:   uv run tools/check_lanes.py --board typeB [--png out.png]
"""

import itertools
import math
import os
import re
import sys

import pcbnew

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hwlib  # noqa: E402

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MM = pcbnew.ToMM


def cross(a, b, c, d):
    """Segments ab and cd cross (touching at a shared end does not count)."""
    def orient(p, q, r):
        v = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
        return 0 if abs(v) < 1e-9 else (1 if v > 0 else -1)
    if min(math.dist(p, q) for p in (a, b) for q in (c, d)) < 1e-6:
        return False
    o1, o2, o3, o4 = orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b)
    return o1 * o2 < 0 and o3 * o4 < 0


def mst(points):
    """Ratsnest of one net: a minimum spanning tree over its pads."""
    if len(points) < 2:
        return []
    done, edges = {0}, []
    while len(done) < len(points):
        i, j = min(((i, j) for i in done for j in range(len(points)) if j not in done),
                   key=lambda e: math.dist(points[e[0]], points[e[1]]))
        edges.append((points[i], points[j]))
        done.add(j)
    return edges


def main():
    args = sys.argv[1:]
    name = args[args.index('--board') + 1] if '--board' in args else 'typeB'
    png = args[args.index('--png') + 1] if '--png' in args else None
    board_mod = hwlib.load_board(name)
    hs = re.compile(board_mod.HS_NETS)
    board = pcbnew.LoadBoard(os.path.join(HERE, f'{name}.kicad_pcb'))
    pads = {}
    for fp in board.GetFootprints():
        for p in fp.Pads():
            n = p.GetNetname()
            if hs.match(n):
                c = p.GetPosition()
                pads.setdefault(n, []).append((MM(c.x), MM(c.y)))
    lines = {n: mst(pts) for n, pts in pads.items()}
    mate = lambda n: n[:-1] + ('N' if n.endswith('P') else 'P')
    lane_x, twist_x = [], []
    names = sorted(lines)
    for a, b in itertools.combinations(names, 2):
        for s in lines[a]:
            for t in lines[b]:
                if cross(*s, *t):
                    (twist_x if b == mate(a) else lane_x).append((a, b))
    lane_x = sorted({tuple(sorted(x)) for x in lane_x})
    twist_x = sorted({tuple(sorted(x)) for x in twist_x})
    pairs = sorted({n[:-2] for n in names if n.endswith('_P') and mate(n) in lines})
    length = {p: sum(math.dist(*s) for s in lines[p + '_P']) for p in pairs}
    print(f'{len(names)} high-speed nets, {len(pairs)} pairs')
    print(f'lane crossings (two different lanes): {len(lane_x)}')
    for a, b in lane_x[:40]:
        print(f'  {a} x {b}')
    print(f'P/N crossings (a pair needs a twist): {len(twist_x)}')
    for a, b in twist_x[:40]:
        print(f'  {a} x {b}')
    groups = {}
    for p in pairs:
        groups.setdefault(re.sub(r'(ML|D|CK)\d?$', '', re.sub(r'_(ML\d|D\d|CK)$', '', p)), []).append(p)
    print('straight-line length per pair, mm (spread within each link):')
    for g, ps in sorted(groups.items()):
        ls = [length[p] for p in ps]
        print(f'  {g:12} ' + '  '.join(f'{p.split("_")[-1]} {length[p]:5.2f}' for p in ps) + f'   spread {max(ls) - min(ls):.2f}')
    if png:
        import matplotlib
        matplotlib.use('Agg')
        import matplotlib.pyplot as plt
        fig, ax = plt.subplots(figsize=(14, 13))
        for d in board.GetDrawings():
            if d.GetLayer() == pcbnew.Edge_Cuts:
                s, e = d.GetStart(), d.GetEnd()
                ax.plot([MM(s.x), MM(e.x)], [MM(s.y), MM(e.y)], 'k-', lw=1)
        for fp in board.GetFootprints():
            bb = fp.GetCourtyard(pcbnew.B_CrtYd if fp.IsFlipped() else pcbnew.F_CrtYd).BBox()
            if bb.GetWidth() > 0:
                ax.add_patch(plt.Rectangle((MM(bb.GetX()), MM(bb.GetY())), MM(bb.GetWidth()), MM(bb.GetHeight()),
                                           fill=False, ec='0.75', lw=0.5, ls='--' if fp.IsFlipped() else '-'))
                if not fp.GetReference().startswith(('R', 'C')):
                    ax.text(MM(bb.GetCenter().x), MM(bb.GetCenter().y), fp.GetReference(), fontsize=6, ha='center',
                            color='0.4')
            for p in fp.Pads():
                c = p.GetPosition()
                ax.plot(MM(c.x), MM(c.y), '.', color='0.6' if not hs.match(p.GetNetname()) else 'k', ms=1.5)
        colours = ['tab:red', 'tab:blue', 'tab:green', 'tab:orange']
        for n, segs in lines.items():
            m = re.search(r'(ML|D)(\d)_|CK_', n)
            k = 3 if 'CK_' in n else (int(m.group(2)) if m else 0)
            for s, e in segs:
                ax.plot([s[0], e[0]], [s[1], e[1]], '-', color=colours[k % 4], lw=0.8 if n.endswith('_P') else 0.5,
                        alpha=0.9 if n.endswith('_P') else 0.6)
        ax.set_aspect('equal')
        ax.invert_yaxis()
        ax.set_title(f'{name}: high-speed ratsnest - {len(lane_x)} lane crossings, {len(twist_x)} P/N crossings')
        fig.savefig(png, dpi=110, bbox_inches='tight')
        print(f'wrote {png}')
    return 0 if not lane_x else 1


if __name__ == '__main__':
    sys.exit(main())
