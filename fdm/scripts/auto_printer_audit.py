"""Verify automatic printer selection against explicit selections on the same local catalog."""
import argparse
from collections import Counter, defaultdict
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

from fixtures import write
from preset_slice_audit import validate_gcode


def check(args, manifest, profiles, suggest=False):
    cmd = [args.check]
    if suggest:
        cmd.extend(['--suggest', 'machine'])
    cmd.extend(['--preset-vendor', manifest])
    requests = ''.join(json.dumps({'print_settings_id': name}) + '\n' for name in profiles)
    replies = subprocess.check_output(cmd, input=requests, text=True, timeout=120)
    return dict(zip(profiles, map(json.loads, replies.splitlines()), strict=True))


def simulate(args, fixture, manifest, process, machine, variant):
    cmd = [args.inspect, fixture, '--center-on-bed', '--preset-vendor', manifest]
    if process:
        cmd.extend(['--print-settings-id', process])
    cmd.extend(['--printer-settings-id', machine])
    if variant:
        cmd.extend(['--filament-settings-id', variant])
    explicit = subprocess.run(cmd, capture_output=True, timeout=60, check=True)
    data = explicit.stdout
    if process:
        auto = subprocess.run([args.inspect, fixture, '--center-on-bed', '--preset-vendor',
                               manifest, '--print-settings-id', process, '--auto-printer'],
                              capture_output=True, timeout=60, check=True)
        if auto.stdout != data or f'Stampante selezionata: {machine}' not in auto.stderr.decode().splitlines():
            raise ValueError(f'Unexpected choice for {process} on {machine}')
    layers, moves = validate_gcode(data.decode(), (machine, process), explicit.stderr.decode())
    return dict(fixture=fixture.name, layers=layers, moves=moves, sha256=sha256(data).hexdigest())


def audit(args, folder):
    groups = defaultdict(list)
    with args.catalog.open(newline='') as stream:
        for r in csv.DictReader(stream):
            if r['kind'] == 'process' and (r['accepted'] == 'False' or int(r['warnings'])):
                groups[r['vendor']].append(r['name'])
    wide = folder / 'wide.stl'
    write(wide, 0, 64, height=16)
    for vendor, processes in groups.items():
        if not vendor or Path(vendor).name != vendor:
            raise ValueError('Expected a local vendor name')
        manifest = args.profiles / (vendor + '.json')
        checks = check(args, manifest, processes)
        cases = {p: 'rejected' if 'error' in r else 'needs_printer' for p, r in checks.items()
                 if 'error' in r or any(w.startswith('Altezza strato superiore') for w in r['warnings'])}
        if not cases:
            continue
        suggestions = check(args, manifest, cases, True)
        for process, status in cases.items():
            row = dict(vendor=vendor, process=process, status=status)
            choices = [r for r in suggestions[process]['matches'] if not r['warnings']]
            if not choices:
                yield dict(**row, machine='', variant='', options=0, fixture='', layers=0, moves=0, sha256='')
                continue
            pick = choices[0]
            fixture = wide if pick['nozzle'] >= 4 else Path('fixtures/cube.stl')
            result = simulate(args, fixture, manifest, process, pick['name'], pick['filament'])
            yield dict(**row, machine=pick['name'], variant=pick['filament'], options=len(choices), **result)
    with args.recovery.open(newline='') as stream:
        for r in csv.DictReader(stream):
            if r['kind'] == 'machine' and r['success'] == 'False':
                vendor = r['vendor']
                if not vendor or Path(vendor).name != vendor:
                    raise ValueError('Expected a local vendor name')
                result = simulate(args, wide, args.profiles / (vendor + '.json'), '', r['name'], '')
                yield dict(vendor=vendor, process=r['process'], status='larger_sample', machine=r['name'],
                           variant='', options=0, **result)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('catalog', type=Path)
    parser.add_argument('recovery', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        rows = list(audit(args, Path(tmp)))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(Counter((r['status'], bool(r['layers'])) for r in rows))
    print('automatic', sum(r['options'] > 0 for r in rows), 'with variant', sum(bool(r['variant']) for r in rows))
