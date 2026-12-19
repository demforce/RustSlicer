"""Compare expanded vendor hooks from the OrcaSlicer 2.5.4 presets on a cube."""
import argparse
import csv
import json
import re
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from preset_slice_audit import validate_gcode
from reference_suite import reference

FILAMENT = 'filament_start_gcode'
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


def extract(code, expected):
    groups = []
    current = None
    for line in code.splitlines():
        command = line.partition(';')[0].strip()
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


def compare(args, key, file, variables):
    raw = json.loads((args.profiles / (file+'.json')).read_text(encoding='utf-8-sig'))[key]
    if isinstance(raw, list):
        source, = raw
    else:
        source = raw
    script = f'{START}\n{source.strip()}\n{END}'
    cfg = dict(printable_area='0x0,200x0,200x200,0x200', use_relative_e_distances=int('G92' in source), enable_prime_tower=0,
               nozzle_temperature_initial_layer=220, nozzle_temperature=210,
               cool_plate_temp_initial_layer=55, cool_plate_temp=45,
               wall_loops=1, sparse_infill_density='100%', resolution=.001, elefant_foot_compensation=0) | variables
    fixture = Path('fixtures/cube.stl').resolve()
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        if key == FILAMENT:
            # Loading a filament file preserves semicolons in conditions and comments.
            path = folder / 'filament.json'
            path.write_text(json.dumps({'type': 'filament', 'name': 'Sample', 'from': 'system',
                                        'version': '2.5.4.0', 'filament_type': ['PLA'], key: [script]}))
            override = dict(load_filaments=path)
        else:
            override = {key: script}
        ref = reference(args.orca.resolve(), fixture, 'arachne', folder, raw=True, overrides=cfg | override)
        profile = folder / 'profile.json'
        profile.write_text(json.dumps(cfg | {key: [script] if isinstance(raw, list) else script}))
        run = subprocess.run([args.inspect, fixture, '--profile', profile, '--center-on-bed'],
                             text=True, capture_output=True, timeout=60)
        if run.returncode or 'Chiavi senza effetto' in run.stderr:
            raise ValueError((file, variables, run.stderr))
    # Elegoo includes its own ;LAYER: comment. Count only the engine's
    # markers outside the tagged vendor script.
    outside = re.sub(rf'^{START}$.*?^{END}$', '', run.stdout, flags=re.M | re.S)
    layers, _ = validate_gcode(outside, file)
    expected = 10 if key in (BEFORE, AFTER) else 1
    a, b = extract(ref, expected), extract(run.stdout, expected)
    if layers != 10 or a != b:
        raise ValueError((file, variables, layers, a[:5], b[:5]))
    return dict(file=file, hook=key, variables=json.dumps(variables), events=len(a),
                commands=sum(map(len, a)), orca=json.dumps(a), rust=json.dumps(b))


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
