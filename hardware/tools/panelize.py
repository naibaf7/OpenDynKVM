#!/usr/bin/env python3
"""Build a production panel from a spec for JLCPCB (scratch/panelization.md).

Mouse-bite panel: every board sits in a routed gap inside a frame of our own (two conveyor rails, two side bars,
fillers), held by tabs with mouse bites.  The layout comes from hardware/panel.toml:

  rows        top to bottom; pieces left to right ("typeB@180" = turned 180 degrees); a row's pieces are packed as
              close as the gap rules allow, and space left over becomes frame filler.  A "|" between two pieces puts a
              bar of frame (`frame.bar` mm wide, beyond both pieces' gaps) between them, rail to rail, so that edges
              which face each other without a tab span are held from the bar instead.
  gap         routed gap between a board and its neighbour (JLC: 1.6-2 mm, min 1.2); widened where a part overhangs a
              board edge: a part's body (3D model box, else courtyard) + `clearance` must stay out of every other
              piece.  Where an overhang reaches into the frame, the frame gets a notch; a notch that would leave a
              sliver opens to the outside.
  tabs        bridges across the gap where both sides have a free span: no part, track or via within `keep` of the
              edge.  Mouse bites (JLC): `holes` x `drill` holes at `pitch`, one third of each hole (`inset`) inside the
              board edge; on the board side of a board-to-frame tab, on both sides of a board-to-board tab.
  frame       `rails` (top/bottom, the conveyor edges) and `sides` (left/right bars).  Fiducials (copper / mask, centre
              `fiducials.edge` from the rail's outer edge, on F.Cu and B.Cu) and tooling holes (NPTH, centred in the
              rails), one pair per corner, the bottom-right pair moved inward by `offset` for orientation.  Silkscreen:
              panel title, board names, TOP / BOTTOM, JLC's order-number spot (JLCJLCJLCJLC).

How the boards get in: each board is loaded with pcbnew, rotated and moved with pcbnew's own Rotate/Move (pads, texts,
arcs and zone fills included; zones are not refilled), its outer Edge.Cuts rectangle removed (internal cut-outs stay),
saved, and its items merged into one file under the first board's header (the stack-ups must match).  Nets get the
board name as prefix (kvm/GND), UUIDs are renewed per board.  Designators stay as on the boards (identical silkscreen);
the panel BOM/CPL suffix them (refs in panel.toml) and use tools/make_fab.py's jlc_place, so the JLC corrections apply
to each footprint's panel orientation.

Checks (refuses to write): a piece's keep-out (gap, overhang + clearance) touching another board, a board without tabs
on two opposite sides or without any tab to the frame, a body past the panel's bounding box, panel outside 70-250 mm, stack-ups that differ.  After
writing, the panel is reloaded and compared per board with its source: footprints, tracks, vias, copper area per zone
layer.

Run from hardware/:   uv run tools/panelize.py [--spec spec.toml] [--dry-run] [--skip-fab] [--render]
Outputs: panel.kicad_pcb (+ .kicad_pro / .kicad_dru with the boards' net classes and rules), bom/panel/jlcpcb_{bom,cpl}{,_nobt}.csv, fab/panel/, panel_gerbers.zip, render/panel-*.png
"""
import argparse
import csv
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tomllib
import uuid
from datetime import date

import pcbnew
from shapely import affinity
from shapely.geometry import Point, box as sbox
from shapely.ops import unary_union

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_fab  # noqa: E402  (jlc_place, on_bottom, natural, CORR)
from sexpr import board_stackup  # noqa: E402

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

BUILD = os.path.join(HERE, 'tools', 'build', 'panel')
MODELS = json.load(open(os.path.join(HERE, 'tools', 'models_3d.json')))
ORIGIN = (50.0, 30.0)          # panel top-left in the .kicad_pcb (mm)
STEP = 0.05                    # layout search step (mm)
MITRE = 2                      # shapely join_style: mitre (keeps rectangles rectangular)
HEADER = {'version', 'generator', 'generator_version', 'general', 'paper', 'title_block', 'layers', 'setup',
          'property'}
TAIL = {'embedded_fonts', 'embedded_files'}


def mm(v):
    return pcbnew.ToMM(v)


def iu(v):
    return pcbnew.FromMM(v)


def vec(x, y):
    return pcbnew.VECTOR2I(iu(x), iu(y))


# ── source boards ─────────────────────────────────────────────────────────────

class Source:
    """One board file: outline, part bodies and copper near the edges, in its own coordinates."""

    def __init__(self, name):
        self.name = name
        self.path = os.path.join(HERE, f'{name}.kicad_pcb')
        pcb = pcbnew.LoadBoard(self.path)
        edges = [d for d in pcb.GetDrawings() if d.GetLayer() == pcbnew.Edge_Cuts]
        pts = [(mm(p.x), mm(p.y)) for d in edges for p in (d.GetStart(), d.GetEnd())]
        self.X0, self.Y0 = min(p[0] for p in pts), min(p[1] for p in pts)
        self.X1, self.Y1 = max(p[0] for p in pts), max(p[1] for p in pts)
        self.W, self.H = self.X1 - self.X0, self.Y1 - self.Y0
        on_box = lambda x, y: min(abs(x - self.X0), abs(x - self.X1), abs(y - self.Y0), abs(y - self.Y1)) < 1e-3
        self.outer = [d for d in edges if d.GetShape() == pcbnew.SHAPE_T_SEGMENT and
                      all(on_box(mm(p.x), mm(p.y)) for p in (d.GetStart(), d.GetEnd()))]
        if len(self.outer) != 4:
            raise SystemExit(f'{name}: outline is not a plain rectangle ({len(self.outer)} edge lines on it)')
        self.bodies = []     # (x0, y0, x1, y1): what physically sits there (gap rule)
        self.keeps = []      # bodies and courtyards and copper: where no tab may go
        for fp in pcb.GetFootprints():
            crt = None
            for lay in (pcbnew.F_CrtYd, pcbnew.B_CrtYd):
                c = fp.GetCourtyard(lay)
                if c.OutlineCount():
                    bb = c.BBox()
                    r = (mm(bb.GetX()), mm(bb.GetY()), mm(bb.GetRight()), mm(bb.GetBottom()))
                    crt = r if crt is None else (min(crt[0], r[0]), min(crt[1], r[1]), max(crt[2], r[2]),
                                                 max(crt[3], r[3]))
            body = self._model_box(fp)
            pads = fp.GetBoundingBox(False)  # pads and graphics, no texts
            pad_r = None
            if fp.Pads():
                xs, ys = [], []
                for p in fp.Pads():
                    bb = p.GetBoundingBox()
                    xs += [mm(bb.GetX()), mm(bb.GetRight())]
                    ys += [mm(bb.GetY()), mm(bb.GetBottom())]
                pad_r = (min(xs), min(ys), max(xs), max(ys))
            phys = body or crt or pad_r
            if phys is None:
                continue
            if pad_r:
                phys = (min(phys[0], pad_r[0]), min(phys[1], pad_r[1]), max(phys[2], pad_r[2]),
                        max(phys[3], pad_r[3]))
            self.bodies.append((fp.GetReference(), phys, crt))
            # a bare unplated hole (mounting hole) keeps tabs off the hole itself, not off its courtyard (the screw
            # head's footprint on the surface): mouse bites reach only `inset` into the board
            bare_hole = fp.Pads() and all(p.GetAttribute() == pcbnew.PAD_ATTRIB_NPTH for p in fp.Pads())
            for r in ((pad_r,) if bare_hole else (phys, crt)):
                if r:
                    self.keeps.append(r)
            del pads
        for t in pcb.GetTracks():
            bb = t.GetBoundingBox()
            self.keeps.append((mm(bb.GetX()), mm(bb.GetY()), mm(bb.GetRight()), mm(bb.GetBottom())))
        self.n_fp = len(pcb.GetFootprints())
        self.stats = board_stats(pcb, lambda net: True, lambda fp: True)

    @staticmethod
    def _model_box(fp):
        """The part's 3D body box (tools/models_3d.json, y up) in board coordinates; top-side parts only."""
        lcsc = fp.GetFieldText('LCSC') if fp.HasField('LCSC') else ''
        box = MODELS.get(lcsc, {}).get('box')
        if not box or fp.IsFlipped():
            return None
        a = math.radians(fp.GetOrientationDegrees())
        p = fp.GetPosition()
        px, py = mm(p.x), mm(p.y)
        xs, ys = [], []
        for lx in box[0:2]:
            for by in box[2:4]:
                ly = -by
                xs.append(px + lx * math.cos(a) + ly * math.sin(a))
                ys.append(py - lx * math.sin(a) + ly * math.cos(a))
        return (min(xs), min(ys), max(xs), max(ys))


def board_stats(pcb, net_ok, fp_ok):
    tracks = [t for t in pcb.GetTracks() if net_ok(t.GetNetname())]
    vias = sum(1 for t in tracks if t.Type() == pcbnew.PCB_VIA_T)
    area = {}
    for z in pcb.Zones():
        if not net_ok(z.GetNetname()):
            continue
        for lay in z.GetLayerSet().Seq():
            if z.HasFilledPolysForLayer(lay):
                area[pcb.GetLayerName(lay)] = area.get(pcb.GetLayerName(lay), 0.0) + \
                    z.GetFilledPolysList(lay).Area() / 1e12
    return {'footprints': sum(1 for fp in pcb.GetFootprints() if fp_ok(fp)), 'tracks': len(tracks) - vias,
            'vias': vias, 'area': {k: round(v, 2) for k, v in sorted(area.items())}}


# ── placement geometry ────────────────────────────────────────────────────────

class Placed:
    """A source board at a rotation, its geometry built once at the origin and moved by translation."""

    def __init__(self, src, deg, spec):
        if deg % 90:
            raise SystemExit(f'{src.name}@{deg}: only multiples of 90 degrees')
        self.src, self.deg = src, deg % 360
        self.w, self.h = (src.W, src.H) if self.deg in (0, 180) else (src.H, src.W)
        self.x = self.y = 0.0
        R = sbox(0, 0, self.w, self.h)
        over = []
        for ref, phys, _ in src.bodies:
            g = sbox(*self._rect(phys))
            if not g.within(R):
                over.append(g.difference(R))
        self._over = unary_union(over) if over else None     # body parts outside the board
        clear = spec['clearance']
        self._keepout = unary_union([R.buffer(spec['gap'], join_style=MITRE)] +
                                    ([self._over.buffer(clear, join_style=MITRE)] if self._over else []))
        near = R.exterior.buffer(spec['tabs']['keep'] + spec['tabs']['width'] + 1)
        self._keeps = unary_union([g for g in (sbox(*self._rect(r)) for r in src.keeps) if g.intersects(near)])
        self._R = R

    def _pt(self, x, y):
        """Source coordinates -> panel coordinates relative to this board's top-left (pcbnew's rotation sense)."""
        s = self.src
        dx, dy = x - (s.X0 + s.W / 2), y - (s.Y0 + s.H / 2)
        a = math.radians(self.deg)
        return (self.w / 2 + dx * math.cos(a) + dy * math.sin(a), self.h / 2 - dx * math.sin(a) + dy * math.cos(a))

    def _rect(self, r):
        pts = [self._pt(x, y) for x in (r[0], r[2]) for y in (r[1], r[3])]
        return (min(p[0] for p in pts), min(p[1] for p in pts), max(p[0] for p in pts), max(p[1] for p in pts))

    def at(self, x, y):
        self.x, self.y = x, y
        return self

    def _t(self, g):
        return affinity.translate(g, self.x, self.y) if g is not None else None

    @property
    def R(self):
        return self._t(self._R)

    @property
    def over(self):
        return self._t(self._over)

    @property
    def keepout(self):
        return self._t(self._keepout)

    @property
    def keeps(self):
        return self._t(self._keeps)

    def solid(self):
        return unary_union([self.R] + ([self.over] if self.over is not None else []))

    def panel_pt(self, x, y):
        px, py = self._pt(x, y)
        return px + self.x, py + self.y


def clash(a, b, gap, clear):
    """Boards closer than the gap, or an overhanging body (+ clearance) reaching the other board or its bodies."""
    if a.R.distance(b.R) < gap - 1e-6:
        return True
    for p, q in ((a, b), (b, a)):
        if p.over is not None and p.over.buffer(clear, join_style=MITRE).intersection(q.solid()).area > 1e-6:
            return True
    return False


def layout(spec, sources):
    """Pack the rows: each piece as far left / each row as far up as the gap rules allow.  Rows listed in
    spec['center_rows'] are shifted horizontally to centre on the panel once the width is known."""
    rails, sides, gap = spec['frame']['rails'], spec['frame']['sides'], spec['gap']
    bar = spec['frame'].get('bar', sides)
    clear = spec['clearance']
    center_rows = set(spec.get('center_rows', []))
    placed, row_of, y0 = [], {}, rails + gap
    for ri, row in enumerate(spec['rows']):
        pieces = [Placed(sources[n], d, spec) for n, d in row]
        y = y0
        while True:
            x = sides + gap
            for i, p in enumerate(pieces):
                if i in spec['bars'][ri]:      # a bar before this piece: both keep-outs stay off it
                    x = max(x, pieces[i - 1].keepout.bounds[2] + bar - p.at(0, 0).keepout.bounds[0])
                p.at(x, y)
                while any(clash(p, q, gap, clear) for q in pieces[:i]):
                    p.at(p.x + STEP, y)
                x = p.x + p.w + gap
            if not any(clash(p, q, gap, clear) for p in pieces for q in placed):
                break
            y += STEP
            if y > y0 + 50:
                raise SystemExit('layout: a row finds no place within 50 mm')
        placed += pieces
        for p in pieces:
            row_of[p] = ri
        y0 = max(p.y + p.h for p in placed) + gap
    W = math.ceil((max(p.x + p.w for p in placed) + gap + sides) * 10) / 10
    # centred rows: shift the row's pieces (the overhang included) into the middle of the panel's span
    for ri in center_rows:
        row_pieces = [p for p in placed if row_of[p] == ri]
        x0 = min(p.solid().bounds[0] for p in row_pieces)
        right = max(p.solid().bounds[2] for p in row_pieces)
        span = (W - sides - gap) - (sides + gap)
        shift = (span - (right - x0)) / 2 - (x0 - sides - gap)
        if abs(shift) < 1e-6:
            continue
        for p in row_pieces:
            p.at(p.x + shift, p.y)
    W = math.ceil((max(p.x + p.w for p in placed) + gap + sides) * 10) / 10
    H = math.ceil((max(p.y + p.h for p in placed) + gap + rails) * 10) / 10
    return placed, W, H


def frame_material(placed, W, H, sliver):
    """Panel rectangle minus every board's keep-out; slivers and loose islands removed."""
    panel = sbox(0, 0, W, H)
    frame = panel.difference(unary_union([p.keepout for p in placed]))
    frame = frame.buffer(-sliver / 2, join_style=MITRE).buffer(sliver / 2, join_style=MITRE).intersection(panel)
    parts = list(getattr(frame, 'geoms', [frame]))
    kept = [g for g in parts if g.distance(panel.exterior) < 1e-6]
    dropped = [g for g in parts if g.distance(panel.exterior) >= 1e-6]
    return unary_union(kept), dropped


# ── tabs ──────────────────────────────────────────────────────────────────────

SIDES = {'N': ((0, -1), 'x'), 'S': ((0, 1), 'x'), 'W': ((-1, 0), 'y'), 'E': ((1, 0), 'y')}
OPPOSITE = {'N': 'S', 'S': 'N', 'E': 'W', 'W': 'E'}


def edge_frame(p, side):
    """(fixed coordinate of the edge, along-axis start, along-axis end) in panel coordinates."""
    R = p.R.bounds
    if side == 'N':
        return R[1], R[0], R[2]
    if side == 'S':
        return R[3], R[0], R[2]
    if side == 'W':
        return R[0], R[1], R[3]
    return R[2], R[1], R[3]


def to_xy(side, fixed, along, out):
    (nx, ny), axis = SIDES[side]
    return (along, fixed + ny * out) if axis == 'x' else (fixed + nx * out, along)


def make_tabs(spec, placed, frame):
    """Tabs placed symmetrically: on every edge the tab centres mirror about the edge's midpoint, and opposite edges of
    a board share one pattern where both edges allow it (then the board's tabs are symmetric about both centre lines).
    An edge that cannot mirror a position gets no tab there.  A board-to-board bridge is widened (up to `max_holes`)
    as far as its window allows, since it carries both boards."""
    t = spec['tabs']
    w, keep, max_len, quantum = t['width'], t['keep'], t.get('max_len', 8.0), 0.25
    blocked = unary_union([p.keeps for p in placed] + [p.over for p in placed if p.over is not None])
    tabs = []

    def candidate(p, side, c, width):
        others = [q for q in placed if q is not p]
        fixed, _, _ = edge_frame(p, side)

        def probe(along):
            d = 0.0
            while d <= max_len:
                pt = Point(*to_xy(side, fixed, along, d + STEP))
                if frame.contains(pt):
                    return d, None
                for q in others:
                    if q.R.contains(pt):
                        return d, q
                d += STEP
            return None

        hits = [probe(c - width / 2 + 0.2), probe(c), probe(c + width / 2 - 0.2)]
        if any(h is None for h in hits) or len({id(h[1]) for h in hits}) != 1:
            return None
        length = max(h[0] for h in hits) + STEP

        def span_rect(out):
            a, b = to_xy(side, fixed, c - width / 2, 0), to_xy(side, fixed, c + width / 2, out)
            return sbox(min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1]))
        # keep-out measured from both board edges; the tab itself reaches 0.3 mm into the far piece
        if span_rect(length).buffer(keep, join_style=MITRE).intersects(blocked):
            return None
        rect = span_rect(length + 0.3)
        if any(rect.intersects(q.R) for q in others if q is not hits[0][1]):
            return None
        return {'board': p, 'side': side, 'center': c, 'far': hits[0][1], 'rect': rect, 'length': length,
                'width': width, 'holes': max(t['holes'], int(round(width / t['pitch'])))}

    def existing(p, side):
        """Tabs already on this edge (placed from the neighbour's side), by position along the edge."""
        _, a0, _ = edge_frame(p, side)
        return [tb for tb in tabs if (tb['far'] is p and OPPOSITE[tb['side']] == side) or
                (tb['board'] is p and tb['side'] == side)]

    def sym_ok(p, side, u, L, a0):
        """Position u (from the edge start) and its mirror L - u both take a tab."""
        return all(candidate(p, side, a0 + v, w) for v in {round(u, 3), round(L - u, 3)})

    def pattern(sides_ok, L, n, taken):
        """The better of a centred and a pairs-only symmetric layout (more tabs, then wider spread)."""
        options = [_pattern(sides_ok, L, n, taken, centre) for centre in (True, False)]
        return max(options, key=lambda o: (len(o), max(o) - min(o) if o else 0))

    def _pattern(sides_ok, L, n, taken, centre):
        """Up to n positions, symmetric about L/2, spaced >= w + 1, as close to an even spread as the edges allow;
        `taken` positions (an existing bridge) are kept and count."""
        chosen = list(taken)
        mid = L / 2
        def free(u):
            return all(abs(u - v) >= w + 1 for v in chosen)
        if centre and not any(abs(v - mid) < 1e-6 for v in chosen):   # (a bridge may already sit at the centre)
            if not (free(mid) and sides_ok(mid)):
                return []                      # no centre tab: the pairs-only layout is the even one
            chosen.append(mid)
        k = 1
        while len(chosen) < n and k <= n:
            ideal = mid - (k if centre else k - 0.5) * L / n     # an even spread: centres at (i + 0.5) L / n
            best = None
            for j in range(int(mid / quantum) + 1):
                u = j * quantum
                if u < w / 2 + 0.5 or not free(u) or not free(L - u) or abs(u - (L - u)) < w + 1:
                    continue
                if sides_ok(u):
                    if best is None or abs(u - ideal) <= abs(best - ideal):   # a tie goes away from the corner
                        best = u
            if best is not None and len(chosen) + 2 <= max(n, 2):
                chosen += [best, L - best]
            k += 1
        return sorted(chosen)

    for p in placed:
        for pair in (('N', 'S'), ('W', 'E')):
            frames = [edge_frame(p, s) for s in pair]
            L = frames[0][2] - frames[0][1]
            n = max(2, math.ceil(L / t['every']))
            taken = {s: [tb['center'] - f[1] for tb in existing(p, s)] for s, f in zip(pair, frames)}
            both = lambda u: all(sym_ok(p, s, u, L, f[1]) or any(abs(u - v) < 1e-6 or abs(L - u - v) < 1e-6
                                                                    for v in taken[s])
                                 for s, f in zip(pair, frames))
            common = pattern(both, L, n, [u for s in pair for u in taken[s]])
            # opposite edges that both face the frame carry the same pattern (the board symmetric about both centre
            # lines); with a bridge on one of them, each edge also takes what it alone allows
            shared = bool(common) and not any(taken[s] for s in pair) and all(
                (c := candidate(p, s, f[1] + common[0], w)) is not None and c['far'] is None for s, f in zip(pair, frames))
            for s, f in zip(pair, frames):
                own = common if shared else pattern(lambda u, s=s, f=f: sym_ok(p, s, u, L, f[1]), L, n,
                              [u for u in common if sym_ok(p, s, u, L, f[1]) or u in taken[s]])
                for u in own:
                    if any(abs(u - v) < 1e-6 for v in taken[s]):
                        continue
                    tab = candidate(p, s, f[1] + u, w)
                    if tab is None:
                        continue
                    if tab['far'] is not None:      # a bridge: as wide as its window allows
                        for holes in range(t.get('max_holes', 8), t['holes'], -1):
                            wide = candidate(p, s, f[1] + u, holes * t['pitch'])
                            if wide:
                                tab = wide
                                break
                    if not any(tab['rect'].buffer(1.0).intersects(x['rect']) for x in tabs):
                        tabs.append(tab)
                        taken[s].append(u)
    # a board tied to the frame on one edge only (the rest of its hold is a bridge) gets that edge twice as dense,
    # still symmetric, so it is held about as well as a neighbour framed on two edges
    for p in placed:
        framed = {tb['side'] for tb in tabs if tb['board'] is p and tb['far'] is None}
        if len(framed) != 1:
            continue
        s = framed.pop()
        _, a0, a1 = edge_frame(p, s)
        L = a1 - a0
        tabs[:] = [tb for tb in tabs if not (tb['board'] is p and tb['side'] == s and tb['far'] is None)]
        for u in pattern(lambda u: sym_ok(p, s, u, L, a0), L, max(2, math.ceil(2 * L / t['every'])), []):
            tab = candidate(p, s, a0 + u, w)
            if tab and not any(tab['rect'].buffer(1.0).intersects(x['rect']) for x in tabs):
                tabs.append(tab)
    # extra tabs named in panel.toml (after the symmetric pattern, on top of it): [[board, board edge, mm from the edge's W end (N/S) or N end (E/W)], ...],
    # in the board's own coordinates; each must pass the same rules
    for name, bside, off in spec.get('extra_tabs', []):
        p = next(q for q in placed if q.src.name == name)
        sx = {'N': (p.src.X0 + off, p.src.Y0), 'S': (p.src.X0 + off, p.src.Y1),
              'W': (p.src.X0, p.src.Y0 + off), 'E': (p.src.X1, p.src.Y0 + off)}[bside]
        px, py = p.panel_pt(*sx)
        x0, y0, x1, y1 = p.R.bounds
        side = min(((abs(py - y0), 'N'), (abs(py - y1), 'S'), (abs(px - x0), 'W'), (abs(px - x1), 'E')))[1]
        tab = candidate(p, side, px if side in 'NS' else py, w)
        if tab is None or any(tab['rect'].buffer(1.0).intersects(x['rect']) for x in tabs):
            raise SystemExit(f'extra tab {name} {bside} {off} mm: no room (parts, tracks or another tab)')
        tabs.append(tab)
    return tabs


def tab_sides(tabs, p):
    sides = {tb['side'] for tb in tabs if tb['board'] is p}
    sides |= {OPPOSITE[tb['side']] for tb in tabs if tb['far'] is p}
    return sides


def bite_holes(spec, tab):
    """Mouse-bite hole centres for a tab: on its board's edge, and on the far board's edge if there is one."""
    t = spec['tabs']
    off = t['drill'] / 2 - t['inset']              # hole centre outside the board edge
    n = tab.get('holes', t['holes'])
    rows = []
    p, side = tab['board'], tab['side']
    fixed, _, _ = edge_frame(p, side)
    rows.append([to_xy(side, fixed, tab['center'] + (k - (n - 1) / 2) * t['pitch'], off) for k in range(n)])
    if tab['far'] is not None:
        fside = OPPOSITE[side]
        ffixed, _, _ = edge_frame(tab['far'], fside)
        rows.append([to_xy(fside, ffixed, tab['center'] + (k - (n - 1) / 2) * t['pitch'], off) for k in range(n)])
    return rows


# ── markings ──────────────────────────────────────────────────────────────────

def corner_marks(spec, frame, W, H, tabs):
    """Fiducial and tooling hole per corner; the bottom-right pair moved inward by `offset`."""
    f, tl = spec['fiducials'], spec['tooling']
    rails = spec['frame']['rails']
    avoid = unary_union([tb['rect'] for tb in tabs]) if tabs else None
    marks = []
    for corner, (sx, top) in {'TL': (1, True), 'TR': (-1, True), 'BL': (1, False), 'BR': (-1, False)}.items():
        extra = f['offset'] if corner == 'BR' else 0.0
        x0 = 0 if sx > 0 else W
        y_hole = rails / 2 if top else H - rails / 2
        y_fid = f['edge'] if top else H - f['edge']
        hole = fid = None
        d = tl.get('inset', 4.0) + extra
        while d < W / 2 and hole is None:
            g = Point(x0 + sx * d, y_hole).buffer(tl['drill'] / 2 + 0.5)
            if g.within(frame) and not (avoid and g.intersects(avoid)):
                hole = (x0 + sx * d, y_hole)
            d += 0.25
        d = abs(hole[0] - x0) + tl['drill'] / 2 + f['mask'] / 2 + 1.0
        while d < W / 2 and fid is None:
            g = Point(x0 + sx * d, y_fid).buffer(f['mask'] / 2 + 0.1)
            if g.within(frame) and not (avoid and g.intersects(avoid)):
                fid = (x0 + sx * d, y_fid)
            d += 0.25
        if hole is None or fid is None:
            raise SystemExit(f'no room for the {corner} fiducial / tooling hole on the frame')
        marks.append((corner, hole, fid))
    return marks


def text_box(x, y, text, size):
    w, h = len(text) * size * 0.95, size * 1.5
    return sbox(x - w / 2, y - h / 2, x + w / 2, y + h / 2)


def place_labels(spec, frame, placed, W, H, taken):
    """Title on the top rail, the order-number spot and the stack-up on the bottom rail, a name beside each board,
    TOP / BOTTOM.  Each goes where its box fits on the frame clear of everything placed before."""
    rails = spec['frame']['rails']
    room = frame.buffer(-0.4, join_style=MITRE)
    labels = []

    def put(text, cands, size, layer='F'):
        for x, y in cands:
            b = text_box(x, y, text, size)
            if b.within(room) and not b.intersects(taken):
                labels.append((text, x, y, size, layer))
                return unary_union([taken, b.buffer(0.5)])
        print(f'  note: no room for the label "{text}"')
        return taken

    xs = [W * k / 40 for k in range(4, 37)]
    xs.sort(key=lambda x: abs(x - W / 2))
    taken = put(f'{spec.get('title', 'Panel')}  {date.today().isoformat()}', [(x, rails / 2) for x in xs], 1.2)
    names = spec.get('labels', {})
    for p in placed:
        text = names.get(p.src.name, p.src.name.upper())
        x0, y0, x1, y1 = p.R.bounds
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        cands = []
        for d in [k * 0.5 for k in range(2, 40)]:
            cands += [(cx, y1 + d), (cx, y0 - d), (x1 + d + len(text), cy), (x0 - d - len(text), cy)]
        taken = put(text, cands, 1.5)
    taken = put('JLCJLCJLCJLC', [(x, H - rails / 2) for x in sorted(xs, key=lambda x: abs(x - W / 3))], 1.0)
    taken = put('JLC04161H-3313 ENIG 1.6 mm', [(x, H - rails / 2) for x in sorted(xs, key=lambda x: abs(x - 2 * W / 3))],
                1.0)
    for text, layer in (('TOP', 'F'), ('BOTTOM', 'B')):
        taken = put(text, [(x, H - rails / 2) for x in sorted(xs, key=lambda x: -abs(x - W / 2))], 1.0, layer)
    return labels


# ── writing the board ─────────────────────────────────────────────────────────

def top_children(text):
    """The top-level s-expressions of a .kicad_pcb as (tag, text) pairs."""
    out, depth, start, i, n = [], 0, None, 0, len(text)
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            if ch == '\\':
                i += 1
            elif ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
        elif ch == '(':
            depth += 1
            if depth == 2:
                start = i
        elif ch == ')':
            if depth == 2:
                body = text[start:i + 1]
                out.append((re.match(r'\(([A-Za-z_]+)', body).group(1), body))
            depth -= 1
        i += 1
    return out


def transformed_items(p, tmpdir):
    """The board's items moved to its panel place by pcbnew, nets prefixed, UUIDs renewed."""
    s = p.src
    pcb = pcbnew.LoadBoard(s.path)    # (no pcb.Remove(): it breaks pcbnew's SWIG types for the whole process)
    centre = vec(s.X0 + s.W / 2, s.Y0 + s.H / 2)
    ang = pcbnew.EDA_ANGLE(p.deg, pcbnew.DEGREES_T)
    cx, cy = p.panel_pt(s.X0 + s.W / 2, s.Y0 + s.H / 2)
    move = vec(cx + ORIGIN[0] - (s.X0 + s.W / 2), cy + ORIGIN[1] - (s.Y0 + s.H / 2))
    items = list(pcb.GetFootprints()) + list(pcb.GetTracks()) + list(pcb.Zones()) + list(pcb.GetDrawings())
    # the check: a footprint must land where the layout geometry puts it
    probe = pcb.GetFootprints()[0]
    want = p.panel_pt(mm(probe.GetPosition().x), mm(probe.GetPosition().y))
    for it in items:
        if p.deg:
            it.Rotate(centre, ang)
        it.Move(move)
    got = (mm(probe.GetPosition().x) - ORIGIN[0], mm(probe.GetPosition().y) - ORIGIN[1])
    if math.hypot(got[0] - want[0], got[1] - want[1]) > 1e-3:
        raise SystemExit(f'{s.name}: transform mismatch at {probe.GetReference()}: {got} vs {want}')
    path = os.path.join(tmpdir, f'{s.name}.kicad_pcb')
    pcbnew.SaveBoard(path, pcb)
    text = open(path).read()
    children = top_children(text)
    ids = {}
    renew = lambda m: '(uuid "%s")' % ids.setdefault(m.group(1), str(uuid.uuid4()))
    x0, y0, x1, y1 = p.R.bounds
    x0, x1, y0, y1 = x0 + ORIGIN[0], x1 + ORIGIN[0], y0 + ORIGIN[1], y1 + ORIGIN[1]
    on_rect = lambda x, y: min(abs(x - x0), abs(x - x1), abs(y - y0), abs(y - y1)) < 1e-3
    items, dropped = [], 0
    for tag, body in children:
        if tag in HEADER or tag in TAIL or tag == 'net':
            continue
        if tag == 'gr_line' and '(layer "Edge.Cuts")' in body:     # the outer outline: the frame replaces it
            pts = [tuple(map(float, m)) for m in re.findall(r'\((?:start|end) ([-\d.]+) ([-\d.]+)\)', body)]
            if len(pts) == 2 and all(on_rect(*q) for q in pts):
                dropped += 1
                continue
        body = re.sub(r'\(net "', f'(net "{s.name}/', body)
        body = re.sub(r'\(uuid "([^"]+)"\)', renew, body)
        items.append(body)
    if dropped != 4:
        raise SystemExit(f'{s.name}: found {dropped} outer outline lines after the transform, expected 4')
    return children, items


def npth_footprint(board, ref, holes, drill):
    fp = pcbnew.FOOTPRINT(board)
    fp.SetReference(ref)
    fp.SetValue('NPTH')
    fp.Reference().SetVisible(False)
    fp.Value().SetVisible(False)
    fp.SetAttributes(pcbnew.FP_EXCLUDE_FROM_BOM | pcbnew.FP_EXCLUDE_FROM_POS_FILES | pcbnew.FP_BOARD_ONLY)
    board.Add(fp)
    fp.SetPosition(vec(holes[0][0] + ORIGIN[0], holes[0][1] + ORIGIN[1]))
    for x, y in holes:
        pad = pcbnew.PAD(fp)
        pad.SetAttribute(pcbnew.PAD_ATTRIB_NPTH)
        pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CIRCLE)
        pad.SetSize(pcbnew.F_Cu, vec(drill, drill))
        pad.SetDrillSize(vec(drill, drill))
        pad.SetLayerSet(pad.UnplatedHoleMask())
        pad.SetNumber('')
        fp.Add(pad)
        pad.SetPosition(vec(x + ORIGIN[0], y + ORIGIN[1]))
    return fp


def fiducial(board, ref, x, y, copper, mask, bottom):
    fp = pcbnew.FOOTPRINT(board)
    fp.SetReference(ref)
    fp.SetValue('Fiducial')
    fp.Reference().SetVisible(False)
    fp.Value().SetVisible(False)
    fp.SetAttributes(pcbnew.FP_SMD | pcbnew.FP_EXCLUDE_FROM_BOM | pcbnew.FP_EXCLUDE_FROM_POS_FILES |
                     pcbnew.FP_BOARD_ONLY)
    pad = pcbnew.PAD(fp)
    pad.SetAttribute(pcbnew.PAD_ATTRIB_SMD)
    pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CIRCLE)
    pad.SetSize(pcbnew.F_Cu, vec(copper, copper))
    ls = pcbnew.LSET()
    ls.AddLayer(pcbnew.F_Cu)
    ls.AddLayer(pcbnew.F_Mask)
    pad.SetLayerSet(ls)
    pad.SetLocalSolderMaskMargin(iu((mask - copper) / 2))
    pad.SetNumber('1')
    fp.Add(pad)
    board.Add(fp)
    fp.SetPosition(vec(x + ORIGIN[0], y + ORIGIN[1]))
    if bottom:
        fp.Flip(fp.GetPosition(), pcbnew.FLIP_DIRECTION_LEFT_RIGHT)
    return fp


def add_text(board, text, x, y, size, bottom):
    t = pcbnew.PCB_TEXT(board)
    t.SetText(text)
    t.SetLayer(pcbnew.B_SilkS if bottom else pcbnew.F_SilkS)
    t.SetTextSize(vec(size, size))
    t.SetTextThickness(iu(max(0.12, size * 0.15)))
    t.SetPosition(vec(x + ORIGIN[0], y + ORIGIN[1]))
    if bottom:
        t.SetMirrored(True)
    board.Add(t)


def add_outline(board, outline):
    rings = []
    for g in getattr(outline, 'geoms', [outline]):
        rings += [g.exterior] + list(g.interiors)
    n = 0
    for ring in rings:
        pts = list(ring.coords)
        for a, b in zip(pts, pts[1:]):
            if math.hypot(b[0] - a[0], b[1] - a[1]) < 1e-4:
                continue
            s = pcbnew.PCB_SHAPE(board, pcbnew.SHAPE_T_SEGMENT)
            s.SetStart(vec(a[0] + ORIGIN[0], a[1] + ORIGIN[1]))
            s.SetEnd(vec(b[0] + ORIGIN[0], b[1] + ORIGIN[1]))
            s.SetLayer(pcbnew.Edge_Cuts)
            s.SetWidth(iu(0.05))
            board.Add(s)
            n += 1
    return len(rings), n


# ── project and rules, so a DRC of the panel judges each board by its own rules ─

def write_project(spec, placed, out):
    """panel.kicad_pro: the first board's project with every board's net-class patterns and assignments, prefixed
    with the board name like the panel's nets; panel.kicad_dru: the boards' custom rules, merged."""
    base = os.path.splitext(out)[0]
    pro, patterns, assigned, rules = None, [], {}, []
    for name in dict.fromkeys(p.src.name for p in placed):
        d = json.load(open(os.path.join(HERE, f'{name}.kicad_pro')))
        pro = pro or d
        ns = d['net_settings']
        for pat in ns.get('netclass_patterns') or []:
            patterns.append({**pat, 'pattern': f'{name}/{pat["pattern"]}'})
        for net, cls in (ns.get('netclass_assignments') or {}).items():
            assigned[f'{name}/{net}'] = cls
        dru = os.path.join(HERE, f'{name}.kicad_dru')
        if os.path.exists(dru):
            for rule in re.findall(r'\(rule .*?\n\s*\(constraint[^\n]*\)\)', open(dru).read(), re.S):
                if rule not in rules:
                    rules.append(rule)
    pro['net_settings']['netclass_patterns'] = patterns
    pro['net_settings']['netclass_assignments'] = assigned or None
    pro['meta']['filename'] = os.path.basename(base) + '.kicad_pro'
    json.dump(pro, open(base + '.kicad_pro', 'w'), indent=2)
    with open(base + '.kicad_dru', 'w') as f:
        f.write('(version 1)\n' + '\n'.join(rules) + '\n')
    return len(patterns), len(rules)


# ── BOM / CPL ─────────────────────────────────────────────────────────────────

def owner(placed, fp):
    pos = fp.GetPosition()
    pt = Point(mm(pos.x) - ORIGIN[0], mm(pos.y) - ORIGIN[1])
    for p in placed:
        if p.R.buffer(1.0).contains(pt):
            return p
    return None


def write_bom_cpl(spec, board, placed, H):
    corr = json.load(open(make_fab.CORR))
    ox, oy = ORIGIN[0], ORIGIN[1] + H
    suffix = spec.get('refs', {})
    rows, groups = [], {}
    for fp in board.GetFootprints():
        lcsc = fp.GetFieldText('LCSC') if fp.HasField('LCSC') else ''
        if not lcsc:
            continue
        p = owner(placed, fp)
        if p is None:
            raise SystemExit(f'{fp.GetReference()} ({lcsc}) lies on no board')
        ref = fp.GetReference() + suffix.get(p.src.name, '_' + p.src.name)
        fit = fp.GetFieldText('Fit') if fp.HasField('Fit') else ''
        groups.setdefault((fp.GetFPID().GetLibItemName().wx_str(), lcsc), []).append((ref, fp.GetValue(), fit))
        qx, qy, rot = make_fab.jlc_place(fp, lcsc, corr)
        side = 'Bottom' if make_fab.on_bottom(fp) else 'Top'
        rows.append((ref, qx - ox, oy - qy, side, rot, fit))
    refs = [r[0] for r in rows]
    if len(refs) != len(set(refs)):
        raise SystemExit('panel designators are not unique: check refs in panel.toml')
    out = os.path.join(HERE, 'bom', spec['name'])
    os.makedirs(out, exist_ok=True)
    bt = sum(1 for r in rows if r[5] == 'BT')
    variants = [('', lambda fit: True)] + ([('_nobt', lambda fit: fit != 'BT')] if bt else [])
    for sfx, keep in variants:
        with open(os.path.join(out, f'jlcpcb_bom{sfx}.csv'), 'w', newline='') as f:
            w = csv.writer(f)
            w.writerow(['Comment', 'Designator', 'Footprint', 'LCSC Part #'])
            for (fpname, lcsc), items in sorted(groups.items(), key=lambda kv: kv[0][1]):
                items = [(r, v) for r, v, fit in items if keep(fit)]
                if items:
                    w.writerow(['/'.join(sorted({v for _, v in items})),
                                ','.join(sorted((r for r, _ in items), key=make_fab.natural)), fpname, lcsc])
        with open(os.path.join(out, f'jlcpcb_cpl{sfx}.csv'), 'w', newline='') as f:
            w = csv.writer(f)
            w.writerow(['Designator', 'Mid X', 'Mid Y', 'Layer', 'Rotation'])
            for ref, x, y, layer, rot, fit in sorted(rows, key=lambda r: make_fab.natural(r[0])):
                if keep(fit):
                    w.writerow([ref, f'{x:.3f}mm', f'{y:.3f}mm', layer, f'{rot:.1f}'])
    print(f'BOM {len(groups)} lines, CPL {len(rows)} parts ({sum(1 for r in rows if r[3] == "Bottom")} bottom, '
          f'{bt} Fit=BT) -> {out}')


# ── main ──────────────────────────────────────────────────────────────────────

def load_spec(path):
    spec = tomllib.load(open(path, 'rb'))
    rows, bars = [], []
    for row in spec['rows']:
        pieces, before = [], set()
        for w in row:
            if w == '|':
                if not pieces:
                    raise SystemExit('panel spec: a "|" needs a piece on its left')
                before.add(len(pieces))
            else:
                pieces.append((w.split('@')[0], float(w.split('@')[1]) if '@' in w else 0.0))
        if len(pieces) in before:
            raise SystemExit('panel spec: a "|" needs a piece on its right')
        rows.append(pieces)
        bars.append(before)
    spec['rows'], spec['bars'] = rows, bars
    spec.setdefault('sliver', 1.0)
    return spec


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--spec', default=os.path.join(HERE, 'panel.toml'), help='layout spec (default: panel.toml)')
    ap.add_argument('--dry-run', action='store_true', help='layout and checks only, write nothing')
    ap.add_argument('--skip-fab', action='store_true', help='no gerbers / drill / BOM / CPL')
    ap.add_argument('--render', action='store_true', help='also render render/panel-{top,bottom}.png')
    args = ap.parse_args()
    spec = load_spec(args.spec)
    names = sorted({n for row in spec['rows'] for n, _ in row})
    sources = {n: Source(n) for n in names}

    errors = []
    stack = {n: board_stackup(s.path) for n, s in sources.items()}
    if len({repr(v) for v in stack.values()}) != 1:
        errors.append('the boards\' stack-ups differ')

    placed, W, H = layout(spec, sources)
    frame, dropped = frame_material(placed, W, H, spec['sliver'])
    tabs = make_tabs(spec, placed, frame)

    print(f'panel {W:.1f} x {H:.1f} mm, boards {sum(p.w * p.h for p in placed) / (W * H):.0%} of it')
    for p in placed:
        x0, y0, x1, y1 = p.R.bounds
        sides = tab_sides(tabs, p)
        n = sum(1 for tb in tabs if tb['board'] is p or tb['far'] is p)
        print(f'  {p.src.name:6} @{p.deg:3.0f}  x {x0:6.2f}-{x1:6.2f}  y {y0:6.2f}-{y1:6.2f}  '
              f'tabs {n} on {"".join(s for s in "NESW" if s in sides)}')
        if not ({'N', 'S'} <= sides or {'E', 'W'} <= sides):
            errors.append(f'{p.src.name}: no tabs on two opposite sides ({sorted(sides)})')
        anchored = {tb['side'] for tb in tabs if tb['board'] is p and tb['far'] is None}
        if not anchored:
            errors.append(f'{p.src.name}: no tab to the frame; a board must not hang on its neighbours only')
        ob = p.solid().bounds
        if ob[0] < -1e-6 or ob[1] < -1e-6 or ob[2] > W + 1e-6 or ob[3] > H + 1e-6:
            errors.append(f'{p.src.name}: a part reaches past the panel')
    for i, p in enumerate(placed):
        for q in placed[i + 1:]:
            gap = p.R.distance(q.R)
            if gap < 5:
                print(f'  gap {p.src.name}-{q.src.name}: {gap:.2f} mm')
    for d in dropped:
        print(f'  note: frame island dropped (area {d.area:.1f} mm2 at {[round(v, 1) for v in d.bounds]})')
    if not (70 <= W <= 250 and 70 <= H <= 250):
        errors.append(f'panel {W:.1f} x {H:.1f} mm outside JLC\'s 70-250 mm for assembly panels')
    marks = corner_marks(spec, frame, W, H, tabs)
    taken = unary_union([tb['rect'].buffer(0.5) for tb in tabs] +
                        [Point(*m[1]).buffer(2) for m in marks] + [Point(*m[2]).buffer(2) for m in marks])
    labels = place_labels(spec, frame, placed, W, H, taken)
    if errors:
        print('CHECKS FAILED:')
        for e in errors:
            print('  -', e)
        raise SystemExit(1)
    if args.dry_run:
        print('dry run: nothing written')
        return

    shutil.rmtree(BUILD, ignore_errors=True)
    os.makedirs(BUILD)
    header = tail = None
    items = []
    for p in placed:
        children, its = transformed_items(p, BUILD)
        if header is None:
            header = [b for t, b in children if t in HEADER]
            tail = [b for t, b in children if t in TAIL]
        items += its
    merged = os.path.join(BUILD, 'merged.kicad_pcb')
    with open(merged, 'w') as f:
        f.write('(kicad_pcb\n\t' + '\n\t'.join(header + items + tail) + '\n)\n')

    board = pcbnew.LoadBoard(merged)
    outline = unary_union([frame] + [p.R for p in placed] + [tb['rect'] for tb in tabs])
    rings, segs = add_outline(board, outline)
    nb = 0
    for k, tb in enumerate(tabs):
        for row in bite_holes(spec, tb):
            npth_footprint(board, f'MB{nb + 1}', row, spec['tabs']['drill'])
            nb += 1
    f = spec['fiducials']
    for k, (corner, hole, fid) in enumerate(marks):
        npth_footprint(board, f'TH{k + 1}', [hole], spec['tooling']['drill'])
        fiducial(board, f'FID{k + 1}', *fid, f['copper'], f['mask'], False)
        fiducial(board, f'FID{k + 5}', *fid, f['copper'], f['mask'], True)
    for text, x, y, size, layer in labels:
        add_text(board, text, x, y, size, layer == 'B')
    ds = board.GetDesignSettings()
    ds.SetAuxOrigin(vec(ORIGIN[0], ORIGIN[1] + H))
    ds.SetGridOrigin(vec(ORIGIN[0], ORIGIN[1] + H))
    tb = board.GetTitleBlock()
    tb.SetTitle(f'{spec.get('title', 'Panel')}: ' + ', '.join(p.src.name for p in placed))
    tb.SetDate(date.today().isoformat())
    out = os.path.join(HERE, f'{spec["name"]}.kicad_pcb')
    pcbnew.SaveBoard(out, board)
    npat, nrules = write_project(spec, placed, out)
    print(f'wrote {out}: outline {rings} contours / {segs} lines, {len(tabs)} tabs, {nb} mouse-bite rows, '
          f'{len(marks)} fiducial pairs + tooling holes, {len(labels)} labels; project: {npat} net-class patterns, '
          f'{nrules} custom rules')

    # verify: every board's copper arrived unchanged
    check = pcbnew.LoadBoard(out)
    bad = False
    for p in placed:
        pre = p.src.name + '/'
        got = board_stats(check, lambda net, pre=pre: net.startswith(pre), lambda fp, p=p: fp.GetValue() not in ('NPTH', 'Fiducial') and owner(placed, fp) is p)
        want = p.src.stats
        ok = got == want
        bad |= not ok
        print(f'  verify {p.src.name}: {"ok" if ok else "MISMATCH"}  footprints {got["footprints"]}/{want["footprints"]}'
              f'  tracks {got["tracks"]}/{want["tracks"]}  vias {got["vias"]}/{want["vias"]}')
        if not ok:
            print('    panel ', got['area'], '\n    source', want['area'])
    if bad:
        raise SystemExit('panel copper differs from the source boards')

    if args.skip_fab:
        return
    write_bom_cpl(spec, check, placed, H)
    fab = os.path.join(HERE, 'fab', spec['name'])
    shutil.rmtree(fab, ignore_errors=True)
    os.makedirs(fab)
    layers = 'F.Cu,In1.Cu,In2.Cu,B.Cu,F.Paste,B.Paste,F.Silkscreen,B.Silkscreen,F.Mask,B.Mask,Edge.Cuts'
    src, tmpdir = make_fab.dnp_paste_free(check, out)      # no stencil openings on the DNP parts' pads
    subprocess.run(['kicad-cli', 'pcb', 'export', 'gerbers', '--use-drill-file-origin', '-l', layers,
                    '-o', fab + '/', src], check=True, capture_output=True)
    if tmpdir:
        shutil.rmtree(tmpdir, ignore_errors=True)
    subprocess.run(['kicad-cli', 'pcb', 'export', 'drill', '--drill-origin', 'plot', '--excellon-separate-th',
                    '-o', fab + '/', out], check=True, capture_output=True)
    shutil.make_archive(os.path.join(HERE, f'{spec["name"]}_gerbers'), 'zip', fab)
    print(f'gerbers + drill -> {fab}, {spec["name"]}_gerbers.zip')
    if args.render:
        os.makedirs(os.path.join(HERE, 'render'), exist_ok=True)
        for side in ('top', 'bottom'):
            png = os.path.join(HERE, 'render', f'{spec["name"]}-{side}.png')
            subprocess.run(['kicad-cli', 'pcb', 'render', '--side', side, '--quality', 'basic', '-w', '1600',
                            '-h', '1600', '-o', png, out], check=True, capture_output=True)
            print('render ->', png)


if __name__ == '__main__':
    main()
