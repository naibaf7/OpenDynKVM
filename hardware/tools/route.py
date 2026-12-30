#!/usr/bin/env python3
"""
OpenDynKVM -- autorouter (4 layers, KiCad 10 pcbnew API).  Adapted from the OpenRower router.

Grid A* router with exact copper geometry: for every grid point it keeps the distance to the
nearest copper of the two nearest *different* nets, so a candidate track/via is checked against
the real pad/track shapes (not a raster).  Stack-up: F.Cu signals, In1.Cu GND plane, In2.Cu +3V3
plane, B.Cu signals.  Tracks run on F.Cu and B.Cu; slow signals and power may also use In2.Cu
(the +3V3 pour flows around them, never under a B.Cu USB pair).  In1.Cu stays a solid GND plane.
Vias go through all four layers.

Order of work:
  1. fixed copper: USB-C D+/D- row joins, straight runs through the flow-through ESD parts,
     via arrays in the QFN exposed pads
  2. USB differential pairs: a 'fat' centre line (track + gap + track) is routed with A*, then
     split into two coupled tracks (45-degree turns only, via pairs for layer changes, a swap
     macro where the pin order of the two ends requires it); the AT32 SPI, then the full-speed Hub-0 links
  3. a GND / +3V3 via next to every plane pad, before any signal can wall it in
  4. power nets as wide tracks, then every other signal (rip-up and reroute when blocked)
  5. intra-pair skew tuning (skew_tune), plane pads that lost their via, stitching vias, zones on all four layers

The A* inner loop is C (tools/astar.c, compiled on demand, loaded with ctypes; ROUTE_PY_SEARCH=1 uses
the Python reference).  Step 4 plans the next nets on threads (ROUTE_WORKERS, default up to 16) and
commits them in order; a plan whose search region saw a change is planned again, so the result is
identical to routing one net after the other.

Run from hardware/ after tools/gen_pcb.py:   uv run tools/route.py [--live[=PORT]]
Writes kvm.kicad_pcb in place (routing is replaced, footprints untouched).  Log: tools/route.log.
--live serves tools/route_view.html on http://localhost:8765/ (all copper layers, redrawn as routing goes).

Debug hooks for one net without a full run (tools/check_copper.py still checks the result):
  --nets a,b,c           route only these nets on the placed board (seconds, not 21 minutes)
  ROUTE_NETS_PLANES=1    with --nets: place the GND/+3V3 fan-out vias first, as the full run does - without it a
                         pad whose only escape is a via looks blocked (the plane vias are missing)
  ROUTE_NETS_BEFORE=a,b  with --nets: route these nets before the --nets list, in the full run's order, so a net that
                         is routed late there is not favourably routed here
Neither hook changes a full run.
"""

import collections
import ctypes
import functools
import heapq
import math
import json
import os
import re
import subprocess
import sys
import time
import types

import numpy as np
import pcbnew
from scipy import ndimage
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexpr import board_stackup  # noqa: E402

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PCB = os.path.join(HERE, 'kvm.kicad_pcb')


def _board_arg(argv):
    for k, a in enumerate(argv):
        if a == '--board' and k + 1 < len(argv):
            return argv[k + 1]
        if a.startswith('--board='):
            return a.split('=', 1)[1]
    return None


# --board NAME (2026-12-01): another board than the KVM - its module's route_spec() (hardware/NAME/board.py) gives the
# file, the outline, the pair geometry and the tables below, and main_box() routes it.  Without it everything below is
# the KVM's, exactly as before.
# A KVM variant (2026-12-25) is routed by the KVM's own main() and tables instead: its board
# module's kvm_route_plan(globals()) lays its placement's lanes, fan-outs and planned copper over them at the end of this
# module (KVM_PLAN), and everything it leaves alone is the KVM's.  kvm itself never takes this path.
BOARD_NAME = _board_arg(sys.argv) or 'kvm'
SPEC = None
KVM_PLAN = None
if BOARD_NAME != 'kvm':
    import hwlib  # noqa: E402
    _board_mod = hwlib.load_board(BOARD_NAME)
    if hasattr(_board_mod, 'kvm_route_plan'):
        KVM_PLAN = _board_mod.kvm_route_plan
        PCB = os.path.join(HERE, f'{BOARD_NAME}.kicad_pcb')
    else:
        SPEC = _board_mod.route_spec()
        PCB = SPEC['PCB']


def load_kernel():
    """tools/astar.c, compiled on demand: the A* search in C (ctypes drops the GIL while it runs)."""
    src = os.path.join(HERE, 'tools', 'astar.c')
    lib = os.path.join(HERE, 'tools', 'build', 'astar.so')
    if os.environ.get('ROUTE_PY_SEARCH') or not os.path.exists(src):
        return None
    if not os.path.exists(lib) or os.path.getmtime(lib) < os.path.getmtime(src):
        os.makedirs(os.path.dirname(lib), exist_ok=True)
        subprocess.run(['cc', '-O2', '-shared', '-fPIC', '-o', lib, src], check=True)
    k = ctypes.CDLL(lib).astar
    P, I, D, L = ctypes.c_void_p, ctypes.c_int, ctypes.c_double, ctypes.c_int64
    k.argtypes = [I, I, I, P, P, P, P, P, P, P, P, L, I, I, I, I, I, D, D, I, P, D, L, P, L, P, P, P, D, P, D]
    k.restype = L
    return k


KERNEL = load_kernel()
try:
    from shapely.geometry import LineString as OffsetLine     # loop-free pair offsets (offset_polyline)
except ImportError:
    OffsetLine = None

G = 0.05                       # grid pitch, mm
X0, Y0, X1, Y1 = 100.0, 100.0, 220.0, 180.0
NX = int(round((X1 - X0) / G)) + 1
NY = int(round((Y1 - Y0) / G)) + 1
CLR = 0.15                     # copper-copper clearance
EDGE_CLR = 0.5                 # copper to board edge
# tracks and via sites keep this far from the board edge, except within EDGE_PAD_R of a pad of the same net. The
# strip along the edge stays free, so parts mounted there (the status LEDs, the USB connectors) can still reach
# their pins and escape: a +5 V rail pinned against the front edge used to block the LED data line completely.
EDGE_KEEP = 1.6
EDGE_PAD_R = 1.2
NET_KEEPOUT_PAD_R = 1.5   # a box's net keep-out (SPEC['net_keepout']) does not hold within this of the net's own pads
HOLE_CLR = 0.25                # copper to NPTH hole, hole to hole
THERMAL_GAP, ZONE_MIN_W = 0.3, 0.2   # the pours' thermal-relief gap round through-hole pads, and their minimum width
# Room for a GND through-hole pad's thermal spokes on the outer layers (Board.__init__): other nets keep CLR from the pad
# grown by this much, so the pours (0.2 mm clearance) can lay THERMAL_GAP and a ZONE_MIN_W ring all round it
THT_SPOKE_ROOM = THERMAL_GAP + ZONE_MIN_W + 0.05
VIA_D, VIA_DRILL = 0.6, 0.3
EPS = 0.005
W_SIG, W_GND = 0.15, 0.3
RMAX = 0.9                     # distance fields are exact up to this radius
PLANE_CLR = 0.2                # the pours' clearance: a foreign via's hole in the GND planes is VIA_D/2 + this across
LANE_PLAN_R = 0.5              # either side of a planned lane's plan (ends and waypoints), the lane-gap cost is off
LANE_AP_MARGIN = 0.05          # a box's video lane keeps this off such a hole (SPEC via_lane_keep, lane_rules)
PAIR_W, PAIR_S = 0.15, 0.15    # 90 ohm differential on JLC04161H-3313 (L1 over L2)
PAIR_O = (PAIR_W + PAIR_S) / 2           # offset of each line from the centre line
PAIR_FAT = 2 * PAIR_W + PAIR_S           # width of the fat centre line
# The fat line is what the pair's *search* occupies; the two offset lines are what gets emitted.  A fan-out band, a
# corridor and the inside of a corner can be wide enough for the centre line and too narrow for the offset lines,
# which is exactly how a pair comes out folded ("-0.048 mm apart at (110.56,144.03)").  ROUTE_PAIR_FAT lets the fat
# line be widened (it does not change the emitted copper, only how much room the search claims) so it takes the
# rounder path.  Off by default: it also narrows every corridor the pairs have to fit through.
PAIR_FAT = float(os.environ.get('ROUTE_PAIR_FAT', PAIR_FAT))
PAIR_VIA_O = 0.45                        # via offset from the centre line at a pair layer change
PAIR_VIA_R = PAIR_VIA_O + VIA_D / 2      # radius kept free around a pair via site
# copper thickness (mm) of the routing layers F.Cu, B.Cu, In2.Cu (LAYERS order), from the board's own stack-up
# (gen_pcb.py STACKUP): JLC04161H-3313 is 1 oz outside but 0.5 oz inside, so a rail on In2.Cu needs 2.3 x the width
_CU = {n: t for n, kind, t, _ in board_stackup(PCB) if kind == 'copper'}
if not _CU:
    sys.exit(f'{PCB} has no stack-up: uv run tools/gen_pcb.py --stackup')
CU = tuple(_CU[n] for n in ('F.Cu', 'B.Cu', 'In2.Cu'))
RHO_CU = 1.72e-5               # copper resistivity, ohm mm


def rail_width(i, t, rise=20.0, drop=None):
    """Track width (mm) for a current i (A) on copper t mm thick.  Heating: IPC-2221's external chart at a `rise` C
    rise, A = 0.048 dT^0.44 A_cu^0.725 (A_cu in mil^2), for In2.Cu too - between the two planes it runs no hotter
    than an outer track (IPC-2152), so the internal chart's k = 0.024 would only double its width for nothing.
    Drop: with `drop` (mV per mm at i), also wide enough to lose no more than that."""
    w = (i / 0.048 / rise ** 0.44) ** (1 / 0.725) / (t / 0.0254) * 0.0254
    if drop:
        w = max(w, 1000 * i * RHO_CU / (t * drop))
    return round(max(W_SIG, w), 2)
# each rail's width follows the current it carries between its source and its targets (rail_width, 20 C rise): as
# wide as the source can drive and the targets draw, and no wider - on each layer for that layer's copper
# The power path (PC VBUS -> U_L / U_R -> 5V_L / 5V_R -> U_M -> +5V) carries the whole KVM from one PC, up to the
# muxes' 2.4 A limit (47 kOhm ILM, kvm/board.py): four ports at 0.5 A plus the logic, the load of jlcpcb.md section 5.
# Sized at 2.24 A (0.6 mm on F.Cu, ~23 K at 2.4 A by tools/dc_drop.py): until 2026-12-10 VBUS_PCn had 1.96 A (0.5 mm,
# ~30 K).  At the full 2.4 A (0.66 mm) the power block did not route: 5V_R could not reach U_M's IN2 pin past M_CP2
# (runs 12 / 12b), VBUS_PC4 not its ESD pin, and of 11 full runs none came out clean (2026-12-10).
POWER_CURRENT = {'+5V': 2.24,                      # TPS2121 output: 4 x 0.5 A port switches + logic and LEDs (2.4 A limit)
                 'VBUS_KB': 2.24, 'VBUS_MS': 2.24, 'VBUS_A2': 2.24,  # TPS2553 -> USB-A VBUS (0.5 A load + inrush)
                 'VBUS_A1': 2.24,                                    # the Aux 1 port (0.19.0), the same switch and limit
                 'VBUS_PC1': 2.24, 'VBUS_PC2': 2.24,                 # PC port -> its side's mux (U_L / U_R): the whole KVM
                 'VBUS_PC3': 2.24, 'VBUS_PC4': 2.24,                 # middle ports: the same in, or 0.71 A out of the eFuse
                 '5V_L': 2.24, '5V_R': 2.24,                         # U_L / U_R -> U_M (0.21.0): the whole +5V
                 'SW_3V3': 1.96,                                     # TLV62569 switch node
                 '+1V1': 1.67, 'RP_VREG': 1.36}                      # TLV73311 core supply / RP2354B POR, BOD
# the +5V feed runs from the TPS2121 in the north to the three port switches in the south, 60-110 mm, and its drop
# comes straight off the ports' VBUS (jlcpcb.md section 5, tools/dc_drop.py): sized to lose at most 1 mV per mm at its
# full current too, which the heating rule alone left at 3.4 mV/mm on In2.Cu (148-206 mV at the ports, rev 11)
RAIL_DROP = {'+5V': 1.0}
# no track wider than the distance fields can check: a search sees foreign copper only within RMAX of it, so a
# track whose clearance (CLR + half its width) reached past RMAX was laid over vias 0.9-1.4 mm off its centre line -
# measured, rev 12's first run: a 2.53 mm +5V track on In2.Cu over a KEY and two GND vias (DRC: 3 shorts)
RAIL_W_MAX = round(2 * (RMAX - CLR - EPS - G), 2)      # one grid step of margin: field windows end on the grid
RAIL_LW = {n: tuple(min(rail_width(i, t, drop=RAIL_DROP.get(n)), RAIL_W_MAX) for t in CU)
           for n, i in POWER_CURRENT.items()}
POWER = {n: lw[0] for n, lw in RAIL_LW.items()}     # a rail's width on F.Cu; RAIL_LW per layer (layer_width)
# a rail keeps its width the whole way. It necks down only at a pad narrower than the rail (within PAD_NECK_R of
# its own pad) or through a dense IC's own via fan-out, whose pin is otherwise unreachable at full width; never in
# between, so a wide stretch is never thinned just to squeeze past another net's via or pad
PAD_NECK_R = 0.5
NECK_WIDTHS = (0.5, 0.4, 0.3, 0.25, 0.2, W_SIG)   # widths a rail may step down to at a pad (the widest that fits)
# light loads on a rail (the status LEDs, their buffer and decoupling on +5 V): they join the rail after all its heavy
# loads (so no heavy load hangs off a thin branch), with branches LIGHT_W wide
LIGHT_LOADS = {'+5V': ('D160', 'C160', 'U1601',
                       # 0.21.0: the middle ports' TUSB320 supply diodes, eFuse EN dividers and OV-off P-FET sources
                       'D303', 'D403', 'R303', 'R403', 'Q302', 'Q402'),
               # the TPS2121s' PR1/OV/CP2 divider taps on their input rails draw microamps: thin branches, not rail-wide
               # spurs to a 0402 resistor (0.21.0: U_L on VBUS_PC1 / VBUS_PC3, U_R on VBUS_PC2 / VBUS_PC4, U_M on
               # 5V_L / 5V_R), and the TUSB320s' 910k VBUS_DET legs.  The input ESDs' VBUS clamp pins (U101 / U201 / U301
               # / U401 pin 5) too, 2026-12-10: they carry nothing but a surge, and with the PC VBUS rails at 0.66 mm
               # (2.4 A) PC4's (U401.5, in the ESD's slot under the pair) was left unrouted in runs 15b and 15c
               'VBUS_PC1': ('R501', 'R505', 'U101'), 'VBUS_PC3': ('R308', 'R507', 'R301', 'U301'),
               'VBUS_PC2': ('R503', 'R509', 'U201'), 'VBUS_PC4': ('R408', 'R511', 'R401', 'U401'),
               '5V_L': ('R513', 'R523'), '5V_R': ('R515', 'R525')}
LIGHT_W = 0.3
PLANES = {'GND': 'In1.Cu', '+3V3': 'In2.Cu'}   # +5V is NOT a plane here: it stays a rail (planed by the I band in write_board)
# The 5 V band (split out of the 3V3 plane, In2.Cu), 2026-12-09 (the user): a top strip, a bottom strip and a spine
# down the middle of the board between them, an I.  It replaces 0.21.0's first C (top, left and bottom strips and a
# 2 mm finger down to U_M): modelled (tools/dc_drop.py, jlcpcb.md section 5) the C lost 253-352 mV from U_M to the port
# switches at 2.4 A, because the current ran round the left edge, ~240 mm of 1.5 mm half-ounce copper.  The spine takes
# it from U_M straight south to the bottom strip, which spreads it to the four port switches; the top strip keeps the
# buck, the OV-off FETs and PC4's eFuse.  Never the right side (the antenna keep-out, 213.9..220 x 134.4..166.4): both
# strips stop at x_stop.
# Widths (rail_width: 1 mV/mm needs 2.53 mm at 2.24 A on 15.2 um In2.Cu, 1.13 mm at 1 A): the spine carries the ports'
# whole 2 A, 3.5 mm (0.72 mV/mm); the bottom strip at most 1 A each way from the spine, 2.0 mm; the top strip ~1 A,
# 1.5 mm.  A zone is not a track: RAIL_W_MAX (the distance fields' limit) does not bound it.
# The spine (centre line, mitred corners): down x 160 from the top strip between BOOTSEL's pads and over C515's pads
# to y 115.8, east to x 165.5 just above U_M's divider array (its GND vias at y 119.1, its tap vias at 121.6, which
# stay 0.5 mm off it), south along x 165.5 - east of U_M and its caps, R615 / C616 / Y601 (x <= 163.3) to the west,
# U701's west pins (x 168.1) to the east - through the MX key's east holes to y 160.5, south-west back to x 160 and
# down between the Mouse and Aux 1 USB-A shells (their pegs at x 153.6 / 166.4) over C1802 to the bottom strip.
# The 3V3 plane is two pieces now, west and east of the spine; the buck feeds the east one, and PLANE_BRIDGES joins
# the west one to it over the spine.
# The band is intact: no signal track on In2.Cu and no foreign via on any layer in it (keep_via / keep_trk[2]); F.Cu /
# B.Cu tracks may cross it.  The 5 V pads reach it with a stub on their own layer and a via in the band.  0.85 mm inside
# the board edge so a via can sit inside it (>= 0.8 mm from the edge).  Keep in step with PERIMETER_5V in kvm/board.py.
# 2026-12-08 (the user): the band goes *around* the holes in its way, never through them - the M3 mounting holes (their
# courtyard, the screw head and washer, plus `hole_keep`) and every drilled pad of another net (pad + `pad_keep`: the
# rear USB-C shield legs in the top strip, the MX key's holes in the spine): each cut gets a ring `ring` wide round it,
# so the band stays whole past it (band_geometry()).
# 'attach' (the user: "a preferential 5V plane attachment direction" per pad): which piece of the band a +5V pad
# reaches for - 'top', 'spine', 'bottom' - how far its stub may run and how wide it is.  The front port switches feed
# from the bottom strip, down between the USB-A connectors.  A pad not listed takes the nearest piece within `reach`;
# a pad that gets no stub is joined by the ordinary +5V rail routing to the band's copper (terminals() counts every
# via in the band as one piece of copper).
PERIMETER_5V = {'net': '+5V', 'inset': 0.85, 'x_stop': 213.4,
                'strips': {'top': 1.5, 'bottom': 2.0},
                'spine': {'width': 3.5, 'path': [(160.0, Y0), (160.0, 115.8), (165.5, 115.8), (165.5, 160.5),
                                                 (160.0, 166.0), (160.0, Y1)]},
                'ring': 1.5, 'hole_keep': 0.25, 'pad_keep': 0.5, 'reach': 6.0,
                # parts joined to the band by planned copper (U_M's output lane, RAIL_LANES_MORE): no stub of their own -
                # run 6 laid one west from U_M's pin 8 as well, and 5V_L could no longer reach pin 7 above it
                'planned': ('U503', 'C508', 'C509'),
                'attach': [  # (ref prefixes, piece, reach mm, stub width mm)
                    (('U1303', 'U1403', 'U1503', 'U1802', 'C1302', 'C1402', 'C1502', 'C1801'), 'bottom', 26.0, 0.5),
                    (('D1601',), 'spine', 8.0, 0.3),         # the key cap's LED, beside the spine
                    (tuple(f'{c}16{n:02d}' for c, ns in (('D', range(2, 8)), ('C', range(4, 10))) for n in ns),
                     'bottom', 12.0, 0.3),       # the status LEDs, on the strip: B.Cu along it to a gap between the USB-A bodies
                    (('C510', 'R610', 'C515'), 'spine', 10.0, 1.0),  # U_M's bulk (its output: 'planned')
                    (('U303', 'C303', 'R303', 'D303'), 'spine', 12.0, 0.5),          # PC3's output power macro
                    (('U403', 'C403', 'R403', 'D403'), 'top', 22.0, 0.5),            # PC4's (its own column north)
                    (('U504', 'C516', 'C511', 'Q302', 'Q402'), 'top', 10.0, 0.5),    # the buck, the OV-off FETs
                ]}
# The 3V3 plane's two pieces (west and east of the spine) joined over it: (x_west, x_east, y0, y1, layers, width) - a
# via at each corner, and at each of y0 / y1 a track on each of `layers` from west to east.  Laid as planned copper
# (RAIL_LANES_MORE).  Under the BOOTSEL switch SW601, between its GND pads (y <= 104.0) and its BOOTSEL pads
# (y >= 107.0), on B.Cu, where nothing is placed: F.Cu stays free for the switch's own pads.  Two 0.6 mm tracks of 7.6 mm,
# ~3 mOhm with the vias for the west half's ~0.3 A.  The east vias 0.9 mm off SW601's pads, outside the buck's switch
# node (L501.1 / U504.3, SW_3V3: x 164.1 was refused, run 2), the west ones clear of Q301 (x <= 154.98).  First tried
# at y 108.85-109.85 (2026-12-09, run 1): C515's GND fan-out, laid before the planned lanes, took that spot.  Placement it depends on (kvm/board.py): SW601, Q301, U504, R527 / R528 (B.Cu).
# The south bridge (the user, 2026-12-09: "3V3 stitches south as well, not just in one place"): where the spine runs
# between the Mouse and Aux 1 USB-A shells, B.Cu again, south of C1802 (its VBUS_A1 pad ends at y 173.0) and north
# of the bottom strip, clear of the shells' pegs (x <= 155.1 / >= 164.9).  First between C1802's pads (y 168.6 /
# 169.8, run 6): its east vias took the one way VBUS_A1 has from C1802 to J1801's pin, and VBUS_A1 was left
# unrouted.  Placement it depends on: J1401, J1801, C1802.  With both, the west half's current has two ways and the plane halves meet at both ends of the spine.
PLANE_BRIDGES = [('+3V3', (155.9, 163.5, 104.9, 106.1, (1,), 0.6)),
                 ('+3V3', (156.9, 163.1, 174.0, 175.2, (1,), 0.6))]
LAYER_COST = (1.0, 1.1, 1.3)   # per-step cost factor F.Cu, B.Cu, In2.Cu (B.Cu nearly as cheap: a full signal layer)
VIA_COST = 30.0                # in grid steps
TURN_COST = {1: 3.0, 2: 8.0}   # 45 deg, 90 deg (in grid steps); sharper turns forbidden
PAIR_SKEW_MAX = 1.2            # mm: a pair's skew budget, as check_usb_si.py SKEW_MAX and check_copper.py PAIR_SKEW_MAX
KINK_SKEW_MAX = 0.45           # mm of pair skew a lane leg may take from its own corners before the leg is searched
#                              again with both layers: a turn of exterior angle phi costs the pair PAIR_O*tan(phi/2) a
#                              side (outside line longer, inside shorter), so a zig-zag of two 45s is near this and a
#                              sharp kink is far past it
PAIR_VIA_COST = 18.0           # what a via pair costs a pair's leg search (grid steps).  A layer change is about
#                              0.45 mm of skew whatever the path takes, so it must be *cheaper* than a sharp turn:
#                              measured, H0_OT_DM carried 4.72 mm of skew from one kink at (178, 141) while every
#                              straight part of that link matched its mate to 0.05 mm.  This is the trade the router
#                              gets wrong when a via pair is priced at 60 and a two-45 kink at 6.
DETOUR_MAX = 1.25              # a leg at most this much longer than the straight distance between its ends before the
#                              two-layer candidate is tried as well.  A detour is the other half of the same trade: a
#                              leg that goes far out of its way (measured: H0_OT's north leg ran east to x 188, almost
#                              to AT32 #2, before it turned down) should take a via pair and go straight instead.
HUG_COST = 0.6
EDGE_COST = 4.0                # extra cost per step on a cell in the edge strip: the search keeps off the board edge
#                               (the strip stays free so edge-mounted parts can still reach their pins and escape)
VIA_DEBUG = bool(os.environ.get('ROUTE_DEBUG_VIA'))    # report why a via-pair site has no room
WATCH_NETS = set(filter(None, os.environ.get('ROUTE_WATCH', '').split(',')))   # debug: log every change to these
_watch_seen = {}                                                                   # nets' copper, and who made it


def watch_copper(B, tag=None):
    """ROUTE_WATCH=NET,NET: print each change of these nets' copper (items lost / added) with the caller chain."""
    for n in WATCH_NETS:
        items = [t[1:] for t in B.tracks if t[0] == n]
        prev = _watch_seen.get(n)
        if prev is not None and sorted(prev) == sorted(items):
            continue
        _watch_seen[n] = items
        import traceback
        who = tag or ' < '.join(f.name for f in reversed(traceback.extract_stack()[-6:-1]))
        lost = [x for x in (prev or []) if x not in items]
        print(f'WATCH {n} {len(items)} items, -{len(lost)} +{len(items) - len(prev or []) + len(lost)} @ {who}', flush=True)
        for x in lost:
            print(f'WATCH {n}   lost {x}', flush=True)
STOP_IF_USB_FAILS = True       # Stop before the signal phase when any USB link could not be routed as a pair: a missing
#                              USB connection cannot be fixed by routing the rest of the board (minutes), and carrying
#                              on is what produced "complete" boards with clipped USB copper.  Fix the link instead.
DESPERATE = False              # set for the last-resort pass over the nets still unrouted: full-board windows, no
#                              search heuristic (h_weight 1.0) and many more expansions, so a roundabout route is
#                              found rather than given up on
HARD_NETS = set()              # nets that got the same search as DESPERATE in every pass: the ones the normal search
#                              found "no way through at all" for.  0.21.0 run 6: A2_SEL0/1 (RP east side to the Aux 2
#                              mux, 44 mm, only long detours left) failed 68 times = 303 s before the last resort
#                              routed them at once; route_all now promotes such a net on its first failure.
FAN_COST = 3.0                # extra cost per step in a chip's fan-out band for a net with no pin on that chip.
# This is what makes a route *respect* a chip's fan-out plus its reserved via space instead of crossing it: the band
# cells are not walls (a wall starves the search), they cost three steps' worth, so the router takes the band only
# where it must.  It used to be 0 - off - because the hand-planned HS lanes (LANES / H0_LANES) cross the AT32s' and
# hubs' bands by design and the lane search starved when those cells cost more; those searches now pass fan_cost=0
# (they follow a planned lane, so the band is not theirs to lose), while every general search pays it (rev 9,
# 2026-10-26: the board's remaining failures were all pins whose fan-out room another net had taken).
WINDOW = 12.0                  # routing window margin around a connection, mm (grown on failure)
PAIR_WINDOW = 3.0              # the same margin for a pair's lane *legs*.  A leg is a directed piece of a hand-planned
#                              lane, so its first search must keep close to the line its waypoints describe; the general
#                              12 mm let one wander 8 mm off in the middle of a link - measured, H0_OT's descent ran east
#                              to x 186.05 (exactly where AT32 #2's fan-out band starts) and then came back.  The grow
#                              ladder still widens this when the tight window has no answer.
H_WEIGHT = 1.5                 # weighted A*: long detours around congestion stay cheap to search (1.0 timed out)
WORKERS = min(16, os.cpu_count() or 1)   # threads planning the next nets in the queue (ROUTE_WORKERS overrides)
WORKERS = int(os.environ.get('ROUTE_WORKERS', WORKERS))
RIP_LIMIT = 5                  # times one net may be ripped up for others
LAYERS = (pcbnew.F_Cu, pcbnew.B_Cu, pcbnew.In2_Cu)   # routing layers 0, 1, 2; In1.Cu stays a solid GND plane
NL = len(LAYERS)
IN2_SIGNALS = True             # slow signals and power may also run on In2.Cu, the +3V3 plane flows around them
INNER_LAYERS = (2,)            # a box sets its own (SPEC inner_routing): In2.Cu = 2, In1.Cu = 3
IN2_REF_KEEP = 0.6             # In2.Cu stays solid this far from a B.Cu pair line (its return path)
DENSE_ICS = {'U601': 2.5, 'U801': 1.5, 'U901': 1.5, 'U1001': 1.5, 'U1101': 1.5, 'U1201': 1.5,   # courtyard margin, mm
             'U1302': 0.8, 'U1402': 0.8, 'U1502': 0.8, 'U701': 0.8, 'U404': 0.8}  # the five USB switches
QFN_INSIDE = ('U601', 'U801', 'U901', 'U1001')   # no F.Cu tracks between the pin ring and the exposed pad
# via-free band beyond the pin tips, mm (per side l/r/t/b where given); the RP2354B's north side faces Hub-0 closely
RP_ZONE = {'l': 0.8, 'r': 0.8, 't': 0.8, 'b': 0.8}   # radial-only escape, then the planned staggered fan-out
# staggered via fan-out (dense_fanout) for every used pin of the dense ICs: vias in a near and a far row beyond the pin
# tips, alternating along the side
FANOUT_STEP = 0.8             # via positions along a side: 0.8 mm steps, alternating near / far row, so vias in a row
#                               are 1.6 mm apart (two tracks pass between them)
# Floor of the step where a side has more pins than room: two neighbouring lanes can only *both* carry a via when they
# are CLR + W_SIG/2 + VIA_D/2 = 0.525 mm apart (a via must clear the next lane's copper).  Spread closer than that and
# the site search can only give a via to some of the pins - U601's east row (pins 44-49 at 0.4 mm pitch) is the case:
# at 0.45 mm it went without vias at 47/50/51, and at 0.525 the whole row got one.
VIA_LANE_SEP = CLR + W_SIG / 2 + VIA_D / 2
FANOUT_STEP_MIN = 0.45        # closer only where the depth runs out (FANOUT_IC sets the starting step per IC and side)
FANOUT_ROW_GAP = 0.7           # far row this much deeper than the near row
FANOUT_SIDES = 'tbrl'          # north, south, east, west (after the USB and SPI pins)
_sides = lambda l, r, t, b: {'l': l, 'r': r, 't': t, 'b': b}
# per IC and side: escape zone beyond the pin tips (radial path), deepest via row, and how far the vias may spread
# beyond the side's end pins into the corner space. RP2354B: Hub-0 north, the Hub-2 B.Cu band south
# beyond the side's end pins into the corner space, and the starting via step along the side. RP2354B: Hub-0 and its
# lanes' gaps north, the Hub-2 B.Cu band and Hub-0's mouse lane (south-west corner) south
FANOUT_IC = {'U601': dict(zone=RP_ZONE, max=_sides(4.6, 4.6, 3.0, 3.45), end=_sides(2.5, 2.5, 1.0, 1.0),
                          step=_sides(0.7, 0.7, 0.6, 0.6),
                          lanes={'t': [149.6]})}    # 149.6 (0.21.0): the RP2354B's own pair, pins 67 / 66 straight
# north to its 27R series resistors (R603 / R604, kvm/board.py) - the pins' via rows stay off that 3 mm run.  (Up to
# 0.20.0 Hub-0's Mouse pair came up through the north fan-out at 161.35, and the pair climbed past the row at 153.6.)
PAIR_LANE = 0.7                # fan-out vias keep this far (along the side) from a lane a pair runs through
# Pins that get no planned via, only a lane straight out of the pin, which the fan keeps clear (as for bus stubs); the
# signal phase routes them, on F.Cu as far as it can.  None since 0.16.0: the Bluetooth module's UART pins (U601.36/37)
# were tried here, and as fixed lanes they split the south row's plan in two and pushed pins 21-35's via sites west
# (MS_SEL1 and RP_SWCLK lost theirs).  They get planned sites like any pin now, held for them until they route, last.
FANOUT_SURFACE = set()
# Pins the dense fan-out leaves alone: their via comes from the plane fan-out (step 3), round whatever is there by then.
# U601.29 (+3V3) sits beside the crystal input (pin 30): planned, its via sat on the crystal's way down past R602, the
# crystal lifted it ("lifted 3 plane fan-out items for RP_XIN") and in one run the pin was left with no via at all (DRC:
# U601.29 unconnected).  Left alone, the plane fan-out ties it inwards along the pin row, as on 0.15.0.
FANOUT_SKIP = {'U601.29', 'U801.34', 'U801.35'}   # + Hub-0's PLLFILT / RBIAS: their vias are planned (XTAL_LANES)
# ── The KVM board's planned copper (XTAL_LANES, RAIL_LANES, RAIL_LANES_MORE, RAIL_LANES_LATE, FANOUT_SKIP) ──────────
# Hand-placed copper in absolute board coordinates, valid for ONE placement: kvm/board.py's.  Rules for every entry:
#   * a comment above it saying why it exists - which net failed how, in which run - and which parts' positions its
#     coordinates come from (board.py names them), so a placement change shows which lanes it touches;
#   * after moving one of those parts, move the lane with it (or drop it) and re-check it: reserve_xtal_lanes() skips
#     a lane none of whose ends is on its net's pads or copper ("planned lane OUT OF SYNC", in the log) and logs a lane
#     with ends in the open; both are a sign the lane is stale.  It also refuses one that is not clear of other copper;
#   * none of it reaches the switch boxes: with --board typeA / typeB (SPEC) these tables start empty and the box's
#     own route_spec() 'planned_copper' comes in instead (its boardfile keeps those in step with its placement).
# Crystal lines laid as fixed copper before the dense fan-outs are planned (reserve_xtal_lanes), so the plans go round
# them.  The RP2354B's crystal input has to cross the fan-out of pins 33-40 to reach Y601, and 0.15.0 threaded it
# through the room pins 36-39 left; 0.16.0 put the Bluetooth module's UART on pins 36/37, and in full runs the crystal,
# routed after the fan-out was planned, found no way through ("no way through at all"), or found one and shut a
# neighbour in - every via spot west of R602 boxed in MS_FLT (pin 28), every one east of it RP_SWCLK (pin 33).  This
# path drops to B.Cu right under pins 29/30, above R602 (0.24 mm off pin 29, 0.18 mm off R602), runs on B.Cu along
# y 141.85 between the pin row and the via rows (y 143.95 / 144.65), so every south pin's lane crosses over it, comes up
# at (152.75, 141.85) and goes on F.Cu to Y601: 13.5 mm, two vias (0.15.0: 15.5 mm, two vias).  Pins 29-32 need no
# outward escape (29 ties inwards, 30/31 are the crystal, 32 is +1V1), so it takes no other pin's way out.  If copper (a
# pair) is in its way it is not laid, and the line is routed like any other.
XTAL_LANES = {'RP_XIN': [
    ('seg', (147.80, 141.35, 147.70, 141.85, W_SIG, 0)),
    ('via', (147.70, 141.85)),
    ('seg', (147.70, 141.85, 152.75, 141.85, W_SIG, 1)),
    ('via', (152.75, 141.85)),
    ('seg', (152.75, 141.85, 159.30, 141.85, W_SIG, 0)), ('seg', (159.30, 141.85, 159.75, 142.30, W_SIG, 0))]}
# Hub-0's crystal (2026-12-08).  The hub's west pins run 30/31 upstream, 32 XO (y 150.0), 33 XI (y 150.5), 34 PLLFILT,
# 35 RBIAS at a 0.5 mm pitch, so XO and XI come in side by side from the west, XO the northern.  At the crystal XO is
# pad 3 (north-east, next to the hub) and XI pad 1 (south-west).  Routed freely XI went first and took the short way -
# north over the crystal between its pads and along y 150 into pin 33 - and XO was left with none ("walled in by
# H0_XI", unrouted in both full runs).  So both are laid here, before the fan-outs: XO straight from pad 3 over its
# load cap C811 to pin 32; XI round the crystal's south side (y 153.85), up x 175.2 (just east of C811) and in at
# y 150.5.  PLLFILT and RBIAS (pins 34 / 35) put their vias between XI's climb and the pins.
_H0_PIN = 178.5625
XTAL_LANES.update({
    'H0_XO': [('seg', (172.70, 151.15, 173.18, 150.67, W_SIG, 0)), ('seg', (173.18, 150.67, 174.45, 150.67, W_SIG, 0)),
              ('seg', (174.45, 150.67, 175.12, 150.00, W_SIG, 0)), ('seg', (175.12, 150.00, _H0_PIN, 150.00, W_SIG, 0))],
    'H0_XI': [('seg', (170.50, 152.85, 171.50, 153.85, W_SIG, 0)), ('seg', (171.50, 153.85, 174.40, 153.85, W_SIG, 0)),
              ('seg', (174.40, 153.85, 175.20, 153.05, W_SIG, 0)), ('seg', (175.20, 153.05, 175.20, 151.00, W_SIG, 0)),
              ('seg', (175.20, 151.00, 175.70, 150.50, W_SIG, 0)), ('seg', (175.70, 150.50, _H0_PIN, 150.50, W_SIG, 0))],
    # PLLFILT (pin 34) and RBIAS (pin 35): each a via in the pocket between XI's climb and the pins, and a B.Cu line
    # west to its part (C809 / R801, kvm/board.py, under the climb).  Freely routed PLLFILT found no spot there.  Pin
    # 36's +3V3 tie via (to C805 under the pins, HUB_PIN_CAPS) stands at (177.7, 152.0): RBIAS leaves its pin at
    # y 151.45 (inside the pad) to keep 0.175 mm from it, and takes its via south-west, clear of it.
    'H0_PLLFILT': [('seg', (_H0_PIN, 151.00, 176.20, 151.00, W_SIG, 0)), ('seg', (176.20, 151.00, 176.15, 151.05, W_SIG, 0)),
                   ('via', (176.15, 151.05)), ('seg', (176.15, 151.05, 175.48, 151.05, W_SIG, 1))],
    'H0_RBIAS': [('seg', (_H0_PIN, 151.50, 178.20, 151.50, W_SIG, 0)), ('seg', (178.20, 151.50, 178.15, 151.45, W_SIG, 0)),
                 ('seg', (178.15, 151.45, 177.30, 151.45, W_SIG, 0)), ('seg', (177.30, 151.45, 176.60, 152.15, W_SIG, 0)),
                 ('seg', (176.60, 152.15, 176.60, 152.20, W_SIG, 0)), ('via', (176.60, 152.20)),
                 ('seg', (176.60, 152.20, 175.51, 152.20, W_SIG, 1))],
})
# Rail feeds laid as fixed copper with the crystal lanes (reserve_xtal_lanes), before the hub pairs and the SPI buses,
# so they plan round it.  +5V (0.19.0): the TPS2121's output (C415's + pad) down the gap between the RP2354B and AT32 #2
# to the port switches' trunk.  Measured on 0.19.0's first full run: with the Aux 2 lanes on B.Cu down that gap, Hub-2's
# Mouse lane on F.Cu across it (y 146-148) and the logo's via-free box below it, the rail found no full-width way south
# ("in the way: VBUS_PC1, VBUS_PWR" - those close the power block's south side once they are in), and the ports' whole
# feed ended up on the LEDs' 0.3 mm light branch: 2 A through 0.3 mm on In2.Cu (~190 K), 280-320 mV at the ports
# (dc_drop).  This is the full-width way the rail phase then found itself once its exit from the power block was held
# (third full run: 83-124 mV at the four ports at 0.5 A each, 6 K on the 1.1 mm F/B.Cu, 15 K on the 1.39 mm In2.Cu), laid
# whole so the result repeats and no planned piece is left over as a dead end.  F.Cu out of C415, B.Cu south-west under
# C411's corner, F.Cu down x 174.1 (over the Aux 2 pairs on B.Cu), In2.Cu down x 174.65 (under Hub-0's Aux 2 pair, which
# runs at full speed and may be crossed there: keep_in2_under_pairs), and B.Cu diagonally under the logo (tracks are
# allowed there, vias are not) to (186.5, 155.7), just south of the logo, where the trunk joins it.  Two vias at every
# layer change for the 2.24 A, but one at the In2.Cu -> B.Cu step: a second via there lands in the logo or within
# 0.25 mm of J601's guide hole.
# 0.21.0 (scratch/4USB.md section 3.10, user floor plan 2026-12-08): no hand-planned +5V trunk yet - the rail starts at
# U_M (160, 123.9) under the bulk C515 and the router finds its own way to the ports first.
RAIL_LANES = {}
# The three TPS2121s (U_L U501, U_R U502, U_M U503) sit in one macro (kvm/board.py MUX_MACRO / MUXES): the chip at 90
# degrees, its taps PR1 / OV1 / OV2 / CP2 along the north edge (x -0.75 ... +0.75, y -1.15), one upright divider per
# tap north of it at a 1.4 mm pitch (x -2.4 / -1.0 / +0.4 / +1.8), the input leg on F.Cu and the GND leg on B.Cu
# right under it, both node pads south (y -3.19).  Planned as on 0.20.0's PC mux (U401, turned with it): each node is
# one via (y -2.3) joining the two pads, with a short F.Cu line from it to its pin; and the two OUT pads (pins 8 / 1,
# x -/+0.675, y +0.35, 0.3 mm apart) joined under the body by 0.4 mm of F.Cu, 0.3 mm clear of the IN pads and the
# south taps - left to itself the rail joins them by two paths round the chip, a loop.
_MUX_AT = {'U501': (131.0, 108.4), 'U502': (191.0, 108.4), 'U503': (160.0, 123.9)}   # board.py MUXES
_MUX_NETS = {'U501': ('L_PR1', 'OV_PC1', 'OV_PC3', 'L_CP2', '5V_L'), 'U502': ('R_PR1', 'OV_PC2', 'OV_PC4', 'R_CP2', '5V_R'),
             'U503': ('M_PR1', 'OV_5VL', 'OV_5VR', 'M_CP2', '+5V')}
_TAP_LINES = ((-2.4, [(-2.4, -2.3, -1.8, -2.3), (-1.8, -2.3, -0.75, -1.25)]),           # PR1
              (-1.0, [(-1.0, -2.3, -0.25, -1.55), (-0.25, -1.55, -0.25, -1.25)]),       # OV1
              (0.4, [(0.4, -2.3, 0.25, -2.15), (0.25, -2.15, 0.25, -1.25)]),            # OV2
              (1.8, [(1.8, -2.3, 0.75, -1.25)]))                                        # CP2
RAIL_LANES_MORE = []
for _u, (_cx, _cy) in _MUX_AT.items():
    _nets = _MUX_NETS[_u]
    for _net, (_dx, _lines) in zip(_nets, _TAP_LINES):
        RAIL_LANES_MORE.append((_net, [('seg', (_cx + _dx, _cy - 3.19, _cx + _dx, _cy - 2.3, 0.15, 0)),
                                       ('via', (_cx + _dx, _cy - 2.3)),
                                       ('seg', (_cx + _dx, _cy - 2.3, _cx + _dx, _cy - 3.19, 0.15, 1))]
                                + [('seg', (_cx + x0, _cy + y0, _cx + x1, _cy + y1, 0.15, 0)) for x0, y0, x1, y1 in _lines]))
    RAIL_LANES_MORE.append((_nets[4], [('seg', (_cx - 0.675, _cy + 0.35, _cx + 0.675, _cy + 0.35, 0.4, 0))]))
# U_M's output into the 5 V spine (2026-12-09).  U_M's OUT pins (8 / 1, y +0.35) sit right under its IN pins (7 / 2,
# y -0.35), and 5V_R comes in from the east on F.Cu, so left to the router the output went out west and north: runs 3
# and 5 of the spine band joined it to the spine's corner over 6-8 mm of 0.5 mm copper (137 A/mm2 at 2.4 A, ~32 K,
# dc_drop).  Planned: 0.9 mm of 0.6 mm F.Cu straight east out of pin 1 (0.2 mm off 5V_R's pin 2 and GND pin 12), then 0.8 mm F.Cu
# along y +0.8 through C508's and C509's +5V pads, and three vias into the spine at x 164.45 (between C508 / C506's GND
# pads and C509's, on the spine at x >= 163.75).  Laid before the plane fan-out, so pin 12's GND via goes round it.
# Placement it depends on (kvm/board.py): U503 (MUXES), C506 / C508 / C509 (U_M's caps), PERIMETER_5V's spine.
_mx, _my = _MUX_AT['U503']
RAIL_LANES_MORE.append(('+5V', [('seg', (_mx + 0.675, _my + 0.35, _mx + 1.55, _my + 0.35, 0.6, 0)),
                                ('seg', (_mx + 1.55, _my + 0.35, _mx + 2.0, _my + 0.8, 0.6, 0)),
                                ('seg', (_mx + 2.0, _my + 0.8, _mx + 5.6, _my + 0.8, 0.8, 0)),
                                ('seg', (_mx + 4.45, _my + 0.0, _mx + 4.45, _my + 1.6, 0.8, 0))]
                        + [('via', (_mx + 4.45, _my + _dy)) for _dy in (0.0, 0.8, 1.6)]))
# RP_SWCLK (U601.33, south row, between the crystal pins 30/31 and the rest) has one way out: straight south at x 148.95
# past R602 (the XOUT series resistor), then south-west under the RP to a via at (142.95, 147.8) and on B.Cu to J601.
# Left to the race, RP_XO_R's crystal guard (R602.2 -> Y601) took the corner at (148.5, 144.3) first in two of three
# 0.21.0 runs (run 7, B7) and SWCLK was left with no way out; runs 6 / B6 routed exactly this path.  Laid as fixed copper.
# Placement it depends on (kvm/board.py): U601 (RP_X / RP_Y, pin 33 at (149.0, 140.95)), R602 (RP_X + 0.25, RP_Y + 7.05),
# and the room west of R602 down to J601.
RAIL_LANES_MORE.append(('RP_SWCLK', [('seg', (148.95, 141.35, 148.95, 143.85, 0.15, 0)),
                                     ('seg', (148.95, 143.85, 148.45, 144.35, 0.15, 0)),
                                     ('seg', (148.45, 144.35, 148.45, 145.3, 0.15, 0)),
                                     ('seg', (148.45, 145.3, 145.95, 147.8, 0.15, 0)),
                                     ('seg', (145.95, 147.8, 142.95, 147.8, 0.15, 0)),
                                     ('via', (142.95, 147.8))]))
# Three GND pads that the plane fan-out finds no via for once the chips' escape reservations are planned (0.21.0 runs
# 7-9, every run): the CC controllers' VDD caps C302.2 / C402.2 (west pad, under the VDD / VBUS_DET pins' escapes) and
# the Aux 1 VBUS switch's thermal pad U1802.2 (it lost its via to the signals).  They then hung on the F.Cu pour alone,
# and when tracks cut that (run A9) the DRC had three GND islands.  A planned via each, 0.75 mm south / 1.05 mm west -
# legal against the lanes and the pairs (checked on run A9's pair copper).
# Placement it depends on (kvm/board.py): the PC macro's 'C{p}02' (8.05, 115.8, 0) for PC3 / PC4 (pad 2 = GND, west), and
# 'U1802' (178.8, 159.45, 180) (pad 2 = the thermal pad's centre at x 179.94).
for _p, _v in (((183.53, 115.8), (183.55, 116.55)), ((153.53, 115.8), (153.55, 116.55)),
               ((179.9375, 159.45), (178.9, 159.45))):
    RAIL_LANES_MORE.append(('GND', [('seg', _p + _v + (W_GND, 0)), ('via', _v)]))
# The 3V3 plane's bridges over the 5 V spine (PLANE_BRIDGES, with the band above).
for _net, (_xw, _xe, _ya, _yb, _Ls, _w) in PLANE_BRIDGES:
    RAIL_LANES_MORE.append((_net, [('via', (_x, _y)) for _x in (_xw, _xe) for _y in (_ya, _yb)]
                            + [('seg', (_xw, _y, _xe, _y, _w, _L)) for _L in _Ls for _y in (_ya, _yb)]))
# PC2's second VBUS pin pair (J201.A9 / B4, x 202.55) has one way out, south between the GND pin pair (x 201.75) and
# CC2 (x 203.25), and the CC lines took it in runs 5-7 of the 5 V spine band (2026-12-09: "FAIL VBUS_PC2 ->
# J201.A9 / B4", VBUS_PC2 unrouted three times).  Laid as run 3 routed it: F.Cu out of the pin, a via, B.Cu 1.2 mm south
# to a second via, from which the rail goes on (In2.Cu / F.Cu) to the A4 / B9 side and U_R.  Placement it depends on
# (kvm/board.py): J201 (the PC2 port, rear).
RAIL_LANES_MORE.append(('VBUS_PC2', [('seg', (202.55, 108.40, 202.55, 109.20, 0.5, 0)), ('via', (202.55, 109.20)),
                                     ('seg', (202.55, 109.20, 202.55, 110.25, 0.5, 1)),
                                     ('seg', (202.55, 110.25, 202.40, 110.40, 0.5, 1)), ('via', (202.40, 110.40))]))
# PC4's ESD VBUS pad (U401.5) escapes through the via in the ESD's slot (PAD_ESCAPE_INWARD) like PC1-PC3's, but PC4's
# pair leaves the ESD southwards on F.Cu, so the rail cannot go on from that via on In2.Cu (under the pair) and needs a
# B.Cu hop east under the pair's DM line to C404 - the strip I2C0 / TC_INT_N, heading for U402, take first: U401.5
# failed 17-23 times in each of four full runs and was left unrouted in three (2026-12-08).  The hop as the one run that
# routed it laid it: from the via in the slot B.Cu north-east, a second via, F.Cu into C404's VBUS pad.  Laid after
# the pair phase (RAIL_LANES_LATE): before it, PC4's pair terminal still reserves that B.Cu strip for its fan-out.
RAIL_LANES_LATE = []
RAIL_LANES_LATE.append(('VBUS_PC4', [   # (pad -> slot via, and that via, are the escape's: PAD_ESCAPE_INWARD)
    ('seg', (175.40, 115.15, 175.85, 115.15, 0.5, 1)), ('seg', (175.85, 115.15, 176.80, 114.20, 0.5, 1)),
    ('via', (176.80, 114.20)),
    ('seg', (176.80, 114.20, 177.40, 113.60, 0.5, 0)), ('seg', (177.40, 113.60, 177.85, 113.60, 0.5, 0))]))
_hub_fan = dict(zone=_sides(0.4, 0.4, 0.4, 0.4), max=_sides(3.6, 3.6, 3.6, 3.6), end=_sides(2.5, 2.5, 2.5, 2.5),
                step=_sides(*[FANOUT_STEP] * 4))
# Hub-0 (0.21.0: at (183.0, 149.5), east of the key): its upstream pair comes in on the west side (pins 31/30, y 149.0 /
# 148.5) and its four port pairs leave the south row (pins 1/2 Keyboard, 3/4 Mouse, 6/7 Aux 2, 8/9 Aux 1): those lanes
# stay free of fan-out vias.
# 0.21.0: at (181.5, 150.0) the four port lanes leave the south row at x 179.75 / 180.75 / 182.25 / 183.25 and the
# upstream comes in at y 149.25; the via rows stay shallow where lanes pass close: Hub-2's Mouse lane and the straps
# north (y 142.3 / 144.6), the upstream's via pair west (x 175.5), Hub-1's Aux 2 lane and C808 east.
FANOUT_IC['U801'] = dict(_hub_fan, max=_sides(1.5, 1.0, 1.2, 3.6),
                         lanes={'l': [149.25], 'b': [179.75, 180.75, 182.25, 183.25]})
for _h, _x in (('U901', 115.0), ('U1001', 205.0)):  # Hub-1 / Hub-2: the upstream pair leaves its ESD straight south,
    # then runs west *through* the hub's north fan-out row to reach the hub's west-side pins.  Those three lanes
    # (the two stubs and the turn) stay free of fan-out vias, so the pair keeps its way and the CFG0/CFG1 pins beside
    # them still get theirs (they were the pins with no site)
    FANOUT_IC[_h] = dict(_hub_fan, lanes={'t': [_x - 2.15, _x - 1.45, _x - 0.75, _x - 0.05, _x + 0.65, _x + 0.95]})
# the three port switches (TS3USB3031, WQFN-12 at 0.4 mm pitch): their SEL0/SEL1 lines are routed after the HS pairs,
# so they need their own planned way out or the pairs close it off
FANOUT_IC.update({r: dict(zone=_sides(0.3, 0.3, 0.3, 0.3), max=_sides(2.4, 2.4, 2.4, 2.4), end=_sides(1.4, 1.4, 1.4, 1.4),
                          step=_sides(0.5, 0.5, 0.5, 0.5)) for r in ('U1302', 'U1402', 'U1502')})
FANOUT_IC.update({a: dict(zone=_sides(0.4, 0.4, 0.4, 0.4), max=_sides(3.5, 3.5, 3.5, 3.5), end=_sides(2.5, 2.5, 2.5, 2.5),
                          step=_sides(*[FANOUT_STEP] * 4)) for a in ('U1101', 'U1201')})          # AT32F405 LQFP-48
FANOUT_IC['U1101']['max']['b'] = 1.2    # AT32 #1's crystal side: its via row must stay clear of the Hub-0 keyboard
FANOUT_IC['U1201']['max']['t'] = 2.8    # (AT32 #2's north row, as up to 0.20.0)
# 0.21.0 (FS_LANES): AT32 #1's north row is where Hub-1's link (pins 27 / 26, x 116.0) and PC3 (pins 33 / 32, x 113.0)
# leave; AT32 #2's south row is where Hub-2's link (x 192.0, its crossover zone 1-2.6 mm out) and AT2_FS (x 195.0)
# leave, and AT2_FS's B.Cu strip runs 2.6 mm west of the west row; Hub-1's east row keeps clear of PC3's climb at x 124.5
FANOUT_IC['U1101']['lanes'] = {'t': [113.0, 116.0]}
FANOUT_IC['U1201']['max'].update(l=1.2, b=0.8)
FANOUT_IC['U1201']['lanes'] = {'b': [192.0, 195.0]}
FANOUT_IC['U901'] = dict(FANOUT_IC['U901'], max=dict(FANOUT_IC['U901']['max'], r=3.0))
# the service switch: the same WQFN-12 part as the three port switches from rev 8 on (every pair on adjacent pins), so it
# takes the same shallow fan-out - a via just beyond each pin, and the pair lanes leave straight from the pads
FANOUT_IC['U701'] = dict(zone=_sides(0.3, 0.3, 0.3, 0.3), max=_sides(2.4, 2.4, 2.4, 2.4), end=_sides(1.4, 1.4, 1.4, 1.4),
                         step=_sides(0.5, 0.5, 0.5, 0.5))
FANOUT_IC['U404'] = dict(FANOUT_IC['U701'])     # S_PC (0.21.0): the same part
# the pairs' ways out (FS_LANES): S_RP's common port west (y 139.5), upstream and SVC east (139.5 / 140.5); S_PC's
# common port west (124.35), AT2_FS and SVC east (124.35 / 125.35)
FANOUT_IC['U701'] = dict(FANOUT_IC['U701'], lanes={'l': [139.5], 'r': [139.5, 140.5]})
FANOUT_IC['U404'] = dict(FANOUT_IC['U404'], lanes={'l': [124.35], 'r': [124.35, 125.35]})
FANOUT_SPOT_R = 1.6            # a pin whose planned path is blocked: any via site this close to the planned one ...
FANOUT_VIA_GAP = 0.9           # ... at least this far from the IC's other fan-out vias (near / far row neighbours)
PIN_VIA_FREE = {'U601': RP_ZONE, 'U801': 0.3, 'U901': 0.3, 'U1001': 0.3}
# escape zone in front of each side of a dense QFN, this deep beyond the pin tips: F.Cu moves there are radial only
# (straight out from that side; no bends, no sideways runs) and each unrouted pin's lane is reserved for its net
QFN_FANOUT = {'U601': RP_ZONE}
# AT32 #1's SPI leaves the RP in the opposite order to its own pins: the bus runs straight out past the fan-out comb
# and the cap ring first, so its four crossings happen where vias fit
FANOUT_LEN = {n: 2.65 for n in ('AT1_MISO', 'AT1_CS', 'AT1_SCK', 'AT1_MOSI')}
POWER_ORDER = ['VBUS_PC1', 'VBUS_PC3', 'VBUS_PC2', 'VBUS_PC4', '5V_L', '5V_R',   # into the power path (0.21.0)
               'SW_3V3', 'RP_VREG', '+1V1',
               '+5V', 'VBUS_KB', 'VBUS_MS', 'VBUS_A1', 'VBUS_A2']                 # then out of it
NOROUTE_BODY = {'J101': (0,), 'J201': (0,), 'J301': (0,), 'J401': (0,), 'J1301': (0,), 'J1401': (0,), 'J1501': (0,),
                'J1801': (0,), 'SW601': (0,)}
EP_PADS = {('U601', '81'): 3, ('U801', '37'): 3, ('U901', '37'): 3, ('U1001', '37'): 3}   # n x n via arrays (the TS3USB221s' pads have no net)
# Footprints whose GND pads join their own layer's GND pour instead of taking a via each (0.16.0): the Bluetooth module
# U1701 (on F.Cu since 2026-11-12, on B.Cu before).  Its 22 ground pads (a row of 13 along the antenna end, four
# corners, the 3 x 3 centre grid) lie in its side's GND zone, which the stitching vias round the module tie to In1.Cu;
# a via per pad would put 22 drills under the module, and the row along the antenna end would sit at the antenna
# keep-out's edge.  Its 3V3 pad takes a plane via like any other; the signal pads leave on the module's side (it needs
# no fan-out reservation: 0.8 mm pitch, and every failed 0.16.0 route of its lines failed at the RP2354B's end).
POUR_PADS = {'U1701'}
# parts whose pads need a reserved way out (a straight run plus a via site) before the signals are routed, the same
# as a dense IC's pins: the edge-mounted parts would otherwise have no escape left, and the 0.5 mm-pitch power path
# is closed off by the 0.5-0.6 mm rails around it
PAD_ESCAPE = {
    'edge': ('J101', 'J201', 'J301', 'J401', 'J1301', 'J1401', 'J1501', 'J1801',  # USB-C, USB-A
             'D1601', 'D1602', 'D1603', 'D1604', 'D1605', 'D1606', 'D1607',        # key and status LEDs
             'C1601', 'C1602', 'C1603', 'C1604', 'C1605', 'C1606', 'C1607', 'C1608', 'C1609'),   # their decoupling
    'radial': ('U501', 'U502', 'U503',                                            # power path (TPS2121 is 0.5 mm pitch)
               'U302', 'U303', 'U402', 'U403',                                    # middle ports' TUSB320 / eFuse
               'U1301', 'U1401', 'U1501', 'U1801',                                # port ESDs: their VBUS pad needs the
               #                                                                    via the port rail leaves by
               'U1303', 'U1403', 'U1503', 'U1802',                                # port VBUS switches (EN, FLT, ILIM)
               'R1004', 'R1005', 'R1104', 'R1105'),                                # AT32 CC series resistors: their pads
    #                                                                               sit in the AT32 <-> RP2354B SPI
    #                                                                               corridor, where the SPI closes them in
}
# the hubs' strap / control pins on the north row: their fan-out room is taken by the upstream pair's westward run
# (a hand-planned HS lane that runs right over them).  Reserving their escapes before that pair is routed breaks the
# pair instead, so the table stays empty and those pins keep leaving on F.Cu (dense_fanout still gives them a plan);
# filling it in is only safe together with re-planning UPSTREAM_LANES.
PAD_ESCAPE_PINS = {}
# The three TPS2121s (0.21.0, the mux macro): every used pin but the four divider taps, whose node vias and lines are
# planned (RAIL_LANES_MORE); a radial escape each - four via sites in a row 0.5 mm apart in front of the pins - shut the
# middle two out of their pins on 0.20.0's PC mux.  ST (pin 9) only on U_M, the one whose status is read.
PAD_ESCAPE_PINS.update({'U501': ('1', '2', '7', '8', '10', '11'), 'U502': ('1', '2', '7', '8', '10', '11'),
                        'U503': ('1', '2', '7', '8', '9', '10', '11')})
# pads whose only way out is into their own part: a straight run to a via site inside the part's own pad outline.
# Each entry is (start offset from the pad centre, via offset).  U301.5 (the PWR port's VBUS pad) is in the middle of
# the ESD's bottom row: pads 4 and 6 are 0.35 mm either side (no track fits between them on any layer), south of it the
# SVC pair's two exit stubs converge to 0.3 mm, and east/west are those same pads.  North, in the 0.96 mm slot between
# the ESD's two pad rows, is the only via site - and the GND via of pad 2 wants the same spot (plane_fanout's natural
# "between the pair pins" place).  Measured on rev 9, VBUS_PWR failed at U301.5 in every pass ("no way through at all")
# without it - the trap is pad-level, not the width of the strip, so the 1.5 mm the ESD moved north does not remove it.
# With the escape but VBUS_PWR routed first, VBUS_PC1 lost the strip south of the ESD instead (5 of 9 pads unrouted).
# POWER_ORDER therefore gives VBUS_PC1 its corridor *first*, after which VBUS_PWR leaves the slot on B.Cu, north of
# the ESD, and GND's plane via keeps the west half of the slot (0.65 mm from VBUS_PWR's).
PAD_ESCAPE_INWARD = {('U301', '5'): (0.28, -0.04, 0.40, -0.64),
                     # rev 9, 2026-10-26: the two PC ports' ESDs escape their middle pad the same way - *north* into the
                     # slot between the pad rows - instead of south into the pocket, which is the corridor the pair
                     # needs for its straight run out of pads 4/6 (measured: with the escape south, the bottom run was
                     # 0.76 mm against 1.31 mm above the ESD; the pair's long run was rejected and fell back).
                     ('U101', '5'): (0.28, -0.04, 0.40, -0.64),
                     ('U201', '5'): (0.28, -0.04, 0.40, -0.64),
                     ('U401', '5'): (0.28, -0.04, 0.40, -0.64)}   # 0.21.0: PC4's ESD, the same as PC3's
# pads whose only way out is a via in a pocket that an *earlier* net can close before the pad's own net is routed: the
# same reservation, but the site is outside the pad (south of it), so a straight run plus the via is all this table
# needs.  Both entries were measured on the rev-9 full23 board, where the net failed at that pad in every pass and in
# both retry rounds.
#   U201.5 (VBUS_PC2): the PC2 ESD is the same footprint and rotation as U301, so pad 5 sits in the middle of the
#   south row with the pair's pass-through pads 4/6 (0.35 mm either side) and no room sideways; north, in the slot
#   between the pad rows, sits the GND via of pad 2 (204.80, 112.95) 1.2 mm away and the pair's through links at
#   x 204.05 / 205.95 0.55 mm either side (a 0.6 via needs 0.525), so the slot is not a site.  South, in the pocket
#   between the pair's two 45-degree exit stubs, is one: (205.00, 115.05), 0.601 mm from both stubs (0.226 clear).
#   The twin pad U101.5 gets exactly that via and routes ((115.00, 115.15), 0.601 mm too), but at U201 HUB2_RST's
#   B.Cu run (204.05, 113.95)-(205.40, 115.30) crosses the pocket 0.07 mm from the site - and HUB2_RST reaches
#   U601.44, so it is routed with the RP2354B's nets *before* power.  The soft search in find_blockers cannot take a
#   single step there, so it reported nothing rippable and the net was left unrouted ("in the way" then named only
#   the pair).  Held from the start, the site makes HUB2_RST plan round it (as HUB1_RST already does at U101).
#   R303.2 (VSNS_PWR): the VBUS_PWR -> VSNS_PWR leg of the divider that feeds U601.49.  Its south pad faces the
#   corridor the H0_UP pair closes: the pair's two 45-degree stubs (153.00, 116.412)-(157.44, 121.40) and
#   (153.00, 116.962)-(157.56, 121.10) pass 0.66 mm from the pad centre, and HUB0_RST's B.Cu diagonal
#   (153.95, 115.70)-(144.45, 125.20) sits 0.60 mm below it, so neither a via nor a B.Cu escape fits straight south.
#   The 45-degree step south-east to (154.65, 117.25) does fit: 0.663 mm from the pair's DM stub (0.30 clear) and
#   1.59 mm from HUB0_RST.  The pair is protected and can never be ripped, so the site has to be held before the pair
#   phase; from it the net leaves on In2.Cu - the strip east of the RP2354B is a wall of 0.15 mm fan-out
#   (RP_CC1 at y 135.40, RP_VREG's B.Cu/In2 run to 159.05, RP_XOUT, OT_SEL1), and the RP2354B's own fan-out already
#   keeps a lane out of U601.49 for it.
PAD_ESCAPE_TO = {}      # (0.20.0's R303.2 / VSNS_PWR entry went with the PWR port; R303 is PC3's EN divider now)
# The same reservation for a pad whose way out is a *bend*: the list is the polyline from the pad to the via site.
#   U601.48 (AT2_NRST): R304's two pads sit across the RP2354B's 0.4 mm east row - their bodies span y 136.28-136.92,
#   0.08 mm from pin 48's own centre line at 137.00 - so the net cannot leave straight east.  The staggered fan plans a
#   straight lane plus a 45-degree jog, and between R304's pad edges (136.92) and AT2_IRQ's reserved lane along y 137.40
#   (its via sits at (157.75, 137.90)) that leaves a slot 0.405 mm wide where a 0.15 mm track and two 0.15 mm clearances
#   need 0.45: 0.045 mm short.  So the site search reported "no path" for this pin in every rev-9 run - with 46/47 placed
#   first as well as with the planner's own order - and AT2_NRST was left unrouted ("no way through at all", both retry
#   rounds).  This is the path the rev-9 full24 board's router built for itself when the space was still free: straight
#   out at y 137.00 as far as x 154.95 (where AT2_IRQ's lane turns down), a steep step to y 137.20, under both R304 pads
#   to (156.95, 137.20) and down to a via clear of the GND stub at (157.70, 137.05).  Held from the start, it also keeps
#   the fan-out and the power nets off that slot.
#   Measured cost (rev 9, 2026-10-26): the bent path runs 0.20 mm from AT2_IRQ's lane at 137.40, so pin 47 cannot leave
#   its pad at all - giving AT2_NRST a way out is what leaves AT2_IRQ with none.  Spreading the six pins of that row
#   (44-49) further apart instead does not fit either: two 0.6 mm vias in neighbouring lanes need 0.525 mm of lane pitch
#   and the band between the divider's lane (136.60) and OT_SEL1's (137.80) holds only one; a 0.45 mm fan-out via or a
#   moved R304 would be needed, and both are design changes, not router settings (tools/route.log, fan41-43, net43).
# The same reservation for a pad whose way out is a *bend*: the list is the polyline from the pad to the via site.
#   Empty since R304 moved east (2026-10-26): it held a bent path under R304's pads for U601.48 (AT2_NRST), whose straight
#   lane at y 137.00 those pads blocked (0.08 mm).  With R304 1.4 mm further east its pads start at x 156.52, so pin 48's
#   lane runs straight out and takes its own via, and pin 47 (AT2_IRQ) keeps the lane at 137.90 - the corridor between
#   the divider leg (136.60) and pin 47's row (137.40) is no longer needed for a via.
PAD_ESCAPE_PATH = {
}

# the footprints whose pads get that escape, for rules that need to know whether a *single-ended* pin beside a pair
# really has a via coming out of the same side (fanout(): the room a USB pair needs for the pin between its lines)
PAD_ESCAPE_SET = {ref for refs in PAD_ESCAPE.values() for ref in refs}

# the copper pours write_board() lays: (layer, net)
ZONE_LAYERS = (('F.Cu', 'GND'), ('In1.Cu', 'GND'), ('In2.Cu', '+3V3'), ('B.Cu', 'GND'))

if SPEC:
    # A switch box: none of the KVM's hand-made tables (its parts, nets and lanes) apply.  The spec's own values go in on
    # top of empty ones, and the values derived from them are derived again.
    globals().update(dict(
        POWER_CURRENT={}, RAIL_DROP={}, LIGHT_LOADS={}, DENSE_ICS={}, QFN_INSIDE=(), FANOUT_IC={}, FANOUT_SURFACE=set(),
        FANOUT_SKIP=set(), XTAL_LANES={}, RAIL_LANES={}, RAIL_LANES_MORE=[], RAIL_LANES_LATE=[], POWER_ORDER=[], NOROUTE_BODY={},
        EP_PADS={}, POUR_PADS=set(), PAD_ESCAPE={}, PAD_ESCAPE_PINS={}, PAD_ESCAPE_INWARD={}, PAD_ESCAPE_TO={},
        PAD_ESCAPE_PATH={}, PIN_VIA_FREE={}, QFN_FANOUT={}, FANOUT_LEN={}, PERIMETER_5V=None))
    globals().update(SPEC.get('globals', {}))
    # Inner layers (2026-12-01): SPEC['inner_routing'] = {'In1.Cu' / 'In2.Cu': {'allow': [(x0, y0, x1, y1), ...] or
    # None for the whole board, 'deny': [...]}} names the inner layers that slow signals and power may use, and where
    # (the board's board.py INNER_ROUTING; deny wins).  In1.Cu, the KVM's untouchable GND plane, becomes routing layer 3
    # when named (the live view's In1.Cu switch is layer 3 too); it stays clear under every F.Cu pair line, as In2.Cu
    # does under every B.Cu one (keep_inner_under_lanes)
    INNER_ROUTING = SPEC.get('inner_routing', {})
    IN2_SIGNALS = 'In2.Cu' in INNER_ROUTING
    if 'In1.Cu' in INNER_ROUTING:
        LAYERS = (pcbnew.F_Cu, pcbnew.B_Cu, pcbnew.In2_Cu, pcbnew.In1_Cu)
        NL = len(LAYERS)
        CU = CU + (_CU['In1.Cu'],)
        LAYER_COST = tuple(LAYER_COST) + (LAYER_COST[2],)
    INNER_LAYERS = tuple(L for L, n in ((2, 'In2.Cu'), (3, 'In1.Cu')) if n in INNER_ROUTING)
    # a box's planned copper, laid as fixed copper after the lanes (reserve_xtal_lanes, as the KVM's rail lanes):
    # SPEC['planned_copper'] = [(net, [('seg', (x0, y0, x1, y1, w, L)) / ('via', (x, y)), ...]), ...]
    RAIL_LANES_MORE = list(SPEC.get('planned_copper', []))
    NX = int(round((X1 - X0) / G)) + 1
    NY = int(round((Y1 - Y0) / G)) + 1
    PAIR_O = (PAIR_W + PAIR_S) / 2
    # the fat line claims SPEC['pair_room'] more on each side than the two lines need: that is the spacing a lane keeps
    # from every other copper (CLR + pair_room), the emitted copper is the same
    PAIR_FAT = float(os.environ.get('ROUTE_PAIR_FAT', 2 * PAIR_W + PAIR_S + 2 * SPEC.get('pair_room', 0.0)))
    PAIR_VIA_R = PAIR_VIA_O + VIA_D / 2
    RAIL_LW = {n: tuple(min(rail_width(i, t, drop=RAIL_DROP.get(n)), RAIL_W_MAX) for t in CU)
               for n, i in POWER_CURRENT.items()}
    POWER = {n: lw[0] for n, lw in RAIL_LW.items()}
    PAD_ESCAPE_SET = {ref for refs in PAD_ESCAPE.values() for ref in refs}

if KVM_PLAN:                   # a variant's outline is its own board.py's
    X0, Y0 = _board_mod.X0, _board_mod.Y0
    X1, Y1 = X0 + _board_mod.W, Y0 + _board_mod.H
    NX = int(round((X1 - X0) / G)) + 1
    NY = int(round((Y1 - Y0) / G)) + 1

MM = pcbnew.ToMM
XS = X0 + np.arange(NX) * G
YS = Y0 + np.arange(NY) * G


def gi(v, o):
    return int(round((v - o) / G))


# ── geometry: exact distance from grid points to shapes ───────────────────────
class Shape:
    """kind: 'rect' (cx,cy,hx,hy,ang,corner radius), 'circle' (cx,cy,r), 'seg' (x1,y1,x2,y2,r), 'poly' (pts)."""

    def __init__(self, kind, params, net, layers, smd=False):
        self.kind, self.p, self.net, self.layers, self.smd = kind, params, net, layers, smd

    def bbox(self):
        p = self.p
        if self.kind == 'rect':
            cx, cy, hx, hy, a = p[:5]
            r = math.hypot(hx, hy)
            return cx - r, cy - r, cx + r, cy + r
        if self.kind == 'circle':
            cx, cy, r = p
            return cx - r, cy - r, cx + r, cy + r
        if self.kind == 'poly':
            xs, ys = [q[0] for q in p], [q[1] for q in p]
            return min(xs), min(ys), max(xs), max(ys)
        x1, y1, x2, y2, r = p
        return min(x1, x2) - r, min(y1, y2) - r, max(x1, x2) + r, max(y1, y2) + r

    def window(self, pad=RMAX):
        x0, y0, x1, y1 = self.bbox()
        i0, i1 = max(gi(x0 - pad, X0), 0), min(gi(x1 + pad, X0) + 1, NX)
        j0, j1 = max(gi(y0 - pad, Y0), 0), min(gi(y1 + pad, Y0) + 1, NY)
        return j0, j1, i0, i1

    def dist(self, X, Y):
        p = self.p
        if self.kind == 'rect':
            cx, cy, hx, hy, a = p[:5]
            rr = p[5] if len(p) > 5 else 0.0          # rounded corners (roundrect pads)
            c, s = math.cos(a), math.sin(a)
            u = (X - cx) * c + (Y - cy) * s
            v = -(X - cx) * s + (Y - cy) * c
            return np.maximum(np.hypot(np.maximum(np.abs(u) - (hx - rr), 0), np.maximum(np.abs(v) - (hy - rr), 0)) - rr, 0)
        if self.kind == 'circle':
            cx, cy, r = p
            return np.maximum(np.hypot(X - cx, Y - cy) - r, 0)
        if self.kind == 'poly':
            d = np.full(X.shape, np.inf)
            inside = np.zeros(X.shape, bool)
            n = len(p)
            for k in range(n):
                (x1, y1), (x2, y2) = p[k], p[(k + 1) % n]
                dx, dy = x2 - x1, y2 - y1
                L2 = dx * dx + dy * dy
                t = np.clip(((X - x1) * dx + (Y - y1) * dy) / L2, 0, 1) if L2 else np.zeros_like(X)
                d = np.minimum(d, np.hypot(X - (x1 + t * dx), Y - (y1 + t * dy)))
                cond = ((y1 > Y) != (y2 > Y)) & (X < (x2 - x1) * (Y - y1) / (y2 - y1 + 1e-12) + x1)
                inside ^= cond
            return np.where(inside, 0.0, d)
        x1, y1, x2, y2, r = p
        dx, dy = x2 - x1, y2 - y1
        L2 = dx * dx + dy * dy
        t = np.zeros_like(X) if L2 == 0 else np.clip(((X - x1) * dx + (Y - y1) * dy) / L2, 0, 1)
        return np.maximum(np.hypot(X - (x1 + t * dx), Y - (y1 + t * dy)) - r, 0)


def pad_shapes(pad, net):
    pos = pad.GetPosition()
    cx, cy = MM(pos.x), MM(pos.y)
    sz = pad.GetSize(pcbnew.F_Cu)
    sx, sy = MM(sz.x), MM(sz.y)
    ang = math.radians(pad.GetOrientationDegrees())
    attr = pad.GetAttribute()
    if attr == pcbnew.PAD_ATTRIB_NPTH:
        r = MM(pad.GetDrillSize().x) / 2 + (HOLE_CLR - CLR)
        return [Shape('circle', (cx, cy, r), -1, tuple(range(NL)))]
    layers = tuple(i for i, L in enumerate(LAYERS) if pad.IsOnLayer(L))
    smd = attr == pcbnew.PAD_ATTRIB_SMD
    shp = pad.GetShape(pcbnew.F_Cu)
    if shp == pcbnew.PAD_SHAPE_CUSTOM:
        poly = pad.GetEffectivePolygon(pcbnew.F_Cu, pcbnew.ERROR_INSIDE)
        o = poly.Outline(0)
        pts = [(MM(o.CPoint(k).x), MM(o.CPoint(k).y)) for k in range(o.PointCount())]
        return [Shape('poly', pts, net, layers, smd)]
    if shp == pcbnew.PAD_SHAPE_CIRCLE:
        return [Shape('circle', (cx, cy, sx / 2), net, layers, smd)]
    if shp == pcbnew.PAD_SHAPE_OVAL:
        r = min(sx, sy) / 2
        a = (max(sx, sy) - min(sx, sy)) / 2
        ux, uy = (math.cos(ang), -math.sin(ang)) if sx > sy else (math.sin(ang), math.cos(ang))
        return [Shape('seg', (cx - a * ux, cy - a * uy, cx + a * ux, cy + a * uy, r), net, layers, smd)]
    if abs(ang % (math.pi / 2)) > 1e-3:
        hx, hy = sx / 2, sy / 2
    else:
        hx, hy = (sx / 2, sy / 2)
    rr = 0.0
    if shp == pcbnew.PAD_SHAPE_ROUNDRECT:     # KiCad connects a track only where it ends inside the rounded outline
        rr = min(MM(pad.GetRoundRectCornerRadius(pcbnew.F_Cu)), hx, hy)
    return [Shape('rect', (cx, cy, hx, hy, ang, rr), net, layers, smd)]


# ── distance fields: nearest + second-nearest-other-net distance per layer ───
class Field:
    def __init__(self, nl=None):
        nl = NL if nl is None else nl      # a field of the outer layers only (Board.lanef) holds F.Cu and B.Cu
        self.d1 = np.full((nl, NY, NX), np.inf, np.float32)
        self.n1 = np.full((nl, NY, NX), -9, np.int32)
        self.d2 = np.full((nl, NY, NX), np.inf, np.float32)

    def add(self, sh):
        j0, j1, i0, i1 = sh.window()
        if j0 >= j1 or i0 >= i1:
            return
        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
        d = sh.dist(X, Y).astype(np.float32)
        for L in sh.layers:
            if L >= len(self.d1):
                continue
            d1 = self.d1[L, j0:j1, i0:i1]
            n1 = self.n1[L, j0:j1, i0:i1]
            d2 = self.d2[L, j0:j1, i0:i1]
            same = n1 == sh.net
            np.minimum(d1, np.where(same, d, d1), out=d1)
            other_closer = (~same) & (d < d1)
            d2[...] = np.where(other_closer, d1, np.where((~same) & (d < d2), d, d2))
            d1[...] = np.where(other_closer, d, d1)
            n1[...] = np.where(other_closer, sh.net, n1)

    def foreign(self, net, sl=None):
        if sl is None:
            return np.where(self.n1 == net, self.d2, self.d1)
        n1, d1, d2 = self.n1[:, sl[0], sl[1]], self.d1[:, sl[0], sl[1]], self.d2[:, sl[0], sl[1]]
        return np.where(n1 == net, d2, d1)


class MinField:
    """Plain nearest distance (no net logic): SMD pads, drills."""

    def __init__(self):
        self.d = np.full((NY, NX), np.inf, np.float32)

    def add(self, sh):
        j0, j1, i0, i1 = sh.window()
        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
        np.minimum(self.d[j0:j1, i0:i1], sh.dist(X, Y).astype(np.float32), out=self.d[j0:j1, i0:i1])


# ── board model ───────────────────────────────────────────────────────────────
class Board:
    def __init__(self, board, pair_nets):
        self.board = board
        self.netcode = {}
        self.pair_of = {}
        for p, n in pair_nets:            # both lines of a pair share one code: the fat centre line
            c = self.code(p)
            self.netcode[n] = c
            self.pair_of[p] = self.pair_of[n] = (p, n)
        self.pads = {}            # net -> list of (ref.pad, [Shape])
        self.padobj = {}
        self.static = Field()
        self.smd = MinField()
        self.drill_static = MinField()
        for fp in board.GetFootprints():
            for pad in fp.Pads():
                name = pad.GetNetname()
                net = self.code(name) if name else -2
                shapes = pad_shapes(pad, net)
                for sh in shapes:
                    self.static.add(sh)
                    if sh.smd:
                        self.smd.add(sh)
                if pad.GetAttribute() in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH):
                    p = pad.GetPosition()
                    self.drill_static.add(Shape('circle', (MM(p.x), MM(p.y), MM(pad.GetDrillSize().x) / 2), -1, (0,)))
                key = f'{fp.GetReference()}.{pad.GetNumber()}'
                self.padobj.setdefault(key, []).append((pad, shapes))
                if name and not name.startswith('unconnected'):
                    self.pads.setdefault(name, []).append((key, shapes))
        # plane nets' through-hole pads: legal_via keeps plane vias out of their thermal relief
        self.tht_pads = {n: [s[0] for _, s in lst if len(s[0].layers) > 1] for n, lst in self.pads.items() if n in PLANES}
        # ... and every other net keeps out of the ring the outer GND pours need round them (THT_SPOKE_ROOM): KiCad wants
        # two of a pad's thermal spokes to reach the pour (the project's min_resolved_spokes), and a track that runs
        # closer than gap + fill + zone clearance cuts them off.  Measured on 0.15.0's first full run: +5V and VBUS_PWR
        # on B.Cu either side of J301's south-west shield pad left it one spoke, into a 3.4 mm2 island - DRC
        # starved_thermal, the run's only violation.  The grown pad goes into the static field as GND copper, so GND's
        # own copper ignores it and every other net's tracks and vias keep CLR from it.
        # every routing layer with a GND pour (a box pours GND on In1.Cu and In2.Cu too, and routes on them: a track on
        # In2.Cu left J801's shield pad one spoke, 2026-12-02); the KVM's is F.Cu / B.Cu
        _li = {'F.Cu': 0, 'B.Cu': 1, 'In2.Cu': 2, 'In1.Cu': 3}
        spoke_layers = sorted({_li[ln] for ln, net in ZONE_LAYERS if net == 'GND' and _li.get(ln, NL) < NL} | {0, 1})
        for sh in self.tht_pads.get('GND', []):
            g, p = THT_SPOKE_ROOM, sh.p
            q = {'circle': lambda: (p[0], p[1], p[2] + g), 'seg': lambda: (*p[:4], p[4] + g),
                 'rect': lambda: (p[0], p[1], p[2] + g, p[3] + g, p[4], (p[5] if len(p) > 5 else 0.0) + g)}.get(sh.kind)
            if q is not None:
                self.static.add(Shape(sh.kind, q(), sh.net, tuple(L for L in spoke_layers if L in sh.layers)))
        X, Y = np.meshgrid(XS, YS)
        self.edge = np.minimum.reduce([X - X0, X1 - X, Y - Y0, Y1 - Y]).astype(np.float32)
        outl = pcbnew.SHAPE_POLY_SET()
        board.GetBoardPolygonOutlines(outl, True)
        for k in range(outl.OutlineCount()):          # cut-outs inside the board (key LED window)
            for h in range(outl.HoleCount(k)):
                ho = outl.Hole(k, h)
                cut = Shape('poly', [(MM(ho.CPoint(q).x), MM(ho.CPoint(q).y)) for q in range(ho.PointCount())], -1, (0,))
                j0, j1, i0, i1 = cut.window(pad=2.0)
                np.minimum(self.edge[j0:j1, i0:i1], cut.dist(X[j0:j1, i0:i1], Y[j0:j1, i0:i1]).astype(np.float32),
                           out=self.edge[j0:j1, i0:i1])
        # rule areas (touch electrode, logos, the Bluetooth module's antenna): per-layer track keep-out, via keep-out.
        # The grids hold copper *centres*, and KiCad tests the copper itself, so the area grows by the via radius and
        # by a signal track's half width (0.16.0's first full run put two vias 0.15 mm outside the logo's no-via area,
        # their pads 0.15 mm inside it: DRC items_not_allowed).  Footprint rule areas and board-level ones alike.
        self.keep_trk = np.zeros((NL, NY, NX), bool)
        self.keep_via = np.zeros((NY, NX), bool)
        for z in [z for fp in board.GetFootprints() for z in fp.Zones()] + list(board.Zones()):
            if not z.GetIsRuleArea():
                continue
            o = z.Outline().Outline(0)
            pts = [(MM(o.CPoint(k).x), MM(o.CPoint(k).y)) for k in range(o.PointCount())]
            dist = Shape('poly', pts, -1, (0,)).dist(X, Y)
            if z.GetDoNotAllowVias():
                self.keep_via |= dist <= VIA_D / 2 + EPS
            if z.GetDoNotAllowTracks():
                for L, lyr in enumerate(LAYERS):
                    if z.IsOnLayer(lyr):
                        self.keep_trk[L] |= dist <= W_SIG / 2 + EPS
        # the 5 V band (PERIMETER_5V): no signal track on In2.Cu and no foreign via anywhere in the band - the 5 V
        # band stays intact (only the 5 V net's own vias land there; see legal_via).  Signals on In2.Cu may not cross it.
        # (2026-12-08: the polygon of band_geometry() - round the holes, with the spine (2026-12-09) - instead of three
        # rectangles; self.band / self.band_piece are what perimeter_fanout() and terminals() read)
        self.band, self.band_piece, self.band_d = None, {}, None
        if PERIMETER_5V and band_geometry(board) is not None:
            masks = band_masks()
            self.band = masks.pop('band')
            self.band_piece = masks
            # with a halo: a foreign via's *copper* (and the 5 V zone's 0.2 mm clearance round it) stays off the band, not
            # just its centre - GND vias centred on the band's edge (H1_XI's crystal via at x 100.85, the old finger's side,
            # the top strip's outer edge) notched the 5 V copper (2026-12-08, the user)
            out_d = ndimage.distance_transform_edt(~self.band) * G
            self.keep_via |= out_d <= VIA_D / 2 + BAND_CLR + EPS
            # ... and a 3V3 rim along it (BAND_RIM): no In2.Cu signal track within that of the band, so the plane keeps a
            # continuous strip along both sides of the spine and the strips.  Without it the RP2354B's In2.Cu tracks
            # ran down beside the spine and cut the 3V3 between its east fan-out and the spine into pockets: C608 /
            # C609's plane vias were islands in spine runs 7 and 8 (2026-12-09, DRC unconnected).  In2.Cu signals
            # cannot cross the band anyway, so the rim only keeps them from hugging it.
            self.keep_trk[2] |= out_d <= W_SIG / 2 + BAND_CLR + BAND_RIM + EPS
            self.band_d = out_d                      # NetRouter: the USB pairs' B.Cu keep-out over the band
        self.noroute = np.zeros((NL, NY, NX), bool)
        # GND vias may stand under a USB-A body (0.19.0): the port's status LED sits on the bottom right under it, and its
        # GND pad and its cap's had no via spot at all - the router counted on the B.Cu pour, which the LED chain's
        # +5V track cut into islands (two floating port LEDs in the fifth full run, DRC "missing connection").  A tented
        # GND via under the connector's GND shell is harmless; tracks and other nets' vias stay out as before.
        self.usba_body = np.zeros((NY, NX), bool)
        # ... and the inside of a fine-pitch QFN (the band between its pin ring and its exposed pad) separately: no
        # F.Cu *track* may run there, but a via may - that is where a bottom-side decoupling cap's supply via belongs,
        # 0.5-1.0 mm from the cap's pad, so its loop stays inside the package (rev 9, 2026-10-26)
        self.qfn_inside = np.zeros((NY, NX), bool)
        inside_any_pad = np.zeros((NY, NX), bool)
        for shapes in [s for _, s in sum(self.pads.values(), [])]:
            for (L, j, i) in pad_cells(shapes):
                inside_any_pad[j, i] = True
        for fp in board.GetFootprints():
            ref = fp.GetReference()
            if ref not in NOROUTE_BODY:
                continue
            bb = fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
            x0, x1 = MM(bb.GetLeft()) + 0.4, MM(bb.GetRight()) - 0.4
            y0, y1 = MM(bb.GetTop()) + 0.4, MM(bb.GetBottom()) - 0.4
            if fp.GetFPID().GetLibItemName().wx_str().startswith('USB_A_'):
                y0 = MM(fp.GetPosition().y) + 1.2
            elif fp.GetFPID().GetLibItemName().wx_str().startswith('USB_C_'):
                # body behind the pad row only: the pads must stay reachable from the board side
                row = [MM(p.GetBoundingBox().GetBottom()) for p in fp.Pads() if p.GetAttribute() == pcbnew.PAD_ATTRIB_SMD]
                y1 = min(y1, max(row))
            box = (X >= x0) & (X <= x1) & (Y >= y0) & (Y <= y1) & ~inside_any_pad
            for L in NOROUTE_BODY[ref]:
                self.noroute[L] |= box
            if fp.GetFPID().GetLibItemName().wx_str().startswith('USB_A_'):
                self.usba_body |= box
        self.escape_axis = np.zeros((NY, NX), np.uint8)   # 1 vertical-only, 2 horizontal-only F.Cu moves (escape zones)
        # fine-pitch QFNs: no F.Cu inside the pin ring (between the pins and the exposed pad), no vias just outside it,
        # and radial-only F.Cu moves in the escape zone in front of each side, so every pin keeps a straight way out
        for fp in board.GetFootprints():
            ref = fp.GetReference()
            if ref not in QFN_INSIDE and ref not in PIN_VIA_FREE:
                continue
            c = fp.GetPosition()
            cx, cy = MM(c.x), MM(c.y)
            pins = [p for p in fp.Pads() if p.GetNumber().isdigit() and (ref, p.GetNumber()) not in EP_PADS]  # no paste sub-pads
            bbs = [p.GetBoundingBox() for p in pins]
            sides = {'l': [], 'r': [], 't': [], 'b': []}
            for p, bb in zip(pins, bbs):
                dx, dy = MM(p.GetPosition().x) - cx, MM(p.GetPosition().y) - cy
                if abs(dx) > abs(dy):
                    sides['l' if dx < 0 else 'r'].append(MM(bb.GetRight()) if dx < 0 else MM(bb.GetLeft()))
                else:
                    sides['t' if dy < 0 else 'b'].append(MM(bb.GetBottom()) if dy < 0 else MM(bb.GetTop()))
            if ref in QFN_INSIDE and all(sides.values()):
                ix0, ix1, iy0, iy1 = max(sides['l']), min(sides['r']), max(sides['t']), min(sides['b'])
                interior = (X > ix0) & (X < ix1) & (Y > iy0) & (Y < iy1) & ~inside_any_pad
                self.noroute[0] |= interior
                self.qfn_inside |= interior          # tracks: no; vias: yes (see legal_via)
            if ref in QFN_FANOUT:
                for side, axis in (('l', 2), ('r', 2), ('t', 1), ('b', 1)):
                    z = QFN_FANOUT[ref][side]
                    sel = [bb for p, bb in zip(pins, bbs) if
                           (('l' if MM(p.GetPosition().x) < cx else 'r') if abs(MM(p.GetPosition().x) - cx) >
                            abs(MM(p.GetPosition().y) - cy) else ('t' if MM(p.GetPosition().y) < cy else 'b')) == side]
                    lo = [MM(bb.GetLeft()) for bb in sel] if axis == 1 else [MM(bb.GetTop()) for bb in sel]
                    hi = [MM(bb.GetRight()) for bb in sel] if axis == 1 else [MM(bb.GetBottom()) for bb in sel]
                    if side == 'l':
                        t = min(MM(bb.GetLeft()) for bb in sel)
                        m = (X >= t - z) & (X <= t) & (Y >= min(lo)) & (Y <= max(hi))
                    elif side == 'r':
                        t = max(MM(bb.GetRight()) for bb in sel)
                        m = (X >= t) & (X <= t + z) & (Y >= min(lo)) & (Y <= max(hi))
                    elif side == 't':
                        t = min(MM(bb.GetTop()) for bb in sel)
                        m = (Y >= t - z) & (Y <= t) & (X >= min(lo)) & (X <= max(hi))
                    else:
                        t = max(MM(bb.GetBottom()) for bb in sel)
                        m = (Y >= t) & (Y <= t + z) & (X >= min(lo)) & (X <= max(hi))
                    self.escape_axis[m] = axis
            if ref in PIN_VIA_FREE:
                m = PIN_VIA_FREE[ref]
                m = m if isinstance(m, dict) else {k: m for k in 'lrtb'}
                ox0, oy0 = min(MM(bb.GetLeft()) for bb in bbs) - m['l'], min(MM(bb.GetTop()) for bb in bbs) - m['t']
                ox1, oy1 = max(MM(bb.GetRight()) for bb in bbs) + m['r'], max(MM(bb.GetBottom()) for bb in bbs) + m['b']
                # the whole footprint stays via-free for *everything except* the bottom-side decoupling caps' own
                # plane vias: those are let in by legal_via(qfn_ok=True) on the qfn_inside cells (rev 9).  Keeping the
                # ring closed for pairs and single-net tracks is what protects the chip's fan-out - measured: with the
                # interior open, pairs dropped layer changes in there and 4 RP pins and 5 AT32 pins lost their sites.
                self.keep_via |= (X >= ox0) & (X <= ox1) & (Y >= oy0) & (Y <= oy1)
        self.fixed = []
        self.tracks = []
        self.reserved = []        # virtual copper: pair escape corridors, never written to the board
        self.escape = {}          # net -> its pins' escape reservations (dense ICs), active while the net is unrouted
        self.escape_on = set()
        self.changes = []         # bounding box of every copper item added or removed, in order
        # crystals: their courtyards, kept clear of other nets' copper by the crystal guard (xtal_field)
        self.xtal_court = []
        self.xtal_zone = np.zeros((NY, NX), bool)    # round the crystals' chips: no guard on crystal lines
        for fp in board.GetFootprints():
            if fp.GetReference().startswith('U') and any(re.match(XTAL_NETS, p.GetNetname()) for p in fp.Pads()):
                bb = fp.GetCourtyard(pcbnew.B_CrtYd if fp.IsFlipped() else pcbnew.F_CrtYd).BBox()
                self.xtal_zone |= ((X >= MM(bb.GetLeft()) - XTAL_PIN_ZONE) & (X <= MM(bb.GetRight()) + XTAL_PIN_ZONE)
                                   & (Y >= MM(bb.GetTop()) - XTAL_PIN_ZONE) & (Y <= MM(bb.GetBottom()) + XTAL_PIN_ZONE))
            if re.match(r'Y\d', fp.GetReference()):
                bb = fp.GetCourtyard(pcbnew.B_CrtYd if fp.IsFlipped() else pcbnew.F_CrtYd).BBox()
                self.xtal_court.append((MM(bb.GetLeft()), MM(bb.GetTop()), MM(bb.GetRight()), MM(bb.GetBottom()),
                                        1 if fp.IsFlipped() else 0))
        self.xtal_field()
        self.hs_field(board)
        # wide power nets keep out of the fine-pitch ICs' escape areas unless they have a pin there
        areas = []
        for fp in board.GetFootprints():
            if fp.GetReference() in DENSE_ICS:
                m, bb = DENSE_ICS[fp.GetReference()], fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
                areas.append((MM(bb.GetLeft()) - m, MM(bb.GetTop()) - m, MM(bb.GetRight()) + m, MM(bb.GetBottom()) + m))
        self.power_keep = {}             # net -> areas it may not enter
        for net, w in POWER.items():
            if w >= 0.4 and net in self.pads:
                ctr = [((s[0].bbox()[0] + s[0].bbox()[2]) / 2, (s[0].bbox()[1] + s[0].bbox()[3]) / 2) for _, s in self.pads[net]]
                self.power_keep[net] = [a for a in areas if not any(a[0] <= x <= a[2] and a[1] <= y <= a[3] for x, y in ctr)]
        # a pad that escapes into its own part (PAD_ESCAPE_INWARD: the port ESDs' VBUS pads, via in the slot between the
        # pad rows) has that one way out, and its rail leaves that via on B.Cu or In2.Cu right under the part - so the
        # part belongs to its own nets on every layer: no net without a pad on it crosses it (power_keep is every
        # net's keep-out list, rails' and signals').  Measured, rev 12, with the rails sized for In2.Cu's 0.5 oz (VBUS
        # 1.15 mm there, so the via's In2.Cu exit is too narrow): VBUS_PC1, then HUB0_RST took B.Cu under U301 and
        # VBUS_PWR could not leave U301.5 ("no way through at all"), three runs out of three
        for ref, pad in PAD_ESCAPE_INWARD:
            fp = board.FindFootprintByReference(ref)
            own = {p.GetNetname() for p in fp.Pads()}
            bb = fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
            box = (MM(bb.GetLeft()), MM(bb.GetTop()), MM(bb.GetRight()), MM(bb.GetBottom()))
            for net in self.pads:
                if net not in own and net not in PLANES:
                    self.power_keep.setdefault(net, []).append(box)
        # each dense chip's fan-out band: the ring its staggered via fan-out lives in (the courtyard plus the deepest
        # via row).  A net that has no pin on that chip pays FAN_COST per step there and may not drop a via, so a
        # lane crossing a chip it has nothing to do with cannot take the room the chip's fan-out vias need.  The
        # chip's own area (inside the courtyard) stays open, so routing *under* it is still possible.
        self.fan_keep = {}               # net -> [(band box, courtyard box)]
        for fp in board.GetFootprints():
            ref = fp.GetReference()
            if ref not in FANOUT_IC:
                continue
            m = max(FANOUT_IC[ref]['max'].values()) + 0.35
            bb = fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
            court = (MM(bb.GetLeft()), MM(bb.GetTop()), MM(bb.GetRight()), MM(bb.GetBottom()))
            band = (court[0] - m, court[1] - m, court[2] + m, court[3] + m)
            for net, lst in self.pads.items():
                # the pad keys are 'REF.PIN': compare the part.  Comparing the whole key never matched, so every net
                # paid FAN_COST in its *own* chips' bands too - measured on the rev-9 pair stage: AT2_CS
                # (U601.56 -> U1101.14) found no path at all with both its chips' bands on, and routed at once
                # (718 cells) with either one lifted, i.e. a net could not reach its own reserved fan-out vias.
                if ref not in {r.split('.')[0] for r, _ in lst}:
                    self.fan_keep.setdefault(net, []).append((band, court))
        self.rebuild()

    def code(self, name):
        if name not in self.netcode:
            self.netcode[name] = len(set(self.netcode.values())) + 1000
        return self.netcode[name]

    def rebuild(self):
        # built aside and swapped in whole: planner threads may be reading the old fields meanwhile
        dyn, drill = Field(), MinField()
        lanef, apf = (Field(2), MinField()) if lane_rules() else (None, None)
        drill.d[...] = self.drill_static.d
        for name, kind, data in self.tracks + self.reserved + self.escape_items():
            self._add_dyn(name, kind, data, dyn, drill, lanef, apf)
        self.dyn, self.drill = dyn, drill
        self.lanef, self.apf = lanef, apf
        self.xtal_field()
        if WATCH_NETS:
            watch_copper(self)

    def xtal_field(self):
        """The crystal guard's distance, per routing layer: from a crystal line's copper, or from a crystal's
        courtyard plus XTAL_GUARD.  A guarded net's track centre needs XTAL_GUARD + half its width (so none of its
        copper comes within XTAL_GUARD of a crystal line or enters a courtyard), its via XTAL_GUARD + the via radius
        on every layer.  Exact out to XTAL_REACH, the most any of those tests asks.  Built aside and swapped in."""
        d = np.full((NL, NY, NX), np.inf, np.float32)
        for x0, y0, x1, y1, L in self.xtal_court:
            sh = Shape('rect', ((x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2, (y1 - y0) / 2, 0.0), -1, (L,))
            self._xtal_add(sh, XTAL_GUARD, d)
        for name, kind, data in self.tracks:
            if re.match(XTAL_NETS, name):
                self._xtal_add(self._xtal_shape(kind, data), 0.0, d, zone=True)
        self.xtal_d = d

    def hs_field(self, board):
        """The key-hole keep-out's distance (HS_HOLE_PARTS, hs_guarded): from the edge of the parts' drilled holes and
        of their own Edge.Cuts cut-outs (the LED's window, as its bounding box), the same on every layer.  A USB line's
        centre needs HS_HOLE_KEEP + half its width, its via HS_HOLE_KEEP + the via radius.  Exact out to HS_REACH."""
        d = np.full((NY, NX), np.inf, np.float32)
        parts = SPEC.get('hs_hole_parts', ()) if SPEC else HS_HOLE_PARTS
        shapes = []
        for ref in parts:
            fp = board.FindFootprintByReference(ref)
            if fp is None:
                continue
            for pad in fp.Pads():
                if pad.GetAttribute() in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH):
                    p, dr = pad.GetPosition(), pad.GetDrillSize()
                    shapes.append(Shape('circle', (MM(p.x), MM(p.y), MM(max(dr.x, dr.y)) / 2), -1, (0,)))
            cuts = [it.GetBoundingBox() for it in fp.GraphicalItems() if it.GetLayer() == pcbnew.Edge_Cuts]
            if cuts:
                x0, y0 = min(MM(b.GetLeft()) for b in cuts), min(MM(b.GetTop()) for b in cuts)
                x1, y1 = max(MM(b.GetRight()) for b in cuts), max(MM(b.GetBottom()) for b in cuts)
                shapes.append(Shape('rect', ((x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2, (y1 - y0) / 2, 0.0), -1, (0,)))
        for sh in shapes:
            j0, j1, i0, i1 = sh.window(pad=HS_REACH)
            j0, j1, i0, i1 = max(j0, 0), min(j1, NY), max(i0, 0), min(i1, NX)
            if j0 < j1 and i0 < i1:
                X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                np.minimum(d[j0:j1, i0:i1], sh.dist(X, Y).astype(np.float32), out=d[j0:j1, i0:i1])
        self.hs_d = d
        self.hs_shapes = len(shapes)

    @staticmethod
    def _xtal_shape(kind, data):
        if kind == 'via':
            return Shape('circle', (data[0], data[1], VIA_D / 2), -1, tuple(range(NL)))
        x1, y1, x2, y2, w, L = data
        return Shape('seg', (x1, y1, x2, y2, w / 2), -1, (int(L),))

    def _xtal_add(self, sh, off, d=None, zone=False):
        """zone: a crystal line, whose guard stops XTAL_PIN_ZONE short of its chip."""
        d = self.xtal_d if d is None else d
        j0, j1, i0, i1 = sh.window(pad=XTAL_REACH)
        if j0 < j1 and i0 < i1:
            X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
            v = sh.dist(X, Y).astype(np.float32) + off
            if zone:
                v[self.xtal_zone[j0:j1, i0:i1]] = np.inf
            for L in sh.layers:
                np.minimum(d[L, j0:j1, i0:i1], v, out=d[L, j0:j1, i0:i1])

    def escape_items(self):
        return [(n, k, d) for n in sorted(self.escape_on) for k, d in self.escape[n]]

    def release_escape(self, names):
        """A net is routed: its pins' escape reservations go (it no longer needs them, others may use the space)."""
        names = [n for n in names if n in self.escape_on]
        if names:
            for n in names:
                self.escape_on.discard(n)
                self.changes += [item_box(k, d) for k, d in self.escape[n]]
            self.rebuild()

    def restore_escape(self, names):
        names = [n for n in names if n in self.escape and n not in self.escape_on]
        if names:
            for n in names:
                self.escape_on.add(n)
                self.changes += [item_box(k, d) for k, d in self.escape[n]]
            self.rebuild()

    def reserve(self, name, data):
        self.reserved.append((name, 'seg', tuple(data)))
        self._add_dyn(name, 'seg', tuple(data))

    def clear_reserved(self):
        self.reserved = []
        self.rebuild()

    def unreserve(self, names):
        """Drop these nets' reservations (a pair routed already needs no escape corridor any more)."""
        names = set(names)
        if any(n in names for n, _, _ in self.reserved):
            self.changes += [item_box(k, d) for n, k, d in self.reserved if n in names]
            self.reserved = [r for r in self.reserved if r[0] not in names]
            self.rebuild()

    def _add_dyn(self, name, kind, data, dyn=None, drill=None, lanef=None, apf=None):
        dyn, drill = dyn or self.dyn, drill or self.drill
        lanef, apf = lanef or getattr(self, 'lanef', None), apf or getattr(self, 'apf', None)
        net = self.code(name)
        lk = lane_key(name) if lanef is not None else None
        if kind == 'seg':
            x1, y1, x2, y2, w, L = data
            sh = Shape('seg', (x1, y1, x2, y2, w / 2), net, (int(L),))
            dyn.add(sh)
            if lk:
                lanef.add(Shape('seg', (x1, y1, x2, y2, w / 2), self.code(f'lane {lk}'), (int(L),)))
        else:
            x, y = data
            dyn.add(Shape('circle', (x, y, VIA_D / 2), net, tuple(range(NL))))
            drill.add(Shape('circle', (x, y, VIA_DRILL / 2), -1, (0,)))
            if lk:
                lanef.add(Shape('circle', (x, y, VIA_D / 2), self.code(f'lane {lk}'), (0, 1)))
            elif apf is not None and name not in ('GND',) and not name.startswith('__'):
                apf.add(Shape('circle', (x, y, VIA_D / 2 + PLANE_CLR), -1, (0,)))

    def add_track(self, name, kind, data, fixed=False):
        item = (name, kind, tuple(data))
        self.tracks.append(item)
        if fixed:
            self.fixed.append(item)
        if getattr(self, 'attempt_log', None) is not None and not name.startswith('__'):
            self.attempt_log.append(item)      # what a pair attempt drew, for the live view's ghost of a failure
        self._add_dyn(name, kind, item[2])
        if re.match(XTAL_NETS, name):
            self._xtal_add(self._xtal_shape(kind, item[2]), 0.0, zone=True)
        self.changes.append(item_box(kind, item[2]))

    def rip(self, names):
        names = set(names)
        for n in list(names):
            if n in self.pair_of:
                names |= set(self.pair_of[n])
        gone = [t for t in self.tracks if t[0] in names and t not in self.fixed]
        self.tracks = [t for t in self.tracks if t[0] not in names or t in self.fixed]
        self.changes += [item_box(k, d) for _, k, d in gone]
        for n in names:                   # unrouted again: its pins' escapes are reserved again
            if n in self.escape and n not in self.escape_on:
                self.escape_on.add(n)
                self.changes += [item_box(k, d) for k, d in self.escape[n]]
        self.rebuild()

    def snapshot(self):
        """The routed state, for restore(): a clean-up pass that rips and re-routes (the In2 repair, the last resort)
        has no rollback of its own - its rip-ups can strand a net that was fine before."""
        return list(self.tracks), set(self.escape_on), self.keep_trk.copy(), list(self.fixed)

    def restore(self, snap):
        tracks, esc, keep, fixed = snap
        self.changes += [item_box(k, d) for _, k, d in set(self.tracks) ^ set(tracks)]
        self.changes += [item_box(k, d) for n in esc ^ self.escape_on for k, d in self.escape[n]]
        self.tracks, self.escape_on, self.fixed = list(tracks), set(esc), list(fixed)
        self.keep_trk[...] = keep
        self.rebuild()

    def foreign(self, name, sl=None):
        net = self.code(name)
        return np.minimum(self.static.foreign(net, sl), self.dyn.foreign(net, sl))

    def lift_plane(self, hits, reach):
        """Remove the (non-fixed) plane fan-out copper within reach of the hit cells; the pads it served get a new
        via at the end (plane_open_pads). Returns the number of items removed."""
        gone = set()
        for k, (nm, kind, d) in enumerate(self.tracks):
            if nm not in PLANES or (nm, kind, d) in self.fixed:
                continue
            for pn, L, j, i in hits:
                if pn != nm:
                    continue
                x, y = X0 + i * G, Y0 + j * G
                if kind == 'via':
                    near = math.hypot(d[0] - x, d[1] - y) <= reach + VIA_D / 2
                else:
                    near = int(d[5]) == L and _on_seg(x, y, d, tol=reach + d[4] / 2)[0]
                if near:
                    gone.add(k)
                    break
        if gone:
            self.changes += [item_box(self.tracks[k][1], self.tracks[k][2]) for k in gone]
            self.tracks = [t for k, t in enumerate(self.tracks) if k not in gone]
            self.rebuild()
        return len(gone)

    def keep_in2_under_pairs(self):
        """No In2.Cu tracks under (and IN2_REF_KEEP beside) a B.Cu high-speed pair line: In2 is that line's reference.
        Hub-0's full-speed (12 Mbit/s) pairs may be crossed underneath."""
        for name, kind, d in self.tracks:
            if kind != 'seg' or name not in self.pair_of or int(d[5]) != 1 or name.startswith('H0_'):
                continue
            sh = Shape('seg', (d[0], d[1], d[2], d[3], IN2_REF_KEEP), -1, (2,))
            j0, j1, i0, i1 = sh.window(pad=0.0)
            X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
            self.keep_trk[2, j0:j1, i0:i1] |= sh.dist(X, Y) <= 0


def item_box(kind, d):
    """Area whose distance fields a track / via changes (its copper plus the exact-field radius)."""
    if kind == 'via':
        r = VIA_D / 2 + RMAX + G
        return d[0] - r, d[1] - r, d[0] + r, d[1] + r
    r = d[4] / 2 + RMAX + G
    return min(d[0], d[2]) - r, min(d[1], d[3]) - r, max(d[0], d[2]) + r, max(d[1], d[3]) + r


def pad_cells(shapes, layers=None):
    """Grid cells whose centre lies inside the pad copper."""
    cells = set()
    for sh in shapes:
        if sh.net < 0:
            continue
        j0, j1, i0, i1 = sh.window(pad=0.0)
        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
        inside = sh.dist(X, Y) <= 1e-6
        for L in sh.layers:
            if layers is None or L in layers:
                for jj, ii in zip(*np.nonzero(inside)):
                    cells.add((L, j0 + jj, i0 + ii))
    return cells


# ── A* router (windowed) ──────────────────────────────────────────────────────
NO_IN2 = r'(.*_D[PM](_PIN)?)$'   # USB stays on the outer layers; SPI lines may cross on In2 (under In1 GND)
# other nets kept off In2.Cu (layers_of; NO_IN2 itself also names the USB nets for the USB phase's check, so not there).
# Tried 2026-12-10 with +1V1 (its 1.39 mm In2.Cu rail under the RP2354B cuts the 3V3 plane into pockets its +3V3 vias
# land in - run 16): the plane came out whole, but each of three runs left 2-3 signal nets unrouted; empty again
OUTER_ONLY = set()
XTAL_NETS = r'(.*_X(I|O|IN|OUT|O_R)|XI|XO)$'    # crystal lines (RP_XO_R: between the RP2354B's 1 kOhm and its crystal; XI / XO: the boxes' plain names)
# A crystal line stays on F.Cu / B.Cu and changes layer only if F.Cu has no way at all (XTAL_VIA_COST); every other
# net keeps its copper out of a crystal's courtyard and XTAL_GUARD (edge to edge) off a crystal line (Board.xtal_field).
# Rev 12, from tools/xtal_report.py on rev 11: the RP2354B's XIN ran 32.6 mm with 3 vias through In2.Cu and B.Cu,
# OT_SEL0 crossed its crystal and the SWD clock ran 0.27 mm beside it for 4 mm.
XTAL_GUARD = 0.5
# within this of a crystal's chip (beyond its courtyard) the guard round crystal lines is off: the chip's other pins sit
# 0.4-0.5 mm from its crystal pins and must escape past them (measured, rev 12's first crystal run: the hubs' PLLFILT,
# the RP2354B's SWCLK and MS_FLT, AT1_CC1 walled in), and the RP2354B's series R sits there too
XTAL_PIN_ZONE = 3.5
# 0.16.0: 2.5 -> 3.5, so the zone covers a dense fan-out's deepest via row (FANOUT_IC: the RP2354B's south side plans
# vias 3.3 mm below its pad tips, plus the via's radius).  With the Bluetooth module's UART on pins 36/37 the plan put
# RP_SWDIO's site there, 0.53 mm from RP_XO_R's way south past R602, and the guard vetoed it: RP_SWDIO unrouted.
# grid steps: a via costs a crystal line 5 mm of detour.  At 20 mm AT2_XO took a 16.9 mm F.Cu detour instead of a
# 5.3 mm line with two vias - more track (and pickup) than the vias' ~0.4 pF are worth
XTAL_VIA_COST = 100.0
XTAL_REACH = XTAL_GUARD + max(RAIL_W_MAX / 2, PAIR_VIA_R, VIA_D / 2) + G     # how far the guard's field must be exact


def layers_of(B, name):
    """Routing layers a net may use: pairs, planes, USB, SPI and crystal lines stay on F.Cu / B.Cu.  A box uses the
    inner layers its spec names (INNER_LAYERS: In2.Cu = 2, In1.Cu = 3)."""
    inner = INNER_LAYERS if SPEC else ((2,) if IN2_SIGNALS else ())
    if (not inner or name in PLANES or name in B.pair_of or name in OUTER_ONLY or re.match(NO_IN2, name)
            or re.match(XTAL_NETS, name)):
        return (0, 1)
    return (0, 1) + tuple(inner)


def xtal_guarded(name):
    """Nets the crystal guard applies to: all but the crystal lines themselves and the planes (their pads and
    fan-out sit at the crystal by design)."""
    return name not in PLANES and not re.match(XTAL_NETS, name)


# The key's holes (0.21.0, the user: "keep out all high speed lanes from the key holes with some distance factor"): no
# USB line comes within HS_HOLE_KEEP (edge to edge, its tracks and its vias) of a hole of the parts in HS_HOLE_PARTS -
# the key switch's five NPTH holes (centre post, two pegs, the hot-swap socket's two pin holes) and the LED's window
# (D1601's Edge.Cuts cut-out).  Every other net keeps the plain HOLE_CLR / EDGE_CLR.  Before this, only the lanes kept the
# pairs off the key, and a pair whose lane failed fell back to a lane-free search that ran H1_A2 0.23 mm past the centre
# hole; and H0_KB's 0.20.0 lane threaded the gap between the centre hole and the pin holes.  Enforced where the crystal
# guard is (Board.hs_d): the search's free cells and via sites (NetRouter), items_legal() and legal_via().
HS_NETS = r'.*_D[PM](_PIN)?$'
BAND_PAIR_KEEP = 0.3   # mm: a USB line on B.Cu keeps this far off the 5 V band's gap (NetRouter), beyond BAND_CLR
# the high-speed (480 Mb/s) USB lines (design.md section 2): PC1 / PC2 to Hub-1 / Hub-2, every Hub-1 / Hub-2 link (their
# AT32F405s on OTGHS1 too) and the front ports' own lines.  The rest are full speed (12 Mb/s): Hub-0's tree (its
# upstream is the RP2354B), the RP2354B's own, SVC, AT2_FS and PC3 / PC4 (the AT32s' OTGFS1)
HS_PAIR_NETS = r'(PC[12]|H[12]_[A-Z0-9]+|KB|MS|A1|A2)_D[PM]$'
BAND_PAIR_PAD_R = 1.0  # mm round the pair's own pads where that keep-out does not apply
HS_HOLE_PARTS = ('SW1601', 'D1601')    # a box names its own in its spec (SPEC['hs_hole_parts'])
HS_HOLE_KEEP = 4 * HOLE_CLR            # 1.0 mm
HS_REACH = HS_HOLE_KEEP + max(RAIL_W_MAX / 2, PAIR_VIA_R, VIA_D / 2) + G     # how far Board.hs_d must be exact


# ── a box's video lanes: room between pairs, and no via holes in their reference (2026-12-09) ─────────────────────────
# SPEC['lane_gap']: the laminate a video lane pair should keep from another pair's copper, edge to edge - a cost per
# step (HUG_COST) closer than that, not a ban - except within SPEC['lane_gap_pad_r'] of its own pads, where the pins set
# the pitch (the muxes' channels are 0.8 mm apart, the receptacles' and ESDs' pads 0.5 mm), and along its own plan
# (LANE_PLAN_R).  A group of lanes that no order routes with the cost is routed without it (B.lane_cost_off).  Measured before (both boxes, rev 0.2.0): 135 / 139 mm of lane copper less than
# 3 W (0.39 mm) from another pair, most of it 0.27 mm - about 0.8 % pair-to-pair near-end crosstalk from each
# neighbour (tools/zsolve.py: 2.9 % between two single lines 0.27 mm apart), where 0.5 mm makes it 0.25 %.
# SPEC['via_lane_keep']: a via of any net but GND (the planes' own net leaves no hole in them) keeps its centre this
# far from lane copper, so its hole in In1.Cu / In2.Cu (VIA_D/2 + PLANE_CLR) stays LANE_AP_MARGIN off the lane's edge;
# and a lane keeps that margin from the holes already there.  Before: up to 1.35 mm of a lane's edge over another net's
# via hole.  In the search (NetRouter) the lane's two are a cost, the vias' keep a ban; the skew bumps hold all of
# them; planned copper is laid as planned.
_LANE_KEY = {}


def lane_rules():
    return bool(SPEC) and bool(SPEC.get('lane_gap') or SPEC.get('via_lane_keep'))


def lane_key(name):
    """A box's video lane net -> its pair (COM_ML0_P -> COM_ML0); None for every other net."""
    k = _LANE_KEY.get(name, False)
    if k is False:
        k = (re.sub(r'_[PN]$', '', name) if SPEC and SPEC.get('lane_re') and re.search(SPEC['lane_re'], name)
             and re.search(r'_[PN]$', name) else None)
        _LANE_KEY[name] = k
    return k


def near_own_pads(B, name, x, y, r):
    """Whether (x, y) is within r of a pad of `name` (or of its pair mate)."""
    for n in {name, *B.pair_of.get(name, ())}:
        for _key, shapes in B.pads.get(n, []):
            for sh in shapes:
                bx0, by0, bx1, by1 = sh.bbox()
                if (bx0 - r <= x <= bx1 + r and by0 - r <= y <= by1 + r
                        and float(sh.dist(np.array([x]), np.array([y]))[0]) <= r):
                    return True
    return False


def lane_point_ok(B, name, x, y, L, w, slack=0.0):
    """A lane net's copper of width w on layer L at (x, y): far enough from other pairs and from via holes."""
    if L > 1 or getattr(B, 'lanef', None) is None:
        return True
    lk = lane_key(name)
    if not lk:
        return True
    i, j = gi(x, X0), gi(y, Y0)
    gap = SPEC.get('lane_gap') or 0.0
    code = B.code(f'lane {lk}')
    d = B.lanef.d2[L, j, i] if B.lanef.n1[L, j, i] == code else B.lanef.d1[L, j, i]
    bad = d < gap + w / 2 - slack
    if SPEC.get('via_lane_keep'):
        bad |= B.apf.d[j, i] < LANE_AP_MARGIN + w / 2 - slack
    return not bad or near_own_pads(B, name, x, y, SPEC.get('lane_gap_pad_r', 1.5))


def hs_guarded(name):
    """Nets the key-hole keep-out applies to: the USB lines."""
    return bool(re.match(HS_NETS, name))


DIRS = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]
SQ2 = math.sqrt(2)


class NetRouter:
    """Free-space model of one net (or one fat pair) inside a window of the board."""

    def __init__(self, B, name, width, window, soft=False, via_r=None, layers=None, max_turn=2,
                 layer_cost=LAYER_COST, via_cost=VIA_COST, h_weight=H_WEIGHT, own_vias=(), avoid=(), neck=False,
                 fan_cost=FAN_COST, block=None, halo=()):
        if layers is None:
            layers = layers_of(B, name)
        if SPEC and layer_cost is LAYER_COST:
            # a box's per-net layer costs (SPEC['net_layer_cost'] {regex: (F.Cu, B.Cu, In2.Cu, In1.Cu)}): its supply rails
            # run inside the board and leave the outer layers to the signals that must stay there (2026-12-01)
            layer_cost = next((c for pat, c in SPEC.get('net_layer_cost', {}).items() if re.match(pat, name)),
                              layer_cost)
        self.layers = tuple(layers)
        self.B, self.name, self.w = B, name, width
        hard = DESPERATE or name in HARD_NETS
        self.hw = 1.0 if hard else h_weight            # no heuristic in the last-resort pass: optimal, slower
        x0, y0, x1, y1 = window
        self.i0, self.i1 = max(gi(x0, X0), 0), min(gi(x1, X0) + 1, NX)
        self.j0, self.j1 = max(gi(y0, Y0), 0), min(gi(y1, Y0) + 1, NY)
        self.nx, self.ny = self.i1 - self.i0, self.j1 - self.j0
        sl = (slice(self.j0, self.j1), slice(self.i0, self.i1))
        if re.match(XTAL_NETS, name):
            via_cost = max(via_cost, XTAL_VIA_COST)
        self.max_turn, self.layer_cost, self.via_cost = max_turn, layer_cost, via_cost
        self.fan_cost = fan_cost
        self.explored = None          # set by a successful kernel search: (x0, y0, x1, y1) of the expanded cells
        ax = B.escape_axis[self.j0:self.j1, self.i0:self.i1]
        self.axis = np.ascontiguousarray(ax) if ax.any() else None
        fd = B.foreign(name, sl)
        self.lw = [layer_width(name, width, L) for L in range(NL)]     # a rail is wider on 0.5 oz In2.Cu
        thr = [CLR + w / 2 + EPS for w in self.lw]
        edge = B.edge[sl]
        # the edge strip: no track and no via within EDGE_KEEP of the board edge, except near a pad of this net, so
        # edge-mounted parts keep their escape (own_pad = cells within a radius of one of this net's own pads)
        def own_pad(r, mate=False):
            m = np.zeros((self.ny, self.nx), bool)
            for key, shapes in [ps for n in ({name, *B.pair_of.get(name, ())} if mate else (name,))
                                for ps in B.pads.get(n, [])]:
                for sh in shapes:
                    j0, j1, i0, i1 = sh.window(pad=r)
                    j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
                    if j0 < j1 and i0 < i1:
                        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                        m[j0 - self.j0:j1 - self.j0, i0 - self.i0:i1 - self.i0] |= sh.dist(X, Y) <= r
            return m
        band = edge < EDGE_KEEP
        if band.any():
            band &= ~own_pad(EDGE_PAD_R)
        self.band = band                         # edge escape strip: a step here costs EDGE_COST, a via is barred
        edge_ok = [edge >= EDGE_CLR + w / 2 for w in self.lw]

        def keep_out(L):
            """Track keep-out (rule areas, In2.Cu under a B.Cu pair) for this net's track centre: a keep area holds
            the centre of a W_SIG track, so a wider track's centre stays the extra half-width further out."""
            r = (self.lw[L] - W_SIG) / 2
            m = int(math.ceil(r / G))
            if m <= 0:
                return B.keep_trk[L][sl]
            j0, j1 = max(self.j0 - m, 0), min(self.j1 + m, NY)
            i0, i1 = max(self.i0 - m, 0), min(self.i1 + m, NX)
            big = B.keep_trk[L][j0:j1, i0:i1]
            if not big.any():
                return B.keep_trk[L][sl]
            # dilation by the disk (cell offsets with (dx^2 + dy^2) G^2 <= r^2 + EPS) as a distance-transform threshold
            # on the squared integer cell distance: the same cells, but O(cells) instead of O(cells x disk) - the
            # disk dilation was 223 s of a full run (profile 2026-12-08)
            d2 = np.rint(ndimage.distance_transform_edt(~big) ** 2)
            big = d2 * G * G <= r * r + EPS
            return big[self.j0 - j0:self.j0 - j0 + self.ny, self.i0 - i0:self.i0 - i0 + self.nx]
        keep = [keep_out(L) for L in range(NL)]
        guard = B.xtal_d[:, sl[0], sl[1]] if xtal_guarded(name) else None      # crystal guard (Board.xtal_field)
        xok = [np.ones((self.ny, self.nx), bool) if guard is None else guard[L] >= XTAL_GUARD + self.lw[L] / 2
               for L in range(NL)]
        hs = B.hs_d[sl] if hs_guarded(name) else None       # key-hole keep-out (Board.hs_field)
        if hs is not None:
            xok = [xok[L] & (hs >= HS_HOLE_KEEP + self.lw[L] / 2) for L in range(NL)]
        # no high-speed USB line on B.Cu over the 5 V band (2026-12-10, the user): B.Cu's reference is In2.Cu, and over
        # the band a line would see +5 V instead of 3V3 and cross the two gaps beside it (H1_A2 3.9 mm, H2_KB 5.0 mm in
        # spine run 11).  F.Cu refers to the In1.Cu GND plane, which the band does not touch, so a pair crosses the spine
        # on F.Cu.  Full-speed lines (H0_KB 11.4 mm) may: at 12 Mb/s the reference change does not matter.  Within
        # BAND_PAIR_PAD_R of the pair's own pads it may (a pad's escape is where it is).
        if hs is not None and re.match(HS_PAIR_NETS, name) and B.band_d is not None and 1 in layers:
            bk = B.band_d[sl] < self.lw[1] / 2 + BAND_CLR + BAND_PAIR_KEEP
            if bk.any():
                xok[1] = xok[1] & ~(bk & ~own_pad(BAND_PAIR_PAD_R, mate=True))
        plane = name in PLANES
        # a box's per-net keep-outs (SPEC['net_keepout'] = [(regex, [(x0, y0, x1, y1), ...]), ...], 2026-12-02): a net
        # that never needs to go there (Type A: the AT32's video-side lines - DDC, HPD, the mux controls) keeps out of
        # an area on every layer (the power section), except within NET_KEEPOUT_PAD_R of its own pads, so a pin at the
        # area's edge still gets out
        nk = None
        for pat, rects in (SPEC.get('net_keepout', ()) if SPEC else ()):
            if re.match(pat, name):
                X, Y = np.meshgrid(XS[self.i0:self.i1], YS[self.j0:self.j1])
                nk = np.zeros((self.ny, self.nx), bool) if nk is None else nk
                for x0, y0, x1, y1 in rects:
                    nk |= (X >= x0) & (X <= x1) & (Y >= y0) & (Y <= y1)
        if nk is not None and nk.any():
            nk &= ~own_pad(NET_KEEPOUT_PAD_R)
        free = []
        for L in range(NL):
            f = (fd[L] >= thr[L]) & edge_ok[L] & ~keep[L] & xok[L]
            if not plane:
                f &= ~B.noroute[L][sl]
            if nk is not None:
                f &= ~nk
            if L not in layers:
                f &= False
            free.append(f)
        self.fd, self.edge_d = fd, edge          # per-cell widths of a found path (neck-downs, cell_widths)
        self.near = None
        if neck:                                 # power rail: neck down only at its own (narrow) pads, or through a
            near = np.zeros((self.ny, self.nx), bool)   # dense IC's whole via fan-out (its pin is unreachable otherwise)
            for key, shapes in B.pads.get(name, []):
                ic = FANOUT_IC.get(key.split('.')[0])
                r = max(ic['max'].values()) + 0.5 if ic else PAD_NECK_R
                for sh in shapes:
                    j0, j1, i0, i1 = sh.window(pad=r)
                    j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
                    if j0 < j1 and i0 < i1:
                        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                        near[j0 - self.j0:j1 - self.j0, i0 - self.i0:i1 - self.i0] |= sh.dist(X, Y) <= r
            self.near = near
            wn = min(NECK_WIDTHS)
            for L in layers:
                free[L] |= ((fd[L] >= CLR + wn / 2 + EPS) & (edge >= EDGE_CLR + wn / 2)
                            & ~B.keep_trk[L][sl] & ~B.noroute[L][sl] & near & xok[L])
        self.block_mask = None
        if block:
            # same-net tree cells a branch-free route must not pass through (it starts at a tree endpoint and ends at the
            # target pad; anything else is blocked, or the path would fork a T along the tree)
            bl = np.zeros((NL, self.ny, self.nx), bool)
            for L, j, i in block:
                jj, ii = j - self.j0, i - self.i0
                if 0 <= jj < self.ny and 0 <= ii < self.nx:
                    bl[L, jj, ii] = True
            if bl.any():
                for L in range(NL):
                    free[L] &= ~bl[L]
                self.block_mask = bl
            else:
                self.block_mask = None
        self.free = free
        self.hug = [(fd[L] < thr[L] + 0.1) for L in range(NL)]
        vr = via_r if via_r is not None else VIA_D / 2
        vthr = CLR + vr + EPS
        self.via_ok = (np.all(fd >= vthr, axis=0) & (edge >= EDGE_CLR + vr) & ~band & ~B.keep_via[sl]
                       & (~self.block_mask.any(axis=0) if self.block_mask is not None else True)
                       & (True if guard is None else guard.min(axis=0) >= XTAL_GUARD + vr)
                       & (True if hs is None else hs >= HS_HOLE_KEEP + vr)
                       & (~(B.noroute[0][sl] | B.noroute[1][sl]) | (B.usba_body[sl] if name == 'GND' else False))
                       & (B.drill.d[sl] >= HOLE_CLR + VIA_DRILL / 2 + (vr - VIA_D / 2))
                       & (B.smd.d[sl] >= vr + 0.05))
        # a box's video lanes (lane_rules): a lane keeps SPEC lane_gap from the other pairs and stays off other nets'
        # via holes - as a cost (HUG_COST a step), not a ban: the planned rows and fan-outs leave pins 0.8 mm apart and
        # run 4 mm before they turn (the muxes), and a ban there failed 2 (Type A) and 11 (Type B) lanes; EDGE_COST a
        # step ran the lane legs out of expansions (MUX2_COM_D1 / ML2, the middle lane of the bundle, every order).
        # Every other net's via (not GND's) keeps SPEC via_lane_keep from the lanes - a ban: a via can move.
        # Near the net's own pads neither holds: the pins set the pitch there, and a pin's escape via goes by the pin;
        # nor along a planned lane's own plan (B.lane_plan, its ends and waypoints, LANE_PLAN_R either side): the plan
        # sets the pitch there (with the cost, MUX2_COM_ML0 bent east off MUX 2's pins into PORT_B_HPD's planned way).
        if getattr(B, 'lanef', None) is not None:
            lk = lane_key(name)
            near = None
            if lk or (name != 'GND' and SPEC.get('via_lane_keep')):
                near = own_pad(SPEC.get('lane_gap_pad_r', 1.5), mate=bool(lk))
            if lk and not getattr(B, 'lane_cost_off', False):
                gap = SPEC.get('lane_gap') or 0.0
                plan = getattr(B, 'lane_plan', None) or []
                for (x1, y1), (x2, y2) in zip(plan, plan[1:]):
                    sh = Shape('seg', (x1, y1, x2, y2, LANE_PLAN_R), -1, (0,))
                    j0, j1, i0, i1 = sh.window()
                    j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
                    if j0 < j1 and i0 < i1:
                        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                        near[j0 - self.j0:j1 - self.j0, i0 - self.i0:i1 - self.i0] |= sh.dist(X, Y) <= 0
                lf = B.lanef.foreign(B.code(f'lane {lk}'), sl)
                ap = B.apf.d[sl]
                for L in range(min(2, NL)):
                    ok = lf[L] >= gap + self.lw[L] / 2
                    if SPEC.get('via_lane_keep'):
                        ok &= ap >= LANE_AP_MARGIN + self.lw[L] / 2
                    self.hug[L] = self.hug[L] | (free[L] & ~ok & ~near)
            elif name != 'GND' and SPEC.get('via_lane_keep'):
                self.via_ok &= (B.lanef.d1[:, sl[0], sl[1]].min(axis=0) >= SPEC['via_lane_keep']) | near
        for vx, vy in own_vias:          # planned, not yet committed vias of this net: same hole clearance
            sh = Shape('circle', (vx, vy, VIA_DRILL / 2), -1, (0,))
            j0, j1, i0, i1 = sh.window()
            j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
            if j0 < j1 and i0 < i1:
                X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                near = sh.dist(X, Y).astype(np.float32) < HOLE_CLR + VIA_DRILL / 2 + (vr - VIA_D / 2)
                self.via_ok[j0 - self.j0:j1 - self.j0, i0 - self.i0:i1 - self.i0] &= ~near
        for ax0, ay0, ax1, ay1 in avoid:  # F.Cu corridors kept clear for another net (mate_corridors)
            sh = Shape('seg', (ax0, ay0, ax1, ay1, W_SIG / 2), -1, (0,))
            j0, j1, i0, i1 = sh.window()
            j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
            if j0 < j1 and i0 < i1:
                X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
                d = sh.dist(X, Y)
                sj, si = slice(j0 - self.j0, j1 - self.j0), slice(i0 - self.i0, i1 - self.i0)
                free[0][sj, si] &= d >= thr[0]
                self.via_ok[sj, si] &= d >= vthr
        # copper of this net the route must not touch (route_net: a video ESD slow line's other side and its stub),
        # held off like a foreign net's - by centre-line cells alone (block) a track one cell beside it, or a via
        # beside its via, would still join it in copper.  halo: [(Shape, exempt)], exempt: shapes near which this
        # Shape's hold is lifted (the pad the route attaches at: the stub ends in it, 0.24 mm from the other pad)
        for sh, exempt in halo:
            j0, j1, i0, i1 = sh.window(pad=CLR + VIA_D)
            j0, j1, i0, i1 = max(j0, self.j0), min(j1, self.j1), max(i0, self.i0), min(i1, self.i1)
            if j0 >= j1 or i0 >= i1:
                continue
            X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
            d = sh.dist(X, Y)
            ok = np.zeros(d.shape, bool)
            for ex in exempt:
                ok |= ex.dist(X, Y) <= CLR + max(self.lw) / 2 + EPS
            sj, si = slice(j0 - self.j0, j1 - self.j0), slice(i0 - self.i0, i1 - self.i0)
            for L in sh.layers:
                if L < NL:
                    free[L][sj, si] &= (d >= thr[L]) | ok
            self.via_ok[sj, si] &= d >= vthr
        if name in B.escape_on:          # its own reserved fan-out vias: that hole is its own (planned legal)
            for kind, d in B.escape[name]:
                j, i = gi(d[1], Y0) - self.j0, gi(d[0], X0) - self.i0
                if kind == 'via' and 0 <= j < self.ny and 0 <= i < self.nx:
                    self.via_ok[j, i] = bool(np.all(fd[:, j, i] >= vthr))
        if len(layers) < 2:
            self.via_ok &= False
        zone = np.zeros((self.ny, self.nx), bool)
        for ax0, ay0, ax1, ay1 in B.power_keep.get(name, ()):
            zj0, zj1 = max(gi(ay0, Y0) - self.j0, 0), min(gi(ay1, Y0) + 1 - self.j0, self.ny)
            zi0, zi1 = max(gi(ax0, X0) - self.i0, 0), min(gi(ax1, X0) + 1 - self.i0, self.nx)
            if zj0 < zj1 and zi0 < zi1:
                zone[zj0:zj1, zi0:zi1] = True
        if zone.any():
            for L in range(NL):
                free[L] &= ~zone
            self.via_ok &= ~zone
        # the fan-out bands of the chips this net has nothing to do with: a track pays FAN_COST per step there and
        # no via may be dropped, so the room the chip's own fan-out needs stays free
        fb = np.zeros((self.ny, self.nx), bool)
        for (bx0, by0, bx1, by1), (cx0, cy0, cx1, cy1) in B.fan_keep.get(name, ()):
            zj0, zj1 = max(gi(by0, Y0) - self.j0, 0), min(gi(by1, Y0) + 1 - self.j0, self.ny)
            zi0, zi1 = max(gi(bx0, X0) - self.i0, 0), min(gi(bx1, X0) + 1 - self.i0, self.nx)
            if zj0 < zj1 and zi0 < zi1:
                fb[zj0:zj1, zi0:zi1] = True
            pj0, pj1 = max(gi(cy0, Y0) - self.j0, 0), min(gi(cy1, Y0) + 1 - self.j0, self.ny)
            pi0, pi1 = max(gi(cx0, X0) - self.i0, 0), min(gi(cx1, X0) + 1 - self.i0, self.nx)
            if pj0 < pj1 and pi0 < pi1:
                fb[pj0:pj1, pi0:pi1] = False          # under the chip itself: still routable
        self.fband = fb
        self.soft = None
        if soft:
            sfd = np.minimum(B.static.foreign(B.code(name), sl), np.inf)
            self.soft = [(sfd[L] >= thr[L]) & edge_ok[L] & ~keep[L] & xok[L] & ~B.noroute[L][sl] & ~free[L]
                         & (L in layers) for L in range(NL)]
            if self.near is not None:
                wn = min(NECK_WIDTHS)
                for L in layers:
                    self.soft[L] |= ((sfd[L] >= CLR + wn / 2 + EPS) & (edge >= EDGE_CLR + wn / 2)
                                     & ~B.keep_trk[L][sl] & ~B.noroute[L][sl] & self.near & ~free[L] & xok[L])
            svia = (np.all(sfd >= vthr, axis=0) & (edge >= EDGE_CLR + vr) & ~band & ~B.keep_via[sl]
                    & (B.drill_static.d[sl] >= HOLE_CLR + VIA_DRILL / 2) & (B.smd.d[sl] >= vr + 0.05))
            if guard is not None:
                svia &= guard.min(axis=0) >= XTAL_GUARD + vr
            if hs is not None:
                svia &= hs >= HS_HOLE_KEEP + vr
            self.via_soft = svia & ~self.via_ok
            if zone.any():
                for L in range(NL):
                    self.soft[L] &= ~zone
                self.via_soft &= ~zone

    # flat Python lists for the pure-Python search and the per-cell checks elsewhere; built only when used
    @functools.cached_property
    def flat(self):
        return [self.free[L].ravel().tolist() for L in range(NL)]

    @functools.cached_property
    def hugf(self):
        return [self.hug[L].ravel().tolist() for L in range(NL)]

    @functools.cached_property
    def axisf(self):
        return self.axis.ravel().tolist() if self.axis is not None else None

    @functools.cached_property
    def bandf(self):
        return self.band.ravel().tolist()

    @functools.cached_property
    def fbandf(self):
        return self.fband.ravel().tolist()

    @functools.cached_property
    def viaf(self):
        return self.via_ok.ravel().tolist()

    @functools.cached_property
    def softf(self):
        return [self.soft[L].ravel().tolist() for L in range(NL)]

    @functools.cached_property
    def viasf(self):
        return self.via_soft.ravel().tolist()

    def reachable(self, sources, targets):
        """Cheap necessary condition for search(): some source and some target share a connected free region
        (4-connected per layer, joined across layers where a via fits)."""
        src, tgt = self.local(sources), self.local(targets)
        if not src or not tgt:
            return False
        lab = []
        n0 = 0
        for L in range(NL):
            m, n = ndimage.label(self.free[L])
            lab.append(np.where(m > 0, m + n0, 0))
            n0 += n
        # regions joined wherever a via fits: connected components of the region graph (one edge per via cell)
        ra, rb = [np.zeros(0, np.int64)], [np.zeros(0, np.int64)]
        for La, Lb in [(a, b) for a in self.layers for b in self.layers if a < b]:
            both = self.via_ok & (lab[La] > 0) & (lab[Lb] > 0)
            ra.append(lab[La][both].astype(np.int64))
            rb.append(lab[Lb][both].astype(np.int64))
        key = np.unique(np.concatenate(ra) * (n0 + 1) + np.concatenate(rb))     # one edge per region pair
        ra, rb = key // (n0 + 1), key % (n0 + 1)
        _, comp = connected_components(coo_matrix((np.ones(len(ra), np.int8), (ra, rb)), shape=(n0 + 1, n0 + 1)),
                                       directed=False)
        rs = {comp[lab[L][j, i]] for (L, j, i) in src if lab[L][j, i]}
        return any(lab[L][j, i] and comp[lab[L][j, i]] in rs for (L, j, i) in tgt)

    def local(self, cells):
        out = set()
        for (L, j, i) in cells:
            if self.j0 <= j < self.j1 and self.i0 <= i < self.i1:
                out.add((L, j - self.j0, i - self.i0))
        return out

    def search(self, sources, targets, tcenter, max_exp=4_000_000, start_dir=None, end_dir=None):
        """sources/targets: sets of global (L, j, i). Returns list of global (L, j, i) or None."""
        if KERNEL is None:
            return self.search_py(sources, targets, tcenter, max_exp, start_dir, end_dir)
        max_exp *= 8 if DESPERATE or self.name in HARD_NETS else 1     # the last-resort pass may search much longer
        src, tgt = self.local(sources), self.local(targets)
        if not src or not tgt:
            return None
        u8 = lambda a: np.ascontiguousarray(a, dtype=np.uint8)
        flat, hug, via = u8(np.stack(self.free)), u8(np.stack(self.hug)), u8(self.via_ok)
        eband = u8(self.band)
        fband = u8(self.fband)
        soft = u8(np.stack(self.soft)) if self.soft is not None else None
        vsoft = u8(self.via_soft) if self.soft is not None else None
        tmask = np.zeros((NL, self.ny, self.nx), np.uint8)
        t = np.array(sorted(tgt), np.int64).reshape(-1, 3)
        tmask[t[:, 0], t[:, 1], t[:, 2]] = 1
        sarr = np.ascontiguousarray(np.array(sorted(src), np.int32).reshape(-1, 3))
        lc = np.array(list(self.layer_cost) + [1.0] * (NL - len(self.layer_cost)), np.float64)
        tc = np.array([TURN_COST.get(k, 0.0) for k in range(5)], np.float64)
        tx = ty = 0
        if tcenter is not None:
            tx, ty = gi(tcenter[0], X0) - self.i0, gi(tcenter[1], Y0) - self.j0
        cap = 200_000
        box = np.zeros(4, np.int32)
        while True:
            out = np.zeros((cap, 3), np.int32)
            n = KERNEL(NL, self.ny, self.nx, flat.ctypes.data, soft.ctypes.data if soft is not None else None,
                       hug.ctypes.data, via.ctypes.data, vsoft.ctypes.data if vsoft is not None else None,
                       tmask.ctypes.data, lc.ctypes.data, sarr.ctypes.data, len(sarr),
                       DIRS.index(start_dir) if start_dir is not None else 8,
                       DIRS.index(end_dir) if end_dir is not None else -1,
                       int(tcenter is not None), tx, ty, float(self.hw), float(self.via_cost), int(self.max_turn),
                       tc.ctypes.data, HUG_COST, int(max_exp), out.ctypes.data, cap, box.ctypes.data,
                       self.axis.ctypes.data if self.axis is not None else None,
                       eband.ctypes.data, EDGE_COST, fband.ctypes.data, self.fan_cost)
            if n != -1:
                break
            cap *= 4
        if n == -2:
            raise MemoryError('astar kernel: allocation failed')
        if n == 0:
            return None
        # a found path depends only on the cells the search expanded and their neighbours (route_all's conflicts)
        i_lo, j_lo, i_hi, j_hi = (int(v) for v in box)
        self.explored = (X0 + (self.i0 + i_lo - 1) * G, Y0 + (self.j0 + j_lo - 1) * G,
                         X0 + (self.i0 + i_hi + 1) * G, Y0 + (self.j0 + j_hi + 1) * G)
        return [(int(L), int(j) + self.j0, int(i) + self.i0) for L, j, i in out[:n]]

    def search_py(self, sources, targets, tcenter, max_exp=4_000_000, start_dir=None, end_dir=None):
        """Pure-Python reference of the kernel in tools/astar.c (same states, costs and tie-breaking)."""
        nx, ny = self.nx, self.ny
        src, tgt = self.local(sources), self.local(targets)
        if not src or not tgt:
            return None
        tx = ty = None
        if tcenter is not None:
            tx, ty = gi(tcenter[0], X0) - self.i0, gi(tcenter[1], Y0) - self.j0
        soft = self.soft is not None
        heap, g = [], {}
        d0 = DIRS.index(start_dir) if start_dir is not None else 8
        for (L, j, i) in src:
            if self.flat[L][j * nx + i] or (soft and self.softf[L][j * nx + i]):
                k = (L, j, i, d0)
                g[k] = 0.0
                heapq.heappush(heap, (self._h(i, j, tx, ty), 0.0, L, j, i, d0))
        endd = DIRS.index(end_dir) if end_dir is not None else None
        prev = {}
        exp = 0
        while heap:
            f, gc, L, j, i, d = heapq.heappop(heap)
            if g.get((L, j, i, d), 1e18) < gc:
                continue
            if (L, j, i) in tgt and (endd is None or d == endd or d == 8):
                path = [(L, j, i)]
                k = (L, j, i, d)
                while k in prev:
                    k = prev[k]
                    path.append(k[:3])
                return [(L, j + self.j0, i + self.i0) for (L, j, i) in path[::-1]]
            exp += 1
            if exp > max_exp:
                return None
            lc = self.layer_cost[L]
            for nd, (di, dj) in enumerate(DIRS):
                if d != 8:
                    turn = min((nd - d) % 8, (d - nd) % 8)
                    if turn > self.max_turn:
                        continue
                    tcost = TURN_COST.get(turn, 0.0)
                else:
                    tcost = 0.0
                ni, nj = i + di, j + dj
                if not (0 <= ni < nx and 0 <= nj < ny):
                    continue
                idx = nj * nx + ni
                pen = 0.0
                if not self.flat[L][idx]:
                    if soft and self.softf[L][idx]:
                        pen = 5.0
                    else:
                        continue
                if di and dj:
                    if not (self.flat[L][j * nx + ni] or (soft and self.softf[L][j * nx + ni])) or \
                       not (self.flat[L][nj * nx + i] or (soft and self.softf[L][nj * nx + i])):
                        continue
                if L == 0 and self.axisf is not None:
                    a1, a2 = self.axisf[j * nx + i], self.axisf[idx]
                    if a1 or a2:
                        need = 2 if di else 1
                        if (di and dj) or (a1 and not a1 & need) or (a2 and not a2 & need):
                            continue
                step = (SQ2 if di and dj else 1.0) * lc
                if self.hugf[L][idx]:
                    step += HUG_COST
                if self.bandf[idx]:
                    step += EDGE_COST
                if self.fbandf[idx]:
                    step += self.fan_cost
                ng = gc + step + tcost + pen
                k = (L, nj, ni, nd)
                if ng < g.get(k, 1e18):
                    g[k] = ng
                    prev[k] = (L, j, i, d)
                    heapq.heappush(heap, (ng + self._h(ni, nj, tx, ty), ng, L, nj, ni, nd))
            idx = j * nx + i
            ok = self.viaf[idx] or (soft and self.viasf[idx])
            if ok:
                for OL in self.layers:
                    if OL == L or not (self.flat[OL][idx] or (soft and self.softf[OL][idx])):
                        continue
                    pen = 0.0 if self.viaf[idx] else 5.0
                    k = (OL, j, i, d)
                    ng = gc + self.via_cost + pen
                    if ng < g.get(k, 1e18):
                        g[k] = ng
                        prev[k] = (L, j, i, d)
                        heapq.heappush(heap, (ng + self._h(i, j, tx, ty), ng, OL, j, i, d))
        return None

    def _h(self, i, j, tx, ty):
        if tx is None:
            return 0.0
        dx, dy = abs(i - tx), abs(j - ty)
        return self.hw * ((dx + dy) + (SQ2 - 2) * min(dx, dy))


def cell_widths(R, path, width):
    """Per cell of a path, the widest of width and NECK_WIDTHS that fits there. A power rail necks down only where
    it may reach its own (narrow) pad -- at the pad, or through a dense IC's via fan-out; everywhere else it keeps
    its full width, so a rail is never thinned just to squeeze past another net's via or pad.  The full width is the
    rail's width on that cell's layer (R.lw: wider on In2.Cu); `width` is the one R was built for."""
    ws = [sorted({R.lw[L]} | {w for w in NECK_WIDTHS if w < R.lw[L]}, reverse=True) for L in range(NL)]
    out = []
    for L, j, i in path:
        jj, ii = j - R.j0, i - R.i0
        if R.near is not None and not R.near[jj, ii]:
            out.append(R.lw[L])
            continue
        fd, ed = R.fd[L][jj, ii], R.edge_d[jj, ii]
        out.append(next((w for w in ws[L] if fd >= CLR + w / 2 + EPS and ed >= EDGE_CLR + w / 2), ws[L][-1]))
    return out


def path_to_tracks(path, width):
    """Compress a cell path into straight segments and vias. width: one width, or one per cell (neck-downs): a
    segment then takes the narrowest width of its cells and splits where the width changes."""
    ws = list(width) if isinstance(width, (list, tuple)) else [width] * len(path)
    out = []
    pts = [(L, X0 + i * G, Y0 + j * G) for (L, j, i) in path]

    def emit(k0, k1):
        if pts[k0][1:] != pts[k1][1:]:
            out.append(('seg', (pts[k0][1], pts[k0][2], pts[k1][1], pts[k1][2], min(ws[k0:k1 + 1]), pts[k1][0])))
    start, prevdir = 0, None
    for k in range(len(pts) - 1):
        a, b = pts[k], pts[k + 1]
        if a[0] != b[0]:
            emit(start, k)
            out.append(('via', (a[1], a[2])))
            start, prevdir = k + 1, None
            continue
        d = (round((b[1] - a[1]) / G), round((b[2] - a[2]) / G))
        if prevdir is not None and d != prevdir:
            emit(start, k)
            start = k
        elif ws[k + 1] < ws[k] and k > start:         # narrowing: the narrow part starts at this cell
            emit(start, k)
            start = k
        elif ws[k + 1] > ws[k]:                        # widening: the narrow part ends at the next cell
            emit(start, k + 1)
            start = k + 1
        prevdir = d
    emit(start, len(pts) - 1)
    return out


def track_cells(tr):
    cells = set()
    for kind, data in tr:
        if kind == 'via':
            x, y = data
            for L in range(NL):
                cells.add((L, gi(y, Y0), gi(x, X0)))
        else:
            x1, y1, x2, y2, w, L = data
            n = max(abs(gi(x2, X0) - gi(x1, X0)), abs(gi(y2, Y0) - gi(y1, Y0)))
            for k in range(n + 1):
                t = k / n if n else 0
                cells.add((int(L), gi(y1 + t * (y2 - y1), Y0), gi(x1 + t * (x2 - x1), X0)))
    return cells


def window_of(points, margin):
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    return (min(xs) - margin, min(ys) - margin, max(xs) + margin, max(ys) + margin)


# ── fixed copper ──────────────────────────────────────────────────────────────
def fp_xform(fp):
    """local (footprint, unrotated) -> board coordinates."""
    p = fp.GetPosition()
    cx, cy = MM(p.x), MM(p.y)
    a = math.radians(fp.GetOrientationDegrees())
    c, s = math.cos(a), math.sin(a)
    return lambda x, y: (round(cx + x * c + y * s, 4), round(cy - x * s + y * c, 4))


def usbc_breakout(B, fp, dp, dm):
    """HRO TYPE-C-31-M-12 USB 2.0 row (local coordinates): B7 -0.75 (D-), A6 -0.25 (D+), A7 0.25 (D-),
    B6 0.75 (D+), pads 0.3 x 1.45 at y = -4.04.  D- pads A7/B7 are joined behind the row (under the
    receptacle body, passing A6's end); D+ pads B6/A6 are joined in front of it (passing A7's end).
    The pair then leaves from A6 (D+) / B7 (D-).  Returns the pair terminal (pD+, pD-, out_dir)."""
    T = fp_xform(fp)
    yb = -(4.04 - 0.725 - 0.15 - W_SIG / 2 - 0.05)     # behind the row (towards the body, local +y side)
    yf = -(4.04 + 0.725 + 0.15 + W_SIG / 2 + 0.05)     # in front of the row (away from the body)
    # joins start 0.1 mm inside the pads, so the router sees them as connected (it tests track centre-line cells)
    pad_back, pad_front = -4.04 + 0.725 - 0.1, -4.04 - 0.725 + 0.1
    segs = []
    # D-: A7 (0.25) -> back -> B7 (-0.75)
    segs.append((dm, [(0.25, pad_back), (0.25, yb), (-0.75, yb), (-0.75, pad_back)]))
    # D+: B6 (0.75) -> front -> A6 (-0.25)
    segs.append((dp, [(0.75, pad_front), (0.75, yf), (-0.25, yf), (-0.25, pad_front)]))
    for net, pts in segs:
        bp = [T(*q) for q in pts]
        for a, b in zip(bp, bp[1:]):
            B.add_track(net, 'seg', (a[0], a[1], b[0], b[1], W_SIG, 0), fixed=True)
    # pair terminal: D+ from A6's front join point, D- from B7's front end
    pP = T(-0.25, yf)
    pN = T(-0.75, pad_front)
    B.add_track(dm, 'seg', (pN[0], pN[1], *T(-0.75, yf), W_SIG, 0), fixed=True)
    pN = T(-0.75, yf)
    o = T(0, -1)
    c = T(0, 0)
    out = (round(o[0] - c[0]), round(o[1] - c[1]))
    return pP, pN, out


def esd_through(B, fp, dm, dp):
    """USBLC6-2SC6 flow-through: I/O1 pins 1 -> 6, I/O2 pins 3 -> 4 (straight under the body)."""
    pads = {p.GetNumber(): p for p in fp.Pads()}
    for net, (a, b) in ((dm, ('1', '6')), (dp, ('3', '4'))):
        pa, pb = pads[a].GetPosition(), pads[b].GetPosition()
        B.add_track(net, 'seg', (MM(pa.x), MM(pa.y), MM(pb.x), MM(pb.y), W_SIG, 0), fixed=True)


def qfn_fanout(B, log):
    """Fine-pitch QFN escapes: a straight W_SIG path from every connected pin out past the pin field is reserved for
    that pin's net while the net is unrouted, so a net routed earlier cannot cross in front of it. The reservation is
    not copper: the net itself routes from its pad any way it likes, and the reservation goes once it is routed
    (Board.release_escape). Nets in FANOUT_LEN get a real fixed stub instead (the AT1 SPI bus's route)."""
    n = 0
    for ref in QFN_FANOUT:
        fp = B.board.FindFootprintByReference(ref)
        c = fp.GetPosition()
        cx, cy = MM(c.x), MM(c.y)
        for pad in fp.Pads():
            name = pad.GetNetname()
            if not name or name.startswith('unconnected') or (ref, pad.GetNumber()) in EP_PADS:
                continue
            p, bb = pad.GetPosition(), pad.GetBoundingBox()
            px, py = MM(p.x), MM(p.y)
            dx, dy = px - cx, py - cy
            side = ('l' if dx < 0 else 'r') if abs(dx) > abs(dy) else ('t' if dy < 0 else 'b')
            length = FANOUT_LEN.get(name, QFN_FANOUT[ref][side])
            if abs(dx) > abs(dy):
                tip = MM(bb.GetLeft()) - length if dx < 0 else MM(bb.GetRight()) + length
                end = (round(tip / G) * G, py)
            else:
                tip = MM(bb.GetTop()) - length if dy < 0 else MM(bb.GetBottom()) + length
                end = (px, round(tip / G) * G)
            if name in FANOUT_LEN:
                B.add_track(name, 'seg', (px, py, end[0], end[1], W_SIG, 0), fixed=True)
            else:
                B.escape.setdefault(name, []).append(('seg', (px, py, end[0], end[1], W_SIG, 0)))
                B.escape_on.add(name)
            n += 1
    B.rebuild()
    log.append(f'QFN escapes: {n} ({sum(len(v) for v in B.escape.values())} reserved, the rest fixed bus stubs)')


FAN_DEBUG = []


def seg_len(items):
    return sum(math.hypot(d[2] - d[0], d[3] - d[1]) for k, d in items if k == 'seg')


def fanout_path(q, lane):
    """One dense-IC pin's planned way out: radial through the escape zone, a 45-degree jog to its lane, on to the via at
    the planned depth.  (points, items) with the via last, both on grid."""
    side, tip = q['side'], q['tip']
    out = -1 if side in 'lt' else 1
    jog = round((lane - q['along']) / G) * G
    r1 = round((tip + out * q['start']) / G) * G
    r2 = r1 + out * abs(jog)
    r3 = tip + out * q['depth']
    pts = [(q['px'], q['py'])]
    if side in 'lr':
        pts += [(r1, q['along']), (r2, q['along'] + jog), (r3, q['along'] + jog)]
    else:
        pts += [(q['along'], r1), (q['along'] + jog, r2), (q['along'] + jog, r3)]
    pts = [(round(x / G) * G, round(y / G) * G) for x, y in pts]
    items = [('seg', (x1, y1, x2, y2, W_SIG, 0)) for (x1, y1), (x2, y2) in zip(pts, pts[1:])
             if math.hypot(x2 - x1, y2 - y1) > 1e-6] + [('via', pts[-1])]
    return pts, items


def dense_fanout(B, log, ref):
    """Staggered via fan-out for every used pin of a dense IC (USB and SPI pins first, then north, south, east, west).
    USB pair pins keep their pair fan-out (a lane the fan stays out of), plane pins with a via already are skipped.
    Per side, the pins between pins already routed (the SPI buses) form segments; a segment's via positions are its
    pins spread to FANOUT_STEP along the side (centred on them), alternately in a near and a far row, so vias in a
    row are two steps apart and each far-row track passes through the middle of a near-row gap. Rows sit just
    beyond the widest jog. Pins with the widest jog are fanned first. The path and via are reserved for the pin's
    net (plane pins get them as copper), and the net may use them or not."""
    cfg = FANOUT_IC[ref]
    fp = B.board.FindFootprintByReference(ref)
    c = fp.GetPosition()
    cx, cy = MM(c.x), MM(c.y)
    pins, fixed_at = [], {s: [] for s in 'lrtb'}
    row = {s: [] for s in 'lrtb'}              # along-side positions of each side's pads (used or not)
    for pad in fp.Pads():
        if pad.GetNumber().isdigit() and (ref, pad.GetNumber()) not in EP_PADS:
            px, py = MM(pad.GetPosition().x), MM(pad.GetPosition().y)
            if abs(px - cx) > abs(py - cy):
                row['l' if px < cx else 'r'].append(py)
            else:
                row['t' if py < cy else 'b'].append(px)
    open_plane = {key for pn in PLANES for key in plane_open_pads(B, pn)}
    for pad in fp.Pads():
        name = pad.GetNetname()
        if not name or name.startswith('unconnected') or not pad.GetNumber().isdigit() or (ref, pad.GetNumber()) in EP_PADS:
            continue
        key = f'{ref}.{pad.GetNumber()}'
        if key in getattr(B, 'tied_pins', ()):
            continue                                  # tied to its cap's via inwards: no outward stub, no lane
        if key in FANOUT_SKIP:
            continue
        if name in PLANES and key not in open_plane:
            continue                                  # has its via already
        shapes = [sh for k, sh in B.pads.get(name, []) if k == key]
        p, bb = pad.GetPosition(), pad.GetBoundingBox()
        px, py = MM(p.x), MM(p.y)
        if abs(px - cx) > abs(py - cy):
            side = 'l' if px < cx else 'r'
            tip, along = (MM(bb.GetLeft()) if side == 'l' else MM(bb.GetRight())), py
        else:
            side = 't' if py < cy else 'b'
            tip, along = (MM(bb.GetTop()) if side == 't' else MM(bb.GetBottom())), px
        if name in FANOUT_LEN or name in B.pair_of or not shapes or len(terminals(B, name)) < 2 and name not in PLANES \
                or key in FANOUT_SURFACE:
            fixed_at[side].append(along)              # bus stubs / pairs / routed already: a lane the fan keeps out of
            continue
        pins.append(dict(side=side, along=along, tip=tip, name=name, key=key, shapes=shapes[0], px=px, py=py))
    plan = []
    for side in 'lrtb':
        sp = sorted((q for q in pins if q['side'] == side), key=lambda q: q['along'])
        segs, cur = [], []
        for q in sp:                                  # split at fixed lanes
            if cur and any(cur[-1]['along'] < f < q['along'] for f in fixed_at[side] + cfg.get('lanes', {}).get(side, [])):
                segs.append(cur)
                cur = []
            cur.append(q)
        if cur:
            segs.append(cur)
        lanes = cfg.get('lanes', {}).get(side, [])
        zone = cfg['zone'][side]
        ends = [q['along'] for q in pins if q['side'] == side] + fixed_at[side]
        for seg in segs:
            a = [q['along'] for q in seg]
            lo = max([f + 0.6 for f in fixed_at[side] if f < a[0]] + [f + PAIR_LANE for f in lanes if f < a[0]]
                     + [min(ends) - cfg['end'][side]])
            hi = min([f - 0.6 for f in fixed_at[side] if f > a[-1]] + [f - PAIR_LANE for f in lanes if f > a[-1]]
                     + [max(ends) + cfg['end'][side]])

            def spread(step):
                v = list(a)
                for i in range(1, len(v)):
                    v[i] = max(v[i], v[i - 1] + step)
                shift = sum(a) / len(a) - sum(v) / len(v)
                shift = min(max(shift, lo - v[0]), hi - v[-1])
                return [round((x + shift) / G) * G for x in v]
            # every jog must be done before the near row: shrink the step (not below the pin pitch) until it is
            jog_room = cfg['max'][side] - FANOUT_ROW_GAP - zone - 0.4

            def starts(v):
                # parallel 45-degree jogs 0.4 mm apart would sit 0.28 mm apart: pins jogging the same way start one
                # after the other, the outermost first, 0.1 mm apart (then they stay 0.35 mm apart)
                st = [0.0] * len(v)
                for sgn in (1, -1):
                    movers = sorted((i for i in range(len(v)) if (v[i] - a[i]) * sgn > G / 2),
                                    key=lambda i: -abs(v[i] - a[i]))
                    for r, i in enumerate(movers):
                        st[i] = r * 2 * G           # two grid steps: still clear once the diagonals land on grid cells
                return st

            def reach(v):      # jogs start 0.2 mm past the zone, clear of the neighbours' reserved lane ends
                return 0.2 + max(s + abs(x - y) for s, x, y in zip(starts(v), v, a))
            step = cfg['step'][side]
            v = spread(step)
            while step > FANOUT_STEP_MIN and (reach(v) > jog_room + 0.06 or v[-1] - v[0] > hi - lo + 0.06):
                step -= 0.025
                v = spread(step)
            st = starts(v)
            near = min(zone + reach(v) + 0.4, cfg['max'][side] - FANOUT_ROW_GAP)
            for i, q in enumerate(seg):
                depth = near + (FANOUT_ROW_GAP if i % 2 else 0.0)
                q.update(v=v[i], row=i % 2, depth=round(depth / G) * G, jog=abs(v[i] - a[i]), zone=zone,
                         start=zone + 0.2 + st[i], pitch=max(2 * step - 0.01, 1.05))
                plan.append(q)
    # Each pin's planned way out, as keep-out lines for the site search: once the lanes are a full VIA_LANE_SEP apart,
    # every one of them can carry a via, so no site may be put *on* a neighbour's lane (that is how U601.47 lost its way
    # out: pin 48's fallback site landed 0.25 mm from 47's lane).  Lanes closer together than that are left to the
    # placement order - no arrangement can give both of them a via.
    lanes_geo = [(q['key'], q['side'], list(zip(fanout_path(q, q['v'])[0], fanout_path(q, q['v'])[0][1:])))
                 for q in plan]
    lane_at = {q['key']: q['v'] for q in plan}

    def on_neighbour_lane(x, y, key, side):
        mine = lane_at.get(key)
        for k2, s2, segs2 in lanes_geo:
            if k2 == key or s2 != side:
                continue
            if mine is not None and abs(lane_at.get(k2, mine) - mine) < VIA_LANE_SEP - 1e-6:
                continue
            for (ax, ay), (bx, by) in segs2:
                if seg_seg_dist((x, y), (x, y), (ax, ay), (bx, by)) < VIA_LANE_SEP - 1e-6:
                    return True
        return False

    first = [q for q in plan if re.match(r'(.*_D[PM](_PIN)?|AT[12]_(MISO|MOSI|SCK|CS))$', q['name'])]
    order = list(first)
    # Per side, the pins at the *ends* of a segment go first and the middle ones last (outside-in): a pin in the middle
    # can jog either way, one at an end only inwards, and the end pins are the ones an earlier-placed neighbour's lane
    # boxes in (rev 9: SVC_SEL and U601.76/77/U1001.8 were the segment's outermost, and they were the ones left
    # without a via).  Signals before plane pins: a signal pin without a via is trapped for good, a plane pin can still
    # be dropped onto its plane by plane_fanout().
    for side in FANOUT_SIDES:
        sp = sorted((q for q in plan if q['side'] == side and q not in first), key=lambda q: q['along'])
        out_in = []
        while sp:
            out_in += [sp.pop(0)] + ([sp.pop()] if sp else [])
        # outside-in, then the same order again for the plane pins of that side
        order += ([q for q in out_in if q['name'] not in PLANES] + [q for q in out_in if q['name'] in PLANES])
    placed = {(side, r): [] for side in 'lrtb' for r in (0, 1)}
    n_res = n_cu = 0
    missing, lanes_only = [], []
    for qi, q in enumerate(order):
        side, name, tip = q['side'], q['name'], q['tip']
        out = -1 if side in 'lt' else 1
        # The planned path: radial through the escape zone, a 45-degree jog to the via, on to the via.  If it is blocked,
        # the same plan with a *shorter* radial and/or its lane nudged by a grid step or two: a pin on a crowded 0.4 mm
        # row is boxed in by the end of its own radial and by the diagonal of the pin below it (U601.47's radial ran
        # 0.283 mm from the corner where U601.48's reserved path steps up to clear R304 - 0.017 mm short of the 0.30 mm
        # two tracks need - and ending it 0.15 mm earlier put its jog 0.204 mm from U601.46's jog, 0.021 mm short of the
        # router's own threshold).  Ending the radial early *and* landing the lane 0.05 mm higher clears both.  Only then
        # the site search.
        tx = tip + out * q['depth'] if side in 'lr' else q['v']
        ty = q['v'] if side in 'lr' else tip + out * q['depth']
        items, ok = None, False
        for strict in (True, False):                # a reservation only holds space: 0.204 mm of copper clearance there
            for back, dl in [(b, d) for b in (0.0, 0.05, 0.10, 0.15, 0.20, 0.30, 0.40, 0.50, 0.65, 0.80)
                             for d in (0.0, -0.05, 0.05, -0.10, 0.10, -0.15, 0.15)]:
                cand = dict(q, start=max(q['start'] - back, 0.0))
                cpts, citems = fanout_path(cand, q['v'] + dl)
                if not any(math.hypot(cpts[-1][0] - vx, cpts[-1][1] - vy) < q['pitch']
                           for vx, vy in placed[(side, q['row'])]) \
                        and not any(abs(cpts[-1][0 if side in 'lr' else 1] - f) < PAIR_LANE
                                    for f in cfg.get('lanes', {}).get(side, [])) \
                        and not on_neighbour_lane(cpts[-1][0], cpts[-1][1], q['key'], side) \
                        and items_legal(B, name, [(name, k, d) for k, d in citems], strict=strict):
                    pts, items, ok = cpts, citems, True
                    break
                if items is None:
                    pts, items = cpts, citems      # keep the planned one for the report and the site search
            if ok:
                break
        if ok:
            FAN_DEBUG.append((q['key'], side, (round(tx, 2), round(ty, 2)), 'ok'))
            placed[(side, q['row'])].append(pts[-1])
            if name in PLANES:
                for kind, data in items:
                    B.add_track(name, kind, data)
                n_cu += 1
            else:
                B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (q['px'], q['py'])] + items
                B.escape_on.add(name)
                for kind, data in items:
                    B._add_dyn(name, kind, data)
                n_res += 1
            continue
        FAN_DEBUG.append((q['key'], side, 'planned path blocked', items_conflict(B, name, [(name, k, d) for k, d in items])))
        # any legal site near the planned one, outside the escape zone and clear of the IC's other fan-out vias
        spots = {}
        others = [v for vs in placed.values() for v in vs]
        # The stub keeps off the planned way out of the same-side pins still to come (as on_neighbour_lane does for the
        # sites): a later signal pin's whole path (radial, jog, lane), a later plane pin's radial only when this pin is
        # a signal - the plane pin needs no more than that straight exit to be dropped onto its plane afterwards, and
        # signals come first for that reason (see the order above).  The stub is also a *shortest* path (h_weight 1.0;
        # the detour check below compares it with the planned one).  Both used to hold by accident: fan_keep charged
        # FAN_COST in the pin's own chip's band, which scaled every step by 4 against the heuristic and made the search
        # near-optimal with a tie-break that ran straight out first.  Once fan_keep was fixed, U901.24's stub jogged at
        # the pin tips, 0.208 mm from U901.23's radial, and U801.23 / U901.23 (+3V3) lost their sites.
        later = {o['key']: o['name'] for o in order[qi + 1:] if o['side'] == side}
        keep_clear = [(ax, ay, bx, by) for k2, s2, segs2 in lanes_geo if k2 in later
                      for (ax, ay), (bx, by) in (segs2[:1] if name not in PLANES and later[k2] in PLANES else segs2)]
        R = NetRouter(B, name, W_SIG, (q['px'] - 10, q['py'] - 10, q['px'] + 10, q['py'] + 10), layers=(0,),
                      h_weight=1.0, avoid=keep_clear)
        path = None
        # (radius, shallowest depth a site may sit at).  The last pass exists because a deep lane can be shut by a part
        # across it while the pin's own row is still free close in: U601.48's lane at 137.20 runs under R304's pads, so
        # every site at the planned depth (x 155.65) is inside them and only a site just past the pad tip is legal.
        # Each pass is *searched*, not just collected: a set of deep sites that no track can reach used to stop the
        # shallower pass from ever being tried.
        for spot_r, min_depth in ((FANOUT_SPOT_R, q['zone'] + 0.6), (3.6, q['zone'] + 0.6), (3.6, 0.55),
                                  (4.8, 0.4), (6.0, 0.3), (7.5, 0.2)):
            n = int(spot_r / G)
            spots = {}
            for di in range(-n, n + 1):
                for dj in range(-n, n + 1):
                    if math.hypot(di, dj) * G > spot_r:
                        continue
                    x, y = round(tx / G) * G + di * G, round(ty / G) * G + dj * G
                    # in front of the side's pins: beyond the escape zone; in the corner space past the pin row's
                    # end, just clear of the pins
                    a = y if side in 'lr' else x
                    front = min(row[side]) - 0.3 <= a <= max(row[side]) + 0.3
                    if ((x - tip) * out if side in 'lr' else (y - tip) * out) < (min_depth if front else 0.3):
                        continue
                    if any(math.hypot(x - vx, y - vy) < FANOUT_VIA_GAP for vx, vy in others):
                        continue
                    if any(abs(a - f) < PAIR_LANE for f in cfg.get('lanes', {}).get(side, [])):
                        continue                     # a lane a pair runs through: keep the vias off it too
                    if on_neighbour_lane(x, y, q['key'], side):
                        continue                     # a via on a neighbouring pin's lane would trap that pin
                    if legal_via(B, x, y, name):
                        spots[(0, gi(y, Y0), gi(x, X0))] = (x, y)
            if spots:
                path = R.search(pad_cells(q['shapes'], layers=(0,)), set(spots), (tx, ty), max_exp=1_000_000)
                if path:
                    break
        if path is None:
            # GUARANTEE (rev 9, a hard rule): every pad that needs a fan-out gets a stub *and* a via site.  The rows above
            # can all be full - a part across the lane, a pair through the band - so the last word is a cell-by-cell scan
            # of the whole side's band (0.30 mm to 2.6 mm past the tips, 2 mm past the row's ends), nearest cell first,
            # with the neighbour-lane veto *dropped*: a pin with no via is dead for good, a neighbour's lane that ends up
            # 0.2 mm crowded is not.  Only the IC's other fan-out vias and the real copper are respected.
            band = []
            a_lo, a_hi = min(row[side]) - 2.0, max(row[side]) + 2.0
            for da in range(int((a_hi - a_lo) / G) + 1):
                a = round((a_lo + da * G) / G) * G
                for dp in range(int(2.3 / G) + 1):
                    dep = round((q['zone'] + 0.30 + dp * G) / G) * G
                    x, y = (round((tip + out * dep) / G) * G, a) if side in 'lr' else (a, round((tip + out * dep) / G) * G)
                    d = math.hypot(x - q['px'], y - q['py'])
                    band.append((d, x, y))
            band.sort()
            for d, x, y in band:
                if any(math.hypot(x - vx, y - vy) < FANOUT_VIA_GAP for vx, vy in others):
                    continue
                if any(abs((y if side in 'lr' else x) - f) < PAIR_LANE
                       for f in cfg.get('lanes', {}).get(side, [])):
                    continue                     # a hand-set pair lane: the one thing a reserved via may not sit on
                if not legal_via(B, x, y, name):
                    continue
                p2 = R.search(pad_cells(q['shapes'], layers=(0,)), {(0, gi(y, Y0), gi(x, X0))}, (x, y),
                              max_exp=200_000)
                if p2:
                    spots, path = {(0, gi(y, Y0), gi(x, X0)): (x, y)}, p2
                    break
        FAN_DEBUG.append((q['key'], side, (round(tx, 2), round(ty, 2)), 'no legal spot' if not spots else
                          ('no path' if not path else 'ok')))
        if not path:
            # No via site for this pin: keep its way out anyway, as a lane-only reservation (added after the whole loop,
            # so it cannot take a site from a pin that has one).  A pin with no reservation at all is the one the
            # signal phase cannot rescue - rev 9 measured 15 of them (U601.49/50/51, U701.25/27, U801/U901.26/27,
            # U1001.2/5/6/7/9/10/11, U1101.8), and the nets that needed those pins were walled in by the very next net
            # routed past their exit (VSNS_PWR by U601.48's fan-out via 0.7 mm from R304.1, H0_CFG1 by HUB0_RST's lane
            # through the 1 mm funnel beside U701.25).  The straight radial run is what every pin has; the net leaves
            # along it and turns where it ends.
            if name not in PLANES:
                lane_end = ((round((tip + out * q['zone']) / G) * G, q['py']) if side in 'lr'
                            else (q['px'], round((tip + out * q['zone']) / G) * G))
                lanes_only.append((q, [('seg', (q['px'], q['py'], lane_end[0], lane_end[1], W_SIG, 0))]))
            missing.append(q['key'])
            continue
        vx, vy = spots[path[-1]]
        items_fb = path_to_tracks(path, W_SIG)
        if seg_len(items_fb) > seg_len(items) + 1.5:     # no winding detours (a plane pin's via stays close)
            FAN_DEBUG.append((q['key'], side, (round(vx, 2), round(vy, 2)), 'no path'))
            missing.append(q['key'])
            continue
        placed[(side, q['row'])].append((vx, vy))
        items = items_fb + [('via', (vx, vy))]
        if name in PLANES:
            for kind, data in items:
                B.add_track(name, kind, data)
            n_cu += 1
        else:
            B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (q['px'], q['py'])] + items
            B.escape_on.add(name)
            for kind, data in items:
                B._add_dyn(name, kind, data)
            n_res += 1
    for q, lane in lanes_only:                 # no via site: keep the pin's way out as a lane-only reservation
        name = q['name']
        if items_legal(B, name, [(name, k, d) for k, d in lane], strict=False):
            B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (q['px'], q['py'])] + lane
            B.escape_on.add(name)
            for kind, data in lane:
                B._add_dyn(name, kind, data)
    B.rebuild()
    log.append(f'{ref} fan-out: {n_res} pins with a reserved via, {n_cu} plane pins with their via, no site for {missing}'
               + (f', {len(lanes_only)} of them keep a lane' if lanes_only else ''))
    if (VIA_DEBUG and ref in ('U801', 'U901')) or os.environ.get('ROUTE_FAN_DEBUG') in (ref, 'all'):
        for e in FAN_DEBUG:
            print('    fan', *e, flush=True)
        for q in plan:
            print(f"    plan {q['key']:<9s} side {q['side']} along {q['along']:7.2f} lane {q['v']:7.2f} "
                  f"depth {q['depth']:5.2f} row {q['row']} jog {q['jog']:5.2f} start {q['start']:5.2f}", flush=True)
        for s in 'lrtb':
            for r in (0, 1):
                if placed[(s, r)]:
                    print(f'    {ref} side {s} row {r} vias: {[(round(v[0], 2), round(v[1], 2)) for v in placed[(s, r)]]}',
                          flush=True)
    print(log[-1], flush=True)


def pad_escapes(B, log, length=1.5):
    """A way out for the pads of the parts below, the same way a dense IC's pins get one: a reserved straight run of
    `length` plus a via site, held for the pad's net while that net is unrouted, so a net routed earlier cannot
    close it off.  'edge' parts escape away from the nearest board edge (a status LED's pads sit 0.5 mm from the
    front edge, its only other option is the board edge), 'radial' parts away from their own centre.  The hubs'
    strap and control pins are reserved *now* because the upstream pair's westward run is routed over them later."""
    # a part with a PAD_ESCAPE_PINS entry escapes those pins only (0.21.0: the TPS2121s are in both tables, and until
    # now every pin of theirs got a radial escape - the four divider taps too, whose vias at y -2.65 then sat 0.2 mm
    # from the planned tap lines and every OV tap was refused: "OV_PC1: rail lane not laid")
    jobs = [(kind, ref, None) for kind, refs in PAD_ESCAPE.items() for ref in refs if ref not in PAD_ESCAPE_PINS]
    jobs += [('radial', ref, pins) for ref, pins in PAD_ESCAPE_PINS.items()]
    n = 0
    for kind, ref, pins in jobs:
        fp = B.board.FindFootprintByReference(ref)
        if fp is None:
            continue
        c = fp.GetPosition()
        cx, cy = MM(c.x), MM(c.y)
        for pad in fp.Pads():
            if pins is not None and pad.GetNumber() not in pins:
                continue
            name = pad.GetNetname()
            if not name or name.startswith('unconnected') or name in PLANES or name in B.pair_of or mate_of(name):
                continue                     # planes get a via from plane_fanout, pairs have their own corridors
            if (ref, pad.GetNumber()) in EP_PADS:
                continue
            p = pad.GetPosition()
            px, py = MM(p.x), MM(p.y)
            if kind == 'edge':
                d = min((px - X0, (1.0, 0.0)), (X1 - px, (-1.0, 0.0)),
                        (py - Y0, (0.0, 1.0)), (Y1 - py, (0.0, -1.0)))[1]
            else:
                dx, dy = px - cx, py - cy
                d = (1.0 if dx > 0 else -1.0, 0.0) if abs(dx) >= abs(dy) else (0.0, 1.0 if dy > 0 else -1.0)
            ex = round((px + d[0] * length) / G) * G
            ey = round((py + d[1] * length) / G) * G
            items = [('seg', (px, py, ex, ey, W_SIG, 0)), ('via', (ex, ey))]
            B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (px, py)] + items
            B.escape_on.add(name)
            for k, dd in items:
                B._add_dyn(name, k, dd)
            n += 1
    for (ref, num), (sx, sy, vx, vy) in list(PAD_ESCAPE_INWARD.items()) + list(PAD_ESCAPE_TO.items()):
        # a pad whose only way out is a via: into its own part (U301.5) or into a pocket an earlier net would close
        # (U201.5, R303.2 - see the tables)
        fp = B.board.FindFootprintByReference(ref)
        if fp is None:
            continue
        for pad in fp.Pads():
            if pad.GetNumber() != num:
                continue
            name = pad.GetNetname()
            p = pad.GetPosition()
            px, py = MM(p.x), MM(p.y)
            ex = round((px + vx) / G) * G
            ey = round((py + vy) / G) * G
            items = [('seg', (round((px + sx) / G) * G, round((py + sy) / G) * G, ex, ey, W_SIG, 0)), ('via', (ex, ey))]
            B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (px, py)] + items
            B.escape_on.add(name)
            for k, dd in items:
                B._add_dyn(name, k, dd)
            n += 1
    for (ref, num), pts in PAD_ESCAPE_PATH.items():
        # a pad whose way out is a bend: the same reservation, as the polyline from the pad to the via (U601.48)
        fp = B.board.FindFootprintByReference(ref)
        if fp is None:
            continue
        for pad in fp.Pads():
            if pad.GetNumber() != num:
                continue
            name = pad.GetNetname()
            p = pad.GetPosition()
            px, py = round(MM(p.x) / G) * G, round(MM(p.y) / G) * G
            apath, with_via = pts, True
            if isinstance(pts, tuple):                      # (points, False): the corridor is wide enough for the
                apath, with_via = pts[0], bool(pts[1])       # track but not for a via - the net routes on from its end
            way = [(px, py)] + [(round(x / G) * G, round(y / G) * G) for x, y in apath]
            items = [('seg', (x1, y1, x2, y2, W_SIG, 0)) for (x1, y1), (x2, y2) in zip(way, way[1:])]
            if with_via:
                items.append(('via', way[-1]))
            B.escape[name] = [it for it in B.escape.get(name, []) if it[1][:2] != (px, py)] + items
            B.escape_on.add(name)
            for k, dd in items:
                B._add_dyn(name, k, dd)
            n += 1
    B.rebuild()
    log.append(f'pad escapes: {n} (connectors, LEDs and their caps, the power path)')


def pin_cap_links(B, log):
    """Tie every bottom-side decoupling cap to the pin it decouples, as *fixed* copper (rev 9, 2026-10-26).

    A cap under the chip is pointless if the pin and the cap only meet in the In2 plane: the pin's escape via goes
    wherever the fan-out has room, the cap's via goes wherever the plane fan-out finds a site, and the loop between them
    is the plane - the cap ends up decoupling "the rail", not that pin.  Here the pin's own line runs straight to a via
    in the bare-laminate gap between the pin's pad and the cap's pad (gen_pcb.py leaves 1.1 mm: 0.6 via + 2 x 0.15
    clearance + 0.2 margin), and that via drops straight onto the cap's pad on B.Cu:

        chip pin (F.Cu) --0.8 mm--> via --> 0.7 mm --> cap pad (B.Cu),   plane = the return path

    All three items are fixed copper added in step 1, so no later phase can rip them up, and plane_fanout() finds the
    via already in place instead of choosing an arbitrary +3V3 site.  The cap-to-pin pairing is written by gen_pcb.py
    to tools/build/pin_caps.json; without that file nothing happens (an older board still routes as before).
    """
    # one file per board (gen_pcb.py PIN_CAPS_FILE): pin_caps.json for the KVM, pin_caps_<board>.json for a box
    fname = 'pin_caps.json' if BOARD_NAME == 'kvm' else f'pin_caps_{BOARD_NAME}.json'
    path = os.path.join(HERE, 'tools', 'build', fname)
    if not os.path.exists(path):
        log.append(f'pin-cap ties: no pairing file (gen_pcb.py writes tools/build/{fname})')
        return 0
    try:
        pairs = json.load(open(path))
    except Exception as e:                                  # a half-written file must not stop a run
        log.append(f'pin-cap ties: unreadable pairing file ({e})')
        return 0
    n, missed, ties = 0, [], []
    B.tied_pins = getattr(B, 'tied_pins', set())
    for cap, info in sorted(pairs.items()):
        chip, pin, net = info.get('chip'), info.get('pin'), info.get('net')
        cfp, rfp = B.board.FindFootprintByReference(chip), B.board.FindFootprintByReference(cap)
        if cfp is None or rfp is None:
            missed.append(f'{cap}: footprint missing')
            continue
        pad = next((p for p in cfp.Pads() if p.GetNumber() == pin), None)
        cpad = next((p for p in rfp.Pads() if p.GetNetname() == net), None)
        if pad is None or cpad is None:
            missed.append(f'{cap}: pad missing')
            continue
        if rfp.GetLayer() != pcbnew.B_Cu:
            missed.append(f'{cap}: not on B.Cu')
            continue
        # the cap sits under the chip, so the tie is the short way round inside the package:
        #
        #     chip pin (F.Cu) --0.8 mm--> via (in the bare-laminate gap) --> 0.7 mm --> cap pad (B.Cu)
        #
        # with the In2 plane as the return path.  The pin, that via and its capacitor are then one copper island, so
        # the cap decouples *this pin* rather than the rail as a whole (rev 9, 2026-10-26).
        c = cfp.GetPosition()
        cx, cy = MM(c.x), MM(c.y)
        pp, qq = pad.GetPosition(), cpad.GetPosition()
        px, py, qx, qy = MM(pp.x), MM(pp.y), MM(qq.x), MM(qq.y)
        dx, dy = px - cx, py - cy
        n_ = ((1.0, 0.0) if dx > 0 else (-1.0, 0.0)) if abs(dx) >= abs(dy) else ((0.0, 1.0) if dy > 0 else (0.0, -1.0))
        pb, qb = pad.GetBoundingBox(), cpad.GetBoundingBox()
        pin_half = 0.5 * (MM(pb.GetWidth()) * abs(n_[0]) + MM(pb.GetHeight()) * abs(n_[1]))
        cap_half = 0.5 * (MM(qb.GetWidth()) * abs(n_[0]) + MM(qb.GetHeight()) * abs(n_[1]))
        planned = SPEC.get('tie_vias', {}).get(f'{chip}.{pin}') if SPEC else None
        if info.get('via') or planned:
            # the hubs' VDD33 caps (gen_pcb.py HUB_PIN_CAPS): the cap lies radially under its pin on B.Cu and the via
            # sits just past the pin tip - pin -> F.Cu -> via -> B.Cu -> cap pad.  The spot is gen_pcb's; if it is not
            # legal here the via moves outwards along the pin's axis (it must stay in line with the pin and the cap).
            # A board's planned spot (SPEC['tie_vias'], 2026-12-01: the box's lanes are laid out round it) is taken
            # as it is or not at all - moved, it would sit in a lane's planned way
            # a planned spot may name a knee too, (vx, vy, kx, ky): the tie runs pin -> knee -> via on F.Cu, so it can
            # leave the pin straight between two lanes' escapes before it turns to the via
            vx0, vy0 = (planned or info['via'])[:2]
            knee = tuple(planned[2:4]) if planned and len(planned) >= 4 else None
            ks = (0,) if planned else range(5)
            site = next(((round((vx0 + n_[0] * k * G) / G) * G, round((vy0 + n_[1] * k * G) / G) * G) for k in ks
                         if legal_via(B, vx0 + n_[0] * k * G, vy0 + n_[1] * k * G, net, qfn_ok=bool(planned))),
                        None)
            if site is None:
                missed.append(f'{cap}: no via site past {chip}.{pin} at ({vx0:.2f}, {vy0:.2f})'
                              + (' (the planned spot is not legal)' if planned else ''))
                continue
            vx, vy = site
            if knee:
                B.add_track(net, 'seg', (px, py, knee[0], knee[1], W_SIG, 0), fixed=True)
                B.add_track(net, 'seg', (knee[0], knee[1], vx, vy, W_SIG, 0), fixed=True)
            else:
                B.add_track(net, 'seg', (px, py, vx, vy, W_SIG, 0), fixed=True)
            B.add_track(net, 'via', (vx, vy), fixed=True)
            B.add_track(net, 'seg', (vx, vy, qx, qy, W_SIG, 1), fixed=True)
            ties.append((cap, chip, pin, round(math.hypot(vx - px, vy - py) + math.hypot(qx - vx, qy - vy), 2),
                         'planned via' if planned else 'via past the pin'))
            B.tied_pins.add(f'{chip}.{pin}')
            n += 1
            continue
        dxc, dyc = qx - px, qy - py
        Ld = math.hypot(dxc, dyc)
        if Ld < 1e-9:
            missed.append(f'{cap}: cap centre on the pin')
            continue
        d_ = (dxc / Ld, dyc / Ld)                                   # pin -> cap (inside the body or out past the edge)
        gap = Ld - pin_half - cap_half
        if gap < VIA_D + 2 * CLR:
            missed.append(f'{cap}: gap {gap:.2f} mm beside {chip}.{pin}')
            continue
        t_ = (-d_[1], d_[0])
        site = None
        # sideways first, then also *along* the gap where it is long enough: two pins at a package corner (AT32 #1's
        # pins 1 and 48) put their caps' vias at the same inside corner, and the second used to find no site at all
        # ("C1003: no via site in the 1.91 mm gap beside U1001.48" - C1001's via sat 0.32 mm away)
        slack = gap / 2 - (VIA_D / 2 + CLR)
        alongs = [a for a in (0.0, 0.15, -0.15, 0.3, -0.3, 0.45, -0.45) if abs(a) <= slack + 1e-6]
        for lat in (0.0, 0.1, -0.1, 0.2, -0.2, 0.3, -0.3, 0.4, -0.4, 0.5, -0.5, 0.65, -0.65):
            for al in alongs:
                vx = round((px + d_[0] * (pin_half + gap / 2 + al) + t_[0] * lat) / G) * G
                vy = round((py + d_[1] * (pin_half + gap / 2 + al) + t_[1] * lat) / G) * G
                if legal_via(B, vx, vy, net, qfn_ok=True):
                    site = (vx, vy, lat)
                    break
            if site:
                break
        if site is None:
            missed.append(f'{cap}: no via site in the {gap:.2f} mm gap beside {chip}.{pin}')
            continue
        vx, vy, lat = site
        B.add_track(net, 'seg', (px, py, vx, vy, W_SIG, 0), fixed=True)
        B.add_track(net, 'via', (vx, vy), fixed=True)
        B.add_track(net, 'seg', (vx, vy, qx, qy, W_SIG, 1), fixed=True)
        ties.append((cap, chip, pin, round(gap, 2), ''))
        B.tied_pins.add(f'{chip}.{pin}')
        n += 1
    B.rebuild()
    log.append(f'pin-cap ties: {n} pin(s) wired straight to their cap ({len(pairs)} pairings)')
    for cap, chip, pin, dd, how in ties:
        log.append(f'  tie {cap} -> {chip}.{pin}: ' + (f'{dd:.2f} mm pin -> via -> cap, {how}' if how
                                                   else f'{dd:.2f} mm gap, via in it'))
    for m in missed:
        log.append(f'  pin-cap tie skipped: {m}')
    return n


def ep_vias(B, log):
    n_added = 0
    for (ref, num), n in EP_PADS.items():
        pad = B.padobj[f'{ref}.{num}'][0][0]
        p = pad.GetPosition()
        cx, cy = MM(p.x), MM(p.y)
        if isinstance(n, tuple):        # (columns, rows) over a rectangular pad, as it lies on the board
            (nx, ny), bb = n, pad.GetBoundingBox()
            sx, sy = MM(bb.GetWidth()), MM(bb.GetHeight())
        else:                           # n x n over a square pad
            nx = ny = n
            sx = sy = MM(pad.GetSize(pcbnew.F_Cu).x)
        px = (sx - 0.9) / (nx - 1) if nx > 1 else 0.0
        py = (sy - 0.9) / (ny - 1) if ny > 1 else 0.0
        for a in range(nx):
            for b in range(ny):
                x = round((cx - (sx - 0.9) / 2 * (nx > 1) + a * px) / G) * G
                y = round((cy - (sy - 0.9) / 2 * (ny > 1) + b * py) / G) * G
                B.add_track('GND', 'via', (x, y), fixed=True)
                n_added += 1
    log.append(f'exposed-pad GND vias: {n_added}')


# ── differential pairs ────────────────────────────────────────────────────────
def unit(v):
    L = math.hypot(*v)
    if L < 1e-9:
        # A zero-length step has no direction.  route_pair() asks for the direction of the run it just laid to aim the
        # next end-run; a path whose last two points coincide (a reserved cell reached exactly where the stub ended,
        # which the fan-out's guarantee pass can now produce) must not crash the run - no turn is the right answer.
        return (0.0, 0.0)
    return (v[0] / L, v[1] / L)


def left_of(d):
    """Left-hand normal of travel direction d in board coordinates (y down, viewed from the top)."""
    return (d[1], -d[0])


def pad_terminal(B, ref, pnum, nnum):
    """Pair terminal at two pads of one footprint: (centre P, centre N, outward direction, pads)."""
    pp, _ = B.padobj[f'{ref}.{pnum}'][0]
    pn, _ = B.padobj[f'{ref}.{nnum}'][0]
    fp = pp.GetParentFootprint()
    cb = fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
    ccx, ccy = MM(cb.GetCenter().x), MM(cb.GetCenter().y)
    a = pp.GetPosition()
    b = pn.GetPosition()
    mx, my = (MM(a.x) + MM(b.x)) / 2, (MM(a.y) + MM(b.y)) / 2
    vx, vy = mx - ccx, my - ccy
    dx, dy = abs(MM(a.x) - MM(b.x)), abs(MM(a.y) - MM(b.y))
    if dx > dy and dx > 0.05:
        # The pair runs along one axis: it sits on the edge perpendicular to it, so the way out is the signed
        # chip-centre offset along that other axis.  The tie-break below picks the larger axis of the midpoint offset,
        # which sends a lane pair out through the chip when its midpoint happens to be far out along the pair axis
        # (Type B's mux, whose north-edge lane pads run 2.0 mm east of the courtyard centre: out came out east and the
        # stubs ran through the lane field, failing every one of that edge's pairs).
        out = (0, 1 if vy > 0 else -1)
    elif dy > dx and dy > 0.05:
        out = (1 if vx > 0 else -1, 0)
    else:
        out = (1 if vx > 0 else -1, 0) if abs(vx) >= abs(vy) else (0, 1 if vy > 0 else -1)
    return (MM(a.x), MM(a.y)), (MM(b.x), MM(b.y)), out, (pp, pn)


def padpair_terminal(B, refP, pnumP, refN, pnumN, out=None):
    """Pair terminal whose two pads sit on *two* footprints.  The RP2354B's USB pair is split by its 27R series resistors
    (R503/R504, which the RP2350 requires), so the section from those resistors to the switch has one line per part and no
    single footprint offers both.  Same geometry as pad_terminal, with the outward direction taken away from the two
    parts' centroid.

    ``out`` overrides that direction, and it is needed wherever the centroid does not decide it: R707/R708 and R503/R504
    are stacked *along* the pair axis (their pads' midpoint sits within 0.02 mm of the two courtyards' centroid), so the
    tie-break there hangs on that 0.02 mm - and it picks the side away from the other end of the link, which is the one
    direction the pair cannot leave in.  A link that knows where it is going passes the direction instead.
    """
    pp, _ = B.padobj[f'{refP}.{pnumP}'][0]
    pn, _ = B.padobj[f'{refN}.{pnumN}'][0]
    a, b = pp.GetPosition(), pn.GetPosition()
    if out is None:
        c = []
        for p in (pp, pn):
            cb = p.GetParentFootprint().GetCourtyard(pcbnew.F_CrtYd).BBox()
            c.append((MM(cb.GetCenter().x), MM(cb.GetCenter().y)))
        ccx, ccy = (c[0][0] + c[1][0]) / 2, (c[0][1] + c[1][1]) / 2
        mx, my = (MM(a.x) + MM(b.x)) / 2, (MM(a.y) + MM(b.y)) / 2
        vx, vy = mx - ccx, my - ccy
        dx, dy = abs(MM(a.x) - MM(b.x)), abs(MM(a.y) - MM(b.y))
        if dx > dy and dx > 0.05:
            out = (0, 1 if vy > 0 else -1)
        elif dy > dx and dy > 0.05:
            out = (1 if vx > 0 else -1, 0)
        else:
            out = (1 if vx > 0 else -1, 0) if abs(vx) >= abs(vy) else (0, 1 if vy > 0 else -1)
    return (MM(a.x), MM(a.y)), (MM(b.x), MM(b.y)), out, (pp, pn)


def pad_reach(pad, out):
    """Distance from the pad centre to its outer edge along out."""
    s = pad.GetSize(pcbnew.F_Cu)
    a = math.radians(pad.GetOrientationDegrees())
    sx, sy = MM(s.x), MM(s.y)
    hx = abs(sx / 2 * math.cos(a)) + abs(sy / 2 * math.sin(a))
    hy = abs(sx / 2 * math.sin(a)) + abs(sy / 2 * math.cos(a))
    return hx if out[0] else hy


def fanout(term):
    """Stubs from the two pads to the pair's start: returns (escape point, stubs P, stubs N, sideP, stub layers)."""
    if len(term) == 5:
        pP, pN, out, pads, layers = term
    else:
        pP, pN, out, pads = term
        layers = (0, 0)
    mid = ((pP[0] + pN[0]) / 2, (pP[1] + pN[1]) / 2)
    nl = left_of(out)
    sP = 1 if (pP[0] - mid[0]) * nl[0] + (pP[1] - mid[1]) * nl[1] > 0 else -1
    reach = max(pad_reach(pads[0], out), pad_reach(pads[1], out)) if pads else 0.0
    half = math.hypot(pP[0] - mid[0], pP[1] - mid[1])
    lat = max(half - PAIR_O, 0.0)
    straight = reach + 0.1
    if pads and pads[0].GetParentFootprint().GetValue() == 'USBLC6-2SC6':
        # Room for the via of the pin that sits *between* the two lines, so the pair's stubs can fan past it.  Whether
        # that pin gets a via there at all is a per-footprint question, not a net-class one:
        #   - a plane pin gets one (the `between` rule / plane_fanout), as on the ESDs' 3/1 pair, where pin 2 is GND;
        #   - a non-plane pin only gets one if its footprint is on the pad_escapes list *and* that escape comes out the
        #     same side the pair leaves.  The port ESDs U1301/U1401/U1501 are listed, and their pin 5 (VBUS_KB/...)
        #     escapes radially - which for that pad is the pair's own side - so its 1.5 mm stub and via land in the
        #     pair's corridor: without the room the stubs reach it only 0.46 mm away where the via plus clearance needs
        #     0.5 mm (measured: PAIR FAIL KB_DP/KB_DM "(111.50,156.30) blocked by ['KB_DM', 'VBUS_KB']", likewise MS
        #     and OT - three ports, six links).
        #   - U301 is not on that list (nothing leaves that way), so its pair on 4/6 must not take the room: its
        #     escape would reach 2.26 mm and run into Hub-0's north pad row, and SVC_DP cannot route at all
        #     ("no pair path from (0, 272, 842) to (0, 368, 1200)").  That is the rev-8 regression this rule fixes.
        fp = pads[0].GetParentFootprint()
        mx = (pads[0].GetPosition().x + pads[1].GetPosition().x) / 2
        my = (pads[0].GetPosition().y + pads[1].GetPosition().y) / 2
        between = min(fp.Pads(), key=lambda p: (p.GetPosition().x - mx) ** 2 + (p.GetPosition().y - my) ** 2)
        via_beside = between.GetNetname() in PLANES
        if not via_beside and fp.GetReference() in PAD_ESCAPE_SET:
            c = fp.GetPosition()
            dx = MM(between.GetPosition().x) - MM(c.x)
            dy = MM(between.GetPosition().y) - MM(c.y)
            d = ((1, 0) if dx > 0 else (-1, 0)) if abs(dx) >= abs(dy) else ((0, 1) if dy > 0 else (0, -1))
            via_beside = d == (int(out[0]), int(out[1]))
        if via_beside:
            straight += 0.5
    # rev 9, 2026-10-26: the ESDs' escape neck went down and 2-3 mm wider, so that the middle pin of each ESD can
    # get out below it.  U1301, U1401 and U1501 had a straight run of USB wires before the lines converge, U101,
    # U301 and U201 did not (their top straight run was longer than the bottom one); the neck was then balanced
    # so that U301, U201 and U101 match U1401, U1301 and U1101:
    # The 0.5 mm above is granted only where a via sits *between* the pair's two lines.  On the input ESDs' north pair
    # that is pin 2 (GND, a plane pin, always gets one) - hence reach+0.6 = 1.26 mm there - while their south pair
    # straddles pin 5 (the port's VBUS), whose escape goes north into the slot (PAD_ESCAPE_INWARD), so that side had no
    # room at all and converged after 0.76 mm, right under the ESD.  ESD_NECK gives those three south pairs the very
    # same 0.5 mm the output ports' ESDs get, so all six ESDs read alike: both lines leave the 4/6 pads 1.90 mm apart,
    # run 1.26 mm straight and only then turn in (measured before: 0.76 mm below U101/U301 against 1.26 mm above them).
    if pads and out == (0, 1):
        straight += ESD_NECK.get(pads[0].GetParentFootprint().GetReference(), 0.0)
    esc_d = straight + lat + 0.15
    esc_d = math.ceil(esc_d / G) * G
    esc = (round((mid[0] + out[0] * esc_d) / G) * G, round((mid[1] + out[1] * esc_d) / G) * G)
    stubs = {}
    for name, p, s in (('P', pP, sP), ('N', pN, -sP)):
        a = (p[0] + out[0] * straight, p[1] + out[1] * straight)
        e = (esc[0] + nl[0] * s * PAIR_O, esc[1] + nl[1] * s * PAIR_O)
        b = (e[0] - out[0] * 0.15, e[1] - out[1] * 0.15)
        # 45-degree jog from a to b: move along out by the lateral distance
        latd = (b[0] - a[0]) * nl[0] + (b[1] - a[1]) * nl[1]
        alongd = (b[0] - a[0]) * out[0] + (b[1] - a[1]) * out[1]
        k = (a[0] + out[0] * (alongd - abs(latd)), a[1] + out[1] * (alongd - abs(latd)))
        pts = [p, a, k, b, e]
        clean = [pts[0]]
        for q in pts[1:]:
            if math.hypot(q[0] - clean[-1][0], q[1] - clean[-1][1]) > 1e-4:
                clean.append(q)
        stubs[name] = clean
    return esc, stubs['P'], stubs['N'], sP, layers


ESD_NECK = {'U101': 0.5, 'U201': 0.5, 'U301': 0.5, 'U401': 0.5}   # extra straight stub below the input ESDs' 4/6 pair, mm: the
#                                                      same 0.5 mm the output ports' ESDs get from the via-room rule
#                                                      (so all six ESDs run 1.26 mm straight before the pair turns in)
PAIR_END_RUN = 4         # straight centre-line cells where a pair meets its fan-out stubs (offset lines meet them square)
PAIR_VIA_RUN = 15        # straight cells before and after a lane via pair, so both vias sit square to the pair
# longer straight runs at some pair ends (P net, 'A' / 'B' end): Hub-0's Other pair leaves the hub 0.5 mm straight, so
# its run east under the hub's port-4 pins leaves room for both of their lines.  H0_MS is the other way round: its A end
# is the mouse switch's west pins, whose pair has to turn north 1.35 mm out, and with the default 4 cells the west run
# was so short that offset_polyline()'s mitre at the 45-degree entry collapsed both lines onto one point - the row then
# put the P via 0.15 mm from its own partner ("lines only -0.150 mm apart at (144.25,153.97)"); 0.5 mm of straight run
# keeps both lines apart until the turn, and H0_MS routes (P 48.91 / N 48.88 mm, skew 0.02 mm, 6 vias).
PAIR_END_RUNS = {('H0_MS_DP', 'A'): 10,
                 # Rev 8, third configuration (switch at (140,114) rot 270): both channel pairs leave its west side and
                 # turn immediately to wrap round the chip, and SVC's own A end is the switch - with the default 4 cells
                 # the turn sits on the escape and the offset lines fold (measured "lines only 0.141 mm apart at
                 # (139.17,115.49)", and the same for H0_UP at (138.59,113.09)).  0.5 mm of straight run gives the turn
                 # its room.
                 # Both keys of SVC_DP are needed because the two SVC links share the net name, and they meet different
                 # ends of the ESD: the switch's link arrives on pads 4/6 (south) and needs the run there, while the
                 # connector's link arrives on pads 3/1 (north) and must *not* have it.  With 0.5 mm of straight run
                 # into its crossover zone the pair cannot also start 0.5 mm east of the connector's centre line, so it
                 # ran past the zone and came back - the roundabout the two PC links never had (rev 9, measured: 38
                 # cells, P 1.78 mm / N 1.19 mm, skew 0.59 mm against J101 -> U101's 20 cells, 0.93 / 0.93, skew 0.00).
                 # Its A end, the connector, takes the default run as well since 0.15.0: with 10 cells it failed in every
                 # run from 0.12.0 on, "lines only 0.050 mm apart at (160.25,109.36)" (hidden until 0.15.0 by a verdict
                 # keyed by net, see pair_failed); with 4 it routes exactly as the two PC links do, 20 cells, P 0.93 /
                 # N 0.93 mm, skew 0.00 mm (2026-11-07).  The rev-9 measurement that had asked for 10 ("lines only 0.142
                 # mm apart") predates the ESDs' move north.
                 # 0.21.0: the SVC link runs S_RP -> S_PC (U701.1/2 -> U404.1/2) and both switches' channel pairs leave
                 # their pins the same way; the J301 -> U301 pair is PC3's own now and takes the default, as PC1's
                 ('SVC_DP', 'A'): 10, ('SVC_DP', 'B'): 10, ('H0_UP_DP', 'A'): 10, ('AT2_FS_DP', 'A'): 10}


def straight_cells(R, cell, d, k):
    """The k cells on from cell (L, j, i) along direction d, if the fat line is free on all of them (else None)."""
    L, j, i = cell
    di, dj = (d[0] > 0) - (d[0] < 0), (d[1] > 0) - (d[1] < 0)
    out = []
    for n in range(1, k + 1):
        jj, ii = j + n * dj, i + n * di
        if not (R.j0 <= jj < R.j1 and R.i0 <= ii < R.i1) or not R.free[L][jj - R.j0, ii - R.i0]:
            return None
        out.append((L, jj, ii))
    return out


def unloop(pts, close=None):
    """Drop a loop from a centre line: a stretch that leaves a point and comes back onto it.

    The leg search keeps the travel *direction* in its state, and at a waypoint that is close to the start cell it can
    answer with a tight loop - arrive from the east travelling west, then turn a full circle so that it reaches the
    waypoint heading south-west.  Measured (H0_MS's first waypoint, 0.5 mm from U1402's pad row): eleven centre
    points over 0.15 mm, (144.38,153.75) (144.33,153.80) (144.32,153.85) (144.35,153.88) (144.40,153.88)
    (144.43,153.85) (144.43,153.78).  The offset lines of such a centre fold onto each other, and the pair was then
    rejected with "lines only -0.150 mm apart at (142.83,152.32)".

    A loop is not copper: two points of one layer's centre line closer than the pair's own width mean the fat centre
    line overlaps itself, which the leg search's own clearance test forbids cell by cell - so it can only be the
    artefact above, and cutting it out leaves the cells that remain (all still free) and the 45-degree turn the
    waypoint asked for.  smooth_turns() then straightens the short joining segment this can leave behind.
    """
    close = close or PAIR_S
    out = list(pts)
    for _ in range(len(out)):                   # one loop at a time, until none is left
        cut = None
        for a in range(len(out) - 3):
            for b in range(a + 3, len(out)):    # >= 2 vertices in between: a loop, not a corner
                if math.hypot(out[a][0] - out[b][0], out[a][1] - out[b][1]) < close:
                    cut = (a, b)
                    break
            if cut:
                break
        if not cut:
            break
        a, b = cut
        out = out[:a + 1] + out[b:]
    return out


def smooth_turns(pts, min_len=0.15):
    """A short centre-line segment between two 45-degree turns the same way would fold the inner offset line back on
    itself (each turn cuts PAIR_O * tan 22.5 deg off it): its two corners move apart along their neighbouring
    segments until it is min_len long (it keeps its direction)."""
    pts = list(pts)
    for k in range(1, len(pts) - 2):
        a, b, c, d = pts[k - 1], pts[k], pts[k + 1], pts[k + 2]
        v1, v2, v3 = (b[0] - a[0], b[1] - a[1]), (c[0] - b[0], c[1] - b[1]), (d[0] - c[0], d[1] - c[1])
        s = math.hypot(*v2)
        if s >= min_len or s < 1e-9 or (v1[0] * v2[1] - v1[1] * v2[0]) * (v2[0] * v3[1] - v2[1] * v3[0]) <= 0:
            continue                              # long enough, or an S-jog (one line gains what the other loses)
        u1, u3 = unit(v1), unit(v3)
        g = math.hypot(u1[0] + u3[0], u1[1] + u3[1])
        if g < 1e-9:
            continue
        t = min((min_len - s) / g, 0.5 * math.hypot(*v1), 0.5 * math.hypot(*v3))
        pts[k] = (b[0] - u1[0] * t, b[1] - u1[1] * t)
        pts[k + 1] = (c[0] + u3[0] * t, c[1] + u3[1] * t)
    return pts


def seg_seg_dist(a, b, c, d):
    """Distance between segments ab and cd."""
    def pt_seg(p, q, r):
        dx, dy = r[0] - q[0], r[1] - q[1]
        L2 = dx * dx + dy * dy
        t = 0.0 if L2 == 0 else max(0.0, min(1.0, ((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / L2))
        return math.hypot(p[0] - q[0] - t * dx, p[1] - q[1] - t * dy)
    def cross(o, p, q):
        return (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])
    if cross(a, b, c) * cross(a, b, d) < 0 and cross(c, d, a) * cross(c, d, b) < 0:
        return 0.0
    return min(pt_seg(a, c, d), pt_seg(b, c, d), pt_seg(c, a, b), pt_seg(d, a, b))


def items_clash(a, b, clr=CLR):
    """Two tracks / vias closer than clr (copper to copper); tracks on different layers never clash."""
    (ka, da), (kb, db) = a, b
    if ka != 'via' and kb != 'via' and da[5] != db[5]:
        return False
    ra = VIA_D / 2 if ka == 'via' else da[4] / 2
    rb = VIA_D / 2 if kb == 'via' else db[4] / 2
    pa = ((da[0], da[1]), (da[0], da[1])) if ka == 'via' else ((da[0], da[1]), (da[2], da[3]))
    pb = ((db[0], db[1]), (db[0], db[1])) if kb == 'via' else ((db[0], db[1]), (db[2], db[3]))
    return seg_seg_dist(pa[0], pa[1], pb[0], pb[1]) < ra + rb + clr - EPS


def seg_free(B, d, name, step=0.05, skip=0.3):
    """A track (x0, y0, x1, y1, w, layer) of net ``name`` clears all foreign copper and reservations by CLR (pads included,
    the grids hold them), sampled along its centre line; its first ``skip`` mm (the pin it leaves) excepted."""
    x0, y0, x1, y1, w, L = d
    n = max(1, int(math.hypot(x1 - x0, y1 - y0) / step))
    net = B.code(name)
    thr = CLR + w / 2 - EPS
    for k in range(n + 1):
        t = k / n
        x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
        if math.hypot(x - x0, y - y0) < skip:
            continue
        i, j = gi(x, X0), gi(y, Y0)
        if not (0 <= i < NX and 0 <= j < NY):
            return False
        for fld in (B.static, B.dyn):
            fd = fld.d1[int(L), j, i] if fld.n1[int(L), j, i] != net else fld.d2[int(L), j, i]
            if fd < thr:
                return False
    return True


def relane(B, name, pin, via, avoid):
    """A pin's planned way out to ``via`` re-laid round ``avoid`` (items): straight out of the pin, a 45-degree jog
    over to the via's line, on to the via - the jog as close to the pin as clears, then a straight lane to a via at the
    same depth.  Returns the items, or None."""
    (px, py), (vx, vy) = pin, via
    radial_y = abs(vy - py) >= abs(vx - px)
    out = (vy - py) if radial_y else (vx - px)
    side = (vx - px) if radial_y else (vy - py)
    sgn, depth, jog = (1 if out > 0 else -1), abs(out), abs(side)

    def at(r, t):                         # r out of the pin, t along the side
        return (px + t, py + sgn * r) if radial_y else (px + sgn * r, py + t)
    cands = []
    for k in range(int((depth - jog - 0.3) / G) + 1):
        r = 0.3 + k * G
        p1, p2 = at(r, 0.0), at(r + jog, side)
        cands.append(([(px, py, *p1), (*p1, *p2), (*p2, vx, vy)], (vx, vy)))
    end = at(depth, 0.0)
    cands.append(([(px, py, *end)], end))
    for segs, v in cands:
        items = [('seg', (*sg, W_SIG, 0)) for sg in segs if math.hypot(sg[2] - sg[0], sg[3] - sg[1]) > EPS]
        items.append(('via', v))
        if any(items_clash(it, x) for it in items for x in avoid):
            continue
        if not legal_via(B, v[0], v[1], name):
            continue
        if all(seg_free(B, it[1], name, skip=0.3 if k == 0 else 0.0) for k, it in enumerate(items[:-1])):
            return items
    return None


def lane_ends(B, name, items, tol=0.02):
    """A planned lane's loose ends: (ends on nothing of the net, ends on a pad / copper of the net).  A segment end
    is loose when no other item of the lane meets it (a via of the lane, or another segment's end or body)."""
    segs = [d for k, d in items if k == 'seg']
    vias = [d for k, d in items if k == 'via']
    pads = [s for _, sh in B.pads.get(name, []) for s in sh]
    own = [(k, d) for n, k, d in B.tracks if n == name] + list(B.escape.get(name, []))   # its pins' escapes too
    free, anchored = [], []
    for i, d in enumerate(segs):
        for px, py in ((d[0], d[1]), (d[2], d[3])):
            if any(math.hypot(px - v[0], py - v[1]) <= tol for v in vias) or any(
                    j != i and _on_seg(px, py, e, tol=tol)[0] for j, e in enumerate(segs)):
                continue
            on_pad = any(float(s.dist(np.array([px]), np.array([py]))[0]) <= tol for s in pads)
            on_own = any(_on_item(px, py, (k, d2), tol=VIA_D / 2 if k == "via" else tol) for k, d2 in own)
            (anchored if on_pad or on_own else free).append((px, py))
    if not segs:                                   # a lone via (none today): it must sit on its net's copper or pad
        for v in vias:
            on = any(float(s.dist(np.array([v[0]]), np.array([v[1]]))[0]) <= VIA_D / 2 for s in pads) or any(
                _on_item(v[0], v[1], (k, d2), tol=VIA_D / 2) for k, d2 in own)
            (anchored if on else free).append(tuple(v[:2]))
    return free, anchored


def reserve_xtal_lanes(B, log, late=False, only=None):
    """XTAL_LANES: lay a crystal line's way out as fixed copper before the dense fan-outs are planned (see XTAL_LANES).
    A planned way out of another pin that it touches (none in a full run: the plans come after) is re-laid or dropped.
    late: RAIL_LANES_LATE instead, laid once the pair phase has released its corridor reservations.
    only: just these nets' lanes (a seeded run: the kept nets have theirs already)."""
    lanes = ([(n, it, True) for n, it in RAIL_LANES_LATE] if late else
             [(n, it, False) for n, it in XTAL_LANES.items()] + [(n, it, True) for n, it in RAIL_LANES.items()]
             + [(n, it, True) for n, it in RAIL_LANES_MORE])
    for name, items, rail_lane in lanes:
        if only is not None and name not in only:
            continue
        if name not in B.netcode or len(terminals(B, name)) <= 1:
            continue
        # Placement sync: every lane here is hand-placed copper for one placement (board.py), and a part that moves
        # leaves its lane behind as dead copper that still passes the clearance test.  So each loose end (a segment
        # end no other item of the lane meets) must land on a pad of the lane's own net or on that net's copper
        # already laid.  A lane with no such end at all is skipped; one with some free ends (meant to be routed on
        # from) is laid, and the free ends are logged so a stale coordinate shows up in the log, not on the board.
        free_ends, anchored = lane_ends(B, name, items)
        # a plane net's lane with no loose end (PLANE_BRIDGES: vias at both ends) is anchored by its vias in the plane
        if not anchored and not (name in PLANES and not free_ends and any(k == 'via' for k, _ in items)):
            log.append(f'{name}: planned lane OUT OF SYNC with the placement - none of its ends is on a {name} pad or '
                       f'copper ({[(round(x, 2), round(y, 2)) for x, y in free_ends]}); not laid')
            print(log[-1], flush=True)
            continue
        if free_ends:
            log.append(f'{name}: planned lane ends in the open at {[(round(x, 2), round(y, 2)) for x, y in free_ends]}')
        hit = sorted({n for n, k, d in B.tracks if n != name and any(items_clash(it, (k, d)) for it in items)})
        if hit:
            log.append(f'{name}: crystal lane not reserved, copper of {hit} in the way')
            print(log[-1], flush=True)
            continue
        # a rail lane is checked against everything foreign, pads included (the track test above sees no pads: 0.19.0's
        # fourth run laid the +5V lane's second via on R412's GND pad, a short only the DRC found)
        if rail_lane and not items_legal(B, name, [(name, k, d) for k, d in items]):
            # Only other pins' planned escapes in the way (reservations, not copper)?  Then the lane goes in and those
            # escapes are cut / re-laid below, as for a crystal lane.  0.21.0 runs B10 / A10: TC_INT_N's radial escape
            # from U402.6 / U302.6 held the CC caps' GND pads, the planned GND vias were refused and C402.2 was a GND
            # island in both.  Checked with every escape off - two rebuilds, only for a lane that failed.
            why = items_conflict(B, name, [(name, k, d) for k, d in items])
            esc = set(B.escape_on)
            B.escape_on = set()
            B.rebuild()
            only_escapes = items_legal(B, name, [(name, k, d) for k, d in items])
            B.escape_on = esc
            B.rebuild()
            if not only_escapes:
                log.append(f'{name}: rail lane not laid, {why}')
                print(log[-1], flush=True)
                continue
            log.append(f'{name}: rail lane over planned escapes only ({why}): laid, they are cut')
            print(log[-1], flush=True)
        # Another net's planned way out that touches the lane goes, pin by pin (a pin's items are its lane segments up
        # to and including its via site).  Such a pin then gets its lane re-laid to the same via site with the jog
        # further out (relane), if one clears the crystal's lane and everything else; otherwise it routes without one.
        # (0.16.0: MS_FLT, pin 28, planned with a 0.4 mm jog that ran past the crystal's first via; without any lane
        # MS_EN jogged into its column and MS_FLT was left with no way out, "no way through at all".)
        cut = []
        for n in list(B.escape):
            if n == name:
                continue
            chains, cur = [], []
            for it in B.escape[n]:
                cur.append(it)
                if it[0] == 'via':
                    chains.append(cur)
                    cur = []
            if cur:
                chains.append(cur)
            bad = [c for c in chains if any(items_clash(it, x) for it in c for x in items)]
            if bad:
                B.escape[n] = [it for c in chains if c not in bad for it in c]
                cut += [(n, c) for c in bad]
        for kind, data in items:                       # laid as fixed copper: the fan-out plans and every net see it
            B.add_track(name, kind, data, fixed=True)
        B.rebuild()
        straight, dropped = [], []
        for n, c in cut:
            segs, vias = [it for it in c if it[0] == 'seg'], [it for it in c if it[0] == 'via']
            alt = None
            if segs and vias:
                alt = relane(B, n, (segs[0][1][0], segs[0][1][1]), vias[-1][1], items)
            if alt:
                B.escape[n] = B.escape[n] + alt
                for kind, data in alt:
                    B._add_dyn(n, kind, data)
                straight.append(n)
            else:
                dropped.append(n)
        B.rebuild()
        log.append(f'{name}: crystal lane laid; planned ways out it crossed: re-laid {straight or "none"}, '
                   f'dropped {dropped or "none"}')
        print(log[-1], flush=True)


def pair_min_gap(items, P, N):
    """Smallest copper gap between the two lines of a pair (tracks and vias, per layer), and where it is.  The location
    matters: a pair that fails this check says only "lines only X mm apart", and on rev 8 that left it to be guessed
    whether the pinch was in the fan-out stubs, in a twist zone or in the routed stretch.  The third value names the
    two shapes that are that close, so it does not have to be reconstructed by hand either (finding H1_MS's 0.129 mm
    at (109.39,145.96) meant re-deriving the whole staggered via pair from the source)."""
    def shapes(nm):
        out = []
        for n, k, d in items:
            if n != nm:
                continue
            if k == 'seg':
                out.append((((d[0], d[1]), (d[2], d[3]), d[4] / 2, {int(d[5])}),
                            f'track ({d[0]:.2f},{d[1]:.2f})-({d[2]:.2f},{d[3]:.2f}) w{d[4]:.2f} L{int(d[5])}'))
            else:
                out.append((((d[0], d[1]), (d[0], d[1]), VIA_D / 2, set(range(NL))), f'via ({d[0]:.2f},{d[1]:.2f})'))
        return out
    best, where, detail = math.inf, None, ''
    for (a, b, ra, la), da in shapes(P):
        for (c, d, rc, lc), dc in shapes(N):
            if la & lc:
                g = seg_seg_dist(a, b, c, d) - ra - rc
                if g < best:
                    best, detail = g, f'P {da} / N {dc}'
                    where = ((a[0] + b[0] + c[0] + d[0]) / 4, (a[1] + b[1] + c[1] + d[1]) / 4,
                             'F.Cu' if 0 in la else ('B.Cu' if 1 in la else 'via'))
    return best, where, detail


def offset_polyline(pts, o):
    """Offset a polyline to its left by o (miter joins). With shapely the offset is loop-free: where turns lie
    closer than the offset, the inner line's folded-back piece is cut off instead of crossing its partner."""
    if OffsetLine is not None and len(pts) >= 2:
        g = OffsetLine(pts).offset_curve(-o, join_style='mitre', mitre_limit=5.0)
        if g.geom_type == 'LineString' and len(g.coords) >= 2:
            return [tuple(c) for c in g.coords]
    out = []
    n = len(pts)
    for k in range(n):
        if k == 0:
            d = unit((pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]))
            nl = left_of(d)
            out.append((pts[0][0] + nl[0] * o, pts[0][1] + nl[1] * o))
        elif k == n - 1:
            d = unit((pts[k][0] - pts[k - 1][0], pts[k][1] - pts[k - 1][1]))
            nl = left_of(d)
            out.append((pts[k][0] + nl[0] * o, pts[k][1] + nl[1] * o))
        else:
            d1 = unit((pts[k][0] - pts[k - 1][0], pts[k][1] - pts[k - 1][1]))
            d2 = unit((pts[k + 1][0] - pts[k][0], pts[k + 1][1] - pts[k][1]))
            n1, n2 = left_of(d1), left_of(d2)
            dot = n1[0] * n2[0] + n1[1] * n2[1]
            if 1 + dot < 1e-9:
                # A full reversal (the fallback path, when shapely's offset came back in pieces): no mitre exists;
                # keep the point beside the turn instead of dividing by zero. The pair check then judges the result.
                out.append((pts[k][0] + n1[0] * o, pts[k][1] + n1[1] * o))
                continue
            f = o / (1 + dot)
            out.append((pts[k][0] + (n1[0] + n2[0]) * f, pts[k][1] + (n1[1] + n2[1]) * f))
    return out


def trim_pair_tails(lp, ln, need=None, most=3):
    """Drop the vertices at which the two offset lines have collapsed onto each other.

    offset_polyline() is called with clamp=False and a mitre limit of 5, and at a sharp tail it *cuts* the folded
    piece - the two lines then end at the same coordinate (measured, H0_MS: both offsets ended at (144.58,153.90)
    after its west run turned 45 degrees into the layer change, so the pair's own two lines overlapped by 0.15 mm
    and the via row then landed on the partner line).  Keeping the last vertices at which the two are still a pair
    (PAIR_O either side, i.e. PAIR_S + PAIR_W apart) removes the collapsed piece from the copper as well: the layer
    change's own connectors reach the vias from there, so the pair stays continuous.

    The two lines are cut *together*, one vertex each, and never by index into a common length: shapely bevels the
    mitre at a sharp turn and the two offset curves then have different vertex counts, so slicing both lists to
    `min(len(lp), len(ln))` cut the longer line's tail off entirely.  Measured on this run's pairs-only board:
    H1_OT's N line stopped 4.00 mm short of its fan-out (2 copper pieces, the pair visibly came apart) and H0_KB's
    P line lost its whole last run, which the layer change then bridged with a 26 mm straight connector
    (P 72.76 / N 75.27 mm, skew 2.51 mm).  A collapse is a *local* defect at one end, so `most` caps the trim as
    well: a real run is never shortened by more than a vertex or two.
    """
    need = need or PAIR_W            # centres this close is overlapping copper; the pair's own pitch is 0.30 mm
    lp, ln = list(lp), list(ln)
    for end in (1, 0):                # the tail, then the head
        for _ in range(most):
            if len(lp) < 3 or len(ln) < 3:
                break
            a, b = (lp[-1], ln[-1]) if end else (lp[0], ln[0])
            if math.hypot(a[0] - b[0], a[1] - b[1]) >= need:
                break
            if end:
                lp.pop()
                ln.pop()
            else:
                lp.pop(0)
                ln.pop(0)
    return lp, ln


def centre_runs(path):
    """Split a centre-line cell path into per-layer runs of corner points."""
    runs = []
    cur = None
    for (L, j, i) in path:
        p = (X0 + i * G, Y0 + j * G)
        if cur is None or cur[0] != L:
            if cur is not None:
                runs.append(cur)
            cur = [L, [p]]
        else:
            cur[1].append(p)
    runs.append(cur)
    out = []
    for L, pts in runs:
        simp = [pts[0]]
        for k in range(1, len(pts) - 1):
            a, b, c = simp[-1], pts[k], pts[k + 1]
            d1 = (round((b[0] - a[0]) / G), round((b[1] - a[1]) / G))
            d2 = (round((c[0] - b[0]) / G), round((c[1] - b[1]) / G))
            if d1[0] * d2[1] - d1[1] * d2[0] != 0 or d1[0] * d2[0] + d1[1] * d2[1] < 0:
                simp.append(b)
        if len(pts) > 1:
            simp.append(pts[-1])
        out.append((L, simp))
    return out


def direct_pair(B, P, N, termA, termB, log):
    """A short pair with nothing between its two ends: drawn, not searched ('direct' in pair_links).  Each end's fan-out
    converges the two lines from the pad pitch to the pair pitch, and between the two escapes they run straight and
    parallel, PAIR_O either side of the centre line, so the 0.30 mm pitch (0.15 gap) holds over the whole link.
    This exists for links whose escapes are too close for the pair search to *start* in: Hub-0's port-4 pair has 2.75 mm
    between its escapes, and the search's 0.45 mm-wide centre line cannot begin inside its own 0.8 mm-deep fan-out
    (measured: the router's field for that cell reads 0.075 mm, and every Hub-0 order failed with "no pair path").
    Pad-to-pad lines would not do: they leave the pair pitch at once, and on this link the DM line then ran down the
    middle of Hub-0's Other pair's corridor and took its via site away ("no via-pair site near waypoint 4 (162.75,
    127.6)").  The centre of the drawn link is the two escapes' midpoint, i.e. the corridor the fan-outs were planned for.
    """
    escA, stA_P, stA_N, sA, layersA = fanout(termA)
    escB, stB_P, stB_N, sB, layersB = fanout(termB)
    stubs = []
    for nm, pts, ly in ((P, stA_P, layersA[0]), (N, stA_N, layersA[1]),
                        (P, stB_P, layersB[0]), (N, stB_N, layersB[1])):
        for a, b in zip(pts, pts[1:]):
            stubs.append((nm, (a[0], a[1], b[0], b[1], PAIR_W, ly)))
    if sA == sB:                                  # P would have to swap sides between the ends: that needs a swap zone,
        log.append(f'  PAIR FAIL {P}/{N} direct link needs a P/N swap (both ends keep P on the same side)')  # i.e. a
        return False                              # searched link, not a drawn one
    # the straight lines start and end on the fan-outs' own last points (not on the escape +/- PAIR_O, which the stubs
    # snap to the grid: the 0.05 mm they can be off is a third of the pair gap, and it read as "lines only 0.150 mm
    # apart" at (163.79, 126.40)).
    pA, pB = stA_P[-1], stB_P[-1]
    nA, nB = stA_N[-1], stB_N[-1]
    items = [(nm, 'seg', dd) for nm, dd in stubs] + \
            [(P, 'seg', (*pA, *pB, PAIR_W, 0)), (N, 'seg', (*nA, *nB, PAIR_W, 0))]
    gap, where, detail = pair_min_gap(items, P, N)
    if gap < PAIR_S - 0.005:          # 5 um: the drawn link's gap *is* 0.30 - 0.15 by construction, and the stubs' grid
        #                             snap moves it by less than a tenth of the 0.05 mm grid (the strict 1 um tolerance
        #                             rejected a link whose measured gap printed as exactly 0.150)
        log.append(f'  PAIR FAIL {P}/{N} direct link lines only {gap:.4f} mm apart (want {PAIR_S:.3f} mm) at '
                   f'({where[0]:.2f},{where[1]:.2f}) | {detail}')
        return False
    for nm, k, dd in items:
        B.add_track(nm, k, dd, fixed=True)
    B.rebuild()
    lp = math.hypot(pB[0] - pA[0], pB[1] - pA[1])
    ln = math.hypot(nB[0] - nA[0], nB[1] - nA[1])
    log.append(f'{P}/{N}: direct, P {lp:.2f} mm N {ln:.2f} mm (skew {abs(lp - ln):.2f} mm), P-N gap {gap:.3f} mm, '
               f'0 vias')
    return True


def swap_zone(P, N, start, d, sideP, gap, Lt=1.6, out=0.65, p_out=None, layer=0):
    """P/N swap: after a straight lead-in of length gap, P crosses over on F.Cu while N hops under it on
    B.Cu (two vias outside the pair).  P enters on side sideP (left normal of d) and leaves on -sideP.  p_out: the
    height of P's S, if not N's hop (``out``) - a taller or flatter S lengthens or shortens P alone (twist_sites trims
    skew with it).  layer: the one P crosses on (and both lines arrive on); N hops on the other."""
    nl = left_of(d)
    o = PAIR_O

    def at(base, along, side):
        return (base[0] + d[0] * along + nl[0] * side, base[1] + d[1] * along + nl[1] * side)

    def snap(q):
        return (round(q[0] / G) * G, round(q[1] / G) * G)
    s = sideP
    items = []
    if gap > 0:
        items += [(P, 'seg', (*at(start, 0, s * o), *at(start, gap, s * o), PAIR_W, layer)),
                  (N, 'seg', (*at(start, 0, -s * o), *at(start, gap, -s * o), PAIR_W, layer))]
    v1 = snap(at(start, gap + 0.3, -s * out))
    v2 = snap(at(start, gap + Lt - 0.3, s * out))
    # P takes the *same* lateral excursion as N's hop (out to 0.65 and back across), so the two lines leave the twist
    # with the same length.  N's two vias force it to detour sideways and a straight crossing gets none of that back -
    # that is the 0.6 mm (4 ps) a twist used to cost, and most of what H1_AT's 1.17 mm (7.9 ps) was, on a link too short
    # to dilute it.  A symmetric S on F.Cu costs no copper and makes the pair equal again.
    A = out if p_out is None else p_out
    hop = 1 - layer
    items += [(P, 'seg', (*at(start, gap, s * o), *at(start, gap + 0.3, s * A), PAIR_W, layer)),
              (P, 'seg', (*at(start, gap + 0.3, s * A), *at(start, gap + Lt - 0.3, -s * A), PAIR_W, layer)),
              (P, 'seg', (*at(start, gap + Lt - 0.3, -s * A), *at(start, gap + Lt, -s * o), PAIR_W, layer)),
              (N, 'seg', (*at(start, gap, -s * o), *v1, PAIR_W, layer)), (N, 'via', v1),
              (N, 'seg', (*v1, *v2, PAIR_W, hop)), (N, 'via', v2),
              (N, 'seg', (*v2, *at(start, gap + Lt, s * o), PAIR_W, layer))]
    return items, snap(at(start, gap + Lt, 0))


def block_report(B, name, pts):
    """Why a pair search had nowhere to start or stop: for each (x, y), the foreign nets owning the 3x3 cells around it.
    A pair that fails with "no pair path" says nothing about *what* is in the way, and twice on rev 8 that left the
    corridor's owner to be guessed at (the H0_D4 stub pair and the SVC pair both failed this way)."""
    B.foreign(name)                                     # build the foreign map first
    codes = {c: n for n, c in B.netcode.items()}
    out = []
    for x, y in pts:
        j, i = gi(y, Y0), gi(x, X0)
        owners = set()
        for dj in (-1, 0, 1):
            for di in (-1, 0, 1):
                for L in range(NL):
                    c = int(B.dyn.n1[L, j + dj, i + di])
                    if c:
                        owners.add(codes.get(c, f'#{c}'))
        out.append(f'({x:.2f},{y:.2f}) blocked by {sorted(owners) if owners else "nothing"}')
    return '; '.join(out)


def items_conflict(B, name, items):
    """Debugging: the first item that fails the strict check, where, and the nearest foreign copper there."""
    fd = B.foreign(name)
    codes = {c: n for n, c in B.netcode.items()}
    for idx, (nm, k, d) in enumerate(items):
        if k == 'via':
            if not legal_via(B, d[0], d[1], name):
                j, i = gi(d[1], Y0), gi(d[0], X0)
                return idx, 'via', d, [codes.get(int(B.dyn.n1[L, j, i]), '?') for L in range(NL)]
            continue
        x1, y1, x2, y2, w, L = d
        n = max(int(math.hypot(x2 - x1, y2 - y1) / G), 1)
        for t in range(n + 1):
            x, y = x1 + (x2 - x1) * t / n, y1 + (y2 - y1) * t / n
            i, j = gi(x, X0), gi(y, Y0)
            if fd[int(L), j, i] < CLR + w / 2 + EPS or B.keep_trk[int(L), j, i]:
                st = B.static.n1[int(L), j, i] if B.static.d1[int(L), j, i] < B.dyn.d1[int(L), j, i] else B.dyn.n1[int(L), j, i]
                return idx, 'seg', (round(x, 2), round(y, 2)), codes.get(int(st), '?'), round(float(fd[int(L), j, i]), 3)
            if hs_guarded(name) and B.hs_d[j, i] < HS_HOLE_KEEP + w / 2 + EPS:
                return idx, 'seg', (round(x, 2), round(y, 2)), 'key-hole keep-out', round(float(B.hs_d[j, i]), 3)
    return None


def _hop_candidates(B, name, items, max_hop):
    """The pointless layer changes of one net: a Π the search left behind - down a short stub, across on the other
    layer, up a short stub - with nothing crossed under the crossbar.  Yields (vias, items to delete, bridge, saving),
    the bridge being the straight run on the layer the two joined runs are on.  Conservative: a plain through-junction
    at each via, both joined runs continuing collinearly past the junction, the bridge passing the router's own
    free-space test and (for a USB line) the pair spacing to the mate surviving."""
    near = lambda p, q: abs(p[0] - q[0]) < 1e-6 and abs(p[1] - q[1]) < 1e-6
    segs = [d for kind, d in ((t[1], t[2]) for t in items) if kind == 'seg']
    vias = [d for kind, d in ((t[1], t[2]) for t in items) if kind == 'via']
    out = []
    for a in range(len(vias)):
        for b in range(a + 1, len(vias)):
            va, vb = vias[a], vias[b]
            if math.hypot(va[0] - vb[0], va[1] - vb[1]) > max_hop:
                continue
            at = {va: [], vb: []}
            for d in segs:
                for v in (va, vb):
                    if near((d[0], d[1]), v):
                        at[v].append((d, (d[2], d[3])))
                    elif near((d[2], d[3]), v):
                        at[v].append((d, (d[0], d[1])))
            if len(at[va]) != 2 or len(at[vb]) != 2:
                continue
            for da, pa in at[va]:
                for db, pb in at[vb]:
                    if da[5] != db[5]:
                        continue
                    L, w = da[5], da[4]
                    hop = [x for x, _ in at[va] + at[vb] if x[5] != L]
                    if len(hop) != 2 or any(x[5] == L for x in hop):
                        continue
                    bridge = (pa[0], pa[1], pb[0], pb[1], w, L)
                    bl = math.hypot(pb[0] - pa[0], pb[1] - pa[1])
                    if bl < 1e-6:
                        continue
                    gone = [da, db] + hop
                    for d in segs:                     # the Π's crossbar sits exactly where the bridge goes
                        if d in gone or d[5] != L:
                            continue
                        u = ((d[0] - pa[0]) * (pb[0] - pa[0]) + (d[1] - pa[1]) * (pb[1] - pa[1])) / bl ** 2
                        v = ((d[2] - pa[0]) * (pb[0] - pa[0]) + (d[3] - pa[1]) * (pb[1] - pa[1])) / bl ** 2
                        if -1e-6 <= u <= 1 + 1e-6 and -1e-6 <= v <= 1 + 1e-6:
                            gone.append(d)
                    ok = True
                    for p in (pa, pb):                 # both joined runs must continue collinearly past the junction
                        cont = [d for d in segs if d not in gone and
                                (near((d[0], d[1]), p) or near((d[2], d[3]), p))]
                        if len(cont) != 1:
                            ok = False
                            break
                        d = cont[0]
                        ex, ey = d[2] - d[0], d[3] - d[1]
                        el = math.hypot(ex, ey) or 1.0
                        if abs(ex * (pb[0] - pa[0]) + ey * (pb[1] - pa[1])) / (el * bl) < math.cos(math.radians(25)):
                            ok = False
                            break
                    if not ok:
                        continue
                    saved = sum(math.hypot(d[2] - d[0], d[3] - d[1]) for d in gone) - bl
                    if saved < 0.2 or saved > 1.5:
                        continue
                    if not items_legal(B, name, [(name, 'seg', bridge)], strict=True):
                        continue
                    mate = B.pair_of.get(name)
                    if mate:                           # both lines share one net code: check the mate here
                        other = mate[0] if mate[1] == name else mate[1]
                        gap = pair_min_gap([(name, 'seg', bridge)] +
                                           [(other, k, d) for nm, k, d in B.tracks if nm == other], name, other)[0]
                        if gap < PAIR_S - 1e-6:
                            continue
                    out.append(((va, vb), [('seg', d) for d in gone] + [('via', va), ('via', vb)], bridge, saved))
    return out


def collapse_hops(B, log, max_hop=1.35):
    """Remove the layer changes that go nowhere (see _hop_candidates).

    Measured on the rev-9 board (tools/route.log, full24): H2_MS_DP and H2_MS_DM each carried two of these 0.75 mm hops
    (6 vias per line, where the rev-8 board had 2), plus KB_ILIM, H1_PLLFILT, H2_PLLFILT and HUB1_RST one each - 7 hop
    pairs, 16 vias and about 4 mm of round trip that served no purpose.  A pair's two lines are collapsed together and
    only with the same length saving, so the pair's skew cannot move."""
    if getattr(B, 'hops_done', False):
        return 0
    B.hops_done = True
    names = sorted({t[0] for t in B.tracks})
    seen, todo, n = set(), [], 0
    for name in names:
        if name in seen:
            continue
        mate = B.pair_of.get(name)
        group = [name] if not mate else sorted(set(mate))
        seen |= set(group)
        cands = {g: _hop_candidates(B, g, [t for t in B.tracks if t[0] == g and t not in B.fixed], max_hop)
                 for g in group}
        if len(group) == 2:                        # a pair: the same saving on both lines, or neither
            for c in cands[group[0]]:
                m = min(cands[group[1]], key=lambda o: abs(o[3] - c[3]), default=None) if cands[group[1]] else None
                if m and abs(m[3] - c[3]) <= 0.05:
                    todo += [(group[0], c), (group[1], m)]
        else:
            todo += [(name, c) for c in cands[name]]
    for name, cand in todo:
        gone, bridge = cand[1], cand[2]
        gone_set = {(name,) + tuple(g) for g in gone}
        if not gone_set <= set(B.tracks):
            continue                               # an earlier collapse of this net took part of it already
        pieces = len(terminals(B, name))
        before = list(B.tracks)
        B.tracks = [t for t in B.tracks if t not in gone_set]
        B.changes += [item_box(g[0], g[1]) for g in gone]
        B.add_track(name, 'seg', bridge)
        # _hop_candidates looks only at the segments ending on the two vias: a crossbar of more than one segment with a
        # branch of the net joining it between them (a T on a multi-pad net) lost that branch.  0.21.0 run 7: ID_PC4
        # (4 pads) went out in 3 pieces from here, after the final unrouted count had said it was whole, in all three
        # runs.  A collapse that splits the net is undone.
        if len(terminals(B, name)) > pieces:
            B.changes += [item_box('seg', bridge)]
            B.tracks = before
            B.rebuild()
            log.append(f'  layer hop of {name} at {cand[0][0][:2]} kept: removing it would split the net')
            print(log[-1], flush=True)                # write_board passes a throwaway log
            continue
        B.rebuild()
        n += 1
    log.append(f'layer hops collapsed: {n} (a net that dropped a layer and came straight back for nothing)')
    return n


def items_legal(B, name, items, strict=False, fd=None, lane=False):
    """Clearance check of fixed copper (segments sampled every grid step, vias as circles). strict: the router's own
    free-space threshold (copper it places must pass the same test the search uses), else one grid step of slack.
    fd: B.foreign(name), when the caller checks many candidates against an unchanged board (it is a whole-board array:
    seed_twist's blocker search spent 45 s recomputing it, 2026-11-06)."""
    fd = B.foreign(name) if fd is None else fd
    slack = -EPS if strict else G
    guarded = xtal_guarded(name)
    hs = hs_guarded(name)
    for nm, k, d in items:
        if k == 'via':
            if not legal_via(B, d[0], d[1], name):
                return False
            continue
        x1, y1, x2, y2, w, L = d
        n = max(int(math.hypot(x2 - x1, y2 - y1) / G), 1)
        for t in range(n + 1):
            x, y = x1 + (x2 - x1) * t / n, y1 + (y2 - y1) * t / n
            i, j = gi(x, X0), gi(y, Y0)
            if not (0 <= i < NX and 0 <= j < NY) or fd[int(L), j, i] < CLR + w / 2 - slack or B.keep_trk[int(L), j, i]:
                return False
            if guarded and B.xtal_d[int(L), j, i] < XTAL_GUARD + w / 2 - slack:
                return False
            if hs and B.hs_d[j, i] < HS_HOLE_KEEP + w / 2 - slack:
                return False
            # lane: a video lane's room from other pairs and via holes (lane_rules), for copper the router adds itself
            if lane and not lane_point_ok(B, name, x, y, int(L), w, slack):
                return False
    return True


def run_dir(pts, minlen=0.30):
    """Direction of a run for its via row: the chord over at least ``minlen`` mm, not the first cell's step.

    The first centre cell of a run can be a stub (the pair comes off a pad or out of smooth_turns with a one-cell
    jog), and taking the row's axis from it rotated the whole row: measured, H0_MS's run at y 153.90 had its vias
    put on a *horizontal* row by a one-cell vertical step, so the P via landed 0.15 mm from the N line's centre
    (needs 0.525) - "lines only -0.225 mm apart (want 0.150) at (144.80,153.82)".  A chord of 0.30 mm (the pair
    pitch) is long enough to ignore a stub and short enough to follow a real corner.
    """
    if len(pts) < 2:
        return None
    for q in pts[1:]:
        v = (q[0] - pts[0][0], q[1] - pts[0][1])
        if math.hypot(*v) >= minlen:
            return unit(v)
    v = (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1])
    return unit(v) if math.hypot(*v) > 1e-9 else None


def recut_rows(runs, maxlen=0.9):
    """Slide each layer boundary off a corner onto the straight stretch that follows it.

    A layer change can land exactly where the pair turns - the leg search takes its via pair at a cell of its own
    path, and a lane waypoint that sits on a corner puts it there too.  A via row on a corner is square to neither
    of the two directions: its vias then sit on the pair's *own* lines, because the pair's width runs along the row
    (measured, H0_MS: "P via (144.85,153.75) / N track (144.90,153.90)-(144.61,153.90)" - 0.225 mm of overlap,
    while the row itself was square to the north leg).  Moving the boundary forward along the path until both sides
    are straight puts the row where it belongs: a few cells past the corner, on the new layer's run, so the old
    layer's copper stops at the corner and nothing runs past the vias.  Only the layer of the cells moves, not the
    copper: those cells were free on both layers (the two-layer search that produced them requires it).
    """
    out = [[L, list(pts)] for L, pts in runs]
    if VIA_DEBUG and len(out) > 1:
        print('    recut: runs ' + ' '.join(f'L{L}:{len(p)}' for L, p in out), flush=True)
    for i in range(1, len(out)):
        moved = 0.0
        while True:
            a, b = out[i - 1][1], out[i][1]
            if len(a) < 2 or len(b) < 2:
                break
            din = run_dir(list(reversed(a)), 0.30)          # the chord *back* from the boundary
            dout = run_dir(b, 0.30)
            if din is None or dout is None or abs(din[0] * dout[1] - din[1] * dout[0]) < 1e-3:
                break                       # already straight through the boundary
            step = math.hypot(b[1][0] - b[0][0], b[1][1] - b[0][1])
            if moved + step > maxlen:
                break
            if VIA_DEBUG:
                print(f'    recut row {i}: -{step:.2f} mm off the corner (din={tuple(round(q, 2) for q in din)} '
                      f'dout={tuple(round(q, 2) for q in dout)})', flush=True)
            moved += step
            a.append(b.pop(0))
    return [(L, pts) for L, pts in out]


def drop_layer_blips(runs, minlen=0.3):
    """Drop a short run that sits between two runs on the *same* other layer: that is not a layer change at all.

    lane_search's two-layer fallback may take a leg down early and then come back up to its own target cell, which
    belongs to the leg's *incoming* layer - so the pair changes layer three times within a cell or two.  centre_runs()
    splits on every layer change, hence two same-layer runs separated by a one-cell run of the other layer, and each
    run gets its own offset lines: the two lines of the runs either side then meet at a corner that was never on the
    path, and they cross.  Measured on H0_MS (run {H1_KB, H1_OT, H0_MS}, 2026-10-26): "lines only 0.106 mm apart
    (want 0.150 mm) at (140.26,144.33) on B.Cu", P line ending at (139.61,143.61) and N line starting at
    (139.32,143.69) - the two halves of one planned hairpin waypoint (139.5, 143.5), which the leg had already passed
    on the other layer.

    The blip's own cells are free on *both* layers (they come from the two-layer search), so continuing on the
    surrounding layer is legal, and it is what the lane asked for: one via row, at the waypoint.  Only runs shorter
    than minlen are merged - a real layer hop has to be wider than the obstacle it crosses, 0.5 mm at the least,
    while this one is a single repeated cell (length 0).
    """
    out = []
    k = 0
    while k < len(runs):
        L, pts = runs[k]
        ln = sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(pts, pts[1:]))
        if out and k + 1 < len(runs) and ln < minlen and out[-1][0] == runs[k + 1][0] != L:
            merged = out[-1][1] + list(pts) + list(runs[k + 1][1])
            ded = [merged[0]]
            for p in merged[1:]:
                if math.hypot(p[0] - ded[-1][0], p[1] - ded[-1][1]) > 1e-6:
                    ded.append(p)
            out[-1] = (out[-1][0], ded)
            k += 2
            continue
        out.append((L, list(pts)))
        k += 1
    return out


def drop_flat_detours(B, P, runs, maxlen=1.6):
    """Merge a short run on one layer that sits between two runs on the *same* other layer, when the straight line
    joining its neighbours' ends is clear at the pair's full width on that layer: the search took a leg down and came
    straight back up, and nothing is crossed in between.

    drop_layer_blips() merges the one-cell version of this by length (its 0.3 mm limit exists because a real layer hop
    has to be wider than the obstacle it crosses).  These are longer and still pointless: measured on the rev-9 board
    (tools/route.log, full24/pairs36), H2_MS_DP and H2_MS_DM each dipped to In2.Cu for 1.2 mm and again for 0.75 mm
    between runs on F.Cu, with no copper of any other net within 1 mm of either detour - 4 vias per line to pass under
    nothing, where the rev-8 board had 2.  So test for the obstacle instead of guessing at a length: the merge is only
    taken when the fat centre line (PAIR_FAT, the pair's whole envelope) passes the router's own free-space test on the
    layer it would stay on."""
    out = []
    k = 0
    while k < len(runs):
        L, pts = runs[k]
        if out and k + 1 < len(runs) and out[-1][0] == runs[k + 1][0] != L:
            ln = sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(pts, pts[1:]))
            a, b = out[-1][1][-1], runs[k + 1][1][0]
            br = math.hypot(b[0] - a[0], b[1] - a[1])
            if ln <= maxlen and br > 1e-6 and items_legal(
                    B, P, [(P, 'seg', (a[0], a[1], b[0], b[1], PAIR_FAT, out[-1][0]))], strict=True):
                # keep the rest of the following run: only its *first* point is replaced by the straight bridge
                out[-1] = (out[-1][0], out[-1][1] + [b] + list(runs[k + 1][1][1:]))
                k += 2
                continue
        out.append((L, list(pts)))
        k += 1
    return out


def pair_vias(centre, u, s_route, dt=0.0):
    """The two via positions of a pair's layer change: PAIR_VIA_O either side of the centre line, offset dt/2
    along the direction of travel.  dt = 0 is the square pair; a positive dt staggers the two lines in line,
    which fits a narrow band where a square pair does not (the pair then carries dt of extra skew: 0.6 mm is
    about 4 ps, and the design's own pairs already run up to 0.99 mm of skew).  The site search and the store
    both call this, so they cannot disagree about where the vias go."""
    nl = left_of(u)
    return [(round((centre[0] + nl[0] * s * PAIR_VIA_O - u[0] * s * dt / 2) / G) * G,
             round((centre[1] + nl[1] * s * PAIR_VIA_O - u[1] * s * dt / 2) / G) * G)
            for s in (s_route, -s_route)]


def snap_via_site(R, x, y, d, avail=None):
    """Nearest cell to (x, y) along the travel direction d where a via pair fits (or None): a clear disc of
    PAIR_VIA_R, else (tight spots) the fat centre line free on both layers and both vias legal, either square
    (across d) or staggered in line by a small dt (see pair_vias), which needs a narrower band.

    ``avail(cell)`` filters the candidates further; lane_search passes the straight-run test through it.  A via
    row is only usable where the pair runs *straight into and out of* it (its two lines meet their vias square),
    and this search used to ignore that: it returned the first cell with room for the vias, which could be a
    corner of the lane.  store() then found no straight run (it falls back to k = 0, the row on the corner) and,
    with the square pair illegal there, staggered the vias - and a stagger moves one via dt/2 *back* along the
    pair, i.e. straight into the inner corner of the other line (measured, H1_MS: "P via (109.25,145.75) / N
    track (109.71,146.00)-(109.36,146.35)", lines 0.129 mm apart at (109.39,145.96)).  Requiring the straight
    stretch makes the search slide along the lane to where the row really fits, which is what rev 5's own vias
    did (both of its H1_MS rows sit mid-run)."""
    def ok(j, i):
        return avail is None or avail((j, i))
    for k in range(0, 81):                 # first the clear-disc test the HS lanes were planned with
        #                                    (2.0 mm along the leg: at 0.625 and 1.0 mm a *square* pair was often not reached,
        #                                    and the staggered pair that answered instead pins its own lines - see
        #                                    the H1_MS note in LANES; 81 cells is 2.0 mm at the 0.025 grid)
        for sgn in ((1, -1) if k else (1,)):
            j, i = gi(y + sgn * k * G * d[1], Y0) - R.j0, gi(x + sgn * k * G * d[0], X0) - R.i0
            if 0 <= j < R.ny and 0 <= i < R.nx and R.via_ok[j, i] and R.free[0][j, i] and R.free[1][j, i] \
                    and ok(j + R.j0, i + R.i0):
                return j + R.j0, i + R.i0
    u = unit(d)
    for dt in (0.0, 0.6, 0.9, 1.2):
        for k in range(0, 81):             # then the two actual via positions (the same reach as above)
            for sgn in ((1, -1) if k else (1,)):
                cx, cy = x + sgn * k * G * u[0], y + sgn * k * G * u[1]
                j, i = gi(cy, Y0) - R.j0, gi(cx, X0) - R.i0
                if not (0 <= j < R.ny and 0 <= i < R.nx and R.free[0][j, i] and R.free[1][j, i]):
                    continue
                if not ok(j + R.j0, i + R.i0):
                    continue
                cx, cy = X0 + (i + R.i0) * G, Y0 + (j + R.j0) * G
                vias = pair_vias((cx, cy), u, 1, dt)
                if all(legal_via(R.B, vx, vy, R.name) for vx, vy in vias):
                    return j + R.j0, i + R.i0
                if VIA_DEBUG and dt == 0.0:
                    print(f'    via-site ({cx:.2f},{cy:.2f}) k={k}: vias '
                          f'{[(round(vx, 2), round(vy, 2), legal_via(R.B, vx, vy, R.name)) for vx, vy in vias]}',
                          flush=True)
    return None


def kink_skew(pts):
    """Skew a pair takes from the corners of a centre-line path ``pts`` (in mm).

    A turn of exterior angle phi makes the outside line longer by PAIR_O*tan(phi/2) and the inside line shorter by the
    same, so the pair's two lines come out 2*PAIR_O*tan(phi/2) apart in length at every corner.  A 45 degree turn
    costs 0.19 mm, a 90 degree turn 0.45 mm, and a sharp kink (a zig-zag of turns the same way) runs away - which is
    exactly what H0_OT_DM's 4.72 mm of skew was made of, while every straight part of that link matched to 0.05 mm.
    Used by lane_search to decide that a leg's corners cost the pair more than an extra via pair would.
    """
    tot = 0.0
    for a, b, c in zip(pts, pts[1:], pts[2:]):
        d1, d2 = (b[0] - a[0], b[1] - a[1]), (c[0] - b[0], c[1] - b[1])
        n1, n2 = math.hypot(*d1), math.hypot(*d2)
        if n1 < 1e-6 or n2 < 1e-6:
            continue
        cosphi = max(-1.0, min(1.0, (d1[0] * d2[0] + d1[1] * d2[1]) / (n1 * n2)))
        tot += 2.0 * PAIR_O * abs(math.tan(math.acos(cosphi) / 2.0))
    return tot


def lane_search(B, P, src, start_dir, wps, endB, end_dir, layers, lc):
    """Centre-line path from src through the waypoints (x, y, layer after, travel direction) to endB.
    Every leg stays on one layer; layer changes happen only at waypoints (as via pairs).  The first leg is on src's
    layer (a link that starts on planned B.Cu copper: a box's USB pair, 2026-12-02)."""
    path, L, sdir = [], src[0], start_dir
    stops = list(wps) + [(endB[0], endB[1], 0, end_dir)]
    for n, (x, y, Lafter, d) in enumerate(stops):
        last = n == len(stops) - 1
        a = (XS[src[2]], YS[src[1]])
        leg = None
        # The ladder is the routing window's growth when a leg has no answer: 0 / 15 / 40 mm.  It was tried short
        # (0 / 2 / 4 mm) to force an early descent, and that is wrong as a *global* rule - measured, H0_KB's short leg
        # at its own via pair (105.0, 150.5) then had no room at all and the pair failed.  What actually stops the
        # eastward walk is the search itself: with h_weight 1.0 below the leg is the shortest path in the window, so a
        # longer way round is only taken when there is no shorter one - and when there is none, the two-layer candidate
        # below (via pair, short window) is what answers, which is the early descent we want.
        for grow in (0.0, 15.0, 40.0):
            win = window_of([a, (x, y)], PAIR_WINDOW + grow)
            # fan_cost=0: this search follows a hand-planned lane, and those lanes cross the AT32s' and hubs' fan-out
            # bands by design (LANES / H0_LANES) - charging them for it starves the lane search
            R = NetRouter(B, P, PAIR_FAT, win, via_r=PAIR_VIA_R, layers=(L,), max_turn=1,
                          layer_cost=lc, via_cost=60.0, h_weight=1.0, fan_cost=0.0)
            runs = [([], [])]
            if not last and Lafter != L:
                R2 = NetRouter(B, P, PAIR_FAT, win, via_r=PAIR_VIA_R, layers=(0, 1), max_turn=1, fan_cost=0.0)
                # A via row needs a straight stretch of the pair on both sides (its two lines meet their vias
                # square); until this test was passed to the site search, the search could return a corner and
                # store() fell back to k = 0 there.  Six cells (0.15 mm) is the middle rung of store()'s own
                # ladder (15 / 10 / 6 / 3 / 0), so a site found here always leaves it a straight run to use.
                _avail = (lambda cell, L=L, Lafter=Lafter, d=d:
                          straight_cells(R2, (L, cell[0], cell[1]), (-d[0], -d[1]), 6) is not None
                          and straight_cells(R2, (Lafter, cell[0], cell[1]), d, 6) is not None)
                # The row is square to d, the direction the pair continues in after the waypoint - the same axis
                # store() uses (drow), so the site search and the store cannot disagree about where the vias go.
                site = snap_via_site(R2, x, y, d, avail=_avail)
                if site is None:
                    return None, f'no via-pair site near waypoint {n} ({x}, {y})'
                tj, ti = site
                # the pair runs straight into and out of its via pair, so both vias sit square to it (the longest
                # straight run that is free and that the leg can reach)
                runs = []
                for k in (PAIR_VIA_RUN, 10, 6, 3, 0):
                    run_in = straight_cells(R2, (L, tj, ti), (-d[0], -d[1]), k)
                    run_out = straight_cells(R2, (Lafter, tj, ti), d, k)
                    if run_in is not None and run_out is not None:
                        runs.append((run_in, run_out))
            else:
                tj, ti = gi(y, Y0), gi(x, X0)
            for before, after in runs:
                tgt = before[-1] if before else (L, tj, ti)
                leg = R.search({src}, {tgt}, (x, y), start_dir=sdir, end_dir=d, max_exp=6_000_000)
                if leg:
                    break
            if leg:
                break
        # A pair pays for its corners in skew and for its detours in length, and a via pair costs about 0.45 mm of the
        # former whatever the path takes.  So the leg is searched a second time with *both* layers at PAIR_VIA_COST -
        # i.e. with a via pair allowed to take it down early - when the single-layer answer (a) has no answer at all in
        # these short windows, (b) spends more than KINK_SKEW_MAX mm of skew on its own corners (what made H0_OT_DM
        # 4.72 mm longer than its mate), or (c) runs more than DETOUR_MAX times its own straight distance.  This is the
        # piece that was missing: with only the skew and detour tests, a leg the short ladder could not route simply
        # failed, and the wide 15 / 40 mm rungs that used to cover for it are what walked H0_OT east to x 186.05.
        _plen = lambda q: sum(math.hypot(b[0] - a2[0], b[1] - a2[1]) for a2, b in zip(q, q[1:]))
        _straight = math.hypot(x - a[0], y - a[1]) or 1e-6
        if leg is None:
            _need2 = True
        else:
            _pts = [(XS[c[2]], YS[c[1]]) for c in leg]
            _need2 = kink_skew(_pts) > KINK_SKEW_MAX or _plen(_pts) > DETOUR_MAX * _straight
        if _need2:
            Rk = NetRouter(B, P, PAIR_FAT, window_of([a, (x, y)], PAIR_WINDOW + max(grow, 3.0)), via_r=PAIR_VIA_R,
                          fan_cost=0.0,
                           layers=tuple(layers), max_turn=1, layer_cost=lc, via_cost=PAIR_VIA_COST, h_weight=1.0)
            leg2 = Rk.search({src}, {tgt}, (x, y), start_dir=sdir, end_dir=d, max_exp=6_000_000)
            if leg2:
                _pts2 = [(XS[c[2]], YS[c[1]]) for c in leg2]
                if leg is None:
                    if VIA_DEBUG:
                        print(f'    lane leg {n}: no single-layer path -> two layers, '
                              f'{kink_skew(_pts2):.2f} mm skew / {_plen(_pts2):.2f} mm', flush=True)
                    leg = leg2
                else:
                    _score = lambda q: (0.0 if kink_skew(q) <= KINK_SKEW_MAX else kink_skew(q), _plen(q))
                    if _score(_pts2) < _score(_pts):
                        if VIA_DEBUG:
                            print(f'    lane leg {n}: {kink_skew(_pts):.2f} mm skew / {_plen(_pts):.2f} mm -> '
                                  f'{kink_skew(_pts2):.2f} mm / {_plen(_pts2):.2f} mm', flush=True)
                        leg = leg2
        if not leg:
            R = NetRouter(B, P, PAIR_FAT, window_of([a, (x, y)], WINDOW + 40.0), via_r=PAIR_VIA_R, layers=(L,),
                          fan_cost=0.0,
                          max_turn=1, layer_cost=lc, via_cost=60.0, h_weight=1.3)
            jj, ii = gi(y, Y0) - R.j0, gi(x, X0) - R.i0
            if VIA_DEBUG:
                inside = 0 <= jj < R.ny and 0 <= ii < R.nx
                print(f'    lane leg {n} FAIL to ({x},{y}) L={"FB"[L]}: cell_inside={inside} '
                      f'free={R.free[L][jj, ii] if inside else None} fd={R.fd[L][jj, ii] if inside else -1:.2f} '
                      f'edge={R.edge_d[jj, ii] if inside else -1:.2f} start={a} src={src} endd={d}', flush=True)
            return None, f'leg {n} -> ({x}, {y}) on {"FB"[L]}.Cu | ' + block_report(B, P, [(x, y), a])
        path += leg if not path else leg[1:]
        sdir = d
        if not last and Lafter != L:
            path += list(reversed(before[:-1])) + ([(L, tj, ti)] if before else []) + [(Lafter, tj, ti)] + after
            L = Lafter
        src = path[-1]
    return path, ''


def route_pair(B, P, N, termA, termB, log, layers=(0, 1), b_cost=1.6, twist_at='B', wps=(), ends=('', '')):
    """Route one differential link between two pair terminals. Returns True on success.
    wps: optional lane waypoints (x, y, layer after, travel direction) from A to B.
    ends: 'part.pad' keys of the A and B terminals, so PAIR_END_RUNS can tell the two ends of a net that two links
    reach from different parts (the two SVC links, one on either side of the same ESD).
    twist_at: where the crossover goes when the two ends disagree on which side P is: 'A' / 'B', a zone in front of that
    terminal; 'run', inside the run (twist_in_run), which needs no room at either end."""
    escA, stA_P, stA_N, sA, layersA = fanout(termA)
    escB, stB_P, stB_N, sB, layersB = fanout(termB)
    outA, outB = termA[2], termB[2]
    # handedness: going from A to B the P line must stay on the same side; arriving at B the travel
    # direction is -outB, so P must be on side sA relative to -outB.  B's own side is relative to outB.
    twist = (sA == sB)            # left of -outB == right of outB
    in_run = twist and twist_at == 'run'
    stubs = []
    for nm, pts, ly in ((P, stA_P, layersA[0]), (N, stA_N, layersA[1]),
                        (P, stB_P, layersB[0]), (N, stB_N, layersB[1])):
        for a, b in zip(pts, pts[1:]):
            stubs.append((nm, (a[0], a[1], b[0], b[1], PAIR_W, ly)))
    for nm, d in stubs:
        B.add_track(nm, 'seg', d)
    endB, startA, s_route = escB, escA, sA
    twist_items = []
    if twist and not in_run:
        done = False
        if twist_at == 'A':
            # swap right after A's fan-out (A = the AT32, which has room around its pins)
            items, Z1 = swap_zone(P, N, escA, outA, sA, gap=1.0)
            if items_legal(B, P, items):
                twist_items, startA, s_route, done = items, Z1, -sA, True
        if not done:
            # swap in front of B: P/N cross, one line hops over the other on B.Cu
            Lt = 1.6
            T = (round((escB[0] + outB[0] * Lt) / G) * G, round((escB[1] + outB[1] * Lt) / G) * G)
            twist_items, _ = swap_zone(P, N, T, (-outB[0], -outB[1]), sA, gap=0.0)
            # checked like the zone at A: laid unchecked, a box's USB_B crossover in front of the THVD1406 sat on the
            # OV-off FETs' pads (2026-12-02, the user) - the pair's own gap test cannot see foreign copper
            if not items_legal(B, P, twist_items, strict=True):
                for nm, d in stubs:
                    B.tracks.remove((nm, 'seg', tuple(d)))
                B.rebuild()
                log.append(f'  PAIR FAIL {P}/{N} the crossover in front of B at ({T[0]:.2f}, {T[1]:.2f}) hits other '
                           f'copper: {items_conflict(B, P, twist_items)}')
                return False
            endB = T
        for nm, k, d in twist_items:
            B.add_track(nm, k, d)
    lc = b_cost if isinstance(b_cost, tuple) else (1.0, b_cost)
    path, why = None, ''
    # add_track() updates the dynamic fields item by item; one rebuild here makes the leg search see the fan-out and twist
    # copper as a single picture, consistent with B.tracks (cheap next to the search itself).
    B.rebuild()
    # the pair leaves and reaches its fan-outs straight for a few cells, so its offset lines meet the stubs square - on
    # the stubs' layer (F.Cu at pads; a 'handoff' terminal on planned copper names its own, 2026-12-02: the boxes' USB
    # pair starts on B.Cu)
    LA = layersA[0] if layersA[0] == layersA[1] else 0
    LB = layersB[0] if layersB[0] == layersB[1] else 0
    cA, cB = (LA, gi(startA[1], Y0), gi(startA[0], X0)), (LB, gi(endB[1], Y0), gi(endB[0], X0))
    kA = PAIR_END_RUNS.get((P, 'A', ends[0]), PAIR_END_RUNS.get((P, 'A'), PAIR_END_RUN))
    kB = PAIR_END_RUNS.get((P, 'B', ends[1]), PAIR_END_RUNS.get((P, 'B'), PAIR_END_RUN))
    # The freedom window has to cover the run asked for.  At a flat 2.0 mm it reached only 40 cells, so any longer
    # request - the 2.75 mm (55-cell) escape necks below the input ESDs, see PAIR_END_RUNS - was out of bounds,
    # straight_cells() answered None and the run silently fell back to PAIR_END_RUN (0.2 mm).  Measured on the board
    # before this fix: 0.76 mm of straight run below U101/U301 against 1.31 mm above them, i.e. the pair converged
    # right under the ESD's middle pad instead of running down beside it.
    RA = NetRouter(B, P, PAIR_FAT, window_of([startA], max(2.0, (kA + 4) * G + 0.4)), layers=(LA,), fan_cost=0.0)
    RB = NetRouter(B, P, PAIR_FAT, window_of([endB], max(2.0, (kB + 4) * G + 0.4)), layers=(LB,), fan_cost=0.0)
    if os.environ.get('ROUTE_END_RUN_DEBUG'):
        for tag, R_, c_, d_, k_ in (('A', RA, cA, outA, kA), ('B', RB, cB, outB, kB)):
            print(f'  end run {P} {tag}: asked {k_} cells ({k_ * G:.2f} mm), '
                  f'got {None if straight_cells(R_, c_, d_, k_) is None else k_}', flush=True)
    head = next((h for h in (straight_cells(RA, cA, outA, k) for k in (kA, PAIR_END_RUN, 2, 0)) if h is not None), [])
    tail = next((t for t in (straight_cells(RB, cB, outB, k) for k in (kB, PAIR_END_RUN, 2, 0)) if t is not None), [])
    s0 = head[-1] if head else cA
    e0 = tail[-1] if tail else cB
    e0xy = (X0 + e0[2] * G, Y0 + e0[1] * G)
    if wps:
        B.lane_plan = [tuple(startA[:2])] + [(x, y) for x, y, *_ in wps] + [tuple(endB[:2])]
        try:
            path, why = lane_search(B, P, s0, outA, wps, e0xy, (-outB[0], -outB[1]), layers, lc)
        finally:
            B.lane_plan = None
    else:
        win = window_of([startA, endB], WINDOW)
        for grow in (0.0, 15.0, 40.0):
            w = (win[0] - grow, win[1] - grow, win[2] + grow, win[3] + grow)
            R = NetRouter(B, P, PAIR_FAT, w, via_r=PAIR_VIA_R, layers=layers, max_turn=1, fan_cost=0.0,
                          layer_cost=lc, via_cost=60.0, h_weight=1.3)
            path = R.search({s0}, {e0}, e0xy, start_dir=outA, end_dir=(-outB[0], -outB[1]), max_exp=6_000_000)
            if path:
                break
        if not path:
            # A link with no planned lane that fails in the general search has to say so: this branch used to leave a bare
            # "PAIR FAIL P/N" with no reason in the log (the RP_DP link failed silently here on the first rev-8 run).
            why = f'no pair path from {s0} to {e0} within {WINDOW + 40.0:.0f} mm of the direct line'
            log.append('  ' + block_report(B, P, [(X0 + s0[2] * G, Y0 + s0[1] * G), (X0 + e0[2] * G, Y0 + e0[1] * G)]))
            # The block report only lists the copper *cells* around the two ends, and the ones that matter here are
            # foreign nets - the pair's own stubs and empty cells say nothing.  The straight attempt between the ends
            # says which cell the fat centre line cannot occupy and what it hits there (fd = clearance to the nearest
            # foreign copper of the net code it names), which is what distinguishes a tight corridor from a search that
            # never started: Hub-0's port-4 stub pair fails this way with nothing foreign anywhere near either end.
            log.append('  straight attempt: ' + str(items_conflict(B, P, [
                (P, 'seg', (X0 + s0[2] * G, Y0 + s0[1] * G, e0xy[0], e0xy[1], PAIR_FAT, 0))])))
    if path:
        path = [cA] + head[:-1] + path + list(reversed(tail[:-1])) + ([cB] if tail else [])
    if not path:
        log.append(f'  PAIR FAIL {P}/{N} {why}')
        for nm, d in stubs:
            B.tracks.remove((nm, 'seg', tuple(d)))
        for nm, k, d in twist_items:
            B.tracks.remove((nm, k, tuple(d)))
        B.rebuild()
        return False
    runs = recut_rows(drop_flat_detours(B, P, drop_layer_blips(centre_runs(path))))
    # offset lines; P is on side sA relative to the travel direction
    items = []
    prev_end = None
    end_row = None
    dump = os.environ.get('ROUTE_DUMP_PAIR')          # debugging: the pair's centre runs and offset lines
    dbg = [] if dump in (P, N, 'all') else None

    def lay_row(pL, pp_end, pn_end, din, v, L, drow, lp0, ln0, fwd=()):
        """The via row of a layer change at v: from the arriving lines' ends (layer pL) down to the new lines'
        starts lp0 / ln0 (layer L).  Returns its items."""
        # layer change: two vias either side of the centre line.  Square is preferred; when only a narrow band
        # is free, pair_vias staggers the two lines in line instead (the site search used the same helper, so
        # the two agree on the geometry).
        # The row is square to the direction the pair *continues* in, not to the one it arrives in.  The lines
        # emitted from this row (lp / ln) are offset perpendicular to the new run, so a row placed across din
        # disagrees with them whenever the pair turns at the via: measured, H1_MS arrived at 45 degrees and left
        # due west, the vias went onto a diagonal row, and the N via came out 0.45 mm from the P line's centre
        # (needs 0.525) - "lines only 0.075 mm apart (want 0.150) at (114.21,145.62)".  Square to the new run,
        # the two lines' connectors fan out from the incoming offsets to the vias (mirrored about the axis), which
        # keeps each line on its own side.  A pair that arrives straight through the row has din == -dnew, so
        # nothing changes for the common case.
        # That rule is only right when the turn is *gentle*: at a square corner the arriving line runs straight
        # into the row's own ends, and a row square to the new run puts one via on top of the partner's line -
        # measured on H0_MS (arrives west along its pad row, turns north at the via): "P via (144.85,153.75) /
        # N track (144.90,153.90)-(144.61,153.90)", 0.225 mm, i.e. it failed on its *own* copper and not for want
        # of room.  So the axis is measured, not assumed: the square-to-the-new-run row is taken when the pair's
        # own gap survives it, and the square-to-the-arrival row (and the staggered rows on the new run) are the
        # fallbacks - the same pair_min_gap() that fails the link afterwards decides, so an axis that would pinch
        # is never emitted.
        def row_items(vP, vN):
            return [(P, 'seg', (pp_end[0], pp_end[1], vP[0], vP[1], PAIR_W, pL)), (P, 'via', vP),
                    (N, 'seg', (pn_end[0], pn_end[1], vN[0], vN[1], PAIR_W, pL)), (N, 'via', vN),
                    (P, 'seg', (vP[0], vP[1], lp0[0], lp0[1], PAIR_W, L)),
                    (N, 'seg', (vN[0], vN[1], ln0[0], ln0[1], PAIR_W, L))]

        best = None
        for u, dt in ((drow, 0.0), (din, 0.0), (drow, 0.6), (drow, 0.9), (drow, 1.2)):
            vP, vN = pair_vias(v, u, s_route, dt)
            if not (legal_via(B, vP[0], vP[1], P) and legal_via(B, vN[0], vN[1], N)):
                continue
            trial = row_items(vP, vN)
            gap, _gw, _gd = pair_min_gap(items + list(fwd) + trial, P, N)
            if gap >= PAIR_S + 0.10:               # this row is clean: take it, no need to look further
                best = (gap, u, dt, vP, vN, trial)
                break
            if best is None or gap > best[0] + 1e-9:
                best = (gap, u, dt, vP, vN, trial)
        if best is None:                            # no legal site at all: let the caller's check report the pinch
            vP, vN = pair_vias(v, drow, s_route, 0.0)
            best = (0.0, drow, 0.0, vP, vN, row_items(vP, vN))
        rgap, ru, rdt, vP, vN, trial = best
        if VIA_DEBUG:
            print(f'    row L{pL}->{L} at {v} din={tuple(round(q, 2) for q in din)} '
                  f'drow={tuple(round(q, 2) for q in drow)} -> u={tuple(round(q, 2) for q in ru)} dt={rdt} '
                  f'gap={rgap:.3f} P={tuple(round(q, 2) for q in pp_end)}->{vP} '
                  f'N={tuple(round(q, 2) for q in pn_end)}->{vN}', flush=True)
        return trial

    for k, (L, pts) in enumerate(runs):
        if len(pts) < 2:
            pts = [pts[0], pts[0]]
        if math.hypot(pts[-1][0] - pts[0][0], pts[-1][1] - pts[0][1]) < 1e-6:
            # A one-cell run: the search changed layer right on a terminal's escape cell (its via on the end cell).
            # The terminal's stubs are on their own layer, so that via row must still be laid (2026-12-02: AT32_USB
            # came up at the AT32 with no via at all - its B.Cu line and the F.Cu stubs 0.6 mm apart, unconnected):
            # at the start the next run's row starts from the stubs' ends, at the end a row joins the last run to them.
            if k == 0 and len(runs) > 1 and runs[1][0] != L and not twist_items:
                prev_end = (L, stA_P[-1], stA_N[-1], outA)
            elif k == len(runs) - 1 and prev_end is not None and prev_end[0] != L and not twist_items:
                end_row = (L, pts[0], stB_P[-1], stB_N[-1])
            continue
        pts = smooth_turns(unloop(pts))       # a loop in the centre line folds the pair's own lines onto each other
        lp = offset_polyline(pts, s_route * PAIR_O)
        ln = offset_polyline(pts, -s_route * PAIR_O)
        lp, ln = trim_pair_tails(lp, ln)      # a cut mitre at a sharp tail otherwise ends both lines on one point
        if dbg is not None:
            dbg.append((L, pts, lp, ln))
        if prev_end is not None:
            (pL, pp_end, pn_end, din) = prev_end
            fwd = ([(P, 'seg', (a[0], a[1], b[0], b[1], PAIR_W, L)) for a, b in zip(lp, lp[1:])]
                   + [(N, 'seg', (a[0], a[1], b[0], b[1], PAIR_W, L)) for a, b in zip(ln, ln[1:])])
            items += lay_row(pL, pp_end, pn_end, din, pts[0], L, run_dir(pts) or din, lp[0], ln[0], fwd)
        for a, b in zip(lp, lp[1:]):
            items.append((P, 'seg', (a[0], a[1], b[0], b[1], PAIR_W, L)))
        for a, b in zip(ln, ln[1:]):
            items.append((N, 'seg', (a[0], a[1], b[0], b[1], PAIR_W, L)))
        din = unit((pts[-1][0] - pts[-2][0], pts[-1][1] - pts[-2][1]))
        prev_end = (L, lp[-1] if lp else None, ln[-1] if ln else None, din)
    if end_row is not None:                   # the layer change on the end cell (above): its row into the stubs
        L, v, eP, eN = end_row
        pL, pp_end, pn_end, din = prev_end
        into = (-outB[0], -outB[1])           # square to the way into the pins (the run's last step can be 0 long)
        items += lay_row(pL, pp_end, pn_end, din if math.hypot(*din) > 0.5 else into, v, L, into, eP, eN)
    run_note = ''
    if in_run:
        # routed as if no crossover were needed, so P's line ends on N's stub at B: the twist goes into the run now
        segs = lambda pts: [(a[0], a[1], b[0], b[1], PAIR_W, 0) for a, b in zip(pts, pts[1:])]
        twisted, run_note = twist_in_run(B, P, N, items, segs(stA_P) + segs(stA_N), segs(stB_P) + segs(stB_N), log)
        if twisted is None:
            for nm, d in stubs:
                B.tracks.remove((nm, 'seg', tuple(d)))
            B.rebuild()
            log.append(f'  PAIR FAIL {P}/{N} {run_note}')
            return False
        items = twisted
        run_note = ', ' + run_note
    for nm, k, d in items:
        if k == 'seg' and math.hypot(d[2] - d[0], d[3] - d[1]) < 1e-4:
            continue
        B.add_track(nm, k, d)
    lenP = sum(math.hypot(d[2] - d[0], d[3] - d[1]) for nm, k, d in items if nm == P and k == 'seg')
    lenN = sum(math.hypot(d[2] - d[0], d[3] - d[1]) for nm, k, d in items if nm == N and k == 'seg')
    nv = sum(1 for nm, k, d in items if k == 'via')
    if dbg is not None:                       # why the two lines do not look like a pair: their own runs
        for k, (L, pts, lp, ln) in enumerate(dbg):
            print(f'  DUMP {P}/{N} run {k} L{"FB"[L]} centre {len(pts)} pts {pts[0]} -> {pts[-1]}', flush=True)
            print('       C ' + ' '.join(f'({q[0]:.2f},{q[1]:.2f})' for q in pts), flush=True)
            print(f'       P {len(lp)} pts ' + ' '.join(f'({q[0]:.2f},{q[1]:.2f})' for q in lp), flush=True)
            print(f'       N {len(ln)} pts ' + ' '.join(f'({q[0]:.2f},{q[1]:.2f})' for q in ln), flush=True)
    gap, gwhere, gdetail = pair_min_gap([(P, 'seg', d) for nm, d in stubs if nm == P] + [(N, 'seg', d) for nm, d in stubs if nm == N]
                                        + twist_items + items, P, N)
    if gap < PAIR_S - 1e-6:
        # A pair's own two lines must keep the pair spacing (PAIR_S = the DRC clearance).  A corridor a fraction of
        # a millimetre too narrow used to be answered by squeezing the two lines together, which is a short; fail
        # instead, so the caller's retry ladder (other link orders, other waypoints) gets another chance.
        for nm, d in stubs:                       # stubs are (net, segment) without a kind field
            if (nm, 'seg', tuple(d)) in B.tracks:
                B.tracks.remove((nm, 'seg', tuple(d)))
        for nm, k, d in list(twist_items) + items:
            if (nm, k, tuple(d)) in B.tracks:
                B.tracks.remove((nm, k, tuple(d)))
        B.rebuild()
        log.append(f'  PAIR FAIL {P}/{N} lines only {gap:.3f} mm apart (want {PAIR_S:.3f} mm) at '
                   f'({gwhere[0]:.2f},{gwhere[1]:.2f}) on {gwhere[2]} | {gdetail}')
        return False
    log.append(f'{P}/{N}: {len(path)} cells, P {lenP:.2f} mm N {lenN:.2f} mm (skew {abs(lenP - lenN):.2f} mm), '
               f'{nv} vias{", swapped" if twist else ""}{run_note}, P-N gap {gap:.3f} mm')
    return True


# ── normal nets: routing with rip-up ──────────────────────────────────────────
def width_of(name):
    # a pair net's own branch routed as a signal (a box's Port B D+ / D- to the TS3USB221, 2026-12-02) keeps the
    # pair's width: check_copper holds every line of a pair to it
    if SPEC is not None and name in SPEC.get('_pair_nets', ()):
        return PAIR_W
    return POWER.get(name, W_SIG)


def layer_width(name, width, L):
    """A net's track width on routing layer L: a power rail at full width takes its width for that layer's copper
    (RAIL_LW); anything else (signals, a rail's light-load branches) is the same on every layer."""
    return RAIL_LW[name][L] if name in RAIL_LW and width == POWER[name] else width


def terminals(B, name):
    groups = []
    for ref, shapes in B.pads[name]:
        x0, y0, x1, y1 = shapes[0].bbox()
        c = pad_cells(shapes)
        groups.append([ref, c, set(c), ((x0 + x1) / 2, (y0 + y1) / 2), [('pad', c)]])
    # copper already on the net (fixed macros, pair stubs) merges the pads it touches; each connected piece of it
    # merges only its own pads, so fan-out stubs at both ends of a link still leave two terminals
    pieces = []   # [cells, [(kind, data)]] - the connected pieces of the net's copper
    for n, k, d in B.tracks:
        if n == name:
            cells = track_cells([(k, d)])
            match = [p for p in pieces if p[0] & cells]
            for p in match:
                cells |= p[0]
                pieces.remove(p)
            pieces.append([cells, [(k, d)] + [q for p in match for q in p[1]]])
    for cells, trks in pieces:
        merged = None
        for g in list(groups):
            if g[2] & cells:
                if merged is None:
                    merged = g
                    merged[1] |= cells
                    merged[2] |= cells
                    merged[4] += [('tracks', trks)]
                else:
                    merged[0] += '+' + g[0]
                    merged[1] |= g[1]
                    merged[2] |= g[2]
                    merged[4] += g[4]
                    merged[4] += [('tracks', trks)]
                    groups.remove(g)
    # the 5 V band (PERIMETER_5V) is copper too, on In2.Cu: every group with a via in it is joined through the zone
    if PERIMETER_5V and name == PERIMETER_5V['net'] and getattr(B, 'band', None) is not None:
        inband = [g for g in groups if any(L == 2 and B.band[j, i] for L, j, i in g[2])]
        if len(inband) > 1:
            m = inband[0]
            for g in inband[1:]:
                m[0] += '+' + g[0]
                m[1] |= g[1]
                m[2] |= g[2]
                m[4] += g[4]
                groups.remove(g)
    return [tuple(x) for x in groups]


MATE_ESCAPE = 1.0        # mm of straight F.Cu kept clear in front of an unrouted USB mate's IC pin


def mate_corridors(B, name):
    """While a full-speed USB line routes, the short straight way out of IC pins whose nets have no copper yet stays
    clear (no track, no via): its other line's pins (two adjacent pins otherwise take turns walling each other in) and
    its own pins' neighbours on the same IC (a USB line routed early must not wrap round in front of a select pin).
    ICs with a planned via fan-out (FANOUT_IC) reserve their pins' ways out already."""
    mate = mate_of(name)
    if not mate:
        return []
    routed = {t[0] for t in B.tracks}
    keys = []
    if mate in B.pads and mate not in B.pair_of and mate not in routed:
        keys += [(ref, shapes) for ref, shapes in B.pads[mate]]
    pad_net = {}
    for ref, _ in B.pads[name]:
        r, num = ref.split('.')
        if num.isdigit() and r not in FANOUT_IC:
            for nb in (int(num) - 1, int(num) + 1):
                pad_net[f'{r}.{nb}'] = None
    if pad_net:
        for n2, pads in B.pads.items():
            if n2 in (name, mate) or n2 in PLANES or n2 in B.pair_of or n2 in routed:
                continue
            keys += [(ref, shapes) for ref, shapes in pads if ref in pad_net]
    out = []
    for ref, shapes in keys:
        fp = B.board.FindFootprintByReference(ref.split('.')[0])
        if fp is None or len(fp.Pads()) < 6 or ref.split('.')[0] in FANOUT_IC:
            continue
        x0, y0, x1, y1 = shapes[0].bbox()
        px, py = (x0 + x1) / 2, (y0 + y1) / 2
        dx, dy = px - MM(fp.GetPosition().x), py - MM(fp.GetPosition().y)
        if abs(dx) > abs(dy):
            ex = x1 if dx > 0 else x0
            out.append((ex, py, ex + math.copysign(MATE_ESCAPE, dx), py))
        else:
            ey = y1 if dy > 0 else y0
            out.append((px, ey, px, ey + math.copysign(MATE_ESCAPE, dy)))
    return out


def _tree_src(parts):
    """Cells a branch-free route may attach at: pad cells, and the outer ends of the tree's chains - the chain tips
    (cells with degree <= 1 within the chain, on the layer(s) the chain runs on) - plus the centre of a via that is
    a chain end. Interior bends and mid-segment cells are never attachment points (a track joined there is a
    T-junction)."""
    src = set()
    for kind, data in parts:
        if kind == 'pad':
            src |= data
            continue
        items = [(k, d) for k, d in data]
        cellsets = [track_cells([(k, d)]) for k, d in items]
        parent = list(range(len(items)))

        def find(a):
            while parent[a] != a:
                parent[a] = parent[parent[a]]
                a = parent[a]
            return a

        for i in range(len(items)):
            for j in range(i + 1, len(items)):
                if cellsets[i] & cellsets[j]:
                    parent[find(i)] = find(j)
        chains = {}
        for i, (k, d) in enumerate(items):
            chains.setdefault(find(i), []).append((k, d))
        for c in chains.values():
            seg_layers = {int(d[5]) for k, d in c if k != 'via'}
            chain_cells = set()
            for k, d in c:
                chain_cells |= track_cells([(k, d)])
            tips = set()
            for (L, j, i) in chain_cells:
                if L not in seg_layers:
                    continue
                nb = sum(1 for dj, di in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)]
                         if (L, j + dj, i + di) in chain_cells)
                if nb <= 1:
                    tips.add((L, j, i))
            # a via at a chain end: its centre is an attachment point on all layers.  A via where the chain changes
            # layer (an F.Cu piece ends on it, a B.Cu piece starts) ends a piece on each layer but is no chain end:
            # counted across its layers it has two neighbours, and a branch joined there is a T
            nb8 = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)]
            for k, d in c:
                if k != 'via':
                    continue
                x, y = d
                vj, vi = gi(y, Y0), gi(x, X0)
                deg = sum(1 for L in seg_layers for dj, di in nb8 if (L, vj + dj, vi + di) in chain_cells)
                if deg >= 2:
                    tips -= {(L, vj, vi) for L in range(NL)}
                elif any((L, vj, vi) in tips for L in seg_layers):
                    for L in range(NL):
                        src.add((L, vj, vi))
            for (L, j, i) in tips:
                src.add((L, j, i))
    return src


def route_net(B, name, width, log, plan=None):
    """Route one net. With plan (a dict) nothing is added to the board: the tracks and every window the searches
    looked at are collected in plan['tracks'] / plan['windows'] for a later commit (see route_all)."""
    p = plan if plan is not None else {}
    p.setdefault('tracks', [])
    p.setdefault('windows', [])
    own_vias = []
    avoid = mate_corridors(B, name)
    terms = terminals(B, name)
    if len(terms) < 2:
        return []
    # the video ESD slow lines (SPEC esd_attach {net: (receptacle pad, near ESD pad, far ESD pad)}, Type B: AUX+ / AUX- /
    # HPD on a lane package's spare channel, whose fixed stub only crosses the package from the near (receptacle-facing)
    # pad to the far (board-facing) one).  The line must be one chain through the channel: receptacle -> near pad ->
    # stub -> far pad -> board.  So the merged ESD group is the root, the receptacle pad joins at the near pad only and
    # every other pad at the far pad or the board side's own copper only, and each side's route is held off the stub
    # and the other side's copper like a foreign net (NetRouter halo) - before, the bridge from the receptacle ran to
    # the via the board side had dropped beside the far pad (AUX-), or the board side joined the near pad or the bridge
    # (HPD), and the ESD hung off the line as a stub.
    esd = SPEC.get('esd_attach', {}).get(name) if SPEC else None
    esd_root = None
    if esd:
        rec_pad, near_pad, far_pad = esd
        esd_root = next((i for i, t in enumerate(terms) if {near_pad, far_pad} <= set(t[0].split('+'))), None)
        if esd_root is None:
            log.append(f'  ESD {name}: no stub joins {near_pad} and {far_pad} - routed as a plain net')
    if esd_root is not None:
        def _pad_shapes(ref):
            return [sh for r, shs in B.pads[name] if r == ref for sh in shs]

        def _item_shapes(items):
            out = []
            for kind, d in items:
                if kind == 'via':
                    out.append(Shape('circle', (d[0], d[1], VIA_D / 2), -1, tuple(range(NL))))
                else:
                    out.append(Shape('seg', (d[0], d[1], d[2], d[3], d[4] / 2), -1, (int(d[5]),)))
            return out
        esd_pad = {'rec': _pad_shapes(near_pad), 'board': _pad_shapes(far_pad)}
        esd_cells = {side: pad_cells(shs) for side, shs in esd_pad.items()}
        # the group's fixed copper: the stub (the one piece touching both pads) and each side's planned end, if the
        # board has one (Type B's ESD_BRIDGE_ENDS in lane_stubs: a stub and via off the near pad, where two lines met
        # in one pocket) - that end belongs to its side, and its side's route joins it at its tip (the via), not at
        # the pad it leaves
        fixed = []
        for kind, data in terms[esd_root][4]:
            if kind == 'tracks':
                fixed += [it for it in data if it not in fixed]
        fixed_cells = [track_cells([it]) for it in fixed]
        stub = {k for k, c in enumerate(fixed_cells) if c & esd_cells['rec'] and c & esd_cells['board']}
        side_items = {}
        for sd in ('rec', 'board'):
            reach, got, grown = set(esd_cells[sd]), set(), True
            while grown:
                grown = False
                for k, c in enumerate(fixed_cells):
                    if k not in stub and k not in got and c & reach:
                        got.add(k)
                        reach |= c
                        grown = True
            side_items[sd] = [fixed[k] for k in sorted(got)]
        esd_stub = _item_shapes([fixed[k] for k in sorted(stub)])
        esd_side_parts = {sd: [('tracks', side_items[sd])] if side_items[sd] else [('pad', esd_cells[sd])]
                          for sd in ('rec', 'board')}                          # each side's own tree
        esd_side_geom = {sd: list(esd_pad[sd]) + _item_shapes(side_items[sd]) for sd in ('rec', 'board')}
        if rec_pad in terms[esd_root][0].split('+'):
            # the receptacle pad already on the group (a planned bridge, or a straight-through channel's stub): it is
            # receptacle-side copper - only board-side pads are left to join, at the far pad side
            esd_side_geom['rec'] += _pad_shapes(rec_pad)
        for i, t in enumerate(terms):        # the pads still to join (and their fixed copper) belong to their side
            if i != esd_root:                # from the start: a route must not touch one before it is joined either
                sd = 'rec' if rec_pad in t[0].split('+') else 'board'
                esd_side_geom[sd] += [sh for r in t[0].split('+') for sh in _pad_shapes(r)]
                esd_side_geom[sd] += _item_shapes([it for kind, data in t[4] if kind == 'tracks' for it in data])
    pads = [(lbl, tgt) for lbl, tgt, _, _, _ in terms]
    allcells = [a for _, _, a, _, _ in terms]
    centers = [c for _, _, _, c, _ in terms]
    light = LIGHT_LOADS.get(name, ())
    is_light = [bool(light) and all(part.startswith(light) for part in lbl.split('+')) for lbl, _ in pads]
    heavy = [k for k in range(len(pads)) if not is_light[k]] or list(range(len(pads)))
    cx = sum(centers[k][0] for k in heavy) / len(heavy)
    cy = sum(centers[k][1] for k in heavy) / len(heavy)
    root = min(heavy, key=lambda k: (centers[k][0] - cx) ** 2 + (centers[k][1] - cy) ** 2)
    if esd_root is not None:
        root = esd_root
    tree = set(allcells[root])
    tree_pts = [centers[root]]
    parts = list(terms[root][4])
    heavy_tree, heavy_pts = set(tree), list(tree_pts)
    heavy_parts = list(parts)
    branch_free = name not in POWER and name not in PLANES
    remaining = [k for k in range(len(pads)) if k != root]
    failed = []
    while remaining:
        k = min(remaining, key=lambda k: (is_light[k], min((centers[k][0] - p[0]) ** 2 + (centers[k][1] - p[1]) ** 2
                                                            for p in tree_pts)))
        remaining.remove(k)
        ref, tgt = pads[k]
        heavy = not is_light[k]
        src, src_pts = (heavy_tree, heavy_pts) if heavy else (tree, tree_pts)
        src_parts = heavy_parts if heavy else parts
        block = None
        halo = ()
        side = None
        if esd_root is not None:
            side = 'rec' if rec_pad in ref.split('+') else 'board'
            other = 'board' if side == 'rec' else 'rec'
            # held off: the stub (except right at this side's own pad, where the stub ends) and all the other side's
            # copper - its ESD pad included
            halo = ([(sh, esd_pad[side]) for sh in esd_stub]
                    + [(sh, ()) for sh in esd_side_geom[other]])
        if branch_free:
            src = _tree_src(src_parts)
            if side is not None:
                # the receptacle joins the near pad (or its planned end's via); the board side the far pad (or its
                # planned end's via) or its own tree's ends - never the pad a planned end leaves
                src = _tree_src(esd_side_parts[side]) - (esd_cells[side] if side_items[side] else set())
            block = set()
            for kind, data in src_parts:
                if kind == 'pad':
                    block |= data
                else:
                    for k2, d2 in data:
                        block |= track_cells([(k2, d2)])
            block -= src     # the endpoints the path may start at
            block -= tgt     # the destination pad
        if tgt & src:
            tree |= allcells[k]
            tree_pts.append(centers[k])
            parts.append(('pad', allcells[k]))
            if side is not None:
                esd_side_parts[side].append(('pad', allcells[k]))
            if heavy:
                heavy_tree |= allcells[k]
                heavy_pts.append(centers[k])
                heavy_parts.append(('pad', allcells[k]))
            continue
        path = None
        near = min(src_pts, key=lambda p: (p[0] - centers[k][0]) ** 2 + (p[1] - centers[k][1]) ** 2)
        rail = name in POWER
        wk = min(width, LIGHT_W) if is_light[k] else width
        widths = {wk} if rail else {width, min(width, 0.25), W_SIG}
        for w in sorted(widths, reverse=True):
            for grow in ((200.0,) if DESPERATE else (WINDOW, WINDOW * 3, 200.0)):
                win = window_of([near, centers[k]], grow)
                R = NetRouter(B, name, w, win, own_vias=own_vias, avoid=avoid, neck=rail, block=block,
                              halo=halo)
                if grow != WINDOW and not R.reachable(src, tgt):
                    p['windows'].append(win)
                    continue
                path = R.search(src, tgt, centers[k])
                if not path:
                    path = R.search(tgt, src, near)
                p['windows'].append(R.explored if path and R.explored else win)
                if path:
                    break
            if path:
                break
        if not path:
            failed.append((ref, centers[k]))
            log.append(f'  FAIL {name} -> {ref}')
            continue
        tr = path_to_tracks(path, cell_widths(R, path, w) if rail else w)
        p['tracks'] += tr
        own_vias += [d for kind, d in tr if kind == 'via']
        tree |= allcells[k] | track_cells(tr)
        tree_pts.append(centers[k])
        parts.append(('pad', allcells[k]))
        if tr:
            parts.append(('tracks', list(tr)))
        if side is not None:
            esd_side_parts[side].append(('pad', allcells[k]))
            if tr:
                esd_side_parts[side].append(('tracks', list(tr)))
            esd_side_geom[side] += _item_shapes(tr)
        if heavy:
            wide = [(kind, d) for kind, d in tr if kind == 'via' or d[4] >= w - 1e-6]
            necked = rail and len(wide) < len(tr)
            heavy_tree |= (set() if necked else allcells[k]) | track_cells(wide)
            heavy_pts.append(centers[k])
            if not necked:
                heavy_parts.append(('pad', allcells[k]))
                if tr:
                    heavy_parts.append(('tracks', list(wide)))
    if plan is None:
        for kind, data in p['tracks']:
            B.add_track(name, kind, data)
    return failed


def harden(R, B, nets, width):
    """Rip-through (soft) cells next to copper of these nets become blocked: that copper cannot be ripped up."""
    thr, vthr = [CLR + w / 2 + EPS for w in R.lw], CLR + VIA_D / 2 + EPS     # per layer: a rail is wider on In2.Cu
    for nm, kind, d in B.tracks + B.reserved + B.escape_items():
        if nm not in nets or nm == R.name:
            continue
        if kind == 'seg':
            sh, layers = Shape('seg', (d[0], d[1], d[2], d[3], d[4] / 2), -1, (int(d[5]),)), (int(d[5]),)
        else:
            sh, layers = Shape('circle', (d[0], d[1], VIA_D / 2), -1, tuple(range(NL))), tuple(range(NL))
        j0, j1, i0, i1 = sh.window()
        j0, j1, i0, i1 = max(j0, R.j0), min(j1, R.j1), max(i0, R.i0), min(i1, R.i1)
        if j0 >= j1 or i0 >= i1:
            continue
        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
        dd = sh.dist(X, Y)
        sj, si = slice(j0 - R.j0, j1 - R.j0), slice(i0 - R.i0, i1 - R.i0)
        for L in layers:
            R.soft[L][sj, si] &= dd >= thr[L]
        R.via_soft[sj, si] &= dd >= vthr


def find_blockers(B, name, width, plane_hits=None, hard=()):
    """Nets whose copper a soft (rip-through) route of this net crosses; plane-net cells go to plane_hits. The route
    does not cross copper of the nets in hard (pairs, protected or rip-limited nets: they are not ripped up anyway)."""
    plane_codes = {B.code(pn): pn for pn in PLANES}
    terms = terminals(B, name)
    blockers = set()
    tree = set(terms[0][2])
    hard = set(hard)
    for ref, cells, allc, centre, _ in terms[1:]:
        win = window_of([terms[0][3], centre], WINDOW * 2)
        R = NetRouter(B, name, width, win, soft=True, neck=name in POWER)
        if hard:
            harden(R, B, hard, width)
        path = R.search(tree, cells, centre, max_exp=20_000_000) or R.search(cells, tree, terms[0][3], max_exp=20_000_000)
        if not path:
            continue
        own = B.code(name)
        hits = []
        for (L, j, i) in path:
            jj, ii = j - R.j0, i - R.i0
            if not R.flat[L][jj * R.nx + ii]:
                hits.append((L, j, i, B.dyn.n1[L, j, i]))
        for a, b in zip(path, path[1:]):          # a layer change where no via fits yet: what is too close to it
            if a[0] != b[0] and not R.viaf[(a[1] - R.j0) * R.nx + (a[2] - R.i0)]:
                for Lx in range(NL):
                    if B.dyn.d1[Lx, a[1], a[2]] < CLR + VIA_D / 2 + EPS:
                        hits.append((Lx, a[1], a[2], B.dyn.n1[Lx, a[1], a[2]]))
        for L, j, i, n in hits:
            if n == own:
                continue
            if n in plane_codes and plane_hits is not None:
                plane_hits.append((plane_codes[n], L, j, i))
            for nm, c in B.netcode.items():
                if c == n:
                    blockers.add(nm)
        tree |= set(path)
    return blockers


def mate_of(name):
    """The other line of a full-speed (normal-net) USB pair: X_DP <-> X_DM, X_DP_PIN <-> X_DM_PIN."""
    m = re.match(r'(.*_D)([PM])(_PIN)?$', name)
    return m and m.group(1) + ('M' if m.group(2) == 'P' else 'P') + (m.group(3) or '')


def escape_order(B, nets, ref):
    """Order a dense IC's nets so none walls in a pin routed after it: per side, nets turning the same way leave
    innermost first (on the south side, of the nets heading east the rightmost pin goes first and hugs the corner;
    the ones further along go round it). Straight-out nets first, nets with pins on several sides (power) last."""
    fp = B.board.FindFootprintByReference(ref)
    c = fp.GetPosition()
    cx, cy = MM(c.x), MM(c.y)

    def centre(shapes):
        x0, y0, x1, y1 = shapes[0].bbox()
        return (x0 + x1) / 2, (y0 + y1) / 2

    def key(n):
        mine = [centre(s) for r, s in B.pads[n] if r.split('.')[0] == ref]
        other = [centre(s) for r, s in B.pads[n] if r.split('.')[0] != ref]
        if len(mine) != 1 or not other:
            return (9, 0, 0.0)
        px, py = mine[0]
        ox, oy = sum(p[0] for p in other) / len(other), sum(p[1] for p in other) / len(other)
        if abs(px - cx) > abs(py - cy):              # west / east side: pins along y
            side, along, d = (0 if px < cx else 2), py, oy - py
        else:                                        # north / south side: pins along x
            side, along, d = (1 if py < cy else 3), px, ox - px
        heading = 0 if abs(d) < 2.0 else (1 if d > 0 else -1)
        return (side, abs(heading), -heading * along)
    return sorted(nets, key=key)


def route_span(B, n):
    xs = [s[0].bbox()[0] for _, s in B.pads[n]]
    ys = [s[0].bbox()[1] for _, s in B.pads[n]]
    return (max(xs) - min(xs)) + (max(ys) - min(ys))


def split_fallback(B, P, N, termA, termB, log, max_len=20.0, max_skew=1.5, min_gap=None):
    """Last resort for a differential link: route the two lanes as *single* nets, one after the other, and keep the
    result only if it is electrically sane - both lanes short, lengths matched, the two lanes not merged.

    Why this may be allowed at all: on this board both lanes are referenced to a solid plane, so at USB 2.0 high speed a
    lone line is 55-60 ohm instead of one 45 ohm leg of a 90 ohm pair, and the differential mode is hardly doing the
    work over a short run - the eye at 480 Mbit/s is set by the connectors, not by 10-20 mm of lane.  What is *not*
    allowed is a long or mismatched split, and the two lanes must not end up merged; so the length, the mismatch and the
    closest approach are measured and logged, and anything outside the budgets is refused rather than kept.
    It is the answer for a link whose own fan-out reservations leave the pair no legal corridor at all: without it the
    link loses its copper completely (a USB connection missing from the board).  On success the link is real copper, but
    marked 'split' in the log so it can be reviewed and, if wanted, fixed by moving the reservations instead."""
    if min_gap is None:
        min_gap = CLR + PAIR_W - 1e-6
    n0 = len(B.tracks)
    av = f'__split_{N}'                       # the first lane's copper, made foreign to the second
    B.release_escape([P, N])                  # the reservations are exactly what the pair could not use: drop them

    def _undo():
        del B.tracks[n0:]
        B.rebuild()
        B.restore_escape([P, N])

    def _one_order(first, second, hard_mate):
        """Route 'first' singly, then 'second' - with the first lane's copper as foreign copper when hard_mate, or with
        the two lanes free to interleave (they end up judged by the measured gap).  None if it does not come out."""
        del B.tracks[n0:]
        B.rebuild()
        if not route_net(B, first, PAIR_W, log):
            return None
        if hard_mate:
            for _nm2, _k2, _d2 in list(B.tracks[n0:]):
                B.add_track(av, _k2, _d2, fixed=True)
        good = route_net(B, second, PAIR_W, log)
        for it in [(nm, k, d) for nm, k, d in B.tracks if nm == av]:
            B.tracks.remove(it)
            if it in B.fixed:
                B.fixed.remove(it)
        B.netcode.pop(av, None)
        B.rebuild()
        return True if good else None

    # Three things are tried, hardest constraint first: each lane first and dodging the other; then each lane with the
    # two free to interleave - which is what a pair squeezed out of a blocked pad field needs.  Free interleaving is
    # only accepted if the measured closest approach passes, so "free" cannot turn into merged copper.
    best = None
    for first, second, hard in ((P, N, True), (N, P, True), (P, N, False), (N, P, False)):
        if not _one_order(first, second, hard):
            log.append(f'  SPLIT {P}/{N}: {first} then {second} '
                       f'({"dodging the mate" if hard else "lanes free"}) does not come out')
            continue

        def _pieces(nm):
            return [d for n2, k, d in B.tracks[n0:] if n2 == nm and k == 'seg']

        def _len(nm):
            return sum(math.hypot(d[2] - d[0], d[3] - d[1]) for d in _pieces(nm))

        def _sample(d):
            n = max(int(math.hypot(d[2] - d[0], d[3] - d[1]) / G), 1)
            return [(d[0] + (d[2] - d[0]) * t / n, d[1] + (d[3] - d[1]) * t / n) for t in range(n + 1)]

        lp, ln = _len(P), _len(N)
        dp, dn = _pieces(P), _pieces(N)
        gap = min((_on_seg(x, y, d2, tol=1e9)[1]
                   for d in dp for x, y in _sample(d) for d2 in dn), default=99.0)
        why = []
        if max(lp, ln) < 0.5:
            # Nothing was measured for one lane: route_net reported success but its copper is not in B.tracks from the
            # mark this function took.  A split that cannot be measured is not a split that may be trusted.
            why.append(f'no copper measured (P {lp:.2f}, N {ln:.2f} mm)')
        if max(lp, ln) > max_len:
            why.append(f'longest lane {max(lp, ln):.2f} mm > {max_len:.0f} mm')
        if abs(lp - ln) > max_skew:
            why.append(f'skew {abs(lp - ln):.2f} mm > {max_skew:.1f} mm')
        if gap < min_gap:
            why.append(f'lanes {gap:.3f} mm apart < {min_gap:.2f} mm')
        if why:
            log.append(f'  SPLIT {P}/{N}: single-net routing refused ({first} first'
                       f'{", dodging" if hard else ", free"}) - ' + '; '.join(why))
            continue
        log.append(f'  SPLIT {P}/{N}: routed as two single nets ({first} first'
                   f'{", dodging the mate" if hard else ", lanes interleaved"}) - P {lp:.2f} mm, '
                   f'N {ln:.2f} mm (skew {abs(lp - ln):.2f} mm), closest approach {gap:.3f} mm '
                   f'- inside {max_len:.0f} mm / {max_skew:.1f} mm, both plane-referenced')
        best = True
        break
    if not best:
        _undo()
        return False
    return True


def route_all(B, names, log, first=(), protect=()):
    """Route names (first ones first, the rest by span) with rip-up. Nets in protect (USB, SPI, crystals) are
    only ever ripped up for each other, never for a lower-priority net."""
    def span(n):
        xs = [s[0].bbox()[0] for _, s in B.pads[n]]
        ys = [s[0].bbox()[1] for _, s in B.pads[n]]
        return (max(xs) - min(xs)) + (max(ys) - min(ys))

    order = [n for n in first if n in names] + sorted((n for n in names if n not in first), key=span)
    queue = list(order)
    ripped_count = {}
    lifted = {}
    walled = {}

    def plan_net(name):
        p = {'version': len(B.changes), 'log': []}
        p['failed'] = route_net(B, name, width_of(name), p['log'], plan=p)
        return p

    def stale(p):
        """Copper changed (added or removed) inside a window the plan looked at since it started."""
        for cx0, cy0, cx1, cy1 in B.changes[p['version']:]:
            for wx0, wy0, wx1, wy1 in p['windows']:
                if cx0 <= wx1 and wx0 <= cx1 and cy0 <= wy1 and wy0 <= cy1:
                    return True
        return False
    # the next WORKERS nets are planned on threads (the C search runs without the GIL) against the board as it is;
    # commits stay in queue order, and a plan whose windows saw a change since it started is planned again, so the
    # result is the same as routing one net after the other
    from concurrent.futures import ThreadPoolExecutor
    pool = ThreadPoolExecutor(WORKERS) if WORKERS > 1 else None
    spec, n_used, n_redo = {}, 0, 0
    while queue:
        if pool is not None:
            for n in queue[:WORKERS]:
                if n not in spec:
                    spec[n] = pool.submit(plan_net, n)
        name = queue.pop(0)
        t = time.time()
        live(net=name)
        p = spec.pop(name).result() if name in spec else None
        if p is None or stale(p):
            n_redo += p is not None
            p = plan_net(name)
        else:
            n_used += 1
        log += p['log']
        for kind, data in p['tracks']:
            B.add_track(name, kind, data)
        failed = p['failed']
        if not failed:
            B.release_escape([name])
        log.append(f'{name:16} pads={len(B.pads[name]):2} {"OK" if not failed else "FAILED"} ({time.time() - t:.1f}s)')
        print(log[-1], flush=True)
        live_result(name, not failed)
        if WATCH_NETS:
            watch_copper(B, f"route_all {name}")
        live()
        if failed:
            B.rip({name})
            plane_hits = []
            hard = {n for n in B.pair_of} | {n for n, c in ripped_count.items() if c >= RIP_LIMIT}
            if name not in protect:
                hard |= set(protect)
            found = find_blockers(B, name, width_of(name), plane_hits, hard=hard - {name})
            blockers = found - set(queue) - set(PLANES)
            blockers = {b for b in blockers if ripped_count.get(b, 0) < RIP_LIMIT and b not in B.pair_of}
            if name not in protect:
                blockers -= set(protect)
            mate = mate_of(name)
            if not blockers and mate in names and mate not in queue and ripped_count.get(mate, 0) < RIP_LIMIT:
                blockers = {mate}         # walled in by its own partner (it took the inner track): swap the order
            if not blockers and plane_hits and lifted.get(name, 0) < 2:
                # only plane fan-out copper (placed first) is in the way: lift it, those pads get a new via at the end
                lifted[name] = lifted.get(name, 0) + 1
                n_up = B.lift_plane(plane_hits, CLR + max(max(RAIL_LW.get(name, (width_of(name),))) / 2, VIA_D / 2) + G)
                log.append(f'  lifted {n_up} plane fan-out items for {name}')
                print(log[-1], flush=True)
                queue = [name] + queue
                continue
            # walled in by the fan-out reservations of nets still waiting: route those first (their real copper can be
            # ripped up, a reservation cannot), then this one
            waiting = {b for b in found & set(queue) if b in B.escape_on} - set(PLANES)
            if not blockers and waiting and walled.get(name, 0) < 2:
                walled[name] = walled.get(name, 0) + 1
                queue = [q for q in queue if q in waiting] + [name] + [q for q in queue if q not in waiting]
                log.append(f'  {name} walled in by the reservations of {sorted(waiting)}: routing those first')
                print(log[-1], flush=True)
                continue
            if not blockers and not (found - set(PLANES)) and name not in HARD_NETS and not DESPERATE:
                # nothing in the way the normal search can see: the way out is a long detour past its expansion
                # budget.  Search it as the last resort would, now and from here on.
                HARD_NETS.add(name)
                log.append(f'  {name}: no way through for the normal search, using the last-resort search for it')
                print(log[-1], flush=True)
                queue = [name] + queue
                continue
            if not blockers:
                why = sorted(found - set(PLANES)) or sorted(find_blockers(B, name, width_of(name)) - set(PLANES))
                log.append(f'  no rippable blockers for {name}; leaving it partly unrouted'
                           + (f' (in the way: {", ".join(why)})' if why else ' (no way through at all)'))
                print(log[-1], flush=True)
                if LIVE is not None and name not in LIVE.unrouted:
                    LIVE.unrouted.append(name)
                route_net(B, name, width_of(name), log)
                continue
            log.append(f'  rip-up {sorted(blockers)} for {name}')
            print(log[-1], flush=True)
            for b in blockers:
                ripped_count[b] = ripped_count.get(b, 0) + 1
            B.rip(blockers)
            queue = [name] + sorted(blockers, key=lambda n: (first.index(n) if n in first else 99)) + queue
    if pool is not None:
        pool.shutdown(wait=True, cancel_futures=True)
        log.append(f'  parallel planning: {n_used} plans committed as planned, {n_redo} re-planned after a conflict')
        print(log[-1], flush=True)


# ── cleanup: trim dangling track ends ────────────────────────────────────────
def _on_seg(px, py, d, tol=G):
    # G, not 0.01: fixed copper (the USB-C row joins, the crystal lanes) sits at exact connector/board coordinates that
    # are off-grid by up to half a pitch, and a routed path ends on the nearest grid cell - the two sides of a real
    # junction can be up to a full pitch apart in the coordinates (measured: a USB-C join bar at y 108.690 vs its
    # path end at 108.700, tol 0.01 and 0.010000000000005116 mm apart read as disconnected, and the trim deleted the
    # diagonal the net routed).  The segment's own copper is what connects, not its centre line.
    x1, y1, x2, y2 = d[0], d[1], d[2], d[3]
    dx, dy = x2 - x1, y2 - y1
    L2 = dx * dx + dy * dy
    tt = 0 if L2 == 0 else max(0.0, min(1.0, ((px - x1) * dx + (py - y1) * dy) / L2))
    return math.hypot(px - (x1 + tt * dx), py - (y1 + tt * dy)) <= tol, tt


def _end_connected(B, idx, name, L, px, py, shapes, by_net):
    for sh in shapes:
        if L in sh.layers and float(sh.dist(np.array([px]), np.array([py]))[0]) <= 1e-6:
            return True
    for j in by_net.get(name, ()):
        n2, k2, d2 = B.tracks[j]
        if j == idx or k2 == 'gone':
            continue
        if k2 == 'via':
            if math.hypot(d2[0] - px, d2[1] - py) <= G:
                return True
        elif int(d2[5]) == L and _on_seg(px, py, d2)[0]:
            return True
    return False


def cleanup_dangling_vias(B, log):
    """Drop a via that no copper of its own net touches - or connect it, when a same-net pad is within reach.

    ``cleanup_dangling`` only trims *segments*, so a via whose fan-out stub was never laid, or whose plane does not
    reach it, stays behind as isolated copper.  Measured before this: a +3V3 via beside C501.1 at (158.95, 130.85),
    1.28 mm from the pad, left the +3V3 net in two pieces and was the board's single unconnected item in the parity
    DRC.  A plane net's via is meant to be connected by the plane, so when a same-net pad is close the short stub from
    that pad is laid for it (if that stub is legal); a via that cannot be connected at all is removed.
    """
    plane_pads = {n: [s for _, sh in B.pads[n] for s in sh] for n in PLANES if n in B.pads}
    gone = stubbed = 0
    keep = getattr(B, 'return_vias', set())
    for it in [t for t in B.tracks if t[1] == 'via']:
        if it in keep:                    # a lane via's return path (return_vias): the planes join it
            continue
        name, _kind, d = it
        x, y = d[0], d[1]
        # a via standing in a pad of its own net is connected by that pad: the QFNs' exposed-pad GND arrays.  They used
        # to count as dangling (only segments were looked at), and each got a W_GND "stub" to the first GND pad in
        # reach - eight zero-length dots on the exposed pad, and from the corner via a 0.3 mm track onto the 0.25 mm
        # pin 11, 0.1346 mm from the unconnected pin 12 (the DRC's clearance error on all three hubs)
        touched = any(sh.dist(np.array([x]), np.array([y]))[0] < VIA_D / 2
                      for _, shapes in B.pads.get(name, []) for sh in shapes[:1])
        for n2, k2, d2 in B.tracks:
            if touched:
                break
            if n2 != name or k2 != 'seg':
                continue
            if _on_seg(x, y, d2, tol=VIA_D / 2 + CLR)[0] or math.hypot(x - d2[0], y - d2[1]) <= VIA_D:
                touched = True
                break
        if not touched and name in plane_pads:
            reach = VIA_D / 2 + 1.6
            for sh in plane_pads[name]:
                bx0, by0, bx1, by1 = sh.bbox()
                if not (bx0 - reach <= x <= bx1 + reach and by0 - reach <= y <= by1 + reach):
                    continue
                # into the pad, not onto its bounding box's edge: a stub ending on the edge (or off a rounded corner)
                # left its end outside the copper - check_copper "stubs" at D104.2 and C607.2 (2026-12-02)
                m = min(0.15, (bx1 - bx0) / 2, (by1 - by0) / 2)
                px = min(max(x, bx0 + m), bx1 - m)
                py = min(max(y, by0 + m), by1 - m)
                # a turned pad's box is its circumscribed one: a point in it can still be off the copper (U301.6 on
                # both boxes: 0.05 mm short of the 0.24 mm pad) - then the stub goes to the pad's centre
                if float(sh.dist(np.array([px]), np.array([py]))[0]) > 1e-6:
                    px, py = (bx0 + bx1) / 2, (by0 + by1) / 2
                w = W_GND if min(bx1 - bx0, by1 - by0) >= W_GND else W_SIG     # never wider than the pad it joins
                cand = (name, 'seg', (x, y, round(px, 4), round(py, 4), w, int(sh.layers[0])))
                if items_legal(B, name, [cand], strict=True):
                    B.add_track(name, 'seg', cand[2])
                    stubbed += 1
                    touched = True
                    break
        if not touched:
            B.tracks.remove(it)
            if it in B.fixed:
                B.fixed.remove(it)
            gone += 1
    if gone or stubbed:
        B.rebuild()
    log.append(f'dangling vias: {gone} dropped, {stubbed} connected by a stub to their own pad')


def merge_close_vias(B, log):
    """Two vias of one net whose drills are closer than HOLE_CLR (DRC hole_to_hole): one through via already reaches
    every layer, so the second is a layer change the path did not need.  Measured: Type B's sixth ESD run took SYS_IN
    F.Cu -> via (156.65, 152.1) -> a 0.46 mm B.Cu jog -> via (156.30, 152.40) -> In1.Cu, drills 0.161 mm apart (the
    search checks a via against the board's holes, not against the path's own earlier via).  One via is dropped with
    the jog between them; each other track that ended on it is bridged to the kept via on its own layer and width -
    only if that bridge passes the router's own clearance test (else both stay, and the pair is logged)."""
    lim = HOLE_CLR + VIA_DRILL - EPS
    merged, left = 0, []
    done = False
    while not done:
        done = True
        vias = [t for t in B.tracks if t[1] == 'via']
        pairs = [(a, b) for k, a in enumerate(vias) for b in vias[k + 1:]
                 if a[0] == b[0] and math.hypot(a[2][0] - b[2][0], a[2][1] - b[2][1]) < lim]
        for a, b in pairs:
            if (a, b) in left:
                continue
            name = a[0]
            ok = False
            for keep, drop in ((a, b), (b, a)):
                (kx, ky), (dx, dy) = keep[2][:2], drop[2][:2]
                span = (kx, ky, dx, dy)
                segs = [t for t in B.tracks if t[0] == name and t[1] == 'seg']
                jog = [t for t in segs if _on_seg(t[2][0], t[2][1], span)[0] and _on_seg(t[2][2], t[2][3], span)[0]]
                ends = [t for t in segs if t not in jog
                        and (math.hypot(t[2][0] - dx, t[2][1] - dy) <= G or math.hypot(t[2][2] - dx, t[2][3] - dy) <= G)]
                widest = {}
                for t in ends:
                    L = int(t[2][5])
                    widest[L] = max(widest.get(L, 0.0), t[2][4])
                # never wider than the via it replaces (that was all the copper there): SYS_IN's 1.39 mm In1.Cu
                # track bridged at full width came 0.685 mm from other copper (needs 0.845), at 0.6 it clears
                bridges = [(name, 'seg', (kx, ky, dx, dy, min(w, VIA_D), L)) for L, w in sorted(widest.items())]
                gone = [drop] + jog
                was_fixed = [g for g in gone if g in B.fixed]
                B.tracks = [t for t in B.tracks if t not in gone]
                B.fixed = [t for t in B.fixed if t not in gone]
                B.rebuild()
                if items_legal(B, name, bridges, strict=True):
                    B.changes += [item_box(g[1], g[2]) for g in gone]
                    for _n, k, d in bridges:
                        B.add_track(name, k, d)
                    log.append(f'  merged {name} via ({dx:.2f}, {dy:.2f}) into ({kx:.2f}, {ky:.2f}): '
                               f'{len(jog)} jog segments dropped, {len(bridges)} bridges')
                    merged += 1
                    ok = True
                    break
                B.tracks += gone
                B.fixed += was_fixed
                B.rebuild()
            if ok:
                done = False
                break
            left.append((a, b))
    log.append(f'close vias merged: {merged}' + (f', left (hole to hole < {HOLE_CLR} mm): '
                                                 + ', '.join(f'{a[0]} ({a[2][0]:.2f}, {a[2][1]:.2f})' for a, _ in left)
                                                 if left else ''))
    print(log[-1], flush=True)
    return merged


def cleanup_dangling(B, log):
    pad_sh = {n: [s for _, sh in B.pads[n] for s in sh] for n in B.pads}
    changed, trimmed = True, 0
    nets = set()
    while changed:
        changed = False
        by_net = {}
        for j, (n2, k2, d2) in enumerate(B.tracks):
            by_net.setdefault(n2, []).append(j)
        for idx, (name, kind, d) in enumerate(B.tracks):
            # hand-placed (fixed) copper is trimmed too: this runs after all routing, and one end of a segment
            # that touches nothing else on its own net is dead copper whatever placed it (it used to be skipped,
            # which left the two over-run stubs the DRC reported)
            if kind != 'seg':
                continue
            L = int(d[5])
            B_old = d
            for end in (0, 1):
                px, py = (d[0], d[1]) if end == 0 else (d[2], d[3])
                if _end_connected(B, idx, name, L, px, py, pad_sh.get(name, []), by_net):
                    continue
                best = None
                for j in by_net.get(name, ()):
                    n2, k2, d2 = B.tracks[j]
                    if j == idx or k2 == 'gone':
                        continue
                    pts = [(d2[0], d2[1])] if k2 == 'via' else ([(d2[0], d2[1]), (d2[2], d2[3])] if int(d2[5]) == L else [])
                    for qx, qy in pts:
                        on, tt = _on_seg(qx, qy, d)
                        if on:
                            frac = tt if end == 0 else 1 - tt
                            # the cut goes on this segment's own line (the junction projected onto it), not onto the
                            # other copper's point, which _on_seg lets lie up to G off it: Type A's second ESD run
                            # trimmed MUX_EN's planned escape to the router's end 0.025 mm off the line, a slant that
                            # came 0.130 mm from MUX1_AB_SEL (DRC clearance, 2026-12-03); the overlap still connects
                            cx, cy = d[0] + tt * (d[2] - d[0]), d[1] + tt * (d[3] - d[1])
                            if frac > 1e-6 and (best is None or frac < best[0]):
                                best = (frac, round(cx, 4), round(cy, 4))
                if best is None:
                    B.tracks[idx] = (name, 'gone', d)
                else:
                    nd = (best[1], best[2], d[2], d[3], d[4], d[5]) if end == 0 else (d[0], d[1], best[1], best[2], d[4], d[5])
                    if math.hypot(nd[2] - nd[0], nd[3] - nd[1]) < 0.005:
                        B.tracks[idx] = (name, 'gone', d)      # nothing left of it: drop the segment
                    else:
                        B.tracks[idx] = (name, 'seg', nd)
                        d = nd
                log.append(f'  trimmed {name} end {end}: {tuple(round(float(v), 3) for v in B_old)} -> '
                           f'{"gone" if B.tracks[idx][1] == "gone" else tuple(round(float(v), 3) for v in d)}')
                trimmed += 1
                nets.add(name)
                changed = True
                break
        B.tracks = [x for x in B.tracks if x[1] != 'gone']
    B.fixed = [f for f in B.fixed if f in B.tracks]
    B.rebuild()
    log.append(f'dangling ends trimmed: {trimmed} {sorted(nets)}')


# ── plane nets: a via next to every pad, stitching ────────────────────────────
def in_plane_shadow(B, x, y, name):
    """True when (x, y) lies under the *body* of a USB pair's or an AT32 SPI line's F.Cu / B.Cu copper.

    In1.Cu is the GND plane and the return path of every pair and of the SPI bus, so a via at such a spot punches its
    clearance hole through the reference that run is specified against.  A hole at a run's *end* (a fan-out, a
    terminal, a layer change) is fine - that is what the ends are for - but a row of them along the body is not, and
    that is what was measured before this: 5.30 mm of H0_KB's F.Cu copper had no In1.Cu under it (then H2_KB 1.64 mm,
    RP 1.39 mm).
    """
    names, a = _shadow_segs(B)
    if not len(names):
        return False
    # _on_seg's test, vectorised over the pair / SPI segments (was a Python loop over every track per call: 378 M
    # _on_seg calls, ~240 s of a full run - profile 2026-12-08)
    x1, y1, x2, y2 = a[:, 0], a[:, 1], a[:, 2], a[:, 3]
    dx, dy = x2 - x1, y2 - y1
    L2 = dx * dx + dy * dy
    with np.errstate(invalid='ignore', divide='ignore'):
        tt = np.where(L2 == 0, 0.0, np.clip(((x - x1) * dx + (y - y1) * dy) / np.where(L2 == 0, 1.0, L2), 0.0, 1.0))
    d = np.hypot(x - (x1 + tt * dx), y - (y1 + tt * dy))
    # only the net's own copper is skipped: the loop also compared each name with B.pair_of.get(name), but that is the
    # pair's (P, N) tuple, never equal to a name - a pair line's via does count its mate's body (kept as it was)
    hit = (d <= CLR + VIA_D / 2) & (tt > 0.15) & (tt < 0.85) & (names != name)
    return bool(hit.any())


def _shadow_segs(B):
    """The segments in_plane_shadow() looks at - USB pairs' and the AT32 SPI lines' - as (names, x1 y1 x2 y2 array),
    rebuilt when the copper changes (a new track list, a different length, or a change logged in B.changes)."""
    key = (id(B.tracks), len(B.tracks), len(B.changes), len(B.pair_of))
    c = getattr(B, '_shadow', None)
    if c is None or c[0] != key:
        rows = [(n2, d2[:4]) for n2, k2, d2 in B.tracks
                if k2 == 'seg' and (n2 in B.pair_of or re.match(r'AT[12]_(MISO|MOSI|SCK|CS)$', n2))]
        c = (key, np.array([r[0] for r in rows], dtype=object),
             np.array([r[1] for r in rows], dtype=float).reshape(-1, 4))
        B._shadow = c
    return c[1], c[2]


def legal_via(B, x, y, name, ignore_smd=False, static_only=False, qfn_ok=False):
    i, j = gi(x, X0), gi(y, Y0)
    if not (0 <= i < NX and 0 <= j < NY):
        return False
    net = B.code(name)
    vthr = CLR + VIA_D / 2 + EPS
    why = ''
    for L in range(NL):
        fd = B.static.d1[L, j, i] if B.static.n1[L, j, i] != net else B.static.d2[L, j, i]
        if not static_only:
            fd = min(fd, B.dyn.d1[L, j, i] if B.dyn.n1[L, j, i] != net else B.dyn.d2[L, j, i])
        if fd < vthr:
            why = f'L{L} copper {fd:.2f}'
            break
    if not why and (B.edge[j, i] < EDGE_CLR + VIA_D / 2
                    or (B.keep_via[j, i] and name != '+5V' and not (qfn_ok and B.qfn_inside[j, i]))):
        why = f'edge {B.edge[j, i]:.2f}' + (' keep_via' if B.keep_via[j, i] else '')
    if not why and not ignore_smd and ((B.noroute[0, j, i] or B.noroute[1, j, i])
                              and not (qfn_ok and B.qfn_inside[j, i]) and not (name == 'GND' and B.usba_body[j, i])):
        why = 'noroute'
    if not why and (B.drill_static.d if static_only else B.drill.d)[j, i] < HOLE_CLR + VIA_DRILL / 2:
        why = 'drill'
    if not why and not ignore_smd and B.smd.d[j, i] < VIA_D / 2 + 0.05:
        why = f'smd {B.smd.d[j, i]:.2f}'
    if not why and xtal_guarded(name) and B.xtal_d[:, j, i].min() < XTAL_GUARD + VIA_D / 2:
        why = 'crystal guard'
    if not why and hs_guarded(name) and B.hs_d[j, i] < HS_HOLE_KEEP + VIA_D / 2:
        why = 'key-hole keep-out'
    if not why and in_plane_shadow(B, x, y, name):
        why = 'under a pair/SPI run (its In1.Cu reference)'
    if not why and name in PLANES:
        # Not on or beside a same-net through-hole pad: on it the via adds nothing (the pad already reaches every layer),
        # and beside it the via sits in the pad's thermal relief, where the pours keep THERMAL_GAP and reach it only
        # if a ZONE_MIN_W strip squeezes past.  Measured on the rev-9 re-routes: the USB-C GND vias at (+-3.95, 3.75) /
        # (+-4.5, 3.85) from each connector sit on its shield pads, and the DRC called them "via_dangling" - connected
        # on one layer only - at J301 and J101.  plane_fanout() joins a pad to such a through-hole pad instead.
        for sh in B.tht_pads.get(name, ()):
            bx0, by0, bx1, by1 = sh.bbox()
            if bx0 - 1.0 <= x <= bx1 + 1.0 and by0 - 1.0 <= y <= by1 + 1.0:
                d = float(sh.dist(np.array([x]), np.array([y]))[0]) - VIA_D / 2
                if d < THERMAL_GAP + ZONE_MIN_W:
                    why = f'on / in the thermal relief of a same-net through-hole pad ({d:.2f} mm)'
                    break
    if why and VIA_DEBUG:
        print(f'      legal_via({x:.2f},{y:.2f}) no: {why}', flush=True)
    return not why


# +3V3 pads whose plane via stays where step 3 put it (fixed copper: lift_plane leaves it): the RP2354B's east-side caps
# and R615, between its fan-out and AT32 #2's SPI bus.  A signal lifted their vias in run after run, and the repair at
# the end found no spot left (C608.1 in runs 14 and 19, R615.2 in 19 and 19b, 2026-12-10); a seeded re-via then pushed
# AT2_NRST / R_CP2 / HUB2_RST out.  With the via fixed from the start the signals plan round it.
PLANE_VIA_KEEP = ('C608.1', 'C609.1', 'R615.2')


def keep_plane_vias(B, log):
    """Mark the plane fan-out of the PLANE_VIA_KEEP pads (the stub from the pad and the via it ends in) fixed."""
    n = 0
    for ref, shapes in B.pads.get('+3V3', []):
        if ref not in PLANE_VIA_KEEP:
            continue
        reach = set(pad_cells(shapes))
        items = [t for t in B.tracks if t[0] == '+3V3']
        got, grown = [], True
        while grown:
            grown = False
            for it in items:
                if it in got:
                    continue
                c = track_cells([(it[1], it[2])])
                if c & reach:
                    got.append(it)
                    grown = True
                    if it[1] == 'seg':
                        reach |= c
        if not any(it[1] == 'via' for it in got):
            log.append(f'  +3V3 {ref}: no plane via to keep')
            continue
        B.fixed += [it for it in got if it not in B.fixed]
        n += 1
    log.append(f'+3V3 plane vias kept fixed: {n} of {len(PLANE_VIA_KEEP)} pads')


def plane_open_pads(B, name):
    """SMD pads of a plane net whose copper (pad + tracks) reaches no via."""
    items = [(k, d) for nm, k, d in B.tracks if nm == name]
    cells = [track_cells([it]) for it in items]
    parent = list(range(len(items)))

    def root(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a
    owner = {}
    for k, cs in enumerate(cells):
        for c in cs:
            if c in owner:
                ra, rb = root(owner[c]), root(k)
                if ra != rb:
                    parent[ra] = rb
            else:
                owner[c] = k
    has_via = {root(k) for k, (kind, _) in enumerate(items) if kind == 'via'}
    out = []
    for ref, shapes in B.pads[name]:
        if (ref.split('.')[0], ref.split('.')[1]) in EP_PADS or len(shapes[0].layers) > 1:
            continue
        if name == 'GND' and ref.split('.')[0] in POUR_PADS:
            continue
        roots = {root(owner[c]) for c in pad_cells(shapes) if c in owner}
        if not roots & has_via:
            out.append(ref)
    return out


SHARE_GND_DIST = 1.45          # two GND pads closer than this (centres) may share one via (see share_gnd_vias)


def share_gnd_vias(B, log, max_dist=SHARE_GND_DIST):
    """One via for two GND pads that sit close together, placed on the side away from their signal pads.

    Two 2-pad parts that meet GND pad to GND pad - R304/C514 east of the RP2354B are 1.29 mm apart - otherwise get a via
    each from plane_fanout, and the cheaper one lands wherever it likes: measured on rev 9 it went to (157.40,136.00),
    straight into the corridor VSNS_PWR needs to leave R304.1 northwards for R303.2, and VSNS_PWR then failed there
    ("no way through at all").  One shared via, scored to sit as far as the pair allows from the two parts' signal pads,
    leaves that corridor open.  The joined pads then count as connected, and plane_fanout gives no via to a pad whose
    copper already reaches one.
    """
    pads = []
    for ref, shapes in B.pads.get('GND', []):
        part = ref.split('.')[0]
        fp = B.board.FindFootprintByReference(part)
        if fp is None or len(list(fp.Pads())) != 2 or len(shapes[0].layers) > 1:
            continue                         # only 2-pad SMD parts: a GND pin of an IC has its own escape
        x0, y0, x1, y1 = shapes[0].bbox()
        pads.append((ref, part, (x0 + x1) / 2, (y0 + y1) / 2))
    vias = [(d[0], d[1]) for nm, k, d in B.tracks if k == 'via']
    used, n = set(), 0
    for i in range(len(pads)):
        for j in range(i + 1, len(pads)):
            a, b = pads[i], pads[j]
            if a[1] == b[1] or a[0] in used or b[0] in used:
                continue
            d = math.hypot(a[2] - b[2], a[3] - b[3])
            if d > max_dist:
                continue
            sig = []                          # the parts' signal pads: the shared via keeps away from them
            for part in (a[1], b[1]):
                for p in B.board.FindFootprintByReference(part).Pads():
                    if p.GetNetname() != 'GND':
                        q = p.GetPosition()
                        sig.append((MM(q.x), MM(q.y)))
            mx, my = (a[2] + b[2]) / 2, (a[3] + b[3]) / 2
            best, best_score = None, -1e9
            for dj in range(-8, 9):
                for di in range(-8, 9):
                    x, y = round((mx + di * G) / G) * G, round((my + dj * G) / G) * G
                    if math.hypot(x - a[2], y - a[3]) > 0.9 or math.hypot(x - b[2], y - b[3]) > 0.9:
                        continue              # both pads reach it with a short stub
                    if not legal_via(B, x, y, 'GND') or any(math.hypot(x - vx, y - vy) < FANOUT_VIA_GAP
                                                            for vx, vy in vias):
                        continue
                    stubs = [('seg', (a[2], a[3], x, y, W_SIG, 0)),
                             ('seg', (b[2], b[3], x, y, W_SIG, 0))]
                    if not items_legal(B, 'GND', [('GND', k, d) for k, d in stubs], strict=True):
                        continue              # a stub may not cross the parts' signal pads
                    score = min(math.hypot(x - sx, y - sy) for sx, sy in sig) \
                        - 2.0 * (math.hypot(x - a[2], y - a[3]) + math.hypot(x - b[2], y - b[3]))
                    if score > best_score:
                        best, best_score = (x, y, stubs), score
            if best is None:
                continue
            x, y, stubs = best
            for kind, data in stubs:
                B.add_track('GND', kind, data, fixed=True)
            B.add_track('GND', 'via', (x, y), fixed=True)
            vias.append((x, y))
            used |= {a[0], b[0]}
            n += 1
            log.append(f'shared GND via ({x:.2f},{y:.2f}) for {a[0]} + {b[0]} ({d:.2f} mm apart)')
    log.append(f'shared GND vias: {n}')
    return n


def plane_fanout(B, name, log, only=None):
    if name == '+5V':
        return perimeter_fanout(B, log, only)      # the 5 V band: stub to the nearest legal band via
    n_added = 0
    open_pads = []
    width = W_GND
    seen = set()
    for ref, shapes in B.pads[name]:
        if only is not None and ref not in only:
            continue
        if (ref.split('.')[0], ref.split('.')[1]) in EP_PADS:
            continue
        if name == 'GND' and ref.split('.')[0] in POUR_PADS:
            continue                                  # joins the pour on its own layer (POUR_PADS)
        if len(shapes[0].layers) > 1:                 # through-hole pad already reaches every layer
            continue
        L = shapes[0].layers[0]                       # SMD pad on F.Cu or B.Cu
        src = pad_cells(shapes, layers=(L,))
        x0, y0, x1, y1 = shapes[0].bbox()
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        # one physical pad with two numbers (the USB-C's A12/B1 GND) is fanned out once: the second pass used to lay
        # the same stub again on top of the first (doubled copper at J301, (156.05-156.45, 107.4))
        if (L, round(cx, 3), round(cy, 3)) in seen:
            continue
        seen.add((L, round(cx, 3), round(cy, 3)))
        existing = set()
        for nm, kind, data in B.tracks:
            if nm == name and kind == 'via' and math.hypot(data[0] - cx, data[1] - cy) <= 1.2:
                existing.add((L, gi(data[1], Y0), gi(data[0], X0)))
        # a same-net through-hole pad close by is as good as a via - it reaches every layer (the USB-C's GND pins
        # beside its shield pads); legal_via() keeps vias off and beside such pads, so this is the way to it
        for sh in B.tht_pads.get(name, ()):
            if float(sh.dist(np.array([cx]), np.array([cy]))[0]) <= 1.2:
                existing |= pad_cells([sh], layers=(L,))
        for reach in (2.5, 4.5):        # beyond 2.5 mm only where an escape zone keeps vias off a dense pin
            spots = {}
            n = int(reach / G)
            for dj in range(-n, n + 1, 2):
                for di in range(-n, n + 1, 2):
                    x, y = round((cx + di * G) / G) * G, round((cy + dj * G) / G) * G
                    if math.hypot(x - cx, y - cy) <= reach and legal_via(B, x, y, name, qfn_ok=(L == 1)):
                        spots[(L, gi(y, Y0), gi(x, X0))] = (x, y)
            if spots or existing:
                break
        targets = set(spots) | existing
        if not targets:
            open_pads.append((ref, shapes))
            continue
        path = None
        # never wider than the pad it leaves: the search's clearance test does not look at the pad's own cells, so a
        # 0.3 mm stub off a 0.25 mm QFN pin passed it - and each hub's GND pin 11 got one, 0.1 mm off the pin axis and
        # 0.1346 mm from the unconnected pin 12 (DRC clearance error, U701/U801/U901, rev 9 and earlier)
        for w in ((width, W_SIG) if min(x1 - x0, y1 - y0) >= width else (W_SIG,)):
            R = NetRouter(B, name, w, (cx - reach - 1.0, cy - reach - 1.0, cx + reach + 1.0, cy + reach + 1.0), layers=(L,))
            path = R.search(src, targets, None, max_exp=300000)
            if path:
                break
        if not path:
            open_pads.append((ref, shapes))
            continue
        for kind, data in path_to_tracks(path, w):
            if kind == 'seg' and math.hypot(data[2] - data[0], data[3] - data[1]) < 1e-6:
                continue                              # a pad already on its target: no zero-length "dot" track
            B.add_track(name, kind, data)
        end = path[-1]
        if end in spots and end not in existing and legal_via(B, *spots[end], name, qfn_ok=(L == 1)):
            B.add_track(name, 'via', spots[end])
            n_added += 1
    log.append(f'{name} fanout vias: {n_added}, pads without a via: {len(open_pads)}')
    for ref, _ in open_pads:
        log.append(f'  {name} {ref}: no via')
    return open_pads


# ── the 5 V perimeter band (PERIMETER_5V, the C-shaped 5 V plane on In2.Cu) ─────
BAND_GEOM = None      # band_geometry(): {'poly': shapely Polygon, 'pieces': {name: Polygon}}


BAND_CLR = 0.2        # the 5 V zone's clearance: a foreign via / In2.Cu track keeps this far off the band's copper
BAND_RIM = 1.5        # mm of 3V3 plane kept free of In2.Cu signal tracks along the band (Board: keep_trk[2])


def band_geometry(board):
    """The 5 V band as one polygon: the top and bottom strips and the spine between them, with every hole in its way
    cut out - a mounting hole by its courtyard + hole_keep, any other drilled pad of another net by its copper +
    pad_keep - and a ring `ring` wide round each cut that takes copper from it, so the band runs round the hole instead
    of ending at it.  Clipped to the board less the inset and, east, to x_stop.  The piece regions say which part a
    pad attaches to."""
    global BAND_GEOM
    from shapely.geometry import box, Point, LineString
    from shapely.ops import unary_union
    spec = PERIMETER_5V
    if not spec:
        BAND_GEOM = None
        return None
    ins, xs = spec['inset'], spec['x_stop']
    wt, wb = spec['strips']['top'], spec['strips']['bottom']
    top = box(X0 + ins, Y0 + ins, xs, Y0 + ins + wt)
    bottom = box(X0 + ins, Y1 - ins - wb, xs, Y1 - ins)
    pieces = [top, bottom]
    sp = spec.get('spine')
    spine_line = LineString(sp['path']) if sp else None
    if sp:
        pieces.append(spine_line.buffer(sp['width'] / 2, cap_style='flat', join_style='mitre', mitre_limit=3.0))
    base = unary_union(pieces)
    near = base.buffer(spec['ring'] + 4.5)
    cuts = []
    for fp in board.GetFootprints():
        mount = str(fp.GetFPID().GetLibItemName()).startswith('MountingHole')
        for pad in fp.Pads():
            if pad.GetAttribute() not in (pcbnew.PAD_ATTRIB_PTH, pcbnew.PAD_ATTRIB_NPTH):
                continue
            if pad.GetNetname() == spec['net']:
                continue
            q = pad.GetPosition()
            if mount:
                bb = fp.GetCourtyard(pcbnew.F_CrtYd).BBox()
                r = max(MM(bb.GetWidth()), MM(bb.GetHeight())) / 2 + spec['hole_keep']
                cut = Point(MM(q.x), MM(q.y)).buffer(r, 32)
            else:
                bb = pad.GetBoundingBox()
                cut = box(MM(bb.GetLeft()), MM(bb.GetTop()), MM(bb.GetRight()), MM(bb.GetBottom())).buffer(
                    spec['pad_keep'], 8)
            if cut.intersects(near):
                cuts.append(cut)
    cut_all = unary_union(cuts) if cuts else None
    poly = base
    if cut_all is not None:
        rings = unary_union([c.buffer(spec['ring'], 16).difference(c) for c in cuts if c.intersects(base)])
        poly = unary_union([base, rings]).difference(cut_all)
    poly = poly.intersection(box(X0 + ins, Y0 + ins, min(X1 - ins, xs), Y1 - ins))
    poly = poly.buffer(-0.15).buffer(0.15)                     # no sliver thinner than 0.3 mm
    if poly.geom_type == 'MultiPolygon':                       # the band is one piece: drop stray bits of ring
        poly = max(poly.geoms, key=lambda g: g.area)
    regions = {
        'spine': (spine_line.buffer(sp['width'] / 2 + 2.0).intersection(
            box(X0, Y0 + ins + wt + 0.01, X1, Y1 - ins - wb - 0.01)) if sp else None),
        'top': box(X0, Y0, X1, Y0 + ins + wt + 6.0),
        'bottom': box(X0, Y1 - ins - wb - 6.0, X1, Y1),
    }
    got = {}
    for name in ('spine', 'top', 'bottom'):
        rg = regions[name]
        if rg is None:
            continue
        part = poly.intersection(rg)
        for prev in got.values():
            part = part.difference(prev)
        got[name] = part
    BAND_GEOM = {'poly': poly, 'pieces': got}
    return BAND_GEOM


def band_masks():
    """Grid masks (NY, NX) of the band and of each piece."""
    import shapely
    out = {}
    for name, g in [('band', BAND_GEOM['poly'])] + list(BAND_GEOM['pieces'].items()):
        m = np.zeros((NY, NX), bool)
        if not g.is_empty:
            bx0, by0, bx1, by1 = g.bounds
            i0, i1 = max(gi(bx0, X0), 0), min(gi(bx1, X0) + 1, NX)
            j0, j1 = max(gi(by0, Y0), 0), min(gi(by1, Y0) + 1, NY)
            Xg, Yg = np.meshgrid(XS[i0:i1], YS[j0:j1])
            m[j0:j1, i0:i1] = shapely.contains_xy(g, Xg, Yg)
        out[name] = m
    return out


def band_rings():
    """The band polygon as rings of (x, y): [exterior, hole, ...] (the zone outline and the live view)."""
    if not BAND_GEOM:
        return []
    poly = BAND_GEOM['poly']
    return [list(poly.exterior.coords)] + [list(r.coords) for r in poly.interiors]


def band_attach(ref):
    """(piece or None, reach, width) for a +5V pad key 'REF.PIN' (PERIMETER_5V['attach'])."""
    part = ref.split('.')[0]
    for prefixes, piece, reach, width in PERIMETER_5V.get('attach', ()):
        if part.startswith(prefixes):
            return piece, reach, width
    return None, PERIMETER_5V.get('reach', 6.0), W_GND


FAN_LATTICE = 4      # band via sites on every 4th grid cell (0.2 mm)
FAN_SITES = 800      # at most this many sites per pad


def perimeter_fanout(B, log, only=None):
    """5 V fan-out: each SMD +5V pad gets a stub to a via in the 5 V band - in the piece PERIMETER_5V['attach'] names
    for it (else the nearest), within its reach, at its width (necking down at the pad).  The stub runs on the outer
    layers (its own first; a via on the way is allowed), never on In2.Cu, where the 3V3 plane is."""
    n_added = 0
    open_pads = []
    if not PERIMETER_5V or B.band is None:
        return open_pads
    net = PERIMETER_5V['net']
    trunks = {}                                               # piece -> {cell: width} of the stubs laid to it
    # The widest stubs first (U_M's output before the light pads round it), and a pad ends only on a trunk at least as
    # wide as its own stub: run 3 of the spine band (2026-12-09) joined U_M's output, all 2.4 A, to PC3 eFuse's 0.5 mm
    # trunk 6 mm away instead of the spine 3 mm east of it (dc_drop: 137 A/mm2, ~32 K).
    queue = sorted(((ref, shapes) for ref, shapes in B.pads.get(net, []) if only is None or ref in only),
                   key=lambda rs: -band_attach(rs[0])[2])
    first_pass, qi = len(queue), 0
    while qi < len(queue):                # two passes: a pad left open by the first may end on a trunk laid after it
        ref, shapes = queue[qi]           # (R610 on U503's stub)
        retry, qi = qi < first_pass, qi + 1
        if len(shapes[0].layers) > 1:                         # through-hole pad already reaches every layer
            continue
        if ref.split('.')[0] in PERIMETER_5V.get('planned', ()):   # joined by planned copper
            continue
        L = shapes[0].layers[0]
        piece, reach, width = band_attach(ref)
        mask = B.band_piece.get(piece) if piece else B.band
        x0, y0, x1, y1 = shapes[0].bbox()
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        i0, i1 = max(gi(cx - reach, X0), 0), min(gi(cx + reach, X0) + 1, NX)
        j0, j1 = max(gi(cy - reach, Y0), 0), min(gi(cy + reach, Y0) + 1, NY)
        jj, ii = np.nonzero(mask[j0:j1, i0:i1])
        jj, ii = jj + j0, ii + i0
        lat = (jj % FAN_LATTICE == 0) & (ii % FAN_LATTICE == 0)   # a 0.2 mm lattice of the piece: the sites spread
        jj, ii = jj[lat], ii[lat]
        d = np.hypot(X0 + ii * G - cx, Y0 + jj * G - cy)
        sel = d <= reach
        jj, ii, d = jj[sel], ii[sel], d[sel]
        # Every legal site within reach, the nearest first, up to FAN_SITES of them.  (Scanning only the nearest few
        # hundred cells found none for a pad standing on the band - they were all under the pad and its neighbours -
        # and gave a far pad one cluster of sites, which a run of pair copper could wall off: 34 of 45 pads unattached.)
        targets = {}
        for k in np.argsort(d):
            x, y = X0 + int(ii[k]) * G, Y0 + int(jj[k]) * G
            if legal_via(B, x, y, net):
                for Lt in (0, 1):
                    targets[(Lt, int(jj[k]), int(ii[k]))] = (x, y)
                if len(targets) >= 2 * FAN_SITES:
                    break
        if not targets:
            (queue if retry else open_pads).append((ref, shapes) if retry else ref)
            continue
        # A stub already laid to the same piece is band copper too: a pad may end on it (one trunk for a cluster -
        # C509 joins U503's) instead of needing a site of its own.  It carries no via of its own then.
        trunk = {c: None for c, tw in trunks.get(piece, {}).items()
                 if tw >= width and math.hypot(X0 + c[2] * G - cx, Y0 + c[1] * G - cy) <= reach}
        far = max(math.hypot(x - cx, y - cy) for x, y in targets.values())
        win = (cx - far - 2.0, cy - far - 2.0, cx + far + 2.0, cy + far + 2.0)
        R = NetRouter(B, net, width, win, layers=(0, 1), neck=width > W_GND)
        # The search needs a centre to head for: without one it is a plain Dijkstra over a window up to 2 x reach
        # wide and ran out of budget before reaching the gaps between the USB-A bodies (the front switches).  Head
        # for the nearest site; failing that, for the nearest one >= 3 mm from those tried (another gap).
        ends = {**targets, **trunk}
        cells = sorted(ends, key=lambda c: math.hypot(X0 + c[2] * G - cx, Y0 + c[1] * G - cy))
        path, tried = None, []
        for c in cells:
            x, y = X0 + c[2] * G, Y0 + c[1] * G
            if any(math.hypot(x - tx, y - ty) < 3.0 for tx, ty in tried):
                continue
            tried.append((x, y))
            path = R.search(pad_cells(shapes, layers=(L,)), set(ends), (x, y), max_exp=1_000_000)
            if path or len(tried) >= 4:
                break
        if not path:
            (queue if retry else open_pads).append((ref, shapes) if retry else ref)
            continue
        for kind, data in path_to_tracks(path, cell_widths(R, path, width) if width > W_GND else width):
            if kind == 'seg' and math.hypot(data[2] - data[0], data[3] - data[1]) < 1e-6:
                continue                          # a pad already on its target: no zero-length "dot" track
            B.add_track(net, kind, data, fixed=True)        # fixed: a later +5V rip-up must not destroy the band link
        if ends[path[-1]] is not None:
            B.add_track(net, 'via', ends[path[-1]], fixed=True)
        if piece:
            tw = trunks.setdefault(piece, {})
            for c in path:
                if c[0] in (0, 1):
                    tw[c] = max(tw.get(c, 0.0), width)
        n_added += 1
    log.append(f'+5V fanout vias: {n_added}, pads without a via: {len(open_pads)}')
    for ref in open_pads:
        log.append(f'  +5V {ref}: no via ({band_attach(ref)[0] or "nearest"})')
    return open_pads


def plane_fix(B, name, open_pads, log):
    """Plane pads walled in by signals: rip the signals in the way, add the via, reroute them."""
    still = []
    for ref, shapes in open_pads:
        L = shapes[0].layers[0]
        src = pad_cells(shapes, layers=(L,))
        x0, y0, x1, y1 = shapes[0].bbox()
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        spots = {}
        for dj in range(-40, 41, 2):
            for di in range(-40, 41, 2):
                x, y = round((cx + di * G) / G) * G, round((cy + dj * G) / G) * G
                if math.hypot(x - cx, y - cy) <= 2.0 and legal_via(B, x, y, name, static_only=True, qfn_ok=(L == 1)):
                    spots[(L, gi(y, Y0), gi(x, X0))] = (x, y)
        if not spots:
            log.append(f'  {name} {ref}: no via spot even after rip-up')
            still.append(ref)
            continue
        R = NetRouter(B, name, W_SIG, (cx - 3.0, cy - 3.0, cx + 3.0, cy + 3.0), soft=True, layers=(L,))
        path = R.search(src, set(spots), None, max_exp=400000)
        if not path:
            log.append(f'  {name} {ref}: unreachable')
            still.append(ref)
            continue
        vx, vy = spots[path[-1]]
        own = B.code(name)
        blockers = set()
        checks = [(L, j, i, CLR + W_SIG / 2) for (L, j, i) in path] + \
                 [(L, gi(vy, Y0), gi(vx, X0), CLR + VIA_D / 2) for L in range(NL)]
        for L, j, i, need in checks:
            n = B.dyn.n1[L, j, i]
            if n not in (own, -9) and B.dyn.d1[L, j, i] < need + EPS:
                blockers |= {nm for nm, c in B.netcode.items() if c == n}
        blockers.discard(name)
        if blockers & (set(B.pair_of) | set(PLANES)):
            log.append(f'  {name} {ref}: blocked by a pair/plane net {sorted(blockers)}')
            still.append(ref)
            continue
        B.rip(blockers)
        Rg = NetRouter(B, name, W_SIG, (cx - 3.0, cy - 3.0, cx + 3.0, cy + 3.0), layers=(L,))
        if not legal_via(B, vx, vy, name) or not all(Rg.flat[L][(j - Rg.j0) * Rg.nx + (i - Rg.i0)] for (L, j, i) in path):
            log.append(f'  {name} {ref}: spot still blocked after rip-up')
            still.append(ref)
        else:
            for kind, data in path_to_tracks(path, W_SIG):
                B.add_track(name, kind, data)
            B.add_track(name, 'via', (vx, vy))
            log.append(f'  {name} {ref}: ripped {sorted(blockers)} for its via')
        for nm in sorted(blockers):
            failed = route_net(B, nm, width_of(nm), log)
            if failed:
                log.append(f'  reroute {nm}: FAILED')
            else:
                B.release_escape([nm])
    return still


def in2_plane_regions(B, clearance=0.2, min_w=0.2):
    """The +3V3 plane on In2.Cu as KiCad will fill it: (labels, n, main) with `main` the set of labels that make up the
    plane proper - the largest region and every region a PLANE_BRIDGES bridge joins to it.  The 5 V band is In2.Cu
    copper too (a zone, not in the foreign-copper field): with its clearance it is no plane.  Without that, a pocket
    between the RP2354B's In2.Cu tracks and the 5 V spine counted as joined to the plane *through* the spine, and its
    +3V3 vias were left in an island (2026-12-09, spine runs 7 and 8: C608 / C609 unconnected in the DRC)."""
    fd = B.foreign('+3V3')[2]
    free = (fd >= clearance + min_w / 2) & (B.edge >= 0.5 + min_w / 2)
    if getattr(B, 'band', None) is not None:
        free &= ndimage.distance_transform_edt(~B.band) * G > BAND_CLR + min_w / 2
    lab, n = ndimage.label(free)
    if n == 0:
        return lab, 0, set()
    sizes = np.bincount(lab.ravel())
    sizes[0] = 0
    main = {int(np.argmax(sizes))}
    groups = [{int(lab[gi(y, Y0), gi(x, X0)]) for x in (xw, xe) for y in (ya, yb)} - {0}
              for net, (xw, xe, ya, yb, *_rest) in (PLANE_BRIDGES if not SPEC else []) if net == '+3V3']
    grew = True
    while grew:                                       # bridges chain regions together
        grew = False
        for g in groups:
            if g & main and not g <= main:
                main |= g
                grew = True
    return lab, n, main


def in2_islands(B, log, clearance=0.2, min_w=0.2):
    """In2.Cu tracks must not cut the +3V3 plane into pieces: report +3V3 vias / pins that land outside the
    plane's main region (KiCad removes islands, which would leave them unconnected)."""
    lab, n, main = in2_plane_regions(B, clearance, min_w)
    if n == 0:
        return []
    pts = [(d[0], d[1], 'via') for nm, k, d in B.tracks if nm == '+3V3' and k == 'via']
    for ref, shapes in B.pads['+3V3']:
        if 2 in shapes[0].layers:
            x0, y0, x1, y1 = shapes[0].bbox()
            pts.append(((x0 + x1) / 2, (y0 + y1) / 2, ref))
    boxes = ndimage.find_objects(lab)
    cut = []
    # a via in an island that +3V3 tracks join to a via on the main region is connected all the same (in2_move_vias'
    # outer-layer bridges): follow the net's tracks end to end from it
    segs = [d for nm, k, d in B.tracks if nm == '+3V3' and k == 'seg']
    on_main = {(round(d[0], 3), round(d[1], 3)) for nm, k, d in B.tracks if nm == '+3V3' and k == 'via'
               and lab[gi(d[1], Y0), gi(d[0], X0)] in main}

    def linked(x, y):
        todo, seen = [(round(x, 3), round(y, 3))], set()
        while todo:
            p = todo.pop()
            if p in on_main:
                return True
            if p in seen:
                continue
            seen.add(p)
            for d in segs:
                e0, e1 = (round(d[0], 3), round(d[1], 3)), (round(d[2], 3), round(d[3], 3))
                if e0 == p:
                    todo.append(e1)
                elif e1 == p:
                    todo.append(e0)
        return False
    for x, y, what in pts:
        k = lab[gi(y, Y0), gi(x, X0)]
        if k not in main and not (what == 'via' and linked(x, y)):
            sj, si = boxes[k - 1] if k else (slice(gi(y, Y0), gi(y, Y0) + 1), slice(gi(x, X0), gi(x, X0) + 1))
            cut.append((x, y, what, (X0 + si.start * G, Y0 + sj.start * G, X0 + si.stop * G, Y0 + sj.stop * G)))
    n_in2 = sum(1 for nm, k, d in B.tracks if k == 'seg' and int(d[5]) == 2)
    log.append(f'In2.Cu: {n_in2} track segments, +3V3 plane regions {n}, connections off the main region: {len(cut)}')
    for x, y, what, _ in cut:
        log.append(f'  +3V3 off the In2 plane: {what} at ({x:.2f}, {y:.2f})')
    return cut


def in2_move_vias(B, log, clearance=0.2, min_w=0.2, reach=8.0):
    """+3V3 vias cut off the In2 plane by signal tracks around them, mended without touching a signal - cheaper and
    safer than in2_repair's re-route, which 0.21.0 runs 7-11 mostly had to undo (it stranded other nets).  Each via on
    its own, kept only if it helps:
      1. move: the via and its stub go, its pad(s) get a new via where the plane's main region is (plane_fanout with
         every other cell closed to vias);
      2. else bridge: an F.Cu / B.Cu +3V3 track from the island via to the nearest +3V3 via on the main region (within
         ``reach``), found by the router's own search, so it is legal like any routed track.
    Run 11: one of six cut-off vias could move; the other five pads had no via site on the main region."""
    if ('In2.Cu', '+3V3') not in ZONE_LAYERS or '+3V3' not in B.pads:
        return                                        # a board whose In2.Cu is not the +3V3 pour (a switch box's spec)
    cut = in2_islands(B, log)
    vias = [(x, y) for x, y, what, _ in cut if what == 'via']
    if not vias:
        return
    lab, n, main = in2_plane_regions(B, clearance, min_w)
    main_mask = np.isin(lab, list(main))
    pads = [s for _, sh in B.pads['+3V3'] for s in sh]
    on_pad = lambda px, py: any(s.dist(np.array([px]), np.array([py]))[0] <= 0 for s in pads)
    near = lambda p, q: abs(p[0] - q[0]) < 1e-3 and abs(p[1] - q[1]) < 1e-3
    on_main = lambda x, y: lab[gi(y, Y0), gi(x, X0)] in main
    moved = bridged = 0
    for vx, vy in vias:
        # 1. move.  Fixed +3V3 copper counts too: a dense chip's planned pin fan-out is fixed, and it is plane fan-out
        # like any other (A10: U601.50's planned via at (152.00, 139.80) was the island left, the move passed it over)
        snap = B.snapshot()
        mine = [t for t in B.tracks if t[0] == '+3V3']
        gone = {t for t in mine if t[1] == 'via' and near(t[2], (vx, vy))}
        todo, seen = [(vx, vy)], set()
        while todo:                                   # the stub from the via back to its pad(s)
            p = todo.pop()
            seen.add(p)
            for t in mine:
                if t[1] != 'seg' or t in gone:
                    continue
                ends = [(t[2][0], t[2][1]), (t[2][2], t[2][3])]
                for a, b in (ends, ends[::-1]):
                    if near(a, p):
                        gone.add(t)
                        other_via = any(u[1] == 'via' and near(u[2], b) for u in mine)
                        if not on_pad(*b) and not other_via and b not in seen:
                            todo.append(b)
        if gone:
            before = set(plane_open_pads(B, '+3V3'))
            B.changes += [item_box(k, d) for _, k, d in gone]
            B.tracks = [t for t in B.tracks if t not in gone]
            B.fixed = [t for t in B.fixed if t not in gone]
            B.rebuild()
            lost = set(plane_open_pads(B, '+3V3')) - before
            keep = B.keep_via.copy()
            B.keep_via |= ~main_mask                  # a new via only where the plane's main region is
            still = plane_fanout(B, '+3V3', log, only=lost) if lost else ['?']
            B.keep_via[...] = keep
            if not still:
                moved += 1
                log.append(f'  +3V3 via ({vx:.2f}, {vy:.2f}) moved onto the plane: {sorted(lost)}')
                print(log[-1], flush=True)
                continue
            B.restore(snap)
        # 2. bridge on an outer layer to the nearest +3V3 via on the main region
        goals = sorted((math.hypot(d[0] - vx, d[1] - vy), d) for nm, k, d in B.tracks
                       if nm == '+3V3' and k == 'via' and on_main(d[0], d[1]))
        goals = [d for dist, d in goals if dist <= reach]
        if not goals:
            continue
        # from via centre to via centre (router vias sit on the grid), so the bridge's ends are the vias' own points
        src = {(L, gi(vy, Y0), gi(vx, X0)) for L in (0, 1)}
        tgt = {(L, gi(d[1], Y0), gi(d[0], X0)) for d in goals for L in (0, 1)}
        win = window_of([(vx, vy)] + [g[:2] for g in goals], 1.0)
        for w in (W_GND, W_SIG):
            R = NetRouter(B, '+3V3', w, win, layers=(0, 1))
            path = R.search(src, tgt, goals[0][:2])
            if path:
                for kind, data in path_to_tracks(path, w):
                    B.add_track('+3V3', kind, data)
                B.rebuild()
                bridged += 1
                log.append(f'  +3V3 via ({vx:.2f}, {vy:.2f}) bridged to the plane on an outer layer ({w} mm)')
                print(log[-1], flush=True)
                break
    cut2 = in2_islands(B, log)
    log.append(f'  +3V3 cut-off vias: {moved} moved, {bridged} bridged, {len(cut2)} off the plane (was {len(cut)})')
    print(log[-1], flush=True)


def open_nets(B, names):
    """Nets (of these, and every pair) still in more than one piece."""
    return {n for n in list(names) + list(B.pair_of) if len(terminals(B, n)) > 1}


def in2_repair(B, log, names, protect=(), rounds=3):
    """+3V3 connections cut off the In2 plane: the In2 tracks around that island are routed again with In2 closed
    there (the nets keep F.Cu / B.Cu).  A round is undone when it leaves more broken connections (unrouted nets plus
    +3V3 points off the plane) than it found: run 6 of 0.21.0 traded 4 islands for an unroutable SVC_SEL."""
    for _ in range(rounds):
        cut = in2_islands(B, log)
        if not cut:
            return
        before = open_nets(B, names)
        snap = B.snapshot()
        nets = set()
        for x, y, what, (bx0, by0, bx1, by1) in cut:
            bx0, by0, bx1, by1 = bx0 - 1.0, by0 - 1.0, bx1 + 1.0, by1 + 1.0
            B.keep_trk[2, max(gi(by0, Y0), 0):gi(by1, Y0) + 1, max(gi(bx0, X0), 0):gi(bx1, X0) + 1] = True
            for nm, k, d in B.tracks:
                if k == 'seg' and int(d[5]) == 2 and min(d[0], d[2]) <= bx1 and max(d[0], d[2]) >= bx0 \
                        and min(d[1], d[3]) <= by1 and max(d[1], d[3]) >= by0:
                    nets.add(nm)
        if not nets:
            return
        log.append(f'  In2 repair: re-routing {sorted(nets)} off the island(s)')
        print(log[-1], flush=True)
        B.rip(nets)
        route_all(B, sorted(nets), log, first=sorted(nets), protect=protect)   # with rip-up
        after, cut2 = open_nets(B, names), in2_islands(B, log)
        if len(after) + len(cut2) >= len(before) + len(cut):
            B.restore(snap)
            log.append(f'  In2 repair undone: {len(after)} open nets {sorted(after - before)} new, {len(cut2)} off the '
                       f'plane, against {len(before)} and {len(cut)} before')
            print(log[-1], flush=True)
            return


def stitching(B, log, pitch=3.0):
    n = 0
    fg = B.foreign('GND')
    y = Y0 + 1.5
    while y < Y1 - 1.0:
        x = X0 + 1.5
        while x < X1 - 1.0:
            gx, gy = round(x / G) * G, round(y / G) * G
            if legal_via(B, gx, gy, 'GND') and min(fg[L, gi(gy, Y0), gi(gx, X0)] for L in range(NL)) > 0.65:
                B.add_track('GND', 'via', (gx, gy))
                n += 1
            x += pitch
        y += pitch
    log.append(f'stitching vias: {n}')


# ── write back to KiCad ───────────────────────────────────────────────────────
def seed_copper(B, board, path, log):
    """--seed=BOARD: keep a routed board's copper (see main()).  Every track and via of the seed whose net still has the
    same pads goes in as fixed copper, unless a rule area of this board forbids it there (a via in a no-via keepout);
    the stage-1 copper of those nets is dropped for it.  Returns the nets left to route: every net with a pad whose net
    differs from the seed's, and their pair mates.  The placement must be the seed's - copper does not fit moved parts.
    Parts the seed does not have (0.16.0: the Bluetooth module and its passives) are added: seed copper that touches
    their pads goes, and so does its net's (it is re-routed).  A plane net keeps its copper; its new pads get their via
    in main().  ``--reroute=NET,NET`` re-routes more nets, to clear a new net's way out of a dense pin row.
    ``--move=REF,REF`` lets those parts sit elsewhere than in the seed (0.17.0: the Bluetooth module and its passives
    moved to the top): each is taken as a new part, and the seed's copper at its old pads goes too - its signal nets
    are re-routed, a plane net loses the tracks there and the +3V3 vias they led to."""
    seed = pcbnew.LoadBoard(path)
    allow = {r for r in next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--move=')), '').split(',') if r}
    moved, shifted = [], []
    for f in seed.GetFootprints():
        if not f.GetPadCount():
            continue          # a logo: no copper the routing depends on, and its no-via area is a rule area (below)
        g = board.FindFootprintByReference(f.GetReference())
        if (g is None or g.GetPosition() != f.GetPosition() or g.GetOrientationDegrees() != f.GetOrientationDegrees()
                or g.GetLayer() != f.GetLayer()):
            (shifted if g is not None and f.GetReference() in allow else moved).append(f.GetReference())
    if moved:
        raise SystemExit(f'--seed: {len(moved)} footprint(s) placed differently from {path} ({", ".join(moved[:8])}): '
                         f'its copper does not fit this board - route it from scratch, or name them with --move=')
    if shifted:
        log.append(f'seed: {len(shifted)} part(s) moved, taken as new parts: {", ".join(sorted(shifted))}')
        print(log[-1], flush=True)

    def pad_nets(b):
        return {(f.GetReference(), p.GetNumber()): p.GetNetname() for f in b.GetFootprints() for p in f.Pads()}
    old, new = pad_nets(seed), pad_nets(board)
    changed = {n for k in set(old) | set(new) if old.get(k) != new.get(k) for n in (old.get(k), new.get(k)) if n}
    # A moved part's signal nets keep their seed copper but the pieces at its old or new pads: the router joins what
    # is left to the pads where they are now, and trims the dead ends afterwards (main()), as for a cut net
    moved_nets = {nm for (r, _), nm in new.items() if r in shifted and nm and nm not in PLANES
                  and not nm.startswith('unconnected-')}
    changed |= moved_nets
    # A plane's copper stays (its vias are the seed's, and the planes are refilled anyway); only its new pads need a via
    B.seed_plane_pads = {pn: {f'{r}.{num}' for (r, num), nm in new.items()
                              if nm == pn and (old.get((r, num)) != pn or r in shifted)} for pn in PLANES}
    changed = {n for n in changed if n not in PLANES and not n.startswith('unconnected-')}
    extra = next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--reroute=')), '')
    missing = [n for n in extra.split(',') if n and n not in B.netcode]
    if missing:
        raise SystemExit(f'--reroute: no such net(s) {missing}')
    reroute = set(changed) | {n for n in extra.split(',') if n}
    lidx = {lyr: k for k, lyr in enumerate(LAYERS)}
    # the new parts' pads: seed copper must keep CLR from them (and must not run through them)
    new_refs = ({f.GetReference() for f in board.GetFootprints()} - {f.GetReference() for f in seed.GetFootprints()}
                | set(shifted))
    new_pads = [(p, lyr) for f in board.GetFootprints() if f.GetReference() in new_refs for p in f.Pads()
                for lyr in LAYERS if p.IsOnLayer(lyr)]
    old_pads = [(p, lyr) for f in seed.GetFootprints() if f.GetReference() in shifted for p in f.Pads()
                for lyr in LAYERS if p.IsOnLayer(lyr)]
    clr = pcbnew.FromMM(CLR)

    def collides(t, pads=None):
        bb = t.GetBoundingBox()
        for p, lyr in new_pads if pads is None else pads:
            if t.GetClass() != 'PCB_VIA' and t.GetLayer() != lyr:
                continue
            pb = p.GetBoundingBox()
            if (bb.GetRight() + clr < pb.GetLeft() or pb.GetRight() + clr < bb.GetLeft()
                    or bb.GetBottom() + clr < pb.GetTop() or pb.GetBottom() + clr < bb.GetTop()):
                continue
            if p.GetEffectiveShape(lyr).Collide(t.GetEffectiveShape(lyr), clr):
                return True
        return False

    # The seed's copper met the seed's rules, so only a rule area this board has and the seed has not can forbid it
    # (the 0.13 badge's no-via area).  The router's own keep-out grids are not the test: they also cover places where
    # its fan-out may put a via all the same (inside a QFN), and the seed has exactly those vias.
    def rule_areas(b):
        zs = list(b.Zones()) + [z for f in b.GetFootprints() for z in f.Zones()]
        out = {}
        for z in zs:
            if z.GetIsRuleArea():
                o = z.Outline().Outline(0)
                out[tuple((o.CPoint(k).x, o.CPoint(k).y) for k in range(o.PointCount()))] = z
        return out
    seed_rules = rule_areas(seed)
    new_rules = [z for k, z in rule_areas(board).items() if k not in seed_rules]

    def forbidden(t):
        for z in new_rules:
            ol = z.Outline()
            if t.GetClass() == 'PCB_VIA':
                if z.GetDoNotAllowVias() and ol.Contains(t.GetPosition()):
                    return True
            elif z.GetDoNotAllowTracks() and z.IsOnLayer(t.GetLayer()):
                s, e = t.GetStart(), t.GetEnd()
                n = max(1, int(math.hypot(e.x - s.x, e.y - s.y) / pcbnew.FromMM(G)))
                if any(ol.Contains(pcbnew.VECTOR2I(int(s.x + (e.x - s.x) * k / n), int(s.y + (e.y - s.y) * k / n)))
                       for k in range(n + 1)):
                    return True
        return False
    # a signal whose seed copper this board forbids or a new part's pad touches is re-routed (a plane net only loses
    # that via or track: its pads reach the plane through their own vias)
    hit = {t.GetNetname() for t in seed.GetTracks()
           if t.GetNetname() not in PLANES and t.GetNetname() not in reroute
           and (forbidden(t) or collides(t) or collides(t, old_pads))}
    if hit:
        log.append(f'seed: re-routing {sorted(hit)}: their copper touches a new part or a new rule area')
        print(log[-1], flush=True)
    reroute |= hit
    for n in list(reroute):
        reroute |= set(B.pair_of.get(n, ()))
    keep, dropped, rerouted = [], [], 0
    for t in seed.GetTracks():
        name = t.GetNetname()
        if name in reroute and name not in moved_nets:
            rerouted += 1
            continue
        if t.GetClass() == 'PCB_VIA':
            item = (name, 'via', (MM(t.GetPosition().x), MM(t.GetPosition().y)))
        else:
            if t.GetLayer() not in lidx:
                raise SystemExit(f'--seed: {name} has copper on {seed.GetLayerName(t.GetLayer())}, not a routing layer')
            item = (name, 'seg', (MM(t.GetStart().x), MM(t.GetStart().y), MM(t.GetEnd().x), MM(t.GetEnd().y),
                                  MM(t.GetWidth()), lidx[t.GetLayer()]))
        (dropped if name not in B.netcode or forbidden(t) or collides(t) or collides(t, old_pads) else keep).append(item)
    # a moved part's +3V3 vias: the tracks to its old pads are gone, and +3V3 has no pour on an outer layer, so such a
    # via would touch In2.Cu alone (KiCad: via_dangling).  GND vias stay: the outer pours still join them to In1.Cu.
    def ends(it):
        return [it[2][:2], it[2][2:4]] if it[1] == 'seg' else [it[2]]
    near = lambda a, b: abs(a[0] - b[0]) < 0.05 and abs(a[1] - b[1]) < 0.05
    orphan = [it for it in keep if it[1] == 'via' and it[0] in PLANES and it[0] != 'GND'
              and any(d[0] == it[0] and d[1] == 'seg' and any(near(e, it[2]) for e in ends(d)) for d in dropped)
              and not any(k[0] == it[0] and k[1] == 'seg' and any(near(e, it[2]) for e in ends(k)) for k in keep)]
    keep = [it for it in keep if it not in orphan]
    dropped += orphan
    fresh = lambda n: (n in reroute and n not in moved_nets) or n.startswith('__')    # nets routed anew: stage-1 copper
    B.tracks = [t for t in B.tracks if fresh(t[0])] + keep
    B.fixed = [t for t in B.fixed if fresh(t[0])] + keep
    B.release_escape([n for n in list(B.escape_on) if not fresh(n)])
    B.rebuild()
    # A pair whose two lines only changed places at one part keeps its seed copper and gets a twist instead.
    for Pn, Nn in sorted({B.pair_of[n] for n in changed if n in B.pair_of}):
        ends = {k for k in set(old) | set(new) if old.get(k) != new.get(k) and {old.get(k), new.get(k)} & {Pn, Nn}}
        if len({k[0] for k in ends}) == 1 and all({old.get(k), new.get(k)} == {Pn, Nn} for k in ends):
            ok, cut = seed_twist(B, seed, Pn, Nn, next(iter(ends))[0], log)
            if ok:
                reroute = (reroute - {Pn, Nn}) | cut
                rerouted -= sum(1 for t in seed.GetTracks() if t.GetNetname() in (Pn, Nn))
            print(log[-1], flush=True)
    log.append(f'seed {os.path.basename(path)}: {len(keep)} items kept as fixed copper, {rerouted} of the re-routed '
               f'nets dropped, {len(dropped)} dropped for this board\'s rules '
               f'({", ".join(sorted({d[0] for d in dropped})) or "none"}); re-routing {sorted(reroute) or "nothing"}')
    return reroute


def line_pieces(items):
    """Connected pieces of one line's copper, [(kind, d)]: items join where an end of one lies on the other (segments on
    different layers meet only through a via)."""
    def joined(i1, i2):
        if i1[0] == 'seg' and i2[0] == 'seg' and i1[1][5] != i2[1][5]:
            return False
        return any(_on_item(x, y, i2) for x, y in _ends(i1)) or any(_on_item(x, y, i1) for x, y in _ends(i2))
    groups = []
    for it in items:
        hit = [g for g in groups if any(joined(it, o) for o in g)]
        merged = [it] + [o for g in hit for o in g]
        groups = [g for g in groups if g not in hit] + [merged]
    return groups


def cut_run(seg, t0, t1, a0, d):
    """seg (a straight run along d) without its part between t0 and t1 (distances along d from a0)."""
    x1, y1, x2, y2, w, L = seg
    p = lambda t: (a0[0] + d[0] * t, a0[1] + d[1] * t)
    s1 = (x1 - a0[0]) * d[0] + (y1 - a0[1]) * d[1]
    s2 = (x2 - a0[0]) * d[0] + (y2 - a0[1]) * d[1]
    lo, hi = (s1, s2) if s1 <= s2 else (s2, s1)
    out = []
    if t0 - lo > 1e-6:
        out.append(('seg', (*p(lo), *p(t0), w, L)))
    if hi - t1 > 1e-6:
        out.append(('seg', (*p(t1), *p(hi), w, L)))
    return out


def zone_self_clear(zone, P, N):
    """A twist's crossing line keeps clear of the other line's two vias.  P and N share a net code (Board.__init__), so
    items_legal() does not check them against each other."""
    vias = [z[2] for z in zone if z[0] == N and z[1] == 'via']
    need = VIA_D / 2 + PAIR_W / 2 + CLR
    return all(seg_point_dist(vx, vy, *z[2][:4]) >= need - 1e-6
               for z in zone if z[0] == P and z[1] == 'seg' for vx, vy in vias)


def twist_sites(P, N, lines, at_end, at_other, Lt=1.6, margin=0.2, outs=(0.65, 0.55, 0.45), layers=(0,)):
    """Every place a twist can go in a pair whose two lines reach one end on each other's pads, and what each costs in
    skew.  Used on a seeded board (seed_twist) and on a link just routed as if it needed no crossover (twist_in_run).

    lines: {P: [(kind, d)], N: [...]}, the pair's copper.  at_end(piece) is True for a piece of one line that reaches the
    end where the lines arrive swapped; at_other(piece) for one that reaches anything else the line serves (its other
    end, another part on the way).  Between the twist and that end each line takes the other net, so a site whose stretch
    would also reach something else is refused: a line through the service ESD (U301) would hand the ESD's pads the
    wrong net, a short the DRC finds only afterwards.

    A site is a straight run where both lines are parallel at the pair's spacing on one of ``layers``, at least Lt + 2
    margin long.  swap_zone crosses P over on that layer while N hops on the other one.  Behind the twist the two lines
    trade their remaining lengths, corners included, so where it goes sets the pair's skew: each site's skew is worked
    out (each net's total track length, as check_usb_si.py measures it).  And every site is offered again with the
    crossing's S drawn taller or flatter than N's hop, which lengthens or shortens P alone - by -0.55 to +0.6 mm, from
    the pair's own offset to 0.2 mm beyond the hop in 0.05 mm steps (0.14.0: it brought the service pair's only site
    with room from 1.30 mm back inside the 1.2 mm budget, to 0.64 mm).

    Returns a namespace: sites; build(site), the pair's copper with that twist as [(net, kind, d)]; skew[id(site)], P
    minus N in mm; amp[id(site)], the S height; before, the skew without a twist; refused, sites whose stretch reached
    more than the end."""
    sites = []
    for ka, a in enumerate(lines[P]):
        if a[0] != 'seg' or a[1][5] not in layers:
            continue
        ax1, ay1, ax2, ay2 = a[1][:4]
        La = math.hypot(ax2 - ax1, ay2 - ay1)
        if La < Lt + 2 * margin:
            continue
        rest = [o for o in lines[P] if o is not a]
        # d points from the swapped end towards the unchanged one, along this run
        d = ((ax2 - ax1) / La, (ay2 - ay1) / La)
        a0 = (ax1, ay1)
        far = [g for g in line_pieces(rest) if any(_on_item(ax2, ay2, o) for o in g)]
        if far and at_end(far[0]):
            d, a0 = (-d[0], -d[1]), (ax2, ay2)
        nl = left_of(d)
        for kb, b in enumerate(lines[N]):
            if b[0] != 'seg' or b[1][5] != a[1][5]:
                continue
            bx1, by1, bx2, by2 = b[1][:4]
            Lb = math.hypot(bx2 - bx1, by2 - by1)
            if Lb < Lt or abs((bx2 - bx1) * d[1] - (by2 - by1) * d[0]) / Lb > 1e-3:
                continue                                       # not parallel
            off = (bx1 - a0[0]) * nl[0] + (by1 - a0[1]) * nl[1]
            if abs(abs(off) - 2 * PAIR_O) > 0.01:
                continue                                       # not this pair's spacing
            tb = sorted(((bx1 - a0[0]) * d[0] + (by1 - a0[1]) * d[1], (bx2 - a0[0]) * d[0] + (by2 - a0[1]) * d[1]))
            lo, hi = max(0.0, tb[0]) + margin, min(La, tb[1]) - margin - Lt
            side_b = 1 if off > 0 else -1
            for out_, t in [(o_, lo + k * 0.1) for o_ in outs for k in range(int((hi - lo) / 0.1 + 1e-9) + 1)]:
                centre = (a0[0] + d[0] * t + nl[0] * off / 2, a0[1] + d[1] * t + nl[1] * off / 2)
                # behind the twist each line is its own again, so P leaves on its own side (-side_b)
                zone, _ = swap_zone(P, N, centre, d, side_b, gap=0.0, Lt=Lt, out=out_, layer=a[1][5])
                sites.append((out_, t, centre, zone, a, ka, b, kb, a0, d, nl, off))

    def kept_pieces(site):
        out_, t, centre, zone, a, ka, b, kb, a0, d, nl, off = site
        res = []
        for net, line, cut in ((P, lines[P], a), (N, lines[N], b)):
            o = (net == N) * off
            base = (a0[0] + nl[0] * o, a0[1] + nl[1] * o)
            res.append((net, line_pieces([x for x in line if x is not cut] + cut_run(cut[1], t, t + Lt, base, d))))
        return res
    # Which stretch moves depends only on which two runs are cut, so it is worked out once per pair of runs.
    seen = {}

    def relabel_ok(site):
        key = (site[5], site[7], site[8], site[9])
        if key not in seen:
            seen[key] = not any(at_end(g) and at_other(g) for _, gs in kept_pieces(site) for g in gs)
        return seen[key]
    n0 = len(sites)
    sites = [site for site in sites if relabel_ok(site)]
    refused = n0 - len(sites)

    def build(site):
        out = []
        for net, gs in kept_pieces(site):
            other = N if net == P else P
            for g in gs:
                out += [(other if at_end(g) else net, k2, d2) for k2, d2 in g]
        return out + site[3]

    def seg_len(items, net):
        return sum(math.hypot(dd[2] - dd[0], dd[3] - dd[1]) for nm, k, dd in items if nm == net and k == 'seg')
    plain = [(n, k, dd) for n in (P, N) for k, dd in lines[n]]
    before = seg_len(plain, P) - seg_len(plain, N)
    skew, amp = {}, {}
    for site in sites:
        out = build(site)
        skew[id(site)] = seg_len(out, P) - seg_len(out, N)
        amp[id(site)] = site[0]

    def p_len(A):
        return 2 * math.hypot(0.3, A - PAIR_O) + math.hypot(Lt - 0.6, 2 * A)
    variants = []
    for site in sites:
        out_ = site[0]
        variants.append(site)
        for A in sorted({round(out_ + 0.05 * k, 3) for k in range(-12, 5)} - {round(out_, 3)}):
            if not PAIR_O - 1e-9 <= A <= out_ + 0.2 + 1e-9:
                continue
            zone, _ = swap_zone(P, N, site[2], site[9], 1 if site[11] > 0 else -1, gap=0.0, Lt=Lt, out=out_, p_out=A,
                                layer=site[4][1][5])
            v = (*site[:3], zone, *site[4:])
            skew[id(v)] = skew[id(site)] + p_len(A) - p_len(out_)
            amp[id(v)] = A
            variants.append(v)

    def rank(site):
        """Inside the skew budget first; then the least skew, to 0.1 mm (finer is not worth an odd shape); then the usual
        via distance, the S of the hop's own height, and the site nearest the run's start."""
        return (abs(skew[id(site)]) > PAIR_SKEW_MAX, round(abs(skew[id(site)]), 1), site[0] != outs[0],
                round(abs(amp[id(site)] - site[0]), 3), site[1])
    return types.SimpleNamespace(sites=variants, build=build, skew=skew, amp=amp, before=before, refused=refused,
                                 rank=rank)


def twist_legal(B, P, N, zone, fd=None):
    """A twist zone clears foreign copper, and its crossing line clears the other line's vias."""
    return (zone_self_clear(zone, P, N)
            and items_legal(B, P, [z for z in zone if z[0] == P], strict=True, fd=fd)
            and items_legal(B, N, [z for z in zone if z[0] == N], strict=True, fd=fd))


def twist_in_run(B, P, N, items, stubsA, stubsB, log, Lt=1.6):
    """route_pair(twist_at='run'): the link has been routed as if it needed no crossover, so its two lines reach the B
    end on each other's stubs.  Splice the twist into a straight stretch of the new lines that has room (twist_sites),
    as seed_twist does on a seeded board, and hand back the link's items with it - P's line again ending on P's stub.

    A twist at one end (swap_zone in front of a terminal) needs 1.6 mm of free copper right at the pins plus a lead-in,
    and neither the service pair nor the RP pair has that at either end (errata.md E1: since 0.14.0 both cross over in
    copper; measured in an unseeded run, 2026-11-06: "no pair path from (0, 272, 842) to (0, 364, 1200)" and "leg 3 ->
    (136.8, 114.0) blocked by ['RP_DM']", the zone in front of the switch sitting on the lane's own last waypoint).
    Inside the run the pair has a whole lane to choose from, and the pairs are routed before anything but the fixed
    copper, so a stretch with room for two vias 0.45-0.65 mm beside it is the rule, not the exception.
    Returns (items, note) or (None, why)."""
    lines = {n: [(k, d) for nm, k, d in items if nm == n] for n in (P, N)}
    endB = [('seg', d) for d in stubsB]
    endA = [('seg', d) for d in stubsA]

    def touches(g, stubs):
        return any(_on_item(x, y, s, tol=0.02) for k, d in g for x, y in _ends((k, d)) for s in stubs)
    ts = twist_sites(P, N, lines, lambda g: touches(g, endB), lambda g: touches(g, endA), Lt=Lt, layers=(0, 1))
    fd = B.foreign(P)
    best = next((s for s in sorted(ts.sites, key=ts.rank) if twist_legal(B, P, N, s[3], fd)), None)
    if best is None:
        return None, f'no straight stretch with room for a twist ({len(ts.sites)} sites, {ts.refused} refused)'
    out_, t, centre, zone, a = best[:5]
    if os.environ.get('ROUTE_TWIST_DEBUG') in (P, N, 'all'):    # debugging: the chosen site and the pair's new copper
        print(f'  TWIST {P}/{N}: {len(ts.sites)} sites, {ts.refused} refused; chosen out {out_} t {t:.2f} centre '
              f'{centre} along {best[9]} on L{a[1][5]}, S {ts.amp[id(best)]}', flush=True)
        for nm, k, d in ts.build(best):
            print(f'    {nm} {k} ' + ' '.join(f'{v:.3f}' for v in d), flush=True)
    note = (f'twist in the run at ({centre[0]:.2f}, {centre[1]:.2f}) on {"FB"[a[1][5]]}.Cu, vias {out_} mm out'
            + (f', crossing S {ts.amp[id(best)]:.2f} mm' if abs(ts.amp[id(best)] - out_) > 1e-6 else '')
            + f', skew {abs(ts.skew[id(best)]):.2f} mm (untwisted {abs(ts.before):.2f} mm)')
    return ts.build(best), note


def seed_twist(B, seed, P, N, ref, log, Lt=1.6, margin=0.2, outs=(0.65, 0.55, 0.45)):
    """--seed, a pair whose two lines changed places at one end (pads of ``ref``; errata.md E1: U601's pair pins): keep
    the seed's two lines and splice a twist (swap_zone: one line crosses on F.Cu, the other hops under it on B.Cu) into a
    straight stretch where the router's own clearance check passes (twist_sites: the least skew that fits).  Between that
    twist and ``ref`` each line carries the other net.  The pair then differs from the seed by the twist alone - a fresh
    lane would have to fit the corridor the seed's later nets left, which they packed at bare clearance round the old
    copper.  Returns (True if placed, the nets cut to make room)."""
    lines = {n: [] for n in (P, N)}
    for t in seed.GetTracks():
        n = t.GetNetname()
        if n in lines:
            if t.GetClass() == 'PCB_VIA':
                lines[n].append(('via', (MM(t.GetPosition().x), MM(t.GetPosition().y))))
            elif t.GetLayer() in LAYERS:
                lines[n].append(('seg', (MM(t.GetStart().x), MM(t.GetStart().y), MM(t.GetEnd().x), MM(t.GetEnd().y),
                                         MM(t.GetWidth()), LAYERS.index(t.GetLayer()))))
    fp = seed.FindFootprintByReference(ref)
    swapped_pads = [p for p in fp.Pads() if p.GetNetname() in lines]
    # the pair's pads on every other part: the stretch that changes net must not reach one of them
    other_pads = [p for f in seed.GetFootprints() if f.GetReference() != ref for p in f.Pads()
                  if p.GetNetname() in lines]

    def touches(items, pads):
        return any(p.HitTest(pcbnew.VECTOR2I_MM(x, y)) for k, d in items for (x, y) in
                   ([(d[0], d[1]), (d[2], d[3])] if k == 'seg' else [d]) for p in pads)
    ts = twist_sites(P, N, lines, lambda g: touches(g, swapped_pads), lambda g: touches(g, other_pads), Lt=Lt,
                     margin=margin, outs=outs, layers=(0,))
    if ts.refused:
        log.append(f'seed twist {P}/{N}: {ts.refused} sites refused, beyond another part of the line')
        print(log[-1], flush=True)
    sites, skews, amp, seed_skew = ts.sites, ts.skew, ts.amp, ts.before

    def legal(zone, fd=None):
        return twist_legal(B, P, N, zone, fd)

    def place(site, ripped):
        out_, t, centre, zone, a, ka, b, kb, a0, d, nl, off = site
        out = ts.build(site)
        # the seed's lines replace whatever stage 1 laid for this pair (they contain its fan-outs)
        B.tracks = [x for x in B.tracks if x[0] not in (P, N)] + out
        B.fixed = [x for x in B.fixed if x[0] not in (P, N)] + out
        B.release_escape([P, N])
        B.rebuild()
        log.append(f'seed twist {P}/{N}: spliced into the seed\'s run at ({centre[0]:.2f}, {centre[1]:.2f}), '
                   f'{Lt} mm along ({d[0]:.2f}, {d[1]:.2f}), vias {out_} mm out at '
                   f'{[tuple(round(v, 2) for v in z[2]) for z in zone if z[1] == "via"]}'
                   + (f', crossing S {amp[id(site)]:.2f} mm' if abs(amp[id(site)] - out_) > 1e-6 else '')
                   + f', skew '
                   f'{abs(skews[id(site)]):.2f} mm (seed {abs(seed_skew):.2f} mm, {len(sites)} sites)'
                   + (f'; cut {sorted(ripped)} within {RIP_R} mm, re-routed after' if ripped else ''))
        return True, set(ripped)

    def over(site):
        return abs(skews[id(site)]) > PAIR_SKEW_MAX
    rank = ts.rank
    fd0 = B.foreign(P)                                # P and N share a code, so this is both lines' field
    free = next((site for site in sorted(sites, key=rank) if legal(site[3], fd0)), None)
    if free is not None and not over(free):           # a site with room as it is, the best of those
        return place(free, ())
    # None: free a site by cutting the simple signals in its way (never a pair, a crystal line, a rail or a plane) near
    # it - the signal router re-joins each cut net afterwards, so the board changes by the twist and those few mm.
    codes = {c: n for n, c in B.netcode.items()}
    RIP_R = 1.5

    def blockers(zone, fd=None):
        nets = set()
        for nm, k, dd in zone:
            if items_legal(B, nm, [(nm, k, dd)], strict=True, fd=fd):
                continue
            pts = [(dd[0], dd[1], range(NL))] if k == 'via' else [
                (dd[0] + (dd[2] - dd[0]) * q / 8, dd[1] + (dd[3] - dd[1]) * q / 8, (int(dd[5]),)) for q in range(9)]
            for x, y, Ls in pts:
                j, i = gi(y, Y0), gi(x, X0)
                for L in Ls:
                    c = int(B.dyn.n1[L, j, i])
                    nets.add(codes.get(c, '#'))
        return nets

    def rippable(n):
        return (n in B.netcode and n not in B.pair_of and n not in PLANES and n not in POWER
                and not re.match(XTAL_NETS, n))
    if os.environ.get('ROUTE_SEED_TWIST_DEBUG'):      # debugging: per pair of runs, the sites, their skew, what blocks
        free_ids = {id(x) for x in sites if legal(x[3], fd0)}
        runs = {}
        for site in sites:
            runs.setdefault((site[5], site[7]), []).append(site)
        for (ka, kb), ss in runs.items():
            a = ss[0][4][1]
            fr = [x for x in ss if id(x) in free_ids]
            sk = sorted(abs(skews[id(x)]) for x in ss)
            bl = collections.Counter(n for x in ss if id(x) not in free_ids for n in blockers(x[3], fd0) - {P, N})
            print(f'  seed twist {P}: run ({a[0]:.2f},{a[1]:.2f})-({a[2]:.2f},{a[3]:.2f}): {len(ss)} sites, '
                  f'{len(fr)} fit, skew {sk[0]:.2f}-{sk[-1]:.2f} mm'
                  + (f' (fitting {min(abs(skews[id(x)]) for x in fr):.2f})' if fr else '')
                  + f', blocked by {dict(bl.most_common(6))}', flush=True)
    ranked = []
    for site in sites:
        if not zone_self_clear(site[3], P, N):
            continue
        bl = blockers(site[3], fd0) - {P, N}
        if bl and all(rippable(n) for n in bl):
            r = rank(site)
            ranked.append(((r[0], len(bl)) + r[1:], bl, site))
    for _, bl, site in sorted(ranked, key=lambda r: r[0]):
        if free is not None and over(site):
            break                                     # no cut buys a site within budget: take the best free one below
        cx, cy = site[2]
        near = [x for x in B.tracks if x[0] in bl and (
            math.hypot(x[2][0] - cx, x[2][1] - cy) <= RIP_R if x[1] == 'via' else
            seg_point_dist(cx, cy, *x[2][:4]) <= RIP_R)]
        B.tracks = [x for x in B.tracks if x not in near]
        B.fixed = [x for x in B.fixed if x not in near]
        B.rebuild()
        if legal(site[3]):
            return place(site, bl)
        B.tracks += near
        B.fixed += near
        B.rebuild()
    if free is not None:                              # nothing within the skew budget: the least skew that fits
        return place(free, ())
    log.append(f'seed twist {P}/{N}: no straight stretch with room for a twist - re-routing the pair')
    return False, set()


def seg_point_dist(x, y, x1, y1, x2, y2):
    L2 = (x2 - x1) ** 2 + (y2 - y1) ** 2
    u = 0.0 if L2 == 0 else max(0.0, min(1.0, ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / L2))
    return math.hypot(x - x1 - u * (x2 - x1), y - y1 - u * (y2 - y1))


def _ends(item):
    k, d = item
    return [(d[0], d[1]), (d[2], d[3])] if k == 'seg' else [d]


def _on_item(x, y, item, tol=1e-3):
    k, d = item
    if k == 'via':
        return math.hypot(x - d[0], y - d[1]) <= tol
    x1, y1, x2, y2 = d[:4]
    L2 = (x2 - x1) ** 2 + (y2 - y1) ** 2
    u = 0.0 if L2 == 0 else max(0.0, min(1.0, ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / L2))
    return math.hypot(x - x1 - u * (x2 - x1), y - y1 - u * (y2 - y1)) <= tol


def _nm(x, y):
    """mm -> board units, rounded: VECTOR2I_MM truncates, so 128.2 (128.19999...) became 128199999 nm and a seeded run
    (--seed) moved every such point of the seed by 1 nm."""
    return pcbnew.VECTOR2I(int(round(x * 1e6)), int(round(y * 1e6)))


def write_board(B, zones=True):
    n = collapse_hops(B, [])         # last: every net is routed, so nothing depends on the old copper any more
    if n:
        print(f'layer hops collapsed: {n} (a net that dropped a layer and came straight back for nothing)', flush=True)
    board = B.board
    # The lists are captured before any removal: removing a track invalidates the zone proxies, so the
    # zone check would hit swig_runtime_data5.SwigPyObject items.
    tracks = list(board.GetTracks())
    # (old_zones, not zones: the list used to shadow the `zones` flag, so a board with no board-level zone at all - a
    # switch box: its rule areas all sit in footprints - got no pours, and every GND stitching via dangled, 2026-12-01)
    old_zones = list(board.Zones())
    for t in tracks:
        board.Remove(t)
    for z in old_zones:
        if not z.GetIsRuleArea():                     # the old pours go; rule areas (the antenna keep-out) stay
            board.Remove(z)
    nets = {n: board.FindNet(n) for n in set(B.netcode)}
    for name, kind, data in B.tracks:
        data = tuple(float(v) for v in data)
        if kind == 'seg':
            x1, y1, x2, y2, w, L = data
            t = pcbnew.PCB_TRACK(board)
            t.SetStart(_nm(x1, y1))
            t.SetEnd(_nm(x2, y2))
            t.SetWidth(pcbnew.FromMM(w))
            t.SetLayer(LAYERS[int(L)])
        else:
            x, y = data
            t = pcbnew.PCB_VIA(board)
            t.SetPosition(_nm(x, y))
            t.SetViaType(pcbnew.VIATYPE_THROUGH)
            t.SetLayerPair(pcbnew.F_Cu, pcbnew.B_Cu)
            t.SetWidth(pcbnew.FromMM(VIA_D))
            t.SetDrill(pcbnew.FromMM(VIA_DRILL))
        t.SetNet(nets[name])
        board.Add(t)
    zone_layers = [(board.GetLayerID(ln), netname) for ln, netname in ZONE_LAYERS]
    for L, netname in (zone_layers if zones else []):
        z = pcbnew.ZONE(board)
        z.SetLayer(L)
        z.SetNet(nets[netname])
        ol = z.Outline()
        if not hasattr(ol, 'NewOutline'):
            ol = pcbnew.SHAPE_POLY_SET()
            ol.thisown = 0
            z.SetOutline(ol)
        ol.NewOutline()
        # (the 5 V band, a zone of higher priority on the same layer, is taken out of the 3V3 fill by the filler)
        for x, y in [(X0, Y0), (X1, Y0), (X1, Y1), (X0, Y1)]:
            ol.Append(pcbnew.FromMM(x), pcbnew.FromMM(y))
        z.SetLocalClearance(pcbnew.FromMM(0.2))
        z.SetMinThickness(pcbnew.FromMM(ZONE_MIN_W))
        z.SetThermalReliefGap(pcbnew.FromMM(THERMAL_GAP))
        z.SetThermalReliefSpokeWidth(pcbnew.FromMM(0.3))
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_THT_THERMAL)   # SMD pads solid (a USB-C pad row fits no spokes)
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
        z.SetAssignedPriority(0)
        board.Add(z)
    if zones and PERIMETER_5V:
        # the 5 V band (PERIMETER_5V: top and bottom strips and the spine), its holes cut out
        z = pcbnew.ZONE(board)
        z.SetLayer(board.GetLayerID('In2.Cu'))
        z.SetNet(nets['+5V'])
        ol = z.Outline()
        if not hasattr(ol, 'NewOutline'):
            ol = pcbnew.SHAPE_POLY_SET()
            ol.thisown = 0
            z.SetOutline(ol)
        ol.NewOutline()
        rings = band_rings()
        for x, y in rings[0][:-1]:
            ol.Append(pcbnew.FromMM(x), pcbnew.FromMM(y))
        for ring in rings[1:]:                       # the holes it runs round, where they are inside it
            hole = pcbnew.SHAPE_LINE_CHAIN()
            for x, y in ring[:-1]:
                hole.Append(pcbnew.FromMM(x), pcbnew.FromMM(y))
            hole.SetClosed(True)
            ol.AddHole(hole)
        z.SetLocalClearance(pcbnew.FromMM(0.2))
        z.SetMinThickness(pcbnew.FromMM(ZONE_MIN_W))
        z.SetThermalReliefGap(pcbnew.FromMM(THERMAL_GAP))
        z.SetThermalReliefSpokeWidth(pcbnew.FromMM(0.3))
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_THT_THERMAL)
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
        z.SetAssignedPriority(1)                     # the topmost: the bottom of its area is 3V3, not a cut
        board.Add(z)
    filler = pcbnew.ZONE_FILLER(board)
    filler.Fill(board.Zones())
    pro = PCB.replace('.kicad_pcb', '.kicad_pro')
    keep = open(pro).read()
    out = PCB
    if os.path.getmtime(PCB) != PCB_MTIME:           # regenerated (gen_pcb.py) while we routed: do not clobber it
        out = PCB.replace('.kicad_pcb', '.stale-route.kicad_pcb')
        print(f'{PCB} changed during routing: result written to {out} instead', flush=True)
    pcbnew.SaveBoard(out, board)
    with open(pro, 'w') as f:
        f.write(keep)


# ── live view: JSON snapshots for tools/route_view.html, served on localhost ──
class Live:
    """uv run tools/route.py --live[=PORT]  ->  http://localhost:PORT/ redraws all copper layers as routing goes."""

    def __init__(self, B, board, log, port):
        import http.server
        import shutil
        import threading
        self.B, self.log, self.t0, self.t_last, self.seq = B, log, time.time(), 0.0, 0
        self.run = int(self.t0 * 1000)    # the page reloads the pads when a new run (maybe a new placement) starts
        self.stage, self.net, self.ok, self.failed, self.unrouted = '', '', 0, 0, []
        self.dir = os.path.join(HERE, 'tools', 'build', 'live' if port == 8765 else f'live-{port}')
        os.makedirs(self.dir, exist_ok=True)
        shutil.copy(os.path.join(HERE, 'tools', 'route_view.html'), os.path.join(self.dir, 'index.html'))
        names = sorted({pad.GetNetname() for lst in B.padobj.values() for pad, _ in lst if pad.GetNetname()})
        self.idx = {n: k for k, n in enumerate(names)}
        r = lambda v: round(float(v), 3)
        pads = []
        for lst in B.padobj.values():
            for pad, shapes in lst:
                for sh in shapes:
                    par = [[r(x), r(y)] for x, y in sh.p] if sh.kind == 'poly' else [r(v) for v in sh.p]
                    pads.append([sh.kind, par, [L for L in sh.layers if L < 2], self.idx.get(pad.GetNetname(), -1)])
        outl = pcbnew.SHAPE_POLY_SET()
        board.GetBoardPolygonOutlines(outl, True)
        rings = []
        for k in range(outl.OutlineCount()):
            for ch in [outl.Outline(k)] + [outl.Hole(k, h) for h in range(outl.HoleCount(k))]:
                rings.append([[r(MM(ch.CPoint(q).x)), r(MM(ch.CPoint(q).y))] for q in range(ch.PointCount())])
        xs = [p[0] for p in rings[0]]
        ys = [p[1] for p in rings[0]]
        # the 5 V perimeter plane: the C-shaped band of In2.Cu (None for a box, which has no plane split)
        band = [[list(p) for p in r] for r in band_rings()] if BAND_GEOM else None   # [exterior, hole, ...]
        self._write('static.json', {'run': self.run, 'nets': names, 'pads': pads, 'outline': rings,
                                    'extent': [min(xs), min(ys), max(xs), max(ys)], 'band': band})
        live_dir = self.dir

        class Quiet(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **k):
                super().__init__(*a, directory=live_dir, **k)

            def end_headers(self):
                self.send_header('Cache-Control', 'no-store')
                super().end_headers()

            def log_message(self, *a):
                pass
        srv = http.server.ThreadingHTTPServer(('127.0.0.1', port), Quiet)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        print(f'live view: http://localhost:{port}/', flush=True)
        self.update('start', force=True)

    def _write(self, name, obj):
        import json
        tmp = os.path.join(self.dir, name + '.tmp')
        with open(tmp, 'w') as f:
            json.dump(obj, f, separators=(',', ':'))
        os.replace(tmp, os.path.join(self.dir, name))

    def update(self, stage=None, net=None, force=False):
        if stage is not None:
            self.stage = stage
        if net is not None:
            self.net = net
        now = time.time()
        if not force and now - self.t_last < 0.4:
            return
        self.t_last, self.seq = now, self.seq + 1
        r, ix = (lambda v: round(float(v), 3)), self.idx
        segs = [[r(d[0]), r(d[1]), r(d[2]), r(d[3]), r(d[4]), int(d[5]), ix.get(n, -1)]
                for n, k, d in self.B.tracks if k == 'seg']
        vias = [[r(d[0]), r(d[1]), ix.get(n, -1)] for n, k, d in self.B.tracks if k == 'via']
        if not hasattr(self, 'marks'):
            self.marks = []              # problem spots: no way through, a pair that could not keep its pitch, ...
        # the *reserved* fan-out rows and vias (virtual copper: never written to the board, so not in tracks) are shown
        # faintly, because they are what the chips' and connectors' escapes are made of while routing goes on
        rs = [(n, d) for n, k, d in self.B.reserved + self.B.escape_items() if k == 'seg' and d[4] <= W_SIG + 0.01]
        rv = [(n, d) for n, k, d in self.B.reserved + self.B.escape_items() if k == 'via']
        res = [[r(d[0]), r(d[1]), r(d[2]), r(d[3]), r(d[4]), int(d[5]), ix.get(n, -1)] for n, d in rs]
        resv = [[r(d[0]), r(d[1]), ix.get(n, -1)] for n, d in rv]
        # the last failed attempt of a link, kept as a drawing only (live_ghost): dashed in the view, never on the board,
        # gone as soon as that net is attempted again or routes.  Same payload shape as ``res`` so the layer switches,
        # the highlight/dim pass and click-to-pick all work on it.
        gh = getattr(self, 'ghosts', None) or {}
        gsegs, gvias, gwhy = [], [], []
        for _n, _g in gh.items():
            _i = ix.get(_n, -1)
            if _i < 0:
                continue
            for _k, _d in _g['items']:
                if _k == 'seg':
                    gsegs.append([r(_d[0]), r(_d[1]), r(_d[2]), r(_d[3]), r(_d[4]), int(_d[5]), _i])
                elif _k == 'via':
                    gvias.append([r(_d[0]), r(_d[1]), _i])
            gwhy.append([_i, _g.get('why') or ''])
        self._write('state.json', {'run': self.run, 'seq': self.seq, 'elapsed': now - self.t0, 'stage': self.stage,
                                   'net': self.net,
                                   'ok': self.ok, 'failed': self.failed, 'unrouted': sorted(self.unrouted), 'total': len(self.idx),
                                   'segs': segs, 'vias': vias, 'res': res, 'resv': resv, 'marks': self.marks,
                                   'ghost': gsegs, 'ghostv': gvias, 'ghostwhy': gwhy,
                                   'log': [l.rstrip() for l in self.log[-60:]]})


LIVE = None


def live(stage=None, net=None, force=False):
    if LIVE is not None:
        LIVE.update(stage, net, force)


def live_ghost(names, items, why):
    """Keep the *last failed routing attempt* for these nets drawn on the live view.

    The pieces are taken off the board (they are the copper the failure path just dropped), so this is a picture only:
    it is not in ``B.tracks``, the router's field never sees it, it clears no clearance and holds nothing up - it is
    counted as discarded (the link is in ``unrouted`` and in the failed attempt count exactly as before).  It stays on
    screen until a *new* attempt for that net starts (``live_ghost_clear``) or that net routes, so the geometry that
    failed can be inspected lane by lane next to the reservations it was supposed to fit.
    """
    if LIVE is None:
        return
    gh = dict(getattr(LIVE, 'ghosts', None) or {})
    for n in names:
        gh.pop(n, None)
        mine = [(k, d) for n2, k, d in items if n2 == n]
        if mine:
            gh[n] = {'items': mine, 'why': why}
    LIVE.ghosts = gh


def live_ghost_clear(names):
    """A new route for these nets has come along: the discarded picture is dropped (it is only ever one attempt old)."""
    if LIVE is None:
        return
    gh = dict(getattr(LIVE, 'ghosts', None) or {})
    for n in names:
        gh.pop(n, None)
    LIVE.ghosts = gh


def live_mark(x, y, label, r=1.2, kind='fail'):
    """Put a mark on the live view: a problem spot (a lane with no way through, a pair that could not keep its pitch),
    so it can be inspected while the router runs.  kind 'fail' (red) or 'info' (yellow)."""
    if LIVE is not None:
        LIVE.marks.append({'x': round(float(x), 2), 'y': round(float(y), 2), 'r': round(float(r), 2),
                           'label': str(label)[:90], 'kind': kind})
        del LIVE.marks[:-60]
        LIVE.update(force=True)


def live_result(name, ok):
    if LIVE is not None:
        if ok:
            LIVE.ok += 1
            if name in LIVE.unrouted:
                LIVE.unrouted.remove(name)
        else:
            LIVE.failed += 1


# ── link list ─────────────────────────────────────────────────────────────────
PORTS = ['KB', 'MS', 'A2']        # A2 = Aux 2, the Other port (OT) up to 0.18.0: older notes quote OT names
HUB_DS = {1: {'KB': ('2', '1'), 'MS': ('4', '3'), 'A2': ('7', '6'), 'AT': ('9', '8')},    # AT32 #1 east of Hub-1
          2: {'AT': ('2', '1'), 'KB': ('4', '3'), 'MS': ('7', '6'), 'A2': ('9', '8')}}    # AT32 #2 west of Hub-2
HUB_DS[0] = {'KB': ('2', '1'), 'MS': ('4', '3'), 'A2': ('7', '6'), 'A1': ('9', '8')}   # A1: the Aux 1 port (0.19.0)
HUB_REF = {0: 'U801', 1: 'U901', 2: 'U1001'}
# hub -> (P pin, N pin) on the TS3USB3031.  **Rev 6 (the MHL fix):** the MHL channel is on Hub-0 and USB2 on Hub-1,
# so the two pin groups swap ends: Hub-0's pairs leave the *west-facing* MHL pins 7/8 and Hub-1's the
# *north-facing* USB2 pins 5/6, while Hub-2 keeps USB1 (pins 3/4).  That is what the lanes below are planned for.
# What it buys: the channel TI specifies only at 1.5-3.3 V signal levels carries the KVM path, whose data is full
# speed anyway, and both PCs keep the datasheet-specified USB1/USB2 channels (design.md §7, report.md F4).
# Pad ends measured on the placed board (gen_pcb.py + gen_schematic.py): U1302 pins 7/8 at (110.75, 153.55/153.95)
# facing west, pins 5/6 at (110.9/111.3, 152.863) facing north, pins 3/4 at (111.7/112.1, 152.863); U1402 and
# U1502 the same shape 35 mm apart.  Both affected pairs therefore leave the same corner of a router, which puts
# their two lanes on opposite sides of each other and needs the layer change below (see the lane plan).
MUX_PINS = {0: ('7', '8'), 1: ('5', '6'), 2: ('3', '4')}
E, W, N, S = (1, 0), (-1, 0), (0, -1), (0, 1)
NE, NW, SE, SW = (1, -1), (-1, -1), (1, 1), (-1, 1)    # waypoints inside a diagonal leg (DIRS has all eight)
# Lane plan (port router -> hub): waypoints (x, y, layer after it, travel direction), each in the middle of a
# straight run (or at both ends of a corner, so a lane cannot cut across the inside of the corner where the next
# lane runs).  The routers sit left of their USB-A ports: each has its MHL pins facing west, its USB1/USB2 pins
# north, and the corridors below are unchanged from rev 5 - only their router ends swapped (MUX_PINS).
#  - Hub-0's lanes (from the *west-facing* MHL pins) cross the board on B.Cu - under the keyboard router, under the
#    key's south edge - and come up into Hub-0 from the south-west (H0_LANES).  Because both affected pairs now
#    leave the same corner of a router, Hub-0's lane and Hub-1's lane cross just outside the pads: Hub-0's lane
#    changes to B.Cu at a via pair in the box west of its own pads (KEEP_FREE 100.5-110.0 x 150.2-154.3, the same
#    reserved area the layer changes used before) and runs north on B.Cu, so Hub-1's F.Cu escape into the west
#    corridor passes over it - the router resolves same-corner conflicts by layer, as it did when the two families
#    left different faces.
#  - Hub-1's lanes (from the *north-facing* USB2 pins) leave north and run west into the same corridors as before,
#    the keyboard lane on F.Cu and the mouse / other lanes under it on B.Cu, then down the west edge and east into
#    Hub-1's band (y 126.0-129.6, KEEP_FREE per rear connector).
#  - Hub-2 lanes run straight down from the hub, then west along a band above the key (between the RP2354B and
#    the switch's pin holes) and drop into their routers.
#  - Lanes nest (the outermost lane turns last) so none crosses another.
# 0.19.0: the front was re-laid for four ports (gen_pcb.py PORT_C / COLUMN_DX): the Mouse router stayed at
# (146.5, 153.75), the Keyboard router moved 9 mm east (to 120.5), the Other router 14.5 mm east (to 196.0, under
# AT32 #2), and the Aux port's pair (Hub-0 port 4 -> its ESD at (173.5, 160.3)) is new.  The plan, by region:
#  - West: Hub-1's Keyboard lane as before (down the west edge, F.Cu), east along y 150.45 - between AT32 #1's
#    passives (y <= 149.9) and the router - into the router's north-west pins; Hub-0's Keyboard lane leaves the MHL
#    pins west on B.Cu (via pair at x 117, KEEP_FREE_CIRCLES) and joins its 0.18.0 lane at x 105; Hub-1's Mouse lane is
#    0.18.0's.
#  - Hub-2's four pairs come straight down from the hub's south row (AT, Keyboard, Mouse, Other, west to east) and
#    nest: AT turns south-west first (its 0.18.0 lane), Mouse and Other follow it south-west, north of the Bluetooth
#    module's passives (x >= 203.4, y 145.4-148.8).  Keyboard drops to B.Cu at y 137.5 instead and goes the long way:
#    straight south under the module (B.Cu is free there), west along y 163.3 behind all four ports (B.Cu under the
#    columns' parts, crossing the connector -> ESD pairs), north at x 125.5 and into the Keyboard router's north-east
#    pins on F.Cu.  The others cross over it.
#  - Hub-2's Mouse lane runs west on F.Cu along y 148 - across the OpenDynKVM logo, which allows no via (gen_pcb.py
#    LOGOS) - and across the key on the one F.Cu corridor there (y 146.1, measured in 0.18.0: C617 below, the switch's
#    pin hole above), and into the Mouse router's north-east pins: no via at all.
#  - Hub-1's Other lane leaves the Other router's north-west pins on a via pair (H2_OT reaches its pins from the
#    north-east diagonal, so the pair has room), goes west on B.Cu under the logo, north-west through the gap between
#    the RP2354B and AT32 #2, and on along 0.18.0's corridor under Hub-0's south pad row to Hub-1.  Hub-0's Other lane is
#    the outer arc of the same shape (B.Cu, south-west of it, via pair west of the router at x 191, outside the logo).
#  - The Aux pair leaves Hub-0's port-4 pins south-east (clear of H0_OT's via pair), comes down on F.Cu through the
#    2.9 mm gap between the RP2354B's crystal (Y601) and its SWD pads (J601), passes the key's east side on B.Cu (east of
#    the hot-swap socket's pad) and climbs back onto F.Cu just north of its ESD.  It is a full-speed line (Hub-0 runs
#    behind the RP2354B's full-speed host), so its vias cost nothing.
LANES = {
    (1, 'KB'): [(120.1, 150.45, 0, N), (117.9, 150.45, 0, W), (104.5, 150.45, 0, W), (102.5, 148.45, 0, N),
                (102.5, 129.2, 0, N), (104.5, 127.2, 0, E), (110.0, 127.2, 0, E)],
    # 0.21.0: Hub-1's Aux 2 lane is 0.20.0's B.Cu arc with its middle moved east, round Hub-0's new patch: up a strip at
    # x 185.4 between S_PC / the service pair (west) and AT2_FS's B.Cu strip (east, x 187.4), west along y 127.5 just
    # south of S_PC, then *south* of U_M (0.20.0's corridor ran under the old Hub-0, which is U_M's spot now: its power
    # pins' escape vias blocked it - "(158.00,123.60) blocked by ['5V_L']" - and a pair has no business between those
    # rails): along y 128.9, 1 mm south of U_M's ILM / SS parts and their shared GND via, north-west past the corner of
    # the RP2354B's east fan-out, west along y 125.4 north of its north via rows, and on along 0.20.0's corridor under
    # Hub-1's south pad row.  2026-12-10: over the 5 V spine (x 163.75-167.25) on F.Cu (HS_PAIR_NETS: no high-speed
    # line on B.Cu over the band), between the via pairs at (169.0, 127.5) and (162.4, 127.0) - north of the RP pair's
    # F.Cu corner (y 128.4, then south along x 166.3 over the spine; a row at y 127.5 put its south via 0.05 mm off
    # the RP lines: "no via-pair site") and west of the band's B.Cu keep-out - then back down to y 128.9 on B.Cu
    (1, 'A2'): [(195.6, 150.4, 1, N), (194.4, 149.4, 1, W), (188.6, 149.4, 1, W), (185.4, 146.2, 1, NW),
                (185.4, 136.0, 1, N), (185.4, 129.5, 1, N), (183.4, 127.5, 1, W), (172.0, 127.5, 1, W),
                (169.0, 127.5, 0, W), (162.4, 127.0, 1, W), (159.5, 128.9, 1, W), (156.0, 125.4, 1, W), (148.0, 124.6, 1, W),
                (130.0, 124.3, 1, W), (123.5, 124.3, 1, W), (118.6, 128.3, 1, W), (117.75, 126.75, 0, N)],
    # 0.21.0: down x 125.5 on F.Cu as far as the ports' strip (y 160.4) and only there onto B.Cu, so Hub-0's Keyboard
    # lane (B.Cu, y 158.3) passes under it.  2026-12-10: over the 5 V spine's diagonal (x 160.2-165.2 at y 163.3) on
    # F.Cu (HS_PAIR_NETS), between the via pairs at x 151.0 and 167.0, 0.35 mm south of Hub-0's Mouse lane (F.Cu, y 162.5)
    # - west of where that lane comes down to y 162.5 (a row at x 158.6 sat on its waypoint (158.3, 162.5))
    (2, 'KB'): [(120.9, 150.75, 0, N), (122.4, 150.45, 0, E), (124.0, 150.45, 0, E), (125.5, 151.6, 0, S),
                (125.5, 157.0, 0, S), (125.5, 160.4, 1, S), (127.0, 163.3, 1, E), (151.0, 163.3, 0, E),
                (167.0, 163.3, 1, E), (204.75, 163.3, 1, E),
                (206.25, 161.8, 1, N), (206.25, 139.5, 1, N), (206.45, 133.5, 0, N)],
    # 0.21.0: Hub-2's Mouse lane on F.Cu across the key, now at y 145.65 (HS_HOLE_KEEP: 1.0 mm off the north pin hole,
    # whose top is at 146.9; C617's GND pad, 0.24 mm north of the pair, bounds it the other way), then north-east round
    # Hub-0's strap row (y 142.3, north of the hub's patch), south-east under AT32 #2's south row, east along y 148.1 and
    # north-east up the middle between AT32 #2's link (x + y = 344.6) and Hub-2's Aux 2 lane (347.8): at 345.5 it came
    # 0.34 mm off the link's DP line (needs 0.3, grid-tight), and failed in every order
    (2, 'MS'): [(146.9, 150.8, 0, N), (149.3, 148.4, 0, NE), (152.05, 145.65, 0, E), (168.95, 145.65, 0, E),
                (172.3, 142.3, 0, NE), (180.0, 142.3, 0, E), (185.3, 142.3, 0, E), (191.1, 148.1, 0, SE),
                (198.1, 148.1, 0, E), (204.4, 141.8, 0, NE), (207.75, 137.0, 0, N)],
    (2, 'A2'): [(196.4, 151.4, 0, N), (198.6, 149.2, 0, NE), (205.0, 142.8, 0, NE), (208.75, 139.0, 0, N)],
    (1, 'MS'): [(139.0, 145.95, 0, W), (124.5, 145.95, 0, W), (120.3, 141.95, 1, N), (120.3, 140.0, 1, N),
                (117.85, 135.0, 1, N), (116.25, 128.85, 0, N)],
}
# PC1 / PC2 ESD -> hub upstream (west side): west just below the ESD, then south well clear of the hub, so the hub's
# north-west corner (NR0 / +3V3 pins and the NR0 strap resistor) stays free.  Measured when the ESDs moved 1.0 mm north
# (rev 9): dropping the west run to 115.9, level with the new pad row, routes the same 172 cells but 0.17 mm longer
# (P 10.40 / N 9.90 vs 10.23 / 9.73), so the lane stays where it is.
UPSTREAM_LANES = {n: [(x - 2.0, 116.9, 0, W), (x - 4.2, 119.0, 0, S)] for n, x in ((1, 115.0), (2, 205.0))}
# AT32 #1 sits right below Hub-1 with its D+/D- pins mirrored against the hub's row, so its link is a short twist at the
# AT32's own pins; it climbs at x 119.8 and only turns into the hub's pins 8/9 at the last moment, so Hub-1's Other pair
# (pins 6/7, arriving from below on its own via pair at (117.75, 126.75)) has the 0.9 mm its vias need beside it.
# 0.21.0: #1's climb starts 1 mm further north (y 131.0), so PC3's pair (into pins 33 / 32, west of this link) can cross
# under it on B.Cu at y 129.7; #2's east run drops to y 146.6, so AT2_FS (B.Cu, y 147.1) comes up between it and the
# pins
AT_LANES = {1: [(119.8, 131.0, 0, N), (119.8, 127.6, 0, N)],
            2: [(198.0, 146.6, 0, E), (205.25, 135.0, 0, N)]}            # #2 wraps around its east side, up to
                                                                         # Hub-2's west end
PORT_C = {'KB': 121.0, 'MS': 147.0, 'A1': 173.0, 'A2': 199.0}         # USB-A centres (tools/gen_pcb.py)
# 0.21.0: Hub-0 east of the key, at (181.5, 150.0) (kvm/board.py): its port row faces south, Keyboard / Mouse / Aux 2 /
# Aux 1 west to east (x 179.75 / 180.75 / 182.25 / 183.25), its upstream (pins 31 / 30, y 149.25) west.  The four port
# lanes come from the routers' west-facing MHL pins (Keyboard 120.5, Mouse 146.5, Aux 2 196.0) and from the Aux 1 ESD
# (173.5, 160.3).  At the hub they arrive from the south, Keyboard (y 154.8) and Mouse (y 155.9) from the west, Aux 1
# (y 156.65) from its ESD south-west of the hub, Aux 2 from the east - so two pairs cross on the way, whatever the
# order: Keyboard starts south of Mouse (it passes the Mouse column on B.Cu) and ends north of it, and Aux 2 (east
# router, west pin) crosses Aux 1 (west ESD, east pin).  (Swapping the hub's port mapping - schematic and firmware
# HUB0_PORTS - would remove both; not done.)  The plan:
#  - Both cross the key south of its LED (the user, 2026-12-08: not past the key's holes; HS_HOLE_KEEP leaves no
#    pair room between the centre hole and the LED's window any more).  Along the ports every column has a via row
#    across y 157.65-160.4 under its ESD (VBUS at 157.65, the switch's ILIM / FLT / VBUS at 158.5-160.4, GND at 160.35),
#    so B.Cu has two clean bands: y 155.2-157.0 (between the routers' fan-out vias at 154.55 and the VBUS vias) and
#    y 161.1-162.7 (between the ESD rows and Hub-2's Keyboard lane at 163.3).  On the first 0.21.0 run Keyboard's lane at
#    y 157.3 ran straight over the Mouse column's VBUS via, the pair jogged north onto Mouse's lane, and Mouse failed.
#  - Keyboard: onto B.Cu right west of its router (via pair at x 117, KEEP_FREE_CIRCLES), east along y 156.75 through
#    its own column (0.9 mm off the VBUS via) and over Hub-2's Keyboard lane (F.Cu at x 125.5, onto B.Cu only at
#    y 160.4), down into the south band at x 128-133 (east of Hub-2's Keyboard lane's B.Cu leg), east along y 161.9 under
#    the Mouse column's via row and south of the LED (1.4 mm off its window), north at x 166.5 east of the LED, under
#    the Mouse lane, up onto F.Cu at x 168.5 (north of Mouse) and in along y 154.8.
#  - Mouse: onto B.Cu west of its router (it has to pass under its own port pair), east along y 156.2 in the north band,
#    back up east of it (x 151.2, clear of R1402), south-east on F.Cu (1.2 mm off the LED window's corner), east along
#    y 162.5 over Keyboard's B.Cu run - the two cross here, Mouse on F.Cu - and north-east to y 155.9, in along it.
#  - Aux 1: F.Cu only - out of its ESD north, at once east along y 156.65 (south of Mouse, the ESD's escape ends at
#    ~156.95) and into its pins from the south-west.
#  - Aux 2: onto B.Cu west of its router (the KEEP_FREE_CIRCLES spot), west along y 156.8 under Aux 1's F.Cu run and up
#    on a via pair right under its pins (x 182.05: 0.18 mm clear of Aux 1's line on the east, 0.33 of Mouse's on the
#    west).
H0_LANES = {
    'KB': [(117.0, 155.0, 1, S), (118.3, 156.75, 1, E), (128.0, 156.75, 1, E), (133.15, 161.9, 1, E),
           (150.0, 161.9, 1, E), (164.0, 161.9, 1, E), (166.5, 159.4, 1, N), (166.5, 156.6, 1, N),
           (168.5, 154.8, 0, E), (177.0, 154.8, 0, E)],
    'MS': [(143.0, 155.0, 1, S), (144.2, 156.2, 1, E), (149.0, 156.2, 1, E), (151.2, 156.2, 0, E),
           (152.0, 156.2, 0, E), (158.3, 162.5, 0, E), (164.4, 162.5, 0, E), (171.0, 155.9, 0, E),
           (178.0, 155.9, 0, E)],
    'A2': [(192.5, 153.75, 1, W), (190.0, 156.8, 1, W), (183.4, 156.8, 1, W), (182.05, 155.2, 0, N)],
    'A1': [(176.0, 156.65, 0, E), (182.4, 156.65, 0, E)],
}
# 0.21.0 (scratch/4USB.md 3.10, user floor plan 2026-12-08): the full-speed links of the new USB paths, planned like the
# hub lanes so none blocks another pair, a corridor or an IC's fan-out (the first unplanned run had them cut across
# U_L's divider taps, AT32 #2's south row and Hub-1's link):
#  - PC3 (ESD U301 -> AT32 #1's OTGFS1, pins 33 / 32 from the north): west along y 117.2 over the OpenDynKVM logo (no
#    via there), down x 124.5 east of Hub-1's fan-out (U901 'r' max 3.0) and west of C907, west along y 129.7 under
#    Hub-1's Aux 2 hook, on B.Cu for 2.9 mm under the Hub-1 -> AT32 #1 link's climb (x 119.8), and down x 113.0 into
#    the pins.  No crossover (D+ west at both ends).
#  - PC4 (ESD U401 -> S_PC's common port, pins 8 / 7 from the west): straight south, then east into the pins.
#  - AT2_FS (S_PC's 2D, pins 3 / 4 east -> AT32 #2's OTGFS1, pins 33 / 32 from the south): onto B.Cu right east of S_PC,
#    down x 187.4 (between Hub-1's Aux 2 strip at x 185.4 and AT32 #2's west fan-out), east along y 147.1 under Hub-2's
#    Mouse lane and under the Hub-2 -> AT32 #2 link's east run (y 146.6) - south of that link's crossover zone right
#    below pins 27 / 26, whose B.Cu hop sits at y 144.4-145.4 (a first try at y 145.4 ran through it: "crossover in
#    front of B ... hits other copper") - and up onto F.Cu at x 195.0, between that run and the pins.
#  - SVC (S_RP's 1D, pins 1 / 2 east -> S_PC's 1D, pins 1 / 2 east): at once south-east to y 141.3, under H0_UP's first
#    via pair, east, north-east along the diagonal past R1204 and up x 184.8 into S_PC's pins from the south.
#  - H0_UP (S_RP's 2D, pins 3 / 4 east -> Hub-0's upstream, pins 31 / 30 west): onto B.Cu right east of S_RP, down
#    x 174.2 under SVC and Hub-2's Mouse lane, up at (174.2, 147.6) and east into the hub north of the crystal lines.
#  - RP_DP (the 27R resistors -> S_RP's common port, pins 8 / 7 from the west): north out of the resistors, east along
#    y 126.1 north of the RP2354B's north fan-out, south-east past U_M's ILM / SS parts, east along y 128.6 north of the
#    RP2354B's east passives, down x 166.4 east of them (and of C618) and east into the pins.  Twist in the run.
FS_LANES = {
    'PC3': [(143.5, 117.2, 0, W), (126.0, 117.2, 0, W), (124.5, 119.0, 0, S), (124.5, 126.0, 0, S),
            (122.3, 129.7, 0, W), (121.3, 129.7, 1, W), (118.4, 129.7, 0, W), (113.0, 132.0, 0, S)],
    'PC4': [(175.0, 119.5, 0, S), (177.0, 124.35, 0, E)],
    'AT2_FS': [(185.6, 124.35, 1, E), (187.4, 126.5, 1, S), (187.4, 144.5, 1, S), (189.4, 147.1, 1, E),
               (194.2, 147.1, 1, E), (195.0, 145.5, 0, N)],
    'SVC': [(173.0, 141.3, 0, E), (179.0, 136.3, 0, NE), (184.8, 128.3, 0, N)],
    # up onto F.Cu while still heading south (via pair side by side at y 147.6), not at (175.5, 149.25) heading east:
    # there the pair's vias stood one above the other and the lower one reached y 150.0, XO's row (XTAL_LANES H0_XO)
    'H0_UP': [(173.2, 139.5, 1, E), (174.2, 141.5, 1, S), (174.2, 147.6, 0, S), (175.5, 149.25, 0, E)],
    'RP_DP': [(152.5, 126.1, 0, E), (156.0, 126.1, 0, E), (162.0, 128.6, 0, E), (166.4, 131.0, 0, S),
              (166.4, 137.5, 0, S)],
}


def pair_links(B):
    """(P, N, terminal A, terminal B, layers, B.Cu cost, waypoints) in routing order."""
    links = []
    for n, (j, esd, hub) in enumerate([('J101', 'U101', 'U901'), ('J201', 'U201', 'U1001')], start=1):
        nP, nN = f'PC{n}_DP', f'PC{n}_DM'      # not P/N: N is the north direction tuple, used by the links below
        links.append((nP, nN, ('usbc', j), ('pads', esd, '3', '1'), (0,), 9.9, ()))
        links.append((nP, nN, ('pads', esd, '4', '6'), ('pads', hub, '31', '30'), (0,), 9.9, UPSTREAM_LANES[n]))
    # The service port's own pair: J301 -> ESD U301 -> the service switch's USB1 pins 3/4, the same shape as the two PC
    # links above.  It was missing from this list *and* from pair_nets until rev 7, so the router treated its two lines
    # as independent signals and the signal phase's rip-up was free to cut one of them - measured, SVC_DP was routed
    # (5 pads) and then trimmed, leaving it in two pieces.
    # The connector's own pair on the same ESD needs a crossover too (the connector's D+ pads are west of its D- pads, the
    # ESD's D+ pad 3 is west of pad 1 as well but its escape faces the other way, so the P line changes side going A->B),
    # and its A end - the connector's fan-out - has nowhere to put the zone: the USB-C's four service pads are 0.5 mm
    # apart and the pair's own stubs are already at the limit there (measured "lines only -0.090 mm apart at
    # (160.38,109.06)").  So this link takes the default B-end zone, which needs 1.6 mm of copper north of the ESD's
    # escape: rev 6 moved the ESD 1.0 mm south of the macro spot for it, and rev 9 has all three input ESDs 1.0 mm
    # north of the macro spot instead (gen_pcb.py IN_MACRO, y 113.0) - the zone still fits there (J301 -> U301 routes,
    # 38 cells, skew 0.59 mm; y 112.5, 0.5 mm further north, is where it first fails).
    # rev 9: its B end keeps the default end run (see PAIR_END_RUNS - 0.5 mm of straight run into the crossover zone
    # did not fit between the zone and the connector's centre line, and the search made a roundabout of it).
    links.append(('PC3_DP', 'PC3_DM', ('usbc', 'J301'), ('pads', 'U301', '3', '1'), (0,), 9.9, ()))
    # This pair crosses over since 0.14.0: the switch's D+ is pin 5 again, the eastern pin (gen_schematic.py block 6,
    # errata.md E1), while the ESD has D+ on its western pad.  Rev 8 to 0.13 had SVC_DP on pin 6 to avoid exactly that,
    # because neither of route_pair's swap zones fits here: the A end's via lands in the neighbouring USB1 terminal's
    # reserved corridor 0.8 mm away; the B end needs 1.6 mm of copper beyond the ESD's escape, which is Hub-0's north
    # pad row - measured as "no pair path ... (0,344,1108) to (0,380,1200)" and, when room was made, "lines only
    # -0.190 mm apart"; unseeded, 0.14.0 failed with "no pair path from (0, 272, 842) to (0, 364, 1200)", 2026-11-06).
    # 0.14.0 was therefore routed from 0.12.0 with the twist spliced into the seed's lines (seed_twist).  Since 0.15.0
    # the link takes twist_at='run': it is routed as if no crossover were needed, and the twist goes into a straight
    # stretch of its own new lines (twist_in_run).
    # 0.21.0: PC3's full-speed pair to AT32 #1's OTGFS1 (PA12 / PA11) - it crosses PC1's upstream and the Hub-1 -> AT32 #1
    # link on the other outer layer (scratch/4USB.md 3.10), so both layers
    links.append(('PC3_DP', 'PC3_DM', ('pads', 'U301', '4', '6'), ('pads', 'U1101', '33', '32'), (0, 1), (2.0, 'run'),
                  FS_LANES['PC3']))
    # PC4: connector -> ESD as PC3, ESD -> S_PC's common port (pins 8 / 7), S_PC's 2D (pins 3 / 4) -> AT32 #2's OTGFS1
    # (PA12 / PA11, its south side), all full speed
    links.append(('PC4_DP', 'PC4_DM', ('usbc', 'J401'), ('pads', 'U401', '3', '1'), (0,), 9.9, ()))
    links.append(('PC4_DP', 'PC4_DM', ('pads', 'U401', '4', '6'), ('pads', 'U404', '8', '7'), (0, 1), (2.0, 'run'),
                  FS_LANES['PC4']))
    links.append(('AT2_FS_DP', 'AT2_FS_DM', ('pads', 'U404', '3', '4'), ('pads', 'U1201', '33', '32'), (0, 1), (2.0, 'run'),
                  FS_LANES['AT2_FS']))
    # the service link: S_RP's 1D (pins 1 / 2) -> S_PC's 1D (pins 1 / 2)
    links.append(('SVC_DP', 'SVC_DM', ('pads', 'U701', '1', '2'), ('pads', 'U404', '1', '2'), (0, 1), (2.0, 'run'),
                  FS_LANES['SVC']))
    # The RP2354B's own USB (the switch's common port, pins 11/10), both sections as pairs: its pins to the 27R series
    # resistors R503/R504 - which the RP2350 requires, so they stay - and then those resistors to the switch.  The second
    # section's two lines sit on two different parts, which is what padpair_terminal() is for: before rev 8 this link
    # could not be expressed at all and RP_DP/RP_DM were left to the signal phase, the last USB singles on the board.
    # The resistors are hand-placed between the two ends (gen_pcb.py PLACEMENT): since the switch moved to (140,114) they
    # sit north of the RP2354B with their pad 1 south, so this section leaves *south* into the RP's USB pins while the
    # other leaves *north* towards the switch's south-facing common port.  Both escapes face away from each other, so
    # their 2 mm reserved corridors cannot overlap (with both on one side they did, and *both* sections failed with
    # "no pair path" in the first rev-8 runs), and with the DP pad west of the DM pad at both ends - as on the RP2354B's
    # own pins - neither section needs a P/N crossover.
    # RP_DP is declared *before* RP_USB, and that order is load-bearing: both sections start at the same resistor pair,
    # so whichever is routed second must thread the first one's reserved corridor.  Routed the other way round, RP_DP
    # could not leave its own fan-out - "(145.40,122.70) blocked by ['#-9', 'RP_DM']", i.e. RP_USB's reservation plus
    # this pair's own N stubs, the same symptom the H0_UP pair once had (see pair_nets below).
    # The last waypoint sits in the short east leg into the escape, not at the corner: at a waypoint on the north leg's own
    # x the pair can only be heading east there by jogging west first, and the jog folds the inner line onto the outer one.
    # RP_DP is hand-planned, because the direct line from the resistors to the port is blocked by the chip itself: at rot
    # 90 the common port faces **west**, so its escape wants the pair arriving *from the west*, while the 27R resistors
    # (144.8/146.0, 123.9) are east of the chip.  The pair therefore leaves the resistors northwards, threads the corridor
    # between C601's and R601's pads, crosses west of the switch through the gap between its courtyard and C601's, comes
    # up the flank between the +3V3 and GND vias west of the switch, and turns east into the escape - the three waypoints
    # below mark the middle of each straight run.  (0.21.0: the vertical section and turn sit 2 mm further west than
    # the switch's own fan-out lane, so that 3V3 can escape in the west flank instead of being squeezed against the pair.)
    # Rev 8 to 0.13 had RP_DP on the port's pin 10 so that it needed no
    # crossover, which the router could not place here; since 0.14.0 RP_DP is on pin 11, the common D+ (gen_schematic.py
    # block 6), and the crossover is a twist inside the run (twist_at='run', twist_in_run - 0.14.0 spliced it into 0.12.0's
    # copper instead).  A zone in front of the switch cannot work here: it would sit on the lane's own last waypoint,
    # measured "leg 3 -> (136.8, 114.0) on F.Cu | (136.80,114.00) blocked by ['RP_DM']" (unseeded, 2026-11-06).
    # 0.21.0: S_RP sits south-east of the resistors with its common port (pins 8 / 7) facing west (FS_LANES)
    links.append(('RP_DP', 'RP_DM', ('padpair', 'R603', '2', 'R604', '2', N),
                  ('pads', 'U701', '8', '7'), (0, 1), (2.0, 'run'), FS_LANES['RP_DP']))
    links.append(('RP_USB_DP_PIN', 'RP_USB_DM_PIN', ('pads', 'U601', '67', '66'),
                  ('padpair', 'R603', '1', 'R604', '1', S), (0, 1), 2.0, ()))
    # (0.18.0 had Hub-0's unused port 4 here: a drawn stub pair to its strap resistors R707/R708.  Since 0.19.0 the port
    # is the Aux port's, routed below with the hub's other links.)
    for n, at in ((1, 'U1101'), (2, 'U1201')):
        links.append((f'H{n}_AT_DP', f'H{n}_AT_DM', ('pads', at, '27', '26'), ('pads', HUB_REF[n], *HUB_DS[n]['AT']),
                      (0, 1), (2.0, 'A'), AT_LANES[n]))
    for k, p in enumerate(PORTS):
        b = 13 + k
        # USB-A -> ESD right behind its pins (0.19.0; up to 0.18.0 the ESD sat 13.5 mm west of the port), -> router
        links.append((f'{p}_DP', f'{p}_DM', ('pads', f'J{b}01', '3', '2'), ('pads', f'U{b}01', '3', '1'), (0,), 9.9, ()))
        links.append((f'{p}_DP', f'{p}_DM', ('pads', f'U{b}01', '4', '6'), ('pads', f'U{b}02', '11', '10'), (0,), 9.9, ()))
    # the Aux 1 port (0.19.0): USB-A -> ESD, and the ESD straight to Hub-0's port 4 (no router); the hub link is routed
    # with Hub-0's group (main), not with the singles
    links.append(('A1_DP', 'A1_DM', ('pads', 'J1801', '3', '2'), ('pads', 'U1801', '3', '1'), (0,), 9.9, ()))
    links.append(('A1_DP', 'A1_DM', ('pads', 'U1801', '4', '6'), ('pads', HUB_REF[0], *HUB_DS[0]['A1']), (0, 1), 0.9,
                  H0_LANES.get('A1', ())))
    for hub in (1, 2):
        for k, p in enumerate(PORTS):
            b = 13 + k
            pp, pn = MUX_PINS[hub]
            links.append((f'H{hub}_{p}_DP', f'H{hub}_{p}_DM', ('pads', f'U{b}02', pp, pn),
                          ('pads', HUB_REF[hub], *HUB_DS[hub][p]), (0, 1), 1.0, LANES.get((hub, p), ())))
    # Hub-0 (full speed) is routed last, after the AT32 SPI: it prefers B.Cu and hops layers across the HS lanes;
    # KB is the long one and gets a B.Cu lane north of AT32 #1, so it leaves the AT32's F.Cu side free
    for k, p in enumerate(PORTS):
        links.append((f'H0_{p}_DP', f'H0_{p}_DM', ('pads', f'U{13 + k}02', *MUX_PINS[0]),
                      ('pads', HUB_REF[0], *HUB_DS[0][p]), (0, 1), 0.9, H0_LANES.get(p, ())))
    # Hub-0's upstream pair: the service switch's USB2 pins 5/6 (adjacent, rev 8) to Hub-0's west-side pins 31/30.  No
    # hand-built breakout and no hand-planned lane any more - with the pair on one side of the WQFN the router's own
    # search answers it (measured 0.6 ps of skew).  That is the point of rev 8: the old part's straddling D+/D- could not
    # be a pair terminal, so it needed fixed copper and a lane that was re-planned by hand four times.
    # Hub-0's upstream is on USB1 (pins 3/4): both lines are the ordinary HS channels now, MHL is left unused (on
    # purpose), and with D+ on the eastern pin as usual this pair's two ends already agree on which side D+
    # is (the hub's own DP pin 31 is north of its DM pin 30, which is the matching side), so no crossover either.
    # 0.13.0 had D+ on U601 pin 4 and a twist in this pair (errata.md E1); since 0.14.0 D+ is pin 3, USB1+, again, and
    # the pair runs straight, as on 0.12.0.
    links.append(('H0_UP_DP', 'H0_UP_DM', ('pads', 'U701', '3', '4'), ('pads', HUB_REF[0], '31', '30'), (0, 1), 0.9,
                  FS_LANES['H0_UP']))
    return links



PCB_MTIME = None
# the ICs main() gives a planned via fan-out (dense_fanout), in this order, once the single pairs are in
# links whose terminal corridors are given up as soon as they are in, besides the front ports' (a variant's plan may
# add to it)
RELEASE_ROUTED = ()
DENSE_FANOUT_REFS = ('U601', 'U1001', 'U1101', 'U1201', 'U1302', 'U1402', 'U1502', 'U701', 'U404', 'U801', 'U901')


def main():
    global PCB_MTIME
    if SPEC:
        return main_box()
    t0 = time.time()
    PCB_MTIME = os.path.getmtime(PCB)
    board = pcbnew.LoadBoard(PCB)
    # Every differential link belongs in this list, and the list is not bookkeeping: Board.__init__ gives *both* lines of
    # a pair one net code, and that shared code is what Field.foreign() uses to ignore the mate's copper (where the
    # nearest copper carries one's own code, it answers with the second-nearest field instead).  B.pair_of does not do
    # this - it only drives layer choice, rip-up and the pair phase.  H0_UP was missing here, so its fat centre line
    # demanded CLR + PAIR_FAT/2 = 0.375 mm of clearance from a line that is only PAIR_O = 0.15 mm away at the fan-out:
    # the leg search could not leave its own stubs and failed at "leg 0" however the lane was planned (2026-10-24).
    pair_nets = sorted({(f'PC{n}_DP', f'PC{n}_DM') for n in (1, 2, 3, 4)} | {(f'H{n}_AT_DP', f'H{n}_AT_DM') for n in (1, 2)} |
                       {('AT2_FS_DP', 'AT2_FS_DM')} |
                       {(f'{p}_DP', f'{p}_DM') for p in PORTS + ['A1']} |
                       {(f'H{h}_{p}_DP', f'H{h}_{p}_DM') for h in (0, 1, 2) for p in PORTS} |
                       {('H0_UP_DP', 'H0_UP_DM'), ('SVC_DP', 'SVC_DM'), ('RP_DP', 'RP_DM'),
                        ('RP_USB_DP_PIN', 'RP_USB_DM_PIN')})
    if KVM_PLAN:              # a variant without some of these links: only the pairs on its board
        on_board = {str(n) for n in board.GetNetsByName()}
        pair_nets = [p for p in pair_nets if set(p) <= on_board]
    B = Board(board, pair_nets)
    log = []
    print(f'grid {NX}x{NY}, {len(B.pads)} nets, setup {time.time() - t0:.1f}s', flush=True)
    global LIVE
    for a in sys.argv:
        if a.startswith('--live'):
            LIVE = Live(B, board, log, int(a.split('=')[1]) if '=' in a else 8765)
    if '--tune-skew' in sys.argv:                    # only the skew tuning, on the routed board (as main_box: until
        tune_routed(B, board, log, t0)               # 2026-12-08 the main board ignored the flag and routed afresh)
        return
    fpr = {f.GetReference(): f for f in board.GetFootprints()}
    cache = os.environ.get('ROUTE_PAIR_CACHE')      # debugging: reuse a routed pair stage
    # 1. fixed copper
    usbc_term = {}
    for n, j in ((1, 'J101'), (2, 'J201')):
        usbc_term[j] = usbc_breakout(B, fpr[j], f'PC{n}_DP', f'PC{n}_DM')
    usbc_term['J301'] = usbc_breakout(B, fpr['J301'], 'PC3_DP', 'PC3_DM')   # the PC3 pair link starts here
    usbc_term['J401'] = usbc_breakout(B, fpr['J401'], 'PC4_DP', 'PC4_DM')   # and PC4's (0.21.0)
    # No fixed copper from the connector to U301 any more.  rev 6 laid that run as two straight single tracks
    # (usbc_to_esd: down 0.6 mm, a 45-degree jog to the ESD's pin pitch, straight into pins 3/1) because the SVC pair
    # was not routed as a pair then; rev 7 added the pair link J301 -> U301 (pair_links below), and with both in place
    # every SVC net had two parallel runs between the connector's fan-out and the ESD's north pads - measured on the
    # rev-8 board: SVC_DP 33 segments / 38.57 mm and SVC_DM 34 / 39.03 mm for the same ~10 mm gap, the fixed pair at
    # x 159.05 / 160.95 and the routed pair at x 159.85 / 160.15 (a redundant loop, invisible to the DRC and to
    # check_copper's per-net connectivity because both paths are the same net).  The pair link is the one that stays:
    # it is what length-matches the two lines and what check_usb_si.py measures as a channel.
    for esd, dm, dp in [('U101', 'PC1_DM', 'PC1_DP'), ('U201', 'PC2_DM', 'PC2_DP'), ('U301', 'PC3_DM', 'PC3_DP'),
                        ('U401', 'PC4_DM', 'PC4_DP'),
                        ('U1301', 'KB_DM', 'KB_DP'), ('U1401', 'MS_DM', 'MS_DP'), ('U1501', 'A2_DM', 'A2_DP'),
                        ('U1801', 'A1_DM', 'A1_DP')]:
        esd_through(B, fpr[esd], dm, dp)
    ep_vias(B, log)
    # the bottom-side decoupling caps share their pin's via: the tie is laid here, before the fan-outs, so
    # dense_fanout() finds those plane pins already connected and gives them no second via (rev 9, 2026-10-26)
    pin_cap_links(B, log)
    qfn_fanout(B, log)
    pad_escapes(B, log)
    share_gnd_vias(B, log)          # one via for GND pads that meet pad to pad, on their signal-free side
    print(log[-1], flush=True)
    # 2. differential pairs
    def term(t):
        if t[0] == 'usbc':
            pP, pN, out = usbc_term[t[1]]
            return pP, pN, out, None
        if t[0] == 'padpair':
            return padpair_terminal(B, t[1], t[2], t[3], t[4], t[5] if len(t) > 5 else None)
        return pad_terminal(B, t[1], t[2], t[3])

    # (P, A end, B end) -> (P, N) for links still unrouted after every retry: the USB phase's verdict.  Keyed by link,
    # not by net: the two service links share SVC_DP/SVC_DM (one either side of the ESD U301), and keyed by P the second
    # link's success erased the first one's failure - measured, J301 -> U301 failed in every run from 0.12.0 on while
    # the verdict read "2 of 2 link(s) routed" (ROUTE_ONLY_PAIRS=SVC_DP, 0.12.0's own sources, 2026-11-07).
    pair_failed = {}

    def end_key(t):
        """'part.pad' for a link terminal: the pad matters where two links of one net end on the same part."""
        if t[0] == 'usbc':
            return t[1]
        return f'{t[1]}.{t[2]}'

    def link_key(link):
        return (link[0], end_key(link[2]), end_key(link[3]))

    def run(link):
        P, N, ta, tb, layers, bcost, wps = link
        t = time.time()
        why, layer = None, ''
        if bcost == 'direct':
            ok = direct_pair(B, P, N, term(ta), term(tb), log)
        else:
            bc, tw = bcost if isinstance(bcost, tuple) else (bcost, 'B')
            before = collections.Counter(x for x in B.tracks if x[0] in (P, N))
            live_ghost_clear((P, N))     # a new attempt for these nets replaces the discarded picture of the last one
            B.attempt_log = []           # everything this attempt lays, even what it takes back before returning
            ok = route_pair(B, P, N, term(ta), term(tb), log, layers=layers, b_cost=bc, twist_at=tw, wps=wps,
                            ends=(end_key(ta), end_key(tb)))
            if not ok:
                why = log[-1]
                # Last resort, and only if the result is defensible: the two lanes as single nets (split_fallback
                # measures length, skew and closest approach and refuses anything outside the budgets).  Without it a
                # link that cannot fit a pair corridor loses its copper *entirely*, so the board is missing a USB
                # connection while the summary still reports "unrouted: 0" - the hole this router had.
                if split_fallback(B, P, N, term(ta), term(tb), log):
                    ok, layer = True, 'split'
            if not ok:
                # Nothing of a failed link may stay on the board: pieces added before the mark (a retained stub, a
                # restored reservation, first-mile copper) have been seen left behind as stray stubs and half routes.
                # But only what *this attempt* added: the nets' copper from before it is another link's (the two
                # service links share SVC_DP/SVC_DM) or fixed stage-1 copper (the USB-C breakout, the ESD's
                # flow-through), and taking it away cut the service connector off its ESD whenever the switch's link
                # failed.
                _stray = list((collections.Counter(x for x in B.tracks if x[0] in (P, N)) - before).elements())
                if _stray:
                    log.append(f'  {P}/{N}: {len(_stray)} stray piece(s) of this failed link removed')
                    for _s in _stray:
                        B.tracks.remove(_s)
                    B.rebuild()
                # Everything this attempt drew - its first mile, its runs, its vias, and whatever it laid and took back
                # while rejecting the corridor - stays visible as the discarded attempt (dashed, blocking nothing) until
                # these nets are attempted again or route.
                live_ghost((P, N), _stray + list(getattr(B, 'attempt_log', None) or []), (why or log[-1]).strip())
                B.attempt_log = None
        print(f'pair {P:12} {ta[1]:>6} -> {tb[1]:<6} {"OK" if ok else "FAILED"} ({time.time() - t:.1f}s)'
              f'{" [" + layer + "]" if (ok and layer) else ""}  {log[-1] if ok else (why or log[-1])}', flush=True)
        live_result(P, ok)             # USB in the same counters and list as the signals: every *attempt* counts
        if ok and LIVE is not None and N in LIVE.unrouted:
            LIVE.unrouted.remove(N)
        if not ok:
            # Both of a failed link's nets are unrouted, and the view lists them exactly as it lists an unrouted
            # signal - so a missing USB connection can never be invisible again.
            for _n in (P, N):
                if LIVE is not None and _n not in LIVE.unrouted:
                    LIVE.unrouted.append(_n)
        # The USB phase's verdict per link: a link whose *last* attempt failed is unrouted, whatever its earlier
        # retries did, and STOP_IF_USB_FAILS stops the run on it instead of routing the rest of the board around a hole.
        if ok:
            pair_failed.pop(link_key(link), None)
        else:
            pair_failed[link_key(link)] = (P, N)
        live('USB pairs', P)
        return ok

    links = pair_links(B)
    # Every pair terminal's pads must carry the link's nets.  pair_links() names its pads by number, so a netlist change
    # it does not follow (errata.md E1: U601's pair pins changed in 0.13.0 and in 0.14.0) would route one net's line
    # onto the other net's pad - a short that only the DRC would report, after a full run.
    for _P, _N, _ta, _tb, *_ in links:
        for _t in (_ta, _tb):
            _ends = {'pads': lambda t: ((t[1], t[2], _P), (t[1], t[3], _N)),
                     'padpair': lambda t: ((t[1], t[2], _P), (t[3], t[4], _N))}.get(_t[0], lambda t: ())(_t)
            for _ref, _num, _want in _ends:
                _got = B.padobj[f'{_ref}.{_num}'][0][0].GetNetname()
                if _got != _want:
                    raise SystemExit(f'pair_links(): {_P}/{_N} ends on {_ref}.{_num}, which is {_got}, not {_want} - '
                                     f'the netlist changed: update the link')
    for _P, _N, *_rest in links:
        B.pair_of[_P] = B.pair_of[_N] = (_P, _N)      # belt and braces: pair_nets already gave the two lines one net code
    # Enforcement: no USB line may be routed as a plain signal.  Every net whose name says differential pair has to be in
    # B.pair_of, i.e. offered to the pair phase above; a USB net that is not goes through the signal phase, where rip-up
    # is free to clip one line of a pair (measured: SVC_DP was routed as a signal and then trimmed, leaving it in two
    # pieces).  The one exception below has no pair terminal at all, and is reported rather than silently allowed.
    USB_SINGLE_OK = set()                  # nothing is exempt: every USB line on the board is a pair (rev 8).  The
    #                                        RP2354B's own USB is split by its 27R series resistors R503/R504 and both
    #                                        sections are pairs too - the second through padpair_terminal(), which spans
    #                                        those two footprints.
    usb_singles = sorted(n for n in B.pads if re.match(NO_IN2, n) and n not in B.pair_of and n not in USB_SINGLE_OK)
    if usb_singles:
        print(f'USB nets with no pair link (they would be routed as plain signals): {usb_singles}', flush=True)
    from_cache = bool(cache and os.path.exists(cache))
    if from_cache:
        import pickle
        B.tracks, B.fixed, B.escape, B.escape_on = pickle.load(open(cache, 'rb'))
        B.rebuild()
        links = []
        print(f'pair stage loaded from {cache}', flush=True)
    only_pairs = os.environ.get('ROUTE_ONLY_PAIRS')   # debugging: route only these links, so one pair's geometry
    if only_pairs:                                     # (its lanes, vias, offset lines) can be tested in seconds
        keep = set(only_pairs.split(','))
        links = [l for l in links if l[0] in keep or l[1] in keep]
        print(f'  ROUTE_ONLY_PAIRS: {len(links)} link(s) {[l[0] for l in links]}', flush=True)
    # --seed=BOARD: an engineering change on a board that was ordered and verified.  The seed's copper stays, as fixed
    # copper, for every net whose pads are the seed's; only the changed nets are routed (pairs here, any other net after
    # the pair stage), and the planes are refilled.  So the revision differs from the seed in the changed links alone,
    # where a full run would re-route the whole board (the router is not deterministic, and any change cascades).
    # 0.14.0 = 0.12.0's copper with a twist in the RP and service pairs (errata.md E1).  Needs the seed's placement.
    seed = next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--seed=')), None)
    reroute = set()
    if seed:
        reroute = seed_copper(B, board, seed, log)
        extra = next((a.split('=', 1)[1] for a in sys.argv if a.startswith('--reroute=')), '')
        print(log[-1], flush=True)
        links = [l for l in links if l[0] in reroute or l[1] in reroute]
    # every pair terminal keeps its fan-out and a short straight run beyond the escape point free of
    # other pairs (an earlier pair must not run along the front of a pin row it does not end in); on B.Cu
    # only the fan-out itself, so planned lanes can pass under a router's pin row
    for P, N, ta, tb, layers, bcost, wps in links:
        if bcost == 'direct':
            continue
        for t in (ta, tb):
            T = term(t)
            esc, stP, stN, _, _ = fanout(T)
            out = T[2]
            mid = ((T[0][0] + T[1][0]) / 2, (T[0][1] + T[1][1]) / 2)
            far = (esc[0] + out[0] * 2.0, esc[1] + out[1] * 2.0)
            B.reserve(P, (mid[0], mid[1], far[0], far[1], PAIR_FAT, 0))
            B.reserve(P, (mid[0], mid[1], esc[0], esc[1], PAIR_FAT, 1))
    # plane pins between USB pins (the hubs' VDD33 between their D+/D- pairs) get their via now, while only the
    # pair escape corridors are taken; once the pairs are in, the gap is gone. These vias are fixed.
    # The service switch's common port is the exception: its pair sits on pins 10/11 with GND (9) and +3V3 (12) as its
    # immediate neighbours, 1.2 mm apart, so the pair's own fan-out has to pass between them - and with their vias
    # pre-placed there the gap is 0.75 mm where the pair's copper plus clearance needs 0.85 mm, 0.05 mm short in *every*
    # rotation (measured: RP_DP failed in all four orientations today, always at its own fan-out).  Their vias are left
    # to the ordinary plane fan-out, which runs after the pairs and can place them round the pair's copper instead.
    BETWEEN_SKIP = {('U601', '9'), ('U601', '12')}
    between = {pn: set() for pn in PLANES}
    plane_pad = {key: pn for pn in PLANES for key, _ in B.pads[pn]}
    for P, N, ta, tb, *_ in links:
        for t in (ta, tb):
            if t[0] == 'pads':
                for num in (t[2], t[3]):
                    for nb in (int(num) - 1, int(num) + 1):
                        if f'{t[1]}.{nb}' in plane_pad and (t[1], str(nb)) not in BETWEEN_SKIP \
                                and f'{t[1]}.{nb}' not in getattr(B, 'tied_pins', ()):    # tied: has its via
                            between[plane_pad[f'{t[1]}.{nb}']].add(f'{t[1]}.{nb}')
    for pn, keys in ({} if seed else between).items():      # seeded: the seed has these vias
        if keys:
            n0 = len(B.tracks)
            plane_fanout(B, pn, log, only=keys)
            B.fixed += B.tracks[n0:]
            print(next(l for l in reversed(log) if l.startswith(f'{pn} fanout vias')) + ' (between USB pins)', flush=True)
    # Order.  The service pair (U601 -> U301) is pulled to the very front (rev 8): its corridor has to cross Hub-0's
    # north fan-out row to reach the service ESD, it is the only link with no alternative way through, and the ESD's own
    # escape sits in that row - so it picks its way while the board is still empty.  H0_KB follows: its long diagonal
    # runs through the west and key-ward space Hub-1's lanes use, so it gets the board to itself.  H0_UP used to be at
    # the front too, from when it needed a hand-built breakout off the old TSSOP part; on the rev-8 switch it is a 12 mm
    # pad-to-pad pair, so it goes last of the singles.
    ax_hub = lambda l: l[0] == 'A1_DP' and l[3][1] == HUB_REF[0]      # the Aux 1 port's hub link: Hub-0's group
    # 0.21.0: the Keyboard / Mouse / Aux 2 ports' own links (connector -> ESD -> router: straight F.Cu, no via, fixed by
    # the parts) go right after the service pair and give up their corridors at once.  Their terminals hold their B.Cu
    # fan-out until then (the USB-A pins' 2 mm pitch makes the connector's long), and those reservations fill the bands
    # under the ESDs that H0_KB's lane runs in: routed before them, H0_KB detoured round copper that never comes -
    # measured on 0.21.0's second pairs-only run, 0.6 mm north at the Keyboard column and 2.5 mm south at the Mouse
    # column, across Hub-2's Keyboard lane (which then went round it, 1.5 mm longer).  Aux 1's port link keeps its place:
    # it shares its name with its hub link, whose corridor has to stay.
    PORT_FIRST = ('KB_DP', 'MS_DP', 'A2_DP')
    first = [l for l in links if l[0].startswith('SVC')] + [l for l in links if l[0] in PORT_FIRST]
    singles = ([l for l in links if l[0].startswith('H0_KB')] + [
        l for l in links if not l[0].startswith(('SVC', 'H0_', 'H1_KB', 'H1_MS', 'H1_A2', 'H2_KB', 'H2_MS', 'H2_A2'))
        and l[0] not in PORT_FIRST and not ax_hub(l)] + [
        l for l in links if l[0].startswith('H0_UP')])
    # The planned copper (crystal and rail lanes, the TPS2121s' divider taps) goes in before the first pair, so the pairs
    # plan round it: 0.21.0's first run laid it after the singles, and PC3's unplanned pair had already crossed U_L's OV
    # taps ("OV_PC1: rail lane not laid", the same at all three muxes).
    if not seed:
        reserve_xtal_lanes(B, log)
    elif KVM_PLAN and reroute:     # a variant's re-routed nets get their planned copper back
        reserve_xtal_lanes(B, log, only=set(reroute) - set(PLANES))
    for link in first:
        run(link)
    B.unreserve({l[0] for l in first if l[0] in PORT_FIRST + RELEASE_ROUTED} & {nm for nm, *_ in B.tracks})
    for link in singles:
        run(link)
        if link[0] in RELEASE_ROUTED:
            B.unreserve({link[0]} & {nm for nm, *_ in B.tracks})
    import itertools

    def route_usb_group(hub, group):
        """One hub's pairs: every order of its links until an order routes them all."""
        for perm in itertools.permutations(group):
            oks = [run(l) for l in perm]
            if all(oks):
                break
            log.append(f'  hub {hub}: order {[l[0] for l in perm]} failed, ripping its links')
            B.rip({l[0] for l in group})
        else:
            for l in group:
                run(l)

    # The singles are routed, so their leftover reservations can go - and *then* every dense IC's via rows are
    # reserved, before any hub pair is routed (rev 9, a hard rule: a pad that needs a fan-out MUST end up with a stub and
    # a via site; SVC_SEL/U601.77, AT1_BOOT0/U1001.44 and AT1_BOOT0's neighbours were left with a stub because a pair
    # had already taken their band).  A reservation only holds space: the pair still routes, it just weaves round the
    # rows, and route_usb_group() walks its orders until all its links fit.  The hubs' own fan-outs stay after their
    # pairs - the pair lanes there are hand-set and must not be blocked.
    B.clear_reserved()                               # (the planned copper is in already, before the fan-out plans)
    # (each IC once: the 0.21.0 renumbering had left the RP2354B in twice, and its second pass - re-planning pins that
    # already held their reserved escapes - ran for minutes without an end)
    for ref in (() if seed else DENSE_FANOUT_REFS):
        dense_fanout(B, log, ref)                    # seeded: the seed has these fan-outs

    for hub in (() if from_cache else (1, 2, 0)):
        group = [l for l in links if (l[0].startswith(f'H{hub}_') or (hub == 0 and ax_hub(l)))
                 and not l[0].startswith(f'H{hub}_AT')
                 and not l[0].startswith(f'H{hub}_UP')      # H0_UP is routed first, in the singles list above
                 and not (hub == 0 and l[0].startswith('H0_KB'))]   # so is H0_KB, before any Hub-1 lane
        if hub == 0:
            # Hub-0's pairs next, on their hand-planned lanes, with the SPI buses on the AT32s weaving around
            # the rows reserved above.  The order used to be pairs, then fan-outs, then SPI: that is how a pair
            # took the AT32 south band and left SVC_SEL/AT1_BOOT0 without a via site.  A pair's corridor is fixed
            # geometry but it has the whole board to weave in; a pin has one band.  Measured on the RP's east row
            # with the old order: 43 sites; with this one the guarantee pass gives every pin a site (probe: 42 + 7
            # vias, 'no site for []').
            route_usb_group(0, group)
            if seed:                                      # the buses and their plane vias are seeded nets
                B.unreserve({nm for nm, *_ in B.tracks if nm in B.pair_of})
                continue
            # The plane pads in the buses' way get their via *before* the buses: step 3 ("plane vias first") does that
            # for every other pad, but these two buses route here, inside the pair phase, so they used to come first.
            # AT2's bus then wrapped C511.1 (+3V3, the RP's cap at (159.05, 132.12)) on three sides with a via in the
            # fourth - the pad had no via site left in any later pass (rev 9's open defect, then named C501.1).
            for pn in PLANES:
                pad_at = {k: s[0].bbox() for k, s in B.pads[pn]}
                keys = set()
                for n in (1, 2):
                    bb = [s[0].bbox() for x in ('MISO', 'CS', 'SCK', 'MOSI') for _, s in B.pads[f'AT{n}_{x}']]
                    bx0, by0 = min(b[0] for b in bb) - 3.0, min(b[1] for b in bb) - 3.0
                    bx1, by1 = max(b[2] for b in bb) + 3.0, max(b[3] for b in bb) + 3.0
                    keys |= {k for k in plane_open_pads(B, pn)
                             if bx0 <= (pad_at[k][0] + pad_at[k][2]) / 2 <= bx1 and by0 <= (pad_at[k][1] + pad_at[k][3]) / 2 <= by1}
                if keys:
                    plane_fanout(B, pn, log, only=keys)
                    print(next(l for l in reversed(log) if l.startswith(f'{pn} fanout vias')) + ' (before the SPI buses)',
                          flush=True)
            # each AT32 SPI bus: every routing order of its four lines until all four fit (they cross each other)
            for n in (2, 1):
                bus = [f'AT{n}_{s}' for s in ('MISO', 'CS', 'SCK', 'MOSI')]
                for perm in itertools.permutations(bus):
                    if all(not route_net(B, x, W_SIG, log) for x in perm):
                        log.append(f'AT{n} SPI routed in the order {list(perm)}')
                        break
                    B.rip(bus)
                else:
                    log.append(f'AT{n} SPI: no order routes all four lines')
                    route_all(B, bus, log, first=bus)
                print(log[-1], flush=True)
        else:
            route_usb_group(hub, group)
        B.unreserve({nm for nm, *_ in B.tracks if nm in B.pair_of})   # routed pairs keep no corridors
    B.clear_reserved()
    if not seed:
        reserve_xtal_lanes(B, log, late=True)        # rail pieces the pair terminals' reservations held until now
    # Second pass over anything the pair phase could not route.  By here every corridor reservation is released and all
    # the fixed copper is known, so a link that failed early has room that did not exist then - and a USB link is not
    # abandoned while the board still has space for it.  The retry runs before any signal, so the pair still gets the
    # first pick of that space (a signal would otherwise take it).
    for P, N, ta, tb, layers, bcost, wps in links:
        if bcost == 'direct' or len(terminals(B, P)) <= 1 or link_key((P, N, ta, tb)) not in pair_failed:
            # ... and only a link that is *not* routed.  This pass used to re-run every link: route_pair() plans
            # from the terminals again over its own copper, and when the re-plan failed (it has to find a *new* path
            # now that the pairs routed after it have taken the old one) run() removed every piece of that net - so a
            # link that was fine came out of this pass unrouted.  Measured on the rev-9 board (tools/route.log,
            # pairs36/37): H2_MS_DP/DM routed OK at 49.45/50.07 mm with 4 vias and was then wiped by its own retry,
            # 25 of 26 links reported, and that is also why full23 and full24 left *different* nets behind.
            continue
        log.append(f'  pair retry (reservations released): {P}/{N}')
        print(log[-1], flush=True)
        run((P, N, ta, tb, layers, bcost, wps))
        live('USB pairs', P)
    if seed:
        # the new parts' plane pads get their via first, as in a full run ("plane vias first")
        for pn, keys in B.seed_plane_pads.items():
            keys &= set(plane_open_pads(B, pn))
            if keys:
                plane_fanout(B, pn, log, only=keys)
                print(next(l for l in reversed(log) if l.startswith(f'{pn} fanout vias')) + ' (new pads)', flush=True)
        # ... and a +3V3 pad the seed itself left without a via (run 14, 2026-12-10: C608.1, its spot taken by the
        # RP2354B's east-side signals): with the --reroute nets lifted it gets its via before they come back
        lost3 = set(plane_open_pads(B, '+3V3'))
        if lost3:
            plane_fanout(B, '+3V3', log, only=lost3)
            print(next(l for l in reversed(log) if l.startswith('+3V3 fanout vias')) + f' (seed pads {sorted(lost3)})',
                  flush=True)
        rest = sorted(n for n in reroute if n not in PLANES and n not in B.pair_of and len(terminals(B, n)) > 1)
        if rest:
            # crystals first, then the --reroute nets in the order given (they make room for the changed nets, and are
            # the ones with one way to go: 0.16.0's SWD lines to J601), then the nets that end on the RP2354B in its
            # nesting order, then the rest by span
            xtal = [n for n in rest if re.match(r'.*_X(I|O|IN|OUT|O_R)$', n)]
            given = [n for n in extra.split(',') if n in rest and n not in xtal]
            on_rp = [n for n in rest if n not in xtal + given and any(r.startswith('U601.') for r, _ in B.pads[n])]
            route_all(B, rest, log, first=xtal + given + (escape_order(B, on_rp, 'U601') if on_rp else []))
            # The cut nets' leftovers: the new run joins a piece wherever it likes, so the seed's old path beyond that
            # point is a dead end now.  Trim dangling tracks and drop vias that no longer hop between layers (KiCad:
            # via_dangling), in turns, until neither finds anything - each exposes more of the other.  Only the cut
            # nets: the seed's own via tails into the planes (laid after its run's cleanup) look dangling too.
            trimmed, dropped = 0, 0
            for _ in range(20):
                others = [x for x in B.tracks if x[0] not in rest]
                n0 = len(B.tracks)
                cleanup_dangling(B, log)
                lost = [x for x in others if x not in B.tracks]
                if lost:
                    B.tracks += lost
                    B.fixed += [x for x in lost if x not in B.fixed]
                    B.rebuild()
                cut_now = n0 - len(B.tracks)                # the cut nets' tracks this pass trimmed
                trimmed += cut_now
                gone = []
                for x in [x for x in B.tracks if x[1] == 'via' and x[0] in rest]:
                    on_pad = any(s_.dist(np.array([x[2][0]]), np.array([x[2][1]]))[0] <= 0
                                 for _, sh in B.pads[x[0]] for s_ in sh)
                    layers = {int(o[2][5]) for o in B.tracks if o[0] == x[0] and o[1] == 'seg'
                              and _on_item(*x[2], ('seg', o[2]), tol=0.05)}
                    if not on_pad and len(layers) <= 1:
                        gone.append(x)
                if not gone and not cut_now:
                    break
                B.tracks = [x for x in B.tracks if x not in gone]
                B.fixed = [x for x in B.fixed if x not in gone]
                B.rebuild()
                dropped += len(gone)
            log.append(f'  seed: the cut nets\' leftovers trimmed: {trimmed} track(s), {dropped} via(s)')
        left = sorted(n for n in B.pads if n not in PLANES and len(terminals(B, n)) > 1)
        if LIVE is not None:
            LIVE.unrouted = list(left)
        log.append(f'unrouted: {len(left)} nets {left}')
        print(log[-1], flush=True)
        if left:
            raise SystemExit(f'--seed: {len(left)} net(s) unrouted, board not written (the live view shows why)')
        live('writing board', '', force=True)
        write_board(B)
        log.append(f'done: {sum(t[1] == "seg" for t in B.tracks)} segments, {sum(t[1] == "via" for t in B.tracks)} vias, '
                   f'{time.time() - t0:.0f}s')
        live('done', '', force=True)
        print('\n'.join(l for l in log if l.startswith(('  ', 'seed', 'unrouted', 'done'))))
        with open(os.path.join(HERE, 'tools', 'route.log'), 'w') as f:
            f.write('\n'.join(log) + '\n')
        return
    if cache and not os.path.exists(cache):
        import pickle
        pickle.dump((B.tracks, B.fixed, B.escape, B.escape_on), open(cache, 'wb'))
    if '--nets' in sys.argv:                          # debugging: route only these nets, no planes
        only = sys.argv[sys.argv.index('--nets') + 1].split(',')
        if os.environ.get('ROUTE_NETS_PLANES'):       # debugging: with the plane fan-out already placed
            for pn in ('GND', '+3V3'):
                plane_fanout(B, pn, log, only=set(plane_open_pads(B, pn)))
            perimeter_fanout(B, log)
            B.release_escape(list(PLANES))
        if os.environ.get('ROUTE_NETS_BEFORE'):       # debugging: plus these nets, in the full run's order
            pre = os.environ['ROUTE_NETS_BEFORE'].split(',')
            route_all(B, pre, log, first=[n for n in POWER if n in pre])
        route_all(B, only, log, first=[n for n in POWER if n in only])
        write_board(B, zones=False)
        print('\n'.join(l for l in log if l.startswith('  ')))
        return
    if '--pairs-only' in sys.argv:
        if os.environ.get('ROUTE_DEBUG_DUMP'):
            import pickle
            pickle.dump((B.tracks, B.escape_items(), FAN_DEBUG), open(os.environ['ROUTE_DEBUG_DUMP'], 'wb'))
        write_board(B, zones=False)
        # The verdict, in this mode too: --pairs-only used to return before the USB phase's summary, so a run that
        # failed a link looked like a run that had simply stopped - the per-link status had to be scraped back out of
        # the log.  Same numbers as the full run's STOP_IF_USB_FAILS report below.  The per-link "pair ..." lines are
        # printed straight to stdout (not collected in log), so the failures come from pair_failed, which run() fills.
        _bad = sorted(f'{p}/{n}' for p, n in pair_failed.values())
        _n = len([l for l in links if l[5] != 'direct']) if links else 0
        print(f'USB pair phase: {_n - len(_bad)} of {_n} link(s) routed, {len(_bad)} failed', flush=True)
        for _b in _bad:
            print(f'  failed: {_b}', flush=True)
        if usb_singles:
            print('  USB nets with no pair link: ' + ', '.join(usb_singles), flush=True)
        print('\n'.join(log))
        return
    if STOP_IF_USB_FAILS and (pair_failed or usb_singles):
        # The USB phase is the part that has to be right.  A link that could not be routed as a pair means the board is
        # missing a USB connection, and routing the rest of it (minutes) cannot change that - it only hides the hole in
        # a "complete" board whose USB copper was clipped by rip-up.  Stop here, name the links, fix their routing.
        print(f'USB phase FAILED: {len(pair_failed)} link(s) unrouted as pairs, {len(usb_singles)} USB net(s) with no '
              f'pair link - stopping before the signal phase (STOP_IF_USB_FAILS, tools/route.py):', flush=True)
        for _p, _n in sorted(pair_failed.values()):
            print(f'  link {_p}/{_n}', flush=True)
        for _n in usb_singles:
            print(f'  USB net {_n}: no pair link and not in USB_SINGLE_OK', flush=True)
        raise SystemExit(3)
    if IN2_SIGNALS:
        B.keep_in2_under_pairs()
    # 3. plane vias first: every GND / +3V3 pad gets its via before the signals can wall it in
    live('plane vias', '', force=True)
    open_pads = {pn: plane_fanout(B, pn, log, only=set(plane_open_pads(B, pn))) for pn in ('GND', '+3V3')}
    keep_plane_vias(B, log)
    open_5v = perimeter_fanout(B, log)     # 5 V band: stub to the nearest legal band via (edge pads only)
    B.release_escape(list(PLANES))
    live('signals', force=True)
    print('\n'.join(l for l in log if l.startswith(('GND', '+3V3', '+5V'))), flush=True)
    # 4. power and signals
    names = [n for n in B.pads if n not in PLANES and n not in B.pair_of and len(terminals(B, n)) > 1]
    # every signal net, also those complete before this phase (the SPI buses, the planned lanes): a later rip-up can take
    # them apart, and the retry rounds, the last resort and the final count must see that (0.21.0 run 6: the In2 repair
    # ripped AT2_CS and the board went out with it missing while the log said 1 unrouted)
    watch = names + [n for n in B.pads if n not in PLANES and n not in B.pair_of and n not in names]
    # order: full-speed USB and SPI first, then crystals, then short local nets, then every net on the densest chip
    # (the RP2354B), then USB-C pad-row signals (so wide power tracks cannot seal a connector's pad row), power, the
    # other MCU control lines, then the rest by length
    groups = [r'(H0_UP_D[PM]|SVC_D[PM]|RP_D[PM]|RP_USB_D[PM]_PIN)$',
              r'AT[12]_(MISO|MOSI|SCK|CS)$',
              r'.*_X(I|O|IN|OUT|O_R)$',
              r'CC[12]_PC[1-4]$']
    on_rp = lambda n: any(r.startswith('U601.') for r, _ in B.pads[n])
    first = []
    for g in groups[:3]:
        first += [n for n in names if re.match(g, n) and n not in first and not (g == groups[2] and on_rp(n))]
    # then short local nets (a strap, a filter cap: pads within 6 mm), so the long nets that pass by go round them
    # instead of walling them in
    def span(n):
        bb = [s[0].bbox() for _, s in B.pads[n]]
        return max(b[2] for b in bb) - min(b[0] for b in bb) + max(b[3] for b in bb) - min(b[1] for b in bb)
    first += sorted((n for n in names if n not in first and n not in POWER and span(n) < 6.0), key=span)
    # the one unrouted net (RP_CC2, U601.42 -> R512), routed with the short ones, before the power nets and the densest
    # chip - the box's own before_power mechanism: the fat +5 V / VBUS copper laid first walled in the nets that run
    # its corridors (the same class of failure as CC2 in the box's power court)
    first += sorted((n for n in names if n not in first and n not in POWER and re.match(r'RP_CC2', n)), key=span)
    # then the densest chip: every other net on the RP2354B (64 pins at 0.4 mm, its crystal included) in nesting order,
    # before power and the rest crowd it
    # (the Bluetooth module's two UART lines excepted: slow lines, they route last, from the via sites the fan-out plan
    # holds for them.  Routed with the RP2354B's nets they took the crystal's corridor, and routed before power they
    # took the In2.Cu crossing of the OTHER port's pairs that +5 V needs: +5 V unrouted in three runs of 0.16.0.)
    esp = [n for n in names if n.startswith('ESP_')]
    # the SWD connector's lines (and RUN) next: the board's programming interface, with one short way each to J601;
    # 0.16.0 with the Bluetooth module's UART on pins 36/37 left RP_RUN walled in when OT_EN went first
    swd = [n for n in names if n not in first and n in ('RP_SWCLK', 'RP_SWDIO', 'RP_RUN')]
    first += escape_order(B, swd, 'U601') if swd else []
    first += escape_order(B, [n for n in names if n not in first and on_rp(n) and n not in esp], 'U601')
    first += [n for n in names if re.match(groups[3], n) and n not in first]
    # USB, SPI (routed already), crystals - and the USB data lines themselves: the pairs route in the pair phase,
    # before any signal, and no signal may rip them up or run along the front of their escape (they are not in
    # ``names``, so they are never ripped; listing them makes it explicit and keeps ``hard`` true around their pads)
    protect = [n for n in B.pads if any(re.match(g, n) for g in groups[:3])] + sorted(B.pair_of)
    # the status LED chain along the front edge before power: its data line runs the length of the edge between the
    # LED pads, where a wide +5 V rail used to sit first and cut it off. Routing the chain first plus the edge keep
    # in NetRouter (a strong per-step cost) keeps the +5 V off that strip; the +5 V may still rip a link locally to
    # reach an LED's own +5 V pad, and the retry round re-routes the link afterwards.
    first += [n for n in names if re.match(r'LED_(BUF|DATA|D[0-5])$', n) and n not in first]
    first += [n for n in POWER_ORDER + list(POWER) if n in names and n not in first]
    first += [n for n in names if re.match(r'(AT[12]_(IRQ|NRST|BOOT0)|HUB\d_(RST|VBUS)|(KB|MS|OT)_(SEL[01]|EN|FLT)|'
                                           r'LED_DATA|KEY|RP_RUN)$', n) and n not in first]
    # the rest by span, as route_all() orders them, then the Bluetooth module's lines
    def span_all(n):
        xs = [s[0].bbox()[0] for _, s in B.pads[n]]
        ys = [s[0].bbox()[1] for _, s in B.pads[n]]
        return (max(xs) - min(xs)) + (max(ys) - min(ys))
    first += sorted((n for n in names if n not in first and n not in esp), key=span_all) + [n for n in esp if n not in first]
    route_all(B, names, log, first=first, protect=protect)
    for rnd in range(2):          # nets left partly unrouted: the board around them has changed since, try again
        left = [n for n in watch if len(terminals(B, n)) > 1]
        if not left:
            break
        log.append(f'retry round {rnd + 1}: {len(left)} nets {left}')
        print(log[-1], flush=True)
        B.rip(left)
        route_all(B, left, log, first=[n for n in first if n in left], protect=protect)
    # 5. plane pads still without a via (or whose fan-out was lifted for a signal): new via, else rip the signals
    live('plane repair', '', force=True)
    for pn in ('GND', '+3V3'):
        lost = plane_open_pads(B, pn)
        if lost:
            log.append(f'{pn}: {len(lost)} pads lost their via')
            open_pads[pn] = plane_fanout(B, pn, log, only=set(lost))
        if open_pads[pn]:
            plane_fix(B, pn, open_pads[pn], log)
    # the 5 V band: re-stub the pads that could not reach a band via (the band is narrow, this is the honest ceiling)
    if PERIMETER_5V and open_5v:
        perimeter_fanout(B, log, only=set(open_5v))
    left = [n for n in watch if len(terminals(B, n)) > 1]
    if left:
        # last resort: try them again with a full-board window and no search heuristic, so a roundabout route is
        # found rather than given up on.  Undone if its rip-ups leave more nets open than it started with.
        global DESPERATE
        DESPERATE = True
        log.append(f'last resort: {len(left)} nets, full-board window, no heuristic: {left}')
        print(log[-1], flush=True)
        before, snap = open_nets(B, watch), B.snapshot()
        B.rip(left)
        route_all(B, left, log, first=left, protect=protect)
        DESPERATE = False
        after = open_nets(B, watch)
        if len(after) > len(before):
            B.restore(snap)
            log.append(f'  last resort undone: {len(after)} open nets against {len(before)}')
            print(log[-1], flush=True)
    # after the last resort: its full-board detours use In2 too, and cut the plane the repair had just mended (run 6)
    if IN2_SIGNALS:
        live('In2 repair', '', force=True)
        in2_move_vias(B, log)          # first the cheap fix: the cut-off via moves, no signal is touched
        in2_repair(B, log, watch, protect=protect)
        in2_move_vias(B, log)
    cleanup_dangling(B, log)
    cleanup_dangling_vias(B, log)
    merge_close_vias(B, log)
    left = [n for n in watch if len(terminals(B, n)) > 1]
    # A pair that did not route is exactly as unrouted as a signal, but ``names`` deliberately holds no pair nets -
    # the signal stage must not route them as singles behind the pair machinery.  So the count is measured over *all*
    # nets: without this, a whole USB link could be missing from the board and the summary (and the live view's
    # Unrouted panel) would still say "0 unrouted" and hide it.
    left = sorted(set(left) | {n for n in B.pair_of if len(terminals(B, n)) > 1})
    # ... and a plane pad whose copper reaches no via is as unconnected as a signal: run 14 (2026-12-10) ended with
    # "+3V3 C608.1: spot still blocked after rip-up" in the plane repair and "unrouted: 0" here, and the DRC found it.
    # +3V3 only: a GND pad also reaches GND through the outer layers' pours (the USB-C receptacles' GND pins have no
    # via of their own and would be counted)
    plane_left = [f'+3V3 {ref}' for ref in plane_open_pads(B, '+3V3')]
    left = sorted(set(left) | set(plane_left))
    if LIVE is not None:
        LIVE.unrouted = list(left)
    log.append(f'unrouted: {len(left)} nets {left}')
    print(log[-1], flush=True)
    # the last routing step, as in main_box: every pair's intra-pair skew, bumps beside each mismatch, before the
    # stitching vias fill in round them.  Until 2026-12-10 the main board got it only from a separate --tune-skew run,
    # and a full run ended with H0_KB / H0_MS at 1.5 mm, over PAIR_SKEW_MAX (check_usb_si.py)
    live('skew tuning', '', force=True)
    skew_tune(B, log)
    print('\n'.join(l for l in log if l.startswith(('skew', '  skew'))), flush=True)
    if WATCH_NETS:
        watch_copper(B, "before stitching")
    stitching(B, log)
    cut = in2_islands(B, log) if IN2_SIGNALS else []
    if cut:
        # the In2 repair could not join them: as unconnected as an unrouted net (run 16, 2026-12-10: "unrouted: 0" above,
        # a +3V3 via in the RP2354B's fan-out off the plane, DRC unconnected), so the summary line says so
        if LIVE is not None:
            LIVE.unrouted = list(left) + [f'+3V3 In2 island ({x:.2f}, {y:.2f})' for x, y, *_ in cut]
        log.append(f'unrouted: +3V3 plane, {len(cut)} connection(s) off the main region (In2.Cu islands, listed above)')
        print(log[-1], flush=True)
    live('writing board', '', force=True)
    write_board(B)
    segs = sum(1 for t in B.tracks if t[1] == 'seg')
    vias = sum(1 for t in B.tracks if t[1] == 'via')
    log.append(f'done: {segs} segments, {vias} vias, {time.time() - t0:.0f}s')
    live('done', '', force=True)
    print('\n'.join(l for l in log if l.startswith(('  ', 'GND', '+3V3', 'exposed', 'stitch', 'dangling', 'In2', 'unrouted',
                                                    'done'))))
    with open(os.path.join(HERE, 'tools', 'route.log'), 'w') as f:
        f.write('\n'.join(log) + '\n')

# ── a switch box (--board NAME, 2026-12-01): its lanes as 100 ohm pairs, then GND, power and every other net ──────────
def box_links(B, hs):
    """The board's lane links, read off its netlist: every high-speed P/N net pair (``hs``, the board's HS_NETS) from the
    pad pair at one end to the pad pair at the other.  Both lines on one part make a 'pads' terminal, one line on each
    of two parts (a lane's two coupling caps) a 'padpair' terminal."""
    links = []
    # SPEC['lane_skip']: pads a lane starts beyond (2026-12-03, the boxes' video ESD: the receptacle's pads and the ESD's
    # near row carry the line's fixed stub, SPEC['lane_stubs'], and the link starts at the ESD's far row)
    skip = set(SPEC.get('lane_skip', ()))
    for p in sorted(n for n in B.pads if re.match(hs, n) and n.endswith('_P')):
        n = p[:-2] + '_N'
        if n not in B.pads:
            continue
        pp = [k.split('.') for k, _ in B.pads[p] if k not in skip]
        pn = [k.split('.') for k, _ in B.pads[n] if k not in skip]
        if len(pp) != 2 or len(pn) != 2:
            raise SystemExit(f'{p}/{n}: a lane net must join exactly two pads ({pp} / {pn})')
        refs_n = {r for r, _ in pn}
        common = [r for r, _ in pp if r in refs_n]
        terms = [('pads', r, next(k for rr, k in pp if rr == r), next(k for rr, k in pn if rr == r)) for r in common]
        rest_p = [(r, k) for r, k in pp if r not in common]
        rest_n = [(r, k) for r, k in pn if r not in common]
        # the rest pairs up by proximity: one line on each of two parts at an end (coupling caps, and since 2026-12-03
        # the video ESD, where a lane's P and N can sit on neighbouring packages) - both ends can be such a pair
        def at(r, k):
            q = B.padobj[f'{r}.{k}'][0][0].GetPosition()
            return MM(q.x), MM(q.y)
        rest_n = list(rest_n)
        for r, k in rest_p:
            if not rest_n:
                break
            m = min(rest_n, key=lambda rn: math.dist(at(r, k), at(*rn)))
            rest_n.remove(m)
            terms.append(('padpair', r, k, m[0], m[1]))
        # Which end a link is routed from must not depend on the board file: KiCad saves the footprints in UUID order,
        # and gen_pcb gives every footprint a new UUID, so each regeneration shuffled the pads' order here and with it
        # the lanes' direction (2026-12-02: Type A's PORT_C routed U502 -> J403 in the passing runs, J403 -> U502 after
        # a regeneration, and failed in all 24 orders).  SPEC['lane_from'] names each group's start part; without an
        # entry, the alphabetically first part starts.
        frm = SPEC.get('lane_from', {}).get(re.sub(SPEC['lane_re'], '_', p)[:-2])
        frm = set(frm) if isinstance(frm, (tuple, list, set, frozenset)) else {frm}     # one part or several
        terms = sorted(terms[:2], key=lambda t: (t[1] not in frm, t[1], t[2]))
        links.append((p, n, terms[0], terms[1]))
    return links


def lane_lengths(B, name):
    """A line's length (mm) and its via count: the signal's path (_line_path - for a USB-C port's D+ / D-, from the far
    end to the farther of its A / B pins, not both pins' stubs added up); the sum of all its copper where that is no
    tree."""
    path = _line_path(B, name)
    total = (_cum(path)[1] if path is not None else
             sum(math.hypot(d[2] - d[0], d[3] - d[1]) for nm, k, d in B.tracks if nm == name and k == 'seg'))
    return total, sum(1 for nm, k, _ in B.tracks if nm == name and k == 'via')


def lane_report(B, log):
    """Per link group (the same segment of every lane): each pair's P / N length, its skew and vias, and the spread of
    the lanes; per path from an input to the output: the lanes' total length and its spread (SPEC['paths'])."""
    groups = collections.OrderedDict()
    for p, n in sorted({v for v in B.pair_of.values()}):
        groups.setdefault(re.sub(SPEC['lane_re'], '_', p)[:-2], []).append((p, n))     # COM_ML0_P -> COM
    worst = {'skew': 0.0, 'spread': 0.0, 'path': 0.0}
    log.append('lane lengths (mm): P / N, skew, vias; spread = longest - shortest lane (pair mean)')
    for g, prs in groups.items():
        means = []
        row = []
        for p, n in prs:
            (lp, vp), (ln, vn) = lane_lengths(B, p), lane_lengths(B, n)
            if not lp or not ln:
                row.append(f'{p[:-2]} unrouted')
                continue
            means.append((lp + ln) / 2)
            worst['skew'] = max(worst['skew'], abs(lp - ln))
            row.append(f'{p[len(g) + 1:-2]}: {lp:.2f}/{ln:.2f} skew {abs(lp - ln):.2f} v{vp}')
        sp = max(means) - min(means) if means else 0.0
        worst['spread'] = max(worst['spread'], sp)
        log.append(f'  {g:12} spread {sp:5.2f}  ' + '  '.join(row))
    for name, segs in SPEC.get('paths', {}).items():
        tot = []
        for lane in SPEC['lanes']:
            ps = [SPEC['lane_fmt'].format(seg=sg, lane=lane, leg=leg) for sg in segs for leg in 'PN']
            lens = [lane_lengths(B, q)[0] for q in ps]
            tot.append(sum(lens) / 2)
        sp = max(tot) - min(tot)
        worst['path'] = max(worst['path'], sp)
        log.append(f'  path {name:8} ' + '  '.join(f'{l}: {t:.2f}' for l, t in zip(SPEC['lanes'], tot)) +
                   f'   spread {sp:.2f}')
    log.append(f'lanes: worst skew {worst["skew"]:.2f} mm, worst group spread {worst["spread"]:.2f} mm, '
               f'worst path spread {worst["path"]:.2f} mm')
    return worst


def return_vias(B, log, reach=(0.8, 1.0, 1.2)):
    """A GND via beside every lane via (the layer change's return path: the lane's reference moves from In1.Cu to
    In2.Cu and its return current crosses at the nearest GND via), on the outer side of the pair, as close as fits.
    USB pairs are skipped: the DP/HDMI lanes need the return path for their In1->In2 layer change, and a via beside a
    USB pair's layer change would cost the pair its room (it runs between the AT32's pins and the ESD, with no room
    beside the vias to put one).  They stand alone, joined by the planes only, so cleanup_dangling_vias keeps them
    (B.return_vias): until 2026-12-09 it dropped every one - Type A's 16 reversal vias had no GND via within 1.7 mm."""
    n_add, miss = 0, 0
    B.return_vias = getattr(B, 'return_vias', set())
    vias = [(nm, d) for nm, k, d in B.tracks if k == 'via' and nm in B.pair_of
            and re.match(SPEC['HS_NETS'], nm)]
    for nm, (x, y) in vias:
        mate = [d for m, k, d in B.tracks if k == 'via' and m in B.pair_of[nm] and m != nm]
        mx, my = min(mate, key=lambda d: math.hypot(d[0] - x, d[1] - y)) if mate else (x, y)
        away = unit((x - mx, y - my)) if mate else (1.0, 0.0)
        done = False
        for r in reach:
            for a in (0, 30, -30, 60, -60, 90, -90, 120, -120):
                c, s_ = math.cos(math.radians(a)), math.sin(math.radians(a))
                dx, dy = away[0] * c - away[1] * s_, away[0] * s_ + away[1] * c
                gx, gy = round((x + dx * r) / G) * G, round((y + dy * r) / G) * G
                if legal_via(B, gx, gy, 'GND'):
                    B.add_track('GND', 'via', (gx, gy), fixed=True)
                    B.return_vias.add(('GND', 'via', (gx, gy)))
                    n_add += 1
                    done = True
                    break
            if done:
                break
        miss += not done
    log.append(f'lane return vias: {n_add} GND vias beside {len(vias)} lane vias ({miss} without one)')


# ── intra-pair skew tuning (2026-12-02): bumps on the short line, right beside what made it short ─────────────────────
# A pair's two lines differ in length only where they do not run side by side in step: at a corner (the inner line is
# 2*PAIR_O*tan(phi/2) shorter) and at a breakout (one pin's stub longer than the other's).  The redrivers' layout guides
# ask for less than 5 mil (0.127 mm) of intra-pair skew, and TI's (TDP142 11.1, rule 5) adds "length matching should be
# near the location of mismatch": a bump at the far end would leave P and N out of phase over the whole run in between.
# So the last routing step finds, per pair, where along the short line the long one gained (the running mismatch below)
# and puts the short line's bumps on the nearest straight, coupled stretch next to that spot: trapezoids with 45-degree
# ramps, away from the mate, at most SKEW_BUMP_H_MAX high (twice the pair gap), a flat top of at least three line
# widths.  Each bump adds 2*h*(sqrt(2) - 1) mm.  Every bump is checked against all foreign copper (the router's own
# strict test), the pair's own copper and vias, the board edge, and the inner-layer reference under it.
SKEW_TUNE_MIN = 0.05            # mm: a pair with less skew is left as it is
SKEW_TUNE_REACH = (2.0, 6.0, 1e9)   # mm from the mismatch: the nearest band that has room wins, fewer bumps first
SKEW_TUNE_MAX_BUMPS = 6
SKEW_BUMP_GAIN = 2.0 * (math.sqrt(2.0) - 1.0)    # mm of length per mm of bump height


def _line_path(B, net):
    """One line's copper as an ordered path [(item, a, b, layer)], each segment turned to run along the path; vias join
    the segment ends at them on any layer.  Copper that branches without a loop (a tree: a USB-C port's D+ joining its
    A and B pins) gives its longest leaf-to-leaf path, the signal's way from the far end to the farther pin.  None for
    a loop, a piece apart or a T-junction (an end on another segment's middle)."""
    segs = [t for t in B.tracks if t[0] == net and t[1] == 'seg'
            and math.hypot(t[2][2] - t[2][0], t[2][3] - t[2][1]) > 1e-4]
    vias = [t[2] for t in B.tracks if t[0] == net and t[1] == 'via']
    if not segs:
        return None
    ends = [(float(t[2][2 * e]), float(t[2][2 * e + 1]), int(t[2][5])) for t in segs for e in (0, 1)]
    parent = list(range(len(ends)))

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a
    for a in range(len(ends)):
        for b in range(a + 1, len(ends)):
            if ends[a][2] == ends[b][2] and abs(ends[a][0] - ends[b][0]) < 0.003 and abs(ends[a][1] - ends[b][1]) < 0.003:
                parent[find(a)] = find(b)
    # an end on the via (its centre, or a grid step off it: drop_unused_planned) - not anywhere within its radius:
    # a staggered pair row has the arriving line's corner 0.285 mm from the via it then turns into, and joining that
    # corner to the via closed a loop (2026-12-02, USB_A_DP at U301)
    for vx, vy in vias:
        at = [k for k, e in enumerate(ends) if math.hypot(e[0] - vx, e[1] - vy) <= 1.5 * G]
        for k in at[1:]:
            parent[find(at[0])] = find(k)
    adj = collections.defaultdict(list)
    for i in range(len(segs)):
        ca, cb = find(2 * i), find(2 * i + 1)
        if ca == cb:
            return None
        adj[ca].append((i, 0))
        adj[cb].append((i, 1))
    if len(segs) != len(adj) - 1:                     # a tree has one node more than it has edges (else a loop/pieces)
        return None
    seglen = [math.hypot(t[2][2] - t[2][0], t[2][3] - t[2][1]) for t in segs]

    def farthest(c0):
        """Weighted distances from c0 over the tree: (farthest node, {node: (dist, (seg, end) it came in by)})."""
        dist, stack = {c0: (0.0, None)}, [c0]
        while stack:
            c = stack.pop()
            for i, e in adj[c]:
                o = find(2 * i + 1 - e)
                if o not in dist:
                    dist[o] = (dist[c][0] + seglen[i], (i, e))
                    stack.append(o)
        return max(dist, key=lambda k: dist[k][0]), dist
    tips = [c for c, v in adj.items() if len(v) == 1]
    if len(tips) < 2:
        return None
    a_end, _ = farthest(tips[0])
    b_end, dist = farthest(a_end)
    if len(dist) != len(adj):
        return None
    path, c = [], b_end                               # walk back from b_end to a_end, then turn the list round
    while c != a_end:
        i, e = dist[c][1]                             # seg i entered c by its end 1 - e from its end e
        d = segs[i][2]
        a, b = (float(d[0]), float(d[1])), (float(d[2]), float(d[3]))
        path.append((segs[i], a, b, int(d[5])) if e == 0 else (segs[i], b, a, int(d[5])))
        c = find(2 * i + e)
    path.reverse()
    return path


def _cum(path):
    out, s = [], 0.0
    for _, a, b, _ in path:
        out.append(s)
        s += math.hypot(b[0] - a[0], b[1] - a[1])
    return out, s


def _nearest_on(q, L, path, cum):
    """The nearest point of a path's layer-L segments to q: (distance, arc length there, the point)."""
    best = (math.inf, 0.0, None)
    for k, (_, a, b, Lk) in enumerate(path):
        if Lk != L:
            continue
        dx, dy = b[0] - a[0], b[1] - a[1]
        l2 = dx * dx + dy * dy
        t = max(0.0, min(1.0, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2))
        px, py = a[0] + t * dx, a[1] + t * dy
        d = math.hypot(q[0] - px, q[1] - py)
        if d < best[0]:
            best = (d, cum[k] + t * math.sqrt(l2), (px, py))
    return best


def _coupled(d):
    return abs(d - 2.0 * PAIR_O) <= 0.04


def _skew_sources(S, cumS, lenS, Lg, cumL, lenL):
    """Where along the short line S the long line Lg gained its length.  The running mismatch m(s) is the long line's
    length up to the point beside S's point at s, minus s, sampled every grid step where Lg runs 2*PAIR_O beside S on
    the same layer; straight in step it stays constant, and every corner or breakout moves it.  Returns the jumps,
    merged within 1 mm (one corner's two mitres, one breakout), as [(s_first, s_last, amount)] - the breakouts as jumps
    at the first and the last coupled sample."""
    samples = []
    for k, (_, a, b, L) in enumerate(S):
        ln = math.hypot(b[0] - a[0], b[1] - a[1])
        n = max(1, int(ln / G))
        for i in range(0 if k == 0 else 1, n + 1):
            q = (a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n)
            s = cumS[k] + ln * i / n
            d, sl, _ = _nearest_on(q, L, Lg, cumL)
            if _coupled(d):
                samples.append((s, sl - s))
    if not samples:
        return []
    jumps = [(samples[0][0], samples[0][1])]
    for (s0, m0), (s1, m1) in zip(samples, samples[1:]):
        if abs(m1 - m0) > 0.002:
            jumps.append((s1, m1 - m0))
    jumps.append((samples[-1][0], (lenL - lenS) - samples[-1][1]))
    out = []
    for s, dm in jumps:
        if out and s - out[-1][1] <= 1.0:
            out[-1] = (out[-1][0], s, out[-1][2] + dm)
        else:
            out.append((s, s, dm))
    return out


def _bump_items(a, u, o, t0, h, k, top, gap, w, L):
    """k trapezoid bumps (45-degree ramps, height h towards o, a flat top) starting t0 along u from a: the polyline's
    corner points and the displaced segments [(seg data, is_top)]."""
    pts, disp, t = [], [], t0
    for _ in range(k):
        p0 = (a[0] + u[0] * t, a[1] + u[1] * t)
        p1 = (p0[0] + (u[0] + o[0]) * h, p0[1] + (u[1] + o[1]) * h)
        p2 = (p1[0] + u[0] * top, p1[1] + u[1] * top)
        p3 = (p2[0] + (u[0] - o[0]) * h, p2[1] + (u[1] - o[1]) * h)
        pts += [p0, p1, p2, p3]
        for (x0, y0), (x1, y1), is_top in ((p0, p1, False), (p1, p2, True), (p2, p3, False)):
            disp.append(((x0, y0, x1, y1, w, L), is_top))
        t += 2 * h + top + gap
    return pts, disp


def skew_tune(B, log, pairs=None):
    """The last routing step: every pair whose two lines differ by more than SKEW_TUNE_MIN gets bumps on its short line,
    as close to each mismatch as there is room (see above).  Logs one line per pair it touched, and a summary."""
    h_max = 2.0 * PAIR_S
    top = max(3.0 * PAIR_W, 0.3)
    gap = top
    ref_of = {0: 3, 1: 2}
    tuned, left, skipped = [], [], []
    for P, N in sorted(pairs or {v for v in B.pair_of.values()}):
        pp, pn = _line_path(B, P), _line_path(B, N)
        if pp is None or pn is None:
            skipped.append(P[:-2])
            continue
        cP, lP = _cum(pp)
        cN, lN = _cum(pn)
        before = lP - lN
        if abs(before) <= SKEW_TUNE_MIN:
            continue
        (Sn, S, cS, lS), (Ln, Lg, cL, lL) = (((N, pn, cN, lN), (P, pp, cP, lP)) if before > 0 else
                                             ((P, pp, cP, lP), (N, pn, cN, lN)))
        # both lines from the same end
        if (math.dist(S[0][1], Lg[-1][2]) + math.dist(S[-1][2], Lg[0][1]) <
                math.dist(S[0][1], Lg[0][1]) + math.dist(S[-1][2], Lg[-1][2])):
            Lg = [(it, b, a, L) for it, a, b, L in reversed(Lg)]
            cL, lL = _cum(Lg)
        sources = sorted((x for x in _skew_sources(S, cS, lS, Lg, cL, lL) if x[2] > 0.0), key=lambda x: -x[2])
        fd = B.foreign(Sn)
        own_segs = [t[2] for t in B.tracks if t[0] in (P, N) and t[1] == 'seg']
        own_vias = [t[2] for t in B.tracks if t[0] in (P, N) and t[1] == 'via']
        inner = {}
        for L in (0, 1):
            R = ref_of[L]
            inner[L] = ([t[2] for t in B.tracks if t[1] == 'seg' and int(t[2][5]) == R]
                        if R < NL and R in INNER_LAYERS else [])
        rem = abs(before)
        plan = []                                     # (path index, t0 along it, h, k, o, source)
        used = collections.defaultdict(list)          # path index -> the (start, end) of its bump groups so far
        accepted = []                                 # displaced segments of bumps already planned on this line

        def site_ok(idx, t0, h, k):
            """The bumps fit here: returns (o, displaced segments) or None."""
            it, a, b, L = S[idx]
            ln = math.hypot(b[0] - a[0], b[1] - a[1])
            span = k * (2 * h + top) + (k - 1) * gap
            margin = PAIR_W + PAIR_S + h
            if t0 < margin or t0 + span > ln - margin:
                return None
            u = ((b[0] - a[0]) / ln, (b[1] - a[1]) / ln)
            side = 0
            for q_t in np.arange(t0 - 0.1, t0 + span + 0.1 + 1e-9, G):
                q = (a[0] + u[0] * q_t, a[1] + u[1] * q_t)
                d, _, pt = _nearest_on(q, L, Lg, cL)
                if not _coupled(d):
                    return None
                sd = 1 if u[0] * (pt[1] - q[1]) - u[1] * (pt[0] - q[0]) > 0 else -1
                if side and sd != side:
                    return None
                side = sd
            o = (u[1], -u[0]) if side > 0 else (-u[1], u[0])      # away from the mate
            w = float(it[2][4])
            _, disp = _bump_items(a, u, o, t0, h, k, top, gap, w, L)
            if not items_legal(B, Sn, [(Sn, 'seg', d) for d, _ in disp], strict=True, fd=fd, lane=True):
                return None
            need = w + PAIR_S - EPS
            neighbours = {S[j][0][2] for j in (idx - 1, idx + 1) if 0 <= j < len(S)}
            for d, is_top in disp:
                p, q = (d[0], d[1]), (d[2], d[3])
                for x, y in ((d[0], d[1]), (d[2], d[3]), ((d[0] + d[2]) / 2, (d[1] + d[3]) / 2)):
                    if B.edge[gi(y, Y0), gi(x, X0)] < EDGE_CLR + w / 2:
                        return None
                for e in own_segs:
                    if e == it[2] or int(e[5]) != L or (e in neighbours and not is_top):
                        continue
                    if seg_seg_dist(p, q, (e[0], e[1]), (e[2], e[3])) < need:
                        return None
                for e in accepted:
                    if int(e[5]) == L and seg_seg_dist(p, q, (e[0], e[1]), (e[2], e[3])) < need:
                        return None
                for vx, vy in own_vias:
                    if seg_seg_dist(p, q, (vx, vy), (vx, vy)) < VIA_D / 2 + w / 2 + CLR - EPS:
                        return None
                for e in inner[L]:
                    if seg_seg_dist(p, q, (e[0], e[1]), (e[2], e[3])) < IN2_REF_KEEP:
                        return None
            return o, disp

        def place(s_first, s_last, amount):
            """Bumps worth up to ``amount`` mm on the nearest straight stretch beside [s_first, s_last] that takes any:
            as many as fit there (fewest for the amount first, then fewer and full height).  Returns the plan entry
            and the mm it puts back, or None."""
            k_need = min(SKEW_TUNE_MAX_BUMPS, max(1, math.ceil(amount / (SKEW_BUMP_GAIN * h_max) - 1e-9)))
            span1 = 2 * h_max + top                       # one full bump: the shortest stretch worth looking at
            lo = 0.0
            for hi in SKEW_TUNE_REACH:
                cands = []
                for idx in range(len(S)):
                    _, a, b, _ = S[idx]
                    for t in np.arange(0.0, math.hypot(b[0] - a[0], b[1] - a[1]) - span1 + 1e-9, G):
                        s = cS[idx] + t
                        # downstream: from the mismatch's end to the bumps' start; upstream: from the bumps' end to
                        # the mismatch's start
                        dist = s - s_last if s >= s_last else max(0.0, s_first - (s + span1))
                        if lo <= dist < hi:
                            cands.append((dist, idx, float(t)))
                for dist, idx, t in sorted(cands):
                    for k in range(k_need, 0, -1):
                        part = min(amount, k * SKEW_BUMP_GAIN * h_max)
                        h = part / (SKEW_BUMP_GAIN * k)
                        span = k * (2 * h + top) + (k - 1) * gap
                        # a stretch can take several groups (two corners' bumps on one diagonal), a gap apart
                        if any(t < e + gap and t + span > st - gap for st, e in used[idx]):
                            continue
                        got = site_ok(idx, t, h, k)
                        if got:
                            return idx, t, h, k, got, dist, part
                lo = hi
            return None

        chunk_max = SKEW_TUNE_MAX_BUMPS * SKEW_BUMP_GAIN * h_max     # the most one straight stretch's bumps give
        for s_first, s_last, dm in sources:
            amount = min(dm, rem)
            # a source worth more than one stretch can take (a USB-C breakout's 2.4 mm) is put back in chunks, each on
            # the nearest stretch still free
            while amount >= 0.02 and rem > 0.005:
                got = place(s_first, s_last, min(amount, chunk_max))
                if got is None:
                    break
                idx, t0, h, k, (o, disp), dist, part = got
                used[idx].append((t0, t0 + k * (2 * h + top) + (k - 1) * gap))
                accepted += [d for d, _ in disp]
                plan.append((idx, t0, h, k, o, dist, s_first, s_last, part))
                rem -= part
                amount -= part
        if not plan:
            left.append(f'{P[:-2]} {abs(before):.2f}')
            continue
        for idx in sorted({e[0] for e in plan}):      # each segment once, with all its groups in order along it
            it, a, b, L = S[idx]
            ln = math.hypot(b[0] - a[0], b[1] - a[1])
            u = ((b[0] - a[0]) / ln, (b[1] - a[1]) / ln)
            w = float(it[2][4])
            poly = [a]
            for _, t0, h, k, o, dist, s_first, s_last, amount in sorted((e for e in plan if e[0] == idx),
                                                                         key=lambda e: e[1]):
                pts, _ = _bump_items(a, u, o, t0, h, k, top, gap, w, L)
                poly += pts
                mid = pts[len(pts) // 2]
                log.append(f'  skew bump {Sn}: {k} x h {h:.3f} mm (+{amount:.3f} mm) at ({mid[0]:.2f},{mid[1]:.2f}) '
                           f'on {"FB"[L] if L < 2 else "In"}.Cu, {dist:.2f} mm from the mismatch')
            poly.append(b)
            was_fixed = it in B.fixed
            B.tracks.remove(it)
            if was_fixed:
                B.fixed.remove(it)
            for p, q in zip(poly, poly[1:]):
                if math.hypot(q[0] - p[0], q[1] - p[1]) > 1e-6:
                    B.add_track(Sn, 'seg', (round(p[0], 6), round(p[1], 6), round(q[0], 6), round(q[1], 6), w, L),
                                fixed=was_fixed)
        lp2, ln2 = lane_lengths(B, P)[0], lane_lengths(B, N)[0]
        tuned.append(P[:-2])
        log.append(f'skew tune {P}/{N}: {abs(before):.3f} -> {abs(lp2 - ln2):.3f} mm '
                   f'({sum(k for _, _, _, k, *_ in plan)} bumps on {Sn})')
        if abs(lp2 - ln2) > SKEW_TUNE_MIN:
            left.append(f'{P[:-2]} {abs(lp2 - ln2):.2f}')
    B.rebuild()
    log.append(f'skew tuning: {len(tuned)} pairs tuned {tuned}; over {SKEW_TUNE_MIN} mm still: {left or "none"}'
               + (f'; not one simple path, not tuned: {skipped}' if skipped else ''))


def drop_unused_planned(B, log):
    """A planned escape (SPEC planned_copper) whose net the router joined some other way: no copper of the net but
    the group's own touches it, so its stub and via are a dead end (KiCad: via_dangling; check_copper: a stub) - the
    whole group goes.  A group the route branches from, anywhere along it, stays (2026-12-01, run 8: PORT_B_HPD's and
    PORT_C_AUX_N's planned vias were left dangling)."""
    near = lambda a, b: abs(a[0] - b[0]) < 0.02 and abs(a[1] - b[1]) < 0.02

    def same(t, k, d):
        return t[1] == k and all(abs(float(u) - float(v)) < 0.02 for u, v in zip(t[2], d))

    def touch(a, b):
        """Does copper item a touch copper item b (same net assumed)?"""
        pts_a = [(a[2][0], a[2][1])] + ([(a[2][2], a[2][3])] if a[1] == 'seg' else [])
        pts_b = [(b[2][0], b[2][1])] + ([(b[2][2], b[2][3])] if b[1] == 'seg' else [])
        for p, other in [(p, b) for p in pts_a] + [(p, a) for p in pts_b]:
            if other[1] == 'via':
                if math.hypot(p[0] - other[2][0], p[1] - other[2][1]) <= VIA_D / 2 + 0.01:
                    return True
            elif _on_seg(p[0], p[1], other[2], tol=float(other[2][4]) / 2 + 0.01)[0]:
                return True
        return False

    def layers_at(via, items):
        """The layers of the copper among items that touches the via (a pour counts for nothing here)."""
        return {int(t[2][5]) for t in items if t[1] == 'seg' and touch(t, via)}

    gone = []
    # (a box's connector fan-out, SPEC usb_fanout, is planned copper too: laid before the lanes instead of after them)
    for name, items in list(RAIL_LANES_MORE) + list((SPEC or {}).get('usb_fanout', ())):
        if name in PLANES or not any(k == 'via' for k, _ in items):
            continue                                   # a plane net's via is joined by the pours, never dead
        group = [t for t in B.tracks if t[0] == name and any(same(t, k, d) for k, d in items)]
        if len(group) != len(items):
            continue                                   # not laid as planned (or already trimmed): leave it
        # a group that joins two or more of its net's pads is a link, not an escape: it may be the net's whole route,
        # with no other copper of the net to touch it (2026-12-02: the box court's PR1 / CP2 taps, court_taps, were
        # dropped this way and left U201's pins unconnected)
        ends = [p for g in group for p in ([(float(g[2][0]), float(g[2][1]))] +
                                           ([(float(g[2][2]), float(g[2][3]))] if g[1] == 'seg' else []))]
        pads_hit = {key for key, shapes in B.pads.get(name, []) for sh in shapes
                    if any(float(np.min(sh.dist(np.array([px]), np.array([py])))) <= 0.05 for px, py in ends)}
        if len(pads_hit) >= 2:
            continue
        others = [t for t in B.tracks if t[0] == name and t[1] in ('seg', 'via') and t not in group]
        if any(touch(o, g) for o in others for g in group):
            # the route branches off the stub somewhere: a via nothing else touches still goes (KiCad: via_dangling),
            # and cleanup_dangling then trims the stub's loose end back to the branch (run 10: three such vias)
            # (a via the group itself passes through - stub on F.Cu, link on B.Cu - is no dead end: two layers)
            for g in group:
                if g[1] == 'via' and not any(t[1] == 'via' and touch(t, g) for t in others) and \
                        len(layers_at(g, [t for t in group + others if t is not g])) < 2:
                    B.tracks.remove(g)
                    if g in B.fixed:
                        B.fixed.remove(g)
                    # the ends the via joined meet exactly at its centre now: the route's own end sat up to a grid
                    # step off it, inside the via's pad, and without the via the planned stub over-ran it by that much
                    # (check_copper: "COM_HPD at (114.90, 132.60)", a 0.05 mm stub, run 12)
                    vx, vy = float(g[2][0]), float(g[2][1])
                    for i, t in enumerate(B.tracks):
                        if t[0] != name or t[1] != 'seg':
                            continue
                        d = list(t[2])
                        for k in (0, 2):
                            if 1e-9 < math.hypot(float(d[k]) - vx, float(d[k + 1]) - vy) <= 1.5 * G:
                                d[k], d[k + 1] = vx, vy
                        if tuple(d) != tuple(t[2]):
                            new = (t[0], t[1], tuple(d))
                            if t in B.fixed:
                                B.fixed[B.fixed.index(t)] = new
                            B.tracks[i] = new
                    gone.append(f'{name} (via)')
            continue
        B.tracks = [t for t in B.tracks if t not in group]
        B.fixed = [t for t in B.fixed if t not in group]
        gone.append(name)
    if gone:
        B.rebuild()
    log.append(f'planned escapes left unused and dropped: {len(gone)} {sorted(gone)}')


def inner_areas(B, log):
    """A box's inner-layer areas (SPEC['inner_routing']): outside a layer's 'allow' rectangles and inside its 'deny'
    ones no track centre goes (keep_trk holds the centre of a W_SIG track, so the copper edge stays out too)."""
    X, Y = np.meshgrid(XS, YS)
    h = W_SIG / 2 + EPS
    for name, rule in SPEC.get('inner_routing', {}).items():
        L = {'In2.Cu': 2, 'In1.Cu': 3}[name]
        if L >= NL:
            continue
        if rule.get('allow') is not None:
            ok = np.zeros((NY, NX), bool)
            for x0, y0, x1, y1 in rule['allow']:
                ok |= (X >= x0 + h) & (X <= x1 - h) & (Y >= y0 + h) & (Y <= y1 - h)
            B.keep_trk[L] |= ~ok
        for x0, y0, x1, y1 in rule.get('deny', ()):
            B.keep_trk[L] |= (X >= x0 - h) & (X <= x1 + h) & (Y >= y0 - h) & (Y <= y1 + h)
        log.append(f'{name}: tracks allowed on {100.0 * (~B.keep_trk[L]).mean():.0f} % of the board '
                   f'({len(rule.get("allow") or ())} allow / {len(rule.get("deny", ()))} deny areas)')


def keep_inner_under_lanes(B):
    """No inner-layer track under (and IN2_REF_KEEP beside) a routed pair line: In1.Cu is the reference plane of an
    F.Cu line, In2.Cu of a B.Cu one."""
    for name, kind, d in B.tracks:
        if kind != 'seg' or name not in B.pair_of:
            continue
        ref = {0: 3, 1: 2}.get(int(d[5]))
        if ref is None or ref >= NL or ref not in INNER_LAYERS:
            continue
        sh = Shape('seg', (d[0], d[1], d[2], d[3], IN2_REF_KEEP), -1, (ref,))
        j0, j1, i0, i1 = sh.window(pad=0.0)
        X, Y = np.meshgrid(XS[i0:i1], YS[j0:j1])
        B.keep_trk[ref, j0:j1, i0:i1] |= sh.dist(X, Y) <= 0


def tune_routed(B, board, log, t0, pairs=None):
    """--tune-skew: only the skew tuning (skew_tune), on the board's routed copper as it is - the last step of a full run,
    for a board routed before it existed or by hand.  Every track and via is kept (as fixed copper); the board is
    written with the bumps and fresh pours, and the tuning's lines and the new lane report are appended to
    tools/route.log.  With pairs=, only those lane pairs (e.g. a box's DP/HDMI lanes) are tuned."""
    if pairs is not None:
        pairs = {p for p in pairs if p in B.pair_of.values()}
    lidx = {lyr: k for k, lyr in enumerate(LAYERS)}
    for t in board.GetTracks():
        name = t.GetNetname()
        B.code(name)
        if t.GetClass() == 'PCB_VIA':
            item = (name, 'via', (MM(t.GetPosition().x), MM(t.GetPosition().y)))
        else:
            if t.GetLayer() not in lidx:
                raise SystemExit(f'--tune-skew: {name} has copper on {board.GetLayerName(t.GetLayer())}')
            item = (name, 'seg', (MM(t.GetStart().x), MM(t.GetStart().y), MM(t.GetEnd().x), MM(t.GetEnd().y),
                                  MM(t.GetWidth()), lidx[t.GetLayer()]))
        B.tracks.append(item)
        B.fixed.append(item)
    B.reserved, B.escape_on = [], set()
    B.rebuild()
    log.append(f'--tune-skew: {len(B.tracks)} items of routed copper loaded from {os.path.basename(PCB)}')
    print(log[-1], flush=True)
    n0 = len(log)
    if SPEC:                                         # the lane report is a box's (SPEC['lane_re'], SPEC['paths'])
        lane_report(B, log)
    live('skew tuning', '', force=True)
    skew_tune(B, log, pairs=pairs)
    if SPEC:
        lane_report(B, log)
    print('\n'.join(log[n0:]), flush=True)
    live('writing board', '', force=True)
    write_board(B)
    log.append(f'skew tuning done, {time.time() - t0:.0f}s')
    live('done', '', force=True)
    with open(os.path.join(HERE, 'tools', 'route.log'), 'a') as f:
        f.write('\n--- route.py --tune-skew ---\n' + '\n'.join(log[n0:]) + '\n')
    print(log[-1], flush=True)


def main_box():
    """Route a switch box (route_spec() in its board module): the lanes first, as 100 ohm pairs on their own, then a GND
    via beside every lane via, the GND fan-out, power and every other net, the plane repair, stitching and the pours."""
    global PCB_MTIME, LIVE, DESPERATE, ESD_NECK, PAIR_END_RUNS
    ESD_NECK, PAIR_END_RUNS = {}, {}
    t0 = time.time()
    PCB_MTIME = os.path.getmtime(PCB)
    board = pcbnew.LoadBoard(PCB)
    hs = SPEC['HS_NETS']
    names_all = {p.GetNetname() for fp in board.GetFootprints() for p in fp.Pads()}
    pair_nets = sorted((p, p[:-2] + '_N') for p in names_all if re.match(hs, p) and p.endswith('_P'))
    # USB pairs (SPEC['usb_links'] = [(P, N, terminal A, terminal B, route_pair options)]): the USB-C port A -> switch
    # -> AT32 path's two links are routed as pairs, like the lanes - routed as two signals their lines drifted apart
    # (skew 2.4-4.5 mm on the 2026-12-02 runs)
    usb_links = [l for l in SPEC.get('usb_links', ()) if l[0] in names_all and l[1] in names_all]
    pair_nets = sorted(set(pair_nets) | {(l[0], l[1]) for l in usb_links})
    B = Board(board, pair_nets)
    log = []
    print(f'{BOARD_NAME}: grid {NX}x{NY}, {len(B.pads)} nets, {len(pair_nets)} lane pairs '
          f'({PAIR_W:.2f}/{PAIR_S:.2f} mm, fat line {PAIR_FAT:.2f} mm), setup {time.time() - t0:.1f}s', flush=True)
    for a in sys.argv:
        if a.startswith('--live'):
            LIVE = Live(B, board, log, int(a.split('=')[1]) if '=' in a else 8765)
    if '--tune-skew' in sys.argv:
        tune_routed(B, board, log, t0)
        return
    inner_areas(B, log)
    for l in log:
        print(l, flush=True)
    # 1. fixed copper: exposed pads, each B.Cu decoupling cap tied to its pin (pin -> via -> cap, gen_pcb's
    # tools/build/pin_caps.json), the reserved escapes, the GND pins between a lane's two pins
    ep_vias(B, log)
    pin_cap_links(B, log)
    print(log[-1], flush=True)
    pad_escapes(B, log)
    # 1b. a board's planned lane links (SPEC['planned_lanes'] = [(net, items)] as planned_copper, 2026-12-02: Type A's
    # reversal network - the lane crossings and P/N twists a straight cable between facing receptacles needs, which the
    # pair router cannot make - and the redriver's fan-in): laid whole as fixed copper before the other lanes, checked
    # against everything foreign, and a link both of whose nets were laid is never routed.  A net that is not legal is
    # left out and its link routed as usual (it will then most likely fail, and say why).
    planned_nets = set()
    for net, items in SPEC.get('planned_lanes', []):
        its = [(net, k, d) for k, d in items]
        if net not in B.netcode:
            log.append(f'planned lane {net}: no such net on the board')
        elif not items_legal(B, net, its):
            log.append(f'planned lane {net}: not laid, {items_conflict(B, net, its)}')
        else:
            for k, d in items:
                B.add_track(net, k, d, fixed=True)
            planned_nets.add(net)
            continue
        print(log[-1], flush=True)
    if SPEC.get('planned_lanes'):
        B.rebuild()
        log.append(f'planned lanes: {len(planned_nets)} nets laid of {len(SPEC["planned_lanes"])}, '
                   f'{sum(len(it) for n, it in SPEC["planned_lanes"] if n in planned_nets)} items')
        print(log[-1], flush=True)
    # The video ESD's stubs (SPEC['lane_stubs'], 2026-12-03): each line from its receptacle pad straight across its ESD,
    # the ESDs' GND ties.  Laid before the USB fan-out: the north pin to the ESD bridges must land first, so the
    # lanes (and the sideband slow lines) start from their far row and can never T-junction into them.
    stubs = SPEC.get('lane_stubs', ())
    if stubs:
        n0, n_items = len(B.tracks), 0
        for name, items in stubs:
            its = [(name, k, d) for k, d in items]
            n_items += len(items)
            if name not in B.netcode:
                log.append(f'lane stub {name}: no such net on the board')
            elif not items_legal(B, name, its):
                log.append(f'lane stub {name}: not laid, {items_conflict(B, name, its)}')
            else:
                for k, d in items:
                    B.add_track(name, k, d, fixed=True)
                continue
            print(log[-1], flush=True)
        log.append(f'lane stubs: {len(B.tracks) - n0} items laid of {n_items} ({len(stubs)} nets)')
        print(log[-1], flush=True)
        B.rebuild()
    # The USB-C port fan-out (SPEC['usb_fanout']: the connector's fixed copper, laid before the lanes so the USB pairs
    # can run from it as pairs).  Laying it after the lanes is what the other planned copper is for: the mux escapes,
    # the court taps and the HPD stubs all sit next to the lanes, so they must not pre-empt their corridors.
    usb_fanout_items = SPEC.get('usb_fanout', ())
    if usb_fanout_items:
        n0 = sum(1 for t in B.tracks)
        for name, items in usb_fanout_items:
            if name not in B.netcode:
                log.append(f'usb fanout {name}: no such net on the board')
                continue
            if not items_legal(B, name, [(name, k, d) for k, d in items]):
                log.append(f'usb fanout {name}: not laid, '
                           f'{items_conflict(B, name, [(name, k, d) for k, d in items])}')
                continue
            for k, d in items:
                B.add_track(name, k, d, fixed=True)
        n_lay = sum(1 for t in B.tracks) - n0
        log.append(f'usb fan-out: {n_lay} items laid of '
                   f'{sum(len(it) for _, it in usb_fanout_items)} ({len(usb_fanout_items)} groups)')
        print(log[-1], flush=True)
        B.rebuild()
    links = [l for l in box_links(B, hs) if not (l[0] in planned_nets and l[1] in planned_nets)]
    order = SPEC.get('pair_order', [])
    rank = lambda l: next((k for k, pre in enumerate(order) if re.match(pre, l[0])), len(order))
    links.sort(key=lambda l: (rank(l), l[0]))
    # The USB links after the lanes (rank: not in pair_order).  A link that starts on planned copper (the connector's
    # fan-out, SPEC usb_fanout) has a 'handoff' terminal there: (P point, N point, outward direction, (P layer, N
    # layer)), the two points side by side at the pair's pitch.  link_opts: per P net, route_pair's layers / b_cost.
    link_opts = {}
    for P, N, ta, tb, opts in usb_links:
        links.append((P, N, ta, tb))
        link_opts[P] = opts
        # opts['end_runs'] = {'REF.PIN': cells}: a longer straight run at that end, whichever end of the try it is
        for key, cells in opts.get('end_runs', {}).items():
            PAIR_END_RUNS[(P, 'A', key)] = PAIR_END_RUNS[(P, 'B', key)] = cells
    links.sort(key=lambda l: (rank(l), l[0]))

    def term(t):
        if t[0] == 'handoff':
            return (t[1], t[2], t[3], None, t[4] if len(t) > 4 else (0, 0))
        if t[0] == 'padpair':
            return padpair_terminal(B, t[1], t[2], t[3], t[4])
        return pad_terminal(B, t[1], t[2], t[3])

    end_key = lambda t: (f'{t[1]}.{t[2]}' if t[0] != 'handoff'
                         else f'handoff@{round(t[1][0], 2)},{round(t[1][1], 2)}')
    between = set()
    plane_pad = {key for key, _ in B.pads.get('GND', [])} - set(SPEC.get('esd_gnd_pads', ()))
    for P, N, ta, tb in links:
        for t in (ta, tb):
            if t[0] == 'pads':
                for num in (t[2], t[3]):
                    if num.isdigit():
                        for nb in (int(num) - 1, int(num) + 1):
                            if f'{t[1]}.{nb}' in plane_pad:
                                between.add(f'{t[1]}.{nb}')
    if between:
        n0 = len(B.tracks)
        plane_fanout(B, 'GND', log, only=between)
        B.fixed += B.tracks[n0:]
        print(next(l for l in reversed(log) if l.startswith('GND fanout vias')) + ' (between lane pins)', flush=True)
    corridor_w = float(SPEC.get('corridor_w', PAIR_FAT))
    if corridor_w > 0.0:                   # every terminal keeps its fan-out and a run in front of it clear
        for P, N, ta, tb in links:
            for t in (ta, tb):
                T = term(t)
                esc, _, _, _, _ = fanout(T)
                out = T[2]
                mid = ((T[0][0] + T[1][0]) / 2, (T[0][1] + T[1][1]) / 2)
                far = (esc[0] + out[0] * 2.0, esc[1] + out[1] * 2.0)
                B.reserve(P, (mid[0], mid[1], far[0], far[1], corridor_w, 0))
    print(log[-1], flush=True)
    # 2. the lanes
    failed = []

    def run(link, quick=False):
        P, N, ta, tb = link
        tries = [(ta, tb, 'run'), (ta, tb, 'B'), (tb, ta, 'B'), (ta, tb, 'A')][:1 if quick else 4]
        for a, b, tw in tries:
            t = time.time()
            before = collections.Counter(x for x in B.tracks if x[0] in (P, N))
            log_start = len(log)
            live_ghost_clear((P, N))
            B.attempt_log = []
            # a lane's planned row (SPEC['lane_wps']: P net -> (the part the waypoints run away from, [(x, y, layer
            # after, travel direction)])), turned round when this try routes the link from its other end
            wps = ()
            opt = link_opts.get(P, {})
            if P in SPEC.get('lane_wps', {}) or 'wps' in opt:          # (a USB link's own: its options' 'wps')
                frm, pts = opt['wps'] if 'wps' in opt else SPEC['lane_wps'][P]
                # turned round, each waypoint's layer after is the layer the pair had before it (the route starts
                # on F.Cu); a list with no layer change comes out as before
                lay_before = [0] + [Lw for _, _, Lw, _ in pts[:-1]]
                wps = pts if a[1] == frm else [(x, y, Lb, (-d[0], -d[1]))
                                               for (x, y, _, d), Lb in zip(reversed(pts), reversed(lay_before))]
            ok = route_pair(B, P, N, term(a), term(b), log, layers=opt.get('layers', SPEC.get('pair_layers', (0, 1))),
                            b_cost=opt.get('b_cost', SPEC.get('b_cost', 2.0)), twist_at=tw, wps=wps,
                            ends=(end_key(a), end_key(b)))
            B.attempt_log = None
            if ok:
                break
            stray = list((collections.Counter(x for x in B.tracks if x[0] in (P, N)) - before).elements())
            for x in stray:
                B.tracks.remove(x)
            if stray:
                B.rebuild()
        print(f'lane {P:16} {a[1]}.{a[2]} -> {b[1]}.{b[2]} {"OK" if ok else "FAILED"} ({time.time() - t:.1f}s)  '
              f'{log[-1].strip()}', flush=True)
        if not ok:                                    # the search's own diagnostics, not just the PAIR FAIL line
            for l in log[log_start:]:
                if l.strip() and l is not log[-1]:
                    print(f'    {l.strip()}', flush=True)
        live_result(P, ok)
        live('lanes', P)
        return ok

    # A group (the same segment of every lane: one bundle between two parts) is routed as a whole: the first lane that
    # routes takes the shortest line, which can run across its neighbours' starts (measured: PORT_C's lane 0 first
    # walled in lanes 1-3 at J403).  So each group's orders are tried - natural, reversed, then every other - until
    # one routes the whole bundle; the order that routed the most is kept otherwise.
    import itertools
    groups = collections.OrderedDict()
    for link in links:
        groups.setdefault(re.sub(SPEC['lane_re'], '_', link[0])[:-2], []).append(link)   # COM_ML0_P -> COM
    # A box's lane-gap cost (lane_rules) is a preference: a group no order routes with it is tried again without it
    # (measured: with it, Type B's PORT_C_ML2 bent into ML3's way at J403 in every order) - and so is what follows.
    for g, grp in groups.items():
        orders = [grp, grp[::-1]] + [list(p) for p in itertools.permutations(grp) if list(p) not in (grp, grp[::-1])]
        best = None
        for cost_off in ((False, True) if getattr(B, 'lanef', None) is not None else (False,)):
            B.lane_cost_off = cost_off
            for perm in orders:
                oks = [run(l, quick=True) for l in perm]
                if all(oks):
                    best = None
                    log.append(f'  group {g}: routed in the order {[l[0] for l in perm]}'
                               + (' (without the lane-gap cost)' if cost_off else ''))
                    break
                if best is None or sum(oks) > best[0]:
                    best = (sum(oks), perm)
                B.rip({x for l in grp for x in l[:2]})
            if best is None:
                break
        if best is not None:
            log.append(f'  group {g}: no order routes all {len(grp)} lanes; best {best[0]}: {[l[0] for l in best[1]]}')
            for l in best[1]:
                if not run(l):
                    failed.append(l)
        print(log[-1], flush=True)
    B.clear_reserved()
    for link in list(failed):              # again, now that every corridor reservation is gone
        if run(link):
            failed.remove(link)
    B.lane_cost_off = False
    lane_report(B, log)
    print('\n'.join(l for l in log if l.startswith(('lane lengths', '  path', 'lanes:')) or
                    re.match(r'  \S+\s+spread', l)), flush=True)
    if failed:
        for P, N, ta, tb in failed:
            print(f'  FAILED lane {P}/{N} {ta[1]} -> {tb[1]}', flush=True)
        if LIVE is not None:
            LIVE.unrouted = sorted({x for P, N, *_ in failed for x in (P, N)})
    return_vias(B, log)
    print(log[-1], flush=True)
    keep_inner_under_lanes(B)
    if RAIL_LANES_MORE:
        n0 = sum(1 for t in B.tracks)
        reserve_xtal_lanes(B, log)
        log.append(f'planned copper: {sum(1 for t in B.tracks) - n0} items laid of '
                   f'{sum(len(it) for _, it in RAIL_LANES_MORE)} ({len(RAIL_LANES_MORE)} groups)')
        print(log[-1], flush=True)
    # a box's dense ICs (SPEC fanout_ics, FANOUT_IC in its globals, 2026-12-02): the KVM's staggered via fan-out for
    # every used pin, reserved for its net before the GND vias and the signals can take the room round the chip
    for ref in SPEC.get('fanout_ics', ()):
        if ref in FANOUT_IC:
            dense_fanout(B, log, ref)
            print(log[-1], flush=True)
    # A pair net with pads its pair link does not reach (Port B's D+ / D- also go to the THVD1406, 2026-12-02): its
    # link's skew is tuned now, while its copper is still that one path (afterwards its longest path may be the branch),
    # and the rest of its pads are routed as signals in step 4, from that copper, which stays as it is (fixed)
    branch_pairs = sorted({B.pair_of[n] for n in B.pair_of if len(terminals(B, n)) > 1}
                          - {(P, N) for P, N, *_ in failed})
    branch_nets = {n for pr in branch_pairs for n in pr}
    SPEC['_pair_nets'] = set(branch_nets)               # width_of: their branches at the pair's width
    if branch_pairs:
        skew_tune(B, log, pairs=branch_pairs)
        B.fixed += [t for t in B.tracks if t[0] in branch_nets and t not in B.fixed]
        log.append(f'pair nets with pads left for the signal phase (their pair copper fixed): {sorted(branch_nets)}')
        print('\n'.join(l for l in log[-6:] if l.startswith(('skew', '  skew', 'pair nets'))), flush=True)
    if '--pairs-only' in sys.argv or failed:
        write_board(B, zones=False)
        live('lanes done', '', force=True)
        with open(os.path.join(HERE, 'tools', 'route.log'), 'w') as f:
            f.write('\n'.join(log) + '\n')
        if failed:
            raise SystemExit(f'{len(failed)} lane link(s) unrouted: stopping before the other nets (board written '
                             f'with the lanes that did route, no pours)')
        return
    # 3. GND vias for every GND pad before the signals can wall it in
    live('plane vias', '', force=True)
    open_pads = {pn: plane_fanout(B, pn, log, only=set(plane_open_pads(B, pn))) for pn in PLANES}
    B.release_escape(list(PLANES))
    print('\n'.join(l for l in log if l.startswith(tuple(PLANES))), flush=True)
    # 4. power and signals: short local nets, power, the rest by span
    live('signals', force=True)
    names = [n for n in B.pads if n not in PLANES and (n not in B.pair_of or n in branch_nets)
             and len(terminals(B, n)) > 1]

    def span(n):
        bb = [s[0].bbox() for _, s in B.pads[n]]
        return max(b[2] for b in bb) - min(b[0] for b in bb) + max(b[3] for b in bb) - min(b[1] for b in bb)
    # SPEC['before_power'] (a regex): nets routed with the short ones, before the power nets - the box's USB-C ports and
    # power court, where the fat VBUS / SYS_5V copper laid first walled in CC2, D+/D- and the TPS2121's dividers (run 2)
    pre = SPEC.get('before_power')
    first = sorted((n for n in names if n not in POWER and (span(n) < 6.0 or (pre and re.match(pre, n)))), key=span)
    first += [n for n in POWER_ORDER + sorted(POWER, key=span) if n in names and n not in first]
    first += sorted((n for n in names if n not in first), key=span)
    protect = sorted(B.pair_of)
    route_all(B, names, log, first=first, protect=protect)
    for rnd in range(2):
        left = [n for n in names if len(terminals(B, n)) > 1]
        if not left:
            break
        log.append(f'retry round {rnd + 1}: {len(left)} nets {left}')
        print(log[-1], flush=True)
        B.rip(left)
        route_all(B, left, log, first=[n for n in first if n in left], protect=protect)
    # 5. plane pads still without a via
    live('plane repair', '', force=True)
    for pn in PLANES:
        lost = plane_open_pads(B, pn)
        if lost:
            log.append(f'{pn}: {len(lost)} pads lost their via')
            open_pads[pn] = plane_fanout(B, pn, log, only=set(lost))
        if open_pads[pn]:
            plane_fix(B, pn, open_pads[pn], log)
    left = [n for n in names if len(terminals(B, n)) > 1]
    if left:
        DESPERATE = True
        log.append(f'last resort: {len(left)} nets, full-board window, no heuristic: {left}')
        print(log[-1], flush=True)
        B.rip(left)
        route_all(B, left, log, first=left, protect=protect)
        DESPERATE = False
    if RAIL_LANES_MORE:
        drop_unused_planned(B, log)
        print(log[-1], flush=True)
    cleanup_dangling(B, log)
    cleanup_dangling_vias(B, log)
    merge_close_vias(B, log)
    left = sorted({n for n in names if len(terminals(B, n)) > 1} | {n for n in B.pair_of if len(terminals(B, n)) > 1})
    if LIVE is not None:
        LIVE.unrouted = list(left)
    log.append(f'unrouted: {len(left)} nets {left}')
    print(log[-1], flush=True)
    # the last routing step: every pair's intra-pair skew, bumps beside each mismatch (before the stitching vias, which
    # then keep clear of them) - the DP/HDMI lanes and the USB pairs, except the branched ones (tuned after the pairs)
    live('skew tuning', '', force=True)
    lane_pairs = sorted({p for p in B.pair_of.values() if re.match(SPEC['HS_NETS'], p[0])})
    usb_pair_names = sorted({p for p in B.pair_of.values() if not re.match(SPEC['HS_NETS'], p[0])}
                            - set(branch_pairs))
    all_pairs = lane_pairs + usb_pair_names
    disp = lambda p: p[:-3] if p.endswith('_DP') else p[:-2]
    log.append(f'skew tuning: {len(lane_pairs)} lane pairs, USB {usb_pair_names} '
               f'(branched, tuned after the pairs: {branch_pairs or "none"})')
    skew_tune(B, log, pairs=all_pairs)
    print('\n'.join(l for l in log if l.startswith(('skew', '  skew'))), flush=True)
    # skew test (as part of routing, before the stitching vias are laid): every DP/HDMI lane pair and every USB pair
    # (SPEC['USB_PAIRS'])'s intra-pair skew against PAIR_SKEW_MAX - a pair over budget fails the run, not the board
    skew_over = []
    for p, n in all_pairs:
        lp, _ = lane_lengths(B, p)
        ln, _ = lane_lengths(B, n)
        if lp and ln:
            s = abs(lp - ln)
            if s > PAIR_SKEW_MAX:
                skew_over.append(f'{disp(p)} {s:.2f} mm')
        else:
            skew_over.append(f'{disp(p)} unrouted')
    log.append(f'DP/HDMI+USB skew test: {len(all_pairs)} pairs, {len(skew_over)} over budget'
               + (f': {skew_over}' if skew_over else ''))
    print(log[-1], flush=True)
    # (a pair over budget fails the run below, after the board is written: the rest of the run is worth keeping)
    stitching(B, log, pitch=SPEC.get('stitch_pitch', 3.0))
    lane_report(B, log)
    live('writing board', '', force=True)
    write_board(B)
    segs = sum(1 for t in B.tracks if t[1] == 'seg')
    vias = sum(1 for t in B.tracks if t[1] == 'via')
    log.append(f'done: {segs} segments, {vias} vias, {time.time() - t0:.0f}s')
    live('done', '', force=True)
    print('\n'.join(l for l in log if l.startswith(('  ', 'GND', 'exposed', 'stitch', 'dangling', 'unrouted', 'lane',
                                                    'done'))))
    with open(os.path.join(HERE, 'tools', 'route.log'), 'w') as f:
        f.write('\n'.join(log) + '\n')
    if skew_over:
        raise SystemExit(f'{len(skew_over)} lane/USB pair(s) over the skew budget (board written): {skew_over}')



if KVM_PLAN:
    KVM_PLAN(globals())
    # the values derived from the tables a plan may replace, derived again
    PAD_ESCAPE_SET = {ref for refs in PAD_ESCAPE.values() for ref in refs}
    RAIL_LW = {n: tuple(min(rail_width(i, t, drop=RAIL_DROP.get(n)), RAIL_W_MAX) for t in CU)
               for n, i in POWER_CURRENT.items()}
    POWER = {n: lw[0] for n, lw in RAIL_LW.items()}


if __name__ == '__main__':
    main()
