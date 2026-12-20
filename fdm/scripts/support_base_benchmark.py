"""Measure support and interface paths separately across the six base patterns."""
import argparse
import csv
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import pair
from support_benchmark import BASE, CONTACT
from wall_benchmark import filament, metrics

PATTERNS = ('default', 'rectilinear', 'rectilinear-grid', 'honeycomb', 'hollow', 'lightning')
MODELS = [('arch-0', 'snug'), ('arch-0', 'grid'), ('tall-arch', 'organic'),
          ('tall-arch', 'tree_slim'), ('tall-arch', 'tree_strong'), ('shelf', 'tree_hybrid')]


def cases():
    for model, style in MODELS:
        for pattern in PATTERNS:
            yield model, style, pattern, {}
    for model in ['arch-0', 'arch-30', 'cantilever']:
        for angle in [30, 90]:
            yield model, 'snug', 'honeycomb', dict(support_angle=angle)
    for spacing in [1, 4]:
        for pattern in ['lightning', 'honeycomb']:
            yield 'shelf', 'tree_hybrid', pattern, dict(support_base_pattern_spacing=spacing)


def measure(orca, inspect, model, style, pattern, extra, repeats):
    tree = style not in ('snug', 'grid')
    settings = dict(enable_support=1, support_type='tree(auto)' if tree else 'normal(auto)',
                    support_style=style, support_base_pattern=pattern,
                    independent_support_layer_height=0) | extra
    code, times = pair(orca, inspect, model, settings, repeats)
    datasets = [parse(data, bool(i)) for i, data in enumerate(code)]
    if [round(l.z, 5) for l in datasets[0]] != [round(l.z, 5) for l in datasets[1]]:
        raise ValueError(f'Layer heights differ for {settings}')
    row = dict(model=model, style=style, pattern=pattern, angle=extra.get('support_angle', 0),
               spacing=extra.get('support_base_pattern_spacing', 2.5))
    for role, key in [(BASE, 'base'), (CONTACT, 'interface')]:
        masks = []
        for layers, engine in zip(datasets, ['rust', 'orca']):
            mask = [i for i, layer in enumerate(layers) if role in layer.roles]
            masks.append(mask)
            prefix = f'{key}_{engine}_'
            row[prefix+'layers'] = len(mask)
            row[prefix+'length'] = metrics(layers, role)[1] if mask else 0
            row[prefix+'filament'] = filament(layers, role)
        row[key+'_same_layers'] = masks[0] == masks[1]
        a, b = [row[f'{key}_{engine}_filament'] for engine in ['rust', 'orca']]
        if not b or not a:
            raise ValueError(f'No {role} for {model} {settings}')
        row[key+'_error_pct'] = 100*(a/b-1)
    row['rust_ms'], row['orca_ms'] = times
    return row


def run(args):
    check_version(args.orca.resolve())
    rows = []
    for case in cases():
        row = measure(args.orca.resolve(), args.inspect.resolve(), *case, args.repeats)
        rows.append(row)
        print(*case, f"base {row['base_error_pct']:+.2f}% contact {row['interface_error_pct']:+.2f}%")
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    for key in ['base', 'interface']:
        errors = [abs(r[key+'_error_pct']) for r in rows]
        print(key, 'same layers', sum(r[key+'_same_layers'] for r in rows), '/', len(rows),
              'within 10%', sum(e <= 10 for e in errors),
              f'median {median(errors):.3f}% maximum {max(errors):.3f}%')
    if args.strict:
        for row in rows:
            if not row['base_same_layers'] or not row['interface_same_layers']:
                raise ValueError(f"Different layer sets: {row}")
            if row['style'] in ('snug', 'grid') and abs(row['base_error_pct']) > 5:
                raise ValueError(f"Normal support base filament error over 5%: {row}")


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--repeats', type=int, default=1)
    parser.add_argument('--strict', action='store_true')
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('Expected at least one repetition')
    run(args)
