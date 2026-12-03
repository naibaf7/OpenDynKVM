#!/usr/bin/env python3
"""The board facts a case is built around, from a board's .kicad_pcb, written as JSON.

In the repository's environment (it needs pcbnew, KiCad's module: DEVELOPMENT.md, "Python scripts"), from anywhere in
the repository:

    uv run hardware/case/board_facts.py              # the KVM: ../kvm.kicad_pcb -> board.json
    uv run hardware/case/board_facts.py --boxes      # the extension boxes: ../typeA.kicad_pcb, ../typeB.kicad_pcb
                                                     #   -> box/typeA.json, box/typeB.json

gen_case.py and gen_box_case.py then build the cases from the JSON alone, in their own environment (build123d), which
has no pcbnew.  The JSON is in KiCad's frame: millimetres, x to the right, y down (the top of the board in KiCad is
the KVM's rear edge, and the boxes' PC A / B / C edge).

What is written:
- the board outline (bounding box) and thickness, and HW_VERSION from the board's generator (kvm/board.py,
  extension_base.py);
- per board, the parts the case has openings or posts for, by role, with position and courtyard: for the KVM the
  mounting holes (H*), the rear USB-C receptacles (J101, J301, J201 and the LINK connector J1801), the front USB-A
  ports (J1201, J1301, J1701, J1401), the side LEDs (D1502 to D1507, with their side), the key (SW1501) and the
  bootloader button (SW501); for a box the holes (H701, H702), the USB-C receptacles (J101 port A, J801 port B, J901
  power), the four video receptacles (J401 to J403 PC A / B / C, J404 the monitor), the status LED (D701) and the
  side button (SW701);
- every footprint's courtyard, side and footprint name, and the boxes of its through-hole pads, for the generators'
  clearance checks.
"""
import argparse
import json
import re
import sys
from pathlib import Path

import pcbnew

HERE = Path(__file__).resolve().parent
HW = HERE.parent

BOARDS = {
    'kvm': dict(pcb=HW / 'kvm.kicad_pcb', version=HW / 'kvm' / 'board.py', out=HERE / 'board.json', holes=4, roles={
        'usb_c': ['J101', 'J301', 'J201', 'J1801'],
        'usb_a': ['J1201', 'J1301', 'J1701', 'J1401'],
        'leds': ['D1502', 'D1503', 'D1504', 'D1505', 'D1506', 'D1507'],
        'key': 'SW1501', 'button': 'SW501'}),
    'typeA': dict(pcb=HW / 'typeA.kicad_pcb', version=HW / 'extension_base.py', out=HERE / 'box' / 'typeA.json',
                  holes=2, roles={'usb_c': ['J101', 'J801', 'J901'], 'video': ['J401', 'J402', 'J403', 'J404'],
                                  'leds': ['D701'], 'button': 'SW701'}),
    'typeB': dict(pcb=HW / 'typeB.kicad_pcb', version=HW / 'extension_base.py', out=HERE / 'box' / 'typeB.json',
                  holes=2, roles={'usb_c': ['J101', 'J801', 'J901'], 'video': ['J401', 'J402', 'J403', 'J404'],
                                  'leds': ['D701'], 'button': 'SW701'}),
}


def mm(v):
    return round(pcbnew.ToMM(v), 4)


def courtyard(fp):
    """The footprint's courtyard on its own side as [x0, y0, x1, y1]; its pads' box when it has none."""
    layer = pcbnew.B_CrtYd if fp.IsFlipped() else pcbnew.F_CrtYd
    poly = fp.GetCourtyard(layer)
    box = poly.BBox() if poly.OutlineCount() else fp.GetBoundingBox(False)
    return [mm(box.GetLeft()), mm(box.GetTop()), mm(box.GetRight()), mm(box.GetBottom())]


def facts(name, spec):
    board = pcbnew.LoadBoard(str(spec['pcb']))
    edge = board.GetBoardEdgesBoundingBox()
    version = re.search(r"^HW_VERSION = '([^']+)'", spec['version'].read_text(), re.M)
    if not version:
        sys.exit(f'{spec["version"].name}: no HW_VERSION')
    parts, by_ref = [], {}
    for fp in sorted(board.GetFootprints(), key=lambda f: f.GetReference()):
        p = fp.GetPosition()
        item = {'ref': fp.GetReference(), 'footprint': str(fp.GetFPID().GetLibItemName()),
                'side': 'bottom' if fp.IsFlipped() else 'top', 'x': mm(p.x), 'y': mm(p.y),
                'rot': round(fp.GetOrientationDegrees(), 3), 'courtyard': courtyard(fp)}
        drilled = [pad for pad in fp.Pads() if pad.GetDrillSize().x > 0]
        if fp.GetReference().startswith('H') and drilled:
            item['drill'] = max(mm(pad.GetDrillSize().x) for pad in drilled)
        elif drilled:          # through-hole pads: leads and solder on the other side, where posts and pins must not sit
            item['th'] = [[mm(b.GetLeft()), mm(b.GetTop()), mm(b.GetRight()), mm(b.GetBottom())]
                          for b in (pad.GetBoundingBox() for pad in drilled)]
        parts.append(item)
        by_ref[item['ref']] = item

    def pick(refs):
        missing = [r for r in ([refs] if isinstance(refs, str) else refs) if r not in by_ref]
        if missing:
            sys.exit(f'{spec["pcb"].name}: no {", ".join(missing)}')
        return by_ref[refs] if isinstance(refs, str) else [by_ref[r] for r in refs]

    out = {
        'source': f'hardware/{spec["pcb"].name}',
        'board': name,
        'hw_version': version.group(1),
        'outline': [mm(edge.GetLeft()), mm(edge.GetTop()), mm(edge.GetRight()), mm(edge.GetBottom())],
        'thickness': mm(board.GetDesignSettings().GetBoardThickness()),
        'holes': [p for p in parts if p['ref'].startswith('H') and 'drill' in p],
        **{role: pick(refs) for role, refs in spec['roles'].items()},
        'parts': parts,
    }
    if len(out['holes']) != spec['holes']:
        sys.exit(f'{spec["pcb"].name}: {len(out["holes"])} mounting holes, the case has {spec["holes"]} posts')
    spec['out'].parent.mkdir(exist_ok=True)
    spec['out'].write_text(json.dumps(out, indent=1) + '\n')
    print(f'{spec["out"].relative_to(HERE)}: {name} {out["hw_version"]}, {len(parts)} footprints, board '
          f'{out["outline"][2] - out["outline"][0]:.2f} x {out["outline"][3] - out["outline"][1]:.2f} mm')


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--boxes', action='store_true', help='the extension boxes (Type A, Type B) instead of the KVM')
    args = ap.parse_args()
    for name in ('typeA', 'typeB') if args.boxes else ('kvm',):
        facts(name, BOARDS[name])


if __name__ == '__main__':
    main()
