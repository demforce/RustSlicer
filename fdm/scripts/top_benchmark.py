"""Compare ledge walls and top fill to the OrcaSlicer v2.5.4 CLI."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from compare_reference import parse
from reference_suite import reference


def stats(layer, role):
    pts, length, filament = [], 0., 0.
    for segment, (r, _, d, e) in zip(layer.segments, layer.beads, strict=True):
        if r == role:
            pts.extend(segment)
            length += d
            filament += e
    bounds = ()
    if pts:
        x, y = zip(*pts)
        x0, y0, _, _ = layer.bounds()
        bounds = min(x)-x0, min(y)-y0, max(x)-x0, max(y)-y0
    return bounds, length, filament


def cases():
    for mode in ("arachne", "classic"):
        for name in ("terrace", "step", "stair"):
            yield name, name, mode, {}, True
            yield name+"_three", name, mode, dict(wall_loops=3), True
            yield name+"_grow", name, mode, dict(top_surface_expansion=1), True
        for key, settings in [
            ("empty", dict(top_surface_density="0%")),
            ("empty_grow", dict(top_surface_density="0%", top_surface_expansion=1)),
            ("no_shell", dict(top_shell_layers=0)),
            ("no_shell_grow", dict(top_shell_layers=0, top_surface_expansion=1)),
            ("wide", dict(inner_wall_line_width=.45)),
            ("inward", dict(top_surface_expansion=1, top_surface_expansion_direction="inward")),
            ("both", dict(top_surface_expansion=1, top_surface_expansion_direction="inward_and_outward")),
            ("margin", dict(top_surface_expansion=2, top_surface_expansion_margin=2)),
        ]:
            yield key, "terrace", mode, settings, True
        # A continuous slope must keep its inner walls. Also check that
        # the top comparisons still hold when there is sparse infill.
        for shape in ("slope", "terrace", "stair"):
            yield shape+"_sparse", shape, mode, dict(
                top_surface_expansion=1, sparse_infill_density="20%"), True
        # Narrow ledges may also be converted into internal solid fill.
        # Use a 5% face tolerance for narrow ledges and controls.
        for value in (0, "175%", "300%", 1.3):
            yield "threshold_"+str(value), "rim", mode, dict(min_width_top_surface=value), False
        yield "ridge", "ridge", mode, {}, False
        yield "narrow_grow", "rim", mode, dict(top_surface_expansion=1), False
        yield "no_walls_reduced", "terrace", mode, dict(only_one_wall_top=0, top_surface_expansion=2), False
        yield "outward_ring", "terrace", mode, dict(top_surface_expansion=1, top_surface_expansion_direction="outward"), False
    for direction in ("inward", "outward"):
        yield direction+"_edge", "stair", "arachne", dict(
            top_surface_expansion=1, top_surface_expansion_direction=direction), True
    yield "edge_margin", "stair", "arachne", dict(top_surface_expansion=2, top_surface_expansion_margin=2), True
    profile = json.loads(Path("examples/terrace.json").read_text())
    mode = profile.pop("wall_generator")
    yield "profile", "terrace", mode, profile, True


def check(a, b, name, strict_fill):
    if len(a) != 20 or len(b) != 20:
        raise ValueError(f"{name}: expected 20 layers")
    error, wall, top = 0., 0., 0.
    if name.endswith("_sparse") and any(not any("Sparse infill" in l.roles for l in job)
                                         for job in (a, b)):
        raise ValueError(f"{name}: missing sparse infill")
    for i, (x, y) in enumerate(zip(a, b)):
        if abs(x.z-y.z) > .00001:
            raise ValueError(f"{name}: layer {i} z")
        ax, ay, bx, by = x.bounds()
        u, v, w, h = y.bounds()
        error = max(error, abs(bx-ax-w+u), abs(by-ay-h+v))
        for role in ["Outer wall", "Inner wall", "Top surface"]:
            if role == "Top surface" and i != 9:
                continue
            (p, d, e), (q, f, g) = stats(x, role), stats(y, role)
            relative = max(abs(d-f)/max(f, .01), abs(e-g)/max(g, .0001))
            if role == "Top surface":
                top = relative
            else:
                if bool(p) != bool(q):
                    raise ValueError(f"{name}: layer {i} {role} presence")
                if p:
                    error = max(error, *(abs(l-r) for l, r in zip(p, q)))
                wall = max(wall, relative)
    def pair(role):
        return "/".join(f"{stats(job[9], role)[1]:.3f}" for job in (a, b))
    print(name, pair("Inner wall"), pair("Top surface"), f"{error:.4f}",
          f"{wall:.2%}", f"{top:.2%}", "3%" if strict_fill else "5%", flush=True)
    if error > .01 or wall > .01 or top > (.03 if strict_fill else .05):
        return name


def run(orca, inspect):
    print("case inner_mm top_mm wall_delta_mm max_wall_XY_or_E max_top_XY_or_E (Rust/Orca)")
    failures = []
    for case, model, mode, extra, strict_fill in cases():
        options = dict(wall_loops=2, only_one_wall_top=1, top_shell_layers=1,
                       bottom_shell_layers=1, sparse_infill_density="0%", brim_type="no_brim",
                       top_shell_thickness=0, bottom_shell_thickness=0,
                       resolution=.001, initial_layer_line_width=.4, retraction_length=0, wipe=0)
        options.update({k: int(v) if isinstance(v, bool) else v for k, v in extra.items()})
        fixture = Path("fixtures", model+".stl").resolve()
        ours, times, previous = [], [], None
        for _ in range(3 if case == "profile" else 1):
            with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                folder = Path(tmp).resolve()
                ref = reference(orca, fixture, mode, folder, overrides=options, timings=times)
                profile = folder/"options.json"
                profile.write_text(json.dumps(options))
                start = time.perf_counter()
                code = subprocess.check_output([inspect, fixture, "--profile", profile,
                                                "--wall-generator", mode], text=True, stderr=subprocess.PIPE)
                ours.append((time.perf_counter()-start)*1000)
            if previous is not None and previous != code:
                raise ValueError("Non-deterministic Rust output")
            previous = code
        failure = check(parse(code, False), ref, mode+"_"+case, strict_fill)
        if failure:
            failures.append(failure)
        if len(ours) > 1:
            print(f"median_cli_ms {median(ours):.2f}/{median(times):.2f}")
    if failures:
        raise ValueError("Mismatches: " + ", ".join(failures))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("orca", type=Path)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = cli.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
