# OpenDynKVM cases

Two 3D-printable cases, each a **tray**, a flat **lid** with the OpenDynKVM logo raised on it, and **spacers**,
generated from the boards:

- [The KVM's case](#the-kvms-case) (this folder), for board 0.21.0.
- [The extension box case](#the-extension-box-case) (`box/`), one case for both the Type A and the Type B box.

Both use the same hardware: M3 × 20 countersunk screws and the same 10 mm printed spacers.

## The KVM's case

Four M3 screws through the lid, the spacers and the board's four mounting holes hold everything together. It is
built for board 0.21.0: four USB-A ports at a 26 mm pitch in the front, the six side LEDs on the board's underside
(their windows are below the board, and the two front corner posts leave them room), and four USB-C receptacles in
the rear, four PC receptacles (PC1, PC3, PC4 and PC2, in the panel order). Boards 0.12.0 to 0.19.0 need the case
from their own commit (`git
show hw-vX.Y.Z:hardware/case/...`, or `board_facts.py` and `gen_case.py` run on that board): 0.20.0 added a rear
LINK USB-C (J1801, replacing 0.19.0's JST SH extension connector), which board 0.21.0 removed entirely.

![The case, assembled](case.svg)

| File | What |
|---|---|
| `tray.3mf`, `lid.3mf`, `spacers.3mf` | For the slicer, already in print orientation |
| `case.step` | The assembled case for editing in CAD: exact geometry, one named solid per part, and a simple reference model of the board (not printed) |
| `gen_case.py`, `gen_case.py.lock` | Builds all of the above from `board.json` (Python, [build123d](https://github.com/gumyr/build123d)); the lock pins its environment |
| `board_facts.py` | Writes `board.json`: the board outline, holes, connectors, LEDs, key and every part's footprint, from `../kvm.kicad_pcb` |
| `fit_check.py` | Checks a generated case against the board's real 3D models (below) |

Size: 127.1 × 85.7 × 21.1 mm, plus the 0.8 mm logo.

### Assembly

1. Lay the board in the tray, the USB-C ports to the rear: it drops straight in, and the ports line up with the
   openings.
2. Put a spacer on each mounting hole.
3. Lower the lid over the key: the keycap goes through its cutout (19.6 mm, for an 18 mm keycap) and stands about
   8.5 mm proud of the lid.
4. Screw down the four corners, gently: the screws cut their own thread in the posts and clamp the board between the
   posts and the spacers.

The small hole beside the logo is over SW501, the bootloader button: a paper clip reaches it ("hold the pinhole
button while plugging in", [README](../../README.md#first-start-of-a-new-board)). Since 0.20.0 it sits at the rear,
between the logo and the edge, and the logo moves forward to keep clear of it. On 0.12.0 boards the five side LEDs
face into the board ([errata E3](../errata.md)), so their windows in the front only glow faintly.

## The extension box case

One case for both extension boxes: the Type A and the Type B board share their outline (70 × 64 mm), the two M3
holes, the three USB-C receptacles, the status LED and the side button ([`extension_base.py`](../extension_base.py)
places them all), and their four video receptacles sit at the same places. The mouths of Type B's DisplayPort and
Type A's 19-pin receptacles are at the same height to within 0.15 mm. So every opening takes the larger plug of the
two, and the generator checks the case against both boards.

![The box case, assembled](box/case.svg)

- **North wall** (PC A, PC B, PC C) and **south wall** (Monitor): a 21 mm notch per video receptacle, open at the top,
  for a cable's overmoulded plug body; the lid closes them.
- **South wall**: windows for the three USB-C receptacles (USB / LINK, LINK, 5 V in).
- **East wall**: a window over the status LED, and a slot for the side button. The button's actuator reaches 6.4 mm
  past the board, through the wall, and stands 1 mm proud of it. The slot is open at the top, so the board drops
  straight in.
- The board has only two holes, both on one line near its west end. Two posts carry it there, and three pins hold
  its east half from below. The east wall rises to the lid's top, and the lid's east edge has a tongue that hooks
  into a slot inside it. Two screws therefore hold the whole lid down.

| File | What |
|---|---|
| `box/tray.3mf`, `box/lid.3mf`, `box/spacers.3mf` | For the slicer, in print orientation (two spacers, the KVM case's) |
| `box/case.step` | The assembled case for CAD, with reference models of both boards (not printed) |
| `box/typeA.json`, `box/typeB.json` | The boards' facts (`board_facts.py --boxes`) |
| `gen_box_case.py`, `gen_box_case.py.lock` | Builds the box case from both JSON files; takes the stack, screws, part heights and logo from `gen_case.py` |

Size: 79.5 × 69.7 × 21.1 mm, plus the 0.8 mm logo.

### Assembly

1. Lay the board in the tray, the video receptacles in the notches: lower it straight down, with the side button's
   actuator going down its slot in the east wall.
2. Put a spacer on each of the two mounting holes.
3. Slide the lid's east edge into the slot inside the east wall, then lower its west edge onto the spacers.
4. Screw down the two screws, gently.

## Printing

PLA or PETG, 0.4 mm nozzle, 0.2 mm layers, no supports. Print each part the way it lies in its file:

- **Tray:** standing on its floor. The windows in the walls bridge 14.5 mm at most. The box tray's slot for the lid's
  tongue is a 1.2 mm overhang along the inside of the east wall.
- **Lid:** flat side down, logo up. For a logo in a second colour: change filament at **2.5 mm** (the logo's first
  layer), or give the part named *logo* its own filament on a multi-material printer. The slicer loads the lid as one
  object with two parts, *lid* and *logo*.
- **Spacers:** standing.

## What else it takes

- M3 × 20 countersunk screws (ISO 10642 or DIN 7991): 4 for the KVM, 2 for a box. They reach 5.9 mm into the post's
  2.5 mm pilot hole and cut their own thread. M3 × 18 reaches only 3.9 mm, M3 × 16 1.9 mm: too little.
- Optional: rubber feet.

For M3 heat-set inserts (M3 × 5.7 mm, 4.6 mm across) instead, set `FASTENER = 'insert'` in `gen_case.py`: the posts
get 4.0 mm holes (other inserts: `INSERT_D`, `INSERT_L`). Press an insert into each post with a soldering iron (about
220 °C for PLA), flush with the top, before the board goes in. The box's posts are thinner (3.2 mm radius, against the
DisplayPort receptacles' legs), and leave 1.2 mm round an insert.

## Changing them

- **By hand:** open `case.step` or `box/case.step` in [FreeCAD](https://www.freecad.org) (or Fusion, Onshape,
  SolidWorks); each part is a solid of its own, in millimetres. Export the changed part as STEP for further editing
  and as 3MF or STL for the slicer. Running the generators again overwrites the STEP and 3MF files, so keep
  hand-edited files under other names.
- **By script:** every dimension is a constant at the top of `gen_case.py` (wall and lid thickness, clearances, the
  sizes of the openings, logo width and height, screws) and, for the box, of `gen_box_case.py` (its walls, the video
  notches, the side button, posts and support pins). Then, from this folder:

  ```sh
  uv run gen_case.py                           # needs uv (https://docs.astral.sh/uv/); the first run sets up its Python
  uv run gen_box_case.py
  uv run gen_case.py --preview /tmp/case       # also line drawings (SVG) of the parts (gen_box_case.py too)
  ```

  The scripts list their own dependencies at their top, pinned by their `.lock` files, and run in an environment of
  their own: OpenCascade has no build for every Python that KiCad uses, so they can't share the repository's.

- **After a board change:** run `uv run board_facts.py` (KVM) or `uv run board_facts.py --boxes` (both boxes) in the
  repository's environment, which reaches KiCad's `pcbnew` ([DEVELOPMENT.md](../../DEVELOPMENT.md)), then the
  generator. Each generator first checks the case against the board(s) and stops with a list if something no longer
  fits. It checks the height of every part above and below the board, and the spacers, posts and pins against the
  parts and through-hole pads around them. It also checks parts that overhang the board's edge, the ribs between the
  openings and the logo's room. For the box it also checks that both boards still have their shared parts in the same
  place, and that both kinds of video receptacle fit the notches. The part heights are in `TOP_PARTS` and
  `UNDER_PARTS` in `gen_case.py`, from the parts' datasheets and 3D models; a footprint it doesn't know stops it too.
- **Then check the fit in 3D:** `uv run fit_check.py` (KVM) or `uv run fit_check.py --boxes` exports the board(s)
  with `kicad-cli` and intersects every printed part with every 3D model on the board. It reports any overlap and
  fails if there is one. The generators' checks work from courtyards, which carry their own margin. This one uses the
  real shapes, but only for parts that have a 3D model (`../tools/fetch_3d.py` fetches them after a fresh clone).
