#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11,<3.15"
# dependencies = ["build123d==0.13.0"]
# ///
"""3D models for the parts KiCad's 3D library has none for, and the MX key's switch and keycap.

    uv run tools/fetch_3d.py [--board NAME]            (from hardware/; network only for models not in 3dmodels/ yet)

KiCad's 3D library (Fedora: kicad-packages3d; part of KiCad's installer on Windows and macOS) covers most of the
board.  It has no file for the RP2354B's QFN-80, the TS3USB3031's WQFN-12, the HRO USB-C receptacle or the TS-1187A
button (their KiCad footprints name a model that KiCad 10.0.8 does not ship), nor anything for our own footprints
(CustomFootprints.pretty).  For every LCSC part whose library footprint names no model that exists, this takes the
part's EasyEDA model - the one JLC's placement preview shows - and puts it on the KiCad footprint:

- EasyEDA puts a model's bounding box, turned by c_rotation (counter-clockwise), centred on c_origin, its lowest
  point on the board plus z;
- tools/jlc_corrections.json (tools/jlc_align.py) maps EasyEDA's footprint onto KiCad's: p = R(theta) p_e + t;
- a part soldered on the bottom under a top footprint (the MX key's hot-swap socket) is that, seen from below.

Checked against every part that has both models (2026-11-12, 31 LCSC parts): the boxes agree within 0.2 mm, rotated
and bottom-side parts included, except three whose EasyEDA c_origin is itself off (C19702, C45783, C7519).  All
three keep KiCad's model.  The USB-A receptacle, whose EasyEDA model is far off-centre, is what rules out "the model's
origin on c_origin".

The MX switch and the keycap are drawn here: a plain Cherry MX outline, and a keycap to the case's numbers
(case/gen_case.py KEY: 18.1 mm wide, its top 21.0 mm over the board, its skirt at 8.5 mm when pressed, so 12.5 mm
at rest after the switch's 4 mm travel).

Writes the STEP files to 3dmodels/ (a local cache, not in git: EasyEDA's terms for redistributing them are unclear)
and their placement to tools/models_3d.json.  Downloaded models have their embedded texture/image entities
(watermarks, logos) stripped in place, so geometry, colours, metals and styles survive untouched.
tools/gen_pcb.py puts them on the footprints (`uv run tools/gen_pcb.py --models` on a routed board).
tools/render_3d.py then renders the board.
"""
import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

from build123d import (Align, Box, Color, Compound, Cylinder, Plane, Pos, RectangleRounded, Sphere, export_step,
                       import_step, loft)

TOOLS = Path(__file__).resolve().parent
HW = TOOLS.parent
sys.path.insert(0, str(TOOLS))
from sexpr import find, first, parse, prop  # noqa: E402

_name = 'kvm'
_argv = sys.argv[1:]
for _i, _a in enumerate(_argv):
    if _a == '--board' and _i + 1 < len(_argv):
        _name = _argv[_i + 1]
PCB = HW / f'{_name}.kicad_pcb'
CORR = TOOLS / 'jlc_corrections.json'
CACHE = TOOLS / 'easyeda_cache'
MODELS = HW / '3dmodels'
OUT = TOOLS / 'models_3d.json'
KICAD3D = Path(os.environ.get('KICAD10_3DMODEL_DIR', '/usr/share/kicad/3dmodels'))
KICADFP = Path(os.environ.get('KICAD10_FOOTPRINT_DIR', '/usr/share/kicad/footprints'))
FPLIBS = {'CustomFootprints': HW / 'CustomFootprints.pretty'}
PRJ = '${KIPRJMOD}/3dmodels'
UNIT = 0.254                    # EasyEDA unit = 10 mil
HDRS = {'User-Agent': 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 '
                      'Safari/537.36',
        'Accept': 'application/json, text/javascript, */*; q=0.01', 'Referer': 'https://easyeda.com/'}
STEP_URL = 'https://modules.easyeda.com/qAxj6KHrDKw4blvCG8QJPs7Y/{}'

BOTTOM = (Align.CENTER, Align.CENTER, Align.MIN)
KEY_FP = 'SW_MX_Hotswap_Kailh_1u'
TRAVEL = 4.0                    # MX switch travel
CAP_W, CAP_TOP, CAP_LOW = 18.1, 21.0, 8.5      # case/gen_case.py KEY: width, top and pressed skirt over the board
CAP_COLOUR = (0.91, 0.90, 0.87)                # off-white
HOUSING, TOP_HOUSING, STEM = (0.16, 0.17, 0.18), (0.24, 0.25, 0.27), (0.85, 0.85, 0.85)
METAL = (0.80, 0.68, 0.38)


# ── 3 x 3 rotations, exact for quarter turns ──────────────────────────────────────────────────────────────────────
def rot(axis, deg):
    c, s = round(math.cos(math.radians(deg)), 12), round(math.sin(math.radians(deg)), 12)
    return {'x': [[1, 0, 0], [0, c, -s], [0, s, c]],
            'y': [[c, 0, s], [0, 1, 0], [-s, 0, c]],
            'z': [[c, -s, 0], [s, c, 0], [0, 0, 1]]}[axis]


def mul(a, b):
    return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]


def app(m, p):
    return tuple(sum(m[i][k] * p[k] for k in range(3)) for i in range(3))


def kicad_angles(m):
    """KiCad turns a model by Rz(-rz) Ry(-ry) Rx(-rx) (its 3D viewer and STEP export): the (rx, ry, rz) for m."""
    b = math.degrees(math.asin(max(-1.0, min(1.0, -m[2][0]))))
    if abs(m[2][0]) < 1 - 1e-9:
        a = math.degrees(math.atan2(m[2][1], m[2][2]))
        g = math.degrees(math.atan2(m[1][0], m[0][0]))
    else:
        a, g = math.degrees(math.atan2(-m[1][2], m[1][1])), 0.0
    back = mul(mul(rot('z', g), rot('y', b)), rot('x', a))
    if any(abs(back[i][j] - m[i][j]) > 1e-6 for i in range(3) for j in range(3)):
        sys.exit(f'cannot express {m} as KiCad model angles')
    return [round(-v % 360, 6) % 360 for v in (a, b, g)]


def clean(v, nd=4):
    v = round(v, nd)
    return 0.0 if v == 0 else v


# ── the board and the libraries ─────────────────────────────────────────────────────────────────────────────────
def board_parts():
    """{LCSC: (footprint id, mirrored)} for every LCSC part on the board; mirrored = a top footprint whose soldered
    pads are all on B.Cu (the part sits under the board, seen from below: tools/jlc_align.py kicad_pads)."""
    tree = parse(PCB.read_text())
    parts = {}
    for fp in find(tree, 'footprint'):
        p = prop(fp, 'LCSC')
        if not p or not p[2] or p[2] in parts:
            continue
        pads = [q for q in find(fp, 'pad') if q[2] != 'np_thru_hole']
        copper = [str(x) for q in pads for x in (first(q, 'layers') or [])[1:] if str(x).endswith('.Cu')]
        top = str(first(fp, 'layer')[1]) == 'F.Cu'
        parts[str(p[2])] = (str(fp[1]), bool(top and copper and not any(c in ('F.Cu', '*.Cu') for c in copper)))
    return parts, float(re.search(r'\(thickness ([\d.]+)\)', PCB.read_text()).group(1))


def library_models(fpid):
    """The model files a library footprint names, resolved; [] if it names none."""
    lib, name = fpid.split(':')
    path = FPLIBS.get(lib, KICADFP / f'{lib}.pretty') / f'{name}.kicad_mod'
    if not Path(path).exists():
        sys.exit(f'footprint {fpid}: {path} not found')
    files = re.findall(r'\(model "([^"]+)"', Path(path).read_text())
    return [Path(f.replace('${KICAD10_3DMODEL_DIR}', str(KICAD3D)).replace('${KIPRJMOD}', str(HW))) for f in files]


# ── EasyEDA ─────────────────────────────────────────────────────────────────────────────────────────────────────
def curl(url, path):
    headers = sum((['-H', f'{k}: {v}'] for k, v in HDRS.items()), [])
    cmd = ['curl', '-s', '-f', '-m', '120', '-o', str(path), url] + headers
    subprocess.run(cmd, check=True)


def easyeda(lcsc):
    """The part's EasyEDA footprint (tools/easyeda_cache/, as tools/gen_footprints.py and tools/jlc_align.py keep
    it): its title, origin and 3D model attributes."""
    path = CACHE / f'{lcsc}.json'
    if not path.exists():
        CACHE.mkdir(exist_ok=True)
        curl(f'https://easyeda.com/api/products/{lcsc}/components?version=6.4.19.5', path)
    d0 = json.loads(path.read_text())
    if 'result' not in d0:
        return None, None, None   # stale LCSC: skip, like the no-3D-model case
    pk = d0['result']['packageDetail']
    ds = pk['dataStr']
    node = next((json.loads(s.split('~', 1)[1])['attrs'] for s in ds['shape'] if s.startswith('SVGNODE')), None)
    return pk['title'], (float(ds['head']['x']), float(ds['head']['y'])), node



def strip_textures(path):
    """Remove embedded texture/image/marking entities from a downloaded STEP file so watermarks and logos never
    reach the board, leaving geometry, colours, metals and all styles untouched.  Images are deleted in place and
    their references removed from the lines that used them; the file is re-imported to prove it still parses, and
    kept as-is if anything goes wrong.  A no-op when the file carries none."""
    text = path.read_text(errors='replace')
    if not re.search(r'IMAGE|TEXTURE|WATERMARK|LOGO', text, re.I):
        return
    header, sep, body = text.partition('DATA;')
    if not sep:
        return
    head_end = body.rindex('ENDSEC;')
    head, tail = body[:head_end], body[head_end:]
    deleted, kept = {}, []
    for line in head.splitlines():
        m = re.match(r'\s*#(\d+) = (.*)$', line)
        if m and re.search(r'IMAGE|TEXTURE|WATERMARK|LOGO', m.group(2), re.I):
            deleted[m.group(1)] = m.group(2)
        else:
            kept.append(line)
    if not deleted:
        return
    refpat = re.compile(r'#(?:' + '|'.join(map(re.escape, sorted(deleted, key=len, reverse=True))) + r')(?!\d)')
    clean = []
    for line in kept:
        if not refpat.search(line):
            clean.append(line)
            continue
        new = refpat.sub('', line)
        new = re.sub(r'\(\s*(,\s*)?\)', '()', new)
        new = re.sub(r',\s*,', ',', new)
        new = re.sub(r'\(\s*,', '(', new)
        new = re.sub(r',\s*\)', ')', new)
        clean.append(new)
    candidate = header + 'DATA;\n' + '\n'.join(clean) + '\n' + tail
    tmp = path.with_suffix('.clean.step')
    try:
        tmp.write_text(candidate, errors='replace')
        import_step(str(tmp))
        tmp.replace(path)
        print(f'  stripped {len(deleted)} texture/image entities from {path.name}')
    except Exception as e:
        print(f'  WARNING: {path.name} could not be stripped cleanly ({e}); keeping it as downloaded')
        tmp.unlink(missing_ok=True)


# EasyEDA models whose z puts them at the wrong height: lift in mm.  C406162 (the boxes' side button): EasyEDA puts its
# lowest point 4.30 mm under the board, but its bracket's legs reach only 3.90 mm under the bracket's lower edge, which
# rests on the board (the maker's drawing: L 3.90) - so the switch sat 0.4 mm deep in the board.
Z_LIFT = {'C406162': 0.4}

MARKING_FLAT_MM = 0.03    # a solid flatter than this is a marking glyph (real leads and sheet metal are >= 0.1 mm)


def strip_markings(path):
    """Remove the tiny flat text and logo glyphs a downloaded model embeds over the part's surface, drawn as
    geometry - they are not IMAGE/TEXTURE entities, so the texture strip above cannot see them.  A glyph is a solid
    that is flat: its geometry's points lie within MARKING_FLAT_MM of one plane.  Every other solid is the part's
    own - body, leads, shell, bracket, actuator - and keeps everything reachable from its shell tree (in both
    directions); the glyphs and their own presentation chain are deleted, the ids are removed from the solid list
    of the representation that referenced them, and the file is re-imported to prove it still parses.  Kept as
    downloaded if anything goes wrong - no marking survives silently, but a broken model must not.
    Until 2026-12-01 every solid but the largest counted as a glyph, which cut a QFN's leads, a receptacle's
    contacts and the tactile switch's bracket, actuator and pins (C406162: 2 of its 26 solids left)."""
    text = path.read_text(errors='replace')
    if 'DATA;' not in text:
        return
    header, sep, body = text.partition('DATA;')
    head_end = body.rindex('ENDSEC;')
    head, tail = body[:head_end], body[head_end:]
    lines = head.splitlines()
    # parse the entities, allowing multi-line ones
    entities, cur = {}, None
    for idx, line in enumerate(lines):
        m = re.match(r'^\s*#(\d+)\s*=\s*\(?\s*([A-Za-z_][A-Za-z0-9_]*)', line)
        if m:
            if cur is not None:
                entities[cur['id']] = cur
            cur = {'id': int(m.group(1)), 'type': m.group(2), 'text': line, 'line0': idx, 'line1': idx}
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
            continue
        if cur is not None:
            cur['text'] += '\n' + line
            cur['line1'] = idx
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
    if cur is not None:
        entities[cur['id']] = cur
    solid_shells = {}
    for eid, ent in entities.items():
        if ent['type'] != 'MANIFOLD_SOLID_BREP':
            continue
        m = re.search(r"MANIFOLD_SOLID_BREP\s*\(\s*'(?:[^']*)'\s*,\s*#(\d+)", ent['text'])
        if m:
            solid_shells[eid] = int(m.group(1))
    if len(solid_shells) < 2:
        return

    def subtree(shell_id):
        seen, stack = set(), [shell_id]
        while stack:
            eid = stack.pop()
            if eid in seen:
                continue
            seen.add(eid)
            ent = entities.get(eid)
            if ent is None:
                continue
            for ref in set(map(int, re.findall(r'#(\d+)', ent['text']))):
                if ref != eid and ref not in seen:
                    stack.append(ref)
        return seen

    # the file's length unit, for the flatness test in mm
    scale = 25.4 if re.search(r"'INCH'", head, re.I) else 1.0 if re.search(r'\.MILLI\.\s*,\s*\.METRE\.', head) \
        else 1000.0

    def numbers(eid):
        """The coordinate list of a CARTESIAN_POINT or DIRECTION."""
        m = re.search(r"\(\s*'[^']*'\s*,\s*\(([^)]*)\)", entities[eid]['text'])
        v = [float(t) for t in m.group(1).split(',')] if m else []
        return v if len(v) == 3 else None

    def thickness(sid):
        """The solid's extent across its flattest direction (mm), from its geometry's points and every circle's
        full extent - a cylinder's vertices and centres alone can all lie in one plane (its seam's)."""
        import numpy as np
        pts = []
        for e in subtree(solid_shells[sid]):
            ent = entities.get(e)
            if ent is None:
                continue
            if ent['type'] == 'CARTESIAN_POINT':
                v = numbers(e)
                if v:
                    pts.append(v)
            elif ent['type'] in ('CIRCLE', 'SPHERICAL_SURFACE', 'TOROIDAL_SURFACE'):
                # a circle spans its radius in its plane; a sphere (a dome's apex has no vertex) and a torus also
                # across it
                m = re.search(r"\(\s*'[^']*'\s*,\s*#(\d+)\s*,\s*([-+0-9.Ee]+)(?:\s*,\s*([-+0-9.Ee]+))?",
                              ent['text'])
                place = entities.get(int(m.group(1))) if m else None
                refs = re.findall(r'#(\d+)', place['text'].split('=', 1)[1]) if place else []   # not its own id
                if len(refs) < 3:
                    continue
                c, axis, ref = (numbers(int(r)) for r in refs[:3])
                if not (c and axis and ref):
                    continue
                c, axis, ref = np.array(c), np.array(axis), np.array(ref)
                n = axis / np.linalg.norm(axis)
                u = ref / np.linalg.norm(ref)
                w = np.cross(n, u)
                r = float(m.group(2))
                minor = float(m.group(3)) if m.group(3) else 0.0
                if ent['type'] == 'CIRCLE':
                    dirs = [(u, r), (w, r)]
                elif ent['type'] == 'SPHERICAL_SURFACE':
                    dirs = [(u, r), (w, r), (n, r)]
                else:
                    dirs = [(u, r + minor), (w, r + minor), (n, minor)]
                for d, k in dirs:
                    pts += [list(c + k * d), list(c - k * d)]
        if len(pts) < 4:
            return 0.0
        a = np.array(pts) * scale
        a -= a.mean(axis=0)
        normal = np.linalg.eigh(a.T @ a)[1][:, 0]               # the direction of least spread
        return float(np.ptp(a @ normal))

    glyph_ids = [sid for sid in solid_shells if thickness(sid) < MARKING_FLAT_MM]
    if not glyph_ids:
        return
    keep_ids = [sid for sid in solid_shells if sid not in glyph_ids]
    if not keep_ids:                                            # nothing but flat solids: keep the largest
        sizes = {sid: len(subtree(solid_shells[sid])) for sid in glyph_ids}
        keep_ids = [max(sizes, key=sizes.get)]
        glyph_ids = [sid for sid in glyph_ids if sid != keep_ids[0]]
        if not glyph_ids:
            return
    main_tree = set().union(*(subtree(solid_shells[sid]) | {sid} for sid in keep_ids))
    # referrers of every entity, for the safety check
    refcount = {}
    for eid, ent in entities.items():
        for ref in set(map(int, re.findall(r'#(\d+)', ent['text']))):
            if ref != eid:
                refcount.setdefault(ref, set()).add(eid)
    # The main body keeps everything reachable from its shell tree, in both directions, including its own
    # presentation chain; anything the main body uses is never deleted for a marking glyph.
    main_used = set(main_tree)
    stack = list(main_tree)
    while stack:
        eid = stack.pop()
        for r in set(map(int, re.findall(r'#(\d+)', entities[eid]['text']))):
            if r not in main_used:
                main_used.add(r)
                stack.append(r)
        # presentation chain of the main body: referrers of the main solid / list representation, but stop at
        # the solid-list representation so the product-definition side stays intact
        for r in refcount.get(eid, set()):
            if r in main_used:
                continue
            if entities[r]['type'] == 'ADVANCED_BREP_SHAPE_REPRESENTATION':
                continue  # the solid-list representation is walked separately below
            main_used.add(r)
            stack.append(r)
    # also the main body's presentation chain, kept above, includes the solid-list representation entities
    solid_list_rep_ids = {eid for eid, ent in entities.items()
                          if ent['type'] == 'ADVANCED_BREP_SHAPE_REPRESENTATION'
                          and set(map(int, re.findall(r'#(\d+)', ent['text']))) & set(glyph_ids)}
    deleted_ids, new_texts = set(), {}
    for g in glyph_ids:
        D = subtree(solid_shells[g]) | {g}
        if D & main_tree:
            print(f'  WARNING: {path.name}: marking solid {g} shares geometry with the main body; left untouched')
            continue
        # grow outward from the glyph's solid: its presentation chain (referrers) and its style tree (forward),
        # never past anything the main body uses
        frontier = [eid for eid in D]
        seen = set(D)
        while frontier:
            eid = frontier.pop()
            targets = refcount.get(eid, set()) | set(map(int, re.findall(r'#(\d+)', entities[eid]['text'])))
            for r in targets:
                if r in seen or r in main_used or r in D or r in solid_list_rep_ids:
                    continue
                seen.add(r)
                D.add(r)
                frontier.append(r)
        deleted_ids.update(D)
    if not deleted_ids:
        return
    # repair the solid-list representation: drop the deleted solids from its list, keeping its placements
    for eid in solid_list_rep_ids:
        ent = entities[eid]
        text = ent['text']
        m = re.search(r'\(\s*#\d+(?:\s*,\s*#\d+)*\s*\)', text)
        head, list_open = text[:m.start()], text.find('(', m.start())
        inner = text[list_open + 1:text.index(')', list_open)]
        parts = [p.strip() for p in inner.split(',')]
        parts = [p for p in parts if p and not re.search(r'#(?:%s)(?!\d)' % '|'.join(map(str, glyph_ids)), p)]
        new_text = head + '( ' + ', '.join(parts) + ' )' + text[text.index(')', list_open) + 1:]
        new_texts[eid] = new_text
    kept = [(eid, new_texts.get(eid, ent['text'])) for eid, ent in entities.items()
            if eid not in deleted_ids]
    candidate = header + 'DATA;\n' + '\n'.join(text for _, text in kept) + '\n' + tail
    tmp = path.with_suffix('.clean.step')
    try:
        tmp.write_text(candidate, errors='replace')
        import_step(str(tmp))
        tmp.replace(path)
        print(f'  stripped {len(deleted_ids)} marking entities from {path.name}')
    except Exception as e:
        print(f'  WARNING: {path.name} could not be stripped cleanly ({e}); keeping it as downloaded')
        tmp.unlink(missing_ok=True)



def _style_chain(bid, rgb):
    """A fresh surface style in one colour (ids bid .. bid + 8); bid is its PRESENTATION_STYLE_ASSIGNMENT."""
    r, g, b = rgb
    return "\n".join([
        f"#{bid} = PRESENTATION_STYLE_ASSIGNMENT((#{bid + 1},#{bid + 7}));",
        f"#{bid + 1} = SURFACE_STYLE_USAGE(.BOTH.,#{bid + 2});",
        f"#{bid + 2} = SURFACE_SIDE_STYLE('',(#{bid + 3}));",
        f"#{bid + 3} = SURFACE_STYLE_FILL_AREA(#{bid + 4});",
        f"#{bid + 4} = FILL_AREA_STYLE('',(#{bid + 5}));",
        f"#{bid + 5} = FILL_AREA_STYLE_COLOUR('',#{bid + 6});",
        f"#{bid + 6} = COLOUR_RGB('',{r},{g},{b});",
        f"#{bid + 7} = CURVE_STYLE('',#{bid + 8},POSITIVE_LENGTH_MEASURE(0.1),#{bid + 6});",
        f"#{bid + 8} = DRAUGHTING_PRE_DEFINED_CURVE_FONT('continuous');",
    ])


MARK_FACE_MM = 2.0        # a marking glyph's face is smaller than this across (the package's top is far larger)


def strip_marking_faces(path):
    """Hide the logo/text a model draws on its own top as faces of its body (EasyEDA's "LCEDA EasyEDA" logo on the
    RP2354B's QFN-80: raised 0.01 mm slabs in white on a dark top).  The body colour is the colour of the largest face
    on the top; a marking face is a face on the top (within 0.03 mm of it) smaller than MARK_FACE_MM across, in
    another colour that is not black, and not bounded by a circle: the pin-1 dot is a round recess (a plane and two
    cylinders, grey or black), EasyEDA's logo ~220 faces of lines and B-splines.  At least three, or it is a feature.
    The top alone misses a logo on a surface under the part's highest point (the video receptacle C5151728: black
    slabs on its shell's top and bottom, the shell's tabs 2.3 mm higher): on every flat face at least 3 x MARK_FACE_MM
    across, the small non-round faces of another colour within 0.03 mm of its plane but not in it - a raised or sunk
    slab, in any colour - are marking faces too, painted in that face's colour.  Each
    marking face's STYLED_ITEM gets a fresh style in the body colour; every other face, colour and all geometry stay as
    downloaded.  The file is re-imported before it is written, and kept as-is if anything goes wrong.
    Until 2026-12-01 two other paths did this: one cut the slabs off with a boolean and re-exported the whole solid in
    the file's most frequent colour (the QFN-80's 573 lead faces: a light grey chip), the other took the most
    frequent colour under the top as the body's and painted the top faces in it (the ESP32-MINI-1's silver shield
    came out in its pads' gold)."""
    text = path.read_text(errors='replace')
    if 'DATA;' not in text:
        return
    header, _, body = text.partition('DATA;')
    head_end = body.rindex('ENDSEC;')
    head, tail = body[:head_end], body[head_end:]
    entities, cur = {}, None
    for line in head.splitlines():
        m = re.match(r'^\s*#(\d+)\s*=\s*\(?\s*([A-Za-z_][A-Za-z0-9_]*)', line)
        if m:
            if cur is not None:
                entities[cur['id']] = cur
            cur = {'id': int(m.group(1)), 'type': m.group(2), 'text': line}
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
            continue
        if cur is not None:
            cur['text'] += '\n' + line
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
    if cur is not None:
        entities[cur['id']] = cur
    refs = {eid: [int(r) for r in re.findall(r'#(\d+)', e['text'].split('=', 1)[1])] for eid, e in entities.items()}

    def forward(eid):
        seen, stack = set(), [eid]
        while stack:
            x = stack.pop()
            if x in seen or x not in entities:
                continue
            seen.add(x)
            stack += refs[x]
        return seen

    def rgb_of(cid):
        m = re.search(r'COLOUR_RGB\s*\(\s*\'[^\']*\'\s*,\s*([0-9.eE+-]+)\s*,\s*([0-9.eE+-]+)\s*,\s*([0-9.eE+-]+)',
                      entities[cid]['text'])
        return tuple(round(float(v), 4) for v in m.groups()) if m else None

    # every face's styled items and colour, and its box from the points of its geometry
    styled = {}                                         # face -> [STYLED_ITEM ids]
    for eid, e in entities.items():
        if e['type'] == 'STYLED_ITEM' and refs[eid]:
            styled.setdefault(refs[eid][-1], []).append(eid)
    faces = []
    for fid, items in styled.items():
        if entities.get(fid, {}).get('type') != 'ADVANCED_FACE':
            continue
        cols = {rgb_of(x) for i in items for x in forward(i) if entities[x]['type'] == 'COLOUR_RGB'} - {None}
        if len(cols) != 1:
            continue
        pts = []
        # the face's extent from its boundary (edges, vertices, curves), not its surface: a plane's placement point
        # can lie anywhere on it (the QFN-80's glyph planes are placed at the package's centre)
        boundary = set().union(*(forward(b) for b in refs[fid][:-1]))
        round_ = any(entities[x]['type'] == 'CIRCLE' for x in boundary)
        curved = entities[refs[fid][-1]]['type'].startswith('B_SPLINE') \
            or any(entities[x]['type'].startswith('B_SPLINE') for x in boundary)
        for x in boundary:
            if entities[x]['type'] == 'CARTESIAN_POINT':
                m = re.search(r"\(\s*'[^']*'\s*,\s*\(([^)]*)\)", entities[x]['text'])
                v = [float(t) for t in m.group(1).split(',')] if m else []
                if len(v) == 3:
                    pts.append(v)
        if not pts:
            continue
        box = [min(p[i] for p in pts) for i in range(3)] + [max(p[i] for p in pts) for i in range(3)]
        faces.append((fid, cols.pop(), box, round_, curved))
    if not faces:
        return
    area = lambda bx: (bx[3] - bx[0]) * (bx[4] - bx[1])
    across = lambda bx: ((bx[3] - bx[0]) ** 2 + (bx[4] - bx[1]) ** 2) ** 0.5
    candidate = lambda f, body_rgb, size=MARK_FACE_MM: f[1] != body_rgb and across(f[2]) < size and not f[3]
    marks = {}
    # the part's top: every face within 0.03 mm of its highest point, flush ones included, but not black
    top_z = max(f[2][5] for f in faces)
    top = [f for f in faces if f[2][2] >= top_z - 0.03]
    if top:
        body_rgb = max(top, key=lambda f: area(f[2]))[1]
        found = [f for f in top if candidate(f, body_rgb) and f[1] != (0.0, 0.0, 0.0)]
        if len(found) >= 3:
            marks.update((f[0], body_rgb) for f in found)
    # every other large flat surface (a receptacle's shell, top and bottom, under its own taller tabs): the faces of
    # a slab raised over it or sunk into it, within 0.03 mm and not in its plane, in any colour but the surface's own
    # (EasyEDA's logo on the video receptacle C5151728: black slabs 0.01 mm over the white shell, top and bottom, while
    # the shell's tabs reach 2.3 mm higher).  Lettering has curves: at least three of them are B-splines or bounded by
    # one - the pads 0.01-0.02 mm under a package (the ESP32-MINI-1's 55, the QFNs') and a receptacle's contacts are
    # rectangles - and the part's underside, where its pads are, is never such a surface.  A glyph face may be up to
    # 3 x MARK_FACE_MM across here (C5151728's logo icon: 1.85 x 1.35 mm).
    bottom_z = min(f[2][2] for f in faces)
    levels = {}
    for f in sorted(faces, key=lambda f: -area(f[2])):
        if f[2][5] - f[2][2] < 1e-6 and across(f[2]) >= 3 * MARK_FACE_MM and f[2][2] > bottom_z + 0.03:
            levels.setdefault(round(f[2][2], 4), f[1])
    for z, body_rgb in levels.items():
        found = [f for f in faces if f[0] not in marks and z - 0.03 <= f[2][2] and f[2][5] <= z + 0.03
                 and max(abs(f[2][2] - z), abs(f[2][5] - z)) > 1e-4 and candidate(f, body_rgb, 3 * MARK_FACE_MM)]
        if len(found) >= 3 and sum(f[4] for f in found) >= 3:
            marks.update((f[0], body_rgb) for f in found)
    if not marks:
        return
    next_id = max(entities) + 1
    chains, new_texts = [], {}
    for fid, body_rgb in marks.items():
        bid, next_id = next_id, next_id + 9
        chains.append(_style_chain(bid, body_rgb))
        for item in styled[fid]:                        # STYLED_ITEM('name', (styles), #face) -> the new style
            t = entities[item]['text']
            new_texts[item] = re.sub(r"(STYLED_ITEM\s*\(\s*'[^']*'\s*,\s*)\([^)]*\)", rf"\1(#{bid})", t, count=1)
    lines = [new_texts.get(eid, e['text']) for eid, e in entities.items()]
    candidate = header + 'DATA;\n' + '\n'.join(lines) + '\n' + '\n'.join(chains) + '\n' + tail
    tmp = path.with_suffix('.clean.step')
    try:
        tmp.write_text(candidate, errors='replace')
        import_step(str(tmp))
        tmp.replace(path)
        print(f'  hid {len(marks)} marking face(s) of {path.name} in the colour of the surface under them '
              f'{sorted(set(marks.values()))}')
    except Exception as e:
        print(f'  WARNING: {path.name}: marking faces could not be hidden ({e}); keeping it as downloaded')
        tmp.unlink(missing_ok=True)


GLYPH_SLAB_MM = 0.03      # a glyph's faces lie within this of the surface it is drawn on (EasyEDA's: 0.01 mm)
GLYPH_KEEP = {'CLOSED_SHELL', 'OPEN_SHELL', 'MANIFOLD_SOLID_BREP', 'ADVANCED_BREP_SHAPE_REPRESENTATION',
              'SHAPE_REPRESENTATION', 'SHAPE_DEFINITION_REPRESENTATION', 'PRODUCT_DEFINITION_SHAPE'}


def _step_entities(head):
    """{id: {'type', 'text'}} of a STEP DATA section, multi-line entities joined."""
    entities, cur = {}, None
    for line in head.splitlines():
        m = re.match(r'^\s*#(\d+)\s*=\s*\(?\s*([A-Za-z_][A-Za-z0-9_]*)', line)
        if m:
            if cur is not None:
                entities[cur['id']] = cur
            cur = {'id': int(m.group(1)), 'type': m.group(2), 'text': line}
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
            continue
        if cur is not None:
            cur['text'] += '\n' + line
            if ';' in line:
                entities[cur['id']] = cur
                cur = None
    if cur is not None:
        entities[cur['id']] = cur
    return entities


def _drop_list_refs(text, ids):
    """The entity text without its references to ids where they are elements of a list.  Returns (text, positional,
    emptied): positional if some reference is an argument of its own (the entity cannot live without it), emptied if
    a list lost its last element."""
    eq = text.index('=')
    complex_ = text[eq + 1:].lstrip().startswith('(')     # ( A ( ... ) B ( ... ) ): one level deeper
    own = 2 if complex_ else 1
    hits, depth, quoted, i = [], 0, False, eq + 1
    while i < len(text):
        ch = text[i]
        if quoted:
            quoted = ch != "'"
        elif ch == "'":
            quoted = True
        elif ch == '(':
            depth += 1
        elif ch == ')':
            depth -= 1
        elif ch == '#':
            m = re.match(r'#(\d+)', text[i:])
            if int(m.group(1)) in ids:
                hits.append((i, i + m.end(), depth))
            i += m.end()
            continue
        i += 1
    positional = emptied = False
    for a, b, depth in reversed(hits):
        if depth <= own:
            positional = True
            continue
        left = text[:a].rstrip()
        after = re.match(r'\s*,', text[b:])
        if left.endswith(','):
            text = left[:-1] + text[b:]
        elif after:
            text = text[:a] + text[b + after.end():]
        else:
            text, emptied = text[:a] + text[b:], True
    return text, positional, emptied


def cut_marking_glyphs(path):
    """Cut the logo/text a model draws on its body as faces of the body itself out of the solid: painting them over
    still leaves a raised slab that casts a shadow, and even a flush one in the wireframe.  EasyEDA's "LCEDA EasyEDA"
    logo is such a slab (0.01 mm) - on the video receptacle C5151728's shell, top and bottom, 275 faces; on the USB-C
    receptacle C165948's body.  A glyph sits in a hole of a large flat face: an inner loop of it, closed by the
    glyph's own faces (walls, cap, the floor of a letter's counter).  Starting from each inner loop of every flat face
    that is not the part's underside (where its pads are; a USON-10's 2.5 x 1.0 mm top counts), this collects the faces
    reached across shared edges; it is a glyph if all of them lie within GLYPH_SLAB_MM of the flat face's plane, none
    is bounded by a circle (the pin-1 dot), it stays under 3 x MARK_FACE_MM and the flat face across and it reaches the flat face through
    that one loop only - the collected faces then form a closed bump or dent, and taking them away together with the
    loop leaves the flat face whole and the shell closed.  A flat face's glyphs are cut only when at least three of
    their faces are curved (B-splines or bounded by one): lettering has curves, a raised pad or a contact does not.
    Their styles and presentation entries go with them, and every entity nothing uses any more.  The result must
    import as a valid shape with as many solids and within 1 % of the volume, or the file stays as it was."""
    from collections import defaultdict
    text = path.read_text(errors='replace')
    if 'DATA;' not in text:
        return
    header, _, body = text.partition('DATA;')
    head_end = body.rindex('ENDSEC;')
    head, tail = body[:head_end], body[head_end:]
    entities = _step_entities(head)
    refs = {eid: [int(r) for r in re.findall(r'#(\d+)', e['text'].split('=', 1)[1])] for eid, e in entities.items()}
    users = defaultdict(set)
    for eid, rs in refs.items():
        for r in rs:
            users[r].add(eid)
    scale = 25.4 if re.search(r"'INCH'", head, re.I) else 1.0 if re.search(r'\.MILLI\.\s*,\s*\.METRE\.', head) \
        else 1000.0

    def forward(eid):
        seen, stack = set(), [eid]
        while stack:
            x = stack.pop()
            if x in seen or x not in entities:
                continue
            seen.add(x)
            stack += refs[x]
        return seen

    faces = [eid for eid, e in entities.items() if e['type'] == 'ADVANCED_FACE']
    loops_of, loop_edges, edge_users, info = {}, {}, defaultdict(set), {}
    for f in faces:
        loops = []
        for b in refs[f][:-1]:
            if entities.get(b, {}).get('type') not in ('FACE_BOUND', 'FACE_OUTER_BOUND'):
                continue
            lp = refs[b][0]
            edges = None
            if entities.get(lp, {}).get('type') == 'EDGE_LOOP':
                edges = [refs[oe][0] for oe in refs[lp] if entities[oe]['type'] == 'ORIENTED_EDGE']
            loops.append((b, lp, entities[b]['type'] == 'FACE_OUTER_BOUND'))
            loop_edges[lp] = edges
            for e in edges or ():
                edge_users[e].add((f, lp))
        loops_of[f] = loops
        boundary = set().union(*(forward(b) for b, _, _ in loops)) if loops else set()
        pts = []
        for x in boundary:
            if entities[x]['type'] == 'CARTESIAN_POINT':
                m = re.search(r"\(\s*'[^']*'\s*,\s*\(([^)]*)\)", entities[x]['text'])
                v = [float(t) * scale for t in m.group(1).split(',')] if m else []
                if len(v) == 3:
                    pts.append(v)
        if not pts:
            continue
        info[f] = {'box': [min(p[i] for p in pts) for i in range(3)] + [max(p[i] for p in pts) for i in range(3)],
                   'round': any(entities[x]['type'] == 'CIRCLE' for x in boundary),
                   'curved': entities[refs[f][-1]]['type'].startswith('B_SPLINE')
                   or any(entities[x]['type'].startswith('B_SPLINE') for x in boundary)}
    if not info:
        return
    across = lambda bx: ((bx[3] - bx[0]) ** 2 + (bx[4] - bx[1]) ** 2) ** 0.5
    bottom_z = min(v['box'][2] for v in info.values())

    def glyph(flat, loop, z):
        """The faces closing the flat face's inner loop as a glyph, or None."""
        comp, stack = set(), []

        def reach(edges):
            for e in edges:
                for g, lp in edge_users[e]:
                    if g == flat:
                        if lp != loop:
                            return False
                    elif g not in comp:
                        comp.add(g)
                        stack.append(g)
            return True

        if loop_edges.get(loop) is None or not reach(loop_edges[loop]):
            return None
        while stack:
            g = stack.pop()
            v = info.get(g)
            if v is None or v['round'] or len(comp) > 2000 or v['box'][2] < z - GLYPH_SLAB_MM \
                    or v['box'][5] > z + GLYPH_SLAB_MM:
                return None
            for _, lp, _ in loops_of[g]:
                if loop_edges.get(lp) is None or not reach(loop_edges[lp]):
                    return None
        if not comp:
            return None
        bx = [min(info[g]['box'][i] for g in comp) for i in range(3)] + \
             [max(info[g]['box'][i] for g in comp) for i in range(3, 6)]
        return comp if across(bx) < min(3 * MARK_FACE_MM, across(info[flat]['box'])) else None

    cut_faces, cut_bounds, n_glyphs = set(), set(), 0
    for f, v in info.items():
        bx = v['box']
        if bx[5] - bx[2] > 1e-6 or bx[2] <= bottom_z + GLYPH_SLAB_MM or len(loops_of[f]) < 2 or f in cut_faces:
            continue
        loops = loops_of[f]
        outer = [lp for _, lp, o in loops if o]
        if not outer:                                   # all FACE_BOUND: the widest loop is the outer one
            def width(lp):
                xy = [[float(t) for t in m.group(1).split(',')][:2] for x in forward(lp)
                      if entities[x]['type'] == 'CARTESIAN_POINT'
                      for m in [re.search(r"\(\s*'[^']*'\s*,\s*\(([^)]*)\)", entities[x]['text'])] if m]
                return max(p[0] for p in xy) - min(p[0] for p in xy) + max(p[1] for p in xy) - min(p[1] for p in xy) \
                    if xy else 0.0
            outer = [max((lp for _, lp, _ in loops), key=width)]
        found = []
        for b, lp, _ in loops:
            if lp in outer:
                continue
            comp = glyph(f, lp, bx[2])
            if comp:
                found.append((b, comp))
        if sum(info[g]['curved'] for _, comp in found for g in comp) >= 3:
            for b, comp in found:
                cut_faces |= comp
                cut_bounds.add(b)
                n_glyphs += 1
    if not cut_faces:
        return
    # take the faces and the loops' bounds away; whatever lists them drops them, whatever needs them (their
    # STYLED_ITEMs, a presentation list left empty) goes too, then everything they used that nothing else uses
    deleted, texts, queue = set(cut_faces | cut_bounds), {}, list(cut_faces | cut_bounds)
    try:
        while queue:
            x = queue.pop()
            for u in users[x]:
                if u in deleted:
                    continue
                t, positional, emptied = _drop_list_refs(texts.get(u, entities[u]['text']), {x})
                if positional or emptied:
                    if entities[u]['type'] in GLYPH_KEEP:
                        raise ValueError(f'#{u} {entities[u]["type"]} would lose #{x}')
                    deleted.add(u)
                    queue.append(u)
                else:
                    texts[u] = t
        candidates = set().union(*(forward(x) for x in deleted)) - deleted
        changed = True
        while changed:
            changed = False
            for c in list(candidates):
                if not users[c] - deleted:
                    deleted.add(c)
                    candidates.discard(c)
                    changed = True
        kept = [texts.get(eid, e['text']) for eid, e in entities.items() if eid not in deleted]
        candidate = header + 'DATA;\n' + '\n'.join(kept) + '\n' + tail
        tmp = path.with_suffix('.clean.step')
        tmp.write_text(candidate, errors='replace')
        before, after = import_step(str(path)), import_step(str(tmp))
        if not after.is_valid or len(after.solids()) != len(before.solids()) \
                or abs(after.volume - before.volume) > 0.01 * abs(before.volume):
            raise ValueError(f'valid {after.is_valid}, solids {len(before.solids())} -> {len(after.solids())}, '
                             f'volume {before.volume:.3f} -> {after.volume:.3f}')
        tmp.replace(path)
        print(f'  cut {n_glyphs} logo glyph(s), {len(cut_faces)} faces, out of {path.name}')
    except Exception as e:
        print(f'  WARNING: {path.name}: logo glyphs could not be cut out ({e}); keeping it as it was')
        path.with_suffix('.clean.step').unlink(missing_ok=True)


def step_file(lcsc, uuid):
    path = MODELS / f'{lcsc}.step'
    if not path.exists() or not path.read_bytes()[:13] == b'ISO-10303-21;':
        curl(STEP_URL.format(uuid), path)
        if not path.read_bytes()[:13] == b'ISO-10303-21;':
            path.unlink()
            sys.exit(f'{lcsc}: EasyEDA returned no STEP file for model {uuid}')
    strip_textures(path)
    strip_markings(path)
    cut_marking_glyphs(path)
    strip_marking_faces(path)
    return path


def corners(b):
    return [(x, y, z) for x in (b.min.X, b.max.X) for y in (b.min.Y, b.max.Y) for z in (b.min.Z, b.max.Z)]


def placement(lcsc, origin, node, box, corr, mirrored, thick):
    """KiCad offset and rotation for the EasyEDA model of `lcsc` on its KiCad footprint, and the model's box there.
    Coordinates are KiCad's 3D ones: x right, y up (the footprint's -y), z out of the footprint's side."""
    rx, ry, rz = (float(v) for v in node['c_rotation'].split(','))
    m = mul(mul(rot('z', rz), rot('y', ry)), rot('x', rx))     # every model here turns about z only
    pts = [app(m, p) for p in corners(box)]
    cx, cy = (float(v) for v in node['c_origin'].split(','))
    centre = ((cx - origin[0]) * UNIT, -(cy - origin[1]) * UNIT)
    shift = (centre[0] - (min(p[0] for p in pts) + max(p[0] for p in pts)) / 2,
             centre[1] - (min(p[1] for p in pts) + max(p[1] for p in pts)) / 2,
             float(node['z']) * UNIT - min(p[2] for p in pts))
    t = rot('z', corr['theta'])                                 # R(theta): counter-clockwise on screen and from above
    m = mul(t, m)
    off = [a + b for a, b in zip(app(t, shift), (corr['dx'], -corr['dy'], 0.0))]
    if mirrored:                                                # seen from below: x -> -x, under the board
        flip = rot('y', 180)
        m = mul(flip, m)
        off = [a + b for a, b in zip(app(flip, off), (0.0, 0.0, -thick))]
    pts = [tuple(a + b for a, b in zip(app(m, p), off)) for p in corners(box)]
    bounds = [clean(f(p[i] for p in pts), 2) for i in range(3) for f in (min, max)]
    return [clean(v) for v in off], kicad_angles(m), bounds


# ── the MX key: switch and keycap, drawn in the footprint's frame (switch centre, board top at z = 0) ─────────────
def named(shape, label, colour):
    shape.label = label
    shape.color = Color(*colour)
    return shape


def mx_switch():
    """A Cherry MX-style switch: bottom housing in the 14 mm plate cut-out, top housing to 11.6 mm, the stem's cross
    to 15.2 mm; under the board the centre post, the two plastic pegs and the two contact pins (the footprint's
    holes: pin 1 at (2.54, 5.08), pin 2 at (-3.81, 2.54), 3D y up).  The LED window faces -y, over D1601."""
    bottom = Box(14.0, 14.0, 5.0, align=BOTTOM)
    top = loft([Plane.XY.offset(5.0) * RectangleRounded(15.6, 15.6, 0.6),
                Plane.XY.offset(6.2) * RectangleRounded(15.6, 15.6, 0.6)])
    top += loft([Plane.XY.offset(6.2) * RectangleRounded(14.6, 14.6, 0.9),
                 Plane.XY.offset(11.6) * RectangleRounded(10.6, 11.0, 1.4)])
    top -= Pos(0, -4.6, 11.6) * Box(4.0, 1.6, 0.6)                             # the LED window
    stem = Pos(0, 0, 11.6) * Box(4.1, 1.31, 3.6, align=BOTTOM)
    stem += Pos(0, 0, 11.6) * Box(1.17, 4.1, 3.6, align=BOTTOM)
    stem += Pos(0, 0, 11.6) * Cylinder(2.7, 0.8, align=BOTTOM)
    post = Pos(0, 0, -3.0) * Cylinder(1.95, 3.0, align=BOTTOM)
    for x in (-5.08, 5.08):
        post += Pos(x, 0, -2.75) * Cylinder(0.85, 2.75, align=BOTTOM)
    pins = [named(Pos(x, y, -3.3) * Box(1.2, 0.4, 3.3, align=BOTTOM), f'pin {n}', METAL)
            for n, (x, y) in enumerate(((2.54, 5.08), (-3.81, 2.54)), 1)]
    return Compound(label='MX switch', children=[named(bottom + post, 'bottom housing', HOUSING),
                                                 named(top, 'top housing', TOP_HOUSING),
                                                 named(stem, 'stem', STEM), *pins])


def keycap():
    """A 1u keycap with a spherical dish, hollow, on a stem tube with the MX cross: 18.1 mm at the skirt, 12.7 x 13.5
    on top, from 12.5 mm (at rest) to 21.0 mm over the board."""
    z0 = CAP_LOW + TRAVEL
    h = CAP_TOP - z0
    cap = loft([Plane.XY.offset(z0) * RectangleRounded(CAP_W, CAP_W, 1.6),
                Plane.XY.offset(CAP_TOP) * RectangleRounded(12.7, 13.5, 2.6)])
    cap -= loft([Plane.XY.offset(z0 - 0.01) * RectangleRounded(CAP_W - 2.4, CAP_W - 2.4, 0.8),
                 Plane.XY.offset(CAP_TOP - 1.6) * RectangleRounded(11.0, 11.8, 1.6)])
    dish = 0.6
    radius = 40.0
    cap -= Pos(0, 0, CAP_TOP - dish + radius) * Sphere(radius)
    tube = Pos(0, 0, z0 + 0.6) * Cylinder(2.75, h - 2.0, align=BOTTOM)
    tube -= Pos(0, 0, z0 + 0.5) * Box(4.2, 1.4, 3.9, align=BOTTOM)
    tube -= Pos(0, 0, z0 + 0.5) * Box(1.3, 4.2, 3.9, align=BOTTOM)
    return named(cap + tube, 'keycap 1u', CAP_COLOUR)


def main():
    if not (KICAD3D / 'Resistor_SMD.3dshapes' / 'R_0402_1005Metric.step').exists():
        sys.exit(f"KiCad's 3D models are not in {KICAD3D} (Fedora: dnf install kicad-packages3d), or set "
                 'KICAD10_3DMODEL_DIR: without them every part would look model-less here')
    corr = json.loads(CORR.read_text())
    parts, thick = board_parts()
    MODELS.mkdir(exist_ok=True)
    out = json.loads(OUT.read_text()) if OUT.exists() else {}   # keep the other boards' models
    done = {lcsc for lcsc in parts}
    for lcsc, (fpid, mirrored) in sorted(parts.items()):
        if any(f.exists() for f in library_models(fpid)):
            continue                                            # KiCad's own model
        if lcsc not in corr:
            print(f'{lcsc:10} {fpid}: no JLC correction - left without one')
            continue
        title, origin, node = easyeda(lcsc)
        if node is None:
            print(f'{lcsc:10} {fpid}: EasyEDA has no 3D model either - left without one')
            continue
        path = step_file(lcsc, node['uuid'])
        box = import_step(str(path)).bounding_box()
        off, angles, bounds = placement(lcsc, origin, node, box, corr[lcsc], mirrored, thick)
        if lcsc in Z_LIFT:
            lift = Z_LIFT[lcsc] * (-1 if mirrored else 1)
            off[2] = clean(off[2] + lift)
            bounds[4], bounds[5] = clean(bounds[4] + lift, 2), clean(bounds[5] + lift, 2)
        out[lcsc] = {'footprint': fpid, 'easyeda': title, 'uuid': node['uuid'], 'bottom': bool(mirrored),
                     'box': bounds,
                     'models': [{'file': f'{PRJ}/{path.name}', 'offset': off, 'rotate': angles}]}
        print(f'{lcsc:10} {fpid:58} offset {off} rotate {angles}  box x {bounds[0]}..{bounds[1]} '
              f'y {bounds[2]}..{bounds[3]} z {bounds[4]}..{bounds[5]}')
        done.add(lcsc)
    key = next((lcsc for lcsc, (fpid, _) in parts.items() if fpid.endswith(':' + KEY_FP)), None)
    if key is not None:
        drawn = []
        for name, shape in (('MX_Switch', mx_switch()), ('Keycap_1u', keycap())):
            export_step(shape, str(MODELS / f'{name}.step'))
            drawn.append(name)
        entry = out.get(key)
        models = [m for m in (entry or {}).get('models', [])
                  if not m['file'].endswith(('MX_Switch.step', 'Keycap_1u.step'))]
        models += [{'file': f'{PRJ}/{name}.step', 'offset': [0.0, 0.0, 0.0], 'rotate': [0.0, 0.0, 0.0]} for name in drawn]
        out[key] = {'footprint': parts[key][0], **({k: v for k, v in entry.items() if k != 'models'} if entry else {}),
                    'models': models}
        print('MX_Switch, Keycap_1u: drawn')
    OUT.write_text(json.dumps(out, indent=1) + '\n')
    print(f'-> {OUT.relative_to(HW)} ({len(out)} parts, {len(done)} this board), models in {MODELS.relative_to(HW)}/')


if __name__ == '__main__':
    main()
