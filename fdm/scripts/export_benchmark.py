"""Measure reference motion replay separately from slicing + duration differences."""
import argparse
from collections import Counter
import csv
import json
from pathlib import Path
import re
from statistics import median
import subprocess
import tempfile

from preset_frequency import scan
from reference_suite import reference


def write_csv(path, rows):
    with path.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)


def run_rust(opts, fixture, folder, config, *extra):
    path = folder / 'profile.json'
    path.write_text(json.dumps(config))
    return subprocess.run([opts.inspect, fixture, '--profile', path, *extra],
                          capture_output=True, text=True, timeout=60)


def coverage(opts, folder):
    names = Counter()
    pauses = Counter()

    def visit(_vendor, _group, row):
        if 'filename_format' in row:
            names[row['filename_format']] += 1
        if row.get('machine_pause_gcode'):
            pauses[row['machine_pause_gcode']] += 1

    scan(opts.archive, visit)
    rows = []
    cube = Path('fixtures/cube.stl')
    for key, values in [('filename_format', names), ('machine_pause_gcode', pauses)]:
        for value, count in sorted(values.items()):
            config = dict(printer_model='Workshop', printer_settings_id='Workshop 0.4',
                          filament_settings_id='Blue@Workshop', filament_type='PLA', print_settings_id='Fine')
            if key == 'machine_pause_gcode':
                config.update(pause_layers=[3])
            config[key] = value
            with tempfile.TemporaryDirectory(dir=folder) as out:
                result = run_rust(opts, cube, folder, config, '--simulation-dir', out)
                created = list(Path(out).iterdir())
                if result.returncode:
                    if created or 'panicked' in result.stderr:
                        raise ValueError(result.stderr)
                    outcome = result.stderr.splitlines()[-1]
                else:
                    file, = created
                    code = file.read_text()
                    if result.stdout or not code.startswith('; SIMULATION ONLY'):
                        raise ValueError('Unexpected export')
                    if key == 'machine_pause_gcode' and code.count(';PAUSE_PRINT\n') != 1:
                        raise ValueError('Missing pause')
                    outcome = file.name
            rows.append(dict(key=key, template=value, count=count, accepted=not result.returncode, result=outcome))
        ok = [r for r in rows if r['key'] == key and r['accepted']]
        print(key, len(ok), '/', len(values), 'templates,', sum(r['count'] for r in ok), '/', sum(values.values()), 'files')
    write_csv(opts.output / 'formats.csv', rows)
    # A name collision must leave existing data untouched.
    path = folder / 'fixed.gcode'
    path.write_text('keep')
    result = run_rust(opts, cube, folder, dict(filename_format='fixed.gcode'), '--simulation-dir', folder)
    if not result.returncode or path.read_text() != 'keep':
        raise ValueError('Output collision')


def special(code):
    return [s.split(';')[0].strip() for s in code.splitlines()
            if s.startswith(('M1003 ', 'M413 ', 'M976 ', 'M400 P100'))]


def travel_profile(recovery, disabled):
    """Fixed speeds for replay and open-wall comparisons."""
    common = dict(gcode_flavor='marlin2', enable_power_loss_recovery=recovery,
                  scan_first_layer=1, disable_m73=disabled, time_cost=12, travel_speed=120,
                  outer_wall_speed=35, initial_layer_speed=30, initial_layer_infill_speed=30,
                  internal_solid_infill_speed=35, top_surface_speed=35, small_perimeter_speed=35,
                  default_acceleration=500, initial_layer_acceleration=300,
                  outer_wall_acceleration=500, travel_acceleration=1500,
                  filament_max_volumetric_speed=10, slow_down_for_layer_cooling=0,
                  retraction_length=0.8, retraction_speed=30, retraction_minimum_travel=2, z_hop=0,
                  use_relative_e_distances=0)
    cfg = dict(common, wall_generator='arachne', wall_loops=1, sparse_infill_density='100%',
               infill_direction=0, solid_infill_direction=0, bottom_shell_layers=3, top_shell_layers=3,
               resolution=0.001)
    cfg['printable_area'] = ['0x0', '200x0', '200x200', '0x200']
    return common, cfg


def measure(opts, folder, name, flavor, recovery, disabled):
    fixture = Path('fixtures', name + '.stl').resolve()
    common, cfg = travel_profile(recovery, disabled)
    overrides = common.copy()
    if flavor == 'bambu':
        machine = dict(nozzle_diameter=['0.4'], printer_model='Bambu Lab P1S', printer_variant='0.4',
                       type='machine', version='2.5.4.0', from_version='2.5.4.0', name='Bambu Lab P1S')
        machine['from'] = 'system'
        settings = folder / 'machine.json'
        settings.write_text(json.dumps(machine))
        cfg['printer_model'] = machine['printer_model']
        overrides.update(load_settings=settings)
    ref = reference(opts.orca.resolve(), fixture, 'arachne', folder, overrides=overrides, raw=True)
    stats = json.loads((folder / 'plate_1.statistics.json').read_text())
    if stats['generator'] != 'OrcaSlicer 2.5.4':
        raise ValueError('Expected v2.5.4')
    result = run_rust(opts, fixture, folder, cfg, '--center-on-bed')
    if result.returncode:
        raise ValueError(result.stderr)
    sim = result.stdout
    if special(ref) != special(sim):
        raise ValueError((special(ref), special(sim)))
    for code in (ref, sim):
        pct = list(map(int, re.findall(r'^M73 P(\d+)', code, re.M)))
        if (disabled and pct) or (not disabled and (not pct or pct[0] != 0 or pct[-1] != 100 or sorted(pct) != pct)):
            raise ValueError(pct)
    actual = float(re.search(r'Durata stimata \[s\] = (\S+)', result.stderr)[1])
    cost = float(re.search(r'Costo totale = (\S+)', result.stderr)[1])
    if abs(cost - actual / 300) > 1e-5:
        raise ValueError(cost)
    expected = stats['summary']['time']
    replay = float(subprocess.check_output([opts.estimate], input=ref, text=True))
    if abs(replay / expected - 1) > 0.005:
        raise ValueError(f'{name} replay differs by over 0.5%')
    if not disabled:
        first_minutes = int(re.search(r'^M73 P0 R(\d+)', sim, re.M)[1])
        if first_minutes != int((actual + 0.5) / 60):
            raise ValueError(f'{name} initial duration')
    # Also compare against a reference with no custom startup/shutdown
    # travel, as the Rust simulation does not output hardware sequences.
    (folder / 'plate_1.gcode').unlink()
    (folder / 'plate_1.statistics.json').unlink()
    trimmed = reference(opts.orca.resolve(), fixture, 'arachne', folder, raw=True, overrides=overrides |
                        dict(machine_start_gcode='; simulation', machine_end_gcode='; simulation'))
    if re.search(r'^G28', trimmed, re.M):
        raise ValueError('Unexpected homing in trimmed export')
    trimmed_s = json.loads((folder / 'plate_1.statistics.json').read_text())['summary']['time']
    return dict(model=name, machine=flavor, recovery=recovery, disable_m73=disabled,
                matched_commands=' / '.join(special(ref)), orca_s=expected, replay_s=replay,
                replay_error_pct=round(100*(replay/expected-1), 3), rust_s=actual,
                rust_error_pct=round(100*(actual/expected-1), 3), rust_time_cost=cost,
                orca_no_scripts_s=trimmed_s, no_scripts_error_pct=round(100*(actual/trimmed_s-1), 3))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--archive', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    opts = parser.parse_args()
    opts.output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        if opts.archive:
            coverage(opts, Path(tmp).resolve())
    rows = []
    cases = ['cube', 'bracket', 'thin-wall', 'rib', 'medium', 'split', 'taper', 'fin', 'transition', 'slot', 'hole', 'cylinder']
    for i, name in enumerate(cases):
        with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
            rows.append(measure(opts, Path(tmp).resolve(), name, 'bambu' if i % 2 else 'marlin2',
                                ['enable', 'disable', 'printer_configuration'][i % 3], (i // 2) % 2))
    write_csv(opts.output / 'duration.csv', rows)
    for key in ('replay_error_pct', 'rust_error_pct', 'no_scripts_error_pct'):
        errors = [abs(row[key]) for row in rows]
        print(key, 'median', round(median(errors), 3), 'max', max(errors))
