# OpenDynKVM: odkvmctl og opendyn-kvm, norsk bokmål. Mangler en melding her, vises den engelske.

## Merker og navn. Navn på produktet og funksjoner er termer: endre dem her, så følger alle meldingene.
## -wireless er Bluetooth-funksjonen. Så lenge produktet ikke er listet hos Bluetooth SIG, heter den «trådløs»;
## sett deretter alle formene til «Bluetooth» ([prefix] og [prefix-title] til «Bluetooth-», de limes på neste ord:
## «trådløsmodul»; [adverb] til «via Bluetooth»).

-product = OpenDynKVM
-wireless = { $case ->
   *[title] Trådløst
    [lower] trådløs
    [plural] trådløse
    [prefix] trådløs
    [prefix-title] Trådløs
    [adverb] trådløst
}
## Der en telefon eller PC kobler til et tastatur: enhetens egen meny, som beholder sitt navn.
-host-pairing-settings = Bluetooth-innstillinger
-hop = { $case ->
   *[title] Skjermhopp
    [lower] skjermhopp
}

product-name = { -product }

## Vanlige ord

yes = ja
no = nei
on = på
off = av

## Feil KVM-en svarer med

err-unknown = ukjent forespørsel
err-malformed = feilformet forespørsel
err-locked = slått av på KVM-en (slå det på igjen med `odkvmctl config set software-config on` og et trykk på KVM-ens knapp, eller hold knappen inne mens KVM-en slås på)
err-busy = opptatt, prøv igjen
err-unsupported = støttes ikke av denne fastvaren
err-invalid-value = ugyldig verdi
err-needs-key-press = trykk på knappen på KVM-en for å bekrefte
err-no-device = ingen enhet på den porten
err-not-active = bare den aktive PC-en kan gjøre det: bytt KVM-en til denne PC-en først
err-not-allowed = denne datamaskinen får ikke styre KVM-en over den { -wireless(case: "plural") } forbindelsen ennå: spør med `odkvmctl wireless allow` (eller i vinduet), og trykk så på knappen på KVM-en

## Lære en hurtigtast

learn-learned = lært
learn-timed-out = ingen taster som danner en hurtigtast ble trykket i tide
learn-cancelled = stoppet (KVM-en byttet PC, eller læringen ble avbrutt)
hotkey-warn-twin = Det er også hurtigtasten «{ $name }»: ett trykk ville gjort begge deler.
hotkey-warn-alone = { $key } alene ville byttet, og PC-ene ville ikke lenger fått den.

## Slå av styring fra programvare

lock-warn-switching = Ingen av PC-ene vil kunne bytte KVM-en fra programvare: verken med odkvmctl, appen eller ikonet i systemstatusfeltet. Knappen på KVM-en og hurtigtastene fungerer fortsatt.
lock-warn-config = Ingen av PC-ene vil kunne endre noen innstilling fra programvare: ingen portmoduser, profiler, hurtigtaster, fastvareoppdateringer eller omstarter, og Vial blir skrivebeskyttet. Statusen er fortsatt synlig.
lock-warn-back-on = Å slå det på igjen krever knappen på KVM-en: et trykk innen { $seconds } s etter at du ba om det, eller knappen holdt inne mens KVM-en slås på.

## Forbindelse til en PC

link-unpowered = av
link-detached = ikke tilkoblet
link-enumerating = kobler til
link-connected = tilkoblet
link-suspended = i hvilemodus
link-down = forbindelsen er brutt

## Porter foran

port-state-empty = tom
port-state-probing = gjenkjenner
port-state-hosted = aktiv
port-state-passthrough = gjennomkobling
port-state-unpowered = uten strøm
port-state-fault = feil
port-state-unsupported = støttes ikke
port-state-module = { -wireless(case: "prefix") }modul
port-state-link-box = svitsjeboks

mode-auto = Automatisk
mode-normalized = Normalisert
mode-mirrored = Speilet
mode-mirrored-identity = Speilet + identitet
mode-passthrough = Gjennomkobling

reason-not-auto = valgt av deg
reason-fits-normalized = alle inndata passer i de normaliserte grensesnittene
reason-extra-inputs = har inndata de normaliserte grensesnittene ikke kan bære
reason-aux-port-hid = HID-enhet på en Aux-port
reason-non-hid = har grensesnitt som ikke er HID
reason-xinput = XInput-spillkontroll
reason-endpoint-budget = ikke nok endepunkter igjen til å speile den
reason-identity-taken = en annen port bruker allerede identiteten
reason-needs-passthrough = trenger gjennomkobling, som porten Aux 1 ikke har

speed-low = low-speed
speed-full = full-speed
speed-high = high-speed

class-keyboard = tastatur
class-mouse = mus
class-consumer = medietaster
class-gamepad = spillkontroll
class-xinput = XInput
class-vendor-hid = produsentens inndata
class-vendor-channel = produsentens kommandoer
class-other-hid = annen HID
class-audio = lyd
class-video = video
class-storage = lagring
class-hub = hub

## Knappen på KVM-en

key-action-none = Ingenting
key-action-toggle-pc = Tilbake til forrige PC
key-action-next-profile = Neste profil
key-action-aux2-port = Gå gjennom modusene til porten Aux 2
key-action-next-target = Neste PC (deretter { -wireless(case: "plural") } verter)

## Strøm

adv-none = ingen
adv-default = USB-standard
adv-1a5 = 1,5 A
adv-3a = 3 A
power-source-pwr = PWR-porten
power-source-pc = PC-ens USB
power-source-pc-n = USB fra PC{ $pc }
power-source-unknown = ikke kjent ennå

## Fastvareoppdatering

fw-state-idle = venter
fw-state-receiving = laster opp
fw-state-awaiting-key = trykk på knappen på KVM-en for å installere
fw-state-writing = installerer
fw-state-done = ferdig
fw-state-failed = mislyktes

## Den trådløse modulen

bt-module-up = i drift
bt-module-starting = starter
bt-module-programming = oppdateres
bt-module-needs-update = trenger en oppdatering: { -wireless(case: "adverb") } av til da
bt-module-absent = ikke montert

## Selvtest

selftest-hub0 = Hub-0 (porter foran) ble ikke funnet
selftest-link1 = ingen forbindelse til PC1-brikken
selftest-link2 = ingen forbindelse til PC2-brikken
selftest-hub1 = PC1-huben virker ikke
selftest-hub2 = PC2-huben virker ikke
selftest-port-kb = strømbryteren til tastaturporten
selftest-port-ms = strømbryteren til museporten
selftest-port-a1 = strømbryteren til porten Aux 1
selftest-port-a2 = strømbryteren til porten Aux 2
selftest-power = målingene på PWR-porten er usannsynlige
selftest-at32-fw1 = programmering av PC1-brikken mislyktes (prøves igjen neste gang den slås på)
selftest-at32-fw2 = programmering av PC2-brikken mislyktes (prøves igjen neste gang den slås på)
selftest-at32-gave-up1 = ga opp å programmere PC1-brikken etter 5 forsøk
selftest-at32-gave-up2 = ga opp å programmere PC2-brikken etter 5 forsøk
selftest-at32-xtal1 = krystallen til PC1-brikken svinger ikke (ingen USB til PC1)
selftest-at32-xtal2 = krystallen til PC2-brikken svinger ikke (ingen USB til PC2)
selftest-bt-fw = { -wireless(case: "prefix") }modulen kjører ikke denne fastvarens versjon: den trenger en oppdatering
selftest-middle3 = portkontrolleren til PC3 (TUSB320) svarer ikke
selftest-middle4 = portkontrolleren til PC4 (TUSB320) svarer ikke
selftest-board = kortet kunne ikke identifiseres sikkert: PC3 og PC4 er av, resten kjører som på et 0.21.0-kort
selftest-running = kjører
selftest-passed = bestått
selftest-running-so-far = kjører, så langt: { $failed }
selftest-failed = MISLYKTES: { $failed }

## Hvorfor KVM-en byttet

switch-source-key = knappen på KVM-en
switch-source-hotkey = hurtigtast
switch-source-software = programvare
switch-source-boot = oppstart
switch-source-power = den aktive PC-en ble slått av

## Diagnostikk

diag-group-system = System
diag-group-clocks = Klokker
diag-group-usb = USB
diag-group-power = Strøm
diag-group-pc-chips = Brikker på PC-siden
diag-group-wireless = { -wireless }
diag-group-other = Annet

diag-uptime = Oppetid
diag-reset-cause = Siste omstart
diag-rp-temp = Temperatur hovedbrikke
diag-selftest = Selvtest
diag-dropped = Forkastede utdata fra motoren
diag-fw-updates = Fastvareoppdateringer over USB
diag-board = Kort
diag-pc-port = Porten til { $pc }
board-two-pcs = to PC-er bak (0.12.0)
board-four-pcs = fire PC-er bak (0.21.0)
board-unidentified = 0.21.0, ikke sikkert identifisert: PC3 og PC4 av
diag-xosc = Krystall (XOSC)
diag-pll-sys = System-PLL
diag-pll-usb = USB-PLL
diag-rosc = Ringoscillator
diag-at-clock = Klokke AT32F405 nr. { $n }
diag-hub0-speed = Hub-0-forbindelse
diag-hub0-up = Hub-0 gjenkjent
diag-phy-swap = D+/D−-bytte (errata E1)
diag-kb-speed = Enhet på tastaturporten
diag-ms-speed = Enhet på museporten
diag-a1-speed = Enhet på porten Aux 1
diag-a2-speed = Enhet på porten Aux 2
diag-pc-speed = USB-hastighet { $pc }
diag-pc-link = Forbindelse { $pc }
diag-pc-resets = Bussnullstillinger { $pc }
diag-link-errors = SPI-feil AT32F405 nr. { $n }
diag-hub0-errors = Hub-0-endringer som ikke ble håndtert
diag-enum-fails = Mislykkede enumereringer på frontportene
diag-pc-endpoints = Endepunkter i bruk på PC-siden, { $dir }
diag-front-slots = USB-plasser i bruk på forsiden
diag-slots-lacking = { $port }: { $count } mangler
diag-vbus = VBUS { $port }
diag-cc = CC { $port }
diag-at-3v3 = 3,3 V ved AT32F405 nr. { $n }
diag-budget = Strømbudsjett foran
diag-supply = Laveste 5 V det siste minuttet
diag-supply-dips = 5 V-dipp under 4,4 V
diag-dropouts = 5 V-utfall fra { $pc }
diag-kb-faults = Feil på tastaturporten
diag-ms-faults = Feil på museporten
diag-a1-faults = Feil på porten Aux 1
diag-a2-faults = Feil på porten Aux 2
diag-at-temp = Temperatur AT32F405 nr. { $n }
diag-at-fw = Fastvare AT32F405 nr. { $n }
diag-bt-module = ESP32-modul
diag-bt-fw = ESP32-fastvare
diag-bt-link-errors = ESP32 UART-feil
diag-bt-hosts = Tilkoblede { -wireless(case: "plural") } verter
diag-bt-settings-held = Verter med innstillinger bare i RAM
diag-unknown = element { $id }

reset-software = omstart fra programvare
reset-power-on = påslag
reset-brown-out = underspenning (forsyningen sank)
reset-glitch = forstyrrelse i forsyningen
reset-run-pin = RUN-pinnen
reset-watchdog = vakthund (også etter en oppdatering)
reset-debugger = feilsøker
reset-other = årsak { $cause }
hz-stopped = 0 Hz (stoppet)
clock-crystal = 12 MHz-krystall
clock-internal = intern oscillator: ingen USB
swap-found = { $state }, oppdaget under drift
fw-updates-on = på, fastvare i partisjon { $partition }
fw-updates-no-table = av: ingen partisjonstabell (programmert med en feilsøkingsprobe)
fw-updates-read-failed = av: oppstarts-ROM-en ga ikke partisjonstabellen ({ $detail })
fw-updates-other-table = av: en annen partisjonstabell ({ $detail })
fw-updates-other-layout = av: partisjonene avviker fra denne fastvarens ({ $detail })
fw-updates-unknown-partition = av: ukjent hvilken partisjon som kjører ({ $detail })
state-other = tilstand { $state }

diag-help-reset-cause = Oransje etter underspenning eller en forstyrrelse i forsyningen: 5 V sank. Tilsiktede omstarter har ingen farge.
diag-help-rp-temp = Oransje fra 70 °C, rød fra 85 °C.
diag-help-selftest = Rød når en del av KVM-en ikke virker; oransje for strømbryteren til en port foran.
diag-help-dropped = Arbeid fastvaren ikke hadde plass til. Oransje når ikke 0.
diag-help-fw-updates = Om KVM-en tar imot fastvareoppdateringer over en PC-port. Oransje når den ikke gjør det: koden i parentes sier hva kontrollen leste, nyttig i en feilrapport. Ingen farge på et kort programmert med en feilsøkingsprobe.
diag-help-board = Hva fastvaren fant ved oppstart: et kort med to PC-er bak, eller med fire. Rødt når kortet har fire-PC-strappen, men ingen av midtportenes kontrollere svarte: KVM-en kjører da bare PC1 og PC2 i stedet for å gjette (en feil å rapportere, med selvtestkoden).
diag-help-pc-port = Hva kontrolleren fant på bakporten til PC3 eller PC4: en PC, en lader (som kan forsyne KVM-en), en svitsjeboks, eller en USB-enhet KVM-en lar være. Rødt når kontrolleren ikke svarte ved oppstart: porten forblir av.
diag-help-xosc = 12 MHz-krystallen; rød når den ikke svinger.
diag-help-clk-sys = Målt mot krystallen. Rød ved 1 % avvik, eller når den ikke er 10 % over clk_usb (RP2350-E12).
diag-help-clk-usb = Målt mot krystallen. Rød ved mer enn 0,25 % avvik fra 48 MHz (USB full-speed).
diag-help-clk-adc = Rød ved mer enn 1 % avvik fra 48 MHz.
diag-help-at-clock = Rød når brikken kjører uten krystallen sin: da har den ingen USB til sin PC.
diag-help-hub0-speed = Huben til portene foran. Rød på low-speed: D+ og D− er krysset for PHY-ens innstilling (errata E1).
diag-help-phy-swap = Om USB-en til RP2354B bytter D+ og D− (errata E1): på for kortene 0.8 til 0.12.
diag-help-pc-speed = Oransje på full-speed: avspørring hvert 125 µs krever high-speed. Prøv en annen kabel eller port.
diag-help-pc-link = Rød når brikken på PC-siden ikke svarer; oransje så lenge PC-en ikke har satt den opp.
diag-help-link-errors = Mislykkede utvekslinger med brikken på PC-siden siden oppstart, etter at den har svart første gang.
diag-help-hub0-errors = Portendringer Hub-0 meldte som KVM-ens USB-vert ikke håndterer, nullstilt så de ikke skjuler de andre portene. Høyst noen få; flere er verdt en feilrapport.
diag-help-enum-fails = Enheter på frontportene KVM-en ikke kunne lese, hver prøvd igjen noen ganger ved å slå porten av og på. En enhet som trekkes ut mens den leses, teller også.
diag-help-pc-endpoints = Det hver PC ser av KVM-en, høyst 7 hver vei. Dens egne grensesnitt for tastatur, mus, medier og styring tar 4 IN og 1 OUT; speilede enheter, Vial, XInput-kontrolleren, lyd og en egen absolutt peker deler resten. Oransje: den absolutte pekeren fant ingen ledig og deler musens grensesnitt.
diag-help-front-slots = KVM-en leser hver inngang på enhetene foran i sin egen plass, og den interne huben i en annen. Oransje: en enhet fikk for få, så en del av den virker ikke.
diag-help-vbus = Bra 4,75–5,50 V; oransje 4,40–4,75 V (for lav) eller opp til 5,70 V; rød utover det. Ingen farge under 0,8 V: ingenting forsyner den.
diag-help-cc = Rød over 2,3 V (5 V på CC: kabel eller kontakt). Oransje under 0,2 V med 5 V til stede: en kabel uten Rp.
diag-help-3v3 = Bra 3,135–3,465 V (±5 %), mot en referanse på ±3,3 %; oransje opp til 3,0 / 3,6 V.
diag-help-budget = Det kilden oppgir, minus KVM-ens eget forbruk: et anslag, til informasjon. Om kilden henger med, viser den laveste 5 V-en.
diag-help-supply = 5 V-en KVM-en går på (PWR-porten, eller den høyeste av PC-ene), den laveste det siste minuttet. Grønn så lenge den holder; oransje når den holder seg under 4,5 V i 2 s; rød under 4,4 V i et halvt sekund: bruk PWR-porten.
diag-help-supply-dips = Hvor ofte siden start 5 V-en dippet under 4,4 V et øyeblikk (innkoblingsstrømmen til en enhet som kobles til, for eksempel). Et antall, ikke en feil.
diag-help-dropouts = Hvor ofte siden start denne PC-ens 5 V forsvant i mindre enn 3 s: en port som koblet ut under lasten, eller PC-en som startet på nytt.
diag-help-faults = Overstrømsutkoblinger i strømbryteren til porten.
diag-help-at-temp = Oransje fra 85 °C, rød fra 105 °C. Opptil 20 °C avvik fra brikke til brikke.
diag-help-at-fw = Oransje når den avviker fra hovedbrikkens: programmeres på nytt, eller programmeringen mislyktes.
diag-help-bt-module = Oransje mens den programmeres (etter en oppdatering, rundt 20 s), og mens den kjører en annen fastvare enn KVM-en: da er { -wireless(case: "adverb") } av til Fastvare → Oppdater { -wireless(case: "prefix") }modulen, eller odkvmctl update --module, sender den KVM-ens.
diag-help-bt-fw = Modulen kjører fastvaren KVM-en har med seg: en oppdatering av KVM-en oppdaterer den også.
diag-help-bt-link-errors = Mislykkede utvekslinger med modulen siden oppstart, programmeringen medregnet.
diag-help-bt-hosts = Sammenkoblede verter som er tilkoblet nå og kan ta imot inndata.
diag-help-bt-settings-held = Oransje: en vert endrer varslingsinnstillingene sine så ofte at modulen holder dem i RAM til den starter på nytt, for å spare flashminnet. Alt virker fortsatt; de lagres ved neste sammenkobling. Kommer det igjen, fjern verten og koble den til på nytt.

## Innstillinger på kommandolinjen

parse-colour = farge '{ $value }': bruk #rrggbb
parse-hotkey = hurtigtast '{ $value }': { $error } (prøv double:scrolllock eller ctrl+alt+1)
parse-host-name = navn '{ $value }': høyst { $max } byte (tomt: Vert n)
parse-profile-name = navn '{ $value }': 1 til { $max } byte
parse-mode = modus '{ $value }': { $modes }
parse-profile-modes = '{ $value }': åtte moduser, for portene tastatur, mus, Aux 1 og Aux 2 og de { -wireless(case: "plural") } enhetene 1–4 (aldri passthrough på Aux 1), f.eks. auto,auto,auto,passthrough,auto,auto,auto,auto
parse-number = '{ $value }': et tall opp til { $max }
parse-mic-route = «{ $value }» er ikke off, every, active, pc1, pc2, pc3 eller pc4
parse-one-of = '{ $value }': bruk { $choices }
parse-box-uid = boks-ID '{ $value }': { $digits } heksadesimale sifre
parse-box-inputs = innganger '{ $value }': { $count } verter eller none, skilt med komma
parse-keycode = '{ $value }': ikke en tastekode (en tast, ctrl+c, mouse1, pad5, dpad-up, mo(1), lt(1,space), mt(shift,a), none, trans eller et tall)
parse-control = '{ $value }': ikke en kontroll (en tast, mouse1–mouse16, pad1–pad32, hat-up eller en akseretning som x- eller wheel+)
parse-macro-step = '{ $value }': ikke et makrosteg (text:…, tap:<tastekode>, down:<tastekode>, up:<tastekode>, delay:<ms>)
parse-unknown-setting = ukjent innstilling

## Vinduet: sidepanel og topp

window-title = { -product } { $version }
window-title-sim = { -product } { $version } (simulert)
simulated-kvm = simulert KVM
page-overview = Oversikt
page-ports = Porter
page-displays = Skjermer
page-keyboard = Tastatur
page-keymaps = Tastekart
keymaps = Tastekart
keymaps-note = Fire tastekart med åtte lag hver: hva hver tast, hver muse- og spillkontrollknapp og hver akse gjør. Hver profil bruker ett av dem, eller ingen (da gjør hver enhet det som står på den). Et tastekart endrer bare enheter i modusen Normalisert; Vial-appen redigerer tastaturdelen av den aktive profilens tastekart.
keymap-layer-title = Tastekart { $keymap }, lag { $layer }
map-keyboard = Tastatur
map-mouse = Mus
map-gamepad = Spillkontroll
map-learn = Lær
map-learn-hover = Trykk en kontroll på en enhet for å velge den her. Imens når kontrollene ingen vert.
map-learn-select = Trykk en kontroll på hvilken som helst enhet for å velge den ({ $seconds } s)
map-learn-assign = Trykk det { $control } skal gjøre, på hvilken som helst enhet ({ $seconds } s)
map-learn-held = Holdt: { $controls }
map-learn-none-held = Holdt: ingenting
map-learn-escape = Hold Esc i 3 s for å stoppe. Imens når kontrollene ingen vert.
map-learn-escape-held = Fortsett å holde Esc: læringen stopper om { $seconds } s. Slipper du før, er Esc kontrollen som ble trykket.
map-learn-stop = Stopp læring
map-clear = Tøm
map-keymap-unused = Den aktive profilen ({ $profile }) bruker { $uses }: det du endrer her, gjør ingenting før en profil bruker dette tastekartet.
map-keymap-no = ikke noe tastekart
map-keymap-n = tastekart { $n }
map-use-here = Bruk dette tastekartet i { $profile }
map-not-normalized = Tastekart endrer bare enheter i modusen Normalisert. Går ikke gjennom dem nå: { $devices }.
map-normalize = Sett { $device } til Normalisert
map-device-layers = Enhetenes lag (makrotastaturer)
map-device-layers-note = En enhet med eget lag får tastene og knappene lest på det laget først; det som er gjennomsiktig der, faller gjennom til lagene under. Et ekstra tastatur eller et makrotastatur satt til lag 5 gjør for eksempel det lag 5 sier, og hovedtastaturet er som før. Bare enheter i modusen Normalisert går gjennom tastekart.
map-device-layer-none = Ingen (de felles lagene)
map-device-layer-n = Lag { $layer }
map-not-active = Bare PC-en som får inndataene, viser kontroller som holdes, lærer dem og kalibrerer: bytt KVM-en til denne PC-en først.
map-control = Kontroll: { $control }
map-axes = Akser
map-keymap = Tastekart
map-layer = Lag
map-used-by = Brukes av
map-used-by-hover = Profilens normaliserte enheter går gjennom dette tastekartet
map-virtual-gamepad = Virtuell spillkontroll for PC-ene
map-gamepad-off = Av
map-gamepad-hid = HID-spillkontroll
map-virtual-gamepad-note = Det tastekartene sender til en spillkontroll, og spillkontroller i modusen Normalisert, når PC-ene som denne spillkontrollen. Av med mindre et spill trenger den: en kontroll ingen bruker kan forvirre spill. Å endre den gjør at KVM-en oppdages på nytt.
map-other-keys = Taster som ikke er tegnet
map-more-buttons = Knapper 6–16
map-axis-buttons = Bevegelse og hjul som knapper (når en akseregel gjør dem til knapper)
map-extra-buttons = Flere knapper: gi dem navn som du vil (lagres på denne datamaskinen)
map-name-hint = navn
map-device = Enhet
map-no-device = ingen koblet til
map-calibration = Kalibrering
map-calibrate = Kalibrer
map-calibration-reset = Tilbakestill
map-calibrate-move = Beveg hver stikke og avtrekker helt ut, og trykk så Ferdig.
map-calibrate-done = Ferdig
map-calibrate-let-go = Slipp alt…
map-does = Gjør: { $action }
map-as-it-says = Som påskrevet
map-nothing = Ingenting
map-transparent = Gjennomsiktig
map-transparent-hover = Det lagene under gjør av den
map-press-target = Trykk det den skal gjøre
map-press-target-hover = Den neste kontrollen som trykkes, på hvilken som helst enhet, gir sin egen handling til denne
map-choose = Velg…
map-group-mouse = Museknapper og musetaster
map-group-gamepad = Spillkontrollknapper og retningskryss
map-group-layers = Lag: mens holdt (MO), veksle (TG), bare dette (TO), én gang (OSL), trykk for å veksle (TT)
map-group-media = Medier og system
map-axes-note = Hver akse på dette laget: hvor den går, skalert, invertert, med dødsone. En stikke på musa beveger den med en fart, musa på en stikke skyver den og lar den fjære tilbake, en akse som knapper trykker sine to retninger.
map-axis = Akse
map-live = Nå
map-target = Går til
map-scale = Skala
map-invert = Inverter
map-deadzone = Dødsone
map-param = Fart
map-param-hover = Stikke til mus: steg per 8 ms ved fullt utslag; retningen (hjul opp eller ned) styres med Inverter eller en negativ skala. Mus til stikke: hvor fort den fjærer tilbake (0: den blir). Som knapper: terskelen, i 256-deler.
map-sec-layers = Lag
map-sec-macros = Makroer
map-sec-dances = Tap dance
map-sec-combos = Kombinasjoner
map-sec-overrides = Tasteoverstyringer
map-sec-repeats = Gjentaktaster
map-sec-settings = Tider og valg
map-sec-monitor = Monitor
map-sec-hosts = Verter
map-macros-note = Seksten makroer, felles for alle tastekart, spilt av en kontroll satt til macro(n): ett steg per linje, text:…, tap:…, down:… og up:… med en tastekode skrevet som ellers, delay:… i ms. Tekst skrives gjennom tastaturoppsettet til verten den går til (Verter).
map-macro-too-long = Makroene får ikke plass i sine 2 KB, eller et tekststeg har et tegn utenfor ASCII.
map-discard = Forkast
map-remove = Fjern
map-dances-note = En kontroll satt til td(n) gjør én ting trykket, en annen holdt, en annen trykket to ganger og en annen trykket og så holdt, på hvilken som helst enhet: en spillkontrollknapp også.
map-dance-tap = Trykk
map-dance-hold = Hold
map-dance-double = Dobbelttrykk
map-dance-tap-hold = Trykk, så hold
map-term = Trykktid
map-combos-note = Kontroller trykket sammen gjør noe eget: opptil fire tastekoder slik de er på laget (pad1 og pad2 for to spillkontrollknapper).
map-combo-keys = Sammen
map-combo-output = Gjør
map-overrides-note = Med disse modifikatorene holdt sender en tast en annen: Shift+Tilbake som Delete, for eksempel.
map-ko-mods = Med
map-ko-trigger = Tast
map-ko-replacement = Sender
map-ko-negative = Ikke med
map-ko-suppress = Holdt tilbake
map-entry-on = På
map-repeats-note = Etter den første tasten sender Alternate Repeat-tasten den andre: etter Venstre, Høyre.
map-repeat-after = Etter
map-repeat-alt = Alternativ
map-repeat-mods = Tillatte modifikatorer
map-settings-note = Felles for alle tastekart, som Vials QMK-innstillinger. Tider i millisekunder.
map-set-tapping-term = Trykktid: kortere er et trykk, lengre et hold
map-set-permissive-hold = Permissive hold: en annen tast trykket imens gjør det til et hold
map-set-hold-on-other = Hold når en annen tast trykkes
map-set-retro-tapping = Retro tapping: holdt alene og sluppet, trykker den
map-set-chordal-hold = Chordal hold: en tast på samme hånd gjør det til et trykk
map-set-quick-tap-term = Quick tap-tid: trykket igjen så snart, gjentar den trykket
map-set-flow-tap-term = Flow tap-tid: trykket så snart etter en bokstav, trykker den (0: av)
map-set-tapping-toggle = Trykk som veksler et TT-lag
map-set-tap-code-delay = Forsinkelse for trykk
map-set-caps-delay = Forsinkelse for Caps Lock
map-set-combo-term = Kombinasjonstid
map-set-oneshot-timeout = One-shot-tidsavbrudd (0: ingen)
map-set-oneshot-tap-toggle = Trykk som låser en one-shot-tast
map-set-auto-shift = Auto shift (biter)
map-set-auto-shift-timeout = Auto shift-tid
map-set-grave-esc = Grave Escape-unntak (biter)
map-set-magic = Magic-innstillinger (biter)
map-set-mouse-delay = Musetaster: forsinkelse
map-set-mouse-interval = Musetaster: intervall
map-set-mouse-delta = Musetaster: steg
map-set-mouse-max-speed = Musetaster: toppfart
map-set-mouse-time-to-max = Musetaster: tid til toppfart
map-set-wheel-delay = Hjultaster: forsinkelse
map-set-wheel-interval = Hjultaster: intervall
map-set-wheel-max-speed = Hjultaster: toppfart
map-set-wheel-time-to-max = Hjultaster: tid til toppfart
map-monitor-note = En enhets rapporter etter hvert som de kommer: biter beskrivelsen erklærer er tonet, biter som endres lyser opp. Velg biter (klikk, så Shift-klikk) og gjør dem til en spillkontrollknapp eller -akse: berøringsflaten på en spillkontroll, for eksempel, som beskrivelsen skjuler.
map-monitor-report = Grensesnitt { $iface }, rapport { $id } ({ $count } sett)
map-monitor-waiting = Bruk enheten: rapportene vises her.
map-fields = Feltoverstyringer
map-fields-note = Lagret med enheten. Et felt blir en spillkontrollknapp eller -akse på enheten, som hvert tastekart da kan tilordne.
map-field-entry = Grensesnitt { $iface }, rapport { $id }: { $bits } biter fra bit { $bit } → { $target }
map-field-select = Velg biter i en rapport over for å gjøre dem til en kontroll.
map-field-selected = Valgt: { $bits } biter fra bit { $first }
map-field-signed = Med fortegn
map-field-invert = Invertert
map-field-make = Gjør til kontroll
map-field-full = En enhet har høyst { $max } feltoverstyringer.
map-hosts-note = Hver verts tastaturoppsett: makrotekst skrives gjennom det, og tastaturbildet viser tegnene. Hva hver vert tilbys, og i farge hva den tok.
map-layout = Tastaturoppsett
map-outputs = Utdata
map-outputs-none = Ikke satt opp
map-outputs-note = En { -wireless(case: "lower") } vert tar det den abonnerer på; en som ikke tar noen spillkontroll, får profilens reservetastekart.
map-out-keyboard = Tastatur
map-out-mouse = Mus
map-out-media = Medietaster
map-out-pointer = Absolutt peker
map-out-gamepad = Spillkontroll
map-out-mirrors = Speilede enheter
map-fallback = Der spillkontrollen ikke kan gå
map-fallback-note = En vert som ikke tar noen spillkontroll (en PC med den virtuelle spillkontrollen av, en { -wireless(case: "lower") } vert som ikke abonnerte på den), får dette tastekartet i stedet for profilens eget: stikker til musa og knapper til taster, for eksempel.
map-fallback-keymap = Reservetastekart
map-keymap-none = ingen
map-group-kvm = KVM-ens handlinger
map-physical = Tastatur
map-physical-auto = Som oppsettet ({ $physical })
map-legends = Tegn: { $layout } ({ $host })
layout-us = Engelsk (USA)
layout-gb = Engelsk (Storbritannia)
layout-de = Tysk
layout-ch = Sveitsertysk
layout-fr = Fransk
layout-es = Spansk
layout-it = Italiensk
layout-pt = Portugisisk
layout-no = Norsk
layout-se = Svensk / finsk
layout-dk = Dansk
layout-jp = Japansk
layout-br = Portugisisk (Brasil)
pad-back = Tilbake
pad-start = Start
pad-home = Hjem
map-pad-look = Tegnet som
map-pad-look-auto = Som enheten: { $style }
pad-style-generic = Generisk: knapper etter nummer
pad-style-offset = Forskjøvne stikker, bokstavknapper
pad-style-symmetric = Stikker side om side, figurer, berøringsflate
pad-share = Del
pad-options = Valg
pad-touch-pad = Berøringsflate
pad-mute = Demp
pad-touch = Berøring
page-settings = Innstillinger
page-firmware = Fastvare
page-wireless = { -wireless }
light-mode = Lyst tema
dark-mode = Mørkt tema
no-kvm-connected = Ingen KVM tilkoblet
leds = Lys
active-pc = Aktiv PC
board-degraded-note = Kortet kunne ikke identifiseres sikkert, så PC3 og PC4 er av og resten kjører som på et 0.21.0-kort. Diagnostikken på fastvaresiden sier mer; en oppdatering eller omstart kan hjelpe.
profile = Profil
connected-to = Tilkoblet · { $device }
reading = Leser…
not-connected = Ikke tilkoblet

## Oversikt

chip-active = AKTIV
chip-this-computer = denne datamaskinen
pc-vbus = VBUS { $volts } V · gir { $offers }
pc-offers = gir { $offers }
pc-feeds = forsyner KVM-en
pc-held = holdt unna KVM-ens strømforsyning
middle-empty = ingenting koblet til
middle-discovering = finner ut hva som er koblet til
middle-pc = en PC
middle-charger = en lader (forsyner KVM-en)
middle-link-box = en svitsjeboks
middle-foreign = en USB-enhet KVM-en ikke bruker
middle-unavailable = av: portkontrolleren svarte ikke
showing = Vises
switch-here = Bytt hit
front-ports = Porter foran
unnamed-device = (enhet uten navn)
host-has-input = { $host } får tastaturet og musa { -wireless(case: "adverb") }. Porter med gjennomkobling blir hos { $pc }.
power = Strøm
power-left = Fra { $source }, omtrent { $milliamps } mA igjen til portene foran
power-supply = Fra { $source }: { $volts } V, lavest { $lowest } V det siste minuttet
power-declared = Enhetene foran oppgir opptil { $declared } mA (anslått tilgjengelig: { $milliamps } mA). Forsyningsspenningen er stabil.
supply-sags = 5 V-en synker under lasten: kilden eller kabelen henger ikke helt med. PWR-porten ville hjulpet.
supply-low = 5 V-en faller under 4,4 V: enheter foran kan falle ut. Bruk PWR-porten.
selftest-line = Selvtest { $result }
recent = Nylig

## Porter

port-keyboard = Tastaturport
port-mouse = Museport
port-aux1 = Porten Aux 1
port-aux2 = Porten Aux 2
redetect = Gjenkjenn på nytt
mode = Modus
no-device = Ingen enhet
port-module-summary = { -wireless(case: "prefix-title") }modul, ikke for PC-ene
port-module-note = Denne porten har KVM-ens { -wireless(case: "prefix") }modul, et ESP32-kort: den betjener de { -wireless(case: "plural") } vertene og er ikke koblet til noen PC. Koble fra kortet for å bruke porten til en enhet igjen. For å nå et eget ESP32-kort fra en PC, sett porten til en gjennomkoblingsmodus: et ESP32-kort går da som det er til PC-en.
running-mode = Kjører som { $mode }
up-to-ma = opptil { $milliamps } mA
over-current-faults = { $count ->
    [one] { $count } overstrømsfeil
   *[other] { $count } overstrømsfeil
}
port-no-slot = { $count } av USB-endepunktene fikk ingen plass på KVM-en: en del av enheten virker ikke
profiles = Profiler
profiles-note = Hver profil bestemmer modusen til hver enhet og hvor det den sender går: til den aktive verten, eller låst til én uansett hvilken som er aktiv. F.eks. emulerte enheter for arbeid og gjennomkobling for spill. Et langt trykk på KVM-ens knapp velger den neste (siden Tastatur); den aktive står i fet skrift.
name = Navn
profiles-in-use = Profiler i bruk:
remember-profile = Start i profilen som sist var aktiv (ellers i profil 0, og å velge en profil skriver ingenting til KVM-ens flashminne)
config-locked = Konfigurasjon fra programvare er slått av på KVM-en.
config-locked-how = Slik slår du det på igjen: Innstillinger → Styring fra programvare, og trykk deretter på knappen på KVM-en.

## Tastatur

hotkeys = Hurtigtaster
hotkey-toggle = Bytt PC
hotkey-next = Neste vert
hotkey-host = Velg { $host }
hotkey-prev = Forrige vert
hotkey-next-profile = Neste profil
hotkey-prev-profile = Forrige profil
hotkey-profile = Velg profilen { $profile }
hotkey-aux2-port = Gå gjennom modusene til porten Aux 2
hotkey-add = Legg til hurtigtast
hotkey-remove = Fjern
hotkey-action-hover = Hva denne hurtigtasten gjør
hotkeys-full = Alle { $max } hurtigtastene er i bruk.
hotkeys-none = Ingen hurtigtaster ennå.
cant-learn-not-active = Bare den aktive PC-en kan lære en hurtigtast: bytt KVM-en til denne PC-en først
cant-learn-no-keyboard = Ingen tastatur som KVM-en leser er koblet til
learning-another = En annen hurtigtast læres nå
learned-with-warning = { $warning } Bruk tar den i bruk likevel.
learned = Lært fra tastaturet. Bruk tar den i bruk.
not-learned = Ikke lært: { $why }.
kvm-no-answer = KVM-en svarte ikke.
learn-hint-sim = Eller trykk Lær, og deretter hurtigtasten i dette vinduet: den spiller tastaturet til den simulerte KVM-en.
learn-hint = Eller trykk Lær, og deretter hurtigtasten på KVM-ens tastatur.
press-the-hotkey = Trykk hurtigtasten… { $seconds } s
apply = Bruk
cancel = Avbryt
learn = Lær
learn-hover = Trykk hurtigtasten på KVM-ens tastatur i stedet for å skrive den
passthrough-keyboard-note = Et tastatur med gjennomkobling går rett til PC-en: KVM-en ser det ikke, så ingen hurtigtast virker på det, og ingen læres fra det.
double-tap-window = ms vindu for dobbelttrykk
kvm-key = Knappen på KVM-en
tap = Trykk
long-press = Langt trykk
press-tap = trykk
press-long-from = langt trykk fra { $seconds } s
held-for-long-press = Holdt for et langt trykk:
kvm-key-note = Uansett hva som er valgt her, bekrefter et trykk en fastvareoppdatering som venter, og i hvilemodus vekker det første trykket bare KVM-en.
keymap-vial = Tastaturoppsett (Vial)
keymap-note = Vial-appen redigerer tastaturdelen av den aktive profilens tastekart (siden Tastekart), eller av tastekart 0 mens profilen ikke bruker noe, så lenge grensesnittet vises. Å endre grensesnittet gjør at begge PC-ene oppdager KVM-en på nytt (rundt 1 s).
vial-interface = Vial-grensesnitt:
vial-off = Av
vial-auto = Automatisk (når ingen speilet enhet trenger endepunktet)
vial-always = Alltid

## Innstillinger

this-computer = Denne datamaskinen
autostart = Start med systemet, i systemstatusfeltet
could-not-change = Kunne ikke endre det: { $error }
appearance = Utseende:
theme-system = System
theme-dark = Mørkt
theme-light = Lyst
language = Språk:
language-system = System
brightness = lysstyrke
pc-colour = Farge { $pc }
pc-side = PC-siden
polling = Avspørring:
polling-125us = 125 µs (lavest forsinkelse)
polling-1ms = 1 ms (for kresne BIOS-er)
power-cycle = Gjør enheter med gjennomkobling strømløse et øyeblikk når de bytter PC
standby = Når PC-ene er av eller sover
standby-note = Når ingen PC har brukt KVM-en på 10 s, slukker lysene og portene foran slås av. En PC som slås på, eller et trykk på KVM-ens knapp, vekker den.
auto-select = Følg PC-en som er på: når den aktive PC-en slås av, blir neste PC som er på aktiv
standby-wake = Hold tastatur og mus strømforsynt mens en PC sover, så et tastetrykk vekker den
standby-glow = La knappen gløde i hvilemodus (ellers er alle lys av)
factory-settings = Fabrikkinnstillinger
unsaved-changes = Ulagrede endringer skrives om noen sekunder.
software-control = Styring fra programvare
software-control-note = Begge PC-ene kan slå disse av. Å slå dem på igjen krever knappen på KVM-en: et trykk innen { $seconds } s etter at du ba om det her, eller knappen holdt inne mens KVM-en slås på.
allow-switching = Tillat bytte fra programvare
allow-config = Tillat konfigurasjon fra programvare
not-turned-on = Ikke slått på: knappen på KVM-en ble ikke trykket i tide.
press-key-to-confirm = Trykk på knappen på KVM-en for å bekrefte ({ $seconds } s igjen). Lyset pulserer hvitt.
confirm-lock-switching = Slå av bytte fra programvare?
confirm-lock-config = Slå av konfigurasjon fra programvare?
turn-off = Slå av

## Fastvare

versions = Versjoner
app-version = Denne appen
wireless-module = { -wireless(case: "prefix-title") }modul
hardware = Maskinvare
serial = Serienummer
uptime = Oppetid
gave-up-note-chip = KVM-en sluttet å prøve etter 5 mislykkede forsøk på rad, så den ikke programmerer brikken på nytt hver gang den slås på. Den prøver igjen med ny fastvare, når knappen holdes inne ved påslag, eller nå:
try-again = Prøv igjen (KVM-en starter på nytt)
update = Oppdatering
image-file = Bildefil:
install = Installer
press-key-to-install = Trykk på knappen på KVM-en for å installere oppdateringen.
installed = Installert; KVM-en starter på nytt.
installed-module-next = Installert; KVM-en starter på nytt, så får { -wireless(case: "prefix") }modulen fastvaren sin.
installed-module = { -wireless(case: "prefix-title") }modulen er oppdatert; den starter på nytt.
update-complete = Ferdig: KVM-en kjører fastvare { $version }.
update-complete-module = Ferdig: KVM-en og { -wireless(case: "prefix") }modulen dens kjører fastvare { $version }.
fw-file-title = Fastvarefil
fw-file-hint = mappen til en utgivelse, kvm-rp2354.bin eller en .uf2
browse = Bla gjennom…
fw-shipped = Medfølgende fastvare
fw-shipped-note = følger med denne appen
fw-file-is = Fastvare { $version } for maskinvare { $major }.x
fw-same = KVM-en har allerede denne versjonen.
fw-newer = Nyere enn KVM-ens { $kvm }.
fw-older = Eldre enn KVM-ens { $kvm }: å installere den går tilbake.
fw-no-file = Ingen fastvare valgt: velg en fil eller mappen til en utgivelse.
update-over-pc-note = Gjennom denne datamaskinens port, til KVM-en som kjører. Den nye fastvaren starter på prøve: kommer den ikke opp, går KVM-en tilbake til den gamle.
pick-firmware = Velg KVM-ens fastvare
firmware-files = KVM-fastvare
boot-title = I oppstartslasteren (PWR/SERVICE-porten)
boot-kvm = { -product } med fastvare { $version }; en oppdatering går i partisjon { $slot }.
boot-kvm-empty = { -product } uten fastvare; den går i partisjon { $slot }.
boot-new = Et nytt kort, ennå tomt. Å sette det opp skriver partisjonstabellen og fastvaren.
boot-new-unpartitioned = Fastvare { $version }, men ingen partisjonstabell (programmert med en feilsøkingsadapter). Å sette det opp skriver begge.
boot-kvm-previous = { -product } med fastvare { $version } og flash-oppdelingen fra før 0.1.51. Å sette det opp skriver den nye oppdelingen og fastvaren.
boot-other = Ikke en { -product }: en RP2350 med en annen partisjonstabell eller annen fastvare. Ingenting installeres på den.
boot-unknown-note = Uten det kan ikke denne appen skille en { -product } fra et nytt kort: installer bare på en { -product } som har fastvare, og sett bare opp et nytt kort.
boot-drive = Stasjon: { $path }
boot-no-drive-note = Stasjonen er ikke montert: installering monterer den, eller åpne den i filbehandleren først.
boot-set-up = Sett opp
boot-writes = Skriver { $file }: fastvare { $version } for maskinvare { $major }.x
boot-writing = skriver
boot-restart = Start på nytt uten å installere
boot-restart-hover = Forlater oppstartslasteren: kortet starter fastvaren det har.
boot-installed = Installert: kortet starter på nytt med den nye fastvaren. Koble det til PC-ene for å bruke det.
boot-none-title = Installer gjennom PWR/SERVICE-porten
boot-none-note = For et nytt kort, eller et der fastvaren ikke starter: koble denne datamaskinen til KVM-ens PWR/SERVICE-port. Et nytt kort dukker opp her av seg selv; ethvert annet når knappen i det lille hullet holdes inne mens det kobles til.
boot-found-hint = En { -product } venter i oppstartslasteren på PWR/SERVICE-porten.
open-firmware-page = Fastvaresiden
identify = Identifiser (blink med lysene)
diagnostics = Diagnostikk
measuring = Måler…
diag-bad = { $count } dårlig
diag-warnings = { $count ->
    [one] { $count } advarsel
   *[other] { $count } advarsler
}
diag-all-good = alt i orden
diag-readings = { $count } målinger, for { $seconds } s siden
copy = Kopier
copy-hover = Kopier målingene som tekst
mismatch-title = Fastvare av en annen versjon
mismatch-note = KVM-ens fastvare og dette programmet har ulike versjoner: til de stemmer, virker bare fastvareoppdateringen. Installer fastvaren som fulgte med dette programmet.
not-allowed-title = Tillat denne datamaskinen
not-allowed-note = Denne datamaskinen når KVM-en over den { -wireless(case: "plural") } forbindelsen, som en av dens { -wireless(case: "plural") } verter. Den får styre KVM-en først når KVM-ens knapp har tillatt det: spør her, og trykk så kort på knappen på KVM-en. (En PC koblet til over USB kan også tillate det, på siden { -wireless }.)
not-allowed-ask = Spør KVM-en
host-may-control-check = Får styre KVM-en
host-may-control-hover = { -product }-programvaren dens får endre innstillinger og bytte over den { -wireless(case: "plural") } forbindelsen (ingen fastvareoppdateringer: de går over USB). Å slå det på venter på et trykk på KVM-ens knapp.
fw-over-wireless = Fastvareoppdateringer går over USB: denne datamaskinen når KVM-en over den { -wireless(case: "plural") } forbindelsen. Oppdater fra en PC koblet til KVM-en, eller koble denne til en PC-port.
looking-for-kvm = Leter etter KVM-en…
plug-in-kvm = Koble KVM-en til denne datamaskinen.
udev-hint = Installert fra kildekoden? Installer da software/odkvmctl/udev/70-opendyn-kvm.rules (DEVELOPMENT.md).
try-sim-title = Ingen { -product } ennå?
try-sim-note = Prøv appen med en simulert KVM. Bytting, portene, hurtigtaster, profiler og fastvareoppdateringer virker på en oppdiktet KVM; det som ikke trenger en, er ekte: skjermene som er satt opp på siden Skjermer, bytter inngang samtidig (DDC/CI), og siden { -hop } kan finne skjermene til denne datamaskinen. Simulatoren avsluttes når appen lukkes.
try-sim = Prøv med en simulert KVM
sim-banner-title = Simulert KVM
sim-banner = Ingenting her når en ekte KVM. Skjermene som er satt opp på siden Skjermer, er ekte og bytter samtidig.
sim-leave = Forlat simulatoren
sim-kvm-found = En { -product } er koblet til.
sim-use-kvm = Bruk den
web-connect-note = Ingenting her når en ekte KVM ennå. Koble til din: over USB fra en PC som er koblet til den, eller over den { -wireless(case: "plural") } forbindelsen fra en datamaskin som er paret som en av vertene dens. Nettleseren spør hvilken enhet.
web-connect-usb = Koble til over USB…
web-connect-wireless = Koble til over den { -wireless(case: "plural") } forbindelsen…
web-no-api = Denne nettleseren kan ikke nå en KVM (den har verken WebHID eller Web Bluetooth): bruk en Chromium-basert nettleser, eller { -product }-appen.
web-connected = En ekte KVM, nådd fra denne nettleseren.
web-back-to-sim = Tilbake til simulatoren
web-kvm-gone = KVM-en forsvant: tilbake til simulatoren.
web-describe-usb = { $name } over USB, i denne nettleseren
web-describe-wireless = { $name } over den { -wireless(case: "plural") } forbindelsen, i denne nettleseren

## Trådløse verter (Bluetooth-funksjonen; navnet er termen -wireless)

host-connecting = kobler til…
host-hover = { -wireless }, { $state }
send = Send
cancel-pairing = Avbryt sammenkobling
host-pairing = En { -wireless(case: "lower") } vert kobles sammen
passkey-text = Verten viser seks sifre: skriv dem på KVM-ens tastatur og trykk Enter (Escape avbryter), eller skriv dem her. Til da skriver KVM-ens tastatur ingen andre steder.
passkey-typed = På KVM-ens tastatur: { $digits }
module-is = Modulen { $state }.
module-needs-update = { -wireless(case: "prefix-title") }modulen trenger en oppdatering.
module-needs-update-note = Den kjører en annen fastvare enn KVM-en, eller ingen. KVM-en tar ikke vare på modulens fastvare: denne appen sender den, fra KVM-ens utgivelse. Til da er { -wireless(case: "adverb") } av; de to PC-ene virker som før.
update-module = Oppdater { -wireless(case: "prefix") }modulen
module-programming-note = Fastvaren dens kommer fra denne datamaskinen, gjennom KVM-en, noe som tar rundt 20 s. De { -wireless(case: "plural") } vertene kobler seg til igjen etterpå.
module-on-port = Modulen er et ESP32-kort i { $port }.
pair-new-host = Koble til en ny vert
pair-note = Gjør KVM-en synlig som «{ -product }» i ett minutt. Koble den deretter til fra PC-en, nettbrettet eller telefonen i { -host-pairing-settings }, som et tastatur. Viser verten seks sifre, skriver du dem på KVM-ens tastatur og trykker Enter.
pair = Koble til
slots-full = Glem en vert først: alle fire plassene er i bruk
discoverable = Synlig · { $seconds } s
stop = Stopp
hosts = Verter
hosts-note = De { -wireless(case: "plural") } vertene får KVM-ens eget tastatur og mus (speiling, identitet og gjennomkobling blir hos PC-ene). «Hold tilkoblet» gjør byttet umiddelbart, og «Tilkoblet, rask» holder også pekeren jevn rett etter et { -hop(case: "lower") } til verten, for litt mer av batteriet dens; «Bare når valgt» passer for telefoner og nettbrett som skjuler skjermtastaturet når et tastatur er tilkoblet.
slot-free = ledig
active = aktiv
forget = Glem
forget-hover = Fjerner sammenkoblingen. For å koble til igjen må du også fjerne «{ -product }» på verten.
forget-both-hover = Fjerner sammenkoblingen og lydforbindelsen. For å koble til igjen må du også fjerne «OpenDynKVM» og «OpenDynKVM Sound» på verten.
host-sound-plays = lyden spilles her
host-sound-records = bruker mikrofonen
host-sound-ready = lyd klar
host-sound-button = Spill lyden her…
host-sound-hover = Gjør KVM-en synlig som høyttaler i ett minutt. En vert med LE Audio trenger ikke dette: den finner KVM-ens lyd over forbindelsen den har, så snart lydkortet er slått på (siden Lyd).
host-sound-how = Åpne Bluetooth-innstillingene på { $host } og koble til «OpenDynKVM Sound» nå ({ $seconds } s). Her forblir det én vert.
link-every = Hvert { $ms } ms
link-may-skip = { $count ->
    [one] kan hoppe over { $count }
   *[other] kan hoppe over { $count }
}
link-signal = signal { $dbm } dBm
policy-stay = Hold tilkoblet
policy-on-select = Bare når valgt
policy-stay-fast = Tilkoblet, rask
policy-stay-hover = Alltid tilkoblet, og å bytte til verten er umiddelbart. Mens et annet mål er aktivt, spørres den sjelden (hvert 30–50 ms) for å spare radioen, så pekeren beveger seg i rykk i opptil et sekund etter et bytte eller et { -hop(case: "lower") } til den.
policy-stay-fast-hover = Alltid tilkoblet, og spørres ofte (hvert 7,5–15 ms) også mens et annet mål er aktivt, så pekeren beveger seg jevnt fra starten etter et bytte eller et { -hop(case: "lower") } til den. Koster verten litt batteri og KVM-en litt radiotid.
policy-on-select-hover = Tilkoblet bare mens den er målet: for telefoner og nettbrett som skjuler skjermtastaturet når et tastatur er tilkoblet.
a-host = en { -wireless(case: "lower") } vert

## Systemstatusfeltet

tray-not-connected = { -product }: ikke tilkoblet
tray-host-active = { -product }: { $host } aktiv ({ -wireless(case: "lower") })
tray-pc-active = { -product }: { $pc } aktiv
tray-switch-to = Bytt til { $target }
tray-open = Åpne
tray-quit = Avslutt

## Nylige hendelser

ev-switched = Byttet til { $target } ({ $source })
ev-port-changed = { $port } endret
ev-pc-changed = porten til { $pc } endret seg
ev-boxes-changed = svitsjeboksene endret seg
ev-fault-port = { $port }: { $fault }
ev-fault = Feil: { $fault }
ev-setting-changed = Innstillingen { $name } endret
ev-hotkey-learned = Hurtigtast lært: { $hotkey }
ev-hotkey-not-learned = Lære en hurtigtast: { $why }
ev-pairing-open = Sammenkoblingen er åpen ({ -wireless(case: "lower") })
ev-pairing-closed = Sammenkoblingen er lukket ({ -wireless(case: "lower") })
ev-passkey-wanted = En { -wireless(case: "lower") } vert ber om koden sin
ev-paired = Koblet til: { $host } (plass { $slot }; gi den navn på siden { -wireless })
ev-forgot = Glemte den { -wireless(case: "plural") } verten { $host }
ev-host-connected = { $host } tilkoblet
ev-host-disconnected = { $host } frakoblet
ev-switched-host = Byttet til { $host } ({ -wireless(case: "lower") })
ev-monitor-not-switched = Skjermen ble ikke byttet: { $error }
fault-over-current = overstrøm
fault-enumeration = gjenkjenning mislyktes
fault-link-down = forbindelsen er brutt
fault-power-budget = ikke nok strøm
fault-hub = hubfeil
fault-bt-settings-held = en { -wireless(case: "prefix") } vert endrer innstillingene sine for ofte; modulen lagrer dem ikke lenger, for å spare flashminnet
kvm-refused = KVM-en avviste: { $why }.

## Skjermer som følger KVM-en (DDC/CI)

profile-n = Profil { $n }
arrangement-n = Oppsett { $n }
display-follow = Følger KVM-en
display-pc1 = Blir på PC1
display-pc2 = Blir på PC2
display-pc3 = Blir på PC3
display-pc4 = Blir på PC4
display-off = Byttes ikke
input-none-pc = — byttes ikke
input-none-host = — blir hos PC-en
display-switched = { $monitor } byttet til { $input }
displays-title = Skjerminngangene følger KVM-en
displays-note = Når KVM-en bytter PC (eller til en { -wireless(case: "lower") } vert) eller profil, bytter denne datamaskinen skjermene nedenfor (DDC/CI): i hver profil kan en skjerm følge KVM-en, bli på én PC eller stå i fred. KVM-en melder hver endring til begge PC-ene, så sett helst opp hver skjerm på bare én PC.
displays-two-pcs = De to PC-ene deler ikke disse innstillingene: en skjerm som er satt opp på begge, får hver kommando to ganger, og følger ingen av oppsettene hvis de er ulike. Én PC holder hvis skjermen også lytter på en inngang den ikke viser: «Vis PC1» / «Vis PC2» bort fra denne PC-en og tilbake viser det. Kommer den ikke tilbake, setter du den opp likt på begge PC-ene.
boxes-title = Svitsjebokser
boxes-none = Fant ingen svitsjeboks. En boks på en bakport på KVM-en (PC3 eller PC4), på en frontport via en A-til-C-kabel eller på denne datamaskinens USB vises her, og følger KVM-en som skjermene over.
boxes-slots-full = KVM-en har innstillinger for åtte bokser, og alle åtte er i bruk: frigjør én med odkvmctl config set boxN free.
box-title = Svitsjeboks
box-firmware = fastvare { $version }
box-identify = Blink LED-en
box-input = { $input }
box-input-driven = { $input } (signal)
box-no-input = ingen inngang valgt
box-input-is = Inngang { $input }
box-input-unused = — ubrukt
box-retrain = Tren videolenken på nytt ved bytte
box-retrain-hover = De fleste skjermer finner den nye PC-en raskere slik; slå det av hvis en skjerm blir svart for lenge.
displays-ddc-on = DDC/CI må være slått på i skjermens egen meny.
look-again = Let etter skjermer igjen
asking-monitors = Spør skjermene…
this-computer-is = Denne datamaskinen er { $pc }
kvm-not-connected = KVM ikke tilkoblet
no-monitor = Ingen skjerm svarte. Sjekk at DDC/CI er slått på i skjermens meny.
saved-not-connected = Lagret, ikke tilkoblet nå
input-other = annen
input-other-hover = En inngang skjermen ikke lister opp, heksadesimalt (f.eks. 0x0F), deretter Enter
use-current = Bruk gjeldende
use-current-hover = Inngangen denne skjermen viser nå
show-target = Vis { $target }
monitor-shows = viser { $input }
not-answering = svarer ikke
target-input = Inngang for { $target }
displays-hosts-note = De { -wireless(case: "plural") } vertene er valgfrie: mens én av dem har tastaturet og musa, viser en skjerm som følger KVM-en den hvis den har en inngang her, og blir ellers hos PC-en.
in-each-profile = I hver profil:
input-missing = En profil trenger en inngang som ikke er valgt ovenfor.
could-not-save = Kunne ikke lagre innstillingene til denne datamaskinen: { $error }
input-unknown = Inngang { $value }
ddc-no-answer = ikke noe svar (er DDC/CI slått på i skjermens meny?)
ddc-garbled = forvrengt svar
ddc-unexpected = uventet svar
ddc-unsupported-code = skjermen støtter det ikke
ddc-not-connected = { $id }: ikke tilkoblet
ddc-unsupported-os = DDC/CI støttes bare på Windows, Linux og macOS
ddc-no-channel = systemet gir ikke DDC/CI på denne tilkoblingen (prøv en annen port, kabel eller adapter)
ddc-no-access = { $path }: ingen tilgang. Installer pakken, eller udev-regelen fra README, og logg inn på nytt.
ddc-no-i2c-dev = { $path }: mangler, modulen i2c-dev er ikke lastet. Installer pakken, eller last den slik README beskriver.

## Kommunikasjon med KVM-en

error-timeout = KVM-en svarte ikke
error-device = KVM-en avviste: { $why }
error-protocol = protokollfeil: { $error }
protocol-unexpected = uventet svar { $answer }
protocol-update-ended = oppdateringen endte i tilstanden { $state }
error-not-confirmed = knappen på KVM-en ble ikke trykket i tide: ingenting ble endret
error-mismatch = Denne KVM-en kjører fastvare { $firmware }, som dette programmet ({ $app }) ikke kan snakke med: installer fastvaren som fulgte med det, på Fastvare-siden eller med odkvmctl update.
host-n = Vert { $n }
hid-open-linux = { $error } (installer software/odkvmctl/udev/70-opendyn-kvm.rules for tilgang uten root)
no-kvm-found = ingen { -product } funnet
ble-describe = { $name } over den { -wireless(case: "plural") } forbindelsen ({ $address })
ble-lost = den { -wireless(case: "plural") } forbindelsen til KVM-en forsvant
ble-gone = KVM-ens kontrolltjeneste er ikke lenger på den { -wireless(case: "plural") } forbindelsen
ble-no-adapter = denne datamaskinen har ingen påslått { -wireless(case: "lower") } adapter

## Fastvarefiler

img-damaged-uf2 = skadet UF2-fil
img-uf2-partition-table = denne UF2-filen inneholder også partisjonstabellen (kvm-first.uf2); bruk kvm-rp2354.uf2 eller kvm-rp2354.bin
img-uf2-other-chip = UF2 for en annen brikke (familie { $family })
img-uf2-out-of-range = UF2-blokk ved { $address } er utenfor området
img-too-big = { $kb } KB er mer enn en fastvarepartisjon rommer ({ $max } KB)
img-not-rp2354b = ikke KVM-fastvare (verken et RP2350- eller et ESP32-S31-bilde)
img-wrong-kind = RP2350-bilde av feil type (flagg { $flags })
img-no-fw-id = ikke { -product }-fastvare (ingen fastvare-ID)
img-other-hardware = fastvare { $version } er for maskinvare { $major }.x, denne KVM-en er maskinvare { $hw }
img-layout-changed = Flash-oppdelingen ble endret med fastvare { $since }: fastvare { $image } kan ikke gå gjennom en PC-port inn på denne KVM-ens { $kvm }. Installer den fra PWR/SERVICE-porten (odkvmctl reboot bootloader, eller hullknappen holdt inne mens den kobles til), der oppsettet av kortet skriver den nye oppdelingen.
img-not-first = ikke en UF2 for førstegangsinstallasjon (kvm-first.uf2: partisjonstabell og fastvare)
fw-read = { $file }: { $error }
fw-not-in-folder = ingen { $name } i { $folder }
fw-module-mismatch = { $file } er { -wireless(case: "prefix") }modulens fastvare { $module }: den må komme fra samme utgivelse som KVM-ens fastvare ({ $version }).
fw-module-damaged = { $file } er ikke fastvare for { -wireless(case: "prefix") }modulen (skadet?)
fw-no-module = ingen kvm-module-*.bin ({ -wireless(case: "prefix") }modulens fastvare) i { $folder }
boot-no-picoboot = oppstarts-ROM-en viser ikke noe PICOBOOT-grensesnitt
boot-no-permission = ingen tillatelse til RP2350-ens oppstarts-ROM (USB 2e8a:000f): installer udev-regelen (software/odkvmctl/udev/70-opendyn-kvm.rules)
boot-no-access = kan ikke åpne RP2350-ens oppstarts-ROM: { $error }
boot-usb = USB: { $error }
boot-rom-ignored = oppstarts-ROM-en ignorerte filen (ikke for dette kortets partisjoner)
boot-rom-locked = et annet program holder oppstarts-ROM-en (picotool?)
boot-rom-bad-address = oppstarts-ROM-en stoppet: en adresse utenfor flashminnet
boot-rom-write-error = oppstarts-ROM-en kunne ikke skrive flashminnet
boot-rom-reboot-failure = oppstarts-ROM-en skrev fastvaren, men kunne ikke starte den
boot-no-drive = oppstarts-ROM-ens stasjon (RP2350) er ikke montert: åpne den i filbehandleren, og installer igjen
boot-write = skriving til oppstarts-ROM-ens stasjon: { $error }
boot-no-restart = kortet startet ikke på nytt etter kopieringen (ingenting på 20 s)

## odkvmctl: hjelp

cli-about = Styr { -product }-svitsjen
cli-sim = Snakk med en innebygd simulert KVM i stedet for den ekte
cli-status = Vis KVM-ens tilstand (standard)
cli-diag = Mål KVM-ens klokker, spenninger, temperaturer og USB-forbindelser, hver vurdert som bra, advarsel eller dårlig; avslutter med 1 hvis noe er dårlig
cli-list = List opp KVM-styringsgrensesnittene denne datamaskinen ser
cli-watch = Skriv ut hendelser (bytter, portendringer, feil) etter hvert som de skjer
cli-switch = Bytt tastaturet, musa og den andre enheten til en PC, eller (med den { -wireless(case: "plural") } modulen) til en { -wireless(case: "lower") } vert
cli-wireless = De { -wireless(case: "plural") } vertene (KVM-er med modulen): list dem opp (standard), koble til en ny, glem, gi navn, eller bestem hva som skjer med en vert mens et annet mål er aktivt
cli-port = Vis en port foran, sett modusen eller rutingen, eller gjenkjenn enheten på nytt
cli-no-aux1 = Denne KVM-en har ikke porten Aux 1: kortene har den fra 0.19.0.
cli-profile = List opp profilene, gjør én aktiv (profile next, profile 1, profile gaming), eller endre én (profile 1 name gaming, profile 1 mouse passthrough, profile 1 other passthrough pc2, profile 1 wireless1 - host2)
cli-profile-which = Nummeret eller navnet på en profil, eller next
cli-profile-setting = name, arrangement, eller en enhet: keyboard, mouse, other, wireless1-wireless4 (deretter modusen, - beholder den)
cli-hotkey = Hurtigtastene: en liste med opptil 16 oppføringer, hver en handling og hurtigtasten for den; uten underkommando, listen
cli-hotkey-list = Vis listen
cli-hotkey-add = Legg til en oppføring: en handling og hurtigtasten for den
cli-hotkey-set = Endre hurtigtasten til en oppføring, og med --action hva den gjør
cli-hotkey-remove = Fjern en oppføring
cli-hotkey-action = Hva den gjør: toggle-pc, next-host, prev-host, select-pc1, select-pc2, select-host1 til select-host4, next-profile, prev-profile, select-profile0 til select-profile3, other-port
cli-hotkey-new-action = Hva den gjør fra nå av (som for add)
cli-hotkey-spec = Hurtigtasten: double:scrolllock, double:rctrl:noswallow, ctrl+alt+1, f13, none; eller learn, så KVM-en lærer den fra de neste tastene som trykkes på tastaturet dens
cli-hotkey-entry = Nummeret til oppføringen i listen (1–16)
cli-hotkeys-none = Ingen hurtigtaster.
cli-hotkeys-full = alle { $max } oppføringene i listen er i bruk: fjern en først
cli-hotkey-no-entry = det finnes ingen oppføring { $n }: listen har oppføringene 1 til { $max }
cli-hotkey-unused = oppføring { $n } er ubrukt: gi den en handling med --action, eller bruk add
cli-hotkey-removed = Oppføring { $n } fjernet.
cli-config = Les og endre innstillinger
cli-identify = Blink med KVM-ens lys
cli-sound = Vis USB-lydkortet (DAC) på en port foran
cli-sound-test = Spill en lav 1 kHz-tone på det, i 5 sekunder om ikke annet er oppgitt (0 stopper den)
cli-sound-none = Ingen lydkort KVM-en kan bruke, er koblet til.
cli-sound-class2 = { $port }: dette lydkortet støtter bare USB Audio Class 2, som KVM-en ikke kan bruke.
cli-sound-format = { $port }: dette lydkortet har ingen stereoutgang med 48 kHz og 16 bit.
cli-sound-failed = { $port }: lydkortet avviste innstillingene.
cli-sound-no-room = { $port }: de andre enhetene bruker alt KVM-ens USB kan håndtere samtidig. Koble en av dem fra en frontport, så starter lydkortet av seg selv.
cli-sound-starting = { $port }: lydkortet starter.
cli-sound-playing = { $port }: KVM-en sender til lydkortet.
cli-sound-counts = Pakker sendt: { $packets }, uteblitt: { $missed }, feil: { $errors }
cli-sound-clock = Kortets klokke mot KVM-ens: { $ppm } ppm
cli-sound-pcs = PC-er som spiller: { $pcs }; pauser og brudd: { $stops }, tapte biter: { $lost }
cli-sound-no-mic = Det har ingen mikrofon KVM-en kan bruke.
cli-sound-mic-nobody = Mikrofon: ingen hører den.
cli-sound-mic = Mikrofon: { $pc } hører den.
cli-sound-mic-every = Mikrofon: alle PC-er som tar opp, hører den.
cli-update = Installer fastvare: på et kort som venter i oppstartslasteren på PWR/SERVICE-porten hvis det finnes ett, ellers gjennom en PC-port KVM-ens (ber om et trykk på KVM-ens knapp), deretter { -wireless(case: "prefix") }modulens
cli-reboot = Start KVM-en på nytt, eller sett en brikke i oppstartslasteren
cli-display = Skjermer denne datamaskinen kan bytte inngang på via DDC/CI (ingen KVM nødvendig)
cli-box = Svitsjebokser: de KVM-en styrer og de på denne datamaskinens USB (disse trenger ingen KVM)
cli-box-list = List opp boksene, inngangen hver viser og hvilken vert hver inngang er
cli-box-select = Sett en boks på en inngang
cli-box-which = Boksen: nummeret i listen (1, 2, …), eller usb1, usb2, … for en på denne datamaskinens USB
cli-box-input = a, b, c eller none
cli-box-identify = Blink LED-en på en boks
cli-box-set = Velg hvilken vert hver av boksens innganger er
cli-box-inputs = Vertene på inngang A, B og C, skilt med komma (pc1–pc4, host1–host4, none)
cli-box-no-retrain = Ikke tren videolenken på nytt ved bytte
cli-power-cmd = Hvor KVM-en henter strøm fra, og hvilken bakport den foretrekker
cli-power-show = Vis strømkilden og strømmen på hver PC-port
cli-power-prefer = Foretrekk en bakport som strømkilde (en annen tar over når den ikke har strøm)
cli-power-prefer-which = auto, pc1, pc2, pc3 eller pc4
cli-display-list = Skjermene, inngangen hver viser og inngangene den tilbyr (standard; tar noen sekunder)
cli-display-input = Bytt en skjerm til en inngang, f.eks. display input XYZ-1A2B-1234 0x11 (ID-er fra display list)
cli-hosts-list = De fire vertsplassene: navn, tilstand, oppførsel
cli-hosts-pair = Gjør KVM-en synlig i 60 s som «{ -product }»; koble den deretter til på PC-en, nettbrettet eller telefonen. Viser verten seks sifre, skriv dem på KVM-ens tastatur og trykk Enter (eller bruk passkey)
cli-hosts-pair-stop = stop lukker sammenkoblingen tidligere
cli-hosts-passkey = De seks sifrene en vert som kobles sammen viser, når KVM-ens tastatur ikke er for hånden
cli-hosts-forget = Glem en verts sammenkobling: plass 1-4, eller all
cli-hosts-name = Gi en vertsplass navn (tomt: «Vert n»)
cli-hosts-policy = stay: verten forblir tilkoblet, og å bytte til den er umiddelbart. stay-fast: som stay, og spørres ofte også når den ikke er i bruk, så pekeren er jevn rett etter et skjermhopp til den (bruker litt mer av batteriet dens). on-select: tilkoblet bare mens den er valgt (for telefoner og nettbrett som skjuler skjermtastaturet når et tastatur er tilkoblet)
cli-port-redetect = Gjenkjenn enheten på nytt (nødvendig etter å ha byttet enhet på en port med gjennomkobling)
cli-config-get = Vis én innstilling, eller alle
cli-config-set = Endre en innstilling (config get viser navn og gjeldende verdier)
cli-config-save = Skriv innstillingene til KVM-ens flashminne nå (ellers 5 s etter siste endring)
cli-config-reset = Tilbake til fabrikkinnstillingene (programvarelåsene beholdes)
cli-target-next = Neste mål i bakpanelets rekkefølge (PC1, PC3, PC4, PC2, de kortet har), deretter hver tilkoblet { -wireless(case: "lower") } vert
cli-target-toggle = Verten som hadde inndataene før den aktive
cli-target-prev = Forrige mål, i samme rekkefølge som next
cli-reboot-at32-retry = Gi AT32F405-ene opptil 5 nye programmeringsforsøk, og start deretter på nytt

## odkvmctl: utdata

cli-port-auto = automatisk: { $why }
cli-port-set-to = satt til { $mode }: { $why }
cli-status-head = { -product } ({ $device }): fastvare { $firmware }, AT32 { $at1 } / { $at2 }, maskinvare { $hardware }, serienummer { $serial }
cli-module-firmware = { -wireless(case: "prefix-title") }modul: fastvare { $version }
cli-module-state = { -wireless(case: "prefix-title") }modul: { $state }
cli-module-port = { -wireless(case: "prefix-title") }modul: et ESP32-kort i { $port }
cli-module-update-hint = { -wireless(case: "prefix") }modulen trenger en oppdatering: { $command }
cli-waiting-for-kvm = Venter på at KVM-en starter på nytt…
cli-kvm-not-back = KVM-en kom ikke tilbake med den nye fastvaren innen 90 s
cli-active-host = Aktiv: { -wireless(case: "lower") } vert { $slot } «{ $host }» (hjemme-PC { $pc })
cli-active = Aktiv: { $target }
cli-this-computer = denne datamaskinen er { $pc }
cli-profile-line = Profil: { $n } ({ $name })
cli-host-slot = Vert { $slot }
cli-pairing-open = sammenkoblingen er åpen ({ -wireless(case: "lower") }, { $seconds } s igjen)
cli-passkey-waits = en vert som kobles sammen venter på koden sin: skriv den på KVM-ens tastatur, deretter Enter
cli-supply-sags = 5 V synker
cli-supply-low = 5 V for lav
cli-power = Strøm: { $power }
cli-selftest = Selvtest: { $result }
cli-try-again = prøv igjen: { $command }, eller hold KVM-ens knapp inne mens den slås på
cli-ports = Porter:
cli-switching-disabled = bytte fra programvare er slått av
cli-config-disabled = konfigurasjon fra programvare er slått av
cli-locked = Låst på enheten: { $what }
cli-host-ready = tilkoblet, { $ms } ms
cli-profiles-in-use = { $count } av { $max } i bruk: odkvmctl config set profiles <1-{ $max }>
cli-no-profile = ingen profil '{ $which }': et tall fra 0 til { $last } eller et navn
cli-learn-sim = tastaturet til den simulerte KVM-en kan ikke trykkes herfra: prøv Lær i `opendyn-kvm --sim`
cli-learn-press = Trykk den nye hurtigtasten på KVM-ens tastatur innen { $seconds } s. Tastene når ingen PC imens.
cli-nothing-changed-why = { $why }: ingenting ble endret
cli-use-it-for = Bruke den for { $name }? [j/N]
cli-turn-it-off = Slå det av? [j/N]
## Ord, i tillegg til y og yes, som svarer ja på et [j/N]-spørsmål, adskilt med komma.
cli-yes-words = j, ja
cli-readings = { $count } målinger: { $verdict }
cli-ev-back-on-pc = inndata tilbake på en PC
cli-ev-host-active = byttet til { -wireless(case: "lower") } vert { $slot }
cli-ev-pairing-changed = sammenkoblingen endret ({ -wireless(case: "lower") })
cli-ev-host-changed = { -wireless(case: "lower") } vert { $slot } endret
cli-no-monitors = ingen skjermer funnet
cli-board-degraded = Kortet kunne ikke identifiseres sikkert: PC3 og PC4 er av. Se diagnostikken.
cli-no-boxes = fant ingen svitsjebokser
cli-no-box = ingen boks '{ $which }': se odkvmctl box list
cli-box-no-input = boksen har ingen slik inngang
cli-box-not-saved = kunne ikke lagre boksens innstillinger
cli-box-slots-full = KVM-en har allerede innstillinger for åtte bokser: frigjør én med config set boxN free
cli-power-prefer-no = dette kortet har én strøminngang per PC-port først fra 0.21.0
cli-power-prefers = Foretrukket strømkilde: { $which }
power-prefer-auto = automatisk
box-no-video = ingen videosvitsj
box-monitor-on = skjerm tilkoblet
box-monitor-off = ingen skjerm
box-video = inngang { $input } · { $monitor } · { $inputs }
box-at-rear = på porten til { $pc }
box-at-front = på { $port }
box-at-usb = på denne datamaskinens USB, hopp { $hop }
box-place = { $at }, hopp { $hop }
cli-inputs = innganger: { $inputs }
cli-input-number = inngang '{ $value }': et tall som 0x11 eller 17
cli-no-interface = ingen { -product }-styringsgrensesnitt funnet
cli-connecting = kobler til KVM-en
cli-watching = følger med på { $device } (Ctrl+C for å stoppe)
cli-no-module = denne KVM-en har ingen { -wireless(case: "prefix") }modul
cli-update-no-module = Ingen { -wireless(case: "prefix") }modul: ikke mer å oppdatere.
cli-module-current = { -wireless(case: "prefix-title") }modulen kjører denne fastvaren allerede.
cli-module-up = { -wireless(case: "prefix-title") }modul oppe: fastvare { $version }
cli-module-not-up = { -wireless(case: "prefix") }modulen kom ikke opp ({ $state })
cli-no-host-in-slot = ingen vert er koblet til på den plassen
cli-no-module-boards = denne KVM-en har ingen { -wireless(case: "prefix") }modul (kort fra 0.16.0 kan ha en)
cli-pair-usage = '{ $value }': bruk `wireless pair` eller `wireless pair stop`
cli-pairing-opened = Sammenkoblingen er åpen i { $seconds } s: koble til «{ -product }» på PC-en, nettbrettet eller telefonen.
cli-pairing-digits = Viser den seks sifre, skriv dem på KVM-ens tastatur og trykk Enter.
cli-six-digits = de seks sifrene verten viser
cli-no-passkey-wanted = ingen vert venter på en kode
cli-slot-or-all = plass 1-4 eller all
cli-slot = plass 1-4
cli-no-profiles = denne fastvaren har ingen profiler
cli-profile-not-in-use = profil { $n } er ikke i bruk: odkvmctl config set profiles { $count }
cli-missing-value = profil { $setting }: verdien mangler
cli-nothing-changed = Ingenting ble endret.
cli-unknown-setting = ukjent innstilling '{ $name }'
cli-press-key-within = Trykk på knappen på KVM-en innen { $seconds } s for å bekrefte…
cli-saved = lagret
cli-factory-restored = fabrikkinnstillingene er gjenopprettet
cli-reading = leser { $file }
cli-firmware-for = fastvare { $version } for maskinvare { $major }.x
cli-update-file = Fastvaren: mappen til en utgivelse, kvm-rp2354.bin eller en .uf2 (standard: fastvaren som følger med dette programmet)
cli-update-module = Bare { -wireless(case: "prefix") }modulens fastvare (kvm-module-*.bin fra KVM-ens utgivelse), uansett hva den kjører nå
cli-boot-no-drive = stasjonen er ikke montert
cli-no-firmware = ingen fastvare oppgitt, og ingen følger med dette programmet
cli-no-kvm-anywhere = ingen { -product } på en PC-port, og ingen i oppstartslasteren på PWR/SERVICE-porten
cli-boot-several = flere kort i oppstartslasteren: koble til ett om gangen
cli-boot-unknown = Uten det kan ikke odkvmctl skille en KVM fra et nytt kort. Kopier selv kvm-rp2354.uf2 (en KVM med fastvare) eller kvm-first.uf2 (et nytt kort) til RP2350-stasjonen.

## Skjermhopp (funksjonens navn er termen -hop)

page-screens = { -hop }
switch-source-edge = pekeren krysset en skjermkant
switch-source-box = knappen på en svitsjeboks
hop-line = { -hop }: { $state }
hop-state-off = av i denne profilen
hop-state-active = på
hop-state-no-absolute = trenger den absolutte pekeren
hop-state-not-normalized = trenger museporten i modusen Normalisert
hop-state-no-screens = den aktive datamaskinen har ingen skjerm i profilens oppsett
hop-state-boot-protocol = av mens PC-en er i fastvareoppsettet sitt
accel-flat = Lineær (bare hastighet)
accel-precision = Presisjonskurve, som på Windows
accel-adaptive = Adaptiv, som på Linux
mapping-desktop = Over alle skjermene sine (Linux)
mapping-main-screen = Bare på hovedskjermen sin (Windows)
mapping-cursor-screen = På skjermen der markøren er (macOS)
units-physical = fysiske piksler (Windows, X11)
units-logical = logiske piksler (Wayland, macOS)
bt-pointer-absolute = Absolutt (nøyaktig)
bt-pointer-relative = Relativ (for systemer uten absolutt peker)
parse-screen = '{ $value }': skriv en skjerm som pc1 2560x1440 150% at 1920,0 desk 0,0 (pc1, pc2, eller host1–host4 for en { -wireless(case: "lower") } vert; skalering og posisjoner kan utelates; legg til no-hop for å holde pekeren unna den, fixed for å beholde plassen på datamaskinen), eller off
parse-range = '{ $value }': et tall fra { $min } til { $max }
screens-none-found = fant ingen skjermer
screens-xrandr-missing = kan ikke kjøre xrandr for å liste skjermene ({ $error })
screens-xrandr-failed = xrandr klarte ikke å liste skjermene: { $error }
screens-macos-failed = macOS klarte ikke å liste skjermene
screens-unsupported-os = å finne skjermene støttes bare på Windows, macOS og Linux
profile-hop = Hopp
profile-hop-hover = { -hop } i denne profilen (egen side)
hop-what = KVM-en flytter pekeren selv, over skjermene som er satt opp nedenfor. Skyv den over en kant inn på en annen datamaskins skjerm (den andre PC-ens eller en { -wireless(case: "lower") } verts), så bytter KVM-en til den, tastaturet også.
hop-turn-on-absolute = Slå på den absolutte pekeren
hop-mouse-normalized = Kjør museporten normalisert i denne profilen
hop-in-profiles = Oppsett i hver profil
hop-profile-active = { $name } (aktiv)
hop-absolute-pointer = Absolutt peker på KVM-ens mus
hop-absolute-pointer-note = { -hop } trenger den. Å slå den på eller av får begge PC-ene til å koble til KVM-ens enheter på nytt én gang.
hop-absolute-separate = Absolutt peker som egen mus (for Mac)
hop-absolute-separate-note = Slå på hvis en Mac ignorerer klikk. Gjelder alle PC-er og tar ett USB-endepunkt fra speilede enheter og Vial. En endring får begge PC-ene til å koble til KVM-ens enheter på nytt én gang.
hop-absolute-shared = Ingen USB-endepunkter er ledige, så den absolutte pekeren deler musens grensesnitt, og en Mac kan ignorere klikk. Frigjør ett: Vial, XInput-kontrolleren, mikrofonen eller en speilet enhet.
hop-arrangement = Oppsett
hop-arrangement-note = Dra skjermene dit de står. Pekeren går over der to skjermer møtes, og hopper over et mellomrom mellom dem; en kant uten noe ved siden av holder pekeren tilbake.
hop-overlap = Noen skjermer overlapper: pekeren kan ikke gå mellom dem. En skjerm koblet til begge PC-ene: slå av { -hop(case: "lower") } for den på PC-en som ikke viser den, og legg den oppå skjermen til den andre PC-en.
hop-add-screen = Legg til en skjerm for { $pc }
hop-detect = Finn skjermene til { $pc }
hop-detect-hover = Denne datamaskinens skjermer, med oppløsning, skalering og plassering i skjerminnstillingene
hop-remove-screen = Fjern
hop-draft = Ikke tatt i bruk ennå: KVM-en beholder oppsettet sitt til du tar endringene i bruk.
hop-applying = Tatt i bruk: venter på at KVM-en bekrefter. Avviser den, blir endringene her så du kan prøve igjen.
hop-apply = Bruk
hop-discard = Forkast endringene
hop-mapping-of = { $pc } plasserer pekeren
hop-units-of = Enhetene i skjerminnstillingene til { $pc }
hop-arrangement-none = ingen (av)
hop-arrangement-in-use = { $name } (i bruk)
hop-arrangement-name = Navn
hop-bt-pointer-of = Pekeren til { $host }
hop-bt-pointer-note = En { -wireless(case: "lower") } vert får en absolutt peker som PC-ene: markøren havner nøyaktig der KVM-ens peker er. Et system som ikke tar en absolutt peker (noen nettbrett og telefoner), trenger «Relativ»: KVM-en skyver markøren inn i øvre venstre hjørne når pekeren kommer inn på verten, og flytter den derfra. Verten akselererer den bevegelsen, så markøren glir bort fra KVM-ens peker til den skyves mot en kant.
hop-mapping-note = Windows legger en absolutt peker bare på hovedskjermen. KVM-en når de andre skjermene ved å flytte markøren dit slik en mus gjør, og Windows akselererer det: slå av «Forbedre pekerpresisjon» på en slik PC for nøyaktige kanter, eller la { -product } kjøre på den, som da setter markøren dit selv.
hop-macos-note = En Mac: på skjermen der markøren er, i logiske piksler (macOS teller punkter: en Retina-skjerm på 200 % er halvparten så bred som oppløsningen). Å finne skjermene på selve Mac-en stiller inn begge. macOS legger en absolutt peker på skjermen der markøren er; KVM-en flytter derfor markøren til en annen skjerm selv, med et kort skyv over kanten mellom dem. En styreflate eller mus på Mac-en som flytter markøren til en annen skjerm, villeder den til neste overgang; med { -product } kjørende på Mac-en vet den det, og med markørplassering slått på går markøren nøyaktig dit pekeren er.
hop-mapping-windows = Denne datamaskinen kjører Windows, som legger den absolutte pekeren bare på hovedskjermen: med et annet valg havner pekeren feil sted, og de andre skjermene kan ikke nås. Velg «Bare på hovedskjermen sin (Windows)».
hop-mapping-macos = Denne datamaskinen kjører macOS, som teller skjermene i logiske piksler (punkter) og legger en absolutt peker på skjermen der markøren er: velg «På skjermen der markøren er (macOS)» og «logiske piksler (Wayland, macOS)», slik det å finne skjermene gjør.
hop-place-cursor-windows = Sett markøren fra denne appen på denne datamaskinens andre skjermer
hop-place-cursor-macos = Sett markøren fra denne appen på alle denne datamaskinens skjermer
hop-place-cursor-hover = Valgfritt: markøren havner nøyaktig der KVM-ens peker er, uansett hva systemets akselerasjon gjør med bevegelsen. Uten denne appen, eller med dette slått av, bruker KVM-en sin absolutte peker og, der den ikke når, relativ bevegelse.
hop-place-placing = Markøren settes.
hop-place-no-kvm = Ingen plassering: ingen KVM svarer.
hop-place-mismatch = Plasserer ikke: KVM-ens fastvare er en annen versjon enn dette programmet.
hop-place-not-allowed = Ingen plassering ennå: macOS lar denne appen flytte markøren når den er tillatt under Systeminnstillinger, Personvern og sikkerhet, Tilgjengelighet.
hop-place-allow = Tillat …
hop-place-other-desktop = Ingen plassering nå: påloggingen, låseskjermen eller en administratorforespørsel har inndataene. KVM-en flytter pekeren på sin egen måte så lenge.
hop-place-refused = Ingen plassering nå: Windows avslo (et administratorvindu i forgrunnen?). KVM-en flytter pekeren på sin egen måte så lenge og spør igjen snart.
hop-no-screens = Ingen skjermer ennå: legg til én for hver datamaskin.
hop-main-screen = hovedskjerm
hop-screen-hover = Klikk for å endre (klikk igjen for en skjerm under), dra for å flytte
hop-screen-pc = Datamaskin
hop-screen-resolution = Oppløsning
hop-screen-scale = Skalering
hop-screen-desk = Plassering på datamaskinen
hop-screen-at = Plassering her
hop-screen-used = { -hop } går inn på den
hop-screen-used-note = Av for en skjerm koblet til begge PC-ene som viser den andre: legg den oppå skjermen til den PC-en. PC-en regner den med likevel, så pekeren havner på riktig sted på de andre skjermene.
hop-screen-off-short = uten { -hop(case: "lower") }
hop-screen-desk-note = Hvor skjermen er i skjerminnstillingene til datamaskinen sin, i den datamaskinens piksler (logiske på et Wayland-skrivebord). På Windows er hovedskjermen på 0, 0.
hop-detected = { $count ->
    [one] { $pc } har nå 1 skjerm, slik denne datamaskinen har.
   *[other] { $pc } har nå { $count } skjermer, slik denne datamaskinen har.
} { $pc } plasserer pekeren: { $mapping }.
hop-pointer = Peker
hop-accel = Akselerasjon
hop-speed = Hastighet
hop-resistance = Kantmotstand
hop-corner = Hjørner
hop-pointer-note = Datamaskinene akselererer ikke en absolutt peker, så KVM-en gjør det. Kantmotstand er hvor langt pekeren må skyves mot en kant før den går over til en annen datamaskin; hjørner er hvor langt fra hver ende av kanten den aldri går over, så hjørnene er lette å treffe. Når du drar noe, går den aldri over.
cli-screens = Skjermhopp: oppsettene av datamaskinenes skjermer og hvordan pekeren beveger seg
cli-screens-list = Vis oppsettene og pekerinnstillingene
cli-screens-detect = Legg denne datamaskinens skjermer inn i oppsettet
cli-screens-which-pc = KVM-en sier ikke hvilken PC denne datamaskinen er (simulatoren eller serviceporten): still inn skjermene med odkvmctl config set arrangement0-screen0 … i stedet
cli-hop-mapping = { $pc } plasserer pekeren: { $mapping }
cli-hop-units = Skjerminnstillingene til { $pc } teller i { $units }
cli-hop-pointer = Peker: { $accel }, hastighet { $speed }, kantmotstand { $resistance } px, hjørner { $corner } px
cli-screens-arrangement = Oppsettet, som nummer (0–3) eller navn; standard er den aktive profilens
cli-no-arrangement = ikke noe oppsett '{ $which }': et tall fra 0 til 3 eller et navn
cli-arrangement-unused = i ingen profil
cli-arrangement-used = i { $profiles }
cli-hop-bt-pointer = Pekeren til { $host }: { $pointer }
cli-profile-no-hop = ikke { -hop(case: "lower") }
cli-profile-hop = { -hop(case: "lower") }: { $name }
hop-out-of-date = Skjerminnstillingene på denne datamaskinen avviker fra KVM-ens kopi av skjermene, så pekeren havner på feil sted her: finn skjermene på nytt.
cli-hop-out-of-date = { hop-out-of-date } (odkvmctl screens detect)

## Wireless devices (keyboards, mice paired with the module) and where each device's input goes

mode-off = Av (det den sender, går ingen steder)
route-follow = Følger den aktive verten
route-pin = Låst til { $host }
device-wireless-n = { -wireless(case: "prefix-title") } enhet { $n }
device-kind-keyboard = tastatur
device-kind-mouse = mus
device-kind-gamepad = spillkontroller
device-kind-pen = penn
device-kind-touchpad = styreplate
device-kind-presenter = presentasjonsfjernkontroll
device-kind-phone = telefon
device-kind-computer = datamaskin
device-kind-headset = hodesett
device-kind-headphones = hodetelefoner
device-kind-speaker = høyttaler
device-kind-other = inndataenhet
device-pairing-connecting = Kobler til…
device-pairing-pairing = Sammenkobler…
device-pairing-reading = Leser hva den sender…
device-pairing-paired = Koblet til
device-pairing-failed = Sammenkoblingen mislyktes: sett enheten i sammenkoblingsmodus nær KVM-en og prøv igjen
parse-profile-routes = '{ $value }': åtte rutinger i samme rekkefølge, hver follow, pc1, pc2 eller host1–host4
cli-device = De { -wireless(case: "plural") } enhetene (tastaturer, mus) på KVM-er med modulen: list dem opp (standard), let etter én og koble den til, glem én, sett modus eller ruting
cli-keymap = Tastekart: vis dem, sett hva en kontroll eller en akse gjør, lær kontroller, gi en profil et tastekart
cli-keymap-show = Hva et tastekart (0–3; alle uten) gjør annerledes enn et nytt, og hvilke profiler som bruker det
cli-keymap-set = Sett hva en kontroll gjør i et lag av et tastekart: <tastekart 0–3> <lag 0–7> <kontroll> <tastekode>
cli-keymap-axis = Sett hva en akse gjør i et lag av et tastekart
cli-keymap-axis-input = mouse-x, mouse-y, wheel, pan, x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-keymap-axis-target = trans, none, mouse-x, mouse-y, wheel, pan, buttons, pad-x … pad-dial
cli-keymap-axis-deadzone = Dødsone, i prosent av fullt utslag
cli-keymap-axis-param = Stikke til mus: steg per 8 ms ved fullt utslag; mus til stikke: hvor fort den fjærer tilbake (256-deler per 8 ms, 0: ikke i det hele tatt); til knapper: terskelen (256-deler)
cli-keymap-learn = Skriv ut kontrollene til de normaliserte enhetene mens du bruker dem, i noen sekunder
cli-keymap-use = Gi en profil (0–7) et tastekart (0–3) eller ingen
cli-keymap-range = tastekart er 0–3, lag 0–7
cli-keymap-title = Tastekart { $keymap } (brukes av: { $profiles })
cli-keymap-unused = ingen profil
cli-keymap-entry = lag { $layer }: { $control } → { $keycode }
cli-keymap-axis-entry = lag { $layer }: { $axis } → { $target } × { $scale }
cli-keymap-fresh = som nytt: hver kontroll gjør det som står på den
cli-keymap-learning = Bruk kontrollene du vil vite navnet på ({ $seconds } s) …
cli-keymap-used = Profil { $profile } bruker tastekart { $keymap }.
cli-control-down = trykket
cli-control-up = sluppet
cli-ev-control = kontroll { $control } { $state }
cli-ev-axis = akse { $axis }: { $value }
cli-calibrate = En spillkontrolls akser: vis kalibreringen, mål den, sett eller tilbakestill den
cli-calibrate-device = keyboard, mouse, other, wireless1 … wireless4
cli-calibrate-show = Hver akses minimum, midte, maksimum og dødsone
cli-calibrate-set = Sett en akse: minimum, midte, maksimum (−32767 … 32767) og dødsonen (256-deler)
cli-calibrate-measure = Mål: beveg hver stikke og avtrekker helt ut, og slipp så
cli-calibrate-reset = Tilbake til ukalibrert
cli-calibrate-not-pad = bare en spillkontrolls akser kalibreres (x … accelerator)
cli-calibrate-move = Beveg hver stikke og avtrekker helt ut ({ $seconds } s) …
cli-calibrate-let-go = Slipp alt …
cli-base-layer = En enhets grunnlag: tastene og knappene leses først på dette laget (et makrotastatur, et ekstra tastatur)
cli-base-layer-layer = 1 … 7, eller 0 for ingen; utelat for å vise det
cli-base-layer-show = { $device }: leses først på lag { $layer }
cli-base-layer-none = { $device }: intet grunnlag (de felles lagene)
cli-base-layer-bad = { $value } er ikke et lag: 0 … { $last }
cli-calibration = { $axis }: { $min } … { $centre } … { $max }, dødsone { $deadzone }
cli-monitor = En enhets råe rapporter etter hvert som de endres, og feltene beskrivelsen erklærer: for å finne bitene en feltoverstyring skal lese
cli-monitor-iface = Grensesnitt { $iface }: { $fields } felt
cli-monitor-field = rapport { $id }, bit { $bit }: { $count } × { $bits } biter, usage { $usage }
cli-monitor-start = Bruk enheten ({ $seconds } s); endrede byte er merket med * …
cli-monitor-report = { $iface }: { $bytes }
cli-field = En enhets feltoverstyringer: biter i rapportene lest som spillkontrollknapper eller -akser
cli-field-list = Enhetens feltoverstyringer
cli-field-set = Gjør biter til en kontroll: <n 0–7> <grensesnitt> <rapport-ID (0: ingen)> <første bit etter rapport-ID-en> <biter 1–16> <mål>
cli-field-target = pad1–pad32, eller en akse: x, y, z, rx, ry, rz, slider, dial, brake, accelerator
cli-field-remove = Fjern en feltoverstyring
cli-field-entry = { $n }: grensesnitt { $iface }, rapport { $id }, { $bits } biter fra bit { $bit } → { $target } { $flags }
cli-field-target-bad = '{ $value }': ikke et mål (pad1–pad32, eller en akse: x, y, z, rx, ry, rz, slider, dial, brake, accelerator)
cli-outputs = Hva hver vert tilbys og tok: tastatur, mus, medietaster, absolutt peker, spillkontroll
cli-outputs-none = { $host }: ingenting (ikke satt opp)
cli-outputs-all = { $host }: { $outputs }
cli-outputs-idle = { $host }: tar ingenting nå (tilbudt: { $outputs })
cli-outputs-some = { $host }: { $taken }; ikke tatt: { $left }
cli-layout = Hver verts tastaturoppsett, som makrotekst skrives gjennom (og som appens tastaturbilde viser)
cli-layout-host = pc1, pc2, host1 … host4
cli-layout-name = us, gb, de, ch, fr, es, it, pt, no, se, dk, jp, br
cli-layout-entry = { $host }: { $layout }
cli-device-map-which = keyboard, mouse, other, wireless1 … wireless4, eller plassen 1–4 til en { -wireless(case: "lower") } enhet
cli-device-map-iface = Grensesnitt { $iface }:
cli-keymap-fallback = Gi en profil (0–7) et tastekart (0–3) for en vert som ikke tar noen spillkontroll, eller ingen
cli-keymap-fallback-used = Der spillkontrollen ikke kan gå, bruker profil { $profile } tastekart { $keymap }.
cli-keymap-macro = Makroene: vis dem, eller sett ett: <n 0–15> <steg> … (none: tomt)
cli-keymap-macro-steps = text:hei, tap:ctrl+c, down:shift, up:shift, delay:100 (tastekoder som for keymap set)
cli-keymap-dance = Tap dance: vis dem, eller sett én: <n 0–31> <trykk> [<hold> [<dobbelttrykk> [<trykk og hold>]]]
cli-keymap-dance-term = Trykktiden i ms (0: innstillingens)
cli-keymap-combo = Kombinasjonene: vis dem, eller sett én: <n 0–31> <tastekoder> <utdata>
cli-keymap-combo-keys = Opptil fire tastekoder, kommaseparert (pad1,pad2), eller none
cli-combo-keys = En kombinasjon har én til fire tastekoder, kommaseparert
cli-keymap-override = Tasteoverstyringene: vis dem, eller sett én: <n 0–31> <utløser> <erstatning>
cli-keymap-override-mods = Modifikatorer som må holdes (ctrl+shift)
cli-keymap-override-negative = Modifikatorer som ikke må holdes
cli-keymap-override-suppress = Modifikatorer som holdes tilbake mens den erstatter
cli-keymap-override-layers = Lagene den virker på, kommaseparert (standard: alle)
cli-keymap-off = Lagre den avslått
cli-keymap-repeat = Alternate repeat-tastene: vis dem, eller sett én: <n 0–31> <tastekode> <alternativ>
cli-keymap-repeat-mods = Modifikatorer den tillater
cli-keymap-setting = Tastekartenes QMK-innstillinger: vis dem, eller sett én: <navn> <verdi>
cli-macro-entry = makro { $n }: { $steps }
cli-macro-empty = makro { $n }: tomt
cli-macro-range = makroer er 0–{ $max }
cli-macro-too-long = makroene får ikke plass i sine 2 KB (eller et tekststeg har et tegn utenfor ASCII)
cli-dance-entry = tap dance { $n }: trykk { $tap }, hold { $hold }, dobbelttrykk { $double }, trykk og hold { $taphold }, tid { $term } ms
cli-combo-entry = kombinasjon { $n }: { $keys } → { $output }
cli-override-entry = tasteoverstyring { $n }: { $mods }+{ $trigger } → { $replacement } ({ $state })
cli-repeat-entry = alternate repeat { $n }: { $keycode } → { $alt } ({ $state })
cli-entry-on = på
cli-entry-off = av
cli-setting-entry = { $name } = { $value }
cli-device-list = De fire enhetsplassene: tilstand, navn, adresse; under letingen enhetene som er funnet
cli-device-scan = Let etter enheter å koble til i 60 s, og list dem opp etter hvert som de dukker opp (sett enheten i sammenkoblingsmodus)
cli-device-scan-stop = stop avslutter letingen tidlig
cli-device-pair = Koble til en enhet som er funnet: nummeret i listen, eller adressen
cli-device-forget = Glem en enhets sammenkobling: plass 1-4, eller all
cli-device-log = Vis den trådløse modulens siste logg slik KVM-en tar vare på den: tilkoblinger, paring, hvorfor en enhet ble sluppet
cli-device-log-empty = KVM-en har ingen linjer fra modulens logg ennå.
cli-device-map = Vis rapportkartet KVM-en har for plass 1-4, og hva parseren leser ut av det
cli-device-map-none = KVM-en har ikke noe rapportkart for den plassen (ingen enhet paret, eller kartet ikke lest ennå).
cli-device-map-bytes = Rapportkart, { $bytes } byte:
cli-device-map-ok = KVM-en leser det: { $fields } felt.
cli-device-map-incomplete = KVM-en leser en del av det: { $fields } felt; resten er mer enn den har plass til.
cli-device-map-error = KVM-en kan ikke lese det: { $error }.
cli-route = follow (den aktive verten), eller låst til én: pc1, pc2, host1-host4
cli-profile-route = For en enhet også rutingen: follow, pc1, pc2, host1-host4
cli-ev-devices-changed = De { -wireless(case: "plural") } enhetene: leting eller sammenkobling endret
cli-ev-device-changed = { -wireless(case: "lower") } enhet { $slot } endret
cli-pinned = låst
cli-device-slot = Enhet { $slot }
cli-device-ready = tilkoblet
cli-battery = batteri { $percent } %
cli-scan-open = Leter etter enheter: { $seconds } s igjen, { $found } funnet
cli-scan-usage = '{ $value }': bruk `device scan` eller `device scan stop`
cli-scan-started = Leter etter { -wireless(case: "plural") } enheter i { $seconds } s: sett enheten i sammenkoblingsmodus nær KVM-en. Ctrl-C lar KVM-en lete videre.
cli-scan-ended = Sluttet å lete. Koble til én med `odkvmctl device pair <nummer>`.
cli-device-not-found = fant ingen enhet «{ $which }»: `odkvmctl device scan` lister dem opp
device-passkey = Skriv { $passkey } på tastaturet, og trykk Enter.
make-active = Gjør aktiv
device = Enhet
routing = Det den sender går til
port-module-short = { -wireless(case: "prefix") }modulen
pair-new-device = Koble til en enhet
pair-device-note = Leter etter tastaturer og mus i ett minutt. Sett enheten i sammenkoblingsmodus nær KVM-en; den dukker opp nedenfor. Et tastatur som ber om det, får seks sifre å skrive på det, og så Enter.
look-for-devices = Let etter enheter
looking = Leter · { $seconds } s
found-none = Ingenting funnet ennå
device-slots-full = Glem en enhet først: alle fire plassene er i bruk
devices = Enheter
devices-note = Tilkoblede enheter er KVM-ens enheter slik portene foran sine er: modusen deres og hvor det de sender går, står på siden Porter, i hver profil. En låst enhet skriver til verten sin uansett hvilken som er aktiv.
device-away = borte
device-unsupported = støttes ikke
battery = batteri { $percent } %
forget-device-hover = Fjerner sammenkoblingen. For å koble den til igjen setter du enheten i sammenkoblingsmodus.
ev-device-paired = Koblet til: { $device } ({ -wireless(case: "lower") } enhet { $slot })
ev-device-forgot = Glemte den { -wireless(case: "plural") } enheten { $device }

## Erasing every wireless pairing
bt-erase-title = Slett alle paringer
bt-erase-note = Glemmer alle verter og enheter den trådløse modulen har paret og alle nøkler den har, og starter den på nytt: når paring stadig mislykkes, eller en vert parer og faller av med en gang. Fjern også KVM-en på vertene og enhetene, og par dem på nytt.
bt-erase-button = Slett alle paringer…
bt-erase-really = Alle verter og enheter må pares på nytt.
bt-erase-confirm = Slett dem
cli-wireless-erase = Glem alle verter og enheter den trådløse modulen har paret og alle nøkler den har, og start den på nytt (når paring stadig mislykkes)
cli-wireless-erased = Modulen glemmer alle paringer og starter på nytt. Fjern også KVM-en på vertene og enhetene, og par dem på nytt.
cli-hosts-allow = La en { -wireless(case: "lower") } vert styre KVM-en gjennom modulen, bekreftet med KVM-ens knapp: fra en PC, oppgi vertens plass; på verten selv, ingen
cli-hosts-allow-slot = vertens plass (1–4); ingen: denne datamaskinen, som når KVM-en over den { -wireless(case: "plural") } forbindelsen
cli-hosts-disallow = Den { -wireless(case: "plural") } verten på denne plassen får ikke lenger styre KVM-en
cli-allow-needs-slot = denne datamaskinen når KVM-en over USB: oppgi plassen til den { -wireless(case: "plural") } verten (1–4)
cli-allowed-here = Denne datamaskinen får nå styre KVM-en over den { -wireless(case: "plural") } forbindelsen.
cli-host-allowed = { -wireless(case: "prefix-title") } vert { $slot } får nå styre KVM-en.
host-may-control = får styre KVM-en
host-controls-now = programvaren dens er tilkoblet
cli-this-computer-host = denne datamaskinen
cli-list-wireless = { -wireless }
module-adopt-note = Dette ESP32-kortet kjører annen fastvare, så KVM-en lar det være. Det kan bli { -wireless(case: "prefix") }modulen i stedet.
module-adopt = Gjør det til { -wireless(case: "prefix") }modulen…
module-adopt-really = Fastvaren på det blir erstattet med { -wireless(case: "prefix") }modulens.
module-adopt-confirm = Erstatt fastvaren
cli-wireless-adopt = Gjør ESP32-kortet på en frontport til { -wireless(case: "prefix") }modulen og erstatt fastvaren på det (et kort KVM-en lar være fordi det kjører annen fastvare)
cli-wireless-adopt-port = Frontporten kortet står i: keyboard, mouse eller other
cli-wireless-adopt-firmware = Utgivelsesmappen modulens fastvare hentes fra (standard: den som fulgte med odkvmctl)
cli-adopting = Kortet på porten { $port } blir { -wireless(case: "prefix") }modulen: venter på det i ROM-en…
cli-adopt-busy = denne KVM-en har allerede en { -wireless(case: "prefix") }modul
cli-adopt-empty = ingenting på porten { $port }
cli-adopt-not-taken = kortet på porten { $port } ble ikke { -wireless(case: "prefix") }modulen ({ $state })

## Sikkerhetskopier av innstillingene til KVM-en (software.md §9)
cli-backup = Ta sikkerhetskopi av innstillingene til KVM-en: kvm-settings.json ved siden av appens innstillinger, og en datert kopi i mappen backups
cli-backup-folder = Skriv bare den daterte kopien, i denne mappen
cli-backup-sim = Den simulerte KVM-en: { $settings } innstillinger, { $devices } enheter med kalibrering. Ingenting skrives; --folder skriver den dit.
cli-restore = Gjenopprett innstillingene til KVM-en fra en sikkerhetskopi
cli-restore-file = Sikkerhetskopifilen; uten den, velg en fra mappen med sikkerhetskopier
cli-restore-unreadable = { $file } er ikke en sikkerhetskopi av innstillingene til KVM-en, eller den er skadet
cli-restore-confirm = Gjenopprette den på denne KVM-en? [j/N]
cli-restore-cancelled = Avbrutt.
cli-restore-none = Ingen sikkerhetskopier ennå: odkvmctl backup lager en.
cli-restore-pick = Sikkerhetskopier, den nyeste først:
cli-restore-choose = Hvilken?
cli-update-backup = Innstillingene før oppdateringen: { $file }
cli-update-no-backup = Ingen kopi av innstillingene før oppdateringen: { $reason }
backup-title = Sikkerhetskopier av innstillingene til KVM-en
backup-note = En kopi av alt KVM-en tar vare på: profiler, hurtigtaster, tastaturoppsett og makroer, skjermhopp, kalibreringen av enhetene. Den henter alt tilbake etter en tilbakestilling, eller på et annet kort. Bluetooth-paringer er ikke med.
backup-now = Ta sikkerhetskopi nå
backup-to-folder = Lagre en kopi et annet sted…
backup-sim-not-written = Den simulerte KVM-en: ingenting skrevet. Ta sikkerhetskopi til en mappe for å beholde innstillingene.
backup-written = Lagret som { $files }
backup-not-written = Sikkerhetskopien kunne ikke skrives: { $reason }
backup-restore = Gjenopprett en sikkerhetskopi
backup-none = Ingen sikkerhetskopier ennå: «Ta sikkerhetskopi nå» lager den første.
backup-open = Gjenopprett fra en fil…
backup-unreadable = Denne filen er ikke en sikkerhetskopi av innstillingene til KVM-en, eller den er skadet.
backup-format = Denne sikkerhetskopien har format { $format }, som denne versjonen ikke kan lese. Ingenting ble gjenopprettet.
backup-no-kvm = Denne sikkerhetskopien sier ikke hvilken KVM den kommer fra. Ingenting ble gjenopprettet.
backup-made = Laget { $date }, fastvare { $fw } på maskinvare { $board }
backup-made-why = { $reason }, på datamaskinen { $computer }
backup-reason-manual = På forespørsel
backup-reason-before-restore = Før en gjenoppretting
backup-reason-before-flash = Før en fastvareoppdatering
backup-other-kvm = Den kommer fra en annen KVM (serienummer { $serial }): greit etter et kortbytte, men bekreft først.
backup-confirm = Gjenopprett den på denne KVM-en likevel
backup-nothing = Å gjenopprette den ville ikke endre noe.
backup-diff = { $count ->
    [one] Å gjenopprette den endrer én ting:
   *[other] Å gjenopprette den endrer { $count } ting:
}
backup-diff-line = { $what }: { $backup } (nå { $now })
backup-diff-short = { $what }: { $backup }
backup-diff-absent = ingen
backup-diff-screens = «{ $name }», { $count ->
    [one] én skjerm
   *[other] { $count } skjermer
}
backup-diff-keys = { $count ->
    [one] én tast er ulik
   *[other] { $count } taster er ulike
}
backup-diff-rules = { $count ->
    [one] én akseregel
   *[other] { $count } akseregler
}
backup-diff-bytes = { $count } byte
backup-diff-entries = { $count } i bruk
backup-diff-device = { $axes } kalibrerte akser, { $overrides } overstyrte felt
backup-diff-other-device = en annen enhet, eller ingen
backup-locked = Konfigurasjon fra programvare er slått av: slå den på igjen ovenfor for å gjenopprette.
backup-restore-it = Gjenopprett
backup-choose = Gjenopprett en sikkerhetskopi…
backup-close = Lukk
backup-pick = Velg en sikkerhetskopi til venstre for å se hva gjenopprettingen ville endre.
backup-pick-web = Åpne en sikkerhetskopifil for å se hva gjenopprettingen ville endre.
backup-auto = En sikkerhetskopi tas også av seg selv før hver fastvareoppdatering og hver gjenoppretting.
backup-auto-web = En sikkerhetskopi er en fil i nettleserens nedlastinger. Før hver gjenoppretting havner også innstillingene slik de var der.
backup-done = Sikkerhetskopi tatt.
backup-col-made = Laget
backup-col-why = Hvorfor
backup-col-firmware = Fastvare
backup-age-now = akkurat nå
backup-age-minutes = { $count ->
    [one] for ett minutt siden
   *[other] for { $count } minutter siden
}
backup-age-hours = { $count ->
    [one] for en time siden
   *[other] for { $count } timer siden
}
backup-age-days = { $count ->
    [one] for en dag siden
   *[other] for { $count } dager siden
}
backup-age-unknown = ukjent dato
backup-other-kvm-short = en annen KVM
backup-unreadable-short = kan ikke leses
backup-picked = { $why }, { $when }
backup-picked-made = Laget { $date } på { $computer }, med fastvare { $fw } på maskinvare { $board }.
backup-restore-first = De nåværende innstillingene sikkerhetskopieres først, så dette kan angres.
backup-undo = For å angre, gjenopprett den nyeste «{ $why }»-kopien i listen.
backup-undo-web = Innstillingene slik de var ligger i nedlastingene som { $file }: gjenopprett den filen for å angre.
backup-restoring = Gjenoppretter…
backup-waiting = KVM-en venter på knappen sin: trykk på den for å bekrefte.
backup-restored = Gjenopprettet: { $count } endret, { $skipped } utelatt.
backup-before = Innstillingene før gjenopprettingen: { $file }
backup-skipped = { $what }: { $why }
backup-restore-failed = Gjenopprettingen mislyktes: { $reason }
backup-skip-refused = KVM-en avviste det: { $error }
backup-skip-unknown-setting = en innstilling denne versjonen ikke kjenner
backup-skip-not-in-backup = ikke i sikkerhetskopien
backup-skip-damaged = skadet i sikkerhetskopien
backup-skip-device-absent = enheten er ikke koblet til
backup-skip-other-device = en annen enhet er koblet til der nå

page-sound = Lyd
sound-output = Lydutgang
sound-output-note = Koble et USB-lydkort (DAC) til porten Aux 1: Alle PC-ene spiller på det samtidig, uansett hvilken som har tastaturet.
sound-test = Spill en testtone
sound-pcs = PC-ene
sound-card = Gi hver PC et lydkort som spiller her
sound-card-note = PC-ene ser det som «OpenDynKVM Sound»; velg det der som utgang. Når dette slås på eller av, kobles KVM-en til PC-ene på nytt et øyeblikk.
sound-card-hosts-note = { -wireless } verter med LE Audio får det også, over forbindelsen de har: nyere PC-er med Windows 11 og Android-telefoner. For de andre trykker du «{ host-sound-button }» på siden «{ page-wireless }».
sound-mix = Volum
sound-master = Alt
sound-mute = Demp
sound-playing = spiller
sound-mic = Mikrofon
sound-mic-off = Av: PC-ene har ingen mikrofon
sound-mic-every = Alle PC-ene
sound-mic-active = Den som har tastaturet
sound-mic-route = Høres av
sound-mic-volume = Volum
sound-mic-note = PC-ene ser den som «OpenDynKVM Microphone»; velg den der som inngang. Med «{ sound-mic-every }» hører to samtidige samtaler deg begge to. Når den slås på eller av, kobles KVM-en til PC-ene på nytt et øyeblikk.
sound-phone = Bluetooth-telefon
sound-headset-ready = Bluetooth-hodesettet er tilkoblet; ingenting spilles.
sound-headset-plays = Spiller på Bluetooth-hodesettet.
sound-headset-talks = Bluetooth-hodesettet er i en samtale: Mikrofonen er på.
sound-headset-talks-note = Mens en PC bruker mikrofonen i hodesettet, spilles alt der i telefonkvalitet: Bluetooth har ikke plass til begge deler.
sound-phone-ready = Bluetooth-telefonen er tilkoblet; den spiller ikke.
sound-phone-plays = Bluetooth-telefonen spiller med.
