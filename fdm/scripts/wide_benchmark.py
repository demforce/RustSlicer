"""Measure large nozzle perimeters on scaled solid and hollow square samples."""
import argparse
import csv
from itertools import product
from pathlib import Path
import statistics
import subprocess
import tempfile

from compare_reference import parse
from fixtures import write
from reference_suite import reference
from wall_benchmark import filament


def measure(args, nozzle, mode, hollow):
    height = nozzle * .5
    width = round(nozzle * 1.2, 5)
    settings = dict(nozzle_diameter=nozzle, line_width=width, initial_layer_line_width=width,
                    outer_wall_line_width=width, inner_wall_line_width=width,
                    top_surface_line_width=width, sparse_infill_line_width=width,
                    internal_solid_infill_line_width=width, wall_generator=mode,
                    layer_height=height, initial_layer_print_height=height,
                    top_shell_layers=0, bottom_shell_layers=0, sparse_infill_density='0%',
                    filament_diameter=31.22 if nozzle >= 2 else 1.75,
                    min_layer_height=nozzle*.25, max_layer_height=nozzle*.75)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        folder = Path(tmp).resolve()
        fixture = folder / 'sample.stl'
        write(fixture, 0, 20 * nozzle, (6 * nozzle, 14 * nozzle) if hollow else None, 4 * height)
        ref = reference(args.orca.resolve(), fixture, mode, folder, overrides=settings)
        cmd = [args.inspect, fixture, '--center-on-bed']
        for k, v in settings.items():
            cmd.append('--' + k.replace('_', '-') + '=' + str(v))
        output = subprocess.run(cmd, capture_output=True, text=True, timeout=60, check=True)
        rust = parse(output.stdout, False)
    if len(rust) != 4 or len(ref) != 4:
        raise ValueError(f'Unexpected layer count for {settings}')
    lengths = []
    width_error = 0.
    for layers in (rust, ref):
        total = 0.
        for i, layer in enumerate(layers, 1):
            if abs(layer.z - height*i) > .0001:
                raise ValueError(f'Unexpected Z at layer {i}')
            walls = [(w, d) for r, w, d, _ in layer.beads if r == 'Outer wall']
            if not walls:
                raise ValueError('Missing exterior wall')
            width_error = max(width_error, max(abs(w - width) for w, _ in walls))
            total += sum(d for _, d in walls)
        lengths.append(total)
    x, y = (filament(layers, 'Outer wall') for layers in (rust, ref))
    if min(x, y) <= 0:
        raise ValueError('Nonpositive material feed')
    return dict(nozzle_mm=nozzle, generator=mode, hollow=hollow, height_mm=height, width_mm=width,
                layers=len(rust), width_error_mm=width_error, rust_path_mm=lengths[0], orca_path_mm=lengths[1],
                rust_feed_mm=x, orca_feed_mm=y, path_error_pct=100*abs(lengths[0]/lengths[1]-1),
                feed_error_pct=100*abs(x/y-1))


def run(args):
    rows = [measure(args, *case) for case in product(
        (1., 1.2, 1.6, 1.75, 2., 3., 4., 5., 8.), ('classic', 'arachne'), (False, True))]
    with args.csv.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    print('cases', len(rows), 'layers', sum(r['layers'] for r in rows))
    for k in ('width_error_mm', 'path_error_pct', 'feed_error_pct'):
        print(k, 'median', statistics.median(r[k] for r in rows), 'max', max(r[k] for r in rows))
    if any(r['width_error_mm'] > .001 or max(r['path_error_pct'], r['feed_error_pct']) > 2.5 for r in rows):
        raise ValueError('Perimeter outside tolerance')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--csv', type=Path, required=True)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    run(parser.parse_args())
