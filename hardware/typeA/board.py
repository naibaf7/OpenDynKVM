"""
Type A switch board -- schematic netlist and PCB specs (hardware/typeA/board.py).

The 3:1 Type A extension box: the Type B box (hardware/typeB/board.py) with the video path changed for the Type A
interface (extensions_plan.md §9).  Same 70 x 64 mm outline, the same USB-C ports, power path, LINK interconnect,
AT32F405 (the same pin map: one firmware for both boxes, PC14 high = Type A), button and LED; the generic generators
in hardware/tools/ import it (uv run tools/gen_schematic.py --board typeA / uv run tools/gen_pcb.py --board typeA).
The blocks the two boxes share are copies of Type B's: a fix there belongs here too.

Board: 70 x 64 mm 3:1 Type A box.
  - 3 receptacles on the north edge (PC A/B/C) and 1 on the south edge (monitor), 19-pin right-angle SMD
    (C5151728).  A Type A cable is straight (pin n to pin n), so all four use one pin order (KiCad's Connector:HDMI_A)
  - 2 x TMUXHS4612 2:1 muxes as on Type B: the four TMDS pairs on the data channels, DDC SCL/SDA on the DDC_AUX
    sideband pair (5 V tolerant sidebands, tmuxhs4612.pdf 7.1: 5 V CMOS signals at 65 ohm typ; TI's own Type A example,
    figure 8-1/8-2).  The plan's level shifting for the mux (§9.1 point 3) is therefore not needed
  - PI3HDX12311 hybrid redriver (C49454029; 2026-12-01, was a TMDS181) between MUX 1's common side and the monitor:
    3.3 V only, DC-coupled both ways (its inputs terminate 50 ohm to VDD like a sink, its outputs drive the monitor's
    termination), pin-strap mode at its defaults, DDC listener on the monitor's DDC for the PC's SCDC writes
  - EDID emulation (§9.2): the AT32's I2C1/I2C2/I2C3 answer EDID (0x50) on the three PCs' DDC lines directly (5 V
    tolerant pins, the PCs' own pull-ups); the firmware switches the one for the PC that has the monitor off, so that
    PC's DDC (EDID, SCDC, HDCP) reaches the monitor through the muxes.  The monitor's EDID is read by the AT32 itself
    (bit-banged on PB8/PB9) while the muxes are off
  - HPD: the AT32 drives each PC's HPD itself (PA4/PA5/PA6, through 1k), held high once a monitor EDID is cached, so
    the PCs keep their displays when the box switches; the mux HPD channels stay unused.  The monitor's HPD goes to
    the AT32 (PA0), which drives the redriver's HPD (PA15) after it
  - +5 V to the monitor's pin 18 from SYS_5V through a 0.2 A PTC (the monitor's EDID chip, its HPD pull-up); each PC's
    pin 18 feeds that port's 47k DDC pull-ups (the sink side's, TI table 8-1)
  - CEC (pin 13) and the utility pin (14) unconnected (§9.1 point 4)
  - Video ESD (2026-12-03, extension_base VIDEO ESD): on every receptacle three TPD4E02B04 (C106794, 0.2 pF, flow-through
    USON-10) on the TMDS pairs and a TPD4E05U06 (C138714, 5.5 V working) on DDC / HPD / +5 V, in a row right behind
    the receptacle's pads, each lane straight through its package
  - The redriver's EQLS / EQHS / FG straps (pins 12 / 13 / 28) each get a pull-up and a pull-down pad, DNP (R508-R513:
    marked DNP, out of the BOM / CPL, no stencil openings - tools/make_fab.py): open = "F", the datasheet default

CABLE ORIENTATION: the Type A cable is straight, so a north receptacle (rot 180) lists D2+ ... CK- from west to east
and the monitor's (rot 0) CK- ... D2+, the mirror image.  Every part on the path passes the order through unchanged -
the muxes (channel 0 = D2 ... 3 = CLK on both sides) and the PI3HDX12311 (flow-through, no lane or polarity swap, the
clock fixed on its channel D) - so the reversal is copper's: with the redriver at rot 270 its outputs meet the
monitor receptacle straight, and between MUX 1 and its inputs every lane crosses every other one and each pair's legs
cross once (6 lane crossings + 4 P/N twists in tools/check_lanes.py --board typeA, all in that one stretch).  It has to
be there: the P/N swap can only come before the redriver, and the outputs need no reordering.  Since 2026-12-02 it is
planned copper (_com_reversal, laid whole by tools/route.py planned_lanes): a bubble-sort network of four rounds of
neighbour swaps, each an X of two pairs at 45 degrees with one on B.Cu, every lane down and up once (two vias a leg, its
P/N twist folded into its staggered dive vias), every lane three swaps long - no skew from the reversal, 16 vias.
Before the redriver, so it equalises what the vias cost.  (The TMDS181's input lane swap used to leave only the four P/N
twists; no flow-through part can do the reversal, a mirrored receptacle could.)

HIGH-SPEED RULES: as on Type B (100 ohm differential over the JLC04161H-3313 stack-up, P/N matched 0.15-0.3 mm,
lanes within 0.5-1 mm, 45-degree corners, solid In1.Cu under F.Cu lanes), for 6 Gbps.
"""

import math
import os
import sys
import uuid

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HERE, 'typeA.kicad_sch')
SYSLIB = '/usr/share/kicad/symbols'
PRJLIB = os.path.join(HERE, 'KVM.kicad_sym')   # shared custom-symbol library (all boards)
PROJECT = 'typeA'
ROOT_UUID = '34e3aec6-b707-5a6f-98b8-e8054f95d070'
NS = uuid.UUID('67fa35f8-1b96-5a48-875f-25904463005b')  # fixed namespace for stable UUIDs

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
PORT_PLACE = EB.port_place()     # both ports: the macro at each connector, each port's data-line ESD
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
# ══ 1. / 8. USB-C ports: one macro each (Port A: USB/LINK in block 1, Port B: LINK in block 8) ══
# Every part that belongs to one port only, created in the same order for both ports, so their references pair up
# block to block (C101 <-> C801, U102 <-> U802 ...): the PCB places Port A's macro and copies it to Port B 16 mm east
# (PORT_MACRO, MACRO_TWINS).  The shared power path is block 2.
lib.block(1)
lib.port_macro('A')
lib.block(8)
lib.port_macro('B')

# ══ 2. Power path: TPS2121 priority mux + the 3.3 V buck ═══════════════════════
lib.block(2)
# the shared power path (extension_base.BoardLib.power_path: the same parts, values and references on both boxes; the
# PI3HDX12311 alone takes 220 mA from 3.3 V, 726 mW typ)
PP = lib.power_path()
SYS_BULK, PMUX_REF, PMUX_CIN, BUCK_REF, BUCK_CIN, BUCK_COUT = (PP.SYS_BULK, PP.PMUX_REF, PP.PMUX_CIN, PP.BUCK_REF,
                                                                PP.BUCK_CIN, PP.BUCK_COUT)
# Enable the 2 x TPS2552 from each port's own TUSB320LAI ID pin (active-low EN): when a downstream device attaches to
# the port, ID goes low -> the port's switch turns on and SYS_5V flows out.  The pull-ups (100k to SYS_5V) are in the
# port macro (block 1/8).

# ══ 3. USB-C interconnect (TS3USB221 + THVD1406) ═════════════════════════════
lib.block(3)
IC = lib.interconnect()          # shared (extension_base.BoardLib.interconnect)
# ══ 9. Power input (2026-12-02): a power-only USB-C and the TPS2121 that prefers it to the chain (shared) ══
lib.block(9)
PW = lib.power_input()
# ══ 4. Video connectors (north A/B/C, south monitor) ══════════════════════════
lib.block(4)
# Four 19-pin receptacles (C5151728), one pin order for all (the cable is straight): 1/3 = D2 +/-, 4/6 = D1, 7/9 = D0,
# 10/12 = CLK, 2/5/8/11 = the pairs' shields (GND), 13 = CEC (unconnected), 14 = utility (unconnected), 15 = SCL,
# 16 = SDA, 17 = DDC/CEC ground, 18 = +5 V (from the source), 19 = HPD (from the sink).
TA_FP = 'CustomFootprints:Video_Receptacle_A19F-S-D'


# Each receptacle's video ESD: {receptacle ref: (its pin map, [(ESD ref, centre slot)])}; the placement and the
# router's stubs read it.
VIDEO_ESD = {}
GND_PINS = {str(k): 'GND' for k in (2, 5, 8, 11, 17)}


def type_a(net, five_v, hpd):
    pins = {'1': f'{net}_D2_P', '3': f'{net}_D2_N', '4': f'{net}_D1_P', '6': f'{net}_D1_N',
            '7': f'{net}_D0_P', '9': f'{net}_D0_N', '10': f'{net}_CK_P', '12': f'{net}_CK_N',
            '2': 'GND', '5': 'GND', '8': 'GND', '11': 'GND', '17': 'GND', 'SH': 'GND',
            '13': None, '14': None, '15': f'{net}_SCL', '16': f'{net}_SDA', '18': five_v, '19': hpd}
    ref = lib.part('J', 'Connector:HDMI_A', 'Type A', TA_FP, pins, lcsc='C5151728', mpn='HDMI-A-19F-S-D')
    # its video ESD (extension_base VIDEO ESD, 2026-12-03): three TPD4E02B04 on the lanes, a TPD4E05U06 on the 5 V
    # slow lines (SCL, SDA, +5 V, HPD) - four a port on this board
    VIDEO_ESD[ref] = ({**pins, **GND_PINS}, lib.video_esd('A', {**pins, **GND_PINS}))
    return ref


# PC-facing: the box is the PC's sink.  The PC's +5 V (pin 18) feeds this port's 47k DDC pull-ups (the sink side's, TI
# table 8-1; the PC's own 1.5-2.2k do the work) and, since 2026-12-02, its HPD: 1k from that +5 V, as a real sink does,
# pulled low by a 2N7002.  So HPD can only be high while that PC gives +5 V - HDMI's rule for a sink, and an unpowered
# PC is no longer fed 3.3 V through 1k (scratch/analysis.md 2.4) - and it is HDMI's 5 V level.  The FET's gate is
# pulled up 100k to the same PC +5 V (scratch/analysis-2.md 1.1 / 1.4): whenever that PC is on, the FET is on and
# HPD low - an unpowered box, an AT32 in reset or blank, a released pin - until the firmware pulls the gate low through
# PORT_x_HPD_DRV (PA4-PA6: output low = HPD high, input = HPD low; never driven high, the pins are 5 V tolerant as
# inputs).  With 10k to +3V3 the gate fell to 0 V when the box lost power and HPD rose to the PC's 5 V: a monitor
# with no EDID behind it.  A 5 V gate also turns the 2N7002 (V_GS(th) up to 2.5 V) fully on.
PC_SIDEBAND = {}       # net -> its SCL / SDA pull-ups, HPD pull-up and the gate's pull-up (the PCB spec places them)
HPD_FETS = {}          # net -> the 2N7002 that pulls its HPD low
for net in ('PORT_A', 'PORT_B', 'PORT_C'):
    type_a(net, f'{net}_5V', f'{net}_HPD')
    PC_SIDEBAND[net] = [lib.R('47k', f'{net}_SCL', f'{net}_5V'), lib.R('47k', f'{net}_SDA', f'{net}_5V'),
                        lib.R('100k', f'{net}_HPD_DRV', f'{net}_5V'), lib.R('1k', f'{net}_HPD', f'{net}_5V')]
    HPD_FETS[net] = lib.part('Q', 'Transistor_FET:2N7002', '2N7002', SOT23,
                             {'1': f'{net}_HPD_DRV', '2': 'GND', '3': f'{net}_HPD'}, lcsc='C8545', mpn='2N7002')

# Monitor-facing: the box is the monitor's source.  Its +5 V from SYS_5V through a 0.2 A PTC (the source's +5 V must
# be current limited); its DDC pull-ups 10k to that 5 V: weak enough that with a PC connected through the muxes (its
# own ~2k) the bus stays under the 3 mA a DDC device sinks, strong enough for the AT32's slow EDID read while the muxes
# are off.  MON_HPD 100k down; the monitor lifts it through its own 1k to our +5 V.
type_a('MON', 'MON_5V', 'MON_HPD')
MON_PTC = lib.part('F', 'Device:Polyfuse', '0.2A', 'Fuse:Fuse_0805_2012Metric', {'1': 'SYS_5V', '2': 'MON_5V'},
                   lcsc='C20976', mpn='SMD0805P020TF')
MON_CAP = lib.C('100nF', 'MON_5V')
# the monitor's sideband passives in the PC ports' order (SCL pull-up, SDA pull-up, HPD pull-down): the PCB places
# all four receptacles' sets the same way round their own pins (SB_MACRO)
MON_SIDEBAND = [lib.R('10k', 'MON_SCL', 'MON_5V'), lib.R('10k', 'MON_SDA', 'MON_5V'), lib.R('100k', 'MON_HPD', 'GND')]

# ══ 5. Video mux (2 x TMUXHS4612) + PI3HDX12311 ═══════════════════════════════════════
lib.block(5)
# As on Type B: MUX 1 = Port A (one stage) or MUX 2's common side (Port B/C, two stages), common side towards the
# monitor; EN = the AT32's MUX_EN with a pull-up and the selects pulled down (Port A without firmware).
# Channels: 0 = D2, 1 = D1, 2 = D0, 3 = CLK, P on the D-k- pins - the receptacles' west-to-east order.
# Sidebands: DDC_AUX+ = SCL, DDC_AUX- = SDA (TI figure 8-2), 5 V on 5 V tolerant pins.  HPD channels unused: the AT32
# drives each PC's HPD (block 4).  MUX 1's common DDC is the monitor's (MON_SCL/MON_SDA): the active PC talks to the
# monitor directly, the redriver only listens (its DDC listener, below).
MUX_REFS = []        # MUX 1, MUX 2 (filled below; the placement and the route-spec use them)
LANES = ('D2', 'D1', 'D0', 'CK')


def tmux(common, port_a, port_b, sel_ab, sel_sb, ddc):
    """The board-specific net names passed into the shared mux macro: channels 0..3 = D2/D1/D0/CK, P on the minus
    pin and N on the plus pin; the sidebands are SCL/SDA on the AUX+/AUX- pins (the HPD pins stay open).
    ddc: (common SCL, common SDA, A SCL, A SDA, B SCL, B SDA)"""
    def lanes(net):
        return tuple((f'{net}_{lane}_P', f'{net}_{lane}_N') for lane in LANES)

    def sideband(scl, sda):
        return (None, scl, sda)

    ref, cap = EB.mux(lib, (lanes(common), lanes(port_a), lanes(port_b)),
                      (sideband(ddc[0], ddc[1]), sideband(ddc[2], ddc[3]), sideband(ddc[4], ddc[5])),
                      sel_ab, sel_sb)
    MUX_REFS.append(ref)


tmux('COM', 'PORT_A', 'MUX2_COM', 'MUX1_AB_SEL', 'MUX1_SB_SEL',
     ('MON_SCL', 'MON_SDA', 'PORT_A_SCL', 'PORT_A_SDA', 'MUX2_COM_SCL', 'MUX2_COM_SDA'))
tmux('MUX2_COM', 'PORT_B', 'PORT_C', 'MUX2_AB_SEL', 'MUX2_SB_SEL',
     ('MUX2_COM_SCL', 'MUX2_COM_SDA', 'PORT_B_SCL', 'PORT_B_SDA', 'PORT_C_SCL', 'PORT_C_SDA'))
_en_pull, _sel_pulls = EB.mux_passives(lib)
MUX_PULLS = [_en_pull] + _sel_pulls

# PI3HDX12311 hybrid redriver (PI3HDX12311.pdf DS46192 rev 4-2; 2026-12-01, was a TMDS181) between MUX 1's common
# side and the monitor, DC-coupled both ways: its inputs terminate 50 ohm to VDD like a sink (RX AC or DC coupled, table
# 10; VDD 3.135-3.465 V for a DC-coupled RX, the buck's 3.33 V), its outputs drive the monitor's termination (TX DC).
#   Straps (4-level: 0 = GND, R = 68k to GND, F = open, 1 = VDD): all open, the datasheet's defaults - MODE F (TX DC
#   coupled, DDC listener on, HDMI 1.4 until the PC's SCDC write says otherwise), EQLS F (5.5 dB at 3 GHz for 6 Gbps
#   TMDS), EQHS F (7.8 dB at 4 GHz for FRL), FG F (+1.4 dB), SW F; N1SW[1:0] = 00 through their own pull-downs.
#   HPD = the AT32's RD_HPD (PA15, 3.3 V; the pin takes 3.8 V at most): the firmware raises it while the monitor's HPD
#   is high and drops it for > 2 ms on every switch, which clears the snooped SCDC state (the monitor's own HPD stays
#   high across a switch, so it alone would keep the last PC's).  Its 100k pull-down holds unplug mode while the AT32
#   is in reset.
#   DDC listener: DDC_SCL / DDC_SDA are 3.3 V inputs (VDD + 0.3 V at most) on the monitor's 5 V DDC, so each listens
#   through a BSS138 - gate on +3V3, source on the 3.3 V side with 22k to +3V3, drain on MON_SCL / MON_SDA - the
#   open-drain level shifter, used one way.  The 22k adds 0.15 mA to whoever pulls the bus low.
#   Lanes: channel D must carry the TMDS clock (FRL lane 3), A-C take the data lanes in any order: A = D2, B = D1,
#   C = D0, D = CLK, P on P (module docstring: the outputs then meet the monitor receptacle straight).
RD_CH = {'D2': ('1', '2', '27', '26'), 'D1': ('4', '5', '24', '23'), 'D0': ('7', '8', '21', '20'),
         'CK': ('10', '11', '18', '17')}       # lane: (input P, input N, output P, output N)
rd = {'3': '+3V3', '6': '+3V3', '9': '+3V3', '22': '+3V3', '14': 'GND', '30': 'GND', '33': 'GND',
      '12': 'RD_EQLS', '13': 'RD_EQHS', '28': 'RD_FG', '15': None, '16': None,   # EQLS, EQHS, FG: strap pads; SW, MODE open ("F")
      '25': None, '29': None,                                          # N1SW0 / N1SW1: their pull-downs ("L")
      '19': 'RD_HPD', '32': 'RD_SCL', '31': 'RD_SDA'}
for lane, (ip, in_, op, on) in RD_CH.items():
    rd.update({ip: f'COM_{lane}_P', in_: f'COM_{lane}_N', op: f'MON_{lane}_P', on: f'MON_{lane}_N'})
RD_REF = lib.part('U', 'KVM:PI3HDX12311', 'PI3HDX12311', 'CustomFootprints:Diodes_X1-QFN-32-1EP_2.9x4.5mm_P0.4mm', rd,
              lcsc='C49454029', mpn='PI3HDX12311XEAEX')
RD_SHIFT = [lib.part('Q', 'Transistor_FET:BSS138', 'BSS138', SOT23, {'1': '+3V3', '2': f'RD_{n}', '3': f'MON_{n}'},
                 lcsc='C52895', mpn='BSS138') for n in ('SCL', 'SDA')]
RD_PULLS = [lib.R('22k', 'RD_SCL', '+3V3'), lib.R('22k', 'RD_SDA', '+3V3')]
# one 100 nF per VDD pin, 4.7 uF bulk (its application schematic and figure 4); placed at the chip's ends (PCB spec)
RD_DECOUPLE = [lib.C('100nF', '+3V3') for _ in range(4)]
# Strap pads, unfitted (2026-12-03, Diodes' reference design PI3HDX12311_HDMI2P1_SRC_APP_SCH_REVD: "RSVD" pull-up and
# pull-down on every strap): the equaliser and flat-gain straps stay at "F" (open) as above, but a link that fails at
# bring-up can be tuned with a resistor instead of a wire on a 0.4 mm QFN - 0 ohm up = "1", 0 ohm down = "0", 68k down
# = "R" (the datasheet's 4-level table).  EQLS (pin 12), EQHS (13) and FG (28): a pull-up and a pull-down each.
RD_STRAP_PADS = [lib.part('R', 'Device:R', 'DNP', R0402, {'1': net, '2': rail}, dnp=True)
                 for net in ('RD_EQLS', 'RD_EQHS', 'RD_FG') for rail in ('+3V3', 'GND')]
RD_BULK = lib.C('4.7uF', '+3V3')

# ══ 6. AT32F405 (crystal-less 48 MHz HICK) ═══════════════════════════════════
lib.block(6)
# The Type B box's pin map (typeB/board.py block 6), with the Type A roles on the pins Type B leaves to it:
#   PB6/PB7 I2C1 SCL/SDA = PC A's DDC, PB10/PB3 I2C2 = PC B's, PA8/PB4 I2C3 = PC C's (the EDID slaves, table 5's I2C
#   pins), PB8/PB9 = the monitor's DDC (bit-banged EDID read), PA4/PA5/PA6 = the PCs' HPD, PA15 = RD_HPD,
#   PA0 = MON_HPD.  All of them 5 V tolerant (FT/FTf; PA0/PA4-PA6 FTa as digital pins).  PC14 high: Type A.
at = {str(p): None for p in range(1, 49)}
at.update({'1': '+3V3', '28': '+3V3', '48': '+3V3', '9': '+3V3', '8': 'GND', '23': 'GND', '47': 'GND',
           '7': 'NRST', '44': 'BOOT0', '2': 'BUTTON', '3': 'BOARD_ID',
           '10': 'MON_HPD', '11': 'MUX_EN', '12': 'LINK_TX', '13': 'LINK_RX',
           '14': 'PORT_A_HPD_DRV', '15': 'PORT_B_HPD_DRV', '16': 'PORT_C_HPD_DRV', '17': 'LED_DATA',
           '18': 'MUX1_AB_SEL', '19': 'MUX1_SB_SEL', '20': 'MUX2_AB_SEL', '35': 'MUX2_SB_SEL',
           '41': 'BUS_SEL', '22': 'FAULT_A', '24': 'FAULT_B', '30': 'DBG_TX',
           '42': 'PORT_A_SCL', '43': 'PORT_A_SDA', '21': 'PORT_B_SCL', '39': 'PORT_B_SDA',
           '29': 'PORT_C_SCL', '40': 'PORT_C_SDA', '45': 'MON_SCL', '46': 'MON_SDA', '38': 'RD_HPD',
           '32': 'AT32_USB_DM', '33': 'AT32_USB_DP', '34': 'SWDIO', '37': 'SWCLK'})
lib.part('U', 'KVM:AT32F405CCT7', 'AT32F405CCT7', 'Package_QFP:LQFP-48_7x7mm_P0.5mm', at,
     lcsc='C47115471', mpn='AT32F405CCT7')
BOOT0_PULL = lib.R('3.3k', 'BOOT0', 'GND')      # 3.3k: the datasheet's "3.3 kOhm or below" (pin table note 7); 10k until 2026-12-02
lib.part('TP', 'Connector:TestPoint', 'BOOT0', 'TestPoint:TestPoint_Pad_D1.0mm', {'1': 'BOOT0'}, in_bom=False)
# PC14 = the board strap: 10k to +3V3 here, to GND on Type B.
BOARD_STRAP = lib.R('10k', 'BOARD_ID', '+3V3')       # PC14 high: Type A
lib.part('J', 'Connector:Conn_ARM_SWD_TagConnect_TC2030-NL', 'SWD AT32',
     'Connector:Tag-Connect_TC2030-IDC-NL_2x03_P1.27mm_Vertical',
     {'1': '+3V3', '2': 'SWDIO', '3': 'NRST', '4': 'SWCLK', '5': 'GND', '6': 'DBG_TX'}, in_bom=False)
# VDDA dedicated decoupling (pin 9, analog rail) -- placed beside the AT32, same net as other +3V3
lib.C('100nF', '+3V3')                     # VDDA's 100 nF: on B.Cu under pin 9 (PIN_CAP_CHIPS)
VDDA_BULK = lib.C('1uF', '+3V3')
AT_DECOUPLE = [lib.C(v, '+3V3') for v in ('100nF', '100nF', '100nF', '100nF', '1uF')]   # the 100 nF: B.Cu, per pin
# NRST: the 100 nF only (the pin has a permanent 65-130k pull-up); the button on PC13's own pull-up (as on Type B)
NRST_CAP = lib.C('100nF', 'NRST')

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
    1: '1. USB-C Port A (USB / LINK): connector, TVS, TUSB320LAI, TPS2552',
    2: '2. Power path (TPS2121, 3.3 V buck)',
    3: '3. USB-C interconnect (TS3USB221 + THVD1406)',
    4: '4. Video connectors (3 x north PC ports, 1 x south common)',
    5: '5. Video mux (2 x TMUXHS4612) + PI3HDX12311 redriver',
    6: '6. AT32F405 (crystal-less 48 MHz HICK)',
    7: '7. Side-mounted button + status LED, mounting holes',
    8: '8. USB-C Port B (LINK): connector, TVS, TUSB320LAI, TPS2552',
    9: '9. Power input (power-only USB-C, TPS2121 local-first)',
}

LAYOUT = {1: (20, 30), 8: (20, 140), 2: (20, 250), 3: (20, 400), 4: (350, 30), 5: (350, 440),
          6: (690, 30), 7: (690, 220), 9: (690, 330)}
COLUMN_W = 280.0

NOTES = [
    'Generated by tools/gen_schematic.py from the netlist in that file - edit the generator, not this sheet.',
    'Design rationale: ../extensions_plan.md.  Pin numbers of custom symbols: tools/gen_symbols.py.',
]

def build():
    """Returns the board specs for the generic schematic emitter."""
    return dict(PARTS=PARTS, LAYOUT=LAYOUT, BLOCK_TITLES=BLOCK_TITLES, NOTES=NOTES, FLAGS=['GND', '+3V3', 'MON_5V', 'PORT_A_5V', 'PORT_B_5V', 'PORT_C_5V', 'VBUS_PWR', 'CC_VDD_A', 'CC_VDD_B'],   # nets with no power output pin: the bucks' outputs leave through inductors, MON_5V through the PTC, the PCs' 5 V comes from the PCs
                PROJECT=PROJECT, ROOT_UUID=ROOT_UUID, NS=NS, HERE=HERE, OUT=OUT,
                SYSLIB=SYSLIB, PRJLIB=PRJLIB, STUB=STUB, GRID=GRID, COLUMN_W=230.0,
                TITLE='Type A 3:1 Extension Box', DATE='2026-12-01', REV='0.1',
                TEXT_PREFIX='Type A 3:1 Extension Box  -  generated schematic (see extensions_plan.md)')

# ══ PCB spec (build_pcb) ════════════════════════════════════════════════════════
# Layout (2026-12-02): Type B's.  Every part the two boxes share sits where extension_base puts it - the receptacle
# pitch, both muxes, the mounting holes and the whole east half (east_placement: the USB-C port macros, the power court,
# the USB interconnect, the AT32 court) - and is never moved for this board; this board places its own parts round
# them: the redriver and its caps, the HDMI sideband passives (one macro, the same at every receptacle), the DDC
# listener.  70 x 64 mm, origin (100, 100).

VIA_GAP = 0.6 + 2 * 0.15 + 0.2   # bare laminate between a chip's pad and its B.Cu cap's pad: the tie via (0.6) and
                                 # the two margins (0.15 each side of the via) and the cap courtyard edge (0.2)
# Face geometry, mirroring the Type B DP receptacles (face 1.0 mm beyond the north edge).
# The 19-pin receptacle's body reaches 7.97 mm from its origin towards the mouth (pads at -3.37, body -3.63..7.97)
TA_N_Y = Y0 + 6.97    # rot 180, face 1.0 mm beyond the north edge (mouth at y = 99)
TA_S_Y = 156.03      # rot 0, mouth flush at y = 164
PC_X = EB.PC_X
LANE_X = EB.LANE_X
MON_X = EB.MON_X
MUX1_XY, MUX2_XY = EB.MUX1_XY, EB.MUX2_XY

# ── the redriver (2026-12-02) ──
# At rot 270 its inputs face north (pins 11 ... 1 west to east: CK-, CK+, VDD, D0-, D0+, VDD, D1-, D1+, VDD, D2-, D2+) and
# its outputs south (17 ... 27: CK-, CK+, HPD, D0-, D0+, VDD, D1-, D1+, N1SW0, D2-, D2+), both 1.2 mm a pair - the
# monitor receptacle's order, so the outputs meet it straight; RD_X centres its pairs on the receptacle's (109.0 ...
# 113.5, 1.5 mm apart).  RD_Y: as far south as the output side allows (the VDD 22 tie via 0.39 mm short of the
# receptacle's pads), for the reversal above it (_com_reversal) and the input caps' room on B.Cu behind their vias.
# 2026-12-03: 1.54 mm north (was 147.65) for the monitor's video ESD row between it and the receptacle; on the output
# side the via row (the VDD 22 tie and RD_HPD's via, between the pairs) moves 0.2 mm closer to the chip
# (RD_VIA_DY_OUT), 0.15 mm before the legs spread to the ESD's pads.  The output pairs turn after RD_LEAD_OUT (not
# RD_LEAD) and RD_HPD's via sits 0.04 mm north of the tie's: between the CK pair's two bends (its 0.45 mm fan west, then
# its P leg east onto the ESD) there was 8 um too little room for a 0.6 mm via - full run 1 left RD_HPD unrouted, its
# planned escape blocked by MON_CK_P (now 0.17 mm clear, track and via).
RD_X, RD_Y = 111.25, 146.11
RD_VIA_DY = 3.1         # the VDD ties' via row on the input side, from the chip's centre
RD_VIA_DY_OUT = 2.9     # the output side's (the VDD 22 tie)
RD_HPD_VIA_DY = 2.86    # RD_HPD's via
RD_LEAD = 0.25          # straight run past the redriver's pins (0.3 mm out) before a lane turns
RD_LEAD_OUT = 0.15      # the same on the output side (the monitor's fan-in)
# its four 100 nF on B.Cu behind the tie vias of VDD pins 3 / 6 / 9 / 22 (PIN_CAP_CHIPS), as on Type B: 2.0 mm of
# laminate between the VDD pin and the cap's pad holds the via
PIN_CAP_VIA_GAP = {RD_REF: 2.0}
# 2026-12-03: the input side's three (VDD 9 / 6 / 3) sit between their tie via and the chip instead (gen_pcb PIN_CAP_AT):
# behind the via their GND end and its via reached into the reversal network's last B.Cu rows once the redriver moved
# north for the monitor's video ESD.  Each lies along its via's column on B.Cu, the supply pad towards the via (its edge
# 0.35 mm from the via's centre: route.py keeps vias out of SMD pads), the GND pad under the input pins, joined by the
# B.Cu pour to the exposed pad's GND vias 1 mm south.
PIN_CAP_AT = {f'{RD_REF}.{pin}': (RD_X + dx, round(RD_Y - RD_VIA_DY + 1.1, 3))
              for pin, dx in (('9', -1.5), ('6', 0.0), ('3', 1.5))}

# ── the HDMI sideband macro (2026-12-02) ──
# Each receptacle's sideband pins sit at its end (pin 15 SCL, 16 SDA, 17 GND, 18 +5 V, 19 HPD, 0.5 mm apart, 2.5 ...
# 4.5 mm from its origin on the side away from the lanes), and every receptacle gets the same passives in the same
# place round them: a row of 0402s across the board side of those pins, each lying along the pins with its signal pad
# towards them (FACE_PINS) - the SCL pull-up under SCL, the SDA pull-up next, the HPD resistor under HPD (a PC port's 1k
# pull-up to its +5 V since 2026-12-02, the monitor's 100k pull-down), then the 4th slot (a PC port's HPD FET gate
# pull-up, 10k to +3V3; the monitor's 5 V cap).  A PC port's 2N7002 sits beside its receptacle (ANCHOR_REF).  The +5 V pin reaches both
# pull-ups' far pads between the SDA pull-up and the HPD pull-down.  The row sits 0.1 mm clear of the receptacle's
# courtyard (5.0 mm from its origin).  Until 2026-12-02 PC B's set sat 10 mm away beside MUX 2.
SB_ROW = 7.8             # 2026-12-03: behind the video ESD row (0.15 mm off the sideband ESD's courtyard); 7.1 since
#                          2026-12-02 (1 mm further than 6.1, for the receptacle pins' escapes)
SB_DX = (2.5, 3.65, 4.8, 5.95)


def sb_macro(x0, y0, sgn, parts):
    """One receptacle's sideband passives: (SCL pull-up, SDA pull-up, HPD pull-down, the 4th slot) round the receptacle
    at origin (x0, y0); sgn = +1 for a north receptacle (rot 180: its pins 15-19 east of the origin, the board south of
    it), -1 for the monitor's (rot 0)."""
    return {r: (round(x0 + sgn * dx, 3), round(y0 + sgn * SB_ROW, 3), 90) for r, dx in zip(parts, SB_DX) if r}


SB_PLACE = {}
for _k, _net in enumerate(('PORT_A', 'PORT_B', 'PORT_C')):
    _scl, _sda, _gate, _hpd = PC_SIDEBAND[_net]
    SB_PLACE.update(sb_macro(PC_X[_k], TA_N_Y, 1, (_scl, _sda, _hpd, _gate)))
SB_PLACE.update(sb_macro(MON_X, TA_S_Y, -1, MON_SIDEBAND + [MON_CAP]))

REC_POS = {'J401': (PC_X[0], TA_N_Y, 180), 'J402': (PC_X[1], TA_N_Y, 180), 'J403': (PC_X[2], TA_N_Y, 180),
           'J404': (MON_X, TA_S_Y, 0)}
PLACEMENT = {
    # north: 3 x PC-side receptacles (Port A left, Port B centre, Port C right), 25 mm apart, face 1.0 mm beyond
    # the north edge - the same position as Type B's DP receptacles; south-west: the monitor's
    'J401': (PC_X[0], TA_N_Y, 180), 'J402': (PC_X[1], TA_N_Y, 180), 'J403': (PC_X[2], TA_N_Y, 180),
    'J404': (MON_X, TA_S_Y, 0),
    # each receptacle's video ESD in a row right behind its pads (extension_base esd_place)
    **{r: xy for j, (_p, esds) in VIDEO_ESD.items() for r, xy in EB.esd_place('A', REC_POS[j], esds).items()},
    # (the LED and the button: on the east edge since 2026-12-02, extension_base.east_placement)
    # the M3 holes in the corridor east of the west receptacles, 4 mm in from the north / south edge
    **dict(zip(MOUNT_HOLES, EB.HOLE_POS)),
    # the muxes (rot 0: port pins north, common pins south) at the shared positions
    MUX_REFS[0]: EB.MUX1_POS, MUX_REFS[1]: EB.MUX2_POS,
    RD_REF: (RD_X, RD_Y, 270),
    # its 4.7 uF bulk west of it, beside the GND pin 14 on its west end
    RD_BULK: (RD_X - 3.6, RD_Y - 1.05, 90),          # 1.05 mm north of the chip's centre: clear of the monitor's sideband row
    # the DNP strap pads (2026-12-03), placed so the two west straps never cross: EQLS (pin 12, the north one) runs
    # straight north between the bulk cap and the pins to its pair north of the cap (net pads east, toward it); EQHS
    # (pin 13) round the cap's south end and up its west side to its pair there (net pads south), its +3V3 pad beside
    # the cap's.  Left to the auto-placer they interleaved (EQLS's pull-down west, on EQHS's way): two full runs of
    # three left RD_EQHS unrouted, the third took 3 vias on it.  FG's two east, by pin 28.
    RD_STRAP_PADS[0]: (RD_X - 4.15, RD_Y - 3.01, 180),   # EQLS - +3V3
    RD_STRAP_PADS[1]: (RD_X - 3.85, RD_Y - 4.81, 180),   # EQLS - GND
    RD_STRAP_PADS[2]: (RD_X - 5.15, RD_Y - 0.81, 90),    # EQHS - +3V3
    RD_STRAP_PADS[3]: (RD_X - 6.05, RD_Y - 3.81, 90),    # EQHS - GND
    RD_STRAP_PADS[4]: (RD_X + 4.15, RD_Y + 1.89, 0),     # FG - +3V3
    RD_STRAP_PADS[5]: (RD_X + 4.15, RD_Y - 3.06, 90),    # FG - GND
    # the DDC listener east, by its pins (32 SCL / 31 SDA, the east end's north half): the two 22k lying flat at the
    # pins, the BSS138s east of them, their drains (the monitor's DDC) further east
    RD_PULLS[0]: (RD_X + 4.0, RD_Y - 1.05, 0), RD_PULLS[1]: (RD_X + 4.0, RD_Y + 0.15, 0),
    RD_SHIFT[0]: (RD_X + 7.5, RD_Y - 2.2, 0), RD_SHIFT[1]: (RD_X + 7.5, RD_Y + 1.5, 0),
    # the HDMI sideband passives (SB_PLACE) and the monitor's 5 V PTC north-west of its set
    **SB_PLACE,
    MON_PTC: (MON_X - SB_DX[3], TA_S_Y - SB_ROW - 2.8, 90),
    # PC B's HPD FET east of its sideband row (2026-12-02), between it and PC C's lane rows into MUX 2 (y >= 117): left
    # to the placer it landed at (142.8, 122.35), in those lanes' entry into MUX 2's east side (the rows run past
    # MUX2_XY y - 1.4, the lane area's edge); on B.Cu under the row its vias crowded PC B's DDC escapes
    HPD_FETS['PORT_B']: (143.5, 114.3, 90),
    # PC C's (2026-12-02) between its sideband row (y <= 114.0) and the SWD Tag-Connect (y >= 118.4), by hand since the
    # Tag-Connect moved north into the spot the placer had used
    # 2026-12-03: on B.Cu right under its sideband row, which moved 0.7 mm south behind the video ESD and left it no room
    # on top (the Tag-Connect's through holes start at y 118.4)
    HPD_FETS['PORT_C']: (164.5, 116.6, 0, 'B'),
    # the LED's 5 V data buffer beside the LED
    'U701': EB.U701_POS,
    # the east half: two USB-C port macros on the south edge, the USB interconnect between them, the power court north
    # of them (extension_base.east_placement: Type B's spots, shared)
    **EB.east_placement(PP, IC, PW),
    # the AT32 court: the AT32, the SWD Tag-Connect east of it (its three alignment holes go through the board, so
    # nothing sits under it on B.Cu), the BOOT0 pad below it on B.Cu
    'U601': EB.U601_POS,
    'J601': EB.J601_POS, 'TP601': EB.TP601_POS,
    # its passives beside the pins they serve, as on Type B: a row north of the north pins - the MUX_EN pull-up over
    # pin 11, VDDA's 1 uF over pin 9, the NRST cap over pin 7, the board strap over pin 3, the spare 100 nF over
    # pin 1, BOOT0's pull-down at the north-east corner; the three select pull-downs west of pins 18-20; MUX2_SB_SEL's
    # pull-down under pin 35 and the second 1 uF under pin 28, south
    MUX_PULLS[0]: EB.AT32_NORTH_ROW[0], VDDA_BULK: EB.AT32_NORTH_ROW[1], NRST_CAP: EB.AT32_NORTH_ROW[2],
    BOARD_STRAP: EB.AT32_NORTH_ROW[3], AT_DECOUPLE[3]: EB.AT32_NORTH_ROW[4], BOOT0_PULL: EB.AT32_NORTH_ROW[5],
    MUX_PULLS[1]: EB.AT32_SELECTS_POS[0], MUX_PULLS[2]: EB.AT32_SELECTS_POS[1], MUX_PULLS[3]: EB.AT32_SELECTS_POS[2],
    MUX_PULLS[4]: EB.MUX_PULLS4_POS, AT_DECOUPLE[4]: EB.AT_DECOUPLE4_POS,
}

# Auto-placed passives: caps by their IC pins (PIN_CAP pass for the dense ICs), resistors radially - outside KEEP_FREE.
# Decoupling on B.Cu under or right beside the supply pin it serves (2026-12-01, as on Type B): the redriver's four VDD
# pins, the AT32 under its body, the muxes, the USB-C port macro parts and the LED buffer outward beside their pins.
PIN_CAP_CHIPS = (RD_REF, 'U601', MUX_REFS[0], MUX_REFS[1], 'U301', 'U302', 'U101', 'U801', 'U701')
POWER_NETS = {'GND', '+3V3', 'SYS_5V', 'CC_VDD_A', 'CC_VDD_B'}     # the supplies a cap decouples (tools/gen_pcb.py)
PIN_CAP_OUTWARD = {RD_REF, MUX_REFS[0], MUX_REFS[1], 'U301', 'U302', 'U101', 'U801', 'U701'}
PIN_CAP_UNDER = (1.5, 1.7, 1.9, 2.1, 2.3, 2.5, 2.7)
PIN_CAP_OUT = (1.05, 1.25, 1.45, 1.7, 2.0, 2.4, 2.9)
PIN_CAP_OUT_OK = True
PIN_CAP_STICK = 4.0          # how far a cap may stick out beyond the body edge (mm): the cap sits out past the pin
PIN_CAP_SPREAD = 1.6         # min pitch between the columns of caps along the chip edge, mm
PIN_FIRST = set()
# every two-pad part turned so its signal (or a cap's supply) pad faces the chip pin it serves (gen_pcb FACE_PINS); a
# pull-up's far end on one of these rails points nowhere (the receptacles' +5 V pins feed only their own pull-ups)
FACE_RAILS = ('VBUS_A', 'VBUS_B', 'PORT_A_5V', 'PORT_B_5V', 'PORT_C_5V', 'MON_5V')
ESCAPE_RING = {'U601': 4.6}
SPREAD = {'U601': 0.5}
# the mux enable / select pulls are the AT32's lines: beside it, not in the lanes round the muxes
ANCHOR_REF = {r: 'U601' for r in MUX_PULLS}
# the HPD FETs (2026-12-02) beside their receptacle's HPD pin, outside the lanes' ways (KEEP_FREE)
ANCHOR_REF.update({HPD_FETS[n]: j for n, j in (('PORT_A', 'J401'), ('PORT_B', 'J402'), ('PORT_C', 'J403'))})
# The lanes' ways (x0, y0, x1, y1): the receptacles and their pads, PC A's way down to MUX 1, PC B's and PC C's way to
# MUX 2, MUX 2's way west to MUX 1, the reversal from MUX 1 down to the redriver, and the redriver's outputs to the
# monitor receptacle.
LANE_AREAS = [
    (X0, Y0, X1, TA_N_Y + 5.0),                                                  # receptacles + their pads
    (PC_X[0] - 6.0, TA_N_Y + 5.0, LANE_X + 0.2, MUX1_XY[1] - 1.4),               # PC A down to MUX 1
    (PC_X[1] - 6.0, TA_N_Y + 5.0, PC_X[2] + 1.5, MUX2_XY[1] - 1.4),              # PC B / PC C to MUX 2
    (LANE_X - 0.2, MUX2_XY[1] + 1.4, MUX2_XY[0] + 2.0, MUX1_XY[1] - 1.4),        # MUX 2 west to MUX 1
    (RD_X - 2.8, MUX1_XY[1] + 1.4, RD_X + 3.6, RD_Y - 1.9),                      # the reversal (COM)
    (RD_X - 2.8, RD_Y + 1.9, RD_X + 3.0, TA_S_Y - 3.4),                          # redriver outputs to the monitor
]
LANE_BODIES = [
    (MUX1_XY[0] - 3.6, MUX1_XY[1] - 1.6, MUX1_XY[0] + 3.6, MUX1_XY[1] + 1.6),   # MUX 1
    (MUX2_XY[0] - 3.6, MUX2_XY[1] - 1.6, MUX2_XY[0] + 3.6, MUX2_XY[1] + 1.6),   # MUX 2
    (RD_X - 2.5, RD_Y - 1.9, RD_X + 2.5, RD_Y + 1.9),                            # the redriver
]
# Inner layers (as on Type B): In1.Cu is the F.Cu lanes' reference, kept whole under their ways and the lane chips;
# In2.Cu (B.Cu's reference) carries slow signals and power anywhere - tools/route.py keeps it clear under every B.Cu
# lane line (the reversal's crossings, keep_inner_under_lanes) and In1.Cu under every F.Cu one
INNER_ROUTING = {
    'In1.Cu': dict(allow=None, deny=LANE_AREAS + LANE_BODIES),
    'In2.Cu': dict(allow=None, deny=[]),
}
# No auto-placed part in the lanes' ways nor in each USB-C port's D+/D- corridor
KEEP_FREE = LANE_AREAS + EB.USB_CORRIDORS
KEEP_FREE_CIRCLES = []
EP_KEEPOUT = {}
MACRO_TWINS = {1: [(8, PORT_X[8] - PORT_X[1])]}     # Port A's auto-placed passives, copied to Port B
HORIZONTAL_FIRST = set()
FAB_REF_PREFIX = ('',)

TITLE_NAME = 'Type A 3:1 Extension Box'
TITLE_COMMENT = 'Stack-up JLC04161H-3313, impedance controlled (TMDS lanes 100 ohm differential), ENIG'

SILK_TEXT = [
    # (the PC labels 1.5 mm south of 113.0 since 2026-12-03, off the receptacles' video ESD rows)
    ('PC A', (PC_X[0], 114.5), 0), ('PC B', (PC_X[1], 114.5), 0), ('PC C', (PC_X[2], 114.5), 0),
    # the monitor's label upright west of the redriver (2026-12-02: at (MON_X, 150) it lay over the sideband row)
    # (MONITOR: 1.5 mm north of 146.4 since 2026-12-02, clear of the moved sideband row; 4.25 mm west of MON_X - 3.6
    # since 2026-12-03, by the west edge: the redriver's DNP strap pads took its old spot)
    ('MONITOR', (MON_X - 7.85, 144.9), 90), ('USB/LINK', (133.0, 161.5), 0), ('LINK', (149.0, 161.5), 0),
    ('5V IN', (EB.PWR_X, 161.5), 0),
]

# The logos (gen_pcb.py place_logos; on the routed board: gen_pcb.py --badge --board NAME).  Added after routing
# (2026-12-03), so no no-via rule area as on the KVM: the OpenDynKVM logo sits over tented vias (the spot with the
# fewest, clear of pads, parts and silk), the OSHW logo beside it.  Same spots on Type A and Type B.
LOGOS = [('LOGO1', 'CustomFootprints:OpenDynKVM_Logo_14mm_SilkScreen', (123.0, 123.0), None),
         ('LOGO2', 'Symbol:OSHW-Logo2_7.3x6mm_SilkScreen', (149.5, 118.25), None)]
# check_lanes.py: the high-speed nets (100 ohm differential pairs)
HS_NETS = r'(PORT_[ABC]|MUX2_COM|COM|MON)_(D[0-2]|CK)_[PN]$'
# check_spacing.py --board typeA: parts that sit flush with an edge on purpose (receptacles, the side LED and button)
EDGE_PARTS = {'J101', 'J801', 'J901', 'J401', 'J402', 'J403', 'J404', 'D701', 'SW701'}


def build_pcb():
    return dict(MODELS_3D=MODELS_3D, X0=X0, Y0=Y0, W=W, H=H, EDGE_MIN=EDGE_MIN, GAP=GAP,
                X1=X1, Y1=Y1, PLACEMENT=PLACEMENT, KEEP_FREE=KEEP_FREE,
                KEEP_FREE_CIRCLES=KEEP_FREE_CIRCLES, PIN_CAP_CHIPS=PIN_CAP_CHIPS,
                PIN_CAP_UNDER=PIN_CAP_UNDER, PIN_CAP_OUT=PIN_CAP_OUT, PIN_CAP_OUT_OK=PIN_CAP_OUT_OK,
                PIN_CAP_STICK=PIN_CAP_STICK, PIN_CAP_SPREAD=PIN_CAP_SPREAD, PIN_CAP_OUTWARD=PIN_CAP_OUTWARD,
                VIA_GAP=VIA_GAP, PIN_CAP_VIA_GAP=PIN_CAP_VIA_GAP, PIN_CAP_AT=PIN_CAP_AT, FACE_PINS=True, FACE_RAILS=FACE_RAILS,
                PIN_FIRST=PIN_FIRST, ESCAPE_RING=ESCAPE_RING, SPREAD=SPREAD, POWER_NETS=POWER_NETS,
                ANCHOR_REF=ANCHOR_REF, EP_KEEPOUT=EP_KEEPOUT, MACRO_TWINS=MACRO_TWINS,
                HORIZONTAL_FIRST=HORIZONTAL_FIRST, FAB_REF_PREFIX=FAB_REF_PREFIX,
                DRC_RULES=DRC_RULES, STACKUP_NAME=STACKUP_NAME, STACKUP=STACKUP,
                SILK_TEXT=SILK_TEXT, LOGOS=LOGOS, HW_VERSION=HW_VERSION, VERSION_AT=VERSION_AT, DNP=set(RD_STRAP_PADS),
                TITLE_NAME=TITLE_NAME, TITLE_COMMENT=TITLE_COMMENT,
                SCH=os.path.join(HERE, 'typeA.kicad_sch'),
                PCB=os.path.join(HERE, 'typeA.kicad_pcb'),
                FPLIBS={'CustomFootprints': os.path.join(HERE, 'CustomFootprints.pretty')},
                ESP_AT=(0.0, 0.0), ANT_KEEPOUT=(0.0, 0.0, 0.0, 0.0),
                HUB_PIN_CAPS=(), HUB_TIE_OUT=0.0, HUB_TIE_GAP=0.0, HUB_PIN_CAPS_SKIP=set())


# ══ The router's plan (route_spec) ══════════════════════════════════════════════════
PAIR_W, PAIR_S = 0.13, 0.20     # tools/zsolve.py on this stack-up: Zdiff 99.8, Zcomm 29.8 ohm
LEG = (PAIR_W + PAIR_S) / 2      # a leg's offset from its pair's centre line
_g = lambda v: round(v, 4)


def _offset(pts, d):
    """A polyline offset by d to the right of its travel (y grows south, so the right of (dx, dy) is (-dy, dx)),
    mitred at the corners - a pair leg beside its centre line."""
    out = []
    n = len(pts)
    for i in range(n):
        nrm = []
        for a, b in ((pts[i - 1], pts[i]) if i > 0 else (None, None), (pts[i], pts[i + 1]) if i < n - 1 else (None, None)):
            if a is None:
                continue
            L = math.hypot(b[0] - a[0], b[1] - a[1])
            nrm.append((-(b[1] - a[1]) / L, (b[0] - a[0]) / L))
        if len(nrm) == 1:
            mx, my = nrm[0]
        else:
            (ax, ay), (bx, by) = nrm
            k = 1.0 + ax * bx + ay * by
            mx, my = (ax + bx) / k, (ay + by) / k
        out.append((pts[i][0] + d * mx, pts[i][1] + d * my))
    return out


class _Lane:
    """One pair's planned copper, built along its way: runs of the centre line on one layer (offset into the two legs)
    and units that change layer (and, the twist unit, swap the legs)."""

    def __init__(self, p_net, n_net, legs_start, layer=0):
        self.net = {'P': p_net, 'N': n_net}
        self.items = {'P': [], 'N': []}
        (rp, rq), self.right = legs_start, 'P'           # the leg on the right of travel (heading south: west)
        self.x, self.y = (rp[0] + rq[0]) / 2, rp[1]
        self.layer = layer
        self.run = [(self.x, self.y)]

    def seg(self, leg, a, b, layer):
        if math.hypot(b[0] - a[0], b[1] - a[1]) > 1e-6:
            self.items[leg].append(('seg', (_g(a[0]), _g(a[1]), _g(b[0]), _g(b[1]), PAIR_W, layer)))

    def to(self, x, y):
        """The centre line on to (x, y), on the current layer."""
        if abs(x - self.x) > 1e-9 or abs(y - self.y) > 1e-9:
            self.run.append((x, y))
            self.x, self.y = x, y
        return self

    def down(self, y):
        return self.to(self.x, max(y, self.y))

    def straight_in(self):
        """A unit or a turn needs the pair heading straight south for MIN_STRAIGHT first: at a 45-degree corner the
        inner leg's mitre takes LEG * tan(22.5) = 0.068 mm of the straight after it, and a shorter straight folds it."""
        if len(self.run) == 1 or self.run[-1][0] != self.run[-2][0] or self.run[-1][1] - self.run[-2][1] < MIN_STRAIGHT:
            self.down(self.y + MIN_STRAIGHT)
        return self

    def diag(self, x):
        """45 degrees to column x (heading south).  The straight before it is made MIN_STRAIGHT long unless it follows
        a diagonal going the same way (then _simplify merges the two)."""
        r = self.run
        if len(r) == 1:
            self.straight_in()
        elif r[-1][0] == r[-2][0] and r[-1][1] - r[-2][1] < MIN_STRAIGHT:
            same = len(r) >= 3 and (r[-2][0] - r[-3][0]) * (x - self.x) > 0
            if not same:
                self.down(r[-2][1] + MIN_STRAIGHT)
        return self.to(x, self.y + abs(x - self.x))

    def _simplify(self):
        """A short straight between two diagonals going the same way (a lane passing straight through a band's gap)
        merges into the diagonal before it, so the legs do not jog; any other short straight between two corners
        would fold the inner leg."""
        r = self.run
        i = 1
        while i + 1 < len(r):                 # collinear points first: one straight, not two short ones
            (ax, ay), (bx, by), (cx, cy) = r[i - 1], r[i], r[i + 1]
            if abs((bx - ax) * (cy - by) - (by - ay) * (cx - bx)) < 1e-9 and (bx - ax) * (cx - bx) + (by - ay) * (cy - by) > 0:
                del r[i]
                continue
            i += 1
        i = 1
        while i + 2 < len(r):
            a, b, c, d = r[i - 1], r[i], r[i + 1], r[i + 2]
            dx1, dx2 = b[0] - a[0], d[0] - c[0]
            if b[0] == c[0] and c[1] - b[1] < 0.2 and dx1 * dx2 > 0:
                del r[i]
                continue
            i += 1
        for a, b, c in zip(r, r[1:], r[2:]):
            if (b[0] - a[0]) * (c[0] - b[0]) == 0 and a[0] != c[0] and math.hypot(c[0] - b[0], c[1] - b[1]) < MIN_STRAIGHT - 1e-9 \
                    and math.hypot(b[0] - a[0], b[1] - a[1]) < MIN_STRAIGHT - 1e-9:
                raise ValueError(f'{self.net["P"]}: a straight of less than {MIN_STRAIGHT} mm between two corners at {b}')

    def flush(self):
        self._simplify()
        if len(self.run) > 1:
            left = 'N' if self.right == 'P' else 'P'
            for leg, d in ((self.right, LEG), (left, -LEG)):
                pts = _offset(self.run, d)
                for a, b in zip(pts, pts[1:]):
                    self.seg(leg, a, b, self.layer)
        self.run = [(self.x, self.y)]

    def plain(self, to_layer):
        """A layer change, both legs out to vias 0.45 mm either side of the centre line and back: 0.57 mm long."""
        if len(self.run) > 1:
            self.straight_in()
        self.flush()
        c, y = self.x, self.y
        left = 'N' if self.right == 'P' else 'P'
        for leg, sx in ((self.right, -1), (left, 1)):
            v = (c + sx * 0.45, y + 0.285)
            self.seg(leg, (c + sx * LEG, y), v, self.layer)
            self.items[leg].append(('via', (_g(v[0]), _g(v[1]))))
            self.seg(leg, v, (c + sx * LEG, y + 0.57), to_layer)
        self.layer, self.y = to_layer, y + 0.57
        self.run = [(self.x, self.y)]
        return self

    def twist(self, to_layer, side=1):
        """A layer change that swaps the legs (the P/N twist the reversal needs, in the same two vias): the left leg
        jogs out to its via V1 0.45 mm beyond the centre line (side +1: east) and crosses under the right leg diagonally
        to the right-hand place; the right leg goes on 0.8 mm further and crosses over to its via V2, 0.8 mm past V1 in
        the same column, and comes back to the left-hand place.  Both legs travel the same (0.9 mm sideways, one via):
        no skew.  1.37 mm long; V2 clears the left leg's diagonal and V1 the right leg's by 0.2 mm."""
        if len(self.run) > 1:
            self.straight_in()
        self.flush()
        c, y = self.x, self.y
        left = 'N' if self.right == 'P' else 'P'
        s, e = -side, side                     # the right leg's side and the left leg's (heading south, side +1)
        v1, v2 = (c + e * 0.45, y + 0.285), (c + e * 0.45, y + 1.085)
        # the left leg: out to V1, then under to the right-hand place
        self.seg(left, (c + e * LEG, y), v1, self.layer)
        self.items[left].append(('via', (_g(v1[0]), _g(v1[1]))))
        self.seg(left, v1, (c + s * LEG, y + 0.9), to_layer)
        self.seg(left, (c + s * LEG, y + 0.9), (c + s * LEG, y + 1.37), to_layer)
        # the right leg: on, then over to V2, then back to the left-hand place
        self.seg(self.right, (c + s * LEG, y), (c + s * LEG, y + 0.47), self.layer)
        self.seg(self.right, (c + s * LEG, y + 0.47), v2, self.layer)
        self.items[self.right].append(('via', (_g(v2[0]), _g(v2[1]))))
        self.seg(self.right, v2, (c + e * LEG, y + 1.37), to_layer)
        self.right, self.layer, self.y = left, to_layer, y + 1.37
        self.run = [(self.x, self.y)]
        return self

    def planned(self):
        self.flush()
        return [(self.net[k], self.items[k]) for k in ('P', 'N')]


# The reversal (COM: MUX 1's common side -> the redriver's inputs), 2026-12-02.
# A straight cable between two receptacles facing each other mirrors the link: MUX 1 hands over D2 D1 D0 CK west to
# east, P west of N (the PC receptacles' order, passed through both muxes), and the redriver takes CK D0 D1 D2, N west
# of P - every lane crosses every other one (6 lane crossings) and every pair's legs swap (4 twists).  No part can do
# it: the PI3HDX12311 is flow-through (no lane or polarity swap, the clock fixed on its channel D), a mux is passive and
# planar, and the redriver's outputs already meet the monitor straight (moving the reversal to the output side would
# not save a via, and the P/N swap can only be before the redriver).  So it is copper, planned here as a bubble-sort
# network: the four pairs on columns NET_C (1.5 mm apart), four rounds of neighbour swaps (R1: D2/D1 and D0/CK, R2:
# D2/CK, R3: D1/CK and D2/D0, R4: D1/D0), each swap an X of two pairs at 45 degrees, one on B.Cu under the other on
# F.Cu.  Every lane changes layer exactly twice (down before its first swap on B.Cu, up after its last), so every leg
# has two vias; each pair's P/N twist is folded into its dive (twist: the two vias staggered in one column), and every
# lane makes three swaps of 1.5 mm - equal lengths by construction, no skew from the reversal itself.  The vias are
# staggered: the dives at different rows (V1: D2 and D0, R2: D1, R4: CK), the surfaces too (R2: D0, R4: D2, V5: D1,
# CK), each beside a swap of other lanes, never between two lanes of its own swap.  16 vias in all.
NET_P = 1.4
NET_C = tuple(LANE_X + (k - 1.5) * NET_P for k in range(4))          # 109.4 ... 113.6
FAN_C = tuple(RD_X + (k - 1.5) * 1.5 for k in range(4))             # 109.0 ... 113.5: the via rows, the monitor's pairs
# MUX 1's control pins (1 / 2 / 3 at x -2.6 / -2.2 / -1.8, the south side's west end) leave west in steps over D2's
# fan-out: D2 runs 0.5 mm further south before it turns west (D2_LEAD)
D2_LEAD = 0.6
BAND_GAP = 0.05        # straight run between two rounds of the network
MIN_STRAIGHT = 0.08    # the least straight a pair takes before / after a corner next to a unit


def _com_reversal():
    """The planned copper of the reversal (see above): [(net, items)], every lane from MUX 1's pins to the redriver's."""
    mx, my = MUX1_XY
    pin_y = my + 1.525                       # MUX 1's south pins (centres)
    lead_y = my + 2.1                        # 0.35 mm past the pads, the pins' 0.4 mm pitch narrows to the pair's
    lanes = {}
    for k, lane in enumerate(LANES):                  # D2, D1, D0, CK: channels 0 ... 3, P on the west pin
        xp, xn = mx + (k - 1.5) * 0.8 - 0.2, mx + (k - 1.5) * 0.8 + 0.2
        c = (xp + xn) / 2
        L = _Lane(f'COM_{lane}_P', f'COM_{lane}_N', ((c - LEG, lead_y + 0.035), (c + LEG, lead_y + 0.035)))
        for leg, x0, x1 in (('P', xp, c - LEG), ('N', xn, c + LEG)):
            L.seg(leg, (x0, pin_y), (x0, lead_y), 0)
            L.seg(leg, (x0, lead_y), (x1, lead_y + 0.035), 0)
        lanes[lane] = L
    D2, D1, D0, CK = (lanes[n] for n in LANES)
    y = lead_y + 0.035
    # fan out to the network's columns, the outer pair of each side first: two pairs leaving 0.8 mm apart side by side
    # at 45 degrees are only 0.566 mm apart (0.61 needed), so the inner one waits 0.15 mm; D2 waits D2_LEAD under
    # MUX 1's control pins' steps
    D2.down(y + D2_LEAD).diag(NET_C[0])
    D1.down(y + D2_LEAD + 0.15).diag(NET_C[1])
    CK.down(y + MIN_STRAIGHT).diag(NET_C[3])
    D0.down(y + MIN_STRAIGHT + 0.15).diag(NET_C[2])
    y = max(L.y for L in lanes.values()) + 0.05
    # V1: D2 and D0 down (with their twists), D1 and CK straight on
    for L in lanes.values():
        L.down(y)
    D2.twist(1)
    D0.twist(1)
    y = max(L.y for L in lanes.values()) + BAND_GAP
    for L in lanes.values():
        L.down(y)
    # R1: D2 (B.Cu) under D1 (F.Cu); D0 (B.Cu) under CK (F.Cu)
    D2.diag(NET_C[1]); D1.diag(NET_C[0]); D0.diag(NET_C[3]); CK.diag(NET_C[2])
    y = max(L.y for L in lanes.values()) + BAND_GAP
    for L in lanes.values():
        L.down(y)
    # R2: D2 (B.Cu) under CK (F.Cu); beside it D1 goes down (twist) at column 0 and D0 comes up at column 3
    D2.diag(NET_C[2]); CK.diag(NET_C[1])
    D1.twist(1)
    D0.plain(0)
    y = max(L.y for L in lanes.values()) + BAND_GAP
    for L in lanes.values():
        L.down(y)
    # R3: D1 (B.Cu) under CK (F.Cu); D2 (B.Cu) under D0 (F.Cu)
    D1.diag(NET_C[1]); CK.diag(NET_C[0]); D2.diag(NET_C[3]); D0.diag(NET_C[2])
    y = max(L.y for L in lanes.values()) + BAND_GAP
    for L in lanes.values():
        L.down(y)
    # R4: D1 (B.Cu) under D0 (F.Cu); beside it D2 comes up at column 3 and CK goes down (twist) at column 0
    D1.diag(NET_C[2]); D0.diag(NET_C[1])
    D2.plain(0)
    CK.twist(1)
    y = max(L.y for L in lanes.values()) + BAND_GAP
    for L in lanes.values():
        L.down(y)
    # V5: D1 and CK come up
    D1.plain(0)
    CK.plain(0)
    y = max(L.y for L in lanes.values()) + BAND_GAP
    # W to E now: CK, D0, D1, D2 (N west of P), all on F.Cu.  On to the redriver's via-row columns, past its VDD tie vias
    # (TIE_VIAS, between the pairs at the via row), and into its pins with RD_LEAD straight before them.
    pin_y2 = RD_Y - 1.3525                   # the redriver's input pins (centres)
    end_y = RD_Y - 1.9 - RD_LEAD            # where the legs leave the pins' 0.4 mm pitch
    for L, k, lane in ((CK, 0, 'CK'), (D0, 1, 'D0'), (D1, 2, 'D1'), (D2, 3, 'D2')):
        pc = RD_X + (k - 1.5) * 1.2          # the pins' pair centre
        L.down(y).diag(FAN_C[k])
        L.down(end_y - 0.035 - MIN_STRAIGHT - abs(pc - FAN_C[k])).diag(pc).down(end_y - 0.035)
        L.flush()
        # the legs onto the pins: N west, P east
        for leg, sx in (('N', -1), ('P', 1)):
            L.seg(leg, (pc + sx * LEG, end_y - 0.035), (pc + sx * 0.2, end_y), 0)
            L.seg(leg, (pc + sx * 0.2, end_y), (pc + sx * 0.2, pin_y2), 0)
    return [it for L in lanes.values() for it in L.planned()]


def _mon_fanin():
    """The redriver's outputs to the monitor receptacle (MON), 2026-12-02: straight south, each pair from the pins'
    1.2 mm to the receptacle's 1.5 mm pitch, past the VDD 22 tie via and RD_HPD's via (between D0/D1 and CK/D0 at the
    via row), then each leg out to its pad (the receptacle has a shield pad between a pair's two pins, 1.0 mm apart)."""
    out = []
    pin_y = RD_Y + 1.3525
    lead_y = RD_Y + 1.9 + RD_LEAD_OUT
    # since 2026-12-03 the legs end on the monitor's video ESD (its far row: pads 0.565 mm long, in line with the
    # receptacle's); the stubs from there across the ESD to the receptacle's pads are the ESD's (_mon_stubs)
    pad_y = EB._rec_xy(REC_POS['J404'], 0.0, EB.REC_GEOM['A']['esd_y'] - 0.4)[1]
    pad_top = pad_y - 0.2825
    for k, lane in enumerate(('CK', 'D0', 'D1', 'D2')):
        pc, fc = RD_X + (k - 1.5) * 1.2, FAN_C[k]
        y0 = lead_y + 0.035
        split = pad_top - 0.05 - (0.5 - LEG)            # from here each leg goes out to +-0.5 at 45 degrees
        centre = [(pc, y0), (pc, y0 + MIN_STRAIGHT), (fc, y0 + MIN_STRAIGHT + abs(fc - pc)), (fc, split)]
        for leg, sx in (('N', -1), ('P', 1)):
            pts = [(pc + sx * 0.2, pin_y), (pc + sx * 0.2, lead_y)]
            pts += _offset(centre, -sx * LEG)              # N on the right (west) heading south
            pts += [(fc + sx * 0.5, pad_top - 0.05), (fc + sx * 0.5, pad_y)]
            out.append((f'MON_{lane}_{leg}', [('seg', (_g(a[0]), _g(a[1]), _g(b[0]), _g(b[1]), PAIR_W, 0))
                                              for a, b in zip(pts, pts[1:]) if math.hypot(b[0] - a[0], b[1] - a[1]) > 1e-6]))
    return out


def _mux1_controls():
    """MUX 1's control pins (1 MUX_EN, 2 MUX1_AB_SEL, 3 MUX1_SB_SEL; x -2.6 / -2.2 / -1.8 on its south side, right west
    of the reversal's D2), 2026-12-02: each runs south a step deeper than its western neighbour, west, and down to a via
    0.35 mm south of its line - the southern lines end first, the northern ones run on past them (the mux escapes'
    staircase) - all clear of D2's fan-out, which waits D2_LEAD for them."""
    mx, my = MUX1_XY
    out = []
    for net, px, yl, vx in (('MUX_EN', -2.6, 1.925, -4.5), ('MUX1_AB_SEL', -2.2, 2.225, -3.7),
                            ('MUX1_SB_SEL', -1.8, 2.525, -2.9)):
        pts = [(mx + px, my + 1.525), (mx + px, my + yl), (mx + vx + 0.35, my + yl), (mx + vx, my + yl + 0.35)]
        out.append((net, [('seg', (_g(a[0]), _g(a[1]), _g(b[0]), _g(b[1]), 0.15, 0)) for a, b in zip(pts, pts[1:])]
                    + [('via', (_g(mx + vx), _g(my + yl + 0.35)))]))
    return out


def _rd_hpd():
    """The redriver's HPD (pin 19, between the CK and D0 outputs): straight out between the pairs to a via at the via
    row, between them (as the VDD ties do), on to the AT32 from there."""
    px = RD_X - 1.2
    vx, vy = RD_X - 1.5, RD_Y + RD_HPD_VIA_DY
    return [('RD_HPD', [('seg', (_g(px), _g(RD_Y + 1.3525), _g(px), _g(RD_Y + 1.9), 0.15, 0)),
                        ('seg', (_g(px), _g(RD_Y + 1.9), _g(vx), _g(vy), 0.15, 0)), ('via', (_g(vx), _g(vy)))])]


def _mux_escapes():
    """The muxes' side pins (the base's staircase: SDA on the AUX- pins, west; SCL on the AUX+ pins, east) and their
    control pins (MUX 2's from the base, MUX 1's here); the HPD channels stay open on this board."""
    return EB.mux_side_escapes(aux_minus=(('MUX2_COM_SDA', 'PORT_A_SDA', 'MON_SDA'),
                                          ('PORT_C_SDA', 'PORT_B_SDA', 'MUX2_COM_SDA')),
                               aux_plus=(('MUX2_COM_SCL', 'PORT_A_SCL', 'MON_SCL'),
                                         ('PORT_C_SCL', 'PORT_B_SCL', 'MUX2_COM_SCL')),
                               control=('MUX_EN', 'MUX2_AB_SEL', 'MUX2_SB_SEL')) + _mux1_controls()


# The redriver's VDD ties (pin -> knee -> via -> B.Cu cap): the input side's three between the pairs at the via row
# (FAN_C midpoints), each knee in line with its pin 0.3 mm past it; the output side's one (22) between D0 and D1
TIE_VIAS = {
    **{f'{RD_REF}.{pin}': (RD_X + dx, RD_Y - RD_VIA_DY, RD_X + px, RD_Y - 1.9)
       for pin, dx, px in (('9', -1.5, -1.2), ('6', 0.0, 0.0), ('3', 1.5, 1.2))},
    f'{RD_REF}.22': (RD_X, RD_Y + RD_VIA_DY_OUT, RD_X, RD_Y + 1.9),
    **EB.shared_tie_vias(MUX_REFS),     # each mux's VCC pin 36, the TS3USB221's VCC
}


def _esd_refs(rec):
    """A receptacle's lane ESD packages (where its lanes now start)."""
    return tuple(r for r, c in VIDEO_ESD[rec][1] if c in EB.ESD_LANE_SLOTS)


def _esd_stubs():
    """Every receptacle's video ESD stubs (extension_base esd_stubs)."""
    return [it for j, (pins, esds) in VIDEO_ESD.items() for it in EB.esd_stubs('A', REC_POS[j], pins, esds, PAIR_W)]


MON_LANE_NETS = {f'MON_{lane}_{leg}' for lane in LANES for leg in 'PN'}


def route_spec():
    """The router's spec for this board (tools/route.py --board typeA)."""
    return dict(
        PCB=os.path.join(HERE, 'typeA.kicad_pcb'), HS_NETS=HS_NETS,
        lane_re=r'_(D[0-2]|CK)_', lanes=('D2', 'D1', 'D0', 'CK'), lane_fmt='{seg}_{lane}_{leg}',
        paths={'PC A': ['PORT_A', 'COM', 'MON'],
               'PC B': ['PORT_B', 'MUX2_COM', 'COM', 'MON'],
               'PC C': ['PORT_C', 'MUX2_COM', 'COM', 'MON']},
        pair_room=0.0,              # 0.8 mm-spaced channels at the muxes: the bare 2*W+S envelope, as on Type B
        pair_order=[r'MUX2_COM', r'PORT_A', r'PORT_B', r'PORT_C'],
        # each lane group's start part (route.py box_links): the direction the passing runs of 2026-12-02 routed
        # them in - the board file's order, which gen_pcb shuffles, used to decide it
        lane_from={'MUX2_COM': 'U502', 'PORT_A': _esd_refs('J401'), 'PORT_B': 'U502', 'PORT_C': 'U502'},
        # the video ESD (2026-12-03): each line's stub from its receptacle pad across its ESD, laid before the lanes
        # (the monitor's lanes are planned whole: their stubs are in planned_lanes); the lanes start at the far row
        lane_stubs=[it for it in _esd_stubs() if it[0] not in MON_LANE_NETS],
        lane_skip=set().union(*(EB.esd_skip(esds, j, pins) for j, (pins, esds) in VIDEO_ESD.items())),
        esd_gnd_pads={f'{r}.{p}' for _, esds in VIDEO_ESD.values() for r, _ in esds for p in ('3', '8')},
        corridor_w=0.0,
        pair_layers=(0, 1), b_cost=2.0, stitch_pitch=2.5,
        lane_wps=EB.mux_bundle_rows(lambda seg, c: f'{seg}_{LANES[c]}_P', MUX_REFS),
        # the reversal and the redriver's fan-in are planned whole (tools/route.py planned_lanes): laid before the
        # lanes, their links never routed
        planned_lanes=_com_reversal() + _mon_fanin() + [it for it in _esd_stubs() if it[0] in MON_LANE_NETS],
        net_layer_cost=EB.NET_LAYER_COST,
        planned_copper=_mux_escapes() + EB.court_taps() + _rd_hpd(),
        # the port connector fan-out, laid before the lanes so the USB pairs (the port A -> switch -> AT32 path, the
        # path that matters) can run from it as pairs
        usb_fanout=EB.port_fanout(),
        # the USB pairs routed as pairs, on B.Cu (the port A -> TS3USB221 -> AT32 path; shared with the other box:
        # extension_base.usb_links)
        usb_links=EB.usb_links(),
        # the AT32's video-side lines never go into the power section: they only crossed it on their way round the
        # AT32 and walled in the power nets there (2026-12-02, the user; shared with Type B: extension_base.NET_KEEPOUT)
        net_keepout=EB.NET_KEEPOUT,
        fanout_ics=('U601',),          # the AT32's via fan-out (extension_base.AT32_FANOUT)
        tie_vias=TIE_VIAS,
        inner_routing=INNER_ROUTING,
        globals=dict(
            **EB.AT32_FANOUT_GLOBALS,
            X0=X0, Y0=Y0, X1=X1, Y1=Y1,
            PAIR_W=PAIR_W, PAIR_S=PAIR_S,
            PLANES={'GND': 'In1.Cu'},
            ZONE_LAYERS=(('F.Cu', 'GND'), ('In1.Cu', 'GND'), ('In2.Cu', 'GND'), ('B.Cu', 'GND')),
            POWER_CURRENT={**EB.POWER_CURRENT, 'MON_5V': 0.2},
            LIGHT_LOADS=EB.LIGHT_LOADS,
            EP_PADS={(MUX_REFS[0], '41'): (4, 2), (MUX_REFS[1], '41'): (4, 2), (RD_REF, '33'): (3, 2)},
            PAD_ESCAPE_PINS={},   # the redriver's VDD pins are tied to their own B.Cu caps (pin_cap_links)
            # the receptacles' GND pins between a lane's two legs (pins 2/5/8/11) join the F.Cu pour behind the pad
            # row, as on Type B
            POUR_PADS={'J401', 'J402', 'J403', 'J404'},
            NOROUTE_BODY={'J101': (0,), 'J801': (0,), 'J901': (0,), 'J401': (0,), 'J402': (0,), 'J403': (0,), 'J404': (0,)},
            DENSE_ICS={'U601': 0.8}))
