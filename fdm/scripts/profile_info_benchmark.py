"""Compare the supported single-filament metadata and typed placeholders to OrcaSlicer."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference
from seam_timing import command


SAMPLE = dict(
    printer_model="Workshop", printer_settings_id="Desk", print_settings_id="Quality",
    printer_structure="corexy", print_sequence="by layer", printer_notes="Test machine",
    notes="Batch 2", gcode_skip_config_block=0, extruder_colour="#FFFEEE",
    filament_colour="#2255AA", filament_type="PETG", filament_settings_id="Blue",
    filament_ids="F123", filament_notes="Dry", filament_soluble=0, filament_is_support=0,
    filament_adhesiveness_category=1, nozzle_type="hardened_steel", nozzle_hrc=53,
    nozzle_height=2.7, nozzle_volume=4.5, nozzle_volume_type="High Flow",
    required_nozzle_HRC=42, hotend_heating_rate=2.5, hotend_cooling_rate=1.5,
    idle_temperature=165, nozzle_temperature_range_low=200, nozzle_temperature_range_high=250,
    filament_dev_ams_drying_ams_limitations="AMS", filament_dev_ams_drying_temperature=60,
    filament_dev_ams_drying_time=5, filament_dev_ams_drying_heat_distortion_temperature=76,
    filament_dev_chamber_drying_bed_temperature=62, filament_dev_chamber_drying_time=7,
    filament_dev_drying_softening_temperature=75, filament_dev_drying_cooling_temperature=30)


def collect(gcode, skipped):
    lines = gcode.splitlines()
    if lines.count('; CONFIG_BLOCK_START') != int(not skipped) or lines.count('; CONFIG_BLOCK_END') != int(not skipped):
        raise ValueError('Incorrect config delimiters')
    fields = {}
    if not skipped:
        start, end = lines.index('; CONFIG_BLOCK_START'), lines.index('; CONFIG_BLOCK_END')
        fields = dict(line[2:].split(' = ', 1) for line in lines[start+1:end] if ' = ' in line)
    return fields, [line for line in lines if line.startswith('; VALUE ')]


def compare(opts, folder, cfg, vectors):
    file = Path('fixtures/cube.stl').resolve()
    keys = sorted(cfg)
    template = '\n'.join('; VALUE '+k+' {'+k+('[0]' if k in vectors else '')+'}' for k in keys)
    overrides = cfg | dict(layer_change_gcode=template)
    (folder/'plate_1.gcode').unlink(missing_ok=True)
    # The reference CLI accepts these two identifiers only from presets.
    base = {"from": "system", "version": "2.5.4.0", "from_version": "2.5.4.0"}
    machine, filament = folder/'machine.json', folder/'filament.json'
    machine.write_text(json.dumps(base | dict(type='machine', name=cfg['printer_settings_id'],
                                             printer_model=cfg['printer_model'], printer_variant='0.4',
                                             nozzle_diameter=['0.4'])))
    filament.write_text(json.dumps(base | dict(type='filament', name=cfg['filament_settings_id'],
                                              filament_id=cfg['filament_ids'], filament_type=[cfg['filament_type']])))
    cli = {k: v for k, v in overrides.items() if k not in ('printer_model', 'filament_ids')}
    cli.update(load_settings=machine, load_filaments=filament)
    ref = reference(opts.orca.resolve(), file, 'arachne', folder, overrides=cli, raw=True)
    profile = folder/'profile.json'
    profile.write_text(json.dumps({k: [v] if k in vectors else v for k, v in overrides.items()}))
    code = command([opts.inspect, file, '--profile', profile], 2).decode()
    skipped = bool(cfg['gcode_skip_config_block'])
    actual, messages = collect(code, skipped)
    expected, oracle = collect(ref, skipped)
    if len(oracle) != len(keys)*10 or len(messages) != len(oracle):
        raise ValueError(f'Unexpected message count {len(oracle)} / {len(messages)}')
    for i, key in enumerate(keys):
        yield dict(key=key, skipped=skipped, orca_config=expected.get(key), rust_config=actual.get(key),
                   same_config=skipped or key in actual and actual[key] == expected.get(key),
                   orca_message=oracle[i], rust_message=messages[i],
                   same_messages=messages[i::len(keys)] == oracle[i::len(keys)])


def drying(opts, folder):
    fixture = Path('fixtures/cube.stl').resolve()
    hook = '; DRY {filament_dev_ams_drying_temperature[2]} {filament_dev_ams_drying_ams_limitations[1]}'
    prefix = 'filament_dev_ams_drying_'
    params = {prefix+'temperature': '65,80,61,72', prefix+'ams_limitations': '1;0', 'layer_change_gcode': hook}
    (folder/'plate_1.gcode').unlink(missing_ok=True)
    ref = reference(opts.orca.resolve(), fixture, 'arachne', folder, overrides=params, raw=True)
    params[prefix+'temperature'] = [65, 80, 61, 72]
    params[prefix+'ams_limitations'] = ['1', '0']
    path = folder/'profile.json'
    path.write_text(json.dumps(params))
    code = command([opts.inspect, fixture, '--profile', path], 2).decode()
    for data in [code, ref]:
        if data.splitlines().count('; DRY 61 0') != 10:
            raise ValueError('Wrong device mode')
    actual, _ = collect(code, False)
    expected, _ = collect(ref, False)
    for key in ('temperature', 'ams_limitations'):
        if actual[prefix+key] != expected[prefix+key]:
            raise ValueError(f'Wrong device vector {key}')
    print('10 drying messages and 2 device vectors match')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    catalog = command([args.inspect, '--list-options'], 1).decode().splitlines()
    vectors = {line.split('\t')[0] for line in catalog if line.split('\t')[1].endswith('s')}
    rows = []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        drying(args, Path(tmp).resolve())
        for skip in [0, 1]:
            rows.extend(compare(args, Path(tmp).resolve(), SAMPLE | dict(gcode_skip_config_block=skip), vectors))
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    print(len(SAMPLE), "profile keys,", 10*len(rows), "messages, config on and off")
    failed = [r for r in rows if not r['same_config'] or not r['same_messages']]
    if failed:
        raise ValueError(failed)
