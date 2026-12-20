"""Reproduce the Orca 2.5.4 preset conflicts and compare explicit corrections with manual edits."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess

from preset_library_audit import KEYS
from preset_slice_audit import validate_gcode


def inherited_fans(directory, name):
    # Independently inspect the single-parent material files in this sample.
    rows = {}
    for path in (directory / 'filament').glob('*.json'):
        data = json.loads(path.read_bytes())
        rows[data['name']] = data
    values = {}
    while name:
        row = rows.pop(name)
        values = row | values
        name = row.get('inherits')
    edits = {}
    for key, default in [('fan_max_speed', 100), ('during_print_exhaust_fan_speed', 60),
                         ('complete_print_exhaust_fan_speed', 80)]:
        raw = values.get(key, 0)
        if isinstance(raw, list):
            raw, = raw
        if float(raw) > 100:
            edits[key] = str(default)
    if not edits:
        raise ValueError('Missing out-of-range fan value')
    return edits


def cases(directory, row):
    error = row['first_error']
    if 'retrazione firmware' in error:
        return {'firmware': dict(wipe='0', retract_before_wipe='100%'),
                'wipe': dict(use_firmware_retraction='0')}
    if 'G92 E0' in error:
        return {'relative': dict(use_relative_e_distances='1'),
                'absolute': dict(before_layer_change_gcode=';BEFORE_LAYER_CHANGE\n;[layer_z]\n')}
    if 'retraction_distances_when_cut' in error:
        return {'cut-default': dict(retraction_distances_when_cut='18')}
    edits = inherited_fans(directory, row['name'])
    return {'fan-defaults': edits, 'fan-cap': dict.fromkeys(edits, '100')}


def audit(args, row):
    vendor, name = row['vendor'], row['name']
    if not vendor or Path(vendor).name != vendor:
        raise ValueError('Expected vendor name')
    cmd = [args.inspect, 'fixtures/cube.stl', '--center-on-bed', '--preset-vendor',
           args.profiles / (vendor + '.json'), '--' + KEYS[row['kind']].replace('_', '-'), name]

    def run(*extra):
        return subprocess.run(cmd + list(extra), text=True, capture_output=True, timeout=60)

    initial = run()
    if initial.returncode != 1 or initial.stdout or row['first_error'] not in initial.stderr:
        raise ValueError((name, initial.returncode, initial.stderr[-250:]))
    for choice, edits in cases(args.profiles / vendor, row).items():
        fixed = run('--resolve-conflict', choice)
        manual = run(*(f'--{key.replace("_", "-")}={v}' for key, v in edits.items()))
        if fixed.returncode or manual.returncode or fixed.stdout != manual.stdout:
            raise ValueError((name, choice, edits, fixed.stderr[-300:], manual.stderr[-300:]))
        data = fixed.stdout
        layers, moves = validate_gcode(data, (name, choice), fixed.stderr)
        commands = [s.partition(';')[0].strip() for s in data.splitlines()]
        g10, g11, wipes = commands.count('G10'), commands.count('G11'), data.count(';WIPE_START')
        resets = len(re.findall(r'^;BEFORE_LAYER_CHANGE\n;[^\n]*\nG92 E0$', data, re.M))
        if choice == 'firmware' and (not g10 or not g11 or wipes):
            raise ValueError((name, choice, g10, g11, wipes))
        if choice == 'wipe' and (g10 or g11 or not wipes):
            raise ValueError((name, choice, g10, g11, wipes))
        if choice == 'relative' and ('M83' not in commands or resets != layers):
            raise ValueError((name, choice, resets, layers))
        if choice == 'absolute' and ('M82' not in commands or resets):
            raise ValueError((name, choice, resets))
        yield dict(vendor=vendor, kind=row['kind'], name=name, choice=choice,
                   manual=json.dumps(edits, sort_keys=True), layers=layers, moves=moves,
                   g10=g10, g11=g11, wipes=wipes, layer_resets=resets,
                   sha256=sha256(data.encode()).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('rejected', type=Path, help='CSV from preset_backlog.py')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    with args.rejected.open(newline='') as stream:
        sample = [r for r in csv.DictReader(stream) if r['priority'] in ('2', '3')]
    if not sample:
        raise ValueError('No matching profiles')
    results = [result for row in sample for result in audit(args, row)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=results[0])
        writer.writeheader()
        writer.writerows(results)
    print('rejected without edits', len(sample), 'identical to manual', len(results))
    print(Counter(r['choice'] for r in results))
