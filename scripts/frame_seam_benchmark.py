"""Measure both seams on a rotated rectangular frame and paint crossing a corner."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import square_faces
from paint_benchmark import cases
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from threemf_benchmark import run
from wall_benchmark import filament, metrics


def inputs(group):
    if group in ('sizes', 'aspect'):
        # (half width, half height, frame thickness), with concentric openings.
        if group == 'sizes':
            frames = [(4, 4, 3), (8, 8, 2), (8, 4, 2), (4, 8, 2), (8, 8, 4), (12, 12, 3)]
            angles = [*range(0, 91, 5), -40, -127.5]
        else:
            # Independent dimensions at intermediate rotations. Swapping the
            # long axis isolates the two projections of a rotated opening.
            frames = [(w, h, t) for a, b, t in [(9, 5, 2), (12, 4, 2), (10, 6, 3)]
                      for w, h in ((a, b), (b, a))]
            angles = [*range(3, 90, 5), -13, -78]
        for w, h, t in frames:
            def scale(x, size):
                return (size if abs(x) == 4 else size-t) * (1 if x > 0 else -1)
            faces = [[(scale(x, w), scale(y, h), z) for x, y, z in face]
                     for face in square_faces(-4, 4, (-2, 2))]
            for angle in angles:
                yield f'{2*w}x{2*h}-t{t}', faces, {}, angle, 'aligned'
        return
    angles = [0, 30, -40, -127.5]
    modes = ['aligned', 'aligned_back']
    if group == 'sweep':
        angles = sorted([*range(0, 91, 5), 1, 44, 46, 89, 135, 180, 225, 270, -1, -30, -45, -60, -127.5])
        modes = ['aligned']
    for name, faces, paint, _ in cases():
        if name in ('hole', 'bend4'):
            for angle in angles:
                for mode in modes:
                    yield name, faces, paint, angle, mode
                    if group == 'sweep' and name == 'hole':
                        yield 'frame', faces, {}, angle, mode


def measure(data, ref, loops):
    if len(data) != 10 or len(ref) != 10:
        raise ValueError('Expected ten layers')
    errors, changes = compare(data, ref, False)
    if len(errors) != loops * 10:
        raise ValueError('Unexpected number of perimeters')
    def values(layer):
        return (*metrics([layer], 'Outer wall'), filament([layer], 'Outer wall'))
    delta = max(abs(x/y-1)*100 for l, r in zip(data, ref, strict=True)
                for x, y in zip(values(l), values(r), strict=True))
    # compare sorts by bounds, so the outside contour comes first.
    matches = sum(e <= .002 for e in errors)
    return dict(matched=matches, outer=sum(e <= .002 for e in errors[::loops]),
                max_mm=max(errors), drift_mm=changes[0], max_wall_pct=delta,
                passed=int(matches == len(errors) and delta <= .5))


def benchmark(args, folder):
    profile = Path('examples/seams.json')
    base = json.loads(profile.read_text())
    source = folder/'part.3mf'
    for name, faces, paint, angle, mode in inputs(args.group):
        project(source, faces, [], angle, paint=paint)
        for gen in (('arachne',) if args.group == 'aspect' else ('classic', 'arachne')):
            timings = []
            opts = base | dict(seam_position=mode)
            ref = reference(args.orca, source, gen, folder, overrides=opts, timings=timings)
            loops = 1 if name == 'bend4' else 2
            row = dict(case=name, generator=gen, angle=angle, position=mode,
                       count=loops*10, orca_ms=timings[0])
            runs = [('', args.inspect)]
            if args.baseline:
                runs.append(('before_', args.baseline))
            results = {}
            for i in range(args.repeats):
                for key, exe in runs:
                    data, ms = run([exe, source, '--profile', profile,
                                    '--wall-generator', gen, '--seam-position', mode])
                    text, times = results.setdefault(key, (data, []))
                    if text != data:
                        raise ValueError(f'Unstable export for {name} {gen} {angle}')
                    times.append(ms)
                runs.reverse()
            for key, (text, times) in results.items():
                values = measure(parse(text, False), ref, loops)
                row.update({key+k: v for k, v in values.items()})
                row[key+'rust_ms'] = median(times)
            yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--group', choices=['paint', 'sweep', 'sizes', 'aspect'], default='paint')
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    p.add_argument('--csv', type=Path)
    p.add_argument('--repeats', type=int, default=1, help='Rust CLI runs per configuration')
    p.add_argument('--strict', action='store_true')
    args = p.parse_args()
    if args.repeats < 1:
        p.error('At least one run required')
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        rows = list(benchmark(args, Path(tmp).resolve()))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    total = sum(r['count'] for r in rows)
    print(f"{args.group}, OrcaSlicer CLI median {median(r['orca_ms'] for r in rows):.3f} ms")
    for key in (['before_', ''] if args.baseline else ['']):
        print(f"{key.rstrip('_') or 'current'} {sum(r[key+'passed'] for r in rows)}/{len(rows)} cases, "
              f"{sum(r[key+'matched'] for r in rows)}/{total} starts within 0.002 mm "
              f"({sum(r[key+'outer'] for r in rows)}/{len(rows)*10} outside), "
              f"max wall error {max(r[key+'max_wall_pct'] for r in rows):.4f}%, "
              f"Rust CLI median {median(r[key+'rust_ms'] for r in rows):.3f} ms")
    if any(r['max_wall_pct'] > .5 or r['drift_mm'] > .002
           or (args.strict and not r['passed']) for r in rows):
        raise SystemExit(1)
