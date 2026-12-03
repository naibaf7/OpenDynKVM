#!/usr/bin/env python3
"""
Generic OpenDynKVM -- schematic emitter (KiCad 10).  Adapted from the OpenRower generator.

The circuit netlist is defined by the board module (hardware/<board>/board.py); this file is the
board-agnostic emitter: it loads the board, lays the parts out into rows and writes the sheet.

Run from hardware/:   uv run tools/gen_schematic.py [--board NAME]
Overwrites the board's .kicad_sch.  Hand edits in eeschema are lost on re-run.
"""

import copy
import math
import os
import re
import sys
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sexpr import Q, dump, find, first, parse, prop  # noqa: E402
from hwlib import load_board  # noqa: E402

STUB = 2.54
GRID = 2.54
COLUMN_W = 230.0


def bootstrap(name):
    """Load the board module and bind its specs to module-level globals."""
    board = load_board(name)
    spec = board.build()
    g = globals()
    for key in ('PARTS', 'LAYOUT', 'BLOCK_TITLES', 'NOTES', 'FLAGS', 'PROJECT', 'ROOT_UUID', 'NS',
                'HERE', 'OUT', 'SYSLIB', 'PRJLIB'):
        g[key] = spec[key]
    g['STUB'] = spec.get('STUB', 2.54)
    g['GRID'] = spec.get('GRID', 2.54)
    g['COLUMN_W'] = spec.get('COLUMN_W', 230.0)
    g['TITLE'] = spec.get('TITLE', 'OpenDynKVM')
    g['DATE'] = spec.get('DATE', '2026-10-22')
    g['REV'] = spec.get('REV', '5')
    g['TEXT_PREFIX'] = spec.get('TEXT_PREFIX', 'OpenDynKVM  -  generated schematic')
    return spec


# ── symbol library handling ───────────────────────────────────────────────────
_libcache = {}


def _lib(libname):
    path = PRJLIB if libname == 'KVM' else f'{SYSLIB}/{libname}.kicad_sym'
    if path not in _libcache:
        _libcache[path] = {s[1]: s for s in find(parse(open(path).read()), 'symbol')}
    return _libcache[path]


def flatten(syms, name):
    s = copy.deepcopy(syms[name])
    ext = first(s, 'extends')
    if not ext:
        return s
    parent = flatten(syms, ext[1])
    child_props = {p[1]: p for p in find(s, 'property')}
    out = ['symbol', Q(name)]
    for item in parent[2:]:
        if isinstance(item, list) and item[0] == 'property':
            out.append(child_props.pop(item[1], item))
        elif isinstance(item, list) and item[0] == 'symbol':
            sub = copy.deepcopy(item)
            sub[1] = Q(name + sub[1][len(ext[1]):])
            out.append(sub)
        else:
            out.append(item)
    idx = next(i for i, it in enumerate(out) if isinstance(it, list) and it[0] == 'symbol')
    out[idx:idx] = list(child_props.values())
    return out


def lib_symbol(lib_id):
    libname, name = lib_id.split(':')
    return flatten(_lib(libname), name)


def symbol_pins(sym, unit):
    pins = {}
    for sub in find(sym, 'symbol'):
        m = re.match(r'.*_(\d+)_(\d+)$', sub[1])
        u, style = int(m.group(1)), int(m.group(2))
        if u not in (0, unit) or style not in (0, 1):
            continue
        for p in find(sub, 'pin'):
            at = first(p, 'at')
            num = first(p, 'number')[1]
            pins[num] = (float(at[1]), float(at[2]), float(at[3]))
    return pins


def body_box(sym):
    xs, ys = [], []
    for sub in find(sym, 'symbol'):
        for r in find(sub, 'rectangle'):
            for k in ('start', 'end'):
                e = first(r, k)
                xs.append(float(e[1]))
                ys.append(float(e[2]))
        for pl in find(sub, 'polyline'):
            for xy in find(first(pl, 'pts'), 'xy'):
                xs.append(float(xy[1]))
                ys.append(float(xy[2]))
        for c in find(sub, 'circle'):
            ctr, rad = first(c, 'center'), float(first(c, 'radius')[1])
            xs += [float(ctr[1]) - rad, float(ctr[1]) + rad]
            ys += [float(ctr[2]) - rad, float(ctr[2]) + rad]
    return (min(xs), min(ys), max(xs), max(ys)) if xs else (-1.27, -1.27, 1.27, 1.27)


def xform(pos, rot, x, y):
    r = math.radians(rot)
    xr = x * math.cos(r) - y * math.sin(r)
    yr = x * math.sin(r) + y * math.cos(r)
    return (round(pos[0] + xr, 3), round(pos[1] - yr, 3))


def step(pt, ang, dist):
    a = math.radians(ang)
    return (round(pt[0] + dist * math.cos(a), 3), round(pt[1] - dist * math.sin(a), 3))


def uid(*key):
    return ['uuid', Q(str(uuid.uuid5(NS, ':'.join(str(k) for k in key))))]


def effects(size=1.27, justify=None, hide=False):
    e = ['effects', ['font', ['size', size, size]]]
    if justify:
        e.append(['justify'] + justify.split())
    return e


def sym_prop(name, value, at, hide=False, justify=None, ang=0):
    p = ['property', Q(name), Q(value), ['at', at[0], at[1], ang]]
    if hide:
        p.append(['hide', 'yes'])
    p += [['show_name', 'no'], ['do_not_autoplace', 'no'], effects(justify=justify)]
    return p


def wire(a, b):
    return ['wire', ['pts', ['xy', a[0], a[1]], ['xy', b[0], b[1]]],
            ['stroke', ['width', 0], ['type', 'default']], uid('wire', a, b)]


def label(net, at, ang):
    just = 'left' if ang in (0, 90) else 'right'
    return ['global_label', Q(net), ['shape', 'passive'], ['at', at[0], at[1], ang], ['fields_autoplaced', 'yes'],
            effects(justify=just), uid('label', net, at),
            ['property', Q('Intersheetrefs'), Q('${INTERSHEET_REFS}'), ['at', at[0], at[1], 0], ['hide', 'yes'],
             effects(justify=just)]]


def instance(ref, unit, lib_id, value, pos, rot, props, pins, in_bom=True, key=None, dnp=False):
    key = key or (ref, unit)
    node = ['symbol', ['lib_id', Q(lib_id)], ['at', pos[0], pos[1], rot], ['unit', unit],
            ['body_style', 1], ['exclude_from_sim', 'no'], ['in_bom', 'yes' if in_bom else 'no'],
            ['on_board', 'yes'], ['in_pos_files', 'yes' if in_bom else 'no'], ['dnp', 'yes' if dnp else 'no'],
            uid('sym', *key)]
    node += props
    node += [['pin', Q(n), uid('pin', *key, n)] for n in sorted(pins)]
    node.append(['instances', ['project', Q(PROJECT),
                               ['path', Q('/' + ROOT_UUID), ['reference', Q(ref)], ['unit', unit]]]])
    return node


POWER_LIB = {'GND': 'power:GND', '+3V3': 'power:+3V3', '+5V': 'power:+5V', '+1V1': 'power:+1V1'}
_pwr_count = [0]


def power_symbol(net, at, out_ang):
    _pwr_count[0] += 1
    ref = f'#PWR{_pwr_count[0]:04d}'
    graphic = 270 if net == 'GND' else 90
    rot = (out_ang - graphic) % 360
    vpos = step(at, out_ang, 5.08 if net == 'GND' else 4.45)
    props = [sym_prop('Reference', ref, at, hide=True),
             sym_prop('Value', net, vpos),
             sym_prop('Footprint', '', at, hide=True),
             sym_prop('Datasheet', '', at, hide=True),
             sym_prop('Description', '', at, hide=True)]
    return instance(ref, 1, POWER_LIB[net], net, at, rot, props, ['1'], key=('pwr', net, at))


def label_len(net):
    return 0 if net is None else (4.0 if net in POWER_LIB else 1.0 * len(net) + 2.0)


def extent(p, sym, pins):
    bx0, by0, bx1, by1 = body_box(sym)
    xs = [bx0, bx1]
    ys = [-by0, -by1]
    for num, net in p['pins'].items():
        x, y, a = pins[num]
        pt = xform((0, 0), p['rot'], x, y)
        out = (a + 180 + p['rot']) % 360
        end = step(pt, out, STUB + label_len(net) + (2.0 if net in POWER_LIB else 0))
        xs += [pt[0], end[0]]
        ys += [pt[1], end[1]]
        if out in (0, 180):
            ys += [end[1] - 1.5, end[1] + 1.5]
        else:
            xs += [end[0] - 1.5, end[0] + 1.5]
    return min(xs) - 1.27, min(ys) - 3.0, max(xs) + 1.27, max(ys) + 3.0


def snap(v):
    return round(v / GRID) * GRID


BLOCK_END = {}


def layout(parts):
    for b in sorted({p['block'] for p in parts}):
        x0, y0 = LAYOUT[b]
        x, y, row_h = x0, y0 + 8, 0.0
        for p in [q for q in parts if q['block'] == b]:
            sym = lib_symbol(p['lib_id'])
            pins = symbol_pins(sym, p['unit'])
            ex0, ey0, ex1, ey1 = extent(p, sym, pins)
            w, h = ex1 - ex0, ey1 - ey0
            if x + w > x0 + COLUMN_W and x > x0:
                x, y, row_h = x0, y + row_h + 2.54, 0.0
            p['pos'] = (snap(x - ex0), snap(y - ey0))
            x += w + 2.54
            row_h = max(row_h, h)
        BLOCK_END[b] = y + row_h


def main():
    name = 'kvm'
    for i, arg in enumerate(sys.argv[1:]):
        if arg == '--board' and i + 1 < len(sys.argv[1:]):
            name = sys.argv[1:][i + 1]
    bootstrap(name)
    layout(PARTS)
    used_libs = {}
    items = []
    for p in PARTS:
        sym = lib_symbol(p['lib_id'])
        used_libs[p['lib_id']] = sym
        pins = symbol_pins(sym, p['unit'])
        missing = set(p['pins']) - set(pins)
        if missing:
            sys.exit(f"{p['ref']}: pins {missing} not in {p['lib_id']} unit {p['unit']}")
        unmapped = set(pins) - set(p['pins'])
        if unmapped and p['lib_id'] != 'Mechanical:MountingHole':
            sys.exit(f"{p['ref']}: pins {sorted(unmapped)} have no net (use None for no-connect)")

        bx0, by0, bx1, by1 = body_box(sym)
        x0, y0 = p['pos']
        if p['rot'] in (90, 270):
            bx0, by0, bx1, by1 = by0, bx0, by1, bx1
        ref_at = (round(x0 + bx0, 2), round(y0 - by1 - 1.27, 2))
        val_at = (round(x0 + bx0, 2), round(y0 - by0 + 2.54, 2))
        ds = prop(sym, 'Datasheet')
        desc = prop(sym, 'Description')
        props = [sym_prop('Reference', p['ref'], ref_at, justify='left'),
                 sym_prop('Value', p['value'], val_at, justify='left'),
                 sym_prop('Footprint', p['fp'], p['pos'], hide=True),
                 sym_prop('Datasheet', ds[2] if ds else '', p['pos'], hide=True),
                 sym_prop('Description', desc[2] if desc else '', p['pos'], hide=True)]
        if p['lcsc']:
            props.append(sym_prop('LCSC', p['lcsc'], p['pos'], hide=True))
        if p['mpn']:
            props.append(sym_prop('MPN', p['mpn'], p['pos'], hide=True))
        if p['fit']:
            props.append(sym_prop('Fit', p['fit'], p['pos'], hide=True))
        items.append(instance(p['ref'], p['unit'], p['lib_id'], p['value'], p['pos'], p['rot'],
                              props, list(pins), in_bom=p['in_bom'], dnp=p.get('dnp', False)))

        done = set()
        for num, net in p['pins'].items():
            x, y, a = pins[num]
            pt = xform(p['pos'], p['rot'], x, y)
            if pt in done:
                continue
            done.add(pt)
            if net is None:
                items.append(['no_connect', ['at', pt[0], pt[1]], uid('nc', p['ref'], num)])
                continue
            out = (a + 180 + p['rot']) % 360
            end = step(pt, out, STUB)
            items.append(wire(pt, end))
            if net in POWER_LIB:
                items.append(power_symbol(net, end, out))
            else:
                items.append(label(net, end, int(out)))

    fx, fy = snap(1100.0), snap(760.0)
    for k, net in enumerate(FLAGS):
        at = (round(fx + 10.16 * k, 2), fy)
        b = (at[0], at[1] + 5.08)
        items.append(wire(at, b))
        _pwr_count[0] += 1
        items.append(instance(f'#FLG{_pwr_count[0]:04d}', 1, 'power:PWR_FLAG', 'PWR_FLAG', at, 0,
                              [sym_prop('Reference', f'#FLG{_pwr_count[0]:04d}', at, hide=True),
                               sym_prop('Value', 'PWR_FLAG', (at[0], at[1] - 3.81)),
                               sym_prop('Footprint', '', at, hide=True),
                               sym_prop('Datasheet', '', at, hide=True),
                               sym_prop('Description', '', at, hide=True)],
                              ['1'], key=('flag', net)))
        if net in POWER_LIB:
            items.append(power_symbol(net, b, 270))
        else:
            items.append(label(net, b, 270))

    for net in POWER_LIB:
        used_libs[POWER_LIB[net]] = lib_symbol(POWER_LIB[net])
    used_libs['power:PWR_FLAG'] = lib_symbol('power:PWR_FLAG')

    texts = [((20.32, 20.32), 3.0, TEXT_PREFIX)]
    texts += [((LAYOUT[b][0], LAYOUT[b][1] + 3), 2.0, t) for b, t in BLOCK_TITLES.items()]
    texts += [((1100.0, 740.0 + 3.0 * i - 20), 1.27, line) for i, line in enumerate(NOTES)]
    for (x, y), size, text in texts:
        items.append(['text', Q(text), ['exclude_from_sim', 'no'], ['at', x, y, 0],
                      effects(size=size, justify='left bottom'), uid('text', text)])

    lib_symbols = ['lib_symbols']
    for lib_id in sorted(used_libs):
        s = copy.deepcopy(used_libs[lib_id])
        s[1] = Q(lib_id)
        lib_symbols.append(s)

    sch = ['kicad_sch', ['version', '20260306'], ['generator', Q('eeschema')],
           ['generator_version', Q('10.0')], ['uuid', Q(ROOT_UUID)], ['paper', Q('A0')],
           ['title_block', ['title', Q(TITLE)], ['date', Q(DATE)],
            ['rev', Q(REV)], ['comment', 1, Q('Generated by tools/gen_schematic.py - edit the generator, not this file')]],
           lib_symbols] + items + [
           ['sheet_instances', ['path', Q('/'), ['page', Q('1')]]], ['embedded_fonts', 'no']]
    with open(OUT, 'w') as f:
        f.write(dump(sch) + '\n')
    over = {b: round(BLOCK_END[b], 1) for b in BLOCK_END}
    print(f'wrote {OUT}: {len(PARTS)} symbols; block bottoms: {over}')


if __name__ == '__main__':
    main()
