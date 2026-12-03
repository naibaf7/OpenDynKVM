"""
KVM board -- schematic netlist and PCB specs (hardware/kvm/board.py).

This file is *board-specific*: every constant, netlist block and placement spec for the main
OpenDynKVM board lives here.  The generators in hardware/tools/ are generic and import it
(uv run tools/gen_schematic.py --board kvm / uv run tools/gen_pcb.py --board kvm).  Nothing in
tools/ knows about the KVM; everything KVM-specific is in this file.
"""

import os
import sys
import uuid

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HERE, 'kvm.kicad_sch')
SYSLIB = '/usr/share/kicad/symbols'
PRJLIB = os.path.join(HERE, 'KVM.kicad_sym')
PROJECT = 'kvm'
ROOT_UUID = 'b6b3d0a4-6a51-4c1e-9f0e-6b766d6b766d'
NS = uuid.UUID('6b766d00-dd4d-4b56-4d2d-646d6b766d00')  # fixed namespace for stable UUIDs

STUB = 2.54
GRID = 2.54

# ── footprints / parts ─────────────────────────────────────────────────────────
R0402 = 'Resistor_SMD:R_0402_1005Metric'
C0402 = 'Capacitor_SMD:C_0402_1005Metric'
C0603 = 'Capacitor_SMD:C_0603_1608Metric'
C0805 = 'Capacitor_SMD:C_0805_2012Metric'
C1206 = 'Capacitor_SMD:C_1206_3216Metric'
SOT23 = 'Package_TO_SOT_SMD:SOT-23'
SOT235 = 'Package_TO_SOT_SMD:SOT-23-5'
SOT236 = 'Package_TO_SOT_SMD:SOT-23-6'
XTAL = 'Crystal:Crystal_SMD_3225-4Pin_3.2x2.5mm'
HRO = 'CustomFootprints:USB_C_Receptacle_HRO_TYPE-C-31-M-12_Edge'

# value -> (LCSC, MPN); JLC library checked 2026-10-20 (all Basic unless noted)
RES = {
    '27R': ('C25100', '0402WGF270JTCE'),       # Extended
    '33R': ('C25105', '0402WGF330JTCE'),
    '1k': ('C11702', '0402WGF1001TCE'), '2.2k': ('C25879', '0402WGF2201TCE'),
    '4.7k': ('C25900', '0402WGF4701TCE'),
    '5.1k': ('C25905', '0402WGF5101TCE'), '10k': ('C25744', '0402WGF1002TCE'),
    '12k': ('C25752', '0402WGF1202TCE'), '22k': ('C25768', '0402WGF2202TCE'),
    '33k': ('C25779', '0402WGF3302TCE'),
    '47k': ('C25792', '0402WGF4702TCE'), '100k': ('C25741', '0402WGF1003TCE'),
    '100R': ('C25076', '0402WGF1000TCE'),
    '910k': ('C25800', '0402WGF9103TCE'),      # Extended (checked 2026-12-02); the TUSB320LAI's VBUS_DET series
}
CAP = {
    '15pF': ('C1548', '0402CG150J500NT', C0402),
    '18pF': ('C1549', '0402CG180J500NT', C0402),
    '10nF': ('C15195', 'CL05B103KB5NNNC', C0402),
    '100nF': ('C1525', 'CL05B104KO5NNNC', C0402),
    '1uF': ('C52923', 'CL05A105KA5NQNC', C0402),
    '4.7uF': ('C23733', 'CL05A475MP5NRNC', C0402),
    '10uF': ('C19702', 'CL10A106KP8NNNC', C0603),
    '22uF': ('C45783', 'CL21A226MAQNNNE', C0805),
}

PARTS = []   # filled by the helpers below
_counters = {}
_block = [0]


def block(n):
    """Start reference block n: designators n01, n02, ... per prefix."""
    _block[0] = n


def ref(prefix):
    key = (prefix, _block[0])
    _counters[key] = _counters.get(key, 0) + 1
    return f'{prefix}{_block[0] * 100 + _counters[key]}'


# Assembly variants (0.16.0): a part with fit='BT' is fitted only on the Bluetooth variant.  Its symbol and footprint
# carry the field Fit = BT, and tools/make_fab.py writes the BOM / CPL with it (jlcpcb_*.csv) and without it
# (jlcpcb_*_nobt.csv).  The board works either way: the firmware finds the module or its absence at run time.
_fit = [None]


def fit(variant):
    """Parts made from here on (until fit(None)) are fitted only on that assembly variant."""
    _fit[0] = variant


def part(prefix, lib_id, value, fp, pins, rot=0, unit=1, lcsc='', mpn='', in_bom=True, refdes=None):
    r = refdes or ref(prefix)
    PARTS.append(dict(ref=r, lib_id=lib_id, value=value, fp=fp, rot=rot, unit=unit, pins=pins,
                      lcsc=lcsc, mpn=mpn, in_bom=in_bom, block=_block[0], fit=_fit[0]))
    return r


def R(value, n1, n2):
    lcsc, mpn = RES[value]
    return part('R', 'Device:R', value, R0402, {'1': n1, '2': n2}, lcsc=lcsc, mpn=mpn)


def C(value, n1, n2='GND'):
    lcsc, mpn, fp = CAP[value]
    return part('C', 'Device:C', value, fp, {'1': n1, '2': n2}, lcsc=lcsc, mpn=mpn)


def CP(n_plus, n_minus='GND', uf=220):
    """Polymer aluminium bulk in a 6.3 x 7.7 mm can (Extended).  220 uF 10 V, 28 mOhm (checked 2026-10-21): +5 V and
    LINK_5V.  150 uF 16 V (Honor Elec, checked 2026-11-30): the four front ports - USB 2.0's 120 uF per port even at
    -20 %, and a third less inrush than 220 uF through the TPS2553's fixed soft start (0.20.0, see block 12-14)."""
    lcsc, mpn = {220: ('C46550458', 'MA10V220M6X8'), 150: ('C5246525', 'HV1C157M0607PZ')}[uf]
    return part('C', 'Device:C_Polarized', f'{uf}uF', 'Capacitor_SMD:CP_Elec_6.3x7.7', {'1': n_plus, '2': n_minus},
                lcsc=lcsc, mpn=mpn)


def vbus_tvs(vbus):
    # SMF5.0A: 5 V stand-off unidirectional TVS at the connector (Extended, checked 2026-10-21)
    return part('D', 'Device:D_Zener', 'SMF5.0A', 'Diode_SMD:D_SOD-123F', {'1': vbus, '2': 'GND'},
                lcsc='C193402', mpn='SMF5.0A')


def decouple(net, *values):
    for v in values:
        C(v, net)


def usblc6(dm, dp, vbus, swap=False):
    # USBLC6-2SC6: 1/6 = I/O1, 3/4 = I/O2 (flow-through), 5 = VBUS, 2 = GND.  The two channels are the same part inside,
    # so which one carries D+ is a free choice: swap=True puts D+ on channel 1 (pads 1/6) and D- on channel 2 (3/4).
    # The service port's ESD must *not* swap, and that is measured, not assumed (rev 8): this part is straight-through,
    # the connector's D+ pad is west of its D- pad and the service switch's D+ pin is east of its D- pin, so one of the
    # two pairs on this part must cross.  Swapping the ESD's channels only moves the crossover from the switch's pair to
    # the connector's, and the connector's pair has nowhere to put it (its fan-out is 0.5 mm wide, measured "lines only
    # -0.090 mm apart at (160.38,109.06)").  So the crossing is in the switch's pair: rev 8 to 0.13 avoided it by
    # putting SVC_DP on the switch's USB2- pin (block 6), and since 0.14.0 it is a twist inside that pair's run
    # (route.py twist_in_run).
    a, b = (dm, dp) if swap else (dp, dm)
    return part('U', 'Power_Protection:USBLC6-2SC6', 'USBLC6-2SC6', SOT236,
                {'1': b, '6': b, '3': a, '4': a, '5': vbus, '2': 'GND'}, lcsc='C7519', mpn='USBLC6-2SC6')


def cc_tvs(cc1, cc2):
    # PESD5V0S2BT: two bidirectional TVS from pins 1/2 to the common pin 3
    return part('D', 'Device:D_TVS_Dual_AAC', 'PESD5V0S2BT', SOT23, {'1': cc1, '2': cc2, '3': 'GND'},
                lcsc='C49338', mpn='PESD5V0S2BT,215')


def usb_c(vbus, cc1, cc2, dp, dm):
    return part('J', 'Connector:USB_C_Receptacle_USB2.0_16P', 'USB-C', HRO,
                {'A1': 'GND', 'A12': 'GND', 'B1': 'GND', 'B12': 'GND', 'SH': 'GND',
                 'A4': vbus, 'A9': vbus, 'B4': vbus, 'B9': vbus, 'A5': cc1, 'B5': cc2,
                 'A6': dp, 'B6': dp, 'A7': dm, 'B7': dm, 'A8': None, 'B8': None},
                lcsc='C165948', mpn='TYPE-C-31-M-12')


def crystal(n1, n3, freq):
    if freq == '12MHz':   # Raspberry Pi's recommended part, used for all three 12 MHz clocks
        lcsc, mpn = 'C20625731', 'ABM8-272-T3'
    else:
        lcsc, mpn = 'C70590', 'X322524MOB4SI'
    part('Y', 'Device:Crystal_GND24', freq, XTAL, {'1': n1, '3': n3, '2': 'GND', '4': 'GND'}, lcsc=lcsc, mpn=mpn)
    cl = '15pF' if freq == '12MHz' else '18pF'          # 2 x CL - stray: ABM8 CL 10 pF, X322524 CL 12 pF
    C(cl, n1)
    C(cl, n3)


# ══ 1. Rear USB-C: PC1, PC2 (device ports) and PWR/SERVICE ═════════════════════
for n in (1, 2):
    block(n)
    usb_c(f'VBUS_PC{n}', f'CC1_PC{n}', f'CC2_PC{n}', f'PC{n}_DP', f'PC{n}_DM')
    R('5.1k', f'CC1_PC{n}', 'GND')                    # Rd: sink
    R('5.1k', f'CC2_PC{n}', 'GND')
    cc_tvs(f'CC1_PC{n}', f'CC2_PC{n}')
    usblc6(f'PC{n}_DM', f'PC{n}_DP', f'VBUS_PC{n}')
    C('1uF', f'VBUS_PC{n}')
    R('100k', f'VBUS_PC{n}', f'VDET_PC{n}')           # 2:1 -> hub VBUS_DET and AT32 ADC
    R('100k', f'VDET_PC{n}', 'GND')
    vbus_tvs(f'VBUS_PC{n}')

block(3)
usb_c('VBUS_PWR', 'CC1_PWR', 'CC2_PWR', 'SVC_DP', 'SVC_DM')
R('5.1k', 'CC1_PWR', 'GND')
R('5.1k', 'CC2_PWR', 'GND')
cc_tvs('CC1_PWR', 'CC2_PWR')
usblc6('SVC_DM', 'SVC_DP', 'VBUS_PWR')               # no swap: see usblc6's note (rev 8, the two pairs on U301)
C('1uF', 'VBUS_PWR')
R('100k', 'VBUS_PWR', 'VSNS_PWR')                     # 5 V -> 1.6 V for the RP2354B ADC
R('47k', 'VSNS_PWR', 'GND')
vbus_tvs('VBUS_PWR')

# ══ 4. Power path, 5 V and 3.3 V / 1.1 V rails ═════════════════════════════════
block(4)
# PC1/PC2 OR (0.20.0, 2026-11-30): a second TPS2121 instead of the LM66200 that rev 9 - 0.20.0 had here.  The LM66200's
# inputs sat on the PC connectors' VBUS with 6 V absolute maximum, and nothing could keep them under it: the SMF5.0A only
# starts to conduct at 6.4-7.07 V (9.2 V at 21.7 A), and a live VBUS hot-plugged through 0.5-2 uH of A-to-C cable rings
# the pin to 6.7-7.9 V with the TVS, 6.8-9.3 V without it (ngspice, 5.25 V source, 0.1-0.3 ohm, the two 0402 1 uF at
# 60 % of their value under bias).  Damping inside USB's 10 uF input limit got it no lower than 7.07 V.  The TPS2121 is
# rated 24 V on IN1/IN2/OUT, so the same event leaves ~16 V of margin, and its OV comparators cut off a broken 9-20 V
# source instead of burning the part.  Configured exactly like the main mux U402 (XCOMP, datasheet table 9-3): PR1 =
# VBUS_PC1 x 10/32 against CP2 = VBUS_PC2 x 12/45, so PC1 (the spec's source) powers the board while it is above 0.853 x
# PC2 (4.27 V against 5.0 V), PC2 otherwise or when PC1 is absent, with the 5 us fast switchover (CP2 >= VREF).  Not the
# VCOMP mode ("the higher input wins", PR1 = CP2 = GND): its switchover takes 100 us and starts only once the falling
# input is 0-600 mV below the other, where the LM66200's body diode carried the other PC at once - +5V would dip
# ~0.8-1 V for a few hundred us when the powering PC goes away - and two near-equal PCs could swap back and forth on
# their own cable drop (~0.3 V at 1 A).  ST is not needed (the RP2354B does not care which PC powers it).
part('U', 'KVM:TPS2121RUX', 'TPS2121', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
     {'7': 'VBUS_PC1', '2': 'VBUS_PC2', '1': 'VBUS_PCS', '8': 'VBUS_PCS', '6': 'PCS_PR1', '3': 'PCS_CP2',
      '5': 'PCS_OV1', '4': 'PCS_OV2', '9': None, '10': 'PCS_ILM', '11': 'PCS_SS', '12': 'GND'},
     lcsc='C485916', mpn='TPS2121RUXR')
C('1uF', 'VBUS_PCS')
# rev 9, 2026-10-26: one input capacitor *at each mux input*, which the datasheets ask for and rev 8 did not have -
# the only 1 uF on VBUS_PC1/VBUS_PC2 sat at the port connector (measured 63.0 / 25.8 mm from the pins), and VBUS_PWR's
# was at the service connector 19.7 mm away.  LM66200: "using an input capacitance (CIN) of 1 uF is sufficient";
# TPS2121 reference schematics show 1 uF per input.  gen_pcb.py puts them beside their pin.
C('1uF', 'VBUS_PC1')                                  # PC mux IN1 (pin 7)
C('1uF', 'VBUS_PC2')                                  # PC mux IN2 (pin 2)
part('U', 'KVM:TPS2121RUX', 'TPS2121', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
     {'7': 'VBUS_PWR', '2': 'VBUS_PCS', '1': '+5V', '8': '+5V', '6': 'PR1', '3': 'CP2', '5': 'OV1', '4': 'OV2',
      '9': 'PWR_ST', '10': 'ILM', '11': 'SS', '12': 'GND'}, lcsc='C485916', mpn='TPS2121RUXR')
C('1uF', 'VBUS_PWR')                                  # TPS2121 IN1 (pin 7) input cap, at its pin: rev 9, was 19.7 mm
C('1uF', 'VBUS_PCS')                                  # TPS2121 IN2 (pin 2) input cap, at its pin: was 6.8 mm
# XCOMP priority (datasheet table 9-3): with a PC present CP2 > VREF, and OUT follows IN1 (PWR) while
# PR1 > CP2, i.e. above VBUS_PWR = 4.0-4.5 V for a PC at 4.75-5.25 V, with the 5 us fast switchover.  Without a PC,
# CP2 < VREF and PR1 alone selects IN1 above ~3.4 V.
R('22k', 'VBUS_PWR', 'PR1')                           # PR1 = VBUS_PWR x 10/32
R('10k', 'PR1', 'GND')
R('100k', '+3V3', 'PWR_ST')
R('47k', 'ILM', 'GND')                                # 65.2 / 47^0.861 = 2.4 A (44.2k: 2.0-3.0 A, datasheet)
C('100nF', 'SS')                                      # ~0.8 V/ms: gentle inrush from a PC port
C('22uF', '+5V')
C('22uF', '+5V')
C('100nF', '+5V')
part('U', 'Regulator_Switching:TLV62569DBV', 'TLV62569', SOT235,
     {'4': '+5V', '1': '+5V', '2': 'GND', '3': 'SW_3V3', '5': 'FB_3V3'}, lcsc='C141836', mpn='TLV62569DBVR')
part('L', 'Device:L', '2.2uH', 'Inductor_SMD:L_Sunlord_SWPA3015S', {'1': 'SW_3V3', '2': '+3V3'},
     lcsc='C43389', mpn='SWPA3015S2R2MT')
R('100k', '+3V3', 'FB_3V3')                           # 0.6 V * (1 + 100k/22k) = 3.33 V
R('22k', 'FB_3V3', 'GND')
C('10uF', '+5V')
C('22uF', '+3V3')
C('22uF', '+3V3')
part('U', 'Regulator_Linear:TLV73311PDBV', 'TLV73311', SOT235,
     {'1': '+3V3', '3': '+3V3', '2': 'GND', '4': None, '5': '+1V1'}, lcsc='C2865431', mpn='TLV73311PDBVR')
C('1uF', '+3V3')
C('1uF', '+1V1')
R('33k', 'VBUS_PCS', 'CP2')                           # CP2 = VBUS_PCS x 12/45: 1.25-1.4 V with a PC (VREF <= 1.1 V)
R('12k', 'CP2', 'GND')
# OV cut-off at VREF x 27.1/5.1 on every TPS2121 input (0.20.0): VREF rises at 1.01-1.10 V, so 5.37-5.85 V (5.28-5.94 V
# with 1 % resistors) - above USB 2.0's 5.25 V, and under the 6 V the parts on +5V take (TLV62569, TPS25947 EN via its
# divider).  Up to 0.20.0's first draft 47k/10k: 5.76-6.27 V, which let up to 6.27 V through.  The price: a source at the
# top of USB-C's vSafe5V (5.4-5.5 V) can be refused by an unlucky part, and the board then runs from the other input.
R('22k', 'VBUS_PWR', 'OV1')
R('5.1k', 'OV1', 'GND')
R('22k', 'VBUS_PCS', 'OV2')                           # behind the PC mux, whose own OV1/OV2 cut first
R('5.1k', 'OV2', 'GND')
# +5 V bulk: hold-up through the switchover, and the buffer that each front port's inrush (TPS2553 soft start into its
# 150 uF) is drawn from.  0.20.0 inrush check (ngspice): with 150 uF here instead, +5V dipped to 3.49 V instead of 3.78 V
# on a 0.9 A PC port, so this one keeps its 220 uF.
CP('+5V')
# the PC mux (U401): the main mux's values throughout - OV dividers, 2.4 A limit, 100 nF soft start (its settling time
# tSET also rides out the contact bounce of a PC cable being plugged in), PR1 / CP2 dividers
R('22k', 'VBUS_PC1', 'PCS_OV1')
R('5.1k', 'PCS_OV1', 'GND')
R('22k', 'VBUS_PC2', 'PCS_OV2')
R('5.1k', 'PCS_OV2', 'GND')
R('47k', 'PCS_ILM', 'GND')
C('100nF', 'PCS_SS')
R('22k', 'VBUS_PC1', 'PCS_PR1')                       # PR1 = VBUS_PC1 x 10/32
R('10k', 'PCS_PR1', 'GND')
R('33k', 'VBUS_PC2', 'PCS_CP2')                       # CP2 = VBUS_PC2 x 12/45: >= VREF (fast switchover) from 4.12 V
R('12k', 'PCS_CP2', 'GND')

# ══ 5. RP2354B: host, switching logic ══════════════════════════════════════════
block(5)
GPIO = {
    # SPI0 -> AT32F405 #1 (left), SPI1 -> AT32F405 #2 (right)
    16: 'AT1_MISO', 17: 'AT1_CS', 18: 'AT1_SCK', 19: 'AT1_MOSI', 12: 'AT1_IRQ', 13: 'AT1_NRST', 14: 'AT1_BOOT0',
    44: 'AT2_MISO', 45: 'AT2_CS', 46: 'AT2_SCK', 47: 'AT2_MOSI', 38: 'AT2_IRQ', 39: 'AT2_NRST', 43: 'AT2_BOOT0',
    # front-port routers and power switches, grouped by where their router lies on the board (left of each
    # USB-A port): keyboard and mouse on the west half of the south pins; other on the south-east corner and the
    # bottom of the east side (pins 40/42/43/46), so its lines leave east of the crystal / SWD lines instead of
    # crossing them (EN and FAULT nearest the corner: the power switch lies west of the router)
    20: 'KB_SEL0', 21: 'KB_SEL1', 22: 'KB_EN', 23: 'KB_FLT',
    24: 'MS_SEL0', 25: 'MS_SEL1', 26: 'MS_EN', 27: 'MS_FLT',
    32: 'A2_EN', 33: 'A2_FLT', 34: 'A2_SEL0', 37: 'A2_SEL1',
    # Hub-0 reset and VBUS_DET on GPIO2/3 (pins 79/80, the corner facing Hub-0); same pad type and reset state
    # (Digital IO (FT), pull-down) as any other bank 0 GPIO
    2: 'HUB0_RST', 3: 'HUB0_VBUS',
    # PC hub resets, shared open-drain with the AT32s: the RP2354B holds a hub in reset while it flashes its AT32
    6: 'HUB1_RST', 35: 'HUB2_RST',
    # user interface, service port, power status; CC ADC inputs behind 10 k series resistors (not 5 V tolerant)
    15: 'LED_DATA', 11: 'KEY', 0: 'SVC_SEL', 1: 'PWR_ST',
    40: 'VSNS_PWR', 41: 'RP_CC1', 42: 'RP_CC2',
    36: 'DBG_TX',                                              # UART1 TX -> spare pin of the SWD pads
    # Bluetooth LE coprocessor (0.16.0, block 16): UART0 on GPIO28/29 (UART0 TX/RX in the RP2350's function table),
    # two of the four free pins on the south side, the one facing the module.  Two wires, not four: the module's
    # BOOT strap (IO9) shares the RP2354B's TX line, and its EN had only its RC until 0.18.0.  The planned via fan-out
    # of pins 38/39 (GPIO30/31) sits on Hub-0's Mouse pair's corner under the RP2354B, and without vias their lines
    # cut the crystal's off (first full runs of 0.16.0: "PAIR FAIL H0_MS ... blocked by ['ESP_EN']", then RP_XIN
    # unrouted).  Boards 0.12-0.15 leave GPIO28/29 unconnected, and a 0.16.0 board can go without the module: the
    # firmware reads GPIO29 with its pull-down on, and only the module's TXD0, idling high, lifts it (software.md 4.13)
    28: 'ESP_RXD', 29: 'ESP_TXD',
    # 0.18.0: GPIO9 to the module's EN through 1 k (block 16), driven low only (open drain): the RP2354B resets a
    # module that hangs, or a blank one with its BOOT strap held low by a UART break, which gets it into its ROM at once.
    # Before, the firmware could only wait for a restart the module makes by itself.  GPIO9 (pin 7, west side, free
    # pins either side), not GPIO30/31 beside the UART: seeded from 0.17.0, pin 38's line found no way out under the
    # crystal's B.Cu run, and re-laying the south row's lines with it (UART, OT_EN, RUN, SWD, six orders and worker
    # counts) always left one of them unrouted (2026-11-14).
    9: 'ESP_RST',
    # 0.20.0: GPIO4/5 are UART1 TX/RX for the rear USB-C LINK connector (block 18): through the THVD1406 the D pin
    # drives the RS-485 bus and the receiver follows it, so no direction GPIO is needed.  GPIO7 (pin 4) is left unused.
    4: 'LINK_TX', 5: 'LINK_RX', 8: 'A1_EN', 10: 'A1_FLT',
}
rp = {'81': 'GND'}
rp_pins = {  # QFN-80 pin -> GPIO number
    1: 4, 2: 5, 3: 6, 4: 7, 6: 8, 7: 9, 8: 10, 9: 11, 11: 12, 12: 13, 13: 14, 14: 15, 16: 16, 17: 17, 18: 18,
    19: 19, 20: 20, 21: 21, 22: 22, 23: 23, 25: 24, 26: 25, 27: 26, 28: 27, 36: 28, 37: 29, 38: 30, 39: 31,
    40: 32, 42: 33, 43: 34, 44: 35, 45: 36, 46: 37, 47: 38, 48: 39, 49: 40, 52: 41, 53: 42, 54: 43, 55: 44,
    56: 45, 57: 46, 58: 47, 77: 0, 78: 1, 79: 2, 80: 3}
for pin, g in rp_pins.items():
    rp[str(pin)] = GPIO.get(g)
for pin in (5, 15, 24, 29, 41, 50, 60, 76, 59, 68, 69):        # IOVDD, ADC_AVDD, USB_OTP_VDD, QSPI_IOVDD
    rp[str(pin)] = '+3V3'
for pin in (10, 32, 51):                                       # DVDD from the external LDO
    rp[str(pin)] = '+1V1'
rp.update({'61': 'RP_VREG', '64': 'RP_VREG', '65': 'GND', '62': 'GND', '63': None,   # regulator disabled (DS fig. 24)
           '30': 'RP_XIN', '31': 'RP_XOUT', '33': 'RP_SWCLK', '34': 'RP_SWDIO', '35': 'RP_RUN',
           '66': 'RP_USB_DM_PIN', '67': 'RP_USB_DP_PIN', '75': 'QSPI_SS',
           '70': None, '71': None, '72': None, '73': None, '74': None})      # QSPI: in-package flash
part('U', 'MCU_RaspberryPi:RP2354B', 'RP2354B', 'Package_DFN_QFN:QFN-80-1EP_10x10mm_P0.4mm_EP3.4x3.4mm', rp,
     lcsc='C39843328', mpn='RP2354B')
decouple('+3V3', *['100nF'] * 11, '10uF')                      # 8x IOVDD, ADC_AVDD, USB_OTP_VDD, QSPI_IOVDD
decouple('+1V1', '100nF', '100nF', '100nF')
R('33R', '+3V3', 'RP_VREG')                                    # keeps POR / BOD supplies quiet
C('4.7uF', 'RP_VREG')
R('1k', 'RP_XOUT', 'RP_XO_R')                                  # Raspberry Pi crystal circuit
crystal('RP_XIN', 'RP_XO_R', '12MHz')
R('27R', 'RP_USB_DP_PIN', 'RP_DP')
R('27R', 'RP_USB_DM_PIN', 'RP_DM')
R('10k', '+3V3', 'RP_RUN')
C('100nF', 'RP_RUN')
R('1k', 'QSPI_SS', 'BOOTSEL')
part('SW', 'Switch:SW_Push', 'BOOTSEL', 'Button_Switch_SMD:SW_Push_1P1T_XKB_TS-1187A', {'1': 'GND', '2': 'BOOTSEL'},
     lcsc='C318884', mpn='TS-1187A-B-A-B')
part('J', 'Connector:Conn_ARM_SWD_TagConnect_TC2030-NL', 'SWD RP2354B',
     'Connector:Tag-Connect_TC2030-IDC-NL_2x03_P1.27mm_Vertical',
     {'1': '+3V3', '2': 'RP_SWDIO', '3': 'RP_RUN', '4': 'RP_SWCLK', '5': 'GND', '6': 'DBG_TX'}, in_bom=False)
for net in ('AT1_BOOT0', 'AT2_BOOT0'):                         # AT32 boots from flash unless the RP2354B says so
    R('10k', net, 'GND')
R('100k', 'HUB0_VBUS', 'GND')
R('10k', 'SVC_SEL', '+3V3')                                   # blank RP2354B: USB goes to the service port (SEL = 01 =
#                                                             USB2, which carries the service connector since rev 8)
# ERRATA E2 (hardware/errata.md), fixed in 0.17.0: rev 8 - 0.16.0 had 100k here.  The RP2350 holds its own pad
# pull-down on GPIO0 at reset and in the boot ROM (36-113k at 3.3 V, datasheet §14.9.4 Table 1683), so 100k left SEL0 at
# 0.87-1.75 V against the switch's 1.3 V V_IH: the service port stayed on Hub-0.  10k gives SEL0 >= 2.58 V with the
# strongest pull-down, and the firmware still drives it low with 0.33 mA (Hub-0 for normalized and mirrored ports).
R('10k', 'CC1_PWR', 'RP_CC1')                                  # CC can see 5 V (bent contact, bad cable)
R('10k', 'CC2_PWR', 'RP_CC2')

# ══ 6. Service switch: RP2354B USB -> PWR/SERVICE port (SEL=00) or Hub-0 (SEL=01) ════
block(6)
# Rev 8: the same 1:3 part as the three front-port switches.  One switch type in the BOM - and the reason it matters,
# the TS3USB3031 puts *every* differential pair on adjacent pins (D+ 11 / D- 10, USB1 3/4, USB2 5/6, MHL 7/8), where the
# TS3USB30E it replaces puts each pair on opposite rows of its TSSOP (D1 2/8, D2 3/7, D 4/6, 4.3 mm apart).  That
# straddling pinout is what forced the router's hand-built svc_breakout() (a via beside each row, both lines converging
# under the body); with this part every USB pair here is an ordinary pad-to-pad pair.
# Channel assignment (rev 8, third pass - measured, see tools/route.py pair_links): the service connector on USB2, Hub-0's
# full-speed upstream on USB1, **MHL left unused** (on purpose: only it is specified at 1.5-3.3 V
# signal levels, and a hub upstream does not belong there while a proper USB channel is free).
# ERRATA E1 (hardware/errata.md), fixed in 0.14.0: boards 0.8-0.12 crossed D+/D- between the RP2354B and Hub-0 here.
# The switch is passive, but its common D+ (11) switches to the *plus* pin of every channel and D- (10) to the minus
# pins (datasheet Table 6-1).  Rev 8 put RP_DM on the common D+ pin and SVC_DM on USB2+, so that neither pair had to
# cross over on its way to the switch, and left USB1 straight - which crossed Hub-0's pair.  0.13.0 (designed, never
# ordered) swapped USB1 as well, which left every pair pin of the part carrying the other line's name.
# Since 0.14.0 (2026-11-06) every pin carries its own line, as the datasheet names it: D+ 11 = RP_DP,
# USB1+ 3 = H0_UP_DP, USB2+ 5 = SVC_DP.  The crossings that rev 8 avoided are in copper instead, one twist in each pair:
# - the RP pair: the RP2354B's own D+ pin 67 is west of its D- pin 66, so the pair arrives with D+ on the wrong side;
# - the service pair: the service ESD U301 has D+ on the pad west of D-, the same.
# A twist at one end of the link does not fit at either: measured in rev 8, the service pair's A-end via lands in the
# USB1 terminal's reserved corridor 0.8 mm away ("no pair path ... (0,380,1200)", then "lines only -0.190 mm apart"),
# and the RP pair's ends are the 27R resistors and a point 1.6 mm west of the port's escape.  0.14.0 was therefore
# routed from 0.12.0 (route.py --seed, seed_twist); since 0.15.0 both links put the twist inside their own run
# (route.py pair_links: twist_at='run'), so the board routes from scratch.  check_netlist.py checks every switch
# channel.
part('U', 'KVM:TS3USB3031', 'TS3USB3031', 'Package_DFN_QFN:Texas_RMG0012A_WQFN-12_1.8x1.8mm_P0.4mm',
     {'12': '+3V3', '9': 'GND', '1': 'SVC_SEL', '2': 'SVC_SEL1',
      '11': 'RP_DP', '10': 'RP_DM',                    # common port: the RP2354B, behind its 27R series resistors
      '3': 'H0_UP_DP', '4': 'H0_UP_DM',                # USB1: Hub-0's upstream port (full speed)
      '5': 'SVC_DP', '6': 'SVC_DM',                    # USB2: the service connector
      '7': None, '8': None},                           # MHL: unused (it carries no HS channel, so it stays free)
     lcsc='C2652459', mpn='TS3USB3031RMGR')
R('100k', 'SVC_SEL1', 'GND')                           # SEL1 low: SEL0 alone picks USB1 (00) or USB2 (01)
C('100nF', '+3V3')


# ══ 7-9. Hubs: Hub-0 (KVM host side, runs at FS), Hub-1 (PC1), Hub-2 (PC2) ════
def hub(h, up, ds, vbus_det, rst, non_rem_port1):
    """USB2514B, strap-configured (CFG_SEL = 00): self-powered, straps enabled."""
    pins = {'30': up[1], '31': up[0], '37': 'GND', '11': 'GND',
            '14': f'H{h}_CRFILT', '34': f'H{h}_PLLFILT', '35': f'H{h}_RBIAS',
            '32': f'H{h}_XO', '33': f'H{h}_XI', '26': rst, '27': vbus_det,
            '24': f'H{h}_CFG0', '25': f'H{h}_CFG1', '22': f'H{h}_NR1', '28': f'H{h}_NR0',
            '12': None, '16': None, '18': None, '20': None,          # PRTPWR / BC_EN: internal pull-down
            '13': None, '17': None, '19': None, '21': None}          # OCS_N: internal pull-up
    for k, (dm_pin, dp_pin) in enumerate([('1', '2'), ('3', '4'), ('6', '7'), ('8', '9')]):
        pins[dm_pin], pins[dp_pin] = ds[k][1], ds[k][0]
    for p in ('5', '10', '29', '36', '15', '23'):
        pins[p] = '+3V3'
    part('U', 'Interface_USB:USB2514B_Bi', 'USB2514B', 'Package_DFN_QFN:QFN-36-1EP_6x6mm_P0.5mm_EP3.7x3.7mm', pins,
         lcsc='C16251', mpn='USB2514B-AEZC-TR')
    decouple('+3V3', *['100nF'] * 6, '4.7uF')
    C('100nF', f'H{h}_CRFILT')
    C('100nF', f'H{h}_PLLFILT')
    R('12k', f'H{h}_RBIAS', 'GND')
    crystal(f'H{h}_XI', f'H{h}_XO', '24MHz')
    R('10k', f'H{h}_CFG0', 'GND')                     # CFG_SEL[1:0] = 00
    R('10k', f'H{h}_CFG1', 'GND')
    R('100k', f'H{h}_NR1', 'GND')                     # NON_REM1 = 0
    R('100k', f'H{h}_NR0', '+3V3' if non_rem_port1 else 'GND')   # NON_REM0: 1 = port 1 non-removable
    R('10k', '+3V3', rst)                             # RESET_N: RC power-on reset, MCU may pull low
    C('100nF', rst)


block(7)
# Port 4 is the Aux 1 front port since 0.19.0 (block 17): straight to its USB-A through the port's ESD, no switch - the
# PC hubs have no fifth port for a passthrough.  Up to 0.18.0 it was unused, D+/D- strapped high (R707/R708).
hub(0, ('H0_UP_DP', 'H0_UP_DM'),
    [('H0_KB_DP', 'H0_KB_DM'), ('H0_MS_DP', 'H0_MS_DM'), ('H0_A2_DP', 'H0_A2_DM'), ('A1_DP', 'A1_DM')],
    'HUB0_VBUS', 'HUB0_RST', False)
# Hub ports follow where the lanes leave each hub on the board (all hubs sit identically under their USB-C,
# ports facing south).  AT32 #1 sits right of Hub-1 -> port 4 (east end); AT32 #2 sits left of Hub-2 -> port 1
# (west end, non-removable).  The strap can only mark port 1; the flag only affects the hub descriptor.
for n, at_port in ((1, 4), (2, 1)):
    block(7 + n)
    fronts = [(f'H{n}_{p}_DP', f'H{n}_{p}_DM') for p in ('KB', 'MS', 'A2')]
    at = (f'H{n}_AT_DP', f'H{n}_AT_DM')
    hub(n, (f'PC{n}_DP', f'PC{n}_DM'), fronts + [at] if at_port == 4 else [at] + fronts,
        f'VDET_PC{n}', f'HUB{n}_RST', at_port == 1)

# ══ 10-11. AT32F405 #1 / #2: the HS devices each PC sees ═══════════════════════
for n in (1, 2):
    block(9 + n)
    at = {str(p): None for p in range(1, 49)}
    at.update({'1': '+3V3', '28': '+3V3', '48': '+3V3', '9': '+3V3', '8': 'GND', '23': 'GND', '47': 'GND',
               '5': f'AT{n}_XI', '6': f'AT{n}_XO', '7': f'AT{n}_NRST', '44': f'AT{n}_BOOT0',
               '25': f'AT{n}_RREF', '26': f'H{n}_AT_DM', '27': f'H{n}_AT_DP',
               '14': f'AT{n}_CS', '15': f'AT{n}_SCK', '16': f'AT{n}_MISO', '17': f'AT{n}_MOSI',
               '22': f'AT{n}_IRQ', '19': f'HUB{n}_RST',
               '10': f'VDET_PC{n}', '11': f'AT{n}_CC1', '18': f'AT{n}_CC2',
               '34': f'AT{n}_SWDIO', '37': f'AT{n}_SWCLK', '2': f'AT{n}_ROLE'})
    part('U', 'KVM:AT32F405CCT7', 'AT32F405CCT7', 'Package_QFP:LQFP-48_7x7mm_P0.5mm', at,
         lcsc='C47115471', mpn='AT32F405CCT7')
    decouple('+3V3', '100nF', '100nF', '100nF', '100nF', '4.7uF', '1uF')   # 3x VDD, VDDA (+1 uF)
    R('10k', f'AT{n}_ROLE', 'GND' if n == 1 else '+3V3')   # PC13 role strap: low = PC1, high = PC2
    R('12k', f'AT{n}_RREF', 'GND')                    # OTGHS1_R: 12 kOhm 1 %
    crystal(f'AT{n}_XI', f'AT{n}_XO', '12MHz')        # OTGHS PHY needs exactly 12 MHz
    C('100nF', f'AT{n}_NRST')
    part('J', 'Connector:Conn_ARM_SWD_TagConnect_TC2030-NL', f'SWD AT32 #{n}',
         'Connector:Tag-Connect_TC2030-IDC-NL_2x03_P1.27mm_Vertical',
         {'1': '+3V3', '2': f'AT{n}_SWDIO', '3': f'AT{n}_NRST', '4': f'AT{n}_SWCLK', '5': 'GND', '6': None}, in_bom=False)
    R('10k', '+3V3', f'AT{n}_NRST')                   # defined high while the RP2354B's pads still pull down
    R('10k', f'CC1_PC{n}', f'AT{n}_CC1')              # CC ADC inputs: FTa pins are not 5 V tolerant in analog mode
    R('10k', f'CC2_PC{n}', f'AT{n}_CC2')

# ══ 12-14. Front ports: USB-A, ESD, 1:3 router, current-limited VBUS ═══════════
# Aux 2 (block 14, nets A2_*) was the Other port (OT_*) up to 0.18.0; the new port without a router is Aux 1 (block 17).
for k, (p, label) in enumerate([('KB', 'Keyboard'), ('MS', 'Mouse'), ('A2', 'Aux 2')]):
    block(12 + k)
    part('J', 'Connector:USB_A', f'USB-A {label}', 'Connector_USB:USB_A_Molex_67643_Horizontal',
         {'1': f'VBUS_{p}', '2': f'{p}_DM', '3': f'{p}_DP', '4': 'GND', 'SH': 'GND'}, lcsc='C2798029', mpn='676430910')
    usblc6(f'{p}_DM', f'{p}_DP', f'VBUS_{p}')
    part('U', 'KVM:TS3USB3031', 'TS3USB3031', 'Package_DFN_QFN:Texas_RMG0012A_WQFN-12_1.8x1.8mm_P0.4mm',
         # paths chosen by where the pins face on the board: MHL (west) -> Hub-0, USB1 (north-east) -> Hub-2,
         # USB2 (north-west) -> Hub-1.  Hub-0 is on MHL so that both PCs keep the datasheet-specified USB1/USB2
         # channels: only the MHL channel is specified at 1.5-3.3 V signal levels, so the MHL fallback belongs on
         # the hub whose data path is full speed anyway (design.md §7, report.md F4).  The PC-facing hubs therefore
         # own the HS channels, and the router-side lanes are planned for these pin ends (report.md F4).
         {'12': '+3V3', '9': 'GND', '1': f'{p}_SEL0', '2': f'{p}_SEL1', '11': f'{p}_DP', '10': f'{p}_DM',
          '3': f'H2_{p}_DP', '4': f'H2_{p}_DM', '5': f'H1_{p}_DP', '6': f'H1_{p}_DM',
          '7': f'H0_{p}_DP', '8': f'H0_{p}_DM'}, lcsc='C2652459', mpn='TS3USB3031RMGR')
    C('100nF', '+3V3')
    R('100k', f'{p}_SEL0', 'GND')                     # power-up default SEL = 10: MHL = Hub-0, the KVM path, so a
    R('10k', '+3V3', f'{p}_SEL1')                     # strapped board still works without the MCU; 10 k beats the
                                                      # RP2354B's reset pull-down (>= 2.58 V)
    part('U', 'KVM:TPS2553DBV', 'TPS2553', SOT236,
         {'1': '+5V', '3': f'{p}_EN', '6': f'VBUS_{p}', '4': f'{p}_FLT', '5': f'{p}_ILIM', '2': 'GND'},
         lcsc='C55266', mpn='TPS2553DBVR')
    C('1uF', '+5V')
    R('22k', f'{p}_ILIM', 'GND')                      # ~1.18 A
    R('10k', '+3V3', f'{p}_FLT')
    R('100k', f'{p}_EN', 'GND')                       # port unpowered until firmware enables it
    # >= 120 uF per port (USB 2.0 7.2.4.1).  Inrush (0.20.0 check, ngspice): the TPS2553 ramps its output in a fixed
    # ~1.1-1.5 ms whatever the load, so a port draws C x dV/dt - about 1.0 A into 220 uF, 0.7 A into 150 uF - and four
    # switched on at once are more than the main mux's 2.0-3.0 A limit: +5V fell to 1.7-2.4 V with any source (1.3-1.8 V
    # with 220 uF; debug/v20-vbus-protection/inrush.py).
    # The firmware has to switch the ports on one after the other (10 ms apart: 4.4-4.9 V on a 1.5-3 A source); 150 uF
    # instead of 220 uF keeps +5V at 3.78 V instead of 3.12 V even on a 0.9 A PC port.
    CP(f'VBUS_{p}', uf=150)

# ══ 15. MX key, status LEDs ═══════════════════════════════════════════════════
block(15)
# assembled by JLC with everything else (the board is double-sided assembly anyway, since 2026-10-27): the hot-swap
# socket for the MX switch (bottom side; the switch itself is plugged in afterwards) and the reverse-mount RGB LED
# that shines up into the switch (bottom side, through a cut-out).  Socket: HanElectricity CPG151101S11-2, the
# same-footprint equivalent of the Kailh part, which had no stock (design.md, rev 2).
part('SW', 'Switch:SW_Push', 'MX key', 'CustomFootprints:SW_MX_Hotswap_Kailh_1u', {'1': 'KEY', '2': 'GND'},
     lcsc='C49352235', mpn='CPG151101S11-2')
C('100nF', 'KEY')                                     # contact bounce/ESD filter with the RP2354B pull-up
part('U', '74xGxx:74AHCT1G125', '74AHCT1G125', SOT235,
     {'5': '+5V', '3': 'GND', '1': 'GND', '2': 'LED_DATA', '4': 'LED_BUF'}, lcsc='C7484', mpn='SN74AHCT1G125DBVR')
R('33R', 'LED_BUF', 'LED_D0')                         # damps ringing on the long run into the chain
C('100nF', '+5V')
# chain: front edge left to right (PC1, KB, MS, A1, A2, PC2, side-emitting; the four port LEDs on the bottom, under
# their USB-A, since 0.19.0), then the key LED under the MX switch.  The key LED comes last, so the status LEDs work
# with it missing or damaged.
LED_NAMES = ['PC1', 'KB', 'MS', 'A1', 'A2', 'PC2']
part('D', 'LED:SK6812MINI-E', 'SK6812MINI-E', 'LED_SMD:LED_SK6812MINI-E_3.2x2.8mm_P1.5mm_ReverseMount',
     {'3': '+5V', '1': 'GND', '2': f'LED_D{len(LED_NAMES)}', '4': None}, lcsc='C5149201', mpn='SK6812MINI-E')
C('100nF', '+5V')
for k, name in enumerate(LED_NAMES):
    part('D', 'KVM:SK6812SIDE-A', f'LED {name}', 'CustomFootprints:LED_SK6812SIDE-A_4.0x1.6mm',
         {'2': '+5V', '4': 'GND', '1': f'LED_D{k}', '3': f'LED_D{k + 1}'}, lcsc='C5378721', mpn='SK6812SIDE-A')
    C('100nF', '+5V')
for k in range(4):
    part('H', 'Mechanical:MountingHole', 'M3', 'MountingHole:MountingHole_3.2mm_M3', {}, in_bom=False)

# ══ 16. Bluetooth coprocessor: ESP32-MINI-1 (0.19.0, fitted on the BT variant only) ══════════════════════════════════
block(16)
fit('BT')
# Bluetooth Classic and LE keyboards, mice and pads, and Bluetooth LE hosts (design.md 16).  0.16.0-0.18.0 had an
# ESP32-C3-MINI-1 here (LE only); the original ESP32 is the one chip that also does Classic (the 5-series pad), and the
# same firmware runs it as on the HUZZAH32 stand-in (firmware/esp32).  The RP2354B talks to it over UART0 (ESP_RXD = the
# RP's TX into the module's RXD0 = IO3, ESP_TXD = its TXD0 = IO1 back, the ROM bootloader's pins too) and reprograms it
# with the image the host software streams (software.md 4.13).
# Strapping (datasheet section 4): IO0 low at reset = UART download, high (its own pull-up) = boot from flash; IO2 must be
# low or floating for the download (internal pull-down: left open); MTDI (IO12) low = 3.3 V flash (internal pull-down:
# left open); MTDO (IO15) and IO5 keep their pull-ups (the ROM logs on TXD0, which the RP2354B reads past).
# IO0 is on ESP_RXD, as the ESP32-C3's IO9 was (software.md 4.13): the line idles high (the UART's idle level, and R1602
# before the RP2354B drives it), so the module boots its firmware; the RP2354B holds it low (a UART break) across a reset
# on EN to get the ROM bootloader.  After reset IO0 is only an input the firmware never drives.
# EN: Espressif's RC (datasheet figure 10, R1 / C3: 10 k / 1 uF) for power-on, and the RP2354B's GPIO9 (ESP_RST) through
# 1 k: driven low, EN sits at 0.3 V, and the pin's current stays at 3.3 mA while it empties the 1 uF (1 ms).
# The RP2354B's pads come out of reset with a pull-down, 36-113 k at 3.3 V (RP2350 datasheet, pad table), which the
# firmware turns off at the start of main.  Until then (its boot ROM, BOOTSEL, a debugger holding it in reset) EN sits at
# 2.60-2.98 V against the 10 k + 1 k, and IO0 at 2.93-3.17 V against R1602 (5.1 k with the chip's own ~45 k pull-up),
# both above the ESP32's high level (0.75 x VDD = 2.48 V).  Without R1602, IO0 would sit near 1.5 V while the RP2354B
# boots, and the module could start in its ROM.
# Power: 3.3 V from the TLV62569, with Espressif's 22 uF + 100 nF at the 3V3 pad (datasheet figure 10).  The firmware
# runs Bluetooth only; the module's worst case is Wi-Fi's 379 mA (table 16).  Budget: design.md 6.1.
esp = {'3': '+3V3', '8': 'ESP_EN', '35': 'ESP_RXD', '36': 'ESP_TXD', '21': 'ESP_RXD', '22': 'ESP_LOG'}
for n in (1, 2, 27, *range(38, 56)):
    esp[str(n)] = 'GND'
for n in (4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 23, 24, 25, 26, 28, 29, 30, 31, 32, 33, 34, 37):
    esp[str(n)] = None
part('U', 'KVM:ESP32-MINI-1', 'ESP32-MINI-1', 'CustomFootprints:ESP32-MINI-1', esp,
     lcsc='C2980305', mpn='ESP32-MINI-1-N4')
C('22uF', '+3V3')
C('100nF', '+3V3')
R('10k', '+3V3', 'ESP_EN')
C('1uF', 'ESP_EN')
R('5.1k', '+3V3', 'ESP_RXD')                          # IO0 high (boot from flash) whatever the RP2354B's pad does
R('1k', 'ESP_RST', 'ESP_EN')                          # the RP2354B's reset line, at the EN pad's RC
fit(None)
# a spare pin (IO4) on a test pad beside the module: a log of its own for bring-up without the RP2354B's help (the
# firmware can put a UART's TX there; the ESP32-C3 had its log on IO3)
part('TP', 'Connector:TestPoint', 'ESP LOG', 'TestPoint:TestPoint_Pad_D1.0mm', {'1': 'ESP_LOG'}, in_bom=False)

# ══ 17. Front port: Aux 1 (0.19.0) - USB-A, ESD, current-limited VBUS, on Hub-0's port 4 ═══════════════════════════════
block(17)
# Normalized and mirrored only (design.md 4): its lines go straight to Hub-0's fourth port through the ESD, with no
# 1:3 router - each PC hub has one port to its AT32F405 and three to the other routers, none left for a passthrough.
# The same power switch, limit and bulk as the other three ports.
part('J', 'Connector:USB_A', 'USB-A Aux 1', 'Connector_USB:USB_A_Molex_67643_Horizontal',
     {'1': 'VBUS_A1', '2': 'A1_DM', '3': 'A1_DP', '4': 'GND', 'SH': 'GND'}, lcsc='C2798029', mpn='676430910')
usblc6('A1_DM', 'A1_DP', 'VBUS_A1')
part('U', 'KVM:TPS2553DBV', 'TPS2553', SOT236,
     {'1': '+5V', '3': 'A1_EN', '6': 'VBUS_A1', '4': 'A1_FLT', '5': 'A1_ILIM', '2': 'GND'},
     lcsc='C55266', mpn='TPS2553DBVR')
C('1uF', '+5V')
R('22k', 'A1_ILIM', 'GND')                            # ~1.18 A, the same as the other three ports
R('10k', '+3V3', 'A1_FLT')
R('100k', 'A1_EN', 'GND')                             # port unpowered until firmware enables it
CP('VBUS_A1', uf=150)                                 # >= 120 uF per port (USB 2.0 7.2.4.1): see block 12-14

# ══ 18. Rear USB-C LINK (0.20.0): RS-485 bus + 5 V feed to the extension boxes ══════════════════════════════════
block(18)
# The desk KVM's one LINK port, next to PC1: a standard USB-C receptacle carrying the RS-485 bus and the 5 V feed to
# the extension boxes (extensions_plan.md §2).  D+ (A6/B6) is RS-485 A and D- (A7/B7) is RS-485 B, both shorted across
# the A/B rows for cable reversibility.
# CC (2026-12-02, scratch/analysis.md 2.2): a TUSB320LAI in DFP-only mode (PORT tied to its VDD = +5V, ADDR open = GPIO
# mode) puts Rp on CC1/CC2, and the LINK's VBUS is on only while a sink is attached.  Before 2026-12-02 the CC
# pins were open and LINK_5V was always on, so a PC or laptop plugged in by mistake had 5 V pushed into its own VBUS
# (the eFuse only blocks current back into +5V).  Its ID (open drain, low = attached as source) holds a 2N7002's gate
# low; while ID is released, the 100k pull-up turns the FET on and it shorts the eFuse's EN/UVLO divider to GND.  A box
# presents Rd on its port (dead-battery Rd while unpowered, its DRP's sink phase while powered), so the KVM attaches
# after tCCDebounce (100-200 ms) and switches LINK_5V on; the box's TUSB320LAI attaches as a sink there, its ID stays high
# and its TPS2552 off, as before.  A source-only PC port (Rp against Rp) never attaches, so it never gets 5 V.  A charger
# never negotiates 9-20 V either: there is no PD on this port.
# VBUS (0.20.0, 2026-11-30): fed forward through a TPS259472A eFuse (back-to-back FETs), not the LM66100 of the first
# draft, and still the one port that stays on without a firmware switch.  The LM66100 had 6 V absolute maximum on the
# pin facing the connector, no current limit (a shorted cable or box pulled +5V into the main mux's 2.4 A limit and the
# KVM down), and with CE on VOUT it let 0.5-1 A flow back from an adapter at the end of the chain before it opened.  The
# TPS25947: OUT rated min(28 V, VIN + 21 V); reverse blocking by voltage (off within 1 us once OUT is 22-36 mV above IN);
# 4.7 kOhm on ILM = 0.71 A (3.33 A*kOhm / RILM; the boxes draw well under 0.5 A), 500 ns fast trip, auto-retry;
# OVCSEL open = its 5.7 V output clamp (5.25-6.2 V) for the boxes; PG/PGTH/ITIMER open (datasheet test conditions);
# 10 nF on dVdt = 0.2 V/ms, so the LINK_5V bulk charges with ~44 mA.  EN/UVLO through 22k/10k: on above 3.8 V, off below
# 3.5 V, and the pin stays under its 5 V rating with +5V at the OV limit (5.85 V -> 1.83 V).
# RS-485: a THVD1406 auto-direction transceiver (RE/SHDN tied high).  D low drives the bus low (A < B); D high drives it
# high for t_auto-dir and then lets go, the bias holding the idle state; the receiver output R is high-impedance while D
# is low and for t_auto-dir after it rises (datasheet tables 8-1 / 8-2), so the RP2354B does not hear itself.  One GPIO
# pair (GPIO4/5, UART1 TX/RX), no DE GPIO.  The bus is half duplex and answered: the boxes reply (discovery by chip ID),
# and their own THVD1406s turn round the same way.  Pull-ups (0.20.0): LINK_TX 10k, because the RP2354B's pads come out
# of reset with a 36-113 kOhm pull-down (the firmware leaves GPIO4/5 on it): without it, D sat low and the transceiver
# drove the whole chain low during reset, BOOTSEL and any firmware that does not use the LINK (10k: >= 2.58 V against
# D's 2.0 V V_IH).  LINK_RX 10k: R floats whenever the transceiver itself transmits.
# The transceiver's built-in ±16 V bus-fault tolerance and ±12 kV IEC contact ESD protection mean no TVS/ESD on the
# A/B lines.  A mild 2.2 kΩ bias pair (A to +3V3, B to GND) holds the idle bus high at the desk KVM; no 120 ohm
# terminator - a few metres of cable at <= 500 kbit/s are far shorter than the driver's edges.
usb_c('LINK_5V', 'LINK_CC1', 'LINK_CC2', 'LINK_A', 'LINK_B')
part('U', 'KVM:THVD1406', 'THVD1406', 'Package_SO:SOIC-8_3.9x4.9mm_P1.27mm',
     {'1': 'LINK_RX', '2': 'LINK_RESHDN', '3': 'LINK_RESHDN', '4': 'LINK_TX', '5': 'GND',
      '6': 'LINK_A', '7': 'LINK_B', '8': '+3V3'}, lcsc='C5215918', mpn='THVD1406DR')
part('U', 'KVM:TPS259472ARPW', 'TPS259472A', 'CustomFootprints:TI_RPW0010A_VQFN-HR-10_2x2mm_P0.45mm',
     {'5': '+5V', '6': 'LINK_5V', '1': 'LINK_EN', '2': None, '3': None, '4': None, '7': 'LINK_DVDT', '8': 'GND',
      '9': 'LINK_ILM', '10': None}, lcsc='C3662789', mpn='TPS259472ARPWR')
R('10k', 'LINK_RESHDN', '+3V3')                      # RE/SHDN to logic high: auto-direction mode
R('2.2k', 'LINK_A', '+3V3')                          # mild bias (no 120 ohm terminator): A pulled up to 3.3 V
R('2.2k', 'LINK_B', 'GND')                           # mild bias: B pulled down to GND
C('100nF', '+3V3')                                   # decoupling at the THVD1406 VCC
C('1uF', '+5V')                                      # the eFuse's input cap
CP('LINK_5V')                                        # 220 uF: a box plugged in draws on it, not on +5V
R('22k', '+5V', 'LINK_EN')                           # EN/UVLO divider: 1.2 V x 32/10 = 3.84 V rising
R('10k', 'LINK_EN', 'GND')
R('4.7k', 'LINK_ILM', 'GND')                         # 0.71 A limit
C('10nF', 'LINK_DVDT')                               # 0.2 V/ms soft start (50 V X7R: the pin wants VIN + 5 V)
R('10k', '+3V3', 'LINK_TX')                          # D idles high while the RP2354B's pad is not driving
R('10k', '+3V3', 'LINK_RX')                          # R is high-impedance while the transceiver transmits
# CC: the DFP-only TUSB320LAI and the eFuse gate (see above).  Added after the parts above so their references stay.
cc_tvs('LINK_CC1', 'LINK_CC2')                       # D1801: the same CC clamp as the boxes' ports
part('U', 'KVM:TUSB320LAI', 'TUSB320LAI', 'CustomFootprints:Texas_RWB0012A_X2QFN-12-1.6x1.6mm_P0.4mm',
     {'1': 'LINK_CC1', '2': 'LINK_CC2', '3': 'LINK_CC_VDD', '4': 'LINK_VBUS_DET', '5': None, '6': None, '7': None,
      '8': None, '9': 'LINK_ID', '10': 'GND', '11': 'GND', '12': 'LINK_CC_VDD'}, lcsc='C132554', mpn='TUSB320LAIRWBR')  # U1803
C('100nF', 'LINK_CC_VDD')                            # C1805: its VDD
R('910k', 'LINK_5V', 'LINK_VBUS_DET')                # R1809: the one series resistor VBUS_DET wants (855-920k)
R('100k', 'LINK_ID', 'LINK_CC_VDD')                  # R1810: ID released (unattached) = FET on = eFuse off
part('Q', 'Transistor_FET:2N7002', '2N7002', SOT23, {'1': 'LINK_ID', '2': 'GND', '3': 'LINK_EN'},
     lcsc='C8545', mpn='2N7002')                     # Q1801
# its supply (2026-12-02, scratch/analysis-2.md 1.2): +5V through a BAT54WS (about 0.2 V at its ~0.1 mA) - the
# TUSB320LAI's recommended VDD is 2.7-5.0 V (6 V absolute) and +5V runs 5.0-5.25 V, up to the main mux's 5.37-5.85 V
# cut-off with a high adapter; PORT (DFP = VDD) and the ID pull-up sit on the same rail, as ID may not exceed VDD + 0.3 V
part('D', 'Device:D_Schottky', 'BAT54WS', 'Diode_SMD:D_SOD-323', {'1': 'LINK_CC_VDD', '2': '+5V'},
     lcsc='C124205', mpn='BAT54WS-7-F')              # D1802
FLAGS =['GND', '+3V3', 'RP_VREG', 'VBUS_PC1', 'VBUS_PC2', 'VBUS_PWR', 'LINK_CC_VDD']

BLOCK_TITLES = {
    1: '1. PC1 USB-C (upstream to Hub-1)', 2: '2. PC2 USB-C (upstream to Hub-2)',
    3: '3. PWR / SERVICE USB-C', 4: '4. Power path (TPS2121 priority, TPS2121 PC1/PC2 OR), 3.3 V buck, 1.1 V LDO',
    5: '5. RP2354B: USB host + switching logic (core 1.1 V from external LDO, VREG disabled)',
    6: '6. Service switch: RP2354B USB -> SERVICE port (S=0, default) / Hub-0 (S=1)',
    7: '7. Hub-0 (KVM host side, FS)', 8: '8. Hub-1 (PC1)', 9: '9. Hub-2 (PC2)',
    10: '10. AT32F405 #1 (HS device to PC1)', 11: '11. AT32F405 #2 (HS device to PC2)',
    12: '12. Front port: Keyboard', 13: '13. Front port: Mouse', 14: '14. Front port: Aux 2',
    15: '15. MX key + under-key LED (hand-assembled), status LEDs, mounting holes',
    16: '16. Bluetooth coprocessor ESP32-MINI-1 (fitted on the BT variant only, Fit = BT)',
    17: '17. Front port: Aux 1 (Hub-0 port 4, normalized / mirrored only)',
    18: '18. Rear USB-C LINK (RS-485 bus + 5 V feed to the extension boxes)',
}
# block -> (column x, top y) on the A0 sheet; blocks flow downward within a column
LAYOUT = {1: (20, 30), 2: (20, 120), 3: (20, 210), 4: (20, 300),
          5: (250, 30), 6: (250, 300),
          7: (480, 30), 8: (480, 190), 9: (480, 350),
          10: (710, 30), 11: (710, 230),
          12: (940, 30), 13: (940, 190), 14: (940, 350), 15: (710, 440), 16: (250, 440),
          17: (940, 510), 18: (480, 510)}
COLUMN_W = 230
NOTES = [
    'Generated by tools/gen_schematic.py from the netlist in that file - edit the generator, not this sheet.',
    'Design rationale: ../design.md.  Pin numbers of custom symbols: tools/gen_symbols.py.',
]


def build():
    """Returns the board specs for the generic schematic emitter."""
    return dict(PARTS=PARTS, LAYOUT=LAYOUT, BLOCK_TITLES=BLOCK_TITLES, NOTES=NOTES, FLAGS=FLAGS,
                PROJECT=PROJECT, ROOT_UUID=ROOT_UUID, NS=NS, HERE=HERE, OUT=OUT,
                SYSLIB=SYSLIB, PRJLIB=PRJLIB, STUB=STUB, GRID=GRID, COLUMN_W=230.0,
                TITLE='OpenDynKVM', DATE='2026-10-22', REV='5',
                TEXT_PREFIX='OpenDynKVM  -  generated schematic (see design.md)')


# ── PCB specs (placement, stack-up, version, rule areas) ───────────────────

# switch and keycap, by LCSC part: written by tools/fetch_3d.py, which also fetches the files into 3dmodels/
MODELS_3D = os.path.join(HERE, 'tools', 'models_3d.json')

# Board: 120 x 80 mm, origin (100, 100).  Rear edge (top, y = 100): USB-C PC1 / PWR-SERVICE / PC2.
# Front edge (bottom, y = 180): USB-A Keyboard / Mouse / Aux 1 / Aux 2 with the status LEDs; MX key in the centre.
X0, Y0, W, H = 100.0, 100.0, 120.0, 80.0
X1, Y1 = X0 + W, Y0 + H
EDGE_MIN = 1.0          # auto-placed courtyards stay this far inside the board edge
GAP = 0.35              # minimum courtyard gap for auto-placed parts: room for one track between any two

USB_C_Y = Y0 + 3.65                 # receptacle face flush with the rear edge (OpenRower geometry)
USB_A_Y = Y1 - 13.2                 # pad row; receptacle face flush with the front edge
REAR_X = {'J101': 115.0, 'J301': 160.0, 'J201': 205.0}     # USB-C centres, 45 mm pitch
# USB-A centres (0.19.0): four ports at a 26 mm pitch, symmetric about the board's centre line, so each outer port's
# courtyard is 12.37 mm from its side edge.  Aux 1 (block 17, no router) sits between Mouse and Aux 2 (block 14, the
# Other port up to 0.18.0).  Up to
# 0.18.0: three ports at a 35 mm pitch (125 / 160 / 195), each macro's parts west of its connector and its LED at the
# front edge beside it; four did not fit that way.
PORT_C = {'KB': 121.0, 'MS': 147.0, 'A1': 173.0, 'A2': 199.0}
PORT_BLOCK = {'KB': 12, 'MS': 13, 'A2': 14, 'A1': 17}
PORT_X = {p: c - 3.5 for p, c in PORT_C.items()}           # USB-A pin 1 (VBUS); D-/D+ at +2.5/+4.5
# Side LEDs at 0 degrees: the lens (the footprint's +Y side, away from its pads) faces the front edge, 0.5 mm from it.
# Up to 0.16.0 they sat at 180 degrees, pads 0.5 mm from the edge, and shone into the board (errata E3).  The
# courtyard keeps the same span (body 1.36 mm and courtyard 1.6 mm south of the origin, 0.85 mm north of it).
# 0.19.0: the four port LEDs are on the bottom, centred under their USB-A (0 degrees, flipped left-right, so the lens
# still faces the front edge); PC1 / PC2 stay on top at the two front corners.
LED_Y = Y1 - 0.5 - 1.36

KEY = (160.0, 153.5)                # MX key, centred left-right, right behind the middle USB-A port
KEY_CLEAR = 11.25                   # no parts within the 18 mm keycap + 2.25 mm

# Floor plan, rows from the rear edge:
#  1. three identical input macros (IN_MACRO): USB-C, ESD, USB2514B (ports south, upstream + crystal west), under
#     PC1 (Hub-1), PWR/SERVICE (Hub-0) and PC2 (Hub-2)
#  2. AT32F405 #1 | RP2354B | AT32F405 #2, mirrored about the centre line: each AT32's SPI side faces the RP
#     (AT32 #2 is AT32 #1 turned 180 degrees, so its OTGHS faces south); the RP's crystal sits beside it
#  3. the MX key, centred, right behind the middle USB-A port
#  4. four output macros (OUT_MACRO, all hand-placed): USB-A at the front edge; behind it a column with the ESD right
#     behind the D-/D+ pins and the 1:3 router north of it, the VBUS switch and its resistors west of the ESD; the
#     220 uF bulk in the gap west of the connector; the port LED on the bottom under the connector
#  The auto-placed passives of the first input macro are copied into the others (MACRO_TWINS).  Then the rest: power
#  path and service switch between the input macros, LED buffer by the key.
IN_MACRO = {   # {p} = USB-C block, {h} = hub block: (dx from the USB-C centre, y, rotation)
    'J{p}01': (0.0, USB_C_Y, 180), 'U{p}01': (0.0, 113.0, 270),      # ESD: D-/D+ run straight through it.  rev 9 puts
    #                            all three at 113.0 (1.0 mm north of the old spot): the service ESD had to go there
    #                            (see PLACEMENT['U301'] below) and the other two follow, so the three blocks stay
    #                            aligned and their connector -> ESD links are planned the same way.
    'U{h}01': (2.0, 122.0, 90), 'Y{h}01': (-9.5, 121.6, 0),      # crystal up and left of the hub: its XI/XO and the
    # PLLFILT / RBIAS pins all sit on the hub's west side, so this leaves the hub's west edge free for those three
    'C{h}09': (-3.5, 124.2, 180), 'R{h}01': (-3.5, 125.4, 180),   # PLLFILT / RBIAS caps by their pins
    # NR1 / CFG0 / CFG1 pull-downs in a row off the top-right corner (pins 19-21 there are unused), signal pad
    # down towards the pins; CRFILT cap beside its east-side pin. All clear of the hub's via fan-out (tools/route.py)
    'R{h}04': (4.3, 115.8, 90), 'R{h}02': (5.5, 115.8, 90), 'R{h}03': (6.7, 115.8, 90),
    'C{h}08': (7.75, 122.0, 0),
    # NR0 strap resistor in the hub's north-west corner, which the upstream pair now leaves free (tools/route.py
    # UPSTREAM_LANES); its signal pad faces pin 28
    'R{h}05': (-2.85, 117.85, 180),
    # crystal load caps right at the crystal: XI beside pad 1 (bottom left), XO above pad 3 (top right)
    'C{h}10': (-12.85, 122.45, 180), 'C{h}11': (-8.4, 118.6, 90),
}
# Output macro (0.19.0).  {b} = port block.  Two frames: the connector, its bulk and its LED are placed from the
# USB-A centre c (CONN_PARTS), everything else from the port's column xc = c + COLUMN_DX[port] (COLUMN_PARTS); y is
# absolute.  The column holds the data path in a straight line behind the connector's D-/D+ pins (c - 1 / c + 1):
# the ESD (rot 90, flow-through, D- west like the connector) and north of it the 1:3 router (rot 180: its common
# pins 10/11 face the ESD, MHL west, USB1/USB2 north), with the router's SEL straps east of it and its 100 nF
# south-west; the VBUS switch west of the ESD with its input cap above it, its ILIM / FAULT resistors below it and
# its EN pull-down west.  Mouse keeps its 0.18.0 column (x 146.5): the key's 2.25 mm clearance starts at 148.75.
# Aux 2's column is 3 mm west of its pins, clear of the Bluetooth module's west end (x 200.25).
COLUMN_DX = {'KB': -0.5, 'MS': -0.5, 'A2': -3.0}
CONN_PARTS = {   # (dx from c, y, rotation[, 'B'])
    'J{b}01': (-3.5, USB_A_Y, 0),                    # USB-A (origin = pin 1 = VBUS, west end)
    'C{b}03': (-13.0, USB_A_Y + 2.7, 90),            # 220 uF port bulk (polymer can), in the gap west of the port
}
COLUMN_PARTS = {  # (dx from xc, y, rotation)
    'U{b}02': (0.0, 153.75, 180),                    # 1:3 router
    # (2026-11-25, user: the first layout packed these too tightly for routing) the SEL straps 1.75 mm out from the
    # router's SEL pads, so the pins' fan-out vias fit between; the switch 1.16 mm off the ESD, its resistors apart
    'R{b}01': (3.3, 153.2, 90),                      # SEL0 pull-down, beside SEL0 (pin 1, east)
    'R{b}02': (3.3, 155.6, 90),                      # SEL1 pull-up, beside SEL1 (pin 2)
    'C{b}01': (-2.9, 156.4, 0),                      # the router's 100 nF, clear of its west (MHL) escape
    'U{b}01': (0.0, 160.3, 90),                      # ESD, D- west / D+ east like the connector
    'U{b}03': (-5.0, 159.45, 0),                     # VBUS switch (TPS2553)
    'C{b}02': (-6.15, 156.8, 0),                     # its 1 uF input cap, over IN (pin 1)
    'R{b}03': (-3.85, 162.3, 0),                     # ILIM
    'R{b}04': (-6.3, 162.3, 0),                      # FAULT pull-up
    'R{b}05': (-8.05, 160.4, 90),                    # EN pull-down, west of EN (pin 3)
}
# The Aux 1 port (block 17) has no router: its ESD sits 0.5 mm east of its pins (the key's clearance ends at x 171.25)
# and its switch, turned 180 degrees so that OUT faces the ESD, east of it.  Its 220 uF is in the gap west of it like
# the others' (centred under the key's south edge, outside the lid's key cut-out).
A1_PARTS = {
    'J1701': (PORT_C['A1'] - 3.5, USB_A_Y, 0),
    'C1702': (PORT_C['A1'] - 13.0, USB_A_Y + 2.7, 90),
    'U1701': (PORT_C['A1'] + 0.5, 160.3, 90),        # ESD
    'U1702': (178.8, 159.45, 180),                   # VBUS switch: OUT / ILIM / FAULT west, IN / GND / EN east,
    #                                                  1.46 mm off the ESD
    'R1702': (177.65, 156.8, 0),                     # FAULT pull-up, over FAULT (pin 4, north-west)
    'R1703': (179.95, 156.8, 0),                     # EN pull-down, over EN (pin 3, north-east)
    'R1701': (177.65, 162.3, 0),                     # ILIM, below the switch's west end
    'C1701': (179.95, 162.3, 0),                     # 1 uF input cap, below IN (pin 1, south-east)
}
MACRO_TWINS = {1: [(3, 45.0), (2, 90.0)], 8: [(7, 45.0), (9, 90.0)]}
AT_X = 34.0                         # AT32 #2's offset from the centre line (it sits at 160 + AT_X)
AT1_X, AT1_Y = 114.0, 139.0         # AT32F405 #1: another 10 mm left, so the PC1 USB-C block (connector, ESD, hub
                                    # and their passives) and the PWR/SERVICE block above it get vertical room. It
                                    # stays on the old row: 1 mm down would push its crystal and load caps into the
                                    # Hub-2 keyboard lane winding past them (that band is boxed in by the MX key)
AT2_Y = 138.0                       # AT32 #2: 1 mm above AT32 #1, so its OTGHS link's D+/D- swap stays above the
                                    # Hub-2 lanes (moving it down crowds those lanes the same way)
RP_X, RP_Y = 148.0, 136.0           # RP2354B: another 10 mm left, freeing the middle of the board for the PWR/SERVICE
                                    # block and the power path. Its row stays: 1 mm down would put its south fan-out,
                                    # crystal and SWD/RUN parts into the Hub-2 band above the key, where the
                                    # baseline already had 0.2 mm to spare

PLACEMENT = {
    # ref: (x, y, rotation_deg[, 'B' = bottom side])
    # row 2: AT32 #1 (OTGHS north, SPI east) | RP2354B | AT32 #2 (OTGHS south, SPI west); crystals, SWD pads, RREF
    'U1001': (AT1_X, AT1_Y, 90), 'Y1001': (AT1_X - 0.5, AT1_Y + 8.8, 0),   # crystals clear of
    'J1001': (AT1_X - 7.65, AT1_Y, 90), 'R1002': (AT1_X + 4.45, AT1_Y - 6.2, 0),
    'U1101': (160 + AT_X, AT2_Y, 270), 'Y1101': (160 + AT_X + 0.5, AT2_Y - 8.8, 0),  # the via fan-out
    'R1101': (160 + AT_X + 8.3, AT2_Y - 8.6, 90),    # ROLE strap: where AT32 #1's lands, turned with the chip
    # NRST cap and pull-up beside each AT32's NRST pin, off its SPI side (on that side they sit in the SPI bus)
    'C1009': (AT1_X + 8.6, AT1_Y + 8.55, 0), 'R1003': (AT1_X + 8.6, AT1_Y + 10.2, 180),
    'C1109': (160 + AT_X - 8.6, AT2_Y - 8.55, 180), 'R1103': (160 + AT_X - 8.6, AT2_Y - 10.2, 0),
    # AT32 crystal load caps beside their crystal's pads: XI left of pad 1 (bottom left), XO right of pad 3 (top
    # right; both crystals sit unturned)
    'C1007': (AT1_X - 4.3, AT1_Y + 8.8 + 0.85, 180), 'C1008': (AT1_X - 0.5 + 3.35, AT1_Y + 8.8 - 0.85, 0),
    'C1107': (160 + AT_X + 0.5 - 3.4, AT2_Y - 8.8 + 0.85, 180), 'C1108': (160 + AT_X + 0.5 + 3.35, AT2_Y - 8.8 - 0.85, 0),
    'J1101': (160 + AT_X + 8.0, AT2_Y, 90), 'R1102': (160 + AT_X - 4.45, AT2_Y + 6.2, 0),
    'U501': (RP_X, RP_Y, 0), 'Y501': (RP_X + 13.5, RP_Y + 5.5, 0),   # crystal east of the RP's XIN/XOUT pins (the
    # middle of its south side: below them the south fan-out, east of x 148.75 the keycap's clearance), clear of the
    # east fan-out; load caps at its pads (XIN at pad 1, XO beside pad 3).  The XOUT series R sits right below pin 31,
    # pad 1 (XOUT) north, as in Raspberry Pi's minimal design (R2 3 mm from XOUT): the long line to the crystal is the
    # 1 kOhm side, and the chip's output sees no track (rev 12; rev 11 had R502 at the crystal, 14 mm from the pin)
    'C517': (RP_X + 12.4, RP_Y + 8.4, 270), 'R502': (RP_X + 0.25, RP_Y + 7.05, 270), 'C518': (RP_X + 16.8, RP_Y + 4.65, 180),
    # USB 27R series resistors at the north-east corner, outside both pin combs, on the way to the service switch
    'R503': (144.8, 124.4, 90), 'R504': (146.0, 124.4, 90),     # rev 8: between the RP2354B's USB pins (south) and the
    # service switch's south-facing common port (north), so both RP-side pairs are short and straight.  Side by side in x
    # with pad 1 south - the RP side, which check_aux wants nearer the RP2354B's pin - and pad 2 north, facing the port.
    # SWD pads (SWCLK/SWDIO/RUN leave the south side eastwards) just beyond the crystal, so those lines end before
    # the Other-port lines (south-east corner pins) turn south past them
    'J501': (RP_X + 22.0, RP_Y + 5.5, 0), 'U404': (RP_X - 12.5, RP_Y - 6.0, 0),
    # RUN cap and pull-up right under the SWD pads' RUN / GND / +3V3 row (south of the AT32 #2 SPI bus, which RUN
    # cannot cross; west of them Hub-0's Other pair comes up on F.Cu, south the Hub-2 band on B.Cu)
    'C519': (RP_X + 22.6, RP_Y + 8.3, 0), 'R505': (RP_X + 24.3, RP_Y + 8.75, 90),
    # top row between the input macros: BOOTSEL; service switch and power path right of PWR/SERVICE, 2 mm further
    # down so the rear USB-C pad rows and their VBUS / CC lines keep the strip along the rear edge
    # 0.20.0: the SW501 (BOOTSEL pinhole button) moves east to the midpoint between the new USB-C LINK connector (x
    # 137.5) and the Service/power USB-C (x 160.0) - 148.75 - to clear the LINK block.  The LINK block sits below the
    # new connector; SW501 stays on the rear strip between the two USB-C's.
    'SW501': (148.75, 105.5, 0), 'U601': (144.5, 114.0, 90),    # the service switch (TS3USB3031, rev 8) moved 4.5 mm east
    # The service switch sits in the open strip west of Hub-0 and north of the RP2354B (moved there 2026-10-25:
    # 15 mm left, 5 mm up, and rotated).  At 90 its two channel pairs (USB1 3/4 = Hub-0's upstream, USB2
    # 5/6 = the service connector) face **east**, straight at the service ESD (160,115) and Hub-0's upstream pins
    # (159.06,121.0/121.5), so both channel pairs leave through open copper with no wrap - which is what keeps their skew
    # in the design's 0.00-0.99 mm range (at 270 they faced west and wrapped round the chip: 23.7 / 25.8 mm with 1.63 /
    # 1.13 mm of skew, measured).  Its common port (the RP2354B side) therefore faces **west**, and the RP2354B's own USB
    # pins are south-east of here, so the RP_DP pair has to come round the chip to reach that port; the 27R series
    # resistors sit between the two ends to keep both RP-side sections as short as that allows.
    # One of Hub-0's passives has to be hand-placed because U601 now sits where the hub macro puts it: R304 (the
    # VSNS_PWR divider leg for U501.49) was auto-placed into the switch's keep-free box, so it moved 23 mm out and
    # flipped its far pad onto the RP; pinned east of the RP2354B at pin 49's level, rot 0 so the VSNS_PWR pad faces the
    # chip.  (Hub-0's R705 needs the same treatment, but it is written by the IN_MACRO loop, so its override is below
    # that loop, not here.)
    # R304 moved 1.4 mm east (2026-10-26: almost to the pad of C514) so that the RP2354B's east
    # row gets its escape corridor back: at 155.90 its pads (y 136.28-136.92) sat across pin 48's row and forced
    # AT2_NRST's track down to y >= 137.145, where AT2_IRQ's own pad row (137.40) left it 0.255 mm for a 0.30 mm
    # spacing - see PAD_ESCAPE_PATH in route.py.  Its courtyard now runs 156.33-158.28, i.e. 0.26 mm from C514's.
    'R304': (157.3, 136.6, 0),
    # C514 turned 180 degrees (rot 90 -> 270) at the same position: its GND pad (pad 2, now the south one, 159.05,136.28)
    # faces R304's GND pad (157.81,136.60) across 1.3 mm of open copper, so the two can share one GND via instead of
    # each getting its own and blocking the corridor east of the RP2354B.
    'C514': (159.05, 135.8, 270),
    # U401, the PC mux (0.20.0: a TPS2121 instead of the LM66200), turned 180 degrees: its PR1/OV1/OV2/CP2 pins face
    # west, where their four dividers find room, away from the +5V rail lane south-east of it (route.py RAIL_LANES; at
    # 0 degrees the auto-placer put R413/R418 on the lane, which then was not laid, and walled in OV1 - run 2, 2026-11-30)
    'U402': (175.5, 108.0, 0), 'U401': (175.5, 115.5, 180), 'U403': (188.0, 108.0, 0), 'L401': (188.0, 114.0, 0),
    'C411': (182.5, 119.5, 0),                                       # the buck's 22 uF (this entry meant the +5 V
    #                                                                  polymer before block 4's refs shifted; that is C415)
    'C415': (181.65, 108.65, 90),                                    # +5 V hold-up (polymer can): where the auto-placer
    #                                                                  always put it, pinned since the +5V rail lane starts at its pad
    # U401's own parts, by hand (0.20.0).  West: one divider per row, the rows in the order of U401's west pins (CP2
    # 114.75, OV2 115.25, OV1 115.75, PR1 116.25), so their lines fan out without crossing.  2026-12-02: the two
    # resistors of a row stacked, the VBUS -> node one on F.Cu and the node -> GND one on B.Cu right under it, both node
    # pads east towards the chip and joined by one via between the row and U401, a short line from it to the pin
    # (route.py RAIL_LANES_MORE plans the four).  Until then the two sat side by side on F.Cu, the GND one nearer the
    # chip, so every tap line had to pass its GND pad in the row gaps the GND vias needed too: whichever line the
    # router laid first walled in the next (PCS_CP2 unrouted in three runs), and planning them walled in the rest.  Now
    # nothing crosses: VBUS pads west on F.Cu (rows 1-2 VBUS_PC2, rows 3-4 VBUS_PC1), GND pads west on B.Cu (the pour).
    'R420': (171.8, 113.7, 0), 'R421': (171.8, 113.7, 0, 'B'),    # CP2: 33k from VBUS_PC2, 12k to GND
    'R415': (171.8, 115.1, 0), 'R416': (171.8, 115.1, 0, 'B'),    # OV2: 22k from VBUS_PC2, 5.1k to GND
    'R413': (171.8, 116.5, 0), 'R414': (171.8, 116.5, 0, 'B'),    # OV1: 22k from VBUS_PC1, 5.1k to GND
    'R418': (171.8, 117.9, 0), 'R419': (171.8, 117.9, 0, 'B'),    # PR1: 22k from VBUS_PC1, 10k to GND
    # East: SS (pin 11) and ILM (pin 10) north-east, SS's cap above ILM's resistor, so their lines do not cross (SS turns
    # north west of ILM's resistor, ILM runs straight in under it); clear of C415's courtyard box and of the +5V lane
    'C416': (178.6, 114.05, 0), 'R417': (178.6, 115.4, 0),
    # The 1 uF input caps by hand too (the pin-cap pass found no spot, and the auto-placer put C401 / C403 across the
    # VBUS_PCS path and C405 11 mm from its pin): VBUS_PCS runs straight up x 175.85 from U401's OUT (pin 1, top) to
    # U402's IN2 (pin 2, bottom), with C401 (U401 OUT) and C405 (U402 IN2) beside it, VBUS_PCS pad on the line; C403 at
    # IN2's top end (VBUS_PC2, pad 1 down), C402 under IN1's bottom end (VBUS_PC1)
    'C405': (176.75, 110.3, 0), 'C401': (176.75, 112.0, 0),
    'C403': (174.45, 112.75, 90), 'C402': (175.4, 118.35, 0),
    # U402's OV1 divider top (VBUS_PWR -> OV1, 22k) east of R410, its OV1 pad towards R410's: the auto-placer put it
    # under the rear 'PWR / SERVICE' label (DRC silk warnings, run 3, 2026-11-30)
    'R409': (185.2, 102.25, 180),
    # The rest of U402's control parts and the buck's FB pull-up at the spots run 3 routed them in (pinned when R409
    # moved, 2026-11-30: one more hand-placed part re-ordered the auto-placer and moved all of them)
    'R401': (173.35, 105.1, 0), 'R402': (176.65, 103.1, 90), 'R403': (172.85, 103.4, 0), 'R404': (174.9, 103.1, 90),
    'R407': (178.65, 102.6, 0), 'R408': (181.15, 102.7, 0), 'R410': (183.15, 102.25, 90),
    'R411': (167.85, 108.1, 90), 'R412': (170.35, 102.2, 180), 'C404': (175.85, 105.1, 0),
    'R405': (189.15, 104.85, 180), 'R406': (191.5, 107.05, -90),
    # +5 V bulk of the TPS2121 (2 x 22 uF): the mux ring is full (its per-pin 1 uF input caps and the 100 nF/10 uF
    # output pair sit within 3 mm), so the bulk pair goes on the free strip west of the power block - 3.0 x 1.6 mm
    # courtyards, the nearest free spots (measured, rev 9)
    'C407': (170.0, 105.0, 90), 'C408': (170.0, 111.0, 90),
    # the rear USB-C LINK connector (block 18, 0.20.0): a standard USB-C receptacle, opening north, its face flush
    # with the rear edge (USB_C_Y = Y0 + 3.65, the same as the three port connectors).  x 137.5: the midpoint between
    # PC1's USB-C (x 115.0) and the Service/power USB-C (x 160.0) - SW501 (BOOTSEL) moves east to 148.75 to sit
    # between the two USB-C's.  Below it: the THVD1406 transceiver (A/B north, D/R south, rot 90), the 2.2k bias
    # resistors (A to +3V3, B to GND) and the 10k RE/SHDN pull-up to its east, the VCC decoupling, and the LINK_5V
    # eFuse (the LM66100's spot since 2026-11-30: IN west, OUT east, rot 0) near the LINK_5V polymer cap; the 220 uF polymer film sits on
    # LINK_5V, rot 90, exactly midway between PC1 (x 115.0) and the LINK connector (x 137.5) and at C415's y
    # (108.65), between the two leftmost USB-C's.
    # hand-moved in pcbnew 2026-11-28 and backported here, with the 2.2k bias pair's x corrected so the LINK_A /
    # LINK_B pads sit exactly under U1801's LINK_A / LINK_B pads (135.135 / 133.865); 2026-11-29 hand-moved again
    # (C1802, and the bias pair re-checked) and backported here
    'J1801': (137.5, 103.65, 180),
    'U1801': (134.5, 116.0, 90),                                      # y 115.0 -> 116.0
    'U1802': (129.6625, 117.85, 0),                                   # (127.5, 116.5, 0) -> (129.6625, 117.85, 0)
    'R1801': (136.5, 120.5, 0),                                       # y 120.0 -> 120.5
    'R1802': (135.645, 111.023, 0),                                   # LINK_A pad at x 135.135, under U1801's LINK_A pad (135.135)
    'R1803': (133.355, 111.008, 180),                                 # LINK_B pad at x 133.865, under U1801's LINK_B pad (133.865)
    'C1801': (131.000, 111.600, 180),                                 # (130.0, 114.5, 180) -> (131.0, 113.0, 180) -> y 111.6: its courtyard overlapped U1801's by 0.2 mm
    'C1802': (126.6839, 117.1736, 180),                               # (143.5, 110.5, 180) -> (128.5, 120.0, -90) -> (126.6839, 117.1736, 180), 2026-11-29 hand-moved in pcbnew (unfortunate placement)
    'C1803': (126.25, 108.65, 90),
    # the LINK's CC (2026-12-02): the CC clamp, the DFP-only TUSB320LAI and its three passives in one row in the strip
    # under the receptacle (y 109.3-112.7), east of its CC1 pad (A5, x 138.75; CC2 = B5 at x 135.75 crosses the data pair
    # on B.Cu).  Not further south: x 140-145.5 / y 113.5-116.5 is the RP pair's twist loop into the service switch U601
    # and its planned lanes (the first try, with the TUSB320LAI at (140.3, 115.0), left RP_DP/RP_DM unrouted).  The
    # clamp's and the TUSB320LAI's CC pins face west, towards the pads.
    'D1801': (140.55, 111.0, 0), 'U1803': (144.25, 110.65, 0),
    'C1805': (146.9, 109.75, 0), 'R1810': (146.9, 111.1, 0), 'R1809': (148.75, 110.95, 90),
    'D1802': (147.4, 110.45, 0, 'B'),                                 # the CC controller's supply Schottky, on B.Cu under its passives
    'Q1801': (128.85, 123.25, 90),                                    # the eFuse gate: south of the eFuse's EN divider, off the RP loop
    'C413': (133.8, 127.35, 180),                                    # TLV73311 input 1 uF: beside its +3V3 pins (the auto
    #                                                                  pass anchored it to the buck instead, 45 mm away)
    # the RP2354B's bulk caps keep their rev-8 spots: with the per-pin 100 nF caps gone to B.Cu, the auto pass moved the
    # 10 uF to (141.45,147.55) - straight into H0_MS's corridor, and that pair then squeezed itself ("lines only
    # 0.075 mm apart ... P via (139.60,147.35) / N track (139.15,147.65)")
    'C512': (137.45, 123.9, 90), 'C516': (163.05, 135.45, 270),
    # MX key (hot-swap socket on the bottom) with its RGB LED on the bottom, under the switch's LED window
    'SW1501': (KEY[0], KEY[1], 0), 'D1501': (KEY[0], KEY[1] + 5.08, 0, 'B'),
    'U1501': (134.0, 141.4, 0),                                      # LED data buffer west of the key's corner, west of
    'C1502': (131.1, 140.4, 90), 'C1503': (131.1, 142.45, 90),       # the RP2354B's fan-out; its and the key LED's caps
    # status LEDs on the front edge, all six on the bottom since 0.19.0, left to right: PC1, KB, MS, A1, A2 (each under
    # its port), PC2.  PC1 / PC2 sit just inboard of the front mounting holes: the case's corner posts keep only their
    # outboard arm towards the front wall there (case/gen_case.py), so the LEDs and their windows are clear of them
    'D1502': (107.0, LED_Y, 0, 'B'), 'D1507': (213.0, LED_Y, 0, 'B'),
    'C1504': (107.45, LED_Y - 1.8, 0, 'B'), 'C1509': (213.45, LED_Y - 1.8, 0, 'B'),
    'H1501': (104.0, 104.0, 0), 'H1502': (216.0, 104.0, 0), 'H1503': (104.0, 170.0, 0), 'H1504': (216.0, 170.0, 0),
}
for j, pb, hb in (('J101', 1, 8), ('J301', 3, 7), ('J201', 2, 9)):
    for key, (dx, y, rot) in IN_MACRO.items():
        PLACEMENT[key.format(p=pb, h=hb)] = (REAR_X[j] + dx, y, rot)
for p in ('KB', 'MS', 'A2'):
    for key, (dx, y, rot) in CONN_PARTS.items():
        PLACEMENT[key.format(b=PORT_BLOCK[p])] = (PORT_C[p] + dx, y, rot)
    for key, (dx, y, rot) in COLUMN_PARTS.items():
        PLACEMENT[key.format(b=PORT_BLOCK[p])] = (PORT_C[p] + COLUMN_DX[p] + dx, y, rot)
PLACEMENT.update(A1_PARTS)
# The Keyboard port's bulk cannot sit in the gap west of it: mounting hole H1503 is there (100.5-107.5 x 166.5-173.5).
# It goes north-west of the connector instead, behind the hole, west of the switch's EN pull-down.
PLACEMENT['C1203'] = (107.9, 160.5, 90)
for k, p in enumerate(('KB', 'MS', 'A1', 'A2')):
    PLACEMENT[f'D{1503 + k}'] = (PORT_C[p], LED_Y, 0, 'B')          # port status LED, under its port (bottom side)
    PLACEMENT[f'C{1505 + k}'] = (PORT_C[p] + 0.45, LED_Y - 1.8, 0, 'B')   # its 100 nF, at its +5V pad (mirrored)
# rev 8: the service switch (U601, PLACEMENT above) sits exactly where the hub macro puts its NR0 strap resistor, so
# Hub-0's copy of R{h}05 is overridden here, after the macro has written it (an entry in the literal above would be
# overwritten by the loop).  Only Hub-0 is affected - it is the one hub with a switch beside it.  The new spot is south
# of the switch, still on pin 28's side and with the NR0 pad the nearer one (check_aux), and clear of the two pairs that
# leave the switch's north side and of the RP2354B's pair thread down to R503/R504.
PLACEMENT['R705'] = (153.0, 124.5, 180)
# rev 9: Hub-0's strap pull-downs are placed in *pin* order, each on its own pin's side.  The auto-placer wrote them
# west to east as R704, R702, R703 while the pins run west to east as 25 (CFG1), 24 (CFG0), 22 (NR1), so H0_CFG1's and
# H0_CFG0's tracks had to cross in the 2 mm strip north of the hub - and that crossing is where H0_CFG1 lost its way out
# (rev-9 board: four rip-up rounds, then unrouted; routing the straps before HUB0_RST instead walled in HUB0_RST,
# H0_CFG0 and AT1_NRST).  With the order reversed the three corridors nest: pin 25 -> R703 (164.3), pin 24 -> R702
# (165.5), pin 22 -> R704 (166.7).  All three are 10k pull-downs, so only the x-order changes; each stays vertical with
# its pad 1 toward the hub (check_aux).
for _ref, _x in (('R703', 164.3), ('R702', 165.5), ('R704', 166.7)):
    PLACEMENT[_ref] = (_x, 115.8, 90)
# The service ESD (U301, written by the IN_MACRO loop above) used to move 1.0 mm SOUTH of the macro spot, and C711
# above it moves 1.6 mm north.  Both are for the two pairs that meet on the ESD, which need the crossover zones their
# two ends force (see tools/route.py pair_links - the ESD is straight-through and both of its pairs change which side
# D+ is on):
#  - the connector's pair takes the zone *north* of the ESD's escape (its own A end, the connector's 0.5 mm-pitch
#    fan-out, has no room), so that 1.6 mm + approach has to clear the connector's courtyard (south edge 108.97).
#    rev 6 measured "no pair path ... (0,164,1200)", y 108.2 at the macro spot, and moved the ESD 1.0 mm south (zone
#    at y 110.4); in rev 9 the zone sits at 109.9 and the first height that fails is 2.0 mm north of here (y 112.5).
#  - the switch's pair takes its zone at the *switch* end instead, which leaves only ~0.4 mm of headroom under Hub-0's
#    north pad row (118.61) for the pair's own escape: 1.0 mm south puts that escape at y 117.5, so the pair's edge is
#    0.9 mm clear.
# C711 (Hub-0's XO load cap) moves north because the MHL pair now leaves the switch's west side and its escape at
# (153.4,119.0) is 1.3 mm from C711's courtyard - the pair has to turn south there, and with C711 in place the turn
# folded its own lines (measured "lines only -0.325 mm apart at (153.97,118.67)").
# rev 9: 1.5 mm of that 1.0 mm goes back north.  The strip between U301's south pad edge and Hub-0's north pad row is
# the only way out for Hub-0's north-row pins, its reset line, VBUS_PC1 and the PWR port's VBUS; at the 1.0 mm spot it
# is 2.495 mm (pad edge to pad edge, 1.53 mm courtyard to courtyard) and three nets plus the SVC pair's convergence
# have to share it, which left Hub-0's pin 25 without a fan-out via (its 1 mm funnel beside the pair was HUB0_RST's way
# out too) and VBUS_PWR unable to reach U301.5 through the pair's exit stubs at all.  1.5 mm north (y 113.0) makes the
# strip 4.495 mm (3.53 mm courtyard to courtyard, measured: south pad edge 114.44 mm, Hub-0's north pad edge 118.935).
# 1.5 mm is the measured maximum, not a preference: the connector's pair needs its crossover zone in the 1.6 mm plus
# approach *below the connector's courtyard* (south edge 108.97) - its A end has no room of its own - and that zone
# shrinks 1:1 with this move.  Pairs-only measurements at rev 9: y 113.0 (1.5 mm) routes both SVC links (J301->U301 38
# cells, skew 0.59 mm; U601->U301 380 cells, skew 0.61 mm), y 112.5 (2.0 mm) fails the connector's link ("lines only
# -0.099 mm apart" at its A end), y 112.0 (2.5 mm) fails it with "no pair path" at all.  Rotating the ESD 180 degrees
# (pads 1/3 swapped) does not help: the connector's A6/A7 and B6/B7 pads are one net each on 0.5 mm pitch, so the pair
# still has to join both and the zone is still needed ("lines only -0.150 mm apart").
# The trap at U301.5 is pad-level (pads 4 and 6 0.35 mm either side, the SVC pair's stubs converging south of it), so
# the wider strip does not remove it: PAD_ESCAPE_INWARD in route.py still gives VBUS_PWR its way out of the slot.
# U301 itself now takes the macro spot (0.0, 113.0, 270) like the other two input ESDs - no override needed.
PLACEMENT['C711'] = (151.6, 117.0, 90)
# Hub-0's port 4 is the Aux 1 port since 0.19.0: no port-4 pull-ups any more (R707/R708 up to 0.18.0).
# The SVC_SEL pull-up follows the switch: it is on the net the RP2354B drives into U601.2, and with the switch at
# (144.5,114) the auto-placed spot left its served pad *further* from that pin than its GND pad (check_aux: "pad on that
# net 8.32 mm, other pad 7.32 mm").  It must not sit in the common port's escape ray either - pin 2 is on the switch's
# east side but the port faces south, and at (144.7,117.2) this resistor blocked the whole RP_DP pair ("no pair path
# from (0,454,908) to (0,344,800)").  West of the ray, pad 1 (SVC_SEL, 10k to +3V3) north.
PLACEMENT['R510'] = (140.0, 120.5, 270)
# +4.5 mm east with the switch: C601 (100 nF, +3V3 -> GND) and R601 (100k, SVC_SEL1 -> GND), still beside the switch,
# rot 180 / rot 0 respectively so their far pads face the switch's common port side
PLACEMENT['C601'] = (143.6, 117.5, 180)
PLACEMENT['R601'] = (146.35, 117.5, 0)
# Two parts of the RP2354B's decoupling ring move clear of the pairs that have to pass them.  C510 (auto-placed,
# 143.25-145.16 x 121.44-122.45) sat across the corridor the RP_DP pair needs on its way from the 27R resistors
# (145.4,122.7) round the chip to the service switch's west-facing common port escape at (136.8,114.0), and C710 (Hub-0's
# XI load cap, from the macro) pinched the same corridor from the east.  C510 moves 1.2 mm south, C710 2 mm north; each
# stays beside what it decouples (C510 on the RP2354B's north side, C710 on Hub-0's XI/XO row, still near its crystal).
PLACEMENT['C510'] = (142.5, 123.6, 180)
PLACEMENT['C710'] = (147.15, 120.5, 180)

# ── Bluetooth module (block 16; fitted on the BT variant only) ─────────────────────────────────────────────────────────
# ESP32-MINI-1 (0.19.0; 0.16.0-0.18.0 had the ESP32-C3-MINI-1 at (208.5, 156.0)) on the top side near the south-east
# corner, its antenna end on the east edge (Espressif's placement guide: antenna at the board edge, no copper under it
# on any layer).  The only board edge with room: the north edge has the three USB-C ports, the west edge and the band
# north of here carry the hub lanes, the south edge the USB-A ports.  The module is 2.4 mm longer than the C3, so its
# centre moved 1.2 mm west and its pad end sits at x 200.5 (courtyard 200.25): the Aux 2 port's column is 3 mm west of
# its pins for it (COLUMN_DX).  Its ground pads join the F.Cu GND pour instead of taking a via each (route.py
# POUR_PADS).
# Rotated 270: antenna east; pads 1-13 along the north side (3V3 at x 210.5, EN 206.5), pads 14-27 along the west side
# (IO0 at y 156.4, IO4 157.2), pads 28-40 along the south side (RXD0 at x 208.1, TXD0 208.9), the ground row 41-54
# along the antenna end.  Its passives sit north of it, where the C3's were (the 3V3 and EN pads are in the same
# places to 0.4 mm), east of x 203.4; IO0's pull-up and the log pad underneath it.  The antenna end is at x 219.5,
# 0.5 mm inside the board edge.
ESP_AT = (207.3, 156.0)
_ex, _ey = ESP_AT
PLACEMENT.update({
    'U1601': (_ex, _ey, 270),
    'C1602': (_ex + 3.65, _ey - 7.75, 180),       # 100 nF at the 3V3 pad
    'C1601': (_ex + 3.65, _ey - 9.6, 180),        # 22 uF on the 3V3 pad's line
    'R1601': (_ex - 0.9, _ey - 7.75, 180),        # EN pull-up and EN delay cap, at the EN pad
    'C1603': (_ex - 0.9, _ey - 9.25, 180),
    'R1603': (_ex - 3.3, _ey - 8.5, 90),          # GPIO9 (ESP_RST) to EN, beside the EN RC
    # IO0's pull-up (on ESP_RXD) and the IO4 log pad go on the bottom, under the module's west pads: the module's
    # north-west corner is where Hub-2's Mouse and Aux 2 lanes come down to the routers (tools/route.py LANES)
    'R1602': (_ex - 4.8, _ey + 0.4, 90, 'B'),     # ESP_RXD / IO0 pull-up (boot from flash), under IO0 (pad 21)
    'TP1601': (_ex - 4.7, _ey + 3.5, 0, 'B'),     # the module's spare IO4 (its log, for bring-up), from below
})
# Antenna keep-out, a board-level rule area on every copper layer (route.py honours it, and the zone filler
# leaves every plane out of it - GND on F.Cu, In1.Cu and B.Cu, +3V3 on In2.Cu): no track, via or zone fill from the
# antenna's start (6.6 mm beyond the pad centre: the ground pad row along the antenna end reaches 6.45, datasheet
# figure 14) to the board edge, and 15 mm beyond the module's sides along the edge (Espressif's clearance) -
# northwards, and southwards as far as H1504's courtyard (y 166.5; the hole is bare, a pad there is allowed).
# Relative to ESP_AT: (x0, y0, x1, y1).
ANT_KEEPOUT = (6.6, -6.6 - 15.0, 220.0 - ESP_AT[0], 166.4 - ESP_AT[1])

# no auto-placed parts here: the key, the planned USB pair corridors (see tools/route.py) and their via sites
KEEP_FREE = [
    (KEY[0] - KEY_CLEAR, KEY[1] - KEY_CLEAR, KEY[0] + KEY_CLEAR, KEY[1] + KEY_CLEAR),
    (100.5, 126.0, 105.0, 154.3),  # Hub-1 lanes down the west edge ...
    (100.5, 150.2, 110.0, 154.3),  # ... into the band (layer changes) and the keyboard router
    (111.0, 149.9, 138.8, 151.3),  # Hub-2 keyboard lane: over to the keyboard router ...
    (137.4, 143.3, 138.8, 151.3),  # ... down from the band above the key
    (138.8, 143.3, 148.75, 146.4), # Hub-2 keyboard / mouse lanes above the key, west part
    (146.3, 143.3, 147.6, 152.2),  # Hub-2 mouse lane down to the mouse router
    (171.25, 143.3, 183.3, 151.3), # Hub-2 lanes: jog east of the key, band to the hub column
    (183.3, 145.0, 209.6, 151.3),  # Hub-2 lanes and AT32 #2 link along the band
    (204.6, 126.0, 209.6, 151.3),  # Hub-2 lanes straight down from the hub
    (AT1_X - 5.3, 126.4, AT1_X + 3.0, 127.6),                 # Hub-1 -> AT32 #1 ...
    (AT1_X + 1.5, 126.4, AT1_X + 3.0, AT1_Y - 3.1),           # ... down into its OTGHS pins
    (160 + AT_X - 2.8, AT2_Y + 3.9, 160 + AT_X - 1.2, 146.1), # Hub-2 -> AT32 #2, up into its OTGHS pins
    (142.5, 125.6, 155.0, 127.6),  # Hub-0's ports face the RP2354B: their lines fan out in this gap
    # the Bluetooth module and its south and west sides, and its antenna keep-out (from ESP_AT: a box at a fixed place
    # pushed Hub-2's C907 off its spot, and the hub macro's twins C707 / C807 with it - C807 then sat on CC2_PC1's
    # 0.15.0 via, and CC1/CC2_PC1 went unrouted in three runs)
    (ESP_AT[0] - 7.4, ESP_AT[1] - 7.0, 220.0, ESP_AT[1] + 10.2),
    (ESP_AT[0] + 6.3, ESP_AT[1] - 21.8, 220.0, 166.5),
    (142.8, 112.3, 146.2, 115.7),  # the service switch U601 (rev 8): Hub-0's decoupling ring must place clear of it (0.20.0: 4.5 mm east)
]
for _x in REAR_X.values():                    # per input macro
    KEEP_FREE += [(_x - 12.5, 126.0, _x + 3.3, 129.6),   # hub ports leaving the hub
                  (_x - 4.7, 115.0, _x + 1.5, 122.0),    # ESD -> hub upstream
                  (_x - 1.7, 108.4, _x + 1.7, 112.2)]    # connector -> ESD (D+/D- straight down)
for _p, _c in PORT_C.items():                 # per output macro: the connector -> ESD pair behind the connector
    _xc = _c + COLUMN_DX.get(_p, 0.5)
    KEEP_FREE += [(min(_xc, _c) - 1.8, 162.4, max(_xc, _c) + 1.8, USB_A_Y - 2.0)]
# escape rings: no auto-placed part within this distance of a fine-pitch IC's courtyard, so every pin can
# leave (or drop to B.Cu through a via) before it meets the decoupling capacitors.  It must cover the router's
# staggered via fan-out (tools/route.py FANOUT_IC: 3.2 mm beyond the pin tips for the hubs, 3.5-4.6 mm for the
# AT32s and the RP2354B), otherwise a capacitor lands in the fan-out and the chip's nets are left trapped
ESCAPE_RING = {'U501': 4.8, 'U701': 3.8, 'U801': 3.8, 'U901': 3.8, 'U1001': 4.3, 'U1101': 4.3,
               'U1202': 1.3, 'U1302': 1.3, 'U1402': 1.3, 'U601': 1.3}   # the four USB switches (rev 8)
# wider gaps between the parts placed around these ICs / connectors (room for the tracks between them); the
# input macros' first copy (J101, U101, U801) sets the gap for all three
SPREAD = {'U501': 0.9, 'U1001': 0.5, 'U1101': 0.5, 'J101': 0.5, 'U101': 0.5, 'U801': 0.5,
          'U601': 0.5, 'U401': 0.5, 'U402': 0.5, 'U403': 0.5}
HORIZONTAL_FIRST = {'U501'}           # its parts spread sideways (the RP2354B has little room above and below)
# ── per-pin decoupling caps on the bottom side (rev 9, 2026-10-26) ────────────────────────────────────────────────────
# A dense IC's per-pin decoupling cap goes on B.Cu, *under the body* next to the pin it serves, so its loop is the pin's
# via plus the planes instead of a long trace; where the underside at that pin is taken (the exposed pad's via cluster, a
# cap already there, the body edge) it goes just outside the pin instead.
# Measured before this: the RP2354B's 11 x 100 nF sat 6.10-9.90 mm from their pins, the AT32s' 6.1-11.6 mm, the hubs'
# 5.1-8.1 mm - against 1.17-3.19 mm in Raspberry Pi's own minimal RP2350 design (datasheets/rp2350-minimal-kicad), whose
# guide asks for "a 100 nF capacitor per power pin ... placed close to the power pins".
# The chips whose per-pin caps are re-placed on B.Cu outside their fan-out ring and tied to the pin's own via.  The
# hubs and the four USB switches find no spot in this pass: their surroundings are the USB pairs' own corridors, and a
# cap put outside them lands in one - measured, Hub-1's C806 at (117.00,126.65) sat 1.03 mm from H1_OT's waypoint
# (117.75, 125.95) and the pair could not change layer there.  The switches keep their ring caps; the hubs get theirs
# radially under each VDD33 pin in the HUB_PIN_CAPS pass at the end of placement (rev 11).
PIN_CAP_CHIPS = ('U501', 'U1001', 'U1101', 'U701', 'U801', 'U901', 'U601', 'U1202', 'U1302', 'U1402',
                 'U401', 'U402')                          # the two power muxes: their input caps go at the pin too
# half-size of the exposed-pad via cluster (route.py EP_PADS: 3x3 over size-0.9 mm) plus the cap's courtyard margin
EP_KEEPOUT = {'U501': 1.55, 'U701': 2.0, 'U801': 2.0, 'U901': 2.0}
PIN_CAP_UNDER = (1.5, 1.7, 1.9, 2.1, 2.3, 2.5, 2.7)      # fallback centre distance inside the pin, only used if the
#                                                          geometry below cannot be measured
VIA_GAP = 0.6 + 2 * 0.15 + 0.2   # mm of bare laminate needed between the chip's pad and the cap's pad: the cap's via
#                                  (0.6) plus the board clearance on both sides (2 x 0.15) plus 0.2 so the router really
#                                  puts the via in there instead of looking for a cheaper site elsewhere
PIN_CAP_OUT = (1.05, 1.25, 1.45, 1.7, 2.0, 2.4, 2.9)     # ... and outside it
# "Just outside the pin" is off: on the hubs it lands in the pairs' own exit corridors.  Measured: C806 (Hub-1's +3V3
# pin cap) went to (117.00, 126.65), 1.03 mm from the waypoint (117.75, 125.95) of H1_OT's lane, and that pair then failed
# with "(117.75,125.95) blocked by ['#-9', 'H1_OT_DM']" - the cap's pad is a via keepout on every layer.  A cap that does
# not fit under the body now falls back to the old ring placement, which is proven routable.
PIN_CAP_OUT_OK = False
# ... and the hubs, which neither of those fits, get theirs radially under each VDD33 pin in a pass of their own at the
# end of placement (see main(); rev 11).  HUB_TIE_OUT: the tie via's centre past the pin tip (copper clearance 0.15 +
# via radius 0.3 - the spot the hubs' +3V3 fan-out via took anyway); HUB_TIE_GAP: bare laminate between that via and
# the cap's +3V3 pad, which keeps the pad 0.4 mm from the via centre, past legal_via()'s 0.35 mm pad keep-out
HUB_PIN_CAPS = ('U701', 'U801', 'U901')
HUB_TIE_OUT, HUB_TIE_GAP = 0.45, 0.1
# ... except two pins of Hub-0, whose caps keep their ring spots: Hub-1's Other pair crosses under Hub-0's south pin
# row on B.Cu (y 124.95) and steps north just west of the hub (route.py LANES[(1, 'OT')]).  With them under the hub the
# first full run failed that pair ("leg 7 -> (158.0, 123.6) on B.Cu | blocked by ['+3V3', 'H0_RBIAS']": C701 lay on
# the crossing, C706's tie via on the step, and the west fan-out moved H0_RBIAS's via into the only way round).  Hub-0
# is the full-speed hub; Hub-1 and Hub-2, the 480 Mb/s ones, keep all six.
HUB_PIN_CAPS_SKIP = {('U701', '5'), ('U701', '36')}
# parts that must sit on the side of the pin they serve, so they are placed before the decoupling caps of that IC
# (which otherwise fill the ring and push them to the far side of the chip)
PIN_FIRST = {'R507', 'R508',                       # AT32 BOOT0 pull-downs
             'R1001',                              # AT32 #1's ROLE strap, same crowded west/south ring
             'R806', 'C812',                       # Hub-1 reset pull-up and cap (the twins follow their spots)
             'R104', 'R105'}                       # VBUS -> VDET divider legs, beside the hub's VBUS_DET pin
# Hub-1 lane layer changes (via pairs)
KEEP_FREE_CIRCLES = [(PORT_C[_p] + COLUMN_DX[_p] - 3.5, 153.75, 1.2) for _p in ('KB', 'MS', 'A2')]   # MHL escapes

# auto-placement: anchor overrides (part -> footprint ref whose pins it should sit next to)
ANCHOR_REF = {}
# (the six side LEDs' 100 nF are hand-placed with their LEDs on the bottom, PLACEMENT)
ANCHOR_REF.update({'C411': 'L401', 'C412': 'L401'})                    # 3.3 V buck output caps (refs shift when block 4's
#                                                                        schematic gains a part: these were C407/C408)
ANCHOR_REF.update({'R511': 'J301', 'R512': 'J301'})                    # CC series resistors: at the connector
ANCHOR_REF.update({'R507': 'U1001', 'R508': 'U1101'})                   # BOOT0 pull-downs: at their AT32
ANCHOR_REF.update({'R1807': 'U1801', 'R1808': 'U1801'})                 # LINK_TX / LINK_RX pull-ups: at the THVD1406
ANCHOR_REF.update({'R407': 'U402', 'R411': 'U402'})                    # U402's CP2 / OV2 taps on VBUS_PCS: at U402's pins,
#                                                                        not down at U401's OUT (the same net) 11 mm away

FAB_REF_PREFIX = ('',)              # every reference on the fab layer, not silk: the board is dense, JLC needs none

# project DRC rules (written next to the board): the reverse-mount key LED's land pattern puts its pads 0.25-0.35 mm
# from its own body cut-out, inside the board's 0.5 mm edge clearance but above JLC's 0.2 mm for routed edges
DRC_RULES = """(version 1)
(rule "Key LED pads at its own cut-out"
  (condition "A.Parent == 'D1501'")
  (constraint edge_clearance (min 0.2mm)))
"""

# Physical stack-up: JLC's JLC04161H-3313 (1.6 mm, 1 oz outer / 0.5 oz inner; layer data from JLC's template, prepreg
# Er from its capabilities page).  The USB pairs' 0.15 / 0.15 mm solve to 89.5 ohm on it (analysis.md section 10);
# order it by name (jlcpcb.md).  The mask thickness is the solve's nominal; the core's Er is KiCad's FR4 default -
# no impedance on this board depends on it.
STACKUP_NAME = 'JLC04161H-3313'
TITLE_NAME = 'OpenDynKVM'
TITLE_COMMENT = 'Stack-up JLC04161H-3313, impedance controlled (USB pairs 90 ohm differential), ENIG'
STACKUP = [   # (layer, type, thickness mm, dielectric Er)
    ('F.SilkS', 'Top Silk Screen', None, None),
    ('F.Paste', 'Top Solder Paste', None, None),
    ('F.Mask', 'Top Solder Mask', 0.0127, None),
    ('F.Cu', 'copper', 0.035, None),
    ('dielectric 1', 'prepreg', 0.0994, 4.1),    # 3313 x 1
    ('In1.Cu', 'copper', 0.0152, None),          # GND
    ('dielectric 2', 'core', 1.265, 4.5),
    ('In2.Cu', 'copper', 0.0152, None),          # +3V3
    ('dielectric 3', 'prepreg', 0.0994, 4.1),    # 3313 x 1
    ('B.Cu', 'copper', 0.035, None),
    ('B.Mask', 'Bottom Solder Mask', 0.0127, None),
    ('B.Paste', 'Bottom Solder Paste', None, None),
    ('B.SilkS', 'Bottom Silk Screen', None, None),
]

SILK_TEXT = [
    ('PC1', (115.0, 110.2), 0), ('PWR / SERVICE', (171.0, 101.2), 0), ('PC2', (197.0, 106.0), 0), ('LINK', (137.5, 110.1), 0),
    ('KEYBOARD', (PORT_C['KB'] + 4.5, 163.45), 0), ('MOUSE', (PORT_C['MS'] + 4.5, 163.45), 0),
    ('AUX 1', (PORT_C['A1'] + 4.5, 163.45), 0), ('AUX 2', (PORT_C['A2'] + 4.5, 163.45), 0),
]

# The board's version, printed on it (DEVELOPMENT.md "Versions"): a new major version is a different board, a minor version a
# revision of this one.  It is the version of the design being worked on: once a board is ordered, its commit is
# tagged hw-vX.Y.Z and this moves on to the next one.  kvm_proto::HARDWARE_VERSION, what the firmware reports, is the
# newest board that was ordered (0.12.0 while 0.18.0 is designed).  0.13.0 and 0.14.0 were designed and never ordered:
# 0.14.0 replaced 0.13.0 (errata.md E1), and 0.15.0 is 0.14.0's netlist routed from scratch.  0.16.0 adds the Bluetooth
# module (block 16, design.md 16), fitted or not.  0.17.0 fixes what the first 0.12.0 board showed: SVC_SEL's pull-up
# (errata.md E2) and the side LEDs' direction (E3).  0.18.0 gives the RP2354B a reset line to the module's EN (GPIO9
# through R1605), routed by a seeded run from 0.17.0.  0.19.0 has four front ports (Aux 1, the new one, on Hub-0's port 4
# without a router), the ESP32-MINI-1 instead of the ESP32-C3-MINI-1 (Bluetooth Classic), the rear extension
# connector (JST SH, Qwiic pinout) and all six status LEDs on the bottom; routed from scratch.
HW_VERSION = '0.20.0'

# The logos (2026-11-08: reworked for 0.16.0, whose Bluetooth module took the badge's corner).  Before, one badge
# bottom right (2026-11-03): the OpenDynKVM logo over the open source hardware logo and the version.  The board has no
# other part-free 15 x 19 mm spot on top, so they are apart now: the OpenDynKVM logo behind the OTHER port, beside the
# module (x 184.5-199.2, y 150-162 is free of parts, and 0.15.0's copper had one signal via there, VBUS_OT's); the OSHW
# logo with the version at the rear, between the PC1 port and BOOTSEL (only ground stitching vias there in 0.15.0).
# West of the key was the first try: it took the vias of the lines around the keyboard and mouse switches.
# Each keeps vias out of its print with a rule area on every copper layer (route.py honours it).  Absolute positions;
# a keep-out is (x0, y0, x1, y1).
# 0.19.0: the OpenDynKVM logo moved from behind the OTHER port (now Aux 2's column) to the patch east of the key,
# above the AUX 1 port (placed by the user in pcbnew, 2026-11-25); the OSHW logo moved east of BOOTSEL (the extension
# connector took its place).
# 0.20.0: the OSHW logo moved to the far corner of the board (placed by the user in pcbnew, 2026-11-27); the LINK
# connector now sits where it was.
LOGOS = [('LOGO1', 'CustomFootprints:OpenDynKVM_Logo_14mm_SilkScreen', (182.0, 149.0), (174.3, 142.6, 189.7, 155.4)),
         ('LOGO2', 'Symbol:OSHW-Logo2_7.3x6mm_SilkScreen', (210.0, 137.5), (206.35, 134.40, 213.65, 143.10))]
VERSION_AT = (146.2, 101.55)   # 2026-12-02: from (143.4, 109.3), where the LINK's CC parts (U1803, D1801) sit now; between
#                               J1801 and SW501 at the rear edge, clear of every pad and silkscreen item
KEEP_FREE += [box for _, _, _, box in LOGOS]      # no auto-placed part on a logo's print
# The +5V rail lane (route.py RAIL_LANES['+5V'], the trunk from C415 to the Aux 1 / Aux 2 switches): route.py lays it only
# if no pad is in its way, and without it +5V took a long detour (0.20.0 run 2: through the LINK eFuse, twice in
# parallel, and two nets unrouted).  The auto-placer did not know it; these boxes keep auto-placed parts (either side)
# off its vias and its F.Cu / B.Cu runs down to the x 174.1 column (clearance 0.7 mm from the track centre lines).
KEEP_FREE += [(180.65, 112.0, 182.55, 115.65),                  # F.Cu down x 181.65 and the first via pair
              (179.15, 115.4, 180.85, 117.1),                   # B.Cu diagonal
              (177.75, 116.75, 179.55, 118.55),                 # the second via pair
              *[(_cx - 0.75, _cy - 0.75, _cx + 0.75, _cy + 0.75)   # F.Cu diagonal down to (174.1, 122.15)
                for _cx, _cy in ((177.95, 118.3), (176.95, 119.3), (175.95, 120.3), (174.95, 121.3))],
              (173.4, 121.4, 174.8, 131.7)]                     # F.Cu down x 174.1, its via pair to In2.Cu

def build_pcb():
    return dict(MODELS_3D=MODELS_3D, X0=X0, Y0=Y0, W=W, H=H, EDGE_MIN=EDGE_MIN, GAP=GAP,
              USB_C_Y=USB_C_Y, USB_A_Y=USB_A_Y, REAR_X=REAR_X, PORT_C=PORT_C, PORT_BLOCK=PORT_BLOCK,
              PORT_X=PORT_X, LED_Y=LED_Y, KEY=KEY, KEY_CLEAR=KEY_CLEAR,
              IN_MACRO=IN_MACRO, COLUMN_DX=COLUMN_DX, CONN_PARTS=CONN_PARTS, COLUMN_PARTS=COLUMN_PARTS,
              A1_PARTS=A1_PARTS, MACRO_TWINS=MACRO_TWINS, AT_X=AT_X, AT1_X=AT1_X, AT1_Y=AT1_Y,
              AT2_Y=AT2_Y, RP_X=RP_X, RP_Y=RP_Y, PLACEMENT=PLACEMENT,
              ESP_AT=ESP_AT, ANT_KEEPOUT=ANT_KEEPOUT, KEEP_FREE=KEEP_FREE,
              PIN_CAP_CHIPS=PIN_CAP_CHIPS, PIN_CAP_UNDER=PIN_CAP_UNDER,
              VIA_GAP=VIA_GAP, PIN_CAP_OUT=PIN_CAP_OUT, PIN_CAP_OUT_OK=PIN_CAP_OUT_OK,
              HUB_PIN_CAPS=HUB_PIN_CAPS, HUB_TIE_OUT=HUB_TIE_OUT, HUB_TIE_GAP=HUB_TIE_GAP,
              HUB_PIN_CAPS_SKIP=HUB_PIN_CAPS_SKIP, PIN_FIRST=PIN_FIRST,
              KEEP_FREE_CIRCLES=KEEP_FREE_CIRCLES, ESCAPE_RING=ESCAPE_RING, SPREAD=SPREAD,
              HORIZONTAL_FIRST=HORIZONTAL_FIRST, EP_KEEPOUT=EP_KEEPOUT, ANCHOR_REF=ANCHOR_REF,
              FAB_REF_PREFIX=FAB_REF_PREFIX, DRC_RULES=DRC_RULES,
              X1=X1, Y1=Y1, SCH=os.path.join(HERE, 'kvm.kicad_sch'),
              PCB=os.path.join(HERE, 'kvm.kicad_pcb'),
              FPLIBS={'CustomFootprints': os.path.join(HERE, 'CustomFootprints.pretty')},
              STACKUP_NAME=STACKUP_NAME, STACKUP=STACKUP, SILK_TEXT=SILK_TEXT,
              HW_VERSION=HW_VERSION, LOGOS=LOGOS, VERSION_AT=VERSION_AT,
              TITLE_NAME=TITLE_NAME, TITLE_COMMENT=TITLE_COMMENT)
