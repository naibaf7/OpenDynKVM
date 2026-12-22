# OpenDynKVM: odkvmctl and opendyn-kvm, English (the fallback: every message is here, and `fl!` checks against it).

## Branding. Product and feature names are terms: change them here, and every message follows.
## -wireless is the Bluetooth feature. Until the product is listed with the Bluetooth SIG it is called "wireless";
## once listed, make it "Bluetooth" (both forms). Message ids must not repeat a term's name (Fluent keeps one of them).

-product = OpenDynKVM
-wireless = { $case ->
   *[title] Wireless
    [lower] wireless
}
## Where a phone or PC pairs a keyboard: the host's own menu, so it keeps its own name.
-host-pairing-settings = Bluetooth settings
## -hop is screen hop: the KVM moves the pointer across the computers' screens and switches between them at a screen
## edge.
-hop = { $case ->
   *[title] Screen hop
    [lower] screen hop
}

product-name = { -product }

## Words used in many places

yes = yes
no = no
on = on
off = off

## Errors the KVM answers with

err-unknown = unknown request
err-malformed = malformed request
err-locked = turned off at the KVM (turn it back on with `odkvmctl config set software-config on` and a press on the KVM's key, or hold the key while powering the KVM up)
err-busy = busy, try again
err-unsupported = not supported by this firmware
err-invalid-value = invalid value
err-needs-key-press = press the key on the KVM to confirm
err-no-device = no device on that port
err-not-active = only the active PC can do that: switch the KVM to this PC first
err-not-allowed = this computer may not control the KVM over the { -wireless(case: "lower") } link yet: ask with `odkvmctl wireless allow` (or in the window), then press the key on the KVM

## Learning a hotkey

learn-learned = learned
learn-timed-out = nothing that makes a hotkey was pressed in time
learn-cancelled = stopped (the KVM switched PCs, or learning was cancelled)
hotkey-warn-twin = It is the { $name } hotkey too: one press would do both.
hotkey-warn-alone = { $key } by itself would switch, and the PCs would no longer get it.

## Turning software control off

lock-warn-switching = Neither PC will be able to switch the KVM from software: not with odkvmctl, the app or its tray icon. The key on the KVM and the keyboard hotkeys keep working.
lock-warn-config = Neither PC will be able to change any setting from software: no port modes, profiles, hotkeys, firmware updates or restarts, and Vial becomes read-only. The status stays visible.
lock-warn-back-on = Turning it back on takes the key on the KVM: a press within { $seconds } s of asking for it, or holding the key while the KVM powers up.

## Link to a PC

link-unpowered = off
link-detached = not connected
link-enumerating = connecting
link-connected = connected
link-suspended = asleep
link-down = link down

## Front ports

port-state-empty = empty
port-state-probing = detecting
port-state-hosted = active
port-state-passthrough = passthrough
port-state-unpowered = unpowered
port-state-fault = fault
port-state-unsupported = unsupported
port-state-module = { -wireless(case: "lower") } module
port-state-link-box = switch box

mode-auto = Auto
mode-normalized = Normalized
mode-mirrored = Mirrored
mode-mirrored-identity = Mirrored + identity
mode-passthrough = Passthrough
mode-off = Off (its input goes nowhere)
route-follow = Follows the active host
route-pin = Pinned to { $host }
device-wireless-n = { -wireless } device { $n }
device-kind-keyboard = keyboard
device-kind-mouse = mouse
device-kind-gamepad = game controller
device-kind-pen = pen
device-kind-touchpad = touchpad
device-kind-presenter = presenter
device-kind-other = input device
device-pairing-connecting = Connecting…
device-pairing-pairing = Pairing…
device-pairing-reading = Reading what it reports…
device-pairing-paired = Paired
device-pairing-failed = Pairing failed: put the device in pairing mode near the KVM and try again

reason-not-auto = set by you
reason-fits-normalized = all inputs fit the normalized interfaces
reason-extra-inputs = has inputs the normalized interfaces can't carry
reason-aux-port-hid = HID device on an Aux port
reason-non-hid = has non-HID interfaces
reason-xinput = XInput gamepad
reason-endpoint-budget = not enough endpoints left to mirror it
reason-identity-taken = another port already uses identity
reason-needs-passthrough = needs passthrough, which the Aux 1 port lacks

speed-low = low-speed
speed-full = full-speed
speed-high = high-speed

class-keyboard = keyboard
class-mouse = mouse
class-consumer = media keys
class-gamepad = gamepad
class-xinput = XInput
class-vendor-hid = vendor inputs
class-vendor-channel = vendor commands
class-other-hid = other HID
class-audio = audio
class-video = video
class-storage = storage
class-hub = hub

## The KVM's key

key-action-none = Nothing
key-action-toggle-pc = Back to the previous PC
key-action-next-profile = Next profile
key-action-aux2-port = Cycle the Aux 2 port's mode
key-action-next-target = Next PC (then { -wireless(case: "lower") } hosts)

## Power

adv-none = none
adv-default = USB default
adv-1a5 = 1.5 A
adv-3a = 3 A
power-source-pwr = PWR port
power-source-pc = PC USB
power-source-pc-n = PC{ $pc } USB
power-source-unknown = not known yet

## Firmware update

fw-state-idle = idle
fw-state-receiving = uploading
fw-state-awaiting-key = press the key on the KVM to install
fw-state-writing = installing
fw-state-done = done
fw-state-failed = failed

## The wireless module

bt-module-up = up
bt-module-starting = starting
bt-module-programming = being updated
bt-module-needs-update = needs an update: { -wireless(case: "lower") } off until then
bt-module-absent = not fitted

## Self-test

selftest-hub0 = Hub-0 (front ports) not found
selftest-link1 = no link to the PC1 chip
selftest-link2 = no link to the PC2 chip
selftest-hub1 = PC1 hub not working
selftest-hub2 = PC2 hub not working
selftest-port-kb = keyboard port power switch
selftest-port-ms = mouse port power switch
selftest-port-a1 = Aux 1 port power switch
selftest-port-a2 = Aux 2 port power switch
selftest-power = PWR port readings implausible
selftest-at32-fw1 = programming the PC1 chip failed (tried again at the next power-up)
selftest-at32-fw2 = programming the PC2 chip failed (tried again at the next power-up)
selftest-at32-gave-up1 = gave up programming the PC1 chip after 5 attempts
selftest-at32-gave-up2 = gave up programming the PC2 chip after 5 attempts
selftest-at32-xtal1 = the PC1 chip's crystal doesn't run (no USB to PC1)
selftest-at32-xtal2 = the PC2 chip's crystal doesn't run (no USB to PC2)
selftest-bt-fw = the { -wireless(case: "lower") } module doesn't run this firmware's version: it needs an update
selftest-middle3 = PC3's port controller (TUSB320) doesn't answer
selftest-middle4 = PC4's port controller (TUSB320) doesn't answer
selftest-board = the board couldn't be identified for sure: PC3 and PC4 are off, the rest runs as on a 0.21.0 board
selftest-running = running
selftest-passed = passed
selftest-running-so-far = running, so far: { $failed }
selftest-failed = FAILED: { $failed }

## Why the KVM switched

switch-source-key = key on the KVM
switch-source-hotkey = hotkey
switch-source-software = software
switch-source-boot = start
switch-source-power = the active PC went off

## Diagnostics

diag-group-system = System
diag-group-clocks = Clocks
diag-group-usb = USB
diag-group-power = Power
diag-group-pc-chips = PC-side chips
diag-group-wireless = { -wireless }
diag-group-other = Other

diag-uptime = Uptime
diag-reset-cause = Last reset
diag-rp-temp = RP2354B temperature
diag-selftest = Self-test
diag-dropped = Engine outputs dropped
diag-fw-updates = Firmware updates over USB
diag-board = Board
diag-pc-port = { $pc } port
board-two-pcs = two rear PCs (0.12.0)
board-four-pcs = four rear PCs (0.21.0)
board-unidentified = 0.21.0, not identified for sure: PC3 and PC4 off
diag-xosc = Crystal (XOSC)
diag-pll-sys = System PLL
diag-pll-usb = USB PLL
diag-rosc = Ring oscillator
diag-at-clock = AT32F405 #{ $n } clock
diag-hub0-speed = Hub-0 link
diag-hub0-up = Hub-0 enumerated
diag-phy-swap = D+/D− swap (errata E1)
diag-kb-speed = Keyboard port device
diag-ms-speed = Mouse port device
diag-a1-speed = Aux 1 port device
diag-a2-speed = Aux 2 port device
diag-pc-speed = { $pc } USB speed
diag-pc-link = { $pc } link
diag-pc-resets = { $pc } bus resets
diag-link-errors = AT32F405 #{ $n } SPI errors
diag-hub0-errors = Hub-0 changes not handled
diag-enum-fails = Front-port enumerations failed
diag-vbus = { $port } VBUS
diag-cc = { $port } CC
diag-at-3v3 = 3.3 V at AT32F405 #{ $n }
diag-budget = Front-port budget
diag-supply = Lowest 5 V in the last minute
diag-supply-dips = 5 V dips under 4.4 V
diag-dropouts = { $pc } 5 V dropouts
diag-kb-faults = Keyboard port faults
diag-ms-faults = Mouse port faults
diag-a1-faults = Aux 1 port faults
diag-a2-faults = Aux 2 port faults
diag-at-temp = AT32F405 #{ $n } temperature
diag-at-fw = AT32F405 #{ $n } firmware
diag-bt-module = ESP32 module
diag-bt-fw = ESP32 firmware
diag-bt-link-errors = ESP32 UART errors
diag-bt-hosts = { -wireless } hosts connected
diag-bt-settings-held = { -wireless } hosts with settings kept in RAM
diag-unknown = item { $id }

reset-software = restart from software
reset-power-on = power-on
reset-brown-out = brown-out (the supply dipped)
reset-glitch = supply glitch
reset-run-pin = RUN pin
reset-watchdog = watchdog (also after an update)
reset-debugger = debugger
reset-other = cause { $cause }
hz-stopped = 0 Hz (stopped)
clock-crystal = 12 MHz crystal
clock-internal = internal oscillator: no USB
swap-found = { $state }, found at run time
fw-updates-on = on, firmware in partition { $partition }
fw-updates-no-table = off: no partition table (flashed by a debug probe)
fw-updates-read-failed = off: the boot ROM didn't return the partition table ({ $detail })
fw-updates-other-table = off: another partition table ({ $detail })
fw-updates-other-layout = off: the partitions differ from this firmware's ({ $detail })
fw-updates-unknown-partition = off: unknown which partition runs ({ $detail })
state-other = state { $state }

diag-help-reset-cause = Orange after a brown-out or a supply glitch: the 5 V dipped. Restarts on purpose have no colour.
diag-help-rp-temp = Orange from 70 °C, red from 85 °C.
diag-help-selftest = Red when a part of the KVM doesn't work; orange for a front port's power switch.
diag-help-dropped = Work the firmware had no room for. Orange when not 0.
diag-help-fw-updates = Whether the KVM takes firmware updates over a PC port. Orange when it doesn't: the code in brackets says what its check read, worth a bug report. No colour on a board flashed by a debug probe.
diag-help-board = What the firmware found at start: a board with two rear PCs, or with four. Red when the board has the four-PC strap but neither middle port's port controller answered: the KVM then runs PC1 and PC2 only, rather than guess (an errata to report, with the self-test code).
diag-help-pc-port = What the port's controller found on PC3's or PC4's rear port: a PC, a charger (which may power the KVM), a switch box, or a USB device the KVM leaves alone. Red when its controller didn't answer at start: the port stays off.
diag-help-xosc = The 12 MHz crystal; red when it doesn't run.
diag-help-clk-sys = Counted against the crystal. Red when 1 % off, or not 10 % above clk_usb (RP2350-E12).
diag-help-clk-usb = Counted against the crystal. Red when more than 0.25 % off 48 MHz (USB full speed).
diag-help-clk-adc = Red when more than 1 % off 48 MHz.
diag-help-at-clock = Red when the chip runs without its crystal: then it has no USB to its PC.
diag-help-hub0-speed = The front ports' hub. Red as low speed: D+ and D− are crossed for the PHY's setting (errata E1).
diag-help-phy-swap = Whether the RP2354B's USB swaps D+ and D− (errata E1): on for boards 0.8 to 0.12.
diag-help-pc-speed = Orange at full speed: 125 µs polling needs high speed. Try another cable or port.
diag-help-pc-link = Red when the PC-side chip doesn't answer; orange while the PC hasn't set it up.
diag-help-link-errors = Failed exchanges with the PC-side chip since start, once it has answered for the first time.
diag-help-hub0-errors = Port changes Hub-0 reported that the KVM's USB host doesn't handle, cleared so they don't hide the other ports. A few at most; more is worth a bug report.
diag-help-enum-fails = Devices on the front ports the KVM couldn't read, each tried again a few times by switching the port off and on. Unplugging a device while it is read counts too.
diag-help-vbus = Good 4.75–5.50 V; orange 4.40–4.75 V (sagging) or up to 5.70 V; red beyond. No colour under 0.8 V: nothing supplies it.
diag-help-cc = Red above 2.3 V (5 V on CC: cable or contact). Orange below 0.2 V with 5 V there: a cable without Rp.
diag-help-3v3 = Good 3.135–3.465 V (±5 %), against a ±3.3 % reference; orange to 3.0 / 3.6 V.
diag-help-budget = What the source advertises, less the KVM's own draw: an estimate, for information. Whether the source keeps up shows in the lowest 5 V.
diag-help-supply = The 5 V the KVM runs from (the PWR port, or the higher of the PCs'), its lowest in the last minute. Green while it holds; orange when it stays under 4.5 V for 2 s; red under 4.4 V for half a second: use the PWR port.
diag-help-supply-dips = How often since start the 5 V dipped under 4.4 V for a moment (a device's inrush as it is plugged in, say). A count, not a fault.
diag-help-dropouts = How often since start this PC's 5 V went away for less than 3 s: a port that cut out under the load, or the PC restarting.
diag-help-faults = Over-current trips of the port's power switch.
diag-help-at-temp = Orange from 85 °C, red from 105 °C. Off by up to 20 °C from chip to chip.
diag-help-at-fw = Orange when it differs from the RP2354B's: being reprogrammed, or programming failed.
diag-help-bt-module = Orange while it is programmed (after an update, about 20 s), and while it runs another firmware than the KVM: { -wireless(case: "lower") } is off until Firmware → Update the { -wireless(case: "lower") } module, or odkvmctl update --module, sends it the KVM's.
diag-help-bt-fw = The module runs the firmware the KVM carries: an update of the KVM updates it too.
diag-help-bt-link-errors = Failed exchanges with the module since start, including its programming.
diag-help-bt-hosts = Paired hosts that are connected now and can take input.
diag-help-bt-settings-held = Orange: a host changes its notification settings so often that the module keeps them in RAM until it restarts, to spare its flash. Nothing stops working; they are written with the next pairing. If it keeps coming back, remove the host and pair it again.

## Settings typed on the command line

parse-colour = colour '{ $value }': use #rrggbb
parse-hotkey = hotkey '{ $value }': { $error } (try double:scrolllock or ctrl+alt+1)
parse-host-name = name '{ $value }': at most { $max } bytes (empty: Host n)
parse-profile-name = name '{ $value }': 1 to { $max } bytes
parse-mode = mode '{ $value }': { $modes }
parse-profile-modes = '{ $value }': eight modes, for the keyboard, mouse, Aux 1 and Aux 2 ports and { -wireless(case: "lower") } devices 1–4 (never passthrough on Aux 1), e.g. auto,auto,auto,passthrough,auto,auto,auto,auto
parse-profile-routes = '{ $value }': eight routings in the same order, each follow, pc1, pc2 or host1–host4
parse-number = '{ $value }': a number up to { $max }
parse-one-of = '{ $value }': use { $choices }
parse-box-uid = box ID '{ $value }': { $digits } hex digits
parse-box-inputs = inputs '{ $value }': { $count } hosts or none, separated by commas
parse-keycode = '{ $value }': not a keycode (a key, ctrl+c, mouse1, pad5, dpad-up, mo(1), lt(1,space), mt(shift,a), none, trans or a number)
parse-control = '{ $value }': not a control (a key, mouse1–mouse16, pad1–pad32, hat-up, or an axis direction like x- or wheel+)
parse-macro-step = '{ $value }': not a macro step (text:…, tap:<keycode>, down:<keycode>, up:<keycode>, delay:<ms>)
parse-unknown-setting = unknown setting

## The window: sidebar and header

window-title = { -product } { $version }
window-title-sim = { -product } { $version } (simulated)
simulated-kvm = simulated KVM
page-overview = Overview
page-ports = Ports
page-displays = Displays
page-keyboard = Keyboard
page-keymaps = Keymaps
keymaps = Keymaps
keymaps-note = Four keymaps, each of eight layers: what every key, mouse and gamepad button, and every axis does. Each profile uses one of them, or none (then every device does what it says). A keymap changes only devices in the Normalized mode; the Vial app edits the keyboard part of the active profile's keymap.
keymap-layer-title = Keymap { $keymap }, layer { $layer }
map-keyboard = Keyboard
map-mouse = Mouse
map-gamepad = Gamepad
map-learn = Learn
map-learn-hover = Press a control on a device to choose it here. Meanwhile the controls reach no host.
map-learn-select = Press a control on any device to choose it ({ $seconds } s)
map-learn-assign = Press what { $control } should do, on any device ({ $seconds } s)
map-learn-held = Held: { $controls }
map-learn-none-held = Held: nothing
map-learn-escape = Hold Esc for 3 s to stop. Meanwhile the controls reach no host.
map-learn-escape-held = Keep holding Esc: learning stops in { $seconds } s. Let go sooner, and Esc is the control pressed.
map-learn-stop = Stop learning
map-clear = Clear
map-keymap-unused = The active profile ({ $profile }) uses { $uses }: what you change here does nothing until a profile uses this keymap.
map-keymap-no = no keymap
map-keymap-n = keymap { $n }
map-use-here = Use this keymap in { $profile }
map-not-normalized = Keymaps change only devices in the Normalized mode. Not going through them now: { $devices }.
map-normalize = Make { $device } Normalized
map-device-layers = Device layers (macro pads)
map-device-layers-note = A device with a layer of its own has its keys and buttons read on that layer first; what is transparent there falls through to the layers below. A second keyboard or a macro pad set to layer 5, say, does what layer 5 says, and the main keyboard stays as it is. Only devices in the Normalized mode go through keymaps.
map-device-layer-none = None (the shared layers)
map-device-layer-n = Layer { $layer }
map-not-active = Only the PC the input goes to shows the controls held, learns them and calibrates: switch the KVM to this PC first.
map-control = Control: { $control }
map-axes = Axes
map-keymap = Keymap
map-layer = Layer
map-used-by = Used by
map-used-by-hover = The profile's normalized devices go through this keymap
map-virtual-gamepad = Virtual gamepad for the PCs
map-gamepad-off = Off
map-gamepad-hid = HID gamepad
map-virtual-gamepad-note = What the keymaps send to a gamepad, and gamepads in the Normalized mode, reach the PCs as this gamepad. Off unless a game needs it: a controller nobody uses can confuse games. Changing it enumerates the KVM again.
map-other-keys = Keys not drawn
map-more-buttons = Buttons 6–16
map-axis-buttons = Motion and wheel as buttons (when an axis rule makes them buttons)
map-extra-buttons = More buttons: name them as you like (kept on this computer)
map-name-hint = name
map-device = Device
map-no-device = none plugged in
map-calibration = Calibration
map-calibrate = Calibrate
map-calibration-reset = Reset
map-calibrate-move = Move every stick and trigger to its limits, then press Done.
map-calibrate-done = Done
map-calibrate-let-go = Let go of everything…
map-does = Does: { $action }
map-as-it-says = As it says
map-nothing = Nothing
map-transparent = Transparent
map-transparent-hover = What the layers below make of it
map-press-target = Press what it should do
map-press-target-hover = The next control pressed, on any device, gives its own action to this one
map-choose = Choose…
map-group-mouse = Mouse buttons and mouse keys
map-group-gamepad = Gamepad buttons and d-pad
map-group-layers = Layers: while held (MO), toggle (TG), only (TO), one shot (OSL), tap toggle (TT)
map-group-media = Media and system
map-axes-note = Each axis on this layer: where it goes, scaled, inverted, with a deadzone. A stick on the mouse moves it at a speed, the mouse on a stick pushes it and lets it spring back, an axis as buttons presses its two directions.
map-axis = Axis
map-live = Now
map-target = Goes to
map-scale = Scale
map-invert = Invert
map-deadzone = Deadzone
map-param = Speed
map-param-hover = Stick to mouse: counts per 8 ms at full deflection; the direction (wheel up or down) comes from Invert or a negative scale. Mouse to stick: how fast it springs back (0: it stays). As buttons: the threshold, in 256ths.
map-sec-layers = Layers
map-sec-macros = Macros
map-sec-dances = Tap dances
map-sec-combos = Combos
map-sec-overrides = Key overrides
map-sec-repeats = Repeat keys
map-sec-settings = Timing and options
map-sec-monitor = Monitor
map-sec-hosts = Hosts
map-macros-note = Sixteen macros, shared by all keymaps, played by a control set to macro(n): one step per line, text:…, tap:…, down:… and up:… with a keycode typed as elsewhere, delay:… in ms. Text is typed through the keyboard layout of the host it goes to (Hosts).
map-macro-too-long = The macros don't fit their 2 KB, or a text step has a character other than ASCII.
map-discard = Discard
map-remove = Remove
map-dances-note = A control set to td(n) does one thing tapped, another held, another tapped twice and another tapped and then held, on any device: a gamepad button too.
map-dance-tap = Tap
map-dance-hold = Hold
map-dance-double = Double tap
map-dance-tap-hold = Tap, then hold
map-term = Tapping term
map-combos-note = Controls pressed together do something of their own: up to four keycodes as they are on the layer (pad1 and pad2 for two gamepad buttons).
map-combo-keys = Together
map-combo-output = Does
map-overrides-note = With these modifiers held, a key sends another one: Shift+Backspace as Delete, say.
map-ko-mods = With
map-ko-trigger = Key
map-ko-replacement = Sends
map-ko-negative = Not with
map-ko-suppress = Held back
map-entry-on = On
map-repeats-note = After the first key, the Alternate Repeat key sends the second: after Left, Right.
map-repeat-after = After
map-repeat-alt = Alternate
map-repeat-mods = Allowed modifiers
map-settings-note = Shared by all keymaps, as in Vial's QMK settings. Times in milliseconds.
map-set-tapping-term = Tapping term: shorter is a tap, longer a hold
map-set-permissive-hold = Permissive hold: another key tapped meanwhile makes it a hold
map-set-hold-on-other = Hold on other key press
map-set-retro-tapping = Retro tapping: held alone and let go, it taps
map-set-chordal-hold = Chordal hold: a key on the same hand makes it a tap
map-set-quick-tap-term = Quick tap term: pressed again this soon, it repeats its tap
map-set-flow-tap-term = Flow tap term: pressed this soon after a letter, it taps (0: off)
map-set-tapping-toggle = Taps that toggle a TT layer
map-set-tap-code-delay = Tap code delay
map-set-caps-delay = Caps Lock tap delay
map-set-combo-term = Combo term
map-set-oneshot-timeout = One-shot timeout (0: none)
map-set-oneshot-tap-toggle = Taps that lock a one-shot key
map-set-auto-shift = Auto shift (bits)
map-set-auto-shift-timeout = Auto shift timeout
map-set-grave-esc = Grave Escape overrides (bits)
map-set-magic = Magic settings (bits)
map-set-mouse-delay = Mouse keys: delay
map-set-mouse-interval = Mouse keys: interval
map-set-mouse-delta = Mouse keys: step
map-set-mouse-max-speed = Mouse keys: top speed
map-set-mouse-time-to-max = Mouse keys: time to top speed
map-set-wheel-delay = Wheel keys: delay
map-set-wheel-interval = Wheel keys: interval
map-set-wheel-max-speed = Wheel keys: top speed
map-set-wheel-time-to-max = Wheel keys: time to top speed
map-monitor-note = A device's reports as they arrive: bits its descriptor declares are tinted, bits that change light up. Select bits (click, then Shift-click) and make them a gamepad button or axis: a game controller's touch pad, say, that its descriptor hides.
map-monitor-report = Interface { $iface }, report { $id } ({ $count } seen)
map-monitor-waiting = Use the device: its reports show here.
map-fields = Field overrides
map-fields-note = Kept with the device. A field becomes a gamepad button or axis of it, which every keymap can map then.
map-field-entry = Interface { $iface }, report { $id }: { $bits } bits from bit { $bit } → { $target }
map-field-select = Select bits in a report above to make them a control.
map-field-selected = Selected: { $bits } bits from bit { $first }
map-field-signed = Signed
map-field-invert = Inverted
map-field-make = Make it a control
map-field-full = A device has { $max } field overrides at most.
map-hosts-note = Each host's keyboard layout: macro text is typed through it, and the keyboard picture shows its legends. What each host is offered, and in colour what it took.
map-layout = Keyboard layout
map-outputs = Outputs
map-outputs-none = Not set up
map-outputs-note = A { -wireless(case: "lower") } host takes what it subscribes to; one that takes no gamepad gets the profile's fallback keymap.
map-out-keyboard = Keyboard
map-out-mouse = Mouse
map-out-media = Media keys
map-out-pointer = Absolute pointer
map-out-gamepad = Gamepad
map-out-mirrors = Mirrored devices
map-fallback = Where the gamepad can't go
map-fallback-note = A host that takes no gamepad (a PC with the virtual gamepad off, a { -wireless(case: "lower") } host that didn't subscribe to it) gets this keymap instead of the profile's own: sticks to the mouse and buttons to keys, say.
map-fallback-keymap = Fallback keymap
map-keymap-none = none
map-group-kvm = The KVM's actions
map-physical = Keyboard
map-physical-auto = As the layout's ({ $physical })
map-legends = Legends: { $layout } ({ $host })
layout-us = English (US)
layout-gb = English (UK)
layout-de = German
layout-ch = Swiss German
layout-fr = French
layout-es = Spanish
layout-it = Italian
layout-pt = Portuguese
layout-no = Norwegian
layout-se = Swedish / Finnish
layout-dk = Danish
layout-jp = Japanese
layout-br = Portuguese (Brazil)
pad-back = Back
pad-start = Start
pad-home = Home
map-pad-look = Drawn as
map-pad-look-auto = As the device: { $style }
pad-style-generic = Generic: buttons by number
pad-style-offset = Offset sticks, lettered buttons
pad-style-symmetric = Sticks side by side, shapes, touch pad
pad-share = Share
pad-options = Options
pad-touch-pad = Touch pad
pad-mute = Mute
pad-touch = Touch
page-settings = Settings
page-firmware = Firmware
page-wireless = { -wireless }
light-mode = Light mode
dark-mode = Dark mode
no-kvm-connected = No KVM connected
leds = LEDs
active-pc = Active PC
board-degraded-note = The board couldn't be identified for sure, so PC3 and PC4 are off and the rest runs as on a 0.21.0 board. The Firmware page's diagnostics say more; an update or a restart may help.
profile = Profile
connected-to = Connected · { $device }
reading = Reading…
not-connected = Not connected

## Overview

chip-active = ACTIVE
chip-this-computer = this computer
pc-vbus = VBUS { $volts } V · offers { $offers }
pc-offers = offers { $offers }
pc-feeds = powers the KVM
pc-held = kept off the KVM's supply
middle-empty = nothing plugged in
middle-discovering = finding out what is plugged in
middle-pc = a PC
middle-charger = a charger (powers the KVM)
middle-link-box = a switch box
middle-foreign = a USB device the KVM doesn't use
middle-unavailable = off: its port controller didn't answer
showing = Showing
switch-here = Switch here
front-ports = Front ports
unnamed-device = (unnamed device)
host-has-input = { $host } gets the keyboard and mouse over { -wireless(case: "lower") }. Ports in passthrough stay with { $pc }.
power = Power
power-left = From { $source }, about { $milliamps } mA left for the front ports
power-supply = From { $source }: { $volts } V, lowest { $lowest } V in the last minute
power-declared = Front devices declare up to { $declared } mA (estimated available: { $milliamps } mA). The supply voltage is stable.
supply-sags = The 5 V sags under the load: the source or its cable can't quite keep up. The PWR port would help.
supply-low = The 5 V drops under 4.4 V: front devices may drop out. Use the PWR port.
selftest-line = Self-test { $result }
recent = Recent

## Ports

port-keyboard = Keyboard port
port-mouse = Mouse port
port-aux1 = Aux 1 port
port-aux2 = Aux 2 port
redetect = Re-detect
mode = Mode
no-device = No device
port-module-summary = { -wireless } module, not for the PCs
port-module-note = This port holds the KVM's { -wireless(case: "lower") } module, an ESP32 board: it serves the { -wireless(case: "lower") } hosts and is not attached to a PC. Unplug the board to use the port for a device again. To reach an ESP32 board of your own from a PC, set this port to a passthrough mode: an ESP32 board then goes to the PC as it is.
running-mode = Running { $mode }
up-to-ma = up to { $milliamps } mA
over-current-faults = { $count ->
    [one] { $count } over-current fault
   *[other] { $count } over-current faults
}
profiles = Profiles
profiles-note = Each profile sets every device's mode and where its input goes: to the active host, or pinned to one whichever is active. E.g. emulated devices for work and passthrough for games. A long press on the KVM's key selects the next one (Keyboard page); the active one is in bold.
make-active = Make active
device = Device
routing = Its input goes to
port-module-short = the { -wireless(case: "lower") } module
name = Name
profiles-in-use = Profiles in use:
remember-profile = Power up in the profile last active (otherwise in profile 0, and choosing a profile writes nothing to the KVM's flash)
config-locked = Configuration from software is turned off at the KVM.
config-locked-how = To turn it back on: Settings → Software control, then press the key on the KVM.

## Keyboard

hotkeys = Hotkeys
hotkey-toggle = Toggle PC
hotkey-next = Next host
hotkey-host = Select { $host }
hotkey-prev = Previous host
hotkey-next-profile = Next profile
hotkey-prev-profile = Previous profile
hotkey-profile = Select profile { $profile }
hotkey-aux2-port = Cycle the Aux 2 port's mode
hotkey-add = Add hotkey
hotkey-remove = Remove
hotkey-action-hover = What this hotkey does
hotkeys-full = All { $max } hotkeys are in use.
hotkeys-none = No hotkeys yet.
cant-learn-not-active = Only the active PC can learn a hotkey: switch the KVM to this PC first
cant-learn-no-keyboard = No keyboard that the KVM reads is plugged in
learning-another = Learning another hotkey
learned-with-warning = { $warning } Apply uses it anyway.
learned = Learned from the keyboard. Apply uses it.
not-learned = Not learned: { $why }.
kvm-no-answer = The KVM didn't answer.
learn-hint-sim = Or press Learn, then the hotkey in this window: it plays the simulated KVM's keyboard.
learn-hint = Or press Learn, then the hotkey on the KVM's keyboard.
press-the-hotkey = Press the hotkey… { $seconds } s
apply = Apply
cancel = Cancel
learn = Learn
learn-hover = Press the hotkey on the KVM's keyboard instead of typing it
passthrough-keyboard-note = A keyboard in Passthrough goes straight to the PC: the KVM doesn't see it, so no hotkey works on it, and none is learned from it.
double-tap-window = ms double-tap window
kvm-key = The key on the KVM
tap = Tap
long-press = Long press
press-tap = tap
press-long-from = long press from { $seconds } s
held-for-long-press = Held for a long press:
kvm-key-note = Whatever is set here, a press confirms a firmware update waiting for it, and in standby the first press only wakes the KVM.
keymap-vial = Keymap (Vial)
keymap-note = The Vial app edits the keyboard part of the active profile's keymap (the Keymaps page), or of keymap 0 while the profile uses none, as long as its interface is shown. Changing the interface makes both PCs detect the KVM again (about 1 s).
vial-interface = Vial interface:
vial-off = Off
vial-auto = Auto (when no mirrored device needs the endpoint)
vial-always = Always

## Settings

this-computer = This computer
autostart = Start with the system, in the tray
could-not-change = Could not change it: { $error }
appearance = Appearance:
theme-system = System
theme-dark = Dark
theme-light = Light
language = Language:
language-system = System
brightness = brightness
pc-colour = { $pc } colour
pc-side = PC side
polling = Polling:
polling-125us = 125 µs (lowest latency)
polling-1ms = 1 ms (for picky BIOSes)
power-cycle = Power-cycle passthrough devices when they switch PCs
standby = When the PCs are off or asleep
standby-note = When no PC has used the KVM for 10 s, its LEDs go dark and the front ports switch off. A PC that turns on, or a press on the KVM's key, wakes it.
auto-select = Follow the PC that is on: when the active PC is switched off, the next PC that is on becomes active
standby-wake = Keep keyboard and mouse powered while a PC sleeps, so a key press wakes it
standby-glow = Let the key glow in standby (otherwise all LEDs are dark)
factory-settings = Factory settings
unsaved-changes = Unsaved changes are written in a few seconds.
software-control = Software control
software-control-note = Either PC can turn these off. Turning them back on takes the key on the KVM: a press within { $seconds } s of asking for it here, or holding the key while the KVM powers up.
allow-switching = Allow switching from software
allow-config = Allow configuration from software
not-turned-on = Not turned on: the key on the KVM wasn't pressed in time.
press-key-to-confirm = Press the key on the KVM to confirm ({ $seconds } s left). Its LED pulses white.
confirm-lock-switching = Turn off switching from software?
confirm-lock-config = Turn off configuration from software?
turn-off = Turn off

## Firmware

versions = Versions
app-version = This app
wireless-module = { -wireless } module
hardware = Hardware
serial = Serial
uptime = Uptime
gave-up-note-chip = The KVM stopped trying after 5 failed attempts in a row, so it doesn't reprogram the chip at every power-up. It tries again with a new firmware, when its key is held while it powers up, or now:
try-again = Try again (the KVM restarts)
update = Update
image-file = Image file:
install = Install
press-key-to-install = Press the key on the KVM to install the update.
installed = Installed; the KVM restarts.
installed-module-next = Installed; the KVM restarts, then the { -wireless(case: "lower") } module gets its firmware.
installed-module = The { -wireless(case: "lower") } module is updated; it restarts.
update-complete = Done: the KVM runs firmware { $version }.
update-complete-module = Done: the KVM and its { -wireless(case: "lower") } module run firmware { $version }.
fw-file-title = Firmware file
fw-file-hint = a release's folder, kvm-rp2354.bin or a .uf2
browse = Browse…
fw-shipped = Shipped firmware
fw-shipped-note = shipped with this app
fw-file-is = Firmware { $version } for hardware { $major }.x
fw-same = The KVM runs this version already.
fw-newer = Newer than the KVM's { $kvm }.
fw-older = Older than the KVM's { $kvm }: installing it goes back.
fw-no-file = No firmware chosen: pick a file or a release's folder.
update-over-pc-note = Over this computer's port, to the KVM that runs. The new firmware starts on trial: if it doesn't come up, the KVM goes back to the old one.
pick-firmware = Choose the KVM's firmware
firmware-files = KVM firmware
boot-title = In the bootloader (PWR/SERVICE port)
boot-kvm = { -product } with firmware { $version }; an update goes into partition { $slot }.
boot-kvm-empty = { -product } without firmware; it goes into partition { $slot }.
boot-new = A new board: nothing on it yet. Setting it up writes the partition table and the firmware.
boot-new-unpartitioned = Firmware { $version }, but no partition table (flashed by a debug probe). Setting it up writes both.
boot-kvm-previous = { -product } with firmware { $version } and the flash layout from before 0.1.51. Setting it up writes the new layout and the firmware.
boot-other = Not a { -product }: an RP2350 with another partition table or other firmware. Nothing is installed on it.
boot-unknown-note = Without it, this app can't tell a { -product } from a new board: install only on a { -product } that has firmware, and set up only a new one.
boot-drive = Drive: { $path }
boot-no-drive-note = Its drive isn't mounted: installing mounts it, or open it in the file manager first.
boot-set-up = Set up
boot-writes = Writes { $file }: firmware { $version } for hardware { $major }.x
boot-writing = writing
boot-restart = Restart without installing
boot-restart-hover = Leaves the bootloader: the board starts the firmware it has.
boot-installed = Installed: the board restarts with the new firmware. Connect it to the PCs to use it.
boot-none-title = Install over the PWR/SERVICE port
boot-none-note = For a new board, or one whose firmware doesn't start: connect this computer to the KVM's PWR/SERVICE port. A new board shows up here by itself; any other when its pinhole button is held while it is plugged in.
boot-found-hint = A { -product } waits in its bootloader on the PWR/SERVICE port.
open-firmware-page = Firmware page
identify = Identify (blink the LEDs)
diagnostics = Diagnostics
measuring = Measuring…
diag-bad = { $count } bad
diag-warnings = { $count ->
    [one] { $count } warning
   *[other] { $count } warnings
}
diag-all-good = all good
diag-readings = { $count } readings, { $seconds } s ago
copy = Copy
copy-hover = Copy the readings as text
mismatch-title = Firmware of another version
mismatch-note = The KVM's firmware and this program are different versions: until they match, only the firmware update works. Install the firmware that came with this program.
not-allowed-title = Allow this computer
not-allowed-note = This computer reaches the KVM over the { -wireless(case: "lower") } link, as one of its { -wireless(case: "lower") } hosts. It may control the KVM only once the KVM's key allowed it: ask here, then tap the key on the KVM. (A PC connected over USB can allow it too, on the { -wireless } page.)
not-allowed-ask = Ask the KVM
host-may-control-check = May control the KVM
host-may-control-hover = Its { -product } software may change settings and switch over the { -wireless(case: "lower") } link (no firmware updates: those go over USB). Turning it on waits for a tap on the KVM's key.
fw-over-wireless = Firmware updates go over USB: this computer reaches the KVM over the { -wireless(case: "lower") } link. Update from a PC connected to the KVM, or connect this one to a PC port.
looking-for-kvm = Looking for the KVM…
plug-in-kvm = Plug the KVM into this computer.
udev-hint = Installed from source? Then install software/odkvmctl/udev/70-opendyn-kvm.rules (DEVELOPMENT.md).
try-sim-title = No { -product } yet?
try-sim-note = Try the app with a simulated KVM. Switching, the ports, hotkeys, profiles and firmware updates act on a made-up KVM; what doesn't need one is real: the monitors set up on the Displays page switch their inputs along (DDC/CI), and the { -hop } page can detect this computer's screens. The simulator ends when the app closes.
try-sim = Try with a simulated KVM
sim-banner-title = Simulated KVM
sim-banner = Nothing here reaches a real KVM. The monitors set up on the Displays page are real and switch along.
sim-leave = Leave the simulator
sim-kvm-found = An { -product } is plugged in.
sim-use-kvm = Use it
web-connect-note = Nothing here reaches a real KVM yet. Connect yours: over USB from a PC connected to it, or over the { -wireless(case: "lower") } link from a computer paired as one of its hosts. The browser asks which device.
web-connect-usb = Connect over USB…
web-connect-wireless = Connect over the { -wireless(case: "lower") } link…
web-no-api = This browser can't reach a KVM (it has neither WebHID nor Web Bluetooth): use a Chromium-based browser, or the { -product } app.
web-connected = A real KVM, reached from this browser.
web-back-to-sim = Back to the simulator
web-kvm-gone = The KVM went away: back to the simulator.
web-describe-usb = { $name } over USB, in this browser
web-describe-wireless = { $name } over the { -wireless(case: "lower") } link, in this browser

## Wireless hosts (the Bluetooth feature; its name is the -wireless term)

host-connecting = connecting…
host-hover = { -wireless }, { $state }
send = Send
cancel-pairing = Cancel pairing
host-pairing = A { -wireless(case: "lower") } host is pairing
passkey-text = The host shows six digits: type them on the KVM's keyboard and press Enter (Escape cancels), or enter them here. Until then the KVM's keyboard types nowhere else.
passkey-typed = On the KVM's keyboard: { $digits }
module-is = The module is { $state }.
module-needs-update = The { -wireless(case: "lower") } module needs an update.
module-needs-update-note = It runs another firmware than the KVM, or none. The KVM doesn't keep the module's firmware: this app sends it, from the KVM's release. Until then { -wireless(case: "lower") } is off; the two PCs work as before.
update-module = Update the { -wireless(case: "lower") } module
module-programming-note = Its firmware comes from this computer, through the KVM, which takes about 20 s. { -wireless } hosts reconnect when it is done.
module-on-port = The module is an ESP32 board on the { $port }.
pair-new-host = Pair a new host
pair-note = Makes the KVM discoverable as "{ -product }" for a minute. Pair it from the PC, tablet or phone in its { -host-pairing-settings }, as a keyboard. If the host shows six digits, type them on the KVM's keyboard and press Enter.
pair = Pair
slots-full = Forget a host first: all four slots are in use
discoverable = Discoverable · { $seconds } s
stop = Stop
hosts = Hosts
hosts-note = { -wireless } hosts get the KVM's own keyboard and mouse (mirroring, identity and passthrough stay with the PCs). "Stay connected" makes switching instant, and "Stay connected, fast" also keeps the pointer smooth right after a { -hop(case: "lower") } onto the host, for a little of its battery; "Only while selected" suits phones and tablets that hide their on-screen keyboard while a keyboard is connected.
slot-free = free
active = active
forget = Forget
forget-hover = Removes the pairing. To pair it again, remove "{ -product }" on the host too.
link-every = Every { $ms } ms
link-may-skip = { $count ->
    [one] may skip { $count }
   *[other] may skip { $count }
}
link-signal = signal { $dbm } dBm
policy-stay = Stay connected
policy-on-select = Only while selected
policy-stay-fast = Stay connected, fast
policy-stay-hover = Connected all the time, and switching to the host is instant. While another target is active it is polled slowly (every 30–50 ms) to spare the radio, so the pointer moves in steps for up to a second after a switch or a { -hop(case: "lower") } onto it.
policy-stay-fast-hover = Connected all the time, and polled fast (every 7.5–15 ms) even while another target is active, so the pointer moves smoothly from the start after a switch or a { -hop(case: "lower") } onto it. Costs the host a little battery and the KVM some radio time.
policy-on-select-hover = Connected only while it is the target: for phones and tablets that hide their on-screen keyboard while a keyboard is connected.
a-host = a { -wireless(case: "lower") } host
pair-new-device = Pair a device
pair-device-note = Looks for keyboards and mice for a minute. Put the device in pairing mode near the KVM; it shows up below. A keyboard that asks for it gets six digits to type on it, then Enter.
look-for-devices = Look for devices
looking = Looking · { $seconds } s
found-none = Nothing found yet
device-slots-full = Forget a device first: all four slots are in use
devices = Devices
devices-note = Paired devices are the KVM's devices as the front ports' are: their mode and where their input goes are on the Ports page, in each profile. A pinned device types into its host whichever is active.
device-away = away
device-unsupported = not supported
battery = battery { $percent } %
forget-device-hover = Removes the pairing. To pair it again, put the device in pairing mode.

## Tray

tray-not-connected = { -product }: not connected
tray-host-active = { -product }: { $host } active ({ -wireless(case: "lower") })
tray-pc-active = { -product }: { $pc } active
tray-switch-to = Switch to { $target }
tray-open = Open
tray-quit = Quit

## Recent events

ev-switched = Switched to { $target } ({ $source })
ev-port-changed = { $port } changed
ev-pc-changed = { $pc }'s port changed
ev-boxes-changed = the switch boxes changed
ev-fault-port = { $port }: { $fault }
ev-fault = Fault: { $fault }
ev-setting-changed = Setting { $name } changed
ev-hotkey-learned = Hotkey learned: { $hotkey }
ev-hotkey-not-learned = Learning a hotkey: { $why }
ev-pairing-open = { -wireless } pairing open
ev-pairing-closed = { -wireless } pairing closed
ev-passkey-wanted = A { -wireless(case: "lower") } host asks for its passkey
ev-paired = Paired: { $host } (slot { $slot }; name it on the { -wireless } page)
ev-forgot = Forgot the { -wireless(case: "lower") } host { $host }
ev-device-paired = Paired: { $device } ({ -wireless(case: "lower") } device { $slot })
ev-device-forgot = Forgot the { -wireless(case: "lower") } device { $device }
ev-host-connected = { $host } connected
ev-host-disconnected = { $host } disconnected
ev-switched-host = Switched to { $host } ({ -wireless(case: "lower") })
ev-monitor-not-switched = Monitor not switched: { $error }
fault-over-current = over-current
fault-enumeration = enumeration failed
fault-link-down = link down
fault-power-budget = not enough power
fault-hub = hub error
fault-bt-settings-held = a { -wireless(case: "lower") } host changes its settings too often; the module no longer saves them, to spare its flash
kvm-refused = The KVM refused: { $why }.

## Displays: monitors that follow the KVM (DDC/CI)

profile-n = Profile { $n }
arrangement-n = Arrangement { $n }
display-follow = Follows the KVM
display-pc1 = Stays on PC1
display-pc2 = Stays on PC2
display-pc3 = Stays on PC3
display-pc4 = Stays on PC4
display-off = Not switched
input-none-pc = — not switched
input-none-host = — stays on the PC
display-switched = { $monitor } switched to { $input }
displays-title = Monitor inputs follow the KVM
displays-note = When the KVM switches PCs (or to a { -wireless(case: "lower") } host) or profiles, this computer switches the monitors below (DDC/CI): each profile can have a monitor follow the KVM, stay on one PC, or leave it alone. The KVM tells both PCs about every change, so set each monitor up on one PC if you can.
displays-two-pcs = The two PCs don't share these settings: a monitor set up on both gets every command twice, and follows neither set-up if they differ. One PC is enough if the monitor listens on an input it is not showing: "Show PC1" / "Show PC2" away from this PC and back tells. If it doesn't come back, set it up the same way on both PCs.
boxes-title = Switch boxes
boxes-none = No switch box found. A box on a rear port of the KVM (PC3 or PC4), on a front port through an A-to-C cable, or on this computer's USB shows here, and follows the KVM like the monitors above.
boxes-slots-full = The KVM keeps settings for eight boxes, and all eight are taken: free one with odkvmctl config set boxN free.
box-title = Switch box
box-firmware = firmware { $version }
box-identify = Blink its LED
box-input = { $input }
box-input-driven = { $input } (signal)
box-no-input = no input selected
box-input-is = Input { $input }
box-input-unused = — unused
box-retrain = Retrain the video link on a switch
box-retrain-hover = Most monitors find the new PC faster with it; turn it off if one blanks for too long.
displays-ddc-on = DDC/CI must be on in the monitor's own menu.
look-again = Look for monitors again
asking-monitors = Asking the monitors…
this-computer-is = This computer is { $pc }
kvm-not-connected = KVM not connected
no-monitor = No monitor answered. Check that DDC/CI is on in the monitor's menu.
saved-not-connected = Saved, not connected now
input-other = other
input-other-hover = An input the monitor doesn't list, in hex (e.g. 0x0F), then Enter
use-current = Use current
use-current-hover = The input this monitor shows now
show-target = Show { $target }
monitor-shows = shows { $input }
not-answering = not answering
target-input = { $target } input
displays-hosts-note = { -wireless } hosts are optional: while one has the keyboard and mouse, a monitor that follows the KVM shows it if it has an input here, and stays on the PC otherwise.
in-each-profile = In each profile:
input-missing = A profile needs an input that isn't chosen above.
could-not-save = Could not save this computer's settings: { $error }
input-unknown = Input { $value }
ddc-no-answer = no answer (is DDC/CI on in the monitor's menu?)
ddc-garbled = garbled answer
ddc-unexpected = unexpected answer
ddc-unsupported-code = the monitor does not support it
ddc-not-connected = { $id }: not connected
ddc-unsupported-os = DDC/CI is only supported on Windows, Linux and macOS
ddc-no-channel = the system offers no DDC/CI on this connection (try another port, cable or adapter)
ddc-no-access = { $path }: no access. Install the package, or the udev rule from the README, then log in again.
ddc-no-i2c-dev = { $path }: missing, the i2c-dev module is not loaded. Install the package, or load it as the README says.

## Talking to the KVM

error-timeout = the KVM did not answer
error-device = the KVM refused: { $why }
error-protocol = protocol error: { $error }
protocol-unexpected = unexpected answer { $answer }
protocol-update-ended = update ended in state { $state }
error-not-confirmed = the key on the KVM wasn't pressed in time: nothing changed
error-mismatch = This KVM runs firmware { $firmware }, which this program ({ $app }) can't talk to: install the firmware that came with it, on the Firmware page or with odkvmctl update.
host-n = Host { $n }
hid-open-linux = { $error } (install software/odkvmctl/udev/70-opendyn-kvm.rules for access without root)
no-kvm-found = no { -product } found
ble-describe = { $name } over the { -wireless(case: "lower") } link ({ $address })
ble-lost = the { -wireless(case: "lower") } link to the KVM went away
ble-gone = the KVM's control service is no longer on the { -wireless(case: "lower") } link
ble-no-adapter = this computer has no { -wireless(case: "lower") } adapter that is on

## Firmware files

img-damaged-uf2 = damaged UF2 file
img-uf2-partition-table = this UF2 also holds the partition table (kvm-first.uf2); use kvm-rp2354.uf2 or kvm-rp2354.bin
img-uf2-other-chip = UF2 for another chip (family { $family })
img-uf2-out-of-range = UF2 block at { $address } out of range
img-too-big = { $kb } KB is more than a firmware partition holds ({ $max } KB)
img-not-rp2354b = not RP2354B firmware (no RP2350 image definition)
img-wrong-kind = RP2350 image of the wrong kind (flags { $flags })
img-no-fw-id = not { -product } firmware (no firmware ID)
img-other-hardware = firmware { $version } is for hardware { $major }.x, this KVM is hardware { $hw }
img-layout-changed = The flash layout changed with firmware { $since }: firmware { $image } can't go over a PC port onto this KVM's { $kvm }. Install it from the PWR/SERVICE port (odkvmctl reboot bootloader, or the pinhole held while plugging in), where setting the board up writes the new layout.
img-not-first = not a first-install UF2 (kvm-first.uf2: partition table and firmware)
fw-read = { $file }: { $error }
fw-not-in-folder = no { $name } in { $folder }
fw-module-mismatch = { $file } is { -wireless(case: "lower") } module firmware { $module }: it must come from the same release as the KVM firmware ({ $version }).
fw-module-damaged = { $file } is not { -wireless(case: "lower") } module firmware (damaged?)
fw-no-module = no kvm-module-*.bin (the { -wireless(case: "lower") } module's firmware) in { $folder }
boot-no-picoboot = the boot ROM shows no PICOBOOT interface
boot-no-permission = no permission for the RP2350 boot ROM (USB 2e8a:000f): install the udev rule (software/odkvmctl/udev/70-opendyn-kvm.rules)
boot-no-access = can't open the RP2350 boot ROM: { $error }
boot-usb = USB: { $error }
boot-rom-ignored = the boot ROM ignored the file (not for this board's partitions)
boot-rom-locked = another program holds the boot ROM (picotool?)
boot-rom-bad-address = the boot ROM stopped: an address outside the flash
boot-rom-write-error = the boot ROM couldn't write the flash
boot-rom-reboot-failure = the boot ROM wrote the firmware but couldn't start it
boot-no-drive = the boot ROM's drive (RP2350) isn't mounted: open it in the file manager, then install again
boot-write = writing to the boot ROM's drive: { $error }
boot-no-restart = the board didn't restart after the copy (nothing for 20 s)

## odkvmctl: help

cli-about = Control the { -product } switch
cli-sim = Talk to a built-in simulated KVM instead of the real one
cli-status = Show the KVM's state (the default)
cli-diag = Measure the KVM's clocks, voltages, temperatures and USB links, each graded good, warning or bad; exits with 1 if anything is bad
cli-list = List the KVM control interfaces this computer can see
cli-watch = Print events (switches, port changes, faults) as they happen
cli-switch = Switch the keyboard, mouse and other device to a PC, or (with the { -wireless(case: "lower") } module) to a { -wireless(case: "lower") } host
cli-wireless = { -wireless } hosts (KVMs with the module): list them (the default), pair a new one, forget, name one, or set what happens to a host while another target is active
cli-port = Show a front port, set its mode or routing, or detect its device again
cli-no-aux1 = This KVM has no Aux 1 port: boards have it from 0.19.0 on.
cli-device = { -wireless } devices (keyboards, mice) on KVMs with the module: list them (the default), look for one and pair it, forget one, set its mode or routing
cli-keymap = Keymaps: show them, set what a control or an axis does, learn controls, give a profile a keymap
cli-keymap-show = What a keymap (0–3; all without one) does differently from a fresh one, and which profiles use it
cli-keymap-set = Set what a control does in a keymap's layer: <keymap 0–3> <layer 0–7> <control> <keycode>
cli-keymap-axis = Set what an axis does in a keymap's layer
cli-keymap-axis-input = mouse-x, mouse-y, wheel, pan, x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-keymap-axis-target = trans, none, mouse-x, mouse-y, wheel, pan, buttons, pad-x … pad-dial
cli-keymap-axis-deadzone = Deadzone, in percent of the full deflection
cli-keymap-axis-param = Stick to mouse: counts per 8 ms at full deflection; mouse to stick: how fast it springs back (256ths per 8 ms, 0: not at all); to buttons: the threshold (256ths)
cli-keymap-learn = Print the controls of the normalized devices as you use them, for some seconds
cli-keymap-use = Give a profile (0–7) a keymap (0–3) or none
cli-keymap-range = keymaps are 0–3, layers 0–7
cli-keymap-title = Keymap { $keymap } (used by: { $profiles })
cli-keymap-unused = no profile
cli-keymap-entry = layer { $layer }: { $control } → { $keycode }
cli-keymap-axis-entry = layer { $layer }: { $axis } → { $target } × { $scale }
cli-keymap-fresh = as fresh: every control does what it says
cli-keymap-learning = Use the controls you want to know the names of ({ $seconds } s) …
cli-keymap-used = Profile { $profile } uses keymap { $keymap }.
cli-control-down = down
cli-control-up = up
cli-ev-control = control { $control } { $state }
cli-ev-axis = axis { $axis }: { $value }
cli-calibrate = A gamepad's axes: show their calibration, measure it, set or reset it
cli-calibrate-device = keyboard, mouse, other, wireless1 … wireless4
cli-calibrate-show = Each axis's minimum, centre, maximum and deadzone
cli-calibrate-set = Set an axis: minimum, centre, maximum (−32767 … 32767) and the deadzone (256ths)
cli-calibrate-measure = Measure: move every stick and trigger to its limits, then let go
cli-calibrate-reset = Back to uncalibrated
cli-calibrate-not-pad = only a gamepad's axes are calibrated (x … accelerator)
cli-calibrate-move = Move every stick and trigger to its limits ({ $seconds } s) …
cli-calibrate-let-go = Let go of everything …
cli-base-layer = A device's base layer: its keys and buttons are read on this layer first (a macro pad, a second keyboard)
cli-base-layer-layer = 1 … 7, or 0 for none; leave out to show it
cli-base-layer-show = { $device }: read on layer { $layer } first
cli-base-layer-none = { $device }: no base layer (the shared layers)
cli-base-layer-bad = { $value } is no layer: 0 … { $last }
cli-calibration = { $axis }: { $min } … { $centre } … { $max }, deadzone { $deadzone }
cli-monitor = A device's raw reports as they change, and the fields its descriptor declares: to find the bits a field override should read
cli-monitor-iface = Interface { $iface }: { $fields } fields
cli-monitor-field = report { $id }, bit { $bit }: { $count } × { $bits } bits, usage { $usage }
cli-monitor-start = Use the device ({ $seconds } s); changed bytes are marked with * …
cli-monitor-report = { $iface }: { $bytes }
cli-field = A device's field overrides: bits of its reports read as gamepad buttons or axes
cli-field-list = The device's field overrides
cli-field-set = Make bits a control: <n 0–7> <interface> <report ID (0: none)> <first bit after the report ID> <bits 1–16> <target>
cli-field-target = pad1–pad32, or an axis: x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-field-remove = Remove a field override
cli-field-entry = { $n }: interface { $iface }, report { $id }, { $bits } bits from bit { $bit } → { $target } { $flags }
cli-field-target-bad = '{ $value }': not a target (pad1–pad32, or an axis: x, y, z, rx, ry, rz, slider, dial, brake, accelerator)
cli-outputs = What each host is offered and took: keyboard, mouse, media keys, the absolute pointer, the gamepad
cli-outputs-none = { $host }: nothing (not set up)
cli-outputs-all = { $host }: { $outputs }
cli-outputs-idle = { $host }: takes nothing now (offered: { $outputs })
cli-outputs-some = { $host }: { $taken }; not taken: { $left }
cli-layout = Each host's keyboard layout, which macro text is typed through (and the app's keyboard picture shows)
cli-layout-host = pc1, pc2, host1 … host4
cli-layout-name = us, gb, de, ch, fr, es, it, pt, no, se, dk, jp, br
cli-layout-entry = { $host }: { $layout }
cli-device-map-which = keyboard, mouse, other, wireless1 … wireless4, or a { -wireless(case: "lower") } device's slot 1–4
cli-device-map-iface = Interface { $iface }:
cli-keymap-fallback = Give a profile (0–7) a keymap (0–3) for a host that can't take the gamepad, or none
cli-keymap-fallback-used = Where the gamepad can't go, profile { $profile } uses keymap { $keymap }.
cli-keymap-macro = The macros: show them, or set one: <n 0–15> <step> … (none: empty)
cli-keymap-macro-steps = text:hello, tap:ctrl+c, down:shift, up:shift, delay:100 (keycodes as for keymap set)
cli-keymap-dance = The tap dances: show them, or set one: <n 0–31> <tap> [<hold> [<double tap> [<tap and hold>]]]
cli-keymap-dance-term = Its tapping term in ms (0: the setting's)
cli-keymap-combo = The combos: show them, or set one: <n 0–31> <keycodes> <output>
cli-keymap-combo-keys = Up to four keycodes, comma-separated (pad1,pad2), or none
cli-combo-keys = A combo has one to four keycodes, comma-separated
cli-keymap-override = The key overrides: show them, or set one: <n 0–31> <trigger> <replacement>
cli-keymap-override-mods = Modifiers that must be held (ctrl+shift)
cli-keymap-override-negative = Modifiers that must not be held
cli-keymap-override-suppress = Modifiers held back while it replaces
cli-keymap-override-layers = The layers it works on, comma-separated (default: all)
cli-keymap-off = Store it switched off
cli-keymap-repeat = The alternate repeat keys: show them, or set one: <n 0–31> <keycode> <alternate>
cli-keymap-repeat-mods = Modifiers it allows
cli-keymap-setting = The keymaps' QMK settings: show them, or set one: <name> <value>
cli-macro-entry = macro { $n }: { $steps }
cli-macro-empty = macro { $n }: empty
cli-macro-range = macros are 0–{ $max }
cli-macro-too-long = the macros don't fit their 2 KB (or a text step has a character other than ASCII)
cli-dance-entry = tap dance { $n }: tap { $tap }, hold { $hold }, double tap { $double }, tap and hold { $taphold }, term { $term } ms
cli-combo-entry = combo { $n }: { $keys } → { $output }
cli-override-entry = key override { $n }: { $mods }+{ $trigger } → { $replacement } ({ $state })
cli-repeat-entry = alternate repeat { $n }: { $keycode } → { $alt } ({ $state })
cli-entry-on = on
cli-entry-off = off
cli-setting-entry = { $name } = { $value }
cli-device-list = The four device slots: state, name, address; while looking, the devices found
cli-device-scan = Look for devices to pair for 60 s, and list them as they show up (put the device in pairing mode)
cli-device-scan-stop = stop stops looking early
cli-device-pair = Pair a device found: its number in the list, or its address
cli-device-forget = Forget a device's pairing: slot 1-4, or all
cli-device-log = Show the wireless module's recent log as the KVM keeps it: connections, pairing, why a device was let go
cli-device-log-empty = The KVM holds no lines of the module's log yet.
cli-device-map = Show the report map the KVM holds for slot 1-4, and what its parser makes of it
cli-device-map-none = The KVM holds no report map for that slot (no device paired, or its map not read yet).
cli-device-map-bytes = Report map, { $bytes } bytes:
cli-device-map-ok = The KVM reads it: { $fields } fields.
cli-device-map-incomplete = The KVM reads part of it: { $fields } fields; the rest is more than it holds.
cli-device-map-error = The KVM can't read it: { $error }.
cli-route = follow (the active host), or pinned to one: pc1, pc2, host1-host4
cli-profile = List the profiles, make one active (profile next, profile 1, profile gaming), or change one (profile 1 name gaming, profile 1 mouse passthrough, profile 1 other passthrough pc2, profile 1 wireless1 - host2)
cli-profile-which = A profile's number or name, or next
cli-profile-setting = name, arrangement, or a device: keyboard, mouse, other, wireless1-wireless4 (then its mode, - to keep it)
cli-profile-route = For a device, its routing too: follow, pc1, pc2, host1-host4
cli-hotkey = The hotkeys: a list of up to 16 entries, each an action and its hotkey; without a subcommand, the list
cli-hotkey-list = Show the list
cli-hotkey-add = Add an entry: an action and its hotkey
cli-hotkey-set = Change an entry's hotkey, and with --action what it does
cli-hotkey-remove = Remove an entry
cli-hotkey-action = What it does: toggle-pc, next-host, prev-host, select-pc1, select-pc2, select-host1 to select-host4, next-profile, prev-profile, select-profile0 to select-profile3, other-port
cli-hotkey-new-action = What it does from now on (as for add)
cli-hotkey-spec = The hotkey: double:scrolllock, double:rctrl:noswallow, ctrl+alt+1, f13, none; or learn, to have the KVM learn it from the next keys pressed on its keyboard
cli-hotkey-entry = The entry's number in the list (1–16)
cli-hotkeys-none = No hotkeys.
cli-hotkeys-full = all { $max } entries of the list are in use: remove one first
cli-hotkey-no-entry = there is no entry { $n }: the list has entries 1 to { $max }
cli-hotkey-unused = entry { $n } is unused: give it an action with --action, or use add
cli-hotkey-removed = Entry { $n } removed.
cli-config = Read and change settings
cli-identify = Blink the KVM's LEDs
cli-update = Install firmware: onto a board waiting in its bootloader on the PWR/SERVICE port if there is one, else over a PC port the RP2354B's (asks for a press of the key on the KVM), then the { -wireless(case: "lower") } module's
cli-reboot = Restart the KVM, or put a chip into its bootloader
cli-display = Monitors whose input this computer can switch over DDC/CI (no KVM needed)
cli-box = Switch boxes: those the KVM drives and those on this computer's USB (no KVM needed for these)
cli-box-list = List the boxes, the input each shows and which host each input is
cli-box-select = Put a box on an input
cli-box-which = The box: its number in the list (1, 2, …), or usb1, usb2, … for one on this computer's USB
cli-box-input = a, b, c, or none
cli-box-identify = Blink a box's LED
cli-box-set = Set which host each of a box's inputs is
cli-box-inputs = The hosts on inputs A, B and C, separated by commas (pc1–pc4, host1–host4, none)
cli-box-no-retrain = Don't retrain the video link when switching
cli-power-cmd = Where the KVM takes its power from, and which rear port it prefers
cli-power-show = Show the power source and each PC port's power
cli-power-prefer = Prefer a rear port as the power source (another takes over when it has none)
cli-power-prefer-which = auto, pc1, pc2, pc3 or pc4
cli-display-list = The monitors, the input each shows and the inputs it offers (the default; takes a few seconds)
cli-display-input = Switch a monitor to an input, e.g. display input XYZ-1A2B-1234 0x11 (IDs from display list)
cli-hosts-list = The four host slots: name, state, policy
cli-hosts-pair = Make the KVM discoverable for 60 s as "{ -product }"; then pair it on the PC, tablet or phone. If the host shows six digits, type them on the KVM's keyboard and press Enter (or use passkey)
cli-hosts-pair-stop = stop closes pairing early
cli-hosts-passkey = The six digits a pairing host shows, when the KVM's keyboard isn't at hand
cli-hosts-forget = Forget a host's pairing: slot 1-4, or all
cli-hosts-name = Name a host slot (empty: "Host n")
cli-hosts-policy = stay: the host stays connected and switching to it is instant. stay-fast: as stay, and polled fast while not in use, so that the pointer is smooth right after a screen hop onto it (uses a little more of its battery). on-select: connected only while selected (for phones and tablets that hide their on-screen keyboard while a keyboard is connected)
cli-port-redetect = Detect the device again (needed after swapping a device on a passthrough port)
cli-config-get = Show one setting, or all of them
cli-config-set = Change a setting (see config get for names and current values)
cli-config-save = Write the settings to the KVM's flash now (otherwise done 5 s after the last change)
cli-config-reset = Back to factory settings (the software lock settings are kept)
cli-target-next = The next target in the rear panel's order (PC1, PC3, PC4, PC2, the PCs the board has), then each { -wireless(case: "lower") } host that is connected
cli-target-toggle = The host that had the input before the active one
cli-target-prev = The previous target, in the same order as next
cli-reboot-at32-retry = Give the AT32F405s up to 5 more programming attempts, then restart

## odkvmctl: output

cli-port-auto = auto: { $why }
cli-port-set-to = set to { $mode }: { $why }
cli-status-head = { -product } ({ $device }): firmware { $firmware }, AT32 { $at1 } / { $at2 }, hardware { $hardware }, serial { $serial }
cli-module-firmware = { -wireless } module: firmware { $version }
cli-module-state = { -wireless } module: { $state }
cli-module-port = { -wireless } module: an ESP32 board on the { $port }
cli-module-update-hint = the { -wireless(case: "lower") } module needs an update: { $command }
cli-waiting-for-kvm = Waiting for the KVM to restart…
cli-kvm-not-back = the KVM didn't come back with the new firmware within 90 s
cli-active-host = Active: { -wireless(case: "lower") } host { $slot } "{ $host }" (home PC { $pc })
cli-active = Active: { $target }
cli-this-computer = this computer is { $pc }
cli-profile-line = Profile: { $n } ({ $name })
cli-host-slot = Host { $slot }
cli-pairing-open = { -wireless } pairing is open ({ $seconds } s left)
cli-passkey-waits = a pairing host waits for its passkey: type it on the KVM's keyboard, then Enter
cli-supply-sags = 5 V sags
cli-supply-low = 5 V too low
cli-power = Power: { $power }
cli-selftest = Self-test: { $result }
cli-try-again = try again: { $command }, or hold the KVM's key while powering it up
cli-ports = Ports:
cli-switching-disabled = switching from software is disabled
cli-config-disabled = configuration from software is disabled
cli-locked = Locked at the device: { $what }
cli-host-ready = connected, { $ms } ms
cli-profiles-in-use = { $count } of { $max } in use: odkvmctl config set profiles <1-{ $max }>
cli-no-profile = no profile '{ $which }': a number from 0 to { $last } or a name
cli-learn-sim = the simulated KVM's keyboard can't be pressed from here: try Learn in `opendyn-kvm --sim`
cli-learn-press = Press the new hotkey on the KVM's keyboard within { $seconds } s. The keys reach neither PC meanwhile.
cli-nothing-changed-why = { $why }: nothing changed
cli-use-it-for = Use it for { $name }? [y/N]
cli-turn-it-off = Turn it off? [y/N]
## Words besides y and yes that answer a [y/N] question with yes, separated by commas.
cli-yes-words = y, yes
cli-readings = { $count } readings: { $verdict }
cli-ev-back-on-pc = input back on a PC
cli-ev-host-active = switched to { -wireless(case: "lower") } host { $slot }
cli-ev-pairing-changed = { -wireless } pairing changed
cli-ev-host-changed = { -wireless } host { $slot } changed
cli-ev-devices-changed = { -wireless } devices: looking or pairing changed
cli-ev-device-changed = { -wireless } device { $slot } changed
cli-pinned = pinned
cli-device-slot = Device { $slot }
cli-device-ready = connected
cli-battery = battery { $percent } %
cli-scan-open = Looking for devices: { $seconds } s left, { $found } found
cli-scan-usage = '{ $value }': use `device scan` or `device scan stop`
cli-scan-started = Looking for { -wireless(case: "lower") } devices for { $seconds } s: put the device in pairing mode near the KVM. Ctrl-C leaves the KVM looking.
cli-scan-ended = Stopped looking. Pair one with `odkvmctl device pair <number>`.
cli-device-not-found = no device '{ $which }' found: `odkvmctl device scan` lists them
device-passkey = Type { $passkey } on the keyboard, then press Enter.
cli-no-monitors = no monitors found
cli-board-degraded = The board couldn't be identified for sure: PC3 and PC4 are off. See the diagnostics.
cli-no-boxes = no switch boxes found
cli-no-box = no box '{ $which }': see odkvmctl box list
cli-box-no-input = the box has no such input
cli-box-not-saved = couldn't save the box's settings
cli-box-slots-full = the KVM holds settings for eight boxes already: reset one with config set boxN free
cli-power-prefer-no = this board has one power input per PC port only from 0.21.0 on
cli-power-prefers = Preferred power source: { $which }
power-prefer-auto = automatic
box-no-video = no video switch
box-monitor-on = monitor on
box-monitor-off = no monitor
box-video = input { $input } · { $monitor } · { $inputs }
box-at-rear = on { $pc }'s port
box-at-front = on the { $port }
box-at-usb = on this computer's USB, hop { $hop }
box-place = { $at }, hop { $hop }
cli-inputs = inputs: { $inputs }
cli-input-number = input '{ $value }': a number such as 0x11 or 17
cli-no-interface = no { -product } control interface found
cli-connecting = connecting to the KVM
cli-watching = watching { $device } (Ctrl+C to stop)
cli-no-module = this KVM has no { -wireless(case: "lower") } module
cli-update-no-module = No { -wireless(case: "lower") } module: nothing more to update.
cli-module-current = The { -wireless(case: "lower") } module runs this firmware already.
cli-module-up = { -wireless } module up: firmware { $version }
cli-module-not-up = the { -wireless(case: "lower") } module didn't come up ({ $state })
cli-no-host-in-slot = no host is paired in that slot
cli-no-module-boards = this KVM has no { -wireless(case: "lower") } module (boards from 0.16.0 can carry one)
cli-pair-usage = '{ $value }': use `wireless pair` or `wireless pair stop`
cli-pairing-opened = Pairing is open for { $seconds } s: pair "{ -product }" on the PC, tablet or phone.
cli-pairing-digits = If it shows six digits, type them on the KVM's keyboard and press Enter.
cli-six-digits = the six digits the host shows
cli-no-passkey-wanted = no host waits for a passkey
cli-slot-or-all = slot 1-4 or all
cli-slot = slot 1-4
cli-no-profiles = this firmware has no profiles
cli-profile-not-in-use = profile { $n } is not in use: odkvmctl config set profiles { $count }
cli-missing-value = profile { $setting }: missing the value
cli-nothing-changed = Nothing changed.
cli-unknown-setting = unknown setting '{ $name }'
cli-press-key-within = Press the key on the KVM within { $seconds } s to confirm…
cli-saved = saved
cli-factory-restored = factory settings restored
cli-reading = reading { $file }
cli-firmware-for = firmware { $version } for hardware { $major }.x
cli-update-file = The firmware: a release's folder, kvm-rp2354.bin or a .uf2 (default: the firmware shipped with this program)
cli-update-module = Only the { -wireless(case: "lower") } module's firmware (the KVM release's kvm-module-*.bin), whatever it runs now
cli-boot-no-drive = drive not mounted
cli-no-firmware = no firmware named, and none shipped with this program
cli-no-kvm-anywhere = no { -product } on a PC port, and none in its bootloader on the PWR/SERVICE port
cli-boot-several = several boards in their bootloader: connect one at a time
cli-boot-unknown = Without it, odkvmctl can't tell a KVM from a new board. Copy kvm-rp2354.uf2 (a KVM with firmware) or kvm-first.uf2 (a new board) onto its RP2350 drive by hand.

## Screen hop (the feature's name is the -hop term)

page-screens = { -hop }
switch-source-edge = the pointer crossed a screen edge
switch-source-box = the button on a switch box
hop-line = { -hop }: { $state }
hop-state-off = off in this profile
hop-state-active = on
hop-state-no-absolute = needs the absolute pointer
hop-state-not-normalized = needs the Mouse port in Normalized mode
hop-state-no-screens = the active computer has no screen in this profile's arrangement
hop-state-boot-protocol = off while the PC is in its firmware setup
accel-flat = Flat (speed only)
accel-precision = Precision curve, as on Windows
accel-adaptive = Adaptive, as on Linux
mapping-desktop = Across all its screens (Linux)
mapping-main-screen = On its main screen only (Windows)
mapping-cursor-screen = On the display its cursor is on (macOS)
units-physical = physical pixels (Windows, X11)
units-logical = logical pixels (Wayland, macOS)
bt-pointer-absolute = Absolute (exact)
bt-pointer-relative = Relative (for systems without an absolute pointer)
parse-screen = '{ $value }': write a screen as pc1 2560x1440 150% at 1920,0 desk 0,0 (pc1, pc2, or host1–host4 for a { -wireless(case: "lower") } host; scaling and positions may be left out; add no-hop to keep the pointer off it, fixed to keep its place on its computer), or off
parse-range = '{ $value }': a number from { $min } to { $max }
screens-none-found = no screens found
screens-xrandr-missing = can't run xrandr to list the screens ({ $error })
screens-xrandr-failed = xrandr couldn't list the screens: { $error }
screens-macos-failed = macOS couldn't list the displays
screens-unsupported-os = finding the screens is only supported on Windows, macOS and Linux
profile-hop = Hop
profile-hop-hover = { -hop } in this profile (its own page)
hop-what = The KVM moves the pointer itself, across the screens arranged below. Push it across an edge onto another computer's screen (the other PC's, or a { -wireless(case: "lower") } host's) and the KVM switches to it, keyboard and all.
hop-turn-on-absolute = Turn on the absolute pointer
hop-mouse-normalized = Run the Mouse port Normalized in this profile
hop-in-profiles = Arrangement in each profile
hop-profile-active = { $name } (active)
hop-absolute-pointer = Absolute pointer on the KVM's mouse
hop-absolute-pointer-note = { -hop } needs it. Turning it on or off makes both PCs reconnect the KVM's devices once.
hop-arrangement = Arrangement
hop-arrangement-note = Drag the screens to where they stand. The pointer passes where two screens meet and jumps a gap between them; an edge with nothing beside it holds the pointer.
hop-overlap = Some screens overlap: the pointer can't cross between them. A monitor cabled to both PCs: turn it off for { -hop(case: "lower") } on the PC that doesn't show it, and lay it on the other PC's screen.
hop-add-screen = Add a { $pc } screen
hop-detect = Detect { $pc }'s screens
hop-detect-hover = This computer's screens, with their resolution, scaling and place in its display settings
hop-remove-screen = Remove
hop-draft = Not applied yet: the KVM keeps the arrangement it has until you apply.
hop-applying = Applied: waiting for the KVM to confirm. If it refuses, the changes stay here to try again.
hop-apply = Apply
hop-discard = Discard changes
hop-mapping-of = { $pc } maps the pointer
hop-units-of = { $pc }'s display settings count
hop-arrangement-none = none (off)
hop-arrangement-in-use = { $name } (in use)
hop-arrangement-name = Name
hop-bt-pointer-of = { $host }'s pointer
hop-bt-pointer-note = A { -wireless(case: "lower") } host gets an absolute pointer like the PCs: its cursor goes exactly where the KVM's pointer is. A system that takes no absolute pointer (some tablets and phones) needs "Relative": the KVM pushes its cursor into the top-left corner when the pointer comes onto it, and moves it from there. The host speeds that motion up, so its cursor drifts from the KVM's pointer until it is pushed against an edge.
hop-mapping-note = Windows puts an absolute pointer on its main screen only. The KVM reaches its other screens by moving the cursor there as a mouse does, and Windows accelerates that: turn off "Enhance pointer precision" on such a PC for exact edges, or keep { -product } running on it, which then puts the cursor there itself.
hop-macos-note = A Mac: on the display its cursor is on, in logical pixels (macOS counts points: a Retina screen at 200 % is half its resolution wide). Detecting its screens on the Mac itself sets both. macOS puts an absolute pointer on whichever display its cursor is on, so the KVM takes the cursor onto another display itself, with a short push across the edge between them. A trackpad or mouse on the Mac that moves the cursor to another display misleads it until the next crossing; with { -product } running on the Mac it knows, and with its cursor placement on the cursor goes exactly where the pointer is.
hop-mapping-windows = This computer runs Windows, which puts the absolute pointer on its main screen only: with any other choice, the pointer lands in the wrong place and the other screens can't be reached. Choose "On its main screen only (Windows)".
hop-mapping-macos = This computer runs macOS, which counts its screens in logical pixels (points) and puts an absolute pointer on the display its cursor is on: choose "On the display its cursor is on (macOS)" and "logical pixels (Wayland, macOS)", as detecting its screens does.
hop-place-cursor-windows = Place the cursor from this app on this computer's other screens
hop-place-cursor-macos = Place the cursor from this app on all of this computer's screens
hop-place-cursor-hover = Optional: the cursor goes exactly where the KVM's pointer is, whatever the system's acceleration does with motion. Without this app, or with this off, the KVM uses its absolute pointer and, where that doesn't reach, relative motion.
hop-place-placing = Placing the cursor.
hop-place-no-kvm = Not placing: no KVM answers.
hop-place-mismatch = Not placing: the KVM's firmware is another version than this program.
hop-place-not-allowed = Not placing yet: macOS lets this app move the cursor once it is allowed in System Settings, Privacy & Security, Accessibility.
hop-place-allow = Allow…
hop-place-other-desktop = Not placing now: the sign-in screen, the lock screen or an administrator prompt has the input. The KVM moves the pointer its own way meanwhile.
hop-place-refused = Not placing now: Windows refused (an administrator's window in front?). The KVM moves the pointer its own way meanwhile and asks again shortly.
hop-no-screens = No screens yet: add one for each computer.
hop-main-screen = main
hop-screen-hover = Click to edit (click again for a screen underneath), drag to move
hop-screen-pc = Computer
hop-screen-resolution = Resolution
hop-screen-scale = Scaling
hop-screen-desk = Position on its computer
hop-screen-at = Position here
hop-screen-used = { -hop } goes onto it
hop-screen-used-note = Off for a monitor cabled to both PCs that shows the other one: lay it on that PC's screen. Its PC still counts it, so the pointer lands in the right place on its other screens.
hop-screen-off-short = off for { -hop(case: "lower") }
hop-screen-desk-note = Where the screen is in its computer's display settings, in that computer's pixels (logical ones on a Wayland desktop). On Windows the main screen is at 0, 0.
hop-detected = { $count ->
    [one] { $pc } has 1 screen now, as this computer has it.
   *[other] { $pc } has { $count } screens now, as this computer has them.
} { $pc } maps the pointer: { $mapping }.
hop-pointer = Pointer
hop-accel = Acceleration
hop-speed = Speed
hop-resistance = Edge resistance
hop-corner = Corners
hop-pointer-note = The computers don't accelerate an absolute pointer, so the KVM does. Edge resistance is how far the pointer must be pushed against an edge before it goes over to another computer; corners is how far from each end of that edge it never goes over, so the corners stay easy to hit. A drag never goes over.
cli-screens = Screen hop: the arrangements of the computers' screens and how the pointer moves
cli-screens-list = Show the arrangements and the pointer settings
cli-screens-detect = Put this computer's screens into the arrangement
cli-screens-which-pc = the KVM doesn't say which PC this computer is (the simulator or the service port): set the screens with odkvmctl config set arrangement0-screen0 … instead
cli-hop-mapping = { $pc } maps the pointer: { $mapping }
cli-hop-units = { $pc }'s display settings count { $units }
cli-hop-pointer = Pointer: { $accel }, speed { $speed }, edge resistance { $resistance } px, corners { $corner } px
cli-screens-arrangement = The arrangement, by number (0–3) or name; the default is the active profile's
cli-no-arrangement = no arrangement '{ $which }': a number from 0 to 3 or a name
cli-arrangement-unused = in no profile
cli-arrangement-used = in { $profiles }
cli-hop-bt-pointer = { $host }'s pointer: { $pointer }
cli-profile-no-hop = no { -hop(case: "lower") }
cli-profile-hop = { -hop(case: "lower") }: { $name }
hop-out-of-date = This computer's display settings differ from the KVM's copy of its screens, so the pointer lands in the wrong place here: detect its screens again.
cli-hop-out-of-date = { hop-out-of-date } (odkvmctl screens detect)

## Erasing every wireless pairing
bt-erase-title = Erase all pairings
bt-erase-note = Forgets every host and device the wireless module has paired and every key it holds, and restarts it: for when pairing keeps failing, or a host pairs and drops at once. Remove the KVM on the hosts and devices too, then pair them again.
bt-erase-button = Erase all pairings…
bt-erase-really = Every host and device will have to be paired again.
bt-erase-confirm = Erase them
cli-wireless-erase = Forget every host and device the wireless module has paired and every key it holds, and restart it (for pairings that keep failing)
cli-wireless-erased = The module forgets every pairing and restarts. Remove the KVM on the hosts and devices too, then pair them again.
cli-hosts-allow = Let a { -wireless(case: "lower") } host control the KVM through the module, confirmed with the KVM's key: from a PC, name the host's slot; on the host itself, give none
cli-hosts-allow-slot = the host's slot (1–4); none: this computer, which reaches the KVM over the { -wireless(case: "lower") } link
cli-hosts-disallow = The { -wireless(case: "lower") } host in this slot may no longer control the KVM
cli-allow-needs-slot = this computer reaches the KVM over USB: name the { -wireless(case: "lower") } host's slot (1–4)
cli-allowed-here = This computer may control the KVM over the { -wireless(case: "lower") } link now.
cli-host-allowed = { -wireless } host { $slot } may control the KVM now.
host-may-control = may control the KVM
host-controls-now = its software is connected
cli-this-computer-host = this computer
cli-list-wireless = { -wireless }
module-adopt-note = This ESP32 board runs other firmware, so the KVM leaves it alone. It can become the { -wireless(case: "lower") } module instead.
module-adopt = Make it the { -wireless(case: "lower") } module…
module-adopt-really = Its firmware will be replaced by the { -wireless(case: "lower") } module's.
module-adopt-confirm = Replace its firmware
cli-wireless-adopt = Make the ESP32 board on a front port the { -wireless(case: "lower") } module, replacing its firmware (a board the KVM left alone because it runs other firmware)
cli-wireless-adopt-port = The front port the board is on: keyboard, mouse or other
cli-wireless-adopt-firmware = The release folder to take the module's firmware from (default: the one that came with odkvmctl)
cli-adopting = The board on the { $port } port becomes the { -wireless(case: "lower") } module: waiting for it in its ROM…
cli-adopt-busy = this KVM has a { -wireless(case: "lower") } module already
cli-adopt-empty = nothing on the { $port } port
cli-adopt-not-taken = the board on the { $port } port didn't become the { -wireless(case: "lower") } module ({ $state })

## Backups of the KVM's settings (software.md §9)
cli-backup = Back up the KVM's settings: kvm-settings.json next to the app's settings, and a dated copy in its backups folder
cli-backup-folder = Write only the dated copy, into this folder
cli-backup-sim = The simulated KVM: { $settings } settings, { $devices } devices with calibrations. Nothing is written; --folder writes it there.
cli-restore = Restore the KVM's settings from a backup
cli-restore-file = The backup file; without one, pick one from the backups folder
cli-restore-unreadable = { $file } is not a backup of the KVM's settings, or it is damaged
cli-restore-confirm = Restore it on this KVM? [y/N]
cli-restore-cancelled = Cancelled.
cli-restore-none = No backups yet: odkvmctl backup makes one.
cli-restore-pick = Backups, newest first:
cli-restore-choose = Which one?
cli-update-backup = The settings before the update: { $file }
cli-update-no-backup = No copy of the settings before the update: { $reason }
backup-title = Backups of the KVM's settings
backup-note = A copy of everything the KVM keeps: profiles, hotkeys, keymaps and macros, screen hop, the devices' calibrations. It brings it all back after a reset, or onto another board. Bluetooth pairings are not in it.
backup-now = Back up now
backup-to-folder = Save a copy elsewhere…
backup-sim-not-written = The simulated KVM: nothing written. Back up to a folder to keep its settings.
backup-written = Saved as { $files }
backup-not-written = The backup couldn't be written: { $reason }
backup-restore = Restore a backup
backup-none = No backups yet: “Back up now” makes the first one.
backup-open = Restore from a file…
backup-unreadable = This file is not a backup of the KVM's settings, or it is damaged.
backup-format = This backup is in format { $format }, which this version can't read. Nothing was restored.
backup-no-kvm = This backup doesn't say which KVM it was made from. Nothing was restored.
backup-made = Made { $date }, firmware { $fw } on hardware { $board }
backup-made-why = { $reason }, on the computer { $computer }
backup-reason-manual = On request
backup-reason-before-restore = Before a restore
backup-reason-before-flash = Before a firmware update
backup-other-kvm = It comes from another KVM (serial number { $serial }): fine after a board change, but confirm first.
backup-confirm = Restore it onto this KVM anyway
backup-nothing = Restoring it would change nothing.
backup-diff = { $count ->
    [one] Restoring it changes one thing:
   *[other] Restoring it changes { $count } things:
}
backup-diff-line = { $what }: { $backup } (now { $now })
backup-diff-short = { $what }: { $backup }
backup-diff-absent = none
backup-diff-screens = “{ $name }”, { $count ->
    [one] one screen
   *[other] { $count } screens
}
backup-diff-keys = { $count ->
    [one] one key differs
   *[other] { $count } keys differ
}
backup-diff-rules = { $count ->
    [one] one axis rule
   *[other] { $count } axis rules
}
backup-diff-bytes = { $count } bytes
backup-diff-entries = { $count } in use
backup-diff-device = { $axes } calibrated axes, { $overrides } field overrides
backup-diff-other-device = another device, or none
backup-locked = Configuration from software is off: turn it back on above to restore.
backup-restore-it = Restore
backup-choose = Restore a backup…
backup-close = Close
backup-pick = Pick a backup on the left to see what restoring it would change.
backup-pick-web = Open a backup file to see what restoring it would change.
backup-auto = A backup is also made on its own before every firmware update and every restore.
backup-auto-web = A backup is a file in the browser's downloads. Before every restore, the settings as they were go there too.
backup-done = Backed up.
backup-col-made = Made
backup-col-why = Why
backup-col-firmware = Firmware
backup-age-now = just now
backup-age-minutes = { $count ->
    [one] a minute ago
   *[other] { $count } minutes ago
}
backup-age-hours = { $count ->
    [one] an hour ago
   *[other] { $count } hours ago
}
backup-age-days = { $count ->
    [one] a day ago
   *[other] { $count } days ago
}
backup-age-unknown = date unknown
backup-other-kvm-short = another KVM
backup-unreadable-short = can't be read
backup-picked = { $why }, { $when }
backup-picked-made = Made { $date } on { $computer }, with firmware { $fw } on hardware { $board }.
backup-restore-first = The current settings are backed up first, so this can be undone.
backup-undo = To undo it, restore the newest “{ $why }” backup in the list.
backup-undo-web = The settings as they were are in the downloads as { $file }: restore that file to undo it.
backup-restoring = Restoring…
backup-waiting = The KVM waits for its key: tap it to confirm.
backup-restored = Restored: { $count } changed, { $skipped } left out.
backup-before = The settings before the restore: { $file }
backup-skipped = { $what }: { $why }
backup-restore-failed = The restore failed: { $reason }
backup-skip-refused = the KVM refused it: { $error }
backup-skip-unknown-setting = a setting this version doesn't know
backup-skip-not-in-backup = not in the backup
backup-skip-damaged = damaged in the backup
backup-skip-device-absent = the device isn't connected
backup-skip-other-device = another device is connected there now
