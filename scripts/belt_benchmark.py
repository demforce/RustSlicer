"""Compare Rust XYZ with OrcaSlicer v2.5.4's C++ writer in the same logical frame."""
import argparse
import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import subprocess
import tempfile

HASHES = """
de36f60dd4284e1383abddb97b851bee7e74445a5e8eaf18c3a5172a42a5a238  BeltTransform.cpp
5c22713365549dc0aee755c96758be26b594c3c591ddd97627b6b49139a42038  GCode/BeltBackTransform.hpp
27fb4188f8ec7955b4f6f7cf6ef304e66df07fc09131fc341e8f825bfb3b9bc2  GCode/BeltBackTransform.cpp
294bc99c654d9d9e06870f6ecba69d17a5764e16d828afaf9db168e8fa904bd0  GCode/MachineFrameTransform.hpp
5f4f960ab3e924b75c0e56ba4e173aa25360432d1c211ce0c6895588c0d54158  GCode/MachineFrameTransform.cpp
249bf3e766bdb7027abfdae9f201983de4132d2b1eaa10f134d85418dbf71f34  GCode/MachineKinematics.hpp
a9187ccad1e7078067d12ba5aba03036ce677b591f2e088227be9f267639d282  GCode/MachineKinematics.cpp
987a3796c3775aed423b092ed4094009308c9b85fa9e440c37faa49cd94ec947  GCode/BeltKinematics.hpp
aa054092582391096fa5069c603097841c23da2878cb3c9e025df3cbce2e5055  GCode/BeltKinematics.cpp
"""

# Only configuration holders and the degree conversion are supplied here.
# Compile the original forward rotation, inverse, axis map, shear and scaling.
HEADER = r"""
#include <Eigen/Geometry>
#include <iostream>
#include <iomanip>
namespace Slic3r {
using Matrix3d=Eigen::Matrix3d;
using Transform3d=Eigen::Affine3d;
using Vec3d=Eigen::Vector3d;
constexpr double EPSILON=1e-4;
enum class BeltRotationAxis { None, X, Y, Z };
namespace Geometry { double deg2rad(double v){return v*M_PI/180.;} }
template<class T> struct Field{T value;};
struct PrintConfig{
    Field<bool> belt_printer{true}, belt_frame_tilt_decouple;
    Field<double> belt_slice_rotation_angle, belt_frame_tilt_angle;
    Field<BeltRotationAxis> belt_slice_rotation;
};
struct BeltTransformPipeline{
    static Matrix3d build_rotation_matrix(const PrintConfig&, bool *active=nullptr);
    static Transform3d build_forward_transform(const PrintConfig&);
};
}
"""
MAIN = r"""
}
int main(){
    using namespace Slic3r;
    PrintConfig c;
    int a, x, y, z;
    Vec3d max, p;
    std::cout << std::setprecision(17);
    while(std::cin >> a >> c.belt_slice_rotation_angle.value
          >> c.belt_frame_tilt_decouple.value >> c.belt_frame_tilt_angle.value
          >> x >> y >> z >> max[0] >> max[1] >> max[2] >> p[0] >> p[1] >> p[2]){
        c.belt_slice_rotation.value=BeltRotationAxis(a);
        BeltKinematics device(c);
        device.set_build_volume_max(max);
        device.set_axis_remap(x,y,z);
        std::cout << device.to_machine(p).transpose() << "\n";
    }
}
"""


def compile_reference(args, folder):
    files = {}
    for entry in HASHES.strip().splitlines():
        digest, name = entry.split()
        contents = (args.source / "src/libslic3r" / name).read_bytes()
        if hashlib.sha256(contents).hexdigest() != digest:
            raise ValueError(f"Expected v2.5.4 source for {name}")
        files[name] = "\n".join(line for line in contents.decode().splitlines()
                                if not line.startswith("#include")) + "\n"
    rotation = files["BeltTransform.cpp"].split("Transform3d BeltTransformPipeline::build_gcode_back_transform")[0]
    code = HEADER + rotation + "}\n"
    for part in ["MachineKinematics", "MachineFrameTransform", "BeltBackTransform", "BeltKinematics"]:
        code += files[f"GCode/{part}.hpp"]
        code += files[f"GCode/{part}.cpp"].split("void install_belt_kinematics")[0]
    exe = folder / "reference"
    subprocess.run(["g++", "-std=c++17", "-I", args.eigen, "-o", exe, "-x", "c++", "-"],
                   input=code + MAIN, text=True, check=True)
    return exe


def requests():
    points = [[0, 0, 0], [3.125, -2.7, 5], [-80, 110.9, 0.3], [190, 53.8, 77.3]]
    angles = [(a, None) for a in [-180, -90, -45, -0.0001, 0, 0.001, 30, 45, 70, 90, 180]]
    angles += [(a, tilt) for a in [0, 45, -60] for tilt in [-89.9, -30, 0, 55, 89.9]]
    names = [f"{s}_{k}" for s in ["pos", "neg", "rev"] for k in "xyz"]
    remaps = [(0, 1, 2), (6, 2, 1), (2, 0, 1), (3, 4, 5), (8, 6, 7), (4, 5, 3),
              (1, 2, 0), (7, 8, 6), (5, 3, 4)]
    maximum = [202.5, 334, 115]
    for axis, (angle, tilt), remap, point in itertools.product(range(4), angles, remaps, points):
        cfg = dict(belt_printer=True, belt_slice_rotation=["none", "x", "y", "z"][axis],
                   belt_slice_rotation_angle=angle, belt_frame_tilt_decouple=tilt is not None,
                   belt_frame_tilt_angle=45 if tilt is None else tilt)
        cfg.update({f"gcode_remap_{k}": names[i] for k, i in zip("xyz", remap)})
        params = [axis, angle, int(tilt is not None), cfg["belt_frame_tilt_angle"], *remap, *maximum, *point]
        yield " ".join(map(str, params)), dict(profile=cfg, max=maximum, point=point)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--eigen", type=Path, default=Path("/usr/include/eigen3"))
    parser.add_argument("--rust", type=Path, default=Path("target/release/examples/belt"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    cases, rust = zip(*requests())
    with tempfile.TemporaryDirectory() as tmp:
        exe = compile_reference(args, Path(tmp))
        ref = subprocess.check_output([exe], input="\n".join(cases), text=True).splitlines()
    result = subprocess.check_output([args.rust], input="\n".join(map(json.dumps, rust)), text=True).splitlines()
    worst = 0.
    with args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["profile", "point", "orca", "rust", "max_error_mm"])
        for request, predicted, actual in zip(rust, ref, result, strict=True):
            oracle = list(map(float, predicted.split()))
            observed = json.loads(actual)
            differences = [abs(a-b) for a, b in zip(oracle, observed, strict=True)]
            if len(differences) != 3 or not all(map(math.isfinite, differences)):
                raise ValueError(request)
            worst = max(worst, *differences)
            writer.writerow([json.dumps(request["profile"]), request["point"], oracle, observed, max(differences)])
    print(f"{len(result)} points, worst coordinate error {worst:.4g} mm")
    if worst > 1e-8:
        raise ValueError("Coordinate tolerance exceeded")


if __name__ == "__main__":
    main()
