"""Compare tilt-sensitive automatic support decisions, placement and extrusion."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, save, sloping_wall
from reference_suite import reference
from support_benchmark import BASE, CONTACT, extent
from threemf_benchmark import run
from wall_benchmark import filament


def inputs(trees, sweep=False):
    if sweep:
        # Vary when the projected overhang and the dense interface
        # cross a cell boundary. Both signs of the offset are tested
        # in the ordinary four-rotation suite.
        for step in range(25, 49):
            for y in [-30, -45]:
                yield (f'{step/100:.2f}', 0, sloping_wall(step/100),
                       dict(support_style='grid', build_plate_tilt_x=0, build_plate_tilt_y=y))
        return
    # A horizontal shelf just above the 3 degree threshold. The two
    # sloping walls straddle the ordinary 30 degree threshold.
    shelf = [[(37 if x == 46 else x, y, z) for x, y, z in face]
             for face in arch(0, cantilever=True)]
    styles = ('organic', 'tree_slim') if trees else ('snug', 'grid')
    for shape, model, threshold, angle in [
            ('shelf', shelf, 3, 45),
            ('gentle', sloping_wall(.28), 30, 30),
            ('steep', sloping_wall(.38), 30, 30)]:
        for rot in range(4):
            def turn(x, y, z):
                for _ in range(rot):
                    x, y = 68-y, x
                return x, y, z
            faces = [[turn(*v) for v in face] for face in model]
            for style in styles:
                options = dict(support_style=style, support_threshold_angle=threshold)
                if trees:
                    options.update(support_type='tree(auto)', max_bridge_length=0)
                for x, y in [(0, 0), (angle, 0), (-angle, 0), (0, angle), (0, -angle)]:
                    yield shape, 90*rot, faces, options | dict(build_plate_tilt_x=x, build_plate_tilt_y=y)


def compare(layers, ref):
    if len(layers) != len(ref) or not layers:
        raise ValueError('Different layer schedules')
    same, ordered, worst, total, error = 0, 0, 0., 0., 0.
    actual, expected = [], []
    for i, (a, b) in enumerate(zip(layers, ref), 1):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f'Layer {i} has different Z')
        left, right = [layer.roles & {BASE, CONTACT} for layer in (a, b)]
        if left:
            actual.append(i)
        if right:
            expected.append(i)
        same += bool(left) == bool(right)
        ordered += left == right
        for role in left | right:
            if role in left & right:
                worst = max(worst, *(abs(x-y) for x, y in zip(extent(a, role), extent(b, role))))
            x, y = filament([a], role), filament([b], role)
            total += y
            error += abs(x-y)
    pct = 100*error/total if total else 100. if error else 0.
    return dict(presence=int(actual == expected), roles=int(ordered == len(ref)),
                detailed=int(ordered == len(ref) and pct <= 5. and worst <= .5),
                active=len(actual), expected=len(expected), match=same, layers=len(ref),
                rust_e=sum(filament(layers, r) for r in (BASE, CONTACT)), orca_e=total,
                filament_pct=pct, max_extent_mm=worst if ordered == len(ref) else None)


def series(args, folder):
    fixture, profile = folder/'part.stl', folder/'profile.json'
    base = json.loads(Path('examples/tilt.json').read_text())
    for shape, angle, faces, options in inputs(args.trees, args.sweep):
        save(fixture, faces)
        opts = base | options
        profile.write_text(json.dumps(opts))
        durations = []
        for _ in range(args.repeats):
            ref = reference(args.orca, fixture, 'arachne', folder, overrides=opts, timings=durations)
        row = dict(shape=shape, rotation=angle, style=opts['support_style'],
                   tilt_x=opts['build_plate_tilt_x'], tilt_y=opts['build_plate_tilt_y'],
                   orca_ms=median(durations))
        for key, exe in [('', args.inspect), ('before_', args.baseline)]:
            if not exe:
                continue
            times, previous = [], None
            for _ in range(args.repeats):
                raw, elapsed = run([exe, fixture, '--profile', profile])
                if previous is not None and raw != previous:
                    raise ValueError(f'Unstable Rust export for {row}')
                previous = raw
                times.append(elapsed)
            stats = compare(parse(raw, False), ref)
            row.update({key+k: v for k, v in stats.items()})
            row[key+'rust_ms'] = median(times)
        print(f"{shape:6} {angle:3} {row['style']:9} {row['tilt_x']:3} {row['tilt_y']:3} "
              f"layers={row['active']}/{row['expected']} E={row['filament_pct']:.2f}% "
              f"presence={row['presence']} roles={row['roles']} detailed={row['detailed']}", flush=True)
        yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    group = p.add_mutually_exclusive_group()
    group.add_argument('--trees', action='store_true')
    group.add_argument('--sweep', action='store_true',
                       help='Grid transitions on 24 X slopes at two Y tilts')
    p.add_argument('--csv', type=Path)
    p.add_argument('--strict', choices=['presence', 'roles', 'detailed'])
    p.add_argument('--repeats', type=int, default=1)
    args = p.parse_args()
    if args.repeats < 1:
        p.error('Positive repeats required')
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
        print(key or 'current', *(f"{k}={sum(r[key+k] for r in rows)}/{len(rows)}"
                                 for k in ['presence', 'roles', 'detailed']))
        for stat in ['filament_pct', 'max_extent_mm', 'rust_ms', 'orca_ms']:
            name = stat if stat == 'orca_ms' else key+stat
            data = [r[name] for r in rows if r[name] is not None and
                    (stat.endswith('ms') or r['expected'] or r[key+'active'])]
            if data:
                print(f'  {stat}: median {median(data):.5f} max {max(data):.5f} n={len(data)}')
    if args.strict and not all(r[args.strict] for r in rows):
        raise SystemExit(1)
