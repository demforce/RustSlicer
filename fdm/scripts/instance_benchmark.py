"""Measure explicit multi-object simulations against a local OrcaSlicer v2.5.4."""
import argparse
import csv
import json
from pathlib import Path
import statistics
import struct
import subprocess
import tempfile
import time

from compare_reference import parse


def translated_cube(path, dx):
    data = bytearray(Path("fixtures/cube.stl").read_bytes())
    for i in range(84, len(data), 50):
        for offset in (12, 24, 36):
            x, = struct.unpack_from("<f", data, i + offset)
            struct.pack_into("<f", data, i + offset, x + dx)
    path.write_bytes(data)


def commands(directory, args, count, step, profile):
    files = [directory / f"part{i}.stl" for i in range(count)]
    for i, file in enumerate(files):
        translated_cube(file, i * step)
    manifest = directory / "plate.json"
    manifest.write_text(json.dumps({
        "objects": [{"file": str(file), "position": [0, 0]} for file in files],
        "profile": profile
    }))
    options = ["--" + k.replace("_", "-") + "=" + str(v) for k, v in profile.items()]
    return ([args.plate.resolve(), manifest],
            [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0",
             "--outputdir", directory, *options, *files])


def summarize(text, reference):
    layers = parse(text, reference, include_adhesion=True)
    changes = [int(line.split()[-1]) for line in text.splitlines() if line.startswith("M117 next ")]
    def total(role, index):
        return sum(bead[index] for layer in layers for bead in layer.beads if bead[0] == role)
    return {
        "layers": len(layers), "changes": changes,
        "outer_mm": round(total("Outer wall", 2), 5),
        "outer_e": round(total("Outer wall", 3), 5),
        "brim_mm": round(total("Brim", 2), 5),
        "z": [round(l.z, 4) for l in layers],
        "bounds": [l.bounds() for l in layers],
    }


def run(args, folder, count, step, sequence, brim, combine, reset):
    profile = dict(layer_height="0.2", initial_layer_print_height="0.2", line_width="0.4",
                   initial_layer_line_width="0.4", outer_wall_line_width="0.4", wall_loops=1,
                   wall_generator="arachne", sparse_infill_density="100%", infill_direction=0,
                   solid_infill_direction=0, top_shell_layers=3, bottom_shell_layers=3,
                   use_relative_e_distances=0, resolution="0.001", enable_arc_fitting=0,
                   skirt_loops=0, elefant_foot_compensation=0, brim_object_gap="0",
                   print_sequence=sequence, combine_brims=combine, brim_width=str(brim),
                   brim_type="outer_only" if brim else "no_brim",
                   printing_by_object_gcode="M117 next {current_object_idx}" + ("\nG92 E0" if reset else ""))
    result = []
    for ref, cmd in enumerate(commands(folder, args, count, step, profile)):
        times = []
        previous = None
        out = folder / "plate_1.gcode"
        for _ in range(args.repeats):
            out.unlink(missing_ok=True)
            start = time.perf_counter()
            r = subprocess.run(cmd, cwd=folder, text=True, capture_output=True, timeout=60)
            times.append((time.perf_counter() - start) * 1000)
            if r.returncode or (not ref and "Opzioni inattive" in r.stderr):
                raise ValueError((cmd, r.stdout[-300:], r.stderr[-500:]))
            text = out.read_text() if ref else r.stdout
            data = summarize(text, ref)
            if previous is not None and data != previous:
                raise ValueError("Non-deterministic geometry")
            previous = data
        result.append(data)
        elapsed_ms = round(statistics.median(times), 2)
        args.timings.append([count, step, sequence, brim, combine, reset, "orca" if ref else "rust", elapsed_ms])
    a, b = result
    expected = list(range(1, count)) if sequence == "by object" else []
    bbox_error = max(abs(x-y) for ra, rb in zip(a["bounds"], b["bounds"]) for x, y in zip(ra, rb))
    ok = (a["z"] == b["z"] and a["layers"] == 10 * (count if expected else 1)
          and a["changes"] == b["changes"] == expected and bbox_error <= .011
          and abs(a["outer_mm"] - b["outer_mm"]) <= .025 * b["outer_mm"]
          and abs(a["outer_e"] - b["outer_e"]) <= .025 * b["outer_e"]
          and abs(a["brim_mm"] - b["brim_mm"]) <= .01 * b["brim_mm"]
          and (a["brim_mm"] > 0) == (b["brim_mm"] > 0) == bool(brim))
    return dict(count=count, step=step, sequence=sequence, brim=brim, combine=combine, reset=reset,
                rust_layers=a["layers"], orca_layers=b["layers"], rust_changes=a["changes"],
                orca_changes=b["changes"], max_xy_error=round(bbox_error, 5),
                rust_wall=a["outer_mm"], orca_wall=b["outer_mm"], rust_e=a["outer_e"], orca_e=b["outer_e"],
                rust_brim=a["brim_mm"], orca_brim=b["brim_mm"], passed=ok)


def clearance_check(folder, args):
    rows = []
    for nozzle, step, expected in [(2.5, 11, False), (2.5, 12, True), (2.5, 15, True),
                                   (1, 39, False), (1, 47, False), (1, 48, True), (1, 49, True)]:
        cfg = dict(print_sequence="by object", nozzle_height=nozzle, extruder_clearance_radius=40,
                   skirt_loops=0, use_relative_e_distances=0)
        accepted = []
        for ref, cmd in enumerate(commands(folder, args, 2, step, cfg)):
            (folder / "plate_1.gcode").unlink(missing_ok=True)
            result = subprocess.run(cmd, cwd=folder, text=True, capture_output=True, timeout=60)
            if result.returncode:
                message = "too close to others" if ref else "Distanza insufficiente"
                if message not in result.stdout + result.stderr:
                    raise ValueError(f"Unexpected rejection: {result.stderr}")
            accepted.append(result.returncode == 0)
        rows.append(dict(nozzle_height=nozzle, gap_mm=step-8, rust=accepted[0], orca=accepted[1],
                         passed=accepted[0] == accepted[1] == expected))
    with args.clearances.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    if not all(r["passed"] for r in rows):
        raise SystemExit("Unexpected clearance result")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--plate", type=Path, default=Path("target/release/examples/plate"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--timings", type=Path)
    parser.add_argument("--clearances", type=Path)
    args = parser.parse_args()
    times = args.timings
    args.timings = []
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        version = subprocess.run([args.orca.resolve(), "--help"], cwd=folder, text=True, capture_output=True)
        if "OrcaSlicer-2.5.4" not in version.stdout + version.stderr:
            raise ValueError("Expected OrcaSlicer v2.5.4")
        if args.clearances:
            clearance_check(folder, args)
        rows = []
        for sequence in ["by layer", "by object"]:
            for n, step, brim, combine in [(2, 40, 0, 0), (3, 40, 0, 1), (2, 40, 2, 0), (3, 40, 2, 1),
                                            (2, 12, 3, 0), (2, 12, 3, 1)]:
                if sequence == "by object" and step == 12:
                    continue  # Overlapping sequential adhesion is rejected by Rust.
                row = run(args, folder, n, step, sequence, brim, combine, int(n == 3))
                print(row, flush=True)
                rows.append(row)
    with args.csv.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)
    if times:
        with times.open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["count", "step", "sequence", "brim", "combine", "reset", "engine", "cli_ms"])
            writer.writerows(args.timings)
    split, joined = [r for r in rows if r["step"] == 12]
    if not all(split[k] > joined[k] for k in ("rust_brim", "orca_brim")):
        raise SystemExit("Unexpected effect of combining brims")
    if not all(r["passed"] for r in rows):
        raise SystemExit("One or more geometry or sequence comparisons failed")


if __name__ == "__main__":
    main()
