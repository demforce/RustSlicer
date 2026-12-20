"""Compare static nozzle groups and AMS limits with isolated OrcaSlicer v2.5.4 C++ functions."""
import argparse
import csv
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import tempfile

HASHES = {
    "PrintConfig.hpp": "62f6a8263e0fbcd6d6c63cf81c2320e6f8fab53e546198625cc6dc4ce78dc9c5",
    "PrintConfig.cpp": "d24db8d744e567bf1156d432acbbea7b2ad178d6b6b350eecf8707c1ce3fab54",
    "GCode/ToolOrdering.cpp": "e7a7c145243e367121358fe288d67b7c862e70950b125c1c623a5faade0c718c",
    "FilamentGroupUtils.cpp": "994b464d8869b2ec735eb991301d0b8d186c86900a8abb4c4c4a2e82577f991e",
}
# Provide only the config fields read by the extracted functions. Their Boost
# calls use a single separator without token compression. Preserve empty tokens.
PRELUDE = r"""
#include <algorithm>
#include <cassert>
#include <cstdlib>
#include <iomanip>
#include <iostream>
#include <map>
#include <string>
#include <vector>
#define BOOST_LOG_TRIVIAL(x) if (false) std::cerr
using t_config_enum_values = std::map<std::string,int>;
namespace boost::algorithm {
    char is_any_of(const char* x) {return *x;}
    void split(std::vector<std::string>& parts,const std::string& value,char sep) {
        size_t a=0;
        for(;;) {
            auto b=value.find(sep,a);
            parts.push_back(value.substr(a,b-a));
            if(b==std::string::npos) break;
            a=b+1;
        }
    }
}
template<class T> struct Column {std::vector<T> values;};
struct PrintConfig {
    Column<std::string> extruder_nozzle_stats;
    Column<int> nozzle_volume_type,extruder_max_nozzle_count;
    Column<double> nozzle_diameter;
};
std::string format_diameter_to_str(double d) {return std::to_string(d);}
namespace MultiNozzleUtils {
    struct NozzleGroupInfo {
        int type, count;
        NozzleGroupInfo(std::string,int t,int,int n):type(t),count(n){}
    };
}
"""
MAIN = r"""
int main() {
    std::string volume,stats,ams;
    int maximum,filament_nums;
    bool has_filament_switcher;
    while(std::cin>>maximum>>filament_nums>>has_filament_switcher
        >>std::quoted(volume)>>std::quoted(stats)>>std::quoted(ams)) {
        PrintConfig cfg;
        cfg.nozzle_diameter.values={0.4};
        cfg.nozzle_volume_type.values={s_keys_map_NozzleVolumeType.at(volume)};
        cfg.extruder_nozzle_stats.values={stats};
        cfg.extruder_max_nozzle_count.values={maximum};
        auto groups=build_nozzle_groups(cfg,1);
        auto group_size=calc_max_group_size(get_extruder_ams_count({ams}),false);
        std::cout << group_size[0] << " ";
        SWITCHER_LIMIT
        std::cout << group_size[0];
        for(auto g:groups) std::cout << " " << g.type << " " << g.count;
        std::cout << "\n";
    }
}
"""


def build(source, exe):
    files = {}
    for file, digest in HASHES.items():
        data = (source / "src/libslic3r" / file).read_bytes().replace(b"\r\n", b"\n")
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"Expected unmodified v2.5.4 {file}")
        files[file] = data.decode().splitlines(keepends=True)
    config, ordering = files["PrintConfig.cpp"], files["GCode/ToolOrdering.cpp"]
    text = "".join([PRELUDE, *files["PrintConfig.hpp"][617:630], *config[737:745], *config[882:903],
                    *config[953:987], *files["FilamentGroupUtils.cpp"][87:103], *ordering[1549:1571],
                    MAIN.replace("SWITCHER_LIMIT", "".join(ordering[1634:1639]))])
    subprocess.run(["c++", "-std=c++17", "-O2", "-x", "c++", "-", "-o", exe], input=text, text=True, check=True)


def compare(args, path):
    exe = path / "reference"
    build(args.source, exe)
    ids = {"Standard": 0, "High Flow": 1, "Hybrid": 2, "TPU High Flow": 3, "E3D High Flow": 5, "Extra High Flow": 6}
    cases = list(itertools.product(ids, [
        "", "Standard#2", "High Flow#2|Standard#1", "bad|Unknown#4|TPU High Flow#3",
        "High Flow#1|E3D High Flow#2|High Flow#3", "Extra High Flow#2#x|Standard#4x",
    ], ["", "4#1", "4#1|2#3", "2#2|2#1"], [0, 1]))
    lines = [f"4 6 {switch} " + " ".join(map(json.dumps, [volume, stats, ams])) for volume, stats, ams, switch in cases]
    reference = subprocess.check_output([exe], input="\n".join(lines)+"\n", text=True).splitlines()
    profile = path / "profile.json"
    for case, answer in zip(cases, reference, strict=True):
        volume, stats, ams, switch = case
        profile.write_text(json.dumps(dict(filament_map=[1]*6, nozzle_volume_type=volume, extruder_max_nozzle_count=4,
                                           extruder_nozzle_stats=stats, extruder_ams_count=ams, has_filament_switcher=switch)))
        report = json.loads(subprocess.check_output([args.estimate, "--order", profile], input="[[0]]", text=True))
        head = report["hardware"]["heads"][0]
        values = [head["capacity"], head["group_limit"]]
        for group in head["groups"]:
            values.extend([ids[group["volume_type"]], group["count"]])
        expected = list(map(int, answer.split()))
        yield [*case, values, expected, values == expected]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    opts = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, opts.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["volume", "stats", "ams", "switcher", "rust", "orca", "passed"])
        rows = list(compare(opts, Path(tmp)))
        writer.writerows(rows)
        print(len(rows), "cases", sum(row[-1] for row in rows), "matching inventories")
        if not all(row[-1] for row in rows):
            raise SystemExit("Inventory differs")
