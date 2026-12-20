"""Compare open Arachne wall endpoints, travels and retractions on ten-layer prisms."""
import argparse
from itertools import product
import json
import math
from pathlib import Path
import re
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from export_benchmark import run_rust, travel_profile, write_csv
from fixtures import loft, save
from reference_suite import reference
from taper_benchmark import rib
from travel_benchmark import events


def cases():
    angles = (0, 30, 75, 88, 88.75, 89, 89.5, 90, 92, 135, 180, 239, 270, 307)
    for (a, b), angle, detect in product(((.3, .3), (.5, .5), (.2, .58), (.58, .2)), angles, (0, 1)):
        yield 'orientation', rib(a, b, 15, angle, 0)[0], dict(detect_overhang_wall=detect), a, b, 15, angle
    for span, angle, precise in product((1, 2, 5, 30), (0, 75, 83, 87, 89, 90), (0, 1)):
        yield 'length', rib(.3, .3, span, angle, 0)[0], dict(precise_outer_wall=precise), .3, .3, span, angle
    for relative, z, seam in product((0, 1), (0, 10, 120), ('nearest', 'aligned')):
        options = dict(travel_speed_z=z, use_relative_e_distances=relative, seam_position=seam, wall_loops=3)
        if relative:
            options['layer_change_gcode'] = 'G92 E0'
        yield 'travel', rib(.3, .3, 15, 0, 0)[0], options, .3, .3, 15, 0

    # Extend one cap over air at the sixth layer. A 0.04 mm ramp avoids
    # zero-area triangles, with neither sampling plane on the ramp.
    def plane(lo, hi, z):
        return [(lo, 14.85, z), (hi, 14.85, z), (hi, 15.15, z), (lo, 15.15, z)]

    for side, lo, hi in [('left', 10, 20), ('right', 15, 25)]:
        faces = loft([plane(lo, hi, 0), plane(lo, hi, .98), plane(10, 25, 1.02), plane(10, 25, 2)], (17, 15))
        yield side, faces, {}, .3, .3, 15, 0


def paths(text, upstream):
    layers = parse(text, upstream, record_travel=True)
    pulls, terminal = events(text, upstream, 0)
    if len(layers) != 10 or not terminal or any(not l.segments for l in layers):
        raise ValueError('Missing layer, wall or terminal retraction')
    if any(not l.roles <= {'Outer wall', 'Overhang wall'} for l in layers):
        raise ValueError('Unexpected role on a single-bead wall')
    ends = [(l.segments[0][0], l.segments[-1][1]) for l in layers]
    pull_layers = [p.layer for p in pulls]
    # Keep both ends of each first-layer travel. A change of brim winding
    # can move a start without materially changing total travel distance.
    points = [point for segment in layers[0].travel_segments for point in segment]
    return ends, pull_layers, [l.travel for l in layers], [l.beads[0][0] for l in layers], points


def compare(args, fixture, folder, options):
    common, cfg = travel_profile('disable', 1)
    # Match the CLI's automatic placement. On very small parts the
    # upstream default generates a brim, adding unrelated first-layer moves.
    # Automatic brim width also depends on the maximum configured
    # printing speed, including roles absent on these thin prisms.
    options = dict(brim_type=args.brim, travel_speed_z=0, sparse_infill_speed=100,
                   inner_wall_speed=60, support_speed=80, gap_infill_speed=30) | options
    override = common | options | dict(machine_start_gcode='; simulation', machine_end_gcode='; simulation')
    if args.high_precision:
        override['high_precision_gcode'] = 1
    if args.match_precision:
        cfg['high_precision_gcode'] = int(args.high_precision)
    ref = reference(args.orca.resolve(), fixture, 'arachne', folder, raw=True, overrides=override)
    expected, pulls, travels, starts, targets = paths(ref, True)
    seconds = json.loads((folder/'plate_1.statistics.json').read_text())['summary']['time']
    row = dict(brim=args.brim, high_precision=int(args.high_precision),
               orca_pulls=json.dumps(pulls), orca_travel_mm=sum(travels),
               orca_s=seconds, orca_ends=json.dumps(expected))
    if args.match_precision:
        row['rust_xy_digits'] = 4 if args.high_precision else 3
    for label, binary in [('previous', args.previous), ('rust', args.inspect)]:
        if not binary:
            continue
        run = run_rust(argparse.Namespace(inspect=binary), fixture, folder, cfg | options, '--arrange=1')
        if run.returncode or 'Chiavi senza effetto' in run.stderr:
            raise ValueError(run.stderr)
        time = float(re.search(r'Durata stimata \[s\] = (\S+)', run.stderr)[1])
        actual, layers, distances, roles, points = paths(run.stdout, False)
        error = [max(math.dist(a, b) for a, b in zip(x, y)) for x, y in zip(expected, actual)]
        travel_error = max(abs(a-b) for a, b in zip(travels, distances))
        passed = max(error) <= .002 and layers == pulls and travel_error <= .002 and roles == starts
        point_error = max((math.dist(a, b) for a, b in zip(targets, points)), default=0.)
        same_count = len(points) == len(targets)
        if args.high_precision or args.match_precision:
            passed = passed and same_count and point_error <= .002
        stats = dict(first_travel_error_mm=point_error if same_count else None,
                     pulls=json.dumps(layers), travel_mm=sum(distances), seconds=time,
                     time_error_pct=100*(time/seconds-1), max_travel_error_mm=travel_error,
                     max_end_error_mm=max(error), matching_layers=sum(e <= .002 for e in error),
                     ends=json.dumps(actual), passed=int(passed))
        row.update({label+'_'+key: value for key, value in stats.items()})
    return row


def measure(args):
    for case, faces, options, start, end, length, angle in cases():
        with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
            folder = Path(tmp).resolve()
            fixture = folder/'part.stl'
            save(fixture, faces)
            yield dict(case=case, a=start, b=end, length=length, angle=angle, options=json.dumps(options),
                       **compare(args, fixture, folder, options))


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('orca', type=Path)
    cli.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    cli.add_argument('--previous', type=Path, help='inspect binary from the baseline')
    cli.add_argument('--csv', type=Path, required=True)
    cli.add_argument('--brim', choices=['no_brim', 'auto_brim'], default='no_brim')
    cli.add_argument('--high-precision', action='store_true',
                     help='Use four XY decimals in OrcaSlicer and also check every first-layer travel endpoint')
    cli.add_argument('--match-precision', action='store_true',
                     help='Use the same XY precision in both slicers and check first-layer travel endpoints')
    cli.add_argument('--strict', action='store_true')
    args = cli.parse_args()
    check_version(args.orca.resolve())
    rows = list(measure(args))
    write_csv(args.csv, rows)
    for label in (['previous', 'rust'] if args.previous else ['rust']):
        passed = sum(r[label+'_passed'] for r in rows)
        matches = sum(r[label+'_matching_layers'] for r in rows)
        times = [abs(r[label+'_time_error_pct']) for r in rows]
        print(label, f'{passed}/{len(rows)} cases, {matches}/{len(rows)*10} layers with matching endpoints,',
              f'absolute time error (%) median {median(times):.3f} max {max(times):.3f}')
    if args.strict and passed != len(rows):
        raise SystemExit(1)
