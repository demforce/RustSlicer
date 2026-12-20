"""Measure the transition above a counterbore against OrcaSlicer 2.5.4."""
import argparse
import csv
import json
import math
from pathlib import Path
from statistics import median
import tempfile

from bridge_support_benchmark import check_version
from compare_reference import crosses, parse
from conical_benchmark import center
from corner_benchmark import export
from fixtures import counterbore, save
from wall_benchmark import filament, metrics


def cases(sweep):
    if sweep:
        for radius, pilot, offset in [(3, 1, 0), (3.5, 1.5, 0), (4.5, 2, 0),
                                      (5, 1.5, 0), (4, 1.5, .5)]:
            for angle in (0, 30, 90, 135):
                yield radius, pilot, offset, dict(bridge_angle=angle)
        for option in (dict(thick_bridges=1), dict(bridge_flow=.8),
                       dict(bridge_density="75%"), dict(sparse_infill_density="15%"),
                       dict(wall_loops=1), dict(wall_loops=3)):
            yield 4, 1.5, 0, option
    else:
        for angle in (0, 45, 90, 180):
            yield 4, 1.5, 0, dict(bridge_angle=angle)


def profiles(sweep=False, directions=False):
    if directions:
        for aspect in (.75, 1., 1.2):
            for rotation in (0, 15, 30, 45, 65, 90):
                yield 4, 1.5, 0, dict(bridge_angle=0), aspect, rotation
        for angle in (30, 45, 90):
            yield 4, 1.5, 0, dict(bridge_angle=angle, relative_bridge_angle=1), 1., 0
    else:
        for case in cases(sweep):
            yield *case, 1., 0


def through(a, b, radius, sides):
    if sides == 4:
        return crosses(a, b, (-radius, -radius, radius, radius))
    # The disk inscribed in the faceted hole excludes tangencies.
    x, y = a
    dx, dy = b[0]-x, b[1]-y
    t = 0. if a == b else min(1., max(0., -(x*dx+y*dy)/(dx*dx+dy*dy)))
    return math.hypot(x+t*dx, y+t*dy) < radius*math.cos(math.pi/sides)


def measure(text, upstream, shape, mode):
    layers = parse(text, upstream, keep_rounded_reference=True)
    if len(layers) != 10 or any(abs(l.z-.2*i) > .00001 for i, l in enumerate(layers, 1)):
        raise ValueError("Unexpected Z planes")
    sides, radius, pilot, offset, aspect, rotation = shape
    sin, cos = math.sin(math.radians(rotation)), math.cos(math.radians(rotation))
    cx, cy = center(layers)
    spans, crossings, blocked = [], 0, 0
    for i, layer in enumerate(layers):
        gap = (radius if i < 6 else pilot) - .01
        shift = offset if i >= 6 else 0
        for segment, (role, _, length, _) in zip(layer.segments, layer.beads, strict=True):
            a, b = [(x-cx, y-cy) for x, y in segment]
            # Test in the unscaled part frame, compare rows in print coordinates.
            u, v = [(x*cos+y*sin-shift, (y*cos-x*sin)/aspect) for x, y in (a, b)]
            if through(u, v, gap, sides):
                if i == 6 and role == "Bridge" and mode == "sacrificiallayer":
                    blocked += 1
                else:
                    crossings += 1
            if role == "Bridge" and i == 6 and length >= 1.5:
                spans.append((a, b))
    roof = [layers[6]]
    width, length = metrics(roof, "Bridge") if spans else (0., 0.)
    wall = sum(filament(roof, role) for role in ("Inner wall", "Outer wall", "Overhang wall"))
    return dict(width=width, length=length, bridge=filament(roof, "Bridge"), wall=wall,
                layer=sum(e for *_, e in layers[6].beads), total=sum(e for l in layers for *_, e in l.beads),
                spans=spans, crossings=crossings, blocked=blocked,
                levels=[i for i, l in enumerate(layers) if "Bridge" in l.roles],
                rounded=sum(a == b for l in layers for a, b in l.segments),
                floating="Overhang wall" in layers[6].roles)


def compare(data, ref, mode):
    # Compare line positions along the normal of the longest reference
    # chord. Reversed rows and different start ends are equivalent here.
    worst = math.inf
    if data["spans"] and len(data["spans"]) == len(ref["spans"]):
        a, b = max(ref["spans"], key=lambda line: math.dist(*line))
        d = math.dist(a, b)
        nx, ny = (b[1]-a[1])/d, (a[0]-b[0])/d

        def rows(features):
            return sorted(sorted(nx*x+ny*y for x, y in pair) for pair in features["spans"])

        worst = max(abs(x-y) for u, v in zip(rows(data), rows(ref)) for x, y in zip(u, v))
    errors = {key+"_pct": 100*abs(data[key]/ref[key]-1) if ref[key] else math.inf
              for key in ["bridge", "length", "wall", "layer", "total"]}
    missing = (data["floating"] or ref["floating"] or data["levels"] != [6] or ref["levels"] != [6]
               or bool(data["blocked"]) != (mode == "sacrificiallayer")
               or bool(ref["blocked"]) != (mode == "sacrificiallayer"))
    matched = (not missing and not data["crossings"] and not ref["crossings"] and worst <= .02
               and abs(data["width"]-ref["width"]) <= .001 and errors["bridge_pct"] <= .5
               and errors["length_pct"] <= .5 and errors["wall_pct"] <= 3
               and errors["layer_pct"] <= 5 and errors["total_pct"] <= 5)
    return dict(passed=int(matched), rows=len(data["spans"]), orca_rows=len(ref["spans"]),
                normal_mm=worst, **errors, crossings=data["crossings"], orca_crossings=ref["crossings"],
                orca_rounded=ref["rounded"], missing=int(missing))


def run(args):
    check_version(args.orca)
    base = json.loads(Path("examples/counterbore.json").read_text())
    programs = {"Rust": args.inspect}
    if args.baseline:
        programs["Before"] = args.baseline
    results = []
    with tempfile.TemporaryDirectory(dir="fixtures") as folder:
        root = Path(folder).resolve()
        fixture = root / "step.stl"
        for sides in (4, 48):
            for r, pilot, offset, changes, aspect, rotation in profiles(args.sweep, args.directions):
                if args.fixed and changes.get("bridge_angle") == 0:
                    continue
                shape = sides, r, pilot, offset, aspect, rotation
                save(fixture, counterbore(r, pilot, sides, offset, aspect, rotation))
                for gen in ("arachne", "classic"):
                    for mode in ("partiallybridge", "sacrificiallayer"):
                        opts = base | changes | dict(wall_generator=gen, counterbore_hole_bridging=mode)
                        text, ms = export(args.orca, fixture, root, opts, args.repeats, True)
                        ref = measure(text, True, shape, mode)
                        for name, exe in programs.items():
                            text, elapsed = export(exe, fixture, root, opts, args.repeats, False)
                            data = measure(text, False, shape, mode)
                            results.append(dict(engine=name, sides=sides, radius=r, pilot=pilot, offset=offset,
                                                aspect=aspect, rotation=rotation, generator=gen,
                                                mode=mode, variant=json.dumps(changes),
                                                **compare(data, ref, mode), rust_ms=elapsed, orca_ms=ms))
    if args.csv:
        with args.csv.open("w", newline="") as file:
            writer = csv.DictWriter(file, results[0])
            writer.writeheader()
            writer.writerows(results)
    for name in programs:
        rows = [r for r in results if r["engine"] == name]
        passed = sum(r["passed"] for r in rows)
        print(f"{name} {passed}/{len(rows)} median bridge E error {median(r['bridge_pct'] for r in rows):.5f}% "
              f"median CLI ms {median(r['rust_ms'] for r in rows):.2f}/{median(r['orca_ms'] for r in rows):.2f}")
        if name == "Rust" and passed < len(rows) and args.strict:
            raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--csv", type=Path)
    suite = parser.add_mutually_exclusive_group()
    suite.add_argument("--sweep", action="store_true")
    suite.add_argument("--directions", action="store_true", help="Rotated pockets and relative angles")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--fixed", action="store_true", help="Exclude automatic bridge angles")
    args = parser.parse_args()
    args.orca = args.orca.resolve()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    if args.directions and args.fixed:
        parser.error("--directions has no fixed angles")
    run(args)
