"""Measure pad sections with OrcaSlicer 2.5.4 configuration, connectors and Clipper2."""
import argparse
import csv
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

import fixtures
from resin_benchmark import extract


def reference(src, tmp, eigen):
    sla = src/"src/libslic3r/SLA"
    header = extract(sla/"Pad.hpp", "ed702a5b21b3f69c1301a604701a51d711a0adbf122f799123f20e3ff59f50fb")
    pad = extract(sla/"Pad.cpp", "39fa767f6eec39cb259a12720ceca282cc3cdbb5310f05fe0f6eb2fed10c8119")
    hull = extract(sla/"ConcaveHull.cpp", "e22b850beb55559d36200138c1b6474c9eddd19d9c8ac63d37d9031d93299cc3")
    clip = src/"deps_src/clipper2/Clipper2Lib"
    # The standalone harness has no TBB worker pool. Only the allocator
    # symbols from the bundled Clipper2 engine need a serial substitute.
    shim = tmp/"oneapi/tbb/scalable_allocator.h"
    shim.parent.mkdir(parents=True)
    shim.write_text("#include <cstdlib>\n#define scalable_malloc std::malloc\n#define scalable_free std::free\n")
    code = r"""
#include <cmath>
#include <vector>
#include <iostream>
#include <iomanip>
#include <Eigen/Core>
#include <clipper2/clipper.h>
using Clipper2Lib::Path64; using Clipper2Lib::Paths64;
using Clipper2Lib::JoinType; using Clipper2Lib::EndType; using Clipper2Lib::FillRule;
using coord_t = int64_t;
using Point = Eigen::Matrix<coord_t,2,1>;
using Points = std::vector<Point>;
using Vec2d = Eigen::Vector2d;
enum {X=0,Y=1};
constexpr double EPSILON=1e-4;
template<typename T=coord_t> T scaled(double x){return T(std::round(x*1e6));}
#define L(x) x
""" + header(38, 85) + pad(68, 135) + pad(149, 157) + pad(520, 530) + r"""
struct Polygon: Path64{
    Polygon(const Path64& path):Path64(path){}
    bool is_clockwise()const{return Clipper2Lib::Area(static_cast<const Path64&>(*this))<0;}
};
using Polygons=std::vector<Polygon>;
struct ConcaveHull{
    Paths64 paths;
    const Paths64& polygons()const{return paths;}
};
constexpr auto jtRound=JoinType::Round;
Polygons closing(const Paths64& input,double a,double b,JoinType join,double tolerance){
    auto temp=InflatePaths(input,a,join,EndType::Polygon,2.,tolerance);
    auto result=InflatePaths(temp,-b,join,EndType::Polygon,2.,tolerance);
    return Polygons(result.begin(),result.end());
}
""" + hull(144, 153) + r"""
Paths64 grow(const Paths64& input,double delta) {
    return InflatePaths(input,scaled(delta),JoinType::Miter,EndType::Polygon);
}
int main(){
    std::cout<<std::setprecision(17);
    PadConfig c;
    auto& e=c.embed_object;
    double slope;
    const Paths64 square = { {{0,0},{8000000,0},{8000000,8000000},{0,8000000}} };
    while(std::cin>>c.wall_thickness_mm>>c.wall_height_mm>>slope>>c.brim_size_mm
          >>e.enabled>>e.everywhere>>e.object_gap_mm>>e.stick_stride_mm>>e.stick_width_mm>>e.stick_penetration_mm){
        c.wall_slope=slope*std::acos(-1.)/180.;
        if(!c.validate().empty()){std::cout<<"invalid\n";continue;}
        Paths64 base = e.enabled?grow(square,e.object_gap_mm):square;
        auto outer=offset_waffle_style(ConcaveHull{base},get_waffle_offset(c));
        Paths64 envelope(outer.begin(),outer.end()), clearance;
        int tabs=0;
        if(e.enabled){
            Points pts;
            for(auto p:base.front())pts.emplace_back(p.x,p.y);
            breakstick_holes(pts,e.object_gap_mm,e.stick_stride_mm,e.stick_width_mm,e.stick_penetration_mm);
            tabs=pts.size()>8?(pts.size()-8)/4:0;
            Path64 path;
            for(auto& p:pts)path.emplace_back(p.x(),p.y());
            clearance.push_back(path);
        }
        double lift=e.enabled?0.:c.required_elevation();
        std::cout<<lift<<" "<<tabs;
        // Intersect parallel sloped walls analytically at each 100 micron
        // midpoint. This avoids triangulating a mesh for this single square.
        for(int i=0;i<std::lround((2.+lift)*10);++i){
            double z=(i+.5)*.1;
            double area=0;
            if(z<c.full_height() && (!e.enabled || e.everywhere)){
                double d=(c.full_height()-z)/std::tan(c.wall_slope);
                auto shape=grow(envelope,-d);
                if(z>c.wall_thickness_mm)
                    shape=Difference(shape,grow(envelope,-d-c.wall_thickness_mm),FillRule::NonZero);
                if(e.enabled) shape=Difference(shape,clearance,FillRule::NonZero);
                if(z>lift) shape=Difference(shape,square,FillRule::NonZero);
                area=Area(shape)*1e-12;
            }
            std::cout<<" "<<area;
        }
        std::cout<<"\n";
    }
}
"""
    main = tmp/"pad.cpp"
    main.write_text(code)
    exe = tmp/"pad"
    subprocess.run(["g++", "-std=c++17", "-O1", "-I", eigen, "-I", tmp, "-I", clip/"include",
                    main, clip/"src/clipper.engine.cpp", clip/"src/clipper.offset.cpp", "-o", exe], check=True)
    return exe


KEYS = ["pad_wall_thickness", "pad_wall_height", "pad_wall_slope", "pad_brim_size",
        "pad_around_object", "pad_around_object_everywhere", "pad_object_gap",
        "pad_object_connector_stride", "pad_object_connector_width", "pad_object_connector_penetration"]


def cases():
    modes = [
        (0, 0, 1, 10, .5, .3),
        (1, 0, 1, 10, .5, .3),
        (1, 1, 0, 10, .5, .3),
        (1, 1, 1, 0, .5, .3),
        (1, 1, 1, 10, .5, .3),
        (1, 1, .6, 3, .4, .1),
        (1, 1, .6, 3, .4, .5),
        (1, 1, 1, 4, .8, .3),
    ]
    for values in itertools.product([.6, 1.2], [0, .4], [45, 60, 90], [1.6, 2.4]):
        for mode in modes:
            yield values + mode
    for brim in [.05, .6, 1.1]:
        yield (1.2, 0, 45, brim, *modes[0])


def compare(args, folder):
    exe = reference(args.source, folder, args.eigen)
    data = "".join(" ".join(map(str, row))+"\n" for row in cases())
    results = subprocess.check_output([exe], input=data, text=True).splitlines()
    model = folder/"cube.stl"
    fixtures.write(model, 0, 8)
    path = folder/"input.json"
    for row, expected in zip(cases(), results, strict=True):
        cfg = dict(zip(KEYS, row, strict=True), layer_height=.1, initial_layer_height=.1, pad_enable=True, supports_enable=False)
        path.write_text(json.dumps(cfg))
        run = subprocess.run([args.inspect, model, "--sla-plan", "--profile", path],
                             timeout=30, text=True, capture_output=True)
        if expected == "invalid":
            if not run.returncode or "pad_brim_size" not in run.stderr:
                raise ValueError((row, run.stderr))
            yield [*row, "invalid", 0, *[""]*7]
            continue
        if run.returncode or "Chiavi ignorate" in run.stderr:
            raise ValueError((row, run.stderr))
        plan = json.loads(run.stdout)
        lift, tabs, *areas = map(float, expected.split())
        pad = plan["pad"]
        actual = [r["pad_mm2"] for r in plan["layers"]]
        volume = sum(areas)*.1
        error = abs(plan["pad_mm3"]-volume)
        if pad["elevation_mm"] != lift or abs(plan["model_mm3"]-128) > 1e-6:
            raise ValueError((row, lift, pad))
        if abs(plan["resin_ml"]*1000 - 128 - plan["pad_mm3"]) > 1e-6:
            raise ValueError("Material balance")
        delta = max(abs(a-b) for a,b in zip(areas, actual, strict=True))
        tab_count = int(tabs) if row[5] else 0
        if error > .005 or delta > .003 or tab_count != pad["connectors"]:
            raise ValueError((row, error, delta, tab_count, pad))
        yield [*row, "ok", len(actual), lift, tab_count, pad["connectors"],
               volume, plan["pad_mm3"], error, delta]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--eigen", type=Path, default=Path("/usr/include/eigen3"))
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder, args.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow([*KEYS, "status", "layers", "lift_mm", "orca_tabs", "rust_tabs", "reference_mm3",
                         "rust_mm3", "delta_mm3", "max_layer_delta_mm2"])
        rows = list(compare(args, Path(folder)))
        writer.writerows(rows)
        valid = [r for r in rows if r[-9] == "ok"]
        print("valid", len(valid), "rejected", len(rows)-len(valid),
              "maximum volume error", max(r[-2] for r in valid))
