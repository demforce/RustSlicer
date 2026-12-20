"""Measure the actual OrcaSlicer branches of the remaining layer scripts on a ten-layer cube."""
import argparse
import csv
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from bridge_support_benchmark import check_version
from hook_backlog import check, declaration_files
from pressure_hook_benchmark import BEFORE, AFTER, START, END, extract
from reference_suite import reference


def scenarios(source):
    # Isolate material-dependent fan control from the two timelapse modes.
    yield 'PLA', 0
    if 'filament_type' in source:
        yield 'PETG', 0
        yield 'ABS', 0
    if 'timelapse_type' in source:
        yield 'PLA', 1


def observations(args):
    for hook in [BEFORE, AFTER]:
        sources = declaration_files(args.profiles, hook)
        states = check(args.check, sources)
        for ((key, raw), files), state in zip(sources.items(), states, strict=True):
            if state == 'compiled':
                continue
            if state != 'inactive':
                raise ValueError(('failed to check profile', files))
            source = json.loads(raw)
            if isinstance(source, list):
                source, = source
            # Parser-only probe. The unmodified source is always used in Orca.
            primary = ''
            if 'M109 T1 ' in source:
                test = source.replace('M109 T1 ', 'M109 T0 ')
                for field in ('nozzle_temperature_initial_layer', 'nozzle_temperature', 'bed_temperature'):
                    test = test.replace(field+'[1]', field+'[0]')
                primary, = check(args.check, [(key, json.dumps(test))])
            for material, mode in scenarios(source):
                cfg = dict(use_relative_e_distances=1, disable_m73=1, enable_prime_tower=0,
                           nozzle_temperature_initial_layer=220, nozzle_temperature=205,
                           cool_plate_temp_initial_layer=55, cool_plate_temp=45,
                           printable_area='0x0,400x0,400x400,0x400', filament_type=material,
                           timelapse_type=mode)
                if 'G92 E0' not in source:
                    cfg[BEFORE if key == AFTER else AFTER] = 'G92 E0'
                cfg[key] = f'{START}\n{source.strip()}\n{END}'
                error = ''
                with TemporaryDirectory() as tmp:
                    try:
                        code = reference(args.orca.resolve(), Path('fixtures/cube.stl').resolve(), 'arachne',
                                         Path(tmp), raw=True, overrides=cfg)
                    except ValueError as exc:
                        # Keep upstream parser rejections visible, but do not
                        # count process failures or malformed output as data.
                        reason = str(exc).partition(key + ' Parsing error at line ')[2]
                        if not reason:
                            raise
                        error = ' '.join(reason.splitlines()[:2])
                        layers = []
                    else:
                        layers = extract(code, 10)
                commands = [s for layer in layers for s in layer]
                moves = [s for s in commands if s.split()[0] in ('G0', 'G1', 'G2', 'G3')]
                yield dict(hook=hook, file=files[0], declarations=len(files), material=material, timelapse=mode,
                           primary_probe=primary, orca_error=error, events=len(layers), commands=len(commands), moves=len(moves),
                           arcs=sum(s.split()[0] in ('G2', 'G3') for s in moves),
                           captures=commands.count('TIMELAPSE_TAKE_FRAME'),
                           heaters=sum(s.split()[0] in ('M104', 'M109', 'M140', 'M190') for s in commands),
                           fans=sum(s.startswith('M106 ') for s in commands), orca=json.dumps(layers))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('profiles', type=Path)
    parser.add_argument('--check', type=Path, default=Path('target/release/examples/preset_check'))
    parser.add_argument('--csv', type=Path, required=True)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = list(observations(args))
    with args.csv.open('w', newline='') as stream:
        if rows:
            writer = csv.DictWriter(stream, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    sources = {(r['hook'], r['file']): r['declarations'] for r in rows}
    print(len(sources), 'inactive scripts,', sum(sources.values()), 'declarations,',
          len(rows), 'scenarios,', sum(r['events'] for r in rows), 'layer events,',
          sum(bool(r['orca_error']) for r in rows), 'OrcaSlicer rejections')
