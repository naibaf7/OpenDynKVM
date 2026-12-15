# OpenDynKVM: odkvmctl und opendyn-kvm, Deutsch. Fehlt hier eine Meldung, erscheint die englische.

## Marken und Namen. Produkt- und Funktionsnamen sind Terme: hier ändern, und alle Meldungen folgen.
## -wireless ist die Bluetooth-Funktion. Solange das Produkt nicht bei der Bluetooth SIG gelistet ist, heißt sie
## "Funk"; danach beide Formen auf "Bluetooth" setzen. [prefix] steht vor einem Bindestrich ("Funk-Modul").

-product = OpenDynKVM
-wireless = { $case ->
   *[title] Funk
    [prefix] Funk
}
## Wo ein Telefon oder PC eine Tastatur koppelt: das Menü des Geräts, es behält seinen eigenen Namen.
-host-pairing-settings = Bluetooth-Einstellungen
-hop = Bildschirmsprung

product-name = { -product }

## Häufige Wörter

yes = ja
no = nein
on = ein
off = aus

## Fehler, die der KVM meldet

err-unknown = unbekannte Anfrage
err-malformed = fehlerhafte Anfrage
err-locked = am KVM ausgeschaltet (wieder einschalten mit `odkvmctl config set software-config on` und einem Druck auf die Taste am KVM, oder die Taste beim Einschalten des KVM gedrückt halten)
err-busy = beschäftigt, bitte erneut versuchen
err-unsupported = von dieser Firmware nicht unterstützt
err-invalid-value = ungültiger Wert
err-needs-key-press = zum Bestätigen die Taste am KVM drücken
err-no-device = kein Gerät an diesem Anschluss
err-not-active = das kann nur der aktive PC: zuerst den KVM auf diesen PC schalten
err-not-allowed = dieser Computer darf den KVM über die { -wireless(case: "prefix") }verbindung noch nicht steuern: mit `odkvmctl wireless allow` (oder im Fenster) fragen, dann die Taste am KVM drücken

## Ein Tastenkürzel lernen

learn-learned = gelernt
learn-timed-out = keine Tasten für ein Kürzel rechtzeitig gedrückt
learn-cancelled = abgebrochen (der KVM hat den PC gewechselt, oder das Lernen wurde abgebrochen)
hotkey-warn-twin = Das ist auch das Kürzel „{ $name }“: ein Druck würde beides auslösen.
hotkey-warn-alone = { $key } allein würde umschalten, und die PCs bekämen die Taste nicht mehr.

## Steuerung durch Software ausschalten

lock-warn-switching = Keiner der PCs kann den KVM dann per Software umschalten: weder mit odkvmctl noch mit der App oder ihrem Tray-Symbol. Die Taste am KVM und die Tastenkürzel funktionieren weiter.
lock-warn-config = Keiner der PCs kann dann per Software Einstellungen ändern: keine Anschlussmodi, Profile, Tastenkürzel, Firmware-Updates oder Neustarts, und Vial wird schreibgeschützt. Der Status bleibt sichtbar.
lock-warn-back-on = Wieder einschalten geht nur mit der Taste am KVM: ein Druck innerhalb von { $seconds } s nach der Anfrage, oder die Taste beim Einschalten des KVM gedrückt halten.

## Verbindung zu einem PC

link-unpowered = aus
link-detached = nicht verbunden
link-enumerating = verbindet
link-connected = verbunden
link-suspended = im Ruhezustand
link-down = Verbindung unterbrochen

## Anschlüsse vorne

port-state-empty = leer
port-state-probing = erkennt
port-state-hosted = aktiv
port-state-passthrough = Durchreichen
port-state-unpowered = ohne Strom
port-state-fault = Fehler
port-state-unsupported = nicht unterstützt
port-state-module = { -wireless(case: "prefix") }-Modul
port-state-link-box = Umschaltbox

mode-auto = Automatisch
mode-normalized = Normalisiert
mode-mirrored = Gespiegelt
mode-mirrored-identity = Gespiegelt + Identität
mode-passthrough = Durchreichen

reason-not-auto = von dir eingestellt
reason-fits-normalized = alle Eingaben passen in die normalisierten Schnittstellen
reason-extra-inputs = hat Eingaben, die die normalisierten Schnittstellen nicht tragen
reason-aux-port-hid = HID-Gerät an einem Aux-Anschluss
reason-non-hid = hat Schnittstellen, die kein HID sind
reason-xinput = XInput-Gamepad
reason-endpoint-budget = nicht mehr genug Endpunkte, um es zu spiegeln
reason-identity-taken = ein anderer Anschluss nutzt die Identität schon
reason-needs-passthrough = bräuchte Durchreichen, das der Anschluss „Aux 1“ nicht kann

speed-low = Low-Speed
speed-full = Full-Speed
speed-high = High-Speed

class-keyboard = Tastatur
class-mouse = Maus
class-consumer = Medientasten
class-gamepad = Gamepad
class-xinput = XInput
class-vendor-hid = Herstellereingaben
class-vendor-channel = Herstellerbefehle
class-other-hid = anderes HID
class-audio = Audio
class-video = Video
class-storage = Speicher
class-hub = Hub

## Die Taste am KVM

key-action-none = Nichts
key-action-toggle-pc = Zurück zum vorherigen PC
key-action-next-profile = Nächstes Profil
key-action-aux2-port = Modus des Anschlusses „Aux 2“ durchschalten
key-action-next-target = Nächster PC (dann { -wireless(case: "prefix") }-Hosts)

## Stromversorgung

adv-none = keine
adv-default = USB-Standard
adv-1a5 = 1,5 A
adv-3a = 3 A
power-source-pwr = PWR-Anschluss
power-source-pc = PC-USB
power-source-pc-n = USB von PC{ $pc }
power-source-unknown = noch nicht bekannt

## Firmware-Update

fw-state-idle = bereit
fw-state-receiving = lädt hoch
fw-state-awaiting-key = zum Installieren die Taste am KVM drücken
fw-state-writing = installiert
fw-state-done = fertig
fw-state-failed = fehlgeschlagen

## Das Funkmodul

bt-module-up = läuft
bt-module-starting = startet
bt-module-programming = wird aktualisiert
bt-module-needs-update = braucht ein Update: { -wireless(case: "prefix") } bis dahin aus
bt-module-absent = nicht bestückt

## Selbsttest

selftest-hub0 = Hub-0 (Anschlüsse vorne) nicht gefunden
selftest-link1 = keine Verbindung zum PC1-Chip
selftest-link2 = keine Verbindung zum PC2-Chip
selftest-hub1 = PC1-Hub funktioniert nicht
selftest-hub2 = PC2-Hub funktioniert nicht
selftest-port-kb = Stromschalter des Tastaturanschlusses
selftest-port-ms = Stromschalter des Mausanschlusses
selftest-port-a1 = Stromschalter des Anschlusses „Aux 1“
selftest-port-a2 = Stromschalter des Anschlusses „Aux 2“
selftest-power = Messwerte am PWR-Anschluss unplausibel
selftest-at32-fw1 = Programmieren des PC1-Chips fehlgeschlagen (nächster Versuch beim nächsten Einschalten)
selftest-at32-fw2 = Programmieren des PC2-Chips fehlgeschlagen (nächster Versuch beim nächsten Einschalten)
selftest-at32-gave-up1 = Programmieren des PC1-Chips nach 5 Versuchen aufgegeben
selftest-at32-gave-up2 = Programmieren des PC2-Chips nach 5 Versuchen aufgegeben
selftest-at32-xtal1 = der Quarz des PC1-Chips schwingt nicht (kein USB zu PC1)
selftest-at32-xtal2 = der Quarz des PC2-Chips schwingt nicht (kein USB zu PC2)
selftest-bt-fw = das { -wireless(case: "prefix") }-Modul läuft nicht mit der Version dieser Firmware: es braucht ein Update
selftest-middle3 = der Port-Controller von PC3 (TUSB320) antwortet nicht
selftest-middle4 = der Port-Controller von PC4 (TUSB320) antwortet nicht
selftest-board = die Platine ließ sich nicht sicher erkennen: PC3 und PC4 sind aus, der Rest läuft wie auf einer 0.21.0-Platine
selftest-running = läuft
selftest-passed = bestanden
selftest-running-so-far = läuft, bisher: { $failed }
selftest-failed = FEHLGESCHLAGEN: { $failed }

## Warum der KVM umgeschaltet hat

switch-source-key = Taste am KVM
switch-source-hotkey = Tastenkürzel
switch-source-software = Software
switch-source-boot = Start
switch-source-power = der aktive PC wurde ausgeschaltet

## Diagnose

diag-group-system = System
diag-group-clocks = Takte
diag-group-usb = USB
diag-group-power = Stromversorgung
diag-group-pc-chips = PC-seitige Chips
diag-group-wireless = { -wireless }
diag-group-other = Weitere

diag-uptime = Laufzeit
diag-reset-cause = Letzter Neustart
diag-rp-temp = Temperatur RP2354B
diag-selftest = Selbsttest
diag-dropped = Verworfene Engine-Ausgaben
diag-fw-updates = Firmware-Updates über USB
diag-board = Platine
diag-pc-port = Anschluss von { $pc }
board-two-pcs = zwei PCs hinten (0.12.0)
board-four-pcs = vier PCs hinten (0.21.0)
board-unidentified = 0.21.0, nicht sicher erkannt: PC3 und PC4 aus
diag-xosc = Quarz (XOSC)
diag-pll-sys = System-PLL
diag-pll-usb = USB-PLL
diag-rosc = Ringoszillator
diag-at-clock = Takt AT32F405 #{ $n }
diag-hub0-speed = Hub-0-Verbindung
diag-hub0-up = Hub-0 erkannt
diag-phy-swap = D+/D−-Tausch (Errata E1)
diag-kb-speed = Gerät am Tastaturanschluss
diag-ms-speed = Gerät am Mausanschluss
diag-a1-speed = Gerät am Anschluss „Aux 1“
diag-a2-speed = Gerät am Anschluss „Aux 2“
diag-pc-speed = USB-Geschwindigkeit { $pc }
diag-pc-link = Verbindung { $pc }
diag-pc-resets = Bus-Resets { $pc }
diag-link-errors = SPI-Fehler AT32F405 #{ $n }
diag-hub0-errors = Nicht behandelte Hub-0-Änderungen
diag-enum-fails = Fehlgeschlagene Enumerationen an den vorderen Anschlüssen
diag-vbus = VBUS { $port }
diag-cc = CC { $port }
diag-at-3v3 = 3,3 V am AT32F405 #{ $n }
diag-budget = Strombudget vorne
diag-supply = Niedrigste 5 V in der letzten Minute
diag-supply-dips = 5-V-Einbrüche unter 4,4 V
diag-dropouts = 5-V-Aussetzer von { $pc }
diag-kb-faults = Fehler Tastaturanschluss
diag-ms-faults = Fehler Mausanschluss
diag-a1-faults = Fehler Anschluss „Aux 1“
diag-a2-faults = Fehler Anschluss „Aux 2“
diag-at-temp = Temperatur AT32F405 #{ $n }
diag-at-fw = Firmware AT32F405 #{ $n }
diag-bt-module = ESP32-Modul
diag-bt-fw = ESP32-Firmware
diag-bt-link-errors = ESP32-UART-Fehler
diag-bt-hosts = Verbundene { -wireless(case: "prefix") }-Hosts
diag-bt-settings-held = { -wireless(case: "prefix") }-Hosts mit Einstellungen nur im RAM
diag-unknown = Eintrag { $id }

reset-software = Neustart per Software
reset-power-on = Einschalten
reset-brown-out = Unterspannung (die Versorgung ist eingebrochen)
reset-glitch = Störung der Versorgung
reset-run-pin = RUN-Pin
reset-watchdog = Watchdog (auch nach einem Update)
reset-debugger = Debugger
reset-other = Ursache { $cause }
hz-stopped = 0 Hz (steht)
clock-crystal = 12-MHz-Quarz
clock-internal = interner Oszillator: kein USB
swap-found = { $state }, zur Laufzeit erkannt
fw-updates-on = ein, Firmware in Partition { $partition }
fw-updates-no-table = aus: keine Partitionstabelle (mit einem Debugger geflasht)
fw-updates-read-failed = aus: das Boot-ROM lieferte die Partitionstabelle nicht ({ $detail })
fw-updates-other-table = aus: eine andere Partitionstabelle ({ $detail })
fw-updates-other-layout = aus: die Partitionen weichen von denen dieser Firmware ab ({ $detail })
fw-updates-unknown-partition = aus: unbekannt, welche Partition läuft ({ $detail })
state-other = Zustand { $state }

diag-help-reset-cause = Orange nach Unterspannung oder einer Störung der Versorgung: die 5 V sind eingebrochen. Gewollte Neustarts haben keine Farbe.
diag-help-rp-temp = Orange ab 70 °C, rot ab 85 °C.
diag-help-selftest = Rot, wenn ein Teil des KVM nicht funktioniert; orange für den Stromschalter eines Anschlusses vorne.
diag-help-dropped = Arbeit, für die die Firmware keinen Platz hatte. Orange, wenn nicht 0.
diag-help-fw-updates = Ob der KVM Firmware-Updates über einen PC-Anschluss annimmt. Orange, wenn nicht: Der Code in Klammern sagt, was seine Prüfung gelesen hat, nützlich für eine Fehlermeldung. Keine Farbe bei einer Platine, die mit einem Debugger geflasht wurde.
diag-help-board = Was die Firmware beim Start fand: eine Platine mit zwei PCs hinten oder mit vier. Rot, wenn die Platine den Vier-PC-Strap hat, aber keiner der Port-Controller der mittleren Anschlüsse antwortete: der KVM betreibt dann nur PC1 und PC2, statt zu raten (ein Erratum zum Melden, mit dem Code des Selbsttests).
diag-help-pc-port = Was der Controller am rückseitigen Anschluss von PC3 oder PC4 fand: einen PC, ein Ladegerät (das den KVM versorgen kann), eine Umschaltbox oder ein USB-Gerät, das der KVM in Ruhe lässt. Rot, wenn sein Controller beim Start nicht antwortete: der Anschluss bleibt aus.
diag-help-xosc = Der 12-MHz-Quarz; rot, wenn er nicht schwingt.
diag-help-clk-sys = Gegen den Quarz gemessen. Rot bei 1 % Abweichung, oder wenn nicht 10 % über clk_usb (RP2350-E12).
diag-help-clk-usb = Gegen den Quarz gemessen. Rot bei mehr als 0,25 % Abweichung von 48 MHz (USB Full-Speed).
diag-help-clk-adc = Rot bei mehr als 1 % Abweichung von 48 MHz.
diag-help-at-clock = Rot, wenn der Chip ohne seinen Quarz läuft: dann hat er kein USB zu seinem PC.
diag-help-hub0-speed = Der Hub der Anschlüsse vorne. Rot bei Low-Speed: D+ und D− sind für die Einstellung der PHY vertauscht (Errata E1).
diag-help-phy-swap = Ob das USB des RP2354B D+ und D− tauscht (Errata E1): an bei den Platinen 0.8 bis 0.12.
diag-help-pc-speed = Orange bei Full-Speed: 125-µs-Polling braucht High-Speed. Ein anderes Kabel oder einen anderen Anschluss versuchen.
diag-help-pc-link = Rot, wenn der PC-seitige Chip nicht antwortet; orange, solange der PC ihn nicht eingerichtet hat.
diag-help-link-errors = Fehlgeschlagene Austausche mit dem PC-seitigen Chip seit dem Start, sobald er zum ersten Mal geantwortet hat.
diag-help-hub0-errors = Portänderungen, die Hub-0 meldet und der USB-Host des KVM nicht behandelt; sie werden gelöscht, damit sie die anderen Ports nicht verdecken. Höchstens ein paar; mehr ist eine Fehlermeldung wert.
diag-help-enum-fails = Geräte an den vorderen Anschlüssen, die der KVM nicht lesen konnte, jedes einige Male neu versucht, indem der Anschluss aus- und eingeschaltet wird. Ein Gerät, das beim Lesen abgezogen wird, zählt auch.
diag-help-vbus = Gut 4,75–5,50 V; orange 4,40–4,75 V (zu niedrig) oder bis 5,70 V; darüber rot. Keine Farbe unter 0,8 V: nichts speist ihn.
diag-help-cc = Rot über 2,3 V (5 V auf CC: Kabel oder Kontakt). Orange unter 0,2 V bei anliegenden 5 V: ein Kabel ohne Rp.
diag-help-3v3 = Gut 3,135–3,465 V (±5 %), gegen eine Referenz mit ±3,3 %; orange bis 3,0 / 3,6 V.
diag-help-budget = Was die Quelle ausweist, abzüglich des Eigenverbrauchs des KVM: eine Schätzung, zur Information. Ob die Quelle mitkommt, zeigen die niedrigsten 5 V.
diag-help-supply = Die 5 V, aus denen der KVM läuft (der PWR-Anschluss oder der höhere der beiden PCs), ihr niedrigster Wert in der letzten Minute. Grün, solange sie halten; orange, wenn sie 2 s lang unter 4,5 V bleiben; rot unter 4,4 V für eine halbe Sekunde: den PWR-Anschluss nutzen.
diag-help-supply-dips = Wie oft die 5 V seit dem Start kurz unter 4,4 V eingebrochen sind (etwa der Einschaltstrom eines eingesteckten Geräts). Eine Zahl, kein Fehler.
diag-help-dropouts = Wie oft die 5 V dieses PCs seit dem Start für weniger als 3 s weg waren: ein Anschluss, der unter der Last abgeschaltet hat, oder ein Neustart des PCs.
diag-help-faults = Überstromabschaltungen des Stromschalters dieses Anschlusses.
diag-help-at-temp = Orange ab 85 °C, rot ab 105 °C. Von Chip zu Chip bis zu 20 °C daneben.
diag-help-at-fw = Orange, wenn sie von der des RP2354B abweicht: wird neu programmiert, oder das Programmieren ist fehlgeschlagen.
diag-help-bt-module = Orange, während es programmiert wird (nach einem Update, etwa 20 s), und solange es eine andere Firmware als der KVM hat: { -wireless(case: "prefix") } ist aus, bis Firmware → { -wireless(case: "prefix") }-Modul aktualisieren oder odkvmctl update --module ihm die des KVM schickt.
diag-help-bt-fw = Das Modul läuft mit der Firmware, die der KVM mitbringt: ein Update des KVM aktualisiert es mit.
diag-help-bt-link-errors = Fehlgeschlagene Austausche mit dem Modul seit dem Start, sein Programmieren eingeschlossen.
diag-help-bt-hosts = Gekoppelte Hosts, die gerade verbunden sind und Eingaben empfangen können.
diag-help-bt-settings-held = Orange: Ein Host ändert seine Benachrichtigungseinstellungen so oft, dass das Modul sie bis zu seinem Neustart im RAM behält, um seinen Flash zu schonen. Alles funktioniert weiter; sie werden mit der nächsten Kopplung gespeichert. Kommt es immer wieder, den Host entfernen und neu koppeln.

## Einstellungen auf der Kommandozeile

parse-colour = Farbe '{ $value }': #rrggbb verwenden
parse-hotkey = Tastenkürzel '{ $value }': { $error } (z. B. double:scrolllock oder ctrl+alt+1)
parse-host-name = Name '{ $value }': höchstens { $max } Bytes (leer: Host n)
parse-profile-name = Name '{ $value }': 1 bis { $max } Bytes
parse-mode = Modus '{ $value }': { $modes }
parse-profile-modes = '{ $value }': acht Modi, für die Anschlüsse Tastatur, Maus, Aux 1 und Aux 2 und die { -wireless(case: "prefix") }-Geräte 1–4 (an Aux 1 nie passthrough), z. B. auto,auto,auto,passthrough,auto,auto,auto,auto
parse-number = '{ $value }': eine Zahl bis { $max }
parse-one-of = '{ $value }': erlaubt ist { $choices }
parse-box-uid = Box-ID '{ $value }': { $digits } Hex-Ziffern
parse-box-inputs = Eingänge '{ $value }': { $count } Hosts oder none, durch Kommas getrennt
parse-keycode = '{ $value }': kein Keycode (eine Taste, ctrl+c, mouse1, pad5, dpad-up, mo(1), lt(1,space), mt(shift,a), none, trans oder eine Zahl)
parse-control = '{ $value }': kein Bedienelement (eine Taste, mouse1–mouse16, pad1–pad32, hat-up oder eine Achsrichtung wie x- oder wheel+)
parse-macro-step = '{ $value }': kein Makroschritt (text:…, tap:<Keycode>, down:<Keycode>, up:<Keycode>, delay:<ms>)
parse-unknown-setting = unbekannte Einstellung

## Das Fenster: Seitenleiste und Kopf

window-title = { -product } { $version }
window-title-sim = { -product } { $version } (simuliert)
simulated-kvm = simulierter KVM
page-overview = Übersicht
page-ports = Anschlüsse
page-displays = Monitore
page-keyboard = Tastatur
page-keymaps = Keymaps
keymaps = Keymaps
keymaps-note = Vier Keymaps mit je acht Ebenen: was jede Taste, jede Maus- und Gamepad-Taste und jede Achse tut. Jedes Profil nutzt eine davon oder keine (dann tut jedes Gerät, was draufsteht). Eine Keymap ändert nur Geräte im Modus Normalisiert; die Vial-App bearbeitet den Tastaturteil der Keymap des aktiven Profils.
keymap-layer-title = Keymap { $keymap }, Ebene { $layer }
map-keyboard = Tastatur
map-mouse = Maus
map-gamepad = Gamepad
map-learn = Lernen
map-learn-hover = Ein Bedienelement an einem Gerät drücken, um es hier zu wählen. Solange erreicht keine Eingabe einen Host.
map-learn-select = Ein Bedienelement an einem beliebigen Gerät drücken, um es zu wählen ({ $seconds } s)
map-learn-assign = Drücken, was { $control } tun soll, an einem beliebigen Gerät ({ $seconds } s)
map-learn-held = Gehalten: { $controls }
map-learn-none-held = Gehalten: nichts
map-learn-escape = Esc 3 s halten, um aufzuhören. Solange erreicht keine Eingabe einen Host.
map-learn-escape-held = Esc weiter halten: das Lernen endet in { $seconds } s. Früher losgelassen, ist Esc das gedrückte Bedienelement.
map-learn-stop = Lernen beenden
map-clear = Leeren
map-keymap-unused = Das aktive Profil ({ $profile }) nutzt { $uses }: Änderungen hier wirken erst, wenn ein Profil diese Keymap nutzt.
map-keymap-no = keine Keymap
map-keymap-n = Keymap { $n }
map-use-here = Diese Keymap in { $profile } nutzen
map-not-normalized = Keymaps ändern nur Geräte im Modus Normalisiert. Jetzt nicht über sie: { $devices }.
map-normalize = { $device } auf Normalisiert stellen
map-not-active = Nur der PC, an den die Eingaben gehen, zeigt gehaltene Bedienelemente, lernt sie und kalibriert: zuerst den KVM auf diesen PC schalten.
map-control = Bedienelement: { $control }
map-axes = Achsen
map-keymap = Keymap
map-layer = Ebene
map-used-by = Genutzt von
map-used-by-hover = Die normalisierten Geräte des Profils gehen durch diese Keymap
map-virtual-gamepad = Virtuelles Gamepad für die PCs
map-gamepad-off = Aus
map-gamepad-hid = HID-Gamepad
map-virtual-gamepad-note = Was die Keymaps an ein Gamepad schicken, und Gamepads im Modus Normalisiert, erreichen die PCs als dieses Gamepad. Aus, solange kein Spiel es braucht: ein Controller, den niemand benutzt, kann Spiele verwirren. Eine Änderung lässt den KVM neu erkennen.
map-other-keys = Nicht gezeichnete Tasten
map-more-buttons = Tasten 6–16
map-axis-buttons = Bewegung und Rad als Tasten (wenn eine Achsregel sie zu Tasten macht)
map-extra-buttons = Weitere Tasten: nach Belieben benennen (auf diesem Computer gespeichert)
map-name-hint = Name
map-device = Gerät
map-no-device = keines eingesteckt
map-calibration = Kalibrierung
map-calibrate = Kalibrieren
map-calibration-reset = Zurücksetzen
map-calibrate-move = Jeden Stick und Trigger bis zum Anschlag bewegen, dann Fertig drücken.
map-calibrate-done = Fertig
map-calibrate-let-go = Alles loslassen…
map-does = Tut: { $action }
map-as-it-says = Wie beschriftet
map-nothing = Nichts
map-transparent = Transparent
map-transparent-hover = Was die Ebenen darunter daraus machen
map-press-target = Drücken, was es tun soll
map-press-target-hover = Das nächste gedrückte Bedienelement, an einem beliebigen Gerät, gibt diesem seine eigene Aktion
map-choose = Auswählen…
map-group-mouse = Maustasten und Maustasten-Bewegung
map-group-gamepad = Gamepad-Tasten und Steuerkreuz
map-group-layers = Ebenen: solange gehalten (MO), umschalten (TG), nur diese (TO), einmalig (OSL), tippen zum Umschalten (TT)
map-group-media = Medien und System
map-axes-note = Jede Achse auf dieser Ebene: wohin sie geht, skaliert, umgekehrt, mit Totzone. Ein Stick auf der Maus bewegt sie mit einer Geschwindigkeit, die Maus auf einem Stick lenkt ihn aus und lässt ihn zurückfedern, eine Achse als Tasten drückt ihre zwei Richtungen.
map-axis = Achse
map-live = Jetzt
map-target = Geht an
map-scale = Skalierung
map-invert = Umkehren
map-deadzone = Totzone
map-param = Tempo
map-param-hover = Stick auf Maus: Schritte je 8 ms bei vollem Ausschlag; die Richtung (Rad hoch oder runter) bestimmen Umkehren oder eine negative Skalierung. Maus auf Stick: wie schnell er zurückfedert (0: er bleibt). Als Tasten: die Schwelle, in 256steln.
map-sec-layers = Ebenen
map-sec-macros = Makros
map-sec-dances = Tap-Dances
map-sec-combos = Kombinationen
map-sec-overrides = Tastenersetzungen
map-sec-repeats = Wiederholtasten
map-sec-settings = Zeiten und Optionen
map-sec-monitor = Monitor
map-sec-hosts = Hosts
map-macros-note = Sechzehn Makros, für alle Keymaps gemeinsam, abgespielt von einem Bedienelement mit macro(n): ein Schritt je Zeile, text:…, tap:…, down:… und up:… mit einem Keycode wie anderswo, delay:… in ms. Text wird über das Tastaturlayout des Hosts getippt, an den er geht (Hosts).
map-macro-too-long = Die Makros passen nicht in ihre 2 KB, oder ein Textschritt hat ein Zeichen außerhalb von ASCII.
map-discard = Verwerfen
map-remove = Entfernen
map-dances-note = Ein Bedienelement mit td(n) tut getippt das eine, gehalten ein anderes, zweimal getippt ein drittes und getippt und dann gehalten ein viertes, an jedem Gerät: auch eine Gamepad-Taste.
map-dance-tap = Tippen
map-dance-hold = Halten
map-dance-double = Doppelt tippen
map-dance-tap-hold = Tippen, dann halten
map-term = Tipp-Zeit
map-combos-note = Zusammen gedrückte Bedienelemente tun etwas Eigenes: bis zu vier Keycodes, wie sie auf der Ebene sind (pad1 und pad2 für zwei Gamepad-Tasten).
map-combo-keys = Zusammen
map-combo-output = Tut
map-overrides-note = Mit diesen Modifikatoren gehalten sendet eine Taste eine andere: Shift+Rückschritt als Entf zum Beispiel.
map-ko-mods = Mit
map-ko-trigger = Taste
map-ko-replacement = Sendet
map-ko-negative = Nicht mit
map-ko-suppress = Zurückgehalten
map-entry-on = Ein
map-repeats-note = Nach der ersten Taste sendet die Alternate-Repeat-Taste die zweite: nach Links Rechts.
map-repeat-after = Nach
map-repeat-alt = Alternative
map-repeat-mods = Erlaubte Modifikatoren
map-settings-note = Für alle Keymaps gemeinsam, wie Vials QMK-Einstellungen. Zeiten in Millisekunden.
map-set-tapping-term = Tipp-Zeit: kürzer ist Tippen, länger Halten
map-set-permissive-hold = Permissive Hold: eine andere Taste getippt macht es zum Halten
map-set-hold-on-other = Halten beim Drücken einer anderen Taste
map-set-retro-tapping = Retro Tapping: allein gehalten und losgelassen, tippt es
map-set-chordal-hold = Chordal Hold: eine Taste derselben Hand macht es zum Tippen
map-set-quick-tap-term = Quick-Tap-Zeit: so bald wieder gedrückt, wiederholt es sein Tippen
map-set-flow-tap-term = Flow-Tap-Zeit: so bald nach einem Buchstaben gedrückt, tippt es (0: aus)
map-set-tapping-toggle = Tipps, die eine TT-Ebene umschalten
map-set-tap-code-delay = Verzögerung beim Tippen
map-set-caps-delay = Verzögerung für Feststelltaste
map-set-combo-term = Kombinationszeit
map-set-oneshot-timeout = One-Shot-Zeitlimit (0: keines)
map-set-oneshot-tap-toggle = Tipps, die eine One-Shot-Taste feststellen
map-set-auto-shift = Auto Shift (Bits)
map-set-auto-shift-timeout = Auto-Shift-Zeit
map-set-grave-esc = Grave-Escape-Ausnahmen (Bits)
map-set-magic = Magic-Einstellungen (Bits)
map-set-mouse-delay = Maustasten: Verzögerung
map-set-mouse-interval = Maustasten: Intervall
map-set-mouse-delta = Maustasten: Schritt
map-set-mouse-max-speed = Maustasten: Höchsttempo
map-set-mouse-time-to-max = Maustasten: Zeit bis zum Höchsttempo
map-set-wheel-delay = Radtasten: Verzögerung
map-set-wheel-interval = Radtasten: Intervall
map-set-wheel-max-speed = Radtasten: Höchsttempo
map-set-wheel-time-to-max = Radtasten: Zeit bis zum Höchsttempo
map-monitor-note = Die Berichte eines Geräts, wie sie kommen: vom Deskriptor deklarierte Bits sind getönt, Bits, die sich ändern, leuchten auf. Bits wählen (klicken, dann Shift-Klick) und daraus eine Gamepad-Taste oder -Achse machen: zum Beispiel das Touchpad eines Controllers, das sein Deskriptor verbirgt.
map-monitor-report = Schnittstelle { $iface }, Bericht { $id } ({ $count } gesehen)
map-monitor-waiting = Das Gerät benutzen: seine Berichte erscheinen hier.
map-fields = Feld-Überschreibungen
map-fields-note = Beim Gerät gespeichert. Ein Feld wird eine Gamepad-Taste oder -Achse des Geräts, die dann jede Keymap belegen kann.
map-field-entry = Schnittstelle { $iface }, Bericht { $id }: { $bits } Bits ab Bit { $bit } → { $target }
map-field-select = Bits in einem Bericht oben wählen, um sie zum Bedienelement zu machen.
map-field-selected = Gewählt: { $bits } Bits ab Bit { $first }
map-field-signed = Vorzeichenbehaftet
map-field-invert = Umgekehrt
map-field-make = Zum Bedienelement machen
map-field-full = Ein Gerät hat höchstens { $max } Feld-Überschreibungen.
map-hosts-note = Das Tastaturlayout jedes Hosts: Makrotext wird darüber getippt, und das Tastaturbild zeigt seine Beschriftung. Was jeder Host angeboten bekommt, und farbig, was er genommen hat.
map-layout = Tastaturlayout
map-outputs = Ausgaben
map-outputs-none = Nicht eingerichtet
map-outputs-note = Ein { -wireless(case: "prefix") }-Host nimmt, was er abonniert; einer, der kein Gamepad nimmt, bekommt die Ersatz-Keymap des Profils.
map-out-keyboard = Tastatur
map-out-mouse = Maus
map-out-media = Medientasten
map-out-pointer = Absoluter Zeiger
map-out-gamepad = Gamepad
map-out-mirrors = Gespiegelte Geräte
map-fallback = Wohin das Gamepad nicht kann
map-fallback-note = Ein Host, der kein Gamepad nimmt (ein PC mit ausgeschaltetem virtuellem Gamepad, ein { -wireless(case: "prefix") }-Host, der es nicht abonniert hat), bekommt diese Keymap statt der des Profils: Sticks auf die Maus und Tasten auf Tasten zum Beispiel.
map-fallback-keymap = Ersatz-Keymap
map-keymap-none = keine
map-group-kvm = Aktionen des KVM
map-physical = Tastatur
map-physical-auto = Wie das Layout ({ $physical })
map-legends = Beschriftung: { $layout } ({ $host })
layout-us = Englisch (US)
layout-gb = Englisch (UK)
layout-de = Deutsch
layout-ch = Schweizerdeutsch
layout-fr = Französisch
layout-es = Spanisch
layout-it = Italienisch
layout-pt = Portugiesisch
layout-no = Norwegisch
layout-se = Schwedisch / Finnisch
layout-dk = Dänisch
layout-jp = Japanisch
layout-br = Portugiesisch (Brasilien)
pad-back = Zurück
pad-start = Start
pad-home = Home
map-pad-look = Gezeichnet als
map-pad-look-auto = Wie das Gerät: { $style }
pad-style-generic = Generisch: Tasten nach Nummer
pad-style-offset = Versetzte Sticks, Buchstabentasten
pad-style-symmetric = Sticks nebeneinander, Symbole, Touchpad
pad-share = Teilen
pad-options = Optionen
pad-touch-pad = Touchpad
pad-mute = Stumm
pad-touch = Berührung
page-settings = Einstellungen
page-firmware = Firmware
page-wireless = { -wireless }
light-mode = Helles Design
dark-mode = Dunkles Design
no-kvm-connected = Kein KVM verbunden
leds = LEDs
active-pc = Aktiver PC
board-degraded-note = Die Platine ließ sich nicht sicher erkennen: PC3 und PC4 sind aus, der Rest läuft wie auf einer 0.21.0-Platine. Die Diagnose auf der Firmware-Seite sagt mehr; ein Update oder ein Neustart kann helfen.
profile = Profil
connected-to = Verbunden · { $device }
reading = Liest…
not-connected = Nicht verbunden

## Übersicht

chip-active = AKTIV
chip-this-computer = dieser Computer
pc-vbus = VBUS { $volts } V · bietet { $offers }
pc-offers = bietet { $offers }
pc-feeds = versorgt den KVM
pc-held = von der Versorgung des KVM getrennt
middle-empty = nichts eingesteckt
middle-discovering = erkennt, was eingesteckt ist
middle-pc = ein PC
middle-charger = ein Ladegerät (versorgt den KVM)
middle-link-box = eine Umschaltbox
middle-foreign = ein USB-Gerät, das der KVM nicht nutzt
middle-unavailable = aus: sein Port-Controller hat nicht geantwortet
showing = Angezeigt
switch-here = Hierher wechseln
front-ports = Anschlüsse vorne
unnamed-device = (Gerät ohne Namen)
host-has-input = { $host } bekommt Tastatur und Maus über { -wireless(case: "prefix") }. Durchgereichte Anschlüsse bleiben bei { $pc }.
power = Stromversorgung
power-left = Über { $source }, etwa { $milliamps } mA übrig für die Anschlüsse vorne
power-supply = Über { $source }: { $volts } V, niedrigster Wert { $lowest } V in der letzten Minute
power-declared = Die Geräte vorne geben bis zu { $declared } mA an (geschätzt verfügbar: { $milliamps } mA). Die Versorgungsspannung ist stabil.
supply-sags = Die 5 V sinken unter der Last ab: Die Quelle oder ihr Kabel kommt nicht ganz mit. Der PWR-Anschluss würde helfen.
supply-low = Die 5 V fallen unter 4,4 V: Geräte vorne können ausfallen. Den PWR-Anschluss nutzen.
selftest-line = Selbsttest { $result }
recent = Zuletzt

## Anschlüsse

port-keyboard = Tastaturanschluss
port-mouse = Mausanschluss
port-aux1 = Anschluss „Aux 1“
port-aux2 = Anschluss „Aux 2“
redetect = Neu erkennen
mode = Modus
no-device = Kein Gerät
port-module-summary = { -wireless(case: "prefix") }-Modul, nicht für die PCs
port-module-note = An diesem Anschluss steckt das { -wireless(case: "prefix") }-Modul des KVM, eine ESP32-Platine: Es bedient die { -wireless(case: "prefix") }-Hosts und ist mit keinem PC verbunden. Ziehen Sie die Platine ab, um den Anschluss wieder für ein Gerät zu nutzen. Um eine eigene ESP32-Platine von einem PC aus zu erreichen, stellen Sie den Anschluss auf eine Durchreichen-Art: Eine ESP32-Platine geht dann unverändert an den PC.
running-mode = Läuft als { $mode }
up-to-ma = bis { $milliamps } mA
over-current-faults = { $count ->
    [one] { $count } Überstromfehler
   *[other] { $count } Überstromfehler
}
profiles = Profile
profiles-note = Jedes Profil legt für jedes Gerät den Modus fest und wohin seine Eingaben gehen: zum aktiven Host oder fest an einen, welcher auch aktiv ist. Z. B. emulierte Geräte für die Arbeit und Durchreichen für Spiele. Ein langer Druck auf die Taste am KVM wählt das nächste (Seite Tastatur); das aktive ist fett.
name = Name
profiles-in-use = Profile in Gebrauch:
remember-profile = Im zuletzt aktiven Profil starten (sonst in Profil 0, und das Wählen eines Profils schreibt nichts in den Flash des KVM)
config-locked = Die Konfiguration per Software ist am KVM ausgeschaltet.
config-locked-how = Wieder einschalten: Einstellungen → Steuerung durch Software, dann die Taste am KVM drücken.

## Tastatur

hotkeys = Tastenkürzel
hotkey-toggle = PC wechseln
hotkey-next = Nächster Host
hotkey-host = { $host } wählen
hotkey-prev = Vorheriger Host
hotkey-next-profile = Nächstes Profil
hotkey-prev-profile = Vorheriges Profil
hotkey-profile = Profil { $profile } wählen
hotkey-aux2-port = Modus des Anschlusses „Aux 2“ durchschalten
hotkey-add = Tastenkürzel hinzufügen
hotkey-remove = Entfernen
hotkey-action-hover = Was dieses Tastenkürzel tut
hotkeys-full = Alle { $max } Tastenkürzel sind belegt.
hotkeys-none = Noch keine Tastenkürzel.
cant-learn-not-active = Nur der aktive PC kann ein Tastenkürzel lernen: zuerst den KVM auf diesen PC schalten
cant-learn-no-keyboard = Keine Tastatur angeschlossen, die der KVM liest
learning-another = Ein anderes Kürzel wird gerade gelernt
learned-with-warning = { $warning } „Übernehmen“ verwendet es trotzdem.
learned = Von der Tastatur gelernt. „Übernehmen“ verwendet es.
not-learned = Nicht gelernt: { $why }.
kvm-no-answer = Der KVM hat nicht geantwortet.
learn-hint-sim = Oder „Lernen“ drücken, dann das Kürzel in diesem Fenster: es spielt die Tastatur des simulierten KVM.
learn-hint = Oder „Lernen“ drücken, dann das Kürzel auf der Tastatur am KVM.
press-the-hotkey = Kürzel drücken… { $seconds } s
apply = Übernehmen
cancel = Abbrechen
learn = Lernen
learn-hover = Das Kürzel auf der Tastatur am KVM drücken, statt es einzutippen
passthrough-keyboard-note = Eine durchgereichte Tastatur geht direkt zum PC: der KVM sieht sie nicht, also wirkt kein Kürzel auf ihr, und keins wird von ihr gelernt.
double-tap-window = ms Fenster für Doppeltipp
kvm-key = Die Taste am KVM
tap = Tippen
long-press = Langer Druck
press-tap = tippen
press-long-from = langer Druck ab { $seconds } s
held-for-long-press = Gehalten für einen langen Druck:
kvm-key-note = Unabhängig von dieser Einstellung bestätigt ein Druck ein wartendes Firmware-Update, und im Ruhezustand weckt der erste Druck den KVM nur.
keymap-vial = Tastenbelegung (Vial)
keymap-note = Die Vial-App bearbeitet den Tastaturteil der Keymap des aktiven Profils (Seite Keymaps), oder von Keymap 0, solange das Profil keine nutzt, sofern ihre Schnittstelle angezeigt wird. Eine Änderung der Schnittstelle lässt beide PCs den KVM neu erkennen (etwa 1 s).
vial-interface = Vial-Schnittstelle:
vial-off = Aus
vial-auto = Automatisch (wenn kein gespiegeltes Gerät den Endpunkt braucht)
vial-always = Immer

## Einstellungen

this-computer = Dieser Computer
autostart = Mit dem System starten, im Tray
could-not-change = Konnte es nicht ändern: { $error }
appearance = Darstellung:
theme-system = System
theme-dark = Dunkel
theme-light = Hell
language = Sprache:
language-system = System
brightness = Helligkeit
pc-colour = Farbe { $pc }
pc-side = PC-Seite
polling = Abfrage:
polling-125us = 125 µs (geringste Latenz)
polling-1ms = 1 ms (für wählerische BIOS)
power-cycle = Durchgereichte Geräte beim PC-Wechsel kurz stromlos schalten
standby = Wenn die PCs aus sind oder schlafen
standby-note = Hat kein PC den KVM 10 s lang benutzt, gehen seine LEDs aus und die Anschlüsse vorne werden abgeschaltet. Ein PC, der eingeschaltet wird, oder ein Druck auf die Taste am KVM weckt ihn.
auto-select = Dem eingeschalteten PC folgen: wird der aktive PC ausgeschaltet, wird der andere aktiv
standby-wake = Tastatur und Maus versorgt lassen, während ein PC schläft, damit ein Tastendruck ihn weckt
standby-glow = Die Taste im Ruhezustand leuchten lassen (sonst sind alle LEDs aus)
save-now = Jetzt speichern
factory-settings = Werkseinstellungen
unsaved-changes = Nicht gespeicherte Änderungen werden in wenigen Sekunden geschrieben.
software-control = Steuerung durch Software
software-control-note = Jeder PC kann diese ausschalten. Wieder einschalten geht nur mit der Taste am KVM: ein Druck innerhalb von { $seconds } s nach der Anfrage hier, oder die Taste beim Einschalten des KVM gedrückt halten.
allow-switching = Umschalten per Software erlauben
allow-config = Konfiguration per Software erlauben
not-turned-on = Nicht eingeschaltet: die Taste am KVM wurde nicht rechtzeitig gedrückt.
press-key-to-confirm = Zum Bestätigen die Taste am KVM drücken (noch { $seconds } s). Ihre LED pulsiert weiß.
confirm-lock-switching = Umschalten per Software ausschalten?
confirm-lock-config = Konfiguration per Software ausschalten?
turn-off = Ausschalten

## Firmware

versions = Versionen
app-version = Diese App
wireless-module = { -wireless(case: "prefix") }-Modul
hardware = Hardware
serial = Seriennummer
uptime = Laufzeit
gave-up-note-chip = Der KVM hat nach 5 Fehlversuchen in Folge aufgehört, damit er den Chip nicht bei jedem Einschalten neu programmiert. Er versucht es wieder mit einer neuen Firmware, wenn seine Taste beim Einschalten gedrückt wird, oder jetzt:
try-again = Erneut versuchen (der KVM startet neu)
update = Update
image-file = Image-Datei:
install = Installieren
press-key-to-install = Zum Installieren des Updates die Taste am KVM drücken.
installed = Installiert; der KVM startet neu.
installed-module-next = Installiert; der KVM startet neu, dann bekommt das { -wireless(case: "prefix") }-Modul seine Firmware.
installed-module = Das { -wireless(case: "prefix") }-Modul ist aktualisiert; es startet neu.
update-complete = Fertig: der KVM läuft mit Firmware { $version }.
update-complete-module = Fertig: der KVM und sein { -wireless(case: "prefix") }-Modul laufen mit Firmware { $version }.
fw-file-title = Firmware-Datei
fw-file-hint = Ordner eines Release, kvm-rp2354.bin oder eine .uf2
browse = Durchsuchen…
fw-shipped = Mitgelieferte Firmware
fw-shipped-note = mit dieser App geliefert
fw-file-is = Firmware { $version } für Hardware { $major }.x
fw-same = Der KVM hat diese Version schon.
fw-newer = Neuer als die { $kvm } des KVM.
fw-older = Älter als die { $kvm } des KVM: Installieren geht zurück.
fw-no-file = Keine Firmware gewählt: eine Datei oder den Ordner eines Release wählen.
update-over-pc-note = Über den Anschluss dieses Computers, an den laufenden KVM. Die neue Firmware startet auf Probe: kommt sie nicht hoch, kehrt der KVM zur alten zurück.
pick-firmware = Firmware des KVM wählen
firmware-files = KVM-Firmware
boot-title = Im Bootloader (Anschluss PWR/SERVICE)
boot-kvm = { -product } mit Firmware { $version }; ein Update kommt in Partition { $slot }.
boot-kvm-empty = { -product } ohne Firmware; sie kommt in Partition { $slot }.
boot-new = Eine neue Platine, noch leer. Einrichten schreibt die Partitionstabelle und die Firmware.
boot-new-unpartitioned = Firmware { $version }, aber keine Partitionstabelle (mit einem Debug-Adapter geflasht). Einrichten schreibt beides.
boot-kvm-previous = { -product } mit Firmware { $version } und der Flash-Aufteilung von vor 0.1.51. Einrichten schreibt die neue Aufteilung und die Firmware.
boot-other = Kein { -product }: ein RP2350 mit anderer Partitionstabelle oder anderer Firmware. Darauf wird nichts installiert.
boot-unknown-note = Ohne das kann diese App einen { -product } nicht von einer neuen Platine unterscheiden: nur auf einem { -product } mit Firmware installieren und nur eine neue Platine einrichten.
boot-drive = Laufwerk: { $path }
boot-no-drive-note = Sein Laufwerk ist nicht eingehängt: Installieren hängt es ein, oder es zuerst im Dateimanager öffnen.
boot-set-up = Einrichten
boot-writes = Schreibt { $file }: Firmware { $version } für Hardware { $major }.x
boot-writing = schreibt
boot-restart = Ohne Installieren neu starten
boot-restart-hover = Verlässt den Bootloader: die Platine startet die Firmware, die sie hat.
boot-installed = Installiert: die Platine startet mit der neuen Firmware neu. Zum Benutzen an die PCs anschließen.
boot-none-title = Über den Anschluss PWR/SERVICE installieren
boot-none-note = Für eine neue Platine, oder eine, deren Firmware nicht startet: diesen Computer an den Anschluss PWR/SERVICE des KVM anschließen. Eine neue Platine erscheint hier von selbst; jede andere, wenn beim Einstecken ihr Taster im kleinen Loch gedrückt bleibt.
boot-found-hint = Ein { -product } wartet in seinem Bootloader am Anschluss PWR/SERVICE.
open-firmware-page = Seite Firmware
identify = Identifizieren (LEDs blinken)
diagnostics = Diagnose
measuring = Misst…
diag-bad = { $count } schlecht
diag-warnings = { $count ->
    [one] { $count } Warnung
   *[other] { $count } Warnungen
}
diag-all-good = alles gut
diag-readings = { $count } Messwerte, vor { $seconds } s
copy = Kopieren
copy-hover = Die Messwerte als Text kopieren
mismatch-title = Firmware einer anderen Version
mismatch-note = Die Firmware des KVM und dieses Programm haben verschiedene Versionen: bis sie übereinstimmen, geht nur das Firmware-Update. Installieren Sie die Firmware, die mit diesem Programm kam.
not-allowed-title = Diesen Computer zulassen
not-allowed-note = Dieser Computer erreicht den KVM über die { -wireless(case: "prefix") }verbindung, als einer seiner { -wireless(case: "prefix") }-Hosts. Er darf den KVM erst steuern, wenn die Taste am KVM es erlaubt hat: hier fragen, dann die Taste am KVM antippen. (Ein über USB verbundener PC kann es auch erlauben, auf der Seite { -wireless }.)
not-allowed-ask = Den KVM fragen
host-may-control-check = Darf den KVM steuern
host-may-control-hover = Seine { -product }-Software darf über die { -wireless(case: "prefix") }verbindung Einstellungen ändern und umschalten (keine Firmware-Updates: die gehen über USB). Das Einschalten wartet auf ein Antippen der Taste am KVM.
fw-over-wireless = Firmware-Updates gehen über USB: dieser Computer erreicht den KVM über die { -wireless(case: "prefix") }verbindung. Von einem mit dem KVM verbundenen PC aus aktualisieren, oder diesen Computer an einen PC-Anschluss anschließen.
looking-for-kvm = Suche den KVM…
plug-in-kvm = Den KVM an diesen Computer anschließen.
udev-hint = Aus dem Quellcode installiert? Dann software/odkvmctl/udev/70-opendyn-kvm.rules installieren (DEVELOPMENT.md).
try-sim-title = Noch kein { -product }?
try-sim-note = Die App mit einem simulierten KVM ausprobieren. Umschalten, Anschlüsse, Tastenkürzel, Profile und Firmware-Updates wirken auf einen erfundenen KVM; was keinen braucht, ist echt: die auf der Seite Monitore eingerichteten Monitore wechseln ihren Eingang mit (DDC/CI), und die Seite { -hop } kann die Bildschirme dieses Computers erkennen. Der Simulator endet, wenn die App geschlossen wird.
try-sim = Mit einem simulierten KVM ausprobieren
sim-banner-title = Simulierter KVM
sim-banner = Nichts hier erreicht einen echten KVM. Die auf der Seite Monitore eingerichteten Monitore sind echt und schalten mit.
sim-leave = Simulator verlassen
sim-kvm-found = Ein { -product } ist angeschlossen.
sim-use-kvm = Verwenden
web-connect-note = Noch erreicht hier nichts einen echten KVM. Verbinden Sie Ihren: über USB von einem damit verbundenen PC, oder über die { -wireless(case: "prefix") }verbindung von einem Computer, der als einer seiner Hosts gekoppelt ist. Der Browser fragt, welches Gerät.
web-connect-usb = Über USB verbinden…
web-connect-wireless = Über die { -wireless(case: "prefix") }verbindung verbinden…
web-no-api = Dieser Browser kann keinen KVM erreichen (er hat weder WebHID noch Web Bluetooth): einen Chromium-basierten Browser verwenden, oder die { -product }-App.
web-connected = Ein echter KVM, aus diesem Browser erreicht.
web-back-to-sim = Zurück zum Simulator
web-kvm-gone = Der KVM ist weg: zurück zum Simulator.
web-describe-usb = { $name } über USB, in diesem Browser
web-describe-wireless = { $name } über die { -wireless(case: "prefix") }verbindung, in diesem Browser

## Funk-Hosts (die Bluetooth-Funktion; ihr Name ist der Term -wireless)

host-connecting = verbindet…
host-hover = { -wireless }, { $state }
send = Senden
cancel-pairing = Kopplung abbrechen
host-pairing = Ein { -wireless(case: "prefix") }-Host koppelt sich
passkey-text = Der Host zeigt sechs Ziffern: diese auf der Tastatur am KVM eingeben und Enter drücken (Escape bricht ab), oder hier eingeben. Bis dahin tippt die Tastatur am KVM nirgendwo sonst.
passkey-typed = Auf der Tastatur am KVM: { $digits }
module-is = Das Modul { $state }.
module-needs-update = Das { -wireless(case: "prefix") }-Modul braucht ein Update.
module-needs-update-note = Es hat eine andere Firmware als der KVM, oder keine. Der KVM bewahrt die Firmware des Moduls nicht auf: diese App schickt sie, aus dem Release des KVM. Bis dahin ist { -wireless(case: "prefix") } aus; die beiden PCs arbeiten wie bisher.
update-module = { -wireless(case: "prefix") }-Modul aktualisieren
module-programming-note = Seine Firmware kommt von diesem Computer, durch den KVM; das dauert etwa 20 s. { -wireless(case: "prefix") }-Hosts verbinden sich danach wieder.
module-on-port = Das Modul ist eine ESP32-Platine am { $port }.
pair-new-host = Neuen Host koppeln
pair-note = Macht den KVM für eine Minute als „{ -product }“ sichtbar. Ihn dann am PC, Tablet oder Telefon in den { -host-pairing-settings } als Tastatur koppeln. Zeigt der Host sechs Ziffern, diese auf der Tastatur am KVM eingeben und Enter drücken.
pair = Koppeln
slots-full = Zuerst einen Host entfernen: alle vier Plätze sind belegt
discoverable = Sichtbar · { $seconds } s
stop = Stopp
hosts = Hosts
hosts-note = { -wireless(case: "prefix") }-Hosts bekommen die eigene Tastatur und Maus des KVM (Spiegeln, Identität und Durchreichen bleiben bei den PCs). „Verbunden bleiben“ macht das Umschalten sofort; „Nur wenn gewählt“ passt zu Telefonen und Tablets, die ihre Bildschirmtastatur ausblenden, solange eine Tastatur verbunden ist.
slot-free = frei
active = aktiv
forget = Entfernen
forget-hover = Hebt die Kopplung auf. Um wieder zu koppeln, „{ -product }“ auch auf dem Host entfernen.
link-every = Alle { $ms } ms
link-may-skip = { $count ->
    [one] darf { $count } auslassen
   *[other] darf { $count } auslassen
}
link-signal = Signal { $dbm } dBm
policy-stay = Verbunden bleiben
policy-on-select = Nur wenn gewählt
a-host = ein { -wireless(case: "prefix") }-Host

## Tray

tray-not-connected = { -product }: nicht verbunden
tray-host-active = { -product }: { $host } aktiv ({ -wireless })
tray-pc-active = { -product }: { $pc } aktiv
tray-switch-to = Wechseln zu { $target }
tray-open = Öffnen
tray-quit = Beenden

## Letzte Ereignisse

ev-switched = Gewechselt zu { $target } ({ $source })
ev-port-changed = { $port } geändert
ev-pc-changed = der Anschluss von { $pc } hat sich geändert
ev-boxes-changed = die Umschaltboxen haben sich geändert
ev-fault-port = { $port }: { $fault }
ev-fault = Fehler: { $fault }
ev-setting-changed = Einstellung { $name } geändert
ev-hotkey-learned = Tastenkürzel gelernt: { $hotkey }
ev-hotkey-not-learned = Tastenkürzel lernen: { $why }
ev-pairing-open = { -wireless(case: "prefix") }-Kopplung offen
ev-pairing-closed = { -wireless(case: "prefix") }-Kopplung geschlossen
ev-passkey-wanted = Ein { -wireless(case: "prefix") }-Host fragt nach seinem Code
ev-paired = Gekoppelt: { $host } (Platz { $slot }; auf der Seite { -wireless } benennen)
ev-forgot = { -wireless(case: "prefix") }-Host { $host } entfernt
ev-host-connected = { $host } verbunden
ev-host-disconnected = { $host } getrennt
ev-switched-host = Gewechselt zu { $host } ({ -wireless })
ev-monitor-not-switched = Monitor nicht umgeschaltet: { $error }
fault-over-current = Überstrom
fault-enumeration = Erkennung fehlgeschlagen
fault-link-down = Verbindung unterbrochen
fault-power-budget = nicht genug Strom
fault-hub = Hub-Fehler
fault-bt-settings-held = ein { -wireless(case: "prefix") }-Host ändert seine Einstellungen zu oft; das Modul speichert sie nicht mehr, um seinen Flash zu schonen
kvm-refused = Der KVM hat abgelehnt: { $why }.

## Monitore, die dem KVM folgen (DDC/CI)

profile-n = Profil { $n }
arrangement-n = Anordnung { $n }
display-follow = Folgt dem KVM
display-pc1 = Bleibt auf PC1
display-pc2 = Bleibt auf PC2
display-pc3 = Bleibt auf PC3
display-pc4 = Bleibt auf PC4
display-off = Nicht umgeschaltet
input-none-pc = — nicht umgeschaltet
input-none-host = — bleibt beim PC
display-switched = { $monitor } auf { $input } umgeschaltet
displays-title = Monitoreingänge folgen dem KVM
displays-note = Wechselt der KVM den PC (oder zu einem { -wireless(case: "prefix") }-Host) oder das Profil, schaltet dieser Computer die Monitore unten um (DDC/CI): in jedem Profil kann ein Monitor dem KVM folgen, auf einem PC bleiben oder in Ruhe gelassen werden. Der KVM meldet jede Änderung beiden PCs, also jeden Monitor möglichst nur auf einem PC einrichten.
displays-two-pcs = Die beiden PCs teilen diese Einstellungen nicht: ein auf beiden eingerichteter Monitor bekommt jeden Befehl doppelt, und folgt keiner der Einrichtungen, wenn sie sich unterscheiden. Ein PC genügt, wenn der Monitor auch auf einem nicht angezeigten Eingang hört: „PC1 zeigen“ / „PC2 zeigen“ weg von diesem PC und zurück zeigt es. Kommt er nicht zurück, ihn auf beiden PCs gleich einrichten.
boxes-title = Umschaltboxen
boxes-none = Keine Umschaltbox gefunden. Eine Box an einem rückseitigen Anschluss des KVM (PC3 oder PC4), an einem vorderen Anschluss über ein A-auf-C-Kabel oder am USB dieses Computers erscheint hier und folgt dem KVM wie die Monitore oben.
boxes-slots-full = Der KVM hält Einstellungen für acht Boxen, und alle acht sind belegt: eine mit odkvmctl config set boxN free freigeben.
box-title = Umschaltbox
box-firmware = Firmware { $version }
box-identify = LED blinken lassen
box-input = { $input }
box-input-driven = { $input } (Signal)
box-no-input = kein Eingang gewählt
box-input-is = Eingang { $input }
box-input-unused = — unbenutzt
box-retrain = Videoverbindung beim Umschalten neu trainieren
box-retrain-hover = Die meisten Monitore finden den neuen PC damit schneller; ausschalten, wenn einer zu lange schwarz bleibt.
displays-ddc-on = DDC/CI muss im Menü des Monitors eingeschaltet sein.
look-again = Erneut nach Monitoren suchen
asking-monitors = Frage die Monitore…
this-computer-is = Dieser Computer ist { $pc }
kvm-not-connected = KVM nicht verbunden
no-monitor = Kein Monitor hat geantwortet. Prüfen, ob DDC/CI im Menü des Monitors eingeschaltet ist.
saved-not-connected = Gespeichert, gerade nicht verbunden
input-other = anderer
input-other-hover = Ein Eingang, den der Monitor nicht auflistet, hexadezimal (z. B. 0x0F), dann Enter
use-current = Aktuellen nehmen
use-current-hover = Der Eingang, den dieser Monitor gerade zeigt
show-target = { $target } zeigen
monitor-shows = zeigt { $input }
not-answering = antwortet nicht
target-input = Eingang { $target }
displays-hosts-note = { -wireless(case: "prefix") }-Hosts sind freiwillig: solange einer Tastatur und Maus hat, zeigt ein Monitor, der dem KVM folgt, ihn, wenn er hier einen Eingang hat, und bleibt sonst beim PC.
in-each-profile = In jedem Profil:
input-missing = Ein Profil braucht einen Eingang, der oben nicht gewählt ist.
could-not-save = Konnte die Einstellungen dieses Computers nicht speichern: { $error }
input-unknown = Eingang { $value }
ddc-no-answer = keine Antwort (ist DDC/CI im Menü des Monitors eingeschaltet?)
ddc-garbled = gestörte Antwort
ddc-unexpected = unerwartete Antwort
ddc-unsupported-code = der Monitor unterstützt das nicht
ddc-not-connected = { $id }: nicht verbunden
ddc-unsupported-os = DDC/CI wird nur unter Windows, Linux und macOS unterstützt
ddc-no-channel = das System bietet auf diesem Anschluss kein DDC/CI (anderen Anschluss, anderes Kabel oder anderen Adapter versuchen)
ddc-no-access = { $path }: kein Zugriff. Das Paket installieren, oder die udev-Regel aus dem README, dann neu anmelden.
ddc-no-i2c-dev = { $path }: fehlt, das Modul i2c-dev ist nicht geladen. Das Paket installieren, oder es laden, wie im README beschrieben.

## Verbindung zum KVM

error-timeout = der KVM hat nicht geantwortet
error-device = der KVM hat abgelehnt: { $why }
error-protocol = Protokollfehler: { $error }
protocol-unexpected = unerwartete Antwort { $answer }
protocol-update-ended = Update endete im Zustand { $state }
error-not-confirmed = die Taste am KVM wurde nicht rechtzeitig gedrückt: nichts geändert
error-mismatch = Dieser KVM hat Firmware { $firmware }, mit der dieses Programm ({ $app }) nicht sprechen kann: installieren Sie die mitgelieferte Firmware, auf der Seite Firmware oder mit odkvmctl update.
host-n = Host { $n }
hid-open-linux = { $error } (software/odkvmctl/udev/70-opendyn-kvm.rules installieren für Zugriff ohne root)
no-kvm-found = kein { -product } gefunden
ble-describe = { $name } über die { -wireless(case: "prefix") }verbindung ({ $address })
ble-lost = die { -wireless(case: "prefix") }verbindung zum KVM ist weg
ble-gone = der Steuerdienst des KVM ist nicht mehr auf der { -wireless(case: "prefix") }verbindung
ble-no-adapter = dieser Computer hat keinen eingeschalteten { -wireless(case: "prefix") }adapter

## Firmware-Dateien

img-damaged-uf2 = beschädigte UF2-Datei
img-uf2-partition-table = diese UF2 enthält auch die Partitionstabelle (kvm-first.uf2); kvm-rp2354.uf2 oder kvm-rp2354.bin verwenden
img-uf2-other-chip = UF2 für einen anderen Chip (Familie { $family })
img-uf2-out-of-range = UF2-Block bei { $address } außerhalb des Bereichs
img-too-big = { $kb } KB ist mehr, als eine Firmware-Partition fasst ({ $max } KB)
img-not-rp2354b = keine RP2354B-Firmware (keine RP2350-Image-Definition)
img-wrong-kind = RP2350-Image der falschen Art (Flags { $flags })
img-no-fw-id = keine { -product }-Firmware (keine Firmware-ID)
img-other-hardware = Firmware { $version } ist für Hardware { $major }.x, dieser KVM ist Hardware { $hw }
img-layout-changed = Mit Firmware { $since } hat sich die Aufteilung des Flash geändert: Firmware { $image } kann nicht über einen PC-Anschluss auf die { $kvm } dieses KVM. Installiere sie über den Anschluss PWR/SERVICE (odkvmctl reboot bootloader, oder beim Einstecken das Loch gedrückt halten), wo das Einrichten der Platine die neue Aufteilung schreibt.
img-not-first = keine UF2 zur Erstinstallation (kvm-first.uf2: Partitionstabelle und Firmware)
fw-read = { $file }: { $error }
fw-not-in-folder = kein { $name } in { $folder }
fw-module-mismatch = { $file } ist Firmware { $module } des { -wireless(case: "prefix") }-Moduls: sie muss aus demselben Release stammen wie die KVM-Firmware ({ $version }).
fw-module-damaged = { $file } ist keine Firmware des { -wireless(case: "prefix") }-Moduls (beschädigt?)
fw-no-module = keine kvm-module-*.bin (die Firmware des { -wireless(case: "prefix") }-Moduls) in { $folder }
boot-no-picoboot = das Boot-ROM zeigt keine PICOBOOT-Schnittstelle
boot-no-permission = keine Berechtigung für das Boot-ROM des RP2350 (USB 2e8a:000f): die udev-Regel installieren (software/odkvmctl/udev/70-opendyn-kvm.rules)
boot-no-access = das Boot-ROM des RP2350 lässt sich nicht öffnen: { $error }
boot-usb = USB: { $error }
boot-rom-ignored = das Boot-ROM hat die Datei ignoriert (nicht für die Partitionen dieser Platine)
boot-rom-locked = ein anderes Programm hält das Boot-ROM (picotool?)
boot-rom-bad-address = das Boot-ROM hat abgebrochen: eine Adresse außerhalb des Flash
boot-rom-write-error = das Boot-ROM konnte den Flash nicht schreiben
boot-rom-reboot-failure = das Boot-ROM hat die Firmware geschrieben, konnte sie aber nicht starten
boot-no-drive = das Laufwerk des Boot-ROM (RP2350) ist nicht eingehängt: im Dateimanager öffnen, dann erneut installieren
boot-write = Schreiben auf das Laufwerk des Boot-ROM: { $error }
boot-no-restart = die Platine ist nach dem Kopieren nicht neu gestartet (20 s nichts)

## odkvmctl: Hilfe

cli-about = Den { -product }-Umschalter steuern
cli-sim = Mit einem eingebauten simulierten KVM statt dem echten sprechen
cli-status = Den Zustand des KVM zeigen (Standard)
cli-diag = Takte, Spannungen, Temperaturen und USB-Verbindungen des KVM messen, jeweils gut, Warnung oder schlecht; Rückgabewert 1, wenn etwas schlecht ist
cli-list = Die Steuerschnittstellen von KVMs auflisten, die dieser Computer sieht
cli-watch = Ereignisse (Wechsel, Anschlussänderungen, Fehler) ausgeben, sobald sie geschehen
cli-switch = Tastatur, Maus und weiteres Gerät zu einem PC schalten, oder (mit dem { -wireless(case: "prefix") }-Modul) zu einem { -wireless(case: "prefix") }-Host
cli-wireless = { -wireless(case: "prefix") }-Hosts (KVMs mit dem Modul): auflisten (Standard), einen neuen koppeln, entfernen, benennen, oder festlegen, was mit einem Host passiert, während ein anderes Ziel aktiv ist
cli-port = Einen Anschluss vorne zeigen, seinen Modus oder seine Zuordnung setzen oder sein Gerät neu erkennen
cli-no-aux1 = Dieser KVM hat keinen Anschluss „Aux 1“: Platinen haben ihn ab 0.19.0.
cli-profile = Die Profile auflisten, eines aktiv machen (profile next, profile 1, profile gaming) oder eines ändern (profile 1 name gaming, profile 1 mouse passthrough, profile 1 other passthrough pc2, profile 1 wireless1 - host2)
cli-profile-which = Nummer oder Name eines Profils, oder next
cli-profile-setting = name, arrangement, oder ein Gerät: keyboard, mouse, other, wireless1-wireless4 (dann sein Modus, - behält ihn)
cli-hotkey = Die Tastenkürzel: eine Liste von bis zu 16 Einträgen, jeder eine Aktion und ihr Kürzel; ohne Unterbefehl die Liste
cli-hotkey-list = Die Liste zeigen
cli-hotkey-add = Einen Eintrag hinzufügen: eine Aktion und ihr Kürzel
cli-hotkey-set = Das Kürzel eines Eintrags ändern, mit --action auch, was er tut
cli-hotkey-remove = Einen Eintrag entfernen
cli-hotkey-action = Was er tut: toggle-pc, next-host, prev-host, select-pc1, select-pc2, select-host1 bis select-host4, next-profile, prev-profile, select-profile0 bis select-profile3, other-port
cli-hotkey-new-action = Was er von nun an tut (wie bei add)
cli-hotkey-spec = Das Kürzel: double:scrolllock, double:rctrl:noswallow, ctrl+alt+1, f13, none; oder learn, damit der KVM es von den nächsten Tasten auf seiner Tastatur lernt
cli-hotkey-entry = Die Nummer des Eintrags in der Liste (1–16)
cli-hotkeys-none = Keine Tastenkürzel.
cli-hotkeys-full = alle { $max } Einträge der Liste sind belegt: zuerst einen entfernen
cli-hotkey-no-entry = es gibt keinen Eintrag { $n }: die Liste hat die Einträge 1 bis { $max }
cli-hotkey-unused = Eintrag { $n } ist unbenutzt: mit --action eine Aktion geben, oder add verwenden
cli-hotkey-removed = Eintrag { $n } entfernt.
cli-config = Einstellungen lesen und ändern
cli-identify = Die LEDs des KVM blinken lassen
cli-update = Firmware installieren: auf eine Platine, die im Bootloader am Anschluss PWR/SERVICE wartet, falls es eine gibt, sonst über einen PC-Anschluss die des RP2354B (verlangt einen Druck auf die Taste am KVM), danach die des { -wireless(case: "prefix") }-Moduls
cli-reboot = Den KVM neu starten, oder einen Chip in seinen Bootloader versetzen
cli-display = Monitore, deren Eingang dieser Computer per DDC/CI umschalten kann (kein KVM nötig)
cli-box = Umschaltboxen: die vom KVM gesteuerten und die am USB dieses Computers (dafür ist kein KVM nötig)
cli-box-list = Die Boxen auflisten, mit dem Eingang, den jede zeigt, und dem Host jedes Eingangs
cli-box-select = Eine Box auf einen Eingang schalten
cli-box-which = Die Box: ihre Nummer in der Liste (1, 2, …) oder usb1, usb2, … für eine am USB dieses Computers
cli-box-input = a, b, c oder none
cli-box-identify = Die LED einer Box blinken lassen
cli-box-set = Festlegen, welcher Host an welchem Eingang einer Box ist
cli-box-inputs = Die Hosts an den Eingängen A, B und C, durch Kommas getrennt (pc1–pc4, host1–host4, none)
cli-box-no-retrain = Beim Umschalten die Videoverbindung nicht neu trainieren
cli-power-cmd = Woher der KVM seinen Strom bezieht und welchen rückseitigen Anschluss er bevorzugt
cli-power-show = Die Stromquelle und die Versorgung jedes PC-Anschlusses anzeigen
cli-power-prefer = Einen rückseitigen Anschluss als Stromquelle bevorzugen (ein anderer übernimmt, wenn er keinen Strom hat)
cli-power-prefer-which = auto, pc1, pc2, pc3 oder pc4
cli-display-list = Die Monitore, der Eingang, den jeder zeigt, und die Eingänge, die er bietet (Standard; dauert ein paar Sekunden)
cli-display-input = Einen Monitor auf einen Eingang schalten, z. B. display input XYZ-1A2B-1234 0x11 (IDs aus display list)
cli-hosts-list = Die vier Host-Plätze: Name, Zustand, Verhalten
cli-hosts-pair = Den KVM 60 s lang als „{ -product }“ sichtbar machen; dann am PC, Tablet oder Telefon koppeln. Zeigt der Host sechs Ziffern, diese auf der Tastatur am KVM eingeben und Enter drücken (oder passkey verwenden)
cli-hosts-pair-stop = stop schließt die Kopplung vorzeitig
cli-hosts-passkey = Die sechs Ziffern, die ein koppelnder Host zeigt, wenn die Tastatur am KVM nicht zur Hand ist
cli-hosts-forget = Die Kopplung eines Hosts aufheben: Platz 1-4, oder all
cli-hosts-name = Einen Host-Platz benennen (leer: „Host n“)
cli-hosts-policy = stay: der Host bleibt verbunden, und der Wechsel zu ihm ist sofort. on-select: nur verbunden, solange er gewählt ist (für Telefone und Tablets, die ihre Bildschirmtastatur ausblenden, solange eine Tastatur verbunden ist)
cli-port-redetect = Das Gerät neu erkennen (nötig nach dem Tausch eines Geräts an einem durchgereichten Anschluss)
cli-config-get = Eine Einstellung zeigen, oder alle
cli-config-set = Eine Einstellung ändern (Namen und aktuelle Werte zeigt config get)
cli-config-save = Die Einstellungen jetzt in den Flash des KVM schreiben (sonst 5 s nach der letzten Änderung)
cli-config-reset = Zurück auf Werkseinstellungen (die Software-Sperren bleiben)
cli-target-next = Das nächste Ziel in der Reihenfolge der Rückseite (PC1, PC3, PC4, PC2, soweit die Platine sie hat), dann jeder verbundene { -wireless(case: "prefix") }-Host
cli-target-toggle = Der Host, der die Eingabe vor dem aktiven hatte
cli-target-prev = Das vorige Ziel, in derselben Reihenfolge wie next
cli-reboot-at32-retry = Den AT32F405 bis zu 5 weitere Programmierversuche geben, dann neu starten

## odkvmctl: Ausgabe

cli-port-auto = automatisch: { $why }
cli-port-set-to = eingestellt auf { $mode }: { $why }
cli-status-head = { -product } ({ $device }): Firmware { $firmware }, AT32 { $at1 } / { $at2 }, Hardware { $hardware }, Seriennummer { $serial }
cli-module-firmware = { -wireless(case: "prefix") }-Modul: Firmware { $version }
cli-module-state = { -wireless(case: "prefix") }-Modul: { $state }
cli-module-port = { -wireless(case: "prefix") }-Modul: eine ESP32-Platine am { $port }
cli-module-update-hint = das { -wireless(case: "prefix") }-Modul braucht ein Update: { $command }
cli-waiting-for-kvm = Warte, bis der KVM neu gestartet ist…
cli-kvm-not-back = der KVM ist nicht innerhalb von 90 s mit der neuen Firmware zurückgekommen
cli-active-host = Aktiv: { -wireless(case: "prefix") }-Host { $slot } „{ $host }“ (Heim-PC { $pc })
cli-active = Aktiv: { $target }
cli-this-computer = dieser Computer ist { $pc }
cli-profile-line = Profil: { $n } ({ $name })
cli-host-slot = Host { $slot }
cli-pairing-open = { -wireless(case: "prefix") }-Kopplung ist offen (noch { $seconds } s)
cli-passkey-waits = ein koppelnder Host wartet auf seinen Code: auf der Tastatur am KVM eingeben, dann Enter
cli-supply-sags = 5 V sinken ab
cli-supply-low = 5 V zu niedrig
cli-power = Strom: { $power }
cli-selftest = Selbsttest: { $result }
cli-try-again = erneut versuchen: { $command }, oder die Taste am KVM beim Einschalten gedrückt halten
cli-ports = Anschlüsse:
cli-switching-disabled = Umschalten per Software ist ausgeschaltet
cli-config-disabled = Konfiguration per Software ist ausgeschaltet
cli-locked = Am Gerät gesperrt: { $what }
cli-host-ready = verbunden, { $ms } ms
cli-profiles-in-use = { $count } von { $max } in Gebrauch: odkvmctl config set profiles <1-{ $max }>
cli-no-profile = kein Profil '{ $which }': eine Zahl von 0 bis { $last } oder ein Name
cli-learn-sim = die Tastatur des simulierten KVM lässt sich nicht von hier drücken: „Lernen“ in `opendyn-kvm --sim` versuchen
cli-learn-press = Das neue Kürzel innerhalb von { $seconds } s auf der Tastatur am KVM drücken. Die Tasten erreichen solange keinen PC.
cli-nothing-changed-why = { $why }: nichts geändert
cli-use-it-for = Für { $name } verwenden? [j/N]
cli-turn-it-off = Ausschalten? [j/N]
## Wörter außer y und yes, die eine [j/N]-Frage mit ja beantworten, durch Kommas getrennt.
cli-yes-words = j, ja
cli-readings = { $count } Messwerte: { $verdict }
cli-ev-back-on-pc = Eingabe wieder bei einem PC
cli-ev-host-active = gewechselt zu { -wireless(case: "prefix") }-Host { $slot }
cli-ev-pairing-changed = { -wireless(case: "prefix") }-Kopplung geändert
cli-ev-host-changed = { -wireless(case: "prefix") }-Host { $slot } geändert
cli-no-monitors = keine Monitore gefunden
cli-board-degraded = Die Platine ließ sich nicht sicher erkennen: PC3 und PC4 sind aus. Siehe die Diagnose.
cli-no-boxes = keine Umschaltboxen gefunden
cli-no-box = keine Box '{ $which }': siehe odkvmctl box list
cli-box-no-input = die Box hat diesen Eingang nicht
cli-box-not-saved = die Einstellungen der Box ließen sich nicht speichern
cli-box-slots-full = der KVM hält schon Einstellungen für acht Boxen: eine mit config set boxN free freigeben
cli-power-prefer-no = diese Platine hat erst ab 0.21.0 einen Stromeingang je PC-Anschluss
cli-power-prefers = Bevorzugte Stromquelle: { $which }
power-prefer-auto = automatisch
box-no-video = kein Videoumschalter
box-monitor-on = Monitor da
box-monitor-off = kein Monitor
box-video = Eingang { $input } · { $monitor } · { $inputs }
box-at-rear = am Anschluss von { $pc }
box-at-front = am { $port }
box-at-usb = am USB dieses Computers, Hop { $hop }
box-place = { $at }, Hop { $hop }
cli-inputs = Eingänge: { $inputs }
cli-input-number = Eingang '{ $value }': eine Zahl wie 0x11 oder 17
cli-no-interface = keine { -product }-Steuerschnittstelle gefunden
cli-connecting = Verbindung zum KVM
cli-watching = beobachte { $device } (Strg+C beendet)
cli-no-module = dieser KVM hat kein { -wireless(case: "prefix") }-Modul
cli-update-no-module = Kein { -wireless(case: "prefix") }-Modul: sonst nichts zu aktualisieren.
cli-module-current = Das { -wireless(case: "prefix") }-Modul hat diese Firmware schon.
cli-module-up = { -wireless(case: "prefix") }-Modul läuft: Firmware { $version }
cli-module-not-up = das { -wireless(case: "prefix") }-Modul ist nicht hochgekommen ({ $state })
cli-no-host-in-slot = auf diesem Platz ist kein Host gekoppelt
cli-no-module-boards = dieser KVM hat kein { -wireless(case: "prefix") }-Modul (Platinen ab 0.16.0 können eines tragen)
cli-pair-usage = '{ $value }': `wireless pair` oder `wireless pair stop` verwenden
cli-pairing-opened = Die Kopplung ist { $seconds } s offen: „{ -product }“ am PC, Tablet oder Telefon koppeln.
cli-pairing-digits = Zeigt er sechs Ziffern, diese auf der Tastatur am KVM eingeben und Enter drücken.
cli-six-digits = die sechs Ziffern, die der Host zeigt
cli-no-passkey-wanted = kein Host wartet auf einen Code
cli-slot-or-all = Platz 1-4 oder all
cli-slot = Platz 1-4
cli-no-profiles = diese Firmware hat keine Profile
cli-profile-not-in-use = Profil { $n } ist nicht in Gebrauch: odkvmctl config set profiles { $count }
cli-missing-value = Profil { $setting }: der Wert fehlt
cli-nothing-changed = Nichts geändert.
cli-unknown-setting = unbekannte Einstellung '{ $name }'
cli-press-key-within = Zum Bestätigen innerhalb von { $seconds } s die Taste am KVM drücken…
cli-saved = gespeichert
cli-factory-restored = Werkseinstellungen wiederhergestellt
cli-reading = lese { $file }
cli-firmware-for = Firmware { $version } für Hardware { $major }.x
cli-update-file = Die Firmware: Ordner eines Release, kvm-rp2354.bin oder eine .uf2 (Standard: die mit diesem Programm gelieferte Firmware)
cli-update-module = Nur die Firmware des { -wireless(case: "prefix") }-Moduls (die kvm-module-*.bin des KVM-Release), was immer es jetzt hat
cli-boot-no-drive = Laufwerk nicht eingehängt
cli-no-firmware = keine Firmware angegeben, und keine mit diesem Programm geliefert
cli-no-kvm-anywhere = kein { -product } an einem PC-Anschluss, und keiner im Bootloader am Anschluss PWR/SERVICE
cli-boot-several = mehrere Platinen im Bootloader: eine nach der anderen anschließen
cli-boot-unknown = Ohne das kann odkvmctl einen KVM nicht von einer neuen Platine unterscheiden. kvm-rp2354.uf2 (ein KVM mit Firmware) oder kvm-first.uf2 (eine neue Platine) selbst auf sein Laufwerk RP2350 kopieren.

## Bildschirmsprung (der Name der Funktion ist der Term -hop)

page-screens = { -hop }
switch-source-edge = der Zeiger hat einen Bildschirmrand überquert
switch-source-box = die Taste einer Umschaltbox
hop-line = { -hop }: { $state }
hop-state-off = in diesem Profil aus
hop-state-active = an
hop-state-no-absolute = braucht den absoluten Zeiger
hop-state-not-normalized = braucht den Mausanschluss im Modus Normalisiert
hop-state-no-screens = der aktive Computer hat keinen Bildschirm in der Anordnung dieses Profils
hop-state-boot-protocol = aus, solange der PC im Firmware-Setup ist
accel-flat = Linear (nur Geschwindigkeit)
accel-precision = Präzisionskurve wie unter Windows
accel-adaptive = Adaptiv wie unter Linux
mapping-desktop = Über alle seine Bildschirme (Linux)
mapping-main-screen = Nur auf seinem Hauptbildschirm (Windows)
units-physical = physische Pixel (Windows, X11)
units-logical = logische Pixel (Wayland)
bt-pointer-absolute = Absolut (genau)
bt-pointer-relative = Relativ (für Systeme ohne absoluten Zeiger)
parse-screen = '{ $value }': ein Bildschirm wird pc1 2560x1440 150% at 1920,0 desk 0,0 geschrieben (pc1, pc2 oder host1–host4 für einen { -wireless(case: "prefix") }-Host; Skalierung und Positionen dürfen fehlen; mit no-hop geht der Zeiger nicht darauf, mit fixed bleibt seine Stelle auf seinem Computer), oder off
parse-range = '{ $value }': eine Zahl von { $min } bis { $max }
screens-none-found = keine Bildschirme gefunden
screens-xrandr-missing = xrandr lässt sich nicht starten, um die Bildschirme aufzulisten ({ $error })
screens-xrandr-failed = xrandr konnte die Bildschirme nicht auflisten: { $error }
screens-macos-failed = macOS konnte die Bildschirme nicht auflisten
screens-unsupported-os = Bildschirme finden geht nur unter Windows, macOS und Linux
profile-hop = Sprung
profile-hop-hover = { -hop } in diesem Profil (eigene Seite)
hop-what = Der KVM bewegt den Zeiger selbst, über die unten angeordneten Bildschirme. Wird er über einen Rand auf den Bildschirm eines anderen Computers geschoben (des anderen PCs oder eines { -wireless(case: "prefix") }-Hosts), schaltet der KVM auf diesen um, samt Tastatur.
hop-turn-on-absolute = Absoluten Zeiger einschalten
hop-mouse-normalized = Mausanschluss in diesem Profil normalisiert betreiben
hop-in-profiles = Anordnung in jedem Profil
hop-profile-active = { $name } (aktiv)
hop-absolute-pointer = Absoluter Zeiger an der Maus des KVM
hop-absolute-pointer-note = Der { -hop } braucht ihn. Ein- oder Ausschalten lässt beide PCs die Geräte des KVM einmal neu erkennen.
hop-arrangement = Anordnung
hop-arrangement-note = Die Bildschirme dorthin ziehen, wo sie stehen. Der Zeiger wechselt, wo zwei Bildschirme aneinanderstoßen, und springt über eine Lücke dazwischen; ein Rand ohne Nachbarn hält ihn auf.
hop-overlap = Einige Bildschirme überlappen sich: zwischen ihnen kann der Zeiger nicht wechseln. Ein Monitor an beiden PCs: auf dem PC, der ihn nicht zeigt, den { -hop } für ihn ausschalten und ihn auf den Bildschirm des anderen PCs legen.
hop-add-screen = Bildschirm für { $pc } hinzufügen
hop-detect = Bildschirme von { $pc } erkennen
hop-detect-hover = Die Bildschirme dieses Computers, mit Auflösung, Skalierung und Lage in seinen Anzeigeeinstellungen
hop-remove-screen = Entfernen
hop-draft = Noch nicht übernommen: Der KVM behält seine Anordnung, bis Sie übernehmen.
hop-applying = Übernommen: Warten auf die Bestätigung des KVM. Lehnt er ab, bleiben die Änderungen hier für einen neuen Versuch.
hop-apply = Übernehmen
hop-discard = Änderungen verwerfen
hop-mapping-of = { $pc } bildet den Zeiger ab
hop-units-of = Einheiten der Anzeigeeinstellungen von { $pc }
hop-arrangement-none = keine (aus)
hop-arrangement-in-use = { $name } (in Gebrauch)
hop-arrangement-name = Name
hop-bt-pointer-of = Zeiger von { $host }
hop-bt-pointer-note = Ein { -wireless(case: "prefix") }-Host bekommt wie die PCs einen absoluten Zeiger: sein Mauszeiger steht genau dort, wo der Zeiger des KVM ist. Ein System, das keinen absoluten Zeiger nimmt (manche Tablets und Telefone), braucht „Relativ“: Der KVM schiebt seinen Mauszeiger in die linke obere Ecke, wenn der Zeiger auf ihn kommt, und bewegt ihn von dort aus. Der Host beschleunigt diese Bewegung, daher weicht sein Mauszeiger vom Zeiger des KVM ab, bis er gegen einen Rand geschoben wird.
hop-mapping-note = Windows legt einen absoluten Zeiger nur auf seinen Hauptbildschirm. Seine anderen Bildschirme erreicht der KVM, indem er den Mauszeiger wie eine Maus dorthin bewegt, und Windows beschleunigt das: für genaue Ränder auf so einem PC „Zeigerbeschleunigung verbessern“ ausschalten oder { -product } dort laufen lassen, das den Mauszeiger dann selbst dorthin setzt.
hop-mapping-windows = Auf diesem Computer läuft Windows, das den absoluten Zeiger nur auf seinen Hauptbildschirm legt: über alle Bildschirme landet der Zeiger an der falschen Stelle, und die anderen Bildschirme sind nicht erreichbar. Wählen Sie „Nur auf seinem Hauptbildschirm (Windows)“.
hop-place-cursor-windows = Den Mauszeiger von dieser App aus auf die anderen Bildschirme dieses Computers setzen
hop-place-cursor-macos = Den Mauszeiger von dieser App aus auf alle Bildschirme dieses Computers setzen
hop-place-cursor-hover = Optional: Der Mauszeiger landet genau dort, wo der Zeiger des KVM ist, gleich wie das System Bewegungen beschleunigt. Ohne diese App oder wenn dies aus ist, nutzt der KVM seinen absoluten Zeiger und, wo der nicht hinreicht, relative Bewegung.
hop-place-placing = Der Mauszeiger wird gesetzt.
hop-place-no-kvm = Kein Setzen: kein KVM antwortet.
hop-place-mismatch = Keine Platzierung: die Firmware des KVM hat eine andere Version als dieses Programm.
hop-place-not-allowed = Noch kein Setzen: macOS lässt diese App den Mauszeiger bewegen, sobald sie unter Systemeinstellungen, Datenschutz & Sicherheit, Bedienungshilfen erlaubt ist.
hop-place-allow = Erlauben …
hop-place-other-desktop = Gerade kein Setzen: Die Anmeldung, der Sperrbildschirm oder eine Administratorabfrage hat die Eingabe. Der KVM bewegt den Zeiger solange auf seine eigene Art.
hop-place-refused = Gerade kein Setzen: Windows hat abgelehnt (ein Fenster eines Administrators im Vordergrund?). Der KVM bewegt den Zeiger solange auf seine eigene Art und fragt gleich wieder.
hop-no-screens = Noch keine Bildschirme: für jeden Computer einen hinzufügen.
hop-main-screen = Hauptbildschirm
hop-screen-hover = Klicken zum Bearbeiten (erneut klicken für einen Bildschirm darunter), ziehen zum Verschieben
hop-screen-pc = Computer
hop-screen-resolution = Auflösung
hop-screen-scale = Skalierung
hop-screen-desk = Lage auf seinem Computer
hop-screen-at = Lage hier
hop-screen-used = Der { -hop } geht darauf
hop-screen-used-note = Aus für einen Monitor an beiden PCs, der den anderen zeigt: ihn auf dessen Bildschirm legen. Sein PC zählt ihn weiterhin, sodass der Zeiger auf seinen anderen Bildschirmen an der richtigen Stelle landet.
hop-screen-off-short = ohne { -hop }
hop-screen-desk-note = Wo der Bildschirm in den Anzeigeeinstellungen seines Computers liegt, in dessen Pixeln (logischen auf einem Wayland-Desktop). Unter Windows liegt der Hauptbildschirm bei 0, 0.
hop-detected = { $count ->
    [one] { $pc } hat jetzt 1 Bildschirm, wie dieser Computer.
   *[other] { $pc } hat jetzt { $count } Bildschirme, wie dieser Computer.
} { $pc } bildet den Zeiger ab: { $mapping }.
hop-pointer = Zeiger
hop-accel = Beschleunigung
hop-speed = Geschwindigkeit
hop-resistance = Randwiderstand
hop-corner = Ecken
hop-pointer-note = Die Computer beschleunigen einen absoluten Zeiger nicht, also tut es der KVM. Der Randwiderstand ist, wie weit der Zeiger gegen einen Rand geschoben werden muss, bevor er zu einem anderen Computer wechselt; die Ecken sind, wie weit von jedem Ende dieses Rands er nie wechselt, damit die Ecken leicht zu treffen bleiben. Beim Ziehen wechselt er nie.
cli-screens = Bildschirmsprung: die Anordnungen der Bildschirme der Computer und wie sich der Zeiger bewegt
cli-screens-list = Anordnungen und Zeigereinstellungen anzeigen
cli-screens-detect = Die Bildschirme dieses Computers in die Anordnung übernehmen
cli-screens-which-pc = der KVM sagt nicht, welcher PC dieser Computer ist (Simulator oder Service-Anschluss): die Bildschirme stattdessen mit odkvmctl config set arrangement0-screen0 … einstellen
cli-hop-mapping = { $pc } bildet den Zeiger ab: { $mapping }
cli-hop-units = Die Anzeigeeinstellungen von { $pc } zählen in { $units }
cli-hop-pointer = Zeiger: { $accel }, Geschwindigkeit { $speed }, Randwiderstand { $resistance } px, Ecken { $corner } px
cli-screens-arrangement = Die Anordnung, als Nummer (0–3) oder Name; ohne Angabe die des aktiven Profils
cli-no-arrangement = keine Anordnung '{ $which }': eine Zahl von 0 bis 3 oder ein Name
cli-arrangement-unused = in keinem Profil
cli-arrangement-used = in { $profiles }
cli-hop-bt-pointer = Zeiger von { $host }: { $pointer }
cli-profile-no-hop = kein { -hop }
cli-profile-hop = { -hop }: { $name }
hop-out-of-date = Die Anzeigeeinstellungen dieses Computers weichen von der Kopie seiner Bildschirme im KVM ab; deshalb landet der Zeiger hier an der falschen Stelle: seine Bildschirme neu erkennen.
cli-hop-out-of-date = { hop-out-of-date } (odkvmctl screens detect)

## Wireless devices (keyboards, mice paired with the module) and where each device's input goes

mode-off = Aus (die Eingaben gehen nirgendwohin)
route-follow = Folgt dem aktiven Host
route-pin = Fest an { $host }
device-wireless-n = { -wireless(case: "prefix") }-Gerät { $n }
device-kind-keyboard = Tastatur
device-kind-mouse = Maus
device-kind-gamepad = Gamecontroller
device-kind-pen = Stift
device-kind-touchpad = Touchpad
device-kind-presenter = Presenter
device-kind-other = Eingabegerät
device-pairing-connecting = Verbindet…
device-pairing-pairing = Koppelt…
device-pairing-reading = Liest, was es meldet…
device-pairing-paired = Gekoppelt
device-pairing-failed = Koppeln fehlgeschlagen: das Gerät nahe am KVM in den Kopplungsmodus bringen und es noch einmal versuchen
parse-profile-routes = '{ $value }': acht Zuordnungen in derselben Reihenfolge, je follow, pc1, pc2 oder host1–host4
cli-device = { -wireless(case: "prefix") }-Geräte (Tastaturen, Mäuse) an KVMs mit dem Modul: auflisten (Standard), eines suchen und koppeln, eines entfernen, Modus oder Zuordnung setzen
cli-keymap = Keymaps: anzeigen, festlegen, was ein Bedienelement oder eine Achse tut, Bedienelemente lernen, einem Profil eine Keymap geben
cli-keymap-show = Was eine Keymap (0–3; ohne Angabe alle) anders macht als eine frische, und welche Profile sie nutzen
cli-keymap-set = Festlegen, was ein Bedienelement auf einer Ebene einer Keymap tut: <Keymap 0–3> <Ebene 0–7> <Bedienelement> <Keycode>
cli-keymap-axis = Festlegen, was eine Achse auf einer Ebene einer Keymap tut
cli-keymap-axis-input = mouse-x, mouse-y, wheel, pan, x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-keymap-axis-target = trans, none, mouse-x, mouse-y, wheel, pan, buttons, pad-x … pad-dial
cli-keymap-axis-deadzone = Totzone, in Prozent des vollen Ausschlags
cli-keymap-axis-param = Stick auf Maus: Schritte je 8 ms bei vollem Ausschlag; Maus auf Stick: wie schnell er zurückfedert (256stel je 8 ms, 0: gar nicht); auf Tasten: die Schwelle (256stel)
cli-keymap-learn = Die Bedienelemente der normalisierten Geräte beim Benutzen ausgeben, einige Sekunden lang
cli-keymap-use = Einem Profil (0–7) eine Keymap (0–3) oder keine geben
cli-keymap-range = Keymaps sind 0–3, Ebenen 0–7
cli-keymap-title = Keymap { $keymap } (genutzt von: { $profiles })
cli-keymap-unused = keinem Profil
cli-keymap-entry = Ebene { $layer }: { $control } → { $keycode }
cli-keymap-axis-entry = Ebene { $layer }: { $axis } → { $target } × { $scale }
cli-keymap-fresh = wie frisch: jedes Bedienelement tut, was draufsteht
cli-keymap-learning = Die Bedienelemente benutzen, deren Namen du wissen willst ({ $seconds } s) …
cli-keymap-used = Profil { $profile } nutzt Keymap { $keymap }.
cli-control-down = gedrückt
cli-control-up = losgelassen
cli-ev-control = Bedienelement { $control } { $state }
cli-ev-axis = Achse { $axis }: { $value }
cli-calibrate = Die Achsen eines Gamepads: ihre Kalibrierung anzeigen, messen, festlegen oder zurücksetzen
cli-calibrate-device = keyboard, mouse, other, wireless1 … wireless4
cli-calibrate-show = Minimum, Mitte, Maximum und Totzone jeder Achse
cli-calibrate-set = Eine Achse festlegen: Minimum, Mitte, Maximum (−32767 … 32767) und Totzone (256stel)
cli-calibrate-measure = Messen: jeden Stick und Trigger bis zum Anschlag bewegen, dann loslassen
cli-calibrate-reset = Zurück auf unkalibriert
cli-calibrate-not-pad = nur die Achsen eines Gamepads werden kalibriert (x … accelerator)
cli-calibrate-move = Jeden Stick und Trigger bis zum Anschlag bewegen ({ $seconds } s) …
cli-calibrate-let-go = Alles loslassen …
cli-calibration = { $axis }: { $min } … { $centre } … { $max }, Totzone { $deadzone }
cli-monitor = Die Rohberichte eines Geräts, wie sie sich ändern, und die Felder, die sein Deskriptor deklariert: um die Bits zu finden, die eine Feld-Überschreibung lesen soll
cli-monitor-iface = Schnittstelle { $iface }: { $fields } Felder
cli-monitor-field = Bericht { $id }, Bit { $bit }: { $count } × { $bits } Bits, Usage { $usage }
cli-monitor-start = Das Gerät benutzen ({ $seconds } s); geänderte Bytes sind mit * markiert …
cli-monitor-report = { $iface }: { $bytes }
cli-field = Die Feld-Überschreibungen eines Geräts: Bits seiner Berichte, als Gamepad-Tasten oder -Achsen gelesen
cli-field-list = Die Feld-Überschreibungen des Geräts
cli-field-set = Bits zum Bedienelement machen: <n 0–7> <Schnittstelle> <Bericht-ID (0: keine)> <erstes Bit nach der Bericht-ID> <Bits 1–16> <Ziel>
cli-field-target = pad1–pad32 oder eine Achse: x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-field-remove = Eine Feld-Überschreibung entfernen
cli-field-entry = { $n }: Schnittstelle { $iface }, Bericht { $id }, { $bits } Bits ab Bit { $bit } → { $target } { $flags }
cli-field-target-bad = '{ $value }': kein Ziel (pad1–pad32 oder eine Achse: x, y, z, rx, ry, rz, slider, dial, brake, accelerator)
cli-outputs = Was jeder Host angeboten bekommt und genommen hat: Tastatur, Maus, Medientasten, absoluter Zeiger, Gamepad
cli-outputs-none = { $host }: nichts (nicht eingerichtet)
cli-outputs-all = { $host }: { $outputs }
cli-outputs-idle = { $host }: nimmt gerade nichts (angeboten: { $outputs })
cli-outputs-some = { $host }: { $taken }; nicht genommen: { $left }
cli-layout = Das Tastaturlayout jedes Hosts, über das Makrotext getippt wird (und dessen Beschriftung das Tastaturbild der App zeigt)
cli-layout-host = pc1, pc2, host1 … host4
cli-layout-name = us, gb, de, ch, fr, es, it, pt, no, se, dk, jp, br
cli-layout-entry = { $host }: { $layout }
cli-device-map-which = keyboard, mouse, other, wireless1 … wireless4 oder der Platz 1–4 eines { -wireless(case: "prefix") }-Geräts
cli-device-map-iface = Schnittstelle { $iface }:
cli-keymap-fallback = Einem Profil (0–7) eine Keymap (0–3) für einen Host geben, der kein Gamepad nimmt, oder keine
cli-keymap-fallback-used = Wo das Gamepad nicht hinkann, nutzt Profil { $profile } Keymap { $keymap }.
cli-keymap-macro = Die Makros: anzeigen oder eines festlegen: <n 0–15> <Schritt> … (none: leer)
cli-keymap-macro-steps = text:hallo, tap:ctrl+c, down:shift, up:shift, delay:100 (Keycodes wie bei keymap set)
cli-keymap-dance = Die Tap-Dances: anzeigen oder einen festlegen: <n 0–31> <Tippen> [<Halten> [<doppelt Tippen> [<Tippen und Halten>]]]
cli-keymap-dance-term = Seine Tipp-Zeit in ms (0: die der Einstellung)
cli-keymap-combo = Die Kombinationen: anzeigen oder eine festlegen: <n 0–31> <Keycodes> <Ausgabe>
cli-keymap-combo-keys = Bis zu vier Keycodes, durch Kommas getrennt (pad1,pad2), oder none
cli-combo-keys = Eine Kombination hat ein bis vier Keycodes, durch Kommas getrennt
cli-keymap-override = Die Tastenersetzungen: anzeigen oder eine festlegen: <n 0–31> <Auslöser> <Ersatz>
cli-keymap-override-mods = Modifikatoren, die gehalten sein müssen (ctrl+shift)
cli-keymap-override-negative = Modifikatoren, die nicht gehalten sein dürfen
cli-keymap-override-suppress = Modifikatoren, die beim Ersetzen zurückgehalten werden
cli-keymap-override-layers = Die Ebenen, auf denen sie wirkt, durch Kommas getrennt (Standard: alle)
cli-keymap-off = Ausgeschaltet speichern
cli-keymap-repeat = Die Alternate-Repeat-Tasten: anzeigen oder eine festlegen: <n 0–31> <Keycode> <Alternative>
cli-keymap-repeat-mods = Modifikatoren, die sie erlaubt
cli-keymap-setting = Die QMK-Einstellungen der Keymaps: anzeigen oder eine festlegen: <Name> <Wert>
cli-macro-entry = Makro { $n }: { $steps }
cli-macro-empty = Makro { $n }: leer
cli-macro-range = Makros sind 0–{ $max }
cli-macro-too-long = die Makros passen nicht in ihre 2 KB (oder ein Textschritt hat ein Zeichen außerhalb von ASCII)
cli-dance-entry = Tap-Dance { $n }: Tippen { $tap }, Halten { $hold }, doppelt Tippen { $double }, Tippen und Halten { $taphold }, Zeit { $term } ms
cli-combo-entry = Kombination { $n }: { $keys } → { $output }
cli-override-entry = Tastenersetzung { $n }: { $mods }+{ $trigger } → { $replacement } ({ $state })
cli-repeat-entry = Alternate Repeat { $n }: { $keycode } → { $alt } ({ $state })
cli-entry-on = ein
cli-entry-off = aus
cli-setting-entry = { $name } = { $value }
cli-device-list = Die vier Geräteplätze: Zustand, Name, Adresse; während der Suche die gefundenen Geräte
cli-device-scan = 60 s lang nach Geräten zum Koppeln suchen und sie auflisten, sobald sie auftauchen (das Gerät in den Kopplungsmodus bringen)
cli-device-scan-stop = stop beendet die Suche vorzeitig
cli-device-pair = Ein gefundenes Gerät koppeln: seine Nummer in der Liste oder seine Adresse
cli-device-forget = Die Kopplung eines Geräts aufheben: Platz 1-4, oder all
cli-device-log = Das jüngste Protokoll des Funkmoduls anzeigen, wie der KVM es aufbewahrt: Verbindungen, Kopplung, warum ein Gerät getrennt wurde
cli-device-log-empty = Der KVM hat noch keine Zeilen aus dem Protokoll des Moduls.
cli-device-map = Die Report-Map anzeigen, die der KVM für Platz 1-4 hat, und was sein Parser daraus liest
cli-device-map-none = Der KVM hat für diesen Platz keine Report-Map (kein Gerät gekoppelt, oder seine Map noch nicht gelesen).
cli-device-map-bytes = Report-Map, { $bytes } Bytes:
cli-device-map-ok = Der KVM liest sie: { $fields } Felder.
cli-device-map-incomplete = Der KVM liest einen Teil davon: { $fields } Felder; der Rest ist mehr, als er fasst.
cli-device-map-error = Der KVM kann sie nicht lesen: { $error }.
cli-route = follow (der aktive Host) oder fest an einen: pc1, pc2, host1-host4
cli-profile-route = Für ein Gerät auch seine Zuordnung: follow, pc1, pc2, host1-host4
cli-ev-devices-changed = { -wireless(case: "prefix") }-Geräte: Suche oder Kopplung geändert
cli-ev-device-changed = { -wireless(case: "prefix") }-Gerät { $slot } geändert
cli-pinned = fest
cli-device-slot = Gerät { $slot }
cli-device-ready = verbunden
cli-battery = Akku { $percent } %
cli-scan-open = Sucht Geräte: noch { $seconds } s, { $found } gefunden
cli-scan-usage = '{ $value }': `device scan` oder `device scan stop` verwenden
cli-scan-started = Sucht { $seconds } s lang { -wireless(case: "prefix") }-Geräte: das Gerät nahe am KVM in den Kopplungsmodus bringen. Strg-C lässt den KVM weitersuchen.
cli-scan-ended = Suche beendet. Eines mit `odkvmctl device pair <Nummer>` koppeln.
cli-device-not-found = kein Gerät „{ $which }“ gefunden: `odkvmctl device scan` listet sie auf
device-passkey = { $passkey } auf der Tastatur eingeben, dann Enter drücken.
make-active = Aktiv machen
device = Gerät
routing = Eingaben gehen an
port-module-short = das { -wireless(case: "prefix") }-Modul
pair-new-device = Ein Gerät koppeln
pair-device-note = Sucht eine Minute lang nach Tastaturen und Mäusen. Das Gerät nahe am KVM in den Kopplungsmodus bringen; es erscheint unten. Eine Tastatur, die danach fragt, bekommt sechs Ziffern zum Eintippen, dann Enter.
look-for-devices = Geräte suchen
looking = Sucht · { $seconds } s
found-none = Noch nichts gefunden
device-slots-full = Zuerst ein Gerät entfernen: alle vier Plätze sind belegt
devices = Geräte
devices-note = Gekoppelte Geräte sind Geräte des KVM wie die an den Anschlüssen vorne: ihr Modus und wohin ihre Eingaben gehen, stehen auf der Seite Anschlüsse, in jedem Profil. Ein fest zugeordnetes Gerät tippt in seinen Host, welcher auch aktiv ist.
device-away = nicht da
device-unsupported = nicht unterstützt
battery = Akku { $percent } %
forget-device-hover = Hebt die Kopplung auf. Um es wieder zu koppeln, das Gerät in den Kopplungsmodus bringen.
ev-device-paired = Gekoppelt: { $device } ({ -wireless(case: "prefix") }-Gerät { $slot })
ev-device-forgot = { -wireless(case: "prefix") }-Gerät { $device } entfernt

## Erasing every wireless pairing
bt-erase-title = Alle Kopplungen löschen
bt-erase-note = Vergisst alle Hosts und Geräte, die das Funkmodul gekoppelt hat, und alle Schlüssel, die es hält, und startet es neu: für den Fall, dass das Koppeln immer wieder scheitert oder ein Host sich koppelt und gleich wieder abfällt. Den KVM auch auf den Hosts und Geräten entfernen und sie dann neu koppeln.
bt-erase-button = Alle Kopplungen löschen…
bt-erase-really = Alle Hosts und Geräte müssen danach neu gekoppelt werden.
bt-erase-confirm = Löschen
cli-wireless-erase = Alle Hosts und Geräte vergessen, die das Funkmodul gekoppelt hat, und alle Schlüssel, die es hält, und es neu starten (wenn das Koppeln immer wieder scheitert)
cli-wireless-erased = Das Modul vergisst alle Kopplungen und startet neu. Den KVM auch auf den Hosts und Geräten entfernen und sie dann neu koppeln.
cli-hosts-allow = Einen { -wireless(case: "prefix") }-Host den KVM über das Modul steuern lassen, bestätigt mit der Taste am KVM: von einem PC aus mit dem Steckplatz des Hosts, auf dem Host selbst ohne
cli-hosts-allow-slot = der Steckplatz des Hosts (1–4); keiner: dieser Computer, der den KVM über die { -wireless(case: "prefix") }verbindung erreicht
cli-hosts-disallow = Der { -wireless(case: "prefix") }-Host in diesem Steckplatz darf den KVM nicht mehr steuern
cli-allow-needs-slot = dieser Computer erreicht den KVM über USB: den Steckplatz des { -wireless(case: "prefix") }-Hosts angeben (1–4)
cli-allowed-here = Dieser Computer darf den KVM jetzt über die { -wireless(case: "prefix") }verbindung steuern.
cli-host-allowed = { -wireless(case: "prefix") }-Host { $slot } darf den KVM jetzt steuern.
host-may-control = darf den KVM steuern
host-controls-now = seine Software ist verbunden
cli-this-computer-host = dieser Computer
cli-list-wireless = { -wireless }
module-adopt-note = Auf dieser ESP32-Platine läuft eine andere Firmware, deshalb lässt der KVM sie in Ruhe. Sie kann stattdessen das { -wireless(case: "prefix") }-Modul werden.
module-adopt = Zum { -wireless(case: "prefix") }-Modul machen…
module-adopt-really = Ihre Firmware wird durch die des { -wireless(case: "prefix") }-Moduls ersetzt.
module-adopt-confirm = Firmware ersetzen
cli-wireless-adopt = Die ESP32-Platine an einem Frontanschluss zum { -wireless(case: "prefix") }-Modul machen und dabei ihre Firmware ersetzen (eine Platine, die der KVM in Ruhe lässt, weil eine andere Firmware darauf läuft)
cli-wireless-adopt-port = Der Frontanschluss der Platine: keyboard, mouse oder other
cli-wireless-adopt-firmware = Der Release-Ordner mit der Firmware des Moduls (Vorgabe: der mit odkvmctl gelieferte)
cli-adopting = Die Platine am Anschluss { $port } wird das { -wireless(case: "prefix") }-Modul: warte auf sie in ihrem ROM…
cli-adopt-busy = dieser KVM hat schon ein { -wireless(case: "prefix") }-Modul
cli-adopt-empty = am Anschluss { $port } ist nichts
cli-adopt-not-taken = die Platine am Anschluss { $port } ist nicht das { -wireless(case: "prefix") }-Modul geworden ({ $state })

## Sicherungen der Einstellungen des KVM (software.md §9)
cli-backup = Die Einstellungen des KVM sichern: kvm-settings.json neben den Einstellungen der App und eine datierte Kopie in ihrem Ordner backups
cli-backup-folder = Nur die datierte Kopie schreiben, in diesen Ordner
cli-backup-sim = Der simulierte KVM: { $settings } Einstellungen, { $devices } Geräte mit Kalibrierung. Nichts wird geschrieben; --folder schreibt es dorthin.
cli-restore = Die Einstellungen des KVM aus einer Sicherung wiederherstellen
cli-restore-file = Die Sicherungsdatei; ohne sie eine aus dem Sicherungsordner wählen
cli-restore-unreadable = { $file } ist keine Sicherung der Einstellungen des KVM, oder sie ist beschädigt
cli-restore-confirm = Auf diesem KVM wiederherstellen? [j/N]
cli-restore-cancelled = Abgebrochen.
cli-restore-none = Noch keine Sicherungen: odkvmctl backup macht eine.
cli-restore-pick = Sicherungen, die neueste zuerst:
cli-restore-choose = Welche?
cli-update-backup = Die Einstellungen vor dem Update: { $file }
cli-update-no-backup = Keine Kopie der Einstellungen vor dem Update: { $reason }
backup-title = Sicherungen der Einstellungen des KVM
backup-note = Eine Kopie von allem, was der KVM speichert: Profile, Hotkeys, Belegungen und Makros, Bildschirmwechsel, die Kalibrierung der Geräte. Damit kommt alles nach einem Zurücksetzen oder auf einer anderen Platine zurück. Bluetooth-Kopplungen sind nicht darin.
backup-now = Jetzt sichern
backup-to-folder = Kopie anderswo speichern…
backup-sim-not-written = Der simulierte KVM: nichts geschrieben. In einen Ordner sichern, um seine Einstellungen zu behalten.
backup-written = Gespeichert als { $files }
backup-not-written = Die Sicherung konnte nicht geschrieben werden: { $reason }
backup-restore = Eine Sicherung wiederherstellen
backup-none = Noch keine Sicherungen: „Jetzt sichern“ macht die erste.
backup-open = Aus einer Datei wiederherstellen…
backup-unreadable = Diese Datei ist keine Sicherung der Einstellungen des KVM, oder sie ist beschädigt.
backup-format = Diese Sicherung hat das Format { $format }, das diese Version nicht lesen kann. Nichts wurde wiederhergestellt.
backup-no-kvm = Diese Sicherung sagt nicht, von welchem KVM sie stammt. Nichts wurde wiederhergestellt.
backup-made = Erstellt { $date }, Firmware { $fw } auf Hardware { $board }
backup-made-why = { $reason }, auf dem Computer { $computer }
backup-reason-manual = Auf Wunsch
backup-reason-before-restore = Vor einer Wiederherstellung
backup-reason-before-flash = Vor einem Firmware-Update
backup-other-kvm = Sie stammt von einem anderen KVM (Seriennummer { $serial }): nach einem Platinenwechsel in Ordnung, aber erst bestätigen.
backup-confirm = Trotzdem auf diesem KVM wiederherstellen
backup-nothing = Sie wiederherzustellen würde nichts ändern.
backup-diff = { $count ->
    [one] Die Wiederherstellung ändert eine Sache:
   *[other] Die Wiederherstellung ändert { $count } Dinge:
}
backup-diff-line = { $what }: { $backup } (jetzt { $now })
backup-diff-short = { $what }: { $backup }
backup-diff-absent = keine
backup-diff-screens = „{ $name }“, { $count ->
    [one] ein Bildschirm
   *[other] { $count } Bildschirme
}
backup-diff-keys = { $count ->
    [one] eine Taste weicht ab
   *[other] { $count } Tasten weichen ab
}
backup-diff-rules = { $count ->
    [one] eine Achsenregel
   *[other] { $count } Achsenregeln
}
backup-diff-bytes = { $count } Bytes
backup-diff-entries = { $count } belegt
backup-diff-device = { $axes } kalibrierte Achsen, { $overrides } umdefinierte Felder
backup-diff-other-device = ein anderes Gerät oder keines
backup-locked = Die Konfiguration per Software ist aus: oben wieder einschalten, um wiederherzustellen.
backup-restore-it = Wiederherstellen
backup-auto = Vor jedem Firmware-Update und jeder Wiederherstellung wird außerdem von selbst eine Sicherung gemacht.
backup-done = Gesichert.
backup-col-made = Erstellt
backup-col-why = Anlass
backup-col-firmware = Firmware
backup-age-now = gerade eben
backup-age-minutes = { $count ->
    [one] vor einer Minute
   *[other] vor { $count } Minuten
}
backup-age-hours = { $count ->
    [one] vor einer Stunde
   *[other] vor { $count } Stunden
}
backup-age-days = { $count ->
    [one] vor einem Tag
   *[other] vor { $count } Tagen
}
backup-age-unknown = Datum unbekannt
backup-other-kvm-short = anderer KVM
backup-unreadable-short = nicht lesbar
backup-picked = { $why }, { $when }
backup-picked-made = Erstellt { $date } auf { $computer }, mit Firmware { $fw } auf Hardware { $board }.
backup-restore-first = Die aktuellen Einstellungen werden zuerst gesichert, das lässt sich also rückgängig machen.
backup-undo = Zum Rückgängigmachen die neueste Sicherung „{ $why }“ in der Liste wiederherstellen.
backup-restoring = Wird wiederhergestellt…
backup-waiting = Der KVM wartet auf seine Taste: zum Bestätigen drücken.
backup-restored = Wiederhergestellt: { $count } geändert, { $skipped } ausgelassen.
backup-before = Die Einstellungen vor der Wiederherstellung: { $file }
backup-skipped = { $what }: { $why }
backup-restore-failed = Die Wiederherstellung ist fehlgeschlagen: { $reason }
backup-skip-refused = der KVM hat es abgelehnt: { $error }
backup-skip-unknown-setting = eine Einstellung, die diese Version nicht kennt
backup-skip-not-in-backup = nicht in der Sicherung
backup-skip-damaged = in der Sicherung beschädigt
backup-skip-device-absent = das Gerät ist nicht angeschlossen
backup-skip-other-device = dort ist jetzt ein anderes Gerät angeschlossen
