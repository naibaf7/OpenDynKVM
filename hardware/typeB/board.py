"""
Type B switch board -- schematic netlist and PCB specs (hardware/typeB/board.py).

This file is *board-specific*: every constant, netlist block and placement spec for the
3:1 Type B extension box lives here.  The generators in hardware/tools/ are generic and
import it (uv run tools/gen_schematic.py --board typeB / uv run tools/gen_pcb.py --board typeB).

Board: 70 x 64 mm 3:1 Type B box.
  - 3 Type B receptacles on the north edge: Port A (PC), Port B (PC), Port C (PC)
  - 1 Type B receptacle on the south edge: the common (monitor) side -- WEST-side of the board
  - 2 USB-C ports (Port A: USB/LINK, Port B: LINK), status LED, side-mounted button -- EAST-side
  - High-speed Type B chain (3x north PC receptacles, 2x TMUXHS4612 2:1 muxes and the south monitor)
    lives on the WEST side of the board; nothing else lives there, so the lanes are straight,
    uncrossed and unobstructed
  - Everything else (USB-C ports, AT32, power block, LED, button) lives on the EAST side
  - 2 x TMUXHS4612 3.3 V 2:1 muxes around the monitor side; MUX 1 carries Port A (one stage),
    MUX 1 + MUX 2 carry Port B / Port C (two stages)
  - AT32F405CCT7 (LQFP-48) with a 12 MHz crystal (2026-12-08, scratch/4USB.md §4): USB-C Port A on its OTGHS1 (a
    device), Port B on its OTGFS1 (PA11/PA12, the host for the box behind), each port through a USBLC6-2SC6, no
    switch and no RS-485 any more.  Its pin map and court are shared with the Type A box (extension_base.BoardLib.at32)
    (one firmware for both, the PC14 strap tells them apart: low = Type B, high = Type A)
  - PI3DPX1203B linear redriver (2026-12-01, was a TUSB1044) between MUX 1's common side and the monitor receptacle,
    AC-coupled at its outputs only (100 nF 0402, which drive the monitor as a source does; the inputs see the PC's own
    caps - block 5), the GND plane cut out under those caps' pads (PLANE_VOIDS, 2026-12-03); no AUX snoop - it has no
    AUX pin - so it is transparent to link training, VRR, MST and DSC
  - Video ESD (2026-12-03, extension_base VIDEO ESD): on every receptacle three TPD4E02B04 (C106794, 0.2 pF, flow-through
    USON-10) on the four main-link pairs, AUX+/- and HPD on the far package's spare channels, in a row right behind
    the receptacle's pads, each lane straight through its package
  - Power: TPS2121 priority mux (VBUS_A/VBUS_B -> SYS_5V), 2 x TPS2552 (current-limited output
    switches to each USB-C port), 2 x TUSB320LAI (CC controller), TLV62569 3.3 V buck -> AT32 + TMUXHS4612
    + PI3DPX1203B (243 mA typ, 290 mA max)

CABLE ORIENTATION (fixed 2026-12-01): a standard Type B cable connects source pin 1 to sink pin 12 (the main link
pins reverse, AUX/HPD/CONFIG go straight), which is why KiCad has a source and a sink symbol for the same receptacle.
The three PC-facing receptacles are the box's sink inputs and use the sink pin order (pin 12 = ML0_P ... pin 1 =
ML3_N); the monitor receptacle is the box's source output (pin 1 = ML0_P).  Before, all four used the source order,
which handed the PC's lane 0+ to the monitor's lane 3- position.  With the right orders the path is also planar: the
north receptacles (rot 180, sink order), both muxes (rot 0: ports north, common south, channels in the same
west-east order on both sides), the PI3DPX1203B (rot 270: inputs north, outputs south, channel k straight across) and
the monitor receptacle (rot 0, source order) all list ML3N, ML3P ... ML0N, ML0P from west to east (block 5 assigns the
channels to match); tools/check_lanes.py --board typeB counts 0 crossings.

HIGH-SPEED RULES (Type B main link, TMUXHS4612, extensions_plan.md §2) -- binding on placement AND routing:
  - Impedance: the 4 lanes (Lane 0-3, Type B source receptacle -> mux -> Type B sink) are 100 ohm differential
    (50 ohm single-ended each), NOT the KVM's ~88 ohm USB 0.15 mm pairs.  Target 100 ohm diff over
    the JLC04161H-3313 stack-up (L1, 1 oz); verify with JLC's impedance calculator before ordering.
    AUX+/AUX- (the mux's 2GHz sideband pair) is also 100 ohm differential, DC-coupled.  HPD/RTN/PWR/
    GND are single-ended and not impedance controlled.
  - AC coupling: 220 nF in each of the PI3DPX1203B's 8 output legs (block 5): the box is the monitor's source, and
    Type B sources AC-couple their transmitters (a sink with caps of its own only sees a lower corner, still in the
    kHz).  Nothing on the input side since 2026-12-01: the PCs' own transmitter caps couple the redriver's inputs (it
    terminates them 50 ohm to VDD), and the muxes pass the 0-3.6 V common mode that leaves on the cable segment.
  - Intra-pair skew: the P/N legs of each lane pair must be length matched to <= 0.12 mm (~5 mil,
    PI3DPX1203B §7.4; TUSB1044 §7.5.1 targets <= 0.05 mm / 2 mil); the device's own intra-pair skew is
    6 ps typical (TMUXHS4612 §6.6).  [2026-12-01: was 0.15-0.3 mm -- tightened to the PI3DPX1203B reference.]
  - Lane-to-lane matching within a channel (Lane 0-3): the 4 lanes must be matched within ~0.5-1 mm
    (<= ~3-5 ps per lane); target the shortest match and check with the router's per-lane report.  The
    match must hold across the *shared* monitor side: the path from each of the three source connectors
    (A/B/C) to the common Type B receptacle must all be ~equal length, so the mux output has a clean channel.
  - Sideband: AUX is a differential pair (100 ohm, DC) routed parallel to the lanes; keep the HPD/RTN/
    PWR singles away from the pair corridors.
  - Inter-pair spacing: 3x the trace width between lane-pair envelopes (TUSB1044 §7.5.1) or >= 20 mil
    (PI3DPX1203B §7.2, 4x the dielectric thickness) -- the 2x trace-width rule in TMUXHS4612 §8.4 is the
    minimum.  [Documented deviation: the 0.8 mm lane channels leave a 0.34 mm gap between the two fat
    envelopes (2*W + S = 0.46 mm), so the 3x / 20 mil figure is not met at the pins; the pair_room knob stays
    0.0 until the channels are widened or the envelope is narrowed.  Do not silently raise it past the
    geometry.  Since 2026-12-09 the router prices 20 mil between pairs (EB.LANE_RULES, a cost, not a ban):
    the planned rows are 1.0 mm apart (0.54 mm of laminate), what stays under 0.39 mm is the pins' fan-outs
    at the receptacles / ESDs and the muxes (measured: 122 mm of lane copper, was 139).]
  - Layout (TMUXHS4612 §8.4 + KVM practice): high-speed lanes run on F.Cu with a solid In1.Cu GND plane
    adjacent; trace-to-trace spacing >= 3x the trace width (crosstalk, see above); corners of at least
    135 degrees only (i.e. 45-degree direction changes, no right-angle bends, TMUXHS4612 §8.4); pair legs
    parallel and as much as possible; no foreign copper under a lane or inside its keep-out; Port A keeps
    the single-stage path (MUX 1) for minimum insertion loss.
  - 3.3V / GND escape vias (PI3DPX1203B §7.2 + TMUXHS4612 §8.3): the redriver's 6 VDD pins (between the lane
    pairs, rot 270: 9/6/3 north, 19/22/25 south) get one 100 nF decoupling capacitor flipped to B.Cu
    directly under the pin pad, with the pin's own via in the bare-laminate gap between the chip's pad and the
    cap's pad -- pin (F.Cu) -> via -> cap pad (B.Cu), the tie laid as fixed copper before the lanes route, so
    the lanes route around it. This is the reference-verified pattern (PI3DPX1203B §7.2: cap next to each VDD
    pin, vias filled/tented), not the old "escape via dropped into the +3V3 pour" pattern (which left the
    decoupling off the pin). The 4.7-10 uF bulk (board: 4.7 uF) stays in the open near the chip -- bulk belongs
    where the plane can reach it, not under a body. The GND thermal pad (pin 33, EP_PADS 4x2 vias, 25-mil pad /
    14-mil hole recommended) and the 3.3V path are the only copper allowed under the lanes. The muxes
    (U501/U502) follow the same rule: 0.1 uF between VCC and GND, thermal pad soldered to the board (vias
    filled/plugged/tented,
    TMUXHS4612 §8.4.1 land pattern note 5).
  - Stack-up / power: signal / GND / GND / signal (JLC04161H-3313, 1 oz outside, 0.5 oz inside).
    Both inner layers are solid GND planes - In1.Cu under the Type B lanes, In2.Cu a stitched second
    reference.  3.3 V (+3V3) and 5 V (SYS_5V/VBUS) rails run on B.Cu as fat traces, never under the
    F.Cu lane corridors, and never share copper with a signal layer; they keep their own vias and
    keep-off from the high-speed corridors.
  - Port A path (PC -> MUX1 -> COM) must be the shortest/cleanest; Port B/C go through MUX2 -> MUX1
    (two stages, more loss) -- keep the priority path's length margin and no tight corners.
"""

import os
import sys
import uuid

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HERE, 'typeB.kicad_sch')
SYSLIB = '/usr/share/kicad/symbols'
PRJLIB = os.path.join(HERE, 'KVM.kicad_sym')   # shared custom-symbol library (all boards)
PROJECT = 'typeB'
ROOT_UUID = 'a215bb4a-2849-5cd8-9ca2-842163378eb0'
NS = uuid.UUID('ddfd1716-3d20-5a80-8509-0261d224b20c')  # fixed namespace for stable UUIDs

STUB = 2.54
GRID = 2.54

import extension_base as EB

lib = EB.BoardLib()
PARTS = lib.parts
PORT_MACRO = EB.PORT_MACRO
PMUX_ROWS = EB.PMUX_ROWS

# shared positions / constants (from the base, identical on both boards)
MODELS_3D = EB.MODELS_3D
X0, Y0, W, H = EB.X0, EB.Y0, EB.W, EB.H
X1, Y1 = EB.X1, EB.Y1
EDGE_MIN = EB.EDGE_MIN
GAP = EB.GAP
USB_C_S_Y = EB.USB_C_S_Y
LED_S_Y = EB.LED_S_Y
BTN_S_Y = EB.BTN_S_Y
BTN_X = EB.BTN_X
PORT_X = EB.PORT_X
HW_VERSION = EB.HW_VERSION
VERSION_AT = EB.VERSION_AT
STACKUP_NAME = EB.STACKUP_NAME
STACKUP = EB.STACKUP
DRC_RULES = EB.DRC_RULES
FPLIBS = EB.FPLIBS
R0402 = EB.R0402
C0402 = EB.C0402
C0603 = EB.C0603
C0805 = EB.C0805
SOT23 = EB.SOT23
SOT235 = EB.SOT235
SOT236 = EB.SOT236
HRO = EB.HRO
QFN_48 = EB.QFN_48
RES = EB.RES
CAP = EB.CAP
# ══ 1. / 8. USB-C ports: one macro each (Port A: USB/LINK in block 1, Port B: LINK in block 8) ═══════════════
# Every part that belongs to one port only, created in the same order for both ports, so their references pair up
# block to block (C101 <-> C801, U102 <-> U802 ...): the PCB places Port A's macro and copies it to Port B 16 mm east
# (PORT_MACRO, MACRO_TWINS).  The shared power path is block 2.
lib.block(1)
lib.port_macro('A')
lib.block(8)
lib.port_macro('B')

# ══ 2. Power path: TPS2121 priority mux + the 3.3 V buck ═══════════════════════
lib.block(2)
# the shared power path (extension_base.BoardLib.power_path: the same parts, values and references on both boxes)
PP = lib.power_path()
SYS_BULK, PMUX_REF, PMUX_CIN, PMUX_TAPS = PP.SYS_BULK, PP.PMUX_REF, PP.PMUX_CIN, PP.PMUX_TAPS
OV_FETS, OV_OFF_R = PP.OV_FETS, PP.OV_OFF_R
BUCK_REF, BUCK_L, BUCK_FB_TOP, BUCK_FB_BOT, BUCK_CIN, BUCK_COUT = (PP.BUCK_REF, PP.BUCK_L, PP.BUCK_FB_TOP,
                                                                    PP.BUCK_FB_BOT, PP.BUCK_CIN, PP.BUCK_COUT)

# (block 3, the USB interconnect - TS3USB221 + THVD1406 - left on 2026-12-08: each port goes straight to the AT32)
# ══ 9. Power input (2026-12-02): a power-only USB-C and the TPS2121 that prefers it to the chain (shared) ══
lib.block(9)
PW = lib.power_input()
# ══ 4. Video connectors (north A/B/C, south common) ══════════════════════════
lib.block(4)
# 3 x north PC-side receptacles (the box is the PC's sink) and 1 x south monitor-side receptacle (the box is the
# monitor's source).  One physical part (XDPF-0205-20S); what its pins carry depends on that role, because the cable
# reverses the main link (source pin 1 -> sink pin 12, 3 -> 10, 4 -> 9 ... 12 -> 1; AUX 15/17, HPD 18, CONFIG 13/14
# and RTN 19 straight; see the module docstring).  KiCad's two symbols say the same:
#   source (monitor side): 1/3 = ML0 P/N, 4/6 = ML1, 7/9 = ML2, 10/12 = ML3
#   sink (PC side):        12/10 = ML0 P/N, 9/7 = ML1, 6/4 = ML2, 3/1 = ML3
#   both: 13 = CFG1, 14 = CFG2, 15 = AUX_P, 17 = AUX_N, 18 = HPD, 19 = RTN (to GND), 20 = PWR, [2,5,8,11,16] = GND
# Pin 20 (PWR) is left unconnected on all four ports: it is NOT tied to an internal rail --
# a PC and monitor both drive Pin 20 and tying it to +3V3 would back-power the port / cause
# rail contention.  It must stay unconnected; do not re-tie it.  On the monitor port the box is the source, whose pin 20
# would carry 3.3 V / 500 mA for an active adapter: the box gives none, so its monitor port takes a monitor and a
# passive cable only - no active Type B -> Type A / DVI adapter (decided 2026-12-02, scratch/analysis.md 2.6).  CFG1/CFG2 stay open as well: the box passes the
# link through, and an open CONFIG pin reads as the far end's own bias.
TB_FP = 'CustomFootprints:Video_Receptacle_XDPF-0205-20S'


# Each receptacle's video ESD (extension_base VIDEO ESD, 2026-12-03): {receptacle ref: (its pin map, [(ESD ref,
# centre slot)])}, made right after the receptacle; the placement and the router's stubs read it.
VIDEO_ESD = {}
GND_PINS = {str(k): 'GND' for k in (2, 5, 8, 11, 16)}


def type_b_sink(net):
    """A PC-facing receptacle: the PC's lanes arrive in the sink order."""
    pins = {'12': f'{net}_ML0_P', '10': f'{net}_ML0_N', '9': f'{net}_ML1_P', '7': f'{net}_ML1_N',
            '6': f'{net}_ML2_P', '4': f'{net}_ML2_N', '3': f'{net}_ML3_P', '1': f'{net}_ML3_N',
            '13': None, '14': None,
            '15': f'{net}_AUX_P', '17': f'{net}_AUX_N', '18': f'{net}_HPD',
            '19': 'GND', '20': None, 'SH': 'GND', '[2,5,8,11,16]': 'GND'}
    ref = lib.part('J', 'Connector:DP_Sink', 'Type B Sink', TB_FP, pins, lcsc='C7527520', mpn='XDPF-0205-20S')
    VIDEO_ESD[ref] = ({**pins, **GND_PINS}, lib.video_esd('B', {**pins, **GND_PINS}))
    return ref


for net in ('PORT_A', 'PORT_B', 'PORT_C'):
    type_b_sink(net)

# South common (monitor) receptacle, source order.  Its lanes come from the redriver's output caps (MON_*, block 5);
# AUX and HPD come straight from MUX 1's common side.
pins = {'1': 'MON_ML0_P', '3': 'MON_ML0_N', '4': 'MON_ML1_P', '6': 'MON_ML1_N',
        '7': 'MON_ML2_P', '9': 'MON_ML2_N', '10': 'MON_ML3_P', '12': 'MON_ML3_N',
        '13': None, '14': None,
        '15': 'COM_AUX_P', '17': 'COM_AUX_N', '18': 'COM_HPD',
        '19': 'GND', '20': None, 'SH': 'GND', '[2,5,8,11,16]': 'GND'}
_mon = lib.part('J', 'Connector:DP_Source', 'Type B Source', TB_FP, pins, lcsc='C7527520', mpn='XDPF-0205-20S')
VIDEO_ESD[_mon] = ({**pins, **GND_PINS}, lib.video_esd('B', {**pins, **GND_PINS}))

# HPD (extensions_plan.md §8.1): 100 kOhm pull-downs on each PC's HPD, so a PC the muxes disconnect reads a clean 0 V
# (an unplugged monitor) instead of a floating line, and the PC that gets the monitor next sees a clean rising edge.
# COM_HPD (the monitor's own HPD) has its pull-down in block 6, beside the AT32 that reads it.
PORT_HPD_PULLS = [lib.R('100k', f'{net}_HPD', 'GND') for net in ('PORT_A', 'PORT_B', 'PORT_C')]

# ══ 5. Video mux (2 x TMUXHS4612) ═════════════════════════════════════════════════
lib.block(5)
# MUX 1: Port A (north) through one stage; Port B/C (north) through MUX 2 -> MUX 1.
# MUX 2: Port B -> Port C (north), common side -> MUX 1's Port B side.
# The monitor (south) is the MUX 1 common side.
# Channels (2026-12-01, from the placement): at rot 0 every side of a TMUXHS4612 lists its channels 0..3 from west to
# east, each "-" pin west of its "+" pin (port A: pin 35 on the west end, 34 ... 28 along the north side; port B 27 ...
# 21 and pin 20 on the east end; common 4 ... 11 along the south side).  The receptacles list ML3N, ML3P ... ML0N, ML0P
# from west to east (module docstring), so channel c carries lane 3 - c with N on its "-" pin and P on its "+" pin:
# straight lines from the receptacles through both muxes.  A passive switch has no lane or polarity of its own.
# EN (both muxes) is the AT32's MUX_EN (PA1): low = every channel Hi-Z, the firmware's HPD retrain pulse (§8.1).  The
# select and enable lines have defaults for while the AT32 is in reset, blank or in its ROM: EN high and the selects
# low pass Port A, so the box is a plain cable without its firmware (the TMUXHS4612 also wants its control inputs held,
# table 5.3 note 1).
MUX_REFS = []          # MUX 1, MUX 2 (filled below; the placement uses them)
MUX_CAPS = []


def tmux(common, port_a, port_b, sel_ab, sel_sb, en='MUX_EN'):
    """The board-specific net names passed into the shared mux macro: channel c carries lane 3 - c, N on the minus
    pin and P on the plus pin; the sideband is HPD / AUX+ / AUX- (`<prefix>_HPD` / `_AUX_P` / `_AUX_N`)."""
    def lanes(net):
        return tuple((f'{net}_ML{3 - c}_N', f'{net}_ML{3 - c}_P') for c in range(4))

    def sideband(net):
        return (f'{net}_HPD', f'{net}_AUX_P', f'{net}_AUX_N')

    ref, cap = EB.mux(lib, (lanes(common), lanes(port_a), lanes(port_b)),
                      (sideband(common), sideband(port_a), sideband(port_b)), sel_ab, sel_sb, en=en)
    MUX_REFS.append(ref)
    MUX_CAPS.append(cap)


tmux('COM', 'PORT_A', 'MUX2_COM', 'MUX1_AB_SEL', 'MUX1_SB_SEL')
tmux('MUX2_COM', 'PORT_B', 'PORT_C', 'MUX2_AB_SEL', 'MUX2_SB_SEL')
_en_pull, _sel_pulls = EB.mux_passives(lib)
MUX_PULLS = [_en_pull] + _sel_pulls

# PI3DPX1203B linear redriver (PI3DPX1203B.pdf DS39880 rev 1-2; 2026-12-01, was a TUSB1044) between MUX 1's common
# side and the monitor receptacle.  A linear redriver is transparent to link training and to the stream (VRR, MST,
# DSC): it has no AUX or HPD pin at all, so the AUX pair and HPD go from MUX 1 straight to the monitor.
#   Pin mode: ENI2C = GND, SDA/SCL pulled up (the I2C slave is off; they only must not float).
#   EQ[3:1] = 0/1/1 (EQ0, not bonded on the 32-pin package, reads 1 through its pull-up): 7.4 dB at 8.1 Gbps (table 4-3)
#   for the PC's cable plus up to two mux stages, the TUSB1044's old 7.2 dB.  FG[1:0] = 1/0: +0.5 dB flat gain, the
#   datasheet's setting for most cases (table 4-1).  SW[1:0] are tied high inside the 32-pin package (1370 mV linear
#   range).  Each strap is a 4.7k to +3V3 (H) or to GND (L), the datasheet's 5k (7.1), so a build can move it.
#   PRSNT# = the AT32's RD_PRSNT_N (PA4): high (its own 100k pull-up) = power-down with the outputs Hi-Z, which the
#   firmware uses while no monitor is on and as the retrain pulse on a switch; the 10k pull-down runs the redriver
#   while the AT32 is in reset, so a box without firmware still passes Port A to the monitor.
#   Lanes: at rot 270 the inputs (pins 1-11) face north, A3RX-/A3RX+ ... A0RX-/A0RX+ from west to east with VDD
#   between the pairs, the outputs (17-27) south in the same order.  The lanes arrive ML3N, ML3P ... ML0N, ML0P from
#   the west, so lane k takes channel Ak with N on the "-" pin: straight lines in and out, the receptacle's order.
#   AC coupling: 100 nF in each output leg, RD_OUT_* -> MON_* (its outputs sit at VDD through 50 ohm; the monitor biases
#   its own receiver).  100 nF since 2026-12-02: DP's transmitter coupling range is 75-200 nF, which the datasheet's
#   220 nF was just above (the box is the monitor's source here).  None between MUX 1 and the redriver (TI's
#   TMUXHS4612 DP 2:1 example, §8.6.1: the common side DC-coupled to the sink), none at the PC receptacles (each PC's
#   transmitter has its own; a second set in series only adds 24 parts to the PC lanes' fan-out).  No caps at the inputs since 2026-12-01: the datasheet's input caps (CRX, reference schematic
#   7.1) are the *source's* mandatory DP transmitter caps, and here the source is the PC, whose caps are already in the
#   channel.  The inputs take MUX 1's common side directly (COM_*), the cable / mux segment sits at the inputs' VDD
#   bias (the TMUXHS4612 passes 0-3.6 V common mode), and every lane loses two pad discontinuities.  The 8 input caps
#   also did not fit: 2.5 mm from MUX 1's pins (0.8 mm lane pitch) to a cap row at 2.5 mm pitch is a sideways step of
#   2.55 mm in 2.5 mm, which 45-degree lanes cannot make (the first box routing runs: COM_ML1/ML3 "no pair path").
RD_LANES = {   # lane: (input P pin, input N pin, output P pin, output N pin)
    0: ('1', '2', '27', '26'),
    1: ('4', '5', '24', '23'),
    2: ('7', '8', '21', '20'),
    3: ('10', '11', '18', '17'),
}
rd = {'3': '+3V3', '6': '+3V3', '9': '+3V3', '19': '+3V3', '22': '+3V3', '25': '+3V3', '33': 'GND',
      '14': 'RD_PRSNT_N', '15': 'GND', '12': 'RD_SDA', '13': 'RD_SCL', '16': None,
      '32': 'RD_EQ3', '31': 'RD_EQ2', '30': 'RD_EQ1', '29': 'RD_FG1', '28': 'RD_FG0'}
for lane, (ip, in_, op, on) in RD_LANES.items():
    rd.update({ip: f'COM_ML{lane}_P', in_: f'COM_ML{lane}_N', op: f'RD_OUT_ML{lane}_P', on: f'RD_OUT_ML{lane}_N'})
RD_REF = lib.part('U', 'KVM:PI3DPX1203B', 'PI3DPX1203B', 'CustomFootprints:Diodes_TQFN-32-1EP_3x6mm_P0.4mm',
              rd, lcsc='C2675180', mpn='PI3DPX1203BZLEX')
AC_OUT = {}    # (lane, 'P' | 'N') -> ref of its output coupling cap
for lane in range(4):
    for leg in ('P', 'N'):
        AC_OUT[lane, leg] = lib.C('100nF', f'RD_OUT_ML{lane}_{leg}', f'MON_ML{lane}_{leg}')
# the GND plane under them cut out (gen_pcb PLANE_VOIDS, 2026-12-03): an 0402 pad is 0.62 mm across, over In1.Cu
# 0.0994 mm down a 42.5 ohm discontinuity in the 99.8 ohm pair, -14 ... -16 dB reflected at HBR3's 4.05 GHz Nyquist
# (tools/zsolve.py); with In1.Cu cut out the size of each pad they see In2.Cu 1.38 mm down: 123 ohm bare, -29 ... -32
# dB, less with the cap body's own capacitance.  Kept 0402 (X7R 16 V): a 0201 (59 ohm, -21 ... -23 dB) is X5R at
# 100 nF, under DP's 75 nF at the outputs' ~3 V bias
# The receptacles' lane pads the same way (2026-12-09): 0.28 x 2.40 mm pads 0.22 mm apart solve to a 70.5 ohm pair over
# In1.Cu, 119 ohm over In2.Cu (tools/zsolve.py) - -17 -> -27 dB reflected at 4.05 GHz, on both ends of every path
PLANE_VOIDS = {'In1.Cu': [AC_OUT[k] for k in sorted(AC_OUT)]
               + [(rec, r'_ML[0-3]_[PN]$') for rec in ('J401', 'J402', 'J403', 'J404')]}
PLANE_VOID_GUARD = ('In2.Cu', 0.5)    # ... and no In2.Cu track under them (0.5 mm round each pad)
# the straps (east end at rot 270, EQ3 north ... FG0 south), then the west end's
RD_STRAPS = [lib.R('4.7k', 'RD_EQ3', 'GND'), lib.R('4.7k', 'RD_EQ2', '+3V3'), lib.R('4.7k', 'RD_EQ1', '+3V3'),
             lib.R('4.7k', 'RD_FG1', '+3V3'), lib.R('4.7k', 'RD_FG0', 'GND')]
RD_WEST = [lib.R('10k', 'RD_SDA', '+3V3'), lib.R('10k', 'RD_SCL', '+3V3'), lib.R('10k', 'RD_PRSNT_N', 'GND')]
# one 100 nF per VDD pin and 4.7 uF bulk (PI3DPX1203B §7.2); the 6 decoupling caps are flipped to B.Cu
# directly under the VDD pin pads (PIN_CAP_CHIPS -> tools/gen_pcb.py: one cap per pin, the tie pin -> via -> cap
# pad written to tools/build/pin_caps.json), the bulk stays in the open (auto-placement) -- the reference design
# puts the bulk where the plane can reach it, not under a body.
RD_DECOUPLE = [lib.C('100nF', '+3V3') for _ in range(6)]
RD_BULK = lib.C('4.7uF', '+3V3')

# ══ 6. AT32F405 (12 MHz crystal; Port A on OTGHS1, Port B on OTGFS1) ═══════════════════
lib.block(6)
# The shared AT32 (extension_base.AT32_PINS / BoardLib.at32: its pin map, crystal, 12k, BOOT0, SWD and decoupling, the
# same on both boxes; one firmware, PC14 low = Type B), with this board's roles: PA0 COM_HPD (the monitor's HPD), PA4
# RD_PRSNT_N (the PI3DPX1203B's power-down; PA5 free).  Type A uses PB6/PB7, PB10/PB3 and PA8/PB4 (I2C1-3) for the PCs'
# DDC, PA4-PA6 for their HPD and PA15 for its redriver's HPD, which is why BUS_SEL moved off PB10 and MUX2_SB_SEL off
# PB3, and the button off PB7 (2026-12-01).
AC = lib.at32({'10': 'COM_HPD', '14': 'RD_PRSNT_N'}, strap_rail='GND')     # PC14 low: Type B
# COMMON_HPD: 3.3 V Type B HPD passes through cleanly (no divider; 5 V Type A HPD would need one).
# A 100 kOhm pull-down on the MCU-side net ensures a clean logic 0 when the monitor is
# unplugged or switched away (the monitor drives HPD only while attached; a fast-edge
# pull-down on the shared net is invisible to the monitor's driver).
COM_HPD_PULL = lib.R('100k', 'COM_HPD', 'GND')        # placed by MUX 1's common HPD pin (PCB spec)
# AUX sideband (AUX_P/AUX_N): the TMUXHS4612 passes this pair passively (common <-> port),
# exactly like the link lanes.  No series caps on AUX_* -- both the PC GPU and the monitor
# already carry their own internal 100 nF AC-coupling caps and pull-up/down bias resistors.
# The main lanes are AC-coupled at the PI3DPX1203B (block 5).

# ══ 7. Side-mounted button + status LED, mounting holes ═════════════════════════
lib.block(7)
# Side-mounted tactile button: TC-1102N-C-DL-B (XKB Connection, 6x6 mm with bracket, right-angle,
# through-hole).  Pin 2 = BUTTON (AT32 pin 2, PC13, the AT32's own pull-up), pin 1 = GND.
lib.part('SW', 'Switch:SW_Push', 'TC-1102N-C-DL-B',
     'CustomFootprints:TC-1102N_C-DL-B', {'1': 'GND', '2': 'BUTTON'},
     lcsc='C406162', mpn='TC-1102N-C-DL-B')
# Status LED: SK6812SIDE-A, SYS_5V (5 V), its DIN from the AT32's LED_DATA through a 5 V buffer and 100 ohm.
# SK6812SIDE-A: 4.0 V typ / 3.7 V min supply, so 5 V is the right rail (not 3.3 V); decouple at the LED.  Its DIN
# wants 0.7 x VDD = 3.5 V for a high, which a 3.3 V pin never makes, so the KVM's 74AHCT1G125 (TTL inputs, V_IH 2 V,
# kvm/board.py block 15) lifts it, as it does on the KVM.
lib.part('U', '74xGxx:74AHCT1G125', '74AHCT1G125', SOT235,
     {'5': 'SYS_5V', '3': 'GND', '1': 'GND', '2': 'LED_DATA', '4': 'LED_BUF'}, lcsc='C7484', mpn='SN74AHCT1G125DBVR')
lib.C('100nF', 'SYS_5V')
lib.R('100R', 'LED_BUF', 'LED_DIN')
lib.C('100nF', 'SYS_5V')
lib.part('D', 'KVM:SK6812SIDE-A', 'Status LED', 'CustomFootprints:LED_SK6812SIDE-A_4.0x1.6mm',
     {'2': 'SYS_5V', '4': 'GND', '1': 'LED_DIN', '3': None}, lcsc='C5378721', mpn='SK6812SIDE-A')
# The two M3 mounting holes (extension_base.HOLE_POS: both boxes, the same spots)
MOUNT_HOLES = lib.mounting_holes()

BLOCK_TITLES = {
    1: '1. USB-C Port A (USB / LINK, AT32 OTGHS1): connector, TVS, USBLC6, TUSB320LAI, TPS2552',
    2: '2. Power path (TPS2121, 3.3 V buck)',
    4: '4. Video connectors (3 x north PC ports, 1 x south common)',
    5: '5. Video mux (2 x TMUXHS4612) + PI3DPX1203B redriver',
    6: '6. AT32F405 (12 MHz crystal, OTGHS1 + OTGFS1)',
    7: '7. Side-mounted button + status LED, mounting holes',
    8: '8. USB-C Port B (LINK, AT32 OTGFS1 host): connector, TVS, USBLC6, TUSB320LAI, TPS2552',
    9: '9. Power input (power-only USB-C, TPS2121 local-first)',
}

LAYOUT = {1: (20, 30), 8: (20, 140), 2: (20, 250), 4: (350, 30), 5: (350, 330),
          6: (690, 30), 7: (690, 220), 9: (690, 330)}
COLUMN_W = 280.0

NOTES = [
    'Generated by tools/gen_schematic.py from the netlist in that file - edit the generator, not this sheet.',
    'Design rationale: ../extensions_plan.md.  Pin numbers of custom symbols: tools/gen_symbols.py.',
]

def build():
    """Returns the board specs for the generic schematic emitter."""
    return dict(PARTS=PARTS, LAYOUT=LAYOUT, BLOCK_TITLES=BLOCK_TITLES, NOTES=NOTES, FLAGS=['GND', '+3V3', 'VBUS_PWR', 'CC_VDD_A', 'CC_VDD_B'],   # nets with no chip-side power output: +3V3 leaves the buck through its inductor, VBUS_PWR comes from the power jack
                PROJECT=PROJECT, ROOT_UUID=ROOT_UUID, NS=NS, HERE=HERE, OUT=OUT,
                SYSLIB=SYSLIB, PRJLIB=PRJLIB, STUB=STUB, GRID=GRID, COLUMN_W=230.0,
                TITLE='Type B 3:1 Extension Box', DATE='2026-11-29', REV='0.2',
                TEXT_PREFIX='Type B 3:1 Extension Box  -  generated schematic (see extensions_plan.md)')

# ══ PCB spec (build_pcb) ════════════════════════════════════════════════════════
# Layout (2026-12-01): the high-speed chain owns the west and the north; everything else (USB-C ports, AT32, power
# block, LED, button) lives in the south-east.  70 x 64 mm, origin (100, 100).  Main parts and every
# passive near a lane are hand-placed below; the remaining passives auto-place radially from the pin they serve,
# never inside KEEP_FREE (the plugs' front and the lane corridors).  tools/check_lanes.py --board typeB counts what this
# placement asks of the router: lanes that cross each other, pairs that need a P/N twist.

X0, Y0, W, H = 100.0, 100.0, 70.0, 64.0
X1, Y1 = X0 + W, Y0 + H
VIA_GAP = 0.6 + 2 * 0.15 + 0.2   # bare laminate between a chip's pad and its B.Cu cap's pad: the tie via (0.6) and
#                                  its clearance both sides, as on the KVM (was 0.35: every pin-cap tie was skipped)
# the redriver's caps further out (2026-12-01): their tie vias sit RD_VIA_DY from its centre, between the fanned-out
# lane pairs, and each cap's +3V3 pad behind its via - 2.0 mm of laminate between the VDD pin and the cap's pad
PIN_CAP_VIA_GAP = {RD_REF: 2.0}

# Receptacles (XDPF-0205-20S datasheet, recommended PCB layout): the PCB edge 13.56 mm from the signal pads' centres,
# i.e. at footprint y +8.87, with the connector's face 1.0 mm beyond it; a 1.40 mm hole for the locating peg.  Until
# 2026-12-01 the face sat flush with the edge (origin 9.87 mm in).
TB_EDGE = 8.87
TB_N_Y = Y0 + TB_EDGE      # rot 180: the north receptacles' origin
TB_S_Y = Y1 - TB_EDGE      # rot 0: the monitor receptacle's origin
# Plug pitch: 25 mm between the PC receptacles (2026-12-01; was 20 mm, 2.2 mm between the bodies).  Latching cable plugs
# are commonly 19-22 mm wide, so 25 mm leaves room for two side by side; it is the most a 70 mm board takes (1.1 mm
# from each side edge).
PC_X = EB.PC_X     # shared with Type A (both are 25 mm apart, ~1.1 mm from each side edge)
USB_C_S_Y = 160.50   # rot 0, face flush at y = 164 (courtyard 9.5 mm deep)
LED_S_Y = 162.36     # side-emitting LED, lens faces south, face flush at y = 164
# side-mounted button (JLC's pattern, 2026-12-01): contacts 1.25 mm south of the origin, the cover's face 2.40 mm in
# front of them (EasyEDA's model), so the face sits 0.15 mm inside the south edge and the actuator (8.85 mm in front
# of the contacts) reaches 5.2 mm past it, through the box's wall
BTN_S_Y = 164.0 - 0.15 - 1.25 - 2.40
BTN_X = 165.0        # the bracket's legs' pads (x +-3.5, 2.2 mm) end 0.4 mm inside the east edge (the button's 0.2 rule)

# The lane column.  At rot 180 a receptacle's signal pads 1-12 lie at origin x - 4.75 ... + 0.75 (pin 1 west), at rot 0
# the monitor's at x - 0.75 ... + 4.75 (pin 1 east); the muxes' channels sit 2.8 mm wide round their centre on the
# common side, the PI3DPX1203B's lanes at -2.0 ... +2.0 at rot 270.  So MUX 1, the redriver, the output caps and the
# monitor receptacle (origin 109.5) share one centre line, LANE_X: straight down.  PC A comes down into MUX 1's port A
# (its west half), MUX 2 sits under PC B and takes PC C from the east into its port B, and its common side runs west
# into MUX 1's port B (the east half): the three bundles never meet.
LANE_X = EB.LANE_X     # shared centre line: MUX 1, the redriver, the output caps and the monitor receptacle
MON_X = EB.MON_X       # (origin 109.5) sit on it
MUX1_Y = EB.MUX1_POS[1]
MUX2_XY = (EB.MUX2_POS[0], EB.MUX2_POS[1])
# the redriver 7.0 mm under MUX 1, the output caps 6.1 mm under it.  2026-12-01: 1.0 and 2.1 mm further than before - the
# VDD ties' vias between the lane pairs (TIE_VIAS) need the pairs fanned out to RD_FAN_PITCH at the via rows, and at
# 3.1 mm from MUX 1's common pins the inputs had no room to fan out and swing back into the mux's 0.8 mm pitch
# (ML3: 0.45 mm out, 1.05 mm back), the outputs none to go on to the caps' 2.5 mm pitch behind their vias
RD_XY = (LANE_X, 137.5)
CAP_OUT_Y = 143.6
# coupling caps, rot 270 (pad 1 north): pairs west to east ML3 ... ML0, N west of P, 1.2 mm apart (1.1 left 0.09 mm
# between the courtyards), pairs 2.5 mm apart
AC_PLACE = {}
for _j, _lane in enumerate((3, 2, 1, 0)):
    _cx = LANE_X + (_j - 1.5) * 2.5
    for _leg, _dx in (('N', -0.6), ('P', 0.6)):
        AC_PLACE[AC_OUT[_lane, _leg]] = (_cx + _dx, CAP_OUT_Y, 270)
_mux1, _mux2 = MUX_REFS
_rx, _ry = RD_XY

REC_POS = {'J401': (PC_X[0], TB_N_Y, 180), 'J402': (PC_X[1], TB_N_Y, 180), 'J403': (PC_X[2], TB_N_Y, 180),
           'J404': (MON_X, TB_S_Y, 0)}
PLACEMENT = {
    # north: the PC receptacles (Port A west, Port B centre, Port C east); south-west: the monitor's
    'J401': (PC_X[0], TB_N_Y, 180), 'J402': (PC_X[1], TB_N_Y, 180), 'J403': (PC_X[2], TB_N_Y, 180),
    'J404': (MON_X, TB_S_Y, 0),
    # each receptacle's video ESD in a row right behind its pads (extension_base esd_place)
    **{r: xy for j, (_p, esds) in VIDEO_ESD.items() for r, xy in EB.esd_place('B', REC_POS[j], esds).items()},
    # (the LED and the button: on the east edge since 2026-12-02, extension_base.east_placement)
    # the M3 holes in the corridor east of the west receptacles, 4 mm in from the north / south edge
    **dict(zip(MOUNT_HOLES, EB.HOLE_POS)),
    # the lane column (rot 0 muxes: ports north, common south; the PI3DPX1203B at rot 270: inputs north)
    _mux1: (LANE_X, MUX1_Y, 0), _mux2: (MUX2_XY[0], MUX2_XY[1], 0), RD_REF: (_rx, _ry, 270),
    **AC_PLACE,
    # (each mux's 100 nF: on B.Cu under its VCC pin 36 since 2026-12-01, PIN_CAP_CHIPS)
    # the PI3DPX1203B (2026-12-01): its VDD pins sit between the lane pairs (rot 270: 9 / 6 / 3 north at x -1.2 / 0 /
    # +1.2, 19 / 22 / 25 south).  Each 100 nF cap is flipped to B.Cu under its pin pad (PIN_CAP_CHIPS) with the
    # pin's own via in the bare-laminate gap between the chip's pad and the cap's pad - the tie is fixed copper,
    # so the lanes route around it (TIE_VIAS, LANE_WPS).
    # The 4.7 uF bulk west of MUX 1's VCC pin 36, pad 1 (+3V3) south: left to the placer, it slid 0.55 mm north once
    # the mux's 100 nF went to B.Cu and closed PORT_A ML3's way out of pin 35 (2026-12-01)
    # 2026-12-01 (run 6): 1.4 mm north-west, out of the pocket MUX 1's AUX- escapes use (_mux_escapes)
    RD_BULK: (LANE_X - 5.9, MUX1_Y - 0.9, 0),
    # Between them the straps: SDA / SCL / PRSNT# west (pins 12 / 13 / 14), EQ3 ... FG0 east (pins 32 ... 28).
    # The GND thermal pad (pin 33) lands in its own 4x2 via array (EP_PADS).
    # the straps in a column beside their pins, lying flat with the signal pad to the chip, in the pins' own order
    # (2026-12-01): in a row going away from the chip, every line to a farther resistor passed the nearer ones - some
    # between a resistor's own pads - and RD_FG1, in the middle, found no way at all (run 5).  East: pins 32 ... 28
    # (EQ3 ... FG0) north to south round the chip's centre line; west: pins 12 / 13 / 14 (SDA / SCL / PRSNT#)
    **{r: (_rx + 5.2, _ry + (k - 2) * 1.15, 0) for k, r in enumerate(RD_STRAPS)},
    **{r: (_rx - 5.2, _ry - 0.4 + (k - 1) * 1.15, 180) for k, r in enumerate(RD_WEST)},
    # the PCs' HPD pull-downs beside the mux HPD pins (12 / 13, the south side's east end), off the lanes: PC A's
    # east of MUX 1's common pins, PC B's and PC C's east of MUX 2's
    # PC A's (2026-12-02) at the end of PORT_A_HPD's planned escape (_mux_escapes: pin 12 -> via 3.7 / 3.95 from the
    # mux), its signal pad west, a planned stub from that via: beside the pins (x +5.6, y +2.2) it was walled in by
    # MUX1_AB_SEL north, COM_AUX_P west and its own GND pad's vias south - PORT_A_HPD unrouted in three Type B runs
    PORT_HPD_PULLS[0]: (LANE_X + 5.1, MUX1_Y + 3.5, 0),     # 0.45 mm north of the via: R506's courtyard (y >= 134.69)
    COM_HPD_PULL: (LANE_X + 7.0, MUX1_Y + 2.2, 90),     # the monitor's HPD pull-down, on its way to J404 and PA0
    PORT_HPD_PULLS[1]: (MUX2_XY[0] + 4.4, MUX2_XY[1] + 2.4, 90),
    PORT_HPD_PULLS[2]: (MUX2_XY[0] + 5.8, MUX2_XY[1] + 2.4, 90),
    # the LED's 5 V data buffer beside the LED
    'U701': EB.U701_POS,
    # ── the east half: two USB-C port macros on the south edge, the power court north of them (extension_base
    # east_placement: shared with Type A, every part of it at this board's spots)
    **EB.east_placement(PP, PW),
    # the AT32 court with its crystal and its passives (extension_base.at32_placement, shared)
    **EB.at32_placement(AC, MUX_PULLS),
}


# Auto-placed passives: caps by their IC pins (PIN_CAP pass for the AT32), resistors radially - outside KEEP_FREE.
# Decoupling on B.Cu under or right beside the supply pin it serves (2026-12-01, the user; the KVM's way): the
# redriver's six VDD pins, the AT32, both muxes, both CC controllers and the LED buffer
PIN_CAP_CHIPS = (RD_REF, 'U601', MUX_REFS[0], MUX_REFS[1], 'U101', 'U801', 'U701')
POWER_NETS = {'GND', '+3V3', 'SYS_5V', 'CC_VDD_A', 'CC_VDD_B'}     # the supplies a cap decouples (tools/gen_pcb.py)
# Under the body (the AT32, as on the KVM) or right beside the pin, outward (the rest: no room under their bodies - the
# small packages, and the redriver's thermal-pad via array)
PIN_CAP_OUTWARD = {RD_REF, MUX_REFS[0], MUX_REFS[1], 'U101', 'U801', 'U701'}
PIN_CAP_UNDER = (1.5, 1.7, 1.9, 2.1, 2.3, 2.5, 2.7)
PIN_CAP_OUT = (1.05, 1.25, 1.45, 1.7, 2.0, 2.4, 2.9)
PIN_CAP_OUT_OK = True
PIN_CAP_STICK = 4.0          # how far a cap may stick out beyond the body edge (mm): the cap sits out past the pin
                             # (toward the lanes) so the two-in-line arrangement (north + south, shared GND) fits
PIN_CAP_SPREAD = 1.6         # min pitch between the columns of caps along the chip edge, mm (the pins sit 1.2 mm apart,
                             # too tight for the cap courtyard + GAP) - caps are moved a bit away from the pin
PIN_FIRST = set()
# every two-pad part turned so its signal (or a cap's supply) pad faces the chip pin it serves (gen_pcb FACE_PINS,
# 2026-12-01, the user); a pull-up's other end sits on one of these rails or POWER_NETS, which point nowhere
FACE_RAILS = ('VBUS_A', 'VBUS_B')
ESCAPE_RING = {'U601': 4.6}
SPREAD = {'U601': 0.5}
# the mux enable / select pulls are the AT32's lines: beside it, not in the lanes round the muxes
ANCHOR_REF = {r: 'U601' for r in MUX_PULLS}
# The DP lanes' ways (x0, y0, x1, y1): the plugs' front (the receptacles and 2 mm in front of their pads, the whole
# north band), PC A's way down to MUX 1, PC B's and PC C's way to MUX 2, MUX 2's way west to MUX 1, and the column from
# MUX 1 down to the monitor receptacle (the redriver, the output caps, the fan-in to J404).
LANE_AREAS = [
    (X0, Y0, X1, TB_N_Y + 7.9),                                       # receptacles + their pads' fan-out
    (PC_X[0] - 6.0, TB_N_Y + 7.9, LANE_X + 0.2, MUX1_Y - 1.4),        # PC A down to MUX 1
    (PC_X[1] - 6.0, TB_N_Y + 7.9, PC_X[2] + 1.5, MUX2_XY[1] - 1.4),   # PC B / PC C to MUX 2
    (LANE_X - 0.2, MUX2_XY[1] + 1.4, MUX2_XY[0] + 2.0, MUX1_Y - 1.4),  # MUX 2 west to MUX 1
    (LANE_X - 6.0, MUX1_Y + 1.4, LANE_X + 5.0, RD_XY[1] - 1.9),       # MUX 1 -> redriver
    (LANE_X - 6.0, RD_XY[1] + 1.9, LANE_X + 5.0, TB_S_Y - 4.0),       # redriver -> output caps -> J404
]
# ... and the lane chips' own bodies, where the lanes reach their pins
LANE_BODIES = [
    (LANE_X - 3.6, MUX1_Y - 1.6, LANE_X + 3.6, MUX1_Y + 1.6),                          # MUX 1
    (MUX2_XY[0] - 3.6, MUX2_XY[1] - 1.6, MUX2_XY[0] + 3.6, MUX2_XY[1] + 1.6),          # MUX 2
    (RD_XY[0] - 3.4, RD_XY[1] - 1.9, RD_XY[0] + 3.4, RD_XY[1] + 1.9),                  # the redriver
]
# Inner-layer routing (2026-12-01, the user: "we can allow inner copper use for where no DP data lanes go", "both inner
# copper planes are legal", "since we have all signals on F copper, we can allow full B and In2 routing where we have
# signals for DP too"): slow signals and power may run on In1.Cu and In2.Cu - per layer 'allow' (None: the whole board)
# and 'deny' rectangles (x0, y0, x1, y1), deny winning.  Every lane runs on F.Cu over In1.Cu, its reference plane, so
# In1.Cu stays whole under the lanes' ways and the lane chips, and In2.Cu (B.Cu's reference) and B.Cu are free
# everywhere.  tools/route.py also keeps In1.Cu clear for 0.6 mm either side of every F.Cu pair line actually routed
# (and In2.Cu under any B.Cu one: keep_inner_under_lanes)
INNER_ROUTING = {
    'In1.Cu': dict(allow=None, deny=LANE_AREAS + LANE_BODIES),
    'In2.Cu': dict(allow=None, deny=[]),
}
# No auto-placed part in the lanes' ways (LANE_AREAS) nor in each USB-C port's D+/D- corridor
KEEP_FREE = LANE_AREAS + EB.USB_CORRIDORS
KEEP_FREE_CIRCLES = []
EP_KEEPOUT = {}
MACRO_TWINS = {1: [(8, PORT_X[8] - PORT_X[1])]}     # Port A's auto-placed passives, copied to Port B
HORIZONTAL_FIRST = set()
FAB_REF_PREFIX = ('',)

# The pick-and-place and fab files only want real parts, not the 5 V test pads (none here).

TITLE_NAME = 'Type B 3:1 Extension Box'
TITLE_COMMENT = 'Stack-up JLC04161H-3313, impedance controlled (Type B lanes 100 ohm differential), ENIG'

SILK_TEXT = EB.silk_text(PC_X, MON_X)

# The logos (gen_pcb.py place_logos; on the routed board: gen_pcb.py --badge --board NAME).  Added after routing
# (2026-12-03), so no no-via rule area as on the KVM: the OpenDynKVM logo sits over tented vias (the spot with the
# fewest, clear of pads, parts and silk), the OSHW logo beside it.  Same spots on Type A and Type B.
LOGOS = [('LOGO1', 'CustomFootprints:OpenDynKVM_Logo_14mm_SilkScreen', (123.0, 123.0), None),
         ('LOGO2', 'Symbol:OSHW-Logo2_7.3x6mm_SilkScreen', (149.5, 118.25), None)]
# check_lanes.py: the high-speed nets (100 ohm differential pairs)
HS_NETS = r'(PORT_[ABC]|MUX2_COM|COM|RD_OUT|MON)_ML[0-3]_[PN]$'
# check_spacing.py --board typeB: parts that sit flush with an edge on purpose (receptacles, the side LED and button)
EDGE_PARTS = {'J101', 'J801', 'J901', 'J401', 'J402', 'J403', 'J404', 'D701', 'SW701'}


def build_pcb():
    return dict(MODELS_3D=MODELS_3D, X0=X0, Y0=Y0, W=W, H=H, EDGE_MIN=EDGE_MIN, GAP=GAP,
              X1=X1, Y1=Y1, PLACEMENT=PLACEMENT, KEEP_FREE=KEEP_FREE,
              KEEP_FREE_CIRCLES=KEEP_FREE_CIRCLES, PIN_CAP_CHIPS=PIN_CAP_CHIPS,
              PIN_CAP_UNDER=PIN_CAP_UNDER, PIN_CAP_OUT=PIN_CAP_OUT, PIN_CAP_OUT_OK=PIN_CAP_OUT_OK,
              PIN_CAP_STICK=PIN_CAP_STICK, PIN_CAP_SPREAD=PIN_CAP_SPREAD, PIN_CAP_OUTWARD=PIN_CAP_OUTWARD,
              VIA_GAP=VIA_GAP, PIN_CAP_VIA_GAP=PIN_CAP_VIA_GAP, FACE_PINS=True, FACE_RAILS=FACE_RAILS,
              PIN_FIRST=PIN_FIRST, ESCAPE_RING=ESCAPE_RING, SPREAD=SPREAD,
              ANCHOR_REF=ANCHOR_REF, EP_KEEPOUT=EP_KEEPOUT, MACRO_TWINS=MACRO_TWINS, POWER_NETS=POWER_NETS,
              HORIZONTAL_FIRST=HORIZONTAL_FIRST, FAB_REF_PREFIX=FAB_REF_PREFIX,
              DRC_RULES=DRC_RULES, STACKUP_NAME=STACKUP_NAME, STACKUP=STACKUP,
              SILK_TEXT=SILK_TEXT, LOGOS=LOGOS, HW_VERSION=HW_VERSION, VERSION_AT=VERSION_AT,
              PLANE_VOIDS=PLANE_VOIDS, PLANE_VOID_GUARD=PLANE_VOID_GUARD, TITLE_NAME=TITLE_NAME, TITLE_COMMENT=TITLE_COMMENT,
              SCH=os.path.join(HERE, 'typeB.kicad_sch'),
              PCB=os.path.join(HERE, 'typeB.kicad_pcb'),
              FPLIBS={'CustomFootprints': os.path.join(HERE, 'CustomFootprints.pretty')},
              ESP_AT=(0.0, 0.0), ANT_KEEPOUT=(0.0, 0.0, 0.0, 0.0),
              HUB_PIN_CAPS=(), HUB_TIE_OUT=0.0, HUB_TIE_GAP=0.0, HUB_PIN_CAPS_SKIP=set())


def _bundle_rows():
    """Each lane's planned row (2026-12-01): the two S-bends between the muxes come from the base
    (extension_base.mux_bundle_rows: mux channel c carries lane 3 - c here), the redriver's rows are this board's."""
    S = (0, 1)
    g = lambda v: round(v / 0.05) * 0.05
    rows = EB.mux_bundle_rows(lambda seg, c: f'{seg}_ML{3 - c}_P', MUX_REFS)
    # PC C's ML3 row (the northern one) ends under J403's pin-1 package, 0.5 mm below the slow lines' far pins: for its
    # last 1 mm it steps 0.4 mm south, its N line 0.17 mm clear of PORT_C_AUX_N's via (ESD_AUX_DROP, 2026-12-08), and
    # ML2's row 0.1 mm a millimetre before it - 0.24 mm of laminate between the two for the last 3 mm to the packages,
    # the rows' 0.54 mm everywhere west of x 150.5
    for net, dy, back in (('PORT_C_ML3_P', 0.4, 1.0), ('PORT_C_ML2_P', 0.1, 2.0)):
        ref, ((xa, y, L, d), (xb, _, _, _)) = rows[net]
        rows[net] = (ref, [(xa, y, L, d), (xb - back, y, L, d), (xb - back + 1.0, g(y + dy), L, d)])
    # The redriver's inputs (COM, from MUX 1) and outputs (RD_OUT, to the AC caps), heading south, ML3 west ... ML0
    # east: each lane passes its via row (RD_VIA_DY from the chip's centre) centred between two VDD tie vias
    # (TIE_VIAS), and runs straight for RD_LEAD past the redriver's escape points (0.5 mm out from the pins) and
    # 0.4 mm before MUX 1's (0.625 mm out) - turned right at an escape point, where the two lines still converge
    # from the pins' 0.4 mm pitch, the pair folded ("lines only 0.152 mm apart", the outer lanes' 0.45 mm jog), and
    # left to itself ML3 found no way back into the mux beside ML2 (2026-12-01)
    mux1_bottom = MUX1_Y + 1.525 + 0.625 + 0.4
    for lane in range(4):
        k = lane - 1.5
        fan, pin, mux = g(_rx - k * RD_FAN_PITCH), g(_rx - k * 1.2), g(LANE_X - k * 0.8)
        rows[f'COM_ML{lane}_P'] = (MUX_REFS[0], [(mux, g(mux1_bottom), 0, S), (fan, g(_ry - RD_VIA_DY), 0, S),
                                                 (pin, g(_ry - 1.39 - 0.51 - RD_LEAD), 0, S)])
        rows[f'RD_OUT_ML{lane}_P'] = (RD_REF, [(pin, g(_ry + 1.39 + 0.51 + RD_LEAD), 0, S),
                                               (fan, g(_ry + RD_VIA_DY), 0, S)])
    return rows




def _mux_escapes():
    """The muxes' sideband and control pins (2026-12-01): the side pins and MUX 2's control pins from the base
    (extension_base.mux_side_escapes; AUX- on the west side, AUX+ on the east), the HPD pins (12 / 13 / 14, the south
    side's east end) here - Type A leaves them open."""
    out = EB.mux_side_escapes(aux_minus=(('MUX2_COM_AUX_N', 'PORT_A_AUX_N', 'COM_AUX_N'),
                                         ('PORT_C_AUX_N', 'PORT_B_AUX_N', 'MUX2_COM_AUX_N')),
                              aux_plus=(('MUX2_COM_AUX_P', 'PORT_A_AUX_P', 'COM_AUX_P'),
                                        ('PORT_C_AUX_P', 'PORT_B_AUX_P', 'MUX2_COM_AUX_P')),
                              control=('MUX_EN', 'MUX2_AB_SEL', 'MUX2_SB_SEL'))
    # MUX 2's HPD pins step south-east, clear of the ML0 lane (pins 10 / 11) and of the HPD pull-downs; MUX 1's COM ML0
    # lane fans *east* under its HPD pins towards the redriver, so those vias step south-east along the lane's 45-degree
    # run, each at least 0.68 mm from its centre line (run 7: PORT_A_HPD unrouted)
    for (mx, my), hpd in ((MUX2_XY, [('PORT_B_HPD', [(1.8, 1.525), (1.8, 3.4), (1.95, 3.75)]),
                                     ('PORT_C_HPD', [(2.2, 1.525), (2.2, 2.85), (2.8, 3.05)]),
                                     ('MUX2_COM_HPD', [(2.6, 1.525), (2.6, 1.95), (3.4, 2.25)])]),
                          ((LANE_X, MUX1_Y), [('COM_HPD', [(2.6, 1.525), (2.6, 1.8), (3.4, 2.1)]),
                                              ('MUX2_COM_HPD', [(2.2, 1.525), (2.2, 2.25), (3.0, 3.05), (3.5, 3.05)]),
                                              ('PORT_A_HPD', [(1.8, 1.525), (1.8, 2.35), (3.1, 3.65), (3.7, 3.95)])])):
        for net, pts in hpd:
            out.append((net, [('seg', (round(mx + a, 3), round(my + b, 3), round(mx + c, 3), round(my + d, 3), 0.15, 0))
                              for (a, b), (c, d) in zip(pts, pts[1:])]
                        + [('via', (round(mx + pts[-1][0], 3), round(my + pts[-1][1], 3)))]))
    # MUX 1's control pins (1 EN / 2 AB_SEL / 3 SB_SEL, the south side's west end) - planned since 2026-12-08: the COM ML3
    # pair (pins 4 / 5) sweeps south-west under them to the redriver, so there is room for one line per pin, not for the
    # router's own tries (run 2 of the ESD chain: AB_SEL and SB_SEL ripped each other and COM_AUX_N up for ever, AB_SEL
    # left unrouted).  The shapes are those of the last fully routed board (debug/typeB-before-esd-chain): EN 0.45 mm
    # west into a via north-west of the pin (B.Cu north), AB_SEL south and west along the strip above the pair's turn,
    # then north-west past the AUX- vias to its via, SB_SEL 45 degrees down parallel to the pair (0.42 mm from ML3_N's
    # centre line) to a via west of the redriver.
    out += [(net, [('seg', (round(mx + a, 3), round(my + b, 3), round(mx + c, 3), round(my + d, 3), 0.15, 0))
                   for (a, b), (c, d) in zip(pts, pts[1:])] + [('via', (round(mx + pts[-1][0], 3), round(my + pts[-1][1], 3)))])
            for (mx, my), net, pts in (((LANE_X, MUX1_Y), 'MUX_EN', [(-2.6, 1.6), (-3.05, 1.6)]),
                                       ((LANE_X, MUX1_Y), 'MUX1_AB_SEL', [(-2.2, 1.525), (-2.2, 1.9), (-2.6, 2.25),
                                                                          (-5.1, 2.25), (-6.9, 0.45), (-6.9, 0.2)]),
                                       ((LANE_X, MUX1_Y), 'MUX1_SB_SEL', [(-1.8, 1.525), (-1.8, 2.35), (-4.2, 4.75)]))]
    # PC A's HPD pull-down sits at the end of its escape (PORT_HPD_PULLS[0], pad 1 0.51 mm west of its centre, 0.45 mm
    # north of the via): the stub from the via 45 degrees up and east into that pad
    mx, my = LANE_X, MUX1_Y
    out.append(('PORT_A_HPD', [('seg', (round(mx + 3.7, 3), round(my + 3.95, 3), round(mx + 4.15, 3), round(my + 3.5, 3),
                                        0.15, 0)),
                               ('seg', (round(mx + 4.15, 3), round(my + 3.5, 3), round(mx + 5.1 - 0.51, 3), round(my + 3.5, 3),
                                        0.15, 0))]))
    return out


# The VDD ties' vias (2026-12-01).  Each decoupling cap on B.Cu is tied to its pin by fixed copper laid before the lanes
# (tools/route.py pin_cap_links: pin -> F.Cu -> via -> B.Cu -> cap pad); where the router picked the via's spot itself
# it closed a lane in.  So these spots are planned:
#  * the PI3DPX1203B's VDD pins (9 / 6 / 3 north, 19 / 22 / 25 south) sit between the lane pairs at 0.4 mm pitch: the
#    pairs are 1.2 mm apart there, and a pair (0.46 mm) plus a via (0.6) plus clearance (2 x 0.15) needs 1.36.  The
#    lanes leave the pins straight to their escape points 0.5 mm out and on for RD_LEAD, so the vias go RD_VIA_DY from
#    the chip's centre, 1.2 mm past the escape points (at 0.4 mm past them they sat in the pairs' way: "leg 1 ->
#    (113.3, 134.6)", the pair had 0.4 mm to move 0.45 sideways); the middle one in line with pin 6 / 22, the outer two
#    1.5 mm from it (0.3 mm outward of
#    pins 9 / 3, 19 / 25), and the pairs fan out to RD_FAN_PITCH in between: each pair centre 0.75 mm from its vias
#    (0.22 mm of laminate, 0.15 needed), the pairs beside the middle via moving 0.15 mm sideways, the outer two
#    0.45 mm (a waypoint per lane in _bundle_rows).  The caps sit behind their vias (PIN_CAP_VIA_GAP)
#  * each mux's VCC pin 36 (the west side, between PORT_A/PORT_B ML3_N on pin 35 and GND on 37): the via 0.9 mm west of
#    the pin and 0.2 mm south of it, so ML3_N turns north in front of pin 35 as it did before the cap left F.Cu - the
#    router's own spot (0.2 mm north) closed it in
RD_VIA_DY = 3.1
RD_LEAD = 0.25       # straight run past the redriver's escape points before a lane turns
RD_FAN_PITCH = 1.5
# The outer two ties per side leave their pin straight to the escape row (0.5 mm out) and only then turn to their via
# (vx, vy, knee x, knee y): run straight from the pin to the via, pin 9's tie slanted 0.3 mm west into ML3's lead and
# left the pair 0.005 mm over its clearance at the lead waypoint - too little for the router's 0.05 mm grid (run 16)
TIE_VIAS = {
    **{f'{RD_REF}.{pin}': (_rx + dx, _ry + sy * RD_VIA_DY, _rx + px, _ry + sy * 1.9)
       for sy, side in ((-1, (('9', -1.5, -1.2), ('6', 0.0, 0.0), ('3', 1.5, 1.2))),
                        (1, (('19', -1.5, -1.2), ('22', 0.0, 0.0), ('25', 1.5, 1.2))))
       for pin, dx, px in side},
    **EB.shared_tie_vias(MUX_REFS),     # each mux's VCC pin 36
}


def _esd_refs(rec):
    """A receptacle's lane ESD packages (where its lanes now start)."""
    return tuple(r for r, c in VIDEO_ESD[rec][1] if c in EB.ESD_LANE_SLOTS)


def _esd_attach():
    """Each slow line's way through its ESD channel (route_spec esd_attach): {net: (receptacle pad, near ESD pad, far
    ESD pad)}.

    A slow line on a spare channel crosses the package only (extension_base esd_stubs: from the near-row IO pin 5/4/2/1,
    which faces the receptacle, to the far-row NC pin 6/7/9/10 opposite it, which faces the board), so the router
    builds the rest as a chain: the receptacle pad joins the near pad only, everything else the far pad only - never
    a T on the stub, the other pad or the other side's copper (tools/route.py route_net)."""
    g = EB.REC_GEOM['B']
    spare = g['spare']
    out = {}
    for j, (pins, esds) in VIDEO_ESD.items():
        for ref, c in esds:
            for j2 in range(-2, 3):
                s = c + j2
                net = EB.esd_slot_net(pins, s, spare)
                if not net or 'ML' in net or net.endswith('_5V'):
                    continue
                near = (5, 4, 3, 2, 1)[j2 + 2]
                if near != 3:
                    rec = next(p for p, n in pins.items() if n == net)
                    out[net] = (f'{j}.{rec}', f'{ref}.{near}', f'{ref}.{11 - near}')
    return out


# HPD and AUX- through the pin-1 package's spare channels (slots -3 / -2, near pins 5 / 4), planned (2026-12-08).  Their
# receptacle pins (18 / 17) sit at the row's other end, 10-11 mm away, and esd_attach makes each line one chain through
# its channel, so routed freely the receptacle-side bridges took turns walling each other out (PORT_A_HPD,
# PORT_B_HPD / _AUX_N ripped up for each other until the pass gave up, 2026-12-08 runs 1 and 2).  In receptacle-local mm
# (pin p at x = pad1_x - 0.5 (p - 1), +y towards the receptacle, near row esd_y + 0.4, far row esd_y - 0.4):
#   * at the package, on every receptacle: HPD's near pin 5 is the outer pin and leaves sideways to a via beside the
#     package; AUX-'s near pin 4 sits between it and GND pin 3, whose tie runs north to the shell leg, so it leaves north
#     into the pocket that tie walls in (via 0.50 mm from the tie, 0.56 mm from pin 5's corner);
#   * on the PC receptacles (ESD_SLOW_FULL) the whole bridge from the receptacle pin, on B.Cu along the row under the
#     lane stubs: AUX- straight from its pin's via (0.61 mm past the pin, 0.36 from its pad) 0.25 mm in front of the near row,
#     HPD from a via 45 degrees past pin 19's corner, under the package between the two rows - AUX- ends first (pin 17),
#     HPD passes 0.55 mm south of its via to pin 18.  (The monitor's own lines route from the ends: they did.)
#   * PC B's HPD (ESD_HPD_RETURN): its board side back along the row, 0.6 mm south of the far row, to a via at pin
#     20's end - routed from the far pad instead, it crossed MUX 2's west side diagonally to the HPD pin on the mux's
#     south-east corner and walled PORT_C_AUX_N out of MUX 2's AUX- pins (2026-12-08 run 2); from the row's east end
#     it drops to that corner as it did before the chain rule.  The run ends on B.Cu without a via: the router
#     carried on along B.Cu from one and left it joined on that layer only (KiCad via_dangling, 2026-12-08 run 5).
#   * PC C's AUX- (ESD_AUX_DROP): straight down from its far pin 7 to a via 0.68 mm south of the far row (0.40 mm from
#     the pin itself - a via keeps 0.35 from any SMD pad -, 0.50 from GND pin 8's corner, 0.56 from HPD's far pin 6) -
#     J403's lanes come in from the west under the package row (MUX 2 is west of it), and the ML3 row 0.5 mm below the
#     far pins left pin 7 walled in by HPD's pin 6 and GND pin 8 (2026-12-08 run 3: "no rippable blockers", the only
#     net left; on the board before the chain rule the far pin was a dead-end stub, the line joined at the near pad).
#     _bundle_rows drops the ML3 row 0.4 mm south under the package, and ML2's 0.1 mm.  Its AUX+ likewise (slot 13,
#     far pin 6 of the pin-11 package): down and 0.3 mm west to a via 0.98 mm south of the far row, the spot run 3 routed
#     it to - in run 4 the GND fan-out of the shell pins took it first ("no rippable blockers for PORT_C_AUX_P").
ESD_SLOW_FULL = ('J401', 'J402', 'J403')
ESD_HPD_RETURN = ('J402',)
ESD_AUX_DROP = ('J403',)


def _esd_slow_lines():
    """The planned HPD / AUX- copper above as fixed copper (route_spec lane_stubs, laid before the lanes): [(net, items)]."""
    g = EB.REC_GEOM['B']
    x = lambda s: g['pad1_x'] - 0.5 * (s - 1)
    yn, yf, yp = g['esd_y'] + 0.4, g['esd_y'] - 0.4, g['pad_end'] + 0.15      # near row, far row, inside a pin's end
    xh, xa, x17, x18 = x(-3), x(-2), x(17), x(18)
    out = []
    for j, (pins, _esds) in VIDEO_ESD.items():
        def run(L, *pts, j=j):
            p = [EB._rec_xy(REC_POS[j], *q) for q in pts]
            return [('seg', (*a, *b, 0.15, L)) for a, b in zip(p, p[1:])]

        def via(q, j=j):
            return ('via', EB._rec_xy(REC_POS[j], *q))
        hpd = run(0, (xh, yn), (xh + 0.7, yn)) + [via((xh + 0.7, yn))]
        aux = run(0, (xa, yn), (xa, yn + 0.65), (xa + 0.1, yn + 0.75)) + [via((xa + 0.1, yn + 0.75))]
        if j in ESD_SLOW_FULL:
            hpd += (run(1, (xh + 0.7, yn), (xh + 0.4, yn - 0.3), (x18, yn - 0.3), (x18 - 0.45, yp - 0.71))
                    + [via((x18 - 0.45, yp - 0.71))] + run(0, (x18 - 0.45, yp - 0.71), (x18, yp - 0.26), (x18, yp)))
            aux += (run(1, (xa + 0.1, yn + 0.75), (xa - 0.4, yn + 0.25), (x17, yn + 0.25))
                    + [via((x17, yn + 0.25))] + run(0, (x17, yn + 0.25), (x17, yp)))
        out += [(pins['18'], hpd), (pins['17'], aux)]
        if j in ESD_HPD_RETURN:
            # (the receptacles sit 0.02 mm off the router's 0.05 mm grid: a run ending without a via ends on a grid point,
            # where the router's own track starts - else check_copper sees the planned end as a stub, 2026-12-08 run 6)
            def on_grid(L, j=j):
                hpd_ret = run(1, (xh + 0.1, yf - 0.6), (x(20), yf - 0.6))
                x1, y1 = hpd_ret[-1][1][2:4]
                gx, gy = round(round(x1 / 0.05) * 0.05, 3), round(round(y1 / 0.05) * 0.05, 3)
                return [('seg', (x1, y1, gx, gy, 0.15, L))] if (gx, gy) != (x1, y1) else []
            out.append((pins['18'], run(0, (xh, yf), (xh + 0.7, yf)) + [via((xh + 0.7, yf))]
                        + run(1, (xh + 0.7, yf), (xh + 0.1, yf - 0.6), (x(20), yf - 0.6)) + on_grid(1)))
        if j in ESD_AUX_DROP:
            out.append((pins['17'], run(0, (xa, yf), (xa, yf - 0.68)) + [via((xa, yf - 0.68))]))
            x13 = x(13)
            out.append((pins['15'], run(0, (x13, yf), (x13, yf - 0.2), (x13 + 0.15, yf - 0.35), (x13 + 0.15, yf - 0.83),
                                        (x13 + 0.3, yf - 0.98)) + [via((x13 + 0.3, yf - 0.98))]))
    return out


def route_spec():
    """The router's spec for this board (tools/route.py --board typeB)."""
    return dict(
        PCB=os.path.join(HERE, 'typeB.kicad_pcb'), HS_NETS=HS_NETS,
        lane_re=r'_ML[0-3]_', lanes=('0', '1', '2', '3'), lane_fmt='{seg}_ML{lane}_{leg}',
        paths={'PC A': ['PORT_A', 'COM', 'RD_OUT', 'MON'],
               'PC B': ['PORT_B', 'MUX2_COM', 'COM', 'RD_OUT', 'MON'],
               'PC C': ['PORT_C', 'MUX2_COM', 'COM', 'RD_OUT', 'MON']},
        pair_room=0.0,              # 0.8 mm-spaced channels: a lane-to-copper CLR of 0.25 mm (pair_room 0.1) is physically impossible, use the bare 2*W+S envelope
        **EB.LANE_RULES,            # 0.5 mm between pairs priced away from their pins, no via holes under them
        pair_order=[r'MUX2_COM', r'PORT_A', r'PORT_B', r'PORT_C', r'COM', r'RD_OUT', r'MON'],
        # each lane group's start part (route.py box_links): the direction the passing runs of 2026-12-02 routed
        # them in - the board file's order, which gen_pcb shuffles, used to decide it
        lane_from={'COM': 'U501', 'MON': _esd_refs('J404'), 'MUX2_COM': 'U501', 'PORT_A': _esd_refs('J401'),
                   'PORT_B': 'U502', 'PORT_C': 'U502', 'RD_OUT': 'U503'},
        # the video ESD (2026-12-03): each line's stub from its receptacle pad across its ESD, laid before the lanes;
        # the lanes start at the ESD's far row.  With them HPD's and AUX-'s planned copper through the pin-1 package
        # (_esd_slow_lines, 2026-12-08); the router builds the rest of each line as a chain through its ESD (esd_attach)
        lane_stubs=[it for j, (pins, esds) in VIDEO_ESD.items()
                    for it in EB.esd_stubs('B', REC_POS[j], pins, esds, EB.PAIR_W)] + _esd_slow_lines(),
        lane_skip=set().union(*(EB.esd_skip(esds, j, pins) for j, (pins, esds) in VIDEO_ESD.items())),
        esd_attach=_esd_attach(),
        esd_gnd_pads={f'{r}.{p}' for _, esds in VIDEO_ESD.values() for r, _ in esds for p in ('3', '8')},
        # no corridor reservation in front of the lane terminals: the lanes leave their parts side by side (0.8 mm apart
        # at the muxes), and each lane's corridor sat on its neighbour's start - 30 of 32 links "no pair path" with them,
        # every redriver link routed once they were gone (2026-12-01)
        corridor_w=0.0,
        pair_layers=(0, 1), b_cost=2.0, stitch_pitch=2.5,
        # PORT_B ML2 (2026-12-03): with the video ESD row the lanes leave J402 4.2 mm from MUX 2's pins (5.7 before) and
        # ML2 must move 3.0 mm east - only a 45-degree run straight from its legs' merge (y 116.94) gets it there before
        # the pins; the router squeezed it out between ML3 (into the corner) and ML1 without this point on that diagonal
        lane_wps={**_bundle_rows(), 'PORT_B_ML2_P': ('U502', [(133.0, 118.45, 0, (-1, -1))])},
        # The supply rails run inside the board (2026-12-01): each USB-C port's D+/D- leave the connector's middle pins
        # north for the AT32 while VBUS leaves its outer pins north through the TVS and the TPS2552 to the
        # TPS2121 - they must cross, and USB stays on the outer layers.  On F.Cu / B.Cu like the signals, the rails
        # walled in CC2, D+/D- and the TPS2121's dividers when routed first (run 2), and were walled in themselves when
        # routed after them (run 3).  F.Cu costs them 4x, B.Cu 1.5x: short stubs from their pads to In2.Cu / In1.Cu.
        net_layer_cost={**EB.NET_LAYER_COST,
                       r'PORT_[ABC]_(AUX_P|AUX_N|HPD)$': (6.0, 1.0, 8.0, 8.0)},
        # the slow lines (sideband to ESD): no F.Cu under the connector - via to B.Cu and enter the ESD from the north
        planned_copper=_mux_escapes() + EB.court_taps(),
        # the port connector fan-out, laid before the lanes so the USB pairs can run from it as pairs
        usb_fanout=EB.port_fanout(),
        # the USB pairs routed as pairs, on B.Cu (Port A -> OTGHS1, Port B -> OTGFS1; shared with the other box:
        # extension_base.usb_links)
        usb_links=EB.usb_links(),
        # the AT32's video-side lines never go into the power section (2026-12-02; shared with Type A:
        # extension_base.NET_KEEPOUT)
        net_keepout=EB.NET_KEEPOUT,
        fanout_ics=('U601',),          # the AT32's via fan-out (extension_base.AT32_FANOUT)   # the USB-C fan-outs, MUX 2's sideband / control pins
        tie_vias=TIE_VIAS,
        inner_routing=INNER_ROUTING,   # where In1.Cu / In2.Cu may carry tracks          # planned spots for the pin -> B.Cu cap ties' vias (tools/route.py pin_cap_links)
        globals=dict(
            **EB.AT32_FANOUT_GLOBALS,
            X0=X0, Y0=Y0, X1=X1, Y1=Y1,
            PAIR_W=0.13, PAIR_S=0.20,          # tools/zsolve.py on this stack-up: Zdiff 99.8, Zcomm 29.8 ohm
            PLANES={'GND': 'In1.Cu'},
            ZONE_LAYERS=(('F.Cu', 'GND'), ('In1.Cu', 'GND'), ('In2.Cu', 'GND'), ('B.Cu', 'GND')),
            POWER_CURRENT=EB.POWER_CURRENT,
            LIGHT_LOADS=EB.LIGHT_LOADS,   # thin branches (extension_base)
            EP_PADS={('U501', '41'): (4, 2), ('U502', '41'): (4, 2), (RD_REF, '33'): (4, 2)},
            PAD_ESCAPE_PINS={},   # the redriver's VDD pins are tied to their own B.Cu caps (pin_cap_links), no escape reservation
            # the receptacles' GND pins sit between a lane's two legs (pins 2/5/8/11): their vias went in front of the pad
            # row, into the lanes' way out - they join the F.Cu pour behind the pad row instead (under the body, to the
            # shell's through-hole legs), as the KVM's Bluetooth module's pads do
            POUR_PADS={'J401', 'J402', 'J403', 'J404'},
            # the receptacles too (2026-12-01): their GND pins between the lane legs join the F.Cu pour behind the pad row
            # (POUR_PADS), and PORT_C_AUX_P routed behind J403's row cut pins 11 and 16 off from the shell (run 10)
            NOROUTE_BODY={'J101': (0,), 'J801': (0,), 'J901': (0,), 'J401': (0,), 'J402': (0,), 'J403': (0,), 'J404': (0,)}, DENSE_ICS={'U601': 0.8}))
