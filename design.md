# OpenDynKVM: design

Implements [specs.md](specs.md). The KiCad project is generated from scripts in [hardware/](hardware/) (§14).

This describes **board 0.21.0**, ordered 2026-12-14 and not run yet. **0.12.0** is the only board built so far, and
where it differs the text says so, marked "0.12.0:". The versions in between were designed but never ordered; their
changes are in the git history.

## Board versions

| | 0.21.0 (this design) | 0.12.0 (built, 2026-11) |
|---|---|---|
| Rear | four USB-C, PC1, PC3, PC4, PC2 at a 30 mm pitch. PC1 / PC2: hub + AT32F405 OTGHS1 (High-Speed). PC3 / PC4: the AT32s' OTGFS1 (Full-Speed), DRP with a TUSB320LAI each, so a switch box can hang there | three USB-C at a 45 mm pitch: PC1, PWR/SERVICE, PC2 |
| Front | four USB-A at a 26 mm pitch: Keyboard, Mouse, Aux 1, Aux 2. Aux 1 sits on Hub-0's port 4 with no router | three USB-A at a 35 mm pitch: Keyboard, Mouse, Other (Aux 2's role) |
| Power | three TPS2121 in cascade, every rear port a source: PC1 > PC3 > PC2 > PC4, a preferred port settable; PC3 / PC4 also source a box through an eFuse | PWR port first, then PC1 or PC2 through an LM66200 OR |
| Recovery | PC4, through two TS3USB221 (S_PC, S_RP) whose selects are pulled down: blank chip, BOOTSEL and the ROM reboot land on PC4 | PWR/SERVICE through a TS3USB3031 (errata E1, E2) |
| Status LEDs | six side LEDs on the bottom, lens at the front edge: PC1 / PC3, Keyboard, Mouse, Aux 1, Aux 2, PC2 / PC4 | five on the top, shining into the board (errata E3): PC1, Keyboard, Mouse, Other, PC2 |
| Wireless | ESP32-MINI-1 module on the board (`Fit = BT`, optional) | none on the board; an ESP32 board on a front port can stand in (§16) |

The faults found on 0.12.0 and how 0.21.0 fixes them: [hardware/errata.md](hardware/errata.md).

## 1. Concept

Each PC is permanently connected to an **emulated** USB device that the KVM itself provides. The real keyboard, mouse and
"other" peripheral are enumerated by the KVM's own USB host, never by the PCs. Switching only changes which PC receives
the forwarded reports. Neither PC sees a disconnect, so switching takes under 1 ms and needs no re-enumeration.

What each PC sees, permanently, from the moment its USB port is powered:

```
PC1 / PC2 ── 4-port USB 2.0 hub (on the KVM)
               ├─ one port: "KVM HID" composite device (High-Speed)   ← always present (persistent emulation)
               │     ├─ keyboard / mouse interfaces (normalized or mirrored, see §4)
               │     ├─ Aux HID mirrors (only if a HID device is on an Aux port)
               │     └─ control interface (vendor HID) used by the host software (§8)
               └─ three ports: empty, unless a front port is in passthrough mode

PC3 / PC4 ── "KVM HID" composite device (Full-Speed), no hub   ← always present; Normalized and Mirrored only
```

PC3 and PC4 are served by the second USB controller (OTGFS1) of the AT32F405 that serves PC1 / PC2, so the same chip
is a High-Speed device to one PC and a Full-Speed device to the other.  Without a hub there is no passthrough to them,
and Full-Speed polling adds about 0.5 ms on average (§3.2).  Instead of a PC, PC3 or PC4 can take a LINK video switch
box ([link-protocol.md](link-protocol.md)): the port is a DRP, and it sources the box's 5 V.

0.12.0: two PCs only, as PC1 / PC2 above.

## 2. Block diagram

```
 REAR                                                                                FRONT
 USB-C PC1 ══► Hub-1 USB2514B (HS) ──DS4──► AT32F405 #1 OTGHS1 ◄─SPI1──────────────┐
                     DS1 DS2 DS3 ◄═══════════ passthrough ═════╗                    │
 USB-C PC3 ═══════════════════════════════► AT32F405 #1 OTGFS1 (FS)                 │
 USB-C PC2 ══► Hub-2 USB2514B (HS) ──DS1──► AT32F405 #2 OTGHS1 ◄─SPI1──────────────┤
                     DS2 DS3 DS4 ◄═══════════ passthrough ══╗  ║                    │
 USB-C PC4 ══ S_PC TS3USB221 ══ 2D (normal) ═► AT32F405 #2 OTGFS1 (FS)              │
                    ║ 1D (recovery)          ║  ║                                   │
                    ╚══ S_RP TS3USB221 ══ native USB ══════════ RP2354B (USB host, switching logic)
                             ║ 2D (normal)   ║  ║
                             ╚═► Hub-0 USB2514B (runs at FS)
                                    DS1   DS2   DS3                   DS4
                                     ║     ║     ║                     ║ (no router: Hub-0 only)
                           ┌─────────╨─────╨─────╨──────────────┐      ║
                           │ one TS3USB3031 1:3 switch per port │      ║
                           │   MHL → Hub-0 (persistent emul.)   │      ║
                           │   USB2 → Hub-1 (PC1)               │      ║
                           │   USB1 → Hub-2 (PC2)               │      ║
                           └────┬───────────┬──────────────┬────┘      ║
                      USB-A Keyboard  USB-A Mouse    USB-A Aux 2   USB-A Aux 1
                      (front, left to right: Keyboard, Mouse, Aux 1, Aux 2)
```

0.12.0: no PC3 / PC4 and no S_PC; the RP2354B's USB goes to Hub-0 or the PWR/SERVICE port through one TS3USB3031.

## 3. Key decisions and why

### 3.1 Three MCUs with split roles
- **RP2354B** handles USB host duty and all switching logic. It enumerates the peripherals, parses their HID reports,
  runs the hotkey engine, the button, the LEDs, the config storage and the switching state machine. It also programs
  the two AT32F405s (§10).
- **2 × AT32F405** are the PC-facing devices (Cortex-M4F, 216 MHz). Each one is a USB device toward one PC and is kept
  deliberately simple: it presents the descriptors the RP2354B tells it to and pushes whatever reports it sends.
- The RP2354B is the SPI master and links to each AT32F405 over its own SPI bus at ≥20 MHz with DMA. A 24-byte frame
  takes about 10 µs on the wire. The AT32F405's SPI slave receives at up to 36 Mbit/s but transmits at up to
  25 Mbit/s, so the link runs at 25 MHz (report.md F3e).
- The link uses the AT32F405's **SPI1 on PA4–PA7**. Those are exactly the pins its ROM bootloader listens on, on
  every package (datasheet v2.02, table 5). With BOOT0 and NRST also driven by the RP2354B, the same four wires both
  carry the link and reflash the AT32F405.

A single MCU cannot do this job. It would need 2 device controllers plus 3 host ports at the same time, and no
practical MCU offers that.

### 3.2 High-Speed on the PC side (the main latency lever)
An emulated HID device adds one extra wait: the time until the PC next polls it.

| PC-side link (bInterval = 1) | PC poll period | Added wait | Total added latency (incl. ~20 µs link + parse) |
|---|---|---|---|
| Full-Speed device | 1 ms | 0–1000 µs | **~520 µs avg, ~1.02 ms worst** |
| **High-Speed device (chosen)** | 125 µs | 0–125 µs | **~85 µs avg, ~145 µs worst** |

The KVM polls the mouse at the mouse's own 1000 Hz, which is the same as when the mouse is plugged straight into a PC.
That wait is therefore not added. The PC sees a 1000 Hz report rate either way. With High-Speed on the PC side, each
report reaches the PC within about 0.15 ms, so the KVM adds little measurable latency. This holds in every mode of the
persistent emulation, normalized or mirrored.  PC3 and PC4 get the Full-Speed row: the AT32F405's second controller has
no High-Speed PHY, which is the price of two more PCs without two more chips.

The PC-side MCU needs an **integrated** High-Speed PHY. That rules out the RP2040/RP2350, ESP32-S3 and most STM32s.

### 3.3 Choosing the PC-side MCU
The selection of 2026-10-20, when the firmware was still planned in C on TinyUSB (it is Rust on embassy now,
software.md).  All candidates have an integrated HS PHY and TinyUSB HS device support. Stock and prices are JLC's,
2026-10-20.

| Part | JLC stock | Price | Verdict |
|---|---|---|---|
| WCH CH32V305 | plenty | ~$1 | ✗ TinyUSB documents **interrupt IN endpoint starvation** on its USBHS controller: 3 interrupt IN endpoints at 125 µs gave ~80 % NAK and 4 ms gaps. That is exactly this design's workload |
| STM32F723VET6 (rev 1 choice) | **10** | **$23.00** | ✗ for JLC assembly. The LQFP-144 has 0 in stock; the BGA costs $19 |
| STM32U5A5 / H7S3 / F733, SAM E70/S70, RA6M3 | ≤26 | $8–29 | ✗ stock and price |
| NXP LPC55S69 (HTQFP-100) | 1541 | $6.13 | backup option |
| NXP i.MX RT1011 | 611 | $6.57 | ✗ needs external QSPI flash and more boot configuration |
| **Artery AT32F405CCT7** (LQFP-48) | **174** | **$2.09** | **chosen** |

Why the AT32F405:
- **USB core:** its OTGHS is a dwc2 core, the same IP as STM32 OTG, so it uses TinyUSB's mature `dwc2` driver (listed
  as device + host + HS for "F402_F405").
- **Endpoints:** it has 8 IN + 8 OUT endpoints including EP0, a dedicated 4 KB FIFO RAM, its own DMA, and dedicated
  D+/D−/R pins.
- **Clock:** its HS PHY needs a **12 MHz** crystal (and no other value), the same as the RP2354B.
- **Bootloader:** the ROM bootloader takes SPI1, USART2, I2C and **DFU over OTGHS** on every package, so even a
  blank chip can be flashed from a PC.
- **Downsides:**
  - it is a smaller vendor, though the English datasheet (v2.03), reference manual (v2.02) and getting-started guide
    are now in `datasheets/`;
  - TinyUSB's support for it is newer than for STM32, so it gets validated on an AT-START-F405 board first (§12).

**Endpoint budget:** the AT32F405 has 7 IN endpoints beyond EP0:
- boot keyboard;
- mouse;
- NKRO + consumer + system;
- control interface;
- **3 left for mirrored interfaces**, less one while the Vial interface is shown ("Keymap and Vial" in §4) and one while
  the microphone is on.

**When the keyboard and the mouse are both mirrored** and need more than that, the first three carry nothing: no port
runs Normalized. The KVM then leaves them out, and the mirrors get **6** (less the same). The PCs see the devices' own
interfaces plus the control interface. A setup that fits without it keeps all four, so a device plugged in later is
normalized without re-enumerating the PCs. OUT endpoints are never short: only the control interface has one, and
the sound card while it is on, so mirrors get 6 or 5.

A mirrored device that doesn't fit runs Normalized if its keys and buttons fit that format, otherwise Passthrough.
All front ports are decided together: a port already mirrored keeps its endpoints against one that asks later, and
endpoints freed by a mode change or an unplug go to a port that was left out.

### 3.4 Host side: native USB host plus a hub, not PIO-USB
The RP2354B's native USB host feeds Hub-0 (FS upstream) through S_RP, and Hub-0 feeds the four front ports: three
through their 1:3 routers, Aux 1 directly on its fourth port (0.12.0: three ports, all with a router). TinyUSB's RP2040/RP2350
host driver supports hubs and low-speed devices behind a hub (PRE preamble), and has 15 hardware-polled interrupt
endpoints. Bit-banged PIO-USB would save the hub but has weaker device compatibility, and it would consume a whole CPU
core.

- FS bandwidth is ample: 3 devices with about 9 interrupt endpoints at 1 kHz use under half a frame.
- Consequence: an 8 kHz High-Speed gaming mouse falls back to Full-Speed, which means 1000 Hz. That is within spec.

### 3.5 Per-port 1:3 switch
Keyboard, Mouse and Aux 2 each have a TS3USB3031 (USB 2.0 HS 1:3 analog switch, 6.5 GHz, 1 pF). It connects the port
either to Hub-0 (MHL channel), where the KVM emulates the device, or straight to Hub-1 (USB2) or Hub-2 (USB1), where
the real device reaches PC1 or PC2 at full 480 Mbit/s. This switch is what makes Passthrough possible (§4).  Aux 1 has
none: the PC hubs have no fifth port for it.  PC3 and PC4 have no hub, so no port passes through to them.

Hub-0 is on the MHL channel because that channel is specified for 1.5–3.3 V signal levels rather than USB High-Speed
(about 5 Ω and 1.3 pF at HS levels), and Hub-0 runs at Full Speed: both PCs' passthrough paths sit on the
datasheet-specified USB1 / USB2 channels (0.12.0: PC1's passthrough ran on the MHL channel, §12 risk 7).

## 4. Port modes

Each front port (Keyboard, Mouse, Aux 1, Aux 2; Aux 1 has no router, so no Passthrough) can be set independently, from the host software (§8) or by the Auto policy,
and so can each Bluetooth device paired with the module (§16: Normalized or Off only, as it reaches the KVM as
reports). Each also has a routing: it follows the active PC or Bluetooth host, or is **pinned** to one host whichever
is active. The modes and routings of every device are a profile, and the key on the KVM switches between profiles
(below).

| Mode | What the PCs see | Switching | The maker's configuration software | Use it for |
|---|---|---|---|---|
| **Normalized** | fixed KVM keyboard/mouse interfaces | seamless, under 1 ms | no | default for keyboard/mouse; most stable |
| **Mirrored** | the device's own HID interfaces, byte-identical, inside the KVM composite (KVM VID/PID) | seamless | only apps that find the device by HID usage page (few do) | extra buttons/keys/dials, unusual report formats, vendor HID reports |
| **Mirrored + identity** | as Mirrored, plus the device's VID/PID and name strings | seamless | usually works on the **active** PC (validate per device) | vendor software *and* seamless switching. **Max. one port at a time** |
| **Passthrough** | the real device, behind the PC's hub, 480 Mbit/s | re-enumerates on the other PC (~1 s), optional VBUS power-cycle | always | peripheral firmware updates, non-HID devices. PC1 and PC2 only (PC3 / PC4 have no hub). It follows the active PC while that is PC1 or PC2 (default) or is **pinned** to one of them, e.g. a webcam that should stay with the work PC |
| **Off** | nothing: the device stays powered, its input goes nowhere | — | — | a device left plugged in but not wanted in a profile |

### Normalized
- Reports are translated into fixed interfaces:
  - boot keyboard;
  - NKRO keyboard + consumer + system control;
  - mouse with 16 buttons, 16-bit X/Y, high-resolution wheel and horizontal wheel.
- A descriptor-driven HID parser handles any input layout: boot, NKRO bitmaps, report IDs, 8/12/16-bit axes.
- Swapping the physical keyboard or mouse never makes a PC re-enumerate.

### Mirrored and Mirrored + identity
- **Input reports** are forwarded verbatim. The hotkey still works on a mirrored keyboard: the RP2354B parses the same
  reports and strips the hotkey usages before forwarding. On a switch, a "release all" report is built from the
  parsed layout.
- **Output and feature reports** flow between the device and the **active** PC only. That covers SET/GET_REPORT and
  interrupt OUT, i.e. LEDs, DPI and RGB commands, vendor command channels such as HID++.
- **The inactive PC** has its SET_REPORTs acknowledged and stored, and its GET_REPORTs answered from the last value
  seen. Its stored output state (lock LEDs, etc.) is applied when it becomes active.
  - Consequence: a vendor app on the inactive PC may show the device as idle or unresponsive until you switch to it,
    and it may re-apply its profile at that moment.
  - Settings stored on the device itself (onboard profiles, DPI steps) are unaffected.
- **Identity:** the composite takes the device's VID/PID and strings. The cloned interfaces keep their original
  interface numbers, and the KVM's own interfaces are appended after them, so vendor drivers bind to the interfaces
  they expect.
  - A USB device has exactly one VID/PID, so only one port per PC can use identity.
  - Changing it re-enumerates the composite once.
  - A vendor driver that rejects the extra interfaces has no fallback on the board: the AT32F405's second controller
    (OTGFS1), once the candidate for a separate clone device, serves PC3 / PC4.
- **Swapping the physical device** on a mirrored port changes the descriptors. That causes one re-enumeration of the
  composite (about 1 s) on every PC.
- **Endpoint limit:** at most 3 mirrored IN interfaces in total, or 6 while the keyboard and mouse are both mirrored
  (§3.3).

### Auto policy (default)
- Any non-HID interface → **Passthrough**, except XInput pads (below). That covers flash drives, webcams and audio;
  such devices cannot be "connected" to two PCs at once.  (A sound card on Aux 1 is the exception, below.)
- **Keyboard and Mouse ports:**
  - all input usages fit the normalized format → **Normalized**;
  - otherwise (vendor-page inputs, more than 16 buttons, absolute axes, unknown usage pages) → **Mirrored**.
  - A vendor *command* channel by itself (e.g. HID++) does not trigger Mirrored. The host software flags it as
    "vendor features available: use Mirrored + identity or Passthrough".
- **Aux 2 port, HID device** → **Mirrored**, as long as the endpoint budget allows; otherwise Passthrough.
- **Aux 1 port** (no router): HID devices as on Aux 2, but where Aux 2 would fall back to Passthrough it can
  only run Normalized or stay Off; a non-HID device (a flash drive, a webcam) is not served there.
- **A USB sound card (DAC) on Aux 1** → **Normalized**: the KVM is its host and plays to it.  This is **DAC Share**.
  **Aux 1 is the recommended port for a DAC**: it needs no setting, and the ports with a router
  stay free for devices that need one.  On Aux 2, and on the 0.12.0 board's Other port, Auto passes a sound card through
  to the active PC as before; set the port to Normalized to make it the KVM's.  With the setting `sound-card` on,
  every PC gets a sound card that plays there, all at once, whichever PC has the input.  `mic-route` gives the DAC's
  microphone to the active PC or to a fixed one, never to two.

### The Aux 2 port in practice: webcam or gamepad
- **Webcam** (UVC video + audio classes): **Passthrough** at full 480 Mbit/s, straight to the PC's hub.
  - The default is to follow the active PC. Each switch re-enumerates it on the new PC, which takes about 1 s; video
    apps typically need re-selecting the camera.
  - For a webcam that belongs to one PC, set the port to **Passthrough** pinned to PC1/PC2. It then never moves.
  - It draws up to about 0.5 A, so power the KVM from a charger on a rear port if the PCs' ports are weak (§6).
- **HID gamepad** (DirectInput / generic HID: most console-style and generic PC pads):
  **Mirrored**. It switches seamlessly like the keyboard and mouse. Rumble and LED output reports go to the active
  PC only.
- **XInput gamepad** (Xbox controllers and pads in "X-input" mode): these use a vendor-specific interface instead of
  HID, so plain Auto would pick Passthrough.
  - The firmware mirrors that interface as well: its descriptors plus the Microsoft OS descriptor that Windows uses
    to load its XInput driver. Xbox-style pads therefore also switch seamlessly.
  - It needs 1 IN + 1 OUT endpoint, which fits the budget.
  - It is validated with your pad on the prototype. If a pad refuses, it falls back to Passthrough.

### Profiles
- A profile is a name and the mode and routing of every device. The KVM stores 8, of which 1 to 8 are in use
  (default 2):
  - **work:** Auto on every port: emulated keyboard and mouse that switch instantly;
  - **gaming:** Passthrough on every port: the real devices, with their own polling rate and vendor software,
    each re-enumerating on a switch (about 1 s).
- A long press on the KVM's key makes the next profile active, after the last one the first (§7). `odkvmctl profile`
  and the GUI select, rename and edit profiles.
- Monitors switched over DDC/CI by the host software (software.md §9) can be routed per profile too: follow the
  active PC, stay on one PC, or be left alone. That is a setting of each PC, not of the KVM.
- Setting a device's mode or routing changes it in the active profile. On a change of profile every port is
  decided again, so the endpoint budget and identity are settled once for the new set.
- The profiles are saved. By default the KVM powers up in profile 0, and choosing a profile writes nothing to flash:
  it loses power only when every PC is off (or it is unplugged), and starting over in the first profile is fine then.
  With "power up in the profile last active" on, it remembers the profile, at a flash write per change.
- With the keyboard in passthrough, the KVM doesn't see it, so the hotkey can't switch. The key on the KVM and the
  software still can.

### Keymap and Vial
- **Keyboards with Vial (or VIA) of their own** keep their keymap in the keyboard: set them up in Passthrough, and the
  remapped keys reach the KVM in Normalized mode as well. Their raw HID interface is a vendor command channel, so Auto
  keeps them Normalized.
- **Any other keyboard** can be remapped on the KVM itself, with the Vial app (software.md §4.11). The RP2354B runs a
  QMK-style keymap on the keyboard state it already parses: 8 layers, mod-tap and layer-tap, one-shot keys, media and
  mouse keys, 16 macros, tap dances, combos, key overrides, caps word, the repeat keys and auto shift. One keymap
  serves every PC; it applies to keyboards in Normalized mode.
  - **A base layer per device:** a device set to layer n has its keys and buttons read on layer n first, and what is
    transparent there falls through to the shared layers. A second keyboard or a macro pad on its own layer is a macro
    board; the main keyboard stays as it is. Kept with the device, as its calibration is.
  - The "matrix" is the HID keyboard page (one position per usage), so the KVM sees what the keyboard sends: its own
    Fn key stays invisible.
  - Vial talks to a raw HID interface of its own, which takes one IN endpoint. The setting is **Off** (default),
    **On** (it keeps its endpoint: mirrors get one less) or **Auto** (shown only while no mirrored device needs the
    endpoint).
    The keymap keeps working with the interface off.
  - Edits need "configuration from software"; macros and the matrix tester also need Vial's unlock (both Shift keys
    held for 3 s), and the matrix tester answers only the active PC.

### Screen hop
- **What:** with the screens arranged as they stand on the desk, the KVM moves the pointer itself across all of them,
  and switches to another computer (keyboard and all) when the pointer is pushed across an edge onto one of its
  screens. The computers are the PCs and, with the Bluetooth module, the paired hosts (a laptop, a tablet). One
  mouse, several computers, no software needed on any.
- **How:** the KVM's mouse interface gets an absolute pointer as well (a setting: changing it makes every PC
  reconnect the KVM's devices once). The RP2354B keeps the pointer in a plane of logical pixels, maps it onto the
  active computer's screens and sends it the absolute position (software.md §4.14). A Bluetooth host gets an absolute
  pointer of its own in the module's HID service; a host whose system takes none (some tablets and phones) is set to
  relative motion, and the KVM parks its cursor in a corner when the pointer comes onto it and steers it from there:
  close, not exact, and back in line at every edge it is pushed against.
- **Needs** the Mouse port in Normalized mode. The KVM keeps four arrangements, and each profile uses one of them or
  none: a "work" profile with the desk's, a "sofa" profile with the laptop and the tablet, a "gaming" profile without
  screen hop, where games get the relative mouse they need. Switching profiles switches the arrangement at once: no
  re-enumeration, no flash write.
- **Feel:** an absolute pointer isn't accelerated by the PC, so the KVM accelerates: Windows' "Enhance pointer
  precision" curve (default), libinput's adaptive profile as on Linux desktops, or flat; a speed setting for each.
- **Edges:** where the same computer's screens meet, the pointer passes (a gap between screens is jumped); toward
  another computer an edge holds the pointer until it is pushed further (100 pixels by default), never near the
  corners (so menus and window controls there stay easy to hit), never while a button is held, and only to a computer
  that is ready (a PC on and awake, a Bluetooth host connected). Any other edge is a wall.
- **Windows** maps an absolute pointer onto its main screen only. The KVM reaches such a PC's other screens with
  relative motion from where it last put the cursor; the host software, where it runs, reports the cursor whenever it
  rests, so what Windows' acceleration or a touchpad did is caught up. Linux maps the absolute pointer across all its
  screens.
- **Set up** in the host software's *Screen hop* page: drag the screens into place, or detect each PC's screens from
  the software running on it (a Bluetooth host's are added by hand); `odkvmctl screens`.
- Until firmware 0.1.12 there was one arrangement and screen hop was between PC1 and PC2 only.

## 5. Component selection (JLC stock of 2026-12-09)

"Class" is JLC's library class; every part below is Extended except the BOOTSEL button.  Extended parts cost a
one-off loading fee per order.  Stock is JLC's on 2026-12-09 (`hardware/tools/jlc_stock.py`); parts in **bold stock**
are thin or missing, see [hardware/jlcpcb.md](hardware/jlcpcb.md) §8.

| Ref | Function | Part | Package | Qty | LCSC | JLC stock | Notes |
|---|---|---|---|---|---|---|---|
| U601 | Host MCU / logic | **RP2354B** (RP2350, A4, 2 MB flash in-package) | QFN-80 10×10 | 1 | C39843328 | 7773 | 48 GPIO, nearly all used |
| U1101, U1201 | PC-facing devices | **AT32F405CCT7** (256 KB flash) | LQFP-48 7×7 | 2 | C47115471 | **70** | OTGHS1 to PC1 / PC2 (OTGHS1_R 25 **12 kΩ ±1 %**, D− 26, D+ 27), OTGFS1 to PC3 / PC4 (PA11 D− 32, PA12 D+ 33), PF11/BOOT0 44, NRST 7, SPI1 PA4–PA7 14–17, HEXT 5/6.  OTGHS needs VDD 3.0–3.6 V and adds about 30 mA while transferring (DS v2.03, §4.3.18) |
| U801, U901, U1001 | Hub-0 / Hub-1 / Hub-2 | **Microchip USB2514B-AEZC-TR** | VQFN-36 6×6 | 3 | C16251 | 12308 | strap-configured.  Hub-1's AT32F405 on port 4, Hub-2's on port 1 (the only port `NON_REM[1:0]` can mark, so only Hub-2 reports a compound device).  Hub-0's port 4 is Aux 1 |
| U1302, U1402, U1502 | Front-port router (Keyboard, Mouse, Aux 2) | **TI TS3USB3031RMGR** 1:3 USB 2.0 HS switch | WQFN-12 1.8×1.8, 0.4 mm | 3 | C2652459 | **40** | MHL → Hub-0, USB2 → Hub-1, USB1 → Hub-2; select pulls make Hub-0 the default |
| U701, U404 | Service / recovery switches S_RP, S_PC | **TI TS3USB221DRCR** 1:2 USB 2.0 HS switch | VSON-10 3×3 | 2 | C324071 | **0** | S_RP: RP2354B → Hub-0 (S high) or the SVC link (low); S_PC: PC4 → AT32 #2 OTGFS1 (high) or the SVC link (low).  10 kΩ pull-downs: low = recovery.  Out of stock in this package; the 1.5×2 mm RSE one is plentiful (jlcpcb.md §8) |
| U501, U502, U503 | Power muxes U_L, U_R, U_M | **TI TPS2121RUXR** (2.4 A limit; 24 V on IN/OUT) | VQFN-HR-12 2×2.5 | 3 | C485916 | 17905 | U_L: PC1 over PC3; U_R: PC2 over PC4; U_M: `5V_L` over `5V_R` (XCOMP priority, a GPIO each to change the preference, §6) |
| U302, U402 | PC3 / PC4 CC controllers | **TI TUSB320LAIRWBR**, DRP, I²C mode | X2QFN-12 1.6×1.6 | 2 | C132554 | 3140 | I²C0 at 0x67 / 0x47, wired-OR INT_N on GPIO7; ID gates the eFuse (a box attached as sink) |
| U303, U403 | PC3 / PC4 source eFuse | **TI TPS259472ARPWR** (back-to-back FETs, true reverse blocking) | VQFN-HR-10 2×2 | 2 | C3662789 | 6523 | 4.7 kΩ ILM: 0.71 A; 0.2 V/ms soft start; on only while ID is low |
| Q301, Q401 | PC3 / PC4 eFuse gate | **2N7002** N-MOSFET | SOT-23 | 2 | C8545 | 5170886 | ID low (a sink attached) turns it off and the eFuse on |
| Q302, Q402 | PC3 / PC4 OV-off | **AO3401A** P-MOSFET | SOT-23 | 2 | C15127 | 823140 | while the port sources, pulls its TPS2121 OV pin over VREF, so the mux never takes its own output back as an input |
| D303/D304, D403/D404 | PC3 / PC4 sink gate, TUSB320LAI supply | **BAT54WS** Schottky | SOD-323 | 4 | C124205 | 65368 | the sink gate (with 10 kΩ from the AT32's PB5) lets the firmware forbid the port as a power input |
| U1303, U1403, U1503, U1802 | Front VBUS switches | **TI TPS2553DBVR** adjustable limit, EN + FAULT | SOT-23-6 | 4 | C55266 | 28947 | about 1.18 A each.  OpenRower's SY6280AAC has no FAULT output, which the host software needs |
| U504 | 3.3 V rail | **TI TLV62569DBVR** 2 A buck | SOT-23-5 | 1 | C141836 | 307473 | with L501, Sunlord SWPA3015S2R2MT 2.2 µH (C43389) |
| U505 | RP2354B core supply (DVDD 1.1 V) | **TI TLV73311PDBVR** 1.1 V 300 mA LDO, ±1.4 % max | SOT-23-5 | 1 | C2865431 | 2537 | replaces the switcher's inductor (§6).  The RP2350 needs DVDD 1.05–1.16 V; this gives 1.085–1.115 V |
| U101–U401, U1301, U1401, U1501, U1801 | ESD (D+/D−, VBUS) | **ST USBLC6-2SC6** | SOT-23-6 | 8 | C7519 | 9355 | same part and JLC correction as OpenRower |
| D102, D202, D301, D401 | Rear VBUS TVS | **SMF5.0A** | SOD-123F | 4 | C193402 | 392299 | clamps at 9.2 V at 21.7 A; the parts behind it are rated 24 V (§6) |
| D101, D201, D302, D402 | ESD on CC lines | **Nexperia PESD5V0S2BT,215** | SOT-23 | 4 | C49338 | 27436 | |
| C515 | +5V bulk | **jieerrui MA10V220M6X8** 220 µF 10 V polymer, 28 mΩ | 6.3×7.7 | 1 | C46550458 | 66204 | |
| C1303, C1403, C1503, C1802 | Front-port VBUS bulk | **Honor Elec HV1C157M0607PZ** 150 µF 16 V polymer | 6.3×7.7 | 4 | C5246525 | 2198 | still USB 2.0's 120 µF per port at −20 %, with less inrush than 220 µF (§6) |
| J101, J201, J301, J401 | Rear USB-C (PC1, PC2, PC3, PC4) | **HRO TYPE-C-31-M-12** | SMD 16-pin | 4 | C165948 | 219906 | OpenRower footprint.  PC1 / PC2: 5.1 kΩ Rd per CC pin; PC3 / PC4: CC on the TUSB320LAI |
| J1301, J1401, J1801, J1501 | Front USB-A (Keyboard, Mouse, Aux 1, Aux 2) | **Molex 67643-0910** | THT R/A | 4 | C2798029 | 2482 | |
| SW1601 | Switch key | **MX-compatible switch** in a **HanElectricity CPG151101S11-2** hot-swap socket (Kailh CPG151101S11 equivalent) | MX 1u | 1 | C49352235 (socket) | 29835 | socket on the bottom, the switch plugged in afterwards.  What to order: §11 |
| SW601 | BOOTSEL (pinhole) | **XKB TS-1187A-B-A-B** | SMD 5.1×5.1 | 1 | C318884 | 395380 (Basic) | on RP2354B `QSPI_SS`, between PC3 and PC4 |
| D1601 | Key LED | **SK6812MINI-E** reverse-mount RGB | 3.2×2.8 | 1 | C5149201 | 283674 | bottom side, shines up through a cut-out into the switch's LED window; **last** in the LED chain, so a missing or damaged key LED cannot darken the others |
| D1602–D1607 | Status LEDs | **SK6812SIDE-A** side-emitting RGB | 4.0×1.6 | 6 | C5378721 | 2239 | bottom side, front edge, left to right: PC1 / PC3, Keyboard, Mouse, Aux 1, Aux 2, PC2 / PC4.  Light leaves the long face opposite the pads, lens 0.5 mm from the edge (0.12.0 had them turned into the board: errata E3) |
| U1601 | LED data buffer | **TI SN74AHCT1G125DBVR** | SOT-23-5 | 1 | C7484 | 26061 | 3.3 V GPIO → 5 V LED data |
| Y601, Y1101, Y1201 | 12 MHz crystals | **Abracon ABM8-272-T3** (Raspberry Pi's part) | 3225 | 3 | C20625731 | 2339 | RP2354B + both AT32F405s (the OTGHS PHY requires exactly 12 MHz); 10 pF load, so 15 pF C0G caps |
| Y801, Y901, Y1001 | 24 MHz crystals | **YXC X322524MOB4SI** | 3225 | 3 | C70590 | 283249 | hubs |
| U1701 | Bluetooth module (BT variant) | **Espressif ESP32-MINI-1-N4** | LGA-55 13.2×19.0 | 1 | C2980305 | 2946 | `Fit = BT` (§16) |
| R, C | passives | UNI-ROYAL 0402/0603, Samsung MLCC | | ~210 | as OpenRower | Basic | |
| J601, J1101, J1201 | Debug (optional) | Tag-Connect TC2030-NL pads (SWD ×3) | — | — | — | not assembled | firmware development only |

Rough cost: about $21.40 of parts a board at 500 boards, at JLC's prices of 2026-11-25, for a never-built two-PC
version with four front ports; 0.21.0 adds two TS3USB221, two TUSB320LAI, two TPS259472A, a third TPS2121 and two
USB-C, and has not been re-priced.  JLC's loading fees for 29 Extended lines come on top per order.

0.12.0's parts that 0.21.0 dropped: the service switch was a TS3USB3031 (U601), the PC OR an LM66200 (U401) in front
of one TPS2121 (U402), the third USB-C was PWR/SERVICE, and there was no TUSB320LAI, eFuse or module.

## 6. Power

```
USB-C PC1 VBUS ─► U501 TPS2121 IN1 (priority) ─┐
USB-C PC3 VBUS ─► U501 TPS2121 IN2 ────────────┴─ 5V_L ─► U503 TPS2121 IN1 (priority) ─┐
USB-C PC2 VBUS ─► U502 TPS2121 IN1 (priority) ─┐                                       │
USB-C PC4 VBUS ─► U502 TPS2121 IN2 ────────────┴─ 5V_R ─► U503 TPS2121 IN2 ────────────┴─ +5V (220 µF)
   +5V ├─► 4× TPS2553 ─► front USB-A VBUS (150 µF each)
       ├─► 2× TPS259472A ─► PC3 / PC4 VBUS (0.71 A; on only while a box is attached as sink)
       ├─► SK6812 LEDs
       └─► TLV62569 ─► 3V3 (hubs, MCUs, switches, module)
```

- **Every rear port can power the KVM**, a PC or a USB-C charger alike.  Each TPS2121 runs in XCOMP mode: IN1 while
  it is above 0.853 × IN2, IN2 otherwise or when IN1 is absent, with the 5 µs fast switchover.  The cascade gives
  **PC1 > PC3 > PC2 > PC4**.  A preferred port can be set (`power-prefer`): each mux's CP2 node takes a three-state GPIO
  through 1 kΩ (PMUX_L GPIO30, PMUX_R GPIO31, PMUX_M GPIO41; high = IN2, low = IN1, released = automatic).  U503's
  ST is on GPIO42, and the rail itself on GPIO40 (VSNS_5V, +5V × 47/147) for the sag warning.
  - The VCOMP mode ("the higher input wins") was rejected: it switches in 100 µs and only once the falling input is
    0–600 mV below the other, and two near-equal PCs could swap back and forth on their own cable drop.
  - Every port goes through two stages, so the drop is the same whichever feeds the rail, and a port taken out of its
    half mux (OV-off or the sink gate, below) never removes the board's only source.
- **PC3 and PC4 source a switch box** through a TPS259472A eFuse (0.71 A, 0.2 V/ms soft start, true reverse
  blocking, output rated 21–28 V).  The TUSB320LAI is a DRP; its ID output (low once a sink's Rd is attached) turns
  the eFuse on through a 2N7002 and, through an AO3401A, lifts the port's OV pin over VREF, so the half mux never takes
  the port's own 5 V back as an input.  A PC's source-only port never attaches as sink, so it never gets 5 V pushed into
  its own VBUS.  The port's VBUS carries 10 µF + 2 × 1 µF, within USB's 10 µF for a sink at attach (about 6 µF at 5 V
  after DC bias).
- **The sink gate:** the AT32F405 serving PC3 / PC4 drives PB5 into the same OV node through a BAT54WS and 10 kΩ, so
  the firmware can forbid that port as a power input (a box that sources must not feed the KVM back).
- **Voltage protection:** no part with a 6 V rating faces a connector.
  - Every rear port lands on a TPS2121 input (24 V absolute maximum) and, on PC3 / PC4, on the eFuse's output too;
    the front ports face the TPS2553s' outputs (7 V), behind their bulk capacitors.
  - The SMF5.0A at each rear connector clamps at 9.2 V at 21.7 A.  It cannot hold a 6 V part, because it only starts
    to conduct at 6.4–7.07 V; with the TPS2121 behind it, it need not (errata E4: 0.12.0's LM66200 was such a part).
  - Every TPS2121 input cuts off at VREF × 27.1/5.1 = 5.37–5.85 V (OV dividers 22k / 5.1k, also on 5V_L and 5V_R),
    so +5V stays under the TLV62569's 6 V.
- **Inrush** (simulated in ngspice for the single-mux path before the cascade; the cascade adds a second 56 mΩ):
  - **+5V:** soft-starts at 0.78 V/ms (SS 100 nF) behind the 2.4 A limit (47 kΩ ILM).
  - **Each front port:** the TPS2553 ramps its output in a fixed 1.1–1.5 ms whatever the load, so a port draws
    C·dV/dt: about 0.7 A into 150 µF.
  - **Four ports switched on together exceed the mux's 2.0–3.0 A limit:** +5V fell to 1.7–2.4 V, a brown-out.
    Switched on one at a time, 10 ms apart, +5V stayed at 4.85 V on a 3 A charger and 4.57 V on a 1.5 A PC port; a
    port that gives no more than 0.9 A still saw +5V dip to 3.78 V.  The firmware switches them on 15 ms apart
    (`power.rs` `STAGGER`).
- **The +5 V feed to the front ports** is an I-shaped band on In2.Cu: a 3.5 mm spine down the middle from U503 to a
  2 mm strip along the bottom edge, plus a 1.5 mm strip along the top edge (§11).  Modelled (`dc_drop.py`, the band
  as a sheet) it loses 65–87 mV at 4 × 0.5 A plus the 3.3 V buck, which leaves the ports at 4.44–4.52 V at full load
  from a 5.00 V source (4.73–4.80 V at a typical load); the two TPS2121 stages are most of the rest
  ([hardware/jlcpcb.md](hardware/jlcpcb.md) §5).
- **Back-powering:** each hub's VBUS_DET pin watches its own PC's VBUS. A hub only pulls up D+ toward a PC that is
  actually powered.
- **Advertised current:** the AT32F405s read PC1's and PC2's CC voltages with their ADCs; the TUSB320LAIs report PC3's
  and PC4's over I²C (Default, 1.5 A or 3 A).
- **Budget:** the electronics draw about 0.5 A from 5 V — roughly 0.35–0.45 A on 3V3 (three hubs, two AT32F405s at
  144 MHz, the RP2354B) plus the LED chain at up to ≈ 0.2 A at full white. Measure it on the prototype (§12 risk 5).
  The headroom left for peripherals depends on the source:

  | Source | Left for peripherals |
  |---|---|
  | PC USB 2.0 port (500 mA) | none — **not enough** |
  | PC USB 3 port (900 mA) | ~0.4 A — fine for a mouse and a modest keyboard |
  | PC Type-C 1.5 A | ~1.0 A |
  | PC Type-C 3 A, or a 3 A charger on any rear port | ~2.5 A — everything |

  On a PC-only supply at the low end of USB 2.0 and with a loaded port, the rail can sit near 4.4 V, just below the
  SN74AHCT1G125's 4.5 V recommended minimum. It still works (its VOH tracks VCC), and a charger or a 5.0 V source
  removes the case (report.md N1).

  An RGB gaming keyboard alone can draw 300–500 mA, and a webcam another 200–500 mA. The host software and the LEDs
  warn when the rail sags under the load (software.md §4.7), not from these figures: many PC ports give far more than
  they advertise.  0.12.0, measured on the first board (2026-11-17): under 1 W from the PWR port in every state, front
  devices included, far below the estimate above.

0.12.0: the PWR/SERVICE port on one TPS2121's IN1 (priority), PC1 and PC2 through an LM66200 OR on its IN2 (OV
dividers 47k / 10k, 5.76–6.27 V), the RP2354B reading the PWR port's VBUS and CC.

### 6.1 Budget with the Bluetooth module

The module (§16) runs from the same 3.3 V buck.
- **Peak:** the ESP32-MINI-1's datasheet (v1.8, table 16) lists only Wi-Fi peaks, the worst being 379 mA (802.11b at
  +19.5 dBm).  The firmware never starts Wi-Fi and its Bluetooth transmit draws less, so 379 mA is the budget's upper
  bound for the peak.
- **Average** with Bluetooth Classic and LE running: an estimate, about 100 mA (the dual-core Xtensa at 240 MHz and a
  4.2 controller).  Measure it on the first board with the module.

| Rail | Without the module | With the module | Limit |
|---|---|---|---|
| 3.3 V, average | 0.35–0.45 A | + about 100 mA (estimate) | TLV62569: 2 A |
| 3.3 V, peak | — | + 379 mA at most | 2 A; 22 µF + 100 nF at the module's 3V3 pad |
| 5 V, average (90 % buck) | about 0.5 A + LEDs | + about 75 mA | the source's advertised current |

- The buck has more than 1 A of headroom at the peak, so the module needs no separate regulator or load switch.
- The front-port budget the firmware reports (`Status.budget_ma`) takes `kvm_core::engine::BT_CURRENT_MA` more off the
  source when the module answers.  It is 30 mA, sized for an earlier, smaller module; the ESP32 wants about 75 mA
  there once measured.
- The board built without the module (the `_nobt` BOM, §16) draws exactly that much less.

### RP2354B core supply: external 1.1 V LDO instead of the internal switcher
The RP2350's internal switching regulator needs a polarity-marked 3.3 µH inductor, laid out exactly as on the Pico 2
(datasheet §6.3.8). Raspberry Pi recommends the custom Abracon AOTA-B201610S3R3-101-T; **JLC has 4 in stock**.

Alternatives searched:
- **No published alternative inductor.** The datasheet would accept any part that is fully shielded, 3.3 µH ±20 %,
  ≤250 mΩ DCR, ≥1.5 A saturation current and **polarity-marked**.
  - Raspberry Pi say they found no such part in 0806 size, and the EEVblog thread on this question names no tested
    substitute.
  - Small inductors are normally unmarked, and their winding direction is random along a reel.
- **Documented by Raspberry Pi: an external DVDD supply** (datasheet §6.1.3 and §6.3.7, Figure 24). Feed the core
  from an external 1.1 V regulator and disable the on-chip one.
  - The inductor is then omitted entirely.
  - The **Bus Pirate 5XL/6** ships this way, with "a Texas Instruments 1.1 V regulator", chosen because it is
    cheaper, smaller and "less fiddly" than the switcher.

**Chosen: external DVDD**, using the TI **TLV73311PDBVR** (1.1 V, 300 mA, JLC C2865431, 3592 in stock).
- **Wiring** (Figure 24):
  - VREG_VIN and VREG_AVDD are tied together and fed from 3V3 through a 33 Ω / 4.7 µF RC filter. Both must stay
    powered, because they run the power-on reset and brown-out detector.
  - VREG_FB → GND, VREG_PGND → GND, VREG_LX unconnected.
  - LDO output → all DVDD pins, with 100 nF at each pin and 1 µF at the LDO.
- **Margins:**
  - LDO accuracy is 1.085–1.115 V against the RP2350's 1.05–1.16 V DVDD range.
  - That clears the power-on-reset threshold (0.99 V max) with margin.
  - Sequencing is fine: DVDD comes up just after 3V3, as with the internal regulator (§6.1.8).
- **Firmware rule:** at boot, set the regulator to high-impedance (`VREG.HIZ = 1`), which saves about 400 µA.
  **Never** use its low-power mode with an external DVDD: in that mode its output is hard-wired to DVDD (§6.3.1).
- **Cost:** about 0.1 W of LDO heat (≈ 40 mA × 2.2 V) and no core-voltage scaling for overclocking, which this design
  doesn't use.
- **Fallback:** the Abracon part through JLC global sourcing, reproducing the Pico 2 / minimal-design layout. Its
  geometry is in `datasheets/rp2350-minimal-kicad/`.

## 7. User interface on the device

- **Key:** a tap selects the next PC in the rear panel's order (PC1, PC3, PC4, PC2, skipping ports with no PC,
  then the Bluetooth hosts that are ready). A long press (1 s by default,
  adjustable from 0.8 to 3 s) makes the next profile active (§4); for 1.5 s the front LEDs
  count its number from the left (one for profile 0, two for profile 1, …), then the port LEDs show its modes. Both are
  configurable: switch PCs, next profile, cycle the Aux 2 port's mode, or nothing. The LED under the keycap glows in
  the active PC's colour.
  - **Blinking red** (alternating with the active PC's colour, and in standby too): a part of the KVM doesn't work.
    This covers Hub-0, the +5V rail out of range at boot, for either AT32F405 its link, its PC hub, its firmware or
    its crystal, a PC3 / PC4 CC controller that didn't answer, and a Bluetooth module without its firmware. The PC LEDs
    show which side, `odkvmctl status` says what. A front port's power-switch fault stays on that
    port's LED.
  - **Held while the KVM powers up:** the AT32F405s get up to 5 more programming attempts. The RP2354B stops after 5
    failed attempts in a row, so it doesn't reprogram a chip at every power-up (software.md §4.9). Switching and
    configuration from software are allowed again too (§8). That press is neither a tap nor a long press.
  - **Pulsing white:** a firmware update, or software asking to be allowed again, waits for a tap (§8).
- **Status LEDs** along the front edge (on the board's underside, shining out below the ports):
  - **Left and right PC LEDs:** connection state (off = unpowered, dim = connected, breathing = suspended); the active
    PC is bright.  PC3 shares the left LED with PC1, PC4 the right one with PC2: the LED shows the one of the two that
    is active, or else the one whose link is further up (0.12.0: PC1 and PC2 only).
  - **One per USB-A port:** that port's mode (Normalized, Mirrored, Mirrored + identity, Passthrough, Pinned), shown as
    a colour.
- **Hotkey:** the default is **double-tap Scroll Lock** to switch back to the PC active before. Both taps are
  swallowed, so no PC sees Scroll Lock change. Hotkeys are fully configurable from `odkvmctl`, e.g. next / previous
  host in the rear panel's order or a direct "select PC3" combination, typed or learned by pressing it on the KVM's
  keyboard (software.md §4.5).
- **Clean switching:** on every switch, the old PC receives a "release all" report (no stuck keys). Keys still held
  during the switch are suppressed on the new PC until they are released. The keyboard's lock LEDs (Caps, Num) are
  updated to the new PC's state.
- **PCs off or asleep** (software.md §4.12; each setting can be turned off from `odkvmctl` or the GUI):
  - When the active PC is switched off, another one that is on becomes active. Nothing is saved for it: after a power loss
    the KVM finds the running PC from the PCs' states.
  - **Standby:** after 10 s without any PC in use, all LEDs go dark (optionally the key glows slowly instead) and the
    front ports switch off.
  - While the active PC sleeps, its keyboard and mouse stay powered and a key press wakes it; that key isn't typed.
  - A PC coming up, or the KVM's key, ends standby; the first press on the key only wakes the KVM.

## 8. Host software

**Transport.** The control interface is a vendor-defined HID interface inside the always-present composite device.
- No driver is needed on Windows, macOS or Linux. Linux needs one udev rule for non-root `hidraw` access.
- It is available on **both** PCs at all times, including the inactive one.
- The RP2354B holds the only copy of the state. A change made from either PC is pushed as an event to the app on both
  PCs.
- **Over Bluetooth** (with the module, §16; 0.1.52): a computer paired as one of the Bluetooth hosts reaches the same
  protocol through a GATT service of the module's, so a laptop or tablet that is only a Bluetooth host can be set up
  without a cable. Only bonded, authenticated hosts reach it, and each only once a tap on the KVM's key allowed it
  (from the host itself, or from a PC); firmware updates stay on USB (software.md §8.1).

**Front ends.** Both use the same protocol:
- **`odkvmctl`**: a cross-platform tray app plus CLI (proposed: Rust + hidapi, one static binary per OS).
  - The tray icon shows the active PC, with notifications on switch and on faults.
  - The CLI allows scripting, e.g. `odkvmctl switch pc2`, `odkvmctl port mouse mode identity`.
- **Browser** (Chromium-based browsers): the same window, built for the web, with zero install: over WebHID from a PC,
  or over Web Bluetooth from a Bluetooth host; the simulator otherwise (software.md §9 "On the web").

**What it reports**

| Scope | Reported |
|---|---|
| Per front port | device name, VID:PID, speed, interface summary (HID / non-HID, vendor channels detected); current mode and, in Auto, *why* it was chosen; **measured report rate (Hz)**; enumeration errors; over-current faults. For passthrough ports, the identity read during auto-detection (the device is then attached to the PC, not the KVM) |
| Global | active PC; each PC's link state (connected / suspended / unpowered); power source, advertised current and estimated headroom; link health (CRC errors, dropped frames); firmware versions of all three MCUs; self-test result |

**What it controls**
- Per-port mode: Auto, Normalized, Mirrored, Mirrored + identity, Passthrough; profiles of these (§4).
- Screen hop: the arrangements of the screens, which one each profile uses, the pointer's acceleration and speed, and
  the edges (§4).
- What a tap and a long press on the KVM's key do.
- Hotkeys and button behaviour.
- LED colours and brightness.
- PC-side polling: 125 µs, or 1 ms for picky BIOSes.
- VBUS power-cycle when a passthrough port switches.
- Switching from software, and firmware updates.

**Safety.** Software switching and configuration can be turned off from either PC, after an "are you sure" that says
what stops working. Turning them back on needs the key on the KVM: a tap within 30 s of asking for it from software
(the key LED pulses white meanwhile), or the key held while the KVM powers up. So a program on one PC cannot undo a
lock set from the other. Firmware updates always require a physical key press on the KVM, so a program on one PC
cannot silently install firmware that snoops on the other PC.

## 9. Firmware outline

The firmware is Rust on embassy; [software.md](software.md) §4–§5 describe it in full.  In outline:

- **RP2354B (`firmware/rp2354`: `embassy-rp`, its own driver for the native USB host controller):**
  - Core 0: USB host, HID parsing, normalization and mirroring, hotkey engine, switching state machine, LEDs, key,
    power monitoring, config storage, the Bluetooth module's UART.
  - Core 1: the two SPI links to the AT32F405s, and the AT32F405 programmer (the Artery ROM bootloader's SPI protocol
    over the link pins).
  - At boot, put the on-chip core regulator into high-impedance mode, because DVDD comes from the external LDO.
    Never use its low-power mode (§6).
- **AT32F405 (`firmware/at32f405`: `embassy-usb-synopsys-otg` on the dwc2 cores, OTGHS1 and OTGFS1):**
  - The descriptor set (normalized, mirrored or identity) is pushed by the RP2354B, and the AT32F405 re-attaches when
    it changes.
  - SPI slave with DMA.
  - Handles SET/GET_REPORT, boot protocol, suspend / remote wakeup, and the control interface.
  - A single image serves both AT32F405s; a strap pin tells it whether it is #1 (PC1 over OTGHS1, PC3 over OTGFS1)
    or #2 (PC2, PC4).
- **Link protocol:** framed, with sequence numbers and CRC.
  - RP2354B → AT32F405: reports, descriptor sets, control-interface replies.
  - AT32F405 → RP2354B (with an IRQ line): output/feature reports, control-interface requests, VBUS/CC status.

## 10. Flashing and bring-up without a programmer

A USB-C cable and a paper clip are the only tools needed.

1. **First flash (blank chips straight from the assembler):**
   1. With empty flash, the RP2354B's ROM boots into its USB bootloader. The two TS3USB221s' pull-downs connect the
      RP2354B's USB to the **PC4** port's data lines (S_RP and S_PC low), so you plug a computer into that port.
      0.12.0: the **PWR/SERVICE** port, which needs SVC_SEL held high by hand (hardware/errata.md E2).
   2. An `RP2350` drive appears. Copy `kvm.uf2` onto it.
   3. That UF2 bundles the RP2354B firmware and the AT32F405 image. On boot, the RP2354B drives each AT32F405's BOOT0
      and NRST into its ROM bootloader, then programs it over the link's SPI1 pins (PA4–PA7). This takes a few
      seconds, and no SWD probe is involved.
      - **Second programmer-free path:** in bootloader mode the AT32F405's ROM also offers **USB DFU on its own HS
        port**. That needs the 12 MHz crystal, which the design already has. With BOOT0 held, a PC on PC1 or PC2 can
        flash that side's AT32F405 directly through the hub.
   4. The firmware switches its USB over to Hub-0 (S_RP high) and PC4 over to AT32 #2 (S_PC high), and starts normal
      operation. 0.12.0: that link has D+ and D− crossed in the service switch, and the firmware swaps them back in
      the RP2354B's PHY ([hardware/errata.md](hardware/errata.md) E1).
   5. The built-in **self-test** runs:
      - Hub-0 enumerates;
      - both AT32F405 links answer, and PC3's and PC4's CC controllers;
      - each port power switch toggles without a fault;
      - the +5V rail is plausible;
      - Hub-1/2 are seen by their AT32F405 (via VBUS_DET);
      - the Bluetooth module, where fitted, runs the RP2354B's version (else it waits for the host software to send it).

      The result is shown as an LED colour code and in the host software.
2. **Normal updates:** from `odkvmctl` or the app on either PC, through the control interface to the RP2354B (not over
   Bluetooth, nor from the browser, which has no firmware files).
   - It writes into its inactive A/B flash partition, asks for a key press to confirm, and reboots in
     *try-before-you-buy* mode. A bad image rolls back automatically.
   - It reprograms the AT32F405s if their image changed. The host software then streams the Bluetooth module's
     firmware through it to the module, where fitted, if the module runs another version.
   - Alternatively, `odkvmctl reboot bootloader` and drop a UF2 on the drive that appears on PC4.
3. **Recovery:**
   - **RP2354B:** hold the pinhole button (BOOTSEL, on `QSPI_SS`) while plugging a computer into PC4, and the ROM
     bootloader comes up whatever is in flash. 0.12.0: the same on PWR/SERVICE (errata E2).
   - **AT32F405s:** the RP2354B can always force them into their ROM bootloader.
   - **Bluetooth module:** its BOOT strap is on the RP2354B's TX line, so the RP2354B can always get it into its ROM
     bootloader (a UART break across one of its resets) and program it again with the firmware the host software
     sends.
   - All bootloaders live in ROM, so the device cannot be bricked by a bad flash.

During firmware *development*, a debug probe still helps for stepping through code (a $5 Pico 2 running Raspberry Pi's
`debugprobe` firmware, on the optional Tag-Connect pads), but it is never required.

## 11. PCB
- **Stack-up:** JLC04161H-3313, 4 layers:
  - L1: signals and every USB HS pair where possible;
  - L2: solid GND;
  - L3: 3V3, with an I-shaped +5 V band split off: top and bottom edge strips and a spine down the middle (below);
  - L4: signals, and the HS pair hops where lanes cross.
- **HS pairs:** 0.15 / 0.15 mm, about 90 Ω differential over L2 (`tools/zsolve.py`; hardware/jlcpcb.md §4).
- **Power rails:** each rail is sized for the copper of the layer it runs on: L3 is 0.5 oz, so a rail there is 2.3 ×
  its outer width, capped at 1.39 mm.
- **The +5 V band** (`route.py` `PERIMETER_5V`): an I of L3, 0.85 mm inside the board edge: a 1.5 mm strip along the
  top edge, a 2 mm strip along the bottom edge (never the right side: the antenna keep-out) and a 3.5 mm spine
  joining them down the middle past U503 (x 158–167).  Nothing crosses it on any layer; the +5V pads reach it with a
  stub and a via, the front port switches from the bottom strip between the USB-A connectors.  Where a mounting hole or
  a USB-C shell leg cuts it, it goes round with a 1.5 mm ring.  U503's output reaches the spine through a 0.6 mm neck
  and three vias.  The spine splits the L3 3V3 plane in two; B.Cu bridges join the halves under the BOOTSEL key and
  between the Mouse and Aux 1 USB-A shells (`PLANE_BRIDGES`).  Modelled as a sheet (`dc_drop.py`), the +5 V net loses
  65–87 mV at 4 × 0.5 A plus the buck (hardware/jlcpcb.md §5).  No high-speed USB pair runs on L4 over the band
  (`route.py` `HS_PAIR_NETS`; L4 refers to L3): H1_A2 and H2_KB cross the spine on L1, over the L2 GND.  Only Hub-0's
  full-speed H0_KB does (11 mm), where the reference change does not matter.  0.12.0: an ordinary +5 V track, 59–91 mV at the USB-rated
  load.
- **Crystals:** crystal lines stay on L1/L4 with as few vias as possible; other nets keep out of a crystal's footprint
  and 0.5 mm off its lines, except right at the chip. The RP2354B's 1 kΩ sits at its XOUT pin, as in Raspberry Pi's
  minimal design.
- **Board:** 120 × 80 mm. JLC assembles both sides: the per-pin decoupling caps under the chips, the OV and strap
  resistors of the power path, the key's hot-swap socket, the key LED and the six side LEDs are on the bottom; only the
  switch itself is plugged in by hand.
  - **Rear edge:** USB-C PC1, PC3, PC4 and PC2 at a 30 mm pitch (x 115 / 145 / 175 / 205); BOOTSEL (SW601) between PC3
    and PC4, under the lid's pinhole.  0.12.0: PC1, PWR/SERVICE and PC2 at a 45 mm pitch.
  - **Front edge:** the Keyboard, Mouse, Aux 1 and Aux 2 USB-A ports at a 26 mm pitch, centred (x 121 / 147 / 173 /
    199), each with its status LED under it on the bottom side; the two PC LEDs sit on the bottom too, just inboard
    of the front mounting holes.  0.12.0: Keyboard, Mouse, Other at a 35 mm pitch.
  - **Centre:** the MX key at (160, 153.5), behind the gap between the Mouse and Aux 1 ports.  Under or within 2.25 mm
    of its 18.1 mm keycap outline sit only low parts: 0402s (C617, C810 under the outline; R1401, R1402, R701, R602),
    the crystals Y801 (0.41 mm) and Y601 (1.16 mm), the Mouse and Aux 1 USB-A bodies (1.44 mm) and C1802's 150 µF
    (2.2 mm).  The keycap only moves straight down, so no height collides, but a case rim or post round the key must
    leave them room.
- **Floor plan** (`kvm/board.py` `PLACEMENT`, rows from the rear edge): identical local macros first, then the rest.
  - **Rear strip:** each USB-C keeps its own macro.  PC1 / PC2: the input macro (USB-C, ESD, then the hub with its
    ports south, upstream and crystal west; Hub-1 U901 under PC1, Hub-2 U1001 under PC2, PC2's macro PC1's moved by
    90 mm, passives included).  PC3 / PC4: the middle-port macro (connector, ESD, CC clamp, VBUS clamp) and the output
    power macro east of it (the two FETs, the TUSB320LAI, the eFuse).  Between the ports: U501 (gap PC1 | PC3), BOOTSEL
    and the +5V bulk dead centre with U503 below them and the 3.3 V buck east of them (gap PC3 | PC4), U502 (gap
    PC4 | PC2); U501 and U502 share one mux macro.
  - **Row 2:** AT32F405 #1 (U1101) below Hub-1, the RP2354B (U601) left of the key, AT32F405 #2 (U1201) turned 180°
    so its OTGHS faces south; each AT32's SPI side faces the RP2354B.  S_RP (U701) between the RP2354B's USB and Hub-0,
    S_PC (U404) east of PC4 on the way to AT32 #2's OTGFS1.
  - **Row 3:** the MX key; Hub-0 (U801) on the patch east of it.
  - **Front row:** four output macros: USB-A at the front edge; behind it a column with the ESD right behind the
    D−/D+ pins and the 1:3 router north of it (none for Aux 1), the VBUS switch and its resistors west of the ESD, the
    150 µF bulk in the gap west of the connector (Keyboard's north-west of it, behind mounting hole H1603).
  - **The module** (U1701) in the south-east corner, its antenna at the east edge (§16).
- **Auto-placed passives** stay out of an escape ring around each fine-pitch IC. They keep 0.35 mm apart, so a
    track fits between any two, and sit on the side of their pin that faces their other connection.
- **USB lanes** (`route.py` `LANES`): each PC hub's three router lanes leave its south side and run to the routers
  behind the front ports; the outermost lane always turns last, so no two lanes cross.  Lengths from
  `check_usb_si.py` (2026-12-09): the longest is Hub-2 → Keyboard router, 137.9 mm (2 via pairs), then Hub-1 → Aux 2
  router at 110.6 mm and Hub-2 → Mouse router at 86.4 mm; every pair at 0.00 mm of skew but the connector breakouts
  (0.12 mm on PC1 / PC2), 0 hard failures.  Hub-0's full-speed links to the routers run 20–78 mm.
- **In the case:** the side LEDs shine out below the ports through windows in the case under the board.  Four M3
  holes: two in the rear corners, and two at y = 170 near the front corners.  The bottom side carries the key's socket
  and LED, the six side LEDs and 0402 parts (at most 0.5 mm tall), so the case can have a support post right next to
  the key.  0.12.0: the PC LEDs at the front corners on the top, the case's holes in the front panel.
- **Key parts** (JLC assembles the socket and the LED with the rest of the bottom side; the switch and keycap are
  plugged in afterwards). What to order:

  | Item | Part | Note |
  |---|---|---|
  | Hot-swap socket | **HanElectricity CPG151101S11-2** (LCSC C49352235; the Kailh CPG151101S11, C2803348, had no stock) | bottom side, two pads, **JLC** |
  | Switch | any **MX-compatible switch, 5-pin (PCB-mount) preferred**, with an **LED window or clear housing** | 5-pin: the two plastic pegs locate it without a plate. 3-pin plate-mount switches fit too, but have no pegs to locate them |
  | Keycap | 1u MX-stem keycap, **translucent or shine-through** | |
  | Key LED | **SK6812MINI-E** (LCSC C5149201) | bottom side, body through the cut-out, lens up, **JLC** |

  Every MX switch has its LED window opposite its two contact pins, and the footprint puts the LED there, so any
  switch with a window lines up.
- High-Speed paths (front port → switch → PC hub, and hub ↔ AT32F405) are kept short and symmetric with no stubs. Both
  D+/D− pin pairs on the USB-C connectors are tied right at the pads, using OpenRower's breakout as the model.
- Each connector shield connects **directly to GND** (the `SH` pads of every USB-C and USB-A footprint).
- Parts are chosen for JLCPCB/LCSC PCBA. The 0.4 mm QFN switches and the QFN-80 MCU are not hand-solder friendly.

## 12. Risks and de-risking
1. **HS device on the AT32F405:** settled on the 0.12.0 board, where both AT32F405s run as High-Speed devices.  The
   added latency is still to be measured with a USB analyser or an LED-to-photodiode rig.
2. **Mirrored + identity versus vendor software:** test the makers' configuration software of several mice and keyboards against the composite with appended
   interfaces. There is no hardware fallback any more (§4): OTGFS1 serves PC3 / PC4.
3. **AT32F405 bootloader:** settled on the 0.12.0 board, where the RP2354B programs both AT32F405s over SPI1
   (PA4–PA7, datasheet table 5).
   - In bootloader mode the ROM also listens on:
     - USART1 PA9/PA10 and USART2 PA2/PA3;
     - I2C1 PB6/PB7, I2C2 PB10/PB3 and I2C3 PA8/PB4;
     - CAN1 PB8/PB9;
     - OTGFS1 PA11/PA12;
     - OTGHS1.
   - The schematic keeps those pins unconnected, or connected only to signals that stay quiet during flashing, except
     OTGFS1, which carries PC3 / PC4 on 0.21.0.  S_PC parks PC4 while AT32 #2 is in its ROM, so PC4 never sees the
     ROM's DFU device (`board.rs` `At32Lines`); PC3 has no switch, so a PC there may see it while AT32 #1 is
     reprogrammed (open: check at bring-up).
4. **JLC stock (2026-12-09):** the TS3USB221 in its VSON package is out (0), the TS3USB3031 (40) and AT32F405CCT7 (70)
   are thin.  Re-run the stock check before ordering, and use JLC pre-order, global sourcing or the TS3USB221's UQFN
   package (hardware/jlcpcb.md §8).  The Abracon inductor is not needed (§6).
5. **The power budget** is an estimate. Measure the 3V3 draw on the prototype (0.12.0: under 1 W in every state).
   **The port voltage** at full load is modelled at 4.44–4.52 V (§6, §11; above USB's 4.40 V low-power limit, under
   its 4.75 V): measure it under load on the prototype, at the Aux 1 port (the lowest) and the Mouse port.
6. **Mouse and keyboard compatibility** through Hub-0 at FS: test with the actual peripherals you will use.
7. **TS3USB3031 HS signal integrity:** it is a single analog switch with 1 pF and 4.5 Ω on its USB1/USB2 paths, well
   within USB 2.0 margins, and both PCs' passthrough runs on those; Hub-0, at full speed, takes the MHL path (§3.5).
   Verify both with an eye-pattern check or a long `fio` copy on a flash drive in passthrough.  0.12.0: PC1's
   passthrough runs on the MHL path, specified at 1.5–3.3 V signal levels (about 5 Ω and 1.3 pF at USB HS levels), so
   test PC1 first there (report.md F4).
8. **PC3 / PC4 and the boxes:** the AT32F405's OTGFS1 as a device to a PC and as the master of a switch box, the
   TUSB320LAI role swaps and the TPS2121 cascade's hand-over are untried on hardware.  DEVELOPMENT.md has the
   bring-up checklist.

## 13. Leaner alternative (not recommended)
Drop the three hubs and the three switches. Use 2× RP2354, each a Full-Speed device to its PC and each running a PIO-USB
host.
- **Cost:** about $10 less.
- **Trade-offs:**
  - about 0.5 ms more average latency;
  - PIO-USB compatibility risk;
  - no passthrough, so non-HID devices on the Aux ports won't work at all, and vendor software can only be supported
    through Mirrored + identity.

## 14. KiCad workflow (adopted from OpenRower)

The sister project `../OpenRower/hardware` generates its KiCad files from scripts, checks them, and derives JLC's
placement corrections from data instead of guesswork. Its tools get **copied** into `hardware/tools/` here and adapted
there; OpenRower itself is never modified.

| Tool in `hardware/tools/` | Origin | Role |
|---|---|---|
| `sexpr.py`, `check_netlist.py` | copied from OpenRower | S-expression I/O; KiCad netlist vs. the generator's pin map |
| `gen_symbols.py` | new | `KVM.kicad_sym`: the custom symbols (hardware/README.md lists them) |
| `gen_footprints.py` | new | footprints converted from JLC's own EasyEDA land patterns (TPS2121 RUX, TPS25947 RPW, SK6812SIDE-A, ESP32-MINI-1), the TUSB320LAI by hand, the MX switch in a Kailh hot-swap socket (socket pads on the bottom), the logo |
| `gen_schematic.py` | adapted | netlist block by block, from `kvm/board.py`. References are numbered per block (R501…), and symbols are laid out automatically on one A0 sheet |
| `gen_pcb.py` | adapted | creates the 4-layer board; places the main parts from `kvm/board.py` `PLACEMENT` and every passive automatically next to the pin it serves |
| `check_spacing.py` | adapted | courtyards (circles measured as circles), pad gaps, edges. No JLC rails at 120 × 80 mm |
| `jlc_align.py` + `jlc_corrections.json` | adapted | JLC rotation/offset per LCSC part, solved from EasyEDA pad data: 67 parts (the boxes' included), with residuals of 0.28 mm or less; `jlc_cpl_check.py` checks every CPL row against the board |
| `make_fab.py` | adapted | JLC BOM + CPL (corrections applied; only parts with an LCSC number), the hand-assembly list, 4-layer gerbers, drill |
| `route.py` | extended | 4-layer router, described below |

**Router (`route.py`).** It is OpenRower's exact-geometry grid A* (0.05 mm) with rip-up, extended for this board:
- **Layers and planes:** signals on F.Cu and B.Cu (equal cost); slow signals and power may also use In2.Cu, where the
  +3V3 pour flows around them. In2 stays solid under (and 0.6 mm beside) every high-speed B.Cu USB pair, its reference.
  Slow tracks may cross under Hub-0's full-speed pairs. In1 stays a solid GND plane. A check after routing re-routes In2 tracks that would cut a +3V3 connection off the plane.
- **Plane vias first:** every GND pad gets a via to In1 and every +3V3 pad one to In2 before any signal is routed;
  plane pins between USB pins (the hubs' VDD33) get theirs even before the pairs. A signal blocked only by such
  fan-out copper lifts it, and the pad gets a new via at the end. When signals wall a pad in, they are ripped up.
- **Fine-pitch ICs:** no F.Cu inside a QFN's pin ring and no vias just outside it; wide power tracks stay out of the
  RP2354B, hub and AT32 areas unless they have a pin there.
  - **Staggered via fan-out:** every used pin of the RP2354B, the three hubs, both AT32s and the service switches (shallow
    rows there, so its select pin's via sits just below it) gets a planned way out:
    straight out, one 45° jog, then a via in a near or a far row, alternating along the side. Vias are 0.6–0.8 mm
    apart along the side, so vias in one row are two via widths apart or more, and the rows spread into the corner
    space where the depth allows.
  - USB and SPI pins are planned first, then the north, south, east and west sides. USB pair pins keep their pair
    fan-out instead.
  - A signal pin's way out is a reservation: other nets keep off it, and the net itself may use it or not. It goes once
    the net is routed. Plane pins get theirs as copper.
  - Where a plan is blocked (a pair or a part in the way), the nearest legal site within 1.6 mm is used, if a short
    path reaches it.
  - A pin with no legal via site at all still keeps its **straight radial run** as a lane-only reservation, added
    after every other pin's site is placed so it cannot take one: without it, the next net routed past such a pin's
    exit sealed it.  The lane is what every pin has; the net leaves along it and turns where it ends.
  - A pad whose only way out is into its own part gets the same treatment, by hand (`PAD_ESCAPE_INWARD`): each rear
    ESD's VBUS pad sits between its pair's two exit stubs, and the one slot with room for a via is shared with the
    GND via of the pad beside it, so the VBUS via takes the slot's east half and `plane_fanout` puts the GND via west
    of it.
  - In front of the RP2354B's pins, F.Cu moves are radial only (0.8 mm deep).
  - Each input hub's CFG1 pin (under the upstream pair's westward run) and AT32 #1's NRST pin (beside its crystal) get
    no via site and leave on F.Cu.
- **Windowed search:** each connection is searched inside a window around its ends, which is grown on failure. A failed
  search is retried from the pin's end: from the open side, the search can run out of steps before it finds a pin's
  way out of a dense fan-out.
- **Full-speed USB lines** (normal nets) route one line at a time. While a line routes, the straight exits of the IC
  pins still waiting stay clear: its partner's pins (so its via cannot land in front of them) and its own pins'
  neighbours (so it cannot wrap round in front of a select pin).
- **Power rails** are sized from the current they carry (IPC-2221 external chart, 20 °C rise, for the copper of the
  layer they run on: `rail_width()` and `POWER_CURRENT` in `tools/route.py`; +5V itself is the band of §11). A rail runs at that width the whole way and necks down only at a pad narrower than the rail —
  within 0.5 mm of its own pad, or through a dense IC's via fan-out, whose pin is otherwise unreachable at full
  width. A bottleneck anywhere else is cleared by rip-up, so a rail is never thinned just to squeeze past another
  net's via or pad. On +5 V the LEDs, their buffer and decoupling join last, on 0.3 mm branches, so no port switch
  hangs off a thin LED branch. The rails go in `POWER_ORDER`: into the power path first (the four PC VBUS, then
  5V_L / 5V_R), then the 3.3 V and core supplies, then out of it to the front ports.
- **The board edge stays clear.** No track and no via comes within `EDGE_KEEP` (1.6 mm) of the board edge, except
  near a pad of that net, so the parts mounted along the edge (the side LEDs, the connectors) keep their escape.
  A track pays a heavy per-step cost there, a via is barred. The status LED chain is also routed *before* power: its
  data line runs the length of the front edge between the LED pads, where a wide +5 V rail used to take the space
  first and cut the chain off (the baseline board left two chain links unrouted because of it).
- **USB differential pairs:**
  - A 0.45 mm "fat" centre line is routed and then split into two coupled 0.15 mm lines, 45° turns only.
  - Via pairs handle layer changes.
  - Fan-out stubs reach pads of any pitch, from 0.4 mm QFN to 2.0 mm USB-A.
  - A swap macro handles the two AT32 ↔ hub links, whose pin order otherwise forces a D+/D− crossing.
  - The long hub → router links follow a **lane plan** (`LANES`): waypoints in the middle of each straight run, each
    with its layer and direction.
    - Each leg between waypoints stays on one layer. Layer changes happen only at waypoints, as via pairs.
    - Waypoints at both ends of every corner keep lanes from cutting across the inside of a corner, where an inner
      lane runs.
  - Each hub's three switch links are retried in every order until all three route.
  - Hub-0 runs at Full Speed: its links are routed as pairs after the HS lanes and the AT32 SPI, preferring B.Cu, with
    one lane (Keyboard, north of AT32 #1 on B.Cu) so they leave the AT32's F.Cu side free.
- **Priorities:** USB, SPI and crystal nets are only ever ripped up for each other, never for a lower-priority net.
  - The signal order puts the short local nets first, then every other net on the RP2354B in nesting order, the hub
    straps, the power rails, the control lines, and the rest by length.  The hub straps go in the plain short-net
    order: a crossing between strap lines is a *placement* fault (pull-downs in the opposite order to their pins) and
    is fixed in the placement, not by routing one strap first.
  - The rip-up search for a blocked net only goes through copper that may be ripped. It never crosses a pair, a
    protected net or a net at its rip-up limit, so it finds the nets that can make room.
  - A net walled in by the fan-out reservations of nets still waiting has those nets routed first.
  - A routed pair drops its escape corridors before the next fan-out.
- **Speed and observation:** the A* inner loop is C (`tools/astar.c`, loaded with ctypes, identical results to the
  Python reference); threads plan the next nets and commit them in order, re-planning any plan whose search area changed,
  so results equal one-by-one routing. `route.py --live` serves an all-layer live view on http://localhost:8765/.
- **Fixed copper:**
  - the USB-C D+/D− row joins (D− behind the pads, D+ in front of them, leaving a clean D+-west pair);
  - straight runs through each flow-through ESD;
  - direct USB-A → ESD lines;
  - 3 × 3 via arrays in the QFN exposed pads.

**Part orientation rules.**
- **JLC corrections:** all JLC rotations and offsets come from `jlc_align.py`, never from memory. On this board:
  - SOT-23-5 and most SOT-23-6: +180°;
  - QFN-36, LQFP-48, SOT-583, TSSOP-10 and USBLC6-2SC6: +270°;
  - HRO USB-C: −1.50 mm along its axis;
  - USB-A: (+3.5, +1.36) mm, because its KiCad origin is pin 1.
- **Polarity:** the LEDs are 4-pin parts matched by pin number. There are no 2-pin polarized parts.
- **RP2354B core supply:** external LDO (§6), so there is no polarity-sensitive inductor to orient.
  - The crystal, the decoupling and the USB pins still follow Raspberry Pi's minimal design in
    `datasheets/rp2350-minimal-kicad/`.
  - The Abracon fallback would copy that design's regulator block, including the direction of the inductor's
    polarity dot.
- **Side LEDs:** the SK6812SIDE-A footprint comes from JLC's land pattern. Light leaves on the long face opposite the
  pads, so the LEDs sit with their lens 0.5 mm from the front edge, on the bottom side (0.12.0 had them turned
  into the board: hardware/errata.md E3).
- **Key LED:** KiCad's SK6812MINI-E reverse-mount footprint, flipped to the bottom 5.08 mm south of the switch centre,
  under the switch's LED window. The router treats its cut-out as board edge.
- **Silkscreen:** references of 0402/0603 parts go on F.Fab, so the silkscreen stays readable (as OpenRower).
- **Origin:** the place/drill origin is the bottom-left corner, shared by the CPL and the gerbers.

## 15. Datasheets

**Downloaded** to [datasheets/](datasheets/):
- **MCUs:**
  - `rp2350-datasheet.pdf`, `hardware-design-with-rp2350.pdf`, `rp2350-product-brief.pdf`, `pico-2-datasheet.pdf`;
  - `rp2350-minimal-kicad/`: Raspberry Pi's RP2350A minimal design (KiCad schematic, PCB and BOM), the layout
    reference for the regulator, crystal and USB;
  - `DS_AT32F405_402_V2.03_EN.pdf`, `RM_AT32F402_405_EN_V2.02.pdf`, `AN0184_AT32F402_405_Get_started_guide_V2.0.3_EN.pdf`
    (all supplied by you). `at32f402-405-datasheet.pdf` is the older Chinese v2.02 and is superseded;
  - `stm32f722-723-datasheet-DS11853-rev3-2017-OUTDATED.pdf`. This 2017 revision predates the F723 in LQFP-100; it is
    kept only for reference now that the STM32 is dropped.
- **USB and switching:** `usb2514b-datasheet.pdf`, `ts3usb3031.pdf`, `ts3usb221.pdf`, `tusb320lai.pdf`;
  `ts3usb30e.pdf` (an early draft's service switch).
- **Power:** `tps2121.pdf`, `tps2553.pdf`, `tps25947.pdf` (the TPS259472A eFuse), `tlv62569.pdf`, `tlv733p.pdf`
  (RP2354B core LDO); `lm66200.pdf` (0.12.0's PC OR), `lm66100.pdf`.
- **Protection and logic:** `usblc6-2.pdf`, `sn74ahct1g125.pdf`.
- **LED:** `sk6812mini-e.pdf`, `sk6812side-a.pdf`.
- **Bluetooth module:** `esp32-mini-1_datasheet_en.pdf`; `esp32-c3-mini-1_datasheet_en.pdf` (an earlier draft's).
- **Connectors and socket:** `hro-type-c-31-m-12.pdf`, `gct-usb4105-drawing.pdf`, `cnctech-1001-011-01101-usb-a.pdf`,
  `kailh-cpg151101s11-hotswap-socket.pdf`, `hanelectricity-cpg151101s11-2-hotswap-socket.pdf`.
- **USB specs:** `usb-hid-1_11.pdf`, `usb-hid-usage-tables.pdf` (HUT 1.6).

`an2606-…pdf` (STM32 bootloader, supplied by you) is no longer needed with the STM32 dropped.

**Still missing.** These sites blocked automated download:
- **Artery bootloader (ISP) protocol application note:** the SPI framing used for the RP2354B → AT32F405 flashing
  path. It is on Artery's documentation pages: https://www.arterychip.com/en/support/index.jsp?index=1
- **AT-START-F405** evaluation-board manual and schematic (for the prototype): https://www.arterychip.com/en/product/AT32F405.jsp
- **Molex 67643-0910** drawing (the Molex site timed out): https://www.molex.com/en-us/products/part-detail/676430910
- **Nexperia PESD5V0S2BT** (HTTP 403): https://www.nexperia.com/product/PESD5V0S2BT
- **Abracon AOTA-B201610S3R3-101-T** datasheet: https://www.lcsc.com/product-detail/C42411119.html (the inductor's
  footprint already comes with Raspberry Pi's minimal design)

Not needed any more with the STM32 dropped: DS11853 (current revision), RM0431, AN4879, AN4286 and ES0360. st.com
refused all connections from here.

## 16. Bluetooth hosts and devices

Up to four extra hosts (PCs, tablets, phones) take the KVM's keyboard and mouse over Bluetooth, alongside the USB PCs.
They are lesser targets: the KVM's own keyboard, mouse and media reports only (no mirroring, identity or
passthrough), and the window and the LEDs stay the USB KVM until a host is paired. At the same time the module takes
up to four Bluetooth keyboards, mice and other input devices: each is one of the KVM's devices as a front port's is,
normalized or off, following the active host or pinned to one (§4). A host's software may also control the KVM through
the module, once the KVM's key allowed that host (§8). Firmware and control protocol: software.md §4.13.

- **Module:** ESP32-MINI-1-N4 (U1701, LCSC C2980305), pre-certified, with its PCB antenna: the original ESP32, the one
  Espressif chip with Bluetooth Classic as well as LE, so a gamepad that pairs only over Classic (the PS5 controller)
  works too; the firmware reads no Classic keyboards or mice. It runs `firmware/esp32`, the same as an ESP32 board on
  a front port. Its RAM is the limit (128 KB of main DRAM with the radio on; software.md §4.13), and its LE controller
  is the older 4.2 one.
- **Placement:** on the top side near the south-east corner (centre 207.3 / 156.0), its antenna end at x 219.5, 0.45 mm
  inside the east edge (nothing overhangs the board), south-east of Hub-2's lanes; its UART pads face south.  A rule
  area keeps every copper layer, every plane included, out from the antenna's start to the edge and 15 mm along the
  edge each side (Espressif's clearance).  The module's ground pads join the F.Cu ground pour.  The OSHW logo sits
  north of it at (210, 137.5), the OpenDynKVM logo at the rear-left (128.7, 119.7), printed over tented vias.
- **Interface:** UART0 on GPIO28/29 (RXD0 = IO3, TXD0 = IO1).  IO0, its download strap, is on the RP2354B's TX line
  (`ESP_RXD`) with a 5.1 kΩ pull-up (R1702), and EN on GPIO9 through 1 kΩ (R1703), so the RP2354B gets the module into
  its ROM bootloader with a link command, or with a UART break across a reset it makes on EN.  It then programs the
  module with the firmware the host software streams through it (the RP2354B keeps none of it, and takes only the
  image its own firmware was built with).  IO2 and MTDI (IO12) are left open for their internal pull-downs (download
  needs IO2 low, MTDI low selects 3.3 V flash).  The bypass is Espressif's 22 µF + 100 nF.
- **Without it on the board:** an ESP32 or ESP32-C3 board with a USB port, on a front port, can be the module instead
  (0.12.0, or the `_nobt` variant): the same firmware over its USB serial port, programmed through the RP2354B as the
  fitted module is. It takes that port; an ESP32 board with other firmware is never touched (software.md §4.13).
- **Assembly variants:** the module and its six parts carry `Fit = BT`. `tools/make_fab.py` writes the BOM and CPL
  with them (`jlcpcb_*.csv`) and without them (`jlcpcb_*_nobt.csv`). The same firmware runs both, and 0.12.0: it looks
  for the module at boot and leaves Bluetooth out when there is none.
- **Selling it:** the radio is covered by the module's grants (FCC ID label "Contains FCC ID …", RED declaration with
  the band and the maximum power in the manual). Calling it Bluetooth needs a Bluetooth SIG listing ($12,000 per design
  for an Adopter, 2026), with or without advertising the word. Until then, build the `_nobt` variant, or call it
  wireless; the firmware needs no change either way.
