"""Compare emitted hook sequences and heater commands with OrcaSlicer 2.5.4."""
import argparse
from collections import Counter
import csv
from itertools import product
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from preset_frequency import scan
from reference_suite import reference

HOOKS = {
    'file_start_gcode': 'M117 FILE {total_layer_count}',
    'machine_start_gcode': 'M117 BEGIN {bed_temperature_initial_layer_single} {initial_extruder}',
    'filament_start_gcode': 'M117 FSTART {filament_extruder_id} {layer_num} {layer_z}',
    'layer_change_gcode': 'M117 CHANGE {layer_num} {layer_z}',
    'filament_end_gcode': 'M117 FEND {layer_num} {layer_z} {max_layer_z} {current_filament_id}',
    'machine_end_gcode': 'M117 END {layer_num} {layer_z} {max_layer_z}',
    'time_lapse_gcode': 'M117 PHOTO {layer_num} {layer_z} {max_layer_z} {timelapse_inline_photo} {farthest_point_timelapse_enabled}',
    'wrapping_detection_gcode': 'M117 WRAP {layer_num} {layer_z} {wrapping_detection_layers} {in_head_wrap_detect_zone}',
}
HEATERS = ('M104 ', 'M109 ', 'M140 ', 'M190 ', 'M141 ', 'M191 ')


def presets(archive, inspect, output):
    keys = (set(HOOKS) - {'layer_change_gcode'}) | {
        'enable_wrapping_detection', 'wrapping_detection_layers', 'head_wrap_detect_zone',
        'timelapse_type', 'farthest_point_timelapse'}
    counts = Counter()

    def collect(_, kind, profile):
        for key in sorted(keys.intersection(profile)):
            counts[key, json.dumps(profile[key])] += 1

    scan(archive, collect)
    requests = ''.join(json.dumps({key: json.loads(raw)}) + '\n' for key, raw in counts)
    result = subprocess.run([inspect.with_name('preset_check')], input=requests, text=True,
                            capture_output=True, check=True)
    totals = {key: Counter() for key in sorted(keys)}
    for ((key, raw), count), line in zip(counts.items(), result.stdout.splitlines(), strict=True):
        reply = json.loads(line)
        tally = totals[key]
        tally['declarations'] += count
        if 'error' in reply:
            tally['error'] += count
        elif reply['inactive']:
            tally['inactive'] += count
        else:
            tally['accepted'] += count
            value = json.loads(raw)
            if key.endswith('_gcode'):
                lines = (value if isinstance(value, list) else [value])
                if any(s.strip() and not s.lstrip().startswith(';')
                       for body in lines for s in body.splitlines()):
                    tally['accepted_with_code'] += count
    with output.open('w', newline='') as stream:
        writer = csv.writer(stream)
        fields = ['declarations', 'accepted', 'inactive', 'error', 'accepted_with_code']
        writer.writerow(['key', *fields])
        for key, counts in totals.items():
            writer.writerow([key, *(counts[k] for k in fields)])
            print(key, dict(counts))


def cases():
    for model in ['Workshop', 'Bambu Lab P1S']:
        for structure, far, wrap, mode in product(['i3', 'corexy'], range(2), range(2), range(2)):
            zone = ['99x99', '101x99', '101x101', '99x101'] if mode else [
                '90x90', '110x90', '110x110', '90x110']
            yield model, f'{structure}-{far}-{wrap}-{mode}', HOOKS | dict(
                printer_structure=structure, farthest_point_timelapse=far,
                enable_wrapping_detection=wrap, wrapping_detection_layers=3,
                timelapse_type=mode, head_wrap_detect_zone=zone)
        for enabled, speed in product(range(2), [0, 51, 100]):
            yield model, f'filter-{enabled}-{speed}', dict(
                support_air_filtration=1, activate_air_filtration=enabled,
                during_print_exhaust_fan_speed=speed,
                filament_start_gcode=(
                    'M117 FILTER\n'
                    '{if activate_air_filtration[current_extruder] && support_air_filtration}'
                    'M106 P3 S{during_print_exhaust_fan_speed_num[current_extruder]}{endif}\n'
                    'M572 S{if nozzle_diameter[filament_extruder_id]==0.4}0.02{else}0{endif}\n'
                    'M117 DONE'))
        for i, extra in enumerate(['', '\nM109 S213', '\nM140 S45', '\nM190 S45\nM104 S217']):
            yield model, f'heat-{i}', HOOKS | dict(
                nozzle_temperature_initial_layer=220, nozzle_temperature=205,
                cool_plate_temp_initial_layer=55, cool_plate_temp=45,
                machine_start_gcode=HOOKS['machine_start_gcode'] + extra)


def compare(orca, inspect, model, name, params):
    fixture = Path('fixtures/cube.stl').resolve()
    machine = dict(type='machine', name=model+' 0.4', nozzle_diameter=['0.4'],
                   printer_model=model, printer_variant='0.4', version='2.5.4.0')
    machine['from'] = 'system'
    with TemporaryDirectory(dir=fixture.parent) as tmp:
        folder = Path(tmp)
        file = folder / 'machine.json'
        file.write_text(json.dumps(machine))
        opts = {k: ','.join(v) if isinstance(v, list) else v for k, v in params.items()}
        expected = reference(orca, fixture, 'arachne', folder, raw=True,
                             overrides=opts | dict(load_settings=file, enable_prime_tower=0))
        cfg = params | dict(printer_model=model, printable_height=100,
                            printable_area=['0x0', '200x0', '200x200', '0x200'])
        for key in ['filament_start_gcode', 'filament_end_gcode']:
            if key in cfg:
                cfg[key] = [cfg[key]]
        profile = folder / 'profile.json'
        profile.write_text(json.dumps(cfg))
        run = subprocess.run([inspect, fixture, '--profile', profile, '--arrange', '1'],
                             capture_output=True, text=True)
        if run.returncode or 'Chiavi senza effetto' in run.stderr:
            raise ValueError(run.stderr)
    prefixes = ('M117 ', *HEATERS) if name.startswith('heat') else ('M117 ',)

    def events(code):
        if name.startswith('filter'):
            lines = code.splitlines()
            start = lines.index('M117 FILTER')
            return [s.strip() for s in lines[start:lines.index('M117 DONE')+1] if s.strip()]
        return [s.partition(';')[0].strip() for s in code.splitlines() if s.startswith(prefixes)]

    a, b = events(expected), events(run.stdout)
    if not a or a != b:
        print(model, name, 'Orca', a[:8], a[-3:], 'Rust', b[:8], b[-3:])
    return [model, name, len(a), len(b), a == b and bool(a)]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--archive', type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    if args.archive:
        presets(args.archive, args.inspect, args.csv.with_suffix('.presets.csv'))
    rows = [compare(args.orca.resolve(), args.inspect, *case) for case in cases()]
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['printer', 'case', 'orca_events', 'rust_events', 'same_sequence'])
        writer.writerows(rows)
    print(sum(r[-1] for r in rows), '/', len(rows), 'sequences,', sum(r[2] for r in rows), 'events')
    if not all(r[-1] for r in rows):
        raise SystemExit(1)
