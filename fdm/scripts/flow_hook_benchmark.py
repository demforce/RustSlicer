"""Test tool guards, outer wall flow and footprint-dependent purges against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from fixtures import write
from hook_backlog import newly_supported
from parking_benchmark import END
from pressure_hook_benchmark import MACHINE, compare

SV08 = 'Sovol/machine/Sovol SV08 MAX 0.2 nozzle'
ZERO = 'Sovol/machine/Sovol Zero 0.2 nozzle'
FELIX = 'FELIX Printers/machine/fdm_felix_pro_3_common'
REPORT = 'M117 {outer_wall_volumetric_speed} {is_extruder_used[0]} {is_extruder_used[1]}'


def cases(args):
    for hook in [MACHINE, END]:
        for file, _, count in newly_supported(args, hook):
            yield 'vendor', hook, file, {}, count
    for relative in [0, 1]:
        for file in [SV08, ZERO, FELIX]:
            yield 'mode', MACHINE, file, dict(use_relative_e_distances=relative,
                                              cool_plate_temp_initial_layer=70,
                                              nozzle_temperature_initial_layer=240), 0
    for file in [SV08, ZERO]:
        for params in [dict(outer_wall_speed=35), dict(filament_max_volumetric_speed=1.5),
                       dict(outer_wall_line_width=0, line_width=0.52)]:
            yield 'purge', MACHINE, file, params, 0
    yield 'left', MACHINE, SV08, dict(printable_area='0x0,12x0,12x200,0x200'), 0
    yield 'front', MACHINE, ZERO, dict(printable_area='0x0,200x0,200x16,0x16'), 0
    yield 'wide', MACHINE, ZERO, {}, 0
    yield 'clipped', MACHINE, ZERO, dict(printable_area='0x0,64x0,64x200,0x200'), 0
    # Probe the scalar independently of the geometry and minimum allowed
    # feed. A zero material limit would produce a rejected F0 in a purge.
    for params in [dict(outer_wall_speed=35), dict(outer_wall_line_width='112%'),
                   dict(outer_wall_line_width=0, line_width=0.52),
                   dict(outer_wall_line_width=0, line_width=0, filament_diameter=2.85),
                   dict(outer_wall_line_width=0, line_width='110%'),
                   dict(filament_max_volumetric_speed=1.5), dict(filament_max_volumetric_speed=0)]:
        yield 'scalar', MACHINE, SV08, params, 0


def run(args, wide):
    for case, hook, file, params, count in cases(args):
        cfg = dict(use_relative_e_distances=1, disable_m73=1, travel_speed=100,
                   line_width=0.4, outer_wall_line_width=0.4, outer_wall_speed=60,
                   filament_max_volumetric_speed=50, printable_height=250) | params
        if cfg['use_relative_e_distances']:
            cfg['layer_change_gcode'] = 'G92 E0'
        row = compare(args, hook, file, cfg, comments=True, estimate=args.estimate,
                      preamble=hook == MACHINE and case != 'scalar',
                      source_override=REPORT if case == 'scalar' else None,
                      fixture=wide if case in ('wide', 'clipped') else None)
        lines, = json.loads(row['rust'])
        if case == 'scalar' and not lines[0].endswith(' true false'):
            raise ValueError(('wrong tool flags', lines))
        if file == FELIX and any(line.startswith(('M104 T1', 'M109 T1')) for line in lines):
            raise ValueError(('unused heater', lines))
        row.setdefault('preamble', '')
        row.update(case=case, declarations=count)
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
    with TemporaryDirectory() as tmp:
        wide = Path(tmp) / 'wide.stl'
        write(wide, 0, 60)
        rows = list(run(args, wide))
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['commands'] for r in rows), 'lines,',
          sum(r['declarations'] for r in rows), 'new declarations')
    errors = [abs(row['replay_error_pct']) for row in rows]
    print('Reference replay error (%) median', round(median(errors), 3), 'max', round(max(errors), 3))
