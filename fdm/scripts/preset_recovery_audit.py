"""Check the catalog delta and simulate a centered cube for every newly accepted preset."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from preset_library_audit import KEYS
from preset_slice_audit import validate_gcode


def catalog(path):
    rows = {}
    with path.open(newline='') as stream:
        for row in csv.DictReader(stream):
            key = row['vendor'], row['kind'], row['name']
            if key in rows or row['accepted'] not in ('True', 'False'):
                raise ValueError(f'Invalid catalog entry {key}')
            rows[key] = None if row['accepted'] == 'True' else row['error']
    return rows


def simulate(args, key, error):
    vendor, kind, name = key
    if not vendor or Path(vendor).name != vendor:
        raise ValueError('Expected a local vendor name')
    flags = ['--preset-vendor', args.profiles / (vendor + '.json')]
    request = json.dumps({KEYS[kind]: name})
    report = json.loads(subprocess.check_output([args.check, *flags], input=request + '\n',
                                                text=True, timeout=60))
    if 'error' in report:
        raise ValueError(f'{key} failed vendor check: {report["error"]}')
    option = '--' + KEYS[kind].replace('_', '-')
    result = subprocess.run([args.inspect, 'fixtures/cube.stl', '--center-on-bed', *flags, option, name],
                            capture_output=True, text=True, timeout=60)
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr)
    success = result.returncode == 0
    data = result.stdout
    layers, moves = validate_gcode(data, key, result.stderr) if success else (0, 0)
    if success and any(w not in result.stderr for w in report['warnings']):
        raise ValueError(f'Missing CLI warning for {key}')
    return dict(vendor=vendor, kind=kind, name=name, previous_error=error,
                process=report['print_settings_id'], nozzle=report['nozzle'], height=report['height'],
                incompatible=report['incompatible'], warnings=json.dumps(report['warnings'], ensure_ascii=False),
                success=success, layers=layers, extrusion_moves=moves,
                sha256=sha256(data.encode()).hexdigest() if success else '',
                error='' if success else result.stderr.strip().splitlines()[-1])


def audit(args):
    before, after = catalog(args.previous), catalog(args.current)
    if before.keys() != after.keys():
        raise ValueError('Catalogs must have the same entries')
    lost = [key for key in before if before[key] is None and after[key] is not None]
    if lost:
        raise ValueError(f'Previously accepted presets rejected: {lost}')
    keys = sorted(key for key in after if after[key] is None and before[key] is not None)
    if not keys:
        raise ValueError('No new presets to simulate')
    rows = [simulate(args, key, before[key]) for key in keys]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('previously accepted retained', sum(v is None for v in before.values()))
    print('recovered', len(rows), 'sliced', sum(r['success'] for r in rows))
    print('with warnings', sum(r['warnings'] != '[]' for r in rows))
    print('incompatible', sum(r['incompatible'] for r in rows))
    print('failures', Counter(r['error'] for r in rows if not r['success']))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('previous', type=Path)
    parser.add_argument('current', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    audit(parser.parse_args())
