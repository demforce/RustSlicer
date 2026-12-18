"""Measure enforced, blocked and neutral boxes against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import save, square_faces
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from wall_benchmark import filament, metrics, seam


def cases():
    top = (-2, 3, 0, 1, 5, 2)
    side = (3, -2, 0, 5, 1, 2)
    corner = (2, 1, 0, 5, 5, 2)
    rear = (-5, 3, 0, 5, 5, 2)
    full = (-5, -5, 0, 5, 5, 2)
    cut = (0, 3, 0, 5, 5, 2)
    return {
        'top': [('enforced', top)],
        'side': [('enforced', side)],
        'corner': [('enforced', corner)],
        'rear': [('enforced', rear)],
        'full': [('enforced', full)],
        'avoid': [('blocked', corner)],
        'rearblock': [('blocked', rear)],
        'blocked': [('blocked', full)],
        'window': [('neutral', top), ('blocked', full)],
        'window2': [('neutral', corner), ('blocked', full)],
        'restore': [('neutral', corner), ('blocked', rear)],
        'subtract': [('blocked', cut), ('enforced', top)],
        'neutral': [('neutral', cut), ('enforced', top)],
        'mixed': [('enforced', top), ('blocked', full)],
        'many': [('enforced', side), ('enforced', top)],
        'tie': [('enforced', (-2, -5, 0, 1, 5, 2))],
        'bigger': [('enforced', side), ('enforced', (-2, 3, 0, 2, 5, 2))],
        'small': [('enforced', (-1, 3, 0, -.75, 5, 2))],
        'strong': [('blocked', full), ('enforced', side), ('center', top)],
        'height': [('enforced', (-2, 3, .6, 1, 5, 1.6)), ('blocked', corner)],
    }


def eligible(point, boxes, z, angle):
    # Independent check on the square centerline in STL coordinates.
    theta = math.radians(-angle)
    c, s = math.cos(theta), math.sin(theta)
    x, y = point
    local = (c*x-s*y, s*x+c*y)

    def rank(x, y):
        for kind, (a, b, low, u, v, high) in boxes:
            if a <= x <= u and b <= y <= v and low < z <= high:
                return {'enforced': 2, 'neutral': 1, 'blocked': 0}[kind]
        return 1

    # These test boxes have boundaries at multiples of 0.05 mm.
    best = max(rank(*p) for i in range(-76, 77) for a in (-3.8, 3.8)
               for p in ((i*.05, a), (a, i*.05)))
    # G-code coordinates are rounded to the closest micrometre.
    return any(rank(local[0]+dx, local[1]+dy) == best
               for dx in (-.0008, 0., .0008) for dy in (-.0008, 0., .0008))


def measure(orca, inspect, folder, repeats, rotated, random):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, profile = (folder/name for name in ('model.stl', 'placed.3mf', 'settings.json'))
    faces = square_faces(-4, 4)
    save(model, faces)
    positions = ['random'] if random else ['aligned', 'aligned_back', 'back', 'nearest']
    for name, boxes in cases().items():
        if rotated and name not in ('top', 'side', 'corner', 'avoid', 'subtract', 'window', 'small'):
            continue
        for angle in ((30, -40, -127.5) if rotated else (0,)):
            effective = project(fixture, faces, boxes, angle)
            for mode in ('classic', 'arachne'):
                for position in positions:
                    opts = base | dict(seam_position=position)
                    profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
                    cmd = [inspect, model, '--position-x=100', '--position-y=100',
                           f'--instance-rotation={effective}', '--profile', profile]
                    flags = [f'--seam-{k}=' + ','.join(map(str, box)) for k, box in boxes]
                    times, other = [], []
                    prev = None
                    for _ in range(repeats):
                        ref = reference(orca, fixture, mode, folder, overrides=opts, timings=other)
                        t = time.perf_counter()
                        output = subprocess.run(cmd+flags, check=True, capture_output=True, text=True)
                        times.append((time.perf_counter()-t)*1000)
                        if prev is not None and prev != output.stdout:
                            raise ValueError(f'Unstable export on {name}')
                        prev = output.stdout
                    rust = parse(prev, False)
                    if len(rust) != 10 or len(ref) != 10:
                        raise ValueError(f'{name}: expected ten layers')
                    errors, _ = compare(rust, ref, False)
                    role = 'Outer wall'
                    delta = 0.
                    for a, b in zip(rust, ref, strict=True):
                        def values(layer):
                            return (*metrics([layer], role), filament([layer], role))
                        delta = max(delta, *(abs(x/y-1)*100 for x, y in zip(values(a), values(b))))
                    if name == 'strong':
                        def valid(layer):
                            return math.dist(seam(layer), (-.5, 3.8)) <= .002
                    else:
                        def valid(layer):
                            return eligible(seam(layer), boxes, layer.z-.1, effective)
                    ok, reference_ok = (sum(map(valid, layers)) for layers in (rust, ref))
                    matches = sum(e <= .002 for e in errors)
                    yield dict(case=name, generator=mode, position=position, angle=angle,
                               matched=matches, eligible=ok, orca_eligible=reference_ok,
                               max_mm=max(errors), max_wall_pct=delta, rust_ms=median(times),
                               orca_ms=median(other), rust_xy=seam(rust[0]), orca_xy=seam(ref[0]),
                               passed=int(ok == 10 and (random or matches == 10) and delta <= .5))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--require-eligible', action='store_true',
                        help='Require permitted starts and unchanged wall metrics, allow other eligible points')
    parser.add_argument('--rotated', action='store_true')
    parser.add_argument('--random', action='store_true', help='Check permitted regions, ignoring seed differences')
    parser.add_argument('--repeats', type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('At least one run required')
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir='fixtures') as folder:
        rows = list(measure(args.orca.resolve(), args.inspect, Path(folder).resolve(),
                            args.repeats, args.rotated, args.random))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r['passed']]
    for r in failed:
        print(r['case'], r['generator'], r['position'], r['angle'], r['rust_xy'], r['orca_xy'])
    print(f'{len(rows)-len(failed)}/{len(rows)} zone cases')
    for key in ('eligible', 'orca_eligible', 'matched'):
        print(key, sum(r[key] for r in rows), '/', 10*len(rows))
    for key in ('rust_ms', 'orca_ms'):
        print(key, median(r[key] for r in rows))
    if args.require_eligible and any(r['eligible'] != 10 or r['max_wall_pct'] > .5 for r in rows):
        raise SystemExit(1)
    if failed and args.strict:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
