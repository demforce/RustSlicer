"""Measure Lightning sparse infill against the official OrcaSlicer 2.5.4 CLI."""
import argparse
import json
from pathlib import Path
from statistics import median

from bridge_support_benchmark import check_version
from conical_benchmark import slice_pair
from infill_benchmark import ROLE, check_voids
from plane_benchmark import close_to, center, paths
from wall_benchmark import filament, metrics


def cases(mode):
    base = json.loads(Path("examples/lightning.json").read_text())
    if mode == "shapes":
        for name in ("bracket", "hole", "nested", "islands", "body-arch", "cylinder", "terrace"):
            for density in (20, 40):
                yield f"{name}_{density}", name, base | dict(sparse_infill_density=f"{density}%")
    elif mode == "settings":
        for name in ("cube", "process"):
            for key in ("overhang", "prune", "straightening"):
                for angle in (5, 25, 60, 85):
                    yield f"{name}_{key}_{angle}", name, base | {f"lightning_{key}_angle": angle}
    elif mode == "groups":
        for name in ("cube", "process"):
            for count in (1, 2, 3):
                for smooth in (0, 100):
                    for anchor in (0, 20):
                        yield f"{name}_{count}_{smooth}_{anchor}", name, base | dict(
                            fill_multiline=count, sparse_infill_smooth_factor=f"{smooth}%",
                            infill_anchor_max=anchor)
    elif mode == "timings":
        for name in ("cube", "process", "core"):
            yield name, name, base
    else:
        for name in ("cube", "process", "core"):
            for density in (10, 15, 20, 25, 35, 40, 60):
                yield f"{name}_{density}", name, base | dict(sparse_infill_density=f"{density}%")
        for key, change in (
                ("combine", dict(infill_combination=1)),
                ("width", dict(sparse_infill_line_width=.48)),
                ("rotate", dict(sparse_infill_rotate_template="0,17,45")),
                ("raft", dict(raft_layers=2, independent_support_layer_height=0)),
                ("fine", dict(layer_height=.1, initial_layer_print_height=.1))):
            yield "cube_"+key, "cube", base | change


def run(orca, inspect, mode, strict=False):
    timed = mode == "timings"
    print("case E_mm [Rust/Orca]", "median_ms" if timed else
          "layers max_width_mm max_XY max_E geometry")
    total = matched = passed = 0
    for label, name, opts in cases(mode):
        a, b, ta, tb = slice_pair(orca, inspect, name, "arachne", opts, repeats=5 if timed else 1)
        pair = f"{filament(a, ROLE):.5f}/{filament(b, ROLE):.5f}"
        if timed:
            print(label, pair, f"{median(ta):.3f}/{median(tb):.3f}", flush=True)
            continue
        origins = center(a), center(b)
        w = xy = e = 0.
        same = True
        n = m = 0
        for x, y in zip(a, b, strict=True):
            if abs(x.z-y.z) > .00001:
                raise ValueError(f"{label} different layer heights")
            er, eo = filament([x], ROLE), filament([y], ROLE)
            n += bool(er)
            m += bool(eo)
            if not (er or eo):
                continue
            if not (er and eo):
                xy, e, same = max(xy, 1.), max(e, 1.), False
                continue
            wr, dr = metrics([x], ROLE)
            wo, do = metrics([y], ROLE)
            w, xy, e = max(w, abs(wr-wo)), max(xy, abs(dr/do-1)), max(e, abs(er/eo-1))
            left, right = paths(x, origins[0], ROLE), paths(y, origins[1], ROLE)
            same &= close_to(left, right) and close_to(right, left)
        ok = w <= .001 and max(xy, e) <= .02
        passed += ok
        matched += same
        total += 1
        print(label, pair, f"{n}/{m}", f"{w:.5f}", f"{xy:.3%}", f"{e:.3%}",
              "yes" if same else "no", "ok" if ok else "outside", flush=True)
    if not timed:
        print(f"{passed}/{total} within 2% XY and E, 0.001 mm width on every layer")
        print(f"{matched}/{total} within 0.02 mm on sampled paths after alignment")
        if strict and min(passed, matched) != total:
            raise ValueError("Lightning infill outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--strict", action="store_true")
    group = parser.add_mutually_exclusive_group()
    for mode in ("settings", "groups", "shapes", "timings", "voids"):
        group.add_argument("--"+mode, dest="mode", action="store_const", const=mode)
    args = parser.parse_args()
    if args.mode == "voids":
        for grouped in (False, True):
            for smooth in (False, True):
                check_voids(args.inspect, multiline=grouped, smooth=smooth, patterns=("lightning",))
    else:
        check_version(args.orca.resolve())
        run(args.orca.resolve(), args.inspect.resolve(), args.mode or "cube", args.strict)
