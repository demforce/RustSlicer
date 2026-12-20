"""Compare guarded layer-zero lifts and shutdown hooks, with paired sign controls."""
import argparse
import csv
import json
from pathlib import Path
import re
from statistics import median

from bridge_support_benchmark import check_version
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import BEFORE, compare

PLUS = re.compile(r'(?<!\S)([XYZEF])\+(?=\d)')


def cases(args):
    for hook in [BEFORE, END]:
        for file, raw, count in newly_supported(args, hook):
            # New pre-layer purges and heaters are covered by prelayer_benchmark.
            if hook == BEFORE and 'G91' not in raw:
                continue
            yield hook, file, {}, count
    for relative in (0, 1):
        for file in ['Raise3D/machine/Raise3D Pro3 0.4 nozzle (Dual)',
                     'Anycubic/machine/Anycubic Predator 0.4 nozzle',
                     'MagicMaker/machine/MM BoneKing 0.4 nozzle',
                     'Anker/machine/fdm_marlin_common']:
            yield END, file, dict(use_relative_e_distances=relative), 0
    for speed in [12.5, 65]:
        yield END, 'FELIX Printers/machine/fdm_felix_pro_3_common', dict(retraction_speed=speed), 0
        yield END, 'Anycubic/machine/Anycubic 4Max Pro 2 0.4 nozzle', dict(
            machine_max_speed_x=speed * 4, machine_max_speed_z=speed / 2), 0
    for flavor in ['marlin', 'klipper']:
        yield BEFORE, 'Vivedino/machine/Xplorer Dual Gantry 0.4 nozzle', dict(gcode_flavor=flavor), 0


def without_plus(source):
    def strip_sign(line):
        code, sep, comment = line.partition(';')
        return PLUS.sub(r'\1', code) + sep + comment
    return '\n'.join(map(strip_sign, source.split('\n')))


def run(args):
    for key, file, params, count in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, printable_height=250, travel_speed=100) | params
        if key == END and cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, key, file, cfg, comments=True, estimate=args.estimate)
        events = json.loads(row['rust'])
        if key == BEFORE:
            expected = ['G91', 'G1 Z+10 F1200', 'G90']
            for i, event in enumerate(events):
                commands = [s for s in event if not s.startswith(';')]
                if commands != (expected if i == 0 else ['G92 E0']):
                    raise ValueError(('layer clearance', file, i, commands))
        source = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[key]
        if isinstance(source, list):
            source, = source
        control = without_plus(source)
        row.update(declarations=count, control_orca_s='', control_replay_s='', control_error_pct='')
        if control != source:
            other = compare(args, key, file, cfg, comments=True, estimate=args.estimate, source_override=control)
            if [[without_plus(s) for s in event] for event in events] != json.loads(other['rust']):
                raise ValueError(('control changed other words', file))
            if abs(row['replay_s'] - other['replay_s']) > 0.000001:
                raise ValueError(('sign changed simulated duration', file))
            row.update(control_orca_s=other['orca_s'], control_replay_s=other['replay_s'],
                       control_error_pct=other['replay_error_pct'])
        yield row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--previous', type=Path, required=True)
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = list(run(args))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'exact matches,', sum(r['events'] for r in rows), 'events,',
          sum(r['declarations'] for r in rows), 'new declarations')
    for key in ('replay_error_pct', 'control_error_pct'):
        errors = [abs(row[key]) for row in rows if row[key] != '']
        print(key, len(errors), 'median', round(median(errors), 3), 'max', round(max(errors), 3))
