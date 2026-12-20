"""Audit vendor keep-outs on centered cubes and fixed-position 3MF models."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bed_benchmark import box, measure
from bridge_support_benchmark import check_version

# The first point on each bed is a free location. The others cover each
# connected forbidden component and the gap between the components.
BEDS = {
    'Anycubic Kobra 3': (255, [(125, 125), (6, 125), (249, 125), (125, 6), (125, 249)]),
    'Anycubic Kobra 3 Max': (426, [(200, 200), (6, 200), (420, 200), (100, 6)]),
    'Qidi Q1 Pro': (245, [(150, 150), (50, 239), (220, 239), (150, 239)]),
    'Qidi X-Plus 4': (305, [(150, 150), (15, 299), (298, 10), (150, 299)]),
    'Qidi X-Max 4': (390, [(150, 150), (9, 8), (7, 18), (20, 384), (380, 384), (150, 384)]),
}


def machines(opts):
    for model in BEDS:
        vendor = model.split()[0]
        manifest = opts.profiles / (vendor + '.json')
        for nozzle in ([4, 6, 8] if model.endswith('3 Max') else [2, 4, 6, 8]):
            machine = f'{model} 0.{nozzle} nozzle'
            cmd = [opts.inspect, 'fixtures/cube.stl', '--center-on-bed', '--preset-vendor', manifest,
                   '--printer-settings-id', machine]
            result = subprocess.run(cmd, text=True, capture_output=True, timeout=60)
            layers = result.stdout.count(';LAYER:')
            success = (not result.returncode and layers > 0 and result.stdout.startswith('; SIMULATION ONLY'))
            yield dict(machine=machine, layers=layers, success=success,
                       error='' if success else result.stderr.splitlines()[-1])


def cases(opts):
    for model, (span, placements) in BEDS.items():
        path = opts.profiles / model.split()[0] / 'machine' / (model + ' 0.4 nozzle.json')
        points = json.loads(path.read_bytes())['bed_exclude_area']
        height = 420 if span == 426 else span
        for position in placements:
            yield model, position, dict(printable_area=box(0, 0, span, height), bed_exclude_area=points)
    for active in (0, 1):
        for location in [(100, 100), (85, 100), (87, 87), (70, 100)]:
            yield f'wrapping-{active}', location, dict(wrapping_exclude_area=box(90, 90, 110, 110),
                                                      enable_wrapping_detection=active)


def save(path, data):
    with path.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=data[0])
        writer.writeheader()
        writer.writerows(data)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    check_version(args.orca.resolve())
    centered = list(machines(args))
    save(args.csv.with_suffix('.machines.csv'), centered)
    print(sum(r['success'] for r in centered), '/', len(centered), 'machines sliced', flush=True)
    rows = []
    for case, pos, settings in cases(args):
        for generator in ('classic', 'arachne'):
            with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
                row = measure(args.orca.resolve(), args.inspect.resolve(), Path(tmp).resolve(),
                              generator, case, pos, settings, 1)
            rows.append(row)
            if not row['passed']:
                print(case, generator, pos, row['rust'], row['orca'], flush=True)
    save(args.csv, rows)
    print(sum(r['passed'] for r in rows), '/', len(rows), 'matching cases')
