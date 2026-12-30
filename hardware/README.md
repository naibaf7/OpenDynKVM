# OpenDynKVM hardware

KiCad 10 project for the OpenDynKVM described in [../design.md](../design.md). Every KiCad file here is **generated**:
edit the generator scripts in `tools/`, not the schematic or board in eeschema / pcbnew.

| File | Made by |
|---|---|
| `KVM.kicad_sym` | `tools/gen_symbols.py` (custom symbols: AT32F405CCT7, TS3USB3031, TS3USB221, TUSB320LAI, TPS2121, TPS2553, TPS259472A, SK6812SIDE-A, ESP32-MINI-1, ESP32-S31-WROOM-1; for the switch boxes TMUXHS4612, TPS2552, PI3DPX1203B, PI3HDX12311; and THVD1406, which no board uses any more) |
| `CustomFootprints.pretty/` | `tools/gen_footprints.py` (TPS2121 RUX, TPS25947 RPW, SK6812SIDE-A and the ESP32-MINI-1 from JLC's EasyEDA land patterns, MX switch in a Kailh hot-swap socket, the OpenDynKVM logo as silkscreen from `../branding/`; for the switch boxes the TMUXHS4612, both video receptacles, both redrivers and the side button from EasyEDA too, and the TUSB320LAI by hand, which the KVM uses as well; the ESP32-S31-WROOM-1 by hand from Espressif's land pattern); the HRO USB-C footprint is copied from OpenRower |
| `kvm.kicad_sch` | `tools/gen_schematic.py`: the whole netlist, block by block |
| `kvm.kicad_pcb` | `tools/gen_pcb.py` (placement), then `tools/route.py` (routing, planes) |
| `bom/<name>/`, `fab/<name>/`, `<name>_gerbers.zip` | `tools/make_fab.py` |
| `kvm_schematic.pdf` | `kicad-cli sch export pdf` |
| `tools/models_3d.json`, `3dmodels/` | `tools/fetch_3d.py`: 3D models for the parts KiCad's 3D library has none for (EasyEDA's, the ones JLC's preview shows) and the MX switch and keycap; the JSON says where each goes on its footprint (`gen_pcb.py` puts them there), the STEP files are a local cache, not in git |
| `render/` | `tools/render_3d.py [--board NAME]`: a board raytraced by KiCad, top, bottom and at an angle from the front and the rear; local only, but for `kvm-front-readme.png`, `typeA-front-readme.png` and `typeB-front-readme.png`, the README's pictures (256 colours, at most 256 KB each) |
| `case/` | The 3D-printable cases, the KVM's and one for both switch boxes (`case/box/`): `case/board_facts.py` (KiCad's Python) writes `case/board.json` and with `--boxes` `case/box/type{A,B}.json`, `case/gen_case.py` and `case/gen_box_case.py` (their own environment: build123d) the STEP and 3MF files, `case/fit_check.py` checks them against the boards' 3D models ([case/README.md](case/README.md)) |

**The switch boxes.** Two more boards use the same tools: the 3:1 Type B box (`typeB/board.py` → `typeB.kicad_sch`,
`typeB.kicad_pcb`) and the 3:1 Type A box (`typeA/board.py` → `typeA.*`). Each board module's docstring holds its
design notes, and both share one AT32F405 pin map and one firmware (`../firmware/at32-box`, the LINK bus in
[../link-protocol.md](../link-protocol.md)). Everything the two share lives in `extension_base.py` - the outline, the
receptacle pitch, both muxes, the mounting holes, the whole east half (USB-C port macros with their USBLC6, power court:
`east_placement`; the AT32 court with its crystal: `at32_placement`; Port A on the AT32's OTGHS1, Port B on its OTGFS1,
no switch) and the router's plan for those parts - so a shared part sits in one place on both boards.
`tools/route.py --board NAME --live` routes them (box mode: the board's `route_spec()` - planned lane waypoints, planned
copper, planned tie vias, and on Type A the lane reversal laid whole as `planned_lanes`). Both are double-sided
assemblies: the decoupling caps of the dense ICs (the redriver, the AT32, both muxes, the USB-C port macro parts and the
LED buffer) are flipped to B.Cu under or beside their pins (`PIN_CAP_CHIPS`; the pairing gen_pcb writes for the router
is `tools/build/pin_caps_NAME.json`, one per board), and the AT32's passives sit beside it. `tools/check_aux.py` checks
the KVM only. `tools/check_lanes.py --board NAME` counts what a placement asks of the high-speed routing (lanes
that cross, pairs that need a twist): 0 on Type B; on Type A the 24 leg crossings and 4 twists of the lane reversal
between MUX 1 and the redriver (`typeA/board.py`, CABLE ORIENTATION), plus a straight-line artifact at MUX 2's corner
pin. Their chain takes `--board`:

```sh
uv run tools/gen_symbols.py && uv run tools/gen_footprints.py
uv run tools/gen_schematic.py --board typeB
kicad-cli sch erc typeB.kicad_sch                                # expect 0 violations
kicad-cli sch export netlist --format kicadsexpr -o /tmp/typeB.net typeB.kicad_sch
uv run tools/check_netlist.py /tmp/typeB.net --board typeB
uv run tools/gen_pcb.py --board typeB
uv run tools/check_spacing.py --board typeB
uv run tools/check_lanes.py --board typeB
kicad-cli pcb drc --schematic-parity typeB.kicad_pcb            # unrouted: only silkscreen warnings beyond the
                                                                 # unconnected items
uv run tools/jlc_align.py --board typeB && uv run tools/fetch_3d.py --board typeB && uv run tools/gen_pcb.py --board typeB --models
```

Checks that run on `kvm.kicad_pcb`: `tools/check_spacing.py` (courtyards, pad gaps, board edges),
`tools/check_aux.py` (every auxiliary passive sits on the side of the chip pin it serves),
`tools/check_copper.py` (copper conflicts, independent of the DRC: clearance between nets on tracks and vias,
dead-end stubs, copper that reaches the same point twice (a doubled route), and per differential pair the line-to-line
gap, skew, via count and stubs) and
`tools/check_usb_si.py` (the same pairs judged *as a channel*: per-lane length and skew in mm and ps, how much of
each link actually runs coupled versus as two single lines, split runs against the documented budgets, paired versus
unpaired vias, the layers used, and long parallel runs beside non-USB copper).

Faults found after ordering, with their workarounds and the fix for the next board: [errata.md](errata.md).

Order diagnostics - the evidence behind [jlcpcb.md](jlcpcb.md); each prints what it measured:
`tools/fab_facts.py` (outline, stack-up, rules, vias and vias in pads, holes, parts at the edges, parts per side),
`tools/zsolve.py [--corners]` (2D field solve of the USB pair on the board's stack-up, with fab tolerances and the
7628 build), `tools/dc_drop.py NET SOURCE SINK=AMPS ...` (DC drop and per-segment current of a power net's copper)
and `tools/jlc_stock.py [--boards N]` (JLC stock and part class for every BOM line; needs network).
`tools/xtal_report.py` reviews every crystal the same way: its chip and load caps, distance and routed length to the
chip's pins, vias and layers, foreign copper in its courtyard and foreign tracks running alongside its nets.

Budgets: the intra-pair skew budget is **1.2 mm = 8 ps** at 6.7 ps/mm (`check_usb_si.py` `SKEW_MAX`, shared by
`check_copper.py` `PAIR_SKEW_MAX`).  That is 0.4 % of a 480 Mb/s bit and about six times tighter than the ~50 ps USB
2.0 high-speed app notes allow; 0.75 mm (5 ps) is more than the board-spanning pairs can meet.  Every pair keeps the
strict 0.15 mm gap (`check_copper.py` `WAIVED_PAIRS` is empty).

## Regenerating

Run everything from this folder, with uv ([DEVELOPMENT.md](../DEVELOPMENT.md), "Python scripts", sets it up once):

```sh
uv run tools/gen_symbols.py
uv run tools/gen_footprints.py               # needs network for parts not in tools/easyeda_cache/ (a local cache,
                                             # not in git: a fresh clone fetches them once)
uv run tools/gen_schematic.py
kicad-cli sch erc kvm.kicad_sch              # expect 0 violations
kicad-cli sch export netlist --format kicadsexpr -o /tmp/kvm.net kvm.kicad_sch
uv run tools/check_netlist.py /tmp/kvm.net   # the KiCad netlist must equal the generator's pin map, and every USB
                                             # pair keeps D+ on D+ end to end, through the switches (errata.md E1)
uv run tools/gen_pcb.py --force              # --force discards the routing
uv run tools/check_spacing.py                # courtyards, pad gaps, edges
uv run tools/check_aux.py                    # every auxiliary part is on the side of the pin it serves
uv run tools/check_copper.py                  # shorts, stubs, doubled copper, unconnected nets, pair geometry
                                              # under each HS pair (independent of the DRC; passes the committed board)
uv run tools/check_usb_si.py                  # USB as a channel: per-lane length/skew (mm and ps), coupled vs split
                                              # length, split runs vs the documented budgets, paired vias, aggressors
uv run tools/jlc_align.py                    # after adding a part: JLC rotation/offset corrections
uv run tools/route.py --live                 # USB pairs, planes, power, signals (log: tools/route.log);
                                             # --live: watch all layers at http://localhost:8765/
                                             #   the Marks panel lists the router's problem areas (a lane with no
                                             #   way through, where a twist went, where a centre line U-turns);
                                             #   click one to jump to it.  The same spots are in the log.
                                             #   ROUTE_ONLY_PAIRS=H0_MS_DP (comma list of P or N net names)
                                             #   routes that link alone - with --pairs-only about 1.5 min in all
                                             #   instead of 20, same lanes and vias - and ROUTE_DUMP_PAIR=H0_MS_DP
                                             #   (or all) prints its centre runs and both offset lines as they
                                             #   are laid.  Neither changes a full run.
kicad-cli pcb drc --schematic-parity kvm.kicad_pcb
uv run tools/dc_drop.py VBUS_KB U1303.6 J1301=0.5   # DC drop of a power net (jlcpcb.md §5); a zone (+5V's
                                             # In2.Cu band) is solved as a sheet, --png maps its voltage
uv run tools/make_fab.py [--board NAME]      # JLC BOM + CPL (corrections applied), gerbers, drill; a
                                             # bom/<name>/ and fab/<name>/ per board (kvm, typeA, typeB);
                                             # kvm also gets jlcpcb_*_nobt.csv without the Bluetooth module
                                             # (Fit = BT, design.md §16)
uv run tools/jlc_cpl_check.py [--board NAME]  # re-check the CPL against the board: placement and
                                             # every pad against the EasyEDA land pattern (see jlcpcb.md)
uv run case/board_facts.py                   # the case: what it needs from the board, into case/board.json
uv run case/gen_case.py                      # then the case itself; it checks the board's parts against it first
uv run case/fit_check.py                     # and against the board's 3D models (kicad-cli export)
uv run case/board_facts.py --boxes           # the same for the switch boxes' shared case (case/box/)
uv run case/gen_box_case.py && uv run case/fit_check.py --boxes
uv run tools/fetch_3d.py                     # after adding a part (and jlc_align.py): 3D models KiCad lacks, into
                                             # 3dmodels/ and tools/models_3d.json (network for new ones)
uv run tools/gen_pcb.py --models             # put them on the board; touches nothing else, routed or not
uv run tools/render_3d.py                    # render/kvm-{top,bottom,front,rear}.png (--quick: basic quality;
                                             # --board typeA / typeB: the switch boxes, render/typeA-*.png ...)
```

**3D models and renders.** Every part has a 3D model: KiCad's 3D library (on Fedora the separate package
`kicad-packages3d`) for most, and for the eight LCSC parts it has none for (KiCad 10.0.8 ships no file for the
RP2354B's QFN-80, the TS3USB3031's WQFN-12, the HRO USB-C receptacle or the TS-1187A button, and nothing for our own
footprints) the part's EasyEDA model, placed on the KiCad footprint by EasyEDA's own placement data and the JLC
correction (`tools/fetch_3d.py` documents how, and what it was checked against).  The MX key carries its hot-swap
socket, an MX switch and a keycap drawn to the case's numbers.  After a fresh clone, `uv run tools/fetch_3d.py` fills
`3dmodels/`; then KiCad's 3D viewer (Alt+3) shows the whole board, and `tools/render_3d.py` refuses to render while a
model is missing.

`uv run tools/gen_footprints.py` regenerates the custom footprints; the OpenDynKVM logo needs `shapely` (in the
environment; without it the logo footprint is left as it is).

**Revising an ordered board (seeded routing).** A full run re-routes everything, and the router is not deterministic,
so one changed pin moves copper all over the board. To change a board that was ordered and verified, seed the run
with that board instead:

```sh
git show hw-vX.Y.Z:hardware/kvm.kicad_pcb > /tmp/seed.kicad_pcb   # the ordered board, from its tag
uv run tools/gen_pcb.py --force                                     # the placement must be the seed's
uv run python -u tools/route.py --live --seed=/tmp/seed.kicad_pcb
```

- **What it keeps:** the seed's tracks and vias stay, as fixed copper, for every net whose pads are the same as in the
  seed.
- **What it routes:** only the changed nets and their pair mates.
- **A pair whose two lines only trade places at one part** keeps the seed's lines and gets a 1.6 mm twist spliced
  into one of their straight runs, never beyond another part on the line. The site is chosen for the least skew, and
  the crossing line's S can be drawn taller or flatter than the via hop to trim it (a plain twist's 1.30 mm of skew
  came down to 0.64 mm that way). If no site has room, simple signals within 1.5 mm are cut and re-routed.
  `ROUTE_SEED_TWIST_DEBUG=1` lists each run's sites, their skew and what blocks them.
- **What it drops:** seed copper that this board's rule areas forbid, such as a via under the badge, and seed copper
  that touches a pad of a part the seed does not have; a signal that loses copper that way is re-routed.  Plane nets
  keep their copper, and their new pads get a via of their own.
- **More nets:** `--reroute=NET,NET` re-routes nets whose pads did not change, in the order given and before the
  changed nets, to clear a new net's way out of a dense pin row.  A seeded net that is not listed cannot be ripped up.
- **Moved parts:** `--move=REF,REF` lets the parts named sit elsewhere than in the seed; each is taken as a new part.
  Its own signal nets keep their seed copper except where it touches the part's old or new pads, and the router joins
  what is left to the pads where they are now, then trims the dead ends; a plane net loses its tracks to the old pads
  and the +3V3 vias they led to.  The Bluetooth module once went from the bottom to the top this way (18 s, six nets
  re-joined; dropping the module's lines entirely and routing them anew left one of the two UART lines unrouted, as did
  a full run).
- **What it refuses:** to run if any other footprint with pads moved (logos may move), and to write the board if a net
  stays unrouted.
- **Where it stops:** a new line from pins that the seed packed tightly (two pins between dense rows, nothing planned
  for them) may find no way out, and re-laying its neighbours with `--reroute` can leave one of them unrouted instead;
  the board is then routed from scratch.  Where a new line may take any free pin, try the pin with room around it
  first: the module's EN line failed in all of eight seeded runs from GPIO30 and routed at the first try, in 6 s, from
  GPIO9 (debug/v18-esp-en/).
- **Afterwards:** the same checks as after a full run.

## Conventions

- **References** are numbered per schematic block (block 5 = RP2354B: U501, C501, R501, …). Adding a part only
  renumbers its own block.
- **Placement:** `gen_pcb.py` places the main parts from its `PLACEMENT` table. Every other part is placed next to
  the IC pin it serves (decoupling capacitors on their own power pin), outside the `KEEP_FREE` corridors that the USB
  pairs need.
- **USB crossovers:** a link whose two ends have D+ on opposite sides takes `twist_at='run'` in `route.py`
  `pair_links`: it is routed as if no crossover were needed, and a 1.6 mm twist (one line crosses over, the other hops
  under it between two vias) goes into a straight stretch of its own new lines, chosen for the least skew; the crossing
  line's S can be drawn taller or flatter than the hop to trim it.  The full-speed links on 0.21.0 (RP, SVC, PC3, PC4,
  AT2_FS) are set up this way.  `ROUTE_TWIST_DEBUG=<P net>` prints the chosen site and the pair's copper.
- **Thermal spokes:** other nets keep 0.7 mm from every GND through-hole pad on the outer layers (`THT_SPOKE_ROOM`),
  so the pours reach the connectors' shield and ground pins with all their spokes (KiCad wants two).
- **Power rails and crystals:** `route.py` sizes each rail for the copper of the layer it runs on, read from
  the board's stack-up (`RAIL_LW`: 2.3 × on the 0.5 oz In2.Cu, capped at `RAIL_W_MAX` = 1.39 mm, the widest track its
  distance fields can check), and +5V for drop too (`RAIL_DROP`).  Crystal lines (`XTAL_NETS`) stay off In2.Cu; every
  other net keeps out of crystal courtyards and `XTAL_GUARD` off crystal lines, except within `XTAL_PIN_ZONE` of the
  crystal's chip.  `tools/dc_drop.py` and `tools/xtal_report.py` measure the result.
- **Key holes (0.21.0):** every USB line (`HS_NETS`, the `_DP` / `_DM` nets) keeps `HS_HOLE_KEEP` = 1.0 mm (4 ×
  `HOLE_CLR`, edge to edge, tracks and vias) off the key switch's five holes and the LED's window (`HS_HOLE_PARTS`:
  SW1601, D1601), whether it follows its lane or falls back to a free search; other nets keep the plain 0.25 mm hole /
  0.5 mm edge clearance.  The pairs that pass the key do so north of it (Hub-2's Mouse lane) or south of the LED
  (Hub-0's Keyboard and Mouse lanes), none between its holes.
- **5 V band (0.21.0):** +5V is an I-shaped plane on In2.Cu (`PERIMETER_5V` in `tools/route.py`), cut out of the 3V3
  plane: a 1.5 mm strip along the top edge, a 2.0 mm strip along the bottom edge and a 3.5 mm spine between them,
  down x 160 past BOOTSEL, east above U_M's dividers to x 165.5, south past the key's east holes and back to x 160
  between the Mouse and Aux 1 USB-A shells.  It runs round the mounting holes, the rear USB-C shield legs and the key's
  holes (cut-out + a 1.5 mm ring, `band_geometry()`), and no foreign via or In2.Cu track comes within `BAND_CLR` =
  0.2 mm of it.  Each +5V pad gets a stub to a via in its preferred piece (`attach`: the front switches down to the
  bottom strip between the USB-A bodies, U_M's output, PC3's macro and the key LED to the spine, PC4's macro and the
  buck to the top strip); pads left over are joined by the ordinary rail routing.  The spine splits the 3V3 plane in
  two; `PLANE_BRIDGES` joins the two halves at both ends of it, each with two 0.6 mm B.Cu tracks and four vias:
  under BOOTSEL (y 104.9 / 106.1) and between the Mouse and Aux 1 USB-A shells (y 174.0 / 175.2).  Parts that need vias stay off the band (U_L / U_R at y 108.4).
- **Stack-up:** JLC04161H-3313, with L1 signals, L2 GND, L3 3V3 (and the +5V band) and L4 signals. USB HS pairs are 0.15 / 0.15 mm
  (≈ 88 Ω differential over L2; confirm with JLC's impedance calculator before ordering).  The board carries it
  (Board Setup → Physical Stackup, ENIG, impedance controlled; the name in the title block) from `gen_pcb.py`
  `STACKUP`; `uv run tools/gen_pcb.py --stackup` rewrites just that on a routed board.
- **JLC assembly:** both sides, exactly the parts with an LCSC number - on the bottom the per-pin decoupling caps
  under the chips, the MX key's hot-swap socket and the SK6812MINI-E key LED (decided 2026-10-27: no BOM exclusion).
  `make_fab.py` refuses to write a CPL unless every LCSC part has a correction in `tools/jlc_corrections.json`; the
  bottom rows use the mirrored transform documented in `make_fab.py` `jlc_place` - check the polarized bottom parts
  (D1601, SW1601) in JLC's placement preview.  Every quote-form setting: [jlcpcb.md](jlcpcb.md).
- **Version and badge:** `HW_VERSION` in the board's module is the board's version (DEVELOPMENT.md "Versions"): bump
  it for every board that is ordered, and `kvm_proto::HARDWARE_VERSION` with it.  `place_badge` prints the OpenDynKVM
  logo (14 mm) in the patch south of U_L, between PC1's and PC3's parts, the version on the rear strip west of PC1's
  label, and KiCad's open source hardware logo in the board's far corner: board-only footprints LOGO1 / LOGO2, outside
  the BOM and CPL.  The OSHW logo carries a rule area that keeps vias out, so no drill cuts its print, and `route.py`
  honours it; the OpenDynKVM logo lies over tented vias (no room for a via-free 14 mm patch).  `gen_pcb.py --badge`
  re-places them on a routed board.  The logo's thinnest strokes ("KVM") are thickened to JLC's 0.15 mm silkscreen
  minimum (`gen_footprints.py` `LOGO_GAIN`).  The 0.12.0 board carries no logo, only the version in its top-left label.
- **Hand assembly:** only the MX switch and keycap, plugged into the socket afterwards.  A part with an MPN but no
  LCSC number would go to `bom/hand_assembly.csv`.

`tools/sexpr.py`, `check_netlist.py`, `check_spacing.py`, `gen_pcb.py`, `gen_schematic.py`, `jlc_align.py`,
`make_fab.py` and `route.py` started as copies of the OpenRower project's tools and were adapted here. OpenRower itself
is not modified.

## License

The board is open hardware under the [CERN-OHL-S v2](../LICENSES/CERN-OHL-S-2.0.txt): the KiCad files, the generators
that hold the design (`gen_symbols.py`, `gen_footprints.py`, `gen_schematic.py`, `gen_pcb.py`, `jlc_corrections.json`),
the BOM, CPL and schematic PDF, and the design notes. The general-purpose tools in `tools/` (router, live viewer,
checks, fabrication, solvers) are [MIT](../LICENSES/MIT.txt). The HRO USB-C footprint and the open source hardware
logo come from the KiCad library: CC-BY-SA-4.0 with the KiCad libraries exception, which leaves the board's own license
untouched. File by file:
[../REUSE.toml](../REUSE.toml).

```
Copyright 2026 Fabian Tschopp.

This source describes Open Hardware and is licensed under the CERN-OHL-S v2.

You may redistribute and modify this source and make products using it under the terms of the CERN-OHL-S v2
(https://ohwr.org/cern_ohl_s_v2.txt).

This source is distributed WITHOUT ANY EXPRESS OR IMPLIED WARRANTY, INCLUDING OF MERCHANTABILITY, SATISFACTORY QUALITY
AND FITNESS FOR A PARTICULAR PURPOSE. Please see the CERN-OHL-S v2 for applicable conditions.

Source location: https://github.com/naibaf7/OpenDynKVM
```
