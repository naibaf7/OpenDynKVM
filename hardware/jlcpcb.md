# Ordering OpenDynKVM at JLCPCB

What to select in JLCPCB's quote form for the 0.21.0 board, and why.  The options were worked out for the 0.12.0
order (2026-10-27/28, the only board built so far) against the quote form as it looked then
(`datasheets/Online PCB Instant Quote - JLCPCB.pdf`); the board's numbers, the parts and the stock were re-measured
for 0.21.0 on 2026-12-09.  Every measured number here comes from a tool in `tools/` (section 13 lists which), so
after a board change re-run the tool rather than trusting the text.

**Short version:** 4 layers, 1.6 mm, **stack-up JLC04161H-3313** (without the paid impedance control), standard
1 oz / 0.5 oz copper, ENIG, **epoxy filled & capped vias**, Standard PCBA on **both sides**, edge rails by JLCPCB,
**confirm parts placement**.  The quote's defaults for stack-up, via covering and placement confirmation are wrong for
this board.  Two things are open before 0.21.0 can be ordered: the **TS3USB221 is out of stock** in the package the
board uses (§8), and the **+5 V feed to the front ports** drops too much at full load (§5).  Two assembly variants:
with the Bluetooth module (`jlcpcb_bom.csv` / `jlcpcb_cpl.csv`) or without it (`*_nobt.csv`, the board works the same
minus Bluetooth).

## 1. Files

Generate them from `hardware/` on the final board (the zip and `fab/` are not in git):

```sh
uv run tools/make_fab.py [--board kvm|typeA|typeB]
uv run tools/jlc_cpl_check.py --board kvm
```

The CPL is checked mechanically (not by eye) by `jlc_cpl_check.py`: it re-computes every row with `make_fab.py`'s own
formula, then places the EasyEDA land pattern at that row and compares every pad against the board's copper pads.  It
passes the committed board: 326/326 KVM parts, at worst 0.261 mm (the MX socket SW1601, whose correction residual is
that size; a marginal PASS, not a failure), 156/156 Type A and 150/150 Type B, with the documented per-part residuals
as the tolerance.  Parts whose pad numbers differ between KiCad and EasyEDA (the USB-C connectors, the USB-A sockets,
the BOOTSEL button, the video receptacles, the boxes' side button) are checked by geometry instead of by pad number.

| Upload | File | Content |
|---|---|---|
| PCB | `kvm_gerbers.zip` (in `fab/kvm/`) | 4 copper, 2 mask, 2 paste, 2 silkscreen, outline, plated + non-plated drill, job file (with the stack-up) |
| BOM | `bom/kvm/jlcpcb_bom.csv` | 50 lines, every part with an LCSC number (with the Bluetooth module) |
| CPL | `bom/kvm/jlcpcb_cpl.csv` | 326 parts: 258 top, 68 bottom, JLC rotation/offset corrections applied |
| BOM, no Bluetooth | `bom/kvm/jlcpcb_bom_nobt.csv` | 49 lines: the module U1701 and its passives (Fit = BT) left out |
| CPL, no Bluetooth | `bom/kvm/jlcpcb_cpl_nobt.csv` | 319 parts: 252 top, 67 bottom |

Upload one BOM/CPL pair.  Without the module the firmware finds no module at boot and offers no wireless
(design.md §16); the module's pads and its antenna keep-out stay bare.

## 2. What JLCPCB will see

From `uv run tools/fab_facts.py`:

| Item | Value |
|---|---|
| Outline | 120 x 80 mm; one internal cut-out, the key LED D1601's, 3.63 x 3.23 mm overall |
| Copper | L1 signals + GND pour, L2 GND plane, L3 +3V3 plane with an I-shaped +5 V band split off: top and bottom edge strips and a 3.5 mm spine down the middle (§5), L4 signals + GND pour |
| Tracks | 4065 segments, 0.15-1.39 mm wide |
| Rules | clearance >= 0.15 mm, copper to board edge >= 0.5 mm, except D1601's pads: 0.2 mm from their own cut-out (custom rule in `kvm.kicad_dru`) |
| Vias | 1089, all through, 0.6 mm pad / 0.3 mm drill, tented both sides in the gerbers; 36 of them sit in the exposed pads of U601, U801, U901 and U1001 (§6) |
| Plated holes | 16 x 0.95 mm and 8 x 2.3 mm (USB-A); 8 slots 0.6 x 1.2 mm and 8 slots 0.6 x 1.7 mm (USB-C shells) |
| Non-plated holes | 26: 4 x 3.2 mm (M3), the MX switch and socket (4.0, 2 x 1.75, 2 x 3.05 mm), 8 x 0.65 mm (USB-C pegs), 9 x 0.99 mm (guide holes of the three Tag-Connect SWD pads J601, J1101, J1201) |
| Edges | the USB-C bodies reach 0.05 mm past the north edge; the USB-A bodies end 0.16 mm and the six side LEDs D1602-D1607 (bottom side) 0.45 mm inside the south edge; the Bluetooth module's antenna end (top side) 0.45 mm inside the east edge; no other part within 0.5 mm |
| Through-hole parts | 4 x USB-C (4 shell legs each), 4 x USB-A (6 pins each): JLC solders these by hand, for a separate fee |

## 3. PCB options

| Option | Select | Why |
|---|---|---|
| Base material / layers | FR-4, 4 | |
| Dimensions | as detected (120 x 80) | shows 120 x 90 once PCBA adds the edge rails |
| PCB qty | 5 | the minimum |
| Product type | Industrial/Consumer electronics | |
| Different design / delivery format | 1 / Single PCB | JLC adds the rails for assembly (§7) |
| PCB thickness | **1.6 mm** | the stack-up, the USB-A legs and the hot-swap socket assume it |
| Colour / silkscreen | any / white | colour has no technical effect here |
| Material type | FR4 TG135, or TG155 | TG135 is fine; TG155 adds margin for two lead-free reflow passes (the quote shows any surcharge).  Any FR-4 keeps the pairs in spec (§4) |
| Surface finish | **ENIG**, 1 U" | flat pads for the 0.4 mm pitch QFN-80 (RP2354B) and WQFN-12 (TS3USB3031); HASL is uneven at that pitch.  2 U" buys nothing here |
| Outer / inner copper | **1 oz / 0.5 oz** (standard) | what JLC04161H-3313 is built with; 1 oz inner would take only about 25 mV off the +5 V band (§5): not needed |
| Specify layer sequence | **Yes** | L1 `kvm-F_Cu.gtl`, L2 `kvm-In1_Cu.g1` (GND), L3 `kvm-In2_Cu.g2` (+3V3, +5 V band), L4 `kvm-B_Cu.gbl` |
| Specify stackup | **Yes: JLC04161H-3313** | the USB impedance depends on it (§4) |
| Impedance control (+$30) | No | the stack-up keeps the pairs in spec without it; it would only narrow the spread (§4) |
| Via covering | **Epoxy Filled & Capped** | §6; Tented is the cheaper fallback |
| Via plating method | Not specified | |
| Min via hole size / diameter | 0.3 mm / (0.4/0.45 mm) | the cheapest tier; every via is 0.3 mm drill / 0.6 mm |
| Board outline tolerance | +-0.2 mm (regular) | |
| Confirm production file | Yes (optional) | lets you see JLC's edited files before they build; worth it with a chosen stack-up and filled vias |
| Mark on PCB | Remove mark | no order number on the silkscreen; no extra cost shown in the quote |
| Electrical test | Flying probe fully test | |
| Gold fingers, castellated holes, press-fit, edge plating, blind slots, UL marking, backdrill, humidity card | No | |

**PCB remark** (paste as is; it names the stack-up without asking for the impedance-control service):

> Stack-up JLC04161H-3313.  USB differential pairs are 0.15 mm wide with a 0.15 mm gap on L1 (reference L2) and L4
> (reference L3), designed for 90 ohm on this stack-up.  The vias in the exposed pads of U601, U801, U901 and U1001 are
> intentional (epoxy filled & capped).  D1601's pads are 0.2 mm from its internal cut-out by design.

## 4. Stack-up and impedance

JLC04161H-3313, 1.6 mm.  The board file carries it (KiCad Board Setup -> Physical Stackup, from `gen_pcb.py`
`STACKUP`, and the name in the title block), and so does `kvm-job.gbrjob` in the gerber zip.  JLC still takes the
stack-up from the quote form, so select it there as well.

| Layer | Thickness | |
|---|---|---|
| L1 copper | 0.035 mm | F.Cu, signals |
| 3313 prepreg | 0.0994 mm | Er 4.1 |
| L2 copper | 0.0152 mm | In1.Cu, GND |
| Core | 1.265 mm | |
| L3 copper | 0.0152 mm | In2.Cu, +3V3 and the +5 V band |
| 3313 prepreg | 0.0994 mm | Er 4.1 |
| L4 copper | 0.035 mm | B.Cu, signals |

The USB High-Speed pairs are 0.15 mm wide with a 0.15 mm gap, on L1 over L2 and on L4 over L3.  USB 2.0 needs
76.5-103.5 ohm differential (90 +-15 %) and 21-39 ohm common mode (30 +-30 %).  From
`uv run tools/zsolve.py --corners`, a 2D field solve on the stack-up read from the board:

| Case | Differential | |
|---|---|---|
| **Nominal** | **89.5 ohm** (common mode 28.7) | in spec |
| Etched width -/+10 % (pitch fixed, so the gap moves the other way) | 95.3 / 84.1 | in spec |
| Etched width -/+20 % | 101.5 / 79.0 | in spec |
| Prepreg -/+10 % | 85.7 / 92.9 | in spec |
| Er 3.9 / 4.3 | 91.2 / 87.9 | in spec |
| Mask 0 / 20 um | 94.0 / 87.7 | in spec |
| Plated copper 45 um | 87.1 | in spec |
| Trapezoidal etch (top 25 um narrower) | 92.9 | in spec |
| All of them combined, root-sum-square, width +-10 % / +-20 % | 82.1-98.4 / 77.8-103.3 | in spec |
| Every tolerance the same way at once, width +-10 % / +-20 % | 105.6 / 75.8, 112.6 / 71.1 | out of spec |
| **The same pair on JLC04161H-7628** (0.2104 mm prepreg, Er 4.4) | **107.1** (common mode 44.1) | out of spec |

The tolerance ranges are typical fabrication values (`zsolve.py` `TOL`), not JLC guarantees.  What the table decides:

- **Specify the stack-up.**  On the thicker 7628 build, which is what a 4-layer order without a chosen stack-up can
  get, every board is out of spec in both modes.
- **Skip the paid impedance control (+$30).**  Every tolerance on its own and their realistic combination stay inside
  USB's window.  Only the case where every tolerance goes the same way at once leaves it.  The service adjusts the
  width for JLC's etching and measures test coupons, typically to +-10 % (about 81-99 ohm here).  Worth it for a
  production run, not for a prototype; the High-Speed passthrough test on the first boards is the real check.
- Before ordering, run JLC's impedance calculator (link next to the option): JLC04161H-3313, outer layer,
  differential, 0.15 / 0.15 mm.  Expect about 90 ohm.

## 5. Copper weight and the +5 V feed

Standard 1 oz outer / 0.5 oz inner is what JLC04161H-3313 is built with.  The router sizes every power track for the
copper of the layer it runs on (`route.py` `RAIL_LW`, from the board's stack-up): a track on the 0.5 oz In2.Cu is
2.3 x its outer width, capped at 1.39 mm.

**The power path** is three TPS2121 in a cascade: U501 picks PC1 or PC3 (`5V_L`), U502 picks PC2 or PC4 (`5V_R`),
U503 picks `5V_L` or `5V_R` onto `+5V`.  From `+5V` an I-shaped In2.Cu band (`route.py` `PERIMETER_5V`) carries the
current: a 3.5 mm spine down the board's middle (x 158-167) from the top strip past U503 to the bottom strip, a
1.5 mm strip along the top edge for the loads near the rear connectors (the 3.3 V buck among them) and a 2 mm strip
along the bottom edge for the four front port switches U1303 / U1403 / U1802 / U1503.  U503's output reaches the spine
through 0.6 mm of F.Cu, widening to 0.8 mm, and three vias (`route.py`, the planned U503 output lane).

The spine splits the In2.Cu +3V3 plane into a west and an east half.  Two B.Cu bridges join them (`route.py`
`PLANE_BRIDGES`), each a pair of 0.6 mm tracks between four vias: one under the BOOTSEL key (x 155.9-163.5, y
104.9 / 106.1) and one between the Mouse and Aux 1 USB-A shells (x 156.9-163.1, y 174.0 / 175.2).

**The drop, modelled.**  `dc_drop.py` treats a layer with a zone of the net as a sheet: the band exactly as KiCad
filled it (the rings around the holes, the antipads) in 0.1 mm cells of 1.13 mOhm per square (15.2 um), tied to the
F.Cu / B.Cu stubs through the vias.  Halving the cells changes the result by under 1 %.  At the USB-rated load, the four
port switches at 0.5 A and the 3.3 V buck U504 at 0.4 A (2.4 A out of U503):

    uv run tools/dc_drop.py +5V U503.1,U503.8 U1303=0.5 U1403=0.5 U1802=0.5 U1503=0.5 U504=0.4 --png 5v.png

| +5 V, U503 -> | Keyboard U1303 | Mouse U1403 | Aux 1 U1802 | Aux 2 U1503 | buck U504 |
|---|---|---|---|---|---|
| as built (I band, 0.5 oz inner) | **73 mV** | **65 mV** | **87 mV** | **79 mV** | 12 mV |
| 1 oz inner (`--inner 30`) | 46 mV | 42 mV | 61 mV | 53 mV | 10 mV |
| 0.21.0 before, a 1.5 mm C band round the left edge | 253 mV | 309 mV | 347 mV | 352 mV | 53 mV |

The sheet costs 55 mV of the drop and 105 mW of the 151 mW lost; it carries at most 0.73 A per mm of width (99th
percentile), 1.36 A/mm at the corner where the spine meets the bottom strip.  The hottest copper is U503's 0.6 mm
neck, 0.9 mm long at 2.4 A (114 A/mm2; 23 K on IPC-2221's external chart, which assumes a long track).  At a typical
load (Keyboard and Mouse 0.1 A, Aux 1 and Aux 2 0.3 A, buck 0.3 A: 1.1 A) +5 V loses 22-44 mV.

**At the ports**, from a 5.00 V source at the USB-rated load (2.4 A), with typical on-resistance at 25 C:

| Step | Drop |
|---|---|
| PC VBUS copper, USB-C -> U501 / U502 (`dc_drop.py VBUS_PC1 J101 U501.7=2.4`, likewise PC2, PC3, PC4) | 29-47 mV (PC3 29, PC4 39, PC2 45, PC1 47) |
| TPS2121 U501 or U502, 2.4 A x 56 mOhm (tps2121.pdf, RON) | 134 mV |
| `5V_L` / `5V_R` copper -> U503 (`dc_drop.py 5V_L U501.1,U501.8 U503.7=2.4`) | 65-95 mV (5V_L 65, 5V_R 95) |
| TPS2121 U503, 2.4 A x 56 mOhm | 134 mV |
| **+5 V, U503 -> port switch (the table above)** | **65-87 mV** |
| TPS2553, 0.5 A x 85 mOhm (tps2553.pdf, rDS(on), DBV) | 43 mV |
| VBUS copper, port switch -> USB-A (`dc_drop.py VBUS_KB U1303.6 J1301=0.5`, likewise the others) | 3-23 mV (Keyboard 3, Aux 2 7, Mouse 8, Aux 1 23: a detour) |
| **Port voltage** | **4.52 V (PC3 -> Mouse) to 4.44 V (PC2 -> Aux 1)** |

**Usable, not to spec at the full rated load.**  USB asks for 4.75 V at a port (4.40 V for a low-power port); at
2.4 A the ports get 4.44-4.52 V, above the low-power limit.  The two TPS2121 stages are 268 mV of the 0.48-0.56 V
chain and the +5 V net about 15 %, so 1 oz inner copper would gain only about 25 mV (and its 0.092 mm prepreg would
lower the USB pairs to 87.0 ohm nominal, `zsolve.py --corners --prepreg 0.092`).  At the typical load the ports get
4.80 V (PC3 -> Mouse) to 4.73 V (PC2 -> Aux 1).  The power path's tracks (PC VBUS, `5V_L` / `5V_R`) are 0.6 mm
(`route.py` `POWER_CURRENT` 2.24 A): at 2.4 A, one PC feeding every port, 114 A/mm2, about 23 K on IPC-2221's
external chart.  0.66 mm (2.4 A, 20 K) did not route in the power block (2026-12-10).

Measure the port voltage under load on the first boards, at the Aux 1 port (the lowest) and the Mouse port.

0.12.0 (built) has no band: its +5 V is an ordinary track from one TPS2121 to three port switches, and `dc_drop.py`
measured 54-85 mV on it at the same load, 4.71-4.74 V at the ports.

## 6. Vias in the exposed pads

The RP2354B (U601) and the three USB2514B hubs (U801, U901, U1001) each have 9 vias (3 x 3, 0.3 mm) in their exposed
pad, and each via sits inside one of the footprint's 9 paste openings; there is no room between the openings
(`fab_facts.py`: "via-in-pad  36 vias ... paste on the pad").

| Via covering | Effect |
|---|---|
| **Epoxy Filled & Capped** (recommended) | the vias are filled and plated over, so the exposed pads are flat and keep their paste.  Applies to all 1089 vias; extra cost on 4 layers (the quote shows it) |
| Tented | the gerbers' default.  Paste in the open pad flows into the vias during reflow: less solder under the four chips, possible voids |
| Plugged / Untented | meant for vias outside pads; no advantage here |

The decoupling caps on the bottom side have their GND stubs to these vias, but no via sits in a bottom-side pad.

## 7. Assembly options (PCBA)

| Option | Select | Why |
|---|---|---|
| PCBA type | **Standard** | double-sided assembly (Economic has been one side only) |
| Assembly side | **Both sides** | 68 parts on the bottom, 67 without the Bluetooth module (§9) |
| PCBA qty | 5, or 2 | 2 is the minimum; assembling 2 and keeping 3 bare boards cuts the parts cost of a first prototype |
| Edge rails / fiducials | **Added by JLCPCB** | the board has no fiducials, and the connectors sit flush with both long edges (§2).  JLC adds two 5 mm rails (120 x 90 mm) |
| Confirm parts placement | **Yes** | a JLC engineer checks the placement before production; the bottom rows use a derived rotation convention (§9) |
| Stencil storage / fixture storage | No | |
| Parts selection | By customer (self-service) | the BOM carries LCSC numbers |
| Bake components, board cleaning, conformal coating, nitrogen reflow, special stencil | No | |
| Packaging | Antistatic bubble film | |
| Depanel boards & edge rail | your choice | without it you snap the rails off.  Take care next to the flush USB-C and USB-A bodies |
| Flying probe test / function test (PCBA) | No | the bare board is already flying-probe tested |
| Photo confirmation | optional | |
| Solder paste | High temp. | lead-free, both sides |
| Assembly remark | Yes, text below | |

**Assembly remark** (paste as is):

> Bottom side: D1601 (SK6812MINI-E, reverse mount: lens side down into the board cut-out, facing the top side; seen
> from the bottom, pin 1 (GND) is at the lower left), SW1601 (MX hot-swap socket, rotation 180 in the CPL: its curved
> side wraps round the switch's 4 mm centre hole, which must stay unobstructed) and D1602-D1607 (side-emitting LEDs
> along the south edge, light towards the edge).  Please confirm them in the placement check.

## 8. Parts and stock

From `uv run tools/jlc_stock.py` on 2026-12-09, for 5 assembled boards with the Bluetooth module:

| Part | LCSC | Need | Stock | |
|---|---|---|---|---|
| **TS3USB221DRCR** (U404 S_PC, U701 S_RP; VSON-10 3 x 3 mm) | C324071 | 10 | **0** | **blocks the order** |
| TS3USB3031 (U1302, U1402, U1502) | C2652459 | 15 | 40 | thin (below 10 x the need) |
| AT32F405CCT7 (U1101, U1201) | C47115471 | 10 | 70 | thin |
| 150 uF (port bulk) | C5246525 | 20 | 2198 | |
| SK6812 side LED (D1602-D1607) | C5378721 | 30 | 2239 | |
| 12 MHz crystal | C20625731 | 15 | 2339 | |
| USB-A receptacle | C2798029 | 20 | 2482 | |
| TLV73311 | C2865431 | 5 | 2537 | |
| ESP32-MINI-1-N4 (U1701, Bluetooth variant only) | C2980305 | 5 | 2946 | |
| the other 41 lines | | | 3140+ | |

29 of the 50 lines are Extended parts (28 of 49 without the module); JLC charges a loading fee per Extended line
(shown in the quote).  Stock is not reserved until the order is paid, so re-run the tool right before ordering, or buy
the thin lines into your JLC parts inventory together with the blocking one.

Ways round the TS3USB221:

- **The UQFN package.**  The TS3USB221A in the 1.5 x 2 mm RSE package (TS3USB221ARSER, C128396) had 77 108 in stock
  on 2026-12-09, the TS3USB221 RSE (C130085) 3217.  It needs a footprint change and a re-route round U404 and U701;
  check the RSE pinout against the DRC one (`datasheets/ts3usb221.pdf`) before swapping.
- **JLC global sourcing / parts pre-order:** buy 10 into your JLC parts inventory, wait for them to arrive, then order
  the PCBA.
- **Consign:** buy the chips elsewhere and ship them to JLC.
- **Fit them by hand:** order with U404 and U701 marked "do not place".  Without U701 the RP2354B has no USB path at
  all, so the board cannot be flashed until they are fitted.

The TS3USB3031 had 0 in stock on 2026-11-09 (82 when 0.12.0 was ordered); the same ways apply if it runs out again.  If the RP2354B runs out (it had 0 on 2026-10-28): the same ways (ask for stepping A4 if you have the
choice; A2 works on this board too, analysis.md finding 14), or fit U601 by hand, a 0.4 mm pitch QFN-80 with an
exposed pad (easier with filled vias, §6).  The RP2350B (C42415655) is not a drop-in: it has no in-package flash and
would need a QSPI flash chip and a re-layout around the MCU.

**USBLC6-2SC6 replacement.**  The design keeps ST's USBLC6-2SC6 (C7519): 8 on the KVM (U101-U401, U1301, U1401,
U1501, U1801), 2 on each extension box (U103, U803), so 10 per KVM + Type B panel.  When C7519 is short (2026-12-11:
global sourcing only, about $0.70 a piece), swap it in JLC's BOM step for **TECH PUBLIC USBLC6-2SC6, C2827654** (about
$0.02-0.04, tens of thousands in stock); the schematic and the files stay as they are.  Checked against its datasheet
(`datasheet.lcsc.com`, C2827654): same SOT-23-6 package and land pattern, same pinout (1/6 I/O1, 3/4 I/O2, 5 VBUS,
2 GND), 5 V stand-off, 6 V breakdown, 12 V clamp at 6 A, +/-30 kV ESD contact and air, 0.35 pF typ / 0.5 pF max I/O to
I/O, USB 2.0 named as an application.  It gives no I/O-to-GND capacitance (ST: 3.5 pF max); for this two-diode array
that is about twice the I/O-to-I/O figure, about 1 pF, so it also suits the box's high-speed Port A (U103, OTGHS1).
Its marking is UL26.  Keep the CPL rotation: the pin 1 corner is the same, but confirm it in JLC's placement check.

## 9. The bottom side

68 parts with the module, 67 without (`fab_facts.py`, "assembly"): 44 x 100 nF 0402 under their supply pins (the
RP2354B, the AT32s, the hubs), 16 0402 resistors (the low sides of the six TPS2121 OV dividers R309, R409, R502, R504,
R524, R526; the TPS2121 CP2 / PR1 resistors R506-R516; the hub's RBIAS R801; the buck's feedback R527 / R528; with the
module R1702), the key LED D1601, the MX hot-swap socket SW1601 and the six side LEDs D1602-D1607.  No part heavier
than the socket is on the bottom.

`make_fab.py` writes the bottom rows with the convention of kicad-jlcpcb-tools: the rotation of a flipped footprint
is `180 - phi + theta`, and the part offset is mirrored in x.  In JLC's placement preview, check:

- **D1601** sits in its cut-out with its pin 1 on the footprint's pin 1, lens towards the top side.  The datasheet's
  side view has the leads mid-body (0.84 mm lens cup on one side, 0.94 mm on the other), and our pads match the pins
  only with the lens side in the cut-out.  JLC's bottom preview is seen from below, so it shows the LED's back: pin 1
  (GND, the chamfered pad) at the lower left, the datasheet's "bottom view".  Lens-down, GND would be at the lower
  right.  The lens circle in the preview is part of the land-pattern drawing, not the direction it faces.
- **SW1601**: the socket's curved side must wrap round the switch's 4 mm centre hole, the straight side away from it,
  and the centre hole stays unobstructed.  Its pads are point-symmetric, so matching pads cannot see a 180 degree
  error: JLC's first preview for 0.12.0 (2026-10-28) had it turned, the straight side 0.86 mm from the switch centre
  and over the hole.  `jlc_align.py` `BODY_ROT` now turns it (CPL rotation 180, same position: the turn is about the
  pads' centre of symmetry, so barrels and tabs stay where they were).  JLC's land pattern for the socket is 0.51 mm
  wider than ours, so its tabs may look 0.26 mm off our pads on each side while the part is centred.  That is
  expected: do not let it be "corrected" off-centre.
- **D1602-D1607** along the south edge: lens towards the edge, pads away from it.
- A few of the 44 caps, to confirm the bottom transform in general.  They are not polarized, so any 180 degree error
  there is harmless.

On the top side, also check **U1701** (Bluetooth variant, ESP32-MINI-1): the module's antenna end (the end with no
pads under it) at the east board edge, 0.45 mm inside it, over the bare antenna keep-out; pin 1 (GND) is the east end
of the pad row along the module's north side, next to the antenna.  Our footprint is JLC's own land pattern for
C2980305, so it needs no rotation or offset correction (`jlc_corrections.json`).

## 10. Fitted after delivery

The MX switch (5-pin PCB-mount preferred, with an LED window or clear housing) and a translucent or shine-through 1u
keycap plug into SW1601 by hand; see design.md, "Key parts".  For bring-up, also have a Tag-Connect TC2030-IDC-NL
cable and an SWD probe (a Pico 2 running `debugprobe`), in case flashing the AT32s over SPI fails (J1101, J1201; J601
is the RP2354B's).

## 11. Price reference

The PCB-only quote of 2026-10-27 for 0.12.0, 5 boards, made with "Specify Stackup: No" and Plugged vias (the same
outline and layer count as 0.21.0):

| Item | Price |
|---|---|
| Engineering fee | $25.00 |
| Surface finish (ENIG) | $17.80 |
| Board | $6.70 |
| **PCB total** | **$49.50** (3-4 day build; 2-3 days +$66.20) |
| Shipping, DHL Express | about $23.40 |

The stack-up, filled vias, assembly, through-hole soldering, parts and Extended-part fees are not in it.

## 12. Checklist

Before ordering:

1. Decide the +5 V feed (§5) and the TS3USB221 (§8).
2. Run the chain in `README.md` on the final board.  DRC with schematic parity, `check_copper.py`, `check_spacing.py`,
   `check_aux.py` and `check_usb_si.py` must be clean, and the `dc_drop.py` legs of §5 near the table's.  Then run
   `make_fab.py` and `jlc_cpl_check.py`.
3. Check JLC's impedance calculator result for 0.15 / 0.15 mm on JLC04161H-3313 (§4).
4. Re-run `tools/jlc_stock.py` (§8).
5. Choose the variant (§1: with or without the Bluetooth module), upload the gerbers and that BOM/CPL pair; set §3 and
   §7, paste the two remarks.
6. In the placement preview, check D1601, SW1601, D1602-D1607, U1701 (with the module) and a few bottom caps (§9).
7. Expect DFM questions about the vias in pads, D1601's 0.2 mm edge clearance and the flush connectors at the rails;
   the remarks answer them.

On the first boards (DEVELOPMENT.md, the 0.21.0 bring-up checklist): pull the powering PC's cable under load and
watch the TPS2121 cascade hand over, measure the 5 V input current and the port voltage under load at the Keyboard
and Aux 2 ports (§5), and run the High-Speed passthrough test on PC1 and PC2.

## 13. Where the numbers come from

Run from `hardware/`; each tool prints what it measured from the board file, the BOM or JLC's parts library.

| Section | Command | What it gives |
|---|---|---|
| §2, §6, §9 | `uv run tools/fab_facts.py` | outline and cut-outs, stack-up, zones, track widths, design rules, vias and vias in pads, holes by size and owner, parts at the edges, parts per side, through-hole parts |
| §1 | `uv run tools/jlc_cpl_check.py --board kvm` | every CPL row against the board's copper pads |
| §4 | `uv run tools/zsolve.py --corners` (about 3 min) | the pair's differential and common-mode impedance on the board's stack-up, each fab tolerance, their spread, the stacked worst cases and the 7628 build |
| §5 | `uv run tools/dc_drop.py +5V U503.1,U503.8 U1303=0.5 U1403=0.5 U1802=0.5 U1503=0.5 U504=0.4 --png 5v.png` | the +5 V band to the port switches, with a voltage map |
| §5 | `uv run tools/dc_drop.py VBUS_PC1 J101 U501.7=2.4` (PC2: `J201 U502.7`, PC3: `J301 U501.2`, PC4: `J401 U502.2`) | a PC's feed into its side's TPS2121 |
| §5 | `uv run tools/dc_drop.py 5V_L U501.1,U501.8 U503.7=2.4`, `... 5V_R U502.1,U502.8 U503.2=2.4` | the side muxes into U503 |
| §5 | `uv run tools/dc_drop.py VBUS_KB U1303.6 J1301=0.5` (Aux 1: `VBUS_A1 U1802.6 J1801`) | a port leg |
| §5 | `uv run tools/zsolve.py --corners --prepreg 0.092` | the pair on JLC's 1 oz-inner 3313 build |
| §8 | `uv run tools/jlc_stock.py [--boards N]` (network) | stock, part class and need per BOM line; exits 1 if a line blocks the order |
| §1, board checks | the chain in `README.md` | DRC, ERC, parity, copper, spacing, SI |

The datasheet values in §5 are typical at 25 C: TPS2121 RON 56 mOhm (`datasheets/tps2121.pdf`, ON-RESISTANCE) and
TPS2553 DBV rDS(on) 85 mOhm (`datasheets/tps2553.pdf`, POWER SWITCH).
