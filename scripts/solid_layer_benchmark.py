"""Compare inserted solids, supporting loops and internal bridges to OrcaSlicer 2.5.4."""
import argparse
from collections import Counter
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from compare_reference import parse
from reference_suite import pair

ROLES = ("Sparse infill", "Internal solid infill", "Internal Bridge",
         "Bottom surface", "Top surface", "Bridge")


def landing(job):
    """Median start of the long strands, relative to the left side of the step."""
    layer = job[8]
    left = layer.bounds()[0] - .2
    ends = [min(a[0], b[0])-left for (a, b), (role, _, length, _) in
            zip(layer.segments, layer.beads, strict=True) if role == "Internal Bridge" and length > 5]
    if not ends:
        raise ValueError("Missing internal bridge on the lower step")
    return median(ends)


def cases(models, steps):
    if steps:
        for walls in (1, 2, 3):
            for density in (10, 12, 15, 20, 21, 25, 30, 40):
                yield f"w{walls}_d{density}", "stair", dict(wall_loops=walls, sparse_infill_density=f"{density}%")
        return
    if models:
        for name in ("hole", "islands", "nested", "bracket", "ridge", "rim", "step",
                     "terrace", "slope", "shelf", "lip", "arch-0", "post", "stair", "tube"):
            for pattern in ("5#2", "3,7#2,12"):
                yield name+"_"+pattern, name, dict(extra_solid_infills=pattern)
        return
    for pattern in ("0", "1", "3", "4#", "5#1", "5#2", "4#3", "3#5", "5#0",
                    "3,6", "5,8#2,12", "8,5#2,6#2", " 3, 5 # 2 , 8 ", "1000"):
        yield pattern.replace(" ", "_"), "cube", dict(extra_solid_infills=pattern)
    # Probe the vertical room for a round bridge above one to four
    # sparse layers. The first run starts directly above the bottom shell.
    for label, change in [
        ("width_32", dict(bridge_line_width=.32)),
        ("width_37", dict(bridge_line_width=.37)),
        ("width_38", dict(bridge_line_width=.38)),
        ("width_23", dict(bridge_line_width=.23)),
        ("flow_low", dict(bridge_flow=.8)),
        ("flow_high", dict(bridge_flow=1.2)),
        ("thin_flat", dict(thick_internal_bridges=0)),
        ("thin_combo", dict(infill_combination=1)),
        ("thin_open", dict(top_shell_layers=0, bottom_shell_layers=0)),
        ("thin_double", dict(enable_extra_bridge_layer="internal_bridge_only")),
    ]:
        yield label, "cube", dict(layer_height=.1, initial_layer_print_height=.1,
                                  extra_solid_infills="4,7,11,16") | change
    for label, change in [
        ("open", dict(top_shell_layers=0, bottom_shell_layers=0, extra_solid_infills="5")),
        ("first", dict(top_shell_layers=0, bottom_shell_layers=0, extra_solid_infills="1,6#2")),
        ("hollow", dict(sparse_infill_density="0%")),
        ("full", dict(sparse_infill_density="100%")),
        ("combined", dict(infill_combination=1)),
        ("double", dict(enable_extra_bridge_layer="internal_bridge_only")),
        ("flat", dict(thick_internal_bridges=0)),
        ("grid", dict(sparse_infill_pattern="grid")),
        ("angled", dict(solid_infill_rotate_template="+10", sparse_infill_rotate_template="0,30,60")),
        ("fixed", dict(internal_solid_infill_pattern="alignedrectilinear")),
        ("narrow", dict(internal_solid_infill_line_width=.32)),
        ("wide", dict(internal_solid_infill_line_width=.48)),
        ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
        ("classic", dict(wall_generator="classic")),
        ("thin", dict(layer_height=.1, initial_layer_print_height=.1, extra_solid_infills="4#2")),
        ("list", dict(layer_height=.1, initial_layer_print_height=.1, extra_solid_infills="5,9#2,18")),
    ]:
        yield label, "cube", change


def measure(job):
    return Counter({(i, role): sum(e for r, _, _, e in layer.beads if r == role)
                    for i, layer in enumerate(job, 1) for role in ROLES if role in layer.roles})


def run(args):
    orca = args.orca.resolve()
    check_version(orca)
    common = json.loads(Path("examples/solid_layers.json").read_text())
    times, errors, offsets = [], [], []
    passed = matched = bridges = 0
    print("case  bridge_layers[Rust/Orca]  fill_E_mm[Rust/Orca]  sum_abs_error%  roles  CLI_ms[Rust/Orca]")
    for label, name, change in cases(args.models, args.steps):
        text, elapsed = pair(orca, args.inspect.resolve(), name, common | change, args.repeats)
        times.append(elapsed)
        jobs = parse(text[0], False), parse(text[1], True)
        if len(jobs[0]) != len(jobs[1]) or any(abs(x.z-y.z) > .0001 for x, y in zip(*jobs)):
            raise ValueError(f"{label} layers or Z differ")
        a, b = map(measure, jobs)
        if b.total() <= 0:
            raise ValueError(f"{label} missing reference infill")
        ids = [",".join(str(i) for i, r in job if r == "Internal Bridge") or "-" for job in (a, b)]
        error = 100*sum(abs(a[k]-b[k]) for k in a.keys() | b.keys())/b.total()
        errors.append(error)
        same = a.keys() == b.keys()
        bridges += ids[0] == ids[1]
        matched += same
        end = ""
        if args.steps:
            x, y = map(landing, jobs)
            offsets.append(abs(x-y))
            end = f" landing_mm={x:.4f}/{y:.4f}"
        passed += same and error <= 1 and (not args.steps or offsets[-1] <= .001)
        print(f"{label:22} {'/'.join(ids):22} {a.total():.5f}/{b.total():.5f} {error:.4f} "
              f"{'ok' if same else sorted(a.keys() ^ b.keys())} {elapsed[0]:.2f}/{elapsed[1]:.2f}{end}")
    r, o = map(median, zip(*times))
    n = len(times)
    print(f"bridges={bridges}/{n} roles={matched}/{n} passed={passed}/{n} "
          f"median_L1={median(errors):.4f}% max_L1={max(errors):.4f}% median_ms={r:.2f}/{o:.2f}")
    if offsets:
        print(f"landing_within_0.001_mm={sum(d <= .001 for d in offsets)}/{n} max_mm={max(offsets):.5f}")
    if args.strict and passed != n:
        raise SystemExit(1)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--models", action="store_true")
    mode.add_argument("--steps", action="store_true", help="Compare bridge ends across wall counts and densities")
    cli.add_argument("--repeats", type=int, default=1)
    cli.add_argument("--strict", action="store_true", help="Require same roles on every layer and at most 1%% fill error")
    args = cli.parse_args()
    if args.repeats < 1:
        cli.error("--repeats must be positive")
    run(args)
