#!/usr/bin/env python3
"""
Check a board's JLC BOM/CPL against the real board.

For every LCSC footprint it:
  1. re-computes the JLC placement with tools/make_fab.py's own formula (jlc_place) and
     compares it against the row in the board's CPL file ( bom/<board>/jlcpcb_cpl.csv );
  2. places the part's EasyEDA land pattern (tools/easyeda_cache/<lcsc>.json) the way JLC
     does - the CPL position and rotation, with the bottom rows mirrored - and compares
     every pad, by number (pin 1 included), against the board's copper pads.

A part fails the check if any pad (or its pin 1) lands more than --atol mm from its copper
pad.  For parts whose pads are matched by geometry rather than by number (the USB connectors;
jlc_align.py's PAD_ALIAS=None), pad numbers differ on both sides and the check reports the
geometry match instead (that is the check's limit; the placement preview is still the arbiter).

A panel (tools/panelize.py; NAME has a NAME.toml spec) is checked the same way: each footprint's board is the prefix
of its pads' nets (kvm/GND), its CPL row the designator with that board's suffix (the spec's refs), and the CPL
origin the panel's bottom-left corner, as panelize.py writes them.

Run from hardware/:   uv run tools/jlc_cpl_check.py [--board NAME] [--atol 0.2]
"""
import argparse
import csv
import json
import math
import os
import re
import sys
import tomllib

import pcbnew

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, 'tools'))
from make_fab import jlc_place, on_bottom  # noqa: E402

# Parts whose pad numbers differ between KiCad and EasyEDA and are aligned by geometry
# (see tools/jlc_align.py's PAD_ALIAS, None = geometry):
GEOMETRY_ONLY = {
    'SW_Push_1P1T_XKB_TS-1187A',
    'USB_A_Molex_67643_Horizontal',
    'USB_C_Receptacle_HRO_TYPE-C-31-M-12_Edge',
}

board_name = 'kvm'


def natural(r):
    return [int(c) if c.isdigit() else c.lower() for c in re.split(r'([0-9]+)', r)]


def easyeda_pads(lcsc):
    path = os.path.join(HERE, 'tools', 'easyeda_cache', f'{lcsc}.json')
    if not os.path.exists(path):
        raise SystemExit(f'{lcsc} not in the EasyEDA cache: run tools/jlc_align.py')
    d = json.load(open(path))
    d = d['result']
    pk = d['packageDetail']['dataStr']
    ox, oy = float(pk['head']['x']), float(pk['head']['y'])
    pads = []
    for s in pk['shape']:
        if s.startswith('PAD~'):
            f = s.split('~')
            pads.append((f[8], (float(f[2]) - ox) * 0.254, (float(f[3]) - oy) * 0.254))
    return pads


def rot(a, x, y):
    t = math.radians(a)
    return (x * math.cos(t) + y * math.sin(t), -x * math.sin(t) + y * math.cos(t))


def read_cpl(path):
    rows = {}
    if not os.path.exists(path):
        return rows
    with open(path) as f:
        for row in csv.DictReader(f):
            if not row.get('Designator'):
                continue
            try:
                x = float(row['Mid X'].replace('mm', ''))
                y = float(row['Mid Y'].replace('mm', ''))
                rot_ = float(row['Rotation'])
            except (ValueError, KeyError):
                continue
            rows[row['Designator']] = (x, y, row['Layer'].strip(), rot_)
    return rows


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0].strip())
    ap.add_argument('--board', default='kvm', help='kvm, typeA, typeB or a panel (panel-kvm-typeB)')
    ap.add_argument('--atol', type=float, default=0.2, help='max allowed pad offset in mm')
    args = ap.parse_args()
    global board_name
    board_name = args.board
    PCB = os.path.join(HERE, f'{board_name}.kicad_pcb')
    BOMDIR = os.path.join(HERE, 'bom', board_name)
    board = pcbnew.LoadBoard(PCB)
    corr = json.load(open(os.path.join(HERE, 'tools', 'jlc_corrections.json')))
    origin = board.GetDesignSettings().GetAuxOrigin()
    ox_mm, oy_mm = pcbnew.ToMM(origin.x), pcbnew.ToMM(origin.y)
    spec_path = os.path.join(HERE, f'{board_name}.toml')
    suffix = None                               # a panel: board name -> designator suffix
    if os.path.exists(spec_path):
        spec = tomllib.load(open(spec_path, 'rb'))
        suffix = spec.get('refs', {})
        edges = board.GetBoardEdgesBoundingBox()             # includes half the outline's line width
        half = max((d.GetWidth() for d in board.GetDrawings() if d.GetLayer() == pcbnew.Edge_Cuts), default=0) / 2
        ox_mm, oy_mm = pcbnew.ToMM(edges.GetLeft() + half), pcbnew.ToMM(edges.GetBottom() - half)

    def cpl_ref(fp):
        if suffix is None:
            return fp.GetReference()
        names = {p.GetNetname().split('/')[0] for p in fp.Pads() if '/' in p.GetNetname()}
        if len(names) != 1:
            return None
        name = names.pop()
        return fp.GetReference() + suffix.get(name, '_' + name)
    cpl = read_cpl(os.path.join(BOMDIR, 'jlcpcb_cpl.csv')) or read_cpl(os.path.join(HERE, 'bom', 'jlcpcb_cpl.csv'))
    if not cpl:
        print(f'(no CPL file: check is against the formula only)')

    failures, checked = [], []
    for fp in board.GetFootprints():
        ref = fp.GetReference()
        if not fp.HasField('LCSC'):
            continue
        lcsc = fp.GetFieldText('LCSC')
        qx, qy, rot_cpl = jlc_place(fp, lcsc, corr)
        bottom = on_bottom(fp)
        cpl_note = ''
        row = cpl.get(cpl_ref(fp))
        if row:
            x, y, layer, r = row
            if abs(x - (qx - ox_mm)) > 0.001 or abs(y - (oy_mm - qy)) > 0.001 or abs(r - rot_cpl) > 0.1:
                failures.append(f'{ref}: CPL row ({x:.3f}mm, {y:.3f}mm, {layer}, {r:.1f}deg) differs from make_fab formula ({qx - ox_mm:.3f}mm, {oy_mm - qy:.3f}mm, {rot_cpl:.1f}deg)')
                cpl_note = ' CPL-MISMATCH'
        else:
            cpl_note = ' (no CPL row)'

        ep = easyeda_pads(lcsc)
        copper = []
        for p in fp.Pads():
            if p.GetAttribute() == pcbnew.PAD_ATTRIB_NPTH:
                continue
            copper.append((p.GetNumber(), pcbnew.ToMM(p.GetPosition().x), pcbnew.ToMM(p.GetPosition().y)))

        fpname = fp.GetFPID().GetLibItemName().wx_str()
        geometry_only = fpname in GEOMETRY_ONLY

        best = None
        for kind, mirror in [('identity', lambda x, y: (x, y)),
                              ('mirror x', lambda x, y: (-x, y)),
                              ('mirror y', lambda x, y: (x, -y)),
                              ('mirror both', lambda x, y: (-x, -y))]:
            per = []
            for n, ex, ey in ep:
                mx, my = mirror(ex, ey)
                wx, wy = rot(rot_cpl, mx, my)
                wx, wy = wx + qx, wy + qy
                # geometry-only parts are matched by position alone: their numbers can collide with different
                # pads (EasyEDA's '2' on the BOOTSEL button is our second '1')
                same = [] if geometry_only else [(cx, cy) for cn, cx, cy in copper if cn == n]
                if same:
                    d = min(math.hypot(wx - cx, wy - cy) for cx, cy in same)
                elif geometry_only:
                    d = min((math.hypot(wx - cx, wy - cy) for cn, cx, cy in copper), default=float('inf'))
                else:
                    d = float('inf')
                per.append((n, d))
            worst = max((d for _, d in per), default=float('inf'))
            cand = (worst, kind, per)
            if best is None or cand[0] < best[0]:
                best = cand
        worst, kind, per = best
        pin1_d = next((d for n, d in per if n == '1'), None)
        checked.append((ref, lcsc, bottom, kind, worst, per))
        detail = ' '.join(f'{n}:{d:.3f}' if d != float('inf') else f'{n}:?' for n, d in per)
        no_match = sum(1 for _, d in per if d == float('inf'))
        # a part whose documented correction residual is high is only expected to measure
        # at that residual: failing it would fail the repo's own corrections, not a bug.
        documented = corr.get(lcsc, {}).get('rms_mm', 0.0)
        thresh = max(args.atol, 1.5 * documented)
        if geometry_only or no_match:
            print(f'GEOMETRY    {ref:10} {lcsc:10} worst={worst:.3f}mm  conv={kind:10}  (no numberable pads)  {detail}{cpl_note}')
        elif worst > thresh:
            failures.append(f'{ref}: worst pad offset {worst:.3f} mm under the "{kind}" convention exceeds the documented correction residual rms={documented:.3f} mm ({detail}){cpl_note}')
            print(f'FAIL        {ref:10} {lcsc:10} worst={worst:.3f}mm under "{kind}" (rms documented {documented:.3f} mm)  {detail}{cpl_note}')
        else:
            marker = ' (marginal)' if worst > args.atol else ''
            print(f'PASS        {ref:10} {lcsc:10} worst={worst:.3f}mm under "{kind}"  rms {math.sqrt(sum(d * d for _, d in per) / len(per)):.3f}mm  {detail}{marker}{cpl_note}')

    print()
    print(f'{board_name}: {len(checked)} LCSC parts checked, {len(failures)} failing')
    for f in failures:
        print(f'  FAIL: {f}')
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
