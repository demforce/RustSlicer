"""Compare SLA cavities with the OpenVDB path from OrcaSlicer 2.5.4."""
import argparse
import csv
import itertools
import json
from pathlib import Path
import statistics
import subprocess
import tempfile

import fixtures
from resin_benchmark import extract


def reference(src, tmp, eigen, headers):
    src = src / "src/libslic3r"
    hollow = extract(src/"SLA/Hollowing.cpp", "589f0a265dcd5ff2b7053c88eb4415e88c36625feb57c070fee11086b41f1d6b")
    header = extract(src/"OpenVDBUtils.hpp", "9e3f98010baaa90447f45574528f4a6261f887d62d57345129b3035a68442b78")
    utils = extract(src/"OpenVDBUtils.cpp", "bb824551c31aaf82578640dac635dd366c8bd3f96c549b3cbfc1ce53b7548a63")
    # All inputs have one connected, oriented component. Supply storage,
    # progress callbacks and volume integration around upstream functions.
    code = r"""
#include <Eigen/Geometry>
#include <openvdb/openvdb.h>
#include <openvdb/tools/MeshToVolume.h>
#include <openvdb/tools/VolumeToMesh.h>
#include <openvdb/tools/Composite.h>
#include <openvdb/tools/LevelSetRebuild.h>
#include <tbb/global_control.h>
#include <iostream>
#include <iomanip>
#include <optional>
#define L(x) x
#define BOOST_LOG_TRIVIAL(x) std::cerr
namespace Slic3r{
using Vec3f=Eigen::Vector3f;
using Vec3d=Eigen::Vector3d;
using Vec3i32=Eigen::Vector3i;
constexpr double EPSILON=1e-4;
struct indexed_triangle_set{
    std::vector<Vec3f> vertices;
    std::vector<Vec3i32> indices;
    bool empty()const{return indices.empty();}
};
std::vector<indexed_triangle_set> its_split(const indexed_triangle_set& m){return {m};}
double its_volume(const indexed_triangle_set& m){
    double v=0;
    for(const auto& t:m.indices){
        auto point=[&](int i)->Vec3d{return m.vertices.at(t[i]).cast<double>();};
        v+=point(0).dot(point(1).cross(point(2)));
    }
    return std::abs(v/6);
}
""" + header(21, 47) + utils(37, 149) + r"""
struct TriangleMesh{indexed_triangle_set its;};
struct JobController{
    bool stopcondition() const{return false;}
    void statuscb(int,const char*)const{}
};
struct HollowingConfig{double min_thickness, quality, closing_distance;};
struct Interior{
    indexed_triangle_set mesh;
    openvdb::FloatGrid::Ptr gridptr;
    double closing_distance,thickness,voxel_scale,nb_in,nb_out;
};
using InteriorPtr=std::unique_ptr<Interior>;
""" + hollow(79, 148) + r"""
    return interior;
}
}
int main(){
    using namespace Slic3r;
    tbb::global_control threads(tbb::global_control::max_allowed_parallelism,2);
    HollowingConfig c;
    int n;
    while(std::cin>>c.min_thickness>>c.quality>>c.closing_distance>>n){
        TriangleMesh model;
        for(int i=0;i<n;i++){
            model.its.indices.emplace_back(3*i,3*i+1,3*i+2);
            for(int j=0;j<3;j++){
                float x,y,z;
                std::cin>>x>>y>>z;
                model.its.vertices.emplace_back(x,y,z);
            }
        }
        auto interior=generate_interior(model,c,JobController{});
        if(!interior)return 1;
        std::cout<<std::setprecision(16)<<interior->voxel_scale<<" "
                 <<its_volume(interior->mesh)<<std::endl;
    }
}
"""
    exe = tmp/"reference"
    subprocess.run(["g++", "-std=c++17", "-O1", "-I"+str(eigen), "-I"+str(headers), "-x", "c++",
                    "-", "-o", exe, "-l:libopenvdb.so.10.0", "-l:libtbb.so.12", "-l:libImath-3_1.so.29"],
                   input=code, text=True, check=True)
    return exe


def cases():
    models = {
        "cube": fixtures.square_faces(0, 10, height=10),
        "bore": fixtures.square_faces(0, 16, (6, 10), 10),
        "taper": fixtures.loft([fixtures.ring(0, 12, 0), fixtures.ring(2, 10, 10)], (6, 6)),
        "thin": fixtures.square_faces(0, 8, height=1.5),
    }
    for (name, faces), thickness, quality, closing in itertools.product(
            models.items(), (1, 1.5), (0, .5, 1), (0, .5, 1)):
        yield name, faces, thickness, quality, closing


def measurements(exe):
    data = ""
    for _, faces, t, q, d in cases():
        data += f"{t} {q} {d} {len(faces)} "
        data += " ".join(str(x) for face in faces for p in face for x in p)+"\n"
    return subprocess.check_output([exe], input=data, text=True, timeout=600).splitlines()


def compare(binary, folder, results):
    model = folder/"part.stl"
    path = folder/"profile.json"
    for (name, faces, thickness, quality, closing), expected in zip(cases(), results, strict=True):
        scale, volume = map(float, expected.split())
        fixtures.save(model, faces)
        cfg = dict(layer_height=.05, initial_layer_height=.05, pad_enable=False, supports_enable=False,
                   hollowing_enable=True, hollowing_quality=quality, hollowing_min_thickness=thickness,
                   hollowing_closing_distance=closing)
        path.write_text(json.dumps(cfg))
        run = subprocess.run([binary, model, "--sla-plan", "--profile", path],
                             timeout=60, text=True, capture_output=True)
        if run.returncode:
            raise ValueError((name, cfg, run.stderr))
        plan = json.loads(run.stdout)
        rust = plan["cavity_mm3"]
        if plan["ignored"] or plan["hollowing"]["samples_per_mm"] != scale:
            raise ValueError(plan["hollowing"])
        if abs(sum(r["height_mm"]*r["cavity_mm2"] for r in plan["layers"])-rust) > 1e-6:
            raise ValueError("Invalid cavity volume")
        error = abs(rust-volume)
        pct = error*100/volume if volume > 1e-8 else None
        if (volume > 1e-8) != (rust > 1e-8) or (pct is not None and pct > 5):
            raise ValueError((name, cfg, volume, rust))
        yield [name, thickness, quality, closing, scale, len(plan["layers"]), volume, rust, error, pct]


def report(binary, folder, results, dest):
    rows = list(compare(binary, folder, results))
    with dest.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["model", "thickness", "quality", "closing", "scale", "layers",
                         "reference_mm3", "rust_mm3", "delta_mm3", "delta_percent"])
        writer.writerows(rows)
    print(len(rows), "cases", sum(row[5] for row in rows), "layers")
    errors = [row[-1] for row in rows if row[-1] is not None]
    print(len(errors), "nonempty cavities, median relative error %", statistics.median(errors))
    for name in sorted(set(row[0] for row in rows)):
        block = [row for row in rows if row[0] == name]
        print(name, "max absolute error mm³", max(row[-2] for row in block),
              "max relative error %", max(row[-1] or 0 for row in block))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--eigen", type=Path, default=Path("/usr/include/eigen3"))
    parser.add_argument("--headers", type=Path, default=Path("/usr/include"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        exe = reference(args.source, folder, args.eigen, args.headers)
        report(args.inspect, folder, measurements(exe), args.csv)
