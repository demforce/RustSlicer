"""Count braces for two equal-height vertical pillars with clear space between them."""
import argparse
import csv
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

import fixtures
from resin_benchmark import compile_cpp, extract


def reference(src, tmp, eigen):
    sla = src / "src/libslic3r/SLA"
    header = extract(sla/"SupportTree.hpp", "9e6377f3a1621da5c1d1a5216b4806a8b42d8033eefad53c283671606c8458cb")
    steps = extract(sla/"SupportTreeBuildsteps.cpp", "900082b276d7e5b53a34ccb8ba49df414170a7c7fd503338cb4a231d1dc1041a")
    # Keep interconnect intact. The model starts above both joints.
    # No ray from a brace hits it, and the builder only counts segments.
    code = r"""
#include <Eigen/Geometry>
#include <iostream>
using Vec3d=Eigen::Vector3d;
using Vec2d=Eigen::Vector2d;
enum {X,Y,Z};
double distance(Vec2d a,Vec2d b){return (b-a).norm();}
Vec3d dirv(Vec3d a,Vec3d b){return (b-a).normalized();}
double bridge_mesh_distance(Vec3d,Vec3d,double){return INFINITY;}
struct Pillar {
    double x,z,r=0.5;
    Vec3d startpoint()const{return {x,0,z};}
    Vec3d endpoint()const{return {x,0,0};}
};
""" + header(26, 109) + r"""
struct SupportTreeBuildsteps{
    SupportTreeConfig m_cfg;
    struct {
        double ground_level=0;
        int n=0;
        void add_crossbridge(Vec3d,Vec3d,double){n++;}
    } m_builder;
    bool interconnect(const Pillar &, const Pillar &);
};
""" + steps(315, 406) + r"""
int main(){
    int mode;
    double d,angle,lift,limit;
    while(std::cin>>mode>>d>>angle>>lift>>limit){
        SupportTreeBuildsteps run;
        auto &c=run.m_cfg;
        c.head_penetration_mm=0.2;
        c.bridge_slope=angle*M_PI/180;
        c.pillar_connection_mode=static_cast<PillarConnectionMode>(mode);
        c.max_pillar_link_distance_mm=limit;
        double z=lift-c.head_fullwidth()+c.head_back_radius_mm;
        run.interconnect({0,z},{d,z});
        std::cout<<run.m_builder.n<<"\n";
    }
}
"""
    exe = tmp/"reference"
    compile_cpp(exe, code, ["-I"+str(eigen)])
    return exe


def compare(args, folder):
    modes = ["zigzag", "cross", "dynamic"]
    cases = list(itertools.product(range(3), [4, 6], [30, 45, 60], [6.5, 8, 12, 16], [5, 10]))
    exe = reference(args.source, folder, args.eigen)
    data = "".join(" ".join(map(str, row))+"\n" for row in cases)
    results = subprocess.check_output([exe], input=data, text=True).splitlines()
    model = folder/"pair.stl"
    faces = fixtures.square_faces(0, 2)
    path = folder/"input.json"
    for (mode, distance, angle, lift, limit), expected in zip(cases, results, strict=True):
        second = [[(x+distance, y, z) for x,y,z in face] for face in faces]
        fixtures.save(model, faces+second)
        cfg = dict(layer_height=.1, initial_layer_height=.1, pad_enable=False, supports_enable=True,
                   support_pillar_connection_mode=modes[mode], support_critical_angle=angle,
                   support_object_elevation=lift, support_max_pillar_link_distance=limit)
        path.write_text(json.dumps(cfg))
        run = subprocess.run([args.inspect, model, "--sla-plan", "--profile", path],
                             timeout=30, text=True, capture_output=True)
        if run.returncode:
            raise ValueError(run.stderr)
        plan = json.loads(run.stdout)
        info = plan["supports"]
        if plan["ignored"] or info["contacts"] != 2 or info["links"] != int(expected):
            raise ValueError((distance, cfg, info, expected))
        yield [modes[mode], distance, angle, lift, limit, int(expected), info["links"]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--eigen", type=Path, default=Path("/usr/include/eigen3"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder, args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["mode", "distance", "angle", "lift", "limit", "reference_links", "rust_links"])
        rows = list(compare(args, Path(folder)))
        writer.writerows(rows)
        print(len(rows), "pairs,", sum(row[-1] for row in rows), "braces")
