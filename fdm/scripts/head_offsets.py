"""Diagnose IMEX plate vs firmware coordinates in OrcaSlicer v2.5.4 and Rust."""
import argparse
import csv
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import time

from compare_reference import parse


def position(file, dx, dy):
    data = bytearray(Path("fixtures/cube.stl").read_bytes())
    for i in range(84, len(data), 50):
        for offset in (12, 24, 36):
            x, y = struct.unpack_from("<ff", data, i + offset)
            struct.pack_into("<ff", data, i + offset, x + dx, y + dy)
    file.write_bytes(data)


def compare(args, directory, dx, dy, firmware, trial, timings):
    file = directory / "cube.stl"
    position(file, dx, dy)
    profile = dict(layer_height=0.2, initial_layer_print_height=0.2, line_width=0.4,
                   initial_layer_line_width=0.4, outer_wall_line_width=0.4, wall_loops=1,
                   wall_generator="arachne", use_relative_e_distances=0, enable_arc_fitting=0,
                   sparse_infill_density="100%", infill_direction=0, solid_infill_direction=0,
                   top_shell_layers=3, bottom_shell_layers=3, resolution="0.001",
                   skirt_loops=0, elefant_foot_compensation=0, brim_type="no_brim",
                   is_imex=1, imex_firmware_managed_zones=firmware,
                   printable_area=["0x0", "220x0", "220x220", "0x220"],
                   imex_tools_per_gantry=2, imex_gantry_count=1,
                   imex_mode_names=["primary", "mirror"], imex_parallel_mode="mirror",
                   imex_mode_active_tools=["0:P", "0:P,1:M"],
                   imex_mode_gcodes=["SET_PRINT_MODE MODE=PRIMARY", "SET_PRINT_MODE MODE=MIRROR"])
    settings = directory / "settings.json"
    settings.write_text(json.dumps(profile))
    options = []
    for key, value in profile.items():
        sep = "," if key == "printable_area" else ";"
        serialized = sep.join(value) if isinstance(value, list) else str(value)
        options.append("--" + key.replace("_", "-") + "=" + serialized)
    commands = [[args.inspect.resolve(), file, "--profile", settings],
                [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0",
                 "--outputdir", directory, *options, file]]
    out = directory / "plate_1.gcode"
    state = directory / "result.json"
    out.unlink(missing_ok=True)
    state.unlink(missing_ok=True)
    paths = []
    warned = False
    for ref, cmd in enumerate(commands):
        start = time.perf_counter()
        result = subprocess.run(cmd, text=True, cwd=directory, capture_output=True, timeout=60)
        ms = round(1000 * (time.perf_counter() - start), 3)
        status = json.loads(state.read_text())["return_code"] if ref and state.exists() else result.returncode
        # A rejected export is still useful to diagnose coordinates. Record its
        # rejection independently, never count it as a successful slice.
        if status or result.returncode:
            if not (ref and firmware and dx == dy == 0 and status == -102 and result.returncode):
                raise ValueError((cmd, status, result.stdout[-300:], result.stderr[-400:]))
        timings.append([dx, dy, firmware, trial, "orca" if ref else "rust", status, ms])
        if not ref:
            warned = "-102" in result.stderr
        paths.append(parse(out.read_text() if ref else result.stdout, ref))
    rust, orca = paths
    x, y = 10 + dx - firmware * 55, 10 + dy - firmware * 110
    expected = (x + .2, y + .2, x + 7.8, y + 7.8)
    if len(rust) != 10 or len(orca) != 10:
        raise ValueError("Expected ten layers")
    error = max(abs(a - b) for layers in paths for layer in layers
                for a, b in zip(layer.bounds(), expected))
    return dict(dx=dx, dy=dy, firmware=firmware, rust_first=rust[0].bounds(),
                orca_first=orca[0].bounds(), max_error_mm=round(error, 6),
                bounds_match=error <= .011, rust_accepted=True, orca_status=status,
                both_accepted=status == 0, rust_warned=warned, warning_matches=warned == (status == -102))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--timings", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    timings, rows = [], []
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        for trial in range(1, args.repeats + 1):
            values = [compare(args, Path(folder).resolve(), dx, dy, f, trial, timings)
                      for dx, dy in [(50, 110), (0, 0)] for f in [0, 1]]
            if rows and values != rows:
                raise ValueError("Non-deterministic IMEX results")
            rows = values
    if args.timings:
        with args.timings.open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["dx", "dy", "firmware", "trial", "engine", "status", "elapsed_ms"])
            writer.writerows(timings)
    with args.csv.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)
    print("Matching bounds", sum(r["bounds_match"] for r in rows),
          "accepted by both", sum(r["both_accepted"] for r in rows), "of", len(rows))
    if not all(r["bounds_match"] and r["warning_matches"] for r in rows):
        raise SystemExit(1)
