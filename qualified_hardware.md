# Qualified hardware

Peripherals and hosts that have been tried with the KVM, by hardware type. "Passthrough" means the device's own
USB descriptors reach the host; "normalized" means the KVM re-presents it as a standard device
([software.md](software.md)). Entries are what was observed on the bench; anything not listed is untested, not
unsupported.

| Symbol | Meaning |
|---|---|
| ✅ | Works |
| ⚠️ | Works, with a limit described in the notes |
| ❔ | Untested |
| ➖ | Not applicable |

Bluetooth devices are always normalized. The two module variants differ: the ESP32 module speaks Bluetooth
Classic and BLE, the ESP32-C3 module BLE only.

## Gamepads

| Device | Connection | Passthrough | Normalized | Notes |
|---|---|---|---|---|
| Microsoft Xbox 360 wireless receiver + gamepad | USB receiver | ✅ | ✅ | One controller at most |
| Sony PS5 controller (DualSense) | USB cable | ✅ | ✅ | Rumble not tested in normalized mode |
| Sony PS5 controller (DualSense) | Bluetooth | ➖ | ✅ | ESP32 module (Bluetooth Classic) only, not the ESP32-C3 (BLE) variant. No rumble, no audio |

## Mice

| Device | Connection | Passthrough | Normalized | Notes |
|---|---|---|---|---|
| Logitech MX518 | USB cable | ✅ | ✅ | |
| Logitech G502X Lightspeed | USB receiver | ✅ | ✅ | |
| Logitech Pebble M350s | Bluetooth (BLE) | ➖ | ✅ | |

## Keyboards

| Device | Connection | Passthrough | Normalized | Notes |
|---|---|---|---|---|
| Glorious GMMK 3 (100%) | USB cable | ✅ | ✅ | |
| Logitech K120 | USB cable | ✅ | ✅ | |
| Logitech K380s | Bluetooth (BLE) | ➖ | ✅ | |

## Sound cards (DAC Share)

DAC Share takes a USB Audio Class 1 card with a 48 kHz format of 16 or 24 bits. The PCs' sound is mixed and played on it, and
its microphone goes to the PCs.

| Device | Connection | Playback | Microphone | Notes |
|---|---|---|---|---|
| Creative Sound Blaster G8 | USB cable, its **USB-1** port | ✅ 48 kHz, 24-bit stereo (2,304 kbit/s) | ❔ | Since 0.2.2; the port has 24 bits only. If it plays nothing, unplug both of its USB cables for some seconds: it also takes power from USB-1 |
| Creative Sound Blaster G8 | USB cable, its **USB-2** port | ✅ 48 kHz, 16-bit stereo (1,536 kbit/s) | ✅ 48 kHz, 16-bit mono (768 kbit/s) | Tried on Aux 2, with macOS, Windows 11 and Linux PCs (see Computers). Since 0.2.2 the KVM chooses its 24-bit format by itself; `odkvmctl config set sound-quality 16` goes back to the 16-bit one. Its 96 kHz formats aren't used. If it plays nothing, see USB-1 |

## Screens

DDC/CI lets the PC switch the monitor's input along with the KVM ([README.md](README.md), "Monitors follow the KVM").

| Screen | DDC/CI | Notes |
|---|---|---|
| Gigabyte M32U | ✅ | |

## Computers

| Computer | USB | Bluetooth | Screen hop | Screen hop, several monitors | DDC/CI | DAC Share | App | Notes |
|---|---|---|---|---|---|---|---|---|
| Apple MacBook Neo (macOS 27) | ✅ | ✅ | ✅ | ⚠️ | ✅ | ✅ | ✅ | Several monitors: the cursor may jump a little when it crosses from one to the next (relative motion there). Over USB, turn on `abs-separate` for the absolute pointer (the app's Screen hop page). Over Bluetooth, pair it with firmware 0.1.96 or later; a Mac paired before that has to be paired again |
| Lenovo Legion Go (Windows 11) | ❔ | ✅ | ✅ | ⚠️ | ❔ | ❔ | ❔ | Screen hop tried over Bluetooth. Several monitors: relative motion on those other than the main one, with minor drift. Set it to *Stay connected, fast* for a smooth pointer right after a hop. |
| Lenovo P-series laptop (Windows 11) | ✅ | ✅ | ✅ | ⚠️ | ✅ | ✅ | ✅ | Several monitors: relative motion on those other than the main one, with minor drift |
| PC with Fedora 45 (KDE Plasma, Wayland) | ✅ | ❔ | ✅ | ✅ | ✅ | ✅ | ✅ | Screen hop tried over USB |

## Hosts over Bluetooth

| Host | Result |
|---|---|
| Samsung Galaxy S25 | ✅ |
| Lenovo Legion Go | ✅ See Computers |
| Apple MacBook Neo | ✅ See Computers |
| Lenovo P-series laptop | ✅ See Computers |
