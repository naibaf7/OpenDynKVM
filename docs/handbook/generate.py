#!/usr/bin/env python3
"""The OpenDynKVM handbook: a 3D render of each board (the KVM and the two switch boxes) with every
button, connector and LED numbered, a per-board list of what each one does, and short "getting started" and "good to
know" sections, written for the person using the device.  Everything is in one PDF.

In the repository's environment (it needs pcbnew), from anywhere in the repository:

    uv run docs/handbook/generate.py [--out docs/handbook/out] [--no-compile]

Everything it makes goes into --out (renders, the LaTeX source and its logs: regenerated each run, not in git); the
finished PDF is then copied to docs/handbook/handbook.pdf, the one file kept in git, unless --out names another folder.

The boards are rendered with kicad-cli's own 3D renderer (the same 3D models the web page uses),
the interactive parts are read from the .kicad_pcb files with pcbnew (the same way
hardware/case/board_facts.py does), a number is drawn on each of them, and the result is written into a
LaTeX document that is compiled with pdflatex.  No 2D processing: the render is used as-is.
"""
import argparse
import math
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

import pcbnew  # noqa: E402  # noqa: E402

NM = 1e6

DEBUG_REFS = {'J601', 'J1101', 'J1201', 'TP601', 'TP1701'}
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]

# How tall each interactive part stands, by the shape of its reference (mm, wireframe).



def tag_of(ref, value):
    """The shape of an interactive part: its role drives the drawing height and the legend."""
    v = value.upper()
    if ref.startswith('J'):
        if 'TYPE' in v or 'HDMI' in v or 'DISPLAYPORT' in v or 'HDMI' in value.upper():
            return 'receptacle'
        return 'connector'
    if ref.startswith('SW'):
        if 'BOOTSEL' in v or 'BOOT' in v:
            return 'bootsel'
        return 'key' if 'KEY' in v or 'MX' in v else 'button'
    if ref.startswith('U') and 'ESP' in v:
        return 'module'
    if ref.startswith('TP'):
        return 'test'
    if ref.startswith('D') and ('LED' in v or 'SK6812' in v or 'WS2812' in v):
        return 'led'
    return None


# What each part does: written for the handbook, in plain language, for the person using the device (checked against
# specs.md, design.md §7 / §10, link-protocol.md and the firmware, 2026-12-15).  Unicode is fine: tex_escape maps it.
KVM_PARTS = {
    'J101': ('PC1 port (rear)', 'USB-C cable to a PC. PC1 and PC2 are the fastest ports, and the only ones that can '
             'also hand a front-port device straight to the PC (see “Good to know”).'),
    'J201': ('PC2 port (rear)', 'USB-C cable to a PC. Works exactly like PC1.'),
    'J301': ('PC3 port (rear)', 'USB-C cable to a PC, or to a video switch box. A PC here gets the keyboard, mouse and '
             'switching like PC1, but no front-port device handed straight through.'),
    'J401': ('PC4 port (rear)', 'Like PC3: a PC or a video switch box. Also the service port, used with the pinhole '
             'button to recover the firmware.'),
    'J1301': ('Keyboard port', 'USB-A port for the keyboard.'),
    'J1401': ('Mouse port', 'USB-A port for the mouse.'),
    'J1801': ('Aux 1 port', 'USB-A port for another input device, such as a second keyboard, a game pad or a wireless '
              'receiver. It stays on the KVM and follows the active PC.'),
    'J1501': ('Aux 2 port', 'USB-A port for any other device. Input devices follow the active PC like the keyboard; '
              'others (a webcam, a headset, a drive) can be handed straight to PC1 or PC2.'),
    'U1701': ('Wireless module', 'Lets the keyboard and mouse also work with up to four wireless hosts, such as a '
              'tablet or a phone, and connects up to four wireless keyboards, mice or game pads.'),
    'SW1601': ('Switching key', 'Tap: next PC, in the order of the rear ports (ports with no PC running are skipped). '
               'Hold for 1 second: next profile. Both can be changed in the app. The keycap and switch are fitted by '
               'hand.'),
    'SW601': ('Pinhole button', 'On the underside, near PC4. Only needed to recover the firmware: see “Good to know”.'),
    'D1601': ('Key light', 'Under the keycap. Glows in the active PC’s colour. Pulses white when the KVM waits for you '
              'to confirm something with a tap; blinks red if a part of the KVM has a fault.'),
    'D1602': ('PC1 / PC3 light', 'Front edge, left. Off: no PC. Dim: PC connected. Slow breathing: PC asleep. '
              'Bright: this PC is active.'),
    'D1603': ('Keyboard light', 'Shows the keyboard port’s mode as a colour (set in the app).'),
    'D1604': ('Mouse light', 'Shows the mouse port’s mode as a colour.'),
    'D1605': ('Aux 1 light', 'Shows the Aux 1 port’s mode as a colour.'),
    'D1606': ('Aux 2 light', 'Shows the Aux 2 port’s mode as a colour.'),
    'D1607': ('PC2 / PC4 light', 'Front edge, right. Same as the left light, for PC2 and PC4.'),
}

BOX_PARTS_COMMON = {
    'J101': ('Port A', 'USB-C cable to the KVM’s PC3 or PC4 port, to the Port B of the box before it, or to a PC '
             'running the OpenDynKVM app. Power comes in here too.'),
    'J801': ('Port B', 'USB-C cable to Port A of the next box, if you chain boxes. The box powers the next one.'),
    'J901': ('Power input', 'Optional USB-C power (5 V; any phone charger). Only needed for longer chains: the KVM '
             'powers about two boxes, so add a charger every two or three boxes.'),
    'SW701': ('Button', 'Switches to the next PC: with the KVM it moves the KVM and every box to the PC on the next '
              'input; on its own it steps through the inputs A → B → C.'),
    'D701': ('Status light', 'With the KVM: the active PC’s colour. On its own: the input’s colour '
             '(A blue, B magenta, C orange). Off: no input selected.'),
}

BOX_PARTS = {
    'typeA': {
        **BOX_PARTS_COMMON,
        'J401': ('Input A', 'HDMI cable from a PC (by default PC1).'),
        'J402': ('Input B', 'HDMI cable from a PC (by default PC2).'),
        'J403': ('Input C', 'HDMI cable from a PC (by default PC3).'),
        'J404': ('Monitor', 'HDMI cable to the monitor. It shows the selected input.'),
    },
    'typeB': {
        **BOX_PARTS_COMMON,
        'J401': ('Input A', 'DisplayPort cable from a PC (by default PC1).'),
        'J402': ('Input B', 'DisplayPort cable from a PC (by default PC2).'),
        'J403': ('Input C', 'DisplayPort cable from a PC (by default PC3).'),
        'J404': ('Monitor', 'DisplayPort cable to the monitor. It shows the selected input.'),
    },
}


def _hw_version(rel, default='?'):
    """A board's hardware version, as its generator states it (HW_VERSION = '...')."""
    import re
    m = re.search(r"^HW_VERSION = '([^']+)'", (REPO / rel).read_text(), re.M)
    return m.group(1) if m else default


KVM_VERSION = _hw_version('hardware/kvm/board.py')
BOX_VERSION = _hw_version('hardware/extension_base.py')

BOARDS = {
    'kvm': ('hardware/kvm.kicad_pcb', 'The KVM',
            f'Board {KVM_VERSION}. Four PCs at the back, keyboard, mouse and two more devices at the front, a key to '
            'switch, and wireless for up to four more hosts. It needs no power supply: it runs from whichever PC is on.',
            KVM_PARTS, True),
    'typeA': ('hardware/typeA.kicad_pcb', 'Video switch box, HDMI (Type A)',
              f'Board {BOX_VERSION}. Switches one monitor between three PCs over HDMI (up to HDMI 2.1), together '
              'with the KVM.',
              BOX_PARTS['typeA'], False),
    'typeB': ('hardware/typeB.kicad_pcb', 'Video switch box, DisplayPort (Type B)',
              f'Board {BOX_VERSION}. Switches one monitor between three PCs over DisplayPort (up to DisplayPort 1.4), '
              'together with the KVM.',
              BOX_PARTS['typeB'], False),
}

_BOX_START = [
    'Connect the monitor to the Monitor port and up to three PCs to inputs A, B and C.',
    'Connect Port A to the KVM’s PC3 or PC4 port with a USB-C cable. The box takes its power from there.',
    'Switch PCs on the KVM as usual: the box follows, and its light takes the PC’s colour.',
    'Inputs A, B and C are PC1, PC2 and PC3 unless you change them in the app (Switch boxes).',
]

STARTER = {
    'kvm': [
        'Connect each PC to a rear port with a USB-C cable (rear, left to right: PC1, PC3, PC4, PC2). Use a USB 3 or '
        'USB-C port on the PC: a USB 2.0 port gives too little power. A USB-C charger on a free rear port also works.',
        'Plug the keyboard into the Keyboard port and the mouse into the Mouse port. Aux 1 and Aux 2 take further '
        'devices.',
        'Tap the key to switch to the next PC; hold it for 1 second for the next profile. On the keyboard, tap '
        'Scroll Lock twice to go back to the PC you used before (no PC sees those taps).',
        'Install the OpenDynKVM app on your PCs to choose hotkeys, profiles, port modes and colours, and to '
        'update the firmware. It is optional: the KVM works without it.',
    ],
    'typeA': _BOX_START,
    'typeB': _BOX_START,
}

_BOX_TIPS = [
    'Without the KVM, the box works on its own: the button steps through A, B and C. Plugged into a PC with the '
    'OpenDynKVM app, the app switches it.',
    'More than one monitor: chain boxes from Port B to Port A, one box per monitor; they all switch together.',
    'Firmware updates come from the OpenDynKVM app with Port A plugged into a PC. If an update was interrupted, hold '
    'the button while plugging Port A in: the box waits for the app to load it again.',
]

TIPS = {
    'kvm': [
        'Profiles: a profile decides, for every front port, whether the device stays with the KVM (it switches '
        'instantly and never disconnects) or is handed straight to PC1 or PC2 (it reconnects in about a second at '
        'each switch). Out of the box there are two: work (automatic) and gaming (all handed straight through).',
        'Switching on the key shows the new profile’s number for a moment on the front lights, counted from the '
        'left.',
        'When no PC is on, the lights go dark and the front ports switch off. A key press wakes a sleeping PC.',
        'Key light blinking red: part of the KVM has a fault. The app’s status page says which.',
        'Firmware recovery (rarely needed): unplug every cable, hold the pinhole button with a paper clip and plug a '
        'PC into PC4. A drive appears on that PC: copy the firmware file (kvm.uf2, from the OpenDynKVM release) onto it.',
    ],
    'typeA': _BOX_TIPS + ['After changing the monitor on a box working on its own, hold the button for 2 seconds: '
                          'the box reads the new monitor’s capabilities.'],
    'typeB': _BOX_TIPS,
}

BOTTOM_REFS = {
    'kvm': {'SW1601', 'SW601', 'D1601', 'D1602', 'D1603', 'D1604', 'D1605', 'D1606', 'D1607'},
    'typeA': set(),
    'typeB': set(),
}


def load_board(name):
    pcb = REPO / BOARDS[name][0]
    if not pcb.exists():
        sys.exit(f'{pcb}: not found')
    board = pcbnew.LoadBoard(str(pcb))
    edges = board.GetBoardEdgesBoundingBox()
    cx, cy = edges.GetCenter().x, edges.GetCenter().y
    size = [round(edges.GetWidth() / NM, 2), round(edges.GetHeight() / NM, 2)]
    thickness = round(board.GetDesignSettings().GetBoardThickness() / NM, 2)
    parts = []
    for fp in board.GetFootprints():
        ref = fp.GetReference()
        if ref.startswith('C'):                      # decoupling caps are not interactivity
            continue
        if ref in DEBUG_REFS:                      # not part of the handbook
            continue
        tag = tag_of(ref, fp.GetValue())
        if tag is None:
            continue
        poly = fp.GetCourtyard(pcbnew.F_CrtYd)
        bb = poly.BBox() if poly.OutlineCount() else fp.GetBoundingBox(False)
        parts.append({
            'ref': ref, 'tag': tag, 'value': fp.GetValue(),
            'x': ((bb.GetX() + bb.GetWidth() / 2 if hasattr(bb, 'GetX') else bb.GetCenter().x) - cx) / NM,
            'z': ((bb.GetY() + bb.GetHeight() / 2 if hasattr(bb, 'GetY') else bb.GetCenter().y) - cy) / NM,
            'w': bb.GetWidth() / NM, 'h': bb.GetHeight() / NM,
            'side': 'bottom' if fp.IsFlipped() else 'top',
        })
    parts.sort(key=lambda p: (p['z'], p['x']))          # rear to front, left to right
    for i, p in enumerate(parts, 1):
        p['n'] = i
    return parts, size, thickness



# -- The board drawing (the repo's own 3D renderer, no post-processing) -------------------

RENDER_WIDTH = 1600     # kicad-cli render request (the internal raster is fixed, see below)
PX_PER_MM = 14          # pixels per millimetre in the final canvas: identical for every board, so the
                        # boards land on the page at the same scale, KVM against the boxes
MARGIN_MM = 6.0         # white margin around the board, for badges and leaders
SCALE = 1.20            # physical-size scale for the pages: every board is placed at the same scale,
                        # preserving the KVM / box relative sizes; the KVM is a deliberate two-page spread
BADGE_R = round(1.5 * PX_PER_MM)     # badge radius in px (1.5 mm)
FONT_SIZE = 26
COLLIDE_DIST = round(2.8 * PX_PER_MM)



def render_board_png(name, out_dir):
    """The actual 3D render of the board, from kicad-cli (the same 3D models the web page uses)."""
    pcb = REPO / BOARDS[name][0]
    png = out_dir / f'{name}.render.png'
    subprocess.run(['kicad-cli', 'pcb', 'render', str(pcb), '-o', str(png), '-w', str(RENDER_WIDTH),
                    '--side', 'top', '--preset', 'follow_pcb_editor', '--quality', 'high',
                    '--background', 'transparent'], check=True, capture_output=True)
    return png


def board_rect(png):
    """The board's own rectangle in the render, found from the opaque plateau (part protrusions excluded)."""
    a = np.array(Image.open(png))
    alpha = a[:, :, 3]
    mask = (alpha > 200).astype(np.uint8)
    colsum = mask.sum(axis=0)
    rowsum = mask.sum(axis=1)
    cols = np.nonzero(colsum > 0.7 * colsum.max())[0]
    rows = np.nonzero(rowsum > 0.7 * rowsum.max())[0]
    return int(cols.min()), int(rows.min()), int(cols.max()), int(rows.max())


def wireframe_png(name, parts, size, thickness, out_dir):
    """The 3D render as-is, trimmed to the board, with a white margin and numbered badges on the parts.

    Every board is drawn at the same PX_PER_MM, so their on-page size is their physical size.  Returns
    the PNG and its physical size in mm (canvas is border+board).
    """
    render = render_board_png(name, out_dir)
    x0, y0, x1, y1 = board_rect(render)
    w, h = size
    a = np.array(Image.open(render))
    bw, bh = x1 - x0 + 1, y1 - y0 + 1
    target_w, target_h = round(w * PX_PER_MM), round(h * PX_PER_MM)
    margin_px = round(MARGIN_MM * PX_PER_MM)
    W, H = target_w + 2 * margin_px, target_h + 2 * margin_px
    trimmed = Image.fromarray(a[y0:y1 + 1, x0:x1 + 1])
    trimmed = trimmed.resize((target_w, target_h), Image.LANCZOS)
    canvas = Image.new('RGBA', (W, H), (255, 255, 255, 255))
    canvas.paste(trimmed, (margin_px, margin_px), trimmed)
    draw = ImageDraw.Draw(canvas)
    font = ImageFont.truetype('/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf', FONT_SIZE)

    def project(px, pz):
        return margin_px + (px + w / 2) / w * target_w, margin_px + (pz + h / 2) / h * target_h

    # Badges on the parts themselves: filled for the top side, hollow for the bottom (hidden) side.
    # Colliding badges are pushed apart so every number stays readable.
    pos = [list(project(p['x'], p['z'])) for p in parts]
    for _ in range(40):
        moved = False
        for i in range(len(pos)):
            for j in range(i + 1, len(pos)):
                dx = pos[j][0] - pos[i][0]
                dy = pos[j][1] - pos[i][1]
                d = math.hypot(dx, dy)
                if d < COLLIDE_DIST:
                    if d < 1e-2:
                        dx, dy, d = 1.0, 0.0, 1.0
                    nx, ny = dx / d, dy / d
                    push = (COLLIDE_DIST - d) / 2
                    pos[i][0] -= nx * push
                    pos[i][1] -= ny * push
                    pos[j][0] += nx * push
                    pos[j][1] += ny * push
                    moved = True
        if not moved:
            break
    # Bottom-side parts near the board edge sit in the white margin below it (they are hidden on the
    # underside); anything mid-board stays a hollow badge on the board, white-filled for contrast.
    bx0, by0 = margin_px + BADGE_R, margin_px + BADGE_R
    bx1, by1 = margin_px + target_w - BADGE_R, margin_px + target_h - BADGE_R
    for i, p in enumerate(parts):
        px, py = pos[i]
        if p['side'] == 'bottom' and p['z'] > h / 2 - 10:
            py = margin_px + target_h + (margin_px - BADGE_R) / 2
            px = min(max(px, bx0), bx1)
            pos[i] = [px, py]
        else:
            pos[i][0] = min(max(px, bx0), bx1)
            pos[i][1] = min(max(py, by0), by1)
    for p, (px, py) in zip(parts, pos):
        if p['side'] == 'top':
            draw.ellipse([px - BADGE_R, py - BADGE_R, px + BADGE_R, py + BADGE_R], fill='black')
            fg = 'white'
        else:
            draw.ellipse([px - BADGE_R, py - BADGE_R, px + BADGE_R, py + BADGE_R], fill='white', outline='black', width=4)
            fg = 'black'
        bbox = draw.textbbox((0, 0), str(p['n']), font=font)
        tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
        draw.text((px - tw / 2, py - th / 2 - 3), str(p['n']), fill=fg, font=font)

    out = out_dir / f'{name}.png'
    canvas.convert('RGB').save(out)
    w_mm, h_mm = W / PX_PER_MM, H / PX_PER_MM
    return out, w_mm, h_mm


# -- The LaTeX document -------------------------------------------------------------------------------------

def tex_escape(s):
    s = s.replace('&', '\\&').replace('%', '\\%').replace('$', '\\$').replace('#', '\\#').replace('_', '\\_').replace('^', '\\^{}').replace('{', '\\{').replace('}', '\\}')
    s = s.replace('Ω', 'ohm').replace('·', '-').replace('—', '--').replace('’', "'").replace('‘', '`').replace('“', '``').replace('”', "''").replace('→', '$\\to$')
    return s


def latex_document(parts_by_board, out_dir):
    """One page per board: the drawing, the legend, and a getting-started box."""

    def tex_part(p):
        return tex_escape(p)

    L = [
        '\\documentclass[10pt,a4paper]{article}',
        '\\usepackage[margin=1.8cm,top=2.0cm,bottom=2.0cm]{geometry}',
        '\\usepackage{graphicx}',
        '\\usepackage{booktabs}',
        '\\usepackage{enumitem}',
        '\\usepackage{fancyhdr}',
        '\\usepackage{lastpage}',
        '\\pagestyle{fancy}',
        '\\fancyhf{}',
        '\\fancyhead[L]{\\small OpenDynKVM handbook}',
        '\\fancyhead[R]{\\small page \\thepage\\ of \\pageref{LastPage}}',
        '\\renewcommand{\\headrulewidth}{0.3pt}',
        '\\setlist{nosep,topsep=1pt,itemsep=1pt,leftmargin=1.0em,parsep=0pt}',
        '\\usepackage[hidelinks]{hyperref}',
        '\\setlength{\\parindent}{0pt}',
        '\\begin{document}',
        '',
        '\\begin{titlepage}',
        '  \\centering',
        '  {\\Huge\\bfseries OpenDynKVM}\\par',
        '  {\\Large \\mdseries Hardware handbook}\\par',
        '  \\vspace{1.2cm}',
        '  \\vspace{0.6cm}',
        '  {\\normalsize\\itshape Every port, button and light, numbered, with what it does and how to get started.}\\par',
        '  \\vfill',
        f'  {{\\small The KVM (board {KVM_VERSION}) \\textbullet\\ Video switch boxes, HDMI and DisplayPort (board {BOX_VERSION})}}\\par',
        '\\end{titlepage}',
    ]
    for name, title, subtitle, parts, png, w_mm, h_mm in parts_by_board:
        dense = len(parts) > 15          # the KVM: image and table cannot share a page
        L += [
            '\\clearpage',
            f'\\section*{{{tex_part(title)}}}',
            f'{{\\small\\itshape {tex_part(subtitle)}}}',
            '',
            '\\vspace*{\\fill}' if dense else '',
            f'\\includegraphics[width={w_mm * SCALE:.1f}mm]{{{png.name}}}',
            ('\n\n{\\small Black numbers: on top of the board. White numbers: on the underside.}'
             if any(p['side'] == 'bottom' for p in parts) else ''),
            '\\vspace*{\\fill}' if dense else '',
            '',
            '\\clearpage' if dense else '',
            '\\subsection*{What each part does}',
            '\\begin{center}\\scriptsize',
            '\\renewcommand{\\arraystretch}{1.05}',
            '\\begin{tabular}{@{}c p{3.6cm} p{9.4cm}@{}}',
            '\\toprule',
            'No. & Part & What it does \\\\',
            '\\midrule',
        ]
        for p in parts:
            label, text = BOARDS[name][3][p['ref']]
            L.append(f'{p["n"]} & {tex_part(label)} & {tex_part(text)} \\\\')
        L += [
            '\\bottomrule',
            '\\end{tabular}',
            '\\end{center}',
            '',
            '\\subsection*{Getting started}',
            '\\begin{enumerate}',
        ]
        for bullet in STARTER[name]:
            L.append(f'\\item {tex_part(bullet)}')
        L += ['\\end{enumerate}', '', '\\subsection*{Good to know}', '\\begin{itemize}']
        for bullet in TIPS[name]:
            L.append(f'\\item {tex_part(bullet)}')
        L += ['\\end{itemize}', '']
    L += ['\\end{document}', '']
    tex = out_dir / 'handbook.tex'
    tex.write_text('\n'.join(L))
    return tex


def compile_latex(tex, out_dir):
    for _ in range(2):
        r = subprocess.run(['pdflatex', '-interaction=nonstopmode', '-halt-on-error', tex.name],
                           cwd=out_dir, capture_output=True, text=True)
        if r.returncode != 0:
            print(r.stdout)
            sys.exit(f'pdflatex failed: {r.stdout.strip().splitlines()[-1] if r.stdout else "unknown"}')
    pdf = out_dir / 'handbook.pdf'
    if not pdf.exists():
        sys.exit('pdflatex did not produce handbook.pdf')
    return pdf


def main():
    ap = argparse.ArgumentParser(description='Generate the OpenDynKVM handbook (one PDF, per-board wireframes).')
    ap.add_argument('--out', default=str(HERE / 'out'), help='output directory (default: docs/handbook/out)')
    ap.add_argument('--no-compile', action='store_true', help='write the .tex and PNGs, do not compile the PDF')
    args = ap.parse_args()

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    parts_by_board = []
    for name in BOARDS:
        parts, size, thickness = load_board(name)
        png, w_mm, h_mm = wireframe_png(name, parts, size, thickness, out_dir)
        parts_by_board.append((name, BOARDS[name][1], BOARDS[name][2], parts, png, w_mm, h_mm))

    tex = latex_document(parts_by_board, out_dir)
    if args.no_compile:
        print(f'wrote {tex} and PNGs in {out_dir} (not compiled)')
        return
    pdf = compile_latex(tex, out_dir)
    if out_dir.resolve() == (HERE / 'out').resolve():
        final = HERE / 'handbook.pdf'
        final.write_bytes(pdf.read_bytes())
        pdf = final
    print(f'wrote {pdf}')


if __name__ == '__main__':
    main()
