"""Offline geometry comparison with unmodified IMEX zone and routing functions from v2.5.4."""
import argparse
import csv
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

HASHES = {
    "IMEXHelpers.cpp": "66e235cf4213ff37e70d31e8f384f64180dc2cb9acd6512938b73e76c2a36120",
    "IMEXHelpers.hpp": "d5a73710ae8591ae8ecfa61d7eb253b62f878df9e71087513abc50f3cb96f8fb",
    "IMEXZones.cpp": "acd28f83f24bc959e271eef34cc1f29b66ca1397ca411289d461805c0cb5f1e5",
    "IMEXZones.hpp": "c7f9c62e0011a76db30b5c8701a26e1cdf31003f416e2eea6277c754889c3ae5",
}

# Provide the vector and configuration interfaces used by the original functions.
HEADER = r"""
#include <bits/stdc++.h>
using namespace std;
constexpr int MAXIMUM_EXTRUDER_NUMBER=64;
struct Vec2d{
    double a=0,b=0;
    Vec2d(double x=0,double y=0):a(x),b(y){}
    double x()const{return a;} double y()const{return b;}
    double operator()(int i)const{return i?b:a;}
    static Vec2d Zero(){return {};}
};
struct Vec3d:Vec2d{Vec3d(double x,double y,double):Vec2d(x,y){}};
struct BoundingBoxf{
    Vec2d min,max;
    BoundingBoxf(Vec2d a,Vec2d b):min(a),max(b){}
    Vec2d center()const{return {(min.x()+max.x())/2,(min.y()+max.y())/2};}
};
using BoundingBoxf3=BoundingBoxf;
struct ConfigOptionBool{bool value=true;};
struct ConfigOptionInts{vector<int> values;};
struct ConfigOptionStrings{vector<string> values;};
enum class ImexToolLayout{FrontLeft,FrontRight,RearLeft,RearRight};
struct ImexMode{int index=-1;string name,active_tools,gcode;bool ragged=false;};
struct ConfigBase{
    int cols,rows,corner;
    double x,y,margin;
    ConfigOptionBool enabled;
    ConfigOptionStrings names,tools,gcodes;
    template<class T>const T* option(const string& k)const{
        if constexpr(is_same_v<T,ConfigOptionBool>)return &enabled;
        else return k=="imex_mode_names"?&names:k=="imex_mode_active_tools"?&tools:&gcodes;
    }
};
using DynamicPrintConfig=ConfigBase;
int imex_cfg_int(const ConfigBase& c,const string& k){return k=="imex_gantry_count"?c.rows:c.cols;}
double imex_cfg_float(const ConfigBase& c,const string& k){return k=="imex_carriage_margin"?c.margin:k.back()=='x'?c.x:c.y;}
template<class T>T imex_cfg_enum(const ConfigBase& c,const string&){return T(c.corner);}
int imex_primary_tool_for_mode(const string&);
"""
MAIN = r"""
int main(){
    cout<<setprecision(15);
    ConfigBase c;
    int fw,n;
    string roster,mapstr;
    while(cin>>c.cols>>c.rows>>c.corner>>c.x>>c.y>>c.margin>>fw>>n){
        ConfigOptionInts pem;
        pem.values.resize(n);for(auto& x:pem.values)cin>>x;
        cin>>quoted(mapstr)>>quoted(roster);
        c.names.values={"test"};c.tools.values={roster};
        auto layout=compute_imex_zone_layout(c,"test","",BoundingBoxf({-20,-10},{380,310}));
        auto shift=compute_imex_slice_offset(fw,"test",layout.primary_zone_box);
        auto map=parse_imex_head_filament_map(mapstr);
        cout<<layout.primary_head<<" "<<shift.x()<<" "<<shift.y();
        for(int i=0;i<c.rows*c.cols;++i)cout<<" "<<(resolve_filament_for_head(map,pem,i)+1);
        auto box=[](const BoundingBoxf& b){cout<<" "<<b.min.x()<<" "<<b.min.y()<<" "<<b.max.x()<<" "<<b.max.y();};
        if(layout.primary_zone_box)box(*layout.primary_zone_box);
        for(auto& [head,v]:layout.head_zone_centers)cout<<" "<<head<<" "<<v.x()<<" "<<v.y();
        for(auto& group:{layout.copy_zones,layout.mirror_zones,layout.collision_zones,layout.margin_bands}){
            vector<array<double,4>> rows;
            for(auto& b:group)rows.push_back({b.min.x(),b.min.y(),b.max.x(),b.max.y()});
            sort(rows.begin(),rows.end());cout<<" "<<rows.size();
            for(auto& r:rows)for(auto x:r)cout<<" "<<x;
        }
        cout<<"\n";
    }
}
"""


def compile_reference(source, folder):
    files = {}
    for name, digest in HASHES.items():
        data = (source / "src/libslic3r" / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Expected v2.5.4 {name}")
        files[name] = data.decode().splitlines(True)
    def take(name, first, last):
        return "".join(files[name][first-1:last])
    code = HEADER + "".join(take("IMEXHelpers.hpp", a, b) for a, b in
                            [(25, 25), (333, 357), (515, 528)])
    code += take("IMEXZones.hpp", 25, 71)
    code += "".join(take("IMEXHelpers.cpp", a, b) for a, b in
                    [(42, 47), (188, 198), (293, 324), (340, 456),
                     (531, 551), (609, 618), (623, 637), (640, 653)])
    code += "".join(files["IMEXZones.cpp"][16:]).split("} // namespace Slic3r")[0] + MAIN
    exe = folder / "reference"
    subprocess.run(["g++", "-std=c++17", "-O2", "-x", "c++", "-", "-o", exe],
                   input=code, text=True, check=True)
    return exe


def cases():
    modes = [
        (2, 1, "0:P,1:C"), (2, 1, "1:P,0:M"), (1, 2, "0:P,1:M"),
        (2, 2, "0:P,1:C,2:C,3:C"), (2, 2, "0:P,1:C,2:M,3:M"),
        (2, 2, "0:P,1:S,2:C,3:C"), (2, 2, "0:P,1:S,2:M,3:M"),
        (2, 2, "0:P,1:S,2:M,3:C"), (3, 2, "0:P,1:S,4:M,5:M"),
        (4, 1, "0:M,2:P,3:M"), (4, 2, "1:P,3:M,5:M,7:M"),
        (2, 1, "0, 1"), (2, 1, "1, 0:P"), (2, 1, "0:P,1:future"),
        (2, 1, "9:P,0:M"), (2, 1, "0:C,1:M"), (1, 1, "0:P"),
        (2, 1, "0:P,1:P"), (2, 1, "0:P, -1:M, 64:M, x, 1:M"),
    ]
    orientations = ["front-left", "front-right", "rear-left", "rear-right"]
    for (cols, rows, roster), corner, fw, margin in itertools.product(modes, range(4), range(2), [0, 7]):
        pem = [0, 0] + list(range(1, cols * rows))
        mapping = "0:2,1:1,2:64,3:0" if fw else "0:99,1:-1"
        x, y = (32, 24) if margin or fw else (0, 0)
        cfg = dict(is_imex=1, printable_area=["-20x-10", "380x-10", "380x310", "-20x310"],
                   physical_extruder_map=pem, imex_head_filament_map=mapping,
                   imex_tools_per_gantry=cols, imex_gantry_count=rows, imex_tool_layout=orientations[corner],
                   imex_firmware_managed_zones=fw, imex_nozzle_clearance_x=x, imex_nozzle_clearance_y=y,
                   imex_carriage_margin=margin, imex_parallel_mode="test", imex_mode_names=["test"],
                   imex_mode_active_tools=[roster], imex_mode_gcodes=[""])
        line = " ".join(map(str, [cols, rows, corner, x, y, margin, fw, len(pem), *pem,
                                  json.dumps(mapping), json.dumps(roster)]))
        yield cfg, line


def flatten(report):
    layout = report["layout"]
    primary = layout["primary"]
    row = [-1 if primary is None else primary, *report["offset"]]
    cols, rows = report["grid"]
    row += [report["slots"].get(str(i), 0) for i in range(cols * rows)]
    row += layout["area"] or []
    for head, center in sorted(layout["centers"].items()):
        row += [int(head), *center]
    for name in ("Copy", "Mirror", "Collision", "Margin"):
        bounds = sorted(z["bounds"] for z in layout["zones"] if z["kind"] == name)
        row += [len(bounds), *itertools.chain.from_iterable(bounds)]
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        reference = compile_reference(args.source, folder)
        rows = list(cases())
        text = "".join(line + "\n" for _, line in rows)
        expected = subprocess.check_output([reference], input=text, text=True).splitlines()
        path = folder / "machine.json"
        failures = 0
        with args.csv.open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["tools", "rows", "corner", "roster", "firmware", "margin",
                             "reference", "rust", "passed"])
            for (cfg, _), line in zip(rows, expected, strict=True):
                path.write_text(json.dumps(cfg))
                output = json.loads(subprocess.check_output([args.inspect, "--heads", path]))
                a, b = list(map(float, line.split())), flatten(output)
                passed = len(a) == len(b) and all(abs(x-y) < 1e-8 for x, y in zip(a, b))
                failures += not passed
                writer.writerow([cfg["imex_tools_per_gantry"], cfg["imex_gantry_count"],
                                 cfg["imex_tool_layout"], cfg["imex_mode_active_tools"][0],
                                 cfg["imex_firmware_managed_zones"], cfg["imex_carriage_margin"],
                                 a, b, passed])
        print(len(rows), "cases", failures, "disagreements")
        if failures:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
