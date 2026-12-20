"""OrcaSlicer v2.5.4 tower settings and two-material wipe moves on a ten-layer cube."""
import argparse
import csv
import json
from pathlib import Path
import re
import subprocess
import tempfile

from exchange_benchmark import segments
from thermal_benchmark import CUBE, check_version, run_orca, rust

CUSTOM = dict(wipe_tower_no_sparse_layers=1, wipe_tower_extra_spacing="168%",
              wipe_tower_bridging=7.5, wipe_tower_max_purge_speed=62, wipe_tower_extra_flow="150%",
              wipe_tower_filament=1, prime_tower_infill_gap="200%", wipe_tower_fillet_wall=0,
              wipe_tower_sparse_layers_combination=1, high_current_on_filament_swap=1,
              tool_change_on_wipe_tower=1, filament_tower_interface_print_temp=245,
              filament_tower_ironing_area=3.5, prime_tower_flat_ironing=1, enable_tower_interface_features=1,
              filament_tower_interface_pre_extrusion_dist=6, filament_tower_interface_pre_extrusion_length=0.8,
              filament_tower_interface_purge_volume=11, prime_tower_skip_points=0, prime_tower_enable_framework=1,
              enable_tower_interface_cooldown_during_tower=1, wait_for_temp_on_wipe_tower=1)
HOOK = "; CASE " + " ".join("{" + k + ("[0]" if k.startswith("filament_") else "") + "}" for k in CUSTOM)


def profiles(args):
    def values(code):
        return [s[7:].split() for s in code.splitlines() if s.startswith("; CASE ")]

    def exported(code):
        pairs = dict(s[2:].split(" = ", 1) for s in code.splitlines() if s.startswith("; ") and " = " in s)
        return [pairs[k] for k in CUSTOM]

    for name, cfg in [("default", {}), ("custom", CUSTOM), ("type1", CUSTOM | dict(wipe_tower_type="type1")),
                      ("edge", CUSTOM | dict(wipe_tower_extra_flow="300%", wipe_tower_extra_spacing="300%",
                                             filament_tower_interface_print_temp=-1, prime_tower_infill_gap="100%",
                                             wipe_tower_max_purge_speed=10, wipe_tower_no_sparse_layers=0))]:
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            path = Path(folder).resolve()
            opts = cfg | dict(layer_change_gcode=HOOK)
            a, b = [fn(args, path, opts)[0] for fn in (rust, run_orca)]
            va, vb = values(a), values(b)
            yield ["macro", name, 10, va[0], vb[0], len(va) == 10 and va == vb and len(va[0]) == len(CUSTOM)]
            if cfg:
                ea, eb = exported(a), exported(b)
                yield ["config", name, 1, ea, eb, ea == eb]
    for key, tests in [
            ("wipe_tower_max_purge_speed", [9, 10]), ("prime_tower_infill_gap", ["99%", "100%", "350%"]),
            ("wipe_tower_extra_flow", ["99%", "100%", "300%", "301%"]),
            ("wipe_tower_extra_spacing", ["99%", "100%", "300%", "301%"]),
            ("filament_tower_interface_print_temp", [-2, -1, 0]),
            ("filament_tower_ironing_area", [-1, 0]), ("filament_tower_interface_purge_volume", [-1, 0])]:
        for value in tests:
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                path = Path(folder).resolve()
                cfg = {key: value}
                profile = path / "input.json"
                profile.write_text(json.dumps(cfg))
                a = subprocess.run([args.inspect, CUBE, "--profile", profile], capture_output=True, timeout=30).returncode == 0
                try:
                    run_orca(args, path, cfg)
                    b = True
                except ValueError as exc:
                    if key not in str(exc) or "not in range" not in str(exc):
                        raise
                    b = False
                yield ["bounds", f"{key}-{value}", 1, a, b, a == b]


def filaments(path):
    files = []
    for j in [0, 1]:
        file = path / f"slot{j}.json"
        file.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
            "type": "filament", "name": f"PLA{j}", "filament_type": ["PLA"], "nozzle_temperature": ["200"]}))
        files.append(str(file))
    return ";".join(files)


def moves(args):
    for name, extra in [
            ("default", {}),
            ("current", dict(high_current_on_filament_swap=1)),
            ("speed", dict(wipe_tower_max_purge_speed=24)),
            ("infill", dict(wipe_tower_max_purge_speed=30, sparse_infill_speed=19)),
            ("pitch", dict(wipe_tower_extra_spacing="125%")),
            ("flow", dict(wipe_tower_extra_flow="120%")),
            ("interface", dict(enable_tower_interface_features=1, filament_tower_interface_print_temp=245,
                               filament_tower_interface_pre_extrusion_length=0.8, high_current_on_filament_swap=1,
                               enable_tower_interface_cooldown_during_tower=1, wipe_tower_extra_flow="125%",
                               wipe_tower_extra_spacing="150%", wipe_tower_max_purge_speed=23))]:
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            path = Path(folder).resolve()
            cfg = dict(enable_prime_tower=1, enable_filament_ramming=1, single_extruder_multi_material=1,
                       wipe_tower_wall_type="rectangle", filament_max_volumetric_speed=25) | extra
            code, _ = run_orca(args, path, cfg | dict(load_filaments=filaments(path), outer_wall_filament_id=2,
                internal_solid_filament_id=1, top_surface_filament_id=1, bottom_surface_filament_id=1,
                layer_change_gcode="G92 E0", use_relative_e_distances=1))
            report = rust(args, path, cfg | dict(filament_map=[1, 1]), code)
            plan = report["tower_plan"]
            blocks = list(segments(code))
            if len(blocks) != 10 or len(plan["layers"]) != 10 or len(report["selections"]) != 11:
                raise ValueError(f"{name}: expected ten changes")
            for i, block in enumerate(blocks):
                before, after = block.split("; CP TOOLCHANGE WIPE\n")
                wipe = after.split("; WIPE_TOWER_END")[0]
                width = float(re.search(r"^;WIDTH:([\d.]+)", wipe, re.M)[1])
                y = [float(v) for v in re.findall(r"^G1 +X[-\d.]+ Y([-\d.]+) +E", wipe, re.M)]
                if len(y) < 2:
                    raise ValueError(f"{name}: insufficient rows for pitch")
                pitch = abs(y[1] - y[0])
                # The first wipe ramp starts at 33% of target, before firmware rounding.
                first_f = float(re.search(r"^G1 +X[-\d.]+ +E[\d.]+ F([\d.]+)", wipe, re.M)[1])
                current = [int(x) for x in re.findall(r"^M907 E(\d+)", block, re.M)]
                pre = re.search(r"^G1 +X[-\d.]+ +E([\d.]+) F600$", before, re.M)
                change = report["selections"][i+1]["change"]["tower_change"]
                feed = plan["layers"][i]["wipe_start_mm_min"]
                a = [plan["line_width_mm"], plan["pitch_mm" if i else "initial_pitch_mm"], round(feed, 4),
                     plan["swap_current_ma"] or [], (change["pre_extrusion"] or {}).get("filament_mm", 0)]
                b = [width, round(pitch, 5), first_f, [current[0], current[-1]] if current else [],
                     float(pre[1]) if pre else 0]
                ok = (abs(a[0]-b[0]) < .001 and abs(a[1]-b[1]) < .002 and abs(a[2]-b[2]) < 1 and a[3:] == b[3:]
                      and plan["layers"][i]["changes"] == 1)
                yield ["moves", name, i+1, a, b, ok]


def sparse(args):
    # Bottom and top use the other slot. Only layers 1, 2 and 10
    # change material. This leaves a run of seven sparse layers.
    for tower in ["type1", "type2"]:
        for name, extra in [
                ("plain", {}), ("skip", dict(wipe_tower_no_sparse_layers=1)),
                ("double", dict(wipe_tower_sparse_layers_combination=1, max_layer_height=.4)),
                ("triple", dict(wipe_tower_sparse_layers_combination=1, max_layer_height=.6)),
                ("both", dict(wipe_tower_sparse_layers_combination=1, wipe_tower_no_sparse_layers=1,
                              max_layer_height=.6)),
                ("bridge", dict(wipe_tower_bridging=7.5))]:
            with tempfile.TemporaryDirectory(dir="fixtures") as folder:
                path = Path(folder).resolve()
                cfg = dict(enable_prime_tower=1, enable_filament_ramming=1, single_extruder_multi_material=1,
                           wipe_tower_wall_type="rectangle", wipe_tower_type=tower) | extra
                code, _ = run_orca(args, path, cfg | dict(load_filaments=filaments(path), outer_wall_filament_id=1,
                    internal_solid_filament_id=1, top_surface_filament_id=2, bottom_surface_filament_id=2,
                    layer_change_gcode="G92 E0", use_relative_e_distances=1))
                report = rust(args, path, cfg | dict(filament_map=[1, 1]), code)
                plan = report["tower_plan"]
                blocks = code.split(";LAYER_CHANGE\n")[1:]
                if len(blocks) != 10 or len(plan["layers"]) != 10:
                    raise ValueError(f"{name}: expected ten layers")
                for i, (row, block) in enumerate(zip(plan["layers"], blocks)):
                    marker = re.search(r"^;(?:TYPE:| FEATURE: )Prime tower$", block, re.M)
                    h = float(re.findall(r"^;HEIGHT:([\d.]+)", block[:marker.start()], re.M)[-1]) if marker else 0
                    a = row["print_height_mm"]
                    yield ["layers", f"{tower}-{name}", i+1, round(a, 6), h, abs(a-h) < 1e-5]
                    if tower == "type2" and 2 <= i <= 8 and marker:
                        grid = block.split("; CP EMPTY GRID START")[1].split("; CP EMPTY GRID END")[0]
                        xs = [float(x) for x in re.findall(r"^G1 +X([-\d.]+)", grid, re.M)]
                        span = plan["sparse_grid"]
                        ok = len(xs) == span["intervals"] and len(xs) >= 2 and all(
                            abs(abs(x-y) - span["pitch_mm"]) < .002 for x, y in zip(xs, xs[1:]))
                        yield ["grid", f"{tower}-{name}", i+1, span, xs, ok]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    check_version(opts.orca.resolve())
    failed = 0
    with opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["suite", "case", "layers_or_index", "rust", "orca", "passed"])
        for suite in [profiles, moves, sparse]:
            for row in suite(opts):
                writer.writerow(row)
                if not row[-1]:
                    failed += 1
                    print(row)
    if failed:
        raise SystemExit(f"Differences: {failed}")
