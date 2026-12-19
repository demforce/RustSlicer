"""Compare virtual slot resolution with OrcaSlicer v2.5.4 on a single object's layer schedule."""
import argparse
import csv
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

FILES = {
    "FilamentMixer.hpp": "202a33f03e705d9bc21ebe8a53964a3916fe45d6af0af71b5e843476c7a34dac",
    "FilamentMixer.cpp": "43b7e153daef658a8d3a8e5a3b07c8cc3651bf30194d54a9a4dd07984e99de1e",
    "GCode/ToolOrdering.hpp": "81cf706d76205fc148c03929fb1cb3ee098c0c3b5cd37cce44560db458b5ff4a",
    "GCode/ToolOrdering.cpp": "e7a7c145243e367121358fe288d67b7c862e70950b125c1c623a5faade0c718c",
}

HEADER = r"""
#include <bits/stdc++.h>
using namespace std;
using ObjectID=int;
using coordf_t=double;
struct CNumericLocalesSetter {};
#define BOOST_LOG_TRIVIAL(x) cerr
struct PrintObject {};
template<class T> void sort_remove_duplicates(vector<T>& v) {
    sort(v.begin(),v.end()); v.erase(unique(v.begin(),v.end()),v.end());
}
template<class T> struct Data { vector<T> values; };
struct PrintConfig {
    Data<unsigned char> filament_is_mixed,filament_mixed_gradient;
    Data<string> filament_mixed_components,filament_mixed_sublayer_ratios,
        filament_mixed_gradient_range,filament_mixed_gradient_curve;
    struct {bool value;} enable_mixed_color_sublayer;
};
"""
ADAPTER = r"""
    double print_z;
    vector<unsigned> extruders;
    map<unsigned,unsigned> mixed_filament_resolution;
};
struct ToolOrdering {
    vector<LayerTools> m_layer_tools;
    vector<unsigned> m_used_mixed_filaments;
    map<unsigned,map<const PrintObject*,vector<size_t>>> m_mixed_object_layers;
    map<const PrintObject*,vector<size_t>> m_object_all_layer_indices;
    map<unsigned,map<LayerTools::MixedSubLayerGroup::VolumeKey,vector<size_t>>> m_gradient_volume_layers;
    void resolve_mixed_filaments(const PrintConfig&);
    void enforce_mixed_component_order();
};
"""
MAIN = r"""
int main(){
    cout<<setprecision(16);
    unsigned id; bool split,gradient;
    string comp,weights,range,curve,mask;
    double h0,h;
    while(cin>>id>>split>>gradient>>quoted(comp)>>quoted(weights)>>quoted(range)>>quoted(curve)>>mask>>h0>>h){
        PrintConfig cfg;
        auto put=[&](auto& field,auto v){field.values.resize(id+1);field.values[id]=v;};
        put(cfg.filament_is_mixed,true);put(cfg.filament_mixed_gradient,gradient);
        put(cfg.filament_mixed_components,comp);put(cfg.filament_mixed_sublayer_ratios,weights);
        put(cfg.filament_mixed_gradient_range,range);put(cfg.filament_mixed_gradient_curve,curve);
        cfg.enable_mixed_color_sublayer.value=split;
        ToolOrdering o;
        PrintObject obj;
        for(size_t i=0;i<mask.size();++i){
            LayerTools lt;
            lt.print_z=h0+i*h;
            lt.extruders={mask[i]=='1'?id:0};
            o.m_object_all_layer_indices[&obj].push_back(i);
            if(mask[i]=='1')o.m_mixed_object_layers[id][&obj].push_back(i);
            o.m_layer_tools.push_back(lt);
        }
        o.resolve_mixed_filaments(cfg);
        for(auto& lt:o.m_layer_tools)reverse(lt.extruders.begin(),lt.extruders.end());
        o.enforce_mixed_component_order();
        double z=0;
        for(auto& lt:o.m_layer_tools){
            cout<<lt.extruders.size()<<" ";
            for(auto x:lt.extruders)cout<<x<<" ";
            if(lt.mixed_sub_layer_groups.empty())cout<<lt.print_z-z<<" ";
            else for(auto v:lt.mixed_sub_layer_groups.front().sub_heights)cout<<v<<" ";
            z=lt.print_z;
        }
        cout<<"\n";
    }
}
"""


def compile_reference(source, tmp):
    files = {}
    for name, digest in FILES.items():
        data = (source / "src/libslic3r" / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Expected v2.5.4 source for {name}")
        files[name] = data.decode().splitlines(keepends=True)

    def take(name, first, last):
        return "".join(files[name][first-1:last])

    code = HEADER + take("FilamentMixer.hpp", 16, 41)
    for a, b in [(172, 323), (357, 431), (486, 491)]:
        code += take("FilamentMixer.cpp", a, b)
    code += "struct LayerTools {\n" + take("GCode/ToolOrdering.hpp", 209, 246)
    code += ADAPTER + take("GCode/ToolOrdering.cpp", 2315, 2912) + MAIN
    exe = tmp / "reference"
    subprocess.run(["g++", "-std=c++17", "-O2", "-x", "c++", "-", "-o", exe],
                   input=code, text=True, check=True)
    return exe


def cases():
    recipes = [
        ("1,2", "", None, ""), ("2,1", "3,2", None, ""), ("1,2", "0.343,0.657", None, ""),
        ("3,1,2", "5,2,3", None, ""), ("1,2,3,4", "1,2,3,4", None, ""),
        ("1,2", "3,2", "", ""), ("1,2", "1,1", "0.9,0.1", ""),
        ("2,1", "1,2", "0.4,0.9", ""), ("2,1", "", "0.5,0.5", ""),
        ("1,2", "", "0.25,0.75", "0,0.9|0.4,0.1|0.65,0.6|1,0.8"),
        ("2,1", "", "", "0,0.05,,0|1,0.95,0,nan"),
        ("1,2", "", "0.6,0.4", "1,0.3|0.4,0.7|0.2,0.7|0,0.6"),
        ("1,2", "", "", "0,0.2,,12|0.8,0.4,-12,|1,0.1"),
    ]
    for recipe, mask, split, h0 in itertools.product(
            recipes, ["1", "1111111111", "01110011101", "101111101111111"], (0, 1), (0.2, 0.32)):
        components, weights, bounds, curve = recipe
        n = len(components.split(","))
        grad = int(bounds is not None)
        cfg = dict(filament_map=[1]*(n+1), filament_is_mixed=[0]*n+[1],
                   filament_mixed_components=[""]*n+[components],
                   filament_mixed_sublayer_ratios=[""]*n+[weights],
                   filament_mixed_gradient=[0]*n+[grad],
                   filament_mixed_gradient_range=[""]*n+[bounds or ""],
                   filament_mixed_gradient_curve=[""]*n+[curve],
                   enable_mixed_color_sublayer=split, initial_layer_print_height=h0, layer_height=0.2)
        args = [n, split, grad, *map(json.dumps, [components, weights, bounds or "", curve]), mask, h0, 0.2]
        yield cfg, [[n if b == "1" else 0] for b in mask], " ".join(map(str, args))


def flatten(report, first):
    result = []
    for i, row in enumerate(report["layers"]):
        result += [len(row["order"]), *row["order"]]
        if row["mixtures"]:
            components = row["mixtures"][0]["components"]
            if [x["slot"] for x in components] != row["order"]:
                raise ValueError("Invalid component order")
            result.extend(x["height_mm"] for x in components)
        else:
            result.append(0.2 if i else first)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        reference = compile_reference(args.source, folder)
        rows = list(cases())
        stdin = "".join(line + "\n" for _, _, line in rows)
        ref = subprocess.check_output([reference], input=stdin, text=True).splitlines()
        path = folder / "materials.json"
        failed = 0
        with args.csv.open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["input", "layers", "reference", "rust", "passed"])
            for (cfg, layers, line), expected in zip(rows, ref, strict=True):
                path.write_text(json.dumps(cfg))
                data = subprocess.check_output([args.estimate, "--order", path], input=json.dumps(layers), text=True)
                a = list(map(float, expected.split()))
                b = flatten(json.loads(data), cfg["initial_layer_print_height"])
                ok = len(a) == len(b) and all(abs(x-y) < 1e-8 for x, y in zip(a, b))
                writer.writerow([line, len(layers), a, b, ok])
                failed += not ok
    print(len(rows), "cases", sum(len(r[1]) for r in rows), "layers", failed, "disagreements")
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
