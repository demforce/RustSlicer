"""Check Rust extrusion centerlines against each facet of an open pilot hole."""
import argparse
import json
import math
from pathlib import Path
import tempfile

from compare_reference import parse
from corner_benchmark import export
from fixtures import counterbore, save


def enters(a, b, normals, limit):
    # Intersect the segment parameter interval with each interior half-plane.
    lo, hi = 0., 1.
    for nx, ny in normals:
        start = nx*a[0] + ny*a[1]
        end = nx*b[0] + ny*b[1]
        if min(start, end) >= limit:
            return False
        if start >= limit:
            lo = max(lo, (limit-start)/(end-start))
        elif end >= limit:
            hi = min(hi, (limit-start)/(end-start))
        if hi <= lo:
            return False
    return True


def sharp_turns(layer):
    """Count near reversals on a continuous perimeter at the step."""
    turns = 0
    for i, ((a, b), (c, d)) in enumerate(zip(layer.segments, layer.segments[1:])):
        role = layer.beads[i][0]
        if b != c or role != layer.beads[i+1][0] or role not in ("Outer wall", "Inner wall"):
            continue
        u, v = b[0]-a[0], b[1]-a[1]
        x, y = d[0]-c[0], d[1]-c[1]
        l1, l2 = math.hypot(u, v), math.hypot(x, y)
        if min(l1, l2) > .02 and u*x + v*y <= -.75*l1*l2:
            turns += 1
    return turns


def check(text, n, aspect, rotation, shift):
    layers = parse(text, False)
    if len(layers) != 10 or [i for i, layer in enumerate(layers) if "Bridge" in layer.roles] != [6]:
        raise ValueError("Missing or unexpected bridge layer")
    cos, sin = math.cos(math.radians(rotation)), math.sin(math.radians(rotation))
    normals = [(math.cos(math.tau*(i+.5)/n), math.sin(math.tau*(i+.5)/n)) for i in range(n)]
    count = 0
    for i, layer in enumerate(layers):
        radius, dx = (4., 0.) if i < 6 else (1.5, shift)
        # Allow 0.002 mm in local coordinates for rounded exports and STL vertices.
        limit = radius*math.cos(math.pi/n)-.002
        for (role, *_), segment in zip(layer.beads, layer.segments, strict=True):
            a, b = [((x-20)*cos + (y-20)*sin - dx, ((y-20)*cos - (x-20)*sin)/aspect)
                    for x, y in segment]
            # Reject distant moves with a bounding box before testing all facets.
            if (max(min(abs(u), abs(v)) if u*v > 0 else 0 for u, v in zip(a, b)) < radius
                    and enters(a, b, normals, limit)):
                raise ValueError(f"{role} crosses the opening at Z={layer.z} from {a} to {b}")
            count += 1
    return count, sharp_turns(layers[6])


def run(inspect):
    base = json.loads(Path("examples/counterbore.json").read_text())
    jobs = segments = turns = affected = 0
    with tempfile.TemporaryDirectory() as d:
        folder = Path(d)
        mesh = folder/"test.stl"
        for n in (12, 24, 48, 96):
            for aspect, rotation, shift in ((1., 0, 0.), (.75, 30, 0.), (1.2, 67, .5), (.85, 117, -.3)):
                save(mesh, counterbore(4., 1.5, n, shift, aspect, rotation))
                for gen in ("classic", "arachne"):
                    for angle in (0, 37, 90):
                        settings = base | dict(wall_generator=gen, bridge_angle=angle,
                                               relative_bridge_angle=int(angle > 0))
                        text, _ = export(inspect, mesh, folder, settings, 1, False)
                        try:
                            count, sharp = check(text, n, aspect, rotation, shift)
                            segments += count
                            turns += sharp
                            affected += int(sharp > 0)
                        except ValueError as e:
                            raise ValueError((n, aspect, rotation, shift, gen, angle)) from e
                        jobs += 1
    print(f"{jobs} jobs, {segments} segments clear of the faceted openings")
    print(f"{turns} sharp perimeter turns across {affected} jobs on the transition layer")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    run(cli.parse_args().inspect.resolve())
