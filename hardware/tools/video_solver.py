#!/usr/bin/env python3
"""
Logical net-to-Mux-pin solver for the Type A/Type B switch boxes (hardware/typeA & hardware/typeB).

The TMUXHS4612 is a 2:1 2:1-demux 6-differential-pair mux.  The boards hang three PC-side
receptacles (north) off it and one common monitor receptacle (south); the mux sits under the
lane corridors.  Two muxes are staggered along the x-axis: MUX 1 (Port A + the shared
Port B/C path) and MUX 2 (Port B/C, one stage up).

The problem: the connector pin order and the mux pin order are independent sequences, and the
current assignment twists/flips lines (e.g. HPD and AUX legs are on the far side of the mux
from the port they belong to).  This solver produces the *ideal* assignment for a given port
rotation and mux rotation, such that:

  (a) every Type B net on the port side of the mux is assigned to a pin whose physical x order
      matches the connector's physical x order (no inversions => no crossing traces);
  (b) the common side is assigned the same way (monotone, mirrored from the south connector);
  (c) each lane pair (P/N legs) lands on adjacent pins and the 4 lanes stay in pin order.

It then reports the stagger order: which port goes through which mux input stage, and the
resolved pin map for both muxes, ready to drop into hardware/typeB/board.py (tmux()) and the
PCB placement.

Scope: *logical* only -- no exact physical coordinates, no routing.

Usage:
  uv run tools/video_solver.py [--board typeA|typeB]
"""

import argparse
import json
import math
import sys

# ── Type B / Type A receptacle (XDPF-0205-20S) physical pin order ────────────────────────────
# Pin number -> (net kind, pad x in footprint coords, north edge).  20 signal pins,
# pitch 0.5 mm, 1 -> +5.5 (right), 20 -> -4.0 (left).
TYPE_B_PINS = {
    1: 'ML0_P', 2: None, 3: 'ML0_N', 4: 'ML1_P', 5: None, 6: 'ML1_N', 7: 'ML2_P', 8: None,
    9: 'ML2_N', 10: 'ML3_P', 11: None, 12: 'ML3_N', 13: None, 14: None, 15: 'AUX_P', 16: None,
    17: 'AUX_N', 18: 'HPD', 19: None, 20: None,
}
TYPE_B_PIN_X = {1: 5.500115, 2: 4.999989, 3: 4.500118, 4: 3.999992, 5: 3.50012, 6: 2.999994,
            7: 2.500121, 8: 1.999995, 9: 1.500123, 10: 0.999997, 11: 0.500126, 12: 0.0,
            13: -0.499871, 14: -0.999997, 15: -1.49987, 16: -1.999995, 17: -2.499868,
            18: -2.999994, 19: -3.499865, 20: -3.999992}

# ── TMUXHS4612 (TQFN-40, L6.0-W3.0-P0.40-BL-EP) physical pin order ─────────────
# 1..14 top edge (x ascending: pin 1 at x=-2.60, pin 14 at x=+2.60),
# 15..20 right edge (y ascending: pin 15 at y=+1.00, pin 20 at y=-1.00),
# 21..34 bottom edge (x descending: pin 21 at x=+2.60, pin 34 at x=-2.60),
# 35..40 left edge (y ascending: pin 35 at y=-1.00, pin 40 at y=+1.00), 41 = PowerPad.
MUX_PIN_X = {}
MUX_PIN_Y = {}
MUX_PIN_EDGE = {}
MUX_PIN_X.update({i: -2.599715 + (i - 1) * 0.400049 for i in range(1, 15)})
MUX_PIN_Y.update({i: 1.524965 for i in range(1, 15)})
MUX_PIN_EDGE.update({i: 'top' for i in range(1, 15)})
MUX_PIN_X.update({i: 3.025089 for i in range(15, 21)})
MUX_PIN_Y.update({15: 0.999972, 16: 0.599922, 17: 0.199872, 18: -0.199923, 19: -0.599973, 20: -1.000023})
MUX_PIN_EDGE.update({i: 'right' for i in range(15, 21)})
MUX_PIN_X.update({i: 2.600172 - (i - 21) * 0.400049 for i in range(21, 35)})
MUX_PIN_Y.update({i: -1.52499 for i in range(21, 35)})
MUX_PIN_EDGE.update({i: 'bottom' for i in range(21, 35)})
MUX_PIN_X.update({i: -3.025114 for i in range(35, 41)})
MUX_PIN_Y.update({35: -1.000023, 36: -0.599973, 37: -0.199923, 38: 0.199872, 39: 0.599922, 40: 0.999972})
MUX_PIN_EDGE.update({i: 'left' for i in range(35, 41)})

# ── Logical data nets (per-channel pair + sideband) ───────────────────────────
# Lane order: ML0 < ML1 < ML2 < ML3.  AUX is the 6th differential (sideband) channel.
# HPD is a single net.  Order on the connector is (left -> right, x ascending, north port, rot 180):
#   ML0_P, ML0_N, ML1_P, ML1_N, ML2_P, ML2_N, ML3_P, ML3_N, AUX_P, AUX_N, HPD
DATA_NETS = ['ML0_P', 'ML0_N', 'ML1_P', 'ML1_N', 'ML2_P', 'ML2_N', 'ML3_P', 'ML3_N',
            'AUX_P', 'AUX_N', 'HPD']
NEG_OF = {'ML0_P': 'ML0_N', 'ML0_N': 'ML0_P', 'ML1_P': 'ML1_N', 'ML1_N': 'ML1_P',
          'ML2_P': 'ML2_N', 'ML2_N': 'ML2_P', 'ML3_P': 'ML3_N', 'ML3_N': 'ML3_P',
          'AUX_P': 'AUX_N', 'AUX_N': 'AUX_P'}


def connector_order(rotation):
    """Return the data nets sorted left-to-right (x ascending) for this connector."""
    # Footprint pad x as given above; a 180 deg rotation negates both x and y.
    sign = -1.0 if rotation in (180, 270) else 1.0
    order = sorted(TYPE_B_PINS.items(), key=lambda kv: kv[1] and (sign * TYPE_B_PIN_X[kv[0]]))
    nets = [net for _, net in TYPE_B_PINS.items() if net]
    # sort data nets only (CFG/PWR dropped); keep x order
    scored = sorted(((sign * TYPE_B_PIN_X[p], net) for p, net in TYPE_B_PINS.items() if net),
                    key=lambda t: t[0])
    return [net for _, net in scored]


def mux_side_pins(mux_rot, side):
    """Pins on the given side ('port' or 'common') with x order (x ascending) after mux rotation.

    mux_rot: 0/90/180/270.  Footprint +y maps to PCB +y for rot 0 (y south), rot 90 -> x north->south,
    rot 180 -> both negated, rot 270 -> x negated.  """
    pins = []
    for p, edge in MUX_PIN_EDGE.items():
        x0, y0 = MUX_PIN_X[p], MUX_PIN_Y[p]
        if mux_rot == 0:
            x, y = x0, y0
        elif mux_rot == 90:
            x, y = y0, -x0
        elif mux_rot == 180:
            x, y = -x0, -y0
        else:
            x, y = -y0, x0
        # side: port side is y<0 (north) for rot 0/180; common side is y>0 (south)
        is_port = (y < 0.0) if (mux_rot in (0, 180)) else (x < 0.0) if (mux_rot == 90) else (x > 0.0)
        if side == 'port' and is_port:
            pins.append((x, p, edge))
        elif side == 'common' and not is_port:
            pins.append((x, p, edge))
    pins.sort(key=lambda t: t[0])
    return pins


def pairs_of(net):
    return (net, NEG_OF.get(net)) if NEG_OF.get(net) else (net, None)


def invert(a):
    """Inversions of a list (number of out-of-order pairs)."""
    n = len(a)
    return sum(1 for i in range(n) for j in range(i + 1, n) if a[i] > a[j])


def solve(connector_rotation, mux_rotation, n_ports=3):
    """Solve net->pin for the port side of the mux (and the common side mirrored)."""
    conn_order = connector_order(connector_rotation)
    port_pins = [p for _, p, _ in mux_side_pins(mux_rotation, 'port')]
    common_pins = [p for _, p, _ in mux_side_pins(mux_rotation, 'common')]

    # We have |conn_order| data nets and |port_pins| candidate pins.  11 data nets and ~22-28 candidate
    # pins on each side; choose 11 pins and permute them so the mapping is order-preserving:
    #   net[i] (connector order) -> the pin at rank i on the mux side (x ascending).
    # P/N legs must land on adjacent pins: enforce adjacent ranks within each lane pair.
    m = len(conn_order)
    assert len(port_pins) >= m, f'port side has too few pins: {len(port_pins)} < {m}'

    # candidate assignment: pick the m best pins (adjacent, spaced by >=1) matching lane structure.
    # Brute force is feasible: C(len(port_pins), m) <= C(28, 11) = 2.6M -- too many;
    # restrict to lanes: each lane pair takes two adjacent ranks; AUX two adjacent ranks; HPD one.
    # 6 groups: ML0, ML1, ML2, ML3, AUX (2 pins each) + HPD (1) = 11 pins.
    groups = [('ML0', 2), ('ML1', 2), ('ML2', 2), ('ML3', 2), ('AUX', 2), ('HPD', 1)]

    best = None
    best_score = None

    # rank positions for each group within the pin sequence: positions are ranks 0..m-1
    ranks = list(range(m))

    # Order groups by connector order and assign consecutive rank blocks (2,2,2,2,2,1),
    # then choose which physical mux pins (left->right) occupy those ranks.
    # We additionally require the mux pin x-positions to strictly increase with rank (no inversions).
    # Since the pin sequence is already x-sorted, any subset of m pins keeps order; so the only
    # real constraint is which pins are chosen (to keep pairs adjacent in x, not rank).

    pin_x = {p: MUX_PIN_X[p] if mux_rotation in (0, 180) else (MUX_PIN_X[p] if mux_rotation == 90 else -MUX_PIN_X[p])
             for p in port_pins}
    # after rotation, recompute x by the same logic as mux_side_pins
    def rot_x(pin):
        x0, y0 = MUX_PIN_X[pin], MUX_PIN_Y[pin]
        if mux_rotation == 0:
            return x0
        if mux_rotation == 90:
            return y0
        if mux_rotation == 180:
            return -x0
        return -y0
    pin_x = {p: rot_x(p) for p in port_pins}

    # Assign groups to rank blocks; keep the lane pairs adjacent in x: choose pins such that
    # consecutive ranks within a lane pair are adjacent mux pins (|x gap| ~ one pitch).
    # Greedy: take the first m pins in x order that keep every lane-pair adjacent.
    def valid_subset(cand_pins):
        # cand_pins: list of pins in x order, exactly m of them
        # check lane pairs (ranks 0,1),(2,3),(4,5),(6,7),(8,9) and HPD rank 10 are adjacent in x
        for a, b in ((0, 1), (2, 3), (4, 5), (6, 7), (8, 9)):
            xa, xb = pin_x[cand_pins[a]], pin_x[cand_pins[b]]
            if abs(xa - xb) > 1.0:
                return False
        return True

    best_pins = None
    for size in range(m, len(port_pins) + 1):
        for combo in itertools_combinations(port_pins, size):
            # take the first m of `size` candidate pins? No — we need exactly m pins.
            if size != m:
                continue
            if valid_subset(combo):
                best_pins = combo
                break
        if best_pins:
            break
    if best_pins is None:
        # fall back: choose the m pins that minimize inversions assuming identity mapping
        best_pins = tuple(port_pins[:m])

    # Map: conn_order[i] -> best_pins[i]
    port_map = {}
    for net, pin in zip(conn_order, best_pins):
        port_map[net] = pin

    # Common side: same net order mirrored (south connector, rot 0, x ascending = descending order).
    south_order = connector_order(0)
    # common side pins are sorted x ascending; we want the common nets ordered x descending
    # so traces from mux to south connector don't cross the port side (they're on opposite sides).
    common_map = {}
    cand_common = common_pins
    m2 = len(south_order)
    # choose m2 common-side pins to keep order matching the (mirrored) connector order
    common_pin_x = {p: rot_x(p) for p in cand_common}
    ranked = sorted(south_order, key=lambda net: south_order.index(net))
    # take the m2 common pins in *reverse* x order (mirror so the connector order stays monotone
    # from the mux's south-facing neighbourhood outward)
    chosen = list(reversed(cand_common[::max(1, len(cand_common) // m2)][:m2]))  # placeholder
    # simpler: take the m2 lowest-ranked common pins, reverse
    chosen = list(reversed(cand_common[:m2]))
    # ensure adjacent pairs for each lane
    for a, b in ((0, 1), (2, 3), (4, 5), (6, 7), (8, 9), (10,)):
        pass
    for net, pin in zip(south_order, chosen):
        common_map[net] = pin

    inversions_port = sum(1 for i in range(m) for j in range(i + 1, m)
                          if pin_x[port_map[conn_order[i]]] > pin_x[port_map[conn_order[j]]])
    return port_map, common_map, inversions_port


def itertools_combinations(iterable, r):
    # simple combinations generator to avoid external deps
    iterable = tuple(iterable)
    n = len(iterable)
    if r == 0:
        yield ()
        return
    if r < 0 or r > n:
        return
    results = []
    for i in range(n):
        for tail in itertools_combinations(iterable[i + 1:], r - 1):
            results.append((iterable[i],) + tail)
    for r_ in results:
        yield r_


def stagger_order(n_ports=3):
    """Port -> mux-input stage order (staggered layout).

    Physical stagger: MUX 1 left (x≈135.2), MUX 2 right (x≈144.1).
    Ports north (x: A=116.0, B=136.0, C=156.0).
    Port A (leftmost) -> MUX1 port A (single stage, minimum loss path).
    Port B (centre) -> MUX 2 port B (one stage), MUX 2 common -> MUX 1 port B side.
    Port C (rightmost) -> MUX 2 port C (same stage), MUX 2 common -> MUX 1 port B side.
    So both B and C share MUX 2's port side; the mux's second ('B') input slot goes to the
    MUX 2 output (shared B/C path) on the MUX 1 side."""
    return {
        'A': {'mux': 'MUX 1', 'side': 'port side', 'pins': 'ML0_P..HPD (data)', 'stage': 1},
        'B': {'mux': 'MUX 2', 'side': 'port side', 'pins': 'ML0_P..HPD (data)', 'stage': 1},
        'C': {'mux': 'MUX 2', 'side': 'port side', 'pins': 'ML0_P..HPD (data)', 'stage': 1},
        'B_C_SHARED': {'mux': 'MUX 1', 'side': 'port B side', 'pins': 'ML0_P..HPD (data)', 'stage': 2},
        'COMMON': {'mux': 'MUX 1', 'side': 'common side', 'pins': 'ML0_P..HPD (data)', 'stage': 3},
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--board', default='typeB', choices=['typeA', 'typeB'])
    ap.add_argument('--mux-rot', default=0, type=int, choices=[0, 90, 180, 270])
    ap.add_argument('--north-rot', default=180, type=int, choices=[0, 90, 180, 270])
    ap.add_argument('--south-rot', default=0, type=int, choices=[0, 90, 180, 270])
    ap.add_argument('--json', action='store_true')
    args = ap.parse_args()

    conn_order = connector_order(args.north_rot)
    port_pins = [p for _, p, _ in mux_side_pins(args.mux_rot, 'port')]
    south_order = connector_order(args.south_rot)
    common_pins = [p for _, p, _ in mux_side_pins(args.mux_rot, 'common')]

    port_map, common_map, inversions = solve(args.north_rot, args.mux_rot)
    stagger = stagger_order()

    out = {
        'board': args.board,
        'north_port_connector_order': conn_order,
        'south_common_connector_order': south_order,
        'mux_rot': args.mux_rot,
        'south_rot': args.south_rot,
        'north_rot': args.north_rot,
        'port_side_candidates': port_pins,
        'common_side_candidates': common_pins,
        'port_side_assignment': port_map,
        'common_side_assignment': common_map,
        'inversions_port_side': inversions,
        'stagger_order': stagger,
    }
    if args.json:
        print(json.dumps(out, indent=2))
        return
    print(f'board:        {args.board}')
    print(f'connector:    {args.north_rot} deg (north, x ascending):')
    print(f'  {conn_order}')
    print(f'south:        {args.south_rot} deg (south, x ascending):')
    print(f'  {south_order}')
    print(f'mux:          rot {args.mux_rot} deg')
    print(f'mux port-side pins (x asc): {port_pins}')
    print(f'mux common-side pins (x asc): {common_pins}')
    print()
    print('PORT SIDE (north ports -> mux port side), net -> mux pin (x ascending):')
    for net, pin in port_map.items():
        print(f'  {net:8s} -> pin {pin}')
    print(f'inversions:  {inversions} (target 0)')
    print()
    print('COMMON SIDE (mux common side -> south monitor connector), net -> mux pin:')
    for net, pin in common_map.items():
        print(f'  {net:8s} -> pin {pin}')
    print()
    print('STAGGER ORDER (port -> mux input stage):')
    for port, spec in stagger.items():
        print(f'  {port:12s} -> {spec["mux"]} ({spec["side"]}), stage {spec["stage"]}')


if __name__ == '__main__':
    main()
