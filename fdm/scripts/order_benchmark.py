"""Compare island visits, wall geometry and XY travel against OrcaSlicer 2.5.4."""
import argparse
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from compare_reference import parse
from fixtures import ORDER_LAYOUTS
from reference_suite import reference
from travel_benchmark import events
from wall_benchmark import filament, metrics


def visits(layer, offsets, fill):
    # The CLIs use different plate origins. Register on outer wall bounds.
    x0, y0, _, _ = layer.bounds()
    route = []
    roles = [[] for _ in offsets]
    for (a, b), (role, *_) in zip(layer.segments, layer.beads, strict=True):
        indices = [i for i, (x, y) in enumerate(offsets)
                   if all(-.001 <= u-x0-x <= 7.601 and -.001 <= v-y0-y <= 7.601
                          for u, v in (a, b))]
        if len(indices) != 1:
            raise ValueError(f"Unassigned extrusion {a} -> {b}")
        island = indices[0]
        if not route or route[-1] != island:
            route.append(island)
        if not roles[island] or roles[island][-1] != role:
            roles[island].append(role)
    expected = ["Inner wall", "Outer wall"] + (["Sparse infill"] if fill else [])
    if sorted(route) != list(range(len(offsets))) or any(r != expected for r in roles):
        raise ValueError(f"Interleaved or incomplete visits: {route} {roles}")
    return route


def run(orca, inspect):
    print("model order density exact_layers travel_mm retractions outer_E_mm (Rust/Orca)")
    base = dict(wall_loops=2, top_shell_layers=0, bottom_shell_layers=0,
                resolution=.001, brim_type="no_brim", retraction_length=.8,
                retraction_minimum_travel=2, retract_when_changing_layer=0, z_hop=0,
                use_relative_e_distances=0, infill_direction=0)
    for name, offsets in ORDER_LAYOUTS.items():
        fixture = Path("fixtures", name+".stl").resolve()
        for strategy in ("default", "snake", "best_of", "as_obj_list"):
            for density in ([0, 15] if name == "islands" else [0]):
                options = base | dict(print_order=strategy, sparse_infill_density=f"{density}%")
                times, ref_times = [], []
                repeats = 3 if (name, strategy) == ("order-large", "default") else 1
                for _ in range(repeats):
                    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
                        directory = Path(tmp).resolve()
                        ref = reference(orca, fixture, "arachne", directory,
                                        overrides=options | {"wipe": 0}, timings=ref_times)
                        source = (directory/"plate_1.gcode").read_text()
                        profile = directory/"order.json"
                        profile.write_text(json.dumps(options))
                        start = time.perf_counter()
                        code = subprocess.check_output([inspect, fixture, "--profile", profile],
                                                       stderr=subprocess.PIPE, text=True)
                        times.append(1000*(time.perf_counter()-start))
                        rust = parse(code, False)
                exact = 0
                if len(ref) != 10 or len(rust) != 10:
                    raise ValueError("Expected ten layers")
                for a, b in zip(rust, ref):
                    if abs(a.z-b.z) > .00001:
                        raise ValueError("Layer heights")
                    exact += visits(a, offsets, density) == visits(b, offsets, density)
                    for role in ("Inner wall", "Outer wall"):
                        def stats(layer):
                            return (*metrics([layer], role), filament([layer], role))
                        if any(abs(u/v-1) > .005 for u, v in zip(stats(a), stats(b))):
                            raise ValueError(f"{role}: width, length or filament")
                xy, other = (sum(l.travel for l in layers) for layers in (rust, ref))
                e, e_ref = (filament(layers, "Outer wall") for layers in (rust, ref))
                pulls = len(events(code, False, 0)[0])
                expected = len(events(source, True, 0)[0])
                print(name, strategy, density, exact, f"{xy:.2f}/{other:.2f}",
                      f"{pulls}/{expected}", f"{e:.4f}/{e_ref:.4f}", flush=True)
                if repeats > 1:
                    print("median_cli_ms", f"{statistics.median(times):.2f}/{statistics.median(ref_times):.2f}")
                if exact != 10:
                    raise ValueError("Unexpected visit order")
                if pulls != expected or abs(xy/other - 1) > .05:
                    raise ValueError("Travel or retraction mismatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("orca", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    run(args.orca.resolve(), args.inspect.resolve())
