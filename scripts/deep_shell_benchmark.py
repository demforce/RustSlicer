"""Compare deep top and bottom shells, overlaps and sparse boundaries to OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
from time import perf_counter

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import write
from reference_suite import reference
from solid_layer_benchmark import measure


def compare(args, directory, mode, layers, top, bottom, density):
    fixture = directory / 'stack.stl'
    write(fixture, 10, 18, height=layers * .2)
    settings = json.loads(Path('examples/vertical_shells.json').read_text())
    settings.update(top_shell_layers=top, bottom_shell_layers=bottom,
                    sparse_infill_density=f'{density}%', wall_generator=mode,
                    ensure_vertical_shell_thickness='none', use_relative_e_distances=0,
                    resolution=.001, brim_type='no_brim')
    profile = directory / 'stack.json'
    profile.write_text(json.dumps(settings))
    times, ref_times = [], []
    previous = None
    for _ in range(args.repeats):
        ref = reference(args.orca.resolve(), fixture, mode, directory, timings=ref_times,
                        overrides=settings)
        start = perf_counter()
        data = subprocess.check_output([args.inspect, fixture, '--profile', profile],
                                       text=True, stderr=subprocess.PIPE, timeout=60)
        times.append(1000 * (perf_counter() - start))
        if previous is not None and data != previous:
            raise ValueError('Different Rust exports for the same shell settings')
        previous = data
    rust = parse(data, False)
    if len(rust) != layers or len(ref) != layers or any(abs(x.z - y.z) > .0001 for x, y in zip(rust, ref)):
        raise ValueError('Layer planes differ')
    a, b = measure(rust), measure(ref)
    if not b:
        raise ValueError('No shell extrusion detected')
    error = 100 * sum(abs(a[k] - b[k]) for k in a.keys() | b.keys()) / b.total()
    return dict(generator=mode, layers=layers, top=top, bottom=bottom, density=density,
                roles_mismatched=len(a.keys() ^ b.keys()), fill_error_pct=round(error, 6),
                rust_feed_mm=round(a.total(), 5), orca_feed_mm=round(b.total(), 5),
                rust_ms=round(median(times), 3), orca_ms=round(median(ref_times), 3))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=1)
    args = parser.parse_args()
    if args.repeats <= 0:
        parser.error('Use at least one repeat')
    check_version(args.orca.resolve())
    cases = [(10, 0, 999, 0), (10, 999, 0, 0), (40, 10, 30, 100), (40, 21, 30, 15),
             (40, 0, 30, 0), (40, 30, 0, 0), (40, 3, 21, 20), (40, 21, 3, 20),
             (270, 0, 257, 0), (270, 257, 0, 0), (270, 0, 999, 0), (270, 999, 999, 20)]
    with tempfile.TemporaryDirectory() as tmp:
        rows = [compare(args, Path(tmp), mode, *case)
                for mode in ('arachne', 'classic') for case in cases]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('cases', len(rows), 'layers', sum(r['layers'] for r in rows),
          'role mismatches', sum(r['roles_mismatched'] for r in rows),
          'worst fill L1 %', max(r['fill_error_pct'] for r in rows))
    print('median CLI ms', median(r['rust_ms'] for r in rows), median(r['orca_ms'] for r in rows))
    if any(r['roles_mismatched'] or r['fill_error_pct'] > 1 for r in rows):
        raise SystemExit(1)
