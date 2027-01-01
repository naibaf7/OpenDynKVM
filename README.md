<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/opendynkvm-logo-on-dark.svg">
    <img src="branding/opendynkvm-logo-on-light.svg" alt="OpenDynKVM" width="280">
  </picture>
</p>

<p align="center">
  <img src="hardware/render/kvm-front-readme.png" alt="The OpenDynKVM board, hardware 0.21.0: the front with its four USB-A ports, the mechanical key and the ESP32 wireless module" width="720">
</p>

<h2 align="center">Product page: <a href="https://smartapes.no/opendynkvm/">https://smartapes.no/opendynkvm/</a></h2>
<h2 align="center">App: <a href="https://opendynkvm.smartapes.no/">https://opendynkvm.smartapes.no/</a></h2>
<h2 align="center">User manual: <a href="docs/handbook/handbook.pdf">handbook.pdf</a></h2>
<h2 align="center">Downloads: <a href="https://github.com/naibaf7/OpenDynKVM/releases/latest">latest release</a></h2>

# OpenDynKVM

An open-source USB KVM switch for four PCs that switches in under a millisecond. Each PC is permanently connected to a
keyboard, mouse and aux devices emulated by the KVM ("persistent emulation"), so a switch only changes where the
reports go: no PC sees a disconnect, nothing re-enumerates, and High-Speed USB on the PC side adds about 0.1 ms of
latency. Devices that cannot be emulated (webcams, flash drives) go straight to PC1 or PC2 in passthrough mode.
Keyboards without their own remapping can be remapped on the KVM with the Vial app.

- **Back:** four USB-C ports, PC1, PC3, PC4 and PC2 from left to right. Any PC that is on powers the KVM. PC1
  and PC2 are High-Speed USB with passthrough; PC3 and PC4 are Full-Speed (about 0.5 ms of latency on average) and
  have no passthrough. PC4's port is also the recovery port, and PC3 / PC4 take a video switch box instead of a PC.
- **Front:** four USB-A ports, Keyboard, Mouse, Aux 1 and Aux 2; a mechanical key (tap = switch PC) with an RGB LED;
  status LEDs for the PCs and per port.
- **Inside:** an RP2354B (USB host for the front ports, all switching logic), two AT32F405 (each a High-Speed USB
  device to PC1 or PC2 and a Full-Speed one to PC3 or PC4), three USB 2.0 hubs, a 1:3 analog USB switch per front port
  but Aux 1, which has no passthrough, and an optional ESP32-MINI-1 Bluetooth module.
- **Wireless** (with the module): up to four more hosts (laptops, tablets, phones) use the KVM's keyboard and mouse
  over Bluetooth, and up to four Bluetooth keyboards, mice and gamepads work like devices on the front ports.
- **DAC Share**: the PCs share one USB sound card (DAC) on Aux 1. It plays the sound of all four at once, and its
  microphone goes to one PC or to all of them. Only for PCs connected by USB: Bluetooth hosts can't use it.

**Status (2026-12-31):** firmware and host software 0.2.0 are the first production-ready release, for macOS, Linux and
Windows alike. The hardware is still at the prototype stage: 0.21.0, described here, was ordered on 2026-12-14, and
nothing of it has run on a board yet. The one board built so far is a 0.12.0 (two PCs, a PWR/SERVICE port, three front
ports, no Bluetooth module). The same firmware serves both.
What has been verified on a board and what has not: [DEVELOPMENT.md](DEVELOPMENT.md#bring-up-status).

**Video switch boxes:** two 3:1 boxes switch the monitor along with the KVM, one for Type A and one for Type B video
ports: three PC inputs, one monitor output, chained to the KVM over USB-C ([link-protocol.md](link-protocol.md)), or
used standalone from a PC over USB. The Type B board was ordered together with the KVM; Type A is designed and routed,
not ordered yet.

<p align="center">
  <img src="hardware/render/typeA-front-readme.png" alt="The Type A switch box board, hardware 0.2.0: three PC inputs at the back, the monitor output, the USB-C ports and the side button at the front" width="400">
  <img src="hardware/render/typeB-front-readme.png" alt="The Type B switch box board, hardware 0.2.0: three PC inputs at the back, the monitor output, the USB-C ports and the side button at the front" width="400">
</p>

## Documentation

| | |
|---|---|
| [`specs.md`](specs.md) | What the KVM does, in numbers |
| [`design.md`](design.md) | How the hardware works and why: block diagram, port modes, components, power, PCB |
| [`software.md`](software.md) | How the firmware and the host software work: protocols, updates, Vial, Bluetooth, screen hop |
| [`DEVELOPMENT.md`](DEVELOPMENT.md) | Building the firmware and the host software, changing the board, bring-up status |
| [`hardware/jlcpcb.md`](hardware/jlcpcb.md) | Ordering the board from JLCPCB |
| [`hardware/errata.md`](hardware/errata.md) | Faults of boards already ordered, their workarounds and fixes |
| [`qualified_hardware.md`](qualified_hardware.md) | Mice, keyboards, gamepads, sound cards and computers that have been tried, by hardware type |

## Getting a board

There are no boards for sale. The board is ordered assembled from JLCPCB with the files in [`hardware/`](hardware/):
[hardware/jlcpcb.md](hardware/jlcpcb.md) lists every setting of the quote form. Only the MX key switch is plugged into
its socket by hand. The Bluetooth module is optional: a BOM without it is included. A board without it (and the 0.12.0
board, which has none) can use a small ESP32-C3 board with a USB port (the chip's own, as most have), or an ESP32
board with a CP210x USB chip, on a front port instead: the KVM programs it with the module's firmware when it is new
or erased, and that port then serves Bluetooth ([software.md §4.13](software.md)). An ESP32-C3 is Bluetooth LE only;
the ESP32, on the board or on a port, also takes the PS5 controller, which pairs only over Bluetooth Classic.

A 3D-printable case (a tray, a lid with the logo, four spacers and four M3 screws) is in
[`hardware/case/`](hardware/case/), with how to print and assemble it, along with one case that fits both switch
boxes.

## First start of a new board

The chips arrive blank. A USB-C cable is all it takes ([design.md §10](design.md)):

1. Connect a computer to **PC4**'s port, the third from the left, with nothing else plugged in. A blank RP2354B starts
   its ROM bootloader and an `RP2350` drive appears. (On a board that has firmware, hold the pinhole button while
   plugging in. On a 0.12.0 board the port for this is PWR/SERVICE, the middle one.)
2. In the app's *Firmware* page, *Set up* (or `odkvmctl update`): it recognises the new board and installs the shipped
   `kvm-first.uf2`. By hand: copy `kvm-first.uf2` (from a release, or built with `cargo xtask dist`) onto the drive.
   The RP2354B restarts with the firmware.
3. It programs both AT32F405s over their SPI links: a few seconds, during which the PC-side hubs are held in reset.
4. The **self-test** runs: one white LED walks along the chain, then for 5 s each LED shows its result, green = passed,
   blinking red = failed (PC LEDs: that side's links, hub, AT32F405 and CC controller; port LEDs: the port's power
   switch; key LED: Hub-0 and the power readings). `odkvmctl status` shows failures in words.
5. Connect the PCs to the rear USB-C ports and the devices to the front. Any PC's port can power the KVM, but a USB 2.0
   port (500 mA) is not enough; a USB-C charger on any rear port covers everything, in place of a PC. With several
   on, PC1's port is used first, then PC3's, PC2's and PC4's; `odkvmctl power prefer pc4` puts another first
   ([design.md §6](design.md)).

**Firmware updates** later come from any PC: the *Firmware* page's *Install*, or `odkvmctl update` (both take the
firmware shipped with the app unless given a file or a release's folder), then press the KVM's key when its LED pulses
white. The new image runs on trial and the old one comes back by itself if it fails; the AT32F405s are reprogrammed
automatically when their image changed. A board whose firmware doesn't come up takes the same over PC4's port (0.12.0:
PWR/SERVICE): the pinhole held while plugging in (or `odkvmctl reboot bootloader`), then *Install* on the page's
bootloader card, or `odkvmctl update` with no KVM on a PC port; or copy `kvm-rp2354.uf2` onto the drive by hand.

The app and the firmware go together: a KVM whose firmware is another version than the app's gets only the update
(every page says so, the Firmware page installs the firmware that came with the app, and `odkvmctl` refuses every
command but `update`).

### Install the host software

`opendyn-kvm` (window and tray icon) and `odkvmctl` (command line) control the KVM from any PC.

- **Windows:** run `OpenDynKVM-Setup-<version>.exe`. It installs for the current user, without administrator rights,
  to `%LOCALAPPDATA%\Programs\OpenDynKVM` (both programs are there), with a Start menu entry and an uninstaller under
  Apps. "Start with Windows, in the tray" is ticked by default. The installer is not code-signed yet, so SmartScreen
  asks once ("More info" → "Run anyway").
- **Debian, Ubuntu:** `sudo apt install ./opendyn-kvm_<version>_amd64.deb`.
  **Fedora, openSUSE:** `sudo dnf install ./opendyn-kvm-<version>-1.x86_64.rpm` (or `zypper install`).
  Both install the programs, a menu entry and the udev rules (access to the KVM and to the monitors' DDC/CI for the
  logged-in user, the name of the KVM's sound card), and load the `i2c-dev` module (now and at every boot).
  The packages are not signed yet. Where RPM refuses unsigned packages ("does not verify: no signature", RPM 6 on
  recent Fedora), install it with `sudo rpm -U --nosignature ./opendyn-kvm-<version>-1.x86_64.rpm`.
- **Start with the system:** Settings → This computer → "Start with the system, in the tray" in `opendyn-kvm` (a
  setting of this computer and user: the Run entry on Windows, `~/.config/autostart` on Linux). `opendyn-kvm --tray`
  starts with the tray icon only; starting the program again while it runs opens its window. On GNOME the tray icon
  needs the AppIndicator extension; without it the window opens instead.
- **From source on Linux**, install the udev rules and the module setting once yourself
  ([DEVELOPMENT.md](DEVELOPMENT.md#build-and-test)).
- **Without a KVM yet:** while none is connected, `opendyn-kvm` offers *Try with a simulated KVM*. Everything acts on
  a made-up KVM, except what doesn't need one: the monitors set up on the Displays page really switch inputs (DDC/CI)
  when the simulated KVM switches, and Screen hop can detect this computer's screens. Monitors set up this way stay
  set up for the real KVM. *Leave the simulator* (or *Use it*, once a KVM is plugged in) goes back to it.

Vial (vial.rocks in the browser, or the Vial app) opens the KVM's Vial interface itself, as the logged-in user. The
packages' udev rule covers it, matched by its interface name "OpenDynKVM Vial" (firmware 0.1.10 on), and opens only that
interface. Without it the interface is root's, and Vial waits at "connecting to device" for good. Vial's own rule
(`59-vial.rules`, from the [Vial manual](https://get.vial.today/manual/linux-udev.html)) works too, matching the KVM by
the `vial:f64c2b3c` in its serial number, but it opens every HID interface of the KVM to the logged-in user, the
keyboard ones included.

Windows needs no drivers.

## Using the KVM

- **Switch PCs:** tap the key on the KVM (the next PC in the rear panel's order), double-tap Scroll Lock (the default
  hotkey, invisible to every PC: back to the PC active before), or
  `odkvmctl switch pc1|pc2|pc3|pc4|toggle|next|prev` (toggle: back to the PC active before; next / previous: the rear
  panel's order, PC1, PC3, PC4, PC2). Keys held during a switch are released on the old PC and stay hidden on the new one
  until you let go.
- **Hotkeys:** a list of up to 16, each an action and its hotkey, on the GUI's Keyboard page (**Add hotkey**, the
  action, the hotkey, **Apply**; × removes one) or with `odkvmctl hotkey`. Out of the box there is one: double-tap
  Scroll Lock toggles the PC. Actions: toggle PC (back to the one active before), next / previous host (the rear
  panel's order PC1, PC3, PC4, PC2, then the Bluetooth hosts that are connected), select a host (PC1–PC4, Bluetooth host
  1–4), next / previous profile, select a profile (0–7), cycle the Aux 2 port's mode. On the command line: `odkvmctl hotkey add select-pc1 ctrl+alt+1`, `odkvmctl hotkey` lists them,
  `odkvmctl hotkey set 2 none`, `odkvmctl hotkey remove 2`. Or press a hotkey instead of typing it: `learn` in place of
  it, or **Learn** on the Keyboard page, then the hotkey on the KVM's keyboard within 10 s. The KVM itself reads the
  keys, so it learns exactly what it will recognise, and they reach no PC meanwhile (Alt+F4 closes nothing). It
  works from the active PC, with a keyboard in Auto, Normalized or Mirrored mode; one in Passthrough goes straight to
  the PC, so no hotkey works on it.
- **Profiles:** up to eight. A profile sets every device's mode and where its input goes, all at once: the four
  front ports' and the paired Bluetooth devices'. A long press (1 s) on the KVM's key selects the next one. The KVM powers up in profile 0, as it loses power only when every PC is off; `odkvmctl config set
  remember-profile on` makes it power up in the profile last active. Out of the box, profile 0 *work* runs every port
  in auto (emulated, instant switching) and profile 1 *gaming* runs every port in passthrough (the real devices, about
  1 s per switch). `odkvmctl profile` lists them,
  `odkvmctl profile next|1|gaming` selects one, `odkvmctl profile 1 name games` renames it,
  `odkvmctl profile 1 mouse mirrored` changes a mode, `odkvmctl profile 1 aux2 passthrough pc2` a mode and where it
  goes, and `odkvmctl config set profiles 1-8` sets how many are in use. The GUI has them on the Ports page (a tab per
  profile, a row per device with its mode and where its input goes) and in the sidebar. In passthrough the KVM can't see the keyboard, so the hotkey
  doesn't switch there: use the key or the software.
- **The key's actions:** `odkvmctl config set key-tap|key-long next-target|toggle-pc|next-profile|aux2-port|none`
  and `odkvmctl config set long-press-ms 800-3000` (GUI: Keyboard page). By default a tap selects the next PC (the
  rear panel's order PC1, PC3, PC4, PC2, then the Bluetooth hosts that are ready) and a 1 s long press the next
  profile.
- **Port modes** (`odkvmctl port keyboard|mouse|aux1|aux2 mode <mode>`, which changes the active profile; Aux 1 takes
  every mode but `passthrough`):

  | Mode | What the PCs see | Use it for |
  |---|---|---|
  | `auto` (default) | picks one of the below per device | almost everything |
  | `normalized` | the KVM's own keyboard/mouse | ordinary keyboards and mice; switching is seamless |
  | `mirrored` | the device's own HID interfaces, copied | extra buttons, dials, gamepads |
  | `identity` | as mirrored, plus the device's VID/PID and name | the device maker's own configuration software on the active PC |
  | `passthrough` | the real device on PC1's or PC2's hub | webcams, storage, firmware updates of a device |
  | `off` | nothing: its input goes nowhere | a device kept plugged in but not wanted in this profile |

  Mirrored devices share 3 USB endpoints, one per HID interface (2 with Vial on). While the keyboard and the mouse
  are both mirrored, the KVM gives up its own keyboard and mouse interfaces for them, and they share 6 (5). A device
  that doesn't fit runs normalized where it can, otherwise passthrough (on Aux 1: off); `odkvmctl status` and the GUI
  say why.

  **DAC Share:** a USB sound card (DAC) belongs on Aux 1: the KVM takes it over there without a setting (on another
  port, set it to `normalized`). `odkvmctl config set sound-card on`, or the app's Audio page, then gives every PC a
  sound card that plays there, all PCs at once, each with its own volume. If the DAC has a microphone,
  `odkvmctl config set mic-route every` gives it to every PC that records, `active` to the PC that has the keyboard,
  `pc1` to `pc4` to one PC for good; it takes one of the 3 endpoints above. The KVM uses the best
  48 kHz format the DAC has, 16 or 24 bits; `sound-quality` and `mic-quality` (`auto`, `16`, `24`) choose another.
  Tried on hardware: playing with 16 bits (two PCs at once) and with 24, the microphone with one PC.

  **Bluetooth hosts can't use DAC Share:** the KVM carries no sound over Bluetooth, neither from laptops, tablets and
  phones paired with it nor to Bluetooth headphones. A paired host keeps playing on its own output; to share the DAC,
  connect it to a rear port by USB.

  After swapping the device on a passthrough port, run `odkvmctl port <port> redetect`.
- **Where a device's input goes** (`odkvmctl port <port> route follow|pc1-pc4|host1-host4`, also per profile): by
  default every device follows the active PC or Bluetooth host. Pinned, it types into its host whichever is active:
  a webcam that stays with the work PC, a second keyboard that always goes to the tablet. A pinned keyboard's keys go
  as they are (the keymap and screen hop are the active host's), its hotkeys still work, and its Caps Lock LED is its
  host's. A device in passthrough can be pinned to PC1 or PC2 only, and follows the active PC only between those two.
- **Bluetooth hosts** (with the module): `odkvmctl wireless pair`, or the GUI's Wireless page, makes the KVM
  discoverable for 60 s; pair it on the laptop, tablet or phone. Up to four pair, and each is then switched to like a
  PC. They get the KVM's own keyboard and mouse only: no mirrored devices, no passthrough, and no
  sound (DAC Share is for the PCs on USB).
- **Bluetooth devices** (with the module): up to four Bluetooth keyboards, mice and gamepads pair with the KVM
  (`odkvmctl device scan`, `odkvmctl device pair 1`, or the GUI's Wireless page: *Look for devices*, *Pair*; a
  keyboard that asks for it gets six digits to type on it). Each is then a device like a front port's, with its mode
  (auto, normalized, off) and routing in every profile, and works with the PCs and the Bluetooth hosts at the same
  time. They connect over Bluetooth LE. Of the devices that pair only over Bluetooth Classic, the PS5 controller
  works, and needs the ESP32 (an ESP32-C3 is LE only); Classic keyboards and mice don't work. Devices tried:
  [qualified_hardware.md](qualified_hardware.md).
- **Settings:** `odkvmctl config get`, `odkvmctl config set <name> <value>`, `odkvmctl config save` (they are also saved 5 s
  after the last change), `odkvmctl config reset`. The GUI has the same on its settings page.
- **Backups of the settings:** `odkvmctl backup` writes a human-readable mirror of everything the KVM keeps — the
  companion `kvm-settings.json` next to `settings.json`, and a timestamped copy in its `backups/` folder (the newest ten
  are kept). `odkvmctl restore [<backup>]` reads the backup, shows what it would change, and applies it again — with an
  automatic pre-restore backup first. Settings that make the PCs enumerate the KVM again (the absolute pointer, the
  virtual gamepad, Vial, a device's mode) come last, and the restore opens the KVM again after each and goes on. The
  app's Settings page does the same: *Restore a backup…* opens a window with the backups on the left, what the
  one picked would change on the right and Restore at the bottom. In the browser that window is drawn inside the page,
  a backup is a download and a restore a file picked in its chooser. Bluetooth pairings are never part of this: only the KVM's own configuration.
- **Software control:** switching and configuration from software can be turned off, from any PC
  (`odkvmctl config set software-switching|software-config off`, or Settings → Software control, after an "are you
  sure"). Turning one back on needs the key on the KVM: ask for it (`… on`, or tick it in the GUI), then tap the key
  within 30 s while its LED pulses white; or hold the key while powering the KVM up, which turns both back on.
- **Diagnostics:** `odkvmctl diag`, or the GUI's Firmware page, shows what the KVM measures: its clocks, voltages,
  temperatures and USB link speeds, each marked good, warning (orange) or bad (red). Hover over a reading in the GUI
  for its limits; *Copy* gives the text for a bug report. Details: [software.md §8.4](software.md).
- **Other:** `odkvmctl watch` (events), `odkvmctl identify` (blink the LEDs), `odkvmctl list` (KVMs this PC sees).
- **PCs off or asleep:**
  - The KVM follows the PC that is on: when the active PC is switched off, the next one that is on becomes active
    (and the monitors follow, if set up below).
  - After 10 s without any PC using it, the KVM goes into standby: LEDs dark, front ports off.
  - While the active PC sleeps, the keyboard and mouse stay powered, and a key press wakes the PC; that key isn't
    typed.
  - A PC that turns on, or a press on the KVM's key, ends standby.
  - Settings: `odkvmctl config set auto-select|standby-wake|standby-glow on|off` (glow: the key LED breathes instead
    of going dark), or in the GUI under Settings. Details: [software.md §4.12](software.md).

The LED colours are described in [design.md §7](design.md).

**Key blinking red:** a part of the KVM doesn't work. The PC LEDs show which side (left: PC1 and PC3, right: PC2 and
PC4); `odkvmctl status` (or the GUI)
says what, and `odkvmctl diag` shows the readings behind it. If it says the KVM gave up programming a PC-side chip (it
stops after 5 failed attempts in a row, so as not to reprogram it at every power-up), try again with `odkvmctl reboot
at32-retry`, the GUI's "Try again" on the Firmware page, or by holding the key while plugging the KVM in. A Bluetooth
module that needs an update gets it from the app (Firmware or Wireless page) or `odkvmctl update --module`.

### Monitors follow the KVM (DDC/CI)

The KVM switches USB; the monitors can switch along, over DDC/CI from the PC (MCCS VCP 0x60, input source). No video
passes through the KVM.

1. Turn DDC/CI on in each monitor's own menu.
2. In `opendyn-kvm`, **Displays** lists the monitors that answer, with the input each shows now. For each monitor,
   choose the input that shows each PC. "Use current" takes the input the monitor shows now (for this PC); "Show PC1"
   (and so on) tries one. Inputs the monitor doesn't list can be typed in hex.
3. Then choose, for each of the KVM's profiles, what the monitor does: **follows the KVM**, **stays on** one PC, or
   **not switched**. For example: in *work* both monitors follow, in *gaming* the left one stays on the
   gaming PC and the right one is left alone.
   With the Bluetooth module, each paired host can have an input too (optional), for a laptop or tablet wired to the
   monitor as well: a monitor that follows the KVM shows it while that host has the keyboard and mouse. A host without
   one leaves the monitor on the PC.
4. From then on, every switch (key, hotkey or software) and every change of profile sets those monitors to the input
   they should show; a monitor already right isn't sent anything. It is a setting of this computer and user
   (`~/.config/opendyn-kvm/settings.json`, `%APPDATA%\OpenDynKVM\settings.json`) and works while `opendyn-kvm` runs,
   in the window or the tray. A monitor set up before profiles follows the KVM in every profile.

The KVM tells **every** PC about every switch and change of profile, so **set each monitor up on one PC** if you can.
The PCs don't share these settings: a monitor set up on two gets every command twice (some monitors blank for a
moment, or don't answer the second one while they switch), and if the two set-ups differ it follows neither.

One PC is enough when that PC still reaches the monitor while the monitor shows another PC. Most monitors answer
DDC/CI on every connected input; some only on the one they show. To tell, use "Show PC…" to switch the monitor away
from this PC and back. If it doesn't come back, set it up the same way on every PC wired to it (each then switches it
away from itself), or switch it with the monitor's own button. A monitor connected to only one PC can always be switched
from that PC.

`odkvmctl display` lists the monitors (id, inputs, current input); `odkvmctl display input <id> <value>` sets one, for
scripts. On Linux the monitors are found through `/sys/class/drm` (DisplayPort AUX or the connector's DDC bus), on
Windows through the monitor API (dxva2), on macOS through the display's I/O Kit entry (on Apple silicon its AV
service, on Intel Macs the graphics card's I2C bus); laptop panels have no DDC/CI. On a Mac, a monitor behind some
docks or adapters (USB display adapters, some HDMI adapters) can't be reached; another port or cable usually helps.

### Screen hop: one mouse across all the screens

With screen hop the KVM moves the pointer itself, across the screens as they stand on the desk, and switches to another
computer (keyboard and all) when you push the pointer across an edge onto one of its screens: another PC, or a host
paired with the Bluetooth module. No software is needed on any of them; the KVM's mouse gets an absolute pointer for
it.

1. In the GUI's *Screen hop* page, turn on **Absolute pointer** (`odkvmctl config set abs-pointer on`). The PCs
   reconnect the KVM's devices once.
2. Arrange the screens: on each PC, *Detect this computer's screens* (`odkvmctl screens detect`) puts its screens in
   with their resolution, scaling and place in its display settings; then drag them where they stand. Or add them by
   hand (`odkvmctl config set arrangement0-screen0 "pc1 2560x1440 at 0,0"`); a paired host's screens always are
   (`host1 2388x1668 200% at 2560,0`).
   A monitor cabled to two PCs appears for each of them. On the PC that doesn't show it, untick **Screen hop goes
   onto it** and lay it on the other PC's screen: the pointer then passes to the other PC there, and its own PC still
   counts it, so the pointer lands in the right place on that PC's other screens. When a PC's display settings
   change, the page says so; detect its screens again (screens already there keep their place).
3. Choose the arrangement each profile uses (`odkvmctl profile work arrangement 0`). The KVM keeps four, each with a
   name: one for the desk, one for the sofa with a laptop and a tablet. Switching profiles switches the arrangement at
   once. Screen hop needs the Mouse port in Normalized mode (Auto picks it for most mice); a profile without an
   arrangement gives games the ordinary relative mouse.
4. A paired host gets an absolute pointer, as the PCs do. A tablet or phone whose system takes none: set its pointer
   to *Relative* (`odkvmctl config set host1-pointer relative`). The KVM then parks its cursor in a corner when the
   pointer comes onto it and steers it from there; its own acceleration makes that close, not exact, until the
   pointer is pushed against an edge.

The pointer passes where the same computer's screens meet. Toward another computer an edge holds it until it is pushed
about 100 pixels further (*Edge resistance*), never in the corners, never while a button is held. The PCs don't
accelerate an absolute pointer, so the KVM does: Windows' precision curve, libinput's adaptive curve, or flat, with a
speed setting.

Windows puts an absolute pointer on its main screen only. The KVM reaches its other screens with relative motion, which
Windows accelerates: turn off "Enhance pointer precision" on such a PC for exact edges, or keep `opendyn-kvm` running
there (it tells the KVM where the cursor came to rest). macOS puts it on the display its cursor is on: the KVM takes
the cursor onto another display with a short push across the edge between them (*On the display its cursor is on*,
which detecting a Mac's screens sets). A Mac's own trackpad that takes the cursor to another display misleads it until
the next crossing, unless `opendyn-kvm` runs there. Each computer has its own setting, so a Mac, a Windows PC, a Linux
PC and a tablet share one arrangement. `odkvmctl screens` shows the arrangements and the settings.

### Keymap with Vial

- **A keyboard with Vial or VIA of its own** keeps its keymap in the keyboard: set its port to `passthrough`, configure
  it with its app, and set the port back to `auto`. The remapped keys reach the KVM as normal key presses.
- **Any other keyboard** can be remapped on the KVM:
  1. `odkvmctl config set vial auto` (or "Vial interface: Auto" in the GUI). The PCs detect the KVM again, about 1 s.
     `auto` shows the interface only while no mirrored device needs its USB endpoint; `on` keeps it always.
  2. Open the [Vial](https://get.vial.today) app (desktop, or vial.rocks in a Chromium browser) and pick "OpenDynKVM".
     Choose ANSI or ISO under Layout (the KVM keeps it), and the language your computer types in under Vial's
     *Keyboard layout* menu (Vial keeps that on each computer: it only changes the labels). Then remap keys and layers
     as on any Vial keyboard.
  3. Macros and the matrix tester ask to **unlock**: hold both Shift keys for 3 s.
  4. Changes are saved 5 s after the last edit. The keymap keeps working with the interface off
     (`odkvmctl config set vial off`); `odkvmctl config set keymap off` bypasses it.
- Supported: what Vial offers on a QMK keyboard, but RGB lighting: 8 layers (MO, TG, TO, DF, OSL, LM, TT, tri-layer,
  Layer Lock), modded keys, mod-tap and layer-tap with every setting on Vial's Tap-Hold page, one-shot keys, media,
  system and mouse keys, 16 macros, and 32 each of tap dances, combos, key overrides and alternate repeat keys; caps
  word, the Repeat keys, auto shift, Grave Escape and the magic swaps. Macro text is typed as on a US layout. The keymap
  applies to keyboards in `normalized` mode, and the KVM sees what the keyboard sends, so a keyboard's own Fn key
  cannot be remapped. Details: [software.md §4.11](software.md).
- **A second keyboard or a macro pad as a macro board:** give it a base layer of its own, e.g.
  `odkvmctl base-layer aux2 5` or *Device layers* on the app's Keymaps page. Its keys are then read on layer 5 first
  (what is transparent there types as usual) while the main keyboard stays as it is. Put the macros on layer 5 in Vial
  or the app. The setting stays with the device, on any port.

## Known issues

Board faults with a workaround are listed in [hardware/errata.md](hardware/errata.md). The 0.12.0 board has four, all
fixed in the 0.21.0 design:
- **E1:** D+/D− are crossed between the RP2354B and Hub-0, and the firmware swaps them back.
- **E2:** the `RP2350` drive appears on PWR/SERVICE only with `SVC_SEL` held high by hand (R510 bridged, or replaced
  by 10k), because R510's 100k loses to the RP2350's pad pull-down. Updates over a PC port don't need it.
- **E3:** the five side LEDs shine into the board instead of out of the front edge.
- **E4:** a USB-A port whose 5 V is already on, hot-plugged into PC1 or PC2 through an A-to-C cable, can spike the
  LM66200 power OR past its rating. Prefer USB-C to USB-C cables to the PCs.

Bluetooth works on the 0.12.0 board with an ESP32-C3 board on a front port (pairing, switching, screen hop onto a
wireless host), and the PS5 controller with an ESP32 one. Not yet tried on a board: anything of 0.21.0 (PC3 / PC4, Aux 1,
the power muxes, the Bluetooth module on the board, the switch boxes), standby with
remote wakeup, and the AT32F405 recovery paths; the full list is in
[DEVELOPMENT.md](DEVELOPMENT.md#bring-up-status). The Windows installer and the Linux packages are not signed yet.

## Licensing

- **Hardware:** [CERN-OHL-S v2](LICENSES/CERN-OHL-S-2.0.txt): the board, the scripts that hold its design
  (`gen_symbols.py`, `gen_footprints.py`, `gen_schematic.py`, `gen_pcb.py`), the fabrication files and the design
  documents. Anyone who makes and distributes boards from a modified design must publish the modified design.
- **Software:** [MIT](LICENSES/MIT.txt) OR [Apache-2.0](LICENSES/Apache-2.0.txt), at your choice: the firmware, the
  crates, odkvmctl, xtask, the logo (`branding/`) and their documentation. The general-purpose hardware tools (router,
  checks, fabrication, solvers) are [MIT](LICENSES/MIT.txt).
- **Third party:** the HRO USB-C footprint comes from the KiCad library ([CC-BY-SA-4.0](LICENSES/CC-BY-SA-4.0.txt) with
  the [KiCad libraries exception](LICENSES/KiCad-libraries-exception.txt)); parts of `crates/kvm-map` are adapted from
  [RMK](https://github.com/HaoboGu/rmk) ([notice](crates/kvm-map/LICENSE-RMK-MIT)); `crates/lc3` is a copy of
  [lc3-rs](https://github.com/jj2218/lc3-rs), a port of Google's liblc3, under [Apache-2.0](LICENSES/Apache-2.0.txt)
  only ([notice](crates/lc3/NOTICE)), and only the experimental ESP32-S31 port uses it. The wordmark is set in
  [Montserrat](https://github.com/JulietaUla/Montserrat) (SIL OFL 1.1) and converted to outlines; no font file is
  distributed. The window's text font is [Adwaita Sans](https://gitlab.gnome.org/GNOME/adwaita-fonts) (derived from
  [Inter](https://github.com/rsms/inter); [SIL OFL 1.1](LICENSES/OFL-1.1.txt),
  [notice](software/odkvmctl/fonts/OFL.txt)), cut down by `software/odkvmctl/fonts/make_ui_font.py` and embedded in
  opendyn-kvm; its Chinese text is set in [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk)
  ([SIL OFL 1.1](LICENSES/OFL-1.1.txt), [notice](software/odkvmctl/fonts/OFL-NotoSansCJK.txt)), cut down by
  `make_cjk_font.py` to the characters the translation uses. Datasheets and EasyEDA part data are not distributed.

Every file's license and copyright is listed in [REUSE.toml](REUSE.toml) ([REUSE](https://reuse.software) format).

```
Copyright 2026 Fabian Tschopp.

This source describes Open Hardware and is licensed under the CERN-OHL-S v2.

You may redistribute and modify this source and make products using it under the terms of the CERN-OHL-S v2
(https://ohwr.org/cern_ohl_s_v2.txt).

This source is distributed WITHOUT ANY EXPRESS OR IMPLIED WARRANTY, INCLUDING OF MERCHANTABILITY, SATISFACTORY QUALITY
AND FITNESS FOR A PARTICULAR PURPOSE. Please see the CERN-OHL-S v2 for applicable conditions.

Source location: https://github.com/naibaf7/OpenDynKVM
```
