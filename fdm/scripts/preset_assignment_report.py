"""Combine clean single-tool exports with explicit replacements and recheck all selections."""
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import subprocess

from preset_slice_audit import validate_gcode


def load(path):
    with path.open(newline='') as stream:
        return list(csv.DictReader(stream))


def key(row, tool):
    return row['vendor'], row['kind'], row['name'], row['machine'], tool


def original(row):
    # The single-tool audit records assignments as key=value. A comma in
    # a material name does not end the name unless another selector follows.
    choice = dict(printer_settings_id=row['machine'])
    for item in re.split(r', (?=(?:print_settings_id|filament_settings_id)=)', row['choice']):
        name, value = item.split('=', 1)
        if name not in ('filament_map', 'print_settings_id', 'filament_settings_id') or name in choice:
            raise ValueError(item)
        choice[name] = [int(value)] if name == 'filament_map' else value
    return choice


def selections(args):
    groups = defaultdict(list)
    replacements = {}
    seen = set()
    for row in load(args.combinations):
        uid = key(row, int(row['tool']))
        if uid in replacements:
            raise ValueError(uid)
        replacements[uid] = row
    for row in load(args.alternatives):
        pick = original(row)
        tool = pick['filament_map'][0]
        uid = key(row, tool)
        if uid in seen:
            raise ValueError(uid)
        seen.add(uid)
        variant = replacements.pop(uid, None)
        if variant:
            pick = json.loads(variant['choice'])
            if pick['printer_settings_id'] != row['machine'] or pick['filament_map'] != [tool]:
                raise ValueError(pick)
        elif row['error'] or row['incompatible'] != 'False' or json.loads(row['warnings']):
            raise ValueError(('Unresolved selection', uid))
        if row['kind'] == 'process' and pick.get('print_settings_id') != row['name']:
            raise ValueError(('Changed process', uid))
        evidence = variant or row
        if not re.fullmatch('[a-f0-9]{64}', evidence['sha256']) or int(evidence['layers']) < 1:
            raise ValueError(('Missing export', uid))
        groups[row['vendor'], bool(variant)].append((evidence, pick, float(row['diameter'])))
    if replacements or not seen:
        raise ValueError('Unmatched or empty input')
    return groups


def reslice(inspect, flags, pick, result):
    """Refresh export evidence after a compiler change, preserving the exact selection."""
    tool = pick['filament_map'][0]
    command = [inspect, 'fixtures/cube.stl', '--center-on-bed', *flags, '--filament-map', str(tool)]
    for key in ('printer_settings_id', 'print_settings_id', 'filament_settings_id', 'support_interface_filament'):
        if key in pick:
            command.extend(['--' + key.replace('_', '-'), str(pick[key])])
    run = subprocess.run(command, capture_output=True, text=True, timeout=60)
    marker = f"; filament_map = {tool} / {result['tool']['count']} physical_extruder_id = {result['tool']['physical']}"
    if run.returncode or 'Avviso preset:' in run.stderr or marker not in run.stdout.splitlines():
        raise ValueError((pick, run.stderr[:1000]))
    layers, moves = validate_gcode(run.stdout, pick, run.stderr)
    return dict(layers=layers, extrusion_moves=moves, sha256=hashlib.sha256(run.stdout.encode()).hexdigest())


def reports(args):
    for (vendor, shared), cases in selections(args).items():
        if not vendor or Path(vendor).name != vendor:
            raise ValueError(vendor)
        flags = ['--shared-filaments'] if shared else []
        cmd = [args.check, *flags, '--preset-vendor', args.profiles / (vendor + '.json')]
        data = ''.join(json.dumps(pick) + '\n' for row, pick, diameter in cases)
        output = subprocess.check_output(cmd, input=data, text=True, timeout=120)
        for (row, pick, diameter), line in zip(cases, output.splitlines(), strict=True):
            result = json.loads(line)
            if (result.get('error') or result['incompatible'] or result['warnings'] or result['nozzle'] != diameter
                    or result['tool']['id'] != pick['filament_map'][0]
                    or result['tool']['physical'] != int(row['physical'])
                    or result['tool']['process_row'] != int(row['process_row'])):
                raise ValueError((pick, result))
            if args.reslice:
                row = row | reslice(args.reslice, cmd[1:], pick, result)
            yield dict(vendor=vendor, kind=row['kind'], name=row['name'], machine=row['machine'],
                       choice=json.dumps(pick, ensure_ascii=False, sort_keys=True), shared_enabled=shared,
                       diameter=diameter, physical=row['physical'], process_row=row['process_row'],
                       inactive=json.dumps(result['inactive']), layers=row['layers'],
                       extrusion_moves=row['extrusion_moves'], sha256=row['sha256'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('alternatives', type=Path)
    parser.add_argument('combinations', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--reslice', type=Path, metavar='INSPECT', help='regenerate layer counts, moves and hashes')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inactive', type=Path, required=True)
    args = parser.parse_args()
    rows = list(reports(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    catalog = {line.split('\t')[0] for line in Path('src/orca_options.tsv').read_text().splitlines()}
    counts = Counter(k for row in rows for k in set(json.loads(row['inactive'])))
    with args.inactive.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['key', 'in_print_config', 'assignments'])
        for name, count in sorted(counts.items(), key=lambda item: (-item[1], item[0])):
            writer.writerow([name, name in catalog, count])
    print('presets', len({(r['vendor'], r['kind'], r['name']) for r in rows}),
          'assignments', len(rows), 'layers', sum(int(r['layers']) for r in rows),
          'moves', sum(int(r['extrusion_moves']) for r in rows))
    print('inactive keys', len(counts), 'in PrintConfig', len(set(counts) & catalog))
