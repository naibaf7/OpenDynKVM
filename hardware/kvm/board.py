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
    """Polymer aluminium bulk in a 6.3 x 7.7 mm can (Extended).  220 uF 10 V, 28 mOhm (checked 2026-10-21).  150 uF 16 V (Honor Elec, checked 2026-11-30): the four front ports - USB 2.0's 120 uF per port even at
    -20 %, and a third less inrush than 220 uF through the TPS2553's fixed soft start (0.20.0, see block 13-15)."""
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


# ══ 1-4. Rear USB-C: PC1/PC2 (full ports) + PC3/PC4 (middle ports) ══════════════
def pc_port(n):
    """PC1/PC2 (one macro, used twice): the full ports (hub + AT32 OTGHS1), sink-only.  Rd 5.1k on both CC, the CC
    clamp and the ESD, 2:1 VBUS_DET for the hub's VBUS_DET and the AT32's ADC, and the SMF5.0A at the connector."""
    block(n)
    p = f'PC{n}'
    usb_c(f'VBUS_{p}', f'CC1_{p}', f'CC2_{p}', f'{p}_DP', f'{p}_DM')
    R('5.1k', f'CC1_{p}', 'GND')                    # Rd: sink
    R('5.1k', f'CC2_{p}', 'GND')
    cc_tvs(f'CC1_{p}', f'CC2_{p}')
    usblc6(f'{p}_DM', f'{p}_DP', f'VBUS_{p}')
    C('1uF', f'VBUS_{p}')
    R('100k', f'VBUS_{p}', f'VDET_{p}')              # 2:1 -> hub VBUS_DET and AT32 ADC
    R('100k', f'VDET_{p}', 'GND')
    vbus_tvs(f'VBUS_{p}')


def middle_port(n, addr_net, sink_gpio):
    """PC3/PC4 (one macro, used twice): the middle ports - one macro for the two identical ports, mirroring the
    left/right symmetry of the board.

    The LINK block (0.20.0, block 18) reworked for the four-port layout (scratch/4USB.md section 3.2):
    - a DRP CC controller (TUSB320LAI, I2C mode: ADDR wired, PORT floating = DRP): the RP2354B reads the advertised
      current over I2C and forces the CC role (Try.SNK at boot, the role swap at discovery, the sink gate), and the
      port is a normal DRP between those commands.
    - an ID-gated eFuse (TPS259472A, back-to-back FETs): sources 0.71 A from +5V only while the port is attached as a
      SOURCE (its ID low) - a box; a PC attached as a sink never gets 5 V out of this port.
    - the AO3401A OV-off P-FET + 10k: pulls this port's mux OV pin over VREF while the port sources, so the TPS2121
      never takes this port's own output back (the boxes' trick, section 3.2).
    - the sink gate (BAT54WS + 10k from the AT32's sink GPIO, section 3.2): firmware forbids this port as a power
      input; released or low = no effect, so a PC on a middle port can always power an unpowered KVM.
    - the BAT54WS TUSB320 VDD from +5V (keeps ID high enough to turn the P-FET off), the 22k/5.1k OV divider and the
      1 uF at the TPS2121 input.
    """
    block(n)
    p = f'PC{n}'
    usb_c(f'VBUS_{p}', f'CC1_{p}', f'CC2_{p}', f'{p}_DP', f'{p}_DM')
    vbus_tvs(f'VBUS_{p}')
    cc_tvs(f'CC1_{p}', f'CC2_{p}')
    usblc6(f'{p}_DM', f'{p}_DP', f'VBUS_{p}')
    C('1uF', f'VBUS_{p}')                             # input cap at the mux pin (rev 9)
    # the TUSB320LAI's VBUS_DET series resistor (855-920k), from the eFuse output (VBUS_PCn)
    R('910k', f'VBUS_{p}', f'VBUS_DET_{p}')
    # CC controller: I2C mode (ADDR wired), PORT floating (DRP).  INT_N and SDA/SCL go to the RP2354B.
    # the CC controller: I2C mode (ADDR wired), PORT floating = DRP.  I2C0 is a shared bus (SDA/SCL), and the INT_N
    # lines wired-OR (open drain).  ADDR is wired high on PC3 and low on PC4 - separate I2C addresses.
    part('U', 'KVM:TUSB320LAI', 'TUSB320LAI', 'CustomFootprints:Texas_RWB0012A_X2QFN-12-1.6x1.6mm_P0.4mm',
         {'1': f'CC1_{p}', '2': f'CC2_{p}', '3': None, '4': f'VBUS_DET_{p}', '5': addr_net, '6': 'TC_INT_N',
          '7': 'I2C0_SDA', '8': 'I2C0_SCL', '9': f'ID_{p}', '10': 'GND', '11': 'GND', '12': f'CC_VDD_{p}'},
         lcsc='C132554', mpn='TUSB320LAIRWBR')
    C('100nF', f'CC_VDD_{p}')                          # its VDD
    R('100k', f'ID_{p}', f'CC_VDD_{p}')                # ID released (unattached) = FET on = eFuse off
    # its supply: +5V through a BAT54WS (about 0.2 V at its ~0.1 mA) - the TUSB320LAI's recommended VDD is 2.7-5.0 V
    # (6 V absolute) and +5V runs 5.0-5.25 V; PORT floating and the ID pull-up sit on the same rail
    part('D', 'Device:D_Schottky', 'BAT54WS', 'Diode_SMD:D_SOD-323', {'1': f'CC_VDD_{p}', '2': '+5V'},
         lcsc='C124205', mpn='BAT54WS-7-F')
    # the eFuse: +5V -> VBUS_PCn, 0.71 A (4.7 kOhm ILM), 0.2 V/ms soft start, EN gated by ID (low ID = sourcing =
    # eFuse on).  500 ns fast trip, auto-retry, OVCSEL open = its 5.7 V output clamp.
    part('U', 'KVM:TPS259472ARPW', 'TPS259472A', 'CustomFootprints:TI_RPW0010A_VQFN-HR-10_2x2mm_P0.45mm',
         {'5': '+5V', '6': f'VBUS_{p}', '1': f'EN_{p}', '2': None, '3': None, '4': None, '7': f'DVDT_{p}', '8': 'GND',
          '9': f'ILM_{p}', '10': None}, lcsc='C3662789', mpn='TPS259472ARPWR')
    C('1uF', '+5V')                                   # the eFuse's input cap
    # The port's VBUS cap: 10 uF, no bulk (2026-12-08).  VBUS_PCn is a sink input as well: a PC plugging in charges
    # whatever sits here with nothing in between - USB allows a sink 10 uF at attach (USB 2.0 7.2.4.1, Type-C
    # cSnkBulk), and the 220 uF the LINK port had (it never sank power) took 1.1 mC from a live USB-A port and held
    # VBUS for seconds after a detach (TUSB320 VBUS_THR 2.95-3.8 V, vSafe0V).  Sourcing to a box, the reservoir is
    # +5V's 220 uF behind the eFuse (28 mOhm), and the box has its own 11 uF at the port and 220 uF behind its mux.
    # With the two 1 uF at the connector and the mux pin: 12 uF nominal, about 6 uF at 5 V (X5R DC bias).
    C('10uF', f'VBUS_{p}')
    R('22k', '+5V', f'EN_{p}')                        # EN/UVLO divider: 1.2 V x 32/10 = 3.84 V rising
    R('10k', f'EN_{p}', 'GND')
    R('4.7k', f'ILM_{p}', 'GND')                      # 0.71 A limit
    C('10nF', f'DVDT_{p}')                            # 0.2 V/ms soft start
    part('Q', 'Transistor_FET:2N7002', '2N7002', SOT23, {'1': f'ID_{p}', '2': 'GND', '3': f'EN_{p}'},
         lcsc='C8545', mpn='2N7002')                  # ID low = FET off = eFuse on
    # the OV-off P-FET + 10k: pulls this port's OV node over VREF while the port sources
    part('Q', 'Transistor_FET:AO3401A', 'AO3401A', 'Package_TO_SOT_SMD:SOT-23',
         {'1': f'ID_{p}', '2': '+5V', '3': f'OV_OFF_{p}'}, lcsc='C15127', mpn='AO3401A')
    R('10k', f'OV_OFF_{p}', f'OV_{p}')
    # the sink gate: BAT54WS from the AT32's sink GPIO through 10k into the same OV node.  Anode (pin 2) on the GPIO,
    # cathode (pin 1) towards the 10k: GPIO high = 3.0 V through 10k lifts OV to ~1.5 V (> VREF); GPIO low or released
    # = the diode blocks and the 22k/5.1k divider alone sets the cut-off.  (Turned round, as first drawn, it never
    # lifted OV, and a low GPIO pulled OV down: the port's cut-off rose from 5.6 V to ~7.5 V.)
    part('D', 'Device:D_Schottky', 'BAT54WS', 'Diode_SMD:D_SOD-323', {'1': f'SINK_ON_{p}', '2': sink_gpio},
         lcsc='C124205', mpn='BAT54WS-7-F')
    R('10k', f'SINK_ON_{p}', f'OV_{p}')
    # the OV divider on the TPS2121 input, and the 1 uF at the pin
    R('22k', f'VBUS_{p}', f'OV_{p}')
    R('5.1k', f'OV_{p}', 'GND')
    return p


for n in (1, 2):
    pc_port(n)
# PC3 (left): ADDR high = I2C address 0x67; PC4 (right): ADDR low = 0x47.  ADDR is a tri-level pin read against the
# chip's own VDD (CC_VDD, ~4.8 V): high needs VDD - 0.3 V, mid is 0.28-0.56 x VDD, so +3V3 is in neither band and could
# read as NC = GPIO mode, where SDA/SCL turn into open-drain outputs on the shared I2C0.  The datasheet: "ADDR pin
# should be pulled up to VDD".  SINK_OFF is AT32's PB5 (pin 41) - free today (scratch/4USB.md section 3.7).
middle_port(3, 'CC_VDD_PC3', 'SINK_OFF_PC3')
middle_port(4, 'GND', 'SINK_OFF_PC4')
# S_PC (block 4, behind PC4's ESD): the second TS3USB221.  Common pins are PC4's pair after the ESD; 1D (S low) is the
# SVC link to S_RP; 2D (S high) is AT32 #2's OTGFS1 (PA12/PA11).  10k pull-down on PC4_SEL (GPIO1): low = recovery -
# the RP2354B's ROM bootloader on PC4.  OE to GND: always on.
part('U', 'KVM:TS3USB221', 'TS3USB221', 'Package_SON:Texas_DRC0010J',
     {'10': '+3V3', '9': 'PC4_SEL', '6': 'GND', '5': 'GND',
      '8': 'PC4_DP', '7': 'PC4_DM',                     # common: PC4's pair, after its ESD
      '1': 'SVC_DP', '2': 'SVC_DM',                    # 1D (S low): the SVC link to S_RP
      '3': 'AT2_FS_DP', '4': 'AT2_FS_DM'},              # 2D (S high): AT32 #2's OTGFS1
     lcsc='C324071', mpn='TS3USB221DRCR')
R('10k', 'PC4_SEL', 'GND')                              # low = recovery: S_PC and S_RP both default to 1D (PC4 <- RP2354B)
C('100nF', '+3V3')                                      # S_PC's VCC (pin 10) bypass, as S_RP's

# ══ 5. Power path: three TPS2121 in cascade, 3.3 V / 1.1 V rails ════════════════
block(5)
# Three TPS2121 in cascade (scratch/4USB.md section 3.5): the left pair takes PC1/PC3, the right pair PC2/PC4, and the
# middle takes the two halves.  Every port goes through two stages, so a port's sink gate or its OV-off FET only
# removes the port from its half mux, never the board's only source (the middle mux's other input still feeds the
# rail).  All three sit in XCOMP mode (IN1 while > 0.853 x IN2), OV 22k/5.1k on every input, ILM 47k (2.4 A) on the
# middle mux only.  The middle mux takes 5V_L/5V_R as inputs, so its OV dividers sit on those rails.
def tps2121(ref, in1, in2, out, pr1_top, cp2_net, ov1, ov2, ilm, ss, st, ref_pref, cp2_pref=False):
    """One TPS2121RUX: IN1 (pin 7), IN2 (pin 2), OUT (pins 1/8), PR1/CP2 (pins 6/3), OV1/OV2 (pins 5/4), ST (9), ILM (10),
    SS (11), GND (12).  XCOMP: PR1 selected while PR1 > CP2, IN1 as the priority input."""
    part('U', 'KVM:TPS2121RUX', 'TPS2121', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
         {'7': in1, '2': in2, '1': out, '8': out, '6': pr1_top, '3': cp2_net, '5': ov1, '4': ov2,
          '9': st, '10': ilm, '11': ss, '12': 'GND'}, lcsc='C485916', mpn='TPS2121RUXR')
    return ref

C('1uF', 'VBUS_PC1')                                  # U_L IN1 input cap, at its pin (rev 9)
R('22k', 'VBUS_PC1', 'OV_PC1')
R('5.1k', 'OV_PC1', 'GND')
C('1uF', 'VBUS_PC3')                                  # U_L IN2 input cap
C('1uF', 'VBUS_PC2')                                  # U_R IN1 input cap
R('22k', 'VBUS_PC2', 'OV_PC2')
R('5.1k', 'OV_PC2', 'GND')
C('1uF', 'VBUS_PC4')                                  # U_R IN2 input cap
# left mux U_L: PC1 (priority, PR1) over PC3 (CP2) -> 5V_L
tps2121('U_L', 'VBUS_PC1', 'VBUS_PC3', '5V_L', 'L_PR1', 'L_CP2', 'OV_PC1', 'OV_PC3', 'L_ILM', 'L_SS', None, 'U_L')
R('22k', 'VBUS_PC1', 'L_PR1')                          # PR1 = VBUS_PC1 x 10/32 (XCOMP priority while PR1 > CP2)
R('10k', 'L_PR1', 'GND')
R('33k', 'VBUS_PC3', 'L_CP2')                          # CP2 = VBUS_PC3 x 12/45: >= VREF (fast switchover) from 4.12 V
R('12k', 'L_CP2', 'GND')
# right mux U_R: PC2 (priority, PR1) over PC4 (CP2) -> 5V_R
tps2121('U_R', 'VBUS_PC2', 'VBUS_PC4', '5V_R', 'R_PR1', 'R_CP2', 'OV_PC2', 'OV_PC4', 'R_ILM', 'R_SS', None, 'U_R')
R('22k', 'VBUS_PC2', 'R_PR1')                          # PR1 = VBUS_PC2 x 10/32
R('10k', 'R_PR1', 'GND')
R('33k', 'VBUS_PC4', 'R_CP2')                          # CP2 = VBUS_PC4 x 12/45: >= VREF from 4.12 V
R('12k', 'R_CP2', 'GND')
C('1uF', '5V_L')                                       # U_M IN1 input cap, at its pin
C('1uF', '5V_R')                                       # U_M IN2 input cap
# middle mux U_M: 5V_L (priority) over 5V_R -> +5V
tps2121('U_M', '5V_L', '5V_R', '+5V', 'M_PR1', 'M_CP2', 'OV_5VL', 'OV_5VR', 'M_ILM', 'M_SS', 'ST_M', 'U_M')
R('22k', '5V_L', 'M_PR1')                              # PR1 = 5V_L x 10/32
R('10k', 'M_PR1', 'GND')
R('33k', '5V_R', 'M_CP2')                              # CP2 = 5V_R x 12/45: >= VREF (fast switchover) from 4.12 V
R('12k', 'M_CP2', 'GND')
C('1uF', '5V_L')                                       # U_L's OUT bypass, at its pins (datasheet 11: IN1/IN2/OUT each)
# the preference GPIO rides into each mux's CP2 node through 1k, three-state (high = IN2, low = IN1, released = automatic)
R('1k', 'PMUX_L', 'L_CP2')
R('1k', 'PMUX_R', 'R_CP2')
R('1k', 'PMUX_M', 'M_CP2')
C('1uF', '+5V')
C('22uF', '+5V')
C('22uF', '+5V')
C('100nF', '+5V')
R('47k', 'M_ILM', 'GND')                               # 65.2 / 47^0.861 = 2.4 A limit (middle mux only)
C('100nF', 'M_SS')                                     # ~0.8 V/ms: gentle inrush from a PC port
R('47k', 'L_ILM', 'GND')                               # the half muxes: same 2.4 A values
C('100nF', 'L_SS')
R('47k', 'R_ILM', 'GND')
C('100nF', 'R_SS')
R('22k', '5V_L', 'OV_5VL')                             # OV cut-off on the half-rails, behind the port OV pins
R('5.1k', 'OV_5VL', 'GND')
R('22k', '5V_R', 'OV_5VR')
R('5.1k', 'OV_5VR', 'GND')
# the +5V bulk: hold-up through the switchover, and the buffer that each front port's inrush is drawn from
CP('+5V')
C('10uF', '+5V')
part('U', 'Regulator_Switching:TLV62569DBV', 'TLV62569', SOT235,
     {'4': '+5V', '1': '+5V', '2': 'GND', '3': 'SW_3V3', '5': 'FB_3V3'}, lcsc='C141836', mpn='TLV62569DBVR')
part('L', 'Device:L', '2.2uH', 'Inductor_SMD:L_Sunlord_SWPA3015S', {'1': 'SW_3V3', '2': '+3V3'},
     lcsc='C43389', mpn='SWPA3015S2R2MT')
R('100k', '+3V3', 'FB_3V3')                           # 0.6 V * (1 + 100k/22k) = 3.33 V
R('22k', 'FB_3V3', 'GND')
C('22uF', '+3V3')
C('22uF', '+3V3')
part('U', 'Regulator_Linear:TLV73311PDBV', 'TLV73311', SOT235,
     {'1': '+3V3', '3': '+3V3', '2': 'GND', '4': None, '5': '+1V1'}, lcsc='C2865431', mpn='TLV73311PDBVR')
C('1uF', '+3V3')
C('1uF', '+1V1')
C('1uF', '5V_R')                                       # U_R's OUT bypass (5V_L has U_L's above); last in the block,
#                                                        so the block's other references stay put

# ══ 6. RP2354B: host, switching logic ══════════════════════════════════════════
block(6)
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
    # user interface and the two switches: GPIO0 = SVC_SEL (S_RP SEL, low = recovery, §3.4), GPIO1 = PC4_SEL
    # (S_PC SEL, low = recovery).  Both are pulled down 10k (E2's pull-up is gone); 10k wins against the RP2350's
    # own 36-113 kOhm pad pull-down, so the recovery path is unconditional at reset.
    15: 'LED_DATA', 11: 'KEY', 0: 'SVC_SEL', 1: 'PC4_SEL',
    # I2C0 to both TUSB320LAI (3V3 pull-ups): the CC role, the advertised current and the runtime role swap of §3.3.
    # UART1 is gone (the LINK and its GPIO36/4/5 conflict are gone with it); GPIO36 stays UART1 TX for the SWD tag.
    4: 'I2C0_SDA', 5: 'I2C0_SCL',
    # both TUSB320 INT_N lines, wired-OR (open drain): one pin for the RP2354B to wake from CC events
    7: 'TC_INT_N',
    40: 'VSNS_5V',                                     # ADC: +5V x 47/147 - the sag warning measures the rail, not one port
    41: 'PMUX_M',                                     # middle mux CP2 preference (three-state)
    42: 'ST_M',                                       # spare ADC, used as the middle mux's ST (active low)
    36: 'DBG_TX',                                    # UART1 TX -> spare pin of the SWD pads
    # PMUX_L / PMUX_R: the half muxes' CP2 preference (three-state), 3V3 pads, pulled down at reset like everything else
    30: 'PMUX_L', 31: 'PMUX_R',
    # Bluetooth LE coprocessor (0.16.0, block 17): UART0 on GPIO28/29 (UART0 TX/RX in the RP2350's function table)
    28: 'ESP_RXD', 29: 'ESP_TXD',
    9: 'ESP_RST',
    8: 'A1_EN', 10: 'A1_FLT',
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
# the sag warning ADC (GPIO40): +5V x 47/147, 1.68 V at 5.25 V, 1.87 V at the 5.85 V OV cut-off
R('100k', '+5V', 'VSNS_5V')
R('47k', 'VSNS_5V', 'GND')
# the TUSB320LAI I2C: 3V3 pull-ups (the I2C pins accept 1.65-3.6 V while VDD is 5 V), and the wired-OR int line
R('4.7k', 'I2C0_SDA', '+3V3')
R('4.7k', 'I2C0_SCL', '+3V3')
R('4.7k', 'TC_INT_N', '+3V3')
R('10k', 'ST_M', '+3V3')                                        # U_M's ST (open drain): the datasheet's 6-20 kOhm pull-up

# ══ 7. Service switch (S_RP): RP2354B USB -> Hub-0 (S high) or PC4 (recovery, S low) ════
block(7)
# Two TS3USB221 in cascade (scratch/4USB.md section 3.4): S_PC (block 4, behind PC4) and S_RP (this block).  S_RP's
# common pins are the RP2354B's USB, its 1D the SVC link to S_PC, its 2D Hub-0's upstream.  10k pull-down on the S
# pin (GPIO0, SVC_SEL): low = recovery - the RP2354B's ROM bootloader lands on PC4, with nothing to win against (E2's
# pull-up is gone).  OE to GND: the switch is always on.
part('U', 'KVM:TS3USB221', 'TS3USB221', 'Package_SON:Texas_DRC0010J',
     {'10': '+3V3', '9': 'SVC_SEL', '6': 'GND', '5': 'GND',
      '8': 'RP_DP', '7': 'RP_DM',                     # common: the RP2354B, behind its 27R series resistors
      '1': 'SVC_DP', '2': 'SVC_DM',                   # 1D (S low): the SVC link to S_PC
      '3': 'H0_UP_DP', '4': 'H0_UP_DM'},              # 2D (S high): Hub-0's upstream
     lcsc='C324071', mpn='TS3USB221DRCR')
R('10k', 'SVC_SEL', 'GND')                            # low = recovery (E2's pull-up is gone; the RP2350's pad pull-down agrees)
C('100nF', '+3V3')


# ══ 8-10. Hubs: Hub-0 (KVM host side, runs at FS, front USB-A ports), Hub-1 (PC1), Hub-2 (PC2) ════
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


block(8)
# Port 4 is the Aux 1 front port since 0.19.0 (block 18): straight to its USB-A through the port's ESD, no switch - the
# PC hubs have no fifth port for a passthrough.  Up to 0.18.0 it was unused, D+/D- strapped high (R707/R708).
hub(0, ('H0_UP_DP', 'H0_UP_DM'),
    [('H0_KB_DP', 'H0_KB_DM'), ('H0_MS_DP', 'H0_MS_DM'), ('H0_A2_DP', 'H0_A2_DM'), ('A1_DP', 'A1_DM')],
    'HUB0_VBUS', 'HUB0_RST', False)
# Hub ports follow where the lanes leave each hub on the board (all hubs sit identically under their USB-C,
# ports facing south).  AT32 #1 sits right of Hub-1 -> port 4 (east end); AT32 #2 sits left of Hub-2 -> port 1
# (west end, non-removable).  The strap can only mark port 1; the flag only affects the hub descriptor.
for n, at_port in ((1, 4), (2, 1)):
    block(8 + n)
    fronts = [(f'H{n}_{p}_DP', f'H{n}_{p}_DM') for p in ('KB', 'MS', 'A2')]
    at = (f'H{n}_AT_DP', f'H{n}_AT_DM')
    hub(n, (f'PC{n}_DP', f'PC{n}_DM'), fronts + [at] if at_port == 4 else [at] + fronts,
        f'VDET_PC{n}', f'HUB{n}_RST', at_port == 1)

# ══ 11-12. AT32F405 #1 / #2: the HS devices each PC sees ═══════════════════════
for n in (1, 2):
    block(11 + n - 1)
    # OTGFS1: PA11/PA12 (pins 32/33), D- / D+ to a middle port (scratch/4USB.md section 3.7): AT32 #1 drives PC3
    # directly (no switch), AT32 #2 PC4 through S_PC's 2D.
    # SINK_OFF: PB5 (pin 41), the port's sink gate - the AT32 drives the middle port's sink gate (section 3.2).
    fs_dm = f'PC{n + 2}_DM' if n == 1 else 'AT2_FS_DM'
    fs_dp = f'PC{n + 2}_DP' if n == 1 else 'AT2_FS_DP'
    at = {str(p): None for p in range(1, 49)}
    at.update({'1': '+3V3', '28': '+3V3', '48': '+3V3', '9': '+3V3', '8': 'GND', '23': 'GND', '47': 'GND',
               '5': f'AT{n}_XI', '6': f'AT{n}_XO', '7': f'AT{n}_NRST', '44': f'AT{n}_BOOT0',
               '25': f'AT{n}_RREF', '26': f'H{n}_AT_DM', '27': f'H{n}_AT_DP',
               '14': f'AT{n}_CS', '15': f'AT{n}_SCK', '16': f'AT{n}_MISO', '17': f'AT{n}_MOSI',
               '22': f'AT{n}_IRQ', '19': f'HUB{n}_RST',
               '10': f'VDET_PC{n}', '11': f'AT{n}_CC1', '18': f'AT{n}_CC2',
               '34': f'AT{n}_SWDIO', '37': f'AT{n}_SWCLK', '2': f'AT{n}_ROLE',
               '32': fs_dm, '33': fs_dp, '41': f'SINK_OFF_PC{n + 2}'})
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

# ══ 13-15. Front ports: USB-A, ESD, 1:3 router, current-limited VBUS ═══════════
# Aux 2 (block 15, nets A2_*) was the Other port (OT_*) up to 0.18.0; the new port without a router is Aux 1 (block 18).
for k, (p, label) in enumerate([('KB', 'Keyboard'), ('MS', 'Mouse'), ('A2', 'Aux 2')]):
    block(13 + k)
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

# ══ 16. MX key, status LEDs ═══════════════════════════════════════════════════
block(16)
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

# ══ 17. Bluetooth coprocessor: ESP32-MINI-1 (0.19.0, fitted on the BT variant only) ══════════════════════════════════
block(17)
fit('BT')
# Bluetooth Classic and LE keyboards, mice and pads, and Bluetooth LE hosts (design.md 16).  0.16.0-0.18.0 had an
# ESP32-C3-MINI-1 here (LE only); the original ESP32 is the one chip that also does Classic (the 5-series pad), and the
# same firmware runs it as on the HUZZAH32 stand-in (firmware/esp32).  The RP2354B talks to it over UART0 (ESP_RXD = the
# RP's TX into the module's RXD0 = IO3, ESP_TXD = its TXD0 = IO1 back, the ROM bootloader's pins too) and reprograms it
# with the image the host software streams (software.md 4.13).
# Strapping (datasheet section 4): IO0 low at reset = UART download, high (its own pull-up) = boot from flash; IO2 must be
# low or floating for the download (internal pull-down: left open); MTDI (IO12) low = 3.3 V flash (internal pull-down:
# left open); MTDO (IO15) and IO5 keep their pull-ups (the ROM logs on TXD0, which the RP2354B reads past).
# IO0 is on ESP_RXD, as the ESP32-C3's IO9 was (software.md 4.13): the line idles high (the UART's idle level, and R1702
# before the RP2354B drives it), so the module boots its firmware; the RP2354B holds it low (a UART break) across a reset
# on EN to get the ROM bootloader.  After reset IO0 is only an input the firmware never drives.
# EN: Espressif's RC (datasheet figure 10, R1 / C3: 10 k / 1 uF) for power-on, and the RP2354B's GPIO9 (ESP_RST) through
# 1 k: driven low, EN sits at 0.3 V, and the pin's current stays at 3.3 mA while it empties the 1 uF (1 ms).
# The RP2354B's pads come out of reset with a pull-down, 36-113 k at 3.3 V (RP2350 datasheet, pad table), which the
# firmware turns off at the start of main.  Until then (its boot ROM, BOOTSEL, a debugger holding it in reset) EN sits at
# 2.60-2.98 V against the 10 k + 1 k, and IO0 at 2.93-3.17 V against R1702 (5.1 k with the chip's own ~45 k pull-up),
# both above the ESP32's high level (0.75 x VDD = 2.48 V).  Without R1702, IO0 would sit near 1.5 V while the RP2354B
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

# ══ 18. Front port: Aux 1 (0.19.0) - USB-A, ESD, current-limited VBUS, on Hub-0's port 4 ═══════════════════════════════
block(18)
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
CP('VBUS_A1', uf=150)                                 # >= 120 uF per port (USB 2.0 7.2.4.1): see block 13-15

FLAGS = ['GND', '+3V3', 'RP_VREG', 'VBUS_PC1', 'VBUS_PC2', 'CC_VDD_PC3', 'CC_VDD_PC4']

BLOCK_TITLES = {
    1: '1. PC1 USB-C (upstream to Hub-1, sink-only)', 2: '2. PC2 USB-C (upstream to Hub-2, sink-only)',
    3: '3. PC3 USB-C (middle port - DRP, eFuse, OV-off FET, sink gate)',
    4: '4. PC4 USB-C (middle port - DRP, eFuse, OV-off FET, sink gate)',
    5: '5. Power path (3 x TPS2121 cascade), 3.3 V buck, 1.1 V LDO',
    6: '6. RP2354B: USB host + switching logic (core 1.1 V from external LDO, VREG disabled)',
    7: '7. Service switch S_RP: RP2354B USB -> PC4 via S_PC (S low, default = recovery) / Hub-0 (S high)',
    8: '8. Hub-0 (KVM host side, FS)', 9: '9. Hub-1 (PC1)', 10: '10. Hub-2 (PC2)',
    11: '11. AT32F405 #1 (HS device to PC1)', 12: '12. AT32F405 #2 (HS device to PC2)',
    13: '13. Front port: Keyboard', 14: '14. Front port: Mouse', 15: '15. Front port: Aux 2',
    16: '16. MX key + under-key LED (hand-assembled), status LEDs, mounting holes',
    17: '17. Bluetooth coprocessor ESP32-MINI-1 (fitted on the BT variant only, Fit = BT)',
    18: '18. Front port: Aux 1 (Hub-0 port 4, normalized / mirrored only)',
}
# block -> (column x, top y) on the A0 sheet; blocks flow downward within a column
LAYOUT = {1: (20, 30), 2: (20, 150), 3: (20, 290), 4: (20, 430),
          5: (250, 30), 6: (250, 300),
          7: (480, 30), 8: (480, 190), 9: (480, 350), 10: (480, 510),
          11: (710, 30), 12: (710, 250),
          13: (940, 30), 14: (940, 190), 15: (940, 350), 16: (710, 470), 17: (250, 545),
          18: (940, 510)}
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
REAR_X = {'J101': 115.0, 'J301': 145.0, 'J401': 175.0, 'J201': 205.0}  # USB-C centres, 30 mm pitch (4USB.md section 2.1)
# USB-A centres: four ports at a 26 mm pitch, symmetric about the board's centre line, so each outer port's courtyard
# is 12.37 mm from its side edge.  Aux 1 (block 18, no router) sits between Mouse and Aux 2 (block 15).  0.12.0 had
# three ports at a 35 mm pitch (125 / 160 / 195), each macro's parts west of its connector; four did not fit that way.
PORT_C = {'KB': 121.0, 'MS': 147.0, 'A1': 173.0, 'A2': 199.0}
PORT_BLOCK = {'KB': 13, 'MS': 14, 'A2': 15, 'A1': 18}
PORT_X = {p: c - 3.5 for p, c in PORT_C.items()}           # USB-A pin 1 (VBUS); D-/D+ at +2.5/+4.5
# Side LEDs at 0 degrees: the lens (the footprint's +Y side, away from its pads) faces the front edge, 0.5 mm from it
# (0.12.0 had them at 180 degrees, pads at the edge, shining into the board: errata E3).  All six are on the bottom:
# the four port LEDs centred under their USB-A, the two PC LEDs inboard of the front mounting holes (flipped
# left-right, so the lens still faces the front edge).
LED_Y = Y1 - 0.5 - 1.36

KEY = (160.0, 153.5)                # MX key, centred left-right, behind the gap between the Mouse and Aux 1 ports
KEY_CLEAR = 11.25                   # no parts within the 18 mm keycap + 2.25 mm

# Floor plan, rows from the rear edge:
#  1. the rear strip: four USB-C (PC1, PC3, PC4, PC2); the input macros (IN_MACRO: USB-C, ESD, USB2514B, ports
#     south, upstream + crystal west) under PC1 (Hub-1) and PC2 (Hub-2), the middle-port macros under PC3 / PC4 and the
#     power path between them (the 0.21.0 floor plan below)
#  2. AT32F405 #1 | RP2354B | AT32F405 #2, mirrored about the centre line: each AT32's SPI side faces the RP
#     (AT32 #2 is AT32 #1 turned 180 degrees, so its OTGHS faces south); the RP's crystal sits beside it
#  3. the MX key, centred, with Hub-0 east of it
#  4. four output macros (OUT_MACRO, all hand-placed): USB-A at the front edge; behind it a column with the ESD right
#     behind the D-/D+ pins and the 1:3 router north of it, the VBUS switch and its resistors west of the ESD; the
#     220 uF bulk in the gap west of the connector; the port LED on the bottom under the connector
#  The auto-placed passives of the first input macro are copied into the others (MACRO_TWINS).  Then the rest: power
#  path and the service switches (S_RP, S_PC), the LED buffer by the key.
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
    # crystal load caps right at the crystal: XI under pad 1 (bottom left; until 2026-12-08 west of it, on Hub-1's side
    # in the 5 V band at the board's west edge, where its GND via stood on the band), XO above pad 3 (top right)
    'C{h}10': (-10.6, 124.5, 270), 'C{h}11': (-8.4, 118.6, 90),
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
# The Aux 1 port (block 18) has no router: its ESD sits 0.5 mm east of its pins (the key's clearance ends at x 171.25)
# and its switch, turned 180 degrees so that OUT faces the ESD, east of it.  Its 220 uF is in the gap west of it like
# the others' (centred under the key's south edge, outside the lid's key cut-out).
A1_PARTS = {
    'J1801': (PORT_C['A1'] - 3.5, USB_A_Y, 0),
    'C1802': (PORT_C['A1'] - 13.0, USB_A_Y + 2.7, 90),
    'U1801': (PORT_C['A1'] + 0.5, 160.3, 90),        # ESD
    'U1802': (178.8, 159.45, 180),                   # VBUS switch: OUT / ILIM / FAULT west, IN / GND / EN east,
    #                                                  1.46 mm off the ESD
    # FAULT pull-up and EN pull-down east of the switch (EN is its north-east pin): over it, where 0.20.0 had them, they
    # sat in the band Hub-0's Mouse and Aux 1 lanes take to the key (0.21.0, tools/route.py H0_LANES)
    'R1802': (182.3, 160.75, 90),                     # FAULT pull-up
    'R1803': (182.3, 158.55, 90),                     # EN pull-down
    'R1801': (177.65, 162.3, 0),                     # ILIM, below the switch's west end
    'C1801': (179.95, 162.3, 0),                     # 1 uF input cap, below IN (pin 1, south-east)
}
MACRO_TWINS = {1: [(2, 90.0)], 9: [(10, 90.0)]}  # PC1 -> PC2 (+90); Hub-1 -> Hub-2 (+90).  Hub-0 is placed on its own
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
    'U1101': (AT1_X, AT1_Y, 90), 'Y1101': (AT1_X - 0.5, AT1_Y + 8.8, 0),   # crystals clear of
    'J1101': (AT1_X - 7.65, AT1_Y, 90), 'R1102': (AT1_X + 4.45, AT1_Y - 6.2, 0),
    'U1201': (160 + AT_X, AT2_Y, 270), 'Y1201': (160 + AT_X + 0.5, AT2_Y - 8.8, 0),  # the via fan-out
    'R1201': (160 + AT_X + 8.3, AT2_Y - 8.6, 90),    # ROLE strap: where AT32 #1's lands, turned with the chip
    # NRST cap and pull-up beside each AT32's NRST pin, off its SPI side (on that side they sit in the SPI bus)
    'C1109': (AT1_X + 8.6, AT1_Y + 8.55, 0), 'R1103': (AT1_X + 8.6, AT1_Y + 10.2, 180),
    # (AT32 #2's: 0.21.0 moved them 3.5 mm east, off S_PC's east side, where the SVC pair turns into its pins, and their
    # plane pads east, away from the two B.Cu lanes down x 185.4 / 187.0 - tools/route.py LANES (1, 'A2'), AT2_FS)
    'C1209': (160 + AT_X - 5.5, AT2_Y - 9.6, 0), 'R1203': (160 + AT_X - 5.0, AT2_Y - 11.4, 180),
    # AT32 crystal load caps beside their crystal's pads: XI left of pad 1 (bottom left), XO right of pad 3 (top
    # right; both crystals sit unturned)
    'C1107': (AT1_X - 4.3, AT1_Y + 8.8 + 0.85, 180), 'C1108': (AT1_X - 0.5 + 3.35, AT1_Y + 8.8 - 0.85, 0),
    'C1207': (160 + AT_X + 0.5 - 3.4, AT2_Y - 8.8 + 0.85, 180), 'C1208': (160 + AT_X + 0.5 + 3.35, AT2_Y - 8.8 - 0.85, 0),
    'J1201': (160 + AT_X + 8.0, AT2_Y, 90), 'R1202': (160 + AT_X - 4.45, AT2_Y + 6.2, 0),
    'U601': (RP_X, RP_Y, 0), 'Y601': (RP_X + 13.5, RP_Y + 5.5, 0),   # crystal east of the RP's XIN/XOUT pins (the
    # middle of its south side: below them the south fan-out, east of x 148.75 the keycap's clearance), clear of the
    # east fan-out; load caps at its pads (XIN at pad 1, XO beside pad 3).  The XOUT series R sits right below pin 31,
    # pad 1 (XOUT) north, as in Raspberry Pi's minimal design (R2 3 mm from XOUT): the long line to the crystal is the
    # 1 kOhm side, and the chip's output sees no track (rev 12; rev 11 had R602 at the crystal, 14 mm from the pin)
    'C617': (RP_X + 12.4, RP_Y + 8.4, 270), 'R602': (RP_X + 0.25, RP_Y + 7.05, 270), 'C618': (RP_X + 16.8, RP_Y + 4.65, 180),
    # SWD pads (SWCLK/SWDIO/RUN leave the south side eastwards) just beyond the crystal, so those lines end before
    # the Other-port lines (south-east corner pins) turn south past them; the 1.1 V LDO west of the RP2354B's north-west
    # corner, by its +1V1 pins
    'U505': (RP_X - 12.5, RP_Y - 6.0, 0),
    # the RP2354B's bulk caps keep their rev-8 spots: with the per-pin 100 nF caps gone to B.Cu, the auto pass moved the
    # 10 uF to (141.45,147.55) - straight into H0_MS's corridor, and that pair then squeezed itself ("lines only
    # 0.075 mm apart ... P via (139.60,147.35) / N track (139.15,147.65)")
    'C612': (137.45, 123.9, 90), 'C616': (163.05, 135.45, 270),
    # MX key (hot-swap socket on the bottom) with its RGB LED on the bottom, under the switch's LED window
    'SW1601': (KEY[0], KEY[1], 0), 'D1601': (KEY[0], KEY[1] + 5.08, 0, 'B'),
    'U1601': (134.0, 141.4, 0),                                      # LED data buffer west of the key's corner, west of
    'C1602': (131.1, 140.4, 90), 'C1603': (131.1, 142.45, 90),       # the RP2354B's fan-out; its and the key LED's caps
    # status LEDs on the front edge, all six on the bottom since 0.19.0, left to right: PC1, KB, MS, A1, A2 (each under
    # its port), PC2.  PC1 / PC2 sit just inboard of the front mounting holes: the case's corner posts keep only their
    # outboard arm towards the front wall there (case/gen_case.py), so the LEDs and their windows are clear of them
    'D1602': (107.0, LED_Y, 0, 'B'), 'D1607': (213.0, LED_Y, 0, 'B'),
    'C1604': (107.45, LED_Y - 1.8, 0, 'B'), 'C1609': (213.45, LED_Y - 1.8, 0, 'B'),
    'H1601': (104.0, 104.0, 0), 'H1602': (216.0, 104.0, 0), 'H1603': (104.0, 170.0, 0), 'H1604': (216.0, 170.0, 0),
}
for j, pb, hb in (('J101', 1, 9), ('J201', 2, 10)):
    for key, (dx, y, rot) in IN_MACRO.items():
        PLACEMENT[key.format(p=pb, h=hb)] = (REAR_X[j] + dx, y, rot)
# Middle ports (PC3/PC4, blocks 3/4): the connector and its ESD on the same rows as the PC1/PC2 input macros, no hub
MID_MACRO = {'J{p}01': (0.0, USB_C_Y, 180), 'U{p}01': (0.0, 113.0, 270)}
for j, pb in (('J301', 3), ('J401', 4)):
    for key, (dx, y, rot) in MID_MACRO.items():
        PLACEMENT[key.format(p=pb)] = (REAR_X[j] + dx, y, rot)
for p in ('KB', 'MS', 'A2'):
    for key, (dx, y, rot) in CONN_PARTS.items():
        PLACEMENT[key.format(b=PORT_BLOCK[p])] = (PORT_C[p] + dx, y, rot)
    for key, (dx, y, rot) in COLUMN_PARTS.items():
        PLACEMENT[key.format(b=PORT_BLOCK[p])] = (PORT_C[p] + COLUMN_DX[p] + dx, y, rot)
PLACEMENT.update(A1_PARTS)
# The Keyboard port's bulk cannot sit in the gap west of it: mounting hole H1603 is there (100.5-107.5 x 166.5-173.5).
# It goes north-west of the connector instead, behind the hole, west of the switch's EN pull-down.
PLACEMENT['C1303'] = (107.9, 160.5, 90)
for k, p in enumerate(('KB', 'MS', 'A1', 'A2')):
    PLACEMENT[f'D{1603 + k}'] = (PORT_C[p], LED_Y, 0, 'B')          # port status LED, under its port (bottom side)
    PLACEMENT[f'C{1605 + k}'] = (PORT_C[p] + 0.45, LED_Y - 1.8, 0, 'B')   # its 100 nF, at its +5V pad (mirrored)
# ── 0.21.0 floor plan (user, 2026-12-08) ──────────────────────────────────────────────────────────────────────────────
# The rear strip between the four USB-C ports (x 115 / 145 / 175 / 205; connector courtyards 9.6 mm wide, so 19.3 mm
# gaps) and the area behind it:
#  - gap 1 (PC1 | PC3): U_L, the PC1 / PC3 mux, in the shared mux macro (MUX_MACRO).
#  - gap 2 (PC3 | PC4): BOOTSEL and the +5V 220 uF bulk dead centre, one behind the other; west of them PC3's output
#    power macro (OUT_PWR_MACRO), east of them the 3.3 V buck.  Below the bulk, on 0.20.0's Hub-0 spot, U_M, the
#    common stage that joins 5V_L and 5V_R into +5V, in the same mux macro.
#  - gap 3 (PC4 | PC2): PC4's output power macro (PC3's, 30 mm east) and U_R, the PC2 / PC4 mux (U_L's, 60 mm east).
#  - each USB-C port keeps its own macro: PC1 / PC2 the input macro (IN_MACRO), PC3 / PC4 the middle-port macro
#    (MID_MACRO: connector, ESD, CC clamp, VBUS clamp and caps) plus the output power macro.
#  - Hub-0 on the patch east of the key (the OpenDynKVM logo's spot until 0.21.0), S_RP between it and the RP2354B's USB
#    (the SWD pads' old spot), S_PC east of PC4 on the way to AT32 #2's OTGFS1.
# A shared macro means the same parts at the same offsets: the two muxes' routing differs (U_L's inputs come from west
# (IN1 = PC1) and east (IN2 = PC3); U_R's come the other way round (IN1 = PC2 east, IN2 = PC4 west), so one of its
# inputs crosses the other on another layer - a top-side TPS2121 cannot be mirrored).
MID_MACRO.update({
    'D{p}02': (7.6, 109.85, 0),      # CC clamp east of the connector, CC1/CC2 pins west (as PC1's D101)
    'C{p}01': (3.15, 111.4, 270),    # 1 uF on VBUS beside the ESD, VBUS pad north towards the connector's VBUS pins
    'C{p}04': (3.3, 114.4, 270),     # the port's 10 uF (cSnkBulk: no more on a sink port), VBUS pad north
    'D{p}01': (-3.3, 112.4, 270),    # VBUS clamp west of the ESD, VBUS pad north
})
for j, pb in (('J301', 3), ('J401', 4)):
    for key, (dx, y, rot) in MID_MACRO.items():
        PLACEMENT[key.format(p=pb)] = (REAR_X[j] + dx, y, rot)
# The output power macro of a middle port (PC3 / PC4): what makes it a source.  East of its connector: the two FETs in
# the strip between the connector bodies (x c+5.4 ... c+11.2 - in gap 2 BOOTSEL bounds it), the TUSB320LAI under the
# CC clamp (CC pins west, facing the clamp), the eFuse under it turned so IN (+5V) faces east, towards the bulk, and
# OUT (VBUS) west, towards the port.
OUT_PWR_MACRO = {  # (dx from the USB-C centre, y, rotation)
    'Q{p}02': (8.3, 102.45, 180),    # AO3401A OV-off: gate (ID) and source (+5V) east, drain (OV_OFF) west
    'Q{p}01': (8.3, 106.3, 180),     # 2N7002 eFuse enable: gate (ID) and source (GND) east, drain (EN) west
    'U{p}02': (7.85, 113.4, 0),      # TUSB320LAI
    'R{p}01': (5.25, 114.6, 270),    # 910k VBUS -> VBUS_DET, VBUS pad north (at the 10 uF's)
    'C{p}02': (8.05, 115.8, 0),      # VDD 100 nF, under the VDD / VBUS_DET pins
    'D{p}03': (10.25, 113.9, 270),   # BAT54WS +5V -> VDD, VDD pad north
    'R{p}02': (10.35, 110.4, 270),   # 100k VDD -> ID, ID pad north
    'U{p}03': (7.6, 119.0, 180),     # TPS259472A: IN east, OUT west
    'C{p}03': (10.4, 118.4, 90),     # its 1 uF on IN
    'C{p}05': (5.25, 117.9, 270),    # dVdt 10 nF
    'R{p}05': (5.25, 120.1, 270),    # ILM 4.7k
    'R{p}03': (10.4, 120.6, 90),     # EN divider: 22k from +5V ...
    'R{p}04': (8.4, 121.9, 0),       # ... and 10k to GND
}
for j, pb in (('J301', 3), ('J401', 4)):
    for key, (dx, y, rot) in OUT_PWR_MACRO.items():
        PLACEMENT[key.format(p=pb)] = (REAR_X[j] + dx, y, rot)
# The mux macro (0.20.0's PC mux, U401 on the committed 0.20.0 board, turned 90 degrees): a TPS2121 at 90 degrees - IN1
# at its west end, IN2 at its east end, OUT leaving south at both ends; the taps PR1 / OV1 / OV2 / CP2 along its north
# edge (x -0.75 ... +0.75), ST / ILM / SS / GND along its south edge.  North of it one upright divider per tap at a
# 1.4 mm pitch: the input leg on F.Cu (input pad north, node pad south), the GND leg on B.Cu right under it (on B.Cu 90
# puts its node pad south too), so each node is one via and a short line to its pin.  ILM's resistor and SS's cap below
# the chip, ILM west of SS like their pins; the 1 uF input caps at the two ends, the output's 1 uF south-east.
#   role: (dx, dy, rotation[, 'B'])
MUX_MACRO = {
    'pr1': (-2.4, -3.7, 270), 'pr1_g': (-2.4, -3.7, 90, 'B'),
    'ov1': (-1.0, -3.7, 270), 'ov1_g': (-1.0, -3.7, 90, 'B'),
    'ov2': (0.4, -3.7, 270), 'ov2_g': (0.4, -3.7, 90, 'B'),
    'cp2': (1.8, -3.7, 270), 'cp2_g': (1.8, -3.7, 90, 'B'),
    'ilm': (0.1, 3.1, 270), 'ss': (1.45, 3.1, 270),
    'c_in1': (-2.85, -0.1, 270), 'c_in2': (2.75, -1.05, 0), 'c_out': (3.5, 1.25, 270),
    # a middle port's OV extras on the mux whose OV2 it feeds (U_L: PC3, U_R: PC4): the OV-off FET's 10k and the
    # sink gate (10k + BAT54WS from the AT32's GPIO), east of the array, their OV pads west towards OV2's node
    'ov_off': (3.45, -3.9, 180), 'sink_on': (3.45, -2.4, 180), 'sink_d': (5.6, -3.15, 90),
}
# U_L / U_R at y 108.4 (2026-12-08, the user: 3 mm south of 0.21.0's first spot, to clear the 5 V band on In2.Cu,
# y 100.85-102.35 - their tap dividers sat on it, and a foreign via may not stand within 0.5 mm of it: route.py BAND_CLR)
MUXES = {   # chip, centre, the part in each role
    'U501': ((131.0, 108.4), dict(pr1='R505', pr1_g='R506', ov1='R501', ov1_g='R502', ov2='R308', ov2_g='R309',
                                  cp2='R507', cp2_g='R508', ilm='R521', ss='C513', c_in1='C501', c_in2='C502',
                                  c_out='C507', ov_off='R306', sink_on='R307', sink_d='D304')),
    'U502': ((191.0, 108.4), dict(pr1='R509', pr1_g='R510', ov1='R503', ov1_g='R504', ov2='R408', ov2_g='R409',
                                  cp2='R511', cp2_g='R512', ilm='R522', ss='C514', c_in1='C503', c_in2='C504',
                                  c_out='C521', ov_off='R406', sink_on='R407', sink_d='D404')),
    'U503': ((160.0, 123.9), dict(pr1='R513', pr1_g='R514', ov1='R523', ov1_g='R524', ov2='R525', ov2_g='R526',
                                  cp2='R515', cp2_g='R516', ilm='R520', ss='C512', c_in1='C505', c_in2='C506',
                                  c_out='C508')),
}
for _u, ((_cx, _cy), _roles) in MUXES.items():
    PLACEMENT[_u] = (_cx, _cy, 90)
    for _role, _ref in _roles.items():
        _dx, _dy, *_rest = MUX_MACRO[_role]
        PLACEMENT[_ref] = (_cx + _dx, _cy + _dy, *_rest)
PLACEMENT.update({
    # BOOTSEL and the +5V bulk, dead centre between PC3 and PC4 (the lid's pinhole follows BOOTSEL: case/gen_case.py);
    # the bulk's + pad south, towards U_M's output
    'SW601': (160.0, 105.5, 0), 'C515': (160.0, 114.0, 90),
    # the 3.3 V buck east of them: VIN cap at VIN (pin 4, south-east), the inductor under SW (pin 3, south-west), its
    # output caps under the inductor; the feedback divider on B.Cu under the chip's FB side (pin 5, north-east)
    'U504': (166.4, 103.2, 0), 'C516': (168.75, 106.65, 270), 'C511': (168.75, 109.3, 270),
    'L501': (165.9, 107.0, 270), 'C517': (166.0, 110.3, 0), 'C518': (166.0, 112.6, 0),
    'R528': (166.4, 102.4, 0, 'B'), 'R527': (166.4, 103.9, 180, 'B'),
    # S_PC at 180 degrees east of PC4, where its pair turns towards AT32 #2: common port (pins 7/8) west towards PC4's
    # ESD, 2D (AT32 #2's OTGFS1, pins 3/4) north-east, 1D (the SVC link to S_RP, pins 1/2) south-east
    'U404': (182.0, 124.6, 180),
    # S_PC's SEL pull-down south-west of SEL (pin 9), SEL pad east: auto-placed it sat at (178.1, 125.1), its pad on the
    # PC4 pair's way into pins 8 / 7
    'R410': (178.6, 126.6, 180),
    # S_RP between the RP2354B's USB and Hub-0's upstream, on the SWD pads' old spot, at 180 degrees: common port (pins
    # 8/7) west, where the RP2354B's pair comes in; 2D (Hub-0 upstream, pins 3/4) and 1D (SVC, pins 1/2) east, the
    # upstream pair north of the service pair.  The two cross (upstream goes south-east to Hub-0, SVC north-east to
    # S_PC) - with the RP2354B's pair west there is no rotation without a crossing - so the upstream pair drops to B.Cu
    # at once and SVC passes over it (tools/route.py LANES).  SEL's pull-down south-west of SEL (pin 9).
    'U701': (169.5, 139.75, 180), 'R701': (166.8, 141.75, 270),
    # the key's 100 nF on B.Cu beside the hot-swap socket's KEY pad (B.Cu, x 164.6-167.1): auto-placed it sat on the
    # S_RP pairs' way east
    'C1601': (168.4, 148.4, 90, 'B'),
    # the RP2354B's 27R USB series resistors right at its USB pins (149.4 / 149.8, 131.05), pad 1 south (RP side)
    'R603': (149.4, 127.6, 90), 'R604': (150.6, 127.6, 90),
    # the SWD pads west of the key (the user's spot, 2026-12-07)
    'J601': (133.5, 150.37, 0),
    # Hub-0 (block 8) east of the key, on the OpenDynKVM logo's old spot: ports south (Keyboard / Mouse west, Aux 2 /
    # Aux 1 east), upstream and crystal west, straps north.  At (181.5, 150.0) (the user's spot, 2026-12-08): 1.5 mm
    # west of 0.21.0's first spot, so Hub-1's Aux 2 lane (B.Cu) and Hub-2's Mouse lane (F.Cu) cross between it and AT32 #2,
    # and 0.5 mm south, so Hub-2's Mouse lane passes north of its straps (tools/route.py LANES).  The upstream pair comes
    # in straight from the west at y 149.25 (pins 30/31), with its via pair at x 174.9: the crystal sits below that line,
    # XO's pad (3) towards the hub's XO pin, the XO load cap east of it, the XI cap west of its XI pad (1).
    # 2026-12-08 (the user): the crystal and its load caps 2.5 mm further west, C810 0.8 mm off the key's courtyard -
    # 4.1 mm between crystal and hub (was 1.6) for XI / XO / PLLFILT / RBIAS, which found no way through there
    'U801': (181.5, 150.0, 90), 'Y801': (171.6, 152.0, 0),
    # both at 270 (2026-12-08): each cap's crystal-line pad faces its line - XI's north, level with the crystal's pad 1,
    # XO's north, on the straight run from the crystal's pad 3 to pin 32; at 90 XO had to cross XI's way into pin 33
    'C810': (168.75, 152.85, 270), 'C811': (174.45, 151.15, 270),
    # its CFG1 / CFG0 / NR1 straps right above their pins (25 / 24 / 22, x 180.5 / 181.0 / 182.0), signal pad south:
    # Hub-2's Mouse lane runs west at y 142.3, north of them, and the hub's other north pins (VBUS, RST) take a via
    # beside them; the NR0 strap and CRFILT cap at their pins
    'R803': (180.4, 144.6, 90), 'R802': (181.6, 144.6, 90), 'R804': (182.8, 144.6, 90),
    'R805': (176.65, 145.85, 180), 'C808': (187.25, 150.0, 0),
    # its RBIAS resistor and PLLFILT cap on B.Cu beside their pins (35 / 34, the west row's south end), under the gap
    # between the crystal and the hub: the band south of the hub is the ports' lanes, the west row's north end the
    # upstream pair's, so auto-placed they ended up on the hub's far side
    # 2026-12-08: 1.8 mm further west, under the XI line's climb (tools/route.py XTAL_LANES H0_XI, F.Cu at x 175.2):
    # beside the pins they left PLLFILT (pin 34) no via spot between that climb and the hub - R801's pad filled it.
    # Their vias are planned in that pocket (XTAL_LANES H0_PLLFILT / H0_RBIAS), a B.Cu line west to each.
    'R801': (175.0, 152.2, 0, 'B'), 'C809': (175.0, 151.05, 0, 'B'),
    # the LDO's input 1 uF beside its +3V3 pins (rev 8)
    'C519': (133.8, 127.35, 180),
})

# ── Bluetooth module (block 17; fitted on the BT variant only) ─────────────────────────────────────────────────────────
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
    'U1701': (_ex, _ey, 270),
    'C1702': (_ex + 3.65, _ey - 7.75, 180),       # 100 nF at the 3V3 pad
    'C1701': (_ex + 3.65, _ey - 9.6, 180),        # 22 uF on the 3V3 pad's line
    'R1701': (_ex - 0.9, _ey - 7.75, 180),        # EN pull-up and EN delay cap, at the EN pad
    'C1703': (_ex - 0.9, _ey - 9.25, 180),
    'R1703': (_ex - 3.3, _ey - 8.5, 90),          # GPIO9 (ESP_RST) to EN, beside the EN RC
    # IO0's pull-up (on ESP_RXD) and the IO4 log pad go on the bottom, under the module's west pads: the module's
    # north-west corner is where Hub-2's Mouse and Aux 2 lanes come down to the routers (tools/route.py LANES)
    'R1702': (_ex - 4.8, _ey + 0.4, 90, 'B'),     # ESP_RXD / IO0 pull-up (boot from flash), under IO0 (pad 21)
    'TP1701': (_ex - 4.7, _ey + 3.5, 0, 'B'),     # the module's spare IO4 (its log, for bring-up), from below
})
# Antenna keep-out, a board-level rule area on every copper layer (route.py honours it, and the zone filler
# leaves every plane out of it - GND on F.Cu, In1.Cu and B.Cu, +3V3 on In2.Cu): no track, via or zone fill from the
# antenna's start (6.6 mm beyond the pad centre: the ground pad row along the antenna end reaches 6.45, datasheet
# figure 14) to the board edge, and 15 mm beyond the module's sides along the edge (Espressif's clearance) -
# northwards, and southwards as far as H1604's courtyard (y 166.5; the hole is bare, a pad there is allowed).
# Relative to ESP_AT: (x0, y0, x1, y1).
ANT_KEEPOUT = (6.6, -6.6 - 15.0, 220.0 - ESP_AT[0], 166.4 - ESP_AT[1])

# ── the 5 V band (split from the 3V3 plane, In2.Cu) ─────────────────────────────
# An I (2026-12-09, the user): a top strip and a bottom strip 0.85 mm inside the board edge (vias must sit >= 0.8 mm
# from the edge), stopping 0.5 mm short of the antenna keep-out (x_stop), and a spine down the middle from the top
# strip past U_M to the bottom strip, between the Mouse and Aux 1 USB-A shells.  The spine carries the ports' whole
# 2 A straight south (3.5 mm, 0.72 mV/mm on 15.2 um copper), the bottom strip spreads it to the four port switches
# (2.0 mm), the top strip feeds the buck and PC4's eFuse (1.5 mm).  It replaces 0.21.0's first C (with a left strip and
# a finger instead of the spine), which lost 253-352 mV to the port switches (tools/dc_drop.py).  The band is kept
# intact: no foreign via on any layer and no track on In2.Cu may cross it (route.py: keep_via / keep_trk[2]); F.Cu /
# B.Cu tracks may cross its region.  The 3V3 plane is two pieces, west and east of the spine, joined over it by
# route.py's PLANE_BRIDGES.  route.py's PERIMETER_5V is the one the router uses (the spine's path, the keep-outs round
# the holes, each 5 V pad's preferred piece); this is its summary.
PERIMETER_5V = {
    'net': '+5V',
    'strips': {'top': 1.5, 'bottom': 2.0},   # mm
    'spine': {'width': 3.5},                 # mm; its path in route.py
    'inset': 0.85,                # mm from the board edge to the strips' outer side
    'x_stop': 213.4,             # mm, x where the strips stop (antenna keep-out starts at 213.9)
}

# no auto-placed parts here: the key, the planned USB pair corridors (see tools/route.py) and their via sites
KEEP_FREE = [
    (KEY[0] - KEY_CLEAR, KEY[1] - KEY_CLEAR, KEY[0] + KEY_CLEAR, KEY[1] + KEY_CLEAR),
    (100.5, 126.0, 105.0, 154.3),  # Hub-1 lanes down the west edge ...
    (100.5, 150.2, 110.0, 154.3),  # ... into the band (layer changes) and the keyboard router
    (111.0, 149.9, 138.8, 151.3),  # Hub-2 keyboard lane: over to the keyboard router ...
    (137.4, 143.3, 138.8, 151.3),  # ... down from the band above the key
    (138.8, 143.3, 148.75, 146.4), # Hub-2 keyboard / mouse lanes above the key, west part
    (146.3, 143.3, 147.6, 152.2),  # Hub-2 mouse lane down to the mouse router
    (204.6, 126.0, 209.6, 151.3),  # Hub-2 lanes straight down from the hub
    (AT1_X - 5.3, 126.4, AT1_X + 3.0, 127.6),                 # Hub-1 -> AT32 #1 ...
    (AT1_X + 1.5, 126.4, AT1_X + 3.0, AT1_Y - 3.1),           # ... down into its OTGHS pins
    (160 + AT_X - 2.8, AT2_Y + 3.9, 160 + AT_X - 1.2, 146.1), # Hub-2 -> AT32 #2, up into its OTGHS pins
    # the Bluetooth module and its south and west sides, and its antenna keep-out (from ESP_AT: a box at a fixed place
    # pushed Hub-2's C907 off its spot, and the hub macro's twins C707 / C807 with it - C807 then sat on CC2_PC1's
    # 0.15.0 via, and CC1/CC2_PC1 went unrouted in three runs)
    (ESP_AT[0] - 7.4, ESP_AT[1] - 7.0, 220.0, ESP_AT[1] + 10.2),
    (ESP_AT[0] + 6.3, ESP_AT[1] - 21.8, 220.0, 166.5),
]
# 0.21.0 (Hub-0 east of the key, S_RP and S_PC): the planned lanes (tools/route.py LANES / H0_LANES / AT_LANES and the
# S_RP / S_PC links) and their via pairs - no auto-placed part on them
KEEP_FREE += [(170.5, 138.3, 174.6, 142.0),       # S_RP's east side: upstream pair's first via pair, SVC's dip
              (172.4, 141.0, 175.0, 148.6),       # upstream pair on B.Cu down to ...
              (174.0, 148.3, 177.9, 150.2),       # ... its second via pair and its F.Cu run into pins 30/31
              (168.0, 141.6, 186.0, 143.1),       # Hub-2's Mouse lane: west along y 142.3, north of Hub-0's straps
              (167.0, 143.1, 172.5, 146.9),       # ... down to the key's north corridor
              (185.0, 141.6, 192.0, 149.0),       # ... and its diagonal between AT32 #2 and Hub-0
              (190.0, 147.2, 200.5, 149.0),       # ... and west along y 148.1 (AT32 #2's bulk cap sat there)
              (184.8, 123.5, 188.0, 146.0),       # Hub-1's Aux 2 lane (x 185.4) and AT2_FS (x 187.0) down AT32 #2's west
              (186.5, 144.6, 196.0, 146.2),       # AT2_FS east under H2_AT to its via pair below AT32 #2's pins 33/32
              (167.0, 153.7, 189.0, 157.3),       # Hub-0's ports: Keyboard / Mouse west to the key, Aux 2 east, Aux 1
              (189.0, 153.0, 194.5, 156.0),       # Aux 2 into its router's MHL pins
              (172.3, 156.0, 174.7, 158.2)]       # Aux 1's via pair above its ESD
for _x in (REAR_X['J101'], REAR_X['J201']):   # per input macro (PC1/PC2 only; the middle ports have no hub)
    KEEP_FREE += [(_x - 12.5, 126.0, _x + 3.3, 129.6),   # hub ports leaving the hub
                  (_x - 4.7, 115.0, _x + 1.5, 122.0),    # ESD -> hub upstream
                  (_x - 1.7, 108.4, _x + 1.7, 112.2)]    # connector -> ESD (D+/D- straight down)
for _x in (REAR_X['J301'], REAR_X['J401']):  # middle ports: connector -> ESD straight down only
    KEEP_FREE += [(_x - 1.7, 108.4, _x + 1.7, 112.2)]
for _p, _c in PORT_C.items():                 # per output macro: the connector -> ESD pair behind the connector
    _xc = _c + COLUMN_DX.get(_p, 0.5)
    KEEP_FREE += [(min(_xc, _c) - 1.8, 162.4, max(_xc, _c) + 1.8, USB_A_Y - 2.0)]
# escape rings: no auto-placed part within this distance of a fine-pitch IC's courtyard, so every pin can
# leave (or drop to B.Cu through a via) before it meets the decoupling capacitors.  It must cover the router's
# staggered via fan-out (tools/route.py FANOUT_IC: 3.2 mm beyond the pin tips for the hubs, 3.5-4.6 mm for the
# AT32s and the RP2354B), otherwise a capacitor lands in the fan-out and the chip's nets are left trapped
ESCAPE_RING = {'U601': 4.8, 'U1001': 3.8, 'U801': 3.8, 'U901': 3.8, 'U1101': 4.3, 'U1201': 4.3,
               'U1302': 1.3, 'U1402': 1.3, 'U1502': 1.3, 'U701': 1.3, 'U404': 1.3}   # the five USB switches
# wider gaps between the parts placed around these ICs / connectors (room for the tracks between them); the
# input macros' first copy (J101, U101 and Hub-1's U901, MACRO_TWINS) sets the gap for its twins
SPREAD = {'U601': 0.9, 'U1101': 0.5, 'U1201': 0.5, 'J101': 0.5, 'U101': 0.5, 'U901': 0.5,
          'U701': 0.5, 'U404': 0.5, 'U501': 0.5, 'U502': 0.5, 'U503': 0.5}
HORIZONTAL_FIRST = {'U601'}           # its parts spread sideways (the RP2354B has little room above and below)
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
PIN_CAP_CHIPS = ('U601', 'U1101', 'U1201', 'U1001', 'U801', 'U901', 'U701', 'U404', 'U1302', 'U1402', 'U1502',
                 'U501', 'U502', 'U503')                    # the three power muxes: their input caps go at the pin too
# half-size of the exposed-pad via cluster (route.py EP_PADS: 3x3 over size-0.9 mm) plus the cap's courtyard margin
EP_KEEPOUT = {'U601': 1.55, 'U1001': 2.0, 'U801': 2.0, 'U901': 2.0}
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
HUB_PIN_CAPS = ('U1001', 'U801', 'U901')
HUB_TIE_OUT, HUB_TIE_GAP = 0.45, 0.1
# (0.20.0 kept two of Hub-0's caps in its ring for a Hub-1 lane under the hub; since 0.21.0 Hub-0 sits east of the key and
# all three hubs take all six under their pins)
HUB_PIN_CAPS_SKIP = set()
HUB_RING_CAPS = {}
# parts that must sit on the side of the pin they serve, so they are placed before the decoupling caps of that IC
# (which otherwise fill the ring and push them to the far side of the chip)
PIN_FIRST = {'R607', 'R608',                       # AT32 BOOT0 pull-downs
             'R1101',                              # AT32 #1's ROLE strap, same crowded west/south ring
             'R906', 'C912',                       # Hub-1 reset pull-up and cap (the twins follow their spots)
             'R103', 'R203'}                       # VBUS -> VDET divider legs, beside the hub's VBUS_DET pin
# Hub-1 lane layer changes (via pairs)
KEEP_FREE_CIRCLES = [(PORT_C[_p] + COLUMN_DX[_p] - 3.5, 153.75, 1.2) for _p in ('KB', 'MS', 'A2')]   # MHL escapes

# auto-placement: anchor overrides (part -> footprint ref whose pins it should sit next to)
ANCHOR_REF = {}
# (the six side LEDs' 100 nF are hand-placed with their LEDs on the bottom, PLACEMENT)
ANCHOR_REF.update({'R517': 'U601', 'R518': 'U601', 'R519': 'U601'})     # PMUX_* taps: at the RP2354B's pin
# (0.21.0: the three TPS2121s' own parts are hand-placed in MUX_MACRO.)  U_M's +5V bulk ceramics at U_M's output, not
# at one of the many other +5V pins; the RP2354B's RUN pull-up and cap at the SWD pads' RUN pad
ANCHOR_REF.update({'C509': 'U503', 'C510': 'U503', 'R605': 'J601', 'C619': 'J601'})

FAB_REF_PREFIX = ('',)              # every reference on the fab layer, not silk: the board is dense, JLC needs none

# project DRC rules (written next to the board): the reverse-mount key LED's land pattern puts its pads 0.25-0.35 mm
# from its own body cut-out, inside the board's 0.5 mm edge clearance but above JLC's 0.2 mm for routed edges
DRC_RULES = """(version 1)
(rule "Key LED pads at its own cut-out"
  (condition "A.Parent == 'D1601'")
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

# 2026-12-11 (DRC silk): 'PC4 / SERVICE' 6.5 mm south of the PC1 / PC3 row, the nearest spot clear of D401 / C401 / U401
# (it lay over D401's outline and pad); PC2 off J201's body (it sat under the receptacle) onto the row.
SILK_TEXT = [
    ('PC1', (115.0, 110.2), 0), ('PC3', (145.0, 110.2), 0), ('PC4 / SERVICE', (174.9, 116.7), 0), ('PC2', (205.0, 109.7), 0),
    ('KEYBOARD', (PORT_C['KB'] + 4.5, 163.45), 0), ('MOUSE', (PORT_C['MS'] + 4.5, 163.45), 0),
    ('AUX 1', (PORT_C['A1'] + 4.5, 163.45), 0), ('AUX 2', (PORT_C['A2'] + 4.5, 163.45), 0),
]

# The board's version, printed on it (DEVELOPMENT.md "Versions"): a new major version is a different board, a minor version a
# revision of this one.  It is the version of the design being worked on: once a board is ordered, its commit is
# tagged hw-vX.Y.Z and this moves on to the next one.  kvm_proto::HARDWARE_VERSION, what the firmware reports, is the
# newest board that was ordered (0.12.0 while 0.18.0 is designed).  0.13.0 and 0.14.0 were designed and never ordered:
# 0.14.0 replaced 0.13.0 (errata.md E1), and 0.15.0 is 0.14.0's netlist routed from scratch.  0.16.0 adds the Bluetooth
# module (block 17, design.md 16), fitted or not.  0.17.0 fixes what the first 0.12.0 board showed: SVC_SEL's pull-up
# (errata.md E2) and the side LEDs' direction (E3).  0.18.0 gives the RP2354B a reset line to the module's EN (GPIO9
# through R1703), routed by a seeded run from 0.17.0.  0.19.0 has four front ports (Aux 1, the new one, on Hub-0's port 4
# without a router), the ESP32-MINI-1 instead of the ESP32-C3-MINI-1 (Bluetooth Classic), the rear extension
# connector (JST SH, Qwiic pinout) and all six status LEDs on the bottom; routed from scratch.  0.20.0 replaces the
# rear JST SH extension connector with a USB-C LINK connector (THVD1406 RS-485 + TPS259472A eFuse, block 18), turns the
# LM66200 into a second TPS2121, and moves the service switch and BOOTSEL east.  0.21.0 reworks the rear entirely (plan
# scratch/4USB.md): four USB-C ports (PC1, PC3, PC4, PC2), the middle two on the AT32s' OTGFS1, TUSB320LAI CC controllers
# (shared I2C0, wired-OR INT_N), TS3USB221 service switches in cascade (S_PC / S_RP), three TPS2121 in cascade, the sink
# gate on the middle ports, and a reworked GPIO map; RS-485 and the LINK block are gone.
HW_VERSION = '0.21.0'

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
# 0.21.0: Hub-0 took the OpenDynKVM logo's patch east of the key; the logo moved to gap 1's south half, under U_L (between
# PC1's CC parts and PC3's VBUS clamp) - the one part-free 15 x 13 mm patch left on top.
# 2026-12-09 (the user): U_L's move south (y 108.4, the 5 V band) put R521 / C513 / C507 under the logo's mark; the
# logo moved 4 mm west and 3.5 mm south, 1.27 mm from the nearest pad and 1 mm from every courtyard, over tented vias
# (the user: print over vias is fine), so it carries no via keep-out any more - the patch is too small for a 14 mm
# logo clear of the vias already there.  LOGO_PRINT keeps auto-placed parts off its print.
LOGOS = [('LOGO1', 'CustomFootprints:OpenDynKVM_Logo_14mm_SilkScreen', (128.7, 119.7), None),
         ('LOGO2', 'Symbol:OSHW-Logo2_7.3x6mm_SilkScreen', (210.0, 137.5), (206.35, 134.40, 213.65, 143.10))]
LOGO_PRINT = {'LOGO1': (121.6, 113.9, 135.8, 125.5)}
VERSION_AT = (123.3, 101.55)   # 2026-12-11: 5.3 mm east, off J101's shell pad (DRC silk); 2026-12-06: rear strip, west of PC1's label
KEEP_FREE += [box or LOGO_PRINT[ref] for ref, _, _, box in LOGOS]      # no auto-placed part on a logo's print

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
              HUB_PIN_CAPS_SKIP=HUB_PIN_CAPS_SKIP, HUB_RING_CAPS=HUB_RING_CAPS, PIN_FIRST=PIN_FIRST,
              KEEP_FREE_CIRCLES=KEEP_FREE_CIRCLES, ESCAPE_RING=ESCAPE_RING, SPREAD=SPREAD,
              HORIZONTAL_FIRST=HORIZONTAL_FIRST, EP_KEEPOUT=EP_KEEPOUT, ANCHOR_REF=ANCHOR_REF,
              FAB_REF_PREFIX=FAB_REF_PREFIX, DRC_RULES=DRC_RULES, PERIMETER_5V=PERIMETER_5V,
              X1=X1, Y1=Y1, SCH=os.path.join(HERE, 'kvm.kicad_sch'),
              PCB=os.path.join(HERE, 'kvm.kicad_pcb'),
              FPLIBS={'CustomFootprints': os.path.join(HERE, 'CustomFootprints.pretty')},
              STACKUP_NAME=STACKUP_NAME, STACKUP=STACKUP, SILK_TEXT=SILK_TEXT,
              HW_VERSION=HW_VERSION, LOGOS=LOGOS, VERSION_AT=VERSION_AT,
              TITLE_NAME=TITLE_NAME, TITLE_COMMENT=TITLE_COMMENT)
