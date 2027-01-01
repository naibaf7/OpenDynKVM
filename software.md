# OpenDynKVM: firmware and host software

Implements the behaviour in [design.md](design.md) on the rev-5 board in [hardware/](hardware/). Everything here is Rust.
C/C++ is the fallback for two specific parts, each with a decision gate (§11).

## 1. Decisions

| Component | Runs on | Language / main crates | Notes |
|---|---|---|---|
| [`firmware/rp2354`](firmware/rp2354) | RP2354B | Rust, `embassy-rp` 0.10, `embassy-usb-host` 0.1 | Own driver for the RP2350's **native** USB host controller (§4.2). |
| [`firmware/esp32s31`](firmware/esp32s31) | ESP32-S31, an experimental port | Rust, `esp-hal` 1.3, `esp-rtos` 0.5, `esp-radio` 1.0 (release candidate), `embassy-usb-synopsys-otg` 0.5, `trouble-host` 0.8 | The RP2354B's and the Bluetooth module's work on one chip, with `firmware/common` (§4.15). |
| [`firmware/at32f405`](firmware/at32f405) | 2 × AT32F405 | Rust, `at32f4xx-pac` 0.4, `embassy-executor`, `embassy-usb-synopsys-otg` 0.4 | The OTGHS core is a dwc2; the AT32-specific parts are clocks, PHY power-up and the SPI slave. |
| [`firmware/esp32c3`](firmware/esp32c3) | an ESP32-C3 board on a front port (a dongle, §4.13) | Rust, `esp-hal` 1.2, `esp-rtos` 0.4, `esp-radio` 1.0 (beta), `trouble-host` 0.8 | Bluetooth LE keyboard and mouse towards up to four hosts (§4.13). |
| [`firmware/esp32`](firmware/esp32) | the ESP32-MINI-1 module on 0.21.0 (when fitted), or an ESP32 board on a front port | Rust (Xtensa toolchain), the ESP32-C3 firmware's modules, `kvm-classic`, a patched `esp-radio` | The same, dual mode: Bluetooth Classic gamepads too (§4.13, "The ESP32 module"). |
| [`software/odkvmctl`](software/odkvmctl) | Windows, Linux | Rust, `hidapi`, `clap`, `egui`/`eframe`, `tray-icon` (Windows), `ksni` (Linux) | One crate, two binaries: `odkvmctl` (CLI) and `opendyn-kvm` (window + tray icon). |
| [`crates/`](crates) | all of the above | Rust, `no_std` | Protocols, HID parsing, switching logic, USB device core. Tested on the PC with `cargo test`. |

**Changes against design.md §8–§9:**
- Firmware is Rust/embassy on both MCUs instead of C/pico-sdk/TinyUSB.
- The PC-side MCUs do not build descriptors. The RP2354B sends each AT32F405 a complete **descriptor set** (§7), and
  a generic device core serves it. All descriptor logic therefore lives in one image, and the AT32F405s rarely need
  reflashing.
- `odkvmctl` is split into a CLI and a GUI binary, because a Windows GUI program cannot also print to the console it was
  started from.

**Why Rust is practical on both MCUs (crates.io, October 2026):**
- **RP2354B:**
  - `embassy-rp` covers PIO, SPI with DMA, ADC, flash, multicore and the ROM API. It has no host-mode driver for the
    native USB controller.
  - `embassy-usb-host` provides enumeration, a hub class and HID helpers on top of two small traits
    (`UsbHostController`, `UsbPipe` from `embassy-usb-driver` 0.2), including the `PRE` prefix for low-speed devices
    behind a full-speed hub, which is exactly Hub-0's situation.
  - The missing piece is a register-level driver of about 1000 lines. TinyUSB's `hcd_rp2040.c` and
    `cotton-usb-host` (an RP2040 host driver in Rust) are the references.
- **AT32F405:**
  - `at32f4xx-pac` is generated from Artery's SVD and covers every peripheral used here.
  - `embassy-usb-synopsys-otg` is HAL-independent: the HAL only supplies the register base, FIFO size and PHY type.
    The AT32's OTGHS has an internal UTMI HS PHY, which the driver supports as `PhyType::InternalHighSpeed`.
  - Artery-specific: the PHY is powered up through `GCCFG.PWRDOWN` (bit 16, 1 = transceiver on) and VBUS sensing is
    switched off through `GCCFG.VBUSIG` (bit 21), RM v2.02 §21.6.3.12. Both are a few lines in our wrapper.

## 2. Repository layout

```
Cargo.toml                 host workspace: crates/* + software/odkvmctl + xtask (firmware is excluded)
crates/
  kvm-proto/               link frames + go-back-N ARQ, link messages, descriptor-set format, control protocol, CRCs
  kvm-hid/                 HID report-descriptor parser, field codec, normalized formats and their descriptors
  kvm-core/                hotkeys, switching, Auto policy, descriptor-set builder, config, control-request handler,
                           the flash store (§4.8)
  kvm-map/                Vial protocol, keymap and keymap engine (§4.11); parts adapted from RMK
  kvm-usbdev/              USB device core that serves a descriptor set (generic over embassy-usb-driver)
  kvm-audio/               DAC Share, the sound output: USB sound card setup, clocks, resampling, mixing
  kvm-leaudio/             LE Audio's profiles as a state machine, for the ESP32-S31 port (§4.15)
  lc3/                     LE Audio's codec: a copy of lc3-rs 0.2.0 that needs no operating system (Apache-2.0 only)
  kvm-usbhost/             USB host enumeration of a LINK device (generic over embassy-usb-driver's host traits)
firmware/
  common/                  what the RP2354B's firmware and the ESP32-S31 port share (§4.15)
  rp2354/                  the RP2354B's image (own Cargo workspace, target thumbv8m.main-none-eabihf)
  esp32s31/                the ESP32-S31 port (own Cargo workspace, target riscv32imafc-unknown-none-elf)
  at32f405/                AT32F405 image (own Cargo workspace, target thumbv7em-none-eabihf)
  at32-box/                the Type A / B switch boxes' AT32F405 image (shares clocks, OTG and time with at32f405)
  esp32c3/                 Bluetooth module image (own Cargo workspace, target riscv32imc-unknown-none-elf)
  esp32/                   the same for the ESP32-MINI-1 (Xtensa toolchain), from the ESP32-C3's modules
software/
  odkvmctl/                  CLI + GUI, device simulator, DDC/CI, udev rule, installers
xtask/                     `cargo xtask dist`: both firmwares, flash images, UF2 files, partition table (§10)
```

The firmware crates are separate workspaces so that `cargo test` at the root builds only host code. They take the
shared crates by path.

## 3. Data path and latency

```
mouse ─FS 1 kHz─► Hub-0 ─► RP2354B USB host IRQ ─► port task: parse, normalize ─► engine ─► link queue
                                                     (core 0)                               │ (core 1)
PC ◄─HS 125 µs poll─ Hub-n ◄─ AT32F405 IN FIFO ◄─ frame ISR ◄── SPI 25 MHz, 72-byte frame ◄─┘
```

| Step | Time |
|---|---|
| USB host buffer-done IRQ → report parsed and normalized | ~5 µs |
| Cross-core queue → SPI frame built (CRC included) | ~5 µs |
| 72-byte SPI frame at 25 MHz | 23 µs |
| AT32F405 frame ISR → report in the IN FIFO | ~3 µs |
| Wait for the PC's next poll (HS, bInterval 1) | 0–125 µs |
| **Added latency** | **~36 µs + 0–125 µs (≈ 100 µs average)** |

That is within design.md §3.2's ~85 µs average / ~145 µs worst-case budget for the transport, plus 13 µs for the
fixed-size frame. Variable-length frames (§6.1) would win back about 15 µs if measurements call for it.

## 4. RP2354B firmware

### 4.1 Tasks

Most of these are in `firmware/common/src/`, which the ESP32-S31 port runs too (§4.15).

| Core | Task (`firmware/rp2354/src/`, `firmware/common/src/`) | Job |
|---|---|---|
| 0 | `host::hub_task` | Root port (Hub-0 only), hub events, hands each front port's device to its port task |
| 0 | `host::port_task` ×3 | Read the descriptors, let the engine pick the mode (§4.3), run the interrupt pipes, execute the engine's device requests |
| 0 | `link::dispatch` ×2, `link::uploader` ×2 | Link messages → engine; descriptor sets → AT32F405s |
| 0 | `ui::run` | The MX key (debounced: press / long press), the six or seven LEDs through PIO (WS2812 timing), 100 Hz |
| 0 | `power::monitor`, `power::port_power` ×4 | ADC: the +5V rail, the mux preference (0.12.0: PWR VBUS, CC1/CC2, `PWR_ST`); front-port faults, enables and power cycles |
| 0 | `storage::run`, `system::ticker`, `system::reboots` | Changed config and keymap items to flash (§4.8); engine timers and link error counts; reboots |
| 0 | `update::run` | The A/B update writer and the `explicit_buy` of a new image (§4.9) |
| 0 | `selftest::run` | The boot-time self-test (§4.10) |
| 0 | `audio::run` | The sound output of DAC Share: one isochronous packet to the USB sound card every frame. On an interrupt executor (`SWI_IRQ_0`, lowest interrupt priority), above every other task here; it never calls the engine. A wake on core 1 (the time driver wakes due timers from either core) reaches it over the SIO doorbell |
| 0 | `uartlog::run` | Plain-text event log on `DBG_TX` (§4.10) |
| 1 | `link1`, `link2` | SPI0/SPI1 master, one per AT32F405, each frame moved by the core itself (DMA only for programming the chip); frame exchange and ARQ (§6). Each owns its AT32F405's NRST/BOOT0 and its PC hub's reset, and reprograms the chip when needed (§4.9) |

- **The engine** (`kvm_core::Engine`, §4.4–4.5) is a plain struct behind a thread-mode mutex. It is about 180 KB (measured on the PC, 2026-11-19), so
  it is built where it stays, field by field (`Engine::place`, `kvm_proto::place`), on first use, and `start()` fills it
  in: built on the stack and moved, it took two copies, a 259 KB frame. As a static's initial value it was 267 KB of the
  image, 96 % zeros. Core-0 tasks call it
  and route the outputs it returns (`kvm.rs`); it never awaits, so each call is a few microseconds.
- **Cross-core queues** between the engine side and the links are `embassy_sync` channels on the RP2350's hardware
  spinlock. Core 1 runs nothing but the links, so a slow descriptor fetch on core 0 never delays a frame.
- **Code in RAM:** flash is slow (50 MHz, behind a 16 KB cache that both cores share), and the engine's code pushes
  everything else out of the cache while the mouse moves. So what has to keep up with the sound runs from RAM
  (`.data.ram_func`), some 9 KB and the resampler's 8 KB table: the links' loop (`chip::hot`), frames and ARQ
  (`kvm-proto`'s feature `ram-code`), resampling and mixing (`kvm-audio`). From flash, mixing one PC took 0.7 ms of
  every 1 ms and a link's frame 0.3 ms, and with the mouse moving up to 20 % of a PC's sound was lost (2026-12-30).
  Core 0's stack gets the RAM that is left, some 60 KB, of which the deepest calls take about 48 KB *(estimated)*.
- **At boot**, right after `embassy_rp::init`: `POWMAN.VREG.HIZ = 1` (password-protected write; the core is fed by the
  external TLV73311, design.md §6). The low-power regulator mode is never used.

### 4.2 Native USB host driver (`firmware/rp2354/src/usbh.rs`)

Implements `embassy_usb_driver::host::{UsbHostController, UsbHostAllocator, UsbPipe}` for the RP2350 USB controller
in host mode (RP2350 datasheet §12.7).

- **Root port:** Hub-0 is the only device on it, always full-speed. Connect/disconnect come from `SIE_STATUS.SPEED` and
  the `HOST_CONN_DIS` interrupt; the driver drives the bus reset itself.
- **D+/D− polarity** ([hardware/errata.md](hardware/errata.md) E1): boards 0.8–0.12 cross the pair between the
  RP2354B and Hub-0, while the service port's path is straight.
  - Host mode starts with the PHY swapping the pair (`USB_MUXING.SWAP_DPDM`, `CROSSED_AT_START`). The boot ROM's
    bootloader on the service port starts with the bit cleared, and needs it cleared.
  - A board with the crossing fixed is recognised at run time, since the board has no ID. A low-speed attach on the root
    port can only be Hub-0 seen through a crossed pair, so the driver flips the swap once, restarts the controller and
    waits for Hub-0 again. The flip is logged on `DBG_TX`.
- **Hub-0 control lines:** `HUB0_RST` (GPIO2, the hub's `RESET_N`) and `HUB0_VBUS` (GPIO3, its `VBUS_DET`), both
  push-pull outputs. Their pads come out of reset isolated with the pull-down on, so Hub-0 stays in reset and detached
  until `main` drives both high. A failed enumeration pulses `HUB0_RST` low for 10 ms, then retries (`host::hub_task`).
- **Control (and the rare bulk) transfers** use EPX, the controller's single software-scheduled endpoint, one packet per
  transaction: SETUP, each data packet, then the status packet (the TinyUSB `hcd_rp2040` approach, simpler than
  double-buffered multi-packet transactions). EPX is shared by every control pipe: one async
  mutex is held for a control transfer, another for each of its transactions, so that a sound packet fits in between.
  Hardware NAK retries are bounded with the pipe's timeout; an abandoned transaction is stopped with
  `SIE_CTRL.STOP_TRANS`.
- **The Bluetooth module as a board on a front port** (§4.13): its bulk endpoints are polled by interrupt slots, every
  millisecond (a device answers IN and OUT tokens the same whatever the host's schedule), so that EPX carries control
  transfers only. A slot read that gives up leaves the slot armed for the next; an OUT packet not taken in time is
  taken back (`RpPipe::out_within`). Bulk over EPX, one transaction at a time with `NAK_POLL.STOP_EPX_ON_NAK`, was
  tried first: on the first dongle (2026-11-14) control transfers failed after it (the DTR/RTS that restart the chip),
  and writes broke off in the middle of programming.
- **Isochronous packets** (`iso_out`, `iso_in`; the sound card) go over EPX too, with a buffer of 512 bytes at 0x600
  (the longest packet, 24 or 32 bits in 4 bytes, has 392). Playback uses `SIE_CTRL.SOF_SYNC`: the controller sends the
  packet right after the next SOF. The card's clock feedback is read straight after, in the same frame. Then EPX is
  free until 0.65 ms after the SOF (`READY_US`; `FrameClock` finds the SOF from when the packets were out), for the
  control transfers and for the interrupt slots, which the controller polls only while EPX has nothing to do (RP2350
  datasheet §12.7.3.9). Until 2027-01-02 it was free for 0.6 ms from the end of the packet, and with 24 bits the next
  packet then came too late for its SOF about twice a second while the mouse moved. While a card plays, the control
  transactions are done by a task on the audio task's executor (`usbh::control_turns`), which lets go of EPX the
  moment one is over: the tasks that ask for them may not run for 5 ms and more while the mouse moves. One that the
  device NAKs is stopped (`NAK_POLL.STOP_EPX_ON_NAK`) and tried again 0.25 ms later. Until 0.2.0 a switch, which sends
  the keyboards their lock LEDs, cost about five sound packets (`odkvmctl sound` counts them as missed). The next
  packet is mixed right after the last one went out, not after the pause, and while the microphone's packet comes in.
  Tried with a card without clock feedback and with one that has it (a Sound Blaster G8's USB-2 and USB-1 ports).
- **The sound card's format** (`kvm_audio::uac1::pick`, since 0.2.2): always 48 kHz, which is what the PCs send. Of the
  card's 48 kHz formats, `sound-quality` and `mic-quality` choose 16 bits or more than 16 (in 3 or 4 bytes). `auto` is
  more than 16 for playing, and 16 for the microphone if it has that, as the PCs get 16 bits of it anyway and the shorter
  packet leaves more of the frame. A card without the chosen format is used with what it has, and one that refuses its
  output's format is tried with the other. The mix has 24 bits inside. A change restarts the card, not the PCs' side.
  Cards with 24 bits only (a Sound Blaster G8's USB-1 port) couldn't be used before; that one
  plays cleanly (2027-01-02), its 24-bit microphone is **unverified on hardware**.
- **Known limitation:** `SIE_STATUS` error flags are global, so an error on a hardware-polled interrupt slot (e.g. a
  device just unplugged) can fail a concurrent EPX transfer. Enumeration retries absorb it; RP2350's per-endpoint
  `EP_RX_ERROR`/`EP_TX_ERROR` registers could separate them if M1 shows it matters.
- **Interrupt pipes** map one-to-one onto the 15 hardware-polled interrupt endpoint slots (`ADDR_ENDP1..15`,
  `INT_EP_CTRL`). The slot stays armed; the buffer-done IRQ wakes the pipe's future, which copies the report and re-arms.
  Budget: hub 1 + keyboard ~3 + mouse ~2 + other ~3 ≈ 9 of 15.
- **Low-speed devices behind Hub-0:** `SIE_CTRL.PREAMBLE_EN` for EPX and `ADDR_ENDPn.INTEP_PREAMBLE` for interrupt slots,
  selected when the pipe's `SplitInfo` says `SplitSpeed::Low`.
- **DPRAM layout (host mode):** setup packet at 0x000, interrupt-slot control at 0x008 + 8·(n−1), EPX buffer control
  at 0x080, interrupt-slot buffer control at 0x088 + 8·(n−1), EPX control at 0x100, EPX data at 0x180, interrupt-slot
  buffers of 64 bytes from 0x200. The slot poll interval (ms − 1) sits in bits 25:16 of the slot control word, which
  `rp-pac` doesn't model.
- RP2040 erratum E4 (host writes buffer status into the upper half in single-buffered mode) is handled the way TinyUSB
  does: if only the upper half shows a completed buffer, it is treated as the lower half.

### 4.3 Port manager

One task per front port. Hub-0 ports 1/2/3 are Keyboard/Mouse/Aux 2 through their routers, port 4 is **Aux 1**,
between Mouse and Aux 2 on the front, without a router: it runs every mode but Passthrough (`Port::has_router`).
0.12.0 has no Aux 1 (its Hub-0 port 4 is strapped off) and calls Aux 2 "Other" on its silkscreen.

**Which board:** one image serves 0.21.0 and 0.12.0; `board.rs` has the pin table of both.  0.12.0 is recognised by
its straps (below): `Info` says hardware 0.12.0, three front ports, two PCs, six LEDs.  The engine
(`Engine::has_port`, `Engine::has_pc`) and the host software (`Snapshot::has_port`, `Snapshot::has_pc`) leave what a
board doesn't have out of the diagnostics, the lists of ports, devices and PCs, and the CLI.

**Board 0.21.0:** four rear PCs in the panel order PC1, PC3, PC4, PC2 (`Pc::PANEL`), PC3 and PC4 on the two
AT32F405s' OTGFS1 at full speed, each behind a TUSB320 CC controller on I2C0, and no PWR/SERVICE port (`board.rs` has
the pin table of both boards). The pins that differ keep their reset state until the board is known, and that
reset state is the recovery path the boot ROM needs: both USB switches on their 10 kΩ pull-downs connect PC4's port to
the RP2354B, whatever the firmware does or doesn't do. `board::straps` reads, before any of those pins is driven:
- **S0:** GPIO0 with the pad's pull-up, and again without a pull. Low both times only against 0.21.0's 10 kΩ
  pull-down (0.12.0 pulls it up; disagreeing reads mean a floating pin, taken as 0.12.0).
- **S1:** GPIO4 and GPIO5 with the pad's pull-down. High only against 0.21.0's I2C pull-ups.
- **S2** (only when S0 and S1 say 0.21.0): the TUSB320s are asked for their ID, PC3's at 0x67 and PC4's at 0x47.
- **S3** (on a board with two rear PCs): Aux 1's FAULT line (GPIO10) against the pad's pull-down, which reads low on
  0.12.0.  A 10 kΩ pull-up there (a two-PC board with Aux 1, designed but never built) would read high and report
  hardware 0.19.0 with `caps::AUX1`.

S0 low decides 0.21.0 (`Kind::Rear4`), and a middle port runs only if its TUSB320 answered. Neither answering is a
**degraded** 0.21.0: PC1, PC2 and the four front ports run, PC3 and PC4 are off (GPIO1 is never driven, so PC4's
port stays on the recovery path), and the self-test sets `BOARD`, `MIDDLE3` and `MIDDLE4` (one `MIDDLE` bit alone
when one TUSB320 is silent; `BOARD` also when GPIO0's two reads disagree, on any board). `Info`
says hardware 0.21.0 either way, and `caps::PCS4` only when the middle ports run. The engine (`Engine::has_pc`) and
the host software (`Snapshot::has_pc`, `Snapshot::panel_pcs`) leave PC3 and PC4 out without `caps::PCS4`: the PC
lists, targets, LED colours, hop mappings and monitor inputs. `SetActive` to a PC the board doesn't have answers
`NoDevice`. The diagnostics' `Board` item says which board the firmware took this one for (§8.4).

**The middle ports** (`kvm_core::middle`, `firmware/common/src/middle.rs`; §5.5 for the AT32F405's side). The
TUSB320's attach state and the AT32F405's findings drive a small state machine per port: a PC (a bus reset), a
charger, a LINK switch box, or a foreign device, which the port leaves alone (it keeps its 5 V while the KVM sources
it, since the TUSB320 switches VBUS). A box is mastered by the AT32F405 and its reports reach the engine as
`BoxReport`s. The port's sink gate keeps the KVM from running on a box or a charger while another source is there,
and is never held on the only source it has. A powered box is mastered when the AT32F405 first enumerates it; the KVM
then swaps roles and sources it, but only once another source is there (a box that powers the KVM alone keeps doing
so: the swap would cut the KVM's own supply). The swap keeps the box's USB session, so the box stays mastered through
it.

```
Empty ─attach─► Probing ─descriptors read─► decide mode ─┬─► Hosted (Normalized | Mirrored | Mirrored+identity | Off)
  ▲                                                       └─► Passthrough ── router flips to its PC
  └──────────── detach / over-current / re-detect ◄───────────────────────────────────┘
```

**Devices, modes and routings** (`ctrl::Device`, `ctrl::Routing`). The KVM routes eight devices: the four front
ports' (Aux 1 only on a board with it) and the four Bluetooth device slots' (§4.13). Each has, in every profile, a
**mode** and a **routing**:
- **Mode:** Auto, Normalized, Mirrored, Mirrored + identity, Passthrough, or Off (its input goes nowhere; a front
  port's device stays powered and hosted). Aux 1 takes every mode but Passthrough: where another port would fall back
  to it (a non-HID device, no mirror endpoints left), Aux 1 runs Normalized if the device has keys, buttons or axes the
  KVM reads, else Off (`AutoReason::NeedsPassthrough`). The default *gaming* profile leaves it in Auto. A Bluetooth
  device takes Auto (which is Normalized for it), Normalized and Off: it only ever reaches the KVM as reports.
- **Routing:** *follow* the active target (a PC or a Bluetooth host), or be *pinned* to one host whichever is active.
  A device in passthrough is pinned to a PC, or follows the active PC (the home PC while a Bluetooth host is active):
  a pin to a Bluetooth host makes it follow, as its USB can only reach a PC.

The devices that follow, and those pinned to the host that is active now, go the one way input has always gone: the
keymap, screen hop, the boot protocol. The devices pinned to any other host go there as they are, through that host's
KVM keyboard, mouse and media interfaces (a PC), its mirror endpoints (a device mirrored to a PC), or its Bluetooth
reports (a host), without the keymap or screen hop (`engine::Pinned`; a sleeping PC is woken by a key press as the
active one is). A switch, or a change of a routing, moves the devices whose host it concerns from the one way to the
other: what they hold is let go where it went, and stays hidden where it goes until released, as across a switch
(`Engine::join`). The hotkeys, learning one and a passkey being typed see every keyboard, wherever its input goes; a
keyboard's LEDs are its target's.

- **Probing** reads the device, configuration, string and HID report descriptors, and the Microsoft OS descriptors of
  an XInput pad. The result is a `DeviceSummary` (`kvm-core::policy`).
  - Hub-0 runs at full speed, so a high-speed device is probed at full speed; only a high-speed device answers
    GET_DESCRIPTOR(DEVICE_QUALIFIER) there. A port in passthrough reports the speed on the PC's hub instead: high for
    such a device, unless that hub's own link to the PC (the AT32F405's) is full speed. Until 0.1.11 it showed
    Hub-0's full speed (first board, 2026-11-12, a USB 2.0 flash drive on Aux 2, then named Other).
- **Auto policy** is design.md §4 verbatim, as a pure function with unit tests.
- **XInput pads** (`kvm_hid::xinput`, no report descriptor): a wired pad (interface 0xFF/0x5D/0x01) is mirrored by
  Auto, and normalized when set so. A wireless receiver (one interface 0xFF/0x5D/0x81 per pad, each with a headset
  interface 0x82) passes through by Auto, which gives the PC all four pads, the headsets and the receiver's own
  driver; set to Normalized, the KVM polls its first pad interface (`ConfigInfo::polled`: one pad, two interrupt
  pipes), asks the receiver whether a pad is linked when it starts hosting it (`INQUIRY`), lights the pad's player
  LED when it links, and decodes its input (the wired report from the packet's fifth byte); a pad that leaves lets
  go of everything. Both are decoded in the standard gamepad order, with the d-pad as the hat and the triggers as the
  brake and accelerator. Rumble from the PCs doesn't reach them.
- **Pad profiles** (`kvm-core::pads`, by VID/PID): the symmetric-stick pads of vendor 0x054C (the 4 and 5 series)
  number their face buttons left, bottom, right, top and put the right stick on Z/Rz and the triggers on Rx/Ry; the
  profile reorders them into the standard order before the field overrides and the calibration, and reads the 5
  series' touch pad from its vendor data (the first finger's contact as button 20, its position as the slider and the
  dial). Any other HID pad keeps its own numbering. The profile's style (generic, offset sticks, symmetric sticks)
  tells the host software how to draw the pad.
- **Profiles** (`kvm-core::config::Profile`, design.md §4): up to eight, each a name, every device's mode and routing,
  and a screen-hop arrangement. The settings in force are the active profile's, and the `Mode` and `Route` settings
  change that profile. Any change of the settings in force (a device's mode or routing, the active profile, its
  settings, a factory reset) decides all ports again in one step; the ports whose setting changed are reported with
  `PortChanged` even when their mode stays.
- **Passthrough:** the router (TS3USB3031) is flipped to Hub-1 or Hub-2 and the device re-enumerates on that PC.
  - On a PC switch, a port that follows the active PC is routed straight to the new PC (it re-enumerates there anyway).
    A port pinned to a PC stays; a change of its pin flips the router once (`PortSlot::routed`).
  - The KVM can no longer see the device, so it doesn't notice an unplug. Swapping devices on a passthrough port
    therefore needs a re-probe: `odkvmctl port aux2 redetect`, or a mode change. When no device comes on Hub-0
    within 2 s of it (`REPROBE_MS`), the port is empty; until 0.1.11 it stayed probing (blinking yellow) for good.
  - A re-probe unplugs the device on its data lines (the router off for 250 ms) and plugs it into Hub-0, whose port
    reset restarts it; VBUS stays on. Until 0.1.6 it cycled VBUS for 300 ms, which is no power-off: the port's 220 µF
    has no discharge path but the device, so a receiver browned out without a reset and stayed stuck until it was
    replugged by hand (first board, 2026-11-12). The optional power cycle on a passthrough switch keeps VBUS off for 1 s.
- **Router select lines** (`SEL1`, `SEL0`): **MHL = Hub-0** `1,0` (power-up default, the KVM path), **USB2 = Hub-1/PC1**
  `0,1`, **USB1 = Hub-2/PC2** `0,0`, off = `1,1`. The strap resistors hold the default (SEL1 up, SEL0 down), so a
  blank board routes the device to the KVM; the MCU overrides them to send a port to a PC.
- **VBUS:** each port's TPS2553 is enabled once the RP2354B is up. A `FAULT` (active low) disables the port for 1 s, and
  the fault is reported (LED + control protocol).

### 4.4 Switching engine (`kvm-core::switch`)

On a switch from PC A to PC B:
1. A receives a **neutral report** on every interface: keys and buttons released, relative axes 0, absolute axes
   centred, hat switches null (`kvm-hid::neutral`).
2. Every key and button still held is **masked** on B until it is released.
3. Devices pinned to A or B change ways (§4.3); each keyboard gets its target's stored **output report**
   (Num/Caps/Scroll LEDs).
4. Passthrough ports that follow the active PC flip their router, with an optional VBUS power cycle.
5. LEDs update, and every PC's control interface gets an `EvSwitched` event.

### 4.5 Hotkeys (`kvm-core::hotkey`)

The engine sees the keyboard as a state (modifiers + 256-bit key set) after parsing, whatever the port mode, so
hotkeys also work on a mirrored keyboard.
- **Double-tap** of one key within `double_tap_ms` (default 300 ms; default key Scroll Lock). With `swallow` set, both
  taps are hidden from the PCs. A single tap is replayed to the active PC once the window has passed, so Scroll Lock still
  works, 300 ms late.
- **Combo:** exact modifier set + one key, e.g. Ctrl+Alt+1. The key's press and release are swallowed. The modifiers
  have already reached the PC; that is harmless and matches other KVMs.
- **The list** (`Config::hotkeys`, config keys 0x00F0–0x00FF, §8.3): up to 16 entries, each an action and its
  hotkey; an entry may have no hotkey yet (it does nothing), and two entries may do the same. The default is one entry,
  toggle PC on a double Scroll Lock. The actions (`HotkeyAction`; `odkvmctl` names in brackets):
  - toggle PC (`toggle-pc`): the other PC; from a Bluetooth host, back to the PC that was active before it;
  - next / previous host (`next-host`, `prev-host`): PC1, PC2, then each Bluetooth host that is ready, and round;
  - select a host (`select-pc1`, `select-pc2`, `select-host1`–`4`): a slot with no host bonded leaves the input where
    it is, as `SetActive` does;
  - next / previous profile (`next-profile`, `prev-profile`), among those in use; select profile 0–7
    (`select-profile0`–`7`), ignored while it isn't in use;
  - cycle the Aux 2 port's mode and routing (`aux2-port`), as the KVM's key can.

  Like the key, a hotkey works whatever the software locks say (`Origin::Device`).
- **Learning** (`hotkey::Learner`, request `LearnHotkey`): the KVM learns a hotkey from the keys pressed. It reads the
  same key state as the matcher, with the same timing, so it learns exactly what the matcher will recognise. A host
  couldn't: it sees the keys after the Vial keymap, and the OS keeps some from programs (Ctrl+Alt+Del, the Windows key,
  a modifier pressed alone). It recognises:
  - modifiers and one key, then everything released: that combo (`ctrl+alt+k`; each modifier on the side pressed);
  - one key alone, a modifier too, tapped twice: a double tap (the first tap released, and the second pressed, within
    `double_tap_ms` of the first press);
  - one key alone (not a modifier), pressed once: that key by itself (`f13`), once the window has passed, or at once
    if it was held longer.

  Modifiers alone, or two keys at once, teach nothing, and learning goes on.
  - **While learning** (up to 10 s, `engine::LEARN_MS`): the hotkeys are off, and the keys pressed are withheld from
    the PCs. Keys already held when it began pass as usual until released, such as the Enter that ran the command. Keys
    still held at the end stay hidden until released, as after a switch. The mouse keeps working.
  - **Who may ask:** only the active PC (`NotActive` otherwise, since the other PC would read what is typed on the
    active one), one session at a time (`Busy`), and not while configuration is locked. The same PC asking again
    starts over.
  - **The result:** `HotkeyLearned`, sent only to the PC that asked: learned, timed out, or cancelled (by
    `LearnHotkey(false)` or a switch). It changes no setting. The host shows it and sets it with `SetConfig` once the
    user agrees, so locks, checks, saving and `ConfigChanged` to every PC stay on the one existing path.
  - **Passthrough:** the KVM never sees a keyboard in passthrough, so nothing is learned from it, just as no hotkey
    works on it.

### 4.6 User interface

- **Key** (`KEY`, GPIO11, MX switch to GND with 100 nF; internal pull-up, so active low): debounced for 10 ms. A press
  shorter than 600 ms (tap) and one held for `long-press-ms` (long press: 1 s by default, 0.8–3 s; it fires while the
  key is still down) do what the settings `key-tap` and `key-long` say (§8.3):
  the next host (the tap's default since 0.1.77: the rear panel's order PC1, PC3, PC4, PC2, then the Bluetooth hosts
  that are ready, skipping PCs known to be absent: no 5 V, shut down, or a middle port holding no PC; with every other
  PC absent all count, `Engine::cycle_target`), back to the PC active before, select the next profile in use (the long
  press's default), cycle the Aux 2 port's
  mode and routing in the active profile (Auto → passthrough following the active PC → pinned to PC1 → pinned to PC2
  → Auto, in one step: the router flips once), or nothing. For 1.5 s after the active profile changes, the five front
  LEDs count its number from the left: in white for profiles 0–4 (one LED for profile 0), in cyan for 5–7 (one for
  profile 5). While a firmware update waits
  for confirmation (§4.9), or software asks to be allowed again (below), the key LED pulses white and a tap confirms
  it, whatever the settings; that tap does nothing else. That press is the physical confirmation design.md §8 asks
  for. In standby (§4.12) the first press only wakes the KVM.
- **Software locks** (`software-switching`, `software-config`, §8.3): software can turn them off at any time (with
  configuration locked, nothing else either). `SetConfig` turning one back on is accepted even while configuration is
  locked, but only arms the key: the answer is `NeedsKeyPress`, and a tap within 30 s (`engine::UNLOCK_WAIT_MS`) turns
  it on, as a change made at the device. Turning it off again meanwhile withdraws the request. The key held at
  power-up turns both on (`Engine::allow_software`, called from `main` along with the AT32F405 retry).
- **LEDs** (`LED_DATA`, GPIO15, through the 74AHCT1G125): chain order PC1 / PC3, Keyboard, Mouse, Aux 1, Aux 2,
  PC2 / PC4 (the side-emitting front LEDs, left to right), then the key LED (SK6812MINI-E) last, so a missing or
  damaged hand-fitted key LED leaves the others working (analysis.md finding 8; `kvm-core::leds::chain`).  PC3 shares
  the left PC LED with PC1, PC4 the right one with PC2 (`Pc::led`): it shows the one of the two that is active, or else
  the one whose link is further up.  `leds::render` always gives seven colours; on 0.12.0 (no Aux 1, no PC3 / PC4) it
  closes the gap, so the key is the sixth and the seventh colour goes nowhere.  A new profile is counted on the front
  LEDs, five white then cyan, on either board. PIO program
  with WS2812/SK6812 timing, 100 Hz refresh for breathing effects. The meaning of each colour is in design.md §7.
- **Brightness** defaults to 32/255: at full brightness the seven LEDs draw up to 0.26 A of a PC port's budget
  (0.12.0's six: 0.22 A) (analysis.md finding 6). `odkvmctl config set led-brightness` changes it.

### 4.7 Power and faults

- **0.21.0:** `VSNS_5V` (GPIO40, ADC0, divider 47k/147k) reads the +5V rail behind the muxes, whatever feeds it.
  `PMUX_L` / `PMUX_R` / `PMUX_M` (GPIO30 / 31 / 41, three-state into each TPS2121's CP2 through 1 kΩ: high = IN2, low =
  IN1, released = automatic) carry the preferred port (`power-prefer`, config 0x0022; `power::apply_preference`);
  `ST_M` (GPIO42, U_M's ST, 10 kΩ up) says which half feeds the rail.  The source shown is worked out from those, the
  PC hubs' VBUS and the middle ports' states (`power::source_rear4`).  PC3's and PC4's advertised current comes from
  their TUSB320LAI over I²C0 (GPIO4/5, INT_N on GPIO7; `middle.rs`), PC1's and PC2's CC and VBUS from the AT32F405s'
  status messages.
- **0.12.0:** `VSNS_PWR` (GPIO40) and `RP_CC1`/`RP_CC2` (GPIO41/42, behind 10 kΩ series resistors because these pins
  are not 5 V tolerant) read the PWR port's VBUS and advertised current; `PWR_ST` (GPIO1): high = the PWR port is
  powering the board (TPS2121 IN1), low = PC bus (IN2).
- **Front ports** (TPS2553 + TS3USB3031 each): Keyboard GPIO20–23 and Mouse GPIO24–27, in the order SEL0, SEL1, EN,
  FAULT; Aux 2 SEL0 GPIO34, SEL1 GPIO37, EN GPIO32, FAULT GPIO33 (the RP2354B's south-east corner, facing that port);
  Aux 1 (TPS2553 only; not on 0.12.0) EN GPIO8, FAULT GPIO10. FAULT is active low with a 10 kΩ pull-up. A fault switches the
  port off for 1 s, then retries.
- **Replugging** a device (re-detect, a failed probe, taking it back from passthrough) takes the router off Hub-0 for
  250 ms with VBUS on. Aux 1 has no router: it is replugged by its power, off for 1 s.
- **CC voltage across Rd (5.1 kΩ) → advertised current:** < 0.2 V nothing, 0.2–0.66 V default USB, 0.66–1.23 V 1.5 A,
  > 1.23 V 3.0 A.
- **Supply, measured** (`kvm-core::supply`, firmware 0.1.28): the board measures no current, and a PC
  port's limit can't be known without going over it; what shows whether a source keeps up is its 5 V under the real
  load. The KVM judges the rail it runs from: on 0.21.0 the +5V rail itself (`VSNS_5V`, every 200 ms); on 0.12.0 the
  PWR port's VBUS while it is the source, or on PC power the higher of the PCs' (the ideal diodes feed the board from
  it), each AT32F405 sending its reading every 100 ms and the lowest of its 1 ms samples in between
  (`Status.vbus_min_mv`).
  - *Good* at 4.5 V and more, whatever the devices declare: many PC ports give far more than the 500 mA they
    advertise and hold their 5 V. *Sags* under 4.5 V for 2 s: the PC LEDs amber, and the window and `odkvmctl status`
    suggest the PWR port (the texts are still 0.12.0's; on 0.21.0 a charger on any rear port is the remedy). *Low* under 4.4 V (the least USB devices must work at) for 0.5 s: in red, devices may drop
    out. Back to good after 5 s at 4.6 V or more.
  - The readings are good to about ±3 % (each AT32F405 takes its 3.3 V as the ADC reference), well clear of the 4.75 V
    and more of a healthy port.
  - Counted in the diagnostics, not judged: 100 ms windows whose minimum fell under 4.4 V (a device's inrush), and a
    PC's 5 V gone for less than 3 s (a port that cut out under the load, or the PC restarting: the two look the same
    from here). Many ports hold 5.0 V right up to an electronic current limit and then cut out: for those a dropout is
    the first sign there is.
  - The estimate stays as information: advertised current − 0.2 A for the electronics (`SELF_CURRENT_MA`: the first
    board, a 0.12.0, took under 1 W from the PWR port in every state, front devices included, 2026-11-17), shown next to what the
    front devices declare (`bMaxPower`). Until 0.1.27 the LEDs turned amber and the window warned whenever the
    declared sum was more than that estimate, which on ports that coped well was most of the time.

### 4.8 Config and keymap storage

The config, the keymaps (layers and axis rules), the macros, the keymap settings and the gamepads' calibrations are
items in a **log-structured key-value store**
(`kvm-core::store`) on the **data partition** (244 KB = 61 sectors at 1800 KB, §4.9; 68 KB = 17 sectors before
0.1.51).

- **Why a log:** NOR flash programs bits only from 1 to 0, a 1 comes back only by erasing a whole 4 KB sector, and
  each sector is rated for 100 000 erases. Erasing and rewriting one sector per value would put every save's erase on
  that one sector.
- **Writes append** an item (`key | len | CRC-32 | data`) to the newest sector; nothing is rewritten in place, so a
  byte is programmed at most once between two erases. A sector is erased only when the ring needs a fresh one, after
  the items still current in the oldest sector have been copied forward. The sectors are taken in strict ring order,
  so each is erased once per trip of the ring, and values that never change travel with it (static levelling). There
  are no fixed-place flags, pointers or superblock: which sectors are in use, their order and each key's current value
  are worked out at mount from the sectors' contents (header CRCs, sequence numbers, item CRCs). Writing a value already
  stored costs nothing. The module documentation of `kvm-core::store` explains it in full.
- **Power loss:** an item's header is programmed before its data and a sector's header before its items, so a write cut
  short leaves an item whose CRC fails; reading stops there and the value before it stays in force. A cut garbage
  collection leaves two copies, and the newer wins. A host test cuts the power after every byte and erase of a run of
  writes and checks that no committed value is lost (`power_cuts_never_lose_a_committed_value`).
- **What is written, when:** the engine marks what changed (config, each screen-hop arrangement, each of the 32 layers,
  each keymap's axis rules, each known device's calibration and field overrides, macros, keymap settings) and emits
  `Save` 5 s after the last change, or at once on `odkvmctl config save`. The storage task then writes only the changed
  items (`Engine::take_save_item`). Switching PCs, Bluetooth hosts or screens never writes flash; changing profile does
  only with "power up in the profile last active". A change made while the storage task writes keeps its own autosave
  (`Engine::config_saved`).
- **Save pacing:** up to 30 saves go ahead as they come; after that at most one a minute, which is also how fast the
  allowance comes back (`SAVE_BURST`, `SAVE_PACE_MS`). Setting the KVM up never meets it. It holds a host script that
  changes a setting every few seconds, or saves in a loop, to 1 440 saves a day; a `SaveConfig` held back leaves
  `CONFIG_DIRTY` set until it is written.
- **Endurance** (W25Q16JV in the RP2354: 100 000 erase cycles per sector), measured by
  `endurance_with_the_firmware_items` with everything the firmware stores at its largest (the 4 keymaps' 32 layers and
  axis rules, 16 known devices' calibrations and field overrides, a full macro buffer, Vial's tap dances, combos, key
  overrides and alternate repeat keys, the records and the four arrangements with every screen slot used: 29.3 KB
  carried around the ring) and the config at its largest (808 bytes, `config::ITEM_MAX`, the most that still packs
  five into a sector: 784 with everything set, 752 with the defaults, as all eight profiles' names, the eight
  devices' modes and routings, keymaps and fallback keymaps and the six hosts' keyboard layouts are written; the
  arrangements have items of their own; 0.1.67 added the Aux 1 device): each sector is erased once per 266 config
  saves, the 61 within one cycle of each other, so 26.7 million saves before the first sector reaches its rated cycles
  (17 sectors before 0.1.51, with one keymap: 74 saves, 7.5 million). Paced, that is about 50 years of a script
  saving once a minute day and night; set up by hand, it doesn't wear out.
  The two alternating 4 KB slots used before erased a sector on every save: 200 000 saves.
- **Erase counts** are in each sector's header, for the boot log (`at most N erases per sector`). The spare sector has
  no header, so at mount it takes the highest count of the others (`erase_counts_survive_remounts`).
- **Stalls:** flash writes stall XIP for both cores, so core 1 parks in RAM (`embassy-rp` `multicore::pause_core1`)
  and link frames simply wait. A save is now a few page programs (0.4 ms typical, 3 ms worst case each); a sector
  erase (tens of ms, 45 ms typical for the W25Q…JV family) comes only once per about 8 saves.
- Booted from a partition, XIP 0x1000_0000 maps to that partition, so the store reads through the untranslated XIP
  alias 0x1C00_0000 (`flash.rs`).

### 4.9 Firmware update and AT32F405 programming

This is the RP2354B's; the ESP32-S31 port differs in its flash and its rollback (§4.15).

**Flash layout** (`kvm_proto::rpimage::layout`; `cargo xtask dist` writes the partition table):

| Offset | Size | Use |
|---|---|---|
| 0 | 8 KB | partition table (boot ROM block, encoded as `picotool partition create` does) |
| 8 KB | 896 KB | partition A |
| 904 KB | 896 KB | partition B, the A/B partner of A |
| 1800 KB | 244 KB | partition "data" (id 2): config and keymap store (§4.8). Not bootable, accepts no UF2 family |
| 2044 KB | 4 KB | free: the RP2350-E10 workaround block (picotool `--abs-block`, at 0x10FF_FF00) lands in the last sector |

- **The geometry changed once, with 0.1.51** (`kvm_proto::rpimage::layout::SINCE`): A and B went from 984 to
  896 KB and the data partition from 68 to 244 KB, as the Bluetooth module's firmware left the RP2354B image (the host
  software streams it to the module, §4.13). At boot `update.rs` checks the table against `flash.rs`; on any other
  table USB updates are off and the data partition is left alone too (`flash::layout_ours`: on the table from before
  0.1.51 it would lie in that table's partition B), so the config lives in RAM only. A board with the old table goes
  over once through the service port (below): the app and `odkvmctl update` recognise its table and give it
  `kvm-first.uf2`, and an update over a PC port never crosses 0.1.51 (`image::check_layout`). The old data partition's
  17 sectors are the last 17 of the new one, so its store is meant to mount there (not tried on a board yet). What
  lives *inside* the data partition is the firmware's own and may change with any update (items carry versions).
- The image is 572 KB of the 896 KB (2026-12-26, with the AT32F405's 71 KB, without the module's). `xtask` refuses one
  over 720 KB: a large static with a single non-zero byte is in the image whole, which once took 267 KB unnoticed.

**RP2354B update** (`update.rs`; RP2350 datasheet §5.1.16–5.1.17):
1. `odkvmctl update kvm-rp2354.bin` (or the `.uf2`, or the app's Firmware page) checks that the file is an RP2350 Arm
   image built for this KVM's chip, and sends it with `FwBegin` / `FwData` / `FwCommit`. The image says which board
   in its `FwId` (`kvm-proto::rpimage`: firmware version and hardware major version, DEVELOPMENT.md "Versions"); an image
   for another chip's boards, or without an `FwId`, is refused before anything is sent.
2. The firmware writes it into the partition that did not boot, all sectors but the first as they arrive, each read
   back. While a sector is written the engine answers `FwData` with Busy and `odkvmctl` retries.
3. After `FwCommit` the CRC-32 is checked, and the image's IMAGE_DEF gets the *try before you buy* (TBYB) flag. The
   first sector, which holds the IMAGE_DEF, stays in RAM, so the partition holds no bootable image yet.
4. The key LED pulses white. A press on the KVM's key (the physical confirmation of design.md §8) writes the first
   sector, and the firmware does a FLASH_UPDATE reboot into the new partition.
5. The boot ROM starts the new image under its 16.7 s watchdog. The image calls `explicit_buy` as soon as Hub-0 is
   enumerated and one link has answered (§4.10). The ROM then clears the TBYB flag and erases the old image's first
   sector. If the image hangs or fails that check, the watchdog reboots into the old image.
6. The host software then streams the release's module firmware for its chip (`kvm-module-<chip>.bin`) once the KVM is back and its module
   says it runs another version (§4.13), with no key: the new firmware takes only that image.
- The same image without the TBYB flag (UF2 drag-and-drop, picotool, a debug probe) boots normally and needs no buy.
- Without the expected partition table (a board flashed by a debug probe), `Info.caps` leaves out `FW_UPDATE` and the
  engine refuses `FwBegin`.

**Recovery port** (`odkvmctl::bootsel`, `odkvmctl::firmware`): installing on a new board, or on one whose firmware
doesn't come up on the PC ports, from a computer on PC4 (0.12.0: on PWR/SERVICE).  While the firmware runs, it routes
the RP2354B's USB to Hub-0 and PC4 to AT32F405 #2 (`SVC_SEL`, `PC4_SEL` high; 0.12.0: `SVC_SEL` low), so the port
shows the RP2354B only while it is in the boot ROM's bootloader: blank, BOOTSEL held while plugging in, or `odkvmctl
reboot bootloader`, where both selects fall back to their pull-downs (0.12.0: hardware/errata.md E2). The ROM then shows its `RP2350` drive and its PICOBOOT
interface (2e8a:000f; RP2350 datasheet §5.5–5.6).
- **Which board:** PICOBOOT's GET_INFO `UF2_TARGET_PARTITION` (rp2350-arm-s) says where an image would go. The KVM's
  A (sectors 2–225) or B (226–449), from `kvm_proto::rpimage::layout`: a KVM, whose other partition holds the firmware
  in use (its IMAGE_DEF's `VERSION` item, read from the first 4 KB with READ). The table from before 0.1.51 (A 2–247,
  B 248–493): a KVM that takes `kvm-first.uf2`, which writes the new table. 0xFF (no partition table) and erased
  flash: a new board; no partition table but the KVM's `FwId` in the image at the start of flash: a board flashed by a
  debug probe, set up like a new one. Anything else (another table, other firmware) is not a KVM and isn't touched.
- **Installing:** the UF2 the board takes, copied onto the drive as dragging it would (`OPENDYN.UF2`, flushed in
  64 KB steps): a KVM gets the update UF2 (`kvm-rp2354.uf2`, or one made from the `.bin`), which the ROM writes into
  the partition not booted; a new board, or one with the table from before 0.1.51, gets `kvm-first.uf2` (partition
  table and A, B's first sector erased, the data partition left as it is). The ROM then does a flash update
  boot: the new image is chosen whatever its version and the other partition's start is erased (§5.1.16), so this
  also installs an older version. PICOBOOT's `UF2_STATUS` counts the blocks the ROM has written (the progress bar, and
  its abort reasons as errors); the device leaving the bus means it restarted. Nothing is sent over PICOBOOT while the
  copy runs except `GET_INFO`: `INTERFACE_RESET` would abort it.
- **Access:** Linux needs the udev rule for 2e8a:000f (`TAG+="uaccess"`) and the drive mounted (desktops mount it;
  else `udisksctl mount`); the drive belongs to the device whose sysfs path holds its block device. Windows binds
  WinUSB to PICOBOOT from the ROM's own descriptors; a single RP2350 drive goes to a single device. Without PICOBOOT
  the state is unknown: the window offers both files with a warning, `odkvmctl update` stops and says which to copy.
- **Unverified on hardware:** all of it so far (2026-11-11: the bench board didn't show up on the service port); the
  logic is tested on the PC (`bootsel`, `firmware` tests).
- The IMAGE_DEF carries a VERSION item (major, minor << 8 | patch), visible to `picotool info`.
- **Versions** (DEVELOPMENT.md "Versions"): both chips run firmware `kvm_proto::FIRMWARE_VERSION`, and `Info.hw` reports
  `kvm_proto::HARDWARE_VERSION`, the board the build is for, as the board carries no ID of its own yet. `cargo
  xtask dist` checks the image's `FwId` and prints both.
- **Unverified on hardware:** whether the ROM takes FLASH_UPDATE's `p0` as an XIP address (used here, as the
  datasheet's `chain_image` example does) or as a storage offset. Check on the Pico 2 in M1.

**AT32F405 programming** (`link.rs`, `at32isp.rs`):
- The RP2354B image embeds the AT32F405 image (`build.rs`, from the AT32F405's release ELF), whose version sits behind
  a marker in the image (`FW_ID`). When an AT32F405's `Hello` reports another version or link protocol, or it says nothing within 3 s
  of boot (blank or incompatible), its link loop reprograms it, as often as the limits below allow:
  1. hold the PC hub in reset (`HUBn_RST`, shared open drain with the AT32F405's PB1), so the PC never sees the ROM's
     own DFU device (analysis.md finding 11);
  2. BOOT0 high across an NRST pulse: the ROM bootloader starts;
  3. SPI at 1 MHz with a 10 µs gap after every byte (the ROM polls its SPI in software): synchronise, `Get` (version,
     commands, and whether replies start with a dummy byte), `Get ID`, mass erase of main flash, then `Write Memory` in
     256-byte chunks, each read back with `Read Memory`;
  4. BOOT0 low, NRST pulse, hub released. The link then checks whether the chip answers with the embedded version
     within 3 s; only that counts as success.
- **Limits** (`kvm-core::at32prog`), so that a chip that can't be programmed, or programs fine but never answers (a
  hard fault, a dead SPI line), isn't erased and rewritten at every power-up:
  - Failed attempts in a row are counted per chip in the store (item 0x0002: CRC-32 of the embedded image and one
    count per chip). Each attempt is counted *before* it starts, so a power loss during it (a weak PC port) counts
    too; the count goes back to 0 once the chip answers with the embedded version. That is a few writes per firmware
    version, nothing at ordinary boots.
  - Within one boot it tries again at once only if the transfer itself failed (the chip may be erased by then); a
    chip that took its image but doesn't answer waits for the next power-up. `AT32_FW1/2` in the self-test.
  - After **5** failed attempts in a row it gives up (`AT32_GAVE_UP1/2`, the key blinks red) and keeps the link going
    with whatever the chip runs.
  - The count starts again at 0 when the RP2354B firmware carries a different AT32F405 image (the record belongs to
    one image), when the KVM's key is held while it powers up (read before the links start; that press is neither a
    tap nor a long press; the Bluetooth module's count starts again too, §4.13), or with `odkvmctl reboot at32-retry`
    / the GUI's "Try again" (sent from the other PC if need be), which clears the count in flash and restarts the KVM.
- **No crystal:** an AT32F405 whose 12 MHz crystal doesn't start within 100 ms runs its PLL from the internal HICK at
  the same 144 MHz (§5.1), leaves USB off and says so in its `Hello` (`NO_CRYSTAL`). The RP2354B reports
  `AT32_XTAL1/2` and doesn't reprogram it: the firmware isn't the problem. Before, such a chip hung in its clock setup
  and looked blank.
- **Unverified protocol:** Artery's ISP note for the SPI bootloader is still missing (design.md §15). The sequence
  follows ST's SPI bootloader protocol (AN4286, timings from AN2606 Table 231), whose USART variant Artery's ROMs
  share. The read-back turns a protocol mismatch into a failed update, never into a wrong image.
- **What can't break:** the ROM bootloader is in ROM, and user system data (nBOOT1, which must stay 1 or BOOT0 = 1
  boots from SRAM and the SPI path is lost) is never written. If SPI programming fails, the AT32F405s can still be
  flashed over SWD (Tag-Connect) or the ROM's USB DFU: `odkvmctl reboot at32-dfu1` makes the RP2354B hold BOOT0 across a
  reset of AT32 #1, which then appears on PC1 for `dfu-util` (`dist/kvm-at32f405.bin`, at 0x0800_0000).

### 4.10 Self-test and debug log

The self-test (`selftest.rs`, design.md §10 step 1.5) runs at every boot and reports `ctrl::selftest` bits in `Status`:

| Bit | Check |
|---|---|
| `HUB0` | Hub-0 enumerates on the RP2354B's host port |
| `LINK1`, `LINK2` | the AT32F405 links come up |
| `AT32_FW1`, `AT32_FW2` | reprogramming an AT32F405 (§4.9) failed this boot; tried again at the next power-up |
| `AT32_GAVE_UP1`, `AT32_GAVE_UP2` | 5 attempts in a row failed: no more until the image changes, the key is held at power-up, or `at32-retry` |
| `AT32_XTAL1`, `AT32_XTAL2` | the AT32F405's 12 MHz crystal doesn't run: it works on its internal oscillator, without USB to its PC |
| `BT_FW` | the Bluetooth module (when fitted, or a dongle, §4.13) doesn't run this firmware's version and waits for the host software to send it; not shown on the key |
| `HUB1`, `HUB2` | a PC supplies VBUS, but its hub never resets the AT32F405 (judged 8 s after boot, cleared when it does) |
| `PORT_KB/MS/A1/A2` | a TPS2553 FAULT is low while switched off, or within 100 ms of the first switch-on |
| `POWER` | 1 s after boot: the +5V rail outside 4.4–5.6 V (0.12.0: PWR-port VBUS outside 4.4–5.6 V while `PWR_ST` says it powers the board, or above 4.8 V while it doesn't, or CC above 2.3 V) |
| `MIDDLE3`, `MIDDLE4` | 0.21.0: PC3's / PC4's TUSB320LAI didn't answer at boot; that port is off |
| `BOARD` | 0.21.0 by its straps, but neither TUSB320LAI answered: PC3 and PC4 are off |

- It finishes when everything has passed (about 8 s, the hub grace time) or after 12 s.
- **LED code:** while it runs, one white LED walks along the chain. For 5 s after it ends, each LED shows its part of
  the result, green for passed and blinking red for failed:
  - left / right PC LED: that AT32F405's link, its PC hub and its firmware;
  - Keyboard / Mouse / Aux 1 / Aux 2: the port's power switch;
  - key: Hub-0, the power readings, the middle ports' CC controllers and the Bluetooth module's firmware.
- **The red key:** after the self-test, while any fault in `selftest::ON_KEY` remains, the key LED blinks red,
  alternating with the active PC's colour, and in standby too (red and dark): Hub-0 missing, the power readings, for
  either AT32F405 its link, its PC hub, a failed or given-up programming and a missing crystal, a middle port's CC
  controller missing (`MIDDLE3/4`, `BOARD`), and a Bluetooth module that doesn't run its firmware. These bits stay current
  after the self-test (a link that drops, a programming that ends after the 12 s, a hub that comes up). A front port's
  power-switch fault is left to that port's LED: it clears when the device is removed. A firmware update waiting
  for the key still pulses white.
- `odkvmctl status` and the GUI show failures in words.
- **Debug log:** `DBG_TX` (GPIO36, UART1 TX, 115200 8N1, on pin 6 of the RP2354B's Tag-Connect pads) carries a
  plain-text log of the events that matter at bring-up without a probe: boot, self-test, AT32F405 programming, updates.
  Everything else goes to defmt over RTT.

### 4.11 Mapping engine and Vial (`kvm-map`)

What every control of a normalized device does: a QMK-style keymap engine for keyboards, mice and gamepads alike,
rules for their axes, a virtual gamepad for the PCs, and the Vial app as a way into the keyboard part (design.md §4,
hid_mapping.md). It runs on the RP2354B, which already parses the devices and owns the config storage; the AT32F405s
only serve the interfaces. Since 0.1.51; before, the keymap was the keyboard's only.

- **Pipeline** (`kvm-core::engine`): each device's reports are decoded (`kvm-hid::translate`: keyboard, mouse,
  consumer and system controls, and a gamepad's buttons 1–32, its hat and its axes: X–Dial of the generic desktop
  page, brake and accelerator of the simulation page), a gamepad's axes go through its calibration, and the devices
  routed to the active host are merged (keys and buttons ORed, the hat last pressed, an axis the one moved last). The
  hotkeys come next, so no keymap can take the PC switch away. Then, if the active profile uses a keymap, the axis
  rules and after them the keymap engine over every control held, and the output builders; without one, the short
  path of before: keyboard and mouse as they are, a gamepad 1:1 onto the virtual gamepad.
- **Positions** (`kvm_map::pos`, 312): the KVM only learns which controls are down, so the "matrix" is the controls
  themselves: keyboard usages 0–231 (Vial's matrix, below), mouse buttons 1–16 at 232–247, gamepad buttons 1–32 at
  248–279, the hat's up, right, down and left at 280–283, and the two directions of each of the 14 axis inputs at
  284–311 (an axis whose rule makes it buttons).
- **Keymaps:** 4, of 8 layers each (`KEYMAPS`, `LAYERS`); each profile uses one or none (`profileN-keymap`, like its
  screen-hop arrangement; default none). Macros, tap dances, combos, key overrides and the QMK settings are shared by
  all four. A fresh keymap's layer 0 has every control do what it says, the other layers are transparent. Changing to
  a profile with another keymap lets go of everything held.
- **Keycodes** are QMK's, plus: mouse buttons 1–8 as `KC_BTN1`–`KC_BTN8` (0xD1–0xD8) and 9–16 as `KVM_BTN9` on
  (0x7E00–0x7E07), gamepad buttons as QMK's `JS_0`–`JS_31` (0x7400–0x741F), and the virtual gamepad's d-pad
  (0x7E08–0x7E0B: up, right, down, left). So a key can press a gamepad button and a gamepad button a key.
- **Axis rules** (`axes.rs`): per keymap and layer, one rule for each of 14 inputs (mouse X, Y, wheel, pan; gamepad X,
  Y, Z, Rx, Ry, Rz, slider, dial, brake, accelerator), 6 bytes: target (transparent, none, mouse X / Y / wheel / pan,
  virtual gamepad axis 0–7, buttons), scale (8.8 fixed point), invert and curve (linear, quadratic, cubic), deadzone
  and a parameter. The highest active layer whose rule isn't transparent decides; on layer 0 a transparent rule is the
  default (the mouse to the mouse, a gamepad axis to the same axis). Relative to relative is scaled with the
  remainder kept; absolute to absolute has deadzone, curve and scale; absolute to relative (stick → mouse) reads the
  deflection as a speed, moved every 8 ms (`TICK_MS`; the parameter is the counts per tick at full deflection);
  relative to absolute (mouse → stick) deflects the axis, which springs back at the parameter's rate (0: it stays);
  to buttons holds a direction past the threshold (absolute) or taps it for each report that moves it (relative).
  Several inputs on one gamepad axis: the last one moved wins.
- **Virtual gamepad** (setting `gamepad`: `off` (default; a controller nobody uses confuses games), `hid`, `xinput`;
  changing it re-enumerates every PC): what the keymaps send to a gamepad, and the gamepads of the short path, reach
  the active PC as one gamepad. `hid`: report ID 4 on the NKRO interface (§7.1): 32 buttons, a hat and 8 axes of
  16 bits, so no endpoint leaves the mirrors. `xinput`: a vendor interface of its own on EP6 IN and OUT with the
  compatible ID `XUSB10`, its buttons in the standard gamepad's order (W3C: 1 A, 2 B, 3 X, 4 Y, 5 LB, 6 RB, 7 LT, 8 RT,
  9 Back, 10 Start, 11 LS, 12 RS, 13 Home), Z and Rz as the triggers; the PC's rumble and LED reports are dropped.
  Both came with milestone 3 (hid_mapping.md §14); one at a time, as two controllers would be two players.
- **Calibration** (`kvm-core::calibration`): kept with the device, not the profile: by its identity (FNV-1a of VID,
  PID and serial number on a front port, of the address of a Bluetooth device), 16 devices, one taking the place of
  the one set longest ago. Per axis: minimum, centre and maximum (the measured range onto the full one) and a deadzone
  around the centre, in 256ths; a trigger has no centre. Applied to the device's reports before they are merged.
- **A base layer per device** (0.1.78, protocol 18): kept with the device's identity as its calibration is, 0 (none) or
  layer 1–7. The devices are merged as before, but the engine (`Remap::input_with`) is told which positions each
  device with a base layer holds (`Engine::base_positions`, from `Merger::held_by` and `pad_held_by`); a position
  pressed from such a device is looked up with that layer added to the active ones, so it reads that layer first and
  what is transparent there falls through as usual. The layer is fixed at the press, as the action is. Layer keys,
  tap-hold and the rest stay shared, so a layer switched on from the main keyboard still sits above it. One control
  held on two devices at once is one position: the first press decides. So a macro pad or a second keyboard does what
  its layer says while the main keyboard stays as it is. Only Normalized devices go through the keymap.
- **The KVM's actions** (0x7E0C–0x7E1F, `KVM_ACTION`, milestone 4): the hotkey list's actions as keycodes, in its
  order (the other PC, next and previous host, PC1, PC2, Bluetooth hosts 1–4, next and previous profile, profiles 0–7,
  the Aux 2 port's mode), so a mouse or gamepad button switches the PC as a hotkey does. They fill QMK's keyboard
  range after mouse buttons 9–16 and the d-pad (0x7E00–0x7E0B), which the Vial definition names as Vial's custom
  keycodes (`build.rs`: BTN9…, DPAD_U…, PC_TOG, PC1, HOST1, PROF0, …), so Vial offers them too. The engine does an
  action once the steps before it reached the host (`Step::Kvm`).
- **Every Vial feature on every device:** mouse and gamepad controls are positions of the same engine, so layer-tap,
  mod-tap, tap dances, combos (by keycode: `pad1,pad2`), key overrides and macros work on them as on keys. A tap-hold
  keycode's tap may be any basic keycode, a mouse button or a media key too (`lt(1,mouse1)`). A macro holds and taps
  keys, media keys, mouse and gamepad buttons and the d-pad, and a mouse key in a macro moves the pointer or the wheel
  one step. Tested per device kind in `remap/tests.rs`.
- **Macro text per host** (milestone 6): every host has a keyboard layout (`layout-pc1`, `layout-pc2`,
  `layout-host1`–`4`: `kvm_hid::layouts`, 13 of them: US, UK, German, Swiss German, French, Spanish, Italian,
  Portuguese, Norwegian, Swedish/Finnish, Danish, Japanese, Brazilian), and a macro's text is typed through the layout
  of the host it goes to: a German PC gets `z` from the key where a US one has `y`, `@` with AltGr+Q, and a dead key
  such as `^` followed by Space. The same tables give the app's keyboard picture its legends.
- **Monitor and field overrides** (milestone 5, hid_mapping.md §9): `MonitorDevice` streams one device's raw reports
  to the host software (`Event::Report`, in pieces of 56 bytes: a report that changed, at most one per 16 ms per
  interface and report ID; guarded and renewed as a watch), and `GetDeviceMap` gives its descriptors, every HID
  interface's. A field override (`kvm-core::known`, up to 8 per device, kept with its calibration) reads bits the
  descriptor doesn't declare, or declares as something else, as a gamepad button or axis of the device: interface,
  report ID, first bit after the ID, 1–16 bits, signed or not, inverted or not. It applies to the device's reports
  before calibration and merging (a report ID of its own merges as a source of its own, so its fields add to the
  gamepad's), and `GetControls` reports the buttons and axes it gives. An axis rule with the `DELTA` flag reads an
  absolute input by how far it moved, so a touch pad's coordinates move the mouse; a jump larger than its parameter
  is a finger put down elsewhere and moves nothing.
- **The gamepad for Bluetooth hosts, and the fallback** (milestone 6): the module's report map has a gamepad (ID 5,
  §4.13), and a Bluetooth host that subscribed to it gets the virtual gamepad as the PCs do. A host that can't take
  one (a PC while `gamepad` is off, a Bluetooth host that didn't subscribe) runs the profile's fallback keymap
  instead of its own (`profileN-fallback`, none by default): the keymap that maps the sticks to the mouse and the
  buttons to keys. The engine picks the keymap again when the input's host changes or what it takes changes
  (`Engine::host_changed`). `GetOutputs` tells the host software what each host is offered and took: a PC everything
  its interfaces carry while its link is up, a Bluetooth host the reports it subscribed to (`HostState::reports`).
- **Watching controls** (`WatchControls`, §8.2): the host software asks for `Control` and `Axis` events from the
  normalized devices, as merged for the active host (an axis at most every 50 ms, and an absolute one on a change of
  1024 or more), to show what is held and to learn a control; "watch and swallow" keeps the controls from the hosts
  meanwhile, and a control still held when it ends stays away until it is let go. The events go to the PC that asked
  (either PC, or the service port); one watch at a time, a new one replaces it.

The keyboard part, and the Vial app's view of it:

- **Matrix:** position = HID keyboard usage 0x00–0xE7, row = usage / 8, column = usage % 8 (29 × 8). One byte per
  row keeps Vial's matrix tester inside one 32-byte report. Usages outside the layout (keypad extras 0xA5–0xDF, and
  0xE8–0xFF) pass through unmapped.
- **Layout** (`build.rs`): full-size ANSI with ISO Enter and ISO left Shift as layout options, plus F13–F24, the
  international and language keys, Power, Mute and Volume. The JSON, with the KVM's own keycodes as Vial's custom
  keycodes, is xz-compressed as vial-qmk does it (964 bytes) and served in 32-byte blocks.
- **Engine** (`remap.rs`): runs on the merged keyboard state of Normalized ports, after the hotkeys (so no keymap can
  take the PC switch away) and before the output builders. Events pass three stages, in QMK's order:
  - **combos** (32, up to 4 keys each, by keycode): a key of a combo waits until the combo is complete and no larger
    one is still possible, the combo term runs out, another key goes down or one of them comes up. The output is held
    until the last of its keys is up; keys that make no combo go on with the times they were pressed, so a waited-for
    tap-hold key keeps its tapping term. `CM_ON` / `CM_OFF` / `CM_TOGG`;
  - **tap-hold** (mod-tap, layer-tap, Space Cadet): tapping term, permissive hold, hold on other key press, chordal
    hold (opposite hands: the left half of the main block with F1–F5 is the left hand, Space and the extra keys are
    either), quick tap term, flow tap, retro tapping, the tap code and Caps Lock delays;
  - **actions:** 8 layers (MO, TG, TO, DF/PDF, LM, OSL, TT with tapping toggle, tri-layer, Layer Lock), modded keys,
    one-shot modifiers and layers with tap toggle, Grave Escape with its overrides, media and system keys, mouse keys
    with QMK's acceleration and Vial's settings for it, 16 macros in Vial's format (text, taps, presses, releases,
    delays), 32 tap dances (vial-qmk's tap / hold / double tap / tap-hold), caps word (idle timeout 5 s), the Repeat
    and Alternate Repeat keys (32 alternates of Vial's, then QMK's own), auto shift (its options, `AS_UP` / `AS_DN`
    / `AS_RPT`, which types the timeout) and the magic keycodes and settings (swaps, GUI off).

  The output is recomputed after each event and 32 **key overrides** are applied to it, as QMK does them (trigger
  as the last key pressed, required and negative modifiers, suppressed modifiers, layers, the 500 ms key repeat
  delay for a modifier pressed after the trigger, the trigger kept away after another key). Macro steps are at least
  2 ms apart: the AT32F405 keeps 4 reports per endpoint. On a PC switch it lets go of everything held, one-shot locks
  and caps word included; toggled and locked layers stay. 2 KB of RAM and 13 KB of code more than with layers and
  macros alone.
- **Protocol** (`protocol.rs`): VIA protocol 9 and Vial protocol 6 (keyboard id, definition, keymap get/set and
  buffers, layout options, macros, unlock, every QMK setting of vial-qmk but RGB and the pre-0.19 tapping flags, 16
  qsids per query reply; the dynamic entries: 32 tap dances, combos, key overrides and alternate repeat keys, with
  caps word and layer lock flagged). Keycodes are stored exactly as written, so every keycode reads back unchanged;
  QK_BOOT in a key or an entry is stored as KC_NO unless unlocked. Command decoding and the keycode ranges are adapted
  from RMK (MIT, `crates/kvm-map/LICENSE-RMK-MIT`); RMK's keymap engine is async and tied to its runtime, so it is
  not reused. The dynamic entries, the QMK settings and the engine follow vial-qmk and QMK's documentation.
- **Storage** (`keymap.rs`, `kvm_core::store`): keymap k's layer n at 0x0110 + 8k + n (version 2: the keycode of
  every position, 625 bytes; the keyboard-only layers of before 0.1.51 are not read), keymap k's axis rules at 0x0130 +
  k (673 bytes), the macros (0x0101), the settings (0x0100, 47 bytes), one item per kind of dynamic entry in Vial's own
  layout (0x0102–0x0105, 321 bytes each, 193 for the alternate repeat keys), and each known device at 0x0200 + slot
  (`kvm-core::known`, version 3, 132 bytes: its identity, calibration, field overrides and base layer).
- **Interface:** usage page 0xFF60 / usage 0x61, 32-byte reports, IN endpoint only (EP7): the requests arrive as
  SET_REPORT on a `LOCAL_HID` interface, which the AT32F405 already forwards, so its firmware is unchanged. The serial
  number gets Vial's marker `vial:f64c2b3c` (also in identity mode, appended to the cloned serial).
- **Setting** `vial` (§8.3): `off` (default), `on` (it keeps EP7 IN, so mirrors get one IN endpoint less), `auto`
  (shown only while an IN endpoint is spare, so mirrors always come first). Changing it re-enumerates every PC once, as a
  mirror attaching does anyway. Vial edits the keyboard part (positions 0–231) of the active profile's keymap, or of
  keymap 0 while the profile uses none; the other positions and the axis rules only the host software sets
  (`odkvmctl keymap`, the Keymaps page, §9). The setting `keymap` of before 0.1.51 (apply the one keymap) is gone:
  whether a profile's devices go through a keymap is its `profileN-keymap`.
- **Rules:** every write needs "configuration from software" (0x0041). Macros, the matrix tester and QK_BOOT also need
  Vial's unlock: both Shift keys held for 3 s, per PC. The matrix tester answers only the active PC. The bootloader
  jump is ignored.

### 4.12 Standby, wakeup and the active PC (`kvm-core::standby`)

What the KVM powers while no PC uses it, and which PC is active when PCs are switched on and off. Nothing of it is
saved: after a power loss the KVM finds the running PC again from the PCs' states, so no flash is written for it.

- **What a PC does** (`Presence`, from its AT32F405's `Status`, §5.4): *no 5 V* (unpowered); *no host* (5 V, but its
  USB never started: shut down with standby power, or early in its boot); *asleep* (bus suspended), with or without
  remote wakeup allowed; *up* (default, addressed or configured); *unknown* while its link is down.
  - A suspend before the PC ever reset the AT32F405 (`Status.resets` 0) is *no host*, shown as "connecting"
    (`standby::host_usb_state`): the AT32F405's core takes an idle bus for a suspend from the moment it connects. Until
    0.1.19 such a PC showed as asleep, at full speed: on the first board (2026-11-15) PC2, whose Windows was stuck on a
    Bluetooth device it couldn't remove, never took up its hub again after the AT32F405s were reprogrammed. The
    self-test's `HUB1`/`HUB2` check still looks for `Powered` only, so it doesn't count such a PC, which may as well be
    shut down with standby power.
- **Auto-select** (`auto-select`, default on): another PC becomes active (event `Switched`, source `Power`, so the
  monitors follow too, §9) when
  - the active PC gives no 5 V for 3 s (a reboot may drop it for less), or has not given any since the KVM started,
    which is the case when the KVM came up with another PC; and another PC gives 5 V;
  - or the active PC has no host, or sleeps without allowing a wakeup, for 30 s (shut down with standby power; a
    reboot's POST is shorter), and another PC is up.
  Of several, the first after the active one in the rear panel's order (PC1, PC3, PC4, PC2, round;
  `standby::Tracker::auto_target`). It never moves away from a PC that a key press can wake. With the PCs on, the
  active one stays (PC1 after a power-up).
- **Standby** after 10 s without any PC up (and nothing on the LEDs: identify, an update, the self-test result):
  - *Wake standby* (`standby-wake`, default on) while the active PC sleeps and allows remote wakeup: the front ports
    with a keyboard or mouse, and the empty ones, stay powered (chosen when standby starts), the others switch off;
    Hub-0 runs; the LEDs are off.
  - *Deep standby* otherwise: all front ports off, Hub-0 held in reset (`power::HUB0_HELD` keeps the hub task's
    recovery from releasing it), LEDs off.
  - `standby-glow` (default off): instead of all LEDs going dark, the key LED breathes slowly in the active PC's
    colour, between a quarter and the full set brightness.
  - It ends at once when a PC comes up (bus reset or resume) or the KVM's key is pressed; front-port devices then
    attach and are probed again (about 1 s).
- **Remote wakeup:** while the active PC sleeps, no input reaches it. A newly pressed key or mouse button (not
  motion), or a media key, sends `Command::RemoteWakeup` to its AT32F405, at most once a second, if the PC allowed
  wakeup; what is held then stays hidden from the PC until released, as after a switch. The hotkeys still work, so
  switching to the other PC needs no wakeup. This also wakes a PC that suspended only the KVM's device (USB selective
  suspend).
- **PC hubs:** each AT32F405 holds its PC's hub in reset after 1 s without that PC's 5 V and releases it as soon as the
  5 V returns (§5.1); in reset a USB2514B draws 0.75 mA instead of 40–45 mA (its datasheet, tables 6-2 and 6-7).
- **Not done yet:** the AT32F405s keep running at 144 MHz in standby (about 35 mA each) and the RP2354B at full
  speed. Lowering their clocks touches the SPI link, the OTGHS low-power entry (Artery's errata) and the time base,
  and is left until it can be measured on a board.
- `Output::Power(PowerPlan)` carries the plan to the firmware (`firmware/common/src/power.rs`); the LEDs read it through
  `led_inputs`. Tested in `standby.rs` and the engine tests (auto-select, standby and the key, wakeup).

### 4.13 Bluetooth hosts and devices (`bt.rs`, `espisp.rs`, `kvm-core::bt`, `firmware/esp32`, `firmware/esp32c3`)

Up to four extra hosts (PCs, tablets, phones) connect over Bluetooth to the ESP32-MINI-1 module on the board (U1701,
`firmware/esp32`), which the RP2354B treats as a third, lesser target: the hosts get the KVM's own keyboard, mouse and
media reports (and screen hop's absolute pointer, §4.14), never a mirrored device's descriptor, and the front ports in
passthrough stay with the PC that was active before (the *home* PC).  A board without the module (the `_nobt`
variant, or 0.12.0) can take an ESP32 board on a front port instead (a *dongle*, below; an ESP32-C3 board runs
`firmware/esp32c3`).  Everything below is off with neither: the control protocol then reports no `BLUETOOTH`
capability and the window shows the PCs only (design.md §16).

**Wiring and presence** (hardware/kvm/board.py block 17):
- **UART:** UART0 TX (GPIO28) into the module's RXD0 (IO3), its TXD0 (IO1) into UART0 RX (GPIO29), both on the
  module's ROM bootloader's own pins.  The module's download strap IO0 is on the same net as its RXD0, with a 5.1 kΩ
  pull-up (R1702).
- **EN:** Espressif's 10 kΩ / 1 µF power-on delay, and the RP2354B's GPIO9 through 1 kΩ (R1703), open drain: driven low
  to reset the module, released otherwise.  GPIO9 is unconnected on 0.12.0, where pulling it does nothing.
- **While the RP2354B boots:** its pads come out of reset with a pull-down of 36–113 kΩ. Until `main` turns it off
  (its first lines release GPIO9 and drive GPIO28 high until the UART takes it), EN sits at 2.60–2.98 V (10 kΩ up,
  1 kΩ to the pad) and IO0 at about 2.9–3.2 V (5.1 kΩ up). Both are above the module's 0.75 × VDD (2.48 V), so it boots its firmware even while this chip is
  in its boot ROM, in BOOTSEL, or held in reset by a debugger. An update of the RP2354B leaves the module running.
- **Fitted or not:** `main` samples GPIO29 with the pad's pull-down for up to 0.5 s before handing it to the UART:
  the module's TXD0 idles high, a bare pad (no module, or 0.12.0) stays low. One high sample is enough,
  as a module still in reset, or between the restarts of a ROM that finds no firmware, leaves the line low for a
  moment. Without it the Bluetooth task stops at once and nothing is ever sent on GPIO28.

**Link** (`kvm-proto::link::bt`). The AT32F405 links' 72-byte frames and go-back-N ARQ, over UART0 at 3 Mbaud
(0.24 ms a frame), the RP2354B as master: it sends a frame at least every 5 ms and the module answers each with one.
The RP2354B side runs on core 0 (`bt::run`); core 1 keeps to the AT32F405 links.

| Type | Direction | Message |
|---|---|---|
| 0x01 | both | `Hello` (the module's role is 3) |
| 0x60 | RP → BT | `Input`: host, report ID (1 keyboard, 2 mouse, 3 consumer, 4 absolute pointer), data |
| 0x61 | RP → BT | `Select`: the host that gets input as the active target (0 = a PC), and the hosts devices are pinned to (bit mask: they take input too, and stay connected) |
| 0x62 | RP → BT | `Pair`: open or close pairing, seconds |
| 0x63 | RP → BT | `Forget`: a host's bond, 0xFF = all |
| 0x64 | RP → BT | `Passkey`: the six digits typed for a pairing host, or cancel |
| 0x65 | RP → BT | `Policy`: stay connected, stay connected on the short interval, or connect only while selected |
| 0x66 | RP → BT | `RequestState`: every slot's `Host` now |
| 0x67 | RP → BT | `EnterRom`: restart into the ROM bootloader |
| 0x68 | RP → BT | `Scan`: look for devices to pair, seconds, or stop |
| 0x69 | RP → BT | `PairDevice`: pair the device at this address into a free device slot |
| 0x6A | RP → BT | `ForgetDevice`: a device's bond, 0xFF = all |
| 0x6B | RP → BT | `RequestMap`: send a device's report map |
| 0x6C | RP → BT | `DeviceOutput`: a device's output report (a keyboard's LEDs), report ID, data |
| 0x6D | RP → BT | `EraseAll`: forget every host and device, write empty records into both flash sectors of each, drop the stack's keys, and restart |
| 0x6E | RP → BT | `Settle`: a Mac's pointer was pushed onto another of its displays (after each push); its next report waits until all before it has been delivered (0.1.90) |
| 0x70 | BT → RP | `Output`: a host's keyboard LEDs |
| 0x71 | BT → RP | `Host`: a slot's flags (bonded, connected, encrypted, subscribed, control session; the ESP32-S31 port also: sound, plays, records), interval, latency, address, RSSI, the reports it subscribed to (16 bits since 0.1.95, the low byte alone before) |
| 0x72 | BT → RP | `Event`: pairing open / closed, passkey wanted, paired, pairing failed, bond lost, settings held in RAM; looking for devices open / closed, how far a device's pairing got, the passkey to type on it, a device's bond lost |
| 0x73 | BT → RP | `DeviceInput`: a device's input report as it came, its report ID (0: its map has none), data |
| 0x74 | BT → RP | `Device`: a device slot's flags (bonded, connected, encrypted, ready), RSSI, battery, appearance, address, its map's length and CRC-32, its name |
| 0x75 | BT → RP | `DeviceMap`: a piece of a device's report map (offset, total, ≤ 59 bytes) |
| 0x76 | BT → RP | `Found`: a device that may be paired, found while looking: address, RSSI, appearance, name (at most once a second each) |
| 0x77 | BT → RP | `Log`: a line of the module's log (≤ 63 bytes; a longer line in several), which the RP2354B keeps in RAM (2 KB, the latest whole lines, with the time it came; `GetModuleLog`) |
| 0x78–0x7B | BT → RP | `ControlRequest`: a control-protocol report host 1–4 wrote to the control service (the host in the type, so the 64 bytes fit; trailing zeros left out, `link::bt::control::trim`) |
| 0x50–0x53 | RP → BT | `ControlReply`: the answer to one of host 1–4's requests, or an event for it, to notify |

**Reports.** One HID service with a fixed report map (`kvm_proto::link::bt::report::MAP`, 307 bytes): keyboard (boot
layout, ID 1, with the LED output report), mouse (16 buttons, 16-bit X/Y, wheel, AC pan, ID 2), consumer (one 16-bit
usage, ID 3), screen hop's absolute pointer (X/Y 0–32767, wheel, AC pan, ID 4), and the virtual gamepad (32
buttons, a hat, X, Y, Z, Rx, Ry, Rz of 16 bits, ID 5, since 0.1.51). The pointer and the gamepad are top-level
collections of their own, as on the PCs' USB interface, so a host that takes no absolute pointer or no gamepad leaves it
alone; the engine sends the pointer nothing unless screen hop puts that host's pointer there (§4.14). Which input
reports a host subscribed to goes to the RP2354B with its state (`HostState::reports`, the module's notification bits):
the gamepad's tells whether the host took it (§4.11). A host bonded before 0.1.51 knows the old map and gets the gamepad
only after pairing again. The buttons are the mouse's alone (0.1.87): macOS makes one pointing device of the whole map
and takes each button from the last collection that has it, so with 16 buttons on the pointer too no click came through
on a Mac (2026-12-30; `abs-pointer` and `abs-separate` change the USB interfaces only). The pointer keeps button 16,
never pressed, as udev on Linux takes an absolute device without any button for no mouse. Its inner (physical)
collection has the usage Mouse, the outer one Pointer (0.1.88): macOS takes absolute X/Y for a joystick's axes, which
move no cursor, unless a collection around them, whichever, is a Mouse (Apple's
`IOHIDEventDriver::checkMultiAxisElement`); Linux and Windows go by the outer one, and the pointer stays a device of its
own there. A host that keeps the old map has to be paired again. Tried and dropped (0.1.93, macOS 27.2, 2026-12-30): a
pen's tip and barrel switch (Digitizer page) on the pointer in place of button 16, for a Mac only, so that a position
carries the left and the right button. No click came through: Apple's published `IOHIDEventDriver` takes them as buttons,
but macOS 27 runs a DriverKit driver instead (`IOUserHIDEventDriver`), whose `parsePointerElement` takes X and Y alone,
whose `parseDigitizerElement` wants a Digitizer collection around the switches, and whose `parseRemainingElement` gives
every button left to the relative mouse where the device has one, to the absolute pointer only where it has none (as on
USB with `abs-separate`). A Mac paired with 0.1.93 keeps that map; its mouse has all its buttons there, so 0.1.94 needs
no new pairing. Message type 0x6F of the module's link was that version's.

**A second HID service (0.1.95)**, last in the table so that the handles bonded hosts know stay as they are, has an
absolute pointer with 16 buttons and nothing else (`report::OWN_MAP`, report 6): what `abs-separate` is on USB. macOS
makes an input device of each HID service (`HIDService` in its BTLEServer, one per service found, not per UUID), and in
one without a relative mouse the buttons go with the position, so a drag can go by positions. The KVM uses it for a host
set to `cursor-screen` that subscribed to it (`HostState::reports` bit 9, kept with the bond), else the first service's
pointer and the mouse's buttons as before, so a Mac paired before 0.1.95 changes nothing until it is paired again. Every
host sees the service, as a second pointer that never moves; Android takes the first HID service alone (`bta_hh_le.cc`).

**Both HID services want an encrypted link (0.1.96)** for everything a host reads or switches on in them. Open until
then, a Mac pairing anew had read them while the passkey was still being typed. macOS makes no input device on a link that
isn't encrypted (BTLEServer logs "Not creating HID device as the link is not encrypted") and doesn't try again once it is:
the Mac was paired, the app's control session worked, and no key, motion or click arrived; with its Bluetooth switched off
and on it didn't connect again either (2026-12-30). It was a race. The pairings that worked were those in which the app's
own request, refused on the open link, held up macOS's reads until the pairing was done; the second service of 0.1.95 made
the reads longer, and it lost every time.

Desktop and mobile systems take it without a driver: HID over GATT is built into them. Motion
is coalesced on its way (`link::bt::Motion`, on the RP2354B before the link and in the module before each notification):
a mouse reports up to 1000 times a second, the link to a module on a front port carries about 200 messages a second, and
a host takes notifications at its connection events (7.5–15 ms for the selected one). So one motion report waits at a
time, relative moves adding up and an absolute position replacing the one before; a report with other buttons sends the
waiting one first, so no click is lost. Queued one by one, as at first, the reports came late, and those that didn't fit
were dropped with their motion: on the first dongle (2026-11-14) the pointer crawled.

**Engine** (`kvm-core::bt`, `Engine::switch`):
- **Targets:** PC1, PC2 and the bonded hosts 1–4. `Target::Bt1`–`Bt4` select a host; `Toggle` from a host goes back
  to the home PC; `Next` (a hotkey's `next-host`, or the key's `next-target` action) cycles PC1, PC2, then the hosts
  that are ready (connected, encrypted, subscribed); `prev-host` goes the other way, `select-host1`–`4` to one host.
- **Switching to a host:** as a PC switch: the PC left gets neutral reports, what is held stays hidden from the host
  until released, the keymap lets go. Then `Select`, and the keyboard's LEDs show the host's lock state. Leaving a host
  sends it every key and button released.
- **Reports:** with a host selected, the normalized path (keymap included) builds its reports instead of a PC's, and
  a mirrored device's input reaches it as the KVM's own keyboard and mouse. More than six keys give the boot layout's
  ErrorRollOver; system control (power, sleep) stays with the PCs.
- **Pairing:** `BtPair` opens it for 60 s (`BT_PAIR_SECONDS`). LE Secure Connections, IO capability KeyboardOnly: the
  host shows six digits, and while it waits the KVM's keyboard goes to nobody else: digits on the top row or keypad,
  Backspace, Enter sends them, Escape cancels. `Status.bt_passkey_digits` / `bt_passkey_typed` carry
  what is typed so far, and each digit is a `BtChanged(0)`, so the window shows them as they come (the KVM has the
  keyboard, so nothing else does). What is held when it ends stays hidden until released. `BtPasskey` does
  the same from software. No Just Works, so a host in range can't pair unnoticed.
- **Standby and auto-select:** a host in use, or pairing, keeps the KVM awake (its keyboard is on the front ports);
  auto-select never moves the input off a host because a PC was switched off. The LEDs: the key glows violet with a
  host selected (both PC LEDs as inactive), breathes violet while pairing is open, blinks violet while a passkey is
  typed.
- **Power budget:** `Status.budget_ma` takes `BT_CURRENT_MA` (30 mA) more off the source when the module is there.

**Module firmware** (`firmware/esp32c3`, Rust on `esp-hal` + `esp-rtos`; Bluetooth: `esp-radio`'s controller and the
`trouble-host` stack). Up to five host connections (four slots plus one pairing), and four devices' (below). It
advertises while pairing is open (then
discoverable) or while a host that should be connected isn't; an unknown host that connects outside pairing is
dropped. Each connection has a task of its own and holds its slot from the moment it is let in until its task ends.
- **New hosts** pair only into a slot that no bond and no connection holds. Before 0.1.19, a second unknown device let
  in while a host paired got the same free slot and took it over. The first dongle (2026-11-14) showed it two ways: a
  connected phone shown as "not connected", and a pairing that broke off after its passkey.
- **A bonded host that forgot the KVM** pairs anew on its connection into its own slot, while pairing is open (outside
  it, it is let go and its old keys dropped). Every connection is bondable from the start for this: trouble-host answers
  the host's pairing request before the firmware hears of it, and before 0.1.19 that pairing took the passkey and
  gave no bond.
- **A bonded host that reconnects** before the module has seen its old connection end takes the slot over. The old
  task neither clears the slot's state when it ends nor acts on its connection's events.
- **Notification settings** (the CCCDs) are kept with each bond (`Slot::notify`, a byte that was padding) and put
  back when the host reconnects (`restore_notifications`); *subscribed* is read from them. A GATT server keeps them
  for a bonded client, which doesn't write them again, and trouble-host keeps them only in RAM, while the module runs.
  Until 0.1.21 a host back from sleep counted as not subscribed (the window showed it "connecting…" for good), and
  after a restart of the module a Windows host, which writes them once after pairing, got no input at all (first
  dongle, 2026-11-15). A bond from before 0.1.22 counts as having the input reports on. They are saved 2 s after the
  host's last change, as a host switches several on at once and each save erases a sector. Input goes out once the link
  itself is encrypted, not once the module saw its `Encrypted` event.
  - **Wear guard:** a real host saves them once, after pairing, and never on a reconnect (it writes the same values, or
    none). One that kept switching them would save every few seconds, so at most 16 such saves go to flash in a run
    of the module (`NOTIFY_SAVES`). After that the module holds them in RAM (`Bonds::hold`), they reach flash with the
    next save there is anyway (a pairing, a host forgotten), and it tells the RP2354B once per host
    (`EventKind::SettingsHeld`, again after every `RequestState`). The engine raises `FaultKind::BtSettingsHeld` on
    every PC (the window's event list and `odkvmctl watch` show it) and the diagnostics an orange
    `BT_SETTINGS_HELD`, until the module restarts.
- **The stack's keys** are the slots' bonds and those of pairings under way, nothing else (`tidy_keys`, whenever a
  connection ends, a host bonds or one is forgotten). trouble-host stores a pairing's keys as soon as it encrypts,
  whether the module keeps the host or not, and never lets them go. Until 0.1.19 it had room for four, keys of
  pairings that broke off stayed, and a forgotten host's could too. Once the four were taken, every pairing failed
  just after its passkey: the host showed it connected for a moment and dropped off, and the KVM never showed it
  (first dongle, 2026-11-15). Room for nine now: the four slots and one pairing per connection.
- **Bond addresses** are kept as `Address::to_bytes` gives them, most significant byte first. Until 0.1.19 they were
  read back reversed, so a host that connects with its public address (a PC) was a stranger after every restart of
  the module.
- **Passkeys** go to the slot that asked for them. **When pairing closes** (it ran out, the RP2354B closed it, a host
  bonded), a connection without a bond that hasn't started pairing is let go. Until 0.1.19 such a connection stayed,
  holding its slot. One whose passkey was asked for finishes (0.1.20 cut it off): Windows takes long enough over
  adding a device that the 60 s may run out in the middle, and SMP's own 30 s ends a pairing that stalls.
- **A connection's event queue** holds 16 (`connection-event-queue-size-16`; trouble-host's default is 2). trouble-host
  drops an event that finds the queue full, `PairingComplete` too: right after encryption a PC changes PHY, data length
  and connection interval, and with 2 the bond's event was lost. The host had paired, the module never stored it, and
  its keys went with the connection, so the PC couldn't reconnect (first dongle, 2026-11-15: a phone paired, a Windows
  PC "connected" for a moment and then never again, and the KVM didn't show it). A new pairing also asks for its
  connection parameters only once it is complete, so the connection's task keeps taking events while the keys go
  across.
- **Connection parameters:** the selected host is asked for 7.5–15 ms, the others for 30–50 ms with latency 4 (`params`),
  but for a `stay-fast` host the short interval all the time (`fast`). A host that is to have the short interval and
  sets another, or a latency, is asked again, up to 5 times, 1 s after the change and then ever later (`ASK_AGAIN`,
  0.1.90): macOS sets latency 22 when it starts the keyboard, which left a `stay-fast` Mac with stuttering keys and
  pointer until it reconnected. Over L2CAP every other of these asks for exactly 15 ms (`PLAIN_INTERVAL`, 0.1.97): a Mac
  doesn't take 7.5–15 ms that way, and stayed on 45 ms on the ESP32-C3, which asks over L2CAP only (2026-12-31).
  A host that made 15 ms of the 7.5–15 ms is then asked for exactly 11.25 ms, at most twice (`HID_INTERVAL`, 0.1.92:
  Apple's guidelines are said to allow a keyboard or mouse that); one that refuses keeps 15 ms, as the one Mac tried did
  ("Unacceptable Connection Parameters", 2026-12-30). And the app's refresh
  over Bluetooth, dozens of requests a second on the same link, waits while this computer's cursor moves (at most 5 s,
  `REFRESH_HELD`), and reads the settings every 2 minutes rather than every 10 s: motion waits while the ESP32's
  controller holds two packets of any kind.
  The request goes over the link layer first. The ESP32's 4.2 controller takes the command and only its `LE Connection
  Update Complete` says that the host's link layer doesn't know the request (`UNSUPPORTED_REMOTE_FEATURE`), after
  trouble-host has returned: its own fallback to L2CAP never ran, and such a host stayed on its own interval (a
  Windows handheld, 2026-12-09: the pointer stuttered). The vendored trouble-host passes that event on
  (`ConnectionParamsFailed`, "OpenDynKVM:"), and the connection asks over L2CAP from then on (`ble::Asking`). The
  ESP32-C3 asks over L2CAP only (since 0.1.79): its controller's link-layer request asserted right after a phone's
  pairing ("BLE assert llc_con_upd.c 299, param 00000004 00000003", 2026-12-16), the module restarted and the phone
  never connected. On both chips the controller's own ROM output (its asserts' place) goes into the module's log
  (`romout`), and a restart says what the last run printed ("before the restart, the controller printed"). Each
  host's interval goes into the log and its state from the connection on, the host's own choice first ("0.00 ms"
  before 0.1.69 for a host that never took a request).
- **The controller's buffers are one pool.** trouble-host sends every connection's packets through one queue, in
  order, each once its connection has a credit for a controller buffer. Upstream 0.8 gives every connection the
  controller's whole buffer count, so with several hosts the module could hand the controller more packets than it
  holds; a connection whose credits then never came back held up the queue for every host. Each host's task waited in
  its next report, stopped taking its host's requests, and the stack logged `OutOfMemory` for each one that came: no
  input anywhere until the module was unplugged (three hosts, 2026-11-24). The firmware builds a copy of trouble-host
  0.8.0 (`firmware/esp32c3/trouble-host`, its changes marked "OpenDynKVM:") whose credits are one pool, freed by the
  controller's completions or a connection's end. **For any other way into that**, a report or reply that has waited
  10 s while the controller reported nothing sent restarts the module (`stall.rs`; longer than the 4 and 6 s
  supervision timeouts it asks hosts for, by which a host gone silent has freed its buffers): the hosts come back with
  their bonds, and the module's log says why.
- **A forgotten host** still lists the KVM as paired: Bluetooth LE has no way to make a host let go of a bond, so it is
  removed on the host too (the app's *Forget* says so). Until then it tries to reconnect with its old keys while the
  module advertises, and the stack turns it away (no key for it).

The selected host is asked for a 7.5–15 ms connection interval, the others for 30–50 ms with latency 4. A host on the
long interval takes the short one only some time after a switch or a screen hop onto it: the request goes out at one of
its slow connection events, and the host sets the change a few events ahead. Until then the pointer moves in steps
(the Legion Go, 2026-12-22: up to about a second at 40 ms; the module's log notes each selection and each interval
taken, `odkvmctl device log`). A host whose policy is *Stay connected, fast* (`stay-fast`) is asked for the short
interval all the time, and a hop onto it is smooth from the first report, for some of its battery and the module's
radio time.
Transmit power is capped at +9 dBm (190 mA peaks, design.md §6.1). Bonds live in the last two flash sectors, which
the RP2354B never writes (A/B records with a CRC). A save erases one of them, so the module saves only when a slot
really changes (paired with new keys, forgotten here or by the host; forgetting several is one save): reconnecting
writes nothing, and 200 000 saves at the flash's rated 100 000 cycles last decades (`bonds.rs`, "Wear"). A forgotten
host's keys also leave the Bluetooth stack at once, so it can't come back in encrypted, without a passkey, while
pairing is open. The link task runs on an interrupt executor one level above the Bluetooth side (`esp_rtos`'s
`InterruptExecutor`), so that pairing's P-256 maths and a bond being written never keep it from answering: on the
first dongle (2026-11-14) they did, the RP2354B took the link for lost and restarted the board in mid-pairing. The
RP2354B takes the link for lost after 3 s without a good exchange. IO3 carries a plain-text log (UART1, 115200) to test pad TP1601, once the link has come over the
UART (on a dev board IO3 may be wired to anything); the first 1 KB from before is kept and printed then.

**Programming** (`espisp.rs`, like `at32isp.rs` for the AT32F405s, from the host software's stream: `modstream.rs`).
Since 0.1.51 the RP2354B keeps none of the module's firmware. `cargo xtask dist` builds it and its flash image from
offset 0 (bootloader, partition table, application, with espflash) and writes `kvm-module-esp32c3.bin`
(`kvm_proto::modimage`: a header with the version from the `KVMESP32` marker, the chip, the image's flash offset,
lengths, CRC-32 and MD5; then the image zlib-compressed in two parts, everything after its first 4 KB sector, then that
sector: 365 KB of 661 KB), and the same for the ESP32 (`kvm-module-esp32.bin`, below). The RP2354B firmware is built
with both files' SHA-256 (`build.rs`, `caps::BT_UPDATE`) and takes no other: the key that installed the firmware
vouches for its module, so the stream needs no key of its own, and other host software can't put another firmware on
the module. The host software sends the image for the module's chip (`Status.bt_chip`, which the module's `Hello` or
its ROM gave), and the RP2354B checks the header's chip against the module's ROM.
- **When:** a module whose `Hello` carries another version is sent `EnterRom` and restarts into its ROM bootloader (it
  sets FORCE_DOWNLOAD_BOOT, which every restart but a power-up keeps), and waits there, Bluetooth off
  (`BtModule::NeedsUpdate`, `selftest::BT_FW`). One that says nothing within 4 s (blank, or a firmware that doesn't
  come up) waits as well. A stream that comes while the module is up (`odkvmctl update --module`) sends it
  `EnterRom` first. The app and `odkvmctl update` stream the release's module image after the RP2354B's update,
  once the KVM is back; the Wireless and Firmware pages offer *Update the wireless module* while it waits.
- **Into the ROM:** a module that isn't listening there is caught: the RP2354B holds TX, the module's BOOT strap, low
  (a UART break) across a reset: one it makes on the module's EN (GPIO9 through 1 kΩ: 20 ms low under a
  300 ms break, as BOOT held at power-up), or if no ROM answers then (or on a board without EN wired), a 6 s break
  across one of the resets such a module makes by itself (a ROM that finds no firmware restarts about every 3 s, by its TG0 watchdog).
- **Writing:** SYNC, the chip checked (an ESP32-C3: `GET_SECURITY_INFO`'s chip ID, or the magic value at 0x4000_1000
  on older ROMs), 921 600 baud, the RTC watchdog off, all of the image's flash erased (FLASH_BEGIN: FLASH_DEFL_BEGIN
  erases only the sectors the inflated data goes to, so the image's blank gaps kept another firmware's data, and the
  first ESP32 board, which had run a sketch, read back other than written there: 2026-11-24), FLASH_DEFL_* in 1 KB
  blocks as the
  stream brings them, then the first sector, SPI_FLASH_MD5 against the header's, and a restart through the RTC
  watchdog with FORCE_DOWNLOAD_BOOT cleared: the ROM's own reboot (FLASH_END) keeps that flag, so a module sent
  `EnterRom` would come back in its ROM. The first sector is held in RAM until the whole file has arrived with the
  CRC-32 its `FwBegin` named and the SHA-256 the firmware was built with: a stream that stops (10 s), is cut short or
  is another image leaves it erased, so the module boots nothing of it and is found blank again (below).
- **Flow:** the engine passes `FwTarget::Module` operations to the module's task past the update writer (`kvm.rs`);
  with 40 of them waiting it answers `FwData` with Busy and the host retries (up to 30 s, which covers catching a
  silent module). `FwState` is `Receiving` (bytes so far, which are the bytes written) and then `Writing`, `Done` or
  `Failed`; `Status.bt_progress` is the percentage.
- A module found in its ROM after an unplanned reset (TX low at that moment) is restarted the same way; one hung in its
  firmware is restarted by EN, and in any case by its own watchdog (TIMG0, 5 s, fed by the main executor,
  where the Bluetooth side runs: esp-hal's start leaves every watchdog off).
- **No attempt counting:** the RP2354B never programs the module by itself any more, so there is no record in the
  store and nothing to give up on (until 0.1.50: 5 attempts in a row, item 0x0003, `BT_GAVE_UP`, `wireless-retry`).
- **State** (`bt::State`, `Status.bt_module`): not fitted, starting (waiting for its `Hello`), up, being programmed,
  needs an update. `Info.bt_fw` is its firmware while it is up. Hosts hear of a change at once (`BtChanged(0)`).
- **Self-test and LEDs** (§4.10): `BT_FW` while the module needs an update. It doesn't turn the key red: after an
  update it is the expected state until the host software sends the module's firmware. A module that is still
  starting or being programmed isn't a failure; the self-test's verdict waits for it until its 12 s deadline, and the
  bit follows the module after that.
- **Power:** the budget counts `BT_CURRENT_MA` whenever the module is fitted, also while it doesn't answer.

**On a front port** (a *dongle*, for a KVM without the module on its board: 0.12.0, or 0.21.0 built without it).
Any ESP32-C3 board with the chip's own USB port (its USB-Serial-JTAG, 303A:1001, a CDC-ACM port in silicon: most
small C3 boards) runs the same module firmware, and the RP2354B reaches it on a front port instead of the UART
(`dongle.rs`, `bt::dongle_task`). Above the line everything is the same: the link, `Hello`, the engine, the hosts.
- **One firmware:** the module listens on UART0 and on its USB serial port, and answers, for good, on the one the
  first valid frame came over (`firmware/esp32c3/src/link.rs`). The image a dongle runs is byte for byte the one on a
  board, so testing with a dongle tests that firmware.
- **Which board is taken** (`Engine::port_attached`, `takes_dongle`): a device with the USB-Serial-JTAG's IDs and its
  CDC data interface (`kvm_core::bt::dongle_endpoints`), on a KVM without the module on its board, when no other
  dongle is in use, on a port not set to a passthrough mode. The port stays *probing* while the RP2354B finds out:
  - it says `Hello` as the module (any version) within 4 s: it is the module (`PortState::Module`);
  - it doesn't, and its ROM bootloader (it may be in it already, else DTR/RTS put it there) says it is an ESP32-C3
    whose first flash sector is erased: new, erased (`espflash erase-flash`), or the module after a programming that
    broke off. It is the module, and waits in its ROM for the host software's stream;
  - else it is someone's own ESP32 board, restarted into its own firmware if the RP2354B put it into its ROM, and then
    an ordinary device (`dongle_declined`: a non-HID device goes to the active PC in Auto). Its firmware is never
    touched. A port set to a passthrough mode leaves such a board alone from the start, and setting the dongle's port
    to one plugs it in anew as an ordinary device.
- **Programming:** as on the board (`espisp.rs`), with the ROM reached through the port's DTR/RTS (SET_CONTROL_LINE_STATE
  on its CDC interface, espflash 4.7's `UsbJtagSerialReset`): no EnterRom, no UART break, no speed change. The RTC
  watchdog goes off before the write (the ROM leaves it running in USB download mode), and the chip leaves the ROM by
  a restart through it, FORCE_DOWNLOAD_BOOT cleared first (espflash's `WatchdogReset` for this chip and port): a
  restart by RTS from the ROM brought the first dongle back in its ROM (2026-11-14), the new firmware written and
  verified but not started until the board was powered off. A dongle that needs the module's firmware waits in its
  ROM for the stream, as the module on the board does.
- **Into the ROM:** a dongle that runs another version is sent `EnterRom`, as the module on the board is; DTR/RTS
  is the way in when it doesn't answer, or doesn't go (DTR/RTS didn't get the first dongle into its ROM reliably while
  its firmware ran; from its ROM it did).
- **Restarts:** every restart takes the chip off USB, and it comes back as a new device: its own (an erased chip's ROM
  finds no firmware and restarts every 2.5 s or so, first board 2026-11-14) and the RP2354B's (into the ROM, out of
  it). So each session ends with a restart, and what it found out stays with the board in RAM (by its USB serial
  number, the chip's MAC, since power-up; `bt::Board`): the next session carries on. A new board gets 4 s in all to
  say `Hello`, counted from when it was first seen, so an erased chip that restarts sooner still gets to its ROM; a
  board restarted into its ROM on purpose goes straight there. A restart that Hub-0 doesn't see within 1.5 s is
  followed by a replug of the port (`REPLUG`: data lines off and on, VBUS stays). A board is only declined while it is
  attached and has answered (its ROM: not a blank ESP32-C3), or when 5 restarts into its ROM in a row missed; then it
  is restarted into its own firmware and declined again at once when it comes back (for 10 s). One of ours that won't
  go into its ROM can't be updated and is left alone until the KVM restarts.
- **Adopting a board** that runs other firmware (`Request::AdoptModule`: `odkvmctl wireless adopt <port>`, or the
  Devices page's *Make it the wireless module*, two presses): only on a KVM without a module. The port is probed again
  and the board taken whatever it runs (its port set back from passthrough to Auto, so that it stays taken across its
  restarts): restarted into its ROM, its chip read, and it waits there for the module's firmware, which
  `odkvmctl wireless adopt` streams at once (the window offers *Update the wireless module*).
- **The port:** `PortState::Module`: the LED glows violet, the window and `odkvmctl` say the port holds
  the wireless module and is attached to no PC, and how to get the port back (unplug the board, or a passthrough
  mode). Its current comes from the port, so the budget doesn't count `BT_CURRENT_MA` for it. Unplugged, Bluetooth goes
  as for a module that stops answering, and the next board may be the module.
- **Link:** the same 72-byte frames, a full USB packet and a short one each way, one packet per millisecond: about 4 ms
  an exchange, more while either side is busy. USB loses no frame, it only delays one, so the RP2354B waits 40 ms for a
  reply (`REPLY_TIMEOUT_USB`) and the module 30 ms for a frame's second packet (`link::rest_of_frame`; the board's UART
  keeps 4 ms and 5 ms). Until 0.1.21 those were 10 ms and 5 ms: with the mouse going to a Bluetooth host about 15
  exchanges a second ran over (measured on the first dongle, 2026-11-15; next to none while nothing moved), each one
  was resent, and the late reply broke the next exchange too, so the pointer stuttered. An ESP32 board's UART behind its
  USB-to-UART bridge gets the 30 ms too since 0.1.69 (it had the board's 5 ms: 6,488 failed exchanges in a 6 h day,
  none while idle, 2026-12-09). The RP2354B writes a line into the module's log every 5 s in which exchanges failed:
  how many, whether no reply came, a bad one, or one out of order, and the slowest reply that came.

**Bluetooth devices** (0.1.50, `devices.rs`, `kvm-core::bt::Devices`). At the same time as it is a keyboard and mouse
to its hosts, the module is the central of up to four Bluetooth LE HID devices (HID over GATT: keyboards, mice, other
input devices; the ESP32-C3 has no Bluetooth Classic, so devices that only have that can't pair), in device slots 1–4.
To the engine each is a device as a front port's is (§4.3): a mode (Auto, which is Normalized for it, Normalized or
Off) and a routing in every profile, its reports parsed with its report map by the same translator, merged with the
front ports' and sent wherever its routing says, keymap and hotkeys included.
- **Looking for devices** (`BtScan`, 60 s): an active scan; a connectable advertiser that is discoverable (LE Limited
  or General) and a HID device (the HID service's UUID 0x1812 or a HID appearance), not bonded already, is reported
  (`Found`, at most once a second each, its advertisement and scan response merged for the name). The engine keeps the
  eight strongest (`MAX_FOUND`). Host pairing closes while looking, and the other way round: the stack has one set of
  IO capabilities.
- **Pairing** (`BtPairDevice`): the module stops looking, connects (10 s), and pairs as the initiator with IO
  capability DisplayOnly: a keyboard (KeyboardOnly) gets six digits the window shows to be typed on it, then Enter; a
  mouse pairs without (Just Works). LE Secure Connections or legacy pairing, which many keyboards and mice still have
  only (`legacy-pairing`, let in only while a device pairs: hosts keep Secure Connections only). Then it reads the HID
  service: the report map (up to 512 bytes), each Report characteristic's Report Reference (ID and type), the Protocol
  Mode (set to Report), the battery level and the name (advertised, else GAP's Device Name). All of it is stored with
  the bond, written once, and the reports and the battery are switched on. A device without a HID service or input
  reports is not kept. `Status.bt_device_pairing` says how far it got (connecting, pairing, reading, paired, failed).
- **Reconnecting:** while a bonded device isn't connected, a passive scan watches a quarter of the time (40 ms every 160
  ms: about 20 mA at 3.3 V while a bonded device stays off) for its advertising, by its address or one its IRK resolves,
  and connects at once with the stored handles: a device that wakes up reports without being read anew. Its connection's
  parameters are what it asks for. A reconnection never becomes a pairing. The link is encrypted with the bond's key by
  `GattClient::new`, the stack's own way for a bonded peer, which stops when the key fails; the module doesn't ask for
  security itself (`request_security` is the user's way: when the key failed once, the stack sent the device a pairing
  request, a keyboard took it and changed its key, and every reconnection after ended in a MIC failure, until 0.1.49).
  The link counts as encrypted by the stack's state, as its `Encrypted` event doesn't always come, and its
  `PairingComplete`, which it also gives when the bond's key worked, isn't taken for anything. When the key doesn't work
  (`BondLost`) or the stack wants a passkey, the module lets the connection go without telling the device that a pairing
  failed; a link not encrypted 4 s after it connected, or not set up within 8 s more, goes too. Making the GATT client
  is tried up to 10 times, 100 ms apart, while the device stays connected (a keyboard waking while a mouse moved lost it
  again and again, 2026-11-20); its error and the stack's free packets go to the log. A reconnection that failed holds
  off the next for 0.5 s, doubling to 4 s while they keep failing. From 0.1.34 to 0.1.37 the module took that
  `PairingComplete` for a pairing begun anew and let every reconnection go the moment it was encrypted; before, it asked
  at once (and in 0.1.33 again after 2 s, which after a failed key made the stack pair anew) (2026-11-20, found with the
  module's log, `odkvmctl device log`). (0.1.35 to 0.1.39 also worked around a supposed address-type mismatch in the
  stack's bond lookup for hosts; that wasn't what failed, one host in two slots was (**Flash**), and 0.1.40 dropped it.)
- **Reports:** each input report's notification goes to the RP2354B (`DeviceInput`), which puts the report ID back in
  front when the map has IDs and parses it as a USB device's report. A report longer than a link message (62 bytes) is
  dropped. The engine asks for a device's map (`RequestMap`) once when it holds none with the CRC the device's state
  gives, so a restart of either side costs one map, not a pairing; a map not whole 2 s later (a piece lost) is asked for
  again (`MAP_RETRY_MS`), one that is whole but doesn't parse is not, and the device shows as not supported. The parser
  keeps what fits its capacities and leaves the rest out (`Layout::incomplete`; a long bitmap of individually listed
  media keys is split into fields and read exactly): until 0.1.32 such a map was rejected, and a keyboard paired and
  showed as not supported (2026-11-20). A USB device with an incomplete layout counts as not fitting the normalized
  interfaces (`misfit::INCOMPLETE`), so Auto mirrors it as before. Until 0.1.31 every state the module sent during the
  transfer asked again, and the module's single queue to the RP2354B lost a message per exchange while more than 8
  waited: a keyboard said connected and never typed (2026-11-19). The module now queues input reports and the rest
  separately, as the RP2354B does. While a device is connected the RP2354B polls the link every millisecond instead of
  every 5 ms, and again at once after a frame that carried a message (the module only answers). A keyboard's LEDs are
  its target's (`DeviceOutput`).
- **Flash:** the device slots live in the two sectors before the hosts' (A/B records with a CRC, `bonds::DeviceBonds`):
  a device's save never touches the hosts' bonds. Saves come only from pairing, forgetting and a lost bond. Both flash
  handles are made before either reads: a handle learns the flash's size from the chip's ID, which comes back wrong
  after a read; until 0.1.41 the devices' handle took the flash for 0 bytes long, so no device's bond was ever saved and
  a module restart lost them all (2026-11-20). One peer is never in two slots: a host or device that pairs anew clears
  any other slot that holds it (the same address, or an IRK of one resolving the other's, or the same IRK), with the
  same save, and a start that finds one peer in two slots keeps the first. A host in two slots put two entries for it in
  the controller's resolving list, and the controller asserted about 0.3 s after that host paired anew; firmware back to
  0.1.29 did the same until the slots were cleared (2026-11-20). *Erase all pairings* (`BtEraseAll`) clears whatever
  state is left: both records of both kinds, the stack's keys, and with the restart the controller's list.
- **Radio:** the controller takes 10 activities at most (connections, advertising, scanning): five host connections,
  four devices, advertising and a scan would be 11, which only happens with every slot of both kinds in use while a
  host pairs and a device is sought; the one that doesn't get its activity tries again later. The stack holds 17 keys
  (the eight slots' and one pairing's per connection; `tidy_keys` keeps the devices' too). A panic restarts the
  module; its place and message are kept in RTC RAM across the reset and sent with the next start's log lines, with
  the reset's reason. (The controller's own log lines can't be kept: esp-radio's `print-logs-from-driver` makes the
  controller log so much that the module stops advertising (0.1.39) or hangs until its watchdog resets it (0.1.43).)
  The Bluetooth stack's own warnings and errors go to the log (`log::Stack`, at most 10 a second; the rest of its
  lines are compiled out): why an encryption with a bond failed, for one.
- **The window and `odkvmctl`** show a device slot only while it holds a bond: a free slot is nothing to set. A
  device pinned to a Bluetooth host makes the module keep that host connected (`Select`'s mask) whatever its policy.

**Control over Bluetooth** (0.1.52, protocol 15; `kvm_proto::link::bt::control`, `ble.rs`, `Engine::bt_control`). A
computer paired as one of the hosts reaches the control protocol through the module, so a laptop or tablet that is
only a Bluetooth host can be configured without a cable (§8.1 "Over Bluetooth" for what it may ask).
- **Service:** a GATT service of its own, UUID `98141409-422d-48a6-aba2-21d691a393cc`: a characteristic the host writes
  64-byte requests to (`…1410…`, write and write without response) and one that notifies 64-byte answers and events
  (`…1411…`). Both need the bond's authenticated link (`permissions(authenticated)`: hosts pair with a passkey), and
  the module forwards a request only from a bonded slot that isn't pairing. The service's UUID is also in the scan
  response (30 of its 31 bytes with the name), for a host's software that looks for the KVM by it.
- **Session:** the reply characteristic's notifications on are a session (`host_flags::CONTROL`, in `HostState` to the
  RP2354B): the engine's events go there too, as to the PCs. They are never kept with the bond, nor counted by the
  wear guard; each connection starts without (`end_control_session`), and each session subscribes anew.
- **Size:** a report needs an ATT MTU of 67 (`control::MIN_MTU`): desktop and mobile systems negotiate 185 or more; a
  smaller one is logged.
- **Speed:** each request takes about two connection events. While requests come the host is asked for the selected
  host's 7.5–15 ms interval, back to its own 5 s after the last (`CONTROL_FAST`), and the RP2354B polls the link every
  millisecond for 0.5 s after each (`CONTROL_BUSY`). The host software keeps up to 6 requests under way
  (`control::WINDOW`, `Client::request_all`): a window's refresh is about 200 requests, which one at a time would take
  several seconds.
- **Queues:** the module holds 24 reports per host on their way to be notified (`CONTROL_OUT`): the 6 answers under
  way and the events between them, of which a switch alone brings several (the switch, the active host, each port,
  each host whose interval changes). One that doesn't fit is dropped. Until 0.1.53 there was room for 8, and a switch
  made a Windows host's window drop the KVM (2026-11-24).
- **A missed answer** is no lost KVM over this link, unlike over USB (`Client::lost`): a read whose answer doesn't
  come within the second is asked again once (`Client::request`, `request_all`; a change is not, it may have been
  made), and only 3 answers missed in a row (`MISSED_LOST`), or the link itself failing, make the window let go and
  connect again.
- **Connecting again** (Windows, macOS): a link that goes stops its notifications' thread and waits for it to let go
  of its GATT objects (`ble::sys::Link`'s `Drop`). Windows refuses a program's new link ("access denied") while it
  still holds the objects of an earlier one, and until 0.1.53 that thread held them until the next notification came:
  the window then couldn't reach the KVM again until it was restarted, or until another switch notified it.

**Diagnostics** (§8.4): a *Bluetooth* group, only with the module fitted: its state (as `Status.bt_module`),
the version from its `Hello`, the UART exchanges that failed (`bt::LINK_ERRORS`) and the hosts connected; while there
are any, the hosts whose notification settings the module holds in RAM (`BT_SETTINGS_HELD`, orange).

**On hardware** (2026-11-14, the first 0.12.0 board with an ESP32-C3 board on its Other port, now Aux 2): the dongle is found,
programmed from blank and updated over USB (interrupt slots, DTR/RTS into the ROM, the watchdog restart out of it),
pairs with the passkey typed on the KVM's keyboard, takes input when switched to, and takes part in screen hop. Mouse
to host 5–10 ms at the host's 15 ms connection interval, against 1 ms over USB. **Unverified** (no module on a board
yet): the UART link at 3 Mbaud, the UART break as a way into the ROM of a blank module, the ROM's FLASH_END reboot;
and several hosts at once. Host side and engine are tested on the PC
(`kvm-core` engine tests, the simulator with `OPENDYN_SIM_BT=1`, or `OPENDYN_SIM_BT=dongle` for a board on the Aux 2
port).

**The ESP32 module** (`firmware/esp32`, `kvm-classic`, 0.1.53). An original ESP32 is dual mode, so it is a Bluetooth
Classic host as well: for gamepads that pair only over Classic (the 5 series of the symmetric-stick pads). The module
can be either chip, and the RP2354B's side is the same for both: the link, its messages, the device slots.
- **Firmware:** `firmware/esp32` builds the ESP32-C3 firmware's modules (`#[path]`: the hosts, the LE devices, the
  bonds, the link, the log, the stall watchdog), their few chip-specific parts chosen by `target_arch` and those for
  Classic by the feature `classic`, plus its own `main.rs`, `radio.rs`, `split.rs` and `classic.rs` (the last two are
  the ESP32-S31 port's as well, §4.15). It needs the Xtensa toolchain (espup) and a copy of esp-radio
  (`firmware/esp32/esp-radio`, its changes marked "OpenDynKVM:"): upstream starts the ESP32's controller for LE only,
  the copy in dual mode (four Classic ACL links, no audio ones, whose memory esp-hal's linker script already keeps out
  of the firmware's), and it gives four ROM routines the controller library calls and esp-rom-sys's ROM script lacks
  (their addresses from ESP-IDF's). With Bluetooth on, the ESP32's main DRAM is 128 KB: a 72 KB heap (the
  controller's memory) and the LE stack's 23 KB of resources live in the DRAM after the ROM's data, 12 KB more heap
  and the other statics in the main DRAM, and the stack gets some 38 KB. Every device slot takes an LE device or a
  Classic pad, and is free for either once forgotten: four of either at once, an LE device's connection state on the
  heap while it lasts. Built without frame pointers: with them the Xtensa backend moved the stack pointer 4 bytes to
  pass a call's arguments, and 16-aligned values (the LE stack's keys) were copied to the wrong place.
- **The link, either place:** the ESP32 has no USB of its own, so on a front port it is a board whose USB-to-UART
  bridge (a CP210x: 10C4:EA60) is on its UART0, and on the KVM's board (from 0.19.0 on) its UART0 is wired to the
  RP2354B. It listens at 3 Mbaud (the board's) and at 1 Mbaud (`BRIDGE_BAUD`: the CP2104 goes to 2 Mbaud) in turn, a
  quarter second each, and keeps the speed the first valid frame came at. Its `Hello` says its chip, and that it is a
  Classic host (`hello_flags`); a module whose `Hello` says no chip runs the ESP32-C3's firmware from before.
- **A bridge dongle** (`dongle.rs`, `DongleKind::Cp210x`): vendor requests set the bridge's UART on, 8N1, its speed
  (the link's, the ROM's 115 200, the transfer's 921 600) and DTR/RTS, which drive the board's EN and GPIO0 through
  the usual two transistors: esptool's classic reset into the ROM, RTS alone out of it. The bridge stays on USB while
  the ESP32 restarts, so a session goes on over the same line (`Outcome::Again`), where an ESP32-C3's ends and waits
  for the chip to come back on USB. As for an ESP32-C3 board, a CP210x board is only taken on a port not set to
  passthrough, and only if it says `Hello` as the module or its image's first sector is erased, or when adopted (above:
  the first HUZZAH32, 2026-11-24, ran a sketch and was declined until then).
- **The ROM** (`espisp.rs`): the chip comes from `GET_SECURITY_INFO` (the ESP32's ROM doesn't know it) or the magic
  value (0x00F0_1D83). The ESP32's ROM begins a flash region with four words (the ESP32-C3's five), its image starts at
  0x1000 (`Header::base`: espflash's merged image pads the sector before), its UART download mode leaves the RTC
  watchdog off, and it has no FORCE_DOWNLOAD_BOOT: `EnterRom` can't send it into its ROM (it logs that), the RP2354B
  does (DTR/RTS on a bridge, the break with EN on the board), and it leaves by a reset with its BOOT strap high
  (`Done::ResetIt`: RTS, or EN). **On a board** its GPIO0 must be on the RP2354B's TX line as the ESP32-C3's IO9 is,
  and its EN on GPIO9.
- **Classic** (`classic.rs`, with `kvm-classic`'s tested pieces): it shares the controller with trouble-host through
  `split::Split`, which takes Classic's events, its links' ACL data and its share of Number of Completed Packets out of
  what the LE stack reads (`kvm_classic::hci::route_event`; a link's handle is Classic's from its Connection Complete to
  its Disconnection Complete), and sends its commands through the same controller. Once the LE stack has set the
  controller up it adds Classic's events to the event mask, turns on Secure Simple Pairing, extended inquiry results,
  role switches and page scan, and names itself (class: a computer). Looking for devices runs inquiries next to the
  LE scan; HID peripherals that answer go to the RP2354B as `Found` with a Classic address (type `ADDR_CLASSIC`).
  Pairing one: connect, authenticate (Secure Simple Pairing, Just Works: a pad has no input and no output), its link
  key into a free device slot (`bonds::Device`, the key where an LE device has its LTK), encryption, then L2CAP's HID
  control and interrupt channels (`kvm_classic::l2cap`). A bonded pad reconnects by paging the module (its home
  button): accepted, its key given, and it opens the channels itself (else the module does, after 2 s).
- **The pad's reports:** it sends a short report until its feature report 5 is read, then its full report 0x31 with a
  CRC-32; the module reads that feature report, lights its middle player light, and passes the full report on in the
  USB form of its report 1 (`kvm_classic::pad`: the USB report's body but its last, reserved, byte, which is what one
  link message holds), with that form's report map and the USB IDs (`DeviceState::vid`, `pid`). The engine applies the
  pad's profile to a Bluetooth device as to one on a port (`kvm_core::pads`): the buttons in the standard order, the
  right stick and the triggers moved, the touch pad.

**On hardware:** the PS5 controller works over Classic with the ESP32 module's firmware
([qualified_hardware.md](qualified_hardware.md)). Not yet: the module on the KVM's own board, as no 0.21.0 has run. The
logic is also tested on the PC (`kvm-classic`: HCI events, L2CAP signaling, the pad's reports and
descriptor through the KVM's HID parser; `kvm-core`: a bridge found as a dongle, the pad's reports through the engine).

### 4.14 Screen hop (`kvm-core::hop`)

The KVM moves the pointer itself, across an arrangement of its hosts' screens (the PCs' and the
Bluetooth hosts'), and switches to another host when the pointer is pushed across an edge onto one of its screens
(design.md §4, "Screen hop"). It runs on the RP2354B, in the engine, on the motion of the normalized pointing devices;
the hosts get an absolute pointer (a Bluetooth host set so: relative motion, below).

- **Needs:** an arrangement in the active profile (`profileN-arrangement`); the absolute pointer (`abs-pointer`,
  below); the Mouse port's device running Normalized (an empty port is fine: any normalized pointing device moves the
  pointer); the active host (a PC in report protocol, or a Bluetooth host) with a screen in the arrangement.
  `Status.hop` says which is missing, and the hosts offer the fix. Until 0.1.12 a Bluetooth host with the input
  turned it off (`HopState::Wireless`, never sent since).
- **Arrangements**: the KVM keeps four (`MAX_ARRANGEMENTS`), each a name (`arrangementN-name`, empty:
  "Arrangement n") and 8 screen slots, and each profile uses one of them or none (`profileN-arrangement`). Each is a
  store item of its own (0x0010–0x0013, §4.8, at most 160 bytes: its name and the slots in use): editing one writes
  only it, and switching profiles, which switches the arrangement in use, writes nothing (unless the profile itself is
  remembered). Another arrangement in use starts the pointer over in the middle of the active host's main screen.
- **Absolute pointer:** with `abs-pointer` on, interface 1 carries report IDs: ID 1 is the relative mouse as before
  (the resolution-multiplier feature report with it), ID 2 an absolute pointer, a top-level collection of usage
  Pointer: 16 buttons, X/Y 0–32767, wheel and AC Pan in detents (`normalized::MOUSE_ABS_DESC`). A collection of its
  own and another usage than Mouse, so Linux makes it an input device of its own (an absolute pointer, as a virtual
  machine's tablet), and Windows a second mouse. Changing the setting re-enumerates every PC once; a profile change
  never does, so a profile without hop (gaming) gets the relative mouse at once. In boot protocol everything is
  relative.
- **A separate absolute pointer, for Macs:** `abs-separate` (off by default, 0.1.85, protocol 24) puts the absolute
  pointer on a USB interface of its own (`normalized::POINTER_DESC`, usage Mouse, the same reports as ID 2), and
  interface 1 is the plain mouse, without report IDs. macOS builds one pointing device of an interface and, on each
  relative report, takes the buttons from all its collections (Apple's `IOHIDEventDriver::handleRelativeReport`), so
  the absolute one's "released" undid every click: on the first Mac the cursor moved and nothing clicked (2026-12), and
  with `abs-pointer` off it clicked. With the absolute collection listed first the cursor didn't move either. The PCs
  share one descriptor set, so the setting is for all of them. The interface takes the last IN endpoint of EP7, EP6, EP5
  that Vial (`on`), the XInput gamepad and the microphone leave; mirrors get one less, and Vial in `auto` gives way.
  With none left the pointer stays on interface 1, and `Status.pointer_shared` (bit 7 of `hop`'s byte), the *Screen hop*
  page and the diagnostics say so. Tried on the first Mac (2026-12-30): moving, clicking and dragging work.
- **Arrangement:** 8 screen slots (`arrangementN-screen0`–`7`), each a host's (PC1, PC2, or a Bluetooth host slot:
  its `Host` value, in the slot's host byte): resolution, display scaling (100–400 %), its top-left in that
  host's own display arrangement (`desk`, in its units, below), and its top-left in the arrangement (`at`, logical
  pixels: a screen at 150 % takes two thirds of its pixels each way, so screens of the same physical size line up).
  The pointer lives in the arrangement, in logical pixels with sub-pixel precision. Two flags per screen (in the
  slot's host byte):
  - **Off for hop** (`off`): a screen of a monitor cabled to both PCs, on the PC it doesn't show. It lies where the
    other PC's screen is; the pointer never goes onto it, but it still counts for its PC's desktop (mapping, below).
    Measured on the first board's desk (2026-11-12): PC1 (KDE) had the shared 4K monitor left of its HD monitor, and
    with the HD monitor alone in the arrangement the cursor sat 2.33× too far along, on the 4K monitor's hidden area,
    before every hop.
  - **Fixed** (`fixed`): its `desk` is the PC's own (detected, or typed in); the app doesn't derive it from where the
    screen is dragged. The KVM only stores it.
- **Units** (`hop-units-pc1/-pc2`; `hop-units-host1`–`4`): what a host's `desk` coordinates
  count. `physical` (Windows, X11): a
  screen covers its resolution there. `logical` (Wayland desktops: KDE Plasma, GNOME): it covers its arrangement
  size, its resolution over its scaling, and an absolute pointer is spread in those units.
- **Edges**, axis by axis: past a screen's edge, the next screen in that direction among those spanning the pointer's
  other coordinate (the nearest, however far: a gap is jumped; up to 8 pixels of overlap still count).
  - The same host's: the pointer goes on, by what is left of the motion.
  - Another host's: a wall until pushed `hop-resistance` pixels further (default 100; a pause of 400 ms starts the
    push over, a motion back from the edge too). Never within `hop-corner` pixels of either end of the current
    screen's edge (default 20, so corners stay easy to hit), never while a button is held (a drag stays on its host),
    and only to a host that is ready: a PC connected, awake and in report protocol, a Bluetooth host bonded,
    connected, encrypted and subscribed. Then the host left gets the pointer at its edge, released (a switch like any
    other, `SwitchSource::Edge`), and the other host the pointer at the same place along its screen's edge.
  - Nothing there: a wall.
- **Mapping** (`hop-mapping-pc1/-pc2`; `hop-mapping-host1`–`4`): where a host puts 0–32767. `desktop`:
  across the bounding box of all its screens' `desk` rectangles, those off for hop included (Linux: X11, GNOME, KDE).
  `main-screen`: on its main screen only, the one at `desk` 0,0 (Windows 10 and later map an absolute HID mouse onto the
  primary monitor). Its other screens get relative motion instead: the KVM knows where it last put the cursor (an
  absolute report puts it exactly there) and sends the difference to where the pointer is, in the PC's pixels; back on
  the main screen, the next absolute report puts it exactly in place again. Windows accelerates that relative motion
  itself ("Enhance pointer precision"), and its curve counts its physical pixels, whatever the screen's scaling. So
  with `hop-accel` other than `flat`, once the cursor's place is known, the host gets counts that the same curve
  (`hop-accel`, `hop-speed`, at the mouse's speed now) takes as far as the KVM's took the pointer, in that screen's
  pixels (`hop::Raw`, `Accelerator::counts_for`): the mouse's own counts at 100 %, more at 200 % (two pixels per
  logical one), less than twice as many as the curve is steeper faster; less what the KVM held back at a wall
  (all of it where the host's own desktop ends at that wall too, `desktop_ends`: its cursor stops there by itself and
  meets the edge even where its curve took it less far, a fast motion), and with the fraction of a count kept for the
  next report. Measured on the first board (2026-11-16), a 2880×1800 screen
  at 200 %: until 0.1.24 the KVM's motion went, accelerated by the KVM and then by Windows again, so the cursor ran
  about twice as fast as the pointer and jumped to the main screen's edge when the pointer got there; 0.1.25 sent the
  mouse's counts alone, and the cursor got only half way across before the pointer met the wall. With `flat`
  (Enhance pointer precision off: Windows moves one of its pixels per count) the difference goes, in its pixels. What
  still differs (another slider position, another curve) drifts until the cursor rests (cursor sync, below) or
  returns to the main screen.
  `cursor-screen` (0.1.81, protocol 19): on the display its cursor is on, whichever that is (macOS, whose host
  software detects it, in logical pixels: points). The KVM keeps that display (`Pointer::cursor`, where it last put the
  cursor; not known after a reset: the main screen, where macOS starts it; the host software's `PointerAt` corrects
  it). On it, an absolute report scaled to that display alone. Onto another (`Pointer::place_on_display`): an
  absolute report onto the edge of the display the cursor is on, where the other one is right beyond it (`hop::seam`,
  0.1.91: the point of the stretch they share nearest to the pointer, 8 points from its ends; before, the point
  nearest to the pointer, which was a corner where the arrangement differs from the Mac's own); a relative push of
  `hop::DISPLAY_PUSH` (50 counts, before macOS's acceleration) straight across that edge; and a second one of
  `hop::DISPLAY_PUSH_AGAIN` (20, 0.1.91), as macOS may swallow the first (DeskHop pushes five times: "once doesn't
  seem reliable enough"). Then no motion for
  `hop::CROSS_MS` (20 ms, on the engine's timer, which the firmware's ticker is woken for; over Bluetooth the module
  besides holds the next report after each push until the controller has delivered it, `BtMsg::Settle`, at most 0.5 s), and an absolute report onto the display beyond it, where
  the pointer is by then (`Pointer::settle`, on the engine's timer), or the next push where another display is still on
  the way. Until 0.1.89 that report went right after the push: macOS still had the cursor on the display left, and the
  position landed at the far side of that one, as if the pointer wrapped around (first Mac, over Bluetooth,
  2026-12-30: a handful of crossings recorded: wrong where no push
  showed before the position, right where they came 9 and 21 ms apart). In 0.1.90 it still
  did: an ESP32 module that waited for room (`MOTION_WAIT`) took the newest motion then, ahead of reports queued
  meanwhile, so the Mac got the push before the edge (recorded: the push from where the cursor was, then the edge's
  position on the display beyond it, its far corner), or no push showed and the pointer stayed on the display left
  until the next crossing. Since 0.1.91 queued reports go first, on the KVM's side of the link too
  (`bt::next_motion`). Meanwhile the wheel goes on;
  a button waits with the position on a PC, and goes at once on a Bluetooth host's mouse report. The buttons stay on the absolute pointer and the
  push carries none, so a drag goes across and is let go there. A Mac paired over Bluetooth the same, but
  its buttons are on its mouse report, and while one is held it gets relative motion only (0.1.88, `bt_mac_drags`):
  macOS would read a position as "no button", which may end the drag. The Mac's cursor drifts from the pointer
  meanwhile, by what its acceleration differs. Until 0.1.91 the first position after the button took that back: the
  pointer jumped, with the window where macOS hadn't let go of it yet (2026-12-30; not over USB, whose absolute pointer
  has the buttons). Since 0.1.92 a drag of more than 16 counts (`DRIFT_COUNTS`) is followed by relative motion until the
  app says where the cursor came to rest (`PointerAt`), and positions go on from there, without a jump; without the app
  (nothing asked for 10 s, `TELLS_MS`) the first motion after 0.4 s of rest is a position, which still jumps by the
  drift, but the window is long let go. A Mac that took the second HID service's pointer (0.1.95, §4.13) has the buttons
  on that (`bt_own_pointer`), each there or on the mouse and never on both, and drags by positions as over USB, the push
  across changing no button; the motion coalescing on the way to the module (`link::bt::Motion`) keeps
  them in order, as a report of the other kind sends the waiting one first. A trackpad or mouse on the Mac that takes the cursor to
  another display misleads the KVM until the next crossing, unless the host software runs (`PointerAt`, over Bluetooth
  too since 0.1.91); with its
  placement on (below) the cursor goes exactly where the pointer is anyway. Apple documents none of this, and its open
  HID code stops short of the display: `IOHIDEventService::dispatchAbsolutePointerEvent` only scales the report to
  0–1, and the display is WindowServer's choice. The display-under-the-cursor rule is what tools that map a USB
  touchscreen onto its own display report and work around (mac-touchscreen-mapper, tested on macOS 26, also finds that
  making the panel the main display changes nothing; touch-bridge, macOS 11.7 and 15.7; touchscreen-display-mapper,
  macOS 27; one, macTouchScreen, says the main display). Measured on the first Mac over Bluetooth (2026-12-30): the display its cursor is on, as macOS
  knows it a few milliseconds late. Each host has its own mapping: a Mac, a
  Windows PC, a Linux PC and a Bluetooth host each get theirs in one arrangement.
  - Tried and dropped (0.1.26, first board, 2026-11-16): an external pen instead (page Digitizer, usage Digitizer),
    which Windows maps onto its whole virtual desktop where it puts an absolute mouse on its main screen only. It
    hovered on every screen exactly once the host's `desk` places were Windows' own, but no click came through: not
    with the pen in range (Windows takes no mouse button then), nor with the pen taken out of range just before the
    mouse pressed. Its own tip and barrel would click only as a pen does (a hold turns into a right-click, a drag
    starts after a threshold, no middle or side buttons). Every screen absolute as a mouse needs a filter driver that
    sets `MOUSE_VIRTUAL_DESKTOP` (Windows' HID mouse driver never does), and that needs Microsoft's signature.
- **Two pointers, one button:** to a PC the relative and the absolute pointer are two devices, and Linux keeps a
  button down on the device it was pressed on. A button stays on the pointer it was pressed on and is released there
  (`PcOutput::held`); switching away releases both, the absolute one where it is.
  - With `main-screen` the buttons go on the relative pointer, and the absolute one only places the cursor (a
    Bluetooth host likewise, with any mapping: its pointer has no buttons, §4.13). An absolute report always
    carries a position, and that pointer's reaches the main screen only: until 0.1.23 a window dragged from the main
    screen onto another was let go by the absolute pointer at its last position, and Windows dropped it back on the
    main screen (first board, 2026-11-16). Windows keeps one button state for all its mice, so a press on one and the
    motion on the other drag as one.
- **Acceleration** (`hop-accel`, `hop-speed` −10–10): an absolute pointer isn't accelerated by the PC, so the KVM is.
  The speed is measured as libinput measures it: back over the last 16 reports within 300 ms while the direction
  stays within neighbouring octants and the speed within 1 count/ms of the latest; the first report after a pause
  counts as slow.
  - `flat`: Windows' speed slider alone (position 10 + speed, ×1/32–×3.5).
  - `precision` (default): Windows' "Enhance pointer precision" curve (SmoothMouseXCurve/YCurve: 0, 0.43, 1.25, 3.86,
    40 → 0, 1.07, 4.14, 18.98, 443.75 inches per second, interpolated), with 400 counts and 96 pixels to the inch,
    times the slider: about 0.6 pixels per count when slow, 1 at moderate speed, 2.5 and more when fast.
  - `adaptive`: libinput's adaptive profile at 1000 counts per inch (its default): 10 v + 0.3 below 0.07 counts/ms,
    1:1 up to the threshold (0.4 − 0.25 s, at least 0.2), then a rise of 1.1 + 0.75 s to the cap 2 + 1.5 s, with s
    = speed / 10, averaged between the last speed and this one (Simpson's rule) as libinput does.
  - Mouse keys of the keymap accelerate themselves and go through unaccelerated.
- **Cursor sync** (`PointerAt`): a PC's or a Bluetooth host's (0.1.91) software may say where its own cursor is (its
  pixels).
  Taken over once the KVM hasn't moved the pointer for 150 ms: a touchpad or a program moved it, or Windows'
  acceleration on a screen reached relatively. `opendyn-kvm` sends it on Windows and macOS each time the cursor has
  rested for 250 ms while hop is on in the active profile; on Linux the position isn't available to programs on
  Wayland (and isn't needed: the whole desktop is absolute).
- **Placed by the PC** (`PlaceCursor`; optional): a PC's host software may put its cursor where the KVM's
  pointer is itself, on the screens it names (`Placement`): Windows those its mapping reaches only with relative
  motion (`others`: all but its main screen, which keeps the absolute pointer), macOS all of them (`all`: exact whatever
  macOS's acceleration does with the push across, `cursor-screen` above). It holds a lease of `PLACE_LEASE_MS` (1 s) and
  asks again every 300 ms while it may; meanwhile the KVM sends it the place on those screens, in its own pixels
  (`Event::PlaceCursor`, to that PC only, at most one a millisecond and then the latest: the control interface takes
  one report a millisecond, a mouse may send eight; `Engine::place_cursor`), and nothing on the pointer interfaces
  but a change of the buttons, the wheel or pan on the relative pointer (`PcOutput::pointer`). Without a lease (no
  host software, a work PC that may not run it, the system refusing) the PC's mapping
  alone applies, as above, and the hop works as before; a lease that runs out (the program crashed, the PC went to
  sleep) costs at most a second without the pointer on those screens, and the KVM then goes on relatively from where
  the cursor was put. A bus reset ends it. `opendyn-kvm` places on a thread of its own with a handle of its own on
  the control interface (`odkvmctl::placer`: the worker's snapshot once a second would hold placements up), on unless
  turned off on the Screen hop page (a setting of this computer), never with the simulator:
  - Windows: `SetCursorPos`, in physical pixels (the thread per-monitor DPI aware), while the input desktop is
    "Default": the sign-in, the lock screen and an administrator prompt ("Winlogon") get no lease. A placement
    refused (an administrator's window in front, which a program of the user may not reach) gives the lease back at
    once, and it is asked for again 2 s later.
  - macOS: a mouse-moved event (dragged, with the button that is down, so that a drag follows) at the place, with the
    modifiers held and the motion since the last, posted to the HID event tap from an event source that holds back no
    local events (by default macOS suppresses the real keyboard and mouse for 0.25 s after a synthetic event, and
    during a synthetic drag, which would swallow the KVM's own keys and buttons). macOS allows it once the app is
    under System Settings, Privacy & Security, Accessibility; until then the page says so, with *Allow…* for the
    system's prompt.
  - Not yet tried on a board or a Mac (2026-11-17): unit tests of the engine, the hop and the placer's protocol.
- **Switching otherwise** (hotkey, key, software, auto-select): the pointer is found where it was left on that PC, or
  in the middle of its main screen.
- **Bluetooth hosts** take the module's absolute pointer (report 4, §4.13), or with `hostN-pointer
  relative` the relative mouse only (`BtPointer`; for systems that take no absolute pointer, some tablets and phones).
  A relative host's cursor isn't known when the pointer comes onto it (a hop, or any switch to it): the KVM first
  pushes it into the top-left corner of the host's desktop (`hop::PARK`, 30 000 counts each way, further than any
  desktop before the host's own acceleration), then moves it to the pointer by the difference, and goes on with
  differences: with `hop-accel` other than `flat`, counts for the host's own curve (as for Windows' screens reached
  relatively, above; its units decide its pixels per logical one), else the difference in its pixels. Wherever the KVM holds the pointer at an edge (a wall, a push toward another host
  short of its resistance, a corner, a held button), the push goes on to the host as well, so its cursor meets that
  edge too: where the host's acceleration differs from the KVM's, the cursor drifts from the pointer only until the
  next edge. Leaving
  a Bluetooth host releases its buttons on its mouse and on its absolute pointer. A computer that controls the KVM over Bluetooth
  (§8.1) detects its screens as a PC does (*Detect*, `odkvmctl screens detect`: `Status.asking` names its slot), but
  gets no cursor sync or placement (`NotActive` over the module). Tablets and phones have no host software: their
  screens are added by hand (`hostN 2388x1668 200% at …`).
- Costs (measured 2026-11-13): the pointer with its speed tracker is 504 bytes of the engine (a place and a cursor for
  each host), and the config in RAM 824 bytes, 632 of them the four arrangements. In flash each arrangement's item is
  at most 160 bytes (`config::ARRANGEMENT_ITEM_MAX`), the config item at most 344 of `config::ITEM_MAX` 576. The
  arithmetic is single-precision float (the RP2354B's FPU); no `libm`.

### 4.15 One code base for several boards; the ESP32-S31 port (`firmware/common`, `firmware/esp32s31`)

| Hardware | Main chip | Image | How the firmware knows it |
|---|---|---|---|
| 0.12.0 | RP2354B | `kvm-rp2354.bin` | no straps for the middle ports |
| 0.21.0 | RP2354B | `kvm-rp2354.bin` | GPIO0 pulled down, the I2C bus pulled up |
| 1.0.0 (to come) | RP2354B | `kvm-rp2354.bin` | the same, and a 10 kΩ pull-up on `DBG_TX` (GPIO36), which the board must get |
| 2.x (experimental) | ESP32-S31 | `kvm-esp32s31.bin` | its own image |

The ESP32-S31 port is an experiment: one chip that does the work of the RP2354B and of the Bluetooth module, with the
same AT32F405s. **It builds, but has never run on a chip.** Releases don't include it; `cargo xtask dist` builds it
from source.

**What is where:**
- **`firmware/common/src/`**: everything that isn't about the chip: the port manager, the links and the AT32F405s'
  programming, the update writer, storage, power, user interface, self-test, sound output, start-up. Each image
  includes these files as its own modules (`#[path]`), so they use the chip's drivers without a layer of traits in
  between.
- **`src/chip/`** in each image: what they use of the chip: GPIO, SPI and I2C, ADC, LEDs, flash, the update slots,
  resets.
- **`src/main.rs`** in each image: the pins. `usbh.rs`: the USB host driver. `module.rs`: the way to the Bluetooth
  firmware (RP2354B: a UART, and the module's programming; ESP32-S31: two queues).
- **Bluetooth**: `ble.rs`, `bonds.rs` and `devices.rs` of `firmware/esp32c3` are used by all three Bluetooth
  firmwares: the ESP32-C3's, the ESP32's and the ESP32-S31's (`firmware/esp32s31/bt`). The Classic host (`classic.rs`,
  `split.rs` of `firmware/esp32`) is the ESP32's and the ESP32-S31's.

**The ESP32-S31's two main cores** (its third, low-power core isn't used):

| Core | Priority | Work | Otherwise on |
|---|---|---|---|
| 0 | thread | the engine, USB host, update, storage, power, user interface | RP2354B core 0 |
| 0 | interrupt 2 | the sound output | RP2354B core 0, interrupt executor |
| 1 | interrupt 3 | both AT32F405 links | RP2354B core 1 |
| 1 | thread | Bluetooth | the module |

**What is different on the ESP32-S31:**
- **Hub-0 runs at full speed** (`HCFG.FSLSS`), as on the RP2354B: the driver has no split transactions, which full- and
  low-speed devices need behind a high-speed hub.
- **USB channels:** the controller has 16, each good for any transfer (the RP2354B: 15 polled slots, and one more that
  control transfers and sound share). They go to whoever needs one (`kvm_core::channels`): one is always left for
  control transfers, a second one runs only on a spare channel, and a sound card takes one to three (sound, its clock,
  its microphone) while it is the sound output. So 15 interrupt endpoints work at once, as on the RP2354B, Hub-0's own
  among them, and 12 to 14 with a sound card. One more is refused and logged. A sound card that finds too few goes
  without its microphone, or waits (`SoundState::NoRoom`: the app says so) and starts once another device is unplugged.
- **Bluetooth Classic** (feature `classic` of `firmware/esp32s31/bt`): the ESP32 module's Classic host, for the same
  gamepads (§4.13), on esp-radio's own dual mode (its feature `bredr`; the ESP32's firmware has a patched esp-radio for
  it). Four Classic links, one per device slot. It added about 360 KB to the image.
- **Bluetooth sound** (feature `bt-audio`, only here): `firmware/esp32/src/sound.rs` is a part
  of the Classic host. A headset gets the mix and a phone or computer plays into it (A2DP with SBC); `calls.rs`
  adds the headset's microphone (Hands-Free Profile, mSBC over a voice link).
  - **Shared parts:** the protocols are `kvm-classic`'s (`avdtp`, `sdp`, `rfcomm`, `hfp`), the codecs `kvm-audio`'s
    (feature `bluetooth`: `sbc`, `voice`), all tested on a PC. `kvm_audio::wireless::Wireless` is all that Bluetooth and
    the mix (`firmware/common/src/audio.rs`) share: three rings, and who is there and wants what.
  - **Data:** a phone's packets are up to 1,021 bytes, more than bt-hci's buffer, so `split.rs` takes Classic's data out
    below it (`Tap`). Voice packets end there too: each one that comes is answered with one.
  - **The microphone** is asked for only while a PC that hears it records (`LinkMsg::Volume`, §6), as it stops the
    music: suspend the stream, agree on the codec, open the voice link; back 2 s after the recording ends.
  - **Driver:** `firmware/esp32s31/esp-radio` is esp-radio 1.0.0-rc.0 with one voice link (its changes marked
    "OpenDynKVM:"); upstream has none on this chip.
- **LE Audio** (feature `le-audio`, a prototype, only here): the mix to a headset or a pair of
  earbuds, and their microphone.
  - **Shared parts:** `kvm-leaudio` has the profiles as a state machine without radio or time, tested on a PC against
    simulated devices; `kvm_audio::le` the codec (`crates/lc3`). `firmware/esp32c3/src/leaudio.rs` does what the state
    machine asks for, and `devices.rs` finds and pairs the devices like any other.
  - **Extended advertising, scanning and connecting** replace the legacy commands everywhere with this feature: such
    devices only advertise that way, and a controller refuses a mix of the two. The Bluetooth module's firmwares keep
    the legacy ones.
  - **Data:** the streams' packets and events are taken out below the LE stack (`split.rs`), as Classic's are.
  - **A host's sound**: `hostsound.rs` adds the services of an LE Audio device to `ble.rs`'s GATT server
    and hands what a host writes there to `kvm_leaudio::server`, one state machine a host slot. The bond keeps whether
    the host uses them (bit 6 of its notification settings). `kvm_audio::wireless` decides who has the mix's one
    wireless input, LE Audio or Classic: the newest.
  - **Driver:** the same copy of esp-radio, its feature `iso`: up to two streams to a headset and two of a host, with ESP-IDF's own flow control (it
    asks for free buffers; the controller reports no completed packets).
  - The image is 2269 KB with everything, of a slot's 4,096.
- **Memory:** the engine (§4.1), the USB host's probe buffers, the sound's rings, the LE stack's tables and Bluetooth's
  codecs are in the 8 MB PSRAM; stacks, the other buffers and a 128 KB heap for Bluetooth (LC3 takes 16 KB of it) are in
  the chip's own RAM. An interrupt runs on the stack of what it interrupts, so core 1's
  stacks (Bluetooth's 40 KB, the controller's task's 12 KB) hold the links' too. By the compiler's frame sizes
  (`-Zemit-stack-sizes`, direct calls only) the deepest path takes 33 KB of core 0's 55 KB, a device plugged in, and
  32 KB on core 1, making the GATT server. The log says what the heap holds 10 s after the start.
- **Flash** (16 MB, `kvm_proto::s31image::layout`, `partitions.csv`): bootloader at 0x2000, partition table at 0x8000,
  OTA data at 0x9000, two slots of 4 MB, the settings (the same store, §4.8), the Bluetooth bonds in the last 16 KB. A
  write or an erase stops both cores: about 45 ms for a sector, in which the links and Bluetooth wait.
- **Update:** the same steps as in §4.9 with the key press, then ESP-IDF's OTA data in place of the boot ROM's *try
  before you buy*. The new image marks itself as on trial and starts a 17 s watchdog. If it isn't kept by then, its
  next start marks it as failed and the old one comes back. An image that dies before it gets there isn't caught.
- **No module image:** Bluetooth is part of the KVM's image. A Bluetooth stall or *erase all bonds* restarts the whole
  KVM, not only a module.
- **Recovery** is over the chip's USB Serial/JTAG port with `espflash`, not a drive to copy a file onto.

**Not there:** an ESP32-C3 or ESP32 board on a front port isn't taken as a Bluetooth module; the KVM has its own.

## 5. AT32F405 firmware

### 5.1 Clocks and pins

- HEXT 12 MHz → PLL (12 MHz ÷ 1 × 48 = 576 MHz VCO, ÷ 4) → **144 MHz** system clock, switched with auto
  step-by-step; APB2 at 144 MHz (SPI1), APB1 at 72 MHz; 4 flash wait states (RM v2.02 §5.8); ADC clock HCLK ÷ 6 =
  24 MHz.
- **Without the crystal** (HEXT not stable within 100 ms, counted at the 8 MHz reset clock): the PLL takes HICK / 6 =
  8 MHz instead (`PLLRCS` = 0, `HICKDIV` left at its reset value; RM §4.1.1) × 72 ÷ 4 = the same 144 MHz, factory
  calibrated to 1 %. SPI link, timers and status work as usual; neither USB core is started (the HS PHY and the FS
  host need the crystal), their commands are drained, and `Hello` carries `NO_CRYSTAL` (§4.9).
- **Why 144 MHz:** about 35 mA instead of 57 mA per chip (DS v2.03 Table 21; analysis.md finding 6), with plenty of
  headroom for HS. The LDO stays at its 1.2 V default, which allows up to 192 MHz.
- The OTGHS PHY takes its 12 MHz straight from HEXT (`CRM_OTGHS.USBHS_PHY12_SEL = 0`, the reset value). Power-up order:
  OTGHS clock on → `GCCFG = PWRDOWN | VBUSIG` → wait 1 ms (RM §21.3.2) → core soft reset → device mode. `GCCFG` is
  written directly: its bits differ from ST's (ST bit 21 = VBUS detection enable, Artery bit 21 = VBUSIG), so the
  Synopsys driver's `config_v*` helpers are not used.
- **OTGFS1** (the middle rear port, boards from 0.21.0) takes its 48 MHz from the PLL's second output: PLLU = VCO
  576 MHz ÷ 12 (`PLL_FU` = 0b010, `PLLU_EN`, `PLLU_USB48_SEL` = 0). A full-speed host needs ±500 ppm, which only the
  crystal gives. `otg.rs` holds the bring-up of both controllers and is shared with the switch boxes' firmware; the
  host driver writes `GCCFG` itself by the core ID (`0x1000`, the "v1" layout, whose PWRDWN and NOVBUSSENS are
  Artery's bits 16 and 21).
- `embassy-time` runs on a SysTick driver at 1 kHz; nothing here needs finer timing.

| LQFP-48 pin | Port | Net | Use |
|---|---|---|---|
| 14–17 | PA4–PA7 | `ATn_CS/SCK/MISO/MOSI` | SPI1 slave (hardware NSS). PA4's mux stays on SPI1, never OTGHS_SOF |
| 22 | PB12 | `ATn_IRQ` | output, high = "I have frames to send" |
| 19 | PB1 | `HUBn_RST` | open drain; pulses the PC hub's reset for recovery, and holds it in reset after 1 s without the PC's 5 V (§4.12). Shared with an RP2354B GPIO (6 / 35), which holds the hub in reset while it flashes this chip |
| 10 | PA0 | `VDET_PCn` | ADC, VBUS / 2 |
| 11 / 18 | PA1 / PB0 | `CC1/CC2_PCn` | ADC, advertised current (thresholds as §4.7) |
| 2 | PC13 | `ATn_ROLE` | strap: low = PC1, high = PC2 |
| 26 / 27 / 25 | — | OTGHS1 D−/D+/R | USB HS to the PC's hub |
| 32 / 33 | PA11 / PA12 | OTGFS1 D−/D+ | the middle rear port (PC3 on #1, PC4 on #2; 0.21.0), MUX10 |
| 41 | PB5 | `SINK_OFF_PCn` | the middle port's sink gate: high keeps the KVM from taking power from that port; low, or floating in reset and in the ROM, has no effect |

### 5.2 USB device core (`crates/kvm-usbdev`)

- There are two cores, one per controller, serving the same descriptor set: OTGHS1 behind the PC hub, and OTGFS1 on
  the middle rear port while that is a device (§5.5). Each core's messages on the link carry its device (`Dev`).
- At boot each core allocates **EP1–EP7 IN and EP1–EP7 OUT** once, as interrupt endpoints with a 64-byte max packet
  size. **EP3 OUT** (196 bytes) and **EP5 IN** (98 bytes) have room for sound, and turn isochronous when the PC selects the
  sound card's or the microphone's stream (`Host::isochronous`); with those off, mirrors use them. Both controllers have
  exactly 7 + 7 plus EP0, and every other endpoint a PC can see on this device is an interrupt endpoint (HID and XInput). A new descriptor set therefore never re-creates the driver: the core soft-disconnects
  (`DCTL.SDIS` for 50 ms, through the firmware's `Host::soft_connect`; the driver's own `Bus::enable/disable` are no-ops),
  swaps the set and reconnects. FIFO use is 328 words of 1024 on OTGHS1, and
  319 of 320 on OTGFS1, whose receive FIFO is 9 words smaller for it: 182, where the manual asks for 130
  (RM v2.02 §21.5.2.1).
- Until the first descriptor set arrives, the core never polls the bus, so the controller stays uninitialised and off
  the PC's hub.
- **Serves the descriptor set verbatim:** device, configuration, string, BOS, HID report and Microsoft OS descriptors. It
  generates the device qualifier and the other-speed configuration itself, and patches `bInterval` / `wMaxPacketSize`
  when the hub link came up at full speed.
- **Handled locally** on interfaces flagged `LOCAL_HID`: `SET/GET_IDLE`, `SET/GET_PROTOCOL` (changes are reported to the
  RP2354B), `SET_REPORT` (acknowledged, cached for `GET_REPORT`, reported to the RP2354B), `GET_REPORT` (the cached value,
  or an idle report — nothing pressed — with its report ID).
- **Forwarded** to the RP2354B on interfaces flagged `FORWARD`: every class and vendor request. The data or status stage
  is NAKed until the reply arrives (timeout 500 ms → STALL). The RP2354B forwards it to the real device if this PC is
  active, or answers from its cache if not (design.md §4).
- Standard requests, remote wakeup and endpoint halt are handled locally.
- **The sound card** (interface flag `AUDIO`): alternate setting 1 of its stream switches EP3 OUT on; mute and volume
  (−60 to 0 dB) are answered here and reported to the RP2354B. The `sound` task hands each packet on at once. An
  isochronous endpoint takes packets only in odd or only in even (micro)frames. At full speed the task sets it for the next
  frame after each packet; at high speed the packets come 8 microframes apart, so it keeps the setting that works, and
  tries the other while no packet comes. **Unverified on hardware.**
- **The microphone**: alternate setting 1 of its stream switches EP5 IN on. The link's interrupt handler puts the samples
  into a buffer, and the `microphone` task sends 47, 48 or 49 of them every millisecond, or silence. A packet is meant
  for the next (micro)frame; at the end of each one the PC didn't ask in, the interrupt "incomplete isochronous IN" moves
  it on to the one after (`iso_in_incomplete`), as at high speed the PC asks in one of eight. The driver would move it at
  every other interrupt too, so the handlers clear the flag it goes by (`no_end_of_frame`). When the stream is switched
  off, or a packet stays for 10 ms, the endpoint is stopped and its FIFO emptied the way the manual asks for
  (`iso_in_abort`), which the driver doesn't do. Verified at high speed (PC1, Linux, 2026-12-30), not at full speed.

### 5.3 SPI slave link

- SPI1 slave (PA4–PA7, MUX5), mode 0, 8-bit, hardware NSS on PA4. DMA1 channels 1 (RX, DMAMUX request 10) and 2
  (TX, request 11), armed for exactly one 72-byte frame.
- An EXINT on PA4's rising edge (NSS released) ends the frame: the ISR checks the CRC, runs the receive half of the ARQ,
  queues the message, builds the next outgoing frame and re-arms both DMA channels. This takes about 4 µs; the RP2354B
  keeps 40 µs between frames.
- **Flow control:** when the inbox is full, a received frame is handled as lost, so the ARQ doesn't acknowledge it and
  the sender repeats it later. The RP2354B side does the same.
- `IRQ` is high whenever the ARQ has something to send.

### 5.4 Status

`Status` (OTGHS1 and the chip) and `PortStatus` (the middle port, §5.5) every 100 ms and on change. `Status`: USB
state (detached / default / addressed / configured / suspended), link speed, VBUS, CC1, CC2, frame number, error
counters, whether the PC allowed remote wakeup, and for the diagnostics (§8.4) the chip's VDDA (the board's 3.3 V,
against its 1.20 V reference VINTRV on ADC1_IN17) and die temperature (ADC1_IN16). Every field is required: the link
protocol is strict, and both chips are flashed together (§4.9).

### 5.5 The middle rear port (`port.rs`)

OTGFS1 is a device, a host or off, as the RP2354B's `PortMode` says; it decides from the port's CC state
(scratch/4USB.md §3.3). Every change of role resets the controller (`CRM_AHBRST2`), and the device core parks first
(endpoints off, pull-up off, `PowerRemoved` to its core):

| `PortMode` | OTGFS1 |
|---|---|
| `Off` | in reset: D+ / D− released |
| `Device` | the FS device with the descriptor set, for a PC |
| `Host` | a USB host for a LINK box: `kvm-usbhost` enumerates it, and its 64-byte reports go to the RP2354B and back as `BoxReport`s, untouched (link-protocol.md §1) |
| `Discover` | a device for 300 ms; a bus reset within that is a PC (`PortEvent::Pc`, stays a device). Otherwise one host probe of 300 ms: a box (`LinkBox`, stays a host), another device (`Foreign`, stays a host), or nothing (`Nothing`, back to a device) |

`PortMode` also sets the sink gate (PB5); one that repeats the current mode only does that, so a PC on the port
stays connected. The host role reports `LinkBox`, `Foreign` and `Gone` as devices come and
go. The host driver is `embassy-usb-synopsys-otg`'s (feature `host`), whose transfer buffers are static here: a
transfer cut short leaves the driver pointing at them until the next controller reset.

## 6. Link protocol (RP2354B ↔ AT32F405)

### 6.1 Frame

Fixed **72 bytes**, both directions on every transaction (SPI is full-duplex):

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `magic` = 0xA5 |
| 1 | 1 | `flags`: bit 0 `DATA` (carries a message with `seq`), bit 1 `SYN` (sender restarted), bit 2 `MORE` (sender has more queued) |
| 2 | 1 | `seq`: sequence number of this message; in a frame without `DATA`, the sender's next sequence number |
| 3 | 1 | `ack`: next sequence number the sender expects from its peer |
| 4 | 1 | `len`: message length, 0–65 |
| 5 | 65 | message, zero-padded |
| 70 | 2 | CRC-16/CCITT-FALSE of bytes 0–69, little-endian |

A 65-byte message holds a type byte plus a full 64-byte HID report.

### 6.2 Reliability: go-back-N, window 4

Errors on 2 cm of board trace should be rare, but a lost key-up means a stuck key, so every message is delivered
exactly once and in order.
- The receiver accepts a `DATA` frame only if `seq == expected`; anything else is dropped. Every frame (data or idle)
  carries `ack = expected`.
- A frame sent in transaction *t* is acknowledged by the peer's frame in transaction *t + 1*, because each side builds
  its next frame between transactions. If that ack does not cover it, the sender goes back to the oldest unacknowledged
  message.
- **Restart:** a side that boots sends `SYN` until its first message is acknowledged. A receiver seeing `SYN` (after
  frames without it) re-synchronises `expected` to the frame's `seq`. Messages in flight across a restart are lost; both
  sides re-send `Hello`.
- **Hello:** the AT32F405 says `Hello` when it starts and in answer to the RP2354B's; the RP2354B says it whenever its
  link starts (boot, after programming) and never answers. With both answering, the two `Hello`s bounced back and
  forth for good, each one triggering another descriptor-set upload, and every upload dropped the PC's connection for
  50 ms: the AT32F405 never stayed on the bus long enough for its hub to see it (first board, 2026-11-11). A
  descriptor set identical to the committed one is therefore also ignored, not re-enumerated.
- **Priorities:** reports are dequeued before control traffic, so a descriptor-set upload never delays the mouse.

The RP2354B starts a transaction when it has something queued or unacknowledged, when `IRQ` is high, or every 5 ms
otherwise (keepalive, status). Implemented in `kvm-proto::link::Arq`, which both firmwares use, with corruption and
restart tests.

### 6.3 Messages

The first byte is the type.

| Type | Direction | Message | Body |
|---|---|---|---|
Protocol version 4 (`kvm_proto::link::PROTOCOL_VERSION`): every message about a USB device names it, `Dev` 0 =
OTGHS1, 1 = OTGFS1 (§5.2). Reports keep the device in the type byte, so that a 64-byte report still fits.

**Sound** (DAC Share) is not numbered, acknowledged or sent again: a lost piece is a click, a late one would hold up the
reports behind it. It takes the frames nothing else needs, and at least every third, so a report waits for one piece at
most. One PC's sound is 3 frames per ms, about 12 % of a link *(calculated)*.

| Type | Direction | Message | Body |
|---|---|---|---|
| 0x01 | both | `Hello` | protocol version, firmware version (u32), role (AT32F405 → RP2354B), flags (bit 0 `NO_CRYSTAL`) |
| 0x11–0x17 / 0x19–0x1F | RP → AT | `Report` | report for IN endpoint 1–7 of OTGHS1 (type − 0x10) / OTGFS1 (type − 0x18) |
| 0x11–0x17 / 0x19–0x1F | AT → RP | `Report` | data received on OUT endpoint 1–7, the same way |
| 0x20 / 0x21 / 0x22 | RP → AT | `DescBegin` / `DescData` / `DescCommit` | total length + CRC-32 / offset + up to 62 bytes / —; both devices serve the set |
| 0x30 | AT → RP | `CtrlRequest` | dev, tag, setup packet, OUT data stage (fragmented) |
| 0x31 | RP → AT | `CtrlReply` | dev, tag, status (ok / stall), IN data stage (fragmented) |
| 0x32 | AT → RP | `SetReport` | dev, interface, report type, report ID, data (on `LOCAL_HID` interfaces) |
| 0x33 | AT → RP | `ProtocolChanged` | dev, interface, 0 = boot / 1 = report |
| 0x34 / 0x35 | both | `Audio` of OTGHS1 / OTGFS1 | AT → RP the PC's sound: up to 16 frames of 48 kHz, 16-bit stereo; RP → AT the microphone: 32 samples, mono; in a frame with flag `AUDIO` (bit 5) and without `DATA` |
| 0x36 | AT → RP | `Volume` | dev, muted, the PC's volume in 1/256 dB (i16), whether the PC records from the microphone |
| 0x40 | RP → AT | `Command` | dev, then attach, detach, remote wakeup, hub-reset pulse, request status (the last two ignore dev) |
| 0x41 | RP → AT | `PortMode` | the middle port's mode (§5.5), sink gate held |
| 0x50 | AT → RP | `Status` | §5.4 |
| 0x51 | AT → RP | `PortStatus` | mode, role, sink gate, OTGFS1's USB state, bus resets, frame, descriptor CRC, wake flag, what is attached to the host |
| 0x52 | AT → RP | `PortEvent` | `Pc`, `LinkBox`, `Foreign`, `Nothing`, `Gone` (§5.5) |
| 0x60 | both | `BoxReport` | one 64-byte report of the LINK box on the middle port (link-protocol.md §2) |

## 7. Descriptor sets: what each PC sees

### 7.1 Interfaces and endpoints

| Interface | Kind | Endpoint | Present |
|---|---|---|---|
| 0 | Boot keyboard (6KRO, boot subclass) | EP1 IN, 8 bytes | unless left out for mirrors (below) |
| 1 | Mouse (boot subclass): 16 buttons, 16-bit X/Y, wheel + pan with resolution multiplier; with `abs-pointer` and without `abs-separate`, report ID 1 and an absolute pointer as ID 2 (§4.14) | EP2 IN | unless left out |
| 2 | NKRO keyboard (ID 1), consumer control (ID 2), system control (ID 3); with `gamepad hid` the virtual gamepad (ID 4: 32 buttons, a hat, 8 axes; §4.11) | EP3 IN | unless left out |
| 3 | KVM control (vendor page 0xFF4B, 64-byte in/out) | EP4 IN + EP4 OUT | always |
| 4 | Vial (raw HID, page 0xFF60, 32-byte reports; requests as SET_REPORT) | EP7 IN | `vial` on, or auto while an IN endpoint is spare (§4.11) |
| 4/5… | The virtual gamepad as an XInput controller (class 0xFF/0x5D/0x01, compatible ID `XUSB10`, §4.11) | EP6 IN + EP6 OUT | `gamepad xinput` |
| 4/5… | The absolute pointer (§4.14) | EP7, EP6 or EP5 IN, 11 bytes: the first of them free | `abs-pointer` and `abs-separate` on, unless 0–2 are left out |
| 4/5… | Mirrored interfaces of the front-port devices | EP5–EP7 IN (less Vial's EP7, XInput's EP6, the microphone's EP5 and the absolute pointer's), then EP1–EP3 IN while 0–2 are left out; EP5–EP7 (less XInput's EP6), then EP1–EP3 OUT (less the sound card's EP3) | Mirrored / identity |
| next two | Sound card: USB Audio Class 1, 48 kHz, 16-bit stereo output with volume and mute | EP3 OUT, 196 bytes every ms | `sound-card` on |
| last two | Microphone: USB Audio Class 1, 48 kHz, 16-bit mono, asynchronous | EP5 IN, up to 98 bytes every ms | `mic-route` not `off` |

- Keys go out through **either** interface 0 or interface 2, never both: interface 0 when the PC has selected the boot
  protocol (BIOS), interface 2 otherwise. The OS merges both into one keyboard, so nothing doubles.
- PC-side polling: `bInterval` 1 (125 µs) or 4 (1 ms), from the config.
- **Room for mirrors** (`kvm-core::policy`): interfaces 0–2 are left out, and the mirrors also get EP1–EP3 IN, while
  the Keyboard and Mouse ports are both mirrored, no port runs Normalized, and the mirrors need more IN endpoints than
  EP5–EP7 (less Vial's) have (`wide`). The control interface keeps EP4 and comes first, unless identity puts the
  cloned interfaces before it. All ports are decided together (`decide_all`): ports already mirrored are served
  first and keep their endpoints; a port that doesn't fit runs Normalized if its inputs allow, otherwise
  Passthrough. Every attach, unplug and mode or Vial change decides them again, so freed endpoints go to a port that
  was left out.
- **Identity:** the cloned interfaces keep their original numbers and come first; the KVM interfaces follow. The device
  descriptor takes the source's VID/PID, `bcdDevice` and strings.
- **XInput mirror:** the vendor interface (class 0xFF/0x5D/0x01) with its class-specific descriptor, plus the
  Microsoft OS 1.0 compatible-ID descriptor `XUSB10`.
- Device VID:PID `1209:0001` (the pid.codes test PID) until a pid.codes PID is allocated (§12).

### 7.2 Format of a descriptor set (`kvm-proto::descset`)

```
"KDS1" | total_len u16 | record_count u8 | flags u8
record: tag u8 | arg u8 | len u16 | data[len]
```

| Tag | `arg` | Data |
|---|---|---|
| 0x01 `DEVICE` | 0 | device descriptor (18 bytes) |
| 0x02 `CONFIG` | 0 | full configuration descriptor, high-speed values |
| 0x03 `STRING` | index | string descriptor (0 = language IDs, 0xEE = Microsoft OS string) |
| 0x04 `HID_REPORT` | interface | HID report descriptor |
| 0x05 `IFACE` | interface | flags: `LOCAL_HID`, `FORWARD`, `BOOT_KEYBOARD`, `BOOT_MOUSE` |
| 0x06 `BOS` | 0 | BOS descriptor |
| 0x07 `MSOS20` | vendor code | Microsoft OS 2.0 descriptor set |
| 0x08 `MSOS10_COMPAT` | vendor code | Microsoft OS 1.0 extended compat-ID descriptor |

Limit 4 KB. The AT32F405 keeps the active set and a staging buffer, and checks the CRC-32 before it swaps.

## 8. Control protocol (odkvmctl ↔ RP2354B)

### 8.1 Transport

- Interface 3 of the always-present composite, vendor usage page 0xFF4B, usage 1. 64-byte input and output reports, no
  report IDs. No driver on Windows; one udev rule on Linux.
- Present on **both** PCs, including the inactive one. The RP2354B holds the only state and pushes events to both.
- **Discovery** is by usage page + usage, not VID/PID, so the control interface is found in identity mode too. The
  Linux udev rule matches the interface string `OpenDynKVM Control` for the same reason.
- **One version:** host and firmware talk only when their `PROTOCOL_VERSION`s are the same. The host reads `GetInfo`
  first (`Client::info_checked`); with another version it reads nothing else, every page of the window says so and
  leads to the Firmware page, whose update works (`GetInfo` and the `Fw*` requests are all it needs), and `odkvmctl`
  refuses every command but `update`. Messages decode strictly: there is no support for older or newer firmware.
- **Over Bluetooth** (protocol 15, §4.13 "Control over Bluetooth"): the same reports through the module's control
  service, for a computer paired as one of its hosts (`odkvmctl::ble`: BlueZ over D-Bus in pure Rust on Linux,
  WinRT's GATT client on Windows and CoreBluetooth on macOS through bluest; Web Bluetooth in a browser, §9 "On the
  web"). The system already holds the link (the KVM is its keyboard and mouse), so the host software finds the KVM among
  the connected devices with the service, and prefers USB where it has both (`transport::open_first`).
  - **Allowed by the key:** a host may control the KVM only once a tap on the KVM's key allowed it
    (`ConfigValue::BtControl`, off by default). Until then it gets `GetInfo` (to see that it speaks this protocol) and
    `AskControl`, and `NotAllowed` for everything else. `AskControl` from the host itself, or `BtControl` set on from a
    PC, arms the key as allowing software control again does (§8 Safety, 30 s, the key LED pulsing white); a tap
    grants exactly that host, never the locks a PC waits for at the same time or another host (`Busy`). Off is at once.
    A slot whose bond goes (forgotten, paired with something else, every pairing erased) loses it: any state without
    a bond clears it, so one lost on the way doesn't stay for the next host to pair into the slot. A factory reset
    clears it too.
  - **Not over Bluetooth:** firmware updates (`Fw*` but `FwStatus`: the module that carries the stream is what an
    update replaces, and a module that needs one is off the air), restarts into a bootloader (only USB brings the
    board back), and what streams to a PC (`WatchControls`, `MonitorDevice`, `LearnHotkey`, `PlaceCursor`:
    `NotActive`; stopping them is no error). `PointerAt` works since 0.1.91. The software locks apply as from a PC.
  - **Who asks:** `Status.asking` names the host, a PC or the Bluetooth slot (`Host`, one byte as before: 0x11–0x14
    for the slots).

### 8.2 Messages

Report layout: `type u8 | request id u8 | payload (62 bytes)`. The response type is the request type | 0x80; errors
are type 0xFF with the request type and an error code (10 `NotAllowed`: a Bluetooth host that may not control the KVM
yet); events use request id 0.

| Request | Response |
|---|---|
| 0x01 `GetInfo` | protocol version (22), firmware versions (RP2354B, AT32F405 ×2), hardware version (u32, packed like the firmware's: 0.21.0 on a board with four rear PCs, 0.19.0 on one with the Aux 1 port, else 0.12.0, §4.3), serial, capability bits (`BLUETOOTH` when the module answers, `AUX1` on a board with the Aux 1 port); then the Bluetooth module's firmware version |
| 0x02 `GetStatus` | active PC, **which PC is asking**, link state of each PC, power source, advertised current, budget, lock bits, uptime, link errors, self-test bits 0–15 (§4.10); then the Bluetooth host that gets input, the hosts ready and bonded (bit masks), seconds of pairing left, the host waiting for a passkey, the module's state, and self-test bits 16–31; then screen hop's state (off, on, or what it needs) and the pointer's place in the arrangement (two i16); then the supply judged from its measured 5 V (unknown, good, sags, low), its voltage now and lowest in the last minute, and what the front devices declare (§4.7); then the Bluetooth devices bonded and ready (bit masks), seconds of looking for devices left, how many found, how far pairing a device got, and the passkey to type on it |
| 0x03 `GetPort` | state, mode setting and effective mode, where its input goes now (a host, or none), Auto reason, VID:PID, speed, interface classes, report rate, faults |
| 0x04 `GetPortString` | manufacturer or product string of a port's device (UTF-8, ≤ 58 bytes) |
| 0x05 `SetActive` | PC1–PC4, Bluetooth host 1–4, toggle (the host active before), next / previous (the rear panel's order, then the Bluetooth hosts); `NoDevice` for a PC the board doesn't have |
| 0x07 `GetConfig`, 0x08 `SetConfig` | key + value (§8.3) |
| 0x09 `SaveConfig`, 0x0A `FactoryReset`, 0x0B `Reboot`, 0x0C `Identify`, 0x0D `Redetect` | — |
| 0x0E `LearnHotkey` | start (1) or stop (0) learning a hotkey (§4.5); start answers `NotActive` from the inactive PC, `Busy` while another PC's session runs |
| 0x0F `GetDiag` | page n of the diagnostics (§8.4): page, page count, up to 9 items of id, grade, value |
| 0x10–0x13 `FwBegin` / `FwData` / `FwCommit` / `FwStatus` | §4.9 |
| 0x14 `GetBtHost` | a Bluetooth host slot (1–4): flags (on the ESP32-S31 port also whether it can play its sound here, plays, and hears the microphone, over LE Audio or a Classic connection of its own), interval, latency, RSSI, address (§4.13) |
| 0x15 `BtPair` / 0x16 `BtForget` / 0x17 `BtPasskey` | open or close pairing; forget a slot (0xFF = all); the passkey a pairing host shows |
| 0x18 `PointerAt` | where the asking computer's cursor is, in its own pixels (two i16), for screen hop's cursor sync (§4.14); `NotActive` from the service port |
| 0x19 `PlaceCursor` | the asking PC's host software places its cursor (0 off, 1 the screens its mapping reaches only relatively, 2 all) for `PLACE_LEASE_MS` from now, screen hop's "Placed by the PC" (§4.14); `NotActive` from the service port |
| 0x1A `GetBtDevice` | a Bluetooth device slot (1–4): flags (bit 5: it is only a host's sound connection, which the programs show with the host), RSSI, battery, appearance, address, name (§4.13) |
| 0x1B `BtScan` / 0x1C `GetBtFound` | look for devices to pair for 60 s, or stop (host pairing closes); entry n of the devices found (address, RSSI, appearance, name), none past the last |
| 0x1D `BtPairDevice` / 0x1E `BtForgetDevice` | pair the device found at an address into a free slot (`Busy` while one pairs); forget a slot (0xFF = all) |
| 0x1F `GetDeviceMap` | a device, the index of its HID interface, an offset: up to 48 bytes of that interface's report descriptor (a Bluetooth device's report map, index 0), the interface's number, how many HID interfaces it has, and the length (0: none) |
| 0x21 `BtEraseAll` | every pairing the module holds, hosts and devices, erased, and the module restarted (`EraseAll`); a configuration change |
| 0x20 `GetModuleLog` | position: up to 48 bytes of the module's log the KVM keeps, from there, and the positions of the first byte kept and past the last (counted since the RP2354B started) |
| 0x22 `GetKeycodes` / 0x23 `SetKeycodes` | keymap 0–3, layer 0–7, first position (u16): up to 28 keycodes from there (§4.11); `Set` is a configuration change |
| 0x24 `GetAxisRules` / 0x25 `SetAxisRule` | keymap, layer, first input: up to 8 axis rules of 6 bytes; `Set`: one input's rule |
| 0x26 `WatchControls` | 0 stop, 1 watch, 2 watch and keep the controls from the hosts: `Control` and `Axis` events to the asking PC (§4.11) |
| 0x27 `GetControls` | a device (`Device` order): whether it has keys, its mouse buttons (u16), gamepad buttons (u32), mouse axes, gamepad axes and hat, and its identity (u32; 0 none) |
| 0x2A `GetMapEntry` / 0x2B `SetMapEntry` | kind (0 tap dance, 1 combo, 2 key override, 3 alternate repeat key), index: the entry in Vial's layout (10 bytes, 6 for a repeat key), shared by all keymaps |
| 0x2C `GetMacros` / 0x2D `SetMacros` | offset: up to 56 bytes of the macro buffer (2 KB, Vial's format) and its length |
| 0x2E `GetMapSetting` / 0x2F `SetMapSetting` | a QMK setting by Vial's id (qsid) and its value (u32) |
| 0x30 `MonitorDevice` | a device, on or off: its raw reports as `Report` events to the asking PC; as `WatchControls`: from the active PC, a configuration change, for 10 s unless asked again |
| 0x31 `GetOverride` / 0x32 `SetOverride` | a device and field override 0–7: interface, report ID, first bit, bits, flags (signed, inverted), target (gamepad button 0–31, or 0x40 + axis), or none; kept with the device's identity |
| 0x33 `GetOutputs` | a host: what it is offered and what it took, as bits (keyboard, mouse, media, pointer, gamepad, XInput, Vial, mirrors) |
| 0x34 `AskControl` | from a Bluetooth host over the module: may it control the KVM (§8.1 "Over Bluetooth")? `Ok` if it may, `NeedsKeyPress` while the KVM waits for its key; from anyone else `Unsupported` |
| 0x36 `GetPc` | a PC (1–4): its link, the speed the PC runs the KVM at, what it advertises on CC, VBUS, link errors, its AT32F405's firmware, what the KVM found on a middle port, sink gate held, the KVM runs from it, remote wakeup; `NoDevice` for a PC the board doesn't have |
| 0x37 `GetBox` | entry n of the LINK devices on the KVM's chains (a middle port, a front port): where (port, hop), UID, kind, firmware, hardware revision, whether it speaks this protocol, and a video switch's input, inputs with HPD, monitor and EDID; none past the last |
| 0x38 `BoxSelect` / 0x39 `BoxIdentify` | a box by its entry: put its video switch on input n now, or on none, retraining as its settings say, until the next switch (`Locked` where switching from software isn't allowed); blink its LED for n seconds |
| 0x3A `GetBaseLayer` / 0x3B `SetBaseLayer` | a device and its base layer (0: none, 1–7); kept with the device's identity (§4.11), `NoDevice` while nothing is there, `Set` is a configuration change |
| 0x3C `GetSound` | the sound output: state (no card, starting, playing, failed, Class 2 only, no 48 kHz stereo), port, has a microphone, the card's clock against the KVM's (ppm), packets sent, missed, failed, the PCs playing (bits), pauses and breaks of their sound, pieces of it lost, the hosts that hear the microphone if they record (bits: PC1–PC4, then the Bluetooth host slots); then Bluetooth's part (bits: a phone connected, playing; a headset connected, playing, its microphone in use); then the card's format in use, in bits: playing, and its microphone's (0: none; since protocol 26) |
| 0x3D `SoundTest` | play a 1 kHz tone at −20 dB on the sound card for n seconds (0 stops); `NoDevice` without a card |
| 0x28 `GetCalibration` / 0x29 `SetCalibration` | a device and its gamepad axis 0–9: minimum, centre, maximum (i16) and deadzone (256ths); kept with the device's identity, `Set` is a configuration change |

| Event | Body |
|---|---|
| 0xC0 `Switched` | active PC, source (key / hotkey / software / boot / power / screen edge) |
| 0xC1 `PortChanged` | port |
| 0xC2 `Fault` | kind, port |
| 0xC3 `ConfigChanged` | key |
| 0xC4 `HotkeyLearned` | learned / timed out / cancelled, the hotkey (kind, modifiers, key, swallow); to the PC that asked only |
| 0xC5 `BtChanged` | a Bluetooth host slot changed, or 0: pairing opened, closed or wants a passkey |
| 0xC6 `BtActive` | input goes to Bluetooth host 1–4, or 0: back on a PC (`Switched` follows) |
| 0xC7 `PlaceCursor` | where to put the cursor, in the PC's own pixels (two i16); only to a PC holding a `PlaceCursor` lease, at most one a millisecond |
| 0xC8 `BtDeviceChanged` | a Bluetooth device slot changed, or 0: looking for devices started, found one, stopped, or a pairing moved on |
| 0xC9 `Control` | a control's position (u16, `kvm_map::pos`) and whether it went down; only while watching |
| 0xCA `Axis` | an axis input (0–13) and its value (absolute) or the motion since the last event (relative); only while watching |
| 0xCC `BoxesChanged` | a LINK device came, went or changed (`GetBox` again) |
| 0xCD `PcChanged` | a PC's port changed: its link, power, or what is on a middle port (`GetPc` again) |
| 0xCB `Report` | a piece of the monitored device's raw report: device, interface, offset, total length, up to 56 bytes (the report ID first when the interface has them); only while monitoring |

### 8.3 Config keys

| Key | Value |
|---|---|
| 0x0004 | double-tap window (ms) |
| 0x0005 / 0x0006 | what a tap / a long press on the KVM's key does: nothing, toggle PC (tap's default), next profile (long press's default), cycle the Aux 2 port's mode and routing (§4.6) |
| 0x0007 | how long the key is held for a long press: 800–3000 ms (default 1000) |
| 0x0010 | LED brightness |
| 0x0011–0x0014 | PC1–PC4 colour |
| 0x0020 | PC-side polling: 125 µs or 1 ms |
| 0x0021 | VBUS power cycle when a passthrough port switches |
| 0x0022 | the rear port the KVM prefers to run from (boards from 0.21.0): 0 automatic (default), n PC n; another source takes over when that one has no power |
| 0x0030–0x0037 | mode of each device in the active profile (`Device` order: the Keyboard, Mouse, Aux 1 and Aux 2 ports, Bluetooth devices 1–4; Aux 1 is kept on a board without it too): auto, normalized, mirrored, mirrored + identity, passthrough, off (Aux 1: all but passthrough; a Bluetooth device: auto, normalized, off) |
| 0x0038–0x003F | routing of each device in the active profile: 0 follow, 1 + a host's index pinned to it (PC1–PC4, Bluetooth hosts 1–4) |
| 0x0040 | software switching allowed; from software only **off**: turning it on answers `NeedsKeyPress` and waits 30 s for a tap on the key (§4.6) |
| 0x0041 | software configuration allowed (likewise; asking for it back works while it is off) |
| 0x0050 | Vial interface: off / on / auto (§4.11) |
| 0x0052 | the virtual gamepad: off (default), HID, XInput (§4.11; changing it re-enumerates every PC) |
| 0x0060 | auto-select: make the running PC active when the active one is switched off (default on, §4.12) |
| 0x0061 | standby-wake: in standby, keep keyboard and mouse powered so a key press wakes a sleeping PC (default on) |
| 0x0062 | standby-glow: in standby, the key LED glows instead of all LEDs going dark (default off) |
| 0x0070 | active profile, 0–7 and below the count |
| 0x0071 | profiles in use, 1–8 (default 2); fewer than the active one's number makes profile 0 active |
| 0x0072 | remember-profile: power up in the profile last active (default off: in profile 0, and a change of profile isn't saved) |
| 0x0080–0x0087 | every device's mode in profile 0–7 (7 bytes, as 0x0030–0x0036); defaults: 0 all Auto; 1 the ports Passthrough, the Bluetooth devices Auto; 2–7 all Auto |
| 0x0088–0x008F | name of profile 0–7, UTF-8, at most 12 bytes; defaults: work, gaming, profile 2 … profile 7 |
| 0x0090–0x0093 | name of Bluetooth host slot 1–4 (empty: "BT n") |
| 0x0098–0x009B | policy of Bluetooth host slot 1–4: stay connected (default), stay connected on the short interval (`stay-fast`, 0.1.82, protocol 20), or connect only while selected |
| 0x009C–0x009F | Bluetooth host slot 1–4 may control the KVM over the module (default off; on only with a tap on the key, §8.1) |
| 0x00A0 | absolute pointer on the KVM's mouse interface (default off; changing it re-enumerates every PC, §4.14) |
| 0x00A1 | screen hop's acceleration: flat, precision (default), adaptive |
| 0x00A2 | pointer speed, −10–10 (default 0) |
| 0x00A3 | edge resistance: how far the pointer is pushed against an edge to the other PC before it hops, 0–2000 logical pixels (default 100) |
| 0x00A4 | corners: how far from each end of such an edge it never hops, 0–500 (default 20) |
| 0x00A5 | the absolute pointer on a USB interface of its own, for Macs (default off; a change re-enumerates every PC, §4.14) |
| 0x00A6–0x00A9 | how PC1–PC4 maps the absolute pointer: across all its screens (default) or onto its main screen only |
| 0x00AC–0x00AF | what PC1's–PC4's desktop coordinates count: physical pixels (default) or logical |
| 0x00B0–0x00CF | arrangement a's screen slot s at 0x00B0 + 8a + s: host (0 = free, 1–4 PC1–PC4, 0x11–0x14 Bluetooth host 1–4; bit 7 off for hop, bit 6 fixed place), width, height, scaling %, `desk` x, y, `at` x, y (15 bytes). Arrangement 0's slots are protocol 8's one arrangement. In the arrangement's own item (§4.8), not the config item |
| 0x00D0–0x00D3 | name of arrangement 0–3, UTF-8, at most 12 bytes (empty: "Arrangement n"); in the arrangement's item |
| 0x00D8–0x00DB | how Bluetooth host 1–4 maps the absolute pointer, as 0x00A6 |
| 0x00DC–0x00DF | what Bluetooth host 1–4's desktop coordinates count, as 0x00AC |
| 0x00E0–0x00E3 | how screen hop moves Bluetooth host 1–4's pointer: its absolute pointer (default) or relative motion only |
| 0x00E8–0x00EF | the keyboard layout of PC1–PC4, Bluetooth hosts 1–4 (`kvm_hid::layouts::Layout`, 0 US by default): macro text is typed through it (§4.11) |
| 0x00F0–0x00FF | entry 0–15 of the hotkey list (§4.5): action (kind, argument: a host for select-host, a profile for select-profile; kind 0 = unused entry), then the hotkey: kind (none, double-tap, combo), modifiers, key usage, swallow |
| 0x0100–0x0107 | every device's routing in profile 0–7 (7 bytes, as 0x0038–0x003E; default all follow) |
| 0x0108–0x010F | the arrangement profile 0–7 uses: 0 none (default, screen hop off), n + 1 arrangement n |
| 0x0110–0x0117 | the keymap profile 0–7 uses: 0 none (default, the short path), n + 1 keymap n (§4.11) |
| 0x0118–0x011F | profile 0–7's fallback keymap, for a host that can't take the gamepad: 0 none (default, the profile's own), n + 1 keymap n |
| 0x0120–0x0127 | switch box settings slot 0–7, for a box on the KVM's chains: its UID (12 bytes; all zero = free), the host of video input A, B, C (0 none, as the screen slots' hosts), retrain the link on a switch; a box without a slot gets A = PC1, B = PC2, C = PC3, retrain on (link-protocol.md §12) |
| 0x0130 | sound-card: the PCs get a sound card that plays on the KVM's sound output (default off; a change reconnects the KVM to the PCs) |
| 0x0131 | sound-master: the volume of everything (u8: 0–100 %, bit 7 muted; default 50) |
| 0x0132 | mic-route: who hears the DAC's microphone: 0 off (default, the PCs have none), 1 the active PC, 2–5 PC1–PC4, 6 every PC (0.1.98, protocol 25; not the Bluetooth hosts); it is sent only to those that record (a change from or to off reconnects the KVM to the PCs) |
| 0x0133 | mic-volume: its volume, as sound-master (default 100) |
| 0x0134–0x0137 | sound-volume-pc1 … pc4: each PC's volume in the mix, the same way (default 100) |
| 0x0138 | sound-volume-phone: a Bluetooth phone's, the same way (the ESP32-S31 port only, §4.15) |
| 0x0139 | sound-quality: the sound card's format for playing (0.2.2, protocol 26): 0 auto (default, the best it has), 1 16 bits, 2 24 bits; what it doesn't have is replaced by what it has (§4.2) |
| 0x013A | mic-quality: its microphone's, the same way; auto is 16 bits if it has them |

0x0030–0x003E are the active profile's modes and routings: the config item (§4.8) doesn't keep them, the profiles'
are there.

### 8.4 Diagnostics

`GetDiag` returns the KVM's measurements, each graded by the firmware: good (green), warning (orange), bad (red), or
no grade (a count, a setting, or a part that is off). The firmware grades because only it knows the limits and the
context, and a host that doesn't know an item still shows its grade and number. Ids, names and units are in
`kvm_proto::ctrl::diag`, the limits and their sources in `kvm_core::diag`. An id's high nibble is its group; the USB
and Power groups were full, so Aux 1's two items (left out on 0.12.0) are 0x70 and 0x80, and
0x6x continues the Bluetooth group. Board 0.21.0 adds `Board` (0x07, System: two PCs, four PCs, or unidentified)
and, with its middle ports running, one item per middle port (0x81 PC3, 0x82 PC4: what the KVM found there).

| Group | Items | Where from |
|---|---|---|
| System | uptime, why the RP2354B last reset (power-on, brown-out, supply glitch, watchdog, software …), its die temperature, the self-test (§4.10), engine outputs dropped, whether firmware updates over USB are on (the partition it runs from), or which check of the partition table turned them off and what it read | POWMAN `CHIP_RESET` at boot, ADC temperature sensor, engine, `update.rs` at boot (boot ROM `get_partition_table_info`, `flash_runtime_to_storage_addr`, `get_sys_info`) |
| Clocks | crystal, system and USB PLLs, `clk_sys`, `clk_usb`, `clk_peri`, `clk_adc`, ring oscillator; each AT32F405's clock (crystal or internal) | the RP2354B's frequency counter against its crystal, every 2 s (1 ms each, 2 kHz resolution); `Hello` |
| USB | Hub-0 on the root port (speed, enumerated), the D+/D− swap of errata E1 and whether it was found at run time, Hub-0 status changes the hub class couldn't handle (cleared by `host.rs`), front-port enumerations or probes that failed (retried twice: replugged on the data lines, then with VBUS off for 1 s), each front port's device speed; the endpoints the PCs see, IN and OUT, of 7 each (0x71, 0x72), and the USB host's interrupt slots in use, of 15, with how many each front port's device lacks (0x73); per PC: USB speed, link state, bus resets, SPI link errors (counted once the AT32F405 has answered) | `usbh.rs`, `host.rs`, engine, AT32F405 `Status` |
| Power | the +5V rail (0.12.0: PWR VBUS and CC), each PC's VBUS and CC, the 3.3 V at each AT32F405, the front-port budget (an estimate), each port's power-switch faults, the lowest 5 V in the last minute (graded as the supply, §4.7), 5 V dips under 4.4 V, each PC's 5 V dropouts | ADCs of both chips |
| PC-side chips | each AT32F405's die temperature and firmware version | AT32F405 `Status`, `Hello` |
| Bluetooth | only with the module fitted (§4.13): its state (starting, up, being programmed, failed this boot, gave up), its firmware version, the UART exchanges that failed, the hosts connected, and the hosts whose settings it holds in RAM (its wear guard, only while there are any) | `bt.rs`, the module's `Hello`, engine |

The main limits:
- **Temperatures:** the RP2354B warns from 70 °C, is bad from 85 °C. The AT32F405 warns from 85 °C, is bad from 105 °C,
  since its sensor is off by up to 20 °C from chip to chip.
- **Clocks:** the USB clocks must be within ±0.25 % of 48 MHz (USB full speed). The system clock must be within 1 % of
  its setting, and at least 10 % above `clk_usb` (RP2350-E12).
- **VBUS:** good from 4.75 to 5.50 V. Orange from 4.40 V (the USB 2.0 minimum at a device), and up to 5.70 V. No grade
  under 0.8 V, where nothing supplies the port.
- **CC:** red above 2.3 V, which means 5 V on CC. Orange below 0.2 V with VBUS there: a cable without Rp.
- **3.3 V:** good within ±5 %, against a reference that is itself ±3.3 %.
- **PC USB speed:** orange at full speed, since 125 µs polling needs high speed.
- **Hub-0:** red as low speed (errata E1), or when missing outside deep standby.
- **Endpoints and slots:** orange when the absolute pointer has to share the mouse interface (§4.14), and when a front
  device's endpoints got no slot (`PortInfo.no_slot`; its card and `odkvmctl status` say so too). Full isn't a fault.
- **Bluetooth module:** orange while it is programmed, and while it needs an update (as the self-test's `BT_FW`).
- **Board:** red when unidentified: a 0.21.0 strap whose TUSB320s don't answer (degraded, §4.3), or a floating GPIO0.
  The *Overview* page and `odkvmctl status` say so too.
- **PC3 / PC4 port:** red when its CC controller didn't answer at boot (the port is off).

The firmware measures every 2 s, and the engine builds the list when asked. Readings not taken yet (before the first
measurement, a PC whose chip doesn't answer) are left out, so a host merges the pages by id.
- **CLI:** `odkvmctl diag` prints the list by group, with ✓ / ! / ✗ marks, and exits with 1 if anything is bad.
- **GUI:** the *Firmware* page shows it with coloured dots and reads it again every 2 s while shown. Hovering over a
  name gives its limits, and *Copy* puts the CLI's text on the clipboard.

## 9. odkvmctl

- **CLI:**
  - `odkvmctl status` (the default), `odkvmctl list` (control interfaces this computer sees), `odkvmctl watch` (events);
  - `odkvmctl switch pc1|pc2|pc3|pc4|toggle|next|prev|host1…host4` (PC3 and PC4 on boards from 0.21.0; toggle: the
    host active before; next / previous: the rear panel's order PC1, PC3, PC4, PC2, then the wireless hosts);
  - `odkvmctl wireless` (the four host slots), `wireless pair [stop]`, `wireless passkey <digits>`,
    `wireless forget <slot|all>`, `wireless name <slot> [<name>]`, `wireless policy <slot> stay|stay-fast|on-select`,
    `wireless erase` (every pairing the module holds, hosts and devices, and a restart of the module), `wireless
    allow <slot>` (from a PC: that host may control the KVM over the module, once the key is tapped), `wireless
    disallow <slot>`, and on a host that reaches the KVM over the module `wireless allow` alone (asks for itself;
    every other command answers `NotAllowed` until then, saying so) (a KVM with the Bluetooth module, §4.13). The
    host list marks the hosts that may control the KVM, and those whose software is connected now. `odkvmctl list`
    shows the KVMs reached over the module too. The user-facing name is neutral until the product is listed with the Bluetooth SIG
    (design.md §16);
  - `odkvmctl device` (the four device slots, and while looking the devices found, numbered), `device scan [stop]`
    (look for 60 s and list the devices as they show up; Ctrl-C leaves the KVM looking), `device pair <number|address>`
    (follows the pairing to its end, with the passkey to type on a keyboard that asks), `device forget <slot|all>`,
    `device mode <slot> auto|normalized|off`, `device route <slot> follow|pc1|pc2|host1…host4`, `device map <device>`
    (a device by name, `keyboard` … `wireless4`, or a Bluetooth device's slot: every HID interface's descriptor the
    KVM holds, as hex, and what the parser makes of it, run on the PC: to send along when a device shows as not
    supported), `device log` (the module's recent log as the KVM keeps it: connections, pairing, why a
    device was let go) (§4.13);
  - `odkvmctl port <keyboard|mouse|aux1|aux2> [mode <…>|route <…>|redetect]` (`aux1` only on a board with it);
  - `odkvmctl profile` (list: each device's mode, and its pin where it has one), `odkvmctl profile
    next|<number>|<name>` (make it active), `odkvmctl profile <number|name> name <text>`, `odkvmctl profile
    <number|name> <device> <mode|-> [<routing>]` (a device: `keyboard`, `mouse`, `other`, `wireless1`–`4`; `-` keeps
    its mode); the count and the key's actions are settings: `config set profiles 3`, `config set key-long
    next-profile`; every device's settings also as `mode-<device>`, `route-<device>`, `profileN-modes` and
    `profileN-routes` (seven comma-separated, in that order);
  - `odkvmctl hotkey [list]`, `hotkey add <action> <hotkey>`, `hotkey set <n> <hotkey> [--action <action>]`,
    `hotkey remove <n>`: the hotkey list (§4.5), entries numbered 1–16, actions by their names (`select-pc1`,
    `next-profile`, …), hotkeys as `double:scrolllock`, `ctrl+alt+1`, `f13` or `none`; `learn` instead has the KVM learn
    it from the keyboard, warns of a plain key or one another entry has, and on a terminal asks before using it. As
    settings: `hotkey1`–`hotkey16`, `<action> <hotkey>` or `none`;
  - `odkvmctl keymap [show [<keymap>]]` (what each keymap, 0–3, does differently from a fresh one, layer by layer,
    and the profiles using it), `keymap set <keymap> <layer> <control> <keycode>`, `keymap axis <keymap> <layer>
    <input> <target> [--scale <x>] [--invert] [--deadzone <%>] [--curve linear|quadratic|cubic] [--param <n>]`,
    `keymap learn [<seconds>]` (the controls of the normalized devices as they are used, by the names `set` takes;
    from the active PC), `keymap use <profile> <keymap|none>` (§4.11). Controls are key names (`a`, `f13`,
    `lctrl`), `mouse1`–`mouse16`, `pad1`–`pad32`, `hat-up` / `-right` / `-down` / `-left`, and axis directions
    (`x-`, `wheel+`); keycodes are a key or `ctrl+c`, `mouse1`, `pad5`, `dpad-up`, `mo(1)`, `tg(2)`, `lt(1,space)`,
    `mt(shift,a)`, `none`, `trans`, or a number (`odkvmctl::keycodes`). As settings: `profileN-keymap` (`none`, 0–3)
    and `gamepad` (`off`, `hid`, `xinput`);
  - `odkvmctl keymap macro [<n> [<step>…]]` (steps as `text:hello`, `tap:ctrl+c`, `down:shift`, `up:shift`,
    `delay:100`, or `none`), `keymap dance [<n> <tap> [<hold> [<double> [<tap-hold>]]] [--term <ms>]]`, `keymap combo
    [<n> <keycodes,…> <output>]`, `keymap override [<n> <trigger> <replacement> [--mods …] [--negative …]
    [--suppress …] [--layers 0,1] [--off]]`, `keymap repeat [<n> <keycode> <alternate> [--mods …] [--off]]`, `keymap
    setting [<name> [<value>]]` (the QMK settings by name: `tapping-term`, `permissive-hold`, …), `keymap fallback
    <profile> <keymap|none>`: without arguments each lists what is set (§4.11);
  - `odkvmctl monitor <device> [<seconds>]` (the fields its descriptors declare, then its reports as they change, the
    changed bytes marked), `odkvmctl field <device> [list|set <n> <interface> <report ID> <bit> <bits> <target>
    [--signed] [--invert]|remove <n>]` (targets `pad1`–`pad32` or an axis: `x` … `accelerator`), `odkvmctl outputs`
    (what each host is offered and took), `odkvmctl layout [<host> [<layout>]]` (each host's keyboard layout: `us`,
    `gb`, `de`, …);
  - `odkvmctl calibrate <device> [show]`, `calibrate <device> measure [<seconds>]` (move every stick and trigger to
    its limits, then let go: the range seen and where it rests become the calibration), `calibrate <device> set
    <axis> <min> <centre> <max> [<deadzone>]`, `calibrate <device> reset`; a device is `keyboard`, `mouse`, `aux1`,
    `aux2` or `wireless1`–`4`, the calibration is kept with the device that is there (§4.11);
  - `odkvmctl base-layer <device> [<layer>]`: the device's base layer, shown or set (0 none, 1–7), kept with the
    device that is there (§4.11);
  - `odkvmctl config get [<name>]`, `config set <name> <value>`, `config save`, `config reset`. Turning
    `software-switching` or `software-config` off prints what stops working and, on a terminal, asks y/N; turning one
    on asks the KVM and waits for its key (`Client::allow_software`);
  - `odkvmctl backup [--folder <folder>]`, `odkvmctl restore [<file>]`: backups of the KVM's settings (below);
  - `odkvmctl diag`: the diagnostics, graded (§8.4);
  - `odkvmctl sound`, `odkvmctl sound test [<seconds>]`: DAC Share, that is the USB sound card on
    a front port and the PCs playing on it, and a test tone; the mix is `odkvmctl config set sound-card on`,
    `sound-master 50`, `sound-volume-pc1 "80 muted"`, `sound-volume-phone`, `mic-route off|every|active|pc1|pc2|pc3|pc4`, `mic-volume 80`,
    and the card's format `sound-quality auto|16|24`, `mic-quality auto|16|24`;
  - `odkvmctl identify [<seconds>]`, `odkvmctl update [<file or folder>] [--module]` (default: the firmware shipped
    with the program; over a PC port to the KVM that answers there, the RP2354B's and then, once the KVM is back and
    its module asks for it, the module's; otherwise onto a board in its bootloader on the recovery port, §4.9 "Recovery
    port"; `odkvmctl list` shows those boards too; `--module`: only the module's, whatever it runs, §4.13),
    `odkvmctl reboot [normal|bootloader|at32-dfu1|at32-dfu2|at32-retry]` (`at32-retry`: up to 5 more programming
    attempts for the AT32F405s, §4.9).
    `odkvmctl status` names the Bluetooth module's firmware, or what it is doing instead, where one is fitted.
  - `odkvmctl display [list]`, `odkvmctl display input <id> <value>`: the monitors' inputs over DDC/CI (no KVM needed).
  - `odkvmctl box [list]`, `box select <box> a|b|c|none`, `box identify <box> [<seconds>]`, `box set <box>
    <host>,<host>,<host> [--no-retrain]`: the switch boxes (below), those on the KVM's chains by their number in the
    list, those on this computer's USB as `usb1`, `usb2`, … (no KVM needed); hosts are `pc1`–`pc4`, `host1`–`host4` or
    `none`. As settings: `box0`–`box7` (`<uid> pc1,pc2,pc3 retrain|no-retrain`, or `free`).
  - `odkvmctl power [show]`, `power prefer auto|pc1…pc4`: the power source and each PC port's power, and the rear port
    the KVM prefers to run from (0.21.0); `odkvmctl status` lists every PC port with its link and power, or what is on
    a middle port, and says when a 0.21.0 board runs degraded.
  - `odkvmctl screens [--arrangement <n|name>] [list]`: screen hop's state, the arrangements (those with screens or a
    profile using them, `*` the one in use, or the one named) slot by slot with the profiles using each, each host's
    mapping, units and (a Bluetooth host's) pointer, and the pointer settings, with a warning naming the arrangements
    where this computer's display settings no longer match the KVM's copy; `odkvmctl screens [--arrangement …]
    detect` brings this computer's screens up to date in that arrangement (the active profile's by default; as the PC
    or Bluetooth host the KVM says this computer is: those already there keep their place and on/off, new ones go beside
    their neighbours, gone ones go) and sets its mapping and units (§4.14). `odkvmctl profile <which> arrangement
    <n|name|none>` picks a profile's arrangement, and `odkvmctl profile` lists them. The settings themselves are
    `config set abs-pointer`, `abs-separate`, `hop-accel`, `hop-speed`, `hop-resistance`, `hop-corner`, `hop-mapping-pc1/2`,
    `hop-mapping-host1`–`4`, `hop-units-pc1/2`, `hop-units-host1`–`4`, `host1`–`4-pointer` (`absolute`, `relative`),
    `profileN-arrangement` (`none`, 0–3; N 0–7), `arrangementN-name`, and `arrangementN-screenS` as
    `pc1 2560x1440 150% at 1920,0 desk 0,0` (`pc1`, `pc2` or `host1`–`host4`; scaling and positions may be left out;
    `no-hop` for a screen off for hop, `fixed` for a place on its computer that dragging doesn't change) or `off`.
    `odkvmctl status` has a screen-hop line.
  - `--sim` runs any command against a built-in simulated device, a 0.21.0 board with a media dial on Aux 1, PC1 to PC4
    (PC3 and PC4 on the middle ports) and PC1 powering it (`OPENDYN_SIM_BOARD=0.12`: the 0.12.0 board, two PCs and
    three ports; `OPENDYN_SIM_REAR=degraded`: a 0.21.0 board whose middle ports didn't answer; `OPENDYN_SIM_PC4=box`,
    `charger`, `foreign` or `none` on PC4's port instead of a PC; `OPENDYN_SIM_BOX=aux2`: boxes on the Aux 2 port, as
    through an A-to-C cable, on any board; `OPENDYN_SIM_BOXES=1`–`3`: how many boxes in such a chain, default 2, the
    first two with a PC on inputs A and B; `OPENDYN_SIM_HOP=1`: with screen hop set up, two
    arrangements and, with `OPENDYN_SIM_BT=1`, the tablet of host 1 in both; `OPENDYN_SIM_PAD=1`, `receiver` or
    `symmetric`: a generic gamepad, a wireless receiver with a pad linked, or a symmetric-stick pad with a touch pad on
    the Aux 2 port instead of the webcam, Normalized, with the virtual gamepad on).
- **GUI** (`opendyn-kvm`), laid out after Creative's Sound Blaster app: a sidebar with the logo, coloured page icons
  and, at its foot, the quick controls (profile, the board's PCs in the rear panel's order, four on two rows, and the KVM's LED colours,
  LED brightness, dark / light; they stay, and the pages above them scroll in a window too low for both), and
  the pages as rounded cards. The accent colour is the active PC's. Pages:
  - *Overview*: the board's PCs, two or four in the rear panel's order, four on two rows (active one highlighted, which one this
    computer is, link and VBUS or what is on a middle port, switch button), a note when a 0.21.0 board runs degraded
    (§4.3), the front ports in one line each, power, recent events;
  - *Ports*: a tab per profile in use (the active one bold in the accent colour), and in the tab: its name, its
    screen-hop arrangement, *Make active*, and a block per device: the board's front ports and each Bluetooth device
    that holds a bond (a free slot is nothing to set). Its row has the device (its state, its product or name), its
    mode, where its input goes (following the active host, or pinned to PC1, PC2 or a paired wireless host: in
    passthrough the PCs only, and the routing is off for a device that is off) and re-detect; under the row, across
    the card, what the port cards up to 0.1.29 said: a front port's IDs and speed, the mode it runs in and why, its
    classes, report rate and power, and over-current faults; a wireless device's battery and signal. Below, how many
    profiles are in use and whether the KVM powers up in the last one;
  - *Displays*: monitors that follow the KVM, per profile, and the switch boxes (below);
  - *Screen hop* (the feature's name is a translation term, §4.14): whether it
    runs and, if not, what it needs, with a button for the absolute pointer or the Mouse port's mode; the profiles it
    is on in; the absolute pointer. The arrangement on a canvas: the screens to scale in their PC's colour (its main
    screen marked), the pointer live on them; a click selects a screen, a drag moves it, its edges snapping to the
    others' (the canvas keeps its scale during a drag, the grabbed point stays under the pointer); a warning where
    screens overlap. Every edit of the arrangement (a drag, a screen added, removed or edited, *Detect*, a PC's
    mapping or units) goes to a draft on the page, and to the KVM only with **Apply**, all of it at once; **Discard**
    drops it. After Apply the draft stays until the KVM's copy has it all (at least 2 s, since the window's own copy
    takes a setting as soon as it is sent), so a refused request keeps the edits for another try. (Before, each edit
    was sent at once: a detection half taken left the arrangement neither old nor new, 2026-11-12.) Where a screen
    sits next to its PC's other screens is where it is on that PC: a drop, an added or removed screen, or a new
    resolution or scaling gives that PC's screens their place on their computer (`desk`) from the arrangement
    (`odkvmctl::screens::desks`, the inverse of detection), except places that are fixed (detected or typed in). A
    screen off for hop is drawn dashed, on top of the screen it lies on; clicking again picks the screen underneath.
    (Before, a screen added by hand kept "right of the PC's others" whichever side it was dragged to, and the KVM moved
    that PC's cursor the wrong way: 2026-11-12.) On Windows, the window warns when this
    computer's mapping is set to all its screens, and the page warns when this computer's display settings no longer
    match the KVM's copy (read every 3 s). Add a screen per PC, remove one, *Detect this computer's screens*
    (`odkvmctl::screens`: Windows' monitor API with each monitor's DPI; on KDE Plasma under Wayland
    `kscreen-doctor -j`, in logical pixels, since `xrandr` there sees XWayland's coordinates scaled by the largest
    scaling; otherwise `xrandr --listmonitors`; merged into the arrangement, each new screen next to the neighbour it
    touches on its PC, since Windows' pixels are physical and the scalings differ), and the selected screen's PC,
    resolution (a list, or typed), scaling, place on its own PC, place here, and whether screen hop goes onto it. Each
    PC's mapping and units. The pointer: acceleration, speed, edge resistance, corners. On Windows and macOS the worker
    reports this computer's cursor to the KVM each time it rests (cursor sync, §4.14), and the page has *Place the
    cursor from this app…* with what the placer does now (placing, or why not: no KVM, firmware of another version, the sign-in or
    an administrator prompt, Windows refusing, macOS not allowing it yet with *Allow…*; §4.14 "Placed by the PC");
  - *Keyboard*: the hotkey list, one row per entry: what it does (host and profile actions by their names; the
    wireless ones with the module, a profile only while in use), its hotkey typed or learned (**Learn**, then the
    hotkey on the KVM's keyboard; it goes into the field with any warning, and **Apply** sets it; offered from the
    active PC with a keyboard the KVM reads), and × to remove it; **Add hotkey** puts a new entry after the last one,
    doing something no entry does yet. Then the double-tap window; what a tap and a long press on the KVM's key do, and the long
    press's duration: a slider whose handle sits on a bar from 0 to 3 s that shows the tap window and where the long
    press begins; the Vial interface, shown when `Info.caps` has `VIAL`;
  - *Keymaps* (`keymaps.rs`, with a KVM): the four keymaps and their eight layers, what a layer does as a picture of
    a full-size keyboard (and a row of the keys it doesn't draw), of a mouse with its side buttons (buttons 6–16 in a
    row) or of a gamepad (the standard one's 17 buttons, or the gamepad on the page's device with its own, its extra
    buttons named as the user likes, kept on this computer in `odkvmctl::local`), each control's legend coloured
    where it does something other than it says. While the page shows, the controls held light up live (from the
    active PC, renewed every 4 s: `WatchControls`). A control is chosen by clicking it, or with *Learn* by pressing it
    on the device (meanwhile the controls reach no host); then its action from a list grouped by kind (mouse,
    gamepad, layers, media and system), typed as on the CLI, or *Press what it should do*: the next control pressed
    gives its own keycode. The axis rules of the layer in a table, each axis's live value beside it. The profiles
    using the keymap (checkboxes), *Device layers* (each device's base layer, read when opened), the virtual gamepad
    (off, HID, XInput), the gamepad drawn in its device's style
    (offset sticks and lettered buttons for an XInput pad, sticks side by side with shapes, Share, Options, Mute and
    a touch pad for a symmetric one, buttons by number for any other; *Drawn as* changes it, kept on this computer by
    the device's identity), and for a gamepad its calibration: a
    wizard (move every stick and trigger to its limits, then *Done*; it waits until all is let go to take the
    centre) and *Reset*. The keyboard picture in the shape of this computer's keyboard (ANSI, ISO, JIS, ABNT2; the
    layout's own unless chosen, kept on this computer) with the legends of the host this computer is (its keyboard
    layout). The action list has the KVM's actions too. The page's other sections (`keymaps/parts.rs`): *Macros* (one
    step per line, as on the CLI), *Tap dances*, *Combos*, *Key overrides*, *Repeat keys* (rows of keycode fields that
    turn red while they don't read as a keycode and go to the KVM when left; the entries in use and one more), *Timing
    and options* (the QMK settings), *Monitor* (a device's reports as grids of bits, the declared ones tinted and the
    changing ones lighting up; bits selected with a click and a Shift-click become a field override, the device's
    overrides listed with ×) and *Hosts* (each host's keyboard layout and its outputs, what it took in colour; each
    profile's fallback keymap);
  - *Settings*: this computer (start at login, appearance: system / dark / light, language), LEDs, PC side, software control,
    save and factory reset, backups of the KVM's settings (below). Software control stays usable while configuration is locked: turning a lock off goes
    through an "are you sure" dialog with the warning, turning it on shows a countdown until the key is pressed;
  - *Firmware*: versions (the Bluetooth module's too, or what it is doing instead), the firmware file, update (a bar
    for the RP2354B, then one for the module once the KVM is back; once the KVM answers with the new firmware and its
    module is through, the page starts afresh: bars and results go, the diagnostics and the file are read anew, and
    one line says what it runs), identify, a card for a PC-side chip the KVM gave up
    programming (with *Try again*) or a module being programmed or needing an update (with *Update the wireless
    module*), and the diagnostics (§8.4) with a coloured dot per reading. The file starts as the
    firmware shipped with the app (`odkvmctl::firmware::bundled`: `firmware\` beside the programs, the packages'
    `/usr/share/opendyn-kvm/firmware`, `OPENDYN_FIRMWARE`, or a build tree's `dist/`); *Browse…* opens the desktop's
    file dialog (`rfd`: the XDG portal on Linux, no GTK; on a thread of its own). The page says the file's version and
    board, and whether it is newer, the same or older than the KVM's. It also works without a KVM on a PC port: a
    card per board in the boot ROM's bootloader (found every second, `worker::spawn_boot_scan`) says what it is and
    which UF2 it would get, with *Install* or *Set up* and *Restart without installing* (§4.9 "Recovery port"); the
    other pages point there while one waits. `OPENDYN_SIM_BOOT=kvm|new|other|unknown` shows one with the simulator;
  - *Wireless* (the Bluetooth feature, its user-facing name a translation term; only for a KVM with the module fitted,
    §4.13): pairing a host (with a countdown, and a passkey field while a host waits for one); pairing a device (*Look
    for devices* with a countdown, the devices found with their kind, signal and *Pair*, how far the pairing got, and
    the six digits to type on a keyboard that asks for them); the four device slots (name, kind, state, battery,
    forget; their modes and routings are on *Ports*); the four host slots: name, state, policy, *May control the KVM*
    (on only with a tap on the KVM's key, which the card then asks for; "its software is connected" while it has a
    session, §8.1 "Over Bluetooth"), forget; and, last, *Erase all pairings* (two presses: every host and device the module holds, its keys, and a restart). While the
    module is starting, being programmed or needs an update, the page says so instead (with *Update the wireless
    module* when it needs one).
  - *Allow this computer* instead of every KVM page, on a computer that reaches the KVM over the module and may not
    control it yet (`NotAllowed`): *Ask the KVM*, then the 30 s to tap its key. The Firmware page says that updates go
    over USB while the KVM is reached over the module.

  Bluetooth hosts are lesser targets and the window stays the two-PC window: without the module nothing changes. With
  it:
  - the paired hosts show as small violet buttons under PC1 | PC2 in the sidebar and as one compact row under the two
    PC cards on *Overview*, only while any host is paired;
  - while a host has the input, the accent is violet. *Overview* says that the ports in passthrough stay with the
    PC that was active (the home PC);
  - while a pairing host waits for its passkey, every page shows a banner with the passkey field and *Cancel
    pairing*. The KVM's keyboard types nowhere else until then, which would otherwise look like a stuck keyboard;
  - *Recent* names the hosts. The KVM's events only say which slot changed, so the worker tells what changed between
    two snapshots: paired, forgotten, connected, disconnected, switched to, pairing open / closed;
  - *Firmware* lists the module's version (from the diagnostics);
  - the *Keyboard* page shows the next-target hotkey, and the key actions offer `next-target`.

  *Displays* and *Settings → This computer* work without a KVM. The program's version shows in the window's title
  ("OpenDynKVM 0.1.77"), greyed out at the top of the tray menu, and as *This app* in *Firmware → Versions*, which is
  there without a KVM too. Closing the window leaves the tray icon. The tray menu has, below that, *Switch to* each PC the board has (PC1–PC4 in the panel's order), then *Switch to* each paired Bluetooth host, *Open* and *Quit*. Its icon is the logo on a
  tile in the active target's colour: the active PC's, or violet while a host has the input (grey without a KVM, dark
  ink on a light colour). The tooltip names the active PC or host. On Windows the menu is rebuilt when the paired
  hosts change, with fixed item ids, so the one event handler keeps working. Look: `look.rs`; pages: `pages.rs`,
  `displays.rs`, `screens.rs`; icons: `odkvmctl::icon`, which draws the files in [`branding/`](branding/) with
  `resvg`, the bolder small mark up to 48 px.

  *Legibility.* egui's own text (Ubuntu Light, mid grey) is faint in the light theme. The text is set in Adwaita
  Sans at regular weight (`software/odkvmctl/fonts/AdwaitaSans-UI.ttf`, SIL OFL 1.1, made by `make_ui_font.py`: one
  weight, tabular digits so live values don't shift the text after them, Latin plus every character of the
  translations; egui's fonts still draw the icons and other scripts). Light-theme text is near black (36, 40, 46),
  notes dark grey (84, 91, 102), check and radio boxes a darker grey than buttons. Text in a status or PC colour
  goes through `look::ink`: darkened (light theme) or lightened (dark theme) in steps of 5 % just until it has a
  contrast of 4.5:1 (WCAG AA) on its card or chip; the colour itself still fills the LEDs, chips and bars. Tests
  check the contrast rule and that the font has every character of every language.
- **Local settings** (`odkvmctl::local`): what belongs to this computer and user rather than to the KVM: the theme, the
  language, the monitor bindings and whether the window places the cursor for screen hop (`place_cursor`, on by
  default), in `$XDG_CONFIG_HOME/opendyn-kvm/settings.json` (`~/.config` when unset or not absolute),
  `%APPDATA%\OpenDynKVM\settings.json` (roaming: a binding applies only to the monitor with its id) or
  `~/Library/Application Support/OpenDynKVM/settings.json` (macOS).
  Only the window writes it, as a setting changes: to a temporary file, flushed to disk, then renamed over the old one
  (on Windows tried again for up to half a second while a scanner holds the file), so a power cut leaves one whole
  file. Unknown fields are ignored, missing ones and unknown theme or monitor-mode names take the defaults; a file that
  still doesn't parse gives the defaults and is first copied to `settings.json.unreadable`. Start at login is kept
  where the system looks for it (below); the tests use temporary directories and a Run value of their own, never the
  user's settings.
- **Languages** (`odkvmctl::i18n`, `software/odkvmctl/i18n/<language>/odkvmctl.ftl`): every text of `odkvmctl` and
  `opendyn-kvm` (pages, tray, events, errors, the CLI's output and help) is a Project Fluent message, through
  `i18n-embed` and the `fl!` macro, which checks each message id and its arguments against the English file at compile
  time. English (the fallback), French, German, Norwegian Bokmål and Simplified Chinese (`zh`, which every Chinese
  system language gets: zh-CN, zh-Hans, zh-SG, also zh-TW); a message missing from a translation shows in English. The language follows the system (`LANG` on Linux, the user's languages on Windows), or the one chosen in
  Settings → This computer, which the CLI uses too. Decimals follow the language (`i18n::decimal`). clap's own words in
  the CLI's help (Usage, Options, …) stay English.
  - **Branding** is Fluent *terms* at the top of each file: `-product` (OpenDynKVM), `-wireless` (the Bluetooth
    feature, "Wireless" / "Funk" / "sans fil" / "trådløs" until the Bluetooth SIG listing exists, design.md §16) and
    `-host-pairing-settings` (where a phone or PC pairs a keyboard: the host's own "Bluetooth settings"). Each language
    gives a term the forms its grammar needs (cases, a compound prefix); renaming means changing those few lines.
  - **Tests:** every language has every English message with the same arguments, and each formats without errors
    (`i18n` tests). `OPENDYN_LANG=de` (fr, nb, zh) renders the screenshot test's pages in that language.
  - **Fonts:** the window's text font (Adwaita Sans, `fonts/make_ui_font.py`) is Latin only. Chinese comes from Noto
    Sans CJK SC at regular weight, cut down to the characters the Chinese file uses (`fonts/make_cjk_font.py`, about
    600 characters in 200 KB), which follows it in the font list. A test checks that the two fonts together have every
    character of every language: after a new Chinese message, run `make_cjk_font.py` again.
  - **Adding a language:** copy `en/odkvmctl.ftl` to `<code>/odkvmctl.ftl`, translate, add the code and the language's
    own name to `i18n::LANGUAGES`. Fluent message ids must not repeat a term's name (`product` vs `-product`): the
    bundle keeps only one of them.
- **Monitors follow the KVM** (`odkvmctl::ddc`): DDC/CI, MCCS VCP 0x60 (input source).
  - Packets: `mccs.rs` (get/set VCP, capabilities string, checksums, EDID for the monitor's id
    `<maker>-<product>-<serial>`), tested against known packets and a real capability string.
  - On Linux and macOS the program builds the packets and speaks to the display itself: `ddc::Channel` writes a
    request and reads the reply after 50 ms, and on top of it reads a VCP code (three tries, a busy display's null
    message tried again), sets one and reads the capability string fragment by fragment. A test drives it with a
    scripted display.
  - Linux (`ddc/linux.rs`): the connected connectors in `/sys/class/drm`, each with its EDID and its DDC bus (the
    DisplayPort AUX channel's `i2c-N` if there is one, else the connector's `ddc` link), `/dev/i2c-N` with
    `I2C_SLAVE` 0x37. Only address 0x37 is touched; never 0x50 (EDID comes from sysfs) or SMBus.
  - Windows (`ddc/windows.rs`): `EnumDisplayMonitors` → physical monitors (dxva2), `Get/SetVCPFeature` and the
    capability string; the id is the monitor's device interface path.
  - macOS (`ddc/macos.rs`, 0.1.28 on): Quartz's online displays other than built-in panels, each one's registry entry
    from the `IODisplayLocation` in CoreDisplay's info dictionary (AirPlay and Sidecar displays have none and are
    left out); the id from the dictionary's EDID as on Linux (else from Quartz's vendor, model and serial numbers).
    No rights or driver needed. The two private functions' families (`CoreDisplay_DisplayCreateInfoDictionary`,
    `IOAVService…`) are looked up at run time, so a macOS without them loses DDC/CI, not the program.
    - Apple silicon: the AV service proxy (`DCPAVServiceProxy`, `Location` "External") that follows the display's
      framebuffer in the registry (m1ddc's way), `IOAVServiceWriteI2C` / `ReadI2C` at chip address 0x37 with the
      source address 0x51 as sub-address; 0xB7 behind the MCDP29xx converter of some models' HDMI port. Each request
      is written twice, 10 ms apart, as m1ddc and MonitorControl do (a single write is sometimes lost).
    - Intel Macs: up from the display's entry to its `IOFramebuffer`, then its I²C buses (`IOFBCopyI2CInterfaceForBus`,
      `IOI2CSendRequest`) in turn: the write and the reply in one request, the DDC/CI reply transaction where the bus
      lists it, else a plain read; the driver's wait for the reply 30 ms on AMD's framebuffers (ddcctl's finding),
      none on the others. `IOI2CRequest`'s 64-bit layout (124 bytes, packed to 4) is checked at compile time.
  - Bindings: per monitor, an input for PC1 and PC2 (from the capability string, the current input, or typed in hex:
    how it is wired), and per KVM profile what it does: follow the active PC, stay on PC1, stay on PC2, or nothing
    (`local::DisplayMode`).
  - Optionally, an input per paired Bluetooth host (§4.13), for a laptop or tablet wired to the monitor as well
    (`bt_inputs`). It is keyed by the host's identity address, not its slot, so a host paired into a slot another
    one was forgotten from doesn't inherit its input. While a host has the input, a monitor that follows the KVM shows
    that host's input if it has one, and stays on the home PC's otherwise; pinned monitors ignore hosts.
  - The worker passes the KVM's state (`local::KvmState`: active PC, the host with the input, profile) to a follower
    thread whenever it changes: from `Event::Switched` and `Event::BtActive` straight away, and from each snapshot,
    which a `ConfigChanged` event (a change of profile) refreshes at once. The follower reloads the local settings and sets each monitor whose input differs between the
    old state and the new one, at most one change behind (newer states replace queued ones); the first state it hears
    of is only noted. So a monitor pinned to a PC isn't sent its input again on every switch. Failures show as events.
  - One PC with the software is enough when the monitor answers DDC/CI on an input it isn't showing, since the KVM
    sends its events to every PC. Monitors that answer only on their shown input need the software on every PC they
    are cabled to.
  - The bindings are per computer, and the PCs don't coordinate: a monitor bound on both is sent every change
    twice (a monitor still switching may not answer the second, a few blank on re-selecting the shown input), and
    bindings that differ give a mix of both. So the README and the Displays page recommend setting each monitor up
    on one PC, and on both (the same way) only for a monitor that answers on its shown input alone. A fix would keep
    the bindings on the KVM (an EDID-based monitor id on Windows too) and let only the PC the monitor shows send,
    with a status bit for whether the other PC's software is running; not built.
- **Switch boxes** (`kvm_core::boxes`, `odkvmctl::direct`; link-protocol.md §12): the Type A / B video switch boxes
  follow the KVM on three paths, alike to the user.
  - **On a middle rear port** (0.21.0): the AT32F405 is the chain's USB host (§5.5), the engine follows.
  - **On a front port**, through an A-to-C cable, on any board (0.12.0 too): the engine knows the box by its VID:PID
    (1209:0002), keeps it from the PCs (`PortState::LinkBox`, mode off) and drives the chain over Hub-0, through its
    HID interface (usage page 0xFF4B).
  - **Direct**, on a PC's own USB (no box on the KVM): the app's follower thread finds LINK chains with hidapi (every
    2 s), polls them every 10 ms, and drives them from the KVM's events as the engine would. Without a KVM it follows
    nothing, but `odkvmctl box … usbN` still selects and identifies.

  On a switch each box shows the input its settings give the new host (it keeps its input if none does) and its LED
  takes the host's colour at the KVM's brightness; a press on a box's button switches the KVM to the host of the
  box's next input (`Snapshot::boxes`, the engine's `Boxes::next_host`; in direct mode as a software switch). A box's
  settings, by its UID: which host each video input A–C is, and whether a switch retrains the link. The KVM keeps
  those of its chains' boxes (config keys 0x0120–0x0127, eight slots, the default A = PC1, B = PC2, C = PC3 for a box
  without one); the local settings keep those of boxes on this computer's USB. The *Displays* page lists the boxes,
  both kinds, under the monitors: where each is, its UID and firmware, a button per input (the input driven by a PC
  marked) to show it now, the host of each input, retrain, and *Blink its LED*.
- **Start in the tray, start at login:** `opendyn-kvm --tray` starts with the tray icon only (on Linux no window until
  *Open*; on Windows the window exists, hidden, because its event loop runs the tray icon). Settings → This computer →
  "Start with the system, in the tray" (`odkvmctl::autostart`) writes the `OpenDynKVM` value under
  `HKCU\…\CurrentVersion\Run` on Windows (and clears a "disabled" left by Task Manager) or
  `~/.config/autostart/opendyn-kvm.desktop` on Linux, both with `--tray`. It is a setting of this computer and user,
  not of the KVM, and is shown even without a KVM. Without a tray (GNOME without the AppIndicator extension) the window
  opens instead.
- **One copy per user** (`single.rs`): a second start asks the running copy to open its window, then exits; a second
  `--tray` start just exits. Linux: a Unix socket in `$XDG_RUNTIME_DIR`, which also carries the new start's XDG
  activation token so the window may come to the front on Wayland. Windows: a named event in the session, after
  `AllowSetForegroundWindow`.
- **Tray backends:** `tray-icon` on Windows. On Linux `ksni` talks StatusNotifierItem over D-Bus in pure Rust, so
  neither GTK nor libappindicator is needed (KDE, and GNOME with the AppIndicator extension).
- **Simulator** (`odkvmctl::sim`): runs `kvm-core::control` (the same request handler as the firmware) against fake
  devices. The GUI is developed and demonstrated with it before hardware exists. It presses the KVM's key when the KVM
  waits for it; its keyboard types what the GUI sends while learning a hotkey: the keys pressed in the window
  (`Transport::simulated_keyboard`), since this computer's keyboard isn't on the simulated KVM.
  - **Trying it without a KVM** (0.1.28): while no KVM answers, the window's pages offer *Try with a simulated KVM*,
    for someone who has none yet; `opendyn-kvm --sim` starts with it. `Shared::simulate` says which the worker talks
    to, and it changes over at once (`worker::spawn_with`). The simulator is made up; this computer's side is real: the
    monitors bound on the Displays page switch along (DDC/CI, the follower as with a KVM, this computer as the PC1 the
    simulator says it is), *Detect* on the Screen hop page reads this computer's screens, and this computer's settings
    are its own file (so monitors set up while trying stay set up for the KVM). The cursor placer talks only to a
    real KVM and stays out of it.
  - Every page then says so at the top (not in a browser, which has nothing else), with *Leave the simulator*; while
    simulating, the worker looks for a KVM's control interface every 2 s (`transport::find`, without opening it), and
    once one is plugged in the banner says so and offers *Use it*. Leaving puts the monitors that follow back on this
    computer's input. Nothing of it is saved: the next start looks for the KVM again. The window's title says
    "simulated" while it lasts. A window test clicks through it against a scripted no-KVM and the simulator.
- **On the web** (0.1.52): `opendyn-kvm` also builds for `wasm32-unknown-unknown`, the window in a page's
  `<canvas id="opendyn-kvm">` (`web.rs`: eframe's web runner, WebGL through glow). It starts with the simulator and,
  in a Chromium-based browser, reaches a real KVM: its control interface over **WebHID** from a PC connected to it, or
  its module's control service over **Web Bluetooth** from a computer paired as one of its hosts (`odkvmctl::webio`; a
  small JS snippet keeps each link's reports until they are read and sends one write at a time, which Web Bluetooth
  needs). A banner offers *Connect over USB…* and *Connect over the wireless link…* (the browser's chooser, which needs
  the click), and *Back to the simulator*; a KVM the page was given before is taken again at the start, without
  asking. A KVM that goes away leaves the simulator in its place, with a line saying so. No files (but backups,
  below), tray, single copy or DDC/CI.
  - **Backups:** the Settings page's backup card without the backups folder: *Back up now* offers the backup to the
    browser's downloads (`webio::download`, `mirror::to_text`). The restore window (on a computer a window of its own,
    `show_viewport_immediate`; a canvas has no second window, so egui draws it inside the page) has no list there:
    *Restore from a file…* reads one picked in the browser's chooser (`webio::pick_file`, `UiCmd::MirrorInfoText`) and
    shows what restoring it changes on the right, as on a computer. The copy to
    undo a restore with goes to the downloads first; without it, no restore. A restore that makes the PC enumerate
    the KVM again (the absolute pointer, the gamepad) takes the device back as the new object WebHID gives it
    (`WebLink::reopen`; the page keeps its permission), as `HidTransport::reopen` does on a computer.
  - **Firmware** (0.1.76): the page names its release (`OPENDYN_FIRMWARE_URL`, a folder relative to the page:
    `kvm-rp2354.bin`, `kvm-module-esp32c3.bin`, `kvm-module-esp32.bin`, published beside the app's WebAssembly, so the
    two always change together). The app fetches it as it starts and keeps it in memory (`firmware::web`), taking only
    files of its own version; it stands in for a folder named `firmware`, the bundled firmware, so the Firmware page
    and the module's turn work as on a computer, over USB (WebHID). After the RP2354B's image the worker waits up to
    60 s for the KVM to come back (the browser keeps its permission: the KVM's USB identity has a serial number) and
    takes it again, so the module's firmware and the end of the update follow. A page that names no release (the
    simulator's) fetches nothing.
  - **Async:** WebHID and Web Bluetooth answer only once the page's event loop has run, so a request can't wait in a
    loop as on a computer. The client (`Client`), the transports and the worker's rounds (`run`, `command`, `refresh`,
    `take_events`) are written once with `maybe-async`: blocking on a computer (its `is_sync`), async in a browser,
    where the worker is a task on the page's event loop (`worker::spawn_web`) and waits are the browser's timers
    (`time::pause`). No lock on the shared state is held across a request.
  - **Stack:** the simulator's engine (about 220 KB) is on the heap (`SimTransport::engine`), and the browser's
    simulator is made once, outside the task, and parked while a real KVM is in use: copies of it on the 1 MB stack
    overflowed it.
  - The local settings live in the page's storage, and the page's address stands in for the environment
    (`?OPENDYN_SIM_BT=1&OPENDYN_SIM_HOP=1`, `OPENDYN_LANG=de`; `OPENDYN_SIM_BT=wireless` plays a Bluetooth host that
    must ask first, here and in the app). The product page (repository opendynkvm-web) builds it from here; nothing
    here depends on that repository.
- **macOS** (11 and later, 0.1.27 on; built and checked from Linux with `cargo clippy --target aarch64-apple-darwin`
  and a stand-in C compiler for hidapi's C, not yet run on a Mac): the control interface through hidapi's IOHIDManager
  backend; the screens from Quartz's display list in points (`Units::Logical`), each display's scaling from its mode's
  pixels per point, mirrors left out; the cursor from a Quartz event; placing it as above (§4.14); the tray icon in
  the menu bar (`tray-icon`, on the window's event-loop thread, so the window starts hidden in the tray and hides on
  close, as on Windows); start at login as a launch agent (`~/Library/LaunchAgents/org.opendynkvm.opendyn-kvm.plist`,
  `autostart::BUNDLE_ID`); the boot ROM's drive under `/Volumes`; the firmware in the app's `Contents/Resources`;
  DDC/CI as above (0.1.28).
- **Linux:** `software/odkvmctl/udev/90-opendyn-kvm-sound.rules` names the KVM's sound card (the USB ID database calls
  1209:0001 "pid.codes Test PID"), and `70-opendyn-kvm.rules` gives the logged-in user access to the control interface's
  hidraw node, to a switch box's (1209:0002, for direct mode) and to the graphics cards' I2C buses (PCI class 0x03, as
  ddcutil's rule) for DDC/CI; the packages install
  both, reload udev, and load `i2c-dev` (`modules-load.d`, and `modprobe` on install).
- **Installers** (`cargo xtask package`, files in `software/odkvmctl/packaging/`):
  - **Windows:** an NSIS installer for the current user (no administrator rights) to `%LOCALAPPDATA%\Programs\OpenDynKVM`:
    both programs, the icon, the licenses, a Start menu entry, an Apps entry with uninstaller, and the "Start with
    Windows" Run value (ticked by default, the same value the GUI's setting writes). It closes a running copy first.
    Not code-signed yet.
  - **Linux:** a `.deb` (written by xtask itself) and an `.rpm` (`rpmbuild`) with both programs, the menu entry, icons
    from 16 to 256 px and a scalable one, the udev rules (reloaded on install and removal),
    `modules-load.d/opendyn-kvm.conf` (`i2c-dev`) and the licenses. The binaries are built in a Debian 12 container
    (`build-env.sh`, podman or docker, the host's rustup toolchain mounted), so they need glibc 2.35 or later: Debian
    12, Ubuntu 22.04 and later. Built on Fedora 44 directly they would need glibc 2.43.
  - **macOS** (`cargo xtask package --macos`, on a Mac with Xcode's command line tools and the Rust targets
    `aarch64-apple-darwin`, `x86_64-apple-darwin`): `OpenDynKVM-<version>.dmg` with `OpenDynKVM.app`, both programs
    as universal binaries (`lipo`), the firmware and licenses in `Contents/Resources`, the icon as `AppIcon.icns`
    (PNGs of 16 to 1024 px), signed ad hoc (`codesign -s -`), not by an Apple developer ID nor notarized: a downloaded
    copy opens with *Open* from its context menu the first time, and macOS asks for the Accessibility permission again
    after each update (it sees a new app). `odkvmctl` lies in `Contents/MacOS`, for a link from `/usr/local/bin`.
  - **Window icon on Linux:** on Wayland the desktop takes it from the menu entry named after the app id
    (`opendyn-kvm.desktop`), as winit 0.30 doesn't send the window's own; X11 and Windows use the icon the window sets.
    `cargo xtask desktop [--remove]` installs the entry (for `target/debug/opendyn-kvm`) and the icons into
    `~/.local/share` for a development build.
  - Each package carries `THIRD-PARTY-LICENSES.txt`: the license texts of every crate compiled in (from
    `cargo metadata`, each distinct text once), and RMK's notice for `kvm-map`.
  - Each package carries the release's firmware: `cargo xtask package` runs `dist` into the same folder first, and
    puts `kvm-rp2354.bin`, `kvm-rp2354.uf2` and `kvm-first.uf2` into `/usr/share/opendyn-kvm/firmware` (Linux) or
    `firmware\` beside the programs (Windows). The window and `odkvmctl update` install it by default.
  - Tested: the `.deb` installed, ran and was removed in a Debian 12 container; the Windows installer installed and
    uninstalled silently under Wine, with the files, shortcut and registry values checked; the registry part of
    `odkvmctl::autostart` ran under Wine.

## 10. Build and test

**Toolchain:** rustup's stable Rust (1.99 at the time of writing) with the targets `thumbv8m.main-none-eabihf`,
`thumbv7em-none-eabihf`, `riscv32imc-unknown-none-elf` (the Bluetooth module), `riscv32imafc-unknown-none-elf` (the
ESP32-S31) and, for Windows builds from Linux, `x86_64-pc-windows-gnu` (MinGW-w64 linker). The module's and the
ESP32-S31's flash images need `espflash` (`cargo install espflash`, 4.7 or later). The macOS app builds on a Mac
(`aarch64-apple-darwin`, `x86_64-apple-darwin`; hidapi's C needs Apple's SDK); from Linux the host software is checked
for macOS with `cargo clippy -p odkvmctl --target aarch64-apple-darwin --bins`, with `CC_aarch64_apple_darwin` set to a
script that only writes the empty object its `-o` (or `-Fo`) names: nothing links. The same for `x86_64-apple-darwin`
(`CC_x86_64_apple_darwin`) checks the Intel Macs' DDC/CI path, which the Apple silicon build leaves out. On GitHub, the
workflows *macOS*, *Windows* and *Linux* (`.github/workflows/`, each started by hand: Actions → Run workflow) run `cargo
test` and a release build of the host software on that system, the binaries kept as the run's artifact (on the Mac
universal binaries of both Apple targets). *macOS* with *release* ticked also builds the `.dmg` and adds it to the draft
release of that commit (`cargo xtask release --upload`, §9).
- Each firmware directory pins its target in `.cargo/config.toml` and lists it in `rust-toolchain.toml`.
- A distribution `rustc` without these targets (Fedora's, for example) won't build the firmware: put `~/.cargo/bin`
  first in `PATH`, or call `~/.cargo/bin/cargo`.
- `rustfmt.toml` at the root sets 120 columns for all three workspaces.

```sh
cargo test                                             # shared crates + odkvmctl + xtask
cargo xtask dist                                       # all firmwares → dist/ (below; needs espflash)
cargo xtask package                                    # installers for odkvmctl / opendyn-kvm → dist/ (§9)
cargo run -p odkvmctl --bin odkvmctl -- --sim status   # CLI against the simulator
cargo run -p odkvmctl --bin opendyn-kvm -- --sim       # GUI against the simulator
cargo build -p odkvmctl --release --target x86_64-pc-windows-gnu
cargo xtask package --macos                            # on a Mac: OpenDynKVM-<version>.dmg → dist/ (§9)
(cd firmware/rp2354 && cargo build --release)          # flash: probe-rs (`cargo run`), or picotool over PC4 (0.12.0: PWR/SERVICE)
(cd firmware/esp32s31 && cargo build --release)        # the ESP32-S31 port, experimental (§4.15)
(cd firmware/at32f405 && cargo build --release)        # flash: probe-rs over SWD, or DFU (§4.9)
```

`cargo xtask dist` builds the AT32F405 firmware and the Bluetooth module's, then the RP2354B firmware with the
AT32F405's embedded and the module image's SHA-256, then the ESP32-S31 port with the AT32F405's, and writes to `dist/`:

| File | Use |
|---|---|
| `kvm-first.uf2` | blank board, or one with the partition table from before 0.1.51: copy onto the `RP2350` drive (PC4; 0.12.0: PWR/SERVICE); partition table + firmware in partition A, B's start erased |
| `kvm-rp2354.uf2` | board with the partition table: the ROM writes it into the partition that is not running |
| `kvm-rp2354.bin` | `odkvmctl update` |
| `kvm-esp32s31.bin` | `odkvmctl update` on the ESP32-S31 port (experimental, in no package or release) |
| `kvm-first-esp32s31.bin` | the same port on a blank chip, its flash from offset 0: `espflash write-bin 0x0` |
| `kvm-module-esp32c3.bin`, `kvm-module-esp32.bin` | the Bluetooth module's firmware for each chip as the host software streams it (`kvm_proto::modimage`); `odkvmctl update` sends the module's after `kvm-rp2354.bin` |
| `kvm-at32f405.bin` | AT32F405 flash image for DFU or SWD (normally the RP2354B programs the AT32F405s itself) |
| `kvm-esp32c3.bin`, `kvm-esp32.bin` | the Bluetooth module's flash from offset 0 (on the bench: `espflash write-bin 0x0`) |
| `pt.json` | the same partition table for `picotool partition create` |

The partition-table encoder is tested against a block made by `picotool partition create` (embassy-rp's test vector,
hash included).

**Test layers:**
1. **Unit tests** for everything in `crates/`: frame codec, ARQ under random corruption and restarts, HID parser
   against real descriptors (boot keyboard, NKRO keyboards, gaming mice with 16-bit axes, gamepads), normalization,
   hotkey timing, switching, Auto policy, descriptor-set builder, control handler.
2. **Simulator** for `odkvmctl`: every GUI page is drawn in both themes against it in a test. The ignored test
   `screenshots` renders them to images with a small software rasteriser
   (`OPENDYN_SHOTS=<dir> cargo test -p odkvmctl --bin opendyn-kvm -- --ignored screenshots`). With
   `OPENDYN_SIM_BT=1` the simulated KVM has the Bluetooth module, and the test adds a host with the input, the passkey
   banner and pairing; with `OPENDYN_SIM_BT=gave-up` the module is fitted but programming it gave up (*Try again*
   acts out programming it).
3. **Prototype (M1)** on a Pico 2 + AT-START-F405, wired as on the board, before the PCB is ordered (design.md §12).
4. **Board bring-up (M3)** with the built-in self-test (design.md §10).

## 11. Milestones, fallbacks

| | Scope | Exit criterion |
|---|---|---|
| **M0** ✓ | This plan; shared crates with tests; `odkvmctl` CLI + GUI on the simulator; both firmwares compiling with board init, link, USB device core and host driver | `cargo test` green, three builds green (2026-10-21: 80 tests; RP2354B 255 KB flash / 61 KB RAM, AT32F405 37 KB / 29 KB) |
| **M1** | Pico 2 + AT-START-F405: host driver enumerates a hub + keyboard + mouse; AT32F405 enumerates at HS with a descriptor set; reports flow end to end | latency measured ≤ 150 µs worst case added |
| **M2** | Mirrored + identity against the makers' configuration software; XInput pad | per-device result table in design.md §12 |
| **M3** | Rev-A board bring-up: power path, routers, LEDs, key, self-test, passthrough | self-test green, `fio` passthrough run |
| **M4** | Firmware update (A/B, AT32F405 SPI flashing), config storage, WebHID page | update from both PCs, rollback test. The firmware side is written (2026-10-21); verify the FLASH_UPDATE and ISP details marked unverified in §4.9 on the M1 prototype first |

**Fallback gates (C/C++):**
- **RP2354B host driver:** if our driver can't pass M1 within about two weeks of bench time, link TinyUSB's host stack
  (`hcd_rp2040.c` + `usbh` + hub) as a static C library behind the same port-task interface (via `cc` + `bindgen`).
  Only the USB host layer changes; everything in `crates/` stays.
- **AT32F405 USB:** if `embassy-usb-synopsys-otg` misbehaves on Artery's core (it was written against ST's and
  Espressif's dwc2 revisions), use TinyUSB's `dwc2` device driver the same way. `kvm-usbdev`'s request
  handling is transport-independent and survives.

## 12. Open items

Not built yet:
- **Vial:** every feature of vial-qmk is in (§4.11) but RGB, encoders and the pre-0.19 tapping flags. Macro text is
  typed through the host's keyboard layout (13 of them, ASCII only, as Vial's text is). The whole path is tested
  against vial-gui's request sequences, not yet against the app on hardware (M2); the custom keycodes' names are
  QMK's keyboard range as vial-gui reads it, not yet seen in the app.
- **Source hi-res wheels:** the normalized mouse offers a resolution multiplier, but source mice are read in detent
  mode for now.
- **Mapping on hardware** (hid_mapping.md, milestones 1–6): everything is tested in the engine and the simulator, not
  yet with real devices and games: the virtual gamepad (HID, XInput, over Bluetooth), calibration, a touch pad made a
  control with field overrides, which hosts subscribe to the Bluetooth gamepad.

Needed from outside:

- **Artery ISP protocol** (SPI framing of the ROM bootloader): §4.9 implements ST's AN4286 framing on that
  assumption; Artery's note would confirm it before M1 instead of during.
- **USB PID:** request one from pid.codes (open-source hardware) to replace the test PID `1209:0001`.
- **Measured power budget** (design.md §12 item 5): the whole 0.12.0 board under 1 W from the PWR port (2026-11-17), so
  `SELF_CURRENT_MA` is 200 mA; a reading with the front ports empty would narrow it. The warning itself is measured
  (§4.7).
- **WebHID page** (design.md §8) reuses `kvm-proto::ctrl` compiled to WebAssembly; after M4.
