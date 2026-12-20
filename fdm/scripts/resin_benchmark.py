"""Compare the offline SLA plan and PNG against OrcaSlicer 2.5.4 source snippets."""
import argparse
import csv
import hashlib
import io
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

from PIL import Image
import fixtures


def extract(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Expected OrcaSlicer 2.5.4 source for {path.name}")
    lines = data.decode().splitlines(keepends=True)
    return lambda start, end: "".join(lines[start-1:end])


def compile_cpp(path, code, includes=()):
    subprocess.run(["g++", "-std=c++17", "-O2", *includes, "-x", "c++", "-", "-o", path],
                   input=code, text=True, check=True)


def schedule(src, folder):
    step = extract(src/"SLAPrintSteps.cpp", "49c9077f847fcaf645915d4d6c87bd02a3ea947c3ec65563701b112a5aea2fc4")
    # Keep upstream grid, layer durations and counters. Supply analytic areas
    # for the 8 mm square and the same square with a 4 mm square through-hole.
    code = r"""
#include <vector>
#include <cstddef>
#include <iostream>
#include <iomanip>
#include <cmath>
using namespace std;
using coord_t = long long;
struct Layer { float height; Layer(coord_t, float, float h):height(h){} };
struct {vector<Layer> m_slice_index;} po;
template<class T> T unscaled(coord_t x){return T(x/1e6);}
struct Lock{Lock(int){}};
int main(){
    cout << setprecision(17);
    double init_exp_time, exp_time, fast_tilt, slow_tilt, area_fill, area, first, regular;
    int fade_layers_cnt, mutex=0;
    while(cin>>first>>regular>>init_exp_time>>exp_time>>fade_layers_cnt>>fast_tilt>>slow_tilt>>area_fill>>area){
        const double display_area=16.*16.*1e12;
        area_fill*=.01;
        double layer_model_area=area*1e12,layer_support_area=0;
        float minZf=0,ilh=first,lh=regular;
        coord_t minZs=0,maxZs=2000000,ilhs=llround(first*1e6),lhs=llround(regular*1e6);
""" + step(525, 533) + step(926, 930) + step(933, 937) + """
        for(size_t sliced_layer_cnt=0;sliced_layer_cnt<po.m_slice_index.size();sliced_layer_cnt++){
            double l_height=po.m_slice_index[sliced_layer_cnt].height;
""" + step(999, 1001) + step(1027, 1051) + r"""
        }
        cout<<fast_layers<<" "<<slow_layers<<" "<<models_volume*1e-12<<" "<<estim_time;
        for(auto v:layers_times)cout<<" "<<v;
        cout<<"\n";
    }
}
"""
    exe = folder/"schedule"
    compile_cpp(exe, code)
    return exe


def raster(src, folder, agg):
    base = extract(src/"SLA/RasterBase.hpp", "e95af8a773a9ae4e5fbfa43d089fb94a91f2a48a9ece834a5734d9e3c6a8894a")
    draw = extract(src/"SLA/AGGRaster.hpp", "0673161ddaf1292565c897ce9c0e1a6eabb36fc8b48a79910989e81ff5c6d80c")
    sl1 = extract(src/"Format/SL1.cpp", "a2865f2ba3dc0e1b645252e78460f0a91374dcbcfa93f0078939401279710809")
    # Substitute simple integer coordinates for Eigen and feed the same
    # oriented loops to the original monochrome renderer, without an archive.
    code = r"""
#include <iostream>
#include <array>
#include <cstdint>
#include <vector>
#include <cmath>
#include <cassert>
#include <agg_gamma_functions.h>
""" + draw(16, 26).replace("<agg/", "<") + """
namespace Slic3r {
using coord_t=long long;
constexpr double SCALING_FACTOR=1e-6;
struct Point {coord_t x,y; coord_t operator()(int i)const{return i?y:x;}};
struct Polygon {std::vector<Point> points;};
using Polygons=std::vector<Polygon>;
struct ExPolygon {Polygon contour; Polygons holes;};
namespace sla {
""" + base(38, 57) + base(62, 87) + """
    };
""" + base(91, 100) + """
};
}}
""" + draw(28, 172) + draw(178, 231) + r"""
using namespace Slic3r;
int main(){
    int ro,mx,my;
    double gamma;
    size_t pw,ph;
    while(std::cin>>ro>>mx>>my>>gamma>>pw>>ph){
        double w=20,h=12;
        std::array<bool,2> mirror{bool(mx),bool(my)};
        sla::Resolution res;
        sla::PixelDim pxdim;
""" + sl1(483, 494) + r"""
        ExPolygon poly;
        int n;
        std::cin>>n;
        for(int i=0;i<n;++i){
            Polygon p;
            int m;
            std::cin>>m;
            while(m--){Point a;std::cin>>a.x>>a.y;p.points.push_back(a);}
            if(i==0)poly.contour=p;else poly.holes.push_back(p);
        }
        auto render=[&](auto fn){
            sla::RasterGrayscaleAA image(res,pxdim,tr,fn);
            image.draw(poly);
            for(size_t y=0;y<ph;++y)for(size_t x=0;x<pw;++x)std::cout.put(image.read_pixel(x,y));
        };
        if(gamma>0)render(agg::gamma_power(gamma));else render(agg::gamma_threshold(.5));
    }
}
"""
    # Debian AGG takes its path by mutable reference. Give the same paths
    # names so they live through add_path with that API.
    code = code.replace("m_rasterizer.add_path(to_path(contour(poly)));",
                        "auto outer = to_path(contour(poly)); m_rasterizer.add_path(outer);")
    code = code.replace("m_rasterizer.add_path(to_path(h));",
                        "{auto inner = to_path(h); m_rasterizer.add_path(inner);}")
    exe = folder/"raster"
    compile_cpp(exe, code, ["-I", agg])
    return exe


def run(inspect, folder, mesh, cfg, *options):
    path = folder / "input.json"
    path.write_text(json.dumps(cfg | {"pad_enable": False, "supports_enable": False}))
    p = subprocess.run([inspect, mesh, "--profile", path, *options], capture_output=True, timeout=30)
    if p.returncode or b"Chiavi ignorate" in p.stderr:
        raise ValueError((cfg, p.stderr[-500:]))
    return p.stdout


def plans(args, src, tmp):
    exe = schedule(src, tmp)
    cases = list(itertools.product([(0.1, 0.05), (0.3, 0.2), (0.2, 0.1)], [(26, 2), (5, 5), (1, 4), (15, 10)],
                                   [3, 10, 20], [0, 18.75, 25, 50], [48, 64]))
    data = "".join(f"{h} {s} {initial} {normal} {fade} 5 8 {pct} {area}\n"
                   for (h, s), (initial, normal), fade, pct, area in cases)
    result = subprocess.check_output([exe], input=data, text=True).splitlines()
    for area in [48, 64]:
        fixtures.write(tmp/f"{area}.stl", 0, 8, (2, 6) if area == 48 else None)
    for ((h, s), (initial, normal), fade, pct, area), line in zip(cases, result, strict=True):
        cfg = dict(initial_layer_height=h, layer_height=s, initial_exposure_time=initial, exposure_time=normal,
                   faded_layers=fade, display_width=16, display_height=16, area_fill=pct)
        r = json.loads(run(args.inspect, tmp, tmp/f"{area}.stl", cfg, "--sla-plan"))
        fast, slow, volume, total, *layers = map(float, line.split())
        assert (r["fast_layers"], r["slow_layers"]) == (fast, slow)
        assert not r["ignored"]
        delta = max(abs(n-v["time_s"]) for n, v in zip(layers, r["layers"], strict=True))
        err = abs(volume-r["model_mm3"])
        if err > 1e-5 or abs(total-r["time_s"]) > 1e-8 or delta > 1e-8:
            raise ValueError((cfg, delta, err, volume, total, r["time_s"]))
        yield [h, s, initial, normal, fade, pct, area, len(layers), int(fast), int(slow), total, r["time_s"], delta, err]


def images(args, src, tmp):
    exe = raster(src, tmp, args.agg)
    for name in ["hole", "triangle"]:
        mesh = tmp/f"{name}.stl"
        if name == "hole":
            fixtures.write(mesh, 0, 8, (1, 3))
            loops = [[(6, 2), (14, 2), (14, 10), (6, 10)], [(7, 3), (7, 5), (9, 5), (9, 3)]]
        else:
            triangle = [(0, 0), (8, 0), (1, 6)]
            fixtures.save(mesh, fixtures.loft([[(x,y,z) for x,y in triangle] for z in [0,2]], (3,2)))
            loops = [[(x+6, y+3) for x, y in triangle]]
        data = [len(loops)]
        for loop in loops:
            data.extend([len(loop), *(v*1000000 for pt in loop for v in pt)])
        for (w, h), ro, x, y, gamma in itertools.product([(200, 120), (203, 121)], [0, 1], [0, 1], [0, 1], [0, 0.5, 1]):
            cfg = dict(display_orientation=["landscape", "portrait"][ro], display_mirror_x=x, display_mirror_y=y,
                       gamma_correction=gamma, display_width=20, display_height=12, display_pixels_x=w, display_pixels_y=h)
            row = [ro, x, y, gamma, w, h, *data]
            ref = subprocess.check_output([exe], input=" ".join(map(str, row)).encode())
            img = Image.open(io.BytesIO(run(args.inspect, tmp, mesh, cfg, "--sla-mask-layer", "1")))
            assert img.mode == "L" and img.size == ((h,w) if ro else (w,h))
            diff = [abs(a-b) for a,b in zip(ref, img.tobytes(), strict=True)]
            if any(diff):
                raise ValueError((name, cfg, sum(diff)/len(diff)))
            yield [name, w, h, ro, x, y, gamma, len(diff), sum(d>0 for d in diff), sum(diff), max(diff)]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--agg", type=Path, default=Path("/usr/include/agg2"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as temp:
        for name, run_cases, header in [
            ("resin", plans, "first step initial exposure fade threshold area layers fast slow orca_s rust_s max_layer_delta_s volume_delta_mm3"),
            ("mask", images, "model width height portrait mirror_x mirror_y gamma pixels different absolute_error max_error"),
        ]:
            with (args.out/f"{name}.csv").open("w", newline="") as stream:
                writer = csv.writer(stream)
                writer.writerow(header.split())
                rows = list(run_cases(args, args.source/"src/libslic3r", Path(temp)))
                writer.writerows(rows)
                print(name, len(rows), flush=True)
