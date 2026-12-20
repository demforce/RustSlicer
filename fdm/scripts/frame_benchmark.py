"""Measure Arachne wall transitions and fillets on frames against OrcaSlicer v2.5.4."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from bridge_benchmark import loops
from compare_reference import parse
from reference_suite import reference


def stats(layer, count):
    # Bore loops are clockwise. Use their lengths in ascending order to
    # compare the same depth even if a slicer starts with the other island.
    bores = sorted(length for _, _, ccw, length in loops(layer) if not ccw)
    if len(bores) != count:
        raise ValueError(f"{layer.z}: expected {count} bore walls, got {bores}")
    inner = [(w, d, e) for r, w, d, e in layer.beads if r == "Inner wall"]
    distance = sum(d for _, d, _ in inner)
    width = sum(w*d for w, d, _ in inner)/distance
    return bores, (width, distance, sum(e for _, _, e in inner)), len({w for w, _, _ in inner})


def cases():
    for model, count in (("hole", 2), ("nested", 3)):
        for name, changes in [
            ("default", {}),
            ("inner", dict(inner_wall_line_width=.46)),
            ("outer", dict(outer_wall_line_width=.48)),
            ("narrow", dict(line_width=.35, outer_wall_line_width=.35, inner_wall_line_width=.35)),
            ("regular", dict(precise_outer_wall=0)),
            ("fine", dict(wall_maximum_deviation=.005)),
        ]:
            yield model, count, name, changes
    for inner, outer in ((.45, .48), (.49, .48), (.5, .5), (.5, .6)):
        yield "hole", 2, f"{inner}_{outer}", dict(inner_wall_line_width=inner, outer_wall_line_width=outer)


def run(orca, inspect):
    print("case innermost_bore_mm width_mm inner_xy_mm inner_E_mm max_bore max_inner (Rust/Orca)")
    failures = []
    for model, count, name, changes in cases():
        fixture = Path("fixtures", model+".stl").resolve()
        options = dict(wall_loops=count, top_shell_layers=0, bottom_shell_layers=0,
                       sparse_infill_density="0%", brim_type="no_brim", resolution=.001,
                       retraction_length=0, wipe=0, high_precision_gcode=1, initial_layer_line_width=.4)
        options.update(changes)
        with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
            directory = Path(tmp).resolve()
            ref = reference(orca, fixture, "arachne", directory, overrides=options)
            profile = directory/"frame.json"
            profile.write_text(json.dumps(options))
            rust = parse(subprocess.check_output([inspect, fixture, "--profile", profile],
                                                  text=True, stderr=subprocess.PIPE), False)
        label = f"{model}_{name}"
        if len(rust) != 10 or len(ref) != 10:
            raise ValueError(f"{label}: expected ten layers")
        bore = wall = 0.
        for i, (a, b) in enumerate(zip(rust, ref)):
            p, x, n = stats(a, count)
            q, y, m = stats(b, count)
            if abs(a.z-b.z) > .00001:
                raise ValueError(f"{label}: layer height")
            if model == "hole" and i and name in ("inner", "outer", "0.5_0.5") and min(m, n) < 4:
                raise ValueError(f"{label}: missing width transitions")
            bore = max(bore, *(abs(u/v-1) for u, v in zip(p, q)))
            wall = max(wall, *(abs(u/v-1) for u, v in zip(x, y)))
        print(label, f"{p[-1]:.4f}/{q[-1]:.4f}", *(f"{u:.4f}/{v:.4f}" for u, v in zip(x, y)),
              f"{bore:.2%}", f"{wall:.2%}", flush=True)
        if bore > .01 or wall > .01:
            failures.append(label)
    if failures:
        raise ValueError("Mismatches: " + ", ".join(failures))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
