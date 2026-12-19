"""Rank unsupported preset script families without running imported commands."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import re
import subprocess

from preset_frequency import scan

KEYS = ('before_layer_change_gcode', 'layer_change_gcode', 'machine_start_gcode', 'machine_end_gcode',
        'filament_start_gcode', 'filament_end_gcode', 'time_lapse_gcode', 'wrapping_detection_gcode')


def family(raw):
    value = json.loads(raw)
    bodies = value if isinstance(value, list) else [value]
    text = '\n'.join(line.partition(';')[0] for body in bodies for line in str(body).splitlines())
    # For prioritization only. Acceptance always comes from the actual Rust parser.
    if re.search(r'\bG(?:0?[0123]|28|29)(?!\d)', text, re.I):
        return 'motion-or-homing'
    if re.search(r'\b(?:M572|M900|SET_PRESSURE_ADVANCE)\b', text, re.I):
        return 'pressure-advance'
    if re.search(r'\bM(?:104|109|140|141|190|191)\b', text, re.I):
        return 'temperature'
    if re.search(r'\bM10[67]\b', text, re.I):
        return 'fan'
    if re.search(r'\b(?:START_PRINT|PRINT_START|END_PRINT|PRINT_END)\b', text):
        return 'printer-macro'
    return 'other' if text.strip() else 'comments-or-empty'


def check(binary, declarations):
    data = ''.join(json.dumps({key: json.loads(raw), 'use_relative_e_distances': True})+'\n'
                   for key, raw in declarations)
    output = subprocess.check_output([binary], input=data, text=True, timeout=120)
    for (key, _), reply in zip(declarations, output.splitlines(), strict=True):
        result = json.loads(reply)
        if 'error' in result:
            yield 'error'
        else:
            yield 'inactive' if key in result['inactive'] else 'compiled'


def report(args):
    counts = Counter()

    def collect(vendor, kind, preset):
        for key in KEYS:
            if key in preset:
                counts[key, json.dumps(preset[key], sort_keys=True)] += 1

    scan(args.archive, collect)
    previous = check(args.previous, counts) if args.previous else ['unknown']*len(counts)
    groups = Counter()
    for ((key, raw), count), old, new in zip(counts.items(), previous, check(args.check, counts), strict=True):
        groups[key, family(raw), old, new] += count
        if old == 'compiled' and new != old:
            raise ValueError(('Lost script', key, family(raw)))
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['key', 'family', 'previous', 'current', 'declarations'])
        for fields, n in groups.most_common():
            writer.writerow([*fields, n])
    for key in KEYS:
        total = Counter()
        for (name, group, old, new), n in groups.items():
            if name == key:
                total[new] += n
                if old in ('inactive', 'error') and new == 'compiled':
                    total['gained'] += n
        print(key, dict(total))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--previous', type=Path, help='optional preset_check binary from the previous build')
    parser.add_argument('--csv', type=Path, required=True)
    report(parser.parse_args())
