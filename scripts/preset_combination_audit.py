"""Recheck every warning and error from the single-tool audit with joint preset search."""
import argparse
from collections import Counter, defaultdict
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from time import perf_counter

from preset_slice_audit import validate_gcode


def request(row):
    tool = int(row['choice'].split(',')[0].removeprefix('filament_map='))
    pick = dict(printer_settings_id=row['machine'], filament_map=[tool])
    if row['kind'] == 'process':
        pick['print_settings_id'] = row['name']
    return pick


def run_vendor(args, vendor, cases):
    if not vendor or Path(vendor).name != vendor:
        raise ValueError('Expected local vendor')
    common = ['--shared-filaments', '--preset-vendor', args.profiles / (vendor + '.json')]

    def check(picks, *flags):
        data = ''.join(json.dumps(p) + '\n' for p in picks)
        start = perf_counter()
        result = subprocess.run([args.bin / 'preset_check', *flags, *common],
                                input=data, capture_output=True, check=True, text=True, timeout=300)
        if flags:
            print(vendor, 'queries', len(picks), 'ms', round((perf_counter() - start) * 1000, 1), flush=True)
        return list(map(json.loads, result.stdout.splitlines()))

    requests = [request(r) for r in cases]
    results = check(requests, '--suggest', 'combination')
    tests = []
    for row, pick, result in zip(cases, requests, results, strict=True):
        if 'error' in result:
            raise ValueError((pick, result))
        matches = result['matches']
        if matches:
            first = matches[0]
            if (first['warnings'] or not first['filament']
                    or first['name'] != pick.get('print_settings_id', first['name'])):
                raise ValueError((pick, result))
            pick.update(print_settings_id=first['name'], filament_settings_id=first['filament'])
        elif len(json.loads(row['warnings'])) == 1 and json.loads(row['warnings'])[0].startswith('support_interface_filament:'):
            # Retain exactly the previously tested material, if any. This
            # explicit edit is only used when the joint search found no pair.
            key = ', filament_settings_id='
            if key in row['choice']:
                pick['filament_settings_id'] = row['choice'].split(key, 1)[1]
            pick['support_interface_filament'] = 0
        else:
            raise ValueError(('No pair', pick))
        tests.append(pick)

    for row, pick, result, report in zip(cases, tests, results, check(tests), strict=True):
        tool = pick['filament_map'][0]
        if (report.get('error') or report['incompatible'] or report['warnings']
                or report['nozzle'] != float(row['diameter']) or report['tool']['id'] != tool
                or report['print_settings_id'] != pick.get('print_settings_id', report['print_settings_id'])):
            raise ValueError((pick, report))
        cmd = [args.bin / 'inspect', 'fixtures/cube.stl', '--center-on-bed', *common, '--filament-map', str(tool)]
        for key in ('printer_settings_id', 'print_settings_id', 'filament_settings_id'):
            if key in pick:
                cmd.extend(['--' + key.replace('_', '-'), pick[key]])

        def simulate(*flags):
            data = subprocess.run([*cmd, *flags], capture_output=True, text=True, timeout=60, check=True)
            if 'Avviso preset:' in data.stderr or f'; filament_map = {tool} / ' not in data.stdout:
                raise ValueError((pick, data.stderr[:400]))
            return data

        corrected = 'support_interface_filament' in pick
        if corrected:
            export = simulate('--resolve-conflict', 'support-current')
            if export.stdout != simulate('--support-interface-filament', '0').stdout:
                raise ValueError(('Different manual correction', pick))
        else:
            export = simulate()
        code = export.stdout
        layers, moves = validate_gcode(code, pick, export.stderr)
        yield dict(vendor=vendor, kind=row['kind'], name=row['name'], machine=row['machine'],
                   choice=json.dumps(pick, ensure_ascii=False, sort_keys=True),
                   tool=tool, physical=report['tool']['physical'], process_row=report['tool']['process_row'],
                   process=report['print_settings_id'], material=pick.get('filament_settings_id', ''),
                   correction='support-current' if corrected else '', matches=len(result['matches']),
                   previous_error=row['error'], previous_warnings=row['warnings'], inactive=len(report['inactive']),
                   layers=layers, extrusion_moves=moves, sha256=sha256(code.encode()).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('alternatives', type=Path, help='preset_single_tool_audit.py --try-filaments CSV')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--bin', type=Path, default=Path('target/release/examples'))
    args = parser.parse_args()
    vendors = defaultdict(list)
    with args.alternatives.open(newline='') as stream:
        for row in csv.DictReader(stream):
            if row['error'] or json.loads(row['warnings']):
                vendors[row['vendor']].append(row)
    if not vendors:
        raise ValueError('No remaining assignments')
    rows = [r for v, cases in vendors.items() for r in run_vendor(args, v, cases)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('assignments', len(rows), 'layers', sum(r['layers'] for r in rows),
          'moves', sum(r['extrusion_moves'] for r in rows))
    print('outcomes', Counter(r['correction'] or 'pair' for r in rows))
    print('distinct presets', Counter(k for v, k, n in {(r['vendor'], r['kind'], r['name']) for r in rows}))
