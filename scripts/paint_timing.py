"""Measure the end-to-end CLI cost of painting a moving stripe on a prism."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import save, square_faces
from split_paint_benchmark import split_codes
from paint_benchmark import annotation, stripe
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from wall_benchmark import seam


def measure(orca, inspect, folder, height, enable, brush, strict):
    base = json.loads(Path('examples/seams.json').read_text())
    model, fixture, labels = (folder/name for name in ('stripe.stl', 'paint.3mf', 'paint.json'))
    faces = [[(x, y, z*height/2) for x, y, z in face] for face in stripe(2)]
    if brush:
        faces = square_faces(-4, 4, height=height)
    save(model, faces)
    marks = {4: 4, 5: 4}
    if brush and enable:
        edit_ms = []
        cmd = [brush, model, f'--enforce=-1,0,1,{height},0.5,1,2']
        original = subprocess.check_output(cmd)
        for _ in range(7):
            t = time.perf_counter()
            result = subprocess.check_output(cmd)
            edit_ms.append((time.perf_counter()-t)*1000)
            if result != original:
                raise ValueError('Unstable brush output')
        labels.write_bytes(original)
        digits = json.loads(original)['paint_seam']
        marks = split_codes(digits, len(faces))
        print(f'split_digits={len(digits)} median_paint_cli_ms={median(edit_ms):.3f}', flush=True)
    else:
        labels.write_text(annotation(faces, marks))
    project(fixture, faces, [], 0, paint=marks if enable else None)
    cli = [inspect, model, '--profile', 'examples/seams.json', '--position-x=100', '--position-y=100']
    if enable:
        cli += ['--seam-paint', labels]

    def run():
        t = time.perf_counter()
        code = subprocess.run(cli, check=True, capture_output=True, text=True).stdout
        return code, (time.perf_counter()-t)*1000

    # Discard one warm-up per CLI. Check byte stability on every Rust run.
    reference(orca, fixture, 'arachne', folder, overrides=base)
    code, _ = run()
    rust_ms, orca_ms = [], []
    for _ in range(7):
        ref = reference(orca, fixture, 'arachne', folder, overrides=base, timings=orca_ms)
        for _ in range(3):
            result, elapsed = run()
            rust_ms.append(elapsed)
            if result != code:
                raise ValueError('Rust output changed between runs')
    rust = parse(code, False)
    n = 5*height
    if len(rust) != n or len(ref) != n:
        raise ValueError(f'Expected {n} layers')
    errors, _ = compare(rust, ref, False)
    if enable:
        for layer in rust:
            x, y = seam(layer)
            hi = (layer.z-.1)*2/height
            radius = .5 if brush else 1.
            if abs(x-(hi-1)) > radius+.001 or abs(y+3.8) > .001:
                raise ValueError(f'Seam outside painted stripe on Z={layer.z}')
    print(f'layers={n} paint={enable} median_cli_ms rust={median(rust_ms):.3f} '
          f'orca={median(orca_ms):.3f} starts_within_2um={sum(x <= .002 for x in errors)}/{len(errors)} '
          f'max_delta_mm={max(errors):.6f}', flush=True)
    if max(errors) > .002 and (not brush or strict):
        raise ValueError('Seam differs from reference by more than 0.002 mm')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('orca', type=Path)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--split', action='store_true', help='Use a circular stroke across two source facets')
    parser.add_argument('--paint', type=Path, default=Path('target/release/examples/paint'))
    parser.add_argument('--strict', action='store_true', help='Require 0.002 mm even for split paint')
    args = parser.parse_args()
    check_version(args.orca.resolve())
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        for height in (2, 100):
            for enable in (False, True):
                measure(args.orca.resolve(), args.inspect, Path(tmp).resolve(), height, enable, args.paint if args.split else None, args.strict)
