"""Count explicit scripts in OrcaSlicer presets without evaluating their contents."""
import argparse
from collections import Counter
import csv
from pathlib import Path
import re

from preset_frequency import scan

KEYS = ['file_start_gcode', 'machine_start_gcode', 'machine_end_gcode',
        'filament_start_gcode', 'filament_end_gcode', 'time_lapse_gcode']


def report(archive, output):
    counts = {key: Counter() for key in KEYS}

    def collect(_, group, profile):
        for key in KEYS:
            if key not in profile:
                continue
            raw = profile[key]
            entries = raw if isinstance(raw, list) else [raw]
            lines = (line.partition(';')[0].strip() for body in entries for line in str(body).splitlines())
            commands = list(filter(None, lines))
            row = counts[key]
            row['declared'] += 1
            if not commands:
                row['no_commands'] += 1
                continue
            row['commands'] += 1
            if any('{' in line or '[' in line for line in commands):
                row['expressions'] += 1
            if any(re.match(r'G(?:0?[0123]|28|29)\b', line, re.I) for line in commands):
                row['motion'] += 1
            if any(re.match(r'M(?:104|109|140|190)\b', line, re.I) for line in commands):
                row['heat'] += 1

    scan(archive, collect)
    with output.open('w', newline='') as stream:
        writer = csv.writer(stream)
        labels = ['declared', 'no_commands', 'commands', 'expressions', 'motion', 'heat']
        writer.writerow(['key', *labels])
        for key, counts_by_label in counts.items():
            writer.writerow([key, *(counts_by_label[label] for label in labels)])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    report(args.archive, args.csv)
