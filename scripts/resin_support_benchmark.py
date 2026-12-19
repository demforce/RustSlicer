"""Measure one vertical support against the OrcaSlicer 2.5.4 C++ mesher."""
import argparse
import csv
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

import fixtures
from resin_benchmark import compile_cpp, extract

KEYS = ["support_" + key for key in (
    "head_front_diameter", "head_penetration", "head_width", "pillar_diameter",
    "small_pillar_diameter_percent", "base_diameter", "base_height", "base_safety_distance",
    "critical_angle", "object_elevation")]
FIELDS = ["front_radius_mm", "back_radius_mm", "fallback_radius_mm", "head_height_mm",
          "base_radius_mm", "clearance_mm", "bridge_slope_rad", "elevation_mm"]


def reference(src, tmp, eigen):
    src = src / "src/libslic3r"
    settings = extract(src/"SLAPrint.cpp", "8fe2625b581ce0c26a92a766225fc4d80f159b2442a46c5c44e25c9629044db3")
    header = extract(src/"SLA/SupportTree.hpp", "9e6377f3a1621da5c1d1a5216b4806a8b42d8033eefad53c283671606c8458cb")
    mesh = extract(src/"SLA/SupportTreeMesher.cpp", "3a0ba467105d3e953b50e8c0469a261d93641a9976386b8c04944681a0bbc7f5")
    # Provide option accessors and indexed mesh storage. Use the original
    # conversion, sphere, pinhead, cylinder and halfcone functions unmodified.
    code = r"""
#include <Eigen/Geometry>
#include <vector>
#include <iostream>
#include <iomanip>
#include <cmath>
#include <cassert>
using namespace Eigen;
constexpr double PI=M_PI, EPSILON=1e-4;
enum {X,Y,Z};
enum {slapcmZigZag,slapcmCross,slapcmDynamic};
struct Option{
    double v=0;
    double getFloat()const{return v;}
    int getInt()const{return int(v);}
    bool getBool()const{return v!=0;}
};
struct SLAPrintObjectConfig{
    Option pad_enable,pad_around_object,supports_enable{1},support_buildplate_only,
    support_max_bridges_on_pillar,support_max_bridge_length,support_max_pillar_link_distance,
    support_pillar_widening_factor,support_pillar_connection_mode,
""" + ",".join(KEYS) + r""";
};
using Vec2d=Vector2d;
using Vec3d=Vector3d;
using Vec3f=Vector3f;
using coord_t=int;
using Portion=std::pair<double,double>;
auto make_portion(double a,double b){return std::make_pair(a,b);}
struct indexed_triangle_set{
    std::vector<Vector3f> vertices;
    std::vector<Vector3i> indices;
};
void its_merge(indexed_triangle_set &dst,const indexed_triangle_set &src){
    int n=dst.vertices.size();
    dst.vertices.insert(dst.vertices.end(),src.vertices.begin(),src.vertices.end());
    for(auto f:src.indices)dst.indices.push_back(f.array()+n);
}
""" + header(24, 109) + "}\n" + settings(57, 99) + mesh(14, 277) + r"""
// The test sections are convex about (0,0). Integrate triangles from
// the axis to each intersection segment, independent of face winding.
double section(const indexed_triangle_set &m,double z){
    double area=0;
    for(const auto &f:m.indices){
        Vec3d p[2];
        int n=0;
        for(int i=0;i<3;i++){
            Vec3d a=m.vertices.at(f[i]).cast<double>(),b=m.vertices.at(f[(i+1)%3]).cast<double>();
            if((a.z()<z)!=(b.z()<z))p[n++]=a+(b-a)*((z-a.z())/(b.z()-a.z()));
        }
        if(n==2)area+=std::abs(p[0].x()*p[1].y()-p[0].y()*p[1].x())/2;
    }
    return area;
}
int main(){
    std::cout<<std::setprecision(16);
    SLAPrintObjectConfig cfg;
    while(std::cin>>""" + ">>".join("cfg."+k+".v" for k in KEYS) + r"""){
        auto c=make_support_cfg(cfg);
        double r=c.head_back_radius_mm, lift=c.object_elevation_mm;
        double joint=lift-c.head_fullwidth()+r;
        std::cout<<c.head_front_radius_mm<<" "<<r<<" "<<c.head_fallback_radius_mm<<" "
                 <<c.head_fullwidth()<<" "<<c.base_radius_mm<<" "<<c.pillar_base_safety_distance_mm
                 <<" "<<c.bridge_slope<<" "<<lift;
        auto foot=halfcone(c.base_height_mm,c.base_radius_mm,r,Vec3d::Zero(),45);
        auto stem=cylinder(r,joint,45,Vec3d::Zero());
        auto tip=pinhead(c.head_front_radius_mm,r,c.head_width_mm,45);
        for(int i=0;i<std::lround(lift*20);i++){
            double z=(i+0.5)/20;
            double area=z>joint?section(tip,z-joint):std::max(section(foot,z),section(stem,z));
            std::cout<<" "<<area;
        }
        std::cout<<"\n";
    }
}
"""
    exe = tmp/"reference"
    compile_cpp(exe, code, ["-I"+str(eigen)])
    return exe


def cases():
    for dims, stem, foot, elevation in itertools.product(
            [(0.4, 0.2, 1), (0.3, 0.1, 0.6), (0.5, 0.25, 1.5)],
            [(0.8, 25), (1, 50), (1.3, 75)],
            [(2, 0, 0), (3, 0.5, 1), (4, 1, 2)],
            [(30, 5), (45, 7), (60, 10)]):
        yield (*dims, *stem, *foot, *elevation)


def compare(args, folder):
    exe = reference(args.source, folder, args.eigen)
    data = "".join(" ".join(map(str, row))+"\n" for row in cases())
    results = subprocess.check_output([exe], input=data, text=True).splitlines()
    model = folder/"cube.stl"
    fixtures.write(model, 0, 8)
    path = folder/"input.json"
    for row, expected in zip(cases(), results, strict=True):
        cfg = dict(zip(KEYS, row, strict=True), layer_height=.05, initial_layer_height=.05,
                   pad_enable=False, supports_enable=True, support_points_density_relative=1)
        path.write_text(json.dumps(cfg))
        run = subprocess.run([args.inspect, model, "--sla-plan", "--profile", path],
                             timeout=30, text=True, capture_output=True)
        if run.returncode:
            raise ValueError((row, run.stderr))
        plan = json.loads(run.stdout)
        values = list(map(float, expected.split()))
        info = plan["supports"]
        if plan["ignored"] or info["contacts"] != 1 or info["links"] != 0:
            raise ValueError(plan["supports"])
        for key, value in zip(FIELDS, values[:len(FIELDS)], strict=True):
            if abs(info[key] - value) > 1e-12:
                raise ValueError((row, key, info[key], value))
        areas = values[len(FIELDS):]
        actual = [r["support_mm2"] for r in plan["layers"] if r["model_mm2"] == 0]
        delta = max(abs(a-b) for a,b in zip(areas, actual, strict=True))
        volume = sum(areas)*.05
        error = abs(plan["support_mm3"]-volume)
        if error > 2e-6 or delta > 2e-6 or abs(plan["model_mm3"]-128) > 1e-6:
            raise ValueError((row, error, delta))
        yield [*row, len(actual), volume, plan["support_mm3"], error, delta]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--eigen", type=Path, default=Path("/usr/include/eigen3"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder, args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow([*KEYS, "layers", "reference_mm3", "rust_mm3", "delta_mm3", "max_layer_delta_mm2"])
        rows = list(compare(args, Path(folder)))
        writer.writerows(rows)
        print(len(rows), "posts,", sum(r[-5] for r in rows), "sections")
        print("max errors", max(r[-2] for r in rows), "mm³,", max(r[-1] for r in rows), "mm²")
