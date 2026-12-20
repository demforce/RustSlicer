"""Compile the pure Type1 sizing functions from an OrcaSlicer v2.5.4 source tree."""
import argparse
import csv
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess
import tempfile

# WipeTower.cpp does not expose the pre-slice estimate on the command line.
# Check the source revision before extracting the self-contained functions.
HASHES = {
    "hpp": "a43e53646412bb4b25965a49cf39bff31b8f80424081bb0887c80b9568a08630",
    "cpp": "870eec4683c3f8dda82c91f1bd9672c0d99beca256be36a43a70022adb80f117",
}
PRELUDE = """
#include <algorithm>
#include <cmath>
#include <iomanip>
#include <iostream>
#include <map>
#include <vector>
static constexpr double EPSILON = 1e-4;
struct WipeTower {
"""
MAIN = """
int main() {
    float w,h,d,spacing,extra;
    int other,dual;
    while (std::cin >> w >> h >> d >> spacing >> extra >> other >> dual) {
        const std::vector<WipeTower::PurgeEstimate> changes = {
            {45.f,0,0.f,1.75f},{60.f,other,dual ? 12.f : 0.f,1.75f}
        };
        const float minimum = WipeTower::get_limit_depth_by_height(h) + 1.25f*d;
        const float depth = WipeTower::estimate_tower_blocks_depth(changes,w,h,d,spacing);
        const float side = WipeTower::estimate_rib_tower_bbox_side(changes,w,h,d,spacing,8.f,extra,h);
        const float brim = WipeTower::estimate_brim_real_width(3.f,d,h,false);
        std::cout << std::setprecision(10) << std::max(minimum,depth) << " " << side << " " << brim << "\\n";
    }
}
"""


def compile_reference(root, exe):
    source = {}
    for ext, digest in HASHES.items():
        data = (root / "src/libslic3r/GCode" / ("WipeTower." + ext)).read_bytes().replace(b"\r\n", b"\n")
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Expected unmodified v2.5.4 WipeTower.{ext}")
        source[ext] = data.decode().splitlines(keepends=True)
    h, c = source["hpp"], source["cpp"]
    unit = "".join([PRELUDE, *h[48:60], *h[64:81], "};\n", c[50], *c[123:127], *c[1692:1827], MAIN])
    subprocess.run(["c++", "-std=c++17", "-O2", "-x", "c++", "-", "-o", exe], input=unit, text=True, check=True)


def compare(args, path):
    exe = path / "reference"
    compile_reference(args.source, exe)
    cases = list(product([35, 60], [.12, .2], [.2, .4, .6, .8], [1., 1.5, 2.], [0, 3], [0, 1], [0, 1]))
    data = "".join(" ".join(map(str, row)) + "\n" for row in cases)
    lines = subprocess.check_output([exe], input=data, text=True).splitlines()
    profile = path / "config.json"
    for case, line in zip(cases, lines, strict=True):
        w, h, d, spacing, extra, other, dual = case
        depth, side, brim = map(float, line.split())
        for wall in ["rectangle", "rib"]:
            profile.write_text(json.dumps(dict(enable_prime_tower=True, wipe_tower_type="type1", wipe_tower_wall_type=wall,
                filament_map=[1, 1+dual], prime_tower_width=w, layer_height=h, nozzle_diameter=d,
                prime_tower_infill_gap=spacing*100, wipe_tower_extra_rib_length=extra,
                filament_prime_volume=[45, 60], filament_change_length=[10, 12], filament_adhesiveness_category=[0, other])))
            p = json.loads(subprocess.check_output([args.estimate, "--transitions", profile],
                                                   input="T0\nT1\n", text=True))["tower_plan"]
            a = (p["width_mm"], p["depth_mm"], p["brim_mm"])
            b = (w, depth, brim) if wall == "rectangle" else (side, side, brim)
            error = max(abs(x-y) for x, y in zip(a, b))
            yield [*case, wall, *a, *b, error, error < .001]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, options.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow("width,height,nozzle,gap_ratio,extension,distinct_categories,dual,wall,rust_width,rust_depth,rust_brim,orca_width,orca_depth,orca_brim,error_mm,passed".split(","))
        results = list(compare(options, Path(tmp)))
        writer.writerows(results)
        print(len(results), "cases, maximum error (mm)", max(r[-2] for r in results))
        if not all(row[-1] for row in results):
            raise SystemExit("Tower size differs")
