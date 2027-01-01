# OpenDynKVM: specification

The requirements the design answers, then what the design delivers (board 0.21.0). How and why:
[design.md](design.md) (hardware) and [software.md](software.md) (firmware and host software). The one board built so
far, 0.12.0, differs where marked.

## Requirements

- **Ports:** four USB-C ports at the back, one per PC (PC1 to PC4), and four USB-A ports at the front (keyboard, mouse
  and two others).
- **Power:** from the PCs, with no power port of its own: any PC that is on keeps the KVM running.
- **USB:** USB 2.0, with gaming peripherals at up to 1000 Hz.
- **Persistent emulation:** every PC sees the keyboard, the mouse and the other peripherals as permanently connected,
  so switching adds no latency and nothing re-enumerates.
- **Switching:** a tactile key on the device, or a selectable key or key combination on the keyboard, which the KVM
  intercepts.

## What the design delivers

| | |
|---|---|
| **PC ports** | 4 × USB-C at the rear, in the order PC1, PC3, PC4, PC2. **PC1 and PC2:** USB 2.0 High-Speed; each sees a 4-port hub with the KVM's own composite device on it, always present, and the front ports in passthrough. **PC3 and PC4:** a Full-Speed device (the KVM's composite only: no hub, so no passthrough) on the second USB controller of the AT32F405 that serves PC1 / PC2; they also take a LINK video switch box instead of a PC ([design.md §1](design.md)) |
| **Power** | from any of the four PC ports, through three TPS2121 power muxes: PC1 first, then PC3, PC2, PC4; a preferred port can be set. A USB-C charger works on any port. 0.12.0: from PC1, PC2 or its PWR/SERVICE port ([design.md §6](design.md)) |
| **Power draw** | about 0.5 A from 5 V for the electronics, plus the peripherals, plus up to 0.71 A for each switch box the KVM powers. A PC's USB 2.0 port (500 mA) is not enough; a USB 3 port leaves about 0.4 A for the peripherals, a 3 A USB-C source about 2.5 A |
| **Front ports** | 4 × USB-A (Keyboard, Mouse, Aux 1, Aux 2; 0.12.0: three, Keyboard, Mouse and Other, which is Aux 2), each with its own current-limited 5 V switch (about 1.2 A). Keyboard, Mouse and Aux 2 have a 1:3 analog USB switch: to the KVM's host, or straight to PC1's or PC2's hub. Aux 1 is on the KVM's host only |
| **Port modes** | Normalized (the KVM's own keyboard and mouse), Mirrored (the device's HID interfaces, copied), Mirrored + identity (also its VID/PID and name), Passthrough (the real device, to PC1 or PC2: PC3 / PC4 have no hub) and Auto, which picks one per device ([design.md §4](design.md)) |
| **Switching time** | under 1 ms in the emulated modes; about 1 s in passthrough, where the device re-enumerates |
| **Added latency** | PC1 / PC2: about 0.1 ms on average (≈ 36 µs in the KVM + 0–125 µs until the PC's next High-Speed poll); PC3 / PC4: about 0.5 ms (a Full-Speed device, polled every 1 ms) ([software.md §3](software.md)) |
| **Report rate** | the device's own rate up to 1000 Hz in the emulated modes (the KVM's host runs at full speed, so an 8 kHz High-Speed mouse runs at 1000 Hz there); the device's full rate in passthrough |
| **Switching from** | the mechanical key (tap: next PC in the rear panel's order; long press: next profile), a hotkey (default: double-tap Scroll Lock, which no PC sees), the host software or its command line, a switch box's button |
| **Profiles** | 1 to 8, each setting the mode and routing of every device; out of the box *work* (all ports Auto) and *gaming* (all Passthrough) |
| **Keymap** | remapping on the KVM with Vial: 8 layers, mod-tap and layer-tap, one-shot modifiers, media and mouse keys, 16 macros ([software.md §4.11](software.md)) |
| **Monitors** | switch along over DDC/CI, sent by the host software from the PCs; with the optional LINK switch boxes, the video itself is switched (HDMI 2.1 or DisplayPort 1.4, [link-protocol.md](link-protocol.md)); no video passes through the KVM |
| **Screen hop** | one mouse across the PCs' screens: the KVM moves an absolute pointer and switches PCs at a screen edge, no software needed on the PCs ([software.md §4.14](software.md)) |
| **Wireless** (optional) | an ESP32-MINI-1 module that connects the keyboard and mouse to up to 4 Bluetooth hosts besides the PCs, and takes up to 4 Bluetooth keyboards, mice and pads: Bluetooth LE, and the PS5 controller over Classic ([design.md §16](design.md)). 0.12.0 has no module: an ESP32 or ESP32-C3 (LE only) board on a front port does the same |
| **DAC Share** (tried on a 0.12.0 board) | shared audio: a USB Audio Class 1 sound card (DAC) on a front port, best Aux 1, plays all four PCs at once (48 kHz stereo, 16 or 24 bits), each with its own volume; its microphone goes to one PC at a time. Off by default |
| **Standby** | dark LEDs and front ports off when no PC uses the KVM; a key press wakes the sleeping active PC |
| **Indicators** | an RGB LED per front port, one each for the left and right PCs (PC1 / PC3 and PC2 / PC4), and one in the key |
| **Firmware updates** | over USB from any PC, A/B with automatic rollback; first flash and recovery over PC4's port with only a cable and the pinhole (0.12.0: over PWR/SERVICE) ([design.md §10](design.md)) |
| **Host software** | Windows 10 and 11; Linux (Debian 12, Ubuntu 22.04 and later, Fedora, openSUSE); macOS; a browser version. In English, French, German, Norwegian Bokmål and Simplified Chinese |
| **Main parts** | RP2354B (USB host, switching logic), 2 × AT32F405 (a High-Speed device to PC1 / PC2 and a Full-Speed one to PC3 / PC4 each), 3 × USB2514B hub, 3 × TS3USB3031 1:3 switch, 2 × TS3USB221 service switch, 2 × TUSB320LAI CC controller, 3 × TPS2121 power mux ([design.md §5](design.md)) |
| **Board** | 120 × 80 mm, 4 layers, assembled on both sides by JLCPCB; only the key switch is plugged in by hand ([hardware/jlcpcb.md](hardware/jlcpcb.md)) |
