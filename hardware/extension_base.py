"""
Common base for the Type A / Type B switch-box boards (hardware/extension_base.py).

This module holds everything the two extension boxes share: the board outline, the shared PCB geometry
(connectors, LED, button, AT32 court, power court, USB-C interconnect, SWD, BOOT0), the stack-up, the DRC rules and
the silk helper.  All common components are positioned here, at Type B's coordinates, so that a change moves both
boards together.  Board-specific parts (the Video path, the AT32's role pins, the netlist) stay in each board's
board.py, which imports this as its base.

Positions are in mm, board origin (100, 100), same as Type B / Type A.
"""

import math
import os
from types import SimpleNamespace

HERE =os.path.dirname(os.path.abspath(__file__))
MODELS_3D = os.path.join(HERE, 'tools', 'models_3d.json')

# -- board outline / canvas ----------------------------------------------------------------
X0, Y0, W, H = 100.0, 100.0, 70.0, 64.0
X1, Y1 = X0 + W, Y0 + H
EDGE_MIN = 1.0
GAP = 0.35
HW_VERSION = '0.1.0'
VERSION_AT = (159.6, 118.0)   # 2026-12-03: 1.5 mm south (was 116.5), off PC C's video ESD row; from (166.5, 116.5) on 2026-12-02 (Type A's PC C HPD FET); free on both boxes

# -- shared south-edge / east-side geometry -------------------------------------------------
USB_C_S_Y = 160.50   # rot 0, face flush at y = 164 (courtyard 9.5 mm deep)
LED_S_Y = 162.36     # side-emitting LED, lens faces south, face flush at y = 164
# side-mounted button (JLC's pattern, 2026-12-01): contacts 1.25 mm in front of the origin, the cover's face 2.40 mm in
# front of them (EasyEDA's model), so the face sits 0.15 mm inside the board edge and the actuator (8.85 mm in front
# of the contacts) reaches 5.2 mm past it, through the box's wall
BTN_S_Y = 164.0 - 0.15 - 1.25 - 2.40
BTN_X = 165.0        # the bracket's legs' pads (x +-3.5, 2.2 mm) end 0.4 mm inside the east edge
# 2026-12-02 (scratch/analysis.md 1.2): the box's own power input, a power-only USB-C, takes the button's spot on the
# south edge, its courtyard (10.74 mm) ending at the east edge; the button and the status LED move to the east edge,
# both facing east (rot 90), the LED north of the button: x 170 - 1.64 puts the LED's lens face flush with the edge,
# x 170 - 0.15 - 1.25 - 2.40 the button's cover face 0.15 mm inside it.  The LED clears the BOOT0 pad (y <= 136.6) and
# the button the THVD1406's RE/SHDN pull-up (y <= 142.6); the button ends 2.3 mm north of the power jack's courtyard.
PWR_X = X1 - 5.37                                    # the power input's centre (164.63)
LED_POS = (X1 - 1.64, 139.6, 90)                     # status LED, lens east
BTN_POS = (X1 - 0.15 - 1.25 - 2.40, 148.0, 90)       # side button, actuator east
# Port A / Port B connectors' centres (both boards; the connectors themselves are per-board parts)
PORT_X = {1: 133.0, 8: 149.0}

# -- high-speed chain (canonical from Type B; both boards place their muxes here) ─────────────────
# The north PC receptacles (25 mm pitch, ~1.1 mm from each side edge), the lane column they feed and
# the two TMUXHS4612 muxes (rot 0: ports north, common south).
PC_X = (110.0, 135.0, 160.0)
LANE_X = 111.5
MON_X = LANE_X - 2.0                 # the monitor receptacle's x
MUX1_POS = (LANE_X, 130.5, 0)        # MUX 1 (Port A + shared Port B/C path)
MUX2_POS = (PC_X[1] + 1.5, 122.0, 0)  # MUX 2 (Port B/C)

# -- mounting holes (2026-12-01) ─────────────────────────────────────────────────────────────────
# Two M3 holes like the KVM's (kvm/board.py block 15): a bare 3.2 mm NPTH, no copper, 4 mm in from the board edge.
# Both sit on one x, the free corridor east of the west receptacles: halfway between PC A and PC B on the north edge
# (Type B's DP bodies 7.17 mm apart there, Type A's wider), between the monitor receptacle and Port A's USB-C on the
# south edge; each 4 mm in from its own edge.  The footprint is KiCad's ISO 7380 (5.7 mm button head) variant of the
# KVM's MountingHole_3.2mm_M3 - the same hole: the KVM one's 3.45 mm courtyard (its 6.4 mm washer circle) would reach
# 0.14 mm into each of Type B's DP receptacles' courtyards (6.62 mm apart); this one's 3.1 mm leaves 0.21 mm each
# side.  The DP bodies stay 3.59 mm from the hole's centre, so the KVM case's 6.4 mm spacer tube (3.4 mm with its
# margin, case/gen_case.py) still fits over it.
HOLE_FP = 'MountingHole:MountingHole_3.2mm_M3_ISO7380'
HOLE_EDGE = 4.0
HOLE_X = (PC_X[0] + PC_X[1]) / 2     # 122.5
HOLE_POS = ((HOLE_X, Y0 + HOLE_EDGE, 0), (HOLE_X, Y1 - HOLE_EDGE, 0))

# -- shared mux macro (TMUXHS4612) ─────────────────────────────────────────────────────────────
# The two muxes are one shared part: the footprint, the control pins, the 100 nF +3V3 cap, the 100k EN pull-up
# and the four 100k select pull-downs are all the same on both boards; the position is MUX1_POS / MUX2_POS.
# Only the board-specific net names are passed in: the four lane channels per side (nets `<prefix>_ML<lane>_<P|N>` on
# Type B, `<prefix>_<lane>_<P|N>` on Type A) and the sideband (HPD/AUX+/AUX- on Type B, SCL/SDA on Type A, with the
# HPD pins left open).
MUX_CHANNELS = {'common': ((4, 5), (6, 7), (8, 9), (10, 11)),        # ("-", "+") pins of channels 0..3
                'a': ((35, 34), (33, 32), (31, 30), (29, 28)),
                'b': ((27, 26), (25, 24), (23, 22), (21, 20))}
MUX_SIDE_PINS = {'common': ('14', '16', '40'), 'a': ('12', '17', '39'), 'b': ('13', '19', '38')}   # HPD, AUX+, AUX-
MUX_SELECT_NETS = ('MUX1_AB_SEL', 'MUX1_SB_SEL', 'MUX2_AB_SEL', 'MUX2_SB_SEL')


def mux_pins(lanes, sideband):
    """The lane / sideband pins of one mux, from the board-specific nets.
    `lanes`: (common, a, b) -> tuple of 4 (minus_pin_net, plus_pin_net), channel 0 = the west end.
    `sideband`: (common, a, b) -> tuple of 3 nets (HPD, AUX+, AUX-), None leaves that pin open.
    """
    pins = {}
    for side, nets in zip(('common', 'a', 'b'), lanes):
        for k, (minus_net, plus_net) in enumerate(nets):
            m, p = MUX_CHANNELS[side][k]
            pins[str(m)] = minus_net
            pins[str(p)] = plus_net
    for side, sb in zip(('common', 'a', 'b'), sideband):
        for pin, net in zip(MUX_SIDE_PINS[side], sb):
            pins[pin] = net   # None = no-connect (the generator requires every pin accounted for)
    return pins


def mux(lib, lanes, sideband, sel_ab, sel_sb, en='MUX_EN'):
    """Create one TMUXHS4612 (and its 100 nF +3V3 cap).  Returns (ref, cap_ref)."""
    pins = mux_pins(lanes, sideband)
    pins.update({'1': en, '2': sel_ab, '3': sel_sb, '36': '+3V3',
                 '15': 'GND', '18': 'GND', '37': 'GND', '41': 'GND'})
    ref = lib.part('U', 'KVM:TMUXHS4612', 'TMUXHS4612', 'CustomFootprints:TI_TQFN-40_6.0x3.0mm_P0.4mm', pins,
                   lcsc='C43693991', mpn='TMUXHS4612RETT')
    cap = lib.C('100nF', '+3V3')
    return ref, cap


def mux_passives(lib, en='MUX_EN'):
    """The muxes' shared passives: the 100k EN pull-up, then the four 100k select pull-downs.
    Returns (en_pull, [sel_pulls]) in selector order (MUX1_AB_SEL, MUX1_SB_SEL, MUX2_AB_SEL, MUX2_SB_SEL)."""
    en_pull = lib.R('100k', en, '+3V3')
    sel_pulls = [lib.R('100k', sel, 'GND') for sel in MUX_SELECT_NETS]
    return en_pull, sel_pulls


# -- silk helper ----------------------------------------------------------------------------------
def silk_text(pc_x, monitor_x=109.5, monitor_y=161.5, usb_y=161.5):
    """The silk labels both boards share: the PC receptacle x's, the monitor x and the USB-C y."""
    return [
        ('PC A', (pc_x[0], 103.0), 0), ('PC B', (pc_x[1], 103.0), 0), ('PC C', (pc_x[2], 103.0), 0),
        ('MONITOR', (monitor_x, monitor_y), 0),
        ('USB/LINK', (PORT_X[1], usb_y), 0), ('LINK', (PORT_X[8], usb_y), 0), ('5V IN', (PWR_X, usb_y), 0),
    ]


# -- stack-up and DRC rules (identical on both boards) ──────────────────────────────────────
STACKUP_NAME = 'JLC04161H-3313'
STACKUP = [   # (layer, type, thickness mm, dielectric Er) -- signal / GND / GND / signal
    ('F.SilkS', 'Top Silk Screen', None, None),
    ('F.Paste', 'Top Solder Paste', None, None),
    ('F.Mask', 'Top Solder Mask', 0.0127, None),
    ('F.Cu', 'copper', 0.035, None),                    # signal (high-speed lanes, USB, slow nets)
    ('dielectric 1', 'prepreg', 0.0994, 4.1),
    ('In1.Cu', 'copper', 0.0152, None),                 # GND plane (solid, under the high-speed lanes)
    ('dielectric 2', 'core', 1.265, 4.5),
    ('In2.Cu', 'copper', 0.0152, None),                 # GND plane (second, stitched solid)
    ('dielectric 3', 'prepreg', 0.0994, 4.1),
    ('B.Cu', 'copper', 0.035, None),                    # signal (slow nets, 3.3V / 5V power rails)
    ('B.Mask', 'Bottom Solder Mask', 0.0127, None),
    ('B.Paste', 'Bottom Solder Paste', None, None),
    ('B.SilkS', 'Bottom Silk Screen', None, None),
]

DRC_RULES = """(version 1)
(rule "Side-mounted button off its cut-out"
  (condition "A.Parent == 'SW701'")
  (constraint edge_clearance (min 0.2mm)))
"""

FPLIBS = {'CustomFootprints': os.path.join(HERE, 'CustomFootprints.pretty')}
DEFAULT_TITLE_COMMENT = 'Stack-up JLC04161H-3313, impedance controlled, ENIG'


# -- footprints and value tables (shared, identical on both boards) ──────────────────────────
R0402 = 'Resistor_SMD:R_0402_1005Metric'
C0402 = 'Capacitor_SMD:C_0402_1005Metric'
C0603 = 'Capacitor_SMD:C_0603_1608Metric'
C0805 = 'Capacitor_SMD:C_0805_2012Metric'
SOT23 = 'Package_TO_SOT_SMD:SOT-23'
SOT235 = 'Package_TO_SOT_SMD:SOT-23-5'
SOT236 = 'Package_TO_SOT_SMD:SOT-23-6'
HRO = 'CustomFootprints:USB_C_Receptacle_HRO_TYPE-C-31-M-12_Edge'
QFN_48 = 'Package_QFP:LQFP-48_7x7mm_P0.5mm'

# value -> (LCSC, MPN); JLC library checked 2026-11-29 (all Basic unless noted)
RES = {
    '27R': ('C25100', '0402WGF270JTCE'),       # Extended
    '33R': ('C25105', '0402WGF330JTCE'),
    '1k': ('C11702', '0402WGF1001TCE'), '2.2k': ('C25879', '0402WGF2201TCE'),
    '4.7k': ('C25900', '0402WGF4701TCE'),
    '5.1k': ('C25905', '0402WGF5101TCE'), '10k': ('C25744', '0402WGF1002TCE'),
    '12k': ('C25752', '0402WGF1202TCE'), '20k': ('C25765', '0402WGF2002TCE'), '22k': ('C25768', '0402WGF2202TCE'),
    '33k': ('C25779', '0402WGF3302TCE'), '3.3k': ('C25890', '0402WGF3301TCE'),
    '47k': ('C25792', '0402WGF4702TCE'), '100k': ('C25741', '0402WGF1003TCE'),
    '909k': ('C25800', '0402WGF9103TCE'),      # Extended; the part is 910k (855-920k wanted)
    '100R': ('C25076', '0402WGF1000TCE'),
}
CAP = {
    '100nF': ('C1525', 'CL05B104KO5NNNC', C0402),
    '220nF': ('C16772', 'CL05B224KO5NNNC', C0402),
    '1uF': ('C52923', 'CL05A105KA5NQNC', C0402),
    '4.7uF': ('C23733', 'CL05A475MP5NRNC', C0402),
    '10uF': ('C19702', 'CL10A106KP8NNNC', C0603),
    '22uF': ('C45783', 'CL21A226MAQNNNE', C0805),
}


class BoardLib:
    """The shared part-making helpers.  Each board makes one and uses it for its own netlist; the state
    (the PARTS list, the per-block counters) is per board, never shared between boards."""

    def __init__(self):
        self.parts = []
        self._counters = {}
        self._block = [0]

    def block(self, n):
        """Start reference block n: designators n01, n02, ... per prefix."""
        self._block[0] = n

    def ref(self, prefix):
        key = (prefix, self._block[0])
        self._counters[key] = self._counters.get(key, 0) + 1
        return f'{prefix}{self._block[0] * 100 + self._counters[key]}'

    def part(self, prefix, lib_id, value, fp, pins, rot=0, unit=1, lcsc='', mpn='', in_bom=True, refdes=None,
             dnp=False):
        """dnp: a footprint left unfitted (2026-12-03, the redriver's strap pads): out of the BOM and the placement
        files, marked DNP on the schematic and the board, and its pads get no paste (tools/gen_pcb.py DNP)."""
        r = refdes or self.ref(prefix)
        self.parts.append(dict(ref=r, lib_id=lib_id, value=value, fp=fp, rot=rot, unit=unit, pins=pins,
                              lcsc=lcsc, mpn=mpn, in_bom=in_bom and not dnp, block=self._block[0], fit=None, dnp=dnp))
        return r

    def R(self, value, n1, n2):
        lcsc, mpn = RES[value]
        return self.part('R', 'Device:R', value, R0402, {'1': n1, '2': n2}, lcsc=lcsc, mpn=mpn)

    def C(self, value, n1, n2='GND'):
        lcsc, mpn, fp = CAP[value]
        return self.part('C', 'Device:C', value, fp, {'1': n1, '2': n2}, lcsc=lcsc, mpn=mpn)

    def CP(self, n_plus, n_minus='GND', uf=220):
        """Polymer aluminium bulk, 6.3 x 7.7 mm: 220 uF 10 V or 150 uF 16 V, the KVM's two (kvm/board.py CP).  Until
        2026-12-02 the keys were 22 / 10, so the 220 uF part went into the schematic as "22uF"."""
        lcsc, mpn = {220: ('C46550458', 'MA10V220M6X8'), 150: ('C5246525', 'HV1C157M0607PZ')}[uf]
        return self.part('C', 'Device:C_Polarized', f'{uf}uF', 'Capacitor_SMD:CP_Elec_6.3x7.7',
                        {'1': n_plus, '2': n_minus}, lcsc=lcsc, mpn=mpn)

    def power_path(self):
        """Block 2, the same on both boxes: the TPS2121 priority mux (VBUS_A / VBUS_B -> SYS_5V, the KVM's values), the
        OV-off P-FETs and the 3.3 V buck.  Returns the references the placement needs (a namespace)."""
        # SYS_5V: the board's internal 5 V rail (feeds the 3.3 V buck, both ports' TPS2552 and TUSB320LAI, the LED).
        # Since 2026-12-02 it comes from the power input's TPS2121 (block 9, power_input): this TPS2121 picks a port
        # and puts it on SYS_IN, and the second one prefers the box's own supply over SYS_IN.  Its two output caps
        # (the 22 uF and the 100 nF beside it in the court) are SYS_IN's now.
        sys_22u = self.C('22uF', 'SYS_IN')
        sys_bulk = self.CP('SYS_5V', uf=220)                 # 220 uF bulk for the downstream port inrush
        sys_100n = self.C('100nF', 'SYS_IN')
        # TPS2121 priority mux: VBUS_A/VBUS_B -> SYS_IN (same values as the main KVM).  ST (pin 9, open drain) is left
        # open, as on the KVM's U402: the datasheet's "connect to GND if not required" only parks an output nothing reads
        pmux = self.part('U', 'KVM:TPS2121RUX', 'TPS2121', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
                         {'7': 'VBUS_A', '2': 'VBUS_B', '1': 'SYS_IN', '8': 'SYS_IN', '6': 'PR1', '3': 'CP2',
                          '5': 'OV1', '4': 'OV2', '9': None, '10': 'ILM', '11': 'SS', '12': 'GND'},
                         lcsc='C485916', mpn='TPS2121RUXR')
        cin = [self.C('1uF', 'VBUS_A'), self.C('1uF', 'VBUS_B')]
        # the four divider taps: tap -> (to the input, to GND); defined in this order so the references stay R201 ... R208
        taps = {'PR1': (self.R('22k', 'VBUS_A', 'PR1'),          # PR1 = VBUS_A x 10/32
                        self.R('10k', 'PR1', 'GND')),
                'CP2': (self.R('33k', 'VBUS_B', 'CP2'),          # CP2 = VBUS_B x 12/45: >= VREF from 4.12 V
                        self.R('12k', 'CP2', 'GND')),
                'OV1': (self.R('22k', 'VBUS_A', 'OV1'),          # OV1 cut-off at VREF x 27.1/5.1 (5.4-5.8 V)
                        self.R('5.1k', 'OV1', 'GND')),
                'OV2': (self.R('22k', 'VBUS_B', 'OV2'),
                        self.R('5.1k', 'OV2', 'GND'))}
        ilm = self.R('47k', 'ILM', 'GND')                  # 65.2 / 47^0.861 = 2.4 A limit
        ss_cap = self.C('100nF', 'SS')
        sys_1u = self.C('1uF', 'SYS_5V')
        # A port this box feeds is no input (2026-12-01).  VBUS_A / VBUS_B are both a TPS2121 input and a TPS2552
        # output: once a port's TPS2552 feeds a box downstream (its ID low), that port's VBUS is SYS_5V itself, and
        # with IN1 the priority input the TPS2121 would pick VBUS_A as soon as the box feeds it - its own output, which
        # then sags until IN1 drops out and the mux falls back to IN2, round and round.  So the same ID that turns a
        # port's switch on takes the port away from the mux: a P-FET from SYS_5V pulls that port's OV pin over VREF
        # (5 V through 10k against 22k || 5.1k = 2.1 V; OV max 5.5 V operating, 6 V absolute), and the TPS2121 never
        # selects it.  ID high (100k to SYS_5V) keeps the FET off, so a port that is an input keeps its OV divider.
        fets, off = [], []
        for n, ov in (('A', 'OV1'), ('B', 'OV2')):
            fets.append(self.part('Q', 'Transistor_FET:AO3401A', 'AO3401A', 'Package_TO_SOT_SMD:SOT-23',
                                  {'1': f'ID_{n}', '2': 'SYS_5V', '3': f'{ov}_OFF'}, lcsc='C15127', mpn='AO3401A'))
            off.append(self.R('10k', f'{ov}_OFF', ov))
        # 3.3 V from SYS_5V: TLV62569 buck, the KVM's own 3.3 V stage (kvm/board.py block 4).  Until 2026-12-01 this
        # was a TLV73311 - the 1.1 V LDO - which would have run every 3.3 V part at 1.1 V; the redrivers take
        # 220-290 mA from 3.3 V, which no SOT-23 LDO takes from 5 V anyway.
        buck = self.part('U', 'Regulator_Switching:TLV62569DBV', 'TLV62569', SOT235,
                         {'4': 'SYS_5V', '1': 'SYS_5V', '2': 'GND', '3': 'SW_3V3', '5': 'FB_3V3'}, lcsc='C141836',
                         mpn='TLV62569DBVR')
        buck_l = self.part('L', 'Device:L', '2.2uH', 'Inductor_SMD:L_Sunlord_SWPA3015S', {'1': 'SW_3V3', '2': '+3V3'},
                           lcsc='C43389', mpn='SWPA3015S2R2MT')
        fb_top = self.R('100k', '+3V3', 'FB_3V3')          # 0.6 V * (1 + 100k/22k) = 3.33 V
        fb_bot = self.R('22k', 'FB_3V3', 'GND')
        buck_cin = self.C('10uF', 'SYS_5V')
        buck_cout = [self.C('22uF', '+3V3'), self.C('22uF', '+3V3')]
        # 3.3 V rail: decouple
        decouple = [self.C(v, '+3V3') for v in ('100nF', '100nF', '100nF')]
        return SimpleNamespace(SYS_22U=sys_22u, SYS_100N=sys_100n, SS_CAP=ss_cap, SYS_1U=sys_1u, DECOUPLE=decouple,
                               SYS_BULK=sys_bulk, PMUX_REF=pmux, PMUX_CIN=cin, PMUX_TAPS=taps, ILM_R=ilm,
                               OV_FETS=fets, OV_OFF_R=off, BUCK_REF=buck, BUCK_L=buck_l, BUCK_FB_TOP=fb_top,
                               BUCK_FB_BOT=fb_bot, BUCK_CIN=buck_cin, BUCK_COUT=buck_cout)

    def interconnect(self):
        """Block 3, the same on both boxes: the TS3USB221 (Port A's USB to the AT32 or to Port B) and the THVD1406
        (RS-485 on Port B's D+/D-).  Returns the references the placement needs (a namespace)."""
        # TS3USB221: 2-channel SPDT, bidirectional.  Common (pins 7/8) = Port A's D-/D+ (the USB-C Port A, the
        # USB-mode entry).  1D+/1D- (pins 1/2) = AT32 native USB: PA12 = D+ (1D+), PA11 = D- (1D-).
        # 2D+/2D- (pins 3/4) = Port B's D+/D-.  S (pin 9) = BUS_SEL: low = boot USB mode (Port A -> AT32 via 1D,
        # Port B stays on the THVD1406), high = normal mode (Port A -> Port B via 2D, the RS-485 daisy-chain).
        # OE (pin 6) = GND (switch on).  VCC (pin 10) = +3V3.
        ts = self.part('U', 'KVM:TS3USB221', 'TS3USB221', 'Package_SON:Texas_DRC0010J',
                       {'1': 'AT32_USB_DP', '2': 'AT32_USB_DM', '3': 'USB_B_DP', '4': 'USB_B_DM', '5': 'GND',
                        '6': 'GND', '7': 'USB_A_DM', '8': 'USB_A_DP', '9': 'BUS_SEL', '10': '+3V3'},
                       lcsc='C324071', mpn='TS3USB221DRCR')
        self.C('100nF', '+3V3')
        # THVD1406: half-duplex RS-485, auto-direction (RE/SHDN high).  A (pin 6) = Port B's D+ (shared bus side),
        # B (pin 7) = Port B's D-.  D (pin 4) = AT32 TX (LINK_TX) drives the bus and hands the receiver control to it;
        # R (pin 1) = AT32 RX (LINK_RX).  RE/SHDN (2/3) tied together to +3V3 = auto-direction mode.
        rs = self.part('U', 'KVM:THVD1406', 'THVD1406', 'Package_SO:SOIC-8_3.9x4.9mm_P1.27mm',
                       {'1': 'LINK_RX', '2': 'LINK_RESHDN', '3': 'LINK_RESHDN', '4': 'LINK_TX', '5': 'GND',
                        '6': 'USB_B_DP', '7': 'USB_B_DM', '8': '+3V3'}, lcsc='C5215918', mpn='THVD1406DR')
        reshdn = self.R('10k', 'LINK_RESHDN', '+3V3')      # RE/SHDN high: auto-direction mode
        # mild bias pair (no terminator): A up to +3V3, B down to GND (same as the KVM's LINK port)
        bias = [self.R('2.2k', 'USB_B_DP', '+3V3'), self.R('2.2k', 'USB_B_DM', 'GND')]
        bus_sel = self.R('10k', 'BUS_SEL', 'GND')          # boot low = USB mode (Port A -> AT32)
        tx_up = self.R('10k', '+3V3', 'LINK_TX')           # D idles high while the AT32 pad is not driving
        rx_up = self.R('10k', '+3V3', 'LINK_RX')           # R floats while the transceiver transmits
        return SimpleNamespace(TS=ts, RS485=rs, RESHDN_R=reshdn, BIAS_R=bias, BUS_SEL_R=bus_sel, TX_UP=tx_up,
                               RX_UP=rx_up)

    def power_input(self):
        """Block 9, the same on both boxes (2026-12-02, scratch/analysis.md 1.2): the box's own 5 V input and the second
        TPS2121 that puts it on SYS_5V ahead of the chain's power.  A box fed only through the chain gets about 4.7 V at
        the second box and below the TUSB320LAI's 4.5 V at the third or fourth, and the KVM's LINK gives 0.71 A, two
        boxes' worth - so a longer chain gets a supply every two or three boxes, and each box with one feeds the boxes
        behind it from it (their TPS2552s run from SYS_5V).
          * The input: a power-only USB-C sink - VBUS, Rd 5.1k on each CC (a charger gives 5 V, up to 3 A), D+/D- not
            connected, so a charger's D+/D- short (BC1.2) never reaches the LINK bus (analysis 1.1).  SMF5.0A and 10 uF
            on VBUS as on the ports; no CC clamp (CC only sees two 5.1k to GND).
          * TPS2121 #2: IN1 = VBUS_PWR, IN2 = SYS_IN (TPS2121 #1's output, the chain), OUT = SYS_5V.  XCOMP mode, set up
            like the KVM's U402 (2026-12-03): PR1 = VBUS_PWR x 10/32 (22k/10k), CP2 = SYS_IN x 12/45 (33k/12k), so the
            box's own supply wins while VBUS_PWR > 0.853 x SYS_IN (4.0 V against a 4.7 V chain), and when it is pulled
            the mux falls back to SYS_IN with the 5 us fast switchover (t_FSW, needs CP2 >= VREF: SYS_IN above
            3.79-4.12 V).  Until then CP2 was tied to GND (VREF mode): SYS_5V sagged with VBUS_PWR to about 3.9 V and
            then had no supply for up to 100 us (t_SW), the failure analysis.md #2 found on the KVM.  With no chain (or
            one under 3.8-4.1 V, CP2 < VREF) it is VREF mode on PR1: VBUS_PWR above 3.23-3.52 V.  OV1 cuts the input
            off above 5.37-5.85 V like every port; OV2 to GND (SYS_IN has its cut-off at the ports already).  ILM 47k =
            2.4 A, SS 100 nF, ST open.
        Returns the references the placement needs (a namespace)."""
        jack = self.usb_c('VBUS_PWR', 'CC1_PWR', 'CC2_PWR', None, None)
        rd = [self.R('5.1k', 'CC1_PWR', 'GND'), self.R('5.1k', 'CC2_PWR', 'GND')]
        tvs = self.vbus_tvs('VBUS_PWR')
        bulk = self.C('10uF', 'VBUS_PWR')                  # with the 1 uF below: 11 uF, USB's 10 uF at plug-in
        pmux = self.part('U', 'KVM:TPS2121RUX', 'TPS2121', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
                         {'7': 'VBUS_PWR', '2': 'SYS_IN', '1': 'SYS_5V', '8': 'SYS_5V', '6': 'PR1_PWR', '3': 'CP2_PWR',
                          '5': 'OV1_PWR', '4': 'GND', '9': None, '10': 'ILM_PWR', '11': 'SS_PWR', '12': 'GND'},
                         lcsc='C485916', mpn='TPS2121RUXR')
        cin = [self.C('1uF', 'VBUS_PWR'), self.C('1uF', 'SYS_IN')]
        pr1 = (self.R('22k', 'VBUS_PWR', 'PR1_PWR'), self.R('10k', 'PR1_PWR', 'GND'))    # PR1 = VBUS_PWR x 10/32
        ov1 = (self.R('22k', 'VBUS_PWR', 'OV1_PWR'), self.R('5.1k', 'OV1_PWR', 'GND'))   # cut-off VREF x 27.1/5.1
        ilm = self.R('47k', 'ILM_PWR', 'GND')
        ss = self.C('100nF', 'SS_PWR')
        cout = self.C('1uF', 'SYS_5V')
        # last, so the block's earlier references stay put (R908 / R909)
        cp2 = (self.R('33k', 'SYS_IN', 'CP2_PWR'), self.R('12k', 'CP2_PWR', 'GND'))      # CP2 = SYS_IN x 12/45
        return SimpleNamespace(JACK=jack, RD=rd, TVS=tvs, BULK=bulk, PMUX=pmux, CIN=cin, PR1=pr1, OV1=ov1, ILM=ilm,
                               SS=ss, COUT=cout, CP2=cp2)

    def video_esd(self, kind, rec_pins):
        """The video ESD behind one receptacle (2026-12-03, see VIDEO ESD below): three TPD4E02B04 on the lanes and a
        TPD4E05U06 on the sideband lines.  rec_pins: the receptacle's pin -> net map.  Returns [(ref, centre slot)]."""
        g = REC_GEOM[kind]
        out = []
        packs = [(c, ESD_LANE) for c in ESD_LANE_SLOTS] + ([(g['side_slot'], ESD_SIDE)] if g['side_slot'] else [])
        for c, part in packs:
            pins = {}
            for j, pin in zip(range(-2, 3), (5, 4, 3, 2, 1)):
                if pin == 3:
                    pins['3'] = pins['8'] = 'GND'
                else:
                    pins[str(pin)] = pins[str(11 - pin)] = esd_slot_net(rec_pins, c + j, g['spare'])
            out.append((self.part('U', part[0], part[1], ESD_FP, pins, lcsc=part[2], mpn=part[3]), c))
        return out

    def mounting_holes(self):
        """The two M3 mounting holes (HOLE_FP at HOLE_POS), out of the BOM like the KVM's.  Returns their refs."""
        return [self.part('H', 'Mechanical:MountingHole', 'M3', HOLE_FP, {}, in_bom=False) for _ in HOLE_POS]

    def decouple(self, net, *values):
        for v in values:
            self.C(v, net)

    def vbus_tvs(self, vbus):
        # SMF5.0A: 5 V stand-off unidirectional TVS at the connector (Extended, checked 2026-10-21)
        return self.part('D', 'Device:D_Zener', 'SMF5.0A', 'Diode_SMD:D_SOD-123F', {'1': vbus, '2': 'GND'},
                        lcsc='C193402', mpn='SMF5.0A')

    def cc_tvs(self, cc1, cc2):
        # PESD5V0S2BT: two bidirectional TVS from pins 1/2 to the common pin 3
        return self.part('D', 'Device:D_TVS_Dual_AAC', 'PESD5V0S2BT', SOT23, {'1': cc1, '2': cc2, '3': 'GND'},
                        lcsc='C49338', mpn='PESD5V0S2BT,215')

    def usb_c(self, vbus, cc1, cc2, usb_dp, usb_dm):
        return self.part('J', 'Connector:USB_C_Receptacle_USB2.0_16P', 'USB-C', HRO,
                        {'A1': 'GND', 'A12': 'GND', 'B1': 'GND', 'B12': 'GND', 'SH': 'GND',
                         'A4': vbus, 'A9': vbus, 'B4': vbus, 'B9': vbus, 'A5': cc1, 'B5': cc2,
                         'A6': usb_dp, 'B6': usb_dp, 'A7': usb_dm, 'B7': usb_dm, 'A8': None, 'B8': None},
                        lcsc='C165948', mpn='TYPE-C-31-M-12')

    def tvs_cc(self, cc1, cc2):
        """CC-side TVS: PESD5V0S2BT, same part the KVM uses."""
        return self.cc_tvs(cc1, cc2)

    def port_macro(self, n):
        """The USB-C port macro (shared): connector, CC clamp, VBUS clamp, 10uF bulk, TUSB320LAI CC controller,
        its 100nF, the 909k VBUS_DET series, the TPS2552 output switch, its 22k ILIM, its 100nF output cap, the
        100k FAULT pull-up and the 100k ID pull-up.  One macro per port; refs per block (block(1) A, block(8) B)."""
        self.usb_c(f'VBUS_{n}', f'CC1_{n}', f'CC2_{n}', f'USB_{n}_DP', f'USB_{n}_DM')
        # No external Rd pull-downs on the CC pins: the TUSB320LAI is the CC controller and implements the USB-C DRP
        # state machine itself (sink Rd while unattached, Rp when it becomes the source).  A fixed 5.1 kOhm outside
        # the chip would fight the chip's own pull-ups and break role negotiation in both directions.
        self.tvs_cc(f'CC1_{n}', f'CC2_{n}')
        self.vbus_tvs(f'VBUS_{n}')
        self.C('10uF', f'VBUS_{n}')
        # its VDD (and the ID pull-up below) on CC_VDD_<n>, SYS_5V through a Schottky (end of the macro): the TUSB320LAI's
        # recommended VDD is 2.7-5.0 V (6 V absolute), and SYS_5V runs 4.7-5.25 V (scratch/analysis-2.md 1.2)
        self.part('U', 'KVM:TUSB320LAI', 'TUSB320LAI', 'CustomFootprints:Texas_RWB0012A_X2QFN-12-1.6x1.6mm_P0.4mm',
                 {'1': f'CC1_{n}', '2': f'CC2_{n}', '3': None, '4': f'VBUS_DET_{n}', '5': None,
                  '6': None, '7': None, '8': None, '9': f'ID_{n}', '10': 'GND', '11': 'GND', '12': f'CC_VDD_{n}'},
                 lcsc='C132554', mpn='TUSB320LAIRWBR')
        self.C('100nF', f'CC_VDD_{n}')
        self.R('909k', f'VBUS_{n}', f'VBUS_DET_{n}')
        self.part('U', 'KVM:TPS2552', 'TPS2552', SOT236,
                 {'1': 'SYS_5V', '2': 'GND', '3': f'ID_{n}', '4': f'FAULT_{n}', '5': f'ILIM_{n}', '6': f'VBUS_{n}'},
                 lcsc='C55266', mpn='TPS2552DBVR')
        self.R('22k', f'ILIM_{n}', 'GND')
        self.C('100nF', f'VBUS_{n}')
        self.R('100k', f'FAULT_{n}', '+3V3')
        self.R('100k', f'ID_{n}', f'CC_VDD_{n}')       # ID may go to VDD + 0.3 V at most: pulled up to the TUSB320's own VDD
        # ESD on the data pair (2026-12-02, scratch/analysis.md 2.5): Port A's D+/D- went to the TS3USB221 (and through
        # it to the AT32's USB pins) with nothing in between, Port B's to the TS3USB221's 2D side as well as the
        # THVD1406.  One TPD1E10B06 per line (bidirectional, +-5.5 V working, 12 pF, IEC 61000-4-2 +-30 kV contact):
        # no rail pin, so an unpowered port's VBUS is never fed from the bus, and 12 pF is nothing to 250 kbaud RS-485
        # or USB full speed.  D+'s on F.Cu at the front of its link, D-'s on B.Cu beside its B.Cu run.
        for line in (f'USB_{n}_DP', f'USB_{n}_DM'):
            self.part('D', 'Device:D_TVS', 'TPD1E10B06', 'Package_SON:Texas_DPY0002A_0.6x1mm_P0.65mm',
                      {'1': line, '2': 'GND'}, lcsc='C48260', mpn='TPD1E10B06DPYR')
        # The TUSB320LAI's supply (2026-12-02, scratch/analysis-2.md 1.2): SYS_5V through a BAT54WS, about 0.2 V down at
        # its ~0.1 mA (240 mV max at 0.1 mA), so 4.5-5.0 V from SYS_5V's 4.7-5.25 V.  Its ID level then is that too: the
        # OV-off P-FET (AO3401A, source on SYS_5V, V_GS(th) -0.5 ... -1.3 V) sees about -0.2 V and stays off, and the
        # TPS2552's active-low EN reads it high.
        self.part('D', 'Device:D_Schottky', 'BAT54WS', 'Diode_SMD:D_SOD-323', {'1': f'CC_VDD_{n}', '2': 'SYS_5V'},
                  lcsc='C124205', mpn='BAT54WS-7-F')

# ══ Shared positions (taken from Type B, the routing board) ═══════════════════
# The common components of both boards share one position.  Refs are per-board and differ; the positions of the
# roles are shared here.
# The USB-C ports' D+/D- leave the connector as a pair on B.Cu (2026-12-02, the user: on B.Cu, not F.Cu - on F.Cu they
# blocked the AT32's south fan-out and crowded the power and USB sections).  port_fanout lays the pair's start, the
# router (route.py, SPEC usb_links) takes it from USB_ESC_Y on, the two lines 0.33 mm apart (USB_FANOUT).
USB_ESD_DM_Y = USB_C_S_Y - 5.9      # 154.6: D-'s ESD, the first one north of the connector
USB_ESD_DP_Y = USB_C_S_Y - 7.0      # 153.5: D+'s, 1.1 mm further north (their courtyards 0.11 mm apart)
USB_ESC_Y = USB_C_S_Y - 7.55        # 152.95: where the planned pair ends and the routed one begins
# Per port with a B.Cu pair start: (D+ line dx, D- line dx, D+ via dx), the pair's centre on the router's 0.05 grid,
# D+ east of D- as Port A's link to the TS3USB221's west pins wants it.  Port B (the LINK port: RS-485 to the THVD1406,
# USB to the TS3USB221's other side) keeps the fan-out it had before (2026-12-02): routed as a pair its lines found no
# way in - the OV-off FETs fill the F.Cu in front of the THVD1406's pins, the AT32 pair runs on B.Cu right under them,
# and at the TS3USB221 the AT32 pins (1 / 2) sit south of Port B's (3 / 4) heading north-east, across its way.  It is
# routed as two signals again, from D+ joined on F.Cu in front of the row and D- on B.Cu behind it.
USB_FANOUT = {1: (0.065, -0.265, 0.30)}
PORT_B_ESD = {'D{b}03': (0.9, 154.25, 0), 'D{b}04': (2.9, 155.6, 90, 'B')}   # Port B's ESD as before (see USB_FANOUT)
PAIR_W, PAIR_S = 0.13, 0.20         # both boxes' 100 ohm pairs (tools/zsolve.py: Zdiff 99.8 ohm), the USB pair's too
PORT_MACRO = {   # ref template ({b} = the port's block): (dx from the connector's centre, y, rotation)
    'J{b}01': (0.0, USB_C_S_Y, 0),
    'D{b}01': (-3.0, 152.1, 180),      # CC clamp right behind the CC pins
    'D{b}02': (2.5, 152.1, 180),       # VBUS clamp
    'U{b}01': (-3.0, 148.6, 90),       # TUSB320LAI: CC pins south, to the clamp; ID north-west
    'U{b}02': (3.0, 147.8, 270),       # TPS2552: VBUS south-east, SYS_5V north-east, ID north-west
    # the passives the placer put round them on Type B (2026-12-02: pinned, so both boxes get the same ones; Type A's
    # placer had put the four resistors elsewhere, its west half being different)
    'C{b}01': (6.15, 152.1, -90),      # 10 uF VBUS bulk
    'C{b}03': (3.9, 154.2, 0),         # the TPS2552's 100 nF output cap
    'R{b}01': (-2.25, 146.35, 180),    # 909k VBUS detect
    'R{b}02': (7.95, 150.8, -90),      # 22k ILIM
    'R{b}03': (-2.35, 144.8, 180),     # FAULT pull-up
    'R{b}04': (-4.3, 145.85, 90),      # ID pull-up
}


def usb_esd_spots(b):
    """The data lines' ESD of port b (2026-12-02): both on B.Cu, in line with the D+/D- pair that leaves the connector
    north on B.Cu (port_fanout).  Each signal pad sits on its own line, 0.05 mm off it outwards (a pad is 0.30 mm wide,
    a line 0.13: centred, the pad would come 0.115 mm from the other line, here it is 0.165), GND pad outboard; the two
    are staggered 1.1 mm along the pair, so the signal pads never face each other and the courtyards clear: D-'s first,
    D+'s north of it.  (B.Cu rotation 0 puts pad 1 east, 180 west.)  A port without a B.Cu pair start keeps its ESD
    where it was (PORT_B_ESD)."""
    if b not in USB_FANOUT:
        return {k.format(b=b): (PORT_X[b] + v[0],) + tuple(v[1:]) for k, v in PORT_B_ESD.items()}
    xp, xm, _ = USB_FANOUT[b]
    out = {}
    for ref, x, other, y in (('D{b}03', xp, xm, USB_ESD_DP_Y), ('D{b}04', xm, xp, USB_ESD_DM_Y)):
        s = 1 if x > other else -1                       # outward, away from the other line
        out[ref.format(b=b)] = (round(PORT_X[b] + x + s * (0.05 + 0.35), 3), y, 180 if s > 0 else 0, 'B')
    return out


def port_place():
    """Both ports' macro parts: PORT_MACRO at each connector, and each port's data-line ESD (usb_esd_spots)."""
    out = {k.format(b=b): (PORT_X[b] + v[0],) + tuple(v[1:]) for b in PORT_X for k, v in PORT_MACRO.items()}
    for b in PORT_X:
        out.update(usb_esd_spots(b))
    return out
# the TPS2121 court's divider rows (PR1 / OV1 / OV2 / CP2), 1.2 mm apart.  Since 2026-12-02 each row's two resistors are
# stacked in one column (as on the KVM's U401): the one to the input (VBUS_A / VBUS_B) on F.Cu, the one to GND on B.Cu
# right under it, both tap pads west towards the chip, joined by one via between the column and the TPS2121
# (court_taps).  Until then the GND resistor sat between the input resistor's tap pad and the chip on F.Cu, so every
# tap line had to pass its GND pad in the row gaps, where its GND via had to go too (court_gnd planned one for R208;
# R206.2 was left an F.Cu island in a Type B run).
PMUX_ROWS = (138.85, 140.05, 141.25, 142.45)
PMUX_POS = (141.0, 140.5, 0)
PMUX_DIV_X = 144.4                # the column: input resistors on F.Cu, GND resistors on B.Cu under them
PMUX_TAP_VIA_X = 143.0            # each row's tap via, between the column's tap pads (x 143.89) and the TPS2121
OV_OFF_R_POS = ((148.6, 140.05, 0), (148.6, 141.25, 0))
OV_FETS_POS = ((151.7, 138.6, 180), (151.7, 142.6, 180))
PMUX_CIN_POS = ((142.7, 137.7, 0), (143.4, 143.95, 0))
SYS_BULK_POS = (131.0, 132.9, 0)
BUCK_POS = (134.0, 140.4, 270)
BUCK_L_POS = (130.3, 139.3, 180)
BUCK_CIN_POS = (134.5, 137.4, 0)
BUCK_COUT_POS = ((126.6, 138.15, 180), (126.6, 140.45, 180))
BUCK_FB_POS = ((135.45, 143.2, 0), (135.45, 144.4, 0))
U301_POS = (141.0, 147.0, 180)      # TS3USB221 (Port A -> AT32 / Port B RS-485)
U302_POS = (157.6, 141.0, 180)      # THVD1406 (RS-485, Port B)
U601_POS = (158.0, 129.5, 270)      # AT32F405
J601_POS = (166.6, 122.3, 90)       # SWD Tag-Connect (2026-12-02: 6.7 mm north, y 129.0 -> 122.3, clear of the AT32's
                                    # east pin row (y 126.75-132.25) for its fan-out; south of Type A's PC C HPD FET)
TP601_POS = (166.0, 135.5, 0, 'B')  # BOOT0 pad (B.Cu)
AT32_NORTH_ROW = ((155.25, 121.6, 90), (156.6, 121.6, 90), (157.95, 121.6, 90),       # 2026-12-02: 1 mm north (was
                  (159.75, 121.6, 90), (161.1, 121.6, 90), (162.5, 121.6, 90))        # y 122.6), room for the fan-out;
#                 2 mm (y 120.6) put its pads on PC C's southernmost lane (y ~120.3-120.6), which detoured round them
# The AT32's via fan-out (route.py dense_fanout, as the KVM's AT32s; 2026-12-02): per side the escape zone beyond the pin
# tips, the deepest via row, the spread beyond the end pins and the starting step.  North: the passive row (pads to
# y 122.38) leaves 1.65 mm for the via rows (their copper 0.15 mm clear of its pads); east: up to x 166, clear of the LED buffer; west: the select pull-downs are at x 146.1.  The
# south side has 1.3 mm to its two passives and the power section behind them - no room for two via rows - so its pins
# (28-35) leave on F.Cu as before (FANOUT_SKIP).
AT32_FANOUT = dict(zone={'l': 0.4, 'r': 0.4, 't': 0.4, 'b': 0.4}, max={'l': 3.5, 'r': 3.0, 't': 1.65, 'b': 1.0},
                   end={'l': 1.5, 'r': 1.0, 't': 1.0, 'b': 1.0}, step={'l': 0.8, 'r': 0.8, 't': 0.8, 'b': 0.8})
AT32_FANOUT_SKIP = {f'U601.{n}' for n in (28, 29, 30, 31, 32, 33, 34, 35, 36)}
AT32_FANOUT_GLOBALS = dict(FANOUT_IC={'U601': AT32_FANOUT}, FANOUT_SKIP=AT32_FANOUT_SKIP)
AT32_SELECTS_POS = ((146.1, 128.0, 0), (146.1, 129.35, 0), (146.1, 130.7, 0))
MUX_PULLS4_POS = (160.25, 136.6, 90)
AT_DECOUPLE4_POS = (156.75, 136.6, 90)
U701_POS = (166.0, 134.75, 0)       # the LED's 5 V data buffer (2026-12-02): north of the LED on the east edge, between
                                    # the SWD Tag-Connect (y <= 132.5) and the LED, next to the AT32's LED_DATA - its line to the
                                    # LED no longer crosses the south-east corner the power input's rails run through
U901_POS = (160.75, 150.2, 270)     # TPS2121 #2, between Port B's macro and the button: IN2 (SYS_IN) west, IN1 east
PWR_CP2_POS = ((158.9, 150.35, 90, 'B'), (157.7, 150.35, 90, 'B'))     # its CP2 divider: the 33k from SYS_IN, the 12k



def east_placement(pp, ic, pw):
    """The east half of both boxes (2026-12-02: one placement, Type B's): the TPS2121 court, the buck, the USB
    interconnect, the power input (pw) with the LED and the button beside it.  pp / ic / pw: the namespaces
    BoardLib.power_path() / interconnect() / power_input() returned.  Every part of blocks 2 and 3
    has its spot here except the B.Cu pin caps (gen_pcb's PIN_CAP pass); the parts Type B's placer chose are pinned
    where it put them, so the two boards can never drift apart."""
    return {
        # the power court: the TPS2121 between the ports (VBUS_A from the west, VBUS_B from the east, SYS_IN north), its
        # dividers as a column east of the four tap pins - one row per tap, north to south PR1 / OV1 / OV2 / CP2, the
        # resistor to the input on F.Cu and the one to GND on B.Cu under it, tap pads west -, the OV-off 10k east of
        # them, the two OV-off FETs east of those, its input caps on the chip's north (VBUS_A) and south (VBUS_B) side
        pp.PMUX_REF: PMUX_POS,
        **{pp.PMUX_TAPS[t][1]: (PMUX_DIV_X, y, 180, 'B') for t, y in zip(('PR1', 'OV1', 'OV2', 'CP2'), PMUX_ROWS)},
        **{pp.PMUX_TAPS[t][0]: (PMUX_DIV_X, y, 180) for t, y in zip(('PR1', 'OV1', 'OV2', 'CP2'), PMUX_ROWS)},
        pp.OV_OFF_R[0]: OV_OFF_R_POS[0], pp.OV_OFF_R[1]: OV_OFF_R_POS[1],
        pp.OV_FETS[0]: OV_FETS_POS[0], pp.OV_FETS[1]: OV_FETS_POS[1],
        pp.PMUX_CIN[0]: PMUX_CIN_POS[0], pp.PMUX_CIN[1]: PMUX_CIN_POS[1],
        pp.SYS_BULK: SYS_BULK_POS,
        # the buck as one tight loop: the TLV62569 at rot 270, its 10 uF across VIN / GND, the inductor west, both 22 uF
        # at the inductor's output end, the feedback divider at FB
        pp.BUCK_REF: BUCK_POS, pp.BUCK_L: BUCK_L_POS, pp.BUCK_CIN: BUCK_CIN_POS,
        pp.BUCK_COUT[0]: BUCK_COUT_POS[0], pp.BUCK_COUT[1]: BUCK_COUT_POS[1],
        pp.BUCK_FB_BOT: BUCK_FB_POS[0], pp.BUCK_FB_TOP: BUCK_FB_POS[1],
        # where Type B's placer put the rest (2026-12-02)
        pp.ILM_R: (138.2, 138.1, 90), pp.SS_CAP: (138.35, 140.75, -90),
        pp.SYS_22U: (140.1, 143.4, 180), pp.SYS_100N: (140.1, 138.1, 180), pp.SYS_1U: (125.35, 132.9, 90),
        pp.DECOUPLE[0]: (125.35, 135.7, 90), pp.DECOUPLE[1]: (127.55, 142.4, 0), pp.DECOUPLE[2]: (130.25, 142.0, 0),
        # the USB interconnect: the TS3USB221 between the ports, the THVD1406 north of Port B, and their resistors
        ic.TS: U301_POS, ic.RS485: U302_POS,
        ic.RESHDN_R: (162.25, 141.65, -90), ic.BIAS_R[0]: (142.4, 150.4, -90), ic.BIAS_R[1]: (137.45, 144.1, 90),
        ic.BUS_SEL_R: (141.25, 152.9, 0), ic.TX_UP: (163.75, 140.75, 90), ic.RX_UP: (160.05, 144.65, 0),
        **port_place(),
        # the power input (2026-12-02) where the button was, its TPS2121 north of it; the LED and the button on the
        # east edge (their passives and the TPS2121's are placed by gen_pcb beside the pins they serve)
        pw.JACK: (PWR_X, USB_C_S_Y, 0), pw.PMUX: U901_POS,
        # its court (2026-12-02), squeezed between Port B's macro (x <= 157.5), the THVD1406's RX pull-up (y <= 145.2),
        # the button (x >= 163.0) and the jack (y >= 155.2): at rot 270 IN2 / SYS_IN faces west towards the first
        # TPS2121, IN1 / VBUS_PWR east, ILM / SS north, PR1 / OV1 south.  VBUS_PWR's clamp south of it, on the way to the
        # jack's west VBUS pad (162.2, 156.5); the 10 uF and the IN1 1 uF west of the clamp and the court; the SYS_IN and
        # SYS_5V 1 uF west of the chip; SS and ILM north; the PR1 / OV1 dividers on B.Cu under its south side
        pw.TVS: (160.1, 153.5, 0),
        pw.CIN[0]: (156.95, 153.4, 90), pw.BULK: (156.7, 146.6, 90),
        pw.CIN[1]: (158.4, 150.6, 90), pw.COUT: (158.4, 148.2, 90),
        pw.SS: (160.3, 147.55, 0), pw.ILM: (162.15, 146.6, 90),
        pw.PR1[0]: (159.2, 152.6, 0, 'B'), pw.PR1[1]: (161.5, 152.6, 0, 'B'),
        pw.OV1[0]: (159.2, 153.95, 0, 'B'), pw.OV1[1]: (161.5, 153.95, 0, 'B'),
        # the CP2 divider (2026-12-03, XCOMP mode): on B.Cu under the SYS_IN / SYS_5V 1 uF, between SYS_IN and the
        # chip's south-west pin 3, tap pads south towards the via that takes CP2 up to the pin (court_taps)
        pw.CP2[0]: PWR_CP2_POS[0], pw.CP2[1]: PWR_CP2_POS[1],
        'D701': LED_POS, 'SW701': BTN_POS,
        'R701': (165.5, 137.95, 0),     # the LED's 100R, between its buffer (U701_POS) and the LED
    }


# ══ Shared route-spec pieces (tools/route.py --board NAME; 2026-12-02, from Type B) ════════════════════════════════
# Everything of the router's plan that belongs to a shared part lives here, so both boxes route their common half the
# same way: the USB-C fan-outs, the TPS2121 court's GND stub, the tie vias of the shared chips' B.Cu caps, the muxes'
# sideband / control escapes and the bundle between the two muxes.
LANE_PITCH = 1.0     # planned lane rows, centre to centre (a pair is 0.46 mm wide: 0.54 mm between two)
# how far past MUX 2's south escape points its common lanes run before the first one turns west: 1.2 mm (was 0.4), so
# the strip under MUX 2's control pins 1-3 (west of the lanes) holds their three vias (mux_escapes, 2026-12-01)
MUX2_TURN = 1.2
MUX1_XY = (MUX1_POS[0], MUX1_POS[1])
MUX2_XY = (MUX2_POS[0], MUX2_POS[1])
# The rails run inside the board (2026-12-01): each USB-C port's D+/D- leave the connector's middle pins north-east for
# the TS3USB221 while VBUS leaves its outer pins north through the TVS and the TPS2552 to the TPS2121 - they must cross,
# and USB stays on the outer layers.  F.Cu costs them 4x, B.Cu 1.5x: short stubs from their pads to In2.Cu / In1.Cu.
NET_LAYER_COST = {r'(VBUS_[AB]|VBUS_PWR|SYS_IN|SYS_5V|\+3V3)$': (4.0, 1.5, 1.0, 1.2)}
POWER_CURRENT = {'SYS_5V': 2.4, 'SYS_IN': 2.4, 'VBUS_A': 2.4, 'VBUS_B': 2.4, 'VBUS_PWR': 2.4, 'SW_3V3': 1.0,
                 '+3V3': 0.6}
# thin branches, not rail-wide spurs (2026-12-01): VBUS's 909k detect resistors and the TPS2121's divider taps, SYS_5V's
# logic loads (the CC controllers, the ID pull-ups, the LED and its buffer)
LIGHT_LOADS = {'VBUS_A': ('R101', 'R201', 'R205'), 'VBUS_B': ('R801', 'R203', 'R207'), 'VBUS_PWR': ('R903', 'R905'),
               'SYS_IN': ('R908',),                                         # U901's CP2 divider (2026-12-03)
               'SYS_5V': ('D105', 'D805', 'D701', 'U701', 'C701', 'C702')}   # D105 / D805: the CC controllers' supply
# The power section (2026-12-02): everything south of the AT32 court's passive row and east of the buck - the TPS2121
# court, the buck, the USB interconnect, both USB-C port macros, the power input, the LED and the button.  A box's
# route_spec keeps the AT32's video-side lines out of it (route.py net_keepout): they only cross it on their way
# round the AT32, and there they wall in the power nets (Type A runs, 2026-12-02: PR1, BOOT0 unrouted).
POWER_SECTION = (122.0, 137.6, X1, Y1)
# The AT32's video-side lines on either box (Type A: the PCs' and the monitor's DDC, the HPD drives, the monitor's and
# the redriver's HPD; Type B: the monitor's HPD, the redriver's PRSNT#; both: MUX_EN and the four mux selects) and the
# keep-out both boxes' route_spec use for them (route.py net_keepout)
VIDEO_AT32_NETS = r'(PORT_[ABC]_(SCL|SDA|HPD_DRV)|MON_(SCL|SDA|HPD)|COM_HPD|RD_(HPD|PRSNT_N)|MUX_EN|MUX[12]_(AB|SB)_SEL)$'
NET_KEEPOUT = [(VIDEO_AT32_NETS, [POWER_SECTION])]
# each USB-C port's D+/D- corridor, north from its connector's middle pins (to the TS3USB221 / THVD1406): no
# auto-placed part there
USB_CORRIDORS = [(PORT_X[1] - 1.1, 143.0, PORT_X[1] + 1.1, 156.3),
                 (PORT_X[8] - 1.1, 145.0, PORT_X[8] + 1.1, 156.3)]   # (its lines go to the TS3USB221 at y ~147)


def port_fanout():
    """Each USB-C port's fan-out under and in front of its connector (2026-12-01), the same for both ports: fixed
    copper laid after the lanes (tools/route.py planned_copper).  The pad row (y USB_C_S_Y - 4.04) runs, west to east,
    GND, VBUS (-2.45), SBU2, CC1, D- (-0.75), D+ (-0.25), D- (+0.25), D+ (+0.75), SBU1, CC2 (+1.75), VBUS (+2.45), GND;
    the locating pegs (NPTH 0.65) sit at +-2.89, 2.6 mm in front of the origin.  Left to the router, VBUS joined its two
    pads by a rail right behind the row - where D- needs its vias to pass under D+ - and its trunk sat where CC2 needed
    a via to cross west under D+/D- (runs 2-4: CC2, D- and the TPS2121's dividers unrouted).  Here:
      * VBUS: each pad by 0.4 mm (1.2 A a pad) to a via 1.5 mm behind it, inboard of the peg (0.94 mm to the peg's centre
        for its 0.25 mm hole clearance, 0.47 mm to the next pad), the two joined on B.Cu 2.8 mm behind the row;
      * D-: both pads to vias right behind them, joined on B.Cu there; from the join's middle (dx -0.25) the D- line
        runs straight north on B.Cu, under the pad row, through its ESD's pad to USB_ESC_Y;
      * D+: both pads joined on F.Cu 1.2 mm in front of the row, across the D- pad between them, down a via (Port A:
        the join's middle, dx +0.30; Port B: its west end, dx -0.80, see USB_FANOUT); from it on B.Cu 45 degrees in to
        the pair's 0.33 mm pitch beside D- and north through its ESD's pad to USB_ESC_Y (2026-12-02: the pair on B.Cu);
      * CC2: a via 1.6 mm in front of its pad, for its way west to the CC clamp and the TUSB320 (on an inner layer or
        F.Cu: the pair holds B.Cu there).
    Each line has a vertex at its ESD pad's centre height, so KiCad sees the track end inside the pad."""
    out = []
    for b, n in ((1, 'A'), (8, 'B')):
        cx, cy = PORT_X[b], USB_C_S_Y
        pad_y, back, rail, dm_y, dp_y, cc_y = cy - 4.04, cy - 3.4, cy - 1.3, cy - 2.75, cy - 5.2, cy - 5.65
        vy = cy - 2.55
        seg = lambda x0, y0, x1, y1, w, L: ('seg', (round(x0, 3), round(y0, 3), round(x1, 3), round(y1, 3), w, L))
        out.append((f'VBUS_{n}', [
            seg(cx - 2.45, back, cx - 1.95, vy, 0.4, 0), ('via', (cx - 1.95, vy)),
            seg(cx - 1.95, vy, cx - 1.95, rail, 0.5, 1), seg(cx - 1.95, rail, cx + 1.95, rail, 0.5, 1),
            seg(cx + 1.95, rail, cx + 1.95, vy, 0.5, 1),
            ('via', (cx + 1.95, vy)), seg(cx + 1.95, vy, cx + 2.45, back, 0.4, 0)]))
        # Both lines leave their join from its middle, so each is as long from the A pins as from the B pins (the
        # plug's orientation): D- north on B.Cu from the middle of its join behind the row (dx -0.265, under A6), D+
        # down a via in the middle of its F.Cu join in front of the row (dx +0.30: 0.20 mm from the D- line, 0.18 mm
        # from A7's pad), then 45 degrees in to dx +0.065 beside D-.
        # D-'s detour behind the row made it 2.4 mm the longer.  That is put back where it comes from, at the
        # breakout (the user, 2026-12-02: length matching next to the mismatch, as TI's TDP142 guide 11.1 rule 5):
        # D+'s join runs further north, at jt, and comes back south to its via - the two lines are then equally long
        # to USB_ESC_Y, taken over both plug orientations (Port A's A and B pins 0.1 mm apart, Port B's 1.0 mm: its via
        # is at the join's end).  The F.Cu there is free since D+'s ESD went to B.Cu; the loop's top (jt ~154.05)
        # stays 0.66 mm clear of the VBUS clamp's courtyard (y <= 153.29).
        if b not in USB_FANOUT:       # Port B: D- joined on B.Cu behind the row, D+ on F.Cu in front (see USB_FANOUT)
            out.append((f'USB_{n}_DM', [
                seg(cx - 0.75, pad_y, cx - 0.75, dm_y, 0.15, 0), ('via', (cx - 0.75, dm_y)),
                seg(cx - 0.75, dm_y, cx + 0.25, dm_y, 0.15, 1),
                ('via', (cx + 0.25, dm_y)), seg(cx + 0.25, dm_y, cx + 0.25, pad_y, 0.15, 0)]))
            out.append((f'USB_{n}_DP', [
                seg(cx - 0.25, pad_y, cx - 0.25, dp_y, 0.15, 0), seg(cx - 0.25, dp_y, cx + 0.75, dp_y, 0.15, 0),
                seg(cx + 0.75, dp_y, cx + 0.75, pad_y, 0.15, 0)]))
            out.append((f'CC2_{n}', [seg(cx + 1.75, pad_y, cx + 1.75, cc_y, 0.15, 0), ('via', (cx + 1.75, cc_y))]))
            continue
        dpx, dmx, dvx = USB_FANOUT[b]
        xm, xp, xv, jy = cx + dmx, cx + dpx, cx + dvx, cy - 5.25
        w = PAIR_W                                          # all of D+ / D-, pad stubs included: the pair's width
        jog = abs(xv - xp)                                  # the 45-degree step from the via in to the pair's pitch
        dm_len = (dm_y - pad_y) + ((xm - (cx - 0.75)) + ((cx + 0.25) - xm)) / 2 + (dm_y - USB_ESC_Y)
        dp_fix = (abs(xv - (cx - 0.25)) + abs(xv - (cx + 0.75))) / 2 + jog * 2 ** 0.5 + (jy - jog - USB_ESC_Y)
        # (pad_y - jt) + (jy - jt) = what D+ is short of D-; jt on the router's 0.05 grid, so a route that joins the
        # loop lands on its line (off the grid, a T-joint 0.024 mm off it was a stub to check_copper), 0.05 mm of skew
        jt = round((pad_y + jy - (dm_len - dp_fix)) / 2 / 0.05) * 0.05
        out.append((f'USB_{n}_DM', [
            seg(cx - 0.75, pad_y, cx - 0.75, dm_y, w, 0), ('via', (cx - 0.75, dm_y)),
            seg(cx - 0.75, dm_y, xm, dm_y, w, 1), seg(xm, dm_y, cx + 0.25, dm_y, w, 1),
            ('via', (cx + 0.25, dm_y)), seg(cx + 0.25, dm_y, cx + 0.25, pad_y, w, 0),
            seg(xm, dm_y, xm, USB_ESD_DM_Y, w, 1), seg(xm, USB_ESD_DM_Y, xm, USB_ESC_Y, w, 1)]))
        jx = sorted({round(cx - 0.25, 3), round(xv, 3), round(cx + 0.75, 3)})     # the join, split at the via's x
        out.append((f'USB_{n}_DP', [
            seg(cx - 0.25, pad_y, cx - 0.25, jt, w, 0), seg(cx + 0.75, jt, cx + 0.75, pad_y, w, 0),
            *[seg(a, jt, c, jt, w, 0) for a, c in zip(jx, jx[1:])],
            seg(xv, jt, xv, jy, w, 0), ('via', (round(xv, 3), round(jy, 3))),
            seg(xv, jy, xp, jy - jog, w, 1), seg(xp, jy - jog, xp, USB_ESD_DP_Y, w, 1),
            seg(xp, USB_ESD_DP_Y, xp, USB_ESC_Y, w, 1)]))
        out.append((f'CC2_{n}', [seg(cx + 1.75, pad_y, cx + 1.75, cc_y, 0.15, 0), ('via', (cx + 1.75, cc_y))]))
    # the power input (2026-12-02): the ports' VBUS fan-out - each VBUS pad to a via behind it, the two joined on B.Cu -
    # so VBUS_PWR leaves by its west pad towards the TPS2121 and never crosses CC2 (the first runs: "VBUS_PWR ... in the
    # way: CC2_PWR").  Its CC pads need nothing planned: each 5.1k Rd sits straight north of its pad.
    cx, cy = PWR_X, USB_C_S_Y
    back, rail, vy = cy - 3.4, cy - 1.3, cy - 2.55
    seg = lambda x0, y0, x1, y1, w, L: ('seg', (round(x0, 3), round(y0, 3), round(x1, 3), round(y1, 3), w, L))
    out.append(('VBUS_PWR', [
        seg(cx - 2.45, back, cx - 1.95, vy, 0.4, 0), ('via', (round(cx - 1.95, 3), round(vy, 3))),
        seg(cx - 1.95, vy, cx - 1.95, rail, 0.5, 1), seg(cx - 1.95, rail, cx + 1.95, rail, 0.5, 1),
        seg(cx + 1.95, rail, cx + 1.95, vy, 0.5, 1),
        ('via', (round(cx + 1.95, 3), round(vy, 3))), seg(cx + 1.95, vy, cx + 2.45, back, 0.4, 0)]))
    return out


def usb_links():
    """The USB pairs both boxes route as pairs in the lane phase (route.py SPEC usb_links, 2026-12-02): Port A's D+/D-
    from the planned pair start (port_fanout, the 'handoff' at USB_ESC_Y, on B.Cu) to the TS3USB221's port A side
    (U301 8 / 7), and the TS3USB221's AT32 side (1 / 2) to the AT32's PA12 / PA11 (U601 33 / 32).  Both on B.Cu (the
    user): F.Cu costs them 5x, so they only come up for the last stretch into the two chips' pins.  Port B's D+/D- stay
    signals (they also go to the THVD1406), from the same planned B.Cu start.
    Each entry: (P net, N net, terminal A, terminal B, options for route_pair)."""
    b_usb = dict(layers=(0, 1), b_cost=(5.0, 1.0))
    hand = lambda b: ('handoff', (PORT_X[b] + USB_FANOUT[b][0], USB_ESC_Y), (PORT_X[b] + USB_FANOUT[b][1], USB_ESC_Y),
                      (0, -1), (1, 1))
    return [
        ('USB_A_DP', 'USB_A_DM', hand(1), ('pads', 'U301', '8', '7'), b_usb),
        # Its two layer changes are planned waypoints (route.py lane_search: a via pair square to the pair, straight
        # runs either side): down to B.Cu just east of the TS3USB221, up again between C607 and R505, 2.3 mm south of
        # the AT32's pins, which the pair then enters straight from the south.  Left to the search (F.Cu at 5x), the
        # vias went right onto the AT32's escape point, under pins 30-35 whose own lines leave south on F.Cu too
        # (AT32_FANOUT_SKIP), and arrived there at 45 degrees: no via row fitted (2026-12-02).
        ('AT32_USB_DP', 'AT32_USB_DM', ('pads', 'U301', '1', '2'), ('pads', 'U601', '33', '32'),
         dict(b_usb, wps=('U301', [(144.25, 147.75, 1, (1, 0)), (159.0, 136.7, 0, (0, -1))]))),
    ]


def court_taps():
    """The TPS2121 court's four taps (2026-12-02): each row's two tap pads (x PMUX_DIV_X - 0.51, F.Cu and B.Cu) joined by
    a via at PMUX_TAP_VIA_X, and a line from it to the chip's pin (east side, x PMUX_POS + 1.15, 0.5 mm apart: PR1, OV1,
    OV2, CP2 north to south).  OV1 and OV2 run in on a 45-degree line; PR1 comes down into its pin from the north and CP2
    up into its pin from the south, past their neighbours' vias with 0.27 mm to spare (between a via and the chip there
    is only 0.25 mm, no room for a line)."""
    px, py = PMUX_POS[0] + 1.15, PMUX_POS[1]
    vx, tx, ex = PMUX_TAP_VIA_X, PMUX_DIV_X - 0.51, px + 0.2           # ex: inside the pin's pad, at its east half
    seg = lambda x0, y0, x1, y1, L=0: ('seg', (round(x0, 3), round(y0, 3), round(x1, 3), round(y1, 3), 0.15, L))
    pins = dict(zip(('PR1', 'OV1', 'OV2', 'CP2'), (py - 0.75, py - 0.25, py + 0.25, py + 0.75)))
    rows = dict(zip(('PR1', 'OV1', 'OV2', 'CP2'), PMUX_ROWS))
    out = []
    for net in ('PR1', 'OV1', 'OV2', 'CP2'):
        y, p = rows[net], pins[net]
        link = [seg(tx, y, vx, y, 0), ('via', (vx, y)), seg(vx, y, tx, y, 1)]
        d = vx - ex                                                      # the 45-degree run's width
        if net == 'PR1':                                                 # down into the pin from the north
            path = [seg(vx, y, ex, y + d), seg(ex, y + d, ex, p - 0.05)]
        elif net == 'CP2':                                               # up into the pin from the south
            path = [seg(vx, y, ex, y - d), seg(ex, y - d, ex, p + 0.05)]
        else:                                                            # 45 degrees to the pin's row, then in
            k = abs(p - y)
            path = [seg(vx, y, vx - k, p), seg(vx - k, p, ex, p)]
        out.append((net, link + path))
    return out + pwr_cp2_tap()


def pwr_cp2_tap():
    """U901's CP2 (2026-12-03, XCOMP mode): pin 3, the south-west corner of its south row, down out of its pad on F.Cu
    and west to a via 0.7 mm in front of the row - clear of SYS_IN's pin 2 and its 1 uF (C903) on F.Cu and of the PR1
    row's pads on B.Cu (0.2 mm) - then on B.Cu up to the 33k's tap pad and across to the 12k's (PWR_CP2_POS).  Pin 4
    (GND), which used to share pin 3's GND via, gets its own from the router."""
    seg = lambda x0, y0, x1, y1, L: ('seg', (round(x0, 3), round(y0, 3), round(x1, 3), round(y1, 3), 0.15, L))
    px, py = U901_POS[0] - 0.75, U901_POS[1] + 1.15                     # pin 3's pad centre (160.0, 151.35)
    vx, vy = px - 0.7, py + 0.45                                        # the via (159.3, 151.8)
    (tx, ty), x12 = (PWR_CP2_POS[0][0], PWR_CP2_POS[0][1] + 0.51), PWR_CP2_POS[1][0]   # the taps, south pads
    return [('CP2_PWR', [seg(px, py + 0.15, px - 0.3, vy, 0), seg(px - 0.3, vy, vx, vy, 0),
                         ('via', (round(vx, 3), round(vy, 3))),
                         seg(vx, vy, tx, vy - (vx - tx), 1), seg(tx, vy - (vx - tx), tx, ty, 1),
                         seg(tx, ty, x12, ty, 1)])]


def shared_tie_vias(mux_refs):
    """The planned spots of the shared chips' pin -> via -> B.Cu cap ties (tools/route.py pin_cap_links):
      * each mux's VCC pin 36 (the west side, between port A's channel-0 "-" pin 35 and GND on 37): the via 0.9 mm west
        of the pin and 0.2 mm south of it, so the channel-0 lane turns north in front of pin 35 as it did before the cap
        left F.Cu - the router's own spot (0.2 mm north) closed it in;
      * the TS3USB221's VCC (pin 10, the south end of its west row): the via 0.6 mm south of the row's line, so BUS_SEL
        (pin 9) can leave west - the router's own spot sat right in front of pin 9 (run 8: BUS_SEL unrouted)."""
    return {f'{mux_refs[0]}.36': (MUX1_XY[0] - 3.9, MUX1_XY[1] - 0.4),
            'U301.10': (138.75, 148.6),
            f'{mux_refs[1]}.36': (MUX2_XY[0] - 3.9, MUX2_XY[1] - 0.4)}


def mux_side_escapes(aux_minus, aux_plus, control=None):
    """The muxes' side pins (2026-12-01): planned stubs and vias.  Each mux's west-side AUX- pins (38 / 39 / 40) leave into
    one pocket beside VCC pin 36's tie via, its east-side AUX+ pins (19 / 17 / 16) into the corner under the corner lane
    pair, MUX 2's control pins (1 / 2 / 3) into the strip above its common lanes - and the router's own vias for the
    first lines closed each pocket on the rest (Type B runs 5 / 6).  Here every line gets its via, staggered so each
    passes its neighbours' vias with at least 0.19 mm to spare; from the vias they go on B.Cu / In2.Cu.  The GND side
    pins (37 west, 18 and 15 east) run straight in to the exposed pad.
      aux_minus / aux_plus: per mux (MUX 1, MUX 2) the nets of pins (38, 39, 40) / (19, 17, 16), the board's own (AUX-/AUX+
      on Type B, SDA/SCL on Type A); control: MUX 2's pins (1, 2, 3) nets, or None to leave them to the router.
    Offsets from the mux's centre (both at rot 0, so both west sides are the same), mm."""
    out = []
    for (mx, my), (n38, n39, n40), (n19, n17, n16) in ((MUX2_XY, aux_minus[1], aux_plus[1]),
                                                       (MUX1_XY, aux_minus[0], aux_plus[0])):
        seg = lambda pts, mx=mx, my=my: [('seg', (round(mx + a, 3), round(my + b, 3), round(mx + c, 3),
                                                  round(my + d, 3), 0.15, 0)) for (a, b), (c, d) in zip(pts, pts[1:])]
        via = lambda a, b, mx=mx, my=my: ('via', (round(mx + a, 3), round(my + b, 3)))
        # the GND side pins sit between escaping signals with no room for a via of their own (run 8: "GND U501.37: no
        # via", 15 / 18 likewise): each runs straight in to the exposed pad (4.5 x 1.7 mm, pin 41) and its 4x2 via
        # array, 0.55 mm from the pin's inner end
        gnd = lambda pts, mx=mx, my=my: [('seg', (round(mx + a, 3), round(my + b, 3), round(mx + c, 3),
                                                  round(my + d, 3), 0.2, 0)) for (a, b), (c, d) in zip(pts, pts[1:])]
        out += [('GND', gnd([(-3.025, -0.2), (-2.1, -0.2)])), ('GND', gnd([(3.025, -0.2), (2.1, -0.2)])),
                ('GND', gnd([(3.025, 1.0), (2.85, 1.0), (2.1, 0.75)]))]
        # the AUX- vias step south-west, each 0.35 mm south of its own line: the southern lines end first, the
        # northern ones run on past them - clear of pin 36's cap on B.Cu (under the spot north of them)
        out += [(n38, seg([(-3.025, 0.2), (-5.6, 0.2), (-5.9, 0.55)]) + [via(-5.9, 0.55)]),
                (n39, seg([(-3.025, 0.6), (-4.7, 0.6), (-5.0, 0.95)]) + [via(-5.0, 0.95)]),
                (n40, seg([(-3.025, 1.0), (-3.8, 1.0), (-4.1, 1.35)]) + [via(-4.1, 1.35)])]
        # east: the AUX+ pins (19 / 17 / 16) under the corner lane pair (pins 20 / 21, entered from the east): the same
        # staircase, stepping south away from the lane (runs 7 / 9: PORT_C_AUX_P, MUX2_COM_AUX_P unrouted)
        out += [(n16, seg([(3.025, 0.6), (3.7, 0.6), (4.0, 0.95)]) + [via(4.0, 0.95)]),
                (n17, seg([(3.025, 0.2), (4.6, 0.2), (4.9, 0.55)]) + [via(4.9, 0.55)]),
                (n19, seg([(3.025, -0.6), (5.5, -0.6), (5.8, -0.25)]) + [via(5.8, -0.25)])]
        if (mx, my) != MUX2_XY or control is None:
            continue
        en, ab, sb = control
        out += [(en, seg([(-2.6, 1.525), (-2.6, 1.85), (-3.85, 2.25)]) + [via(-3.85, 2.25)]),
                (ab, seg([(-2.2, 1.525), (-2.2, 2.0), (-2.95, 2.6)]) + [via(-2.95, 2.6)]),
                (sb, seg([(-1.8, 1.525), (-1.8, 2.6), (-2.05, 2.95)]) + [via(-2.05, 2.95)])]
    return out


def mux_bundle_rows(net, mux_refs, lane_pitch=LANE_PITCH, mux2_turn=MUX2_TURN):
    """Each lane's row through the two S-bends between the muxes (2026-12-01): MUX 2 -> MUX 1's port B and PC C -> MUX 2's
    port B turn one way out of the first part and the other way into the second.  Routed one lane at a time, the first
    lane cut across the others' way in every order (the lanes leave pins 0.8 mm apart, and two 45-degree lanes from
    neighbouring pins are only 0.57 mm apart where they need 0.61), and lanes packed at the minimum pitch closed the last
    one in.  So the bundle is planned: heading west, the planar order is mux channel 0 ... 3 from north to south, each
    lane on its own row, the rows lane_pitch apart (0.54 mm of laminate between two pairs, about 4 W - crosstalk), and
    two waypoints per lane pin the row at both ends of its straight run.  Channel 2's row is the one nearest its mux
    escape, channel 3 runs south of it into the corner pin pair (20 / 21), which it enters from the east.
      net(segment, channel) -> the P net of that channel's lane on that link ('MUX2_COM' / 'PORT_C').
    Returns {P net: (the part the waypoints run away from, [(x, y, layer, travel direction)])} (route_spec lane_wps)."""
    W, E, S, pitch = (-1, 0), (1, 0), (0, 1), lane_pitch
    g = lambda v: round(v / 0.05) * 0.05
    rows = {}
    # MUX 2's common side (south) -> MUX 1's port B (north side, east half; the corner pair faces east)
    mux1_top = MUX1_XY[1] - 1.525 - 0.7                  # MUX 1's north-side escape points (pin centres + the fan-out)
    xa, xb = MUX2_XY[0] - 5.5, MUX1_XY[0] + 4.5           # the straight run: west of MUX 2's lanes, east of MUX 1's
    # Leaving MUX 2 the lanes turn west in nesting order: each runs straight south from its pin pair and turns 0.7 mm
    # deeper than its western neighbour, so their 45-degree runs stay (0.8 + 0.7) / sqrt 2 = 1.06 mm apart.  Turning all
    # at once, channels 0 and 2 (pins 1.6 mm apart) left channel 1 a 1.13 mm slot where it needs 1.22 (2026-12-01).
    mux2_bottom = MUX2_XY[1] + 1.525 + 0.7
    for k, y in enumerate((mux1_top - 0.5 - 2 * pitch, mux1_top - 0.5 - pitch, mux1_top - 0.5, MUX1_XY[1] - 1.25)):
        x_pin = MUX2_XY[0] + (k - 1.5) * 0.8          # common side channel k, west to east
        rows[net('MUX2_COM', k)] = (mux_refs[1], [(g(x_pin), g(mux2_bottom + mux2_turn + 0.7 * k), 0, S),
                                                  (g(xa), g(y), 0, W), (g(xb), g(y), 0, W)])
    # MUX 2's port B (north side, east half; the corner pair faces east) -> PC C's receptacle
    mux2_top = MUX2_XY[1] - 1.525 - 0.7
    xa, xb = MUX2_XY[0] + 5.0, PC_X[2] - 7.5          # east of MUX 2's lanes, west of PC C's receptacle
    for k, y in ((2, mux2_top - 0.5), (1, mux2_top - 0.5 - pitch), (0, mux2_top - 0.5 - 2 * pitch),
                 (3, mux2_top - 0.5 + pitch)):
        rows[net('PORT_C', k)] = (mux_refs[1], [(g(xa), g(y), 0, E), (g(xb), g(y), 0, E)])
    return rows


# -- video ESD (2026-12-03) ------------------------------------------------------------------------------------------
# Every video receptacle (both boxes, all four ports) gets IEC 61000-4-2 protection right behind its pad row: three
# TPD4E02B04 (C106794, 0.25 pF, 3.6 V; TI's HDMI 2.0 / USB 3.1 part) on the eight lane lines and a TPD4E05U06 (C138714,
# 5.5 V) on the slow lines.  Both are TI's DQA USON-10 flow-through package: pins 1-5 on one long side (IO IO GND IO IO),
# 10-6 opposite them (NC NC GND NC NC); a line enters on its IO pin and runs straight across to the NC pin opposite,
# which carries the same net (TI: the NC pins are there for straight-through routing).
# The receptacles' pins are 0.5 mm apart in P, GND, N groups (1/2/3, 4/5/6, 7/8/9, 10/11/12) - the package's own pitch.
# So each package is centred on a receptacle *slot* (slot s = pin s's position along the row, slot 0 one pitch beyond
# pin 1) with its GND pin on a slot that is ground or free, and every line runs dead straight from its pad into the
# package: lane packages on slots -1, 5 and 11 (pin 1 / pins 3 4 6 7 / pins 9 10 12; each lane line through exactly one
# TPD4E02B04 channel, so P and N see the same load), the sideband one on Type A's GND pin 17 (SCL 15, SDA 16, +5 V 18,
# HPD 19) and Type B's GND pin 16 (AUX+ 15, AUX- 17, HPD 18).  Packages 3.0 mm apart: 0.5 mm between bodies, courtyards
# at 0.1 mm (tools/gen_footprints.py CRTYD_MARGIN).  An ESD's GND pins (3 and 8) are tied across the package and
# straight onto the receptacle's GND pin in line with them, so a strike returns to the connector it came in on;
# the slot -1 package has no GND pin in line and goes to the receptacle's shell leg on that side instead.  The lanes leave the far row in
# the receptacle's own pattern, so they are routed from there as they were from the pads.
ESD_FP = 'CustomFootprints:TI_USON-10_2.5x1.0mm_P0.5mm'
ESD_LANE = ('Power_Protection:TPD4E02B04DQA', 'TPD4E02B04', 'C106794', 'TPD4E02B04DQAR')
ESD_SIDE = ('Power_Protection:TPD4E05U06DQA', 'TPD4E05U06', 'C138714', 'TPD4E05U06DQAR')
ESD_LANE_SLOTS = (-1, 5, 11)
# per receptacle footprint (local coordinates, the pads' far end towards -y): pin 1's x, the pads' inner end, the ESD
# row's centre, the sideband package's centre slot and how much deeper its row is
# (courtyards measured as tools/check_spacing.py does, line width included, 0.11 mm apart (its MIN_COURTYARD_GAP 0.1):
# the receptacle's pad side at -4.845 / -6.045,
# the ESD's half height 0.845).  Type B's sideband package centres on pin 16, only 2.5 mm from the lane package on pin
# 11, so it sits a row deeper (side_dy) - its lines (pins 15 / 17 / 18) pass the lane package 0.6 mm clear of its
# courtyard; Type A's, on pin 17, stays in the row (3.0 mm).
REC_GEOM = {'A': dict(pad1_x=4.5, pad_end=-4.69, esd_y=-5.80, side_slot=17, side_dy=0.0, sh=(7.25, -2.59), spare={}),
            'B': dict(pad1_x=5.5, pad_end=-5.89, esd_y=-7.00, side_slot=None, side_dy=0.0, sh=(8.25, -2.09),
                      spare={'15': 13, '17': -2, '18': -3})}
# (the far package's outer two channels, -3 and -2, for the two lines that cross: slot 0, next to the pin-1 lane, left
# PORT_C_AUX_N no way out in two full runs, 2026-12-03 - J403's lanes come in from the west, past that package)
# spare (2026-12-03, the user): Type B's slow lines are 3.3 V (AUX+ / AUX- / HPD), within the TPD4E02B04's 3.6 V, so
# they take the lane packages' free channels - AUX+ the pin-11 package's slot 13 beside it, AUX- and HPD the pin-1
# package's slots -2 and -3 (they cross under the lanes anyway: the mux has AUX- on its west end) - and Type B has three
# packages a port.  Type A's are 5 V (DDC, HPD, +5 V): above the TPD4E02B04's 3.6 V (breakdown 5.5 V minimum), so they
# keep their own TPD4E05U06 (5.5 V) and Type A has four.  An IO pin's line is a branch here: the stub runs across the
# package from the IO pin to the NC pin opposite, and the router joins the line there from the board side.
# (sh: the shell leg on pin 1's side, rear - the slot -1 package's ground: straight back beside pin 1's pad, then
# 45 degrees into the leg's plated slot, 0.6 mm inside its end; 0.86 mm clear of pin 1's pad)


def esd_slot_net(rec_pins, slot, spare=None):
    """The receptacle net a package pin on `slot` carries: the pin's own net, but no ground (an IO pin over a GND slot
    stays free) and nothing past the row's ends; or a slow line given a spare channel there (spare: receptacle pin ->
    slot)."""
    for pin, s in (spare or {}).items():
        if s == slot:
            return rec_pins.get(pin)
    n = rec_pins.get(str(slot))
    return None if n in (None, 'GND') or str(slot) in (spare or {}) else n


def _rec_xy(rec_pos, lx, ly):
    X, Y, rot = rec_pos
    a = math.radians(rot)
    return (round(X + lx * math.cos(a) + ly * math.sin(a), 4), round(Y - lx * math.sin(a) + ly * math.cos(a), 4))


def _esd_y(g, c):
    """A package's centre row (receptacle-local y): the lane row, or the sideband's own (side_dy deeper)."""
    return g['esd_y'] + (g['side_dy'] if c == g['side_slot'] else 0.0)


def esd_place(kind, rec_pos, esds):
    """{ref: (x, y, rot)} for the packages video_esd made: each on its slot, as the receptacle is turned."""
    g = REC_GEOM[kind]
    return {ref: _rec_xy(rec_pos, g['pad1_x'] - 0.5 * (c - 1), _esd_y(g, c)) + (rec_pos[2],) for ref, c in esds}


def esd_stubs(kind, rec_pos, rec_pins, esds, line_w, lanes=None):
    """The fixed copper from the receptacle's pads through the ESD (route_spec lane_stubs): [(net, items)].  Each line
    straight from inside its pad across the package to the far pad's centre; each package's GND pins tied across and
    to the receptacle's GND pin in line (or, the slot -1 package, its shell leg), one entry per package.  lanes: net ->
    width for the lines (default line_w); the +5 V and GND take 0.2 mm, the other slow lines 0.15."""
    g = REC_GEOM[kind]
    y_pad = g['pad_end'] + 0.15
    seg = lambda a, b, w: ('seg', _rec_xy(rec_pos, *a) + _rec_xy(rec_pos, *b) + (w, 0))
    lines, gnd = {}, []
    for ref, c in esds:
        y_in, y_out = _esd_y(g, c) + 0.4, _esd_y(g, c) - 0.4
        for j in range(-2, 3):
            s = c + j
            x = g['pad1_x'] - 0.5 * (s - 1)
            if j == 0:
                items = [seg((x, y_in), (x, y_out), 0.2)]
                if rec_pins.get(str(s)) == 'GND':
                    items.append(seg((x, y_pad), (x, y_in), 0.2))
                else:
                    sx, sy = g['sh']
                    yk = sy - 0.6 - (sx - x)
                    items += [seg((x, y_in), (x, yk), 0.2), seg((x, yk), (sx, sy - 0.6), 0.2)]
                gnd.append(('GND', items))
                continue
            net = esd_slot_net(rec_pins, s, g['spare'])
            if net:
                w = (lanes or {}).get(net, line_w if net.endswith(('_P', '_N')) else 0.2 if net.endswith('_5V') else 0.15)
                branch = s in g['spare'].values()          # a slow line on a spare channel: across the package only
                lines.setdefault(net, []).append(seg((x, y_in if branch else y_pad), (x, y_out), w))
                d = g.get('spare_via', {}).get(s) if branch else None
                if d:
                    lines[net] += [seg((x, y_out), (x, y_out - d), w), ('via', _rec_xy(rec_pos, x, y_out - d))]
    return list(lines.items()) + gnd


def esd_skip(esds, rec_ref, rec_pins):
    """The pads a lane link must not start from (route_spec lane_skip): the receptacle's lane pads and the packages'
    near-row pins - the lanes start at the far row."""
    skip = {f'{rec_ref}.{p}' for p, n in rec_pins.items() if n and n.endswith(('_P', '_N'))}
    for ref, _ in esds:
        skip |= {f'{ref}.{p}' for p in ('1', '2', '4', '5')}
    return skip
