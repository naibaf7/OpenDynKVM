#!/usr/bin/env python3
"""
KVM project symbol library -- generator (KiCad 10).

Writes KVM.kicad_sym with the parts KiCad's stock libraries lack.  Every symbol is a plain
rectangle; pins are listed per side as (number, name, electrical type).  Pin numbers follow the
datasheets in ../datasheets/ (cited per symbol) and the EasyEDA symbols JLC assembles from.

Run from hardware/:   uv run tools/gen_symbols.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexpr import Q, dump  # noqa: E402

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HERE, 'KVM.kicad_sym')
P = 2.54

SYMBOLS = []


def sym(name, ref, footprint, datasheet, desc, left=(), right=(), top=(), bottom=(), width=None, lcsc=''):
    SYMBOLS.append(dict(name=name, ref=ref, fp=footprint, ds=datasheet, desc=desc,
                        left=list(left), right=list(right), top=list(top), bottom=list(bottom), width=width,
                        lcsc=lcsc))


# AT32F405CCT7, LQFP-48 (DS_AT32F405_402_V2.03_EN, figure 3 / table 9)
sym('AT32F405CCT7', 'U', 'Package_QFP:LQFP-48_7x7mm_P0.5mm',
    'https://www.arterychip.com/en/product/AT32F405.jsp',
    'Artery AT32F405 Cortex-M4F 216 MHz, 256 KB flash, OTGHS with on-chip HS PHY (needs 12 MHz HEXT), LQFP-48',
    left=[('1', 'VDD', 'power_in'), ('28', 'VDD', 'power_in'), ('48', 'VDD', 'power_in'), ('9', 'VDDA', 'power_in'),
          None, ('7', 'NRST', 'input'), ('44', 'PF11/BOOT0', 'input'), None,
          ('5', 'PF0/HEXT_IN', 'input'), ('6', 'PF1/HEXT_OUT', 'output'), None,
          ('27', 'OTGHS1_D+', 'bidirectional'), ('26', 'OTGHS1_D-', 'bidirectional'), ('25', 'OTGHS1_R', 'passive'),
          None, ('34', 'PA13/SWDIO', 'bidirectional'), ('37', 'PA14/SWCLK', 'input'), None,
          ('8', 'VSSA', 'power_in'), ('23', 'VSS', 'power_in'), ('47', 'VSS', 'power_in')],
    right=[(str(n), nm, 'bidirectional') for n, nm in [
        (10, 'PA0'), (11, 'PA1'), (12, 'PA2'), (13, 'PA3'), (14, 'PA4'), (15, 'PA5'), (16, 'PA6'), (17, 'PA7'),
        (29, 'PA8'), (30, 'PA9'), (31, 'PA10'), (32, 'PA11'), (33, 'PA12'), (38, 'PA15'),
        (18, 'PB0'), (19, 'PB1'), (20, 'PB2'), (39, 'PB3'), (40, 'PB4'), (41, 'PB5'), (42, 'PB6'), (43, 'PB7'),
        (45, 'PB8'), (46, 'PB9'), (21, 'PB10'), (22, 'PB12'), (24, 'PB13'),
        (2, 'PC13'), (3, 'PC14'), (4, 'PC15'), (35, 'PF6'), (36, 'PF7')]],
    width=22.86, lcsc='C47115471')

# TS3USB3031, 1:3 USB 2.0 HS switch, WQFN-12 RMG (ts3usb3031.pdf, pin functions + table 6-1)
sym('TS3USB3031', 'U', 'Package_DFN_QFN:Texas_RMG0012A_WQFN-12_1.8x1.8mm_P0.4mm',
    'https://www.ti.com/lit/ds/symlink/ts3usb3031.pdf',
    '1:3 USB 2.0 HS switch. SEL1/SEL0: 00 = USB1, 01 = USB2, 10 = MHL, 11 = all off',
    left=[('12', 'VCC', 'power_in'), None, ('11', 'D+', 'bidirectional'), ('10', 'D-', 'bidirectional'), None,
          ('1', 'SEL0', 'input'), ('2', 'SEL1', 'input'), None, ('9', 'GND', 'power_in')],
    right=[('3', 'USB1+', 'bidirectional'), ('4', 'USB1-', 'bidirectional'), None,
           ('5', 'USB2+', 'bidirectional'), ('6', 'USB2-', 'bidirectional'), None,
           ('7', 'MHL+', 'bidirectional'), ('8', 'MHL-', 'bidirectional')],
    width=15.24, lcsc='C2652459')

# TPS2121, priority power mux, VQFN-HR-12 RUX (tps2121.pdf pin functions; EasyEDA C485916 agrees)
sym('TPS2121RUX', 'U', 'CustomFootprints:TI_RUX0012A_VQFN-HR-12_2x2.5mm_P0.5mm',
    'https://www.ti.com/lit/ds/symlink/tps2121.pdf',
    '2.8-22 V 4.5 A priority power mux. PR1 > 1.06 V selects IN1; ILM sets current limit; ST = status',
    left=[('7', 'IN1', 'power_in'), ('2', 'IN2', 'power_in'), None, ('6', 'PR1', 'input'), ('3', 'CP2', 'input'),
          ('5', 'OV1', 'input'), ('4', 'OV2', 'input')],
    right=[('1', 'OUT', 'power_out'), ('8', 'OUT', 'passive'), None, ('9', 'ST', 'open_collector'),
           ('10', 'ILM', 'passive'), ('11', 'SS', 'passive'), None, ('12', 'GND', 'power_in')],
    width=15.24, lcsc='C485916')

# TPS259472A, eFuse with true reverse current blocking (back-to-back FETs), QFN-10 HotRod RPW (tps25947.pdf, table 5-1;
# EasyEDA C3662789 agrees: 1-4 down the west side, 10-7 down the east side, IN 5 / OUT 6 the two strips under the body)
sym('TPS259472ARPW', 'U', 'CustomFootprints:TI_RPW0010A_VQFN-HR-10_2x2mm_P0.45mm',
    'https://www.ti.com/lit/ds/symlink/tps25947.pdf',
    '2.7-23 V 5.5 A eFuse, true reverse current blocking (OUT > IN + 30 mV: off in 1 us), 28 V abs max. ILIM = '
    '3.33 A*kOhm / RILM; EN/UVLO rising 1.2 V; OVCSEL open = 5.7 V output clamp; dVdt: C[pF] = 2000 / SR[V/ms]',
    left=[('5', 'IN', 'power_in'), None, ('1', 'EN/UVLO', 'input'), ('2', 'OVCSEL', 'input'), None,
          ('8', 'GND', 'power_in')],
    right=[('6', 'OUT', 'power_out'), None, ('3', 'PG', 'open_collector'), ('4', 'PGTH', 'input'),
           ('9', 'ILM', 'passive'), ('10', 'ITIMER', 'passive'), ('7', 'DVDT', 'passive')],
    width=15.24, lcsc='C3662789')

# TPS2553, current-limited power switch, SOT-23-6 DBV (tps2553.pdf pin functions, TPS2553 column)
sym('TPS2553DBV', 'U', 'Package_TO_SOT_SMD:SOT-23-6',
    'https://www.ti.com/lit/ds/symlink/tps2553.pdf',
    'Current-limited USB power switch, 2.5-6.5 V, EN active high, Ilim[A] ~ 25.9/Rilim[kOhm]',
    left=[('1', 'IN', 'power_in'), ('3', 'EN', 'input')],
    right=[('6', 'OUT', 'power_out'), ('4', '~{FAULT}', 'open_collector'), ('5', 'ILIM', 'passive')],
    bottom=[('2', 'GND', 'power_in')],
    width=12.7, lcsc='C55266')

# THVD1406, half-duplex RS-485 transceiver with auto-direction control, 8-pin SOIC (thvd1406.pdf, pin functions)
sym('THVD1406', 'U', 'Package_SO:SOIC-8_3.9x4.9mm_P1.27mm',
    'https://www.ti.com/lit/ds/symlink/thvd1406.pdf',
    'Half-duplex RS-485 transceiver with auto-direction control (up to 500 kbps).  RE/SHDN tied together to logic high: '
    'the D pin both drives the bus and hands the receiver control to it, so no direction (DE/DIR) GPIO is needed',
    left=[('1', 'R', 'output'), ('2', 'RE', 'input'), ('3', 'SHDN', 'input'), ('4', 'D', 'input')],
    right=[('8', 'VCC', 'power_in'), ('7', 'B', 'bidirectional'), ('6', 'A', 'bidirectional'), ('5', 'GND', 'power_in')],
    width=12.7, lcsc='C5215918')

# SK6812SIDE-A, side-emitting addressable RGB LED (EasyEDA C5378721 pin names)
sym('SK6812SIDE-A', 'D', 'CustomFootprints:LED_SK6812SIDE-A_4.0x1.6mm',
    'https://www.lcsc.com/datasheet/C5378721.pdf',
    'Side-emitting addressable RGB LED (SK6812 protocol), 3.5-5.5 V',
    left=[('2', 'VDD', 'power_in'), ('1', 'DIN', 'input')],
    right=[('3', 'DOUT', 'output')],
    bottom=[('4', 'GND', 'power_in')],
    width=10.16, lcsc='C5378721')


# ESP32-MINI-1, the Bluetooth coprocessor since 0.19.0 (the original ESP32: Bluetooth Classic and LE), 55-pad LGA
# (esp32-mini-1 datasheet v1.8, table 3 and figure 3).  Every ground pad (1, 2, 27, 38-54 - 41-54 the row along the
# antenna end - and the exposed pad 55, nine pads of one number) is one stacked GND pin; the NC pads are pins too, so
# the netlist covers every pad of the footprint.  0.16.0-0.18.0 had the ESP32-C3-MINI-1 here.
sym('ESP32-MINI-1', 'U', 'CustomFootprints:ESP32-MINI-1',
    'https://www.espressif.com/sites/default/files/documentation/esp32-mini-1_datasheet_en.pdf',
    'ESP32 module (ESP32-U4WDH): dual-core Xtensa 240 MHz, Bluetooth Classic + LE 4.2 + Wi-Fi 4, 4 MB flash, PCB '
    'antenna, 13.2 x 19.0 mm. Strapping: IO0 low at reset = UART download (IO2 low or floating); EN high = on',
    left=[('3', '3V3', 'power_in'), None, ('8', 'EN', 'input'), None,
          ('35', 'RXD0/IO3', 'bidirectional'), ('36', 'TXD0/IO1', 'bidirectional'), None,
          ('21', 'IO0', 'bidirectional'), ('20', 'IO2', 'bidirectional'), ('29', 'IO5', 'bidirectional'),
          ('17', 'IO12/MTDI', 'bidirectional'), ('19', 'IO15/MTDO', 'bidirectional'), None,
          ('16', 'IO14/MTMS', 'bidirectional'), ('18', 'IO13/MTCK', 'bidirectional')],
    right=[('4', 'I36', 'input'), ('5', 'I37', 'input'), ('6', 'I38', 'input'), ('7', 'I39', 'input'),
           ('9', 'I34', 'input'), ('10', 'I35', 'input'), ('11', 'IO32', 'bidirectional'),
           ('12', 'IO33', 'bidirectional'), ('13', 'IO25', 'bidirectional'), ('14', 'IO26', 'bidirectional'),
           ('15', 'IO27', 'bidirectional'), ('22', 'IO4', 'bidirectional'), ('25', 'IO9', 'bidirectional'),
           ('26', 'IO10', 'bidirectional'), ('30', 'IO18', 'bidirectional'), ('31', 'IO23', 'bidirectional'),
           ('32', 'IO19', 'bidirectional'), ('33', 'IO22', 'bidirectional'), ('34', 'IO21', 'bidirectional'), None]
          + [(str(n), 'NC', 'no_connect') for n in (23, 24, 28, 37)],
    bottom=[([str(n) for n in (1, 2, 27, *range(38, 56))], 'GND', 'power_in')],
    width=20.32, lcsc='C2980305')


# ESP32-S31-WROOM-1, a module with a USB host and Bluetooth (ESP32-S31-WROOM-1 & WROOM-1U datasheet v0.5, table 3-1 and
# figure 3-1).  Ground pads 1, 40 and 41 (the nine squares of the exposed pad, one number) are one stacked pin.  USB_DP
# / USB_DM: the USB OTG HS PHY (dedicated pins); IO34/D+ and IO33/D-: the USB Serial/JTAG controller.  Strapping (chip
# datasheet v0.6, section 3): IO61 high = SPI boot, IO61 low with IO60 high = download boot (never both low); IO36
# selects VDD_SPI (pulled up in the module); IO37 the JTAG source.
sym('ESP32-S31-WROOM-1', 'U', 'CustomFootprints:ESP32-S31-WROOM-1',
    'https://documentation.espressif.com/esp32-s31-wroom-1_wroom-1u_datasheet_en.pdf',
    'ESP32-S31 module (dual-core RISC-V 320 MHz, Wi-Fi 6, Bluetooth LE 5.4 + Classic, 802.15.4, USB OTG HS), 16 MB '
    'flash, 8 MB PSRAM (-N16R8V), PCB antenna, 18 x 25.5 mm. Strapping: IO61 low at reset = download boot (IO60 high); '
    'EN high = on',
    left=[('2', '3V3', 'power_in'), ('3', 'EN', 'input'), None,
          ('55', 'USB_DP', 'bidirectional'), ('54', 'USB_DM', 'bidirectional'),
          ('14', 'IO34/D+', 'bidirectional'), ('13', 'IO33/D-', 'bidirectional'), None,
          ('36', 'RX0/IO59', 'bidirectional'), ('37', 'TX0/IO58', 'bidirectional'), None,
          ('27', 'IO61/BOOT', 'bidirectional'), ('26', 'IO60', 'bidirectional'), ('21', 'IO36', 'bidirectional'),
          ('22', 'IO37', 'bidirectional'), None,
          ('34', 'IO54/MTDO', 'bidirectional'), ('35', 'IO55/MTCK', 'bidirectional'),
          ('38', 'IO56/MTDI', 'bidirectional'), ('39', 'IO57/MTMS', 'bidirectional')],
    right=[(str(n), f'IO{g}', 'bidirectional') for n, g in
           [(8, 0), (9, 1), (4, 2), (5, 3), (6, 4), (7, 5), (10, 6), (11, 7)]
           + [(42 + k, 8 + k) for k in range(12)]
           + [(15, 20), (16, 21), (17, 22), (18, 23), (19, 24), (20, 25), (12, 35), (23, 38), (24, 39), (25, 40)]
           + [(28, 42), (29, 43), (30, 44), (31, 45), (32, 46), (33, 47)]
           + [(56 + k, 48 + k) for k in range(6)]],
    bottom=[(['1', '40', '41'], 'GND', 'power_in')],
    width=20.32, lcsc='')


def pin(num, name, etype, x, y, ang, hide=False):
    eff = ['effects', ['font', ['size', 1.27, 1.27]]]
    return ['pin', etype, 'line', ['at', x, y, ang], ['length', P]] + ([['hide', 'yes']] if hide else []) + \
        [['name', Q(name), eff], ['number', Q(num), eff]]


def pins_at(it, x, y, ang):
    """One pin, or a stack of pins at one spot (it[0] a list of numbers): all but the first hidden, as KiCad's own
    module symbols stack their ground pads."""
    nums = it[0] if isinstance(it[0], list) else [it[0]]
    return [pin(n, it[1], it[2], x, y, ang, hide=k > 0) for k, n in enumerate(nums)]


def prop(name, value, at, hide=False, justify=None):
    e = ['effects', ['font', ['size', 1.27, 1.27]]]
    if justify:
        e.append(['justify', justify])
    p = ['property', Q(name), Q(value), ['at', at[0], at[1], 0], ['show_name', 'no'], ['do_not_autoplace', 'no']]
    if hide:
        p.append(['hide', 'yes'])
    return p + [e]


def build(s):
    rows = max(len(s['left']), len(s['right']))
    h = max(rows, 2) * P + P
    w = s['width'] or 15.24
    hw = round(w / 2 / P) * P
    top = round((h / 2) / P) * P
    pins = []

    def side(items, x, ang):
        y = top - P
        for it in items:
            if it is not None:
                pins.extend(pins_at(it, x, y, ang))
            y -= P

    side(s['left'], -hw - P, 0)
    side(s['right'], hw + P, 180)
    bottom_y = top - (rows + 1) * P
    for k, it in enumerate(s['bottom']):
        x = (k - (len(s['bottom']) - 1) / 2) * P * 2
        pins.extend(pins_at(it, round(x / P) * P, bottom_y - P, 90))
    for k, it in enumerate(s['top']):
        x = (k - (len(s['top']) - 1) / 2) * P * 2
        pins.extend(pins_at(it, round(x / P) * P, top + P, 270))
    name = s['name']
    node = ['symbol', Q(name), ['pin_names', ['offset', 1.016]], ['exclude_from_sim', 'no'],
            ['in_bom', 'no' if s['ref'] == 'TP' else 'yes'], ['on_board', 'yes'],
            ['in_pos_files', 'no' if s['ref'] == 'TP' else 'yes'], ['duplicate_pin_numbers_are_jumpers', 'no'],
            prop('Reference', s['ref'], (-hw, top + 1.27), justify='left'),
            prop('Value', name, (0, top + 1.27), justify='left'),
            prop('Footprint', s['fp'], (0, bottom_y - 5.08), hide=True),
            prop('Datasheet', s['ds'], (0, bottom_y - 7.62), hide=True),
            prop('Description', s['desc'], (0, bottom_y - 10.16), hide=True)]
    if s['lcsc']:
        node.append(prop('LCSC', s['lcsc'], (0, bottom_y - 12.7), hide=True))
    node.append(['symbol', Q(f'{name}_0_1'),
                 ['rectangle', ['start', -hw, top], ['end', hw, bottom_y],
                  ['stroke', ['width', 0.254], ['type', 'default']], ['fill', ['type', 'background']]]])
    node.append(['symbol', Q(f'{name}_1_1')] + pins)
    node.append(['embedded_fonts', 'no'])
    return node


# ── Type A/Type B switch boxes: new symbols ──────────────────────────────────────

# TMUXHS4612, 3.3 V 6-channel 20 Gbps differential 2:1 mux / 1:2 demux, 40-pin TQFN-40 (L6.0-W3.0-P0.40-BL-EP)
# (tmuxhs4612.pdf, figure 4-1 / table 4-1).  Left = common port (monitor side) + control; right = port A then
# port B (both PC side); top = VCC; bottom = GND.
sym('TMUXHS4612', 'U', 'CustomFootprints:TI_TQFN-40_6.0x3.0mm_P0.4mm',
    'https://www.ti.com/lit/ds/symlink/tmuxhs4612.pdf',
    '3.3 V 6-channel 20 Gbps differential 2:1 mux / 1:2 demux (Type A/Type B).  Port A = one stage, Port B = two stages '
    '(selected by D_AB_SEL; HPD/AUX sidebands follow SIDEBAND_SEL).  Enable EN high = data path enabled',
    left=[('1', 'EN', 'input'), ('2', 'D_AB_SEL', 'input'), ('3', 'SIDEBAND_SEL', 'input'),
          ('4', 'D0-', 'bidirectional'), ('5', 'D0+', 'bidirectional'), ('6', 'D1-', 'bidirectional'),
          ('7', 'D1+', 'bidirectional'), ('8', 'D2-', 'bidirectional'), ('9', 'D2+', 'bidirectional'),
          ('10', 'D3-', 'bidirectional'), ('11', 'D3+', 'bidirectional'),
          ('14', 'HPD', 'input'), ('16', 'DDC_AUX+', 'bidirectional'), ('40', 'DDC_AUX-', 'bidirectional')],
    right=[('34', 'D0+A', 'bidirectional'), ('35', 'D0-A', 'bidirectional'),
           ('32', 'D1+A', 'bidirectional'), ('33', 'D1-A', 'bidirectional'),
           ('30', 'D2+A', 'bidirectional'), ('31', 'D2-A', 'bidirectional'),
           ('28', 'D3+A', 'bidirectional'), ('29', 'D3-A', 'bidirectional'),
           ('12', 'HPD_A', 'bidirectional'), ('17', 'DDC_AUX+A', 'bidirectional'), ('39', 'DDC_AUX-A', 'bidirectional'),
           ('26', 'D0+B', 'bidirectional'), ('27', 'D0-B', 'bidirectional'),
           ('24', 'D1+B', 'bidirectional'), ('25', 'D1-B', 'bidirectional'),
           ('22', 'D2+B', 'bidirectional'), ('23', 'D2-B', 'bidirectional'),
           ('20', 'D3+B', 'bidirectional'), ('21', 'D3-B', 'bidirectional'),
           ('13', 'HPD_B', 'bidirectional'), ('19', 'DDC_AUX+B', 'bidirectional'), ('38', 'DDC_AUX-B', 'bidirectional')],
    top=[('36', 'VCC', 'power_in')],
    # 41 is the PowerPad (table 4-1: GND); the JLC land pattern numbers it 41, and without a pin here it had no net
    bottom=[(['15', '18', '37', '41'], 'GND', 'power_in')],
    width=20.32, lcsc='C43693991')

# PI3DPX1203B, 8.1 Gbps 4-channel linear redriver for the Type B main link, TQFN-32 ZL 3 x 6 mm, 0.4 mm pitch, thermal
# pad 33 (PI3DPX1203B.pdf DS39880 rev 1-2, figure 3-1 and the 32-pin pin description).  Flow-through: inputs AxRX on
# pins 1-11 (one side), outputs AxTX on 17-27 (the other), channel x straight across, each output pair following its
# input's polarity (a linear redriver; the datasheet's note: either pin of a pair may take either leg).  Pin mode with
# ENI2C low: EQ[3:1] (EQ0 is not bonded on the 32-pin package), FG[1:0], SW[1:0] tied high inside; all with 100k
# pull-ups.  PRSNT# high (its 100k pull-up) = power-down, inputs 200k / outputs Hi-Z; no AUX or HPD pins at all.
sym('PI3DPX1203B', 'U', 'CustomFootprints:Diodes_TQFN-32-1EP_3x6mm_P0.4mm',
    'https://www.diodes.com/assets/Datasheets/PI3DPX1203B.pdf',
    '8.1 Gbps 4-channel linear redriver, 3.3 V, transparent to link training (no AUX snoop).  Pin mode with ENI2C low: '
    'EQ[3:1], FG[1:0] straps (100k pull-ups inside); PRSNT# high = power-down',
    left=[('1', 'A0RX+', 'input'), ('2', 'A0RX-', 'input'), ('4', 'A1RX+', 'input'), ('5', 'A1RX-', 'input'),
          ('7', 'A2RX+', 'input'), ('8', 'A2RX-', 'input'), ('10', 'A3RX+', 'input'), ('11', 'A3RX-', 'input'),
          None, ('14', '~{PRSNT}', 'input'), ('15', 'ENI2C', 'input'), ('12', 'SDA', 'bidirectional'),
          ('13', 'SCL', 'bidirectional')],
    right=[('27', 'A0TX+', 'output'), ('26', 'A0TX-', 'output'), ('24', 'A1TX+', 'output'), ('23', 'A1TX-', 'output'),
           ('21', 'A2TX+', 'output'), ('20', 'A2TX-', 'output'), ('18', 'A3TX+', 'output'), ('17', 'A3TX-', 'output'),
           None, ('32', 'EQ3/AD3', 'input'), ('31', 'EQ2/AD2', 'input'), ('30', 'EQ1/AD1', 'input'),
           ('29', 'FG1/~{I2C_RST}', 'input'), ('28', 'FG0', 'input'), ('16', 'NC', 'no_connect')],
    # supply pins one by one (a hidden stack would join a global "VDD" net)
    top=[('3', 'VDD', 'power_in'), ('6', 'VDD', 'power_in'), ('9', 'VDD', 'power_in'), ('19', 'VDD', 'power_in'),
         ('22', 'VDD', 'power_in'), ('25', 'VDD', 'power_in')],
    bottom=[('33', 'GND', 'power_in')],
    width=20.32, lcsc='C2675180')

# PI3HDX12311, 12 Gbps Type A (TMDS / FRL) hybrid redriver, X1-QFN2845-32 XEA 2.9 x 4.5 mm, 0.4 mm pitch, thermal pad 33
# (PI3HDX12311.pdf DS46192 rev 4-2, pin configuration and description).  Flow-through: inputs A-D_RX on pins 1-11,
# outputs A-D_TX on 17-27, channel D the TMDS clock (FRL lane 3), A-C data.  4-level straps EQLS/EQHS/FG/SW/MODE
# (0 = GND, R = 68k to GND, F = open, 1 = VDD); N1SW[1:0] with 300k pull-downs.  HPD low > 2 ms = unplug mode (inputs
# ~78k, outputs Hi-Z, its snooped SCDC state cleared); DDC_SCL/SDA only listen (LVCMOS, VDD + 0.3 V at most).
sym('PI3HDX12311', 'U', 'CustomFootprints:Diodes_X1-QFN-32-1EP_2.9x4.5mm_P0.4mm',
    'https://www.diodes.com/assets/Datasheets/PI3HDX12311.pdf',
    '12 Gbps Type A hybrid redriver (TMDS limiting / linear, FRL linear), 3.3 V, inputs AC or DC coupled.  Pin strap '
    'mode; DDC listener for the SCDC writes; HPD low > 2 ms = unplug mode',
    left=[('1', 'A_RXP', 'input'), ('2', 'A_RXN', 'input'), ('4', 'B_RXP', 'input'), ('5', 'B_RXN', 'input'),
          ('7', 'C_RXP', 'input'), ('8', 'C_RXN', 'input'), ('10', 'D_RXP', 'input'), ('11', 'D_RXN', 'input'),
          None, ('19', 'HPD', 'input'), ('32', 'DDC_SCL', 'input'), ('31', 'DDC_SDA', 'input')],
    right=[('27', 'A_TXP', 'output'), ('26', 'A_TXN', 'output'), ('24', 'B_TXP', 'output'), ('23', 'B_TXN', 'output'),
           ('21', 'C_TXP', 'output'), ('20', 'C_TXN', 'output'), ('18', 'D_TXP', 'output'), ('17', 'D_TXN', 'output'),
           None, ('12', 'EQLS', 'input'), ('13', 'EQHS', 'input'), ('28', 'FG', 'input'), ('15', 'SW', 'input'),
           ('16', 'MODE', 'input'), ('25', 'N1SW0', 'input'), ('29', 'N1SW1', 'input')],
    top=[('3', 'VDD', 'power_in'), ('6', 'VDD', 'power_in'), ('9', 'VDD', 'power_in'), ('22', 'VDD', 'power_in')],
    bottom=[(['14', '30', '33'], 'GND', 'power_in')],
    width=20.32, lcsc='C49454029')

# TPS2552, current-limited power switch, SOT-23-6 DBV (tps2552.pdf pin functions, TPS2552 column).
# EN is active-low; FAULT is active-low open-drain; ILIM sets current limit (15 k <= RILIM <= 232 k)
sym('TPS2552', 'U', 'Package_TO_SOT_SMD:SOT-23-6',
    'https://www.ti.com/lit/ds/symlink/tps2552.pdf',
    'Current-limited USB power switch, 2.5-6.5 V, 1.0 A typical limit at 47 kOhm ILIM. EN active-low (logic low '
    'turns on the switch); FAULT open-drain active-low.  Soft start built in',
    left=[('1', 'IN', 'power_in'), ('3', 'EN', 'input')],
    right=[('6', 'OUT', 'power_out'), ('4', '~{FAULT}', 'open_collector'), ('5', 'ILIM', 'passive')],
    bottom=[('2', 'GND', 'power_in')],
    width=12.7, lcsc='C55266')

# TUSB320LAI, Type-C configuration channel controller, X2QFN-12 RWB (tusb320lai.pdf pin functions + figure 5-1)
sym('TUSB320LAI', 'U', 'CustomFootprints:Texas_RWB0012A_X2QFN-12-1.6x1.6mm_P0.4mm',
    'https://www.ti.com/lit/ds/symlink/tusb320lai.pdf',
    'Type-C CC logic controller, Rd/Rp/DRP (2.7-5.0 V).  Built-in dead-battery Rd (5.1 kOhm) at 0 V.  ID (pin 9) '
    'open-drain, asserted low when the port acts as source (DFP) and a device is attached.  EN_N (pin 11, active-low) '
    'disabled.  Built-in 909 kOhm VBUS_DET series resistor input (pin 4)',
    left=[('1', 'CC1', 'bidirectional'), ('2', 'CC2', 'bidirectional')],
    right=[('8', 'SCL/OUT2', 'bidirectional'), ('7', 'SDA/OUT1', 'bidirectional')],
    bottom=[('3', 'PORT', 'input'), ('4', 'VBUS_DET', 'input'), ('5', 'ADDR', 'input'), ('6', 'INT_N/OUT3', 'open_collector')],
    top=[('12', 'VDD', 'power_in'), ('11', 'EN_N', 'input'), ('10', 'GND', 'power_in'), ('9', 'ID', 'open_collector')],
    width=12.7, lcsc='C132554')

# TS3USB221, 2-channel SPDT USB 2.0 switch, DRC package (10-pin VSON)
sym('TS3USB221', 'U', 'Package_SON:Texas_DRC0010J',
    'https://www.ti.com/lit/ds/symlink/ts3usb221.pdf',
    '2-channel SPDT USB 2.0 switch.  D+/D- common (pins 7/8) muxed to 1D+/1D- (pins 1/2, S=L) or 2D+/2D- (pins 3/4, S=H).  '
    'OE high = disconnect (low = on).  Port 1 = AT32F405 native USB; Port 2 = Port B',
    left=[('1', '1D+', 'bidirectional'), ('2', '1D-', 'bidirectional')],
    right=[('3', '2D+', 'bidirectional'), ('4', '2D-', 'bidirectional')],
    top=[('10', 'VCC', 'power_in'), ('9', 'S', 'input'), ('6', 'OE', 'input')],
    bottom=[('8', 'D+', 'bidirectional'), ('7', 'D-', 'bidirectional'), ('5', 'GND', 'power_in')],
    width=12.7, lcsc='C324071')


def main():
    lib = ['kicad_symbol_lib', ['version', '20251024'], ['generator', Q('kicad_symbol_editor')],
           ['generator_version', Q('10.0')]] + [build(s) for s in SYMBOLS]
    with open(OUT, 'w') as f:
        f.write(dump(lib) + '\n')
    print(f'wrote {OUT}: {len(SYMBOLS)} symbols')


if __name__ == '__main__':
    main()

