"""Compare linear, absolute-XY simulation and OrcaSlicer v2.5.4 G-code."""
import argparse
from dataclasses import dataclass, field
import math
from pathlib import Path


@dataclass
class Layer:
    z: float = 0
    travel: float = 0
    travel_segments: list = field(default_factory=list)
    extrusion: float = 0
    beads: list = field(default_factory=list)
    walls: list = field(default_factory=list)
    roles: set = field(default_factory=set)
    segments: list = field(default_factory=list)
    wall_motion: list = field(default_factory=list)
    bridge_feeds: dict = field(default_factory=dict)
    support_feeds: dict = field(default_factory=dict)
    iron_heights: set = field(default_factory=set)
    fill_heights: dict = field(default_factory=dict)

    def bounds(self):
        if not self.walls:
            raise ValueError(f"No outer wall at Z={self.z}")
        xs, ys = zip(*self.walls)
        return min(xs), min(ys), max(xs), max(ys)


def parse(text, reference, include_adhesion=False, *, record_travel=False, keep_rounded_reference=False):
    numbered = text.startswith("N1 ")
    if not reference and not text.startswith(("N1 " if numbered else "") + "; SIMULATION ONLY"):
        raise ValueError("Missing simulation header")
    marker = ";LAYER_CHANGE" if reference else ";LAYER:"
    layers = []
    pos = {}
    e = 0
    z = feed = 0
    relative = False
    width = height = None
    role = ""
    for index, line in enumerate(text.splitlines(), 1):
        if numbered:
            prefix = f"N{index} "
            if not line.startswith(prefix):
                raise ValueError(f"Incorrect G-code line number at line {index}")
            line = line[len(prefix):]
        if line.startswith(marker):
            layers.append(Layer())
            if not reference:
                role = ""
        if line.startswith(";HEIGHT:"):
            height = float(line[8:])
        if line.startswith(";WIDTH:"):
            width = float(line[7:])
        if line.startswith(";TYPE:"):
            role = line[6:].strip()
        if layers and reference and line.startswith(";Z:"):
            layers[-1].z = float(line[3:])
        words = line.partition(";")[0].split()
        if not words:
            continue
        command = words[0]
        if command in ("M82", "M83"):
            relative = command == "M83"
        if command in ("G91", "G2", "G3"):
            raise ValueError("Use absolute XY and disable arc fitting")
        if command not in ("G0", "G1", "G92"):
            continue
        values = {w[0]: float(w[1:]) for w in words[1:] if w[0] in "XYZEF"}
        if not all(map(math.isfinite, values.values())):
            raise ValueError("Non-finite move")
        previous_z, z = z, values.get("Z", z)
        feed = values.get("F", feed)
        old = pos.copy()
        pos.update({k: v for k, v in values.items() if k in "XY"})
        if command == "G92":
            e = values.get("E", e)
            continue
        delta = values.get("E", 0) if relative else values.get("E", e) - e
        e += delta
        if not layers:
            continue
        layer = layers[-1]
        if not reference and "Z" in values and not layer.z:
            layer.z = values["Z"]
        if len(old) != 2 or not ({"X", "Y"} & values.keys()):
            continue  # Exclude initial positioning to different plate origins.
        a, b = (old["X"], old["Y"]), (pos["X"], pos["Y"])
        length = math.dist(a, b)
        if delta > 0 and role != "Custom" and (include_adhesion or role not in ("Skirt", "Brim")):
            # A sub-micron reference edge can round to identical XY and
            # one positive tick of E. Keep both its point and its filament
            # for callers that explicitly handle these degenerate segments.
            rounded = reference and keep_rounded_reference and delta <= 1e-5 + 1e-10
            if not role or (not length and not rounded):
                raise ValueError(f"Unclassified or zero-length extrusion at Z={layer.z}")
            layer.roles.add(role)
            if role in ("Internal solid infill", "Sparse infill"):
                layer.fill_heights.setdefault(role, set()).add(height)
            layer.beads.append((role, width, length, delta))
            layer.segments.append((a, b))
            layer.extrusion += length
            if role in ("Support", "Support interface", "Ironing", "Skirt", "Brim"):
                layer.support_feeds.setdefault(role, set()).add(feed)
                if role == "Ironing":
                    layer.iron_heights.add(height)
            if role in ("Bridge", "Overhang wall", "Internal Bridge"):
                layer.bridge_feeds.setdefault(role, set()).add(feed)
            if role == "Outer wall":
                layer.walls.extend([a, b])
                layer.wall_motion.append((previous_z, z, feed, length, delta))
        elif delta <= 0:
            layer.travel += length
            if record_travel:
                layer.travel_segments.append((a, b))
    if not layers:
        raise ValueError("Missing layer markers")
    return layers


def crosses(a, b, rect):
    """Clip the entire segment against the open rectangle, including short chords."""
    lo, hi = 0., 1.
    for i in range(2):
        start, end = rect[i], rect[i+2]
        if a[i] == b[i]:
            if not start < a[i] < end:
                return False
        else:
            t, u = ((x-a[i])/(b[i]-a[i]) for x in (start, end))
            lo, hi = max(lo, min(t, u)), min(hi, max(t, u))
    return lo < hi


# Exclusions relative to the center of the outer-wall envelope.
VOIDS = {
    "hole": [(-2, -2, 2, 2)],
    "nested": [(-7, -7, -3, 7), (3, -7, 7, 7), (-7, -7, 7, -3), (-7, 3, 7, 7)],
    "bracket": [(-2, -2, 7, 7)],
    "islands": [(-1, -9, 1, 9), (-9, -1, 9, 1)],
}


def compare(rust, orca, fixture="", tolerance=0.01):
    if len(rust) != len(orca):
        raise ValueError(f"Layer count {len(rust)} vs {len(orca)}")
    max_error = 0
    previous = 0
    for i, (a, b) in enumerate(zip(rust, orca), 1):
        if a.z <= previous or abs(a.z-b.z) > 1e-5:
            raise ValueError(f"Layer {i}: Z {a.z} vs {b.z}")
        previous = a.z
        envelopes = []
        for layer in (a, b):
            x, y, u, v = layer.bounds()
            envelopes.append((u-x, v-y))
            for rect in VOIDS.get(fixture, []):
                box = tuple(xy+origin for xy, origin in zip(rect, [(x+u)/2, (y+v)/2]*2))
                if any(crosses(p, q, box) for p, q in layer.segments):
                    raise ValueError(f"Layer {i}: extrusion crosses excluded region {box}")
        error = max(abs(j-k) for j, k in zip(*envelopes))
        if error > tolerance + 1e-6:
            raise ValueError(f"Layer {i}: envelope {envelopes} exceeds tolerance")
        max_error = max(max_error, error)
    print(f"{fixture} {len(rust)} layers, max wall error {max_error:.4f} mm"
          " (Rust / OrcaSlicer 2.5.4)")
    for metric in ("extrusion", "travel"):
        totals = [sum(getattr(layer, metric) for layer in data) for data in (rust, orca)]
        worst = max(abs(getattr(a, metric)-getattr(b, metric)) for a, b in zip(rust, orca))
        print(f"  {metric} {totals[0]:.1f} / {totals[1]:.1f} mm, max layer delta {worst:.1f} mm")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--fixture")
    parser.add_argument("--tolerance", type=float, default=0.01)
    args = parser.parse_args()
    compare(parse(args.rust.read_text(), False), parse(args.orca.read_text(), True),
            args.fixture or args.rust.stem.removesuffix(".simulation"), args.tolerance)
