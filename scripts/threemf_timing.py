"""Measure geometry import separately from end-to-end painted 3MF simulation."""
import argparse
import json
from pathlib import Path
from statistics import median
import struct
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import parse
from fixtures import save, square_faces
from precise_seam_benchmark import project
from reference_suite import reference
from seam_benchmark import compare
from split_paint_benchmark import split_codes
from threemf_benchmark import export, run


def load_time(bench, path, repeats):
    cmd = [bench, path, 'load', str(repeats)]
    values = [subprocess.check_output(cmd, text=True).split() for _ in range(5)]
    return median(float(v[-4]) for v in values)/1000, median(int(v[-2]) for v in values)


def timing(args, folder):
    dense = Path('fixtures/dense.stl').resolve()
    mesh = export(args.orca, folder, dense)
    print('dense faces', struct.unpack_from('<I', dense.read_bytes(), 80)[0])
    for src in dense, mesh:
        ms, peak = load_time(args.bench, src, 3)
        print(f'{src.suffix} bytes={src.stat().st_size} mean_load_ms={ms:.3f} peak_kib={peak}', flush=True)
    stl = folder/'part.stl'
    fixture = folder/'part.3mf'
    profile = Path('examples/seams.json')
    opts = json.loads(profile.read_text())
    for height in (2, 100):
        faces = square_faces(-4, 4, height=height)
        save(stl, faces)
        data = subprocess.check_output([args.paint, stl, f'--enforce=-1,0,1,{height},0.5,1,2'])
        paint = split_codes(json.loads(data)['paint_seam'], len(faces))
        project(fixture, faces, [], 0, paint=paint)
        exported = export(args.orca, folder, fixture)
        load, _ = load_time(args.bench, exported, 50)
        cmd = [args.inspect, exported, '--profile', profile]
        saved, _ = run(cmd)
        reference(args.orca, exported, 'arachne', folder, overrides=opts)
        rust_ms, other = [], []
        for _ in range(7):
            ref = reference(args.orca, exported, 'arachne', folder, overrides=opts, timings=other)
            for _ in range(3):
                result, elapsed = run(cmd)
                if result != saved:
                    raise ValueError('Unstable simulation output')
                rust_ms.append(elapsed)
        errors, _ = compare(parse(saved, False), ref, False)
        if len(errors) != height*5 or max(errors) > .002:
            raise ValueError(f'Unexpected seam result on {height} mm prism')
        print(f'layers={len(errors)} mean_load_ms={load:.3f} median_rust_ms={median(rust_ms):.3f} '
              f'median_orca_ms={median(other):.3f} max_mm={max(errors):.6f}', flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('orca', type=Path)
    p.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    p.add_argument('--paint', type=Path, default=Path('target/release/examples/paint'))
    p.add_argument('--bench', type=Path, default=Path('target/release/examples/bench'))
    args = p.parse_args()
    args.orca = args.orca.resolve()
    check_version(args.orca)
    with tempfile.TemporaryDirectory(dir='fixtures') as tmp:
        timing(args, Path(tmp).resolve())
