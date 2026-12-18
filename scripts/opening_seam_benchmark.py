"""Measure seam positions, visit order and wall extrusion around openings."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import arch, square_faces
from orientation_benchmark import build
from reference_suite import reference
from seam_benchmark import starts
from threemf_benchmark import run
from wall_benchmark import filament, metrics


def inputs(frames):
    for height in (1.2, 2, 3, 4, 6):
        if frames:
            for width in (4, 6, 8, 10, 12, 16, 20):
                r = width / 2
                yield height, width, 0, square_faces(-r-2, r+2, (-r, r), height)
        else:
            faces = [[(x-40, y-34, z) for x, y, z in face] for face in arch(0, height=height)]
            for angle in (0, 15, 30, 45, 60, 90, 120, 150, 180, 210, 270, 330):
                yield height, 12, angle, faces


def measure(text, ref, split):
    layers = parse(text, False)
    matched = ordered = roof = 0
    worst = 0.
    for i, (a, b) in enumerate(zip(layers, ref, strict=True)):
        if abs(a.z-b.z) > .00001:
            raise ValueError(f'Layer height differs at {i+1}')
        def walls(layer):
            return (*metrics([layer], 'Outer wall'), filament([layer], 'Outer wall'))
        worst = max(worst, *(abs(x/y-1)*100 for x, y in zip(walls(a), walls(b), strict=True)))
        def seams(layer):
            return starts(layer, (0, 0), ['Outer wall'])
        left, right = seams(a), seams(b)
        expect = 2 if i < split else 1
        if len(left) != expect or len(right) != expect:
            raise ValueError(f'Unexpected wall count at {a.z}')
        close = 0
        for (_, bounds, p), (_, box, q) in zip(left, right, strict=True):
            if any(math.dist(s, t) > .002 for s, t in zip(bounds, box)):
                raise ValueError(f'Different extents {bounds} vs {box} at {a.z}')
            close += math.dist(p, q) <= .002
        if i < split:
            matched += close
            ordered += close == 2 and math.dist(a.segments[0][0], b.segments[0][0]) <= .002
        else:
            roof += close
    return dict(matched=matched, ordered=ordered, roof=roof, max_wall_pct=worst,
                passed=int(ordered == split and roof == len(ref)-split and worst <= .5))


def benchmark(args, folder):
    project, profile = folder/'part.3mf', folder/'profile.json'
    settings = json.loads(Path('examples/seams.json').read_text()) | dict(
        retraction_length=0, z_hop=0, travel_speed=60, travel_speed_z=10)
    profile.write_text(json.dumps(settings))
    for height, width, angle, faces in inputs(args.frames):
        build(project, faces, angle)
        for mode in ('classic', 'arachne'):
            timings = []
            ref = reference(args.orca, project, mode, folder, timings=timings,
                            overrides=settings | dict(orient=0, arrange=0))
            split = round(height/.2)
            if len(ref) != split + (0 if args.frames else 10):
                raise ValueError('Unexpected layer count')
            row = dict(height=height, opening=width, angle=angle, generator=mode,
                       split_layers=split, roof_layers=len(ref)-split, orca_ms=timings[0])
            runs = [('', args.inspect)]
            if args.baseline:
                runs.append(('before_', args.baseline))
            results = {}
            for _ in range(args.repeats):
                for key, exe in runs:
                    text, ms = run([exe, project, '--profile', profile, '--wall-generator', mode])
                    old, times = results.setdefault(key, (text, []))
                    if text != old:
                        raise ValueError('Unstable G-code')
                    times.append(ms)
                runs.reverse()
            if args.identical and results[''][0] != results['before_'][0]:
                raise ValueError(f'G-code changed for {height=} {width=} {angle=} {mode=}')
            for key, (text, times) in results.items():
                values = measure(text, ref, split)
                row.update({key+k: v for k, v in values.items()})
                row[key+'rust_ms'] = median(times)
            yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--frames', action='store_true')
    p.add_argument('--baseline', type=Path)
    p.add_argument('--identical', action='store_true', help='Require identical Rust G-code text against --baseline')
    p.add_argument('--csv', type=Path)
    p.add_argument('--repeats', type=int, default=1, help='Rust CLI runs per configuration')
    p.add_argument('--strict', action='store_true')
    args = p.parse_args()
    if args.identical and not args.baseline:
        p.error('--identical requires --baseline')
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
    n = sum(r['split_layers'] for r in rows)
    top = sum(r['roof_layers'] for r in rows)
    print(f"OrcaSlicer median CLI {median(r['orca_ms'] for r in rows):.3f} ms")
    for key in (['before_', ''] if args.baseline else ['']):
        def total(field):
            return sum(r[key+field] for r in rows)
        print(f"{key.rstrip('_') or 'current'} {total('passed')}/{len(rows)} cases, "
              f"{total('matched')}/{2*n} opening seams, {total('ordered')}/{n} ordered pairs, "
              f"{total('roof')}/{top} roof seams, "
              f"max wall error {max(r[key+'max_wall_pct'] for r in rows):.4f}%, "
              f"Rust median CLI {median(r[key+'rust_ms'] for r in rows):.3f} ms")
    if any(r['max_wall_pct'] > .5 or (args.strict and not r['passed']) for r in rows):
        raise SystemExit(1)
