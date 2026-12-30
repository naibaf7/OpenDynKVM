# Board errata

Faults found on a board after it was ordered.  0.12.0 is the only board built so far; the versions between it and
0.21.0 were designed but never ordered, so every fault here affects 0.12.0 and is fixed in 0.21.0 (designed, not yet
ordered).  Each entry says what goes wrong, how firmware or software works around it, and how 0.21.0 fixes it.  An entry
stays here after it is fixed, because 0.12.0 boards stay in use and the workaround has to stay in the firmware.

| ID | Fault | Affects | Workaround | Fixed in |
|---|---|---|---|---|
| [E1](#e1-dd-crossed-between-the-rp2354b-and-hub-0) | D+/D− crossed between the RP2354B and Hub-0 | 0.12.0 | RP2354B firmware swaps the pair in its USB PHY | 0.21.0 |
| [E2](#e2-the-service-port-needs-svc_sel-held-high-by-hand) | The service port needs SVC_SEL held high by hand: R510 (100k) loses to the RP2350's pad pull-down | 0.12.0 | Firmware updates over a PC port; for the boot ROM, bridge R510 or fit 10k | 0.21.0 |
| [E3](#e3-the-side-leds-shine-into-the-board) | The five side LEDs shine into the board, not out of the front edge | 0.12.0 | None (the light still shows, dimmer, around the parts) | 0.21.0 |
| [E4](#e4-vbus-spikes-on-pc1-and-pc2-can-exceed-the-lm66200s-rating) | Hot-plug spikes on PC1 / PC2 VBUS can exceed the LM66200's 6 V absolute maximum | 0.12.0 | Prefer USB-C to USB-C cables to the PCs; no firmware workaround | 0.21.0 |
| [E5](#e5-the-video-receptacles-shell-legs-are-drilled-round-not-slotted) | Switch boxes: the video receptacles' shell legs get round holes in place of slots, so the receptacles cannot be inserted | Type B box 0.2.0 | JLC trims the legs and places the receptacle as SMD, or it is fitted by hand | 0.2.1 (both boxes; Type A was never ordered as 0.2.0) |

## E1: D+/D− crossed between the RP2354B and Hub-0

**Affects:** 0.12.0.  Found on 2026-11-05 by tracing the netlist against the TS3USB3031 datasheet; the firmware
workaround was confirmed on the first board on 2026-11-11.

### What is wrong

The service switch U601 (TS3USB3031) gives the RP2354B's USB either to Hub-0 (SEL0 low) or to the PWR/SERVICE port
(SEL0 high).  Inside the part, the common D+ pin (11) switches to USB1+, USB2+ and MHL+, and the common D− pin (10) to
the minus pins (datasheet Table 6-1).  0.12.0 wires it like this:

| U601 pin | Datasheet name | Net | Line |
|---|---|---|---|
| 11 | D+ (common) | `RP_DM` | RP2354B D− |
| 10 | D− (common) | `RP_DP` | RP2354B D+ |
| 3 | USB1+ | `H0_UP_DP` | Hub-0 upstream D+ |
| 4 | USB1− | `H0_UP_DM` | Hub-0 upstream D− |
| 5 | USB2+ | `SVC_DM` | PWR/SERVICE D− |
| 6 | USB2− | `SVC_DP` | PWR/SERVICE D+ |

Following the RP2354B's D+ through the part:

- **To the service port:** pin 10 → pin 6 = `SVC_DP`.  Straight.
- **To Hub-0:** pin 10 → pin 4 = `H0_UP_DM`.  **Crossed.**

The common pins and USB2 are both reversed, so they agree with each other.  Hub-0's channel, USB1, is the only one wired
by the datasheet names, which makes it the odd one out.

**How it happened:** the pair was swapped on two sets of pins so the router would not need a crossover: the RP2354B's
pair on the common pins (its D+ pin is west of its D− pin), and the service connector's pair on USB2.  The generator's
comment gave the reason as "the switch is a passive pass-through: D+ and D− are interchangeable on its pins".  That is
true only if every channel is swapped together with the common pins, and USB1 was left as it was.

### Effect without the workaround

- **Hub-0 does not enumerate.** Its pull-up on D+ arrives on the RP2354B's D−, so the RP2354B sees a low-speed device
  that never answers.  Nothing on the three front ports works in Normalized or Mirrored mode: no hotkeys, no persistent
  emulation, no keymap.  The self-test reports Hub-0 as failed (key LED).
- **Unaffected:**
  - Passthrough: the front-port switches go straight to Hub-1 and Hub-2, and every one of their channels is correct.
  - The service port: the boot ROM's `RP2350` drive, first flashing, `odkvmctl reboot bootloader` (but see E2).
  - The PC links, the AT32F405s, power and the LEDs.

### Workaround: RP2354B firmware

The RP2350 can swap D+ and D− inside its USB PHY: `USB_MUXING.SWAP_DPDM`, bit 31.  The datasheet describes it as "Swap
the USB PHY DP and DM pins and all related controls and flip receive differential data.  Can be used to switch USB DP/DM
on the PCB".  Since only the Hub-0 path is crossed, only the firmware's host mode needs the swap.

- **Host mode** starts with the swap on (`CROSSED_AT_START` in [`firmware/rp2354/src/usbh.rs`](../firmware/rp2354/src/usbh.rs)).
- **The service port needs nothing.**
  - Its path is straight.
  - The boot ROM's USB bootloader starts with the bit cleared.  The firmware gets there through a full ROM reboot
    (`system.rs`).
  - **Do not set** the OTP flag `USB_BOOT_FLAGS.DP_DM_SWAP`, which makes the boot ROM swap too.  It would cross the
    recovery path on every board.
- **One firmware image for both boards.**  The board carries no ID for this, so the firmware can't know whether it runs
  on a crossed board or a fixed one.
  - **How it detects a fixed board:** only Hub-0 is ever on the RP2354B's root port, and a hub is never low speed.  So if
    the root port sees a low-speed attach, the pair is crossed for the current setting.
  - **What it does then:** the firmware flips the swap once, restarts the USB controller (nothing is enumerated yet),
    and waits for Hub-0 again.
  - **Cost on a fixed board (0.21.0):** about 0.2 s more at power-up, and one line on `DBG_TX`:
    `USB: Hub-0 seen as low speed, D+/D- swap now false (errata E1)`.  A 0.12.0 board logs nothing.
  - **Later:** once 0.21.0 boards are the common case, set `CROSSED_AT_START = false` to spare them the restart.  0.12.0
    boards keep working through the same flip, so the detection itself stays in the firmware for good.

**How sure this is.**  The USB pins do bypass the GPIO function select (the IO mux), but the swap is not there: it sits
in the USB controller's own `USB_MUXING` register (offset 0x074), between the controller and its PHY.  The RP2040 has no
such bit, which is why many sources say D+/D− can't be swapped in software.
- **Datasheet** (build of 2026-10-01): register table 1322, quoted above.  The OTP flag `USB_BOOT_FLAGS.DP_DM_SWAP`
  exists "to support board layouts with mirrored USB routing (deliberate or accidental)".  Appendix D lists no erratum
  on either.
- **Used on a board:** in device mode, someone fixed an RP2350B board with D+/D− swapped by setting this bit (Raspberry
  Pi forum, "Swapping USB data lines", February–March 2026).  The trap there was the SDK's USB init, which rewrites
  `USB_MUXING` and clears the bit.  Here the bit is set in the same write as `TO_PHY`, right after the controller's
  reset, and nothing else in the firmware writes the register.
- **Host mode, confirmed on the first 0.12.0 board (2026-11-11):** with firmware 0.1.2, `odkvmctl diag` showed *Hub-0
  link* full-speed, *Hub-0 enumerated* yes, *D+/D− swap (errata E1)* on, and the self-test passed: the swap works in host
  mode, speed detection included.

Still open on 0.12.0: building once with `CROSSED_AT_START = false` and checking that the log shows
`D+/D- swap now true` and Hub-0 still enumerates (the fixed-board path, exercised on a crossed board).

### Fix in 0.21.0

0.21.0 has no TS3USB3031 on this path.  Two TS3USB221 2:1 switches in cascade carry the RP2354B's USB
(`kvm/board.py` blocks 4 and 7):

- **S_RP (U701):** common pins = the RP2354B (behind its 27R resistors); 1D = the SVC link to S_PC; 2D = Hub-0's
  upstream.
- **S_PC (U404):** common pins = PC4's pair (behind its ESD); 1D = the SVC link to S_RP; 2D = AT32 #2's OTGFS1.

Every pair pin carries the line the datasheet names it for (Table 4-1: D+ 8, D− 7, 1D+ 1, 1D− 2, 2D+ 3, 2D− 4):

| U701 pin | Datasheet name | Net |
|---|---|---|
| 8 | D+ (common) | `RP_DP` |
| 7 | D− (common) | `RP_DM` |
| 1 / 2 | 1D+ / 1D− | `SVC_DP` / `SVC_DM` |
| 3 / 4 | 2D+ / 2D− | `H0_UP_DP` / `H0_UP_DM` |

Where a link's two ends have D+ on opposite sides, the crossover is in copper: a 1.6 mm twist spliced into the routed
pair (`route.py` `twist_at='run'`; hardware/README.md, "USB crossovers").

**Firmware:** nothing to change.  On a 0.21.0 board the host mode's first attach is seen as low speed, the swap flips
once, and the `DBG_TX` line above confirms it.

**At 0.21.0 bring-up:** check that Hub-0 enumerates and that the line appears once, and that the recovery path works:
`odkvmctl reboot bootloader` brings up the `RP2350` drive on PC4.

### Why the checks did not catch it, and what catches it now

- **The netlist check confirmed the mistake.**  `check_netlist.py` compared the KiCad netlist with the generator's own
  pin map, so it agreed with whatever the generator said.
- **ERC and DRC can't see it.**  They have no notion of a pair's polarity through a part.
- **`check_netlist.py` now also checks USB polarity from end to end, against the parts themselves.**
  - Every net's USB pins (connectors, hubs, RP2354B, AT32F405, read from their pin names; the AT32's OTGFS1 PA12 / PA11
    as D+ / D−) must be all D+ or all D−.
  - Through every TS3USB3031 and TS3USB221, the common pair must meet each channel in use with the same polarity.  A
    channel with no USB pin of its own (0.21.0's SVC link between the two TS3USB221) is followed through the other
    switch.
  - It fails on any crossing not listed in `KNOWN_CROSSED`, which is empty.
  - On 0.21.0: 44 nets with USB pins, 13 switch channels, 0 crossed.  Tested on altered copies of the netlist
    (2026-12-09): it catches a crossed SVC link, a crossed AT32 #2 channel, a crossed PC4 common pair and a crossed
    PC3 → AT32 #1 pair.

## E2: The service port needs SVC_SEL held high by hand

**Affects:** 0.12.0.  Found on 2026-11-11 at the bring-up of the first board: blank, it did not show the boot ROM's
`RP2350` drive on PWR/SERVICE.  With SVC_SEL held at 3.3 V by a clamp across R510 it did, and the first firmware went
on that way.

### What is wrong

The service switch U601 (TS3USB3031) takes SEL0 from `SVC_SEL`, the RP2354B's GPIO0, and SEL1 low through a 100k:
SEL0 high gives the RP2354B's USB to the PWR/SERVICE connector (USB2), low to Hub-0 (USB1).  While the RP2354B runs no
firmware (a blank chip, the boot ROM, BOOTSEL held at power-up) only R510, 100k to +3V3, pulls SEL0 high.

The RP2350 pulls the same pin down.  Its GPIOs come out of reset with the pad pull-down on (datasheet §9.3), 36 to
113 kΩ at 3.3 V (§14.9.4, Table 1683), and the boot ROM leaves GPIO0 alone.  SEL0 sits on the divider:

| Pad pull-down | SEL0 with R510 = 100k | with 10k (the rework below) |
|---|---|---|
| 36 kΩ (strongest) | 0.87 V | 2.58 V |
| 113 kΩ (weakest) | 1.75 V | 3.03 V |

The TS3USB3031 needs 1.3 V for a high and 0.6 V for a low (datasheet, digital control inputs; its own 6 MΩ pull-downs
on SEL0/SEL1 add nothing).  With 100k most chips land below 1.3 V, in the undefined band at best, and the USB stays on
Hub-0.  RP2350-E9 (pad leakage that holds an input near 2.2 V) does not come into it: the input buffer is off after
reset.

**How it happened:** an earlier draft's service switch, a TS3USB30E, picked the service port with SEL low, and
`SVC_SEL` had a 100k pull-down, which agreed with the RP2350's own.  The TS3USB3031 needs SEL0 high for the same port;
the resistor went to +3V3 and kept its value.  ERC and DRC have no notion of pull strength, and nothing ran on a board
before 2026-11-11.

### Effect

- **The boot ROM can't be reached on PWR/SERVICE**: on a blank board (first flashing), with BOOTSEL held at power-up,
  when a firmware does not come up, and after `odkvmctl reboot bootloader`.
- **Unaffected:**
  - Normal operation.  The firmware drives `SVC_SEL` itself (low: Hub-0).
  - Firmware updates over a PC port: `odkvmctl update` and the window install over the KVM's own control interface,
    confirmed with a press of the key.  A board that runs the firmware never needs the service port for an update.
- **`odkvmctl reboot bootloader` doesn't get round it.**  `system.rs` drives `SVC_SEL` high before the boot ROM
  reboot, but nothing keeps it there once the ROM runs: in the bootloader only R510 holds SEL0.  Tried on the first
  board on 2026-11-12: the RP2354B went into its bootloader (the KVM stopped answering on PC1, whose AT32F405 stays on
  the bus), and no drive appeared on PWR/SERVICE.  (The pad isolation latches, datasheet §9.7, looked as if they might
  hold the level through a watchdog reboot; on the board they did not, or the ROM sets the pad up again.)  The firmware
  can't hold the pin either: the only pin the boot ROM drives in the bootloader is its activity indicator (`reboot()`
  flag `GPIO_PIN_SPECIFIED`, or OTP), which toggles with drive activity and would flip the switch mid-write.

### Workarounds

1. **Update over a PC port** whenever the firmware runs (above).
2. **For the boot ROM** (blank board, recovery, after `odkvmctl reboot bootloader`): hold `SVC_SEL` high while the ROM
   runs.  Bridging R510 while the board already sits in the bootloader works too: the switch hands the USB over and the
   drive appears.  R510 is on the top side at (135.5, 120.5), west of U601; pad 1 is `SVC_SEL`, pad 2 +3V3.
   - **Short it** for one install, as on 2026-11-11 with a clamp.  The contact has to hold for the whole write: each time
     the clamp slipped, the ROM left the bus mid-write (at 71 % and at 17 %) and the install had to start again
     (`odkvmctl update` tries again while the board is there).  Take the short off once the install is done: the
     firmware drives `SVC_SEL` low as soon as it starts, against the short, and Hub-0 (Normalized and Mirrored ports)
     only gets the USB once SEL0 can go low.
   - **Rework it for good:** replace R510 with 10k 0402, or solder a 10k on top of it (100k ∥ 10k = 9.1k, SEL0
     ≥ 2.6 V).  Nothing has to come off afterwards; the firmware's drive low then costs 0.33 mA.
3. **Firmware:** nothing to change.

### Fix in 0.21.0

The recovery path is the select's **low** state, so the pull goes the same way as the RP2350's pad pull-down and has
nothing to win against:

- **S_RP's S (`SVC_SEL`, GPIO0) and S_PC's S (`PC4_SEL`, GPIO1) are each pulled down 10k.**  Low on both = the
  RP2354B's USB on PC4.  That holds after any reset and in the boot ROM, so a blank board, BOOTSEL and
  `odkvmctl reboot bootloader` all bring up the `RP2350` drive on PC4.
- **The firmware drives them high** once it runs: S_RP to Hub-0, S_PC to AT32 #2.  For the bootloader reboot it drives
  both low first (`Board::usb_to_recovery`, `system.rs`), and the pull-downs keep them there in the ROM.
- **Margins:** the TS3USB221 reads below 0.25 × VCC (0.83 V) as low and above 0.46 × VCC (1.52 V) as high (datasheet,
  recommended operating conditions).  Pulled down, the pin sits at 0 V; driven, at 3.3 V, sourcing 0.33 mA into the 10k.

## E3: The side LEDs shine into the board

**Affects:** 0.12.0.  Found on 2026-11-11 on the first board: the five status LEDs on the front edge (D1502 to D1506)
light up, but towards the inside of the board.

### What is wrong

The SK6812SIDE-A lies on its side: its four terminals are the back of the package, and the lens is the long face
opposite them (datasheet §4, the side view with the terminal at the bottom rear; §6, the land pattern with the pads
behind the body).  JLC's land pattern, which `gen_footprints.py` converts, has it right: the pads overhang the body at
−Y, and the body with its lens reaches to +Y.  But the footprint's description said "light exits towards −Y (pad
side)", design.md repeated it, and `gen_pcb.py` placed the LEDs at 180°, pads 0.5 mm from the front edge: the lens faced
into the board, 2.5 mm in from the edge.

**Placement only, not the schematic.**  The symbol and netlist match the datasheet (pin 1 DIN, 2 VDD = +5 V, 3 DOUT,
4 GND), and JLC mounted the parts as the footprint says, which is why they work.  A part can't be turned on the board as
a rework: its pads are not symmetric, and turned round it would swap DIN with DOUT and +5 V with GND.

**Effect:** the LEDs work, but their light reaches the front only scattered around the parts, dimmer, and perhaps not
at all through an enclosure.  The key LED (D1501, under the MX switch) is not affected.  No workaround beyond the LED
brightness setting.

### Fix in 0.21.0

- **Placement:** the six side LEDs D1602 to D1607 sit on the bottom side with the lens 0.5 mm from the front edge
  (`kvm/board.py` `LED_Y`), pads away from it, each LED's 100 nF beside its +5 V pad.
- **Footprint and docs:** the footprint's description says the light exits towards +Y, away from the pads; design.md
  follows it.
- **On the order:** the placement preview check in jlcpcb.md §9 covers their direction.

## E4: VBUS spikes on PC1 and PC2 can exceed the LM66200's rating

**Affects:** 0.12.0, whose LM66200 (U401) ORs PC1's and PC2's VBUS.  Found on 2026-11-30 by review and simulation; not
yet seen on a board.

### What is wrong

- **The part:** the LM66200 takes PC1's and PC2's VBUS straight from the connectors on VIN1/VIN2.  Every pin is rated
  6 V absolute maximum, 5.5 V operating (lm66200.pdf §6.1, §6.3).
- **What protects it:** at each PC connector an SMF5.0A (D102 / D202), the USBLC6's VBUS pin and 1 µF, and another
  1 µF at the mux pin.  That cannot keep it under 6 V.
  - The SMF5.0A stands off 5.0 V and starts to conduct only at its breakdown, 6.4–7.07 V.  It clamps at 9.2 V at
    21.7 A.
  - No TVS that stands off a 5.25 V rail holds a 6 V part.
- **The event: a cable whose VBUS is already live** is plugged into PC1 or PC2.
  - This happens with an A-to-C cable on a USB-A port, which keeps VBUS on, or a hub or charger that does the same.
  - The 5 V step meets the cable's inductance and about 2 µF of ceramic, an under-damped LC that overshoots.
  - Simulated in ngspice with a 5.25 V source, 0.5–2 µH and 0.1–0.3 Ω of cable, and the two 0402 1 µF at 60 % of
    their value under DC bias: the LM66200's input peaks at **6.7–7.9 V** with the SMF5.0A and 6.8–9.3 V without it.
  - Damping within USB's 10 µF input limit got it no lower than 7.07 V (5 µF + 1 Ω at the connector).
  - A PC's USB-C port does not do this: it switches VBUS on only after it has seen the KVM's Rd, and with a ramp.
- **Overvoltage that lasts is not stopped before the LM66200 either.**
  - The TPS2121's cut-off watches the LM66200's output, behind it.  A faulty source above 6 V on a PC port reaches the
    LM66200 anyway, and the SMF5.0A carries it until it fails.
  - The OV dividers (47k/10k) trip at VREF × 5.7.  With VREF at 1.01–1.10 V that is 5.76–6.27 V, so up to 6.27 V can
    reach +5V (TLV62569: 6 V absolute maximum).

### Effect

- **Each such hot-plug takes the LM66200 1–2 V past its absolute maximum for a few microseconds.**  One event need not
  harm it, but the datasheet promises nothing there.
- **Damage would show in one of two ways:**
  - a PC that no longer powers the KVM (a channel open);
  - PC1's and PC2's VBUS joined (a channel shorted), so one PC's port feeds the other's.
- **The PWR/SERVICE port is not affected:** it lands on the TPS2121's IN1, rated 24 V.

### Workaround

- **Connect the PCs with USB-C to USB-C cables** wherever the PC has a USB-C port.
- **On a USB-A port, plug the cable in while the port's power is off,** if the PC switches it off (shut down).
  Don't replug it over and over while it is live.
- **Powering the KVM from PWR/SERVICE does not help:** the PC ports' VBUS still lands on the LM66200.
- **Firmware:** nothing it can do.

### Fix in 0.21.0

- **No LM66200.**  Every rear port's VBUS lands on a TPS2121 input, rated 24 V on IN1/IN2/OUT: U501 takes PC1 and PC3,
  U502 PC2 and PC4, and U503 picks between their outputs (`kvm/board.py` block 5).  The same hot-plug leaves about
  16 V of margin, and each TPS2121's OV1/OV2 cut off its inputs.
- **OV dividers are 22k/5.1k** on all six TPS2121 inputs, cutting off at 5.37–5.85 V: above USB 2.0's 5.25 V, under
  the 6 V of the parts on +5V.
- **Priority** comes from the XCOMP configuration (PR1 / CP2 dividers), not from "the higher input wins" (VCOMP), which
  switches in 100 µs only once the falling input is 0–600 mV below the other, and could swap two near-equal PCs back
  and forth on their own cable drop.  The result is PC1 > PC3 > PC2 > PC4 (design.md §6).
- **PC3 and PC4 also source** a switch box through a TPS259472A eFuse, whose output is rated 21–28 V.

## E5: The video receptacles' shell legs are drilled round, not slotted

**Affects:** the Type B switch box 0.2.0 (J401-J404, DP receptacle C7527520).  Found on 2026-12-24 when JLC reported
that the receptacle's legs are larger than the holes and could not insert it.  The Type A box's HDMI receptacle
(C5151728) had the same fault but was fixed before that board was ordered.  Both boxes are 0.2.1 with the fix.

### What is wrong

`tools/gen_footprints.py` gave each shell leg an oval pad and a drill size with two dimensions, but never set the drill
*shape*.  Without `PAD_DRILL_SHAPE_OBLONG`, KiCad writes `(drill 0.6 2.2)` in place of `(drill oval 0.6 2.2)` and
drills a round hole of the smaller size.  The exported drill file of the ordered Type B board has 12 slots (the three
USB-C receptacles', which come from a copied footprint) and 16 round 0.6 mm holes where the DP legs need 0.6 x 2.2 mm
and 0.6 x 1.7 mm slots.  On Type A the HDMI legs got 16 round 0.8 mm holes in place of slots - and EasyEDA's slots for that part
(0.8 x 2.6 mm and 0.8 x 1.6 mm on 1.4 mm lands) are themselves 0.1 mm smaller than the maker's drawing (XFCN
HDMI-A-19F-S-D, 2025-11-19: 0.90 x 2.70 mm and 0.90 x 1.70 mm on 1.50 x 3.30 / 1.50 x 2.30 mm lands, for a 0.50 mm
shell).  The DP receptacle's EasyEDA layout is its datasheet's (0.60 x 2.20 / 1.70 mm slots on 1.20 mm lands).  DRC cannot see this: a round hole inside an oval pad breaks no rule.

### Workaround

Have JLC cut the four shell legs flush with the connector's underside and place it as an SMD part (the 1.40 mm
locating peg still has its own hole), then hand-solder the leg stubs to their oval pads.  Or leave J401-J404 unfitted
and do the same by hand.  The legs are GND and mechanical only, so nothing is lost electrically; the latch force of a
plug then goes into the signal pads, so plug gently.

### Fix in 0.2.1

`gen_footprints.py` sets the oblong drill shape when a hole's two sizes differ, and grows the HDMI receptacle's slots
and lands to its datasheet (`SHELL_GROW`).  `gen_pcb.py --board NAME --drills` copies each through-hole pad's library
drill and land onto a routed board, refreshes our own footprints' courtyards and refills the zones, without touching
the routing; it changed exactly the 16 leg pads on each box (and the four HDMI courtyards, 0.05 mm wider a side).  Both boards' drill files now have 28 slots.  `gen_pcb.py --version` then put V0.2.1 on the silkscreen, and nothing else.  Measured after the
change: the nearest copper of another net is 1.14 mm from a slot edge (Type A; 2.38 mm on Type B) and the nearest
other hole 0.92 mm (a via), against the 0.25 mm hole-clearance and hole-to-hole rules; DRC
finds no clearance, hole or annular-ring violation, and `check_copper.py` prints the same as before the change.

### What catches it now

Count the slots in the exported drill file (`G85` lines in `*-PTH.drl`) against the slotted pads on the board.

