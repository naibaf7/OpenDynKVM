#!/usr/bin/env python3
"""
Generic OpenDynKVM -- PCB placement generator (KiCad 10, pcbnew API).  Adapted from the OpenRower generator.

Builds the board from the schematic's netlist (exported with kicad-cli).  The main parts are placed
from the board module's PLACEMENT table; every other part (passives, crystals' load capacitors, ...) is
placed automatically next to the IC pin it serves, radially outward from that IC, at the first spot whose
courtyard is clear.  Footprints are linked to their schematic symbols.

Run from hardware/:   uv run tools/gen_pcb.py [--force | --stackup | --models | --badge | --voids | --silk] [--board NAME]

--silk (on a routed board, routing untouched): the board's silk labels (SILK_TEXT) and version text placed anew from
the board module, and every footprint's silkscreen / fab drawings brought in line with its library footprint
(tools/gen_footprints.py) - a fix to either reaches the board without a re-route.
"""

import json
import math
import os
import re
import subprocess
import sys
import tempfile
import uuid

import pcbnew

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexpr import Q, dump, find, first, parse  # noqa: E402
from hwlib import load_board  # noqa: E402

SYSFP = os.environ.get('KICAD10_FOOTPRINT_DIR', '/usr/share/kicad/footprints')   # KiCad's own variable, if set


def bootstrap(name):
    board = load_board(name)
    spec = board.build_pcb()
    g = globals()
    for key, value in spec.items():
        g[key] = value
    g['HERE'] = board.HERE
    return spec


_name = 'kvm'
_argv = sys.argv[1:]
for _i, _a in enumerate(_argv):
    if _a == '--board' and _i + 1 < len(_argv):
        _name = _argv[_i + 1]
bootstrap(_name)
# the B.Cu pin-cap pairing the router reads (route.py pin_cap_links): one file per board, so generating one board
# never hands its pairings to another board's route (until 2026-12-02 every board wrote tools/build/pin_caps.json)
PIN_CAPS_FILE = os.path.join(HERE, 'tools', 'build', 'pin_caps.json' if _name == 'kvm' else f'pin_caps_{_name}.json')

def export_netlist():
    tmp = tempfile.NamedTemporaryFile(suffix='.net', delete=False).name
    subprocess.run(['kicad-cli', 'sch', 'export', 'netlist', '--format', 'kicadsexpr', '-o', tmp, SCH],
                   check=True, capture_output=True)
    return parse(open(tmp).read())


def load_fp(fpid):
    lib, name = fpid.split(':')
    path = FPLIBS.get(lib, os.path.join(SYSFP, lib + '.pretty'))
    fp = pcbnew.FootprintLoad(path, name)
    if fp is None:
        sys.exit(f'footprint {fpid} not found')
    return fp


def models_3d():
    return json.load(open(MODELS_3D)) if os.path.exists(MODELS_3D) else {}


def set_models(fp, models, lib_fp=None):
    """The footprint's 3D models: tools/models_3d.json's for its LCSC part, else (with lib_fp) the library
    footprint's own; a footprint that is in neither keeps what it has."""
    lcsc = fp.GetFieldText('LCSC') if fp.HasField('LCSC') else ''
    if lcsc in models:
        want = []
        for m in models[lcsc]['models']:
            model = pcbnew.FP_3DMODEL()
            model.m_Filename = m['file']
            model.m_Offset = pcbnew.VECTOR3D(*m['offset'])
            model.m_Rotation = pcbnew.VECTOR3D(*m['rotate'])
            want.append(model)
    elif lib_fp is not None:
        want = list(lib_fp.Models())
    else:
        return
    fp.Models().clear()
    for model in want:
        fp.Add3DModel(model)


def write_drills():
    """Give every through-hole pad on the existing (routed) board its library footprint's drill (shape and size) and
    copper size, and refill the zones; tracks, vias and parts stay as they are.  A pad is matched by number and its
    place on the footprint.  For a footprint fix that changes only holes and their lands: on 2026-12-24 the two video
    receptacles' shell-leg slots, which had been drilled round, and the HDMI receptacle's slots and lands, 0.1 mm
    short of its datasheet (gen_footprints.py SHELL_GROW).  A grown land can come closer to other copper: run the DRC
    and check_copper.py afterwards."""
    # a grown land grows the generated courtyard too: our own footprints get their library's (refresh_drawings)
    tree = parse(open(PCB).read())
    crtyd = refresh_drawings(tree, ('F.CrtYd',), lib_only='CustomFootprints')
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    board.SetFileName(PCB)
    changed = []
    for fp in board.GetFootprints():
        fpid = fp.GetFPID()
        lib = fpid.GetLibNickname().wx_str()
        if not lib:
            continue
        lib_fp = load_fp(f'{lib}:{fpid.GetLibItemName().wx_str()}')
        lib_pads = {(p.GetNumber(), p.GetPosition().x, p.GetPosition().y): p for p in lib_fp.Pads()
                    if p.GetAttribute() in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH)}
        for pad in fp.Pads():
            if pad.GetAttribute() not in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH):
                continue
            rel = pad.GetFPRelativePosition()
            lp = lib_pads.get((pad.GetNumber(), rel.x, rel.y))
            if lp is None:
                sys.exit(f'{fp.GetReference()} pad {pad.GetNumber()!r} at {rel}: not in {fpid.GetUniStringLibId()}')
            size = lp.GetSize(pcbnew.F_Cu)
            if (pad.GetDrillShape() != lp.GetDrillShape() or pad.GetDrillSize() != lp.GetDrillSize()
                    or pad.GetSize(pcbnew.F_Cu) != size):
                pad.SetDrillShape(lp.GetDrillShape())
                pad.SetDrillSize(lp.GetDrillSize())
                pad.SetSize(pcbnew.F_Cu, size)      # a through-hole pad's size on F.Cu stands for every layer
                changed.append(fp.GetReference())
    pcbnew.ZONE_FILLER(board).Fill(board.Zones())
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    return changed, crtyd


def write_models():
    """Put the 3D models (set_models) on the existing board, routed or not; nothing else on it changes."""
    models = models_3d()
    board = pcbnew.LoadBoard(PCB)
    for fp in board.GetFootprints():
        fpid = fp.GetFPID()
        lib = fpid.GetLibNickname().wx_str()
        lib_fp = load_fp(f'{lib}:{fpid.GetLibItemName().wx_str()}') if lib else None
        set_models(fp, models, lib_fp)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    return sum(len(fp.Models()) for fp in board.GetFootprints())


CONTENT_TAGS = {'footprint', 'segment', 'arc', 'via', 'zone', 'net', 'group', 'generated', 'dimension',
                'image', 'table', 'target'}


def base_board():
    """Existing board with only its setup kept, or a new 4-layer board."""
    if os.path.exists(PCB):
        tree = parse(open(PCB).read())
        routed = any(isinstance(n, list) and n and n[0] in ('segment', 'via', 'zone', 'arc') for n in tree)
        if routed and '--force' not in sys.argv:
            sys.exit('board already has tracks/zones (routed?) -- refusing to regenerate; use --force')
        keep = [n for n in tree if not (isinstance(n, list) and n and
                                        (n[0] in CONTENT_TAGS or str(n[0]).startswith('gr_')))]
        tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
        with open(tmp, 'w') as f:
            f.write(dump(keep) + '\n')
        return pcbnew.LoadBoard(tmp)
    board = pcbnew.BOARD()
    board.SetCopperLayerCount(4)
    board.SetLayerName(pcbnew.In1_Cu, 'In1.Cu')
    board.SetLayerName(pcbnew.In2_Cu, 'In2.Cu')
    ds = board.GetDesignSettings()
    ds.SetBoardThickness(pcbnew.FromMM(1.6))
    return board


def write_stackup():
    """Put STACKUP into the board's setup and STACKUP_NAME into its title block.  pcbnew's Python API cannot reach
    the stack-up, so the setup is edited as an S-expression and the board then loaded and saved by pcbnew, which
    keeps the file in KiCad's own format; nothing else on the board changes."""
    node = ['stackup']
    for name, kind, thick, er in STACKUP:
        layer = ['layer', Q(name), ['type', Q(kind)]]
        if thick is not None:
            layer.append(['thickness', thick])
        if er is not None:
            layer += [['material', Q('FR4')], ['epsilon_r', er], ['loss_tangent', 0.02]]
        node.append(layer)
    node += [['copper_finish', Q('ENIG')], ['dielectric_constraints', 'yes']]
    tree = parse(open(PCB).read())
    setup = first(tree, 'setup')
    setup[:] = [setup[0], node] + [n for n in setup[1:] if not (isinstance(n, list) and n and n[0] == 'stackup')]
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    tb = board.GetTitleBlock()
    tb.SetTitle(TITLE_NAME)
    tb.SetComment(0, TITLE_COMMENT)
    board.SetTitleBlock(tb)
    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)


# ── geometry helpers for auto-placement ───────────────────────────────────────
def bbox(fp):
    # the courtyard lives on the part's own side (a footprint flipped to B.Cu has none on F.CrtYd), so ask for that one
    # first and fall back to the bare bounding box only if the footprint has no courtyard at all
    order = (pcbnew.F_CrtYd, pcbnew.B_CrtYd) if fp.GetLayer() == pcbnew.F_Cu else (pcbnew.B_CrtYd, pcbnew.F_CrtYd)
    r = None
    for lay in order:
        r = fp.GetCourtyard(lay).BBox()
        if r.GetWidth() > 0:
            break
    if r is None or r.GetWidth() == 0:
        r = fp.GetBoundingBox(False)
    return (pcbnew.ToMM(r.GetLeft()), pcbnew.ToMM(r.GetTop()), pcbnew.ToMM(r.GetRight()), pcbnew.ToMM(r.GetBottom()))


def overlaps(a, b, gap=GAP):
    return not (a[2] + gap <= b[0] or b[2] + gap <= a[0] or a[3] + gap <= b[1] or b[3] + gap <= a[1])


def box_ok(bb, placed, gap=GAP):
    if bb[0] < X0 + EDGE_MIN or bb[1] < Y0 + EDGE_MIN or bb[2] > X1 - EDGE_MIN or bb[3] > Y1 - EDGE_MIN:
        return False
    for k in KEEP_FREE:
        if overlaps(bb, k, 0):
            return False
    for cx, cy, r in KEEP_FREE_CIRCLES:
        nx, ny = min(max(cx, bb[0]), bb[2]), min(max(cy, bb[1]), bb[3])
        if math.hypot(nx - cx, ny - cy) < r:
            return False
    return not any(overlaps(bb, o, gap) for o in placed)


FIXED_PIN_CAPS = set()     # pin caps at a board's PIN_CAP_AT spot: their supply pad stays on the tie via
POWER_NETS = set(globals().get('POWER_NETS', {'GND', '+3V3', '+5V', '+1V1'}))   # a board's own (build_pcb) or the KVM's


def main():
    if '--stackup' in sys.argv:
        write_stackup()
        print(f'wrote the {STACKUP_NAME} stack-up into {PCB}')
        return
    if '--badge' in sys.argv:
        n = write_badge()
        print(f'placed {n} logos on {PCB} (routing untouched)')
        return
    if '--silk' in sys.argv:
        texts, fps = write_silk()
        print(f'placed {texts} silk texts and refreshed the drawings of {len(fps)} footprints {sorted(fps)} on {PCB} '
              f'(routing untouched)')
        return
    if '--voids' in sys.argv:
        n = write_voids()
        print(f'placed {n} plane voids on {PCB}, zones refilled (routing untouched)')
        return
    if '--version' in sys.argv:
        write_version()
        print(f'placed V{HW_VERSION} on {PCB} (routing untouched)')
        return
    if '--drills' in sys.argv:
        ch, crtyd = write_drills()
        print(f'gave {len(ch)} pads their library drill and land on {sorted(set(ch))}, the courtyards of {sorted(crtyd)} '
              f'refreshed, zones refilled (routing untouched)')
        return
    if '--models' in sys.argv:
        n = write_models()
        print(f'wrote {n} 3D models into {PCB}')
        return
    models = models_3d()
    board = base_board()
    net = export_netlist()
    pinnet = {}
    for n in find(first(net, 'nets'), 'net'):
        name = first(n, 'name')[1].lstrip('/')
        for nd in find(n, 'node'):
            pinnet[(first(nd, 'ref')[1], first(nd, 'pin')[1])] = name

    netinfo = {}

    def get_net(name):
        if name not in netinfo:
            ni = pcbnew.NETINFO_ITEM(board, name)
            board.Add(ni)
            netinfo[name] = ni
        return netinfo[name]

    comps = []
    for comp in find(first(net, 'components'), 'comp'):
        ref = first(comp, 'ref')[1]
        fpid = first(comp, 'footprint')[1]
        fp = load_fp(fpid)
        fp.SetFPID(pcbnew.LIB_ID(*fpid.split(':')))
        fp.SetReference(ref)
        ds = first(comp, 'datasheet')
        desc = first(comp, 'description')
        fp.SetField('Datasheet', ds[1] if ds else '')
        fp.SetField('Description', desc[1] if desc else '')
        fp.GetField('Datasheet').SetVisible(False)
        fp.GetField('Description').SetVisible(False)
        fp.SetValue(first(comp, 'value')[1])
        tstamps = first(comp, 'tstamps')
        fp.SetPath(pcbnew.KIID_PATH('/' + tstamps[1]))
        fp.SetSheetname('/')
        fp.SetSheetfile(os.path.basename(SCH))
        for f in find(comp, 'property'):
            key, val = first(f, 'name')[1], (first(f, 'value') or [None, ''])[1]
            if key in ('LCSC', 'MPN', 'Fit') and val:
                fp.SetField(key, val)
                fp.GetField(key).SetVisible(False)
            # the symbol's BOM / placement-file exclusion goes onto the footprint (today only the Tag-Connect pads and
            # the mounting holes are excluded): a library footprint that does not carry it already otherwise disagrees
            # with its symbol - rev 9's one footprint_symbol_mismatch in --schematic-parity was D1601, from KiCad's
            # LED_SMD library, while it was still a hand-fitted part
            if key == 'exclude_from_bom':
                fp.SetAttributes(fp.GetAttributes() | pcbnew.FP_EXCLUDE_FROM_BOM)
            if key == 'exclude_from_pos_files':
                fp.SetAttributes(fp.GetAttributes() | pcbnew.FP_EXCLUDE_FROM_POS_FILES)
        set_models(fp, models)
        if ref in globals().get('DNP', ()):
            # a footprint left unfitted (the board's DNP list, 2026-12-03): marked DNP; its pads keep their paste here
            # (the board's copy stays the library's - DRC lib_footprint_mismatch otherwise), make_fab.py takes it off
            # the stencil (KiCad 10 plots paste for DNP footprints)
            fp.SetDNP(True)
        if ref.startswith(FAB_REF_PREFIX):
            fp.Reference().SetLayer(pcbnew.F_Fab)
            fp.Reference().SetTextSize(pcbnew.VECTOR2I_MM(0.5, 0.5))
            fp.Reference().SetTextThickness(pcbnew.FromMM(0.08))
            fp.Reference().SetPosition(pcbnew.VECTOR2I(0, 0))
        for pad in fp.Pads():
            name = pinnet.get((ref, pad.GetNumber()))
            if name:
                pad.SetNet(get_net(name))
        comps.append((ref, fp))

    extra = set(PLACEMENT) - {r for r, _ in comps}
    if extra:
        sys.exit(f'PLACEMENT has refs not in the schematic: {sorted(extra)}')

    placed_boxes = []
    fixed = {}
    for ref, fp in comps:
        if ref in ESCAPE_RING:
            x, y = PLACEMENT[ref][:2]
            fp.SetPosition(pcbnew.VECTOR2I_MM(x, y))
            fp.SetOrientationDegrees(PLACEMENT[ref][2])
            r, (bx0, by0, bx1, by1) = ESCAPE_RING[ref], bbox(fp)
            KEEP_FREE.append((bx0 - r, by0 - r, bx1 + r, by1 + r))
        if ref in PLACEMENT:
            x, y, rot = PLACEMENT[ref][:3]
            fp.SetPosition(pcbnew.VECTOR2I_MM(x, y))
            fp.SetOrientationDegrees(rot)
            board.Add(fp)                          # Flip() needs the board (segfaults without)
            if PLACEMENT[ref][3:] == ('B',):
                fp.Flip(fp.GetPosition(), pcbnew.FLIP_DIRECTION_LEFT_RIGHT)
            placed_boxes.append(bbox(fp))
            fixed[ref] = fp

    # ── auto-placement ────────────────────────────────────────────────────────
    def pads_of(fp):
        return {p.GetNumber(): p for p in fp.Pads()}

    def block_of(ref):
        digits = ''.join(ch for ch in ref if ch.isdigit())
        return int(digits) // 100

    used_power_pins = {}

    def anchors_for(ref, fp):
        """Every pin the part could serve, best first: the same anchors anchor_for picked, but the caller can try
        them in turn, so a decoupling cap whose pin's side is full lands beside another pin of the same supply
        instead of 10 mm away."""
        nets = {p.GetNetname() for p in fp.Pads() if p.GetNetname()}
        sig = [n for n in nets if n not in POWER_NETS]
        blk = block_of(ref)
        cands = []
        for oref, ofp in fixed.items():
            if ANCHOR_REF.get(ref) and oref != ANCHOR_REF[ref]:
                continue
            for p in ofp.Pads():
                n = p.GetNetname()
                if not n:
                    continue
                if sig and n in sig:
                    cands.append((0 if block_of(oref) == blk else 1, 0, oref, p, n))
                elif not sig and n in nets and n != 'GND':
                    used = used_power_pins.get((oref, p.GetNumber()), 0)
                    cands.append((0 if block_of(oref) == blk else 1, used, oref, p, n))
        if not cands:
            return []
        cands.sort(key=lambda c: (c[0], c[1], c[2] != f'U{blk}01'))
        return [(c[2], c[3], c[4]) for c in cands]

    def anchor_for(ref, fp):
        a = anchors_for(ref, fp)
        return a[0] if a else None

    def place_near(fp, anchor, shifts=(), limit=None):
        oref, apad, anet = anchor
        ofp = fixed[oref]
        gap = SPREAD.get(oref, GAP)
        c = ofp.GetPosition()
        cx, cy = pcbnew.ToMM(c.x), pcbnew.ToMM(c.y)
        pp = apad.GetPosition()
        px, py = pcbnew.ToMM(pp.x), pcbnew.ToMM(pp.y)
        dx, dy = px - cx, py - cy
        if abs(dx) >= abs(dy):
            n = (1.0 if dx > 0 else -1.0, 0.0)
        else:
            n = (0.0, 1.0 if dy > 0 else -1.0)
        t = (-n[1], n[0])
        # rotate so the pad on the anchor's net points back at the anchor (radial orientation)
        mypads = [p for p in fp.Pads() if p.GetNetname() == anet] or list(fp.Pads())
        best = None
        for rot in (0, 90, 180, 270):
            fp.SetOrientationDegrees(rot)
            fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
            q = mypads[0].GetPosition()
            qx, qy = pcbnew.ToMM(q.x), pcbnew.ToMM(q.y)
            score = qx * n[0] + qy * n[1]          # most negative = pointing back at the anchor
            if best is None or score < best[0]:
                best = (score, rot)
        fp.SetOrientationDegrees(best[1])
        obb = bbox(ofp)
        # a part that also connects somewhere else (series / pull resistor, divider, filter) goes on the side of
        # the anchor pin that faces that other connection, but only a *near* one: taking every pad on the net (GND
        # is everywhere) would point at the board centre and put the part on the far side of the chip
        FAR_R = 4.0
        far = [q for nn in {q.GetNetname() for q in fp.Pads()} - POWER_NETS - {''}
               for r2, q in fixed_pads.get(nn, ())
               if not (r2 == oref and q.GetNumber() == apad.GetNumber())
               and math.hypot(pcbnew.ToMM(q.GetPosition().x) - px, pcbnew.ToMM(q.GetPosition().y) - py) <= FAR_R]
        dirs = [n, t, (-t[0], -t[1])]
        if far:
            tx = sum(pcbnew.ToMM(q.GetPosition().x) for q in far) / len(far) - px
            ty = sum(pcbnew.ToMM(q.GetPosition().y) for q in far) / len(far) - py
            dirs.sort(key=lambda u: -(u[0] * tx + u[1] * ty))
        # then the other sides (at a board edge or in a crowd), inward last.  Nearest spot first: candidates are
        # ordered by their real distance from the anchor pin, ties broken by side, so a part never lands far out on
        # its preferred side while a closer spot is free on another, and never on the far side of the chip while a
        # closer spot on the pin's own side is free
        if oref in HORIZONTAL_FIRST:
            dirs.sort(key=lambda u: u[0] == 0)          # east / west before north / south (stable otherwise)
        cand = dirs + [(-n[0], -n[1])]
        edge = {(1.0, 0.0): obb[2] - px, (-1.0, 0.0): px - obb[0], (0.0, 1.0): obb[3] - py, (0.0, -1.0): py - obb[1]}
        offsets = [0.0] + [v for k in range(1, 14) for v in (0.55 * k, -0.55 * k)]
        spots = []
        for k in range(24):
            for order, dirn in enumerate(cand):
                d = max(edge[dirn], 0.0) + 0.9 + 0.5 * k
                for s in offsets:
                    spots.append((math.hypot(d, s), order, dirn, d, s))
        spots.sort(key=lambda q: (round(q[0], 3), q[1]))
        for _, _, dirn, d, s in spots:
            tt = (-dirn[1], dirn[0])
            x = px + dirn[0] * d + tt[0] * s
            y = py + dirn[1] * d + tt[1] * s
            fp.SetPosition(pcbnew.VECTOR2I_MM(round(x / 0.05) * 0.05, round(y / 0.05) * 0.05))
            # of the rotations that leave the part on the pin's side, take the one whose pad on the anchor's net ends
            # up nearest the anchor pin, so the connection never runs to the far end of the part
            rots = []
            for dr in (0, 180, 90, 270):
                fp.SetOrientationDegrees((best[1] + dr) % 360)
                q = mypads[0].GetPosition()
                rots.append((math.hypot(pcbnew.ToMM(q.x) - px, pcbnew.ToMM(q.y) - py), dr))
            for _, dr in sorted(rots):
                fp.SetOrientationDegrees((best[1] + dr) % 360)
                bb = bbox(fp)
                if box_ok(bb, placed_boxes, gap) and \
                        all(box_ok((bb[0] + dx, bb[1], bb[2] + dx, bb[3]), placed_boxes, gap) for dx in shifts):
                    if os.environ.get('GENPCB_DEBUG') == ref:
                        q = mypads[0].GetPosition()
                        print(f'    {ref} -> {oref}.{apad.GetNumber()} dirn={dirn} rot={fp.GetOrientationDegrees()} '
                              f'padsig=({pcbnew.ToMM(q.x):.2f},{pcbnew.ToMM(q.y):.2f}) '
                              f'd={math.hypot(pcbnew.ToMM(q.x) - px, pcbnew.ToMM(q.y) - py):.2f}', flush=True)
                    if limit is not None and math.hypot(x - px, y - py) > limit:
                        return None        # no spot right beside this pin: the caller tries another pin of the supply
                    return bb
        return None

    fixed_pads = {}                       # net -> [(ref, pad)] on the hand-placed parts
    for r2, f2 in fixed.items():
        for q in f2.Pads():
            if q.GetNetname():
                fixed_pads.setdefault(q.GetNetname(), []).append((r2, q))
    twin_of = {d: (src, dx) for src, lst in MACRO_TWINS.items() for d, dx in lst}
    byref = dict(comps)

    def source_of(ref):                   # the part in the first macro that this one is a copy of, if any
        if block_of(ref) not in twin_of:
            return None
        head = ref.rstrip('0123456789')
        src = f'{head}{twin_of[block_of(ref)][0]}{ref[len(head):][-2:]}'
        return src if src in byref else None
    auto = [(r, f) for r, f in comps if r not in PLACEMENT and source_of(r) is None]

    # ── per-pin decoupling caps onto B.Cu, beside the pin they serve (rev 9) ────────────────────────────────────────
    # One cap per supply pin of the dense ICs listed in PIN_CAP_CHIPS, flipped to the bottom and put as close to its pin
    # as the geometry allows: first *under* the body (centre distance PIN_CAP_UNDER inside the pin), then just outside it
    # (PIN_CAP_OUT).  The cap's pad on the supply net is turned towards the pin, so the connection is the pin's own
    # fan-out via plus the planes - a few hundred um of track at most - instead of the 5-12 mm F.Cu run the old ring
    # placement produced.  A cap that fits neither goes back to the normal auto-placement.  Every chip is handled on its
    # own (the macro copies too): their geometries are identical, so each gets the same arrangement.
    pin_caps = {}
    pin_pairs = {}                                 # cap -> the pin it decouples; tools/route.py ties them together
    placed_refs = set()
    for cref in PIN_CAP_CHIPS:
        cfp = fixed.get(cref)
        if cfp is None:
            continue
        c = cfp.GetPosition()
        cx, cy = pcbnew.ToMM(c.x), pcbnew.ToMM(c.y)
        body = bbox(cfp)
        kep = EP_KEEPOUT.get(cref, 0.0)
        # spread the caps of this chip along the edge they sit on so they clear the gap: pins packed at the pin
        # pitch (often 0.4-1.2 mm) are too tight for a cap of this size, so the cap is placed a bit away from the
        # pin, away from the centre, while sharing its column with its antipode (the two caps in a line, one north
        # one south, tied to the same GND run).  Only used for pairs of pins on the same edge column.
        # Under the body (the KVM's way, the default) or *outward*, just past the pin (PIN_CAP_OUTWARD: chips with no
        # room under the body - small packages, or an exposed pad's via array filling it), sticking out past the body
        # edge by at most PIN_CAP_STICK, the caps' columns spread PIN_CAP_SPREAD apart along that edge (2026-12-01)
        outward = cref in globals().get('PIN_CAP_OUTWARD', ())
        stick = globals().get('PIN_CAP_STICK', 0.4) if outward else 0.0
        spread = globals().get('PIN_CAP_SPREAD', 0.0) if outward else 0.0
        # the two power muxes only get their *input* caps at the pin: their +5 V output caps are 22 uF bulk and belong in
        # the open (in the crowded power block they have nowhere to go under the part, and taking their spots parked
        # them off the board)
        vbus_only = cref in ('U401', 'U402')
        pads = [p for p in cfp.Pads()
                if p.GetNetname() and p.GetNetname() != 'GND'
                and (p.GetNetname().startswith('VBUS') if vbus_only else p.GetNetname() in POWER_NETS)]
        # scarce supplies first (+1V1 has 3 pins, +3V3 11 on the RP2354B): they have the fewest pins to sit at
        pads.sort(key=lambda p: (sum(1 for q in cfp.Pads() if q.GetNetname() == p.GetNetname()), p.GetNumber()))
        # spread the caps along the chip edge (away from its centre) so the row clears GAP: pair the pins on the
        # same edge column and give each column a spread position, so each of the two caps in the column share the
        # same x (and the same GND run) instead of sitting 0.4 mm apart
        col_by_pin = {}
        if spread:
            # the tangent axis: vertical (north/south pins) or horizontal (east/west pins)
            def edge_axis(p):
                d = pcbnew.ToMM(p.GetPosition().y) - cy
                dx = pcbnew.ToMM(p.GetPosition().x) - cx
                return ('x' if abs(d) > abs(dx) else 'y'), (pcbnew.ToMM(p.GetPosition().x) if abs(d) > abs(dx)
                                                          else pcbnew.ToMM(p.GetPosition().y))
            col_of_pin = {}
            for pin in pads:
                ax, coord = edge_axis(pin)
                col_of_pin[id(pin)] = (ax, coord)
            # the columns are the distinct coords, spread over the body with min pitch `spread`
            for ax, _ in {(ax, 0) for ax, _ in col_of_pin.values()}:
                cols = sorted({c for a, c in col_of_pin.values() if a == ax})
                if len(cols) < 2:
                    continue
                pitch = spread
                # the columns are clustered at their own pin positions; the spread positions are centered on the
                # mean of the pins' coords, so each cap stays a bit away from its pin (away from the centre)
                mean_coord = sum(cols) / len(cols)
                n_cols = len(cols)
                spread_pos = [mean_coord + (i - (n_cols - 1) / 2) * pitch for i in range(n_cols)]
                for coord, target in zip(cols, spread_pos):
                    for pin in pads:
                        if col_of_pin[id(pin)][1] == coord and col_of_pin[id(pin)][0] == ax:
                            col_by_pin[id(pin)] = (ax, target)
        for pin in pads:
            net = pin.GetNetname()
            cand = [(r, f) for r, f in comps if r not in PLACEMENT and r not in placed_refs
                    and block_of(r) == block_of(cref)
                    and {q.GetNetname() for q in f.Pads()} == {net, 'GND'}]
            if not cand:
                continue
            # the per-pin 100 nF first: a bulk 1 uF/4.7 uF/10 uF belongs in the open, not squeezed under a body
            cand.sort(key=lambda rf: (0 if rf[1].GetValue().lower().replace('µ', 'u') in ('100nf', '100n', '0.1uf')
                                      else 1, rf[0]))
            ref, fp = cand[0]
            pp = pin.GetPosition()
            px, py = pcbnew.ToMM(pp.x), pcbnew.ToMM(pp.y)
            # the normal: out of the pin, from the original (unshifted) pin position
            dx, dy = px - cx, py - cy
            n = ((1.0, 0.0) if dx > 0 else (-1.0, 0.0)) if abs(dx) >= abs(dy) else \
                ((0.0, 1.0) if dy > 0 else (0.0, -1.0))
            # the cap column: pin-anchored, or shifted to the shared spread position (2 in line, shared GND)
            ax, target = col_by_pin.get(id(pin), (None, None))
            if ax == 'x' and target is not None:
                px = target
            elif ax == 'y' and target is not None:
                py = target
            rail_pad = next(q for q in fp.Pads() if q.GetNetname() == net)
            board.Add(fp)                                     # KiCad only flips a footprint that is on a board
            fp.Flip(fp.GetPosition(), False)                  # bottom side; the pads keep their nets
            # the rotation whose supply pad points at the pin (place_near's trick, on the flipped part): under the body
            # the pin is outward of the cap, outward of the body it is inward of it
            best = None
            sgn = -1.0 if outward else 1.0
            for rot in (0, 90, 180, 270):
                fp.SetOrientationDegrees(rot)
                fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
                q = rail_pad.GetPosition()
                score = sgn * (pcbnew.ToMM(q.x) * n[0] + pcbnew.ToMM(q.y) * n[1])
                if best is None or score > best[0]:
                    best = (score, rot)
            rot0 = best[1]
            fp.SetOrientationDegrees(rot0)
            fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
            # the first distance that leaves VIA_GAP of bare laminate between the chip's pad and the cap's own pad, so the
            # cap's via has a home exactly between them (measured on rev 9: at a flat 1.05 mm the pads of U501 lost 0.8 mm
            # wide pads and the cap's 0.56 mm pads left only 0.34 mm of laminate - no room, so the via went to the fan-out
            # ring and its track ran back out)
            # UNDER the body, with VIA_GAP of bare laminate between the chip's pad and the cap's own pad: that gap is
            # where the cap's via goes, so the tie is pin -> 0.8 mm -> via -> 0.7 mm -> cap pad, all inside the package
            # outline (rev 9, 2026-10-26: measured gap 1.09 mm on the RP2354B and 1.11 mm on the AT32s, and the caps
            # fitted; the fan-out pins that lost their sites in those runs were unrelated to the caps - it was pairs
            # dropping vias inside the QFN interior, see route.py's PIN_VIA_FREE / legal_via)
            pb = pin.GetBoundingBox()
            pin_half = 0.5 * (pcbnew.ToMM(pb.GetWidth()) * abs(n[0]) + pcbnew.ToMM(pb.GetHeight()) * abs(n[1]))
            q = rail_pad.GetPosition()
            pad_off = abs(pcbnew.ToMM(q.x) * n[0] + pcbnew.ToMM(q.y) * n[1])
            rb = rail_pad.GetBoundingBox()
            cap_half = 0.5 * (pcbnew.ToMM(rb.GetWidth()) * abs(n[0]) + pcbnew.ToMM(rb.GetHeight()) * abs(n[1]))
            # a board may want one chip's caps further out (typeB: the redriver's, behind vias planned between its lanes)
            via_gap = globals().get('PIN_CAP_VIA_GAP', {}).get(cref, VIA_GAP)
            d0 = round((pin_half + cap_half + via_gap + pad_off) / 0.05) * 0.05
            under_dists = tuple(round(d0 + 0.2 * k, 2) for k in range(len(PIN_CAP_UNDER)))

            spot, how = None, ''
            # PIN_CAP_AT (2026-12-03): a board can fix the spot of a pin's cap, {'CHIP.PIN': (x, y)} - Type A's redriver
            # input caps sit between their tie via and the chip, the supply pad on the via; the rotation is the one
            # computed above (the supply pad towards the pin's side of the cap)
            at = globals().get('PIN_CAP_AT', {}).get(f'{cref}.{pin.GetNumber()}')
            if at is not None:
                if sgn < 0:                               # an outward chip: turn the supply pad round to face outward
                    for rot in (0, 90, 180, 270):
                        fp.SetOrientationDegrees(rot)
                        fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
                        q = rail_pad.GetPosition()
                        if pcbnew.ToMM(q.x) * n[0] + pcbnew.ToMM(q.y) * n[1] > 0.1:
                            rot0 = rot
                            break
                fp.SetOrientationDegrees(rot0)
                fp.SetPosition(pcbnew.VECTOR2I_MM(*at))
                under_dists = ()
                spot, how = bbox(fp), 'fixed'
                FIXED_PIN_CAPS.add(ref)                   # the face pass below leaves its orientation alone
            for d in under_dists:
                # the cap goes *out* of the body past the pin (toward the lanes): past the pin, leaving VIA_GAP of
                # bare laminate between the chip's pad and the cap's own pad -- the cap's via has a home exactly there
                x, y = px - sgn * n[0] * d, py - sgn * n[1] * d     # inward: under the body; outward: past the pin
                fp.SetOrientationDegrees(rot0)
                fp.SetPosition(pcbnew.VECTOR2I_MM(round(x / 0.05) * 0.05, round(y / 0.05) * 0.05))
                bb = bbox(fp)
                # under the body, with the cap allowed to stick out past the edge it faces (toward the lanes) by
                # PIN_CAP_STICK -- the body plus a bit is how the two-in-line arrangement (north + south, shared GND) fits
                stick_x = stick if abs(n[0]) > 0.5 else 0.0
                stick_y = stick if abs(n[1]) > 0.5 else 0.0
                if not (bb[0] >= body[0] - stick_x and bb[1] >= body[1] - stick_y
                        and bb[2] <= body[2] + stick_x and bb[3] <= body[3] + stick_y):
                    continue                              # under the body
                if kep and not (bb[2] <= cx - kep or bb[0] >= cx + kep
                                or bb[3] <= cy - kep or bb[1] >= cy + kep):
                    continue                              # over the exposed pad's via cluster
                if bb[0] < X0 + EDGE_MIN or bb[1] < Y0 + EDGE_MIN or bb[2] > X1 - EDGE_MIN                         or bb[3] > Y1 - EDGE_MIN:
                    continue
                if any(overlaps(bb, bbox(f), GAP) for r2, f in comps
                       if f is not fp and f.GetLayer() == pcbnew.B_Cu):
                    continue
                spot, how = bb, 'under'
                break
            if spot is None:
                fp.Flip(fp.GetPosition(), False)             # put it back: the normal pass will place it
                board.Remove(fp)
                continue
            placed_refs.add(ref)
            pin_caps[ref] = spot
            pin_pairs[ref] = {'chip': cref, 'pin': pin.GetNumber(), 'net': net}
            if os.environ.get('GENPCB_PINCAPS'):
                q = rail_pad.GetPosition()
                print(f'  pin cap {ref} {fp.GetValue()} -> {cref}.{pin.GetNumber()} {net} '
                      f'({pcbnew.ToMM(fp.GetPosition().x):.2f},{pcbnew.ToMM(fp.GetPosition().y):.2f}) {how} '
                      f'pad {math.hypot(pcbnew.ToMM(q.x) - px, pcbnew.ToMM(q.y) - py):.2f} mm from the pin',
                      flush=True)
    pin_caps_bottom = list(pin_caps.values())      # B.Cu: kept out of placed_boxes (that list is the top side)
    if pin_pairs:                                  # the router reads this and wires each pin straight to its cap
        pair_path = PIN_CAPS_FILE
        os.makedirs(os.path.dirname(pair_path), exist_ok=True)
        with open(pair_path, 'w') as fh:
            json.dump(pin_pairs, fh, indent=1, sort_keys=True)
    auto = [rf for rf in auto if rf[0] not in pin_caps]
    if pin_caps:
        print(f'per-pin decoupling caps on B.Cu: {len(pin_caps)}', flush=True)

    # the chips' pads per net: a supply with only a couple of pins on a chip (the RP2354B's +1V1 / RP_VREG, fed by
    # the external LDO) has no ring to spread along, so its caps must take the nearest spots before the +3V3 caps
    # (13 pins on the same chip) fill the whole ring and push them 9-11 mm out
    chip_pads = {}
    for ref2, fp2 in comps:
        if ref2 not in ESCAPE_RING:
            continue
        for q in fp2.Pads():
            if q.GetNetname():
                chip_pads[q.GetNetname()] = chip_pads.get(q.GetNetname(), 0) + 1

    def scarce(rf):
        nets = {p.GetNetname() for p in rf[1].Pads()} - {'GND', ''}
        return min((chip_pads.get(n, 99) for n in nets), default=99)

    twinned = lambda rf: block_of(rf[0]) in MACRO_TWINS
    supply = lambda rf: {p.GetNetname() for p in rf[1].Pads()} <= POWER_NETS
    # the first macro of each kind first (its spots must also be free in its copies), then the rest; decoupling
    # first in each group (it wants the closest spots), the constrained supplies first among those, then schematic order
    auto.sort(key=lambda rf: (0 if twinned(rf) else 1,
                              0 if rf[0] in PIN_FIRST else 1,
                              0 if supply(rf) else 1,
                              scarce(rf) if supply(rf) else 0, block_of(rf[0])))
    failed = []
    for ref, fp in auto:
        if ref.startswith('H'):
            continue
        shifts = [dx for _, dx in MACRO_TWINS.get(block_of(ref), [])]
        # a plain decoupling cap may try every pin of its supply until one has a spot right beside it (within its
        # chip's escape ring plus a little); other parts belong to the one pin their signal net names, so they go
        # as far as they must.  Without this the caps whose supply only has pins on the chip's crowded sides (the
        # RP2354B's +1V1 / RP_VREG, AT32 #1's +3V3) ended up 10-15 mm away
        supply_only = not ({p.GetNetname() for p in fp.Pads()} - POWER_NETS)
        cands = anchors_for(ref, fp)
        same_chip = [c for c in cands if c[0] == cands[0][0]] if cands else []
        bb, took = None, None
        for a in (same_chip if supply_only else cands[:1]):     # only pins of the same chip: never another chip's supply
            bb = place_near(fp, a, shifts, limit=ESCAPE_RING.get(a[0], 2.0) + 1.8 if supply_only else None)
            if bb:
                took = a
                break
        if bb is None and cands:
            bb = place_near(fp, cands[0], shifts)      # no pin had room nearby: take the intended one after all
            took = cands[0]
        if took is not None and supply_only:           # spread the next cap of this supply to another pin
            k = (took[0], took[1].GetNumber())
            used_power_pins[k] = used_power_pins.get(k, 0) + 1
        if bb is None:
            failed.append(ref)
            fp.SetPosition(pcbnew.VECTOR2I_MM(X1 + 10, Y0 + 5 + 2 * len(failed)))
        else:
            placed_boxes.append(bb)
            placed_boxes.extend((bb[0] + dx, bb[1], bb[2] + dx, bb[3]) for dx in shifts)
        board.Add(fp)
        # its copies in the other macros: same part number within the block, moved by the macro pitch
        for dst, dx in MACRO_TWINS.get(block_of(ref), []):
            head = ref.rstrip('0123456789')
            twin = byref[f'{head}{dst}{ref[len(head):][-2:]}']
            if twin.GetReference() in PLACEMENT:
                continue     # hand-placed twin keeps its own spot (rev 8: U601 sits where Hub-0's R705 would land)
            q = fp.GetPosition()
            twin.SetOrientationDegrees(fp.GetOrientationDegrees())
            twin.SetPosition(pcbnew.VECTOR2I_MM(pcbnew.ToMM(q.x) + dx, pcbnew.ToMM(q.y)))
            board.Add(twin)

    # ── the hubs' VDD33 caps on B.Cu, under their own pins (rev 11, 2026-10-27, user) ─────────────────────────────────
    # The per-pin pass above finds no spot under a hub (0.5 mm between the exposed-pad via keep-out and the pins) and
    # "just outside the pin" is the USB pairs' corridor, so the six 100 nF caps of each hub sat in the ring 5.1-8.1 mm
    # away, joined only through In2.Cu.  Here each one goes on B.Cu *radially under its pin*: the +3V3 pad under the pin's
    # outer end, the GND pad inwards, facing an exposed-pad GND via; the tie is pin -> HUB_TIE_OUT on F.Cu -> via just
    # past the pin tip (where the hubs' +3V3 fan-out via already sat) -> HUB_TIE_GAP on B.Cu -> cap.  This runs after the
    # whole placement, so no other part moves; the ring spots the caps leave stay empty.
    for cref in HUB_PIN_CAPS:
        cfp = fixed[cref]
        c = cfp.GetPosition()
        cx, cy = pcbnew.ToMM(c.x), pcbnew.ToMM(c.y)
        ring_caps = globals().get('HUB_RING_CAPS', {}).get(cref, ())
        free_caps = [(r, f) for r, f in comps if block_of(r) == block_of(cref) and r.startswith('C')
                     and r not in ring_caps
                     and {q.GetNetname() for q in f.Pads()} == {'+3V3', 'GND'}
                     and f.GetValue().lower() in ('100nf', '100n', '0.1uf')]
        for pin in sorted((p for p in cfp.Pads() if p.GetNetname() == '+3V3'), key=lambda p: int(p.GetNumber())):
            px, py = pcbnew.ToMM(pin.GetPosition().x), pcbnew.ToMM(pin.GetPosition().y)
            dx, dy = px - cx, py - cy
            n = ((1.0, 0.0) if dx > 0 else (-1.0, 0.0)) if abs(dx) >= abs(dy) else ((0.0, 1.0) if dy > 0 else (0.0, -1.0))
            pb = pin.GetBoundingBox()
            pin_half = 0.5 * (pcbnew.ToMM(pb.GetWidth()) * abs(n[0]) + pcbnew.ToMM(pb.GetHeight()) * abs(n[1]))
            vx, vy = px + n[0] * (pin_half + HUB_TIE_OUT), py + n[1] * (pin_half + HUB_TIE_OUT)
            vx, vy = round(vx / 0.05) * 0.05, round(vy / 0.05) * 0.05
            if (cref, pin.GetNumber()) in HUB_PIN_CAPS_SKIP:
                continue                                  # its cap stays in the ring (same mapping as the other hubs)
            if not free_caps:
                print(f'hub cap: none left for {cref}.{pin.GetNumber()}', flush=True)
                continue
            # the cap that sat nearest this pin, so the three hub macros keep one mapping (C701/C801/C901 ...)
            ref, fp = min(free_caps, key=lambda rf: math.hypot(pcbnew.ToMM(rf[1].GetPosition().x) - px,
                                                                  pcbnew.ToMM(rf[1].GetPosition().y) - py))
            free_caps.remove((ref, fp))
            if fp.GetLayer() != pcbnew.B_Cu:
                fp.Flip(fp.GetPosition(), False)
            rail = next(q for q in fp.Pads() if q.GetNetname() == '+3V3')
            best = None
            for rot in (0, 90, 180, 270):                  # the +3V3 pad outwards, towards the pin's via
                fp.SetOrientationDegrees(rot)
                fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
                q = rail.GetPosition()
                score = pcbnew.ToMM(q.x) * n[0] + pcbnew.ToMM(q.y) * n[1]
                if best is None or score > best[0]:
                    best = (score, rot)
            fp.SetOrientationDegrees(best[1])
            fp.SetPosition(pcbnew.VECTOR2I_MM(0, 0))
            q = rail.GetPosition()
            rb = rail.GetBoundingBox()
            rail_half = 0.5 * (pcbnew.ToMM(rb.GetWidth()) * abs(n[0]) + pcbnew.ToMM(rb.GetHeight()) * abs(n[1]))
            tx = vx - n[0] * (0.3 + HUB_TIE_GAP + rail_half)      # rail pad centre: HUB_TIE_GAP inside the via's edge
            ty = vy - n[1] * (0.3 + HUB_TIE_GAP + rail_half)
            fp.SetPosition(pcbnew.VECTOR2I_MM(round((tx - pcbnew.ToMM(q.x)) / 0.025) * 0.025,
                                              round((ty - pcbnew.ToMM(q.y)) / 0.025) * 0.025))
            bb = bbox(fp)
            clash = [r2 for r2, f2 in comps if f2 is not fp and f2.GetLayer() == pcbnew.B_Cu and overlaps(bb, bbox(f2), 0.1)]
            if clash:
                print(f'hub cap {ref} under {cref}.{pin.GetNumber()} overlaps {clash}', flush=True)
            pin_pairs[ref] = {'chip': cref, 'pin': pin.GetNumber(), 'net': '+3V3', 'via': [round(vx, 3), round(vy, 3)]}
    if pin_pairs:                                  # rewritten with the hub caps' outward ties
        with open(PIN_CAPS_FILE, 'w') as fh:
            json.dump(pin_pairs, fh, indent=1, sort_keys=True)
    print(f'hub VDD33 caps on B.Cu: {sum(1 for v in pin_pairs.values() if "via" in v)}', flush=True)

    # ── two-pad parts turned to face their chip (2026-12-01, the user: "some resistors and aux components may face the
    # wrong way - i.e. not the signal pin against the direction of the IC it connects to").  A resistor's signal pad, a
    # cap's supply pad beside GND, an inductor's switch-node pad: toward the nearest chip pin on its net (within
    # FACE_REACH).  A part whose both ends serve chips turns if that shortens the two together.  Turned 180 degrees about
    # its centre a part keeps its outline, so nothing else moves.  Opt-in per board (FACE_PINS); the supply rails a
    # pull-up's far end sits on are POWER_NETS plus FACE_RAILS.
    if globals().get('FACE_PINS'):
        rails = set(POWER_NETS) | set(globals().get('FACE_RAILS', ()))
        reach = globals().get('FACE_REACH', 6.0)
        chip_pins = {}
        for f in board.GetFootprints():
            if f.GetReference()[0] in 'UJQ' and len(f.Pads()) > 2:
                for p in f.Pads():
                    q = p.GetPosition()
                    chip_pins.setdefault(p.GetNetname(), []).append((pcbnew.ToMM(q.x), pcbnew.ToMM(q.y)))
        turned = []
        for f in board.GetFootprints():
            pads = [p for p in f.Pads() if p.GetNetname()]
            if f.GetReference()[0] not in 'RCL' or len(pads) != 2 or f.GetReference() in FIXED_PIN_CAPS:
                continue
            nets = [p.GetNetname() for p in pads]
            xy = [(pcbnew.ToMM(p.GetPosition().x), pcbnew.ToMM(p.GetPosition().y)) for p in pads]
            ends = ([k for k in (0, 1) if nets[k] not in rails]
                    or [k for k in (0, 1) if nets[k] != 'GND' and nets[1 - k] == 'GND'])
            own = other = 0.0
            for k in ends:
                cand = chip_pins.get(nets[k], [])
                if not cand:
                    continue
                px, py = min(cand, key=lambda t: math.hypot(t[0] - xy[k][0], t[1] - xy[k][1]))
                if math.hypot(px - xy[k][0], py - xy[k][1]) > reach:
                    continue
                own += math.hypot(px - xy[k][0], py - xy[k][1])
                other += math.hypot(px - xy[1 - k][0], py - xy[1 - k][1])
            if other < own - 0.05:
                f.SetOrientationDegrees(f.GetOrientationDegrees() + 180.0)
                turned.append(f.GetReference())
        print(f'turned to face their chip: {len(turned)} {sorted(turned)}', flush=True)

    # board outline
    pts = [(X0, Y0), (X1, Y0), (X1, Y1), (X0, Y1)]
    for a, b in zip(pts, pts[1:] + pts[:1]):
        seg = pcbnew.PCB_SHAPE(board)
        seg.SetShape(pcbnew.SHAPE_T_SEGMENT)
        seg.SetStart(pcbnew.VECTOR2I_MM(*a))
        seg.SetEnd(pcbnew.VECTOR2I_MM(*b))
        seg.SetLayer(pcbnew.Edge_Cuts)
        seg.SetWidth(pcbnew.FromMM(0.05))
        board.Add(seg)

    place_silk_text(board)
    place_badge(board)
    place_antenna_keepout(board)
    place_plane_voids(board)

    # place/drill origin at the bottom-left corner: CPL and gerbers share it (tools/make_fab.py)
    board.GetDesignSettings().SetAuxOrigin(pcbnew.VECTOR2I_MM(X0, Y1))

    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    with open(PCB.replace('.kicad_pcb', '.kicad_dru'), 'w') as f:
        f.write(DRC_RULES)
    write_stackup()
    print(f'wrote {PCB}:{len(comps)} footprints ({len(PLACEMENT)} placed by hand), {len(netinfo)} nets')
    if failed:
        print('NOT PLACED (parked right of the board):', ' '.join(failed))


def place_antenna_keepout(board):
    """ANT_KEEPOUT as a board-level rule area: no tracks, vias or zone fills on any copper layer; pads and footprints
    are allowed, so the module itself does not violate it.  On the board, not in the module: a zone inside the
    footprint made the board's copy differ from the library's (DRC lib_footprint_mismatch); route.py reads both."""
    fp = board.FindFootprintByReference(globals().get('ANT_REF', 'U1701'))   # a board's own, else kvm's
    if fp is None:
        return
    x0, y0, x1, y1 = ANT_KEEPOUT
    keep = pcbnew.ZONE(board)
    keep.SetIsRuleArea(True)
    keep.SetZoneName('antenna')
    keep.SetDoNotAllowVias(True)
    keep.SetDoNotAllowTracks(True)
    keep.SetDoNotAllowZoneFills(True)
    keep.SetDoNotAllowPads(False)
    keep.SetDoNotAllowFootprints(False)
    keep.SetLayerSet(pcbnew.LSET.AllCuMask())
    o = keep.Outline()
    o.NewOutline()
    ex, ey = ESP_AT
    for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1)):
        o.Append(pcbnew.FromMM(ex + x), pcbnew.FromMM(ey + y))
    board.Add(keep)


PLANE_VOID_PREFIX = 'void '


def place_plane_voids(board):
    """PLANE_VOIDS ({layer: [refs]}, a board's own; none on the KVM): the reference plane cut out under each pad of
    each listed part, as a board-level rule area the pad's size - no zone fill and no tracks on that layer, vias and
    pads allowed.  For Type B's DP coupling caps (2026-12-03): an 0402 pad over In1.Cu 0.0994 mm down solves to a
    42.5 ohm pair (tools/zsolve.py, the lane is 99.8), over In2.Cu (the cut-out) to 123 ohm - before the cap body's
    own capacitance, which pulls it back toward 100.  Rule areas survive route.py's write_board.
    PLANE_VOID_GUARD = (layer, margin mm): the plane the pads see instead keeps tracks out under each void, grown by
    the margin (its fill stays) - the first run with the voids had COM_AUX_N on In2.Cu right under two of the pads.
    An entry may also be (ref, net regex): only that part's pads whose net matches - the video receptacles' lane pads
    (2026-12-09): a 0.30 x 2.65 mm pad pair over In1.Cu solves to 67 ohm (Type A, 70 on Type B's 0.28 mm pads), over
    In2.Cu to 113 / 119, -17 -> -27 dB reflected at 4.05 GHz."""
    n = 0

    def area(name, layer, bb, grow, fill_ok):
        z = pcbnew.ZONE(board)
        z.SetIsRuleArea(True)
        z.SetZoneName(name)
        z.SetDoNotAllowZoneFills(not fill_ok)
        z.SetDoNotAllowTracks(True)
        z.SetDoNotAllowVias(False)
        z.SetDoNotAllowPads(False)
        z.SetDoNotAllowFootprints(False)
        z.SetLayer(layer)
        o = z.Outline()
        o.NewOutline()
        g = pcbnew.FromMM(grow)
        x0, y0, x1, y1 = bb.GetLeft() - g, bb.GetTop() - g, bb.GetRight() + g, bb.GetBottom() + g
        for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1)):
            o.Append(x, y)
        board.Add(z)

    guard = globals().get('PLANE_VOID_GUARD')
    for lname, refs in globals().get('PLANE_VOIDS', {}).items():
        layer = board.GetLayerID(lname)
        for entry in refs:
            ref, only = entry if isinstance(entry, tuple) else (entry, None)
            fp = board.FindFootprintByReference(ref)
            for pad in fp.Pads():
                if only and not re.search(only, pad.GetNetname()):
                    continue
                bb = pad.GetBoundingBox()
                area(f'{PLANE_VOID_PREFIX}{ref}.{pad.GetNumber()}', layer, bb, 0.0, False)
                n += 1
                if guard:
                    area(f'{PLANE_VOID_PREFIX}guard {ref}.{pad.GetNumber()}', board.GetLayerID(guard[0]), bb,
                         guard[1], True)
    return n


def write_voids():
    """Re-place just the PLANE_VOIDS rule areas on an existing (routed) board and refill its zones; tracks, vias and
    every part stay as they are (the old voids are dropped from the file first, as write_badge does the logos)."""
    def is_void(n):
        return isinstance(n, list) and n and n[0] == 'zone' and any(
            isinstance(v, list) and v and v[0] == 'name' and str(v[1]).startswith(PLANE_VOID_PREFIX) for v in n)
    tree = [n for n in parse(open(PCB).read()) if not is_void(n)]
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    n = place_plane_voids(board)
    pcbnew.ZONE_FILLER(board).Fill(board.Zones())
    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    return n


def place_silk_text(board):
    """SILK_TEXT: the board's labels, (text, (x, y), rotation) on F.SilkS."""
    for text, (x, y), rot in SILK_TEXT:
        t = pcbnew.PCB_TEXT(board)
        t.SetText(text)
        t.SetPosition(pcbnew.VECTOR2I_MM(x, y))
        t.SetLayer(pcbnew.F_SilkS)
        t.SetTextSize(pcbnew.VECTOR2I_MM(0.8, 0.8))
        t.SetTextThickness(pcbnew.FromMM(0.15))
        t.SetTextAngleDegrees(rot)
        board.Add(t)
    return len(SILK_TEXT)


DRAWING_LAYERS = (pcbnew.F_SilkS, pcbnew.B_SilkS, pcbnew.F_Fab, pcbnew.B_Fab)


DRAWING_KINDS = ('fp_line', 'fp_arc', 'fp_circle', 'fp_rect', 'fp_poly')
DRAWING_LAYERS = ('F.SilkS', 'F.Fab')
_LIB_DRAWINGS = {}


def _is_drawing(n, layers):
    return (isinstance(n, list) and n and n[0] in DRAWING_KINDS and first(n, 'layer') is not None
            and str(first(n, 'layer')[1]) in layers)


def _flipped(n):
    """A library drawing as a back-side footprint stores it: y negated, F.* layers to B.*."""
    if not isinstance(n, list):
        return n
    if n and n[0] in ('start', 'mid', 'end', 'center', 'xy'):
        return [n[0], n[1], f'{-float(n[2]):g}'] + n[3:]
    if n and n[0] == 'layer':
        return ['layer', Q(str(n[1]).replace('F.', 'B.', 1))]
    return [_flipped(c) for c in n]


def _key(n):
    """A drawing for comparison: its uuid dropped, its numbers rounded."""
    if isinstance(n, list):
        return tuple(_key(c) for c in n if not (isinstance(c, list) and c and c[0] == 'uuid'))
    if not isinstance(n, Q):
        try:
            return round(float(n), 4)
        except ValueError:
            pass
    return str(n)


def lib_drawings(fpid, layers=DRAWING_LAYERS):
    """The library footprint's drawings on `layers` (S-expression nodes; silkscreen and fab by default), None for a
    footprint not in a library."""
    if (fpid, layers) not in _LIB_DRAWINGS:
        lib, _, name = fpid.partition(':')
        path = os.path.join(FPLIBS.get(lib, os.path.join(SYSFP, lib + '.pretty')), name + '.kicad_mod')
        _LIB_DRAWINGS[fpid, layers] = ([n for n in parse(open(path).read()) if _is_drawing(n, layers)]
                                       if lib and name and os.path.exists(path) else None)
    return _LIB_DRAWINGS[fpid, layers]


def refresh_drawings(tree, layers_front=DRAWING_LAYERS, lib_only=None):
    """Every footprint's silkscreen / fab drawings (or those on `layers_front`; only footprints of library `lib_only`,
    if given) replaced, in the board's S-expression tree, by its library footprint's where they differ (a back-side
    footprint's mirrored as KiCad stores it).  Pads, texts and everything else stay; returns the references changed.
    On the tree rather than through pcbnew: replacing a footprint's children there crashes it."""
    changed = []
    for fp in tree:
        if not (isinstance(fp, list) and fp and fp[0] == 'footprint') or find(fp, 'board_only'):
            continue
        if lib_only and not str(fp[1]).startswith(lib_only + ':'):
            continue
        new = lib_drawings(str(fp[1]), layers_front)
        if new is None:
            continue
        back = str(first(fp, 'layer')[1]) == 'B.Cu'
        new = [_flipped(n) for n in new] if back else [list(n) for n in new]
        layers = tuple(l.replace('F.', 'B.', 1) for l in layers_front) if back else layers_front
        old = [i for i, n in enumerate(fp) if _is_drawing(n, layers)]
        if sorted(map(_key, (fp[i] for i in old))) == sorted(map(_key, new)):
            continue
        at = old[0] if old else next(i for i, n in enumerate(fp) if isinstance(n, list) and n[0] == 'pad')
        for n in new:
            n[:] = [c for c in n if not (isinstance(c, list) and c and c[0] == 'uuid')] + [['uuid', Q(str(uuid.uuid4()))]]
        fp[:] = [n for i, n in enumerate(fp[:at]) if i not in old] + new + [n for i, n in enumerate(fp[at:], at)
                                                                            if i not in old]
        ref = next((str(p[2]) for p in find(fp, 'property') if str(p[1]) == 'Reference'), '?')
        changed.append(ref)
    return changed


def write_silk():
    """--silk: the labels and the version text placed anew (the old ones, matched by their text, dropped from the file),
    and the footprints' drawings refreshed from their libraries (refresh_drawings); tracks, vias, zones and pads stay."""
    texts = {t for t, _, _ in SILK_TEXT}

    def is_label(n):
        return isinstance(n, list) and n and n[0] == 'gr_text' and (str(n[1]) in texts or is_version_text(n))
    tree = [n for n in parse(open(PCB).read()) if not is_label(n)]
    fps = refresh_drawings(tree)
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    n = place_silk_text(board)
    place_version(board)
    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    return n + 1, fps


def place_badge(board):
    """The logos and the version (LOGOS), board-only footprints that stay out of the BOM and the CPL."""
    place_logos(board)
    place_version(board)


def is_version_text(n):
    """A version text, V<x.y.z>, of this or an earlier HW_VERSION (so a version bump replaces the old one)."""
    return isinstance(n, list) and n and n[0] == 'gr_text' and re.fullmatch(r'V\d+\.\d+\.\d+', str(n[1])) is not None


def place_version(board):
    """The board's version, V<HW_VERSION>, at VERSION_AT."""
    t = pcbnew.PCB_TEXT(board)
    t.SetText(f'V{HW_VERSION}')
    t.SetPosition(pcbnew.VECTOR2I_MM(*VERSION_AT))
    t.SetLayer(pcbnew.F_SilkS)
    t.SetTextSize(pcbnew.VECTOR2I_MM(1.0, 1.0))
    t.SetTextThickness(pcbnew.FromMM(0.15))
    board.Add(t)


def place_logos(board):
    """LOGOS: (ref, footprint, centre, no-via rule area (x0, y0, x1, y1) or None).  The KVM keeps vias out from under
    its logos; the switch boxes got theirs after routing (2026-12-03), over tented vias, so they carry none."""
    for ref, fpid, (x, y), area in LOGOS:
        fp = load_fp(fpid)
        fp.SetReference(ref)
        fp.Reference().SetVisible(False)
        fp.SetBoardOnly(True)
        fp.SetPosition(pcbnew.VECTOR2I_MM(x, y))
        board.Add(fp)
        if area is None:
            continue
        x0, y0, x1, y1 = area
        keep = pcbnew.ZONE(fp)
        keep.SetIsRuleArea(True)
        keep.SetDoNotAllowVias(True)
        for rule in (keep.SetDoNotAllowTracks, keep.SetDoNotAllowPads, keep.SetDoNotAllowZoneFills,
                     keep.SetDoNotAllowFootprints):
            rule(False)
        keep.SetLayerSet(pcbnew.LSET.AllCuMask())
        o = keep.Outline()
        o.NewOutline()
        for px, py in ((x0, y0), (x1, y0), (x1, y1), (x0, y1)):
            o.Append(pcbnew.FromMM(px), pcbnew.FromMM(py))
        fp.Add(keep)


def write_version():
    """--version: only the version text placed anew (the old one, of any version, dropped from the file); the logos,
    which --badge would reload from the installed KiCad's library, and everything else stay as they are."""
    tree = [n for n in parse(open(PCB).read()) if not is_version_text(n)]
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    place_version(board)
    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)


def write_badge():
    """Re-place just the badge (place_badge: the LOGOS footprints and the version text) on an existing (routed) board:
    the old ones are dropped from the file, the board loaded and the badge added by pcbnew; tracks, vias, zones and
    every other part stay as they are."""
    refs = {ref for ref, *_ in LOGOS}

    def is_badge(n):
        if is_version_text(n):
            return True
        return isinstance(n, list) and n and n[0] == 'footprint' and any(
            isinstance(v, list) and v and v[0] == 'property' and str(v[1]) == 'Reference' and str(v[2]) in refs
            for v in n)
    tree = [n for n in parse(open(PCB).read()) if not is_badge(n)]
    tmp = tempfile.NamedTemporaryFile(suffix='.kicad_pcb', delete=False).name
    with open(tmp, 'w') as f:
        f.write(dump(tree) + '\n')
    board = pcbnew.LoadBoard(tmp)
    place_badge(board)
    board.SetFileName(PCB)
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()          # SaveBoard rewrites the project file; keep ours
    pcbnew.SaveBoard(PCB, board)
    with open(pro, 'w') as f:
        f.write(keep)
    return len(LOGOS)


if __name__ == '__main__':
    main()
