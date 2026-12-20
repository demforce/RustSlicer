"""Measure rotated Arachne corner vertices independently of seam start and winding."""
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
from plane_benchmark import paths
from precise_seam_benchmark import project
from reference_suite import reference
from threemf_benchmark import run


def loops(layer, origin):
    # These cases have no seam gap and one four-sided outer outline.
    result = []
    points = []
    for a, b in paths(layer, origin, 'Outer wall'):
        points.append(a)
        if b == points[0]:
            result.append(points)
            points = []
    if points or len(result) != 2:
        raise ValueError(f'Expected two closed walls at {layer.z}')
    return sorted(result, key=len)


def deviation(left, right):
    if len(left) != len(right):
        return math.inf
    # Compare corresponding vertices in printing order. Allow a cyclic
    # shift for the seam, but a change in direction must not pass.
    return min(max(math.dist(p, right[(i+j) % len(right)]) for i, p in enumerate(left))
               for j in range(len(right)))


def check(data, ref):
    stats = measure(data, ref, 2)
    a, b = center(data), center(ref)
    errors = [deviation(p, q) for layer, other in zip(data, ref, strict=True)
              for p, q in zip(loops(layer, a), loops(other, b), strict=True)]
    return dict(passed=int(max(errors) <= .002 and stats['max_wall_pct'] <= .5),
                max_mm=max(errors), outline=max(errors[::2]), bore=max(errors[1::2]),
                wall_pct=stats['max_wall_pct'], seams=stats['matched'])


def series(args, folder):
    base = json.loads(Path('examples/seams.json').read_text())
    source = folder/'part.3mf'
    profile = folder/'frame.json'
    for name, faces, _, angle, mode in inputs('sizes'):
        if angle not in (0, 45, -40, -127.5):
            continue
        project(source, faces, [], angle)
        for transition in (5, 10, 15, 20):
            for direction in ('ccw', 'cw'):
                opts = base | dict(wall_direction=direction, wall_transition_angle=transition,
                                   seam_position=mode)
                profile.write_text(json.dumps(opts | dict(wall_generator='arachne')))
                ref = reference(args.orca, source, 'arachne', folder, overrides=opts)
                row = dict(case=name, angle=angle, direction=direction, transition=transition)
                for key, exe in [('', args.inspect), ('before_', args.baseline)]:
                    if exe:
                        text, _ = run([exe, source, '--profile', profile])
                        values = check(parse(text, False), ref)
                        row.update({key+k: v for k, v in values.items()})
                yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    p.add_argument('--csv', type=Path)
    p.add_argument('--strict', action='store_true')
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
    for key in (['before_', ''] if args.baseline else ['']):
        print(f"{key.rstrip('_') or 'current'} {sum(r[key+'passed'] for r in rows)}/{len(rows)} "
              f"cases within 0.002 mm, max error {max(r[key+'max_mm'] for r in rows):.6f} mm, "
              f"wall error {max(r[key+'wall_pct'] for r in rows):.4f}%, "
              f"seam starts {sum(r[key+'seams'] for r in rows)}/{len(rows)*20}")
    if any(r['wall_pct'] > .5 or (args.strict and not r['passed']) for r in rows):
        raise SystemExit(1)
