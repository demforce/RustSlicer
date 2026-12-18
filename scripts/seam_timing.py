"""Measure job preparation on preloaded meshes and verify complete seam exports."""
import argparse
import csv
from hashlib import sha256
import os
from pathlib import Path
from statistics import median
import subprocess
import tempfile

# Each batch starts a fresh process. Include first-use costs in the mean.
BATCHES = {
    'arch-0': 16, 'arch-30': 16, 'tall-arch': 8,
    'hole': 16, 'octagon': 12, 'tube': 3, 'blind': 3, 'bushing': 3,
    'long-tube': 1, 'fluted': 1,
}


def command(args, threads):
    env = os.environ | dict(RAYON_NUM_THREADS=str(threads))
    result = subprocess.run(args, env=env, capture_output=True)
    if result.returncode:
        raise ValueError(f"{args} failed: {result.stderr.decode()}")
    return result.stdout


def check(old, new, model, generators):
    # Compare complete exports, including inter-layer travel and E.
    # This runs outside the timing loop.
    digest = sha256()
    for generator in generators:
        for mode in ('aligned', 'aligned_back', 'nearest'):
            args = [model, '--profile', 'examples/seams.json',
                    '--wall-generator', generator, '--seam-position', mode]
            reference = command([old/'inspect', *args], 1)
            if not reference.startswith(b'; SIMULATION ONLY') or b';TYPE:Outer wall' not in reference:
                raise ValueError(f'Missing outer wall in {model}')
            digest.update(reference)
            for threads in (1, 4):
                if command([new/'inspect', *args], threads) != reference:
                    raise ValueError(f'G-code changed for {model} {generator} {mode} {threads=}')
    return digest.hexdigest()


def measure(examples, model, batch, threads):
    line = command([examples/'bench', model, 'seams', str(batch)], threads).decode()
    numbers = line.split()
    if numbers[-3] != 'us/run' or numbers[-1] != 'KiB':
        raise ValueError(line)
    return float(numbers[-4]), int(numbers[-2])


def models(frames):
    if not frames:
        for name, batch in BATCHES.items():
            yield Path('fixtures', name+'.stl'), batch
        return

    from fixtures import save
    from thin_frame_benchmark import frame
    with tempfile.TemporaryDirectory() as tmp:
        for width in (8, 14):
            for thickness in (.30, .50, .60):
                for angle in (0, 30):
                    path = Path(tmp, f'frame-{width}x8-{thickness:.2f}-{angle}.stl')
                    save(path, frame(thickness, width, angle))
                    yield path, 16


def series(args, generators):
    for path, batch in models(args.frames):
        digest = check(args.baseline, args.examples, path, generators)
        times = [[], []]
        memory = [[], []]
        versions = [args.baseline, args.examples]
        for i in range(args.repeats):
            for j in ((0, 1) if i % 2 == 0 else (1, 0)):
                us, kib = measure(versions[j], path, batch, args.threads)
                times[j].append(us)
                memory[j].append(kib)
        before, now = map(median, times)
        old_peak, peak = map(median, memory)
        yield dict(model=path.stem, samples=args.repeats, jobs_per_sample=batch, threads=args.threads,
                   before_us=before, current_us=now, reduction_pct=round(100*(1-now/before), 2),
                   before_rss_kib=old_peak, current_rss_kib=peak, gcode_sha256=digest)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline', required=True, type=Path, help='Previous directory with bench and inspect')
    parser.add_argument('--examples', type=Path, default=Path('target/release/examples'))
    parser.add_argument('--threads', type=int, default=1)
    parser.add_argument('--repeats', type=int, default=9)
    parser.add_argument('--csv', type=Path)
    parser.add_argument('--frames', action='store_true', help='Use single-bead Arachne frames')
    args = parser.parse_args()
    if args.repeats < 1 or args.threads < 1:
        parser.error('Expected positive repeats and threads')
    rows = []
    print('model before_us current_us reduction_pct before_rss_kib current_rss_kib')
    generators = ('arachne',) if args.frames else ('classic', 'arachne')
    for row in series(args, generators):
        rows.append(row)
        print(*(row[k] for k in ('model', 'before_us', 'current_us', 'reduction_pct',
                                 'before_rss_kib', 'current_rss_kib')), flush=True)
    if args.csv:
        with args.csv.open('w', newline='') as stream:
            out = csv.DictWriter(stream, fieldnames=rows[0])
            out.writeheader()
            out.writerows(rows)
    print(f'{len(rows)*3*len(generators)} identical exports with both one and four workers')
