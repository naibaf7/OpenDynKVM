#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11,<3.15"
# dependencies = ["build123d==0.13.0"]
# ///
"""Checks a generated case against the board's real 3D models: every printed part against every solid of the board.

    cd hardware/case && uv run fit_check.py            # case.step against ../kvm.kicad_pcb
    uv run fit_check.py --boxes                        # box/case.step against ../typeA.kicad_pcb and ../typeB.kicad_pcb

The generators' own checks work from courtyards and the part heights in gen_case.py's tables; this one exports each
board as STEP with kicad-cli (KiCad's 3D models, so run ../tools/fetch_3d.py after a fresh clone), places it where the
generator put the board and intersects it with the tray, the lid, the logo and the spacers.  Any overlap above
0.001 mm³ is reported with its place and fails the run.  Parts without a 3D model are not checked here.
"""
import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import gen_case as K
from build123d import Pos, import_step

HERE = Path(__file__).resolve().parent
HW = HERE.parent
TOLERANCE = 1e-3     # mm³: touching faces (board on posts and pins, spacers on the board) leave none


def export(pcb, out):
    """The board as STEP, in KiCad's frame (x, -y, z = 0 at the underside).  One at a time: parallel kicad-cli exports
    share a temporary file name and overwrite each other's results."""
    cmd = ['kicad-cli', 'pcb', 'export', 'step', '--no-dnp', '--subst-models', '--force', '-o', str(out), str(pcb)]
    run = subprocess.run(cmd, capture_output=True, text=True)
    if run.returncode or not out.exists():
        sys.exit(f'kicad-cli could not export {pcb.name}:\n{run.stdout}{run.stderr}')


def printed(case):
    """The printed solids of a generated case.step (not the boards' reference models)."""
    solids = []
    for child in case.children:
        if 'board' not in (child.label or ''):
            solids += [(child.label or 'part', s) for s in child.solids()]
    return solids


def overlaps(case, board):
    found = []
    parts = [(name, s, s.bounding_box()) for name, s in printed(case)]
    for s in board.solids():
        b = s.bounding_box()
        for name, p, pb in parts:
            if (b.min.X > pb.max.X or b.max.X < pb.min.X or b.min.Y > pb.max.Y or b.max.Y < pb.min.Y
                    or b.min.Z > pb.max.Z or b.max.Z < pb.min.Z):
                continue
            common = p & s
            volume = common.volume if common is not None else 0
            if volume > TOLERANCE:
                found.append((name, volume, common.bounding_box()))
    return found


def check(case_step, facts_path, pcb, workdir):
    f = json.loads(facts_path.read_text())
    cx, cy = (f['outline'][0] + f['outline'][2]) / 2, (f['outline'][1] + f['outline'][3]) / 2
    step = workdir / f'{pcb.stem}.step'
    export(pcb, step)
    board = Pos(-cx, cy, K.FLOOR + K.UNDER) * import_step(str(step))
    found = overlaps(import_step(str(case_step)), board)
    for name, volume, bb in found:
        print(f'  {pcb.stem}: {name} overlaps the board at x {bb.min.X:.2f}..{bb.max.X:.2f}, '
              f'y {bb.min.Y:.2f}..{bb.max.Y:.2f}, z {bb.min.Z:.2f}..{bb.max.Z:.2f}: {volume:.3f} mm³')
    print(f'{case_step.relative_to(HERE)} on {pcb.name}: {len(board.solids())} board solids, '
          f'{len(found)} overlap{"" if len(found) == 1 else "s"}')
    return not found


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--boxes', action='store_true', help='the extension boxes\' case instead of the KVM\'s')
    args = ap.parse_args()
    if args.boxes:
        jobs = [(HERE / 'box' / 'case.step', HERE / 'box' / f'{b}.json', HW / f'{b}.kicad_pcb') for b in ('typeA', 'typeB')]
    else:
        jobs = [(HERE / 'case.step', HERE / 'board.json', HW / 'kvm.kicad_pcb')]
    with tempfile.TemporaryDirectory() as tmp:
        ok = [check(*job, Path(tmp)) for job in jobs]
    if not all(ok):
        sys.exit('the case runs into the board')


if __name__ == '__main__':
    main()
