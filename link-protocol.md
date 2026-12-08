# OpenDynKVM link protocol

The protocol between the KVM and its extension devices: the Type A and Type B video switch boxes, custom user input
devices (button boxes, knobs, foot switches) and status displays (LED indicators, small text or pixel displays). Every
device is a USB device with one vendor HID interface, and the devices form a chain: each one's upstream port goes to
its master or to the device before it, its downstream port to the next one. The wire format lives in
`crates/kvm-proto/src/ext/` (`usb.rs` for the reports, `device.rs` for a device's side); the switch boxes' firmware is
`firmware/at32-box/`.

Status (2026-12-08): protocol version 1. The crate is implemented and tested on the host. The box firmware speaks
the device side and forwards down the chain; the KVM's AT32F405 firmware passes a box's reports between its middle
rear port and the RP2354B. The master (`kvm_proto::ext::master`, the switching in `kvm_core::boxes`) runs on the
RP2354B for chains on a middle rear port or a front port, and in the KVM software for a chain on a PC's own USB
(direct mode, `odkvmctl::direct`); the simulator plays chains on PC4's port and on Aux 2. None of it has run on
hardware yet. What is left: §12.

## 1. Physical layer

| | |
|---|---|
| Link | USB 2.0, one cable per hop. Full speed between devices and to the KVM; a box's Port A runs at high speed to a PC |
| Device side | a switch box's **Port A**: OTGHS1 of its AT32F405 (on-chip HS PHY, 12 MHz crystal). Always a USB device |
| Downstream | a switch box's **Port B**: OTGFS1 of its AT32F405 (PA11 / PA12, 48 MHz from the PLL). Always a USB host, for the next device only (no hubs) |
| Power | 5 V from the master's port: the KVM's middle rear ports source up to 0.71 A to a box (TPS259472A, switched on by the port's TUSB320LAI once the partner is a sink), as does a front port through an A-to-C cable. Each box takes VBUS on either port (TPS2121) and feeds the next box from the other (TPS2552, switched on by its TUSB320LAI once a sink is attached). Each box also has a power-only USB-C input (its own TPS2121 prefers it), and a box with a supply there feeds the boxes behind it. The KVM's 0.71 A powers about two boxes; a longer chain needs a supply every two or three boxes |

```
master ══USB══ Port A [box, hop 0] Port B ══USB══ Port A [box, hop 1] Port B ══USB══ Port A [box, hop 2]
```

**The master** is whatever the first device is plugged into:

| First device plugged into | Master | Path of the reports |
|---|---|---|
| a KVM's middle rear port (PC3 / PC4, board 0.21.0) | the RP2354B | the port's AT32F405 is the USB host (OTGFS1) and passes every report to the RP2354B and back untouched (`BoxReport`, software.md §6) |
| a KVM's front port, with an A-to-C cable | the RP2354B | its own USB host on that port |
| a PC | the KVM software | hidraw / WebHID, like the KVM's control interface |

The middle rear ports serve a PC as well: the AT32F405 is a USB device there until the RP2354B, from the port's CC
state, makes it a host (a sink attached), or a short discovery finds a box (a source attached that doesn't reset the
bus within 300 ms, `PortMode::Discover`).

## 2. Reports

Every device enumerates with VID:PID `1209:0002` (the pid.codes test PID next to the KVM's `0001`, until a PID is
allocated) and a serial number from its unique ID. The switch boxes call themselves **"OpenDynKVM Box (Type A)"** or
**"(Type B)"**. The one vendor HID interface is on the KVM control interface's usage page `0xFF4B`, usage `0x0002`
(the KVM's is `0x0001`), with 64-byte input and output reports at 1 ms, on interrupt IN and OUT endpoints.

`op u8 | id u8 | seg u8 | len u8 | data[60]`. A message longer than 60 bytes spans several reports with the same `op`
and `id`; `seg` counts them from 0 and has bit 7 set on the last. A reply has `op | 0x80` and the request's `id`. A
report out of sequence drops the message. A device sends every message whole: the reports of two messages never
interleave, so a `NOTIFY` waits until a reply's last report is out.

| `op` | Master → device | Device → master |
|---|---|---|
| `0x01` `INFO` | — | `proto` u8 (this protocol's version), `kind` u32, `fw_version` u32, `hw_rev` u8, `uid` 12: the device the master is plugged into |
| `0x02` `TRANSACT` | `hop` u8, `type` u8, payload: one request (§7) for the device `hop` steps down the chain | `RESULT`: `status` u8, `type` u8, payload: its reply |
| `0x03` `DFU` | `magic` u32 = `0x4C4F4144` ("LOAD") | `status` u8 (0 = going), then the device enters its ROM's DFU (§10) |
| `0x04` `NOTIFY` | never | unsolicited, `id` 0: `hop` u8, `flags` u8: the device at `hop` has something for the master (§5) |

`RESULT.status`: 0 ok (the reply follows), 1 no reply (a device on the way, or the one addressed, didn't answer in
time), 2 no device (the chain ends before `hop`), 3 bad request (malformed, or `hop` beyond 8), 4 busy. With a status
other than 0, `type` is 0 and there is no payload.

## 3. Hops and forwarding

A device is addressed by its **hop**: 0 is the device the master is plugged into, 1 the one behind it, and so on, up
to 8 (`MAX_HOPS`, so that a loop can't forward a request for ever). A device that gets a `TRANSACT`:

- **hop 0:** answers it itself (`kvm_proto::ext::Device`: its units, the event queue, `GET_INFO`, `GET_UNIT`, `POLL`);
- **hop > 0:** passes it to its downstream port with the hop one lower and returns the answer as it comes back. With
  nothing there, or a device that isn't a LINK device, it answers "no device" at once.

USB delivers each report exactly once on each hop (CRC, retries and data toggles in hardware), so there are no
sequence numbers and no reply cache. A master that gives up on a request and sends it again gets it
executed twice; every request is harmless to repeat (`VIDEO_SELECT` selects the same input again, `POLL`
acknowledges by event number).

**Time limits.** The master waits `reply_timeout_ms(hop)` = 25 + 15 × hop ms for an answer. A device that forwards
waits `reply_timeout_ms(hop − 1)` for the one behind it and then answers "no reply". Each hop's limit is below the one
before it, so every device on the way answers in time, and the master learns where the chain broke.

**One request at a time per chain.** The master waits for each answer before it sends the next request into the same
chain; a device reads its next request only once it has answered the last.

## 4. Discovery: the hop walk

The master asks hop 0, 1, 2, … for `GET_INFO` (in a `TRANSACT`) until an answer says "no device". Each device's
`INFO` names its kind, firmware and units; the master then asks `GET_UNIT` for each unit. It walks again from a hop
on:

- when a device's `STATUS.flags` has bit 4 set (its downstream port came or went), from the hop behind it;
- when a hop it knew answers "no device" or "no reply".

There are no addresses to hand out and nothing to release: a device's position is its hop, and the master knows
devices by their **unique ID** (12 bytes: the AT32F405's 96-bit UID; another MCU uses its own, zero-padded).
Everything the KVM remembers about a device (its name, which box input is which PC) is keyed by UID, so a box keeps
its settings wherever it sits in the chain.

## 5. Notifications

A device whose master has talked to it in the last 3 s sends `NOTIFY {hop 0, flags}` up its upstream port when it
has something the master hasn't fetched: queued events (`flags` bit 0), a video unit that changed on its own (bit 1), a
power fault that came or went (bit 2), its downstream port changed (bit 4). It repeats the `NOTIFY` every 100 ms
until a `POLL` takes the news. A device that gets a `NOTIFY` from its downstream port passes it up with `hop` one
higher, so the master knows whom to `POLL`.

This replaces polling every input device every 10 ms: the master polls every device once a second (to stay its
master), and at once after a `NOTIFY`. A box sends the `NOTIFY` for an input event straight away, the others within
5 ms.

## 6. Device model

A device consists of one to eight **units**, numbered from 0, which `GET_INFO` lists by type:

| Type | Code | Describes itself with (`UNIT_INFO`) | Driven by |
|---|---|---|---|
| Video switch | 1 | inputs (3), outputs (1), interface (1 = Type A, 2 = Type B), capability bits: EDID emulation, retrain pulse | `VIDEO_SELECT`, `VIDEO_GET`, `EDID_*` |
| Input | 2 | buttons, encoders, axes (counts) | events in `STATUS` |
| Indicator | 3 | RGB LEDs (count) | `LED_SET`, `LED_BRIGHTNESS` |
| Display | 4 | text columns × rows, pixel width × height × bits per pixel | `TEXT`, `PIXELS`, `CLEAR` |
| Vendor | `0x80`– | free | free (types `0x60`–`0x7F`) |

The switch boxes are three units each: video switch 0, input 1 (the side button), indicator 2 (the status LED). A
button box is a single input unit; a box with a small screen is a display and maybe an input.

**Polling and events.** The master sends `POLL {ack}` to every device at least every **1 s**, and to a device that
sends `NOTIFY` (§5) at once. The reply `STATUS {flags, first, events}` carries up to 16 queued events, numbered from
`first` (mod 256). The master's next `POLL` acknowledges with `ack` = `first` + the number it received, and the device
drops what is acknowledged. A lost reply therefore means a repeat, never a lost key-up.

| Event field | Size | |
|---|---|---|
| unit | 1 | |
| kind | 1 | 1 = button down, 2 = button up, 3 = encoder turned (value = detents, signed), 4 = axis (value = position) |
| index | 1 | which button / encoder / axis of the unit |
| value | 2 | signed, little-endian |

`STATUS.flags`: bit 0 more events queued, bit 1 a video unit changed state on its own (button, monitor plugged):
ask with `VIDEO_GET`, bit 2 a power fault (a USB-C port's switch tripped), bit 3 identify running, bit 4 the device on
this device's downstream port came or went: walk the chain behind it again (§4).

**A device without a master.** A box that no master has sent a request for 3 s works on its own: its button cycles the inputs
A → B → C, and its LED shows the input. With a master present, the button is only reported as an event, and the KVM
decides (for example, switching every box and the KVM itself together).

## 7. Messages

A `TRANSACT` (§3) carries one request as `type` and payload, its answer one reply the same way. Requests have bit 7 of
`type` clear; replies have it set.

| Type | Name | Payload | Reply |
|---|---|---|---|
| `0x04` | `GET_INFO` | — | `0x84 INFO` |
| `0x05` | `GET_UNIT` | `unit` u8 | `0x85 UNIT_INFO` |
| `0x06` | `POLL` | `ack` u8 | `0x86 STATUS` |
| `0x07` | `IDENTIFY` | `seconds` u8 (0 = stop) | `ACK`; the device blinks its indicator |
| `0x08` | `RESET` | — | `ACK`, then the device restarts |
| `0x10` | `VIDEO_SELECT` | `unit` u8, `input` u8 (`0xFF` = none), `retrain` u8 (0 never, 1 always, 2 auto: §9), `hpd_low` u8 (the HPD pulse in 10 ms; 0 = the box's default, 100 ms) | `0x90 VIDEO_STATE` |
| `0x11` | `VIDEO_GET` | `unit` u8 | `0x90 VIDEO_STATE` |
| `0x12` | `EDID_READ` | `unit` u8, `offset` u16 (< 512), `len` u8 (≤ 120) | `0x92 EDID_DATA` (the EDID the box serves) |
| `0x13` | `EDID_WRITE` | `unit` u8, `offset` u16 (< 512), data | `ACK`; the box serves it to its inputs as far as its blocks check (§9) |
| `0x14` | `EDID_LEARN` | `unit` u8 | `ACK`; the box reads its monitor's EDID again |
| `0x20` | `LED_SET` | `unit` u8, `first` u8, RGB triples | `ACK` |
| `0x21` | `LED_BRIGHTNESS` | `unit` u8, `level` u8 (0–255) | `ACK` |
| `0x22` | `TEXT` | `unit` u8, `col` u8, `row` u8, UTF-8 | `ACK` |
| `0x23` | `PIXELS` | `unit` u8, `x` u16, `y` u16, `w` u16, data (row-major, packed) | `ACK` |
| `0x24` | `CLEAR` | `unit` u8 | `ACK` |
| `0x81` | `ACK` | `status` u8: 0 ok, 1 malformed, 2 no such unit, 3 not supported, 4 busy, 5 out of range | |
| `0x84` | `INFO` | `proto` u8, `kind` u32, `fw_version` u32, `hw_rev` u8, `uid` 12, `units` u8, unit types (`units` bytes) | |
| `0x85` | `UNIT_INFO` | `unit` u8, `type` u8, then per type: video `inputs` u8, `outputs` u8, `interface` u8, `caps` u8; input `buttons` u8, `encoders` u8, `axes` u8; indicator `leds` u8; display `cols` u8, `rows` u8, `width` u16, `height` u16, `bpp` u8 | |
| `0x86` | `STATUS` | `flags` u8, `first` u8, events (5 bytes each, ≤ 16) | |
| `0x90` | `VIDEO_STATE` | `unit` u8, `input` u8 (`0xFF` none), `monitor` u8 (1 = the monitor's HPD is high), `edid_blocks` u8 (EDID blocks served, 0 = none), `edid_cut` u8 (1 = the monitor's EDID is longer, or a later block bad: served cut, §9), `inputs_hpd` u8 (bit n: input n sees HPD high), `link` u8 (0 unknown, 1 locked, 2 no signal), `modes` 3 × u8 (by input: 0 unknown, 1 TMDS, 2 TMDS scrambled, 3 FRL) | |
| `0x92` | `EDID_DATA` | `unit` u8, `offset` u16, data | |

`kind` is `vendor << 16 | product`. Vendor 1 is OpenDynKVM; its products: 1 = Type B switch box, 2 = Type A switch
box. `fw_version` is the format of `kvm_proto::version_u32`.

## 8. Timing budget

At full speed, an interrupt endpoint moves one 64-byte report per 1 ms frame each way, and every hop adds one OUT and
one IN transfer.

| | |
|---|---|
| `TRANSACT` to hop 0 (`POLL` and `STATUS`, one report each way) | 1–2 ms |
| each further hop | + about 2 ms |
| `VIDEO_SELECT` to the third box (hop 2) | about 6–8 ms |
| an input event at hop 2 to the master: `NOTIFY` up, then `POLL` and `STATUS` | about 3 ms + 6 ms |
| 512-byte EDID in 120-byte `EDID_READ`s (5 requests, 3 reports each answer) | about 16 ms at hop 0 |

The reports of the box's Port A run at high speed to a PC (1 ms intervals are the HID class's floor either way).

## 9. Video switching

`VIDEO_SELECT.retrain` says whether the newly selected input's HPD is pulsed, so that its source reads the EDID and
sets the link up afresh (extensions_plan.md §8.1): `never`, `always`, or `auto` (the box decides). The KVM sends
`auto` for a box whose setting has retrain on, `never` otherwise. `hpd_low` sets the pulse (some sources need more
than 100 ms to take a low for an unplug); the box keeps the last one for its own pulses (the button, a monitor
plugged in). The pulse:

- **Type B box:** the muxes' `EN` goes low (every input's HPD falls to 0 V through its 100 kΩ), it waits 100 ms
  (a Type B source reads a low of 100 ms or more as an unplug), selects the input and raises `EN`. The newly
  selected PC sees a clean rising HPD and trains the link through the muxes and the redriver (a linear PI3DPX1203B,
  transparent to link training; it sleeps through `PRSNT#` while no input is selected or no monitor is there, and
  wakes on the monitor's raw HPD edge).
- **Type A box:** the box drives each PC's HPD itself. It holds every input's HPD high once a monitor EDID is cached,
  and serves that EDID on the inputs that don't have the monitor (I2C1–3). On a switch it turns off the I2C slave of
  the input that now has the monitor, resets the redriver (the PI3HDX12311's HPD low for 5 ms, which clears the SCDC
  state it snooped: the last PC's TMDS clock ratio), selects the input, and pulses that input's HPD low for `hpd_low`.
  That makes the PC rewrite the monitor's SCDC registers through the muxes (and, on HDMI 2.1, train its FRL link with
  the monitor). Inputs that lost the monitor keep HPD high and get the cached EDID. A box without
  power, or with its AT32 in reset, shows every PC a low HPD: each HPD FET's gate is pulled up from that PC's own
  +5 V, and the AT32 asserts HPD by pulling the gate low (output low) and releases it by going to input.

Without a pulse (`never` on Type B) the box only changes the muxes, for a monitor that copes without a new link
training. **A Type A box pulses on every switch, whatever `retrain` says.** A PC whose input doesn't have the monitor
writes its SCDC registers (scrambling and clock ratio, HDMI 2.0; the FRL rate, HDMI 2.1) to the box, which doesn't
answer them, so after a switch without a pulse neither the monitor nor the redriver is set up for its mode: a black
screen above 4K30. Once the box answers SCDC for those inputs and knows their modes (`VIDEO_STATE.modes`), `auto` can
switch a TMDS input without a pulse (the box writes the recorded SCDC settings to the monitor itself, with the muxes
off; the redriver's listener hears them), while FRL inputs keep the pulse: an FRL link is trained by the source.

**Type A EDID.** The box serves up to four blocks (512 bytes): blocks 0 and 1 at 0x50, blocks 2 and 3 through the
E-DDC segment pointer (0x30), which it answers too. It reads the monitor's the same way, as many blocks as the base
block's byte 126 declares, or block 1's HDMI Forum EDID Extension Override Data Block (HF-EEODB) where there is one.
An EDID longer than four blocks, or one whose later block never reads back right, is served cut: byte 126 and the
HF-EEODB count are lowered to the blocks served and the checksums fixed (`kvm_proto::ext::edid::fit`), so a source is
never told about a block it can't read; `VIDEO_STATE.edid_cut` says so. The box reads the monitor's EDID again when
the monitor's HPD rises (and on `EDID_LEARN`); when what it serves changes, the inputs without the monitor get an HPD
pulse too, so their PCs read it again. An `EDID_WRITE` doesn't pulse: the master writes in pieces, and the box serves
the blocks as far as they check after each.

`VIDEO_STATE.link` (the monitor's SCDC status after a switch) and `modes` are reported as unknown until the box reads
them.

## 10. Firmware updates

**Over USB, from a PC only.** The LINK protocol has no update path: no message makes a device run anything but its
application, and `DFU` is never forwarded. A box behind another box, or on the KVM, is unplugged and connected to a PC
to be updated. A box is updated through the AT32F405 ROM's USB DFU on its Port A (OTGHS1, with the 12 MHz crystal;
to be verified on the bench, scratch/4USB.md §8 risk 3). The ways in:

- `DFU` on its USB interface (§2): the box acknowledges, leaves USB, and jumps to the ROM;
- the button held at power-up (the same jump, before anything else starts);
- the BOOT0 pad held high at power-up, for a chip whose application is gone. SWD on the Tag-Connect pads is the
  factory path.

The KVM software flashes the image with DFU and then power-cycles or resets the box.

## 11. Other LINK devices

Any MCU with a USB device port can be a LINK device: the §2 interface, `INFO`, and the §6–§7 requests for its units.
One without a USB host port must be the last in the chain; one with a host port forwards (§3) and notifies (§5) as the
switch boxes do. On a PC, a udev rule like the KVM's (by VID:PID `1209:0002`) gives the logged-in user the hidraw
node, and browsers can open it with WebHID (usage page `0xFF4B`, usage 2).

## 12. To do

Done (firmware and software 0.1.68): the shared master (the hop walk, `POLL`, a table from UID to hop and units),
the RP2354B's middle ports (TUSB320LAI over I2C: Try.SNK, the role swap, `PortMode` and the sink gates,
scratch/4USB.md §3.3) and front ports (`1209:0002` on Hub-0), the switching (every video unit follows the KVM, the
side button switches it, the LED takes the host's colour), per-box settings (which input is which host, default
A = PC1, B = PC2, C = PC3; retrain), the control requests `GetBox` / `BoxSelect` / `BoxIdentify` and the
`BoxesChanged` event (control protocol 17), and the KVM software's direct mode (usage page `0xFF4B` / usage 2, the
udev rule for `1209:0002`).

Still to do:
- **Input devices** (button boxes, knobs): per device UID, its controls' actions, into the hotkey engine as a new
  input source.
- **Control protocol.** Renaming a box, mapping its inputs, reading the monitor's EDID through it; the HPD pulse
  length per box (`VIDEO_SELECT.hpd_low`, the KVM sends 0 = the box's default); `VIDEO_STATE`'s `edid_cut`, `link`
  and `modes` into `BoxVideo` and the UI.
- **Type A SCDC** for the inputs without the monitor: an SCDC slave at 0x54 (own address 2 masked to 0x50–0x57, 0x30
  on own address 1) that records each PC's TMDS configuration and FRL rate (`VIDEO_STATE.modes`), switching TMDS
  inputs without a pulse (§9), the monitor's SCDC status read after a switch (`VIDEO_STATE.link`, a longer pulse when
  it doesn't lock). FRL link training against the box itself: behind a flag, after bench tests.
- **Indicator colours** of their own per box (now the host's colour, at the KVM's brightness).
- **Flashing a box** from `odkvmctl` with `DFU` and the ROM's DFU protocol.

## 13. Versions

`INFO.proto` (both the USB `INFO` and the `GET_INFO` reply) carries `kvm_proto::ext::PROTOCOL_VERSION` (2), one
version for the reports and the messages alike. A master uses only devices that report its own version, and shows any
other as incompatible. Version 2 (2026-12-09): `VIDEO_SELECT`'s `retrain` policy and `hpd_low`, `VIDEO_STATE`'s
`edid_blocks` / `edid_cut` / `link` / `modes`, EDIDs of up to four blocks.
