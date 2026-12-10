#!/usr/bin/env python3
"""
DC drop of one net's routed copper under a load case: how much voltage a supply loses between its source and its
loads, and which segments carry the current.  Answers questions like "is 0.5 oz inner copper enough?" (jlcpcb.md).

Model: every track segment is a resistor (copper 1.72e-8 ohm m; the thickness of its layer from the board's stack-up,
or --outer / --inner), a via is its plated barrel (VIA_PLATING) between the copper layers it joins, pads are ideal
conductors.  Copper joins where a track end overlaps another track, a via pad or a pad - the same overlap rule as
KiCad's connectivity.  A layer that carries a zone of the net (the +5V band on In2.Cu) is a sheet instead: its filled
polygons as KiCad filled them (antipads, thermal spokes and all), together with that layer's tracks and via pads, are
cut into square cells of --grid mm (default 0.1), each joined to its four neighbours by the layer's sheet resistance;
vias, pads and the other layers' tracks tie into the cells they cover.  The fill is taken from the file: refill the
zones first if the copper changed (gen_pcb.py / route.py leave them filled).  Halving --grid changes the result by
well under 1 % on the band.

Load case: the SOURCE pads sit at 0 V and every SINK draws its current at the same time.  Printed:
  - the drop at each sink, and the two-terminal resistance source -> sink (that sink alone);
  - the net's copper per layer and its share of the I^2 R loss;
  - the most heavily loaded segments, with an IPC-2221 temperature rise from its external chart (k = 0.048).  For
    an inner-layer segment the internal chart (k = 0.024) is printed too: it assumes a trace with no copper around
    it and wildly overstates one that runs inside a plane layer (IPC-2152), so it is an upper bound, not an estimate.

Run from hardware/:   uv run tools/dc_drop.py NET SOURCE SINK[=AMPS] ... [--outer UM] [--inner UM] [--top N] [--board NAME]
                                                [--grid MM] [--png FILE]
  SOURCE  comma list of REF.PIN, tied together (e.g. U402.1,U402.8: the TPS2121's OUT pins)
  SINK    REF (all its pads on NET, tied) or a comma list of REF.PIN; AMPS defaults to 1
  --png   a map of the zone layers' voltage under the load case
Example (jlcpcb.md section 5; the four front port switches at 0.5 A and the 3.3 V buck at 0.25 A):
  uv run tools/dc_drop.py +5V U503.1,U503.8 U1303=0.5 U1403=0.5 U1802=0.5 U1503=0.5 U504=0.25
"""

import collections
import math
import os
import sys
import warnings

import numpy as np
import pcbnew
import scipy.sparse as sp
import scipy.sparse.csgraph as csgraph
import scipy.sparse.linalg as spl
from matplotlib.path import Path as MplPath

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexpr import board_stackup  # noqa: E402

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PCB = os.path.join(HERE, 'kvm.kicad_pcb')
RHO = 1.72e-8                  # copper, ohm m at 20 C
VIA_PLATING = 0.018            # mm, JLC's minimum barrel plating
R_TIE = 1e-7                   # ohm: pads, and points that are the same copper
IPC_K = {'outer': 0.048, 'inner': 0.024}


def args():
    global PCB
    a = sys.argv[1:]
    if '--board' in a:                  # another board of this repo (a switch box: --board typeB), as route.py takes it
        i = a.index('--board')
        PCB = os.path.join(HERE, f'{a[i + 1]}.kicad_pcb')
        del a[i:i + 2]
    opts = {'--outer': None, '--inner': None, '--top': '8', '--grid': '0.1', '--png': None}
    for o in list(opts):
        if o in a:
            i = a.index(o)
            opts[o] = a[i + 1]
            del a[i:i + 2]
    if len(a) < 3:
        sys.exit(__doc__)
    sinks = []
    for s in a[2:]:
        name, _, amps = s.partition('=')
        sinks.append((name, float(amps) if amps else 1.0))
    return a[0], a[1].split(','), sinks, opts


def main():
    net, source, sinks, opts = args()
    board = pcbnew.LoadBoard(PCB)
    mm = pcbnew.ToMM
    thick = {name: t for name, kind, t, _ in board_stackup(PCB) if kind == 'copper'}
    if opts['--outer']:
        thick.update({'F.Cu': float(opts['--outer']) / 1000, 'B.Cu': float(opts['--outer']) / 1000})
    if opts['--inner']:
        thick.update({n: float(opts['--inner']) / 1000 for n in thick if n.startswith('In')})
    if not thick:
        sys.exit('the board has no stack-up (uv run tools/gen_pcb.py --stackup)')
    zones = collections.defaultdict(list)       # layer -> the net's filled polygons on it
    for z in board.Zones():
        if z.GetNetname() == net and not z.GetIsRuleArea():
            for lay in z.GetLayerSet().CuStack():
                zones[board.GetLayerName(lay)].append(z.GetFilledPolysList(lay))
    z_of, z = {}, 0.0                           # copper layer -> depth, mm: a via barrel's length between two layers
    for name, kind, t, _ in board_stackup(PCB):
        if t is not None and (kind == 'copper' or name.startswith('dielectric')):
            if kind == 'copper':
                z_of[name] = z + t / 2
            z += t

    segs, sheet_segs, vias, pads = [], [], [], {}
    for t in board.GetTracks():
        if t.GetNetname() != net:
            continue
        if t.GetClass() == 'PCB_TRACK':
            s, e = t.GetStart(), t.GetEnd()
            seg = (mm(s.x), mm(s.y), mm(e.x), mm(e.y), mm(t.GetWidth()), board.GetLayerName(t.GetLayer()))
            (sheet_segs if seg[5] in zones else segs).append(seg)
        elif t.GetClass() == 'PCB_VIA':
            p = t.GetPosition()
            top, bot = t.TopLayer(), t.BottomLayer()
            lays = [board.GetLayerName(lay) for lay in board.GetEnabledLayers().CuStack()
                    if lay in (top, bot) or (z_of[board.GetLayerName(top)] < z_of[board.GetLayerName(lay)]
                                             < z_of[board.GetLayerName(bot)])]
            vias.append((mm(p.x), mm(p.y), mm(t.GetWidth(pcbnew.F_Cu)), mm(t.GetDrill()), lays))
    for fp in board.GetFootprints():
        for p in fp.Pads():
            if p.GetNetname() == net:
                pads[f'{fp.GetReference()}.{p.GetNumber()}'] = (p, {board.GetLayerName(lay) for lay in p.GetLayerSet().CuStack()})

    nodes, half = {}, {}                        # (x, y, layer) -> index; the copper's half width at that point

    def node(x, y, layer, hw):
        key = (round(x, 4), round(y, 4), layer)
        if key not in nodes:
            nodes[key] = len(nodes)
        half[nodes[key]] = max(half.get(nodes[key], 0), hw)
        return nodes[key]

    edges = []                                  # (a, b, ohm, segment index or None)
    points = [(x0, y0, w, lay) for x0, y0, _, _, w, lay in segs] + [(x1, y1, w, lay) for _, _, x1, y1, w, lay in segs]
    points += [(x, y, d, lay) for x, y, d, _, lays in vias for lay in lays]
    for i, (x0, y0, x1, y1, w, lay) in enumerate(segs):
        dx, dy = x1 - x0, y1 - y0
        ln = math.hypot(dx, dy)
        on = [(0.0, node(x0, y0, lay, w / 2)), (1.0, node(x1, y1, lay, w / 2))]
        for px, py, pw, play in points:
            if play != lay:
                continue
            u = 0.0 if ln == 0 else min(max(((px - x0) * dx + (py - y0) * dy) / ln ** 2, 0.0), 1.0)
            if math.hypot(px - x0 - u * dx, py - y0 - u * dy) < (w + pw) / 2 - 1e-4:    # copper overlaps
                on.append((u, node(px, py, lay, pw / 2)))
        on = sorted(set(on))
        for (u1, a), (u2, b) in zip(on, on[1:]):
            if a != b:
                r = RHO * (u2 - u1) * ln * 1e-3 / (w * 1e-3 * thick[lay] * 1e-3)
                edges.append((a, b, max(r, R_TIE), i))
    for x, y, d, drill, lays in vias:
        for lay in lays:
            if lay in zones:                    # the sheet ties to the via's pad on its layer
                node(x, y, lay, d / 2)
        on = sorted(((z_of[lay], nodes[k]) for lay in lays if (k := (round(x, 4), round(y, 4), lay)) in nodes))
        for (z1, a), (z2, b) in zip(on, on[1:]):
            edges.append((a, b, RHO * (z2 - z1) * 1e-3 / (math.pi * drill * 1e-3 * VIA_PLATING * 1e-3), None))

    # the zone layers as sheets of square cells
    h = float(opts['--grid'])
    sheets = {}                                 # layer -> (x0, y0, cell index grid, -1 where no copper)
    sheet_edges = []                            # (a, b, ohm, layer)
    base = len(nodes)
    for lay, polys in zones.items():
        shapes = [(x0, y0, x1, y1, w / 2) for x0, y0, x1, y1, w, sl in sheet_segs if sl == lay]
        shapes += [(x, y, x, y, d / 2) for x, y, d, _, lays in vias if lay in lays]
        box = [ps.BBox() for ps in polys if ps.OutlineCount()]
        xs = [mm(b.GetLeft()) for b in box] + [mm(b.GetRight()) for b in box] + [min(a, c) - r for a, _, c, _, r in shapes] + [max(a, c) + r for a, _, c, _, r in shapes]
        ys = [mm(b.GetTop()) for b in box] + [mm(b.GetBottom()) for b in box] + [min(b_, d_) - r for _, b_, _, d_, r in shapes] + [max(b_, d_) + r for _, b_, _, d_, r in shapes]
        gx0, gy0 = math.floor(min(xs) / h) * h - h, math.floor(min(ys) / h) * h - h
        nx, ny = int((max(xs) - gx0) / h) + 2, int((max(ys) - gy0) / h) + 2
        cx = gx0 + (np.arange(nx) + 0.5) * h
        cy = gy0 + (np.arange(ny) + 0.5) * h
        filled = np.zeros((ny, nx), bool)

        def inside(chain, into, value):
            pts = np.array([(mm(chain.CPoint(k).x), mm(chain.CPoint(k).y)) for k in range(chain.PointCount())])
            i0, i1 = np.searchsorted(cx, pts[:, 0].min()), np.searchsorted(cx, pts[:, 0].max())
            j0, j1 = np.searchsorted(cy, pts[:, 1].min()), np.searchsorted(cy, pts[:, 1].max())
            if i1 <= i0 or j1 <= j0:
                return
            gx, gy = np.meshgrid(cx[i0:i1], cy[j0:j1])
            hit = MplPath(pts).contains_points(np.column_stack([gx.ravel(), gy.ravel()])).reshape(gx.shape)
            into[j0:j1, i0:i1][hit] = value

        for ps in polys:
            for o in range(ps.OutlineCount()):
                part = np.zeros_like(filled)
                inside(ps.Outline(o), part, True)
                for hl in range(ps.HoleCount(o)):
                    inside(ps.CHole(o, hl), part, False)
                filled |= part
        for x0, y0, x1, y1, r in shapes:        # the layer's tracks and via pads
            i0, i1 = np.searchsorted(cx, min(x0, x1) - r), np.searchsorted(cx, max(x0, x1) + r)
            j0, j1 = np.searchsorted(cy, min(y0, y1) - r), np.searchsorted(cy, max(y0, y1) + r)
            gx, gy = np.meshgrid(cx[i0:i1], cy[j0:j1])
            dx, dy = x1 - x0, y1 - y0
            ln2 = dx * dx + dy * dy
            u = np.zeros_like(gx) if ln2 == 0 else np.clip(((gx - x0) * dx + (gy - y0) * dy) / ln2, 0, 1)
            filled[j0:j1, i0:i1] |= np.hypot(gx - x0 - u * dx, gy - y0 - u * dy) <= r
        cell = -np.ones((ny, nx), int)
        cell[filled] = base + np.arange(filled.sum())
        base += int(filled.sum())
        r_sq = RHO / (thick[lay] * 1e-3)        # ohm per square
        for a, b in ((cell[:, :-1], cell[:, 1:]), (cell[:-1, :], cell[1:, :])):
            both = (a >= 0) & (b >= 0)
            sheet_edges += [(i, j, r_sq, lay) for i, j in zip(a[both].tolist(), b[both].tolist())]
        sheets[lay] = (gx0, gy0, cell, cx, cy)

    def cells_under(lay, x, y, r):
        gx0, gy0, cell, cx, cy = sheets[lay]
        i0, i1 = np.searchsorted(cx, x - r), np.searchsorted(cx, x + r)
        j0, j1 = np.searchsorted(cy, y - r), np.searchsorted(cy, y + r)
        gx, gy = np.meshgrid(cx[i0:i1], cy[j0:j1])
        c = cell[j0:j1, i0:i1][np.hypot(gx - x, gy - y) <= max(r, 0.71 * h)]
        return c[c >= 0].tolist()

    for key, i in nodes.items():                # vias (and nothing else: the layer's tracks are in the sheet)
        if key[2] in sheets:
            edges += [(i, c, R_TIE, None) for c in cells_under(key[2], key[0], key[1], half[i])]
    edges += [(a, b, r, None) for a, b, r, _ in sheet_edges]

    padnode = {}
    for name, (p, lays) in pads.items():
        padnode[name] = base + len(padnode)
    for key, i in nodes.items():
        for name, (p, lays) in pads.items():
            if key[2] in lays and p.HitTest(pcbnew.VECTOR2I_MM(key[0], key[1]), pcbnew.FromMM(half[i])):
                edges.append((padnode[name], i, R_TIE, None))
    for name, (p, lays) in pads.items():        # a pad on a zone layer (a through-hole pin) ties to the cells it covers
        for lay in lays & set(sheets):
            bb = p.GetBoundingBox()
            for c in cells_under(lay, mm(bb.Centre().x), mm(bb.Centre().y), max(mm(bb.GetWidth()), mm(bb.GetHeight())) / 2):
                gx0, gy0, cell, cx, cy = sheets[lay]
                j, k = np.argwhere(cell == c)[0]
                if p.HitTest(pcbnew.VECTOR2I_MM(float(cx[k]), float(cy[j]))):
                    edges.append((padnode[name], c, R_TIE, None))
    n = base + len(padnode)

    def group(spec):
        names = sorted(p for p in pads if p.split('.')[0] == spec) or spec.split(',')
        missing = [p for p in names if p not in padnode]
        if missing:
            sys.exit(f'not a pad of {net}: {", ".join(missing)}')
        return [padnode[p] for p in names]

    src = group(','.join(source)) if len(source) > 1 else group(source[0])
    loads = [(name, group(name), amps) for name, amps in sinks]
    ties = [(g[0], x) for g in [src] + [g for _, g, _ in loads] for x in g[1:]]
    rows = [a for a, b, _, _ in edges] + [a for a, b in ties]
    cols = [b for a, b, _, _ in edges] + [b for a, b in ties]
    cond = [1 / r for _, _, r, _ in edges] + [1 / R_TIE] * len(ties)
    adj = sp.coo_matrix((cond, (rows, cols)), shape=(n, n)).tocsr()
    adj = adj + adj.T
    _, comp = csgraph.connected_components(adj > 0)
    for name, g, _ in loads:
        if comp[g[0]] != comp[src[0]]:
            sys.exit(f'{name} is not connected to {",".join(source)} in the modelled copper')
    G = sp.diags(np.asarray(adj.sum(axis=1)).ravel()) - adj
    free = [i for i in range(n) if i != src[0] and comp[i] == comp[src[0]]]
    idx = {i: k for k, i in enumerate(free)}
    A = G[free][:, free].tocsc()

    def solve(currents):
        rhs = np.zeros(len(free))
        for g, amps in currents:
            rhs[idx[g[0]]] -= amps
        v = np.zeros(n)
        v[free] = spl.spsolve(A, rhs)
        return v

    v = solve([(g, amps) for _, g, amps in loads])
    total = sum(amps for _, _, amps in loads)
    lay_of = {i: lay for i, (*_, lay) in enumerate(segs)}
    print(f'{net}: {len(segs)} segments, {len(vias)} vias, {len(pads)} pads; copper '
          + ', '.join(f'{k} {v * 1000:.1f} um' for k, v in thick.items()))
    for lay, (_, _, cell, _, _) in sheets.items():
        print(f'  {lay} is a sheet: zone fill + {sum(sl == lay for *_, sl in sheet_segs)} tracks + via pads, '
              f'{(cell >= 0).sum() * h * h:.1f} mm2 in {h} mm cells, {RHO / (thick[lay] * 1e-3) * 1000:.2f} mOhm/sq')
    print(f'\nload case: {total:.2f} A from {",".join(source)}')
    for name, g, amps in loads:
        r2 = -solve([(g, 1.0)])[g[0]]
        print(f'  {name:16} {amps:5.2f} A   drop {-v[g[0]] * 1000:6.1f} mV   (alone: {r2 * 1000:6.1f} mOhm)')

    per_layer = collections.defaultdict(lambda: [0.0, 0.0])
    seg_i = collections.defaultdict(float)
    for a, b, r, si in edges:
        if si is None:
            continue
        i = abs(v[a] - v[b]) / r
        seg_i[si] = max(seg_i[si], i)
        per_layer[lay_of[si]][1] += i * i * r
    for x0, y0, x1, y1, w, lay in segs:
        per_layer[lay][0] += math.hypot(x1 - x0, y1 - y0)
    sheet_loss = collections.defaultdict(float)
    for a, b, r, lay in sheet_edges:
        sheet_loss[lay] += (v[a] - v[b]) ** 2 / r
    loss = sum(p for _, p in per_layer.values()) + sum(sheet_loss.values())
    print('\nper layer:')
    for lay in thick:
        if lay in per_layer:
            length, p = per_layer[lay]
            print(f'  {lay:7} {length:7.1f} mm of track   {p * 1000:6.1f} mW  ({100 * p / loss:4.1f} % of the loss)')
        if lay in sheets:
            p = sheet_loss[lay]
            print(f'  {lay:7} sheet                 {p * 1000:6.1f} mW  ({100 * p / loss:4.1f} % of the loss)')

    for lay, (gx0, gy0, cell, cx, cy) in sheets.items():
        # current per mm of copper width in each cell, from the voltage gradient across it (A/mm = E / R_sq)
        vc = np.where(cell >= 0, v[np.maximum(cell, 0)], np.nan)
        ex = np.full(vc.shape, np.nan)
        ey = np.full(vc.shape, np.nan)
        dxv, dyv = np.diff(vc, axis=1) / h, np.diff(vc, axis=0) / h
        with warnings.catch_warnings():                 # a cell with no neighbour on one axis: its mean is empty
            warnings.simplefilter('ignore', RuntimeWarning)
            ex[:, 1:-1] = np.nanmean([dxv[:, :-1], dxv[:, 1:]], axis=0)
            ey[1:-1, :] = np.nanmean([dyv[:-1, :], dyv[1:, :]], axis=0)
        k = np.hypot(np.nan_to_num(ex), np.nan_to_num(ey)) / (RHO / (thick[lay] * 1e-3))
        k[cell < 0] = 0
        j, i = np.unravel_index(np.argmax(k), k.shape)
        print(f'\n{lay} sheet: current per mm of width, 99th percentile {np.percentile(k[cell >= 0], 99):.2f} A/mm, '
              f'peak {k[j, i]:.2f} A/mm at ({cx[i]:.1f},{cy[j]:.1f}) (a via or a neck); '
              f'drop across it {(np.nanmax(vc) - np.nanmin(vc)) * 1000:.1f} mV')
        if opts['--png']:
            import matplotlib
            matplotlib.use('Agg')
            import matplotlib.pyplot as plt
            fig, ax = plt.subplots(figsize=(14, 9))
            im = ax.imshow(-vc * 1000, origin='upper', cmap='viridis', interpolation='nearest',
                           extent=(gx0, gx0 + cell.shape[1] * h, gy0 + cell.shape[0] * h, gy0))
            fig.colorbar(im, ax=ax, label='drop from the source, mV')
            for name, g, amps in loads + [(','.join(source), src, 0)]:
                for pn in (pads[x][0] for x in pads if padnode[x] in g):
                    pos = pn.GetPosition()
                    ax.plot(mm(pos.x), mm(pos.y), 'r+' if amps else 'w*', ms=10)
                pos = pads[next(x for x in pads if padnode[x] == g[0])][0].GetPosition()
                ax.annotate(f'{name.split(",")[0]} {-v[g[0]] * 1000:.0f} mV' if amps else 'source',
                            (mm(pos.x), mm(pos.y)), color='red' if amps else 'white', fontsize=9,
                            xytext=(4, -6), textcoords='offset points')
            ax.set_title(f'{net} on {lay}: {total:.2f} A, {", ".join(f"{nm}={a:g}" for nm, _, a in loads)}')
            ax.set_xlabel('x, mm')
            ax.set_ylabel('y, mm')
            out = opts['--png'] if len(sheets) == 1 else opts['--png'].replace('.png', f'-{lay}.png')
            fig.savefig(out, dpi=110, bbox_inches='tight')
            print(f'  map: {out}')

    print('\nmost loaded segments (IPC-2221 rise, external chart; inner layers also the internal-chart upper bound):')
    for si, i in sorted(seg_i.items(), key=lambda kv: -kv[1])[:int(opts['--top'])]:
        x0, y0, x1, y1, w, lay = segs[si]
        area = (w / 0.0254) * (thick[lay] / 0.0254)                     # mil^2
        rise = {c: (i / (k * area ** 0.725)) ** (1 / 0.44) for c, k in IPC_K.items()}
        print(f'  {lay:7} w {w:.2f} mm  ({x0:.2f},{y0:.2f})-({x1:.2f},{y1:.2f})  {i:5.2f} A  '
              f'{i / (w * thick[lay]):5.1f} A/mm2  dT ~{rise["outer"]:4.1f} K'
              + (f'  (internal chart <= {rise["inner"]:.0f} K)' if lay.startswith('In') else ''))


if __name__ == '__main__':
    main()
