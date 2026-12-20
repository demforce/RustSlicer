"""Compare the ordered, expanded layer and printer notifications on a ten-layer cube."""
import argparse
import csv
from itertools import product
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from preset_slice_audit import validate_gcode
from reference_suite import reference

MESH = ('START_PRINT EXTRUDER=[nozzle_temperature_initial_layer] BED=[bed_temperature_initial_layer_single] '
        'CHAMBER=[chamber_temperature] INITIAL_TOOL=[initial_tool]  MESH_MIN_X={adaptive_bed_mesh_min[0]}  '
        'MESH_MIN_Y={adaptive_bed_mesh_min[1]} MESH_MAX_X={adaptive_bed_mesh_max[0]} '
        'MESH_MAX_Y={adaptive_bed_mesh_max[1]} PROBE_COUNT_X={bed_mesh_probe_count[0]} '
        'PROBE_COUNT_Y={bed_mesh_probe_count[1]}')
TOOL = ('START_PRINT TOOL_NR=[initial_tool] T_BED=[bed_temperature_initial_layer] '
        'T_EXTRUDER=[first_layer_temperature[initial_tool]] T_CHAMBER=[chamber_temperature] '
        '{if is_extruder_used[0]}T0_TEMP={first_layer_temperature[0]}{endif} '
        '{if is_extruder_used[1]}T1_TEMP={first_layer_temperature[1]}{endif}')
PAIR = ('START_PRINT EXTRUDER_TEMP={first_layer_temperature[0]},{first_layer_temperature[1]} '
        'EXTRUDER_OTHER_LAYER_TEMP={temperature[0]},{temperature[1]} BED_TEMP=[first_layer_bed_temperature] '
        'INITIAL_TOOL={initial_tool} TOTAL_LAYER_COUNT={total_layer_count} '
        'X0={first_layer_print_min[0]} Y0={first_layer_print_min[1]} '
        'X1={first_layer_print_max[0]} Y1={first_layer_print_max[1]}')
DUAL = 'START_PRINT BED=[first_layer_bed_temperature] EXTRUDER={first_layer_temperature[0]} EXTRUDER1='
COOL = 'END_PRINT T_BED=[bed_temperature] T_CHAMBER=[chamber_temperature] COOLDOWN_TIME=120'
STATS = 'SET_PRINT_STATS_INFO TOTAL_LAYER={total_layer_count} CURRENT_LAYER={layer_num+1}'
PREFIXES = ('START_PRINT', 'PRINT_START', 'END_PRINT', 'PRINT_END', '_BEFORE_LAYER_CHANGE',
            '_AFTER_LAYER_CHANGE', '_ON_LAYER_CHANGE', 'TIMELAPSE_TAKE_FRAME', 'DEFECT_DETECTION_DETECT',
            'SET_PRINT_STATS_INFO', 'M117 ')


def cases():
    for name, start in [('mesh', MESH), ('guard', TOOL), ('pair', PAIR),
                        ('dual', DUAL+'{first_layer_temperature[1]}'),
                        ('copy', DUAL+'{first_layer_temperature[0]} COPY=1'),
                        ('mirror', DUAL+'{first_layer_temperature[0]} MIRROR=1'),
                        ('simple', 'PRINT_START'), ('initial', 'T[initial_extruder]\nM109 S{nozzle_temperature_initial_layer[current_extruder]}')]:
        yield name, dict(machine_start_gcode=start, machine_end_gcode=COOL)
    for name, before, after in [
            ('change', '_BEFORE_LAYER_CHANGE', '_AFTER_LAYER_CHANGE Z={layer_z}'),
            ('frame', '_ON_LAYER_CHANGE LAYER={layer_num + 1}', 'TIMELAPSE_TAKE_FRAME'),
            ('stats', 'TIMELAPSE_TAKE_FRAME\nDEFECT_DETECTION_DETECT', STATS),
            ('reverse', '_ON_LAYER_CHANGE LAYER=[layer_num]',
             'SET_PRINT_STATS_INFO CURRENT_LAYER={layer_num + 1} TOTAL_LAYER={total_layer_count}')]:
        yield name, dict(use_relative_e_distances=1, before_layer_change_gcode='G92 E0\n'+before,
                         layer_change_gcode=after, machine_end_gcode='PRINT_END' if name == 'change' else 'END_PRINT')


def events(code, name):
    lines = [line.partition(';')[0].rstrip() for line in code.splitlines()]
    result = []
    for i, line in enumerate(lines):
        if line.startswith(PREFIXES):
            if line.startswith(('_BEFORE', '_ON')) or (name == 'stats' and line == 'TIMELAPSE_TAKE_FRAME'):
                if not i or lines[i-1] != 'G92 E0':
                    raise ValueError(('missing reset', name, i))
                result.append(lines[i-1])
            result.append(line)
        elif name == 'initial' and (line == 'T0' or line.startswith('M109 S')):
            result.append(line)
    return result


def compare(args, flavor, name, params):
    fixture = Path('fixtures/cube.stl').resolve()
    cfg = dict(printable_area='0x0,200x0,200x200,0x200', gcode_flavor=flavor, skirt_loops=0,
               nozzle_temperature_initial_layer=220, nozzle_temperature=205, cool_plate_temp_initial_layer=55,
               cool_plate_temp=45, chamber_temperature=30, resolution=.001, elefant_foot_compensation=0,
               wall_loops=1, sparse_infill_density='100%', enable_prime_tower=0) | params
    if name == 'mesh' and flavor == 'klipper':
        cfg.update(adaptive_bed_mesh_margin=1.5, bed_mesh_probe_distance='2,6')
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        expected = reference(args.orca.resolve(), fixture, 'arachne', folder, raw=True, overrides=cfg)
        profile = folder/'profile.json'
        profile.write_text(json.dumps(cfg))
        run = subprocess.run([args.inspect, fixture, '--profile', profile, '--center-on-bed'],
                             text=True, capture_output=True, timeout=60)
        if run.returncode or 'Chiavi senza effetto' in run.stderr:
            raise ValueError((flavor, name, run.stderr))
    layers, _ = validate_gcode(run.stdout, name, run.stderr)
    a, b = events(expected, name), events(run.stdout, name)
    minimum = 31 if 'before_layer_change_gcode' in params else 2
    if a != b or len(a) < minimum or layers != 10:
        raise ValueError((flavor, name, a[:8], b[:8]))
    return dict(flavor=flavor, case=name, events=len(a), orca=json.dumps(a), rust=json.dumps(b))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = [compare(args, flavor, name, params) for flavor, (name, params) in product(('marlin', 'klipper'), cases())]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['events'] for r in rows), 'matching lines')
