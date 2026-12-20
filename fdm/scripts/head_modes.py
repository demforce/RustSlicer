"""Replay the IMEX modes in the nine official Xplorer presets, offline."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("profiles", type=Path, help="OrcaSlicer resources/profiles")
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--timings", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    exe = args.orca.resolve()
    rows, times = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        version = subprocess.run([exe, "--help"], cwd=folder, text=True, capture_output=True)
        if "OrcaSlicer-2.5.4" not in version.stdout + version.stderr:
            raise ValueError("Expected OrcaSlicer v2.5.4")
        fixture = Path("fixtures/cube.stl").resolve()
        for path in sorted((args.profiles / "Vivedino/machine").glob("Xplorer *.json")):
            config = json.loads(path.read_text())
            if not config.get("is_imex"):
                continue
            # Use the complete resolved machine in Rust. Pass only the IMEX
            # settings to Orca's CLI to isolate the mode script and variables.
            options = []
            for key, value in config.items():
                if key == "is_imex" or key.startswith("imex_"):
                    s = ";".join(value) if isinstance(value, list) else value
                    options.append("--" + key.replace("_", "-") + "=" + s)
            start = "M117 {imex_mode} {imex_mode_index}"
            for index, name in enumerate(config["imex_mode_names"]):
                a = [args.inspect, fixture, "--center-on-bed", "--preset-vendor", args.profiles/"Vivedino.json",
                     "--printer-settings-id", config["name"], "--imex-parallel-mode", name,
                     "--machine-start-gcode", start]
                b = [exe, "--slice", "0", "--arrange", "0", "--orient", "0", "--use-relative-e-distances=0",
                     *options, "--imex-parallel-mode="+name, "--machine-start-gcode="+start,
                     "--outputdir", folder, fixture]
                output = folder / "plate_1.gcode"
                output.unlink(missing_ok=True)
                values, elapsed = [], []
                for ref, cmd in enumerate([a, b]):
                    t = time.perf_counter()
                    result = subprocess.run(cmd, text=True, capture_output=True, cwd=folder if ref else None, timeout=60)
                    elapsed.append(round(1000 * (time.perf_counter()-t), 3))
                    if result.returncode:
                        raise ValueError((path, name, result.stdout[-240:], result.stderr[-400:]))
                    code = output.read_text() if ref else result.stdout
                    values.append([line for line in code.splitlines() if line.startswith(("SET_PRINT_MODE ", "M117 "))])
                    if not ref and (";TYPE:Outer wall" not in code or ";LAYER:0" not in code):
                        raise ValueError("No toolpaths")
                expected = [config["imex_mode_gcodes"][index], f"M117 {name} {index}"]
                rows.append([config["name"], name, index, *values, values[0] == values[1] == expected])
                times.append([config["name"], name, *elapsed])
    with args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["printer", "mode", "index", "rust", "orca", "passed"])
        writer.writerows(rows)
    if args.timings:
        with args.timings.open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["printer", "mode", "rust_ms", "orca_ms"])
            writer.writerows(times)
    print(len(rows), "modes,", sum(r[-1] for r in rows), "matches")
    if len(rows) != 39 or not all(row[-1] for row in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
