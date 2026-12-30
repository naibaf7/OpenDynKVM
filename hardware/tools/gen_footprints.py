#!/usr/bin/env python3
"""
KVM project footprints -- generator (KiCad 10 pcbnew API).

Footprints for parts KiCad's library lacks are converted from the EasyEDA footprint JLCPCB
assembles with (so JLC's placement needs no correction), plus the MX hot-swap key footprint
and the OpenDynKVM logo as silkscreen (from ../branding/, drawn by branding/make_logo.py).
EasyEDA data is cached in tools/easyeda_cache/ (fetched like tools/jlc_align.py does).

Run from hardware/ (network only for uncached parts):   uv run tools/gen_footprints.py
"""
import json
import math
import os
import re
import subprocess
import sys
from functools import reduce

import pcbnew

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIB = os.path.join(HERE, 'CustomFootprints.pretty')
CACHE = os.path.join(HERE, 'tools', 'easyeda_cache')
UNIT = 0.254   # EasyEDA unit = 10 mil
HDRS = {'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36',
        'Accept': 'application/json, text/javascript, */*; q=0.01', 'Referer': 'https://easyeda.com/'}

# KiCad footprint name -> (LCSC part, description, fab body (w, h) centred on the pad pattern or None)
FROM_EASYEDA = {
    'TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm': ('C485916', 'TI RUX0012A VQFN-HR-12 2.0x2.5 mm (TPS2121), JLC land pattern', (2.0, 2.5)),
    # 0.20.0: the LINK port's eFuse.  IN (5) and OUT (6) are 0.3 x 2.4 mm strips under the body, 0.2 mm apart, which
    # reach the package edge at both ends; the signal pins sit in the four corners and between them on both sides.
    'TI_RPW0010A_VQFN-HR-10_2x2mm_P0.45mm': ('C3662789', 'TI RPW0010A QFN-10 HotRod 2.0x2.0 mm (TPS25947xx), JLC land pattern', (2.0, 2.0)),
    # The pads are the package's back row, overhanging its body at -Y; the lens is the long face at +Y, away from the
    # pads (datasheet §4, §6).  Every board up to 0.16.0 read it the other way round (errata E3).
    'LED_SK6812SIDE-A_4.0x1.6mm': ('C5378721', 'SK6812SIDE-A side-emitting RGB LED 4.0x2.0x1.6 mm; light exits towards +Y (away from the pads)', None),
    # The Bluetooth coprocessor since 0.19.0 (0.16.0-0.18.0: the ESP32-C3-MINI-1, its pads taken from KiCad's
    # ESP32-C6-MINI-1).  JLC's land pattern is the datasheet's (v1.8 figure 14, measured: 0.4 x 0.8 mm pads at 0.8 mm,
    # outer edges 12.6 x 12.9 mm apart, the 3 x 3 grid of 1.0 mm ground pads at 1.5 mm); the body comes from it too,
    # 13.2 x 19.0 mm with the antenna end at y = -12.2 and the pad end at +6.8.  The board places its own antenna
    # keep-out (tools/gen_pcb.py ANT_KEEPOUT), so the footprint carries none.
    'ESP32-MINI-1': ('C2980305', 'Espressif ESP32-MINI-1 (-N4), 13.2 x 19.0 mm LGA-55, PCB antenna towards -Y; JLC land '
                     'pattern (datasheet v1.8 figure 14). The antenna keep-out on the board is placed with the footprint '
                     '(tools/gen_pcb.py)', None),
    # The switch-box receptacle: Lian Xin XDPF-0205-20S, edge-mount.  20 single-row 0.28 x 2.4 mm SMD pads at 0.5 mm (0.5 mm pitch)
    # on the connector edge, 4 mechanical shell mounting ovals (1.2 x 2.8 mm) to the left/right, and the body 17.8 x 14.6 mm
    # extending inward from the edge.  The shell is the shield (SH pin, wired to GND).
    'TI_TQFN-40_6.0x3.0mm_P0.4mm': ('C43693991', 'TI TMUXHS4612 TQFN-40 (L6.0-W3.0-P0.40-BL-EP), JLC land pattern; 40 pins + PowerPad', None),
    'Video_Receptacle_XDPF-0205-20S': ('C7527520', 'Lian Xin XDPF-0205-20S edge-mount DisplayPort receptacle; 20 signal pads '
                     'at the board edge, 4 mechanical SH mounting ovals; JLC land pattern (datasheet)', None),
    # The Type A box's receptacle (2026-12-01): a 19-pin right-angle SMD receptacle, its 19 pads in one row at 0.5 mm
    # (pin 1 at +x), the body from the pads towards +y (the mouth), the shell's 4 legs in plated slots (0.8 mm wide,
    # 0.3 mm ring).  Pin 1 = D2+ ... 19 = HPD (KiCad's Connector:HDMI_A numbering).
    'Video_Receptacle_A19F-S-D': ('C5151728', '19-pin Type A video receptacle, right angle, SMD (A-19F-S-D); 19 pads in one '
                     'row at 0.5 mm, shell legs as SH; JLC land pattern', None),
    # The boxes' redrivers (2026-12-01): flow-through QFNs, pins 1-11 the inputs down one long side, 17-27 the outputs
    # up the other, 12-16 and 28-32 the straps on the short sides, 33 the thermal pad.
    'Diodes_TQFN-32-1EP_3x6mm_P0.4mm': ('C2675180', 'Diodes ZL32 TQFN-32 3.0 x 6.0 mm, 0.4 mm pitch, thermal pad '
                     '2.0 x 5.0 mm (PI3DPX1203BZLEX); JLC land pattern', None),
    # The switch boxes' side button (2026-12-01; was drawn by hand here, with the bracket's hole size on the contacts
    # and no holes for the bracket's legs): JLC's own pattern - contacts 1 / 2 (1.20 mm holes, 4.50 mm apart), the
    # bracket's legs (1.50 mm holes, 7.00 mm apart) 2.50 mm behind them, the actuator towards +y.  The maker's drawing
    # (X-TC-1102N-C-DL-B rev A1) and EasyEDA's 3D model put the legs 2.70 mm behind; both holes take 0.2 mm.
    'TC-1102N_C-DL-B': ('C406162', 'TC-1102N-C-DL-B right-angle 6x6 mm tactile switch with bracket, through-hole; '
                        'JLC land pattern', None),
    # The boxes' video ESD (2026-12-03): TI DQA USON-10, 2.5 x 1.0 mm, 0.5 mm pitch - TPD4E02B04 (C106794) on the lanes
    # and TPD4E05U06 (C138714) on the sidebands, the same package.  Pins 1-5 on one long side (IO1 IO2 GND IO3 IO4),
    # 10-6 opposite them (NC NC GND NC NC): the lanes run straight across, pin 1 to pin 10 (flow-through).
    'TI_USON-10_2.5x1.0mm_P0.5mm': ('C106794', 'TI DQA USON-10 2.5 x 1.0 mm, 0.5 mm pitch, flow-through (TPD4E02B04 / '
                     'TPD4E05U06); JLC land pattern', (2.5, 1.0)),
    'Diodes_X1-QFN-32-1EP_2.9x4.5mm_P0.4mm': ('C49454029', 'Diodes XEA32 X1-QFN2845-32 2.9 x 4.5 mm, 0.4 mm pitch, thermal '
                     'pad 1.75 x 3.4 mm (PI3HDX12311XEAEX); JLC land pattern', None),
}


# Through-hole parts whose plated pads are pins, not shell legs: EasyEDA pad number -> KiCad pad number ('' = a
# mechanical leg with no number and no net).  Every other plated EasyEDA pad becomes an 'SH' shell pad.
THT_PADS = {
    'TC-1102N_C-DL-B': {'1': '1', '2': '2', '3': '', '4': ''},
}
# Parts that overhang the board edge towards +y: their silkscreen ends this far out, the rest (the actuator's outline
# off the board, the face's line at its edge) goes to F.Fab.
SILK_MAX_Y = {
    'TC-1102N_C-DL-B': 3.2,
    # The boxes' video receptacles (2026-12-11): their land patterns draw the body's outline to its face, past the
    # board edge (DRC silk_edge_clearance).  The edge sits at local y 8.895 under the XDPF (Type B, all four) and at
    # 6.995 / 7.995 under the A19F (Type A's PC receptacles / its monitor's): silk stops 0.3 mm inside the nearer.
    'Video_Receptacle_XDPF-0205-20S': 8.6,
    'Video_Receptacle_A19F-S-D': 6.7,
}


def easyeda(lcsc):
    path = os.path.join(CACHE, f'{lcsc}.json')
    if not os.path.exists(path):
        os.makedirs(CACHE, exist_ok=True)
        url = f'https://easyeda.com/api/products/{lcsc}/components?version=6.4.19.5'
        cmd = ['curl', '-s', '-m', '30', '-o', path, url] + sum((['-H', f'{k}: {v}'] for k, v in HDRS.items()), [])
        subprocess.run(cmd, check=True)
    return json.load(open(path))['result']['packageDetail']['dataStr']


def V(x, y):
    return pcbnew.VECTOR2I_MM(x, y)


def add_line(fp, layer, a, b, w):
    s = pcbnew.PCB_SHAPE(fp)
    s.SetShape(pcbnew.SHAPE_T_SEGMENT)
    s.SetStart(V(*a))
    s.SetEnd(V(*b))
    s.SetLayer(layer)
    s.SetWidth(pcbnew.FromMM(w))
    fp.Add(s)


def add_rect(fp, layer, x0, y0, x1, y1, w):
    for a, b in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))]:
        add_line(fp, layer, a, b, w)


# Courtyard margin per footprint where the default 0.25 mm (IPC nominal) is too much: the boxes' video ESD sits in a
# row of four behind each receptacle's pad row, 3.0 mm apart and as close to the pads as it can (2026-12-03), so the
# ESD and both receptacles take IPC's least-density 0.1 mm.
# shell legs whose EasyEDA slot and land are smaller than the maker's recommended PCB layout: each grows by this much
# in both directions.  C5151728 (XFCN HDMI-A-19F-S-D drawing, 2025-11-19): slots 0.90 wide, 2.70 / 1.70 long, on
# 1.50 x 3.30 / 1.50 x 2.30 lands, for a 0.50 mm shell; EasyEDA has every one 0.1 mm smaller.  (C7527520's EasyEDA
# layout is its datasheet's: 0.60 x 2.20 / 1.70 slots on 1.20 lands.)
SHELL_GROW = {'Video_Receptacle_A19F-S-D': 0.1}
CRTYD_MARGIN = {'TI_USON-10_2.5x1.0mm_P0.5mm': 0.1, 'Video_Receptacle_A19F-S-D': 0.1,
                'Video_Receptacle_XDPF-0205-20S': 0.1}


def finish(fp, name, desc, extent, body=None):
    """Reference/value text, fab body, courtyard around pads + body."""
    x0, y0, x1, y1 = extent
    if body:
        bx0, by0, bx1, by1 = body
        add_rect(fp, pcbnew.F_Fab, bx0, by0, bx1, by1, 0.1)
        x0, y0, x1, y1 = min(x0, bx0), min(y0, by0), max(x1, bx1), max(y1, by1)
    c = CRTYD_MARGIN.get(name, 0.25)
    cx0, cy0, cx1, cy1 = [round(v / 0.05) * 0.05 for v in (x0 - c, y0 - c, x1 + c, y1 + c)]
    add_rect(fp, pcbnew.F_CrtYd, cx0, cy0, cx1, cy1, 0.05)
    fp.SetFPID(pcbnew.LIB_ID('CustomFootprints', name))
    fp.SetLibDescription(desc)
    fp.Reference().SetPosition(V(0, cy0 - 0.8))
    fp.Reference().SetLayer(pcbnew.F_SilkS)
    fp.Value().SetPosition(V(0, cy1 + 0.8))
    fp.Value().SetLayer(pcbnew.F_Fab)


def from_easyeda(name, lcsc, desc, body_wh):
    pk = easyeda(lcsc)
    ox, oy = float(pk['head']['x']), float(pk['head']['y'])
    fp = pcbnew.FOOTPRINT(None)
    fp.SetAttributes(pcbnew.FP_THROUGH_HOLE if name in THT_PADS else pcbnew.FP_SMD)
    xs, ys, body = [], [], None
    for s in pk['shape']:
        f = s.split('~')
        if f[0] == 'PAD':
            shape, num = f[1], f[8]
            cx, cy = (float(f[2]) - ox) * UNIT, (float(f[3]) - oy) * UNIT
            w, h, rot = float(f[4]) * UNIT, float(f[5]) * UNIT, float(f[11] or 0)
            if f[6] != '1':
                # mechanical shell mounting hole (e.g. the switch-box receptacle's 4 ovals): thru-hole, oval, wired as SH
                # (the same trick as the USB-C HRO footprint).  The copper is w x h; the hole is EasyEDA's own: f[9] its
                # radius, f[13] a slot's length along the pad's long side.  Until 2026-12-01 the drill was the copper
                # outline itself - no annular ring (DRC annular_width) and a slot twice as wide as the shell's legs
                # (receptacle C7527520: copper 2.8 x 1.2 mm, slot 2.2 x 0.6 mm, so a 0.3 mm ring).
                hole_w = 2 * float(f[9]) * UNIT
                # f[13] is '0' for a round hole (it used to make a zero-length drill)
                hole_l = float(f[13]) * UNIT if len(f) > 13 and f[13] and float(f[13]) > 0 else hole_w
                g = SHELL_GROW.get(name, 0)
                w, h, hole_w, hole_l = w + g, h + g, hole_w + g, hole_l + g
                dw, dh = (hole_l, hole_w) if w >= h else (hole_w, hole_l)
                if rot in (90, 270):
                    w, h = h, w
                    dw, dh = dh, dw
                elif rot not in (0, 180):
                    sys.exit(f'{name}: pad {num} rotation {rot} not supported')
                pad = pcbnew.PAD(fp)
                pad.SetAttribute(pcbnew.PAD_ATTRIB_PTH)
                pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CIRCLE if abs(w - h) < 1e-6 and dw == dh
                             else pcbnew.PAD_SHAPE_OVAL)
                pad.SetSize(pcbnew.F_Cu, V(w, h))
                pad.SetDrillSize(V(dw, dh))
                # a slot must say so: without the oblong shape KiCad drills a round hole of the smaller size (dw), and
                # until 2026-12-24 both video receptacles' shell legs got 0.6 / 0.8 mm round holes in place of their
                # slots - JLC could not insert the Type B order's DP receptacles (errata.md)
                if abs(dw - dh) > 1e-6:
                    pad.SetDrillShape(pcbnew.PAD_DRILL_SHAPE_OBLONG)
                pad.SetLayerSet(pad.PTHMask())
                if name in THT_PADS:
                    pad.SetNumber(THT_PADS[name][num])          # a pin keeps its number; a leg has none
                else:
                    pad.SetNumber('SH')
                    pad.SetProperty(pcbnew.PAD_PROP_MECHANICAL)
                pad.SetPosition(V(cx, cy))
                xs += [cx - w / 2, cx + w / 2]
                ys += [cy - h / 2, cy + h / 2]
                fp.Add(pad)
                continue
            pad = pcbnew.PAD(fp)
            pad.SetAttribute(pcbnew.PAD_ATTRIB_SMD)
            pad.SetLayerSet(pad.SMDMask())
            pad.SetNumber(num)
            if shape == 'POLYGON':
                v = [float(t) for t in f[10].split()]
                pts = [((v[k] - ox) * UNIT, (v[k + 1] - oy) * UNIT) for k in range(0, len(v), 2)]
                px = sum(p[0] for p in pts) / len(pts)
                py = sum(p[1] for p in pts) / len(pts)
                # anchor: small rect inside the polygon; outline as a custom primitive
                pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CUSTOM)
                pad.SetAnchorPadShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_RECT)
                pad.SetSize(pcbnew.F_Cu, V(0.3, 0.3))
                pad.SetPosition(V(px, py))
                chain = pcbnew.VECTOR_VECTOR2I()
                for x, y in pts:
                    chain.append(V(x - px, y - py))
                pad.AddPrimitivePoly(pcbnew.F_Cu, chain, 0, True)
                xs += [p[0] for p in pts]
                ys += [p[1] for p in pts]
            else:
                if rot in (90, 270):
                    w, h = h, w
                elif rot not in (0, 180):
                    sys.exit(f'{name}: pad {num} rotation {rot} not supported')
                pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_RECT if shape == 'RECT' else pcbnew.PAD_SHAPE_OVAL)
                pad.SetSize(pcbnew.F_Cu, V(w, h))
                pad.SetPosition(V(cx, cy))
                xs += [cx - w / 2, cx + w / 2]
                ys += [cy - h / 2, cy + h / 2]
            fp.Add(pad)
        elif f[0] == 'HOLE':
            # a non-plated hole: `HOLE~x~y~radius~id`.  Until 2026-12-01 these were dropped, so the switch-box
            # receptacle (C7527520) lost the 1.40 mm hole for its locating peg (its datasheet's recommended layout,
            # 3.28 mm from the PCB edge; the peg reaches 2.0 mm below the board) and could not sit flat.
            cx, cy = (float(f[1]) - ox) * UNIT, (float(f[2]) - oy) * UNIT
            d = 2 * float(f[3]) * UNIT
            pad = pcbnew.PAD(fp)
            pad.SetAttribute(pcbnew.PAD_ATTRIB_NPTH)
            pad.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CIRCLE)
            pad.SetSize(pcbnew.F_Cu, V(d, d))
            pad.SetDrillSize(V(d, d))
            pad.SetLayerSet(pad.UnplatedHoleMask())
            pad.SetNumber('')
            pad.SetPosition(V(cx, cy))
            fp.Add(pad)
        elif f[0] == 'TRACK' and f[2] == '3':          # top silkscreen polyline
            width = float(f[1]) * UNIT
            v = [float(t) for t in f[4].split()]
            pts = [((v[k] - ox) * UNIT, (v[k + 1] - oy) * UNIT) for k in range(0, len(v), 2)]
            ymax = SILK_MAX_Y.get(name)
            for a, b in zip(pts, pts[1:]):
                if ymax is not None and max(a[1], b[1]) > ymax:
                    add_line(fp, pcbnew.F_Fab, a, b, 0.1)
                    if min(a[1], b[1]) < ymax:          # the part of the line on the board stays silkscreen
                        lo, hi = (a, b) if a[1] < b[1] else (b, a)
                        t = (ymax - lo[1]) / (hi[1] - lo[1])
                        add_line(fp, pcbnew.F_SilkS, lo, (lo[0] + t * (hi[0] - lo[0]), ymax), max(width, 0.12))
                    continue
                add_line(fp, pcbnew.F_SilkS, a, b, max(width, 0.12))
        elif f[0] == 'SOLIDREGION' and f[1] == '99':    # component body outline
            v = [t for t in f[3].replace('M', ' ').replace('L', ' ').replace('Z', ' ').replace(',', ' ').split()]
            nums = [float(t) for t in v]
            bx = [(nums[k] - ox) * UNIT for k in range(0, len(nums), 2)]
            by = [(nums[k + 1] - oy) * UNIT for k in range(0, len(nums), 2)]
            body = (min(bx), min(by), max(bx), max(by))
    extent = (min(xs), min(ys), max(xs), max(ys))
    if body is None and body_wh:
        cx, cy = (extent[0] + extent[2]) / 2, (extent[1] + extent[3]) / 2
        body = (cx - body_wh[0] / 2, cy - body_wh[1] / 2, cx + body_wh[0] / 2, cy + body_wh[1] / 2)
    finish(fp, name, desc, extent, body)
    return fp


def mx_hotswap():
    """MX switch in a Kailh CPG151101S11 hot-swap socket, origin = switch centre (top view).
    Holes per the Cherry MX pattern: centre post 4.0, plastic pegs 1.75 at +-5.08 (5-pin switches),
    switch pins 3.05 at (2.54, -5.08) / (-3.81, -2.54) going into the socket.  The socket sits on the
    bottom: pads 2.55 x 2.5 outboard of each pin hole (Kailh drawing, section 8).  JLC reflows it with the
    rest of the bottom side (decided 2026-10-27: double-sided assembly, no BOM exclusion), so the pads get
    paste.  Pad 1 = switch pin at (2.54, -5.08)."""
    name = 'SW_MX_Hotswap_Kailh_1u'
    fp = pcbnew.FOOTPRINT(None)
    fp.SetAttributes(pcbnew.FP_SMD)

    def hole(x, y, d):
        p = pcbnew.PAD(fp)
        p.SetAttribute(pcbnew.PAD_ATTRIB_NPTH)
        p.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_CIRCLE)
        p.SetSize(pcbnew.F_Cu, V(d, d))
        p.SetDrillSize(V(d, d))
        p.SetLayerSet(p.UnplatedHoleMask())
        p.SetPosition(V(x, y))
        fp.Add(p)
    hole(0, 0, 4.0)
    hole(-5.08, 0, 1.75)
    hole(5.08, 0, 1.75)
    hole(2.54, -5.08, 3.05)
    hole(-3.81, -2.54, 3.05)
    for num, (x, y) in (('1', (5.842, -5.08)), ('2', (-7.085, -2.54))):
        p = pcbnew.PAD(fp)
        p.SetAttribute(pcbnew.PAD_ATTRIB_SMD)
        ls = pcbnew.LSET()
        ls.AddLayer(pcbnew.B_Cu)
        ls.AddLayer(pcbnew.B_Mask)
        ls.AddLayer(pcbnew.B_Paste)
        p.SetLayerSet(ls)
        p.SetShape(pcbnew.B_Cu, pcbnew.PAD_SHAPE_RECT)
        p.SetSize(pcbnew.B_Cu, V(2.55, 2.5))
        p.SetNumber(num)
        p.SetPosition(V(x, y))
        fp.Add(p)
    add_rect(fp, pcbnew.F_Fab, -7.0, -7.0, 7.0, 7.0, 0.1)            # switch body
    add_rect(fp, pcbnew.F_CrtYd, -7.25, -7.25, 7.25, 7.25, 0.05)
    add_rect(fp, pcbnew.Dwgs_User, -9.0, -9.0, 9.0, 9.0, 0.1)          # 1u keycap
    add_rect(fp, pcbnew.B_Fab, -8.36, -6.6, 7.12, -1.0, 0.1)           # socket body
    add_rect(fp, pcbnew.B_CrtYd, -8.6, -6.85, 7.4, -1.05, 0.05)
    fp.SetFPID(pcbnew.LIB_ID('CustomFootprints', name))
    fp.SetLibDescription('Cherry MX-compatible switch in a Kailh CPG151101S11 hot-swap socket (socket on the bottom side, '
                         'reflowed with it); 5-pin peg holes; LED goes at (0, +5.08) as a separate reverse-mount part')
    fp.Reference().SetPosition(V(0, -8.0))
    fp.Reference().SetLayer(pcbnew.F_Fab)
    fp.Value().SetPosition(V(0, 8.0))
    fp.Value().SetLayer(pcbnew.F_Fab)
    return name, fp


# The logo, mark over wordmark, LOGO_W mm wide.  At that width the wordmark's thinnest strokes ("KVM", Montserrat
# Regular) are 0.14 mm; LOGO_GAIN thickens every edge so they reach the 0.15 mm JLC prints as a silkscreen line.
LOGO_SVG = os.path.join(HERE, '..', 'branding', 'opendynkvm-logo-on-light.svg')
LOGO_W = 14.0
LOGO_GAIN = 0.01


def svg_rings(d, step=1.0):
    """The closed subpaths of SVG path data (absolute M, L, H, V, C, Q, Z) as polylines, curves cut into pieces of
    about `step` units."""
    rings, ring, pos = [], [], (0.0, 0.0)
    tokens = re.findall(r'[MLHVCQZ]|-?(?:\d+\.?\d*|\.\d+)(?:e-?\d+)?', d)
    i, cmd = 0, None

    def take(n):
        nonlocal i
        vals = [float(t) for t in tokens[i:i + n]]
        i += n
        return vals

    def curve(pts):
        length = sum(math.dist(a, b) for a, b in zip(pts, pts[1:]))
        n = max(2, math.ceil(length / step))
        k = len(pts) - 1
        for j in range(1, n + 1):
            t = j / n
            ring.append(tuple(sum(math.comb(k, m) * (1 - t) ** (k - m) * t ** m * p[c] for m, p in enumerate(pts))
                              for c in (0, 1)))

    while i < len(tokens):
        if tokens[i].isalpha():
            cmd = tokens[i]
            i += 1
        if cmd == 'M':
            if len(ring) > 2:
                rings.append(ring)
            pos = tuple(take(2))
            ring = [pos]
            cmd = 'L'                            # further pairs after M are lines
        elif cmd == 'L':
            pos = tuple(take(2))
            ring.append(pos)
        elif cmd == 'H':
            pos = (take(1)[0], pos[1])
            ring.append(pos)
        elif cmd == 'V':
            pos = (pos[0], take(1)[0])
            ring.append(pos)
        elif cmd in 'CQ':
            v = take(6 if cmd == 'C' else 4)
            pts = [pos] + [tuple(v[j:j + 2]) for j in range(0, len(v), 2)]
            curve(pts)
            pos = pts[-1]
        elif cmd == 'Z':
            if len(ring) > 2:
                rings.append(ring)
            ring = []
            cmd = None
        else:
            sys.exit(f'{LOGO_SVG}: unexpected path data at {tokens[i]!r}')
    if len(ring) > 2:
        rings.append(ring)
    return rings


def logo():
    """The OpenDynKVM logo as filled F.SilkS polygons, centred on the origin; board-only, not in the BOM or the CPL."""
    text = open(LOGO_SVG).read()
    w, h = (float(v) for v in re.search(r'viewBox="0 0 ([\d.]+) ([\d.]+)"', text).groups())
    d = ' '.join(re.findall(r' d="([^"]+)"', text))
    k = LOGO_W / w
    from shapely.geometry import Polygon          # only the logo needs shapely
    rings = [Polygon([((x - w / 2) * k, (y - h / 2) * k) for x, y in r]).buffer(0) for r in svg_rings(d)]
    ink = reduce(lambda a, b: a.symmetric_difference(b), rings)       # the even-odd area: holes stay holes
    ink = ink.buffer(LOGO_GAIN, join_style='mitre')
    name = f'OpenDynKVM_Logo_{LOGO_W:g}mm_SilkScreen'
    fp = pcbnew.FOOTPRINT(None)
    for poly in getattr(ink, 'geoms', [ink]):
        s = pcbnew.SHAPE_POLY_SET()
        o = s.NewOutline()
        for x, y in poly.exterior.coords[:-1]:
            s.Append(pcbnew.FromMM(x), pcbnew.FromMM(y), o)
        for hole in poly.interiors:
            hi = s.NewHole(o)
            for x, y in hole.coords[:-1]:
                s.Append(pcbnew.FromMM(x), pcbnew.FromMM(y), o, hi)
        s.Fracture()                             # holes bridged into the outline, as KiCad stores a filled polygon
        shape = pcbnew.PCB_SHAPE(fp)
        shape.SetShape(pcbnew.SHAPE_T_POLY)
        shape.SetPolyShape(s)
        shape.SetLayer(pcbnew.F_SilkS)
        shape.SetWidth(0)
        shape.SetFilled(True)
        fp.Add(shape)
    fp.SetFPID(pcbnew.LIB_ID('CustomFootprints', name))
    fp.SetLibDescription(f'OpenDynKVM logo (branding/opendynkvm-logo-on-light.svg), {LOGO_W:g} mm wide, silkscreen')
    fp.SetAttributes(pcbnew.FP_EXCLUDE_FROM_POS_FILES | pcbnew.FP_EXCLUDE_FROM_BOM | pcbnew.FP_BOARD_ONLY)
    fp.SetAllowMissingCourtyard(True)
    fp.Reference().SetText('LOGO**')
    fp.Reference().SetLayer(pcbnew.F_SilkS)
    fp.Reference().SetVisible(False)
    fp.Value().SetText(name)
    fp.Value().SetLayer(pcbnew.F_Fab)
    fp.Value().SetVisible(False)
    return name, fp, ink.bounds



def tusb320lai():
    """TUSB320LAI, 12-pin X2QFN-12 RWB (RWB0012A) -- 1.6 x 1.6 mm body, 0.4 mm pitch.
    (tusb320lai.pdf section 5 / figure 5-1; package body 1.60 x 1.60 mm confirmed on the TI page.)
    Arrangement follows the EasyEDA X2QFN-12_L1.6-W1.6-P0.40-TL footprint (what JLC assembles):
      top: 12,11,10,9 (VDD, EN_N, GND, ID).  Left: 1,2 (CC1, CC2).
      bottom: 3,4,5,6 (PORT, VBUS_DET, ADDR, INT_N/OUT3).  Right: 8,7 (SCL/OUT2, SDA/OUT1)."""
    name = 'Texas_RWB0012A_X2QFN-12-1.6x1.6mm_P0.4mm'
    fp = pcbnew.FOOTPRINT(None)
    fp.SetAttributes(pcbnew.FP_SMD)

    def pad(num, x, y, w, h):
        p = pcbnew.PAD(fp)
        p.SetAttribute(pcbnew.PAD_ATTRIB_SMD)
        p.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_RECT)
        p.SetSize(pcbnew.F_Cu, V(w, h))
        p.SetLayerSet(p.SMDMask())
        p.SetNumber(str(num))
        p.SetPosition(V(x, y))
        fp.Add(p)

    # Pad sizes as JLC's land pattern has them once its 270 deg pad rotation is applied (EasyEDA stores 0.505 x 0.2
    # turned by 270): 0.2 mm across the 0.4 mm pitch, 0.505 mm along the pin.  Until 2026-12-01 the sizes were taken
    # without the rotation, so every pad lay 0.505 mm along the pitch and overlapped its neighbours (DRC: 14 shorts
    # per chip).  TI's own pattern (RWB0012A example board layout) agrees on the 0.2 mm width.
    pad(1, -0.75, -0.2, 0.505, 0.20)      # CC1
    pad(2, -0.75, 0.2, 0.505, 0.20)       # CC2
    pad(3, -0.6, 0.75, 0.20, 0.505)       # PORT
    pad(4, -0.2, 0.75, 0.20, 0.505)       # VBUS_DET
    pad(5, 0.2, 0.75, 0.20, 0.505)        # ADDR
    pad(6, 0.6, 0.75, 0.20, 0.505)        # INT_N/OUT3
    pad(7, 0.75, 0.2, 0.505, 0.20)        # SDA/OUT1
    pad(8, 0.75, -0.2, 0.505, 0.20)       # SCL/OUT2
    pad(9, 0.6, -0.75, 0.20, 0.505)       # ID
    pad(10, 0.2, -0.75, 0.20, 0.505)      # GND
    pad(11, -0.2, -0.75, 0.20, 0.505)     # EN_N
    pad(12, -0.6, -0.75, 0.20, 0.505)     # VDD
    # silk clear of the pads (they reach 1.0 mm out), with a pin-1 tick beside CC1
    add_rect(fp, pcbnew.F_SilkS, -1.15, -1.15, 1.15, 1.15, 0.12)
    add_line(fp, pcbnew.F_SilkS, (-1.4, -0.2), (-1.15, -0.2), 0.12)
    add_rect(fp, pcbnew.F_Fab, -0.8, -0.8, 0.8, 0.8, 0.1)
    add_rect(fp, pcbnew.F_CrtYd, -1.3, -1.3, 1.3, 1.3, 0.05)
    fp.SetFPID(pcbnew.LIB_ID('CustomFootprints', name))
    fp.SetLibDescription('TUSB320LAI 12-pin X2QFN 1.6 x 1.6 mm, 0.4 mm pitch')
    fp.Reference().SetPosition(V(0, -1.9))
    fp.Reference().SetLayer(pcbnew.F_SilkS)
    fp.Value().SetPosition(V(0, 1.9))
    fp.Value().SetLayer(pcbnew.F_Fab)
    return name, fp


def esp32_s31_wroom1():
    """ESP32-S31-WROOM-1: 18 x 25.5 mm module, PCB antenna at the -Y end.  Espressif's recommended land
    pattern (ESP32-S31-WROOM-1 & WROOM-1U datasheet v0.5, figure 11-1), the origin at the module's centre:
      - pads 1-14 down the -X side, 27-40 up the +X side and 15-26 along the +Y end: 1.5 x 0.9 mm at 1.27 mm, each
        reaching 0.5 mm past the outline; pin 1 7.49 mm from the antenna end, pins 15 / 26 2.015 mm in from the sides
      - pad 41 (GND): nine 0.9 mm squares at 1.4 mm, centred 7.5 mm from the -X side and 10.29 mm from the +Y end
      - pads 42-61: 0.4 x 0.8 mm at 0.8 mm round pad 41 - 42-49 in a row 2.6 mm towards the antenna (42 at +X),
        50-55 down a column 2.6 mm towards -X (50 first, 1.6 mm towards the antenna), 56-61 up one 2.6 mm towards +X.
    The thermal vias between pad 41's squares are the router's (the figure's red circles); the antenna keep-out is the
    board's (tools/gen_pcb.py ANT_KEEPOUT), so the footprint carries none."""
    name = 'ESP32-S31-WROOM-1'
    fp = pcbnew.FOOTPRINT(None)
    fp.SetAttributes(pcbnew.FP_SMD)
    W, L = 18.0, 25.5
    ox, oy = W / 2, L / 2                       # datasheet origin (top-left, antenna at the top) -> centre

    def pad(num, x, y, w, h):
        p = pcbnew.PAD(fp)
        p.SetAttribute(pcbnew.PAD_ATTRIB_SMD)
        p.SetShape(pcbnew.F_Cu, pcbnew.PAD_SHAPE_RECT)
        p.SetSize(pcbnew.F_Cu, V(w, h))
        p.SetLayerSet(p.SMDMask())
        p.SetNumber(str(num))
        p.SetPosition(V(round(x - ox, 4), round(y - oy, 4)))
        fp.Add(p)

    for n in range(1, 15):
        pad(n, 0.25, 7.49 + 1.27 * (n - 1), 1.5, 0.9)
    for n in range(15, 27):
        pad(n, 2.015 + 1.27 * (n - 15), 25.25, 0.9, 1.5)
    for n in range(27, 41):
        pad(n, 17.75, 24.0 - 1.27 * (n - 27), 1.5, 0.9)
    gx, gy = 7.5, L - 10.29
    for i in (-1, 0, 1):
        for j in (-1, 0, 1):
            pad(41, gx + 1.4 * i, gy + 1.4 * j, 0.9, 0.9)
    for k in range(8):                          # 42 (+X) ... 49 (-X), towards the antenna
        pad(42 + k, gx + 2.8 - 0.8 * k, gy - 2.6, 0.4, 0.8)
    for k in range(6):                          # 50 (towards the antenna) ... 55, on the -X side
        pad(50 + k, gx - 2.6, gy - 1.6 + 0.8 * k, 0.8, 0.4)
    for k in range(6):                          # 56 (away from the antenna) ... 61, on the +X side
        pad(56 + k, gx + 2.6, gy + 2.4 - 0.8 * k, 0.8, 0.4)
    # fab: the outline and the antenna area; silk: the antenna end and the sides down to pin 1 / pin 40
    add_rect(fp, pcbnew.F_Fab, -ox, -oy, ox, oy, 0.1)
    add_line(fp, pcbnew.F_Fab, (-ox, -oy + 6.0), (ox, -oy + 6.0), 0.1)
    s = 0.12
    top = -oy - s
    side = 7.49 - 0.45 - 0.3 - oy                # stops 0.3 mm short of pin 1's copper
    add_line(fp, pcbnew.F_SilkS, (-ox - s, top), (ox + s, top), s)
    add_line(fp, pcbnew.F_SilkS, (-ox - s, top), (-ox - s, side), s)
    add_line(fp, pcbnew.F_SilkS, (ox + s, top), (ox + s, side), s)
    add_line(fp, pcbnew.F_SilkS, (-ox - 1.0, -oy + 7.49), (-ox - 0.6, -oy + 7.49), s)   # pin-1 tick
    add_rect(fp, pcbnew.F_CrtYd, -ox - 0.75, -oy - 0.25, ox + 0.75, oy + 0.75, 0.05)
    fp.SetFPID(pcbnew.LIB_ID('CustomFootprints', name))
    fp.SetLibDescription('Espressif ESP32-S31-WROOM-1 module, 18 x 25.5 mm, 61 pads, PCB antenna towards -Y; land '
                         'pattern from the datasheet (v0.5, figure 11-1). The antenna keep-out is placed on the board '
                         '(tools/gen_pcb.py)')
    fp.Reference().SetPosition(V(0, -oy - 1.2))
    fp.Reference().SetLayer(pcbnew.F_SilkS)
    fp.Value().SetPosition(V(0, 0))
    fp.Value().SetLayer(pcbnew.F_Fab)
    return name, fp


def main():
    os.makedirs(LIB, exist_ok=True)
    name, fp = esp32_s31_wroom1()
    pcbnew.FootprintSave(LIB, fp)
    print(f'{name}: {len(fp.Pads())} pads')
    name, fp = mx_hotswap()
    pcbnew.FootprintSave(LIB, fp)
    print(f'{name}: MX holes + hot-swap socket pads')
    try:
        name, fp, (x0, y0, x1, y1) = logo()
        pcbnew.FootprintSave(LIB, fp)
        print(f'{name}: {x1 - x0:.2f} x {y1 - y0:.2f} mm')
    except ImportError:
        print('logo: shapely is not installed, the logo footprint is left as it is')
    name, fp = tusb320lai()
    pcbnew.FootprintSave(LIB, fp)
    print(f'{name}: 12 pins')
    for name, (lcsc, desc, body) in FROM_EASYEDA.items():
        fp = from_easyeda(name, lcsc, desc, body)
        pcbnew.FootprintSave(LIB, fp)
        print(f'{name}: {len(fp.Pads())} pads (from EasyEDA {lcsc})')


if __name__ == '__main__':
    main()
