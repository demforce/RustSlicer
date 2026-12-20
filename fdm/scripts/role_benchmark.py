"""Audit per-role hooks against OrcaSlicer 2.5.4 and each engine's own path order."""
import argparse
import csv
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_support_benchmark import check_version
from reference_suite import reference

NAMES = {
    "Outer wall": "ExternalPerimeter", "Inner wall": "Perimeter",
    "Overhang wall": "OverhangPerimeter", "Gap infill": "GapFill",
    "Sparse infill": "InternalInfill", "Internal solid infill": "SolidInfill",
    "Top surface": "TopSolidInfill", "Bottom surface": "BottomSurface",
    "Bridge": "BridgeInfill", "Internal Bridge": "BridgeInfill",
    "Ironing": "Ironing", "Skirt": "Skirt", "Brim": "Brim",
    "Support": "SupportMaterial", "Support interface": "SupportMaterialInterface",
}


def cases(anchors=False):
    profile = json.loads(Path("examples/seams.json").read_text()) | json.loads(
        Path("examples/roles.json").read_text())
    profile["layer_change_gcode"] = "; AT [layer_num] [layer_z] [total_layer_count]"
    if anchors:
        for angle in (0, 45, 90):
            for top in (1, 2, 3, 4):
                for density in (10, 15, 20, 30, 40):
                    yield f"anchor_{angle}_{top}_{density}", "cube", profile | dict(
                        wall_generator="arachne", infill_direction=angle, top_shell_layers=top,
                        sparse_infill_density=f"{density}%")
        return
    shell = dict(top_shell_layers=0, bottom_shell_layers=0, sparse_infill_density="0%")
    solid = dict(sparse_infill_density="100%")
    support = json.loads(Path("examples/supports.json").read_text())
    support["independent_support_layer_height"] = 0
    for name, model, changes in [
        ("single", "cube", shell),
        ("islands", "islands", shell),
        ("arcs", "cylinder", shell | dict(enable_arc_fitting=1)),
        ("offset", "cube", solid | dict(z_offset=0.15)),
        ("variable", "taper", shell),
        ("slot", "slot", solid),
        ("inner", "cube", shell | dict(wall_loops=2)),
        ("outer", "cube", shell | dict(wall_loops=2, wall_sequence="outer wall/inner wall")),
        ("sandwich", "cube", shell | dict(wall_loops=3, wall_sequence="inner-outer-inner wall")),
        ("skirt", "cube", shell | dict(skirt_loops=2, skirt_height=3)),
        ("brim", "cube", shell | dict(brim_type="outer_only", brim_width=2, skirt_loops=1)),
        ("solid", "cube", solid),
        ("iron", "cube", solid | dict(ironing_type="top")),
        ("sparse", "cube", dict(top_shell_layers=0)),
        ("relative", "cube", solid | dict(use_relative_e_distances=1,
                                          layer_change_gcode="G92 E0\n"+profile["layer_change_gcode"])),
        ("example", "cube", {}),
        ("bridge", "arch-0", solid | dict(detect_overhang_wall=1)),
        ("overhang", "cantilever", solid | dict(detect_overhang_wall=1)),
        ("support", "cantilever", solid | support),
        ("interface", "arch-0", solid | support),
    ]:
        for mode in ("arachne", "classic"):
            yield name, model, profile | changes | dict(wall_generator=mode)


def audit(text):
    """Check all three scripts precede each changed TYPE, even across layer boundaries."""
    last = None
    layers = []
    pending = []
    for line in map(str.strip, text.splitlines()):
        if line.startswith("; AT "):
            if pending:
                raise ValueError(f"Unpaired block at layer end: {pending}")
            _, _, index, z, count = line.split()
            if int(index) != len(layers):
                raise ValueError(f"Bad layer number: {line}")
            layers.append([])
        elif line.startswith(("; ROLE ", "M117 FIL ", "M118 PATH ", "M900 K")):
            pending.append(line)
        elif line.startswith(";TYPE:") and line != ";TYPE:Custom":
            role = line.removeprefix(";TYPE:")
            if role != last:
                a = NAMES[last] if last else "Mixed"
                b = NAMES[role]
                i = len(layers)
                expected = [f"; ROLE {i} {z} {a} {b}", f"M117 FIL 0 {b}", f"M118 PATH {i}/{count} {a} {b}"]
                if b == "ExternalPerimeter":
                    expected.append("M900 K0.03")
                elif a == "ExternalPerimeter":
                    expected.append("M900 K0.04")
                if expected != pending:
                    raise ValueError(f"Expected {expected}, found {pending}")
                layers[-1].append(tuple(pending))
                pending.clear()
                last = role
            elif pending:
                raise ValueError(f"Redundant change: {pending}")
        elif pending and line.startswith(("G1 ", "G2 ", "G3 ")):
            raise ValueError("Move between role commands and type tag")
    if pending or not layers or not layers[0] or len(layers) != int(count):
        raise ValueError("Incomplete role script or layer data")
    return layers


def compare(args, directory, name, model, cfg):
    path = Path("fixtures", model+".stl").resolve()
    profile = directory / "roles.json"
    profile.write_text(json.dumps(cfg))
    def read_rust(exe):
        job = subprocess.run([exe, path, "--profile", profile], check=True, capture_output=True, text=True)
        travel = next(float(line.split()[1]) for line in job.stderr.splitlines() if line.startswith("Travel: "))
        return audit(job.stdout), travel

    left, travel = read_rust(args.inspect)
    params = {k: v[0] if isinstance(v, list) else v for k, v in cfg.items()}
    mode = params.pop("wall_generator")
    orca = reference(args.orca.resolve(), path, mode, directory, overrides=params, raw=True)
    right = audit(orca)
    matches = sum(a == b for a, b in zip(left, right))
    different = [str(i+1) for i, (a, b) in enumerate(zip(left, right)) if a != b]
    row = dict(case=name, model=model, mode=mode, rust_layers=len(left), orca_layers=len(right),
                different_layers=" ".join(different),
                rust_events=sum(map(len, left)), orca_events=sum(map(len, right)),
                matching_layers=matches, identical=left == right, travel_mm=travel)
    if args.baseline:
        before, distance = read_rust(args.baseline)
        row.update(previous_identical=before == right, previous_travel_mm=distance)
    return row


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path, help="Earlier inspect with role hooks, before ring ordering")
    parser.add_argument("--anchors", action="store_true", help="Sweep internal bridge support rings")
    parser.add_argument("--strict", action="store_true", help="Also require identical role sequences")
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    check_version(args.orca.resolve())
    results = []
    for settings in cases(args.anchors):
        with tempfile.TemporaryDirectory(dir="fixtures") as folder:
            row = compare(args, Path(folder).resolve(), *settings)
        results.append(row)
        if not row["identical"]:
            print(row, flush=True)
    if args.csv:
        with args.csv.open("w", newline="") as stream:
            out = csv.DictWriter(stream, fieldnames=results[0])
            out.writeheader()
            out.writerows(results)
    print("Validated events Rust/Orca", sum(r["rust_events"] for r in results),
          sum(r["orca_events"] for r in results), "identical cases",
          sum(r["identical"] for r in results), "/", len(results), "identical layers",
          sum(r["matching_layers"] for r in results), "/",
          sum(max(r["rust_layers"], r["orca_layers"]) for r in results))
    if args.baseline:
        print("Previous identical cases", sum(r["previous_identical"] for r in results),
              "travel mm before/after", round(sum(r["previous_travel_mm"] for r in results), 2),
              round(sum(r["travel_mm"] for r in results), 2))
    if args.strict and not all(r["identical"] for r in results):
        raise ValueError("Role order mismatch")
