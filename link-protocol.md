# OpenDynKVM link protocol

The protocol on the KVM's rear USB-C **LINK** port (board 0.20.0, `J1801`) and on the extension boxes' two USB-C
ports. It connects one master to extension devices: the Type A and Type B video switch boxes, custom user input
devices (button boxes, knobs, foot switches) and status displays (LED indicators, small text or pixel displays). The
master is the KVM, or a switch box plugged into a PC's USB port, which the KVM software then drives over USB (§11).
The wire format lives in `crates/kvm-proto/src/ext/` (`usb.rs` for the USB side); the boxes' firmware is
`firmware/at32-box/`.

Status (2026-12-01): protocol version 1, USB bridge version 1. The crate is implemented and tested on the host. The
box firmware speaks the device side and, in USB mode, the master side; it builds but hasn't run on hardware yet. The
KVM's master side and the KVM software's USB side are not written yet (§12).

## 1. Physical layer

| | |
|---|---|
| Medium | RS-485, half duplex, on the USB-C cable's data pair: D+ (A6/B6) = A, D− (A7/B7) = B, both rows shorted for reversibility |
| Transceiver | TI THVD1406 at every node, automatic direction: a low on `D` drives the bus, a high is driven briefly and then left to the bias, so no node needs a direction pin and a node never hears itself |
| Bias | every node: A 2.2 kΩ to 3.3 V, B 2.2 kΩ to GND; no 120 Ω terminators (a few metres at this speed are electrically short) |
| UART | 8N1 at **250 000 baud** (THVD1406: up to 500 kbit/s). AT32F405: USART2 on PA2/PA3, 72 MHz / 288 exactly. RP2354B: UART1 on GPIO4/5 |
| Power | VBUS 5 V from the KVM (TPS25947 eFuse, 0.71 A) or from a PC on a box's port A in USB mode. Each box takes VBUS on either port (TPS2121) and feeds the next box from the other (TPS2552, switched on by its TUSB320LAI once a sink is attached). The KVM's LINK is a source only: a TUSB320LAI puts Rp on CC and switches the eFuse on only while a sink (a box's Rd) is attached, so a PC plugged in by mistake gets no 5 V. Each box also has a power-only USB-C input (no data lines; its own TPS2121 prefers it to the chain's power), and a box with a supply there feeds the boxes behind it. The KVM's 0.71 A powers about two boxes, and the voltage drop along a chain fed from one end leaves the third box at about 4.5 V, so a longer chain needs a supply every two or three boxes. Power never goes into a LINK port: a charger's D+/D- (BC1.2 shorts them) would short the bus |

**One bus, not a chain of links.** A box bridges its port A to its port B (TS3USB221, `BUS_SEL` high) and taps the
bridged pair with its own transceiver. Electrically the whole chain is one multi-drop segment, so frames need
addresses, but no node ever forwards anything.

**Modes of a box.** At power-up `BUS_SEL` is low (its pull-down), so port A is on the AT32F405's USB pins:

- If port A plainly carries the LINK bus (D+ held high and D− low by the far end's 2.2 kΩ bias, against the chip's
  ~40 kΩ pull-ups), the box raises `BUS_SEL` at once: **link mode**, a device on the bus.
- Otherwise the box connects as a USB device and waits up to 300 ms for a host's bus reset. If one comes, it stays
  in **USB mode** (§11) with `BUS_SEL` low: master of the bus behind its port B. If none comes (nothing on port A, a
  charger), it disconnects and goes to link mode.

**Known limitation.** While a box's `BUS_SEL` is low (up to 300 ms after power-up, a blank chip, its ROM's DFU, USB
mode), port A is on its USB pins, and every device behind it is off any bus that comes in on that port A. The master
tolerates devices that appear late (§5).

## 2. Frames

```
on the wire:   COBS( dst | src | ctl | type | payload ... | crc16 ) 0x00
```

| Field | Size | |
|---|---|---|
| `dst` | 1 | destination address (§3) |
| `src` | 1 | sender's address |
| `ctl` | 1 | bits 0–3: sequence number of the request (a reply echoes it); bit 7: this is a reply; bits 4–6: 0 |
| `type` | 1 | message type (§7) |
| payload | 0–128 | per type, little-endian |
| `crc16` | 2 | CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF) over `dst` to the end of the payload, little-endian |

- Frames are COBS-encoded and end in a `0x00` delimiter, the only zero byte on the wire. A receiver drops
  everything up to a `0x00`, decodes, checks the CRC and drops a frame that fails. This also makes resynchronising
  after noise, a collision or a box that powers up mid-frame free.
- Largest frame: 4 + 128 + 2 = 134 bytes raw, 136 on the wire (5.4 ms at 250 kbaud).
- A node ignores frames whose `dst` is neither its address nor broadcast.

## 3. Addresses

| Address | Meaning |
|---|---|
| `0x00` | the master (the KVM, or a box in USB mode) |
| `0x01`–`0x7D` | devices, handed out by the master (`ASSIGN`) |
| `0x7E` | every device that has no address yet. It answers only `DISCOVER` and an `ASSIGN` that names its UID |
| `0xFF` | broadcast: no device answers, except `DISCOVER` (slotted) |

Addresses are not stable across power cycles. The master knows devices by their **unique ID**: 12 bytes (the AT32F405's
96-bit UID; another MCU uses its own, zero-padded). Everything the KVM remembers about a device (its name, which box
input is which PC) is keyed by UID.

## 4. Transactions

- Only the master starts a transaction. A request to a device's address gets exactly one reply (data, `ACK` or an
  error `ACK`) with the same sequence number. Broadcasts get none, except `DISCOVER`.
- A device starts its reply within **2 ms** of the request's delimiter. The master waits **8 ms** for a whole reply,
  and then retries up to twice with the **same** sequence number.
- A device caches its last reply. A request with the sequence number it has just answered is not executed again:
  the cached reply is sent once more. Every command therefore takes effect exactly once, even when a reply is lost.
- The master advances the sequence number (mod 16) per device for every new request.

## 5. Discovery

A device has an address once the master has found its UID by a prefix search, the way 1-Wire's search works but
with random reply slots:

1. The master broadcasts `DISCOVER {prefix_len, prefix}`: "every device without an address whose UID starts with
   these `prefix_len` bits, answer".
2. Each such device answers `HELLO {uid, kind, fw_version, proto}` from address `0x7E`, starting in a random slot
   `s` of **8 slots of 1.5 ms** after the request's delimiter (a `HELLO` takes about 1.1 ms). The master listens
   for 13 ms.
3. The master hands out an address with `ASSIGN {uid, addr}` to `0x7E` for every clean `HELLO`. Only the device with
   that UID takes it, and it acknowledges from its new address.
4. Line activity without a clean frame (CRC errors, framing errors, bytes without a delimiter) means two devices
   chose the same slot. The master then repeats steps 1–3 with the prefix one bit longer, once ending in 0 and once
   in 1 (depth first).
5. Silence means no device without an address is left under that prefix.

The master runs a full search at start-up, after broadcasting `RELEASE` so that every device starts without an
address, and then repeats a 0-bit `DISCOVER` every second to pick up devices that are plugged in later. With 8 slots,
two to four devices almost always resolve in the first round. The worst case is 96 levels, bounded by the number of
devices.

A device returns to `0x7E` on `RELEASE`, on power-up, and when no frame has been addressed to it for **3 s** (the
master polls every device at least once a second, §6).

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

**Polling and events.** The master sends `POLL {ack}` to every device: at least every 1 s, every **10 ms** for
devices that have an input unit. The reply `STATUS {flags, first, events}` carries up to 16 queued events, numbered
from `first` (mod 256). The master's next `POLL` acknowledges with `ack` = `first` + the number it received, and the
device drops what is acknowledged. A lost reply therefore means a repeat, never a lost key-up.

| Event field | Size | |
|---|---|---|
| unit | 1 | |
| kind | 1 | 1 = button down, 2 = button up, 3 = encoder turned (value = detents, signed), 4 = axis (value = position) |
| index | 1 | which button / encoder / axis of the unit |
| value | 2 | signed, little-endian |

`STATUS.flags`: bit 0 more events queued, bit 1 a video unit changed state on its own (button, monitor plugged):
ask with `VIDEO_GET`, bit 2 a power fault (a USB-C port's switch tripped), bit 3 identify running.

**A device without a master.** A box that has not been polled for 3 s works on its own: its button cycles the inputs
A → B → C, and its LED shows the input. With a master present, the button is only reported as an event, and the KVM
decides (for example, switching every box and the KVM itself together).

## 7. Messages

Requests have bit 7 of `type` clear; replies have it set.

| Type | Name | Payload | Reply |
|---|---|---|---|
| `0x01` | `DISCOVER` (bcast) | `prefix_len` u8 (0–96), `prefix` 12 bytes (bits beyond `prefix_len` are 0) | `0x82 HELLO`, slotted |
| `0x02` | `ASSIGN` (to `0x7E`) | `uid` 12, `addr` u8 | `0x81 ACK` from `addr` |
| `0x03` | `RELEASE` | — | `ACK` (none when broadcast) |
| `0x04` | `GET_INFO` | — | `0x84 INFO` |
| `0x05` | `GET_UNIT` | `unit` u8 | `0x85 UNIT_INFO` |
| `0x06` | `POLL` | `ack` u8 | `0x86 STATUS` |
| `0x07` | `IDENTIFY` | `seconds` u8 (0 = stop) | `ACK`; the device blinks its indicator |
| `0x08` | `RESET` | — | `ACK`, then the device restarts |
| `0x10` | `VIDEO_SELECT` | `unit` u8, `input` u8 (`0xFF` = none), `flags` u8 (bit 0: retrain pulse) | `0x90 VIDEO_STATE` |
| `0x11` | `VIDEO_GET` | `unit` u8 | `0x90 VIDEO_STATE` |
| `0x12` | `EDID_READ` | `unit` u8, `offset` u16, `len` u8 (≤ 128) | `0x92 EDID_DATA` |
| `0x13` | `EDID_WRITE` | `unit` u8, `offset` u16, data | `ACK` (the EDID the box serves to its inputs) |
| `0x14` | `EDID_LEARN` | `unit` u8 | `ACK`; the box reads its monitor's EDID again |
| `0x20` | `LED_SET` | `unit` u8, `first` u8, RGB triples | `ACK` |
| `0x21` | `LED_BRIGHTNESS` | `unit` u8, `level` u8 (0–255) | `ACK` |
| `0x22` | `TEXT` | `unit` u8, `col` u8, `row` u8, UTF-8 | `ACK` |
| `0x23` | `PIXELS` | `unit` u8, `x` u16, `y` u16, `w` u16, data (row-major, packed) | `ACK` |
| `0x24` | `CLEAR` | `unit` u8 | `ACK` |
| `0x81` | `ACK` | `status` u8: 0 ok, 1 malformed, 2 no such unit, 3 not supported, 4 busy, 5 out of range | |
| `0x82` | `HELLO` | `uid` 12, `kind` u32, `fw_version` u32, `proto` u8 | |
| `0x84` | `INFO` | `proto` u8, `kind` u32, `fw_version` u32, `hw_rev` u8, `uid` 12, `units` u8, unit types (`units` bytes) | |
| `0x85` | `UNIT_INFO` | `unit` u8, `type` u8, then per type: video `inputs` u8, `outputs` u8, `interface` u8, `caps` u8; input `buttons` u8, `encoders` u8, `axes` u8; indicator `leds` u8; display `cols` u8, `rows` u8, `width` u16, `height` u16, `bpp` u8 | |
| `0x86` | `STATUS` | `flags` u8, `first` u8, events (5 bytes each, ≤ 16) | |
| `0x90` | `VIDEO_STATE` | `unit` u8, `input` u8 (`0xFF` none), `monitor` u8 (1 = the monitor's HPD is high), `edid` u8 (1 = an EDID is cached), `inputs_hpd` u8 (bit n: input n sees HPD high) | |
| `0x92` | `EDID_DATA` | `unit` u8, `offset` u16, data | |

`kind` is `vendor << 16 | product`. Vendor 1 is OpenDynKVM; its products: 1 = Type B switch box, 2 = Type A switch
box. `fw_version` is the format of `kvm_proto::version_u32`.

## 8. Timing budget

| | at 250 kbaud |
|---|---|
| `POLL` request (8 bytes on the wire) + `STATUS` with no events (9 bytes) + turnaround | ≈ 0.9 ms |
| `STATUS` with 16 events (89 bytes) | ≈ 3.7 ms |
| Polling 4 input devices every 10 ms | ≈ 36 % of the bus |
| `DISCOVER` round | 13 ms |
| 256-byte EDID in 128-byte reads | ≈ 12 ms |

## 9. Video switching

`VIDEO_SELECT` with the retrain flag runs the sequence of extensions_plan.md §8.1:

- **Type B box:** the muxes' `EN` goes low (every input's HPD falls to 0 V through its 100 kΩ), it waits 100 ms
  (a Type B source reads a low of 100 ms or more as an unplug), selects the input and raises `EN`. The newly
  selected PC sees a clean rising HPD and trains the link through the muxes and the redriver (a linear PI3DPX1203B,
  transparent to link training; it sleeps through `PRSNT#` while no input is selected or no monitor is there, and
  wakes on the monitor's raw HPD edge).
- **Type A box:** the box drives each PC's HPD itself. It holds every input's HPD high once a monitor EDID is cached,
  and serves that EDID on the inputs that don't have the monitor (I2C1–3). On a switch it turns off the I2C slave of
  the input that now has the monitor, resets the redriver (the PI3HDX12311's HPD low for 5 ms, which clears the SCDC
  state it snooped: the last PC's TMDS clock ratio), selects the input, and pulses that input's HPD low for 100 ms. That makes the PC rewrite the monitor's SCDC
  registers through the muxes. Inputs that lost the monitor keep HPD high and get the cached EDID. A box without
  power, or with its AT32 in reset, shows every PC a low HPD: each HPD FET's gate is pulled up from that PC's own
  +5 V, and the AT32 asserts HPD by pulling the gate low (output low) and releases it by going to input.

Without the flag, the box only changes the muxes (for a monitor that copes without a new link training).

## 10. Firmware updates

**Over USB only.** The LINK protocol has no update path: no message makes a device run anything but its application.
A box is updated through the AT32F405 ROM's USB DFU (crystal-less, on OTGFS1), on its port A. The ways in:

- in USB mode, `DFU` on its USB interface (§11): the box acknowledges, leaves USB, and jumps to the ROM with
  `BUS_SEL` still low;
- the button held at power-up (the same jump, before anything else starts);
- the BOOT0 pad held high at power-up, for a chip whose application is gone. SWD on the Tag-Connect pads is the
  factory path.

The KVM software flashes the image with DFU and then power-cycles or resets the box.

## 11. USB mode: a box as master

With a PC on its port A (§1) the box enumerates as **"OpenDynKVM Box (Type A)"** or **"(Type B)"**: VID:PID
`1209:0002` (the pid.codes test PID next to the KVM's `0001`, until a PID is allocated), serial number = its UID in
hex. It has one vendor HID interface on the KVM control interface's usage page `0xFF4B`, usage `0x0002` (the KVM's is
`0x0001`), with 64-byte input and output reports at 1 ms. The box takes its 5 V from the PC and feeds the boxes behind
its port B as usual.

**Reports.** `op u8 | id u8 | seg u8 | len u8 | data[60]`. A message longer than 60 bytes spans several reports with
the same `op` and `id`; `seg` counts them from 0 and has bit 7 set on the last. A reply has `op | 0x80` and the
request's `id`. A report out of sequence drops the message; the host asks again.

| `op` | Request | Reply |
|---|---|---|
| `0x01` `INFO` | — | `proto` u8 (LINK protocol), `bridge` u8, `kind` u32, `fw_version` u32, `hw_rev` u8, `uid` 12 |
| `0x02` `TRANSACT` | one LINK request: `dst` u8, `type` u8, payload | `RESULT`: `status` u8, `count` u8, then per reply `len` u8, `src` u8, `type` u8, payload |
| `0x03` `DFU` | `magic` u32 = `0x4C4F4144` ("LOAD") | `status` u8 (0 = going), then the box enters the ROM's DFU (§10) |

`RESULT.status`: 0 ok, 1 no reply (after the retries), 2 collision (a `DISCOVER` whose window had line activity
without a clean frame; the clean `HELLO`s still follow), 3 bad request, 4 busy.

**What the box does with a `TRANSACT`.** The box is the master (`0x00`) of the bus behind its port B, and the host
software runs discovery, polling and switching exactly as the KVM would (§5–§9), one `TRANSACT` per request:

- To a device address, or to `0x7E` (`ASSIGN`): the box fills in `src`, its own sequence number per address, and
  the CRC. It sends the frame, waits 8 ms for the reply, and retries twice with the same sequence number (§4).
- `DISCOVER` to `0xFF`: sent once, then the box listens for 13 ms and returns every clean `HELLO` it heard, with
  status 2 if it also saw a collision.
- Other broadcasts: sent once, nothing awaited, status 0.
- To `0x00`: the box's **own** units. It answers through the same device logic as on the bus (the reply cache, the
  event queue, `GET_INFO`, `GET_UNIT`, `POLL`), so the host software treats the box like any other device on the
  chain, at address `0x00`. Like a device on the bus, the box works on its own (button, LED) when the host hasn't
  talked to it for 3 s.

On the Linux side, a udev rule like the KVM's (by VID:PID `1209:0002`) gives the logged-in user the hidraw node, and
browsers can open it with WebHID (usage page `0xFF4B`, usage 2).

## 12. KVM side and KVM software (to do)

- **UART.** The LINK uses GPIO4/5 (UART1 TX/RX), but the firmware's text log already uses UART1 TX on GPIO36. A
  pin can only take one peripheral output, so one of them moves to a PIO UART. The log is the simpler one: it is
  TX-only.
- **Master task.** Discovery (§5) at start-up and every second, `POLL` per §6, and a table from UID to address,
  units and state. Events go to the hotkey engine as a new input source. The switch engine sends `VIDEO_SELECT` to
  every video unit when it switches.
- **Settings.** Per box UID: which box input is which KVM PC (default A = PC1, B = PC2, C = unused), whether to
  retrain, the indicator colours. Per input device UID: its controls' actions.
- **Control protocol.** The host software sees the chain through new control requests (list devices, rename, map
  inputs, read an EDID). This is a protocol version bump on both sides (strict, no compatibility path).
- **KVM software, USB mode.** `odkvmctl` finds boxes by usage page `0xFF4B` / usage 2 (as it finds the KVM by usage
  1), runs the master logic of §5–§9 over `TRANSACT` (`kvm_proto::ext::search` is the prefix search, shared with the
  KVM), and flashes a box with `DFU` and the ROM's DFU protocol. It also needs a udev rule for `1209:0002`.

## 13. Versions

`HELLO.proto` and `INFO.proto` carry `kvm_proto::ext::PROTOCOL_VERSION` (1), and the USB `INFO` also carries
`kvm_proto::ext::usb::BRIDGE_VERSION` (1). The master does not use a device that reports another version, beyond
assigning it an address and showing it as incompatible; the KVM software uses a box in USB mode only when both
versions match its own.
