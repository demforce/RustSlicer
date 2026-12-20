"""Compare expanded vendor hooks from the OrcaSlicer 2.5.4 presets on a cube."""
import argparse
import csv
from datetime import datetime, timezone
import os
import json
import re
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from preset_slice_audit import validate_gcode
from reference_suite import reference

FILAMENT = 'filament_start_gcode'
LAST = 'filament_end_gcode'
MACHINE = 'machine_start_gcode'
BEFORE = 'before_layer_change_gcode'
AFTER = 'layer_change_gcode'
START = 'M117 BEGIN_VENDOR_HOOK'
END = 'M117 END_VENDOR_HOOK'


def cases():
    for diameter in (0.4, 0.6, 0.8):
        for file, tags in [
            ('Generic ABS @Prusa MK4', ['OTHER', 'PRINTER_MODEL_MK4IS']),
            ('Generic ABS @Prusa', ['OTHER', 'PRINTER_MODEL_MINI', 'PRINTER_HAS_BOWDEN']),
            ('Generic PLA @Prusa CORE One', ['OTHER', 'COREONE']),
            ('Prusament PA11 Carbon Fiber @MK4S', ['OTHER', 'first\nMK4S\nlast']),
        ]:
            for tag in tags:
                yield FILAMENT, 'Prusa/filament/'+file, dict(nozzle_diameter=diameter, printer_notes=tag)
    for file in [
        'Ginger Additive/filament/Generic PETG @Ginger',
        'Prusa/filament/fdm_filament_template_indx',
        'Creality/filament/Generic ABS @Creality K2-all',
        'OrcaFilamentLibrary/filament/INSLOGIC/BBL/INSLOGIC PA6-66 @BBL P2S',
    ]:
        yield FILAMENT, file, {}
    for file in [
        'Anycubic/machine/Anycubic Kobra 3 V2 0.2 nozzle',
        'Blocks/machine/BLOCKS RF50 0.6 nozzle',
        'Ratrig/machine/RatRig V-Core 4 300 0.4 nozzle',
        'Co Print/machine/Co Print ChromaSet 0.4 nozzle - Ender-3 V3 Plus',
    ]:
        yield MACHINE, file, {}
    for file in ['SeeMeCNC/machine/SeeMeCNC_Artemis_0_4mm', 'Prusa/machine/Prusa MK4 0.25 nozzle']:
        yield BEFORE, file, {}
    yield BEFORE, 'Prusa/machine/Prusa MK4 0.25 nozzle', dict(filament_density=1.24)
    for side in ['Left', 'Dual']:
        for material in ['PLA', 'PETG', 'ABS']:
            yield BEFORE, f'Raise3D/machine/Raise3D Pro3 0.4 nozzle ({side})', dict(filament_type=material)
    for file in ['Vivedino/machine/Xplorer Dual Gantry 0.4 nozzle', 'Elegoo/machine/EC2/Elegoo Centauri 2 0.4 nozzle']:
        yield AFTER, file, {}


def extract(code, expected, comments=False):
    groups = []
    current = None
    for line in code.splitlines():
        command = line.strip() if comments else line.partition(';')[0].strip()
        if command == START and current is None:
            current = []
        elif command == END and current is not None:
            groups.append(current)
            current = None
        elif current is not None and command:
            current.append(command)
    if current is not None or len(groups) != expected or not any(groups):
        raise ValueError(('missing hook', groups))
    return groups


def compare(args, key, file, variables, *, comments=False, estimate=None, preamble=False, source_override=None,
            fixture=None, startup_heaters=False, previous_estimate=None):
    raw = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[key]
    tail = []
    if isinstance(raw, list):
        source, *tail = raw
        if tail and (key not in (FILAMENT, LAST) or [v.strip() for v in tail] != ['; Filament gcode']):
            raise ValueError(('unexpected second script', file))
    else:
        source = raw
    if source_override is not None:
        source = source_override
    script = f'{START}\n{source.strip()}\n{END}'
    cfg = dict(printable_area='0x0,200x0,200x200,0x200', use_relative_e_distances=int('G92' in source), enable_prime_tower=0,
               nozzle_temperature_initial_layer=220, nozzle_temperature=210,
               cool_plate_temp_initial_layer=55, cool_plate_temp=45,
               wall_loops=1, sparse_infill_density='100%', resolution=.001, elefant_foot_compensation=0) | variables
    fixture = (fixture or Path('fixtures/cube.stl')).resolve()
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        if key in (FILAMENT, LAST):
            # Loading a filament file preserves semicolons in conditions and comments.
            path = folder / 'filament.json'
            path.write_text(json.dumps({'type': 'filament', 'name': 'Sample', 'from': 'system',
                                        'version': '2.5.4.0', 'filament_type': ['PLA'], key: [script, *tail]}))
            override = dict(load_filaments=path)
        else:
            override = {key: script}
        ref = reference(args.orca.resolve(), fixture, 'arachne', folder, raw=True, overrides=cfg | override)
        timing = {}
        if estimate is not None:
            stats = json.loads((folder / 'plate_1.statistics.json').read_text())
            seconds = stats['summary']['time']
            replay_args = [estimate]
            if cfg.get('gcode_flavor') in ('reprapfirmware', 'klipper'):
                replay_args.append('--' + cfg['gcode_flavor'])
            replay = float(subprocess.check_output(replay_args, input=ref, text=True, timeout=60))
            if not (seconds > 0 and 0 < replay < float('inf')):
                raise ValueError(('invalid duration', file, seconds, replay))
            timing = dict(orca_s=seconds, replay_s=replay, replay_error_pct=100 * (replay / seconds - 1))
            if previous_estimate:
                previous = float(subprocess.check_output([previous_estimate, *replay_args[1:]], input=ref,
                                                         text=True, timeout=60))
                if not 0 < previous < float('inf'):
                    raise ValueError(('invalid baseline duration', file, previous))
                timing.update(previous_s=previous, previous_error_pct=100 * (previous / seconds - 1))
        profile = folder / 'profile.json'
        profile.write_text(json.dumps(cfg | {key: [script, *tail] if isinstance(raw, list) else script}))
        env = None
        if '[year]-[month]-[day] at [hour]:[minute]:[second]' in source:
            # Give both expansions the same wall clock. Keep all six fields
            # and their exact formatting in the comparison, including comments.
            match = re.search(r'^; generated by .*? on (\d+-\d+-\d+ at \d+:\d+:\d+)$', ref, re.M)
            if not match:
                raise ValueError(('missing header clock', file))
            stamp = datetime.strptime(match[1], '%Y-%m-%d at %H:%M:%S').replace(tzinfo=timezone.utc)
            env = dict(os.environ, SOURCE_DATE_EPOCH=str(int(stamp.timestamp())))
        run = subprocess.run([args.inspect, fixture, '--profile', profile, '--center-on-bed'],
                             text=True, capture_output=True, env=env, timeout=60)
        if run.returncode or 'Chiavi senza effetto' in run.stderr:
            raise ValueError((file, variables, run.stderr))
    if startup_heaters:
        def before_hook(code):
            before = code.partition(START + '\n')[0]
            lines = (line.partition(';')[0].strip() for line in before.splitlines())
            return [line for line in lines if line.startswith(('M140 ', 'M190 ', 'M104 ', 'M109 ', 'G10 '))]
        targets = before_hook(ref)
        if targets != before_hook(run.stdout):
            raise ValueError(('automatic heaters', file, cfg, targets, before_hook(run.stdout)))
        timing['automatic_heaters'] = json.dumps(targets)
    if preamble:
        expected_modes = ['G90', 'G21', 'M83'] if cfg['use_relative_e_distances'] else ['G90', 'G21', 'M82', 'G92 E0']
        for code in (ref, run.stdout):
            after_script = code.partition(END + '\n')[2]
            words = (line.partition(';')[0].strip() for line in after_script.splitlines())
            actual = [line for line in words if line][:len(expected_modes)]
            if actual != expected_modes:
                raise ValueError(('mode handoff', file, expected_modes, actual))
        timing['preamble'] = ' / '.join(expected_modes)
    # Elegoo includes its own ;LAYER: comment. Count only the engine's
    # markers outside the tagged vendor script.
    outside = re.sub(rf'^{START}$.*?^{END}$', '', run.stdout, flags=re.M | re.S)
    layers, _ = validate_gcode(outside, file, run.stderr)
    expected = 10 if key in (BEFORE, AFTER, 'time_lapse_gcode') else 1
    a, b = extract(ref, expected, comments), extract(run.stdout, expected, comments)
    if layers != 10 or a != b:
        raise ValueError((file, variables, layers, a[:5], b[:5]))
    return dict(file=file, hook=key, variables=json.dumps(variables), events=len(a),
                commands=sum(map(len, a)), orca=json.dumps(a), rust=json.dumps(b), **timing)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = [compare(args, *case) for case in cases()]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print(len(rows), 'matching sequences,', sum(r['events'] for r in rows), 'events,',
          sum(r['commands'] for r in rows), 'commands')
