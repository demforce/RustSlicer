"""Facet seam paint. Compare emitted starts on identical STL and 3MF triangles."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import struct
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import loft, save, square_faces
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from wall_benchmark import filament, metrics, seam


def annotation(faces, paint):
    h = 0xcbf29ce484222325
    for face in faces:
        for point in face:
            for x in point:
                value, = struct.unpack('<f', struct.pack('<f', x))
                for b in struct.pack('<d', value):
                    h = ((h ^ b) * 0x100000001b3) % 2**64
    return json.dumps(dict(stl_fnv64=f'{h:016x}',
                           paint_seam=''.join(str(paint.get(i, 0)) for i in range(len(faces)))))


def stripe(dx):
    def ring(x, z):
        return [(a, b, z) for a, b in [(-4, -4), (-2+x, -4), (x, -4), (4, -4), (4, 4), (-4, 4)]]
    return loft([ring(0, 0), ring(dx, 2)], (0, 0))


def cases():
    block = square_faces(-4, 4)
    for name, ids in [('front', (0, 1)), ('diagonal', (5,)), ('rear', (4, 5)),
                      ('bend', (2, 3, 4, 5)), ('ring', range(8))]:
        for code in (4, 8):
            yield name+str(code), block, dict.fromkeys(ids, code), []
    for dx in (0, 2):
        faces = stripe(dx)
        yield 'stripe'+str(dx), faces, {4: 4, 5: 4}, []
        yield 'half'+str(dx), faces, {4: 4}, []
    yield 'split', block, {4: 4, 5: 8}, []
    yield 'caps', block, {8: 4, 9: 4, 10: 8, 11: 8}, []
    yield 'hole', square_faces(-4, 4, (-2, 2)), {2: 4, 3: 4}, []
    side = (3, -2, 0, 5, 1, 2)
    for kind in ['neutral', 'blocked', 'center']:
        box = side if kind == 'center' else (0, 3, 0, 5, 5, 2)
        yield kind, block, {4: 4, 5: 4}, [(kind, box)]


def measure(orca, inspect, folder, repeats, rotated, random, stripes):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, profile, labels = (folder/name for name in
                                       ('model.stl', 'placed.3mf', 'settings.json', 'paint.json'))
    positions = ['random'] if random else ['aligned', 'aligned_back', 'back', 'nearest']
    for name, faces, paint, boxes in cases():
        if rotated and name not in ('front4', 'diagonal4', 'stripe2', 'half2', 'bend8', 'rear8', 'hole'):
            continue
        if (stripes or random) and name not in ('stripe0', 'stripe2', 'half0', 'half2'):
            continue
        save(model, faces)
        labels.write_text(annotation(faces, paint))
        for angle in ((30, -40, -127.5) if rotated else (0,)):
            effective = project(fixture, faces, boxes, angle, paint=paint)
            for mode in ('classic', 'arachne'):
                for position in positions:
                    opts = base | dict(seam_position=position)
                    profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
                    cmd = [inspect, model, '--position-x=100', '--position-y=100',
                           f'--instance-rotation={effective}', '--profile', profile,
                           '--seam-paint', labels]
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
                    outside = [0, 0]
                    if name.startswith(('stripe', 'half')):
                        c, s = math.cos(math.radians(effective)), math.sin(math.radians(effective))
                        for j, layers in enumerate((rust, ref)):
                            for layer in layers:
                                x, y = seam(layer)
                                f = (layer.z-.1)/2
                                hi = f*int(name[-1])
                                lo = hi - 2 + (2*f if name.startswith('half') else 0)
                                if abs(-s*x+c*y+3.8) > .001 or not lo-.001 <= c*x+s*y <= hi+.001:
                                    outside[j] += 1
                    matches = sum(e <= .002 for e in errors)
                    yield dict(case=name, generator=mode, position=position, angle=angle,
                               matched=matches, count=len(errors), outside=outside[0], orca_outside=outside[1],
                               max_mm=max(errors), max_wall_pct=delta, rust_ms=median(times),
                               orca_ms=median(other), rust_xy=seam(rust[0]), orca_xy=seam(ref[0]),
                               passed=int(not outside[0] and (random or matches == len(errors)) and delta <= .5))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--stripes', action='store_true', help='Only run the analytical stripe and half-stripe cases')
    parser.add_argument('--rotated', action='store_true')
    parser.add_argument('--random', action='store_true', help='Check permitted regions, ignoring seed differences')
    parser.add_argument('--repeats', type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('At least one run required')
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir='fixtures') as folder:
        rows = list(measure(args.orca.resolve(), args.inspect, Path(folder).resolve(),
                            args.repeats, args.rotated, args.random, args.stripes))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r['passed']]
    for r in failed:
        print(r['case'], r['generator'], r['position'], r['angle'], r['matched'], r['rust_xy'], r['orca_xy'])
    print(f'{len(rows)-len(failed)}/{len(rows)} paint cases')
    print('matched', sum(r['matched'] for r in rows), '/', sum(r['count'] for r in rows))
    for key in ('outside', 'orca_outside'):
        print(key, sum(r[key] for r in rows), '/', sum(r['count'] for r in rows
                                                      if r['case'].startswith(('stripe', 'half'))))
    for key in ('rust_ms', 'orca_ms'):
        print(key, median(r[key] for r in rows))
    if failed and args.strict:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
