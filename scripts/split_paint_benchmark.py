"""Measure seam starts for identical subdivided facets in Rust and OrcaSlicer 2.5.4."""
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
from paint_benchmark import annotation
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from wall_benchmark import filament, metrics, seam


def split_codes(text, count):
    # Postfix codes are self-delimiting when read from the right.
    codes = {}
    i = len(text)
    for face in reversed(range(count)):
        end, left = i, 1
        while left > 0:
            i -= 1
            if i < 0 or text[i] not in '012345689A':
                raise ValueError('Malformed tree')
            n = int(text[i], 16) & 3
            left += n if n else -1
        if text[i:end] != '0':
            codes[face] = text[i:end]
    if i != 0:
        raise ValueError('Extra face')
    return codes


def stroke(a, b, radius, low=0, high=2, color='enforce'):
    return f'--{color}={a},{low},{b},{high},{radius},1,2'


def cases(group):
    if group == 'encoding':
        for code in '15926A3':
            n = int(code, 16) & 3
            for child in range(n+1):
                yield f'{code}-{child}', {0: '0'*child+'4'+'0'*(n-child)+code}, []
        for i, code in enumerate(['4400341', '04824800603', '440483003']):
            yield f'nested-{i}', {1: code}, []
    elif group == 'patches':
        for r in (.2, .3, .5, .7, .8):
            yield f'disk-{r}', {}, [stroke(0, 0, r, 1, 1)]
        for x in (-1.6, -.35, 1.15):
            yield f'offset-{x}', {}, [stroke(x, x, .45, 1, 1)]
        yield 'short', {}, [stroke(-2, 1, .32, .6, 1.4)]
        yield 'cross', {}, [stroke(-2, 2, .35), stroke(2, -2, .35)]
        for color in ('block', 'erase'):
            yield color, {}, [stroke(0, 0, 1.8), stroke(.8, .8, 1., color=color)]
    else:
        for i, (a, b, r) in enumerate([(0, 0, .5), (-1, 1, .5), (1, -1, .5), (-2, -1, .3),
                                       (0, 2, .4), (.5, .5, .15), (1.25, 1.25, .75),
                                       (-1.5, 1.5, .35), (-.8, .4, .42), (1., 2., .35)]):
            yield f'stroke-{i}', {}, [stroke(a, b, r)]


def measure(args, folder):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, labels = (folder/name for name in ('block.stl', 'paint.3mf', 'paint.json'))
    faces = square_faces(-4, 4)
    save(model, faces)
    for name, codes, flags in cases(args.group):
        if flags:
            result = subprocess.run([args.paint, model, *flags], check=True, text=True, capture_output=True)
            codes = split_codes(json.loads(result.stdout)['paint_seam'], len(faces))
            if not any(len(code) > 1 for code in codes.values()):
                raise ValueError(f'No mixed triangle in {name}')
            labels.write_text(result.stdout)
        else:
            labels.write_text(annotation(faces, codes))
            if split_codes(json.loads(labels.read_text())['paint_seam'], len(faces)) != codes:
                raise ValueError(name)
        for angle in ((30, -40, -127.5) if args.rotated else (0,)):
            effective = project(fixture, faces, [], angle, paint=codes)
            for mode in ('classic', 'arachne'):
                cmd = [args.inspect, model, '--seam-paint', labels, '--profile', 'examples/seams.json',
                       '--position-x=100', '--position-y=100', f'--instance-rotation={effective}',
                       f'--wall-generator={mode}', f'--seam-position={args.position}']
                times, other = [], []
                prev = None
                for _ in range(args.repeats):
                    ref = reference(args.orca.resolve(), fixture, mode, folder,
                                    overrides=base | dict(seam_position=args.position), timings=other)
                    t = time.perf_counter()
                    rust = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
                    times.append((time.perf_counter()-t)*1000)
                    if prev is not None and rust != prev:
                        raise ValueError(f'Unstable output on {name}')
                    prev = rust
                layers = parse(prev, False)
                errors, _ = compare(layers, ref, False)
                if len(errors) != 10:
                    raise ValueError('Expected ten starts')

                def wall(layer):
                    return *metrics([layer], 'Outer wall'), filament([layer], 'Outer wall')
                delta = max(abs(x/y-1)*100 for l, r in zip(layers, ref, strict=True)
                            for x, y in zip(wall(l), wall(r)))
                matched = sum(e <= .002 for e in errors)
                active = []
                c, s = math.cos(math.radians(effective)), math.sin(math.radians(effective))
                for data in (layers, ref):
                    active.append(''.join('1' if abs(-s*x+c*y+3.8) <= .001 and abs(c*x+s*y) < 3.79
                                          else '0' for x, y in map(seam, data)))
                yield dict(case=name, generator=mode, angle=angle, position=args.position, matched=matched,
                           max_mm=max(errors), max_wall_pct=delta, rust_active=active[0], orca_active=active[1],
                           paint_digits=sum(map(len, codes.values())), rust_ms=median(times), orca_ms=median(other),
                           passed=int(matched == 10 and delta <= .5))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--paint', type=Path, default=Path('target/release/examples/paint'))
    parser.add_argument('--group', choices=['strokes', 'patches', 'encoding'], default='strokes')
    parser.add_argument('--position', choices=['aligned', 'aligned_back', 'back', 'nearest'], default='aligned')
    parser.add_argument('--rotated', action='store_true')
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--repeats', type=int, default=1)
    parser.add_argument('--strict', action='store_true')
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('At least one run required')
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        rows = list(measure(args, Path(tmp).resolve()))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0].keys())
            out.writeheader()
            out.writerows(rows)
    failed = [r for r in rows if not r['passed']]
    for r in failed:
        print(r['case'], r['generator'], r['angle'], r['matched'], round(r['max_mm'], 5),
              r['rust_active'], r['orca_active'])
    print(f'{len(rows)-len(failed)}/{len(rows)} split paint cases')
    print('matched', sum(r['matched'] for r in rows), '/', 10*len(rows))
    print('max wall %', max(r['max_wall_pct'] for r in rows))
    for key in ('rust_ms', 'orca_ms'):
        print(key, median(r[key] for r in rows))
    if args.strict and failed:
        raise SystemExit(1)
