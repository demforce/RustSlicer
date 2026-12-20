"""Compare geometry of the offline purge prism with the v2.5.4 GUI calculation."""
import argparse
import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import subprocess
import tempfile

DIGEST = "9a27e9d5b523cff4e761cbed720faa5598efb0bf4508f47423f62a964b896c12"
HEADER = r"""
#include <bits/stdc++.h>
enum class BeltRotationAxis { X, Y };
constexpr double EPSILON=1e-4;
namespace Geometry { double deg2rad(double v){return v*M_PI/180.;} }
struct Config {
    double width;
    bool has(const char*) const{return true;}
    double opt_float(const char*) const{return width;}
} print_config;
struct Bounds {
    bool defined=true;
    struct {double x(){return 220.;} double y(){return 220.;}} max;
} bed_ext;
int main(){
    struct {BeltRotationAxis value;} axis, *axis_opt=&axis;
    struct {double value;} angle, *angle_opt=&angle;
    const double gap=1., inset=1., layer_h=0.2, printable_height=250., prime_volume=45.;
    const double plate_origin[]={0.,0.};
    const double x_min=106., x_max=114., y_min=106., y_max=114., z_max=2.;
    std::vector<double> matrix={0,40,45,50,0,40,45,50,0};
    const double multiplier=0.9;
    int count;
    bool use_matrix;
    char a;
    std::cout << std::setprecision(17);
    while(std::cin >> a >> angle.value >> print_config.width >> count >> use_matrix){
        axis.value=a=='x'?BeltRotationAxis::X:BeltRotationAxis::Y;
        std::vector<int> filaments(count);
        std::iota(filaments.begin(),filaments.end(),1);
"""
FOOTER = r"""
        std::cout << n_islands << " " << width << " " << max_flush << " " << height << " "
                  << length << " " << (belt_is_y?lat_center:belt_center) << " "
                  << (belt_is_y?belt_center:lat_center) << "\n";
    }
}
"""


def compile_reference(source, folder):
    raw = (source / "src/slic3r/GUI/BeltPurgeTower.cpp").read_bytes()
    if hashlib.sha256(raw).hexdigest() != DIGEST:
        raise ValueError("Expected OrcaSlicer v2.5.4 source")
    lines = raw.decode().splitlines(keepends=True)
    # Supply the fixture, configuration accessors and matrix rather than
    # constructing a wxWidgets application. Keep upstream arithmetic intact.
    spans = [(139, 145), (247, 260), (265, 266), (272, 281), (289, 292), (330, 349)]
    code = HEADER + "".join("".join(lines[a-1:b]) for a, b in spans) + FOOTER
    exe = folder / "reference"
    subprocess.run(["g++", "-std=c++17", "-o", exe, "-x", "c++", "-"], input=code, text=True, check=True)
    return exe


def run(args, folder):
    exe = compile_reference(args.source, folder)
    cfg = json.loads(Path("examples/planning/belt-floor.json").read_text())
    materials = json.loads(Path("examples/planning/belt-purge.json").read_text())
    cases = list(itertools.product("xy", [30, 45, 60], [1, 25, 35, 75], [2, 3], [0, 1]))
    data = "\n".join(" ".join(map(str, row)) for row in cases)
    reference = subprocess.check_output([exe], input=data, text=True).splitlines()
    a, b = folder / "geometry.json", folder / "slots.json"
    for case, expected in zip(cases, reference, strict=True):
        axis, angle, width, count, matrix = case
        a.write_text(json.dumps(cfg | dict(belt_slice_rotation=axis, belt_slice_rotation_angle=angle,
                                          belt_purge_tower_width=width, brim_type="no_brim")))
        b.write_text(json.dumps(materials | dict(internal_solid_filament_id=count, purge_in_prime_tower=matrix)))
        proc = subprocess.run([args.inspect, "fixtures/cube.stl", "--center-on-bed", "--profile", a,
                               "--material-plan", b], text=True, capture_output=True, timeout=30)
        if proc.returncode:
            raise ValueError((case, proc.stderr[-250:]))
        plan = json.loads(proc.stdout)
        prism = plan["belt_purge_tower"]
        values = [prism[k] for k in ("islands", "width_mm", "worst_change_mm3", "height_mm", "length_mm")]
        values.extend(prism["center_mm"])
        delta = max(abs(v-w) for v, w in zip(values, map(float, expected.split()), strict=True))
        balance = plan["requested_mm3"] - plan["credited_mm3"] - plan["tower_mm3"] - plan["external_mm3"]
        if not math.isfinite(delta) or delta > 1e-8 or abs(balance) > 1e-7:
            raise ValueError((case, values, expected, balance))
        yield [*case, *values, delta, plan["changes"], plan["tower_mm3"], plan["external_mm3"]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["axis", "angle", "width_input", "slots", "matrix", "islands", "width_mm", "worst_mm3",
                         "height_mm", "length_mm", "cx_mm", "cy_mm", "max_error", "changes", "tower_mm3", "external_mm3"])
        rows = list(run(args, Path(tmp)))
        writer.writerows(rows)
        print(len(rows), "cases, maximum difference", max(r[-4] for r in rows))
