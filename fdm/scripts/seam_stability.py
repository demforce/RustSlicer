"""Measure seam movement under sub-micron placement changes on rotated frames."""
import argparse
import csv
import json
import math
from pathlib import Path
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from conical_benchmark import center
from frame_seam_benchmark import inputs, measure
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import starts
from threemf_benchmark import run


def local(data, angle):
    """Compare corresponding starts in part coordinates, on every layer."""
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    origin = center(data)
    return [(x*c + y*s, y*c - x*s) for layer in data
            for _, _, (x, y) in starts(layer, origin, ['Outer wall'])]


def series(args, folder):
    profile = Path('examples/seams.json')
    opts = json.loads(profile.read_text())
    source = folder/'part.3mf'
    for name, faces, _, nominal, _ in inputs('sizes'):
        if (name, nominal) not in [('8x8-t3', 70), ('24x24-t3', 40),
                                   ('24x24-t3', 55), ('24x24-t3', 70)]:
            continue
        base = {}
        for delta in [0, -.0001, -.00001, -.000005, .000005, .00001, .0001]:
            angle = project(source, faces, [], nominal + delta)
            ref = reference(args.orca, source, 'arachne', folder, overrides=opts)
            row = dict(case=name, angle=nominal, delta=delta, actual=angle)
            for key, exe in [('orca', None), ('rust', args.inspect), ('before', args.baseline)]:
                if key == 'before' and not exe:
                    continue
                data = ref
                if exe:
                    text, _ = run([exe, source, '--profile', profile, '--wall-generator=arachne'])
                    data = parse(text, False)
                    measurements = measure(data, ref, 2)
                    for metric in ['matched', 'max_wall_pct', 'drift_mm']:
                        row[key + '_' + metric] = measurements[metric]
                points = local(data, angle)
                if len(points) != 20:
                    raise ValueError(f'Unexpected perimeter count for {name} at {angle}')
                original = base.setdefault(key, points)
                row[key + '_shift_mm'] = max(math.dist(a, b)
                                            for a, b in zip(original, points, strict=True))
                row[key + '_hole_x'], row[key + '_hole_y'] = points[1]
            yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    p.add_argument('--csv', type=Path)
    args = p.parse_args()
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        rows = list(series(args, Path(tmp).resolve()))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    changed = [r for r in rows if r['delta']]
    for key in (['before'] if args.baseline else []) + ['rust', 'orca']:
        shifts = [r[key + '_shift_mm'] for r in changed]
        print(f'{key}: {sum(v <= .002 for v in shifts)}/{len(shifts)} stable, '
              f'max change {max(shifts):.6f} mm')
    if any(r['rust_shift_mm'] > .002 or r['rust_drift_mm'] > .002
           or r['rust_max_wall_pct'] > .5 for r in rows):
        raise SystemExit(1)
