"""Measure wall starts and material in hollow tree branches against OrcaSlicer."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import reference
from support_benchmark import BASE, CONTACT
from threemf_benchmark import run
from wall_benchmark import filament


def cases():
    for style in ('organic', 'tree_slim', 'tree_strong', 'tree_hybrid'):
        for name in ('floating-tip', 'arch-0', 'arch-90', 'tall-arch', 'tall-ledge'):
            for walls in (0, 1, 2):
                yield name, dict(support_style=style, tree_support_wall_count=walls,
                                 support_critical_regions_only=int(name == 'floating-tip'))


def starts(layer):
    # Reconstruct continuous paths instead of relying on the number of G1
    # commands. A clipped loop ends 0.15 spacings from its start. Allow
    # for rounding and the small chord error at a corner. An inward lead
    # increases this distance to at least a substantial part of a bead.
    paths = []
    for (a, b), (role, width, *_) in zip(layer.segments, layer.beads):
        if role != BASE:
            continue
        if not paths or paths[-1][1] != a:
            paths.append([a, b, width])
        else:
            paths[-1][1] = b
    gaps = anchors = 0
    for a, b, width in paths:
        distance = math.dist(a, b)
        gap = .15 * (width - .2 * (1 - math.pi / 4))
        gaps += abs(distance - gap) <= .005
        anchors += distance >= .75 * width
    return gaps, anchors, len(paths)


def compare(layers, ref):
    if len(layers) != len(ref) or not layers:
        raise ValueError('Different layer schedules')
    roles = True
    error = total = 0.
    paired = [0, 0, 0]
    rust = [0, 0, 0]
    orca = [0, 0, 0]
    for i, (a, b) in enumerate(zip(layers, ref)):
        if abs(a.z - b.z) > .00001:
            raise ValueError(f'Layer {i+1} has different Z')
        roles &= (a.roles & {BASE, CONTACT}) == (b.roles & {BASE, CONTACT})
        if not i:
            continue  # The foot contains an ordinary perimeter and raster.
        for j, (x, y) in enumerate(zip(starts(a), starts(b))):
            paired[j] += min(x, y)
            rust[j] += x
            orca[j] += y
        target = filament([b], BASE)
        total += target
        error += abs(filament([a], BASE) - target)
    if not total:
        raise ValueError('No branches above the bed')
    row = dict(roles=int(roles), filament_pct=100 * error / total)
    for i, label in enumerate(('gaps', 'leads', 'paths')):
        row[label] = rust[i]
        row['ref_' + label] = orca[i]
        row['paired_' + label] = paired[i]
    return row


def series(args, folder):
    for name, changes in cases():
        fixture = Path('fixtures', name + '.stl').resolve()
        options = dict(enable_support=1, support_type='tree(auto)', independent_support_layer_height=0,
                       initial_layer_line_width=.4, high_precision_gcode=1, enable_arc_fitting=0) | changes
        profile = folder/'profile.json'
        profile.write_text(json.dumps(options))
        ref = reference(args.orca, fixture, 'arachne', folder, overrides=options)
        row = dict(model=name, style=changes['support_style'], walls=changes['tree_support_wall_count'])
        for key, exe in [('', args.inspect), ('before_', args.baseline)]:
            if exe:
                raw, _ = run([exe, fixture, '--profile', profile])
                row.update({key+k: v for k, v in compare(parse(raw, False), ref).items()})
        print(name, row['style'], row['walls'], f"E={row['filament_pct']:.2f}%",
              *(f"{k}={row[k]}/{row['ref_'+k]}" for k in ('gaps', 'leads', 'paths')), flush=True)
        yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--strict', action='store_true',
                        help='Require the same support roles and matching starts on direct floating tips')
    args = parser.parse_args()
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        rows = list(series(args, Path(tmp).resolve()))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    for key in (['before_', ''] if args.baseline else ['']):
        print(key or 'current', 'roles', sum(r[key+'roles'] for r in rows), len(rows),
              f"median E={median(r[key+'filament_pct'] for r in rows):.3f}%")
        for label in ('gaps', 'leads', 'paths'):
            print('  ', label, 'Rust, Orca, paired by layer',
                  *(sum(r[key+prefix+label] for r in rows) for prefix in ('', 'ref_', 'paired_')))
    # A direct floating tip forms a single hollow column. Here every
    # clipping gap and every lead can be paired on its actual layer.
    tips = [r for r in rows if r['model'] == 'floating-tip' and r['style'] != 'organic']
    matched = sum(all(r[k] == r['ref_' + k] == r['paired_' + k]
                      for k in ('gaps', 'leads', 'paths')) for r in tips)
    print(f'Direct floating tips with identical counts per layer: {matched}/{len(tips)}')
    if args.strict and (matched != len(tips) or not all(r['roles'] for r in rows)):
        raise SystemExit(1)
