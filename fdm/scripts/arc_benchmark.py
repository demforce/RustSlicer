"""Measure G2/G3 exports against OrcaSlicer and the original Rust polylines."""
import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path

from bridge_support_benchmark import check_version
from reference_suite import pair


def cases(sweep=False):
    profile = json.loads(Path("examples/arcs.json").read_text())
    if sweep:
        for pattern in ("gyroid", "tpmsd", "tpmsfk"):
            for angle in (0, 30, 45, 90):
                for density in (15, 20, 30, 40):
                    yield f"{pattern}_{angle}_{density}", "cylinder", profile | dict(
                        sparse_infill_pattern=pattern, sparse_infill_density=f"{density}%",
                        minimum_sparse_infill_area=0, infill_direction=angle)
        return
    for name in ("cube", "cylinder", "tube", "oval", "bushing"):
        yield name, name, profile
    for label, change in (
        ("classic", dict(wall_generator="classic")),
        ("clockwise", dict(wall_direction="cw")),
        ("relative", dict(use_relative_e_distances=1)),
        ("loose", dict(resolution=.025)),
        ("fine", dict(resolution=.001)),
        ("standard", dict(high_precision_gcode=0)),
        ("seam", dict(seam_gap="10%")),
        ("two_walls", dict(wall_loops=2)),
        ("sparse_only", dict(enable_arc_fitting="sparse_infill")),
    ):
        yield label, "cylinder", profile | change
    for name in ("cube", "cylinder"):
        for pattern in ("gyroid", "tpmsd", "tpmsfk"):
            for mode in ("enabled", "sparse_infill"):
                yield f"{name}_{pattern}_{mode}", name, profile | dict(
                    sparse_infill_pattern=pattern, sparse_infill_density="20%",
                    minimum_sparse_infill_area=0, infill_direction=0, enable_arc_fitting=mode)


@dataclass
class Move:
    role: str
    start: tuple
    end: tuple
    length: float
    filament: float
    center: tuple | None
    ccw: bool


def paths(text, upstream, mode, grid):
    marker = ";LAYER_CHANGE" if upstream else ";LAYER:"
    layers = []
    role, relative, e, pos = "", False, 0., None
    for line in text.splitlines():
        if line.startswith(marker):
            layers.append([])
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        words = line.partition(";")[0].split()
        if not words:
            continue
        cmd = words[0]
        if cmd in ("M83", "M82"):
            relative = cmd == "M83"
        if cmd == "G91":
            raise ValueError("Unexpected relative positioning")
        if cmd not in ("G0", "G1", "G2", "G3", "G92"):
            continue
        v = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYEIJ"}
        if not all(map(math.isfinite, v.values())):
            raise ValueError("Non-finite move")
        if cmd == "G92":
            e = v.get("E", e)
            continue
        delta = v.get("E", 0) if relative else v.get("E", e)-e
        e += delta
        if not ("X" in v or "Y" in v):
            continue
        start = pos
        pos = v.get("X", pos and pos[0]), v.get("Y", pos and pos[1])
        if delta <= 0 or not layers or role == "Custom":
            continue
        length, center = math.dist(start, pos), None
        if cmd in ("G2", "G3"):
            if mode == "disabled" or (mode == "sparse_infill" and role != "Sparse infill"):
                raise ValueError(f"{mode} has arc on {role}")
            center = start[0]+v["I"], start[1]+v["J"]
            radius = math.dist(start, center)
            if not length or not radius or abs(math.dist(pos, center)-radius) > 2.1*grid:
                raise ValueError(f"Inconsistent radii at {line}")
            a, b = [math.atan2(y-center[1], x-center[0]) for x, y in (start, pos)]
            length = radius * ((b-a if cmd == "G3" else a-b) % math.tau)
        layers[-1].append(Move(role, start, pos, length, delta, center, cmd == "G3"))
    if not layers or not all(layers):
        raise ValueError("Missing extrusion layer")
    return layers


def verify(original, fitted, settings, grid):
    """Match every Rust arc to its source chords and test the radial extrema."""
    worst = 0.
    for lines, arcs in zip(original, fitted, strict=True):
        source = iter(lines)
        for arc in arcs:
            m = next(source)
            if m.start != arc.start:
                raise ValueError("Discontinuous export")
            if not arc.center:
                if arc.end != m.end or arc.role != m.role:
                    raise ValueError("Changed linear segment")
                continue
            tolerance = .04 if arc.role == "Sparse infill" else settings["resolution"]
            r = math.dist(arc.start, arc.center)
            while True:
                a, b = (complex(*p)-complex(*arc.center) for p in (m.start, m.end))
                d = b-a
                if m.role != arc.role or ((a.conjugate()*b).imag > 0) != arc.ccw:
                    raise ValueError("Arc crosses a role boundary or reverses")
                foot = a + d * min(1., max(0., -(a/d).real))
                error = max(abs(abs(p)-r) for p in (a, b, foot))
                if error > tolerance + 3*grid:
                    raise ValueError(f"Arc deviation {error} exceeds {tolerance} plus rounding")
                worst = max(worst, error)
                if m.end == arc.end:
                    break
                m = next(source)
        if next(source, None):
            raise ValueError("Unconsumed extrusion")
    return worst


def run(orca, inspect, repeats, strict, sweep):
    print("case arcs_R/O moves_R/O bytes_before_R/O bytes_after_R/O max_radial_R_mm "
          "max_length_error_pct max_E_error_pct CLI_median_R/O_ms")
    passed = count = 0
    for label, name, settings in cases(sweep):
        grid = .0001 if settings["high_precision_gcode"] else .001
        before, _ = pair(orca, inspect, name, settings | dict(enable_arc_fitting="disabled"), 1)
        after, times = pair(orca, inspect, name, settings, repeats)
        layers = [paths(text, i, settings["enable_arc_fitting"], grid) for i, text in enumerate(after)]
        original = paths(before[0], False, "disabled", grid)
        radial = verify(original, layers[0], settings, grid)
        errors = [0., 0.]
        for left, right in zip(*layers, strict=True):
            for role in {m.role for m in left+right}:
                for i, key in enumerate(("length", "filament")):
                    a, b = [sum(getattr(m, key) for m in layer if m.role == role) for layer in (left, right)]
                    errors[i] = max(errors[i], 100*abs(a-b)/max(b, 1e-8))
        moves = [[m for layer in ls for m in layer] for ls in layers]
        arcs = [sum(bool(m.center) for m in ms) for ms in moves]
        sizes = ["/".join(str(len(x)) for x in group) for group in (moves, before, after)]
        print(label, "/".join(map(str, arcs)), *sizes, f"{radial:.6f}", *(f"{v:.4f}" for v in errors),
              "%.2f/%.2f" % times, flush=True)
        passed += max(errors) <= 1 and bool(arcs[0]) == bool(arcs[1])
        count += 1
    print(f"within_1pct_per_role_and_layer_and_same_arc_presence {passed}/{count}")
    if strict and passed != count:
        raise ValueError("Arc comparison outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--sweep", action="store_true", help="Vary pattern, angle and density on the cylinder")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    check_version(args.orca.resolve())
    run(args.orca.resolve(), args.inspect.resolve(), args.repeats, args.strict, args.sweep)
