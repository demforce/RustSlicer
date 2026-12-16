"""Repeatable, end-to-end CLI timings. Include import, slicing and export."""
import argparse
import pathlib
import statistics
import subprocess
import sys
import tempfile
import time

from compare_reference import compare, summary

ROOT = pathlib.Path(__file__).resolve().parents[1]


# First-layer envelope of the outer bead centreline (mm), with the
# standard profile. These are Rust baselines, independent of Orca's defaults.
EXPECTED = {
    "cube": (10, 7.6, 7.6), "hole": (10, 7.6, 7.6),
    "thin-wall": (10, 7.7, 7.7), "gear": (20, 19.466, 19.466),
    "cylinder": (20, 19.579, 19.579), "islands": (20, 44.6, 19.6)
}


def measure(command, cwd, output, repeats):
    elapsed = []
    for _ in range(repeats):
        start = time.perf_counter()
        with output.open("wb") as stream:
            subprocess.run(command, cwd=cwd, stdout=stream, check=True)
        elapsed.append(1000 * (time.perf_counter() - start))
    return statistics.median(elapsed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--orca", type=pathlib.Path, help="OrcaSlicer 2.5.4 CLI")
    parser.add_argument("--repeat", type=int, default=3)
    args = parser.parse_args()
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    subprocess.run(["cargo", "build", "--release", "--locked", "--example", "inspect"], cwd=ROOT, check=True)
    binary = ROOT / "target/release/examples/inspect"
    with tempfile.TemporaryDirectory() as tmp:
        folder = pathlib.Path(tmp)
        subprocess.run([sys.executable, ROOT / "scripts/fixtures.py", folder], check=True)
        print("model Rust_ms layers xy_mm [Orca_ms layers xy_mm]")
        for model in sorted(folder.glob("*.stl")):
            rust = folder / "rust.gcode"
            ms = measure([binary, model], folder, rust, args.repeat)
            n, size = summary(rust.read_text(), False)
            expected = EXPECTED[model.stem]
            if n != expected[0] or any(abs(x-y) > 0.001 for x,y in zip(size, expected[1:])):
                raise ValueError(f"{model.name}: {(n, *size)} vs {expected}")
            row = f"{model.stem} {ms:.1f} {n} {size}"
            if args.orca:
                command = [args.orca.resolve(), "--slice", "0", "--export-statistics",
                           "--outputdir", folder, "--layer-height=0.2",
                           "--initial-layer-print-height=0.2", "--outer-wall-line-width=0.4",
                           "--use-relative-e-distances=0", model]
                ref = folder / "plate_1.gcode"
                ref.unlink(missing_ok=True)
                ms = measure(command, folder, folder / "orca.log", args.repeat)
                count, extent = summary(ref.read_text(), True)
                errors = compare(rust.read_text(), ref.read_text())
                if count != n or max(errors) > 0.0100001:
                    raise ValueError(f"{model.name}: {n} vs {count} layers, XY error {max(errors)}")
                row += f" {ms:.1f} {count} {extent}"
            print(row, flush=True)


if __name__ == "__main__":
    main()
