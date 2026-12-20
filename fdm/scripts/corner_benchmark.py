"""Measure narrow solid paths and short-line flow around square bores."""
import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from bridge_support_benchmark import check_version
from compare_reference import crosses, parse
from fixtures import write
from flow_benchmark import commands
from reference_suite import reference

SOLID = "Internal solid infill"


def measure(text, upstream):
    layers = parse(text, upstream)
    if len(layers) != 10:
        raise ValueError("Expected ten layers")
    data = {}
    for i, layer in enumerate(layers):
        x, y, u, v = layer.bounds()
        center = ((x+u)*.5, (y+v)*.5)
        cx, cy = center
        bore = cx-2, cy-2, cx+2, cy+2
        if abs(layer.z-.2*(i+1)) > .00001:
            raise ValueError(f"Unexpected Z on layer {i+1}")
        if any(crosses(a, b, bore) for a, b in layer.segments):
            raise ValueError(f"Extrusion crosses the bore on layer {i+1}")
        if i not in (0, 1, 2, 7, 8, 9):
            continue
        role = {0: "Bottom surface", 9: "Top surface"}.get(i, SOLID)
        widths = []
        distance = filament = 0.
        for (a, b), (label, w, d, e) in zip(layer.segments, layer.beads, strict=True):
            if label != role:
                continue
            distance += d
            filament += e
            if role == SOLID:
                for k, c in enumerate(center):
                    if min(a[k], b[k]) <= c < max(a[k], b[k]):
                        widths.append((k, a[1-k] > center[1-k], w))
        data[i] = distance, filament, sorted(widths)
    return data


def errors(ours, ref):
    xy = raw = corrected = factor = width = face = 0.
    for i, (d, e, widths) in ref[1].items():
        length, actual, beads = ours[1][i]
        old, base = ours[0][i][1], ref[0][i][1]
        if min(d, e, base) <= 0:
            raise ValueError(f"Missing reference extrusion on layer {i+1}")
        if i in (0, 9):
            face = max(face, 100*abs(actual/e-1))
            continue
        if not widths:
            raise ValueError("Missing reference crossings")
        xy = max(xy, 100*abs(length/d-1))
        raw = max(raw, 100*abs(old/base-1))
        corrected = max(corrected, 100*abs(actual/e-1))
        factor = max(factor, 100*abs(actual/old-e/base) if old else 100.)
        if len(beads) != len(widths):
            width = float("inf")
        else:
            for a, b in zip(widths, beads):
                width = max(width, abs(a[2]-b[2]) if a[:2] == b[:2] else float("inf"))
    return xy, raw, corrected, factor, width, face


def export(exe, fixture, folder, settings, repeats, upstream):
    times = []
    profile = folder/"settings.json"
    profile.write_text(json.dumps(settings))
    previous = None
    for _ in range(repeats):
        if upstream:
            text = reference(exe, fixture, "arachne", folder, raw=True, timings=times,
                             overrides=settings | dict(slow_down_for_layer_cooling=0))
        else:
            start = time.perf_counter()
            text = subprocess.run([exe, fixture, "--profile", profile], check=True,
                                  text=True, capture_output=True).stdout
            times.append((time.perf_counter()-start)*1000)
            if previous and text != previous:
                raise ValueError("Non-deterministic Rust export")
            previous = text
    return text, median(times)


def middle_spans(loops):
    # Shift by two wall pitches to keep the residual span comparable.
    return (i*.001 + (loops-1)*.71416 for i in range(1775, 2101, 25))


def run(args):
    opts = json.loads(Path("examples/flow.json").read_text())
    programs = {"Orca": args.orca, "Rust": args.inspect}
    if args.baseline:
        programs["Before"] = args.baseline
    results = {name: [] for name in programs if name != "Orca"}
    print("engine loops thickness_mm layer2_XY_R/O_mm layer2_E_R/O_mm max_XY_pct max_raw_E_pct "
          "max_corrected_E_pct max_factor_pp max_width_mm max_face_E_pct PA_exact CLI_R/O_ms")
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        fixture = folder/"frame.stl"
        for loops in (1, 2, 3):
            settings = opts | dict(wall_loops=loops)
            # Sweep both sides of the three-to-four-bead corner transition.
            spans = middle_spans(loops) if args.middle else (
                i*.01 + (loops-2)*.71416 for i in range(190, 251, 5))
            for t in spans:
                write(fixture, 10, 14+2*t, (10+t, 14+t))
                for name, exe in programs.items():
                    upstream = name == "Orca"
                    raw, _ = export(exe, fixture, folder, settings | dict(
                        small_area_infill_flow_compensation=0), 1, upstream)
                    text, elapsed = export(exe, fixture, folder, settings, args.repeats, upstream)
                    data = measure(raw, upstream), measure(text, upstream)
                    pa = list(commands(text, upstream))
                    if pa != list(commands(raw, upstream)):
                        raise ValueError(f"{name}: small-area compensation affected PA")
                    if upstream:
                        ref, ref_pa, ref_ms = data, pa, elapsed
                        continue
                    delta = errors(data, ref)
                    same = bool(pa) and pa == ref_pa
                    results[name].append((*delta, same, elapsed, ref_ms))
                    print(name, loops, f"{t:.5f}", *(f"{a:.5f}/{b:.5f}" for a, b in
                          zip(data[1][1][:2], ref[1][1][:2])), *(f"{v:.5f}" for v in delta),
                          int(same), f"{elapsed:.2f}/{ref_ms:.2f}", flush=True)
    for name, rows in results.items():
        print(name, "median_XY_raw_E_corrected_E_factor_width_face",
              *(f"{median(col):.5f}" for col in list(zip(*rows))[:6]))
        print(name, "same_PA", sum(row[6] for row in rows), "of", len(rows),
              "median_CLI_ms", *(f"{median(col):.2f}" for col in list(zip(*rows))[7:]))
        print(name, "max_XY_raw_E_corrected_E_factor_width_face",
              *(f"{max(col):.5f}" for col in list(zip(*rows))[:6]))
        passed = sum(xy <= 5 and raw <= 5 and corrected <= 6 and factor <= 3 and width <= .02 and face <= 2
                     for xy, raw, corrected, factor, width, face, *_ in rows)
        print(name, "solid_and_faces_within_tolerance", passed, "of", len(rows))
        if args.strict and name == "Rust" and passed != len(rows):
            raise ValueError("Solid paths outside tolerance")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--middle", action="store_true", help="test the split middle bead and adjacent spans")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--repeats", type=int, default=1)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    args.orca = args.orca.resolve()
    check_version(args.orca)
    run(args)
