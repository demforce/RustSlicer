"""Interleave repeated tree-support CLI runs with OrcaSlicer 2.5.4."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median
import tempfile

from branch_benchmark import compare
from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import reference
from support_benchmark import BASE
from threemf_benchmark import run
from wall_benchmark import filament


def cases(hybrid=False):
    if hybrid:
        for model in ('tall-arch', 'tall-ledge'):
            yield model, json.loads(Path('examples/hybrid.json').read_text())
        return
    for model, name in [('tall-arch', 'trees'), ('sloping-wall', 'tilt')]:
        options = json.loads(Path('examples', name + '.json').read_text())
        if name == 'tilt':
            options['max_bridge_length'] = 0
        for style in ('organic', 'tree_slim'):
            yield model, options | dict(support_style=style, support_type='tree(auto)',
                                        independent_support_layer_height=0)


def measure(args, folder, model, options):
    profile = folder/'profile.json'
    profile.write_text(json.dumps(options))
    fixture = Path('fixtures', model + '.stl').resolve()
    builds = [('before', args.baseline)] if args.baseline else []
    builds.append(('rust', args.inspect))
    outputs = {}
    elapsed = {key: [] for key, _ in builds}
    elapsed['orca'] = []
    for i in range(args.repeats):
        for key, binary in (reversed(builds) if i % 2 else builds):
            raw, ms = run([binary, fixture, '--profile', profile])
            if raw != outputs.setdefault(key, raw):
                raise ValueError(f'Unstable G-code for {key} {model} {options}')
            elapsed[key].append(ms)
        ref = reference(args.orca, fixture, 'arachne', folder, overrides=options,
                        timings=elapsed['orca'])

    if args.identical and outputs['before'] != outputs['rust']:
        raise ValueError(f'G-code changed for {model} {options}')
    row = dict(model=model, style=options['support_style'], runs=args.repeats)
    for key, times in elapsed.items():
        layers = ref if key == 'orca' else parse(outputs[key], False)
        stats = compare(layers, ref)
        if not stats['roles']:
            raise ValueError(f'Different support layers for {key} {model} {options}')
        row[key + '_ms'] = median(times)
        row[key + '_base_e_mm'] = filament(layers, BASE)
        if key != 'orca':
            row[key + '_layer_error_pct'] = stats['filament_pct']
        print(model, options['support_style'], key, f'median {median(times):.2f} ms',
              f"base E {row[key + '_base_e_mm']:.4f} mm", [round(x, 2) for x in times], flush=True)
    return row


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--hybrid', action='store_true', help='Compare Hybrid under an arch and a ledge')
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--identical', action='store_true', help='Require byte-identical Rust exports')
    parser.add_argument('--repeats', type=int, default=7)
    parser.add_argument('--csv', type=Path)
    args = parser.parse_args()
    if args.identical and not args.baseline:
        parser.error('--identical requires --baseline')
    if args.repeats < 1:
        parser.error('Positive repeats required')
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        rows = [measure(args, Path(tmp).resolve(), model, opts) for model, opts in cases(args.hybrid)]
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
