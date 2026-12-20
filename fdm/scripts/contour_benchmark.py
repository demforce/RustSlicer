"""Measure nonplanar Z, 3D length and filament against the OrcaSlicer 2.5.4 CLI."""
import argparse
from collections import defaultdict
import csv
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from fixtures import inclined_roof, save, square_faces
from reference_suite import reference
from threemf_benchmark import run


def deposition(text, orca):
    point, e, relative = (0., 0., 0.), 0., False
    layer, role = -1, None
    paths = defaultdict(list)
    for line in text.splitlines():
        if line.startswith(';LAYER_CHANGE' if orca else ';LAYER:'):
            layer += 1
        if line.startswith(';TYPE:'):
            role = line[6:].strip()
        words = line.partition(';')[0].split()
        if not words:
            continue
        cmd = words[0]
        if cmd in ('M82', 'M83'):
            relative = cmd == 'M83'
        if cmd in ('G91', 'G2', 'G3'):
            raise ValueError(f'Expected absolute linear XYZ, got {line}')
        if cmd not in ('G0', 'G1', 'G92'):
            continue
        v = {w[0]: float(w[1:]) for w in words[1:] if w[0] in 'XYZE'}
        if cmd == 'G92':
            e = v.get('E', e)
            continue
        amount = v.get('E', 0.) if relative else v.get('E', e)-e
        e += amount
        start = point
        point = tuple(v.get(axis, last) for axis, last in zip('XYZ', start))
        # A discontinuous surface normal can produce a vertical deposition
        # at a corner in the reference. Exclude only stationary primes and
        # retracts, keeping the distance and E of these vertical segments.
        if layer < 0 or role in (None, 'Custom') or 'E' not in v or point == start:
            continue
        if amount < 0 or not all(map(math.isfinite, (*point, amount))):
            raise ValueError(line)
        paths[layer, role].append((start, point, amount))
    if not paths:
        raise ValueError('Missing deposition paths')
    return paths


def cases(extra):
    if extra:
        for rise in (.4, .8, 1.6, 3., 6., 12.):
            for angle in (0, 90):
                yield f'point-{rise}-{angle}', inclined_roof(rise), dict(solid_infill_direction=angle)
        for option in (0, 1):
            yield f'alternate-{option}', inclined_roof(), dict(zaa_dont_alternate_fill_direction=option)
            yield f'iron-{option}', inclined_roof(), dict(ironing_type='top', ironing_spacing=.15,
                                                         zaa_dont_alternate_fill_direction=option)
            yield f'two-walls-{option}', inclined_roof(), dict(wall_loops=2, only_one_wall_top=option)
        return
    for rise in (.4, .8, 1.2):
        for plane in (.025, .05, .1):
            yield f'ramp-{rise}-{plane}', inclined_roof(rise), dict(zaa_min_z=plane)
    for rise in (3., 4., 6.):
        for angle in (0, 35, 60):
            yield f'edge-{rise}-{angle}', inclined_roof(rise, run=4, ledge=4), dict(
                top_shell_layers=0, zaa_minimize_perimeter_height=angle)
    for height in (1.94, 2., 2.04):
        yield f'flat-{height}', square_faces(10, 18, height=height), {}


def compare(paths, ref):
    keys = paths.keys() | ref.keys()
    exact, ends, count = 0, 0, 0
    worst_z, length, length_err, material, material_err = 0., 0., 0., 0., 0.
    for key in sorted(keys):
        left, right = paths.get(key, []), ref.get(key, [])
        def stats(moves):
            return sum(math.dist(a, b) for a, b, _ in moves), sum(e for _, _, e in moves)
        dist, used = stats(left)
        d, e = stats(right)
        length += d
        length_err += abs(dist-d)
        material += e
        material_err += abs(used-e)
        count += max(len(left), len(right))
        if not left or not right:
            continue
        def bounds(moves):
            z = [p[2] for a, b, _ in moves for p in (a, b)]
            return min(z), max(z)
        dz = max(abs(a-b) for a, b in zip(bounds(left), bounds(right)))
        worst_z = max(worst_z, dz)
        exact += dz <= .001
        # Diagnostic only. Different path orders or extra cuts count as
        # mismatches even if both follow the same height field.
        ends += sum(max(abs(a[2]-u[2]), abs(b[2]-v[2])) <= .001
                    for (a, b, _), (u, v, _) in zip(left, right))
    le, me = 100*length_err/length, 100*material_err/material
    passed = int(exact == len(keys) and le <= 1 and me <= 1)
    return dict(passed=passed, z_match=exact, groups=len(keys), max_z_mm=worst_z if paths.keys() & ref.keys() else None, length_pct=le,
                filament_pct=me, ordered_z=ends, paired_moves=count, missing=len(paths.keys() ^ ref.keys()))


def series(args, folder):
    fixture, profile = folder/'part.stl', folder/'contour.json'
    base = json.loads(Path('examples/contour.json').read_text())
    for name, faces, changes in cases(args.extra):
        save(fixture, faces)
        opts = base | changes
        for mode in ('arachne', 'classic'):
            profile.write_text(json.dumps(opts | dict(wall_generator=mode)))
            times = []
            for _ in range(args.repeats):
                raw = reference(args.orca, fixture, mode, folder, timings=times, overrides=opts, raw=True)
            ref = deposition(raw, True)
            row = dict(case=name, generator=mode, orca_ms=median(times))
            for key, exe in [('', args.inspect), ('before_', args.baseline)]:
                if not exe:
                    continue
                times, previous = [], None
                row[key+'error'] = ''
                for _ in range(args.repeats):
                    try:
                        raw, elapsed = run([exe, fixture, '--profile', profile])
                    except subprocess.CalledProcessError as exc:
                        if exc.returncode != 1 or previous is not None:
                            raise
                        row[key+'error'] = exc.stderr.strip() or str(exc)
                        print(f"{mode} {name} {exe}: {row[key+'error']}", flush=True)
                        break
                    if previous is not None and previous != raw:
                        raise ValueError(f'Unstable Rust export for {name}')
                    times.append(elapsed)
                    previous = raw
                stats = compare(deposition(previous, False) if previous else {}, ref)
                row.update({key+k: v for k, v in stats.items()})
                row[key+'rust_ms'] = median(times) if times else None
            dz = "n/a" if row["max_z_mm"] is None else format(row["max_z_mm"], ".5f")
            print(f"{mode} {name} {row['z_match']}/{row['groups']} dz={dz} "
                  f"L={row['length_pct']:.3f}% E={row['filament_pct']:.3f}% "
                  f"Z={row['ordered_z']}/{row['paired_moves']} pass={row['passed']}", flush=True)
            yield row


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--baseline', type=Path)
    p.add_argument('--extra', action='store_true')
    p.add_argument('--csv', type=Path)
    p.add_argument('--strict', action='store_true')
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
        print(f"{key.rstrip('_') or 'current'} {sum(r[key+'passed'] for r in rows)}/{len(rows)} "
              f"Z={sum(r[key+'z_match'] for r in rows)}/{sum(r[key+'groups'] for r in rows)}")
        for stat in ['filament_pct', 'max_z_mm', 'length_pct', 'rust_ms', 'orca_ms']:
            data = [r[key+stat if stat != 'orca_ms' else stat] for r in rows]
            data = [v for v in data if v is not None]
            if data:
                print(f'  {stat}: median {median(data):.5f} max {max(data):.5f} n={len(data)}')
    if args.strict and not all(r['passed'] for r in rows):
        raise SystemExit(1)
