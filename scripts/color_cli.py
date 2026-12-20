"""Compare actual per-layer model tools after 3MF painting, excluding the purge tower."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from mixing_cli import option


def cases():
    top, bottom, sides = [8, 9], [10, 11], list(range(8))
    for name, faces, t, b, w, d in [
        ("top", top, 2, 0, 0, 0),
        ("bottom", bottom, 0, 4, 0, 0),
        ("shell", top + bottom, 0, 0, 0, 0),
        ("caps", top + bottom, 2, 4, .8, 1.6),
        ("side", sides, 0, 0, 0, 0),
        ("skin", sides, 0, 0, .8, 0),
        ("alternate", sides, 0, 0, 0, 1.6),
        ("alternate-wide", sides, 0, 0, 1.6, 8),
        ("all", list(range(12)), 0, 0, 0, 0),
        ("single", [0, 1], 0, 0, 0, 0),
        ("half-top", [8], 1, 0, 0, 0),
        ("split-top", {8: "081"}, 1, 0, 0, 0),
    ]:
        yield name, faces, dict(top_color_penetration_layers=t, bottom_color_penetration_layers=b,
                                mmu_segmented_region_max_width=w, mmu_segmented_region_interlocking_depth=d)


def bore_cases():
    # The square frame interleaves four pairs of facets per edge. The
    # circular tube stores its four strips in blocks of 48 pairs instead.
    for model, strips in [
        ("hole", [[i for i in range(32) if i % 8 // 2 == k] for k in (0, 1, 2, 3)]),
        ("tube", [list(range(96*k, 96*(k+1))) for k in (0, 2, 1, 3)]),
    ]:
        outside, inside, top, bottom = strips
        for kind, faces, width, depth in [
            ("outer", outside, 0, 0),
            ("bore", inside, 0, 0),
            ("bands", outside + inside, .65, 1.25),
            ("caps", top + bottom, 0, 0),
        ]:
            yield model + "-" + kind, faces, dict(
                top_color_penetration_layers=3, bottom_color_penetration_layers=2,
                mmu_segmented_region_max_width=width, mmu_segmented_region_interlocking_depth=depth
            ), model


def joint_cases():
    # A horizontal transition through the sparse interior, with one shell
    # on either side. A separate solid series isolates beam geometry.
    for enabled in (0, 1):
        for label, faces in [("roof", [8, 9]), ("floor", [10, 11])]:
            yield f"{label}-{enabled}", faces, dict(
                top_color_penetration_layers=4, bottom_color_penetration_layers=4,
                top_shell_layers=1, bottom_shell_layers=1, top_shell_thickness=0,
                bottom_shell_thickness=0, sparse_infill_density="15%", interface_shells=enabled)
    for label, angle, width, count, depth, air in [
        ("open", 0, .8, 2, 2, 0), ("one-layer", 0, .8, 1, 2, 0),
        ("narrow", 0, .5, 2, 2, 0), ("rotated", 30, .8, 2, 2, 0),
        ("shallow", 0, .8, 2, 1, 0), ("guard", 0, .8, 1, 2, 1),
        ("defaults", 22.5, .8, 2, 2, 2), ("guard-wide", 0, .5, 1, 3, 2)
    ]:
        yield label, list(range(4)), dict(
            interlocking_beam=1, interlocking_orientation=angle, interlocking_beam_width=width,
            interlocking_beam_layer_count=count, interlocking_depth=depth,
            interlocking_boundary_avoidance=air, mmu_segmented_region_max_width=.35,
            mmu_segmented_region_interlocking_depth=.45)


def tools(code):
    layers = []
    tool, model, relative = None, False, False
    for line in code.splitlines():
        command = line.partition(";")[0].strip()
        if command in ("M82", "M83"):
            relative = command == "M83"
        elif line.startswith("; SWITCH "):
            tool = int(line.split()[-1])
        elif line.startswith(";LAYER_CHANGE"):
            layers.append({})
            model = False
        # Orca encloses every model extrusion in object markers, even
        # when the first move reuses the previous feature tag. A role
        # whitelist drops internal bridges from the filament fraction.
        elif line.startswith("; printing object "):
            model = True
        elif line.startswith("; stop printing object "):
            model = False
        elif model and command.startswith("G1 ") and " E" in command and (" X" in command or " Y" in command):
            if not relative:
                raise ValueError("Expected relative extrusion inside object")
            if tool is None:
                raise ValueError("Missing tool")
            # Both PLA spools have the same diameter. With relative E the
            # positive XY extrusions give a volume fraction without scaling.
            e = float(command.split(" E", 1)[1].split()[0])
            if e > 0:
                layers[-1][tool] = layers[-1].get(tool, 0.) + e
    if len(layers) != 10 or not all(layers):
        raise ValueError(f"Incomplete layers: {layers}")
    return layers


def compare(args, folder, name, faces, config, model="cube"):
    paths = []
    for i in range(2):
        path = folder / f"slot{i}.json"
        path.write_text(json.dumps({"from": "system", "from_version": "2.5.4.0", "version": "2.5.4.0",
            "type": "filament", "name": f"PLA{i}", "filament_type": ["PLA"], "nozzle_temperature": ["200"]}))
        paths.append(str(path))
    common = dict(wall_generator="arachne", wall_loops=1, initial_layer_print_height=0.2, layer_height=0.2,
                  line_width=0.4, outer_wall_line_width=0.4, initial_layer_line_width=0.4,
                  elefant_foot_compensation=0, skirt_loops=0, brim_type="no_brim", enable_arc_fitting=0,
                  # Rust's generic fallback differs from Orca's CLI defaults.
                  infill_direction=45, solid_infill_direction=45, minimum_sparse_infill_area=15,
                  sparse_infill_pattern="crosshatch", resolution=0.01, seam_gap="10%",
                  infill_anchor="400%", infill_anchor_max=20, precise_outer_wall=1,
                  infill_wall_overlap="15%", top_bottom_infill_wall_overlap="25%",
                  sparse_infill_density="100%", top_shell_layers=3, bottom_shell_layers=3)
    cfg = common | config | dict(load_filaments=";".join(paths), enable_prime_tower=1,
            wipe_tower_x=100, wipe_tower_y=100, single_extruder_multi_material=1,
            layer_change_gcode="G92 E0", use_relative_e_distances=1, change_filament_gcode="; SWITCH {next_extruder}")
    fixture = folder / "paint.3mf"
    paint = folder / "colors.json"
    paint.write_text(json.dumps(faces if isinstance(faces, dict) else {i: 2 for i in faces}))
    fixture.unlink(missing_ok=True)
    subprocess.run([args.inspect, f"fixtures/{model}.stl", "--paint-color", paint,
                    "--export-3mf", fixture], capture_output=True, check=True)
    cmd = [args.orca.resolve(), "--slice", "0", "--arrange", "0", "--orient", "0", "--outputdir", folder,
           *[option(k, v) for k, v in cfg.items()], fixture]
    output = folder / "plate_1.gcode"
    output.unlink(missing_ok=True)
    ref = subprocess.run(cmd, text=True, capture_output=True, timeout=60, cwd=folder)
    if ref.returncode:
        raise ValueError((name, ref.stdout[-200:], ref.stderr[-300:]))
    expected = tools(output.read_text())
    path = folder / "shape.json"
    path.write_text(json.dumps(common | config))
    data = json.loads(subprocess.check_output([args.inspect, fixture, "--profile", path,
                                               "--material-plan", "examples/planning/paint-materials.json"], timeout=60))
    for i, (row, target) in enumerate(zip(data["layers"], expected, strict=True)):
        used = {int(k) for k, v in row["model_mm3_by_slot"].items() if v > 1e-8}
        volume = row["model_mm3_by_slot"]
        rust = 100 * volume.get("1", 0) / sum(volume.values())
        orca = 100 * target.get(1, 0) / sum(target.values())
        yield [name, i, sorted(used), sorted(target), round(rust, 5), round(orca, 5),
               round(abs(rust-orca), 5), used == set(target)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    options = parser.add_mutually_exclusive_group()
    options.add_argument("--joints", action="store_true", help="test beam interlocking and interface shells")
    options.add_argument("--bores", action="store_true", help="test square and round bores instead of the cube")
    args = parser.parse_args()
    check_version(args.orca.resolve())
    rows = []
    selected = joint_cases() if args.joints else bore_cases() if args.bores else cases()
    for case in selected:
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            rows.extend(compare(args, Path(tmp).resolve(), *case))
    with args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "layer", "rust", "orca", "rust_T1_pct", "orca_T1_pct", "abs_pp", "tools_match"])
        writer.writerows(rows)
    print(len(rows), "layers,", sum(r[-1] for r in rows), "matches")
    print("T1 share, mean absolute error %.3f pp, maximum %.3f pp" %
          (sum(r[-2] for r in rows)/len(rows), max(r[-2] for r in rows)))
    if not all(row[-1] for row in rows):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
