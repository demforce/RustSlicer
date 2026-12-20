"""Check and slice every single-filament assignment from preset_tool_audit.py."""
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import subprocess

from preset_slice_audit import validate_gcode


def dependencies(row):
    if row['kind'] == 'process':
        return dict(print_settings_id=row['name'])
    if row['vendor'] == 'Volumic' and row['process_default'] == 'Performance 150 - 0.15mm':
        # The named default is missing. Test the actual 0.15 mm presets from
        # this library, recording both explicit choices in the evidence.
        mode = '' if ' MODE ' in row['machine'] else 'DUAL '
        return dict(print_settings_id=f'Full performance {mode}- 0.15mm',
                    filament_settings_id='Volumic UNIVERSAL Ultra (Performance)')
    return {}


def measure(args, vendor, cases):
    if not vendor or Path(vendor).name != vendor:
        raise ValueError('Expected a local vendor name')
    manifest = args.profiles / (vendor + '.json')
    options = ['--preset-vendor', manifest]
    def check(requests, *flags):
        if not requests:
            return []
        output = subprocess.run([args.bin / 'preset_check', *flags, *options],
                                input=''.join(json.dumps(r) + '\n' for r in requests),
                                text=True, capture_output=True, timeout=300, check=True)
        return [json.loads(line) for line in output.stdout.splitlines()]

    requests = [dict(printer_settings_id=row['machine'], filament_map=[tool], **dependencies(row))
                for row, tool, diameter in cases]
    reports = check(requests)
    if args.try_filaments:
        # Keep the printer, process and tool fixed. Choices made here are
        # only for this audit. Never edit a user's stored material.
        pending = [i for i, report in enumerate(reports) if report.get('incompatible')]
        choices = check([requests[i] for i in pending], '--suggest', 'filament')
        retry = []
        for i, result in zip(pending, choices, strict=True):
            matches = result['matches']
            if matches:
                best = min(matches, key=lambda r: (bool(r['warnings']), 'PLA' not in r['name'], r['name']))
                requests[i]['filament_settings_id'] = best['name']
                retry.append(i)
        updated = check([requests[i] for i in retry])
        for i, report in zip(retry, updated, strict=True):
            if report.get('error') or report['incompatible']:
                raise ValueError((requests[i], report))
            reports[i] = report
    for (row, tool, diameter), report, request in zip(cases, reports, requests, strict=True):
        edits = {k: v for k, v in request.items() if k not in ('printer_settings_id', 'filament_map')}
        error = report.get('error', '')
        actual = report.get('tool') or {}
        layers = moves = 0
        digest = ''
        if not error:
            if (actual.get('id') != tool or actual.get('count') != int(row['nozzles'])
                    or report['nozzle'] != diameter):
                raise ValueError((row['machine'], tool, diameter, report))
            if not args.check_only:
                cmd = [args.bin / 'inspect', 'fixtures/cube.stl', '--center-on-bed', *options,
                       '--printer-settings-id', row['machine'], '--filament-map', str(tool)]
                for key, value in edits.items():
                    cmd.extend(['--' + key.replace('_', '-'), value])
                result = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
                if result.returncode:
                    error = result.stderr.strip().splitlines()[-1]
                else:
                    marker = f"; filament_map = {tool} / {actual['count']} physical_extruder_id = {actual['physical']}"
                    if marker not in result.stdout.splitlines():
                        raise ValueError((row['machine'], marker))
                    layers, moves = validate_gcode(result.stdout, (row['machine'], tool), result.stderr)
                    digest = hashlib.sha256(result.stdout.encode()).hexdigest()
        yield dict(vendor=vendor, kind=row['kind'], name=row['name'], machine=row['machine'],
                   choice=', '.join([f'filament_map={tool}'] + [f'{k}={v}' for k, v in edits.items()]),
                   diameter=diameter, physical=actual.get('physical'),
                   printer_row=actual.get('printer_row'), process_row=actual.get('process_row'),
                   warnings=json.dumps(report.get('warnings', []), ensure_ascii=False),
                   incompatible=report.get('incompatible'), layers=layers, extrusion_moves=moves,
                   sha256=digest, error=error)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('tools', type=Path)
    parser.add_argument('--bin', type=Path, default=Path('target/release/examples'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--check-only', action='store_true')
    parser.add_argument('--try-filaments', action='store_true',
                        help='For incompatible selections, simulate a named suggested material if available')
    args = parser.parse_args()
    vendors = defaultdict(list)
    with args.tools.open(newline='') as stream:
        for row in csv.DictReader(stream):
            diameters = json.loads(row['diameters_mm'])
            if len(diameters) != int(row['nozzles']):
                raise ValueError(row)
            for i, diameter in enumerate(diameters, 1):
                vendors[row['vendor']].append((row, i, diameter))
    if not vendors:
        raise ValueError('No profiles to check')
    results = [r for v, cases in vendors.items() for r in measure(args, v, cases)]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=results[0])
        writer.writeheader()
        writer.writerows(results)
    success = [r for r in results if not r['error']]
    print('assignments', len(results), 'accepted', len(success), 'sliced', sum(bool(r['sha256']) for r in results))
    print('distinct presets', Counter(k for v, k, n in {(r['vendor'], r['kind'], r['name']) for r in success}))
    print('errors', Counter(r['error'] for r in results if r['error']))
    print('warnings', sum(r['warnings'] != '[]' for r in success),
          'incompatible', sum(bool(r['incompatible']) for r in success))
