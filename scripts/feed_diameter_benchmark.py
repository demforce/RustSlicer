"""Compare outer wall piston travel and inferred volume against OrcaSlicer 2.5.4."""
import argparse
import csv
from itertools import product
from math import pi
from pathlib import Path
from statistics import median

from compare_reference import parse
from reference_suite import pair
from wall_benchmark import filament


def measure(args, name, mode, diameter, relative):
    config = dict(filament_diameter=diameter, wall_generator=mode, use_relative_e_distances=relative)
    (rust, orca), _ = pair(args.orca.resolve(), args.inspect, name, config, 1)
    if f'; filament_diameter = {diameter}\n' not in orca:
        raise ValueError(f'Unexpected reference diameter for {config}')
    a, b = parse(rust, False), parse(orca, True)
    if len(a) != 10 or len(b) != 10:
        raise ValueError(f'Unexpected layer count for {name}')
    area = pi * (diameter / 2)**2
    x, y = (filament(layers, 'Outer wall') for layers in (a, b))
    if min(x, y) <= 0 or abs(x / y - 1) > 0.025:
        raise ValueError(f'Unexpected wall feed for {name} {config}: {x} vs {y}')
    return dict(model=name, generator=mode, diameter=diameter, relative=relative, layers=len(a),
                rust_mm=x, orca_mm=y, rust_mm3=x*area, orca_mm3=y*area,
                delta_mm3=abs(x-y)*area, error_percent=abs(x / y - 1)*100)


def run(args):
    rows = [measure(args, *case) for case in product(
        ('cube', 'bracket', 'hole'), ('arachne', 'classic'), (1.75, 25.4, 31.22), (0, 1))]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    for subset in (rows, [r for r in rows if r['diameter'] > 5]):
        errors = [r['error_percent'] for r in subset]
        print('cases', len(errors), 'median %', median(errors), 'max %', max(errors))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    run(parser.parse_args())
