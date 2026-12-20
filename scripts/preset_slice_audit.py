"""Slice a centered cube for each suggested process and printer. No commands are sent to hardware."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import re
import subprocess
from time import perf_counter


def validate_gcode(data, case, diagnostics):
    # The printer's comments can repeat ;LAYER:0 before the preamble
    # or add one-based numbers at every change. Use the job's own count
    # and verify that the export contains all its zero-based headers.
    count = re.search(r'^Strati simulati = ([0-9]+)$', diagnostics, re.M)
    if not count:
        raise ValueError(f'Missing layer count from inspect for {case}')
    layers = int(count[1])
    headers = iter(re.finditer(r'^;LAYER:([0-9]+)$', data, re.M))
    model = ''
    for index in range(layers):
        header = next((h for h in headers if h[1] == str(index)), None)
        if not header:
            raise ValueError(f'Missing layer {index} for {case}')
        if index == 0:
            model = data[header.end():]
    moves = len(re.findall(r'^G[123] X[-.\d]+ Y[-.\d]+ E[.\d]+', model, re.M))
    if (not data.startswith('; SIMULATION ONLY') or layers < 1 or moves < 1
            or re.search(r'^G\d+ .*\b[XYZE](-?inf|nan)\b', data, re.I | re.M)):
        raise ValueError(f'Unexpected G-code for {case}')
    return layers, moves


def measure(args, row, machine):
    vendor = row['vendor']
    if Path(vendor).name != vendor or not vendor:
        raise ValueError('Expected a local vendor name')
    manifest = args.profiles / (vendor + '.json')
    cmd = [args.inspect, 'fixtures/cube.stl', '--center-on-bed', '--preset-vendor', manifest,
           '--printer-settings-id', machine, '--print-settings-id', row['name']]
    filament = json.loads(row['variants']).get(machine)
    if filament:
        cmd.extend(['--filament-settings-id', filament])
    start = perf_counter()
    result = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    elapsed = (perf_counter() - start) * 1000
    layers, moves = validate_gcode(result.stdout, (row['name'], machine), result.stderr) if result.returncode == 0 else (0, 0)
    return dict(vendor=vendor, process=row['name'], machine=machine, filament=filament, success=result.returncode == 0,
                layers=layers, extrusion_moves=moves, cli_ms=round(elapsed, 2),
                error=result.stderr.strip().splitlines()[-1] if result.returncode else '')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('catalog', type=Path, help='CSV from preset_vendor_audit.py')
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    args = parser.parse_args()
    with args.catalog.open() as stream:
        cases = [(r, m) for r in csv.DictReader(stream) for m in json.loads(r['machines'])]
    if not cases:
        raise ValueError('No pairs to slice')
    rows = [measure(args, r, m) for r, m in cases]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('pairs', len(rows), 'successes', sum(r['success'] for r in rows))
    print('distinct processes sliced', len({(r['vendor'], r['process']) for r in rows if r['success']}))
    print('failures', Counter(r['error'] for r in rows if not r['success']))
