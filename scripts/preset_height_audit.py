"""Check explicit layer, build volume and material corrections in the 2.5.4 catalogs."""
import argparse
from collections import Counter
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess

from preset_library_audit import KEYS
from preset_slice_audit import validate_gcode


def cases(args):
    with args.pairs.open(newline='') as stream:
        for row in csv.DictReader(stream):
            vendor, machine = row['vendor'], row['machine']
            selection = dict(printer_settings_id=machine, print_settings_id=row['process'])
            if row['error'].startswith('Altezza strato superiore'):
                # In three of these presets the vendor's default filament
                # explicitly excludes the printer. Make the choice visible.
                if machine in ('Creality Ender-3 0.2 nozzle', 'Creality Ender-3 S1 Plus 0.2 nozzle'):
                    selection['filament_settings_id'] = 'Generic PLA @Creality'
                height = '0.16' if vendor == 'Creality' else '0.15'
                yield vendor, selection, 'layer-fit', dict(layer_height=height), row['error']
            elif row['error'].startswith('extruder_printable_height'):
                yield vendor, selection, 'bed-height', dict(extruder_printable_height='0'), row['error']

    with args.catalog.open(newline='') as stream:
        for row in csv.DictReader(stream):
            if row['accepted'] != 'False' or row['kind'] == 'process':
                continue
            selection = {KEYS[row['kind']]: row['name']}
            vendor, error = row['vendor'], row['error']
            if error.startswith('extruder_printable_height'):
                yield vendor, selection, 'bed-height', dict(extruder_printable_height='0'), error
            elif error.startswith('Ritiro XY e Z'):
                for mode, value in [('default', '100%'), ('xy', '99.78%')]:
                    yield vendor, selection, 'shrink-z-' + mode, dict(filament_shrinkage_compensation_z=value), error
            elif error.startswith('Valore non valido per textured_plate_temp_initial_layer'):
                selection['curr_bed_type'] = 'Textured PEI Plate'
                yield vendor, selection, 'bed-first', dict(textured_plate_temp_initial_layer='100'), error


def simulate(args, vendor, selection, choice, changes, error):
    if not vendor or Path(vendor).name != vendor:
        raise ValueError('Expected vendor name')
    cmd = [args.inspect, 'fixtures/cube.stl', '--center-on-bed',
           '--preset-vendor', args.profiles / (vendor + '.json')]

    def run(**options):
        extra = [f'--{key.replace("_", "-")}={v}' for key, v in (selection | options).items()]
        return subprocess.run(cmd + extra, capture_output=True, text=True, timeout=60)

    initial = run()
    if initial.returncode != 1 or initial.stdout or error not in initial.stderr:
        raise ValueError((selection, initial.stderr[-250:], error))
    fixed, manual = run(resolve_conflict=choice), run(**changes)
    if fixed.returncode or manual.returncode or fixed.stdout != manual.stdout:
        raise ValueError((selection, choice, fixed.stderr[-300:], manual.stderr[-300:]))
    if 'Avviso preset:' in fixed.stderr:
        raise ValueError((selection, fixed.stderr[:330]))
    layers, moves = validate_gcode(fixed.stdout, selection, fixed.stderr)
    return dict(vendor=vendor, selection=json.dumps(selection, sort_keys=True),
                choice=choice, manual=json.dumps(changes), layers=layers, moves=moves,
                sha256=sha256(fixed.stdout.encode()).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('catalog', type=Path)
    parser.add_argument('pairs', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    rows = [simulate(args, *case) for case in cases(args)]
    if not rows:
        raise ValueError('No profiles to check')
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('profiles', len({r['selection'] for r in rows}), 'manual matches', len(rows),
          'layers', sum(r['layers'] for r in rows))
    print(Counter(r['choice'] for r in rows))
