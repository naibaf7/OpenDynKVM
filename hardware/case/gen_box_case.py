#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11,<3.15"
# dependencies = ["build123d==0.13.0"]
# ///
"""The extension boxes' case: one tray, lid and pair of spacers that fit both the Type A and the Type B board, from
box/typeA.json and box/typeB.json (board_facts.py --boxes), as STEP and 3MF in box/.

    cd hardware/case && uv run gen_box_case.py [--preview DIR]

It runs in the same environment as gen_case.py (pinned by gen_box_case.py.lock) and takes the KVM case's stack,
fasteners, part heights, logo and output helpers from it, so both cases use the same 10 mm spacers and M3 x 20 screws.

The two boards share their outline (70 x 64 mm), the two M3 holes (H701 / H702 on one line, x 122.5), the three USB-C
receptacles, the status LED and the side button (extension_base.py places them all), and the four video receptacles
sit at the same x on both: Type B's DisplayPort XDPF-0205-20S and Type A's 19-pin A19F-S-D have their mouths at the
same height within 0.15 mm.  So one case serves both: every opening is sized for the larger of the two and the checks
run against both boards.

Case frame: X to the east (the side button), Y to the north (PC A / B / C), Z up, origin under the board's centre.

- **Tray:** floor and walls.  The north wall has a notch per PC receptacle and the south wall one for the monitor
  receptacle: open at the top (the lid closes them), wide enough for a cable's plug body (VIDEO_PLUG).  The south wall
  has a window per USB-C receptacle (port A, port B, 5 V in).  The east wall has a window over the status LED and a
  slot for the side button's actuator, open at the top so the board drops straight in; the actuator stands
  BUTTON_PROUD out of the wall.  Two posts carry the board at its holes, three pins (SUPPORT_PINS) under its east
  half, where there are no holes.  The east wall rises to the lid's top and has a slot on its inside that takes the
  lid's tongue.
- **Lid:** a flat plate from the west wall to the raised east wall: a countersunk M3 hole over each post, the
  OpenDynKVM logo raised in the free east half, and a tongue along its east edge that hooks into the east wall, so
  the two screws at the holes hold the whole lid down.
- **Spacers:** two tubes between the board and the lid, the KVM case's.
"""
import argparse
import json
import math
import sys
from pathlib import Path

import gen_case as K
from build123d import (Axis, Box, Color, Compound, Cone, Cylinder, Plane, Pos, Rectangle, RectangleRounded, Rot,
                       chamfer, export_step, extrude, fillet)

HERE = Path(__file__).resolve().parent
OUT = HERE / 'box'
BOARDS = ('typeA', 'typeB')

# ── Stack and walls (mm): the KVM case's floor, board height, spacers and lid (gen_case.py) ─────────────────────────
GAP_WEST = 2.0          # board edge to the west wall: the monitor notch keeps MIN_RIB to the corner
GAP_PORTS = 1.3         # board edge to the north / south wall: the video receptacles stand 1.02 mm past the edge
WALL = 2.0              # west wall
WALL_PORTS = 1.5        # north and south walls (as the KVM case's port walls)
WALL_EAST = 2.4         # east wall: it also takes the lid's tongue
TONGUE = (1.2, 1.2)     # the lid's tongue: thickness, reach into the east wall
LID_CLEAR = 0.2         # the lid against the east wall, the tongue in its slot

# ── Openings ────────────────────────────────────────────────────────────────────────────────────────────────────────
VIDEO_PLUG = (21.0, 11.0)       # a video cable's plug body (w, h): DisplayPort and 19-pin plugs, overmoulded
VIDEO_R = 1.5                   # the notches' bottom corners
VIDEO_FACE = {                  # receptacle face at the board edge (3D models): width, bottom and top above the board
    'Video_Receptacle_XDPF-0205-20S': (17.8, 0.23, 6.73),       # Type B, DisplayPort
    'Video_Receptacle_A19F-S-D': (15.0, 0.56, 6.11),            # Type A, 19-pin
}
BUTTON_REACH = 6.43             # the side button's actuator (TC-1102N-C-DL-B, 3D model C406162): this far past the edge
BUTTON_D = 3.0                  # its diameter
BUTTON_Z = 4.0                  # its axis above the board
BUTTON_PROUD = 1.0              # how far it stands out of the east wall (sets the east gap)
BUTTON_SLOT = 3.6               # slot width round it

# ── Posts and pins ──────────────────────────────────────────────────────────────────────────────────────────────────
POST_R = 3.2                    # the two posts: Type B's DP shell legs are 3.65 mm from each hole's centre
SUPPORT_PINS = ((164.5, 112.5), (165.5, 140.0), (144.0, 126.0))   # KiCad x, y: under the east half, clear on both
# (pin 1 3.35 mm north-west of (166.0, 115.5) since 2026-12-03: Type A's PC C HPD FET Q403 moved under the board there,
#  off the deeper sideband row; this is the nearest spot clear of both boards' underside parts and pads)
SUPPORT_D = 4.0
CLEAR = 0.3                     # posts and pins to the underside's parts and through-hole pads
SPACER_CLEAR = 0.0              # spacers to the top's courtyards (the KVM case wants 0.2): Type B's DP receptacles'
                                # courtyards are 3.31 mm from H701, their shells 3.59 mm (3D model; fit_check.py), so
                                # the courtyard's own margin is the clearance here
LOGO_MARGIN = 2.5               # logo to the countersinks and the east wall


def load():
    boards = {}
    for name in BOARDS:
        path = OUT / f'{name}.json'
        if not path.exists():
            sys.exit(f'{path}: missing; run board_facts.py --boxes (repository environment) first')
        f = json.loads(path.read_text())
        x0, y0, x1, y1 = f['outline']
        f['cx'], f['cy'], f['w'], f['h'] = (x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0
        boards[name] = f
    return boards


class BoxCase:
    """Dimensions from the boards and the constants above, in case coordinates (X east, Y north, Z up, origin under the
    board's centre)."""

    def __init__(self, boards):
        self.boards = boards
        self.f = f = boards['typeB']                    # the shared positions are Type B's (extension_base.py)
        self.t = f['thickness']
        self.z_floor = K.FLOOR
        self.z_board = K.FLOOR + K.UNDER
        self.z_top = self.z_board + self.t
        self.z_lid = self.z_top + K.OVER
        self.z_lid_top = self.z_lid + K.LID
        self.gap_east = BUTTON_REACH - BUTTON_PROUD - WALL_EAST
        self.in_w = -f['w'] / 2 - GAP_WEST
        self.out_w = self.in_w - WALL
        self.in_e = f['w'] / 2 + self.gap_east
        self.out_e = self.in_e + WALL_EAST
        self.in_y = f['h'] / 2 + GAP_PORTS
        self.out_y = self.in_y + WALL_PORTS
        self.lid_e = self.in_e - LID_CLEAR              # the lid's east edge
        faces = [VIDEO_FACE[p['footprint']] for b in boards.values() for p in b['video'] if p['footprint'] in VIDEO_FACE]
        mouth = [(lo + hi) / 2 for _, lo, hi in faces]
        self.video_z = (min(mouth) + max(mouth)) / 2     # the notch's centre line above the board
        self.video_bottom = min(m - VIDEO_PLUG[1] / 2 for m in mouth)

    def xy(self, x, y):
        return x - self.f['cx'], self.f['cy'] - y

    def holes(self):
        return [self.xy(h['x'], h['y']) for h in self.f['holes']]

    def outline(self):
        """The outside seen from above, as a sketch."""
        return Pos((self.out_e + self.out_w) / 2, 0) * RectangleRounded(self.out_e - self.out_w, 2 * self.out_y,
                                                                         K.CORNER_R)

    def logo_box(self):
        hx = max(x for x, _ in self.holes())
        x0 = hx + K.CSK_D / 2 + LOGO_MARGIN
        x1 = self.lid_e - LOGO_MARGIN
        cx, h = (x0 + x1) / 2, K.LOGO_W * self.logo_aspect
        return cx - K.LOGO_W / 2, -h / 2, cx + K.LOGO_W / 2, h / 2


def post_boxes(c, hx, hy):
    """A post's arm to the nearer of the north / south walls, as (x0, x1, y0, y1), as wide as the post.  It runs 0.5 mm
    into the wall: ending on the wall's face (or 0.005 mm in) leaves slivers that mesh with holes."""
    return [(hx - POST_R, hx + POST_R, hy, math.copysign(c.in_y + 0.5, hy))]


# ── Checks ─────────────────────────────────────────────────────────────────────────────────────────────────────────
def box_distance(px, py, box):
    return K.box_distance(px, py, box)


def kicad_box(c, box):
    """A KiCad box [x0, y0, x1, y1] in case coordinates as (x0, y0, x1, y1)."""
    (ax, ay), (bx, by) = c.xy(box[0], box[1]), c.xy(box[2], box[3])
    return min(ax, bx), min(ay, by), max(ax, bx), max(ay, by)


def check(c):
    problems, notes = [], []
    A, B = c.boards['typeA'], c.boards['typeB']

    # Dual use: everything the case has an opening or a post for sits at the same spot on both boards.
    def spot(p):
        return p['footprint'], p['x'], p['y'], p['rot']
    for key in ('outline', 'thickness'):
        if A[key] != B[key]:
            problems.append(f'Type A and Type B differ in {key}: {A[key]} / {B[key]}')
    for role in ('holes', 'usb_c', 'leds'):
        for a, b in zip(A[role], B[role]):
            if spot(a) != spot(b):
                problems.append(f'{role}: Type A {a["ref"]} {spot(a)}, Type B {b["ref"]} {spot(b)}')
    if spot(A['button']) != spot(B['button']):
        problems.append('the side button sits differently on Type A and Type B')
    for a, b in zip(A['video'], B['video']):
        if abs(a['x'] - b['x']) > 0.05:
            problems.append(f'{a["ref"]}: Type A at x {a["x"]}, Type B at x {b["x"]}')

    for name, f in c.boards.items():
        tag = f'Type {name[-1]}'
        button = f['button']['ref']
        # Heights over and under the board.
        for p in f['parts']:
            table = K.TOP_PARTS if p['side'] == 'top' else K.UNDER_PARTS
            h = K.height(table, p['footprint'])
            if h is None:
                problems.append(f'{tag} {p["ref"]} ({p["footprint"]}, {p["side"]}): no height known; add it to '
                                f'gen_case.py\'s TOP_PARTS / UNDER_PARTS')
                continue
            room = K.OVER if p['side'] == 'top' else K.UNDER
            if h > room - 0.5:
                problems.append(f'{tag} {p["ref"]}: {h} mm tall on the {p["side"]}, {room} mm of room')
            lead = K.height(K.LEADS, p['footprint'])
            if lead is not None and lead > K.UNDER - 0.5:
                problems.append(f'{tag} {p["ref"]}: leads {lead} mm under the board, {K.UNDER} mm of room')
        tallest = max((K.height(K.TOP_PARTS, p['footprint']) or 0, p['ref']) for p in f['parts'] if p['side'] == 'top')
        notes.append(f'{tag}: tallest part on top {tallest[1]} {tallest[0]} mm of {K.OVER} mm under the lid')

        # Nothing but the button reaches the walls (courtyards include their margin, so < gap is enough).
        ox0, oy0, ox1, oy1 = f['outline']
        for p in f['parts']:
            if p['ref'] == button:
                continue
            x0, y0, x1, y1 = p['courtyard']
            for over, gap, side in ((ox0 - x0, GAP_WEST, 'west'), (x1 - ox1, c.gap_east, 'east'),
                                    (oy0 - y0, GAP_PORTS, 'north'), (y1 - oy1, GAP_PORTS, 'south')):
                if over >= gap:
                    problems.append(f'{tag} {p["ref"]} overhangs the {side} edge by {over:.2f} mm, the wall is '
                                    f'{gap:.2f} mm away')
        reach = f['button']['courtyard'][2] - ox1
        if not 0 <= reach - BUTTON_REACH <= 0.5:
            problems.append(f'{tag} {button}: courtyard {reach:.2f} mm past the edge, BUTTON_REACH {BUTTON_REACH}: '
                            f'check the actuator against its 3D model')

        # Posts and pins under the board: clear of the underside's parts and of every through-hole pad.
        keepouts = []
        for p in f['parts']:
            if p['ref'].startswith('H'):
                continue
            under = p['side'] == 'bottom' and (K.height(K.UNDER_PARTS, p['footprint']) or 0) > 0
            boxes = ([p['courtyard']] if under else []) + p.get('th', [])
            keepouts += [(p['ref'], kicad_box(c, b)) for b in boxes]
        solids = []
        for h, (hx, hy) in zip(f['holes'], c.holes()):
            solids.append((f'{h["ref"]} post', ('circle', hx, hy, POST_R)))
            solids += [(f'{h["ref"]} post', ('box', x0, y0, x1, y1)) for x0, x1, y0, y1 in post_boxes(c, hx, hy)]
        for i, (x, y) in enumerate(SUPPORT_PINS, 1):
            solids.append((f'support pin {i}', ('circle', *c.xy(x, y), SUPPORT_D / 2)))
        for what, shape in solids:
            for ref, (bx0, by0, bx1, by1) in keepouts:
                if shape[0] == 'circle':
                    hit = box_distance(shape[1], shape[2], (bx0, by0, bx1, by1)) < shape[3] + CLEAR
                else:
                    _, x0, y0, x1, y1 = shape
                    x0, x1, y0, y1 = min(x0, x1), max(x0, x1), min(y0, y1), max(y0, y1)
                    hit = bx0 < x1 + CLEAR and bx1 > x0 - CLEAR and by0 < y1 + CLEAR and by1 > y0 - CLEAR
                if hit:
                    problems.append(f'{tag}: the {what} runs into {ref} under the board')
        for i, (x, y) in enumerate(SUPPORT_PINS, 1):
            if not (ox0 + SUPPORT_D / 2 < x < ox1 - SUPPORT_D / 2 and oy0 + SUPPORT_D / 2 < y < oy1 - SUPPORT_D / 2):
                problems.append(f'support pin {i} is off the board')

        # Spacers on top keep clear of the parts round each hole.
        for h in f['holes']:
            for p in f['parts']:
                if p['ref'] == h['ref'] or p['side'] != 'top' or not K.height(K.TOP_PARTS, p['footprint']):
                    continue
                d = box_distance(h['x'], h['y'], p['courtyard'])
                if d < K.SPACER_OD / 2 + SPACER_CLEAR:
                    problems.append(f'{tag} {h["ref"]}: {p["ref"]} is {d:.2f} mm from the hole, the spacer needs '
                                    f'{K.SPACER_OD / 2 + SPACER_CLEAR:.2f}')

        # The video receptacles: their faces fit the notch.
        for p in f['video']:
            face = VIDEO_FACE.get(p['footprint'])
            if face is None:
                problems.append(f'{tag} {p["ref"]}: {p["footprint"]} not in VIDEO_FACE (width, bottom, top)')
                continue
            w, lo, hi = face
            if w > VIDEO_PLUG[0] - 1.0 or lo < c.video_bottom + 0.3:
                problems.append(f'{tag} {p["ref"]}: its face ({w} wide from {lo} mm) does not fit the notch')

    if K.FASTENER == 'insert' and POST_R - K.INSERT_D / 2 < 1.2:
        problems.append(f'posts of {POST_R} mm radius leave too little round a {K.INSERT_D} mm insert')

    # Ribs: between the openings of each wall, and to its corners.
    def ribs(wall, spans, lo, hi):
        spans = sorted(spans)
        edges = [(lo - 1e9, lo, 'corner')] + spans + [(hi, hi + 1e9, 'corner')]
        narrowest = min(b0 - a1 for (_, a1, _), (b0, _, _) in zip(edges, edges[1:]))
        for (_, a1, ra), (b0, _, rb) in zip(edges, edges[1:]):
            if b0 - a1 < K.MIN_RIB:
                problems.append(f'{wall} wall: {b0 - a1:.2f} mm between {ra} and {rb}, want {K.MIN_RIB}')
        notes.append(f'{wall} wall: narrowest rib {narrowest:.2f} mm')
    f = c.f
    north = [(c.xy(p['x'], 0)[0] - VIDEO_PLUG[0] / 2, c.xy(p['x'], 0)[0] + VIDEO_PLUG[0] / 2, p['ref'])
             for p in f['video'] if p['y'] < f['cy']]
    south = [(c.xy(p['x'], 0)[0] - VIDEO_PLUG[0] / 2, c.xy(p['x'], 0)[0] + VIDEO_PLUG[0] / 2, p['ref'])
             for p in f['video'] if p['y'] > f['cy']]
    south += [(c.xy(p['x'], 0)[0] - K.USB_C_WIN[0] / 2, c.xy(p['x'], 0)[0] + K.USB_C_WIN[0] / 2, p['ref'])
              for p in f['usb_c']]
    ribs('north', north, c.in_w, c.in_e)
    ribs('south', south, c.in_w, c.in_e)
    _, by = c.xy(0, f['button']['y'])
    east = [(c.xy(0, p['y'])[1] - K.LED_WIN[0] / 2, c.xy(0, p['y'])[1] + K.LED_WIN[0] / 2, p['ref']) for p in f['leds']]
    east.append((by - BUTTON_SLOT / 2, by + BUTTON_SLOT / 2, f['button']['ref']))
    ribs('east', east, -c.in_y, c.in_y)
    if c.z_top + K.USB_C_Z + K.USB_C_WIN[1] / 2 > c.z_lid - K.MIN_RIB:
        problems.append('south wall: no rib left over the USB-C windows')
    notes.append(f'video notches {VIDEO_PLUG[0]} mm wide, from {c.video_bottom:.2f} mm (board top = 0) to the lid; '
                 f'side button {BUTTON_PROUD} mm proud of the east wall')

    # The logo between the countersinks and the east wall.
    lx0, ly0, lx1, ly1 = c.logo_box()
    hx = max(x for x, _ in c.holes())
    if lx0 < hx + K.CSK_D / 2 + 1.5 or lx1 > c.lid_e - 1.5 or ly1 > c.out_y - 2:
        problems.append('the logo does not fit between the countersinks and the east wall: reduce LOGO_W')

    # Screws, as in the KVM case.
    stack = K.LID + K.OVER + c.t
    post = K.UNDER + K.FLOOR
    for L in K.SCREW_LENGTHS:
        grip = L - stack
        ok = (2.5 <= grip <= post - 0.1) if K.FASTENER == 'insert' else (4.0 <= grip <= post - 0.8)
        notes.append(f'M3 x {L} countersunk: {grip:.1f} mm into the post{"" if ok else " - no good"}')
    return problems, notes


# ── Solids ─────────────────────────────────────────────────────────────────────────────────────────────────────────
def east_cut(sketch, y, z, x, depth):
    """A sketch in the YZ plane, centred at (y, z), cut through the east wall at x."""
    return Pos(x, y, z) * extrude(Plane.YZ * sketch, amount=depth, both=True)


def tray(c):
    f = c.f
    body = extrude(c.outline(), c.z_lid)
    body = chamfer(body.edges().group_by(Axis.Z)[0], K.BOTTOM_CHAMFER)
    cavity = Pos((c.in_e + c.in_w) / 2, 0) * RectangleRounded(c.in_e - c.in_w, 2 * c.in_y, K.INNER_R)
    body -= Pos(0, 0, c.z_floor) * extrude(cavity, c.z_lid)

    # The east wall rises to the lid's top, its top outer edges rounded like the lid's.
    span = c.out_e - c.in_e
    ridge = extrude(c.outline(), K.LID) & Pos(c.in_e + span / 2, 0, K.LID / 2) * Box(span, 2 * c.out_y + 1, K.LID)
    top = [e for e in ridge.edges().group_by(Axis.Z)[-1] if e.center().X > c.in_e + 0.01]
    ridge = fillet(top, K.LID_FILLET)
    body += Pos(0, 0, c.z_lid) * ridge
    # Its slot for the lid's tongue.
    t, reach = TONGUE
    slot_h = t + LID_CLEAR
    body -= Pos(c.in_e + reach / 2, 0, c.z_lid + slot_h / 2 - 0.005) * Box(reach + 0.01, 2 * c.in_y, slot_h + 0.01)

    # Posts at the holes, pins under the east half.
    h = c.z_board - c.z_floor
    for hx, hy in c.holes():
        post = Pos(hx, hy, c.z_floor + h / 2) * Cylinder(POST_R, h)
        for x0, x1, y0, y1 in post_boxes(c, hx, hy):
            post += Pos((x0 + x1) / 2, (y0 + y1) / 2, c.z_floor + h / 2) * Box(abs(x1 - x0), abs(y1 - y0), h)
        body += post
        if K.FASTENER == 'insert':
            depth = K.INSERT_L + 0.3
            body -= Pos(hx, hy, c.z_board - depth / 2) * Cylinder(K.INSERT_D / 2, depth)
            body -= Pos(hx, hy, c.z_board / 2) * Cylinder(K.SCREW_D / 2 - 0.2, c.z_board + 0.2)
        else:
            depth = K.UNDER + K.FLOOR - 0.8
            body -= Pos(hx, hy, c.z_board - depth / 2) * Cylinder(K.TAP_D / 2, depth + 0.01)
    for x, y in SUPPORT_PINS:
        px, py = c.xy(x, y)
        body += Pos(px, py, c.z_floor + h / 2) * Cylinder(SUPPORT_D / 2, h)

    depth = WALL_PORTS + 2 * GAP_PORTS + 2
    # Video notches, open at the top: north for PC A / B / C, south for the monitor.
    bottom = c.z_top + c.video_bottom
    tall = c.z_lid - bottom + 2 * VIDEO_R + 1
    for p in f['video']:
        x, _ = c.xy(p['x'], p['y'])
        y = math.copysign(c.in_y + WALL_PORTS / 2, f['cy'] - p['y'])
        body -= K.wall_cut(RectangleRounded(VIDEO_PLUG[0], tall, VIDEO_R), x, y, bottom + tall / 2, depth)
    # USB-C windows in the south wall.
    w, hh, r = K.USB_C_WIN
    for p in f['usb_c']:
        x, _ = c.xy(p['x'], p['y'])
        body -= K.wall_cut(RectangleRounded(w, hh, r), x, -c.in_y - WALL_PORTS / 2, c.z_top + K.USB_C_Z, depth)
    # East wall: the LED's window, the button's slot (open to the top, through the raised part too).
    depth = WALL_EAST + 2 * c.gap_east + 2
    wx = c.in_e + WALL_EAST / 2
    w, hh, r = K.LED_WIN
    for p in f['leds']:
        _, y = c.xy(p['x'], p['y'])
        body -= east_cut(RectangleRounded(w, hh, r), y, c.z_top + K.LED_Z + hh / 2, wx, depth)
    _, y = c.xy(f['button']['x'], f['button']['y'])
    zb = c.z_top + BUTTON_Z
    tall = c.z_lid_top - zb + 1
    body -= Pos(wx, y, zb) * Rot(0, 90, 0) * Cylinder(BUTTON_SLOT / 2, depth)
    body -= east_cut(Rectangle(BUTTON_SLOT, tall), y, zb + tall / 2, wx, depth)
    return body


def lid(c, logo):
    plate = Pos(0, 0, c.z_lid) * extrude(c.outline(), K.LID)
    plate &= Pos((c.out_w + c.lid_e) / 2, 0, c.z_lid + K.LID / 2) * Box(c.lid_e - c.out_w, 2 * c.out_y + 1, K.LID)
    top = [e for e in plate.edges().group_by(Axis.Z)[-1] if e.center().X < c.lid_e - 0.01]
    plate = fillet(top, K.LID_FILLET)                   # the top outline but its east edge, before any hole
    t, reach = TONGUE
    plate += Pos(c.lid_e + reach / 2 - 0.005, 0, c.z_lid + t / 2) * Box(reach + 0.01, 2 * (c.in_y - LID_CLEAR), t)
    sink = (K.CSK_D - K.SCREW_D) / 2
    for hx, hy in c.holes():
        plate -= Pos(hx, hy, c.z_lid + K.LID / 2) * Cylinder(K.SCREW_D / 2, K.LID + 0.2)
        plate -= Pos(hx, hy, c.z_lid_top - sink / 2 + 0.05) * Cone(K.SCREW_D / 2, K.CSK_D / 2 + 0.05, sink + 0.1)
    return plate, K.logo_relief(logo, c.logo_box(), c.z_lid_top)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--preview', type=Path, help='also write line drawings (SVG) of the parts into this directory')
    args = ap.parse_args()

    c = BoxCase(load())
    logo = K.logo_faces()
    c.logo_aspect = logo[1].size.Y / logo[1].size.X
    problems, notes = check(c)
    for n in notes:
        print(n)
    if problems:
        sys.exit('case does not fit the boards:\n  ' + '\n  '.join(problems))

    case_colour, logo_colour = Color(0.18, 0.19, 0.21), Color(0.92, 0.93, 0.95)
    t = K.named(tray(c).solid(), 'tray', case_colour)
    plate, relief = lid(c, logo)
    plate = K.named(plate.solid(), 'lid', case_colour)
    relief = Compound(label='logo', children=[K.named(s, 'logo', logo_colour) for s in relief.solids()])
    sp = [K.named(Pos(hx, hy, c.z_top) * K.spacer(), f'spacer {i}', Color(0.5, 0.5, 0.52))
          for i, (hx, hy) in enumerate(c.holes(), 1)]
    refs = [K.board_reference(c, c.boards[n], f'Type {n[-1]} board {c.boards[n]["hw_version"]} (reference, not printed)')
            for n in BOARDS]
    versions = ', '.join(f'Type {n[-1]} {c.boards[n]["hw_version"]}' for n in BOARDS)
    case = Compound(label=f'OpenDynKVM box case ({versions})', children=[t, plate, relief, *sp, *refs])
    export_step(case, str(OUT / 'case.step'))

    K.write_3mf(OUT / 'tray.3mf', [t])
    lid_print = K.named(Pos(0, 0, -c.z_lid) * plate, 'lid', case_colour)
    logo_print = K.named(K.one_mesh(Pos(0, 0, -c.z_lid) * relief), 'logo', logo_colour)
    K.write_3mf(OUT / 'lid.3mf', [lid_print, logo_print], one_object='OpenDynKVM box lid')
    K.write_3mf(OUT / 'spacers.3mf', [K.named(Pos((i - 0.5) * (K.SPACER_OD + 4), 0, 0) * K.spacer(), f'spacer {i + 1}')
                                      for i in range(len(c.holes()))])
    outer = (c.out_e - c.out_w, 2 * c.out_y, c.z_lid_top)
    print(f'box case {outer[0]:.1f} x {outer[1]:.1f} x {outer[2]:.1f} mm (+ {K.LOGO_RELIEF} mm logo); east gap '
          f'{c.gap_east:.2f} mm; written: box/case.step, box/tray.3mf, box/lid.3mf, box/spacers.3mf, box/case.svg')
    iso = ('case', Compound(children=[t, plate, relief, *sp]), (250, -300, 220), (0, 0, 1))
    K.preview(OUT, [iso])
    if args.preview:
        K.preview(args.preview, [
            iso,
            ('lid-top', plate + relief, (0, 0, 500), (0, 1, 0)),
            ('tray-top', t, (0, 0, 500), (0, 1, 0)),
            ('tray-north', t, (0, 500, c.z_lid / 2), (0, 0, 1)),
            ('tray-south', t, (0, -500, c.z_lid / 2), (0, 0, 1)),
            ('tray-east', t, (500, 0, c.z_lid / 2), (0, 0, 1)),
        ])
        print(f'previews in {args.preview}')


if __name__ == '__main__':
    main()
