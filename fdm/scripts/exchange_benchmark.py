"""Check WipeTower2 transport moves against real two-material OrcaSlicer exports."""
import argparse
import csv
import json
from math import pi
from pathlib import Path
import re
import tempfile

from thermal_benchmark import check_version, run_orca, rust


def scenarios():
    yield "default", {}
    yield "no_cooling", dict(filament_cooling_moves=0)
    yield "one", dict(filament_cooling_moves=1, filament_toolchange_delay=1.75)
    yield "twenty", dict(filament_cooling_moves=20, filament_cooling_initial_speed=6,
                         filament_cooling_final_speed=4)
    yield "tube", dict(cooling_tube_retraction=84, cooling_tube_length=8,
                       parking_pos_retraction=94, extra_loading_move=1.5)
    yield "stamp", dict(filament_cooling_moves=2, filament_toolchange_delay=3.5,
                        filament_stamping_distance=6, filament_stamping_loading_speed=10)
    yield "three", dict(filament_cooling_moves=3, filament_stamping_distance=4,
                        filament_stamping_loading_speed=20, filament_cooling_initial_speed=3.1)
    yield "fast", dict(filament_loading_speed=40, filament_loading_speed_start=4,
                       filament_unloading_speed=100, filament_unloading_speed_start=120)
    yield "no_park_move", dict(parking_pos_retraction=94, extra_loading_move=-6)
    yield "no_tube", dict(cooling_tube_retraction=0, cooling_tube_length=0)
    yield "short_curve", dict(filament_ramming_parameters="105 100 8.5 9.5| 0 8.5 1 9.5")
    yield "disabled", dict(enable_filament_ramming=0)


def segments(text):
    # Skip the terminal unload which has no following material.
    for block in text.split("; CP TOOLCHANGE START\n")[1:]:
        block = block.split("; CP TOOLCHANGE END", 1)[0]
        if re.search(r"^T[01]$", block, re.M):
            yield block


def read(block):
    moves = []
    x = feed = volume = 0.
    stage = None
    for line in block.splitlines():
        if line.startswith("; CP TOOLCHANGE UNLOAD"):
            stage = "ramming"
        if line == "; Ramming start":
            stage = "out"
        if line == "; Ramming end":
            stage = None
        if line == "; CP TOOLCHANGE LOAD":
            stage = "in"
        if line == "; CP TOOLCHANGE WIPE":
            break
        if line.startswith("G4 S") and stage == "out" and float(line.split()[1][1:]):
            moves.append((0., float(line.split()[1][1:])))
        if not line.startswith("G1 "):
            continue
        words = {w[0]: float(w[1:]) for w in line.split(";")[0].split()[1:] if w[0] in "XEF"}
        feed = words.get("F", feed)
        dx = abs(x - words.get("X", x))
        x = words.get("X", x)
        if "E" not in words:
            continue
        e = words["E"]
        if stage == "ramming":
            volume += e*pi*1.75**2/4
        if stage in ("in", "out"):
            moves.append((e, (dx or abs(e))*60/feed))
    return volume, moves


def compare(args, path, name, extra):
    files = []
    for i in [0, 1]:
        file = path / f"slot{i}.json"
        file.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
            "type": "filament", "name": f"PLA{i}", "filament_type": ["PLA"], "nozzle_temperature": ["200"]}))
        files.append(str(file))
    cfg = dict(enable_prime_tower=1, enable_filament_ramming=1, single_extruder_multi_material=1) | extra
    code, _ = run_orca(args, path, cfg | dict(load_filaments=";".join(files), outer_wall_filament_id=2,
        internal_solid_filament_id=1, top_surface_filament_id=1, bottom_surface_filament_id=1,
        layer_change_gcode="G92 E0", use_relative_e_distances=1))
    report = rust(args, path, cfg | dict(filament_map=[1, 1]), code)
    selections = report["selections"]
    blocks = list(segments(code))
    if len(blocks) != 10 or len(selections) != 11:
        raise ValueError((name, len(blocks), len(selections)))
    for i, block in enumerate(blocks):
        pair = f"{selections[i]['filament']}->{selections[i+1]['filament']}"
        plan = report["exchanges"][pair] or dict(stages=[], ramming_mm3=0)
        volume, expected = read(block)
        stages = plan["stages"]
        actual = [(s["e_mm"], s["seconds"]) for s in stages]
        delta_e = max((abs(a[0]-b[0]) for a, b in zip(actual, expected)), default=0.)
        delta_s = abs(sum(t for e, t in actual)-sum(t for e, t in expected))
        delta_v = abs(plan["ramming_mm3"]-volume)
        ok = len(expected) == len(stages) and delta_e <= .0001 and delta_s <= .1 and delta_v <= .002
        yield [name, i+1, pair, len(stages), len(expected), round(delta_e, 6), round(delta_s, 6),
               round(plan["ramming_mm3"], 6), round(volume, 6), ok]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    failed = []
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "index", "pair", "rust_moves", "orca_moves", "max_e_error_mm",
                         "duration_error_s", "rust_ramming_mm3", "orca_ramming_mm3", "passed"])
        for case, params in scenarios():
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                rows = list(compare(opts, Path(folder).resolve(), case, params))
            writer.writerows(rows)
            print(case, sum(r[-1] for r in rows), "/", len(rows), rows[0])
            if not all(r[-1] for r in rows):
                failed.append(case)
    if failed:
        raise SystemExit(f"Differences: {failed}")
