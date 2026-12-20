"""Verify the missing process references in the 2.5.4 sample, including explicit alternatives."""
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from preset_slice_audit import validate_gcode


def check(args, row):
    name, vendor = row['name'], row['vendor']
    if vendor not in {'Creality', 'Cubicon', 'Volumic', 'Z-Bolt'}:
        raise ValueError(f'Additional reference needs review: {name}')
    root = args.profiles / vendor
    machine, = [d for f in (root / 'machine').glob('*.json')
                if (d := json.loads(f.read_bytes())).get('name') == name]
    count = len(machine['nozzle_diameter'])
    cmd = [args.inspect, 'fixtures/cube.stl', '--center-on-bed', '--preset-vendor',
           args.profiles / (vendor + '.json'), '--printer-settings-id', name]

    def run(*extra):
        return subprocess.run(cmd + list(extra), text=True, capture_output=True, timeout=60)

    initial = run()
    if row['accepted'] == 'False' and (initial.returncode != 1 or row['error'] not in initial.stderr):
        raise ValueError((name, initial.stderr[-250:]))
    result = dict(vendor=vendor, name=name, nozzles=count, process='', filament='',
                  correction='', layers=0, moves=0, sha256='')
    if count > 1:
        return result
    if vendor == 'Cubicon':
        process = 'cubicon default @' + name
        material = machine['default_filament_profile'][0]
        edits = ['--print-settings-id', process]
        explicit = run(*edits, '--during-print-exhaust-fan-speed', '60', '--complete-print-exhaust-fan-speed', '80')
        test = run(*edits, '--resolve-conflict', 'fan-defaults')
        result['correction'] = 'fan-defaults'
    elif vendor == 'Creality':
        process = '0.20mm Standard @Creality Ender3V2Neo'
        material = 'Generic PLA @Creality'
        explicit = run('--print-settings-id', process, '--filament-settings-id', material)
        test = run('--print-settings-id', process, '--filament-settings-id', material)
        result['correction'] = 'explicit'
    else:
        process = row['process']
        material = 'Volumic UNIVERSAL Ultra (Performance)'
        explicit = run('--print-settings-id', process, '--filament-settings-id', material)
        test = initial
        if not all(s in test.stderr for s in ('Verifica il filamento alternativo', 'OFpumhCM', 'OFkGp50Y')):
            raise ValueError(f'Missing changed ID notice: {name}')
        result['correction'] = 'implicit'
    if (explicit.returncode or test.returncode or 'Avviso preset:' in explicit.stderr
            or explicit.stdout != test.stdout or f'Profilo filament_settings_id = {material}\n' not in test.stderr):
        raise ValueError((name, explicit.stderr[:350], test.stderr[:350]))
    layers, moves = validate_gcode(test.stdout, name, test.stderr)
    result.update(process=process, filament=material, layers=layers, moves=moves,
                  sha256=sha256(test.stdout.encode()).hexdigest())
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('rejected', type=Path)
    parser.add_argument('recovery', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    with args.rejected.open(newline='') as stream:
        sample = [dict(r, accepted='False', error=r['first_error']) for r in csv.DictReader(stream)
                  if r['priority'] == '1']
    with args.recovery.open(newline='') as stream:
        sample.extend(dict(r, accepted='True') for r in csv.DictReader(stream)
                      if r['previous_error'].startswith('Preset process mancante'))
    rows = [check(args, row) for row in sample]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('references', len(rows), 'sliced', sum(bool(r['sha256']) for r in rows),
          'multiple nozzles', sum(r['nozzles'] > 1 for r in rows))
