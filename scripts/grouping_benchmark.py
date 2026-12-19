"""Compare dual-head material assignments with isolated OrcaSlicer v2.5.4 functions."""
import argparse
import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import random
import subprocess
import tempfile

HASHES = {
    'FilamentGroup.cpp': 'd7f70c9bbfc41f37a4f1a2904f0036caf4d6bbdf1b3331d6fcf29a8d60e1fadd',
    'FilamentGroup.hpp': '4656a22e63223eeede64a9182b18bcadcd4b346e228af28f4a6bbab1ec68ce18',
    'Print.cpp': '983f301272f5cc5622b2870b8467ab4ac761d7172bf858bcbdda61680373b8e5',
    'MultiNozzleUtils.cpp': '3b2645cc199a4b2347ab06c2103315fb83b3f40f3aa4360d7f2739d715d1c81d',
    'MultiNozzleUtils.hpp': '399b11f127ace97551137757b90a69524e77d4788c68287a2ad0c29d24166c01',
    'GCode/ToolOrdering.cpp': 'e7a7c145243e367121358fe288d67b7c862e70950b125c1c623a5faade0c718c',
    'GCode/ToolOrderUtils.cpp': '6bc19710ec64440aedae9d45c1f36bd71684b87e51aaf7ca2d5b8752bda2be72',
}

# Supply only the fields read by Print::is_dynamic_group_reorder and the
# range partition. One physical nozzle and one AMS channel per extruder.
HEADER = r"""
#include <bits/stdc++.h>
namespace boost::multiprecision { using uint128_t=__uint128_t; }
using FlushMatrix=std::vector<std::vector<float>>;
using NozzleVolumeType=int;
enum class FilamentMapMode { fmmAutoForFlush, other };
struct ConfigOptionBool {bool value;};
struct Print {
    struct {
        ConfigOptionBool enabled;
        template<class T> const T* option(const char*) const {return &enabled;}
    } m_full_print_config;
    struct {
        FilamentMapMode filament_map_mode;
        std::vector<double> nozzle_diameter;
        struct {std::vector<bool> values;} filament_is_mixed;
    } m_config;
    std::set<unsigned> used;
    const auto& extruders() const { return used; }
    bool is_dynamic_group_reorder() const;
};
struct VectorHash {
    size_t operator()(const std::vector<unsigned>& x) const {
        return std::accumulate(x.begin(),x.end(),0u);
    }
};
"""

# Enumerate all binary maps in the adapter. For each, the original single-
# nozzle reorder computes flush per head and the analytic simulator computes
# transport. With preload off, interleaving heads does not alter their times.
MAIN = r"""
int main(){
    using namespace std;
    int n, count, enabled, automatic, width, timed;
    float load, unload;
    while(cin>>n>>count>>enabled>>automatic>>width>>timed>>load>>unload) {
        Print print;
        print.m_full_print_config.enabled.value=enabled;
        print.m_config.filament_map_mode=automatic?FilamentMapMode::fmmAutoForFlush:FilamentMapMode::other;
        print.m_config.nozzle_diameter.resize(width);
        vector<vector<unsigned>> layer_fils(count);
        for(auto& row:layer_fils){
            int k;cin>>k;row.resize(k);
            for(auto& id:row){cin>>id;print.used.insert(id);}
        }
        // PARTITION
        cout<<print.is_dynamic_group_reorder();
        for(auto& [bounds,combo]:range_filas_map) cout<<" "<<bounds.first<<" "<<bounds.second;
        cout<<"\n";
        FlushMatrix weights(n, vector<float>(n));
        for(auto& row:weights) for(auto& v:row) cin>>v;
        FilamentGroupContext::SpeedInfo speed{};
        for(int i=0;i<n;++i) for(int h=0;h<2;++h) cin>>speed.filament_print_time[i][h];
        vector<MultiNozzleUtils::NozzleInfo> nozzles={{"0.4",0,0,0},{"0.4",0,1,1}};
        MultiNozzleUtils::FilamentChangeTimeParams params{load/2,unload/2,load,unload};
        for(int bits=0;bits<(1<<n);++bits) {
            vector<int> groups(n),logical(n),seq,noz;
            for(int i=0;i<n;++i){groups[i]=(bits>>i)&1;logical[i]=i;}
            int flush=0;
            for(int h=0;h<2;++h){
                vector<unsigned> group;
                for(int i=0;i<n;++i) if(groups[i]==h) group.push_back(i);
                if(group.empty()) continue;
                vector<vector<unsigned>> out;
                auto custom=[&](int layer,vector<int>& ids){
                    if (layer!=0) return false;
                    for(auto id:layer_fils.front()) ids.push_back(id+1);
                    return true;
                };
                flush+=reorder_filaments_for_minimum_flush_volume_base(group,layer_fils,weights,custom,&out);
                for(auto& layer:out) for(int id:layer) {
                    if(seq.empty()||seq.back()!=id){seq.push_back(id);noz.push_back(h);}
                }
            }
            double change=calc_change_time_for_group(seq,noz,logical,nozzles,params,{},groups);
            double seconds=timed?TimeEvaluator(speed).get_estimated_time(groups):0;
            cout<<flush<<" "<<setprecision(17)<<change<<" "<<seconds<<" "<<evaluate_score(flush,change+seconds,true)<<"\n";
        }
    }
}
"""


def section(data, start, end):
    first = data.index(start)
    return data[first:data.index(end, first)]


def compile_probe(src, exe):
    files = {}
    for file, digest in HASHES.items():
        data = (src / 'src/libslic3r' / file).read_bytes().replace(b'\r\n', b'\n')
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f'Expected v2.5.4 {file}')
        files[Path(file).name] = data.decode()
    h, c = files['MultiNozzleUtils.hpp'], files['MultiNozzleUtils.cpp']
    group, defs = files['FilamentGroup.cpp'], files['FilamentGroup.hpp']
    partition = section(files['ToolOrdering.cpp'], '// key: the sorted+deduped filament set', 'std::set<int> used_filaments;')
    code = '\n'.join([
        HEADER,
        section(files['Print.cpp'], 'bool Print::is_dynamic_group_reorder()', 'int Print::get_filament_config_indx'),
        'namespace MultiNozzleUtils {',
        section(h, 'struct NozzleInfo\n', '// A group of identical nozzles'),
        section(h, 'struct FilamentChangeTimeParams\n', '/**'),
        section(h, 'class NozzleStatusRecorder\n', '// ==================== tool functions'),
        section(c, 'FilamentChangeSimResult simulate_filament_change_time(', 'int LayeredNozzleGroupResult::estimate_seq_flush_weight'),
        '}',
        'struct FilamentGroupContext {',
        section(defs, 'struct SpeedInfo{', 'struct NozzleInfo {'), '};',
        section(defs, 'class TimeEvaluator\n', '// Search budget'),
        section(group, 'double TimeEvaluator::get_estimated_time(', 'void KMediods::set_cluster_group_size'),
        section(group, 'static constexpr double FLUSH_VOLUME_TO_SCORE', 'static double full_evaluate('),
        section(files['ToolOrderUtils.cpp'], 'static std::vector<unsigned int> solve_extruder_order_with_greedy(',
                'int reorder_filaments_for_minimum_flush_volume('),
        MAIN.replace('// PARTITION', partition),
    ])
    subprocess.run(['g++', '-std=gnu++17', '-O1', '-x', 'c++', '-', '-o', exe],
                   input=code, text=True, check=True)


def cases():
    rng = random.Random(254)
    for n, timed, trial in itertools.product(range(2, 6), [False, True], range(4)):
        layers = [list(range(n))] + [rng.sample(range(n), rng.randrange(1, n+1)) for _ in range(7)]
        profile = dict(filament_map=[1]*n, nozzle_diameter=[0.4, 0.4],
                       machine_load_filament_time=7.25, machine_unload_filament_time=5.5,
                       has_filament_switcher=True, group_algo_with_time=timed,
                       group_print_seconds=[[rng.randrange(100), rng.randrange(100)] for _ in range(n)],
                       flush_multiplier=1, wipe_tower_type='type1',
                       flush_volumes_matrix=[0 if i == j else rng.randrange(1, 200)
                                             for i in range(n) for j in range(n)])
        yield f'static-{n}-{int(timed)}-{trial}', profile, layers
    for mode, flag, width in itertools.product(['Auto For Flush', 'Manual', 'Nozzle Manual', 'Auto For Match'],
                                                [True, False], [1, 2]):
        p = dict(filament_map=[1, 1, 1], nozzle_diameter=[0.4]*width, filament_map_mode=mode,
                 has_filament_switcher=True, enable_filament_dynamic_map=flag)
        yield f'gate-{mode}-{int(flag)}-{width}', p, [[0, 1], [1, 0], [1, 2], [1], [0, 1]]


def run(args, folder):
    exe = folder / 'probe'
    compile_probe(args.source, exe)
    path = folder / 'input.json'
    rows = []
    for case, p, layers in cases():
        n = len(p['filament_map'])
        path.write_text(json.dumps(p))
        report = json.loads(subprocess.check_output([args.estimate, '--order', path],
                                                    text=True, input=json.dumps(layers)))['grouping']
        data = [n, len(layers), int(p.get('enable_filament_dynamic_map', False)),
                int(p.get('filament_map_mode','Auto For Flush') == 'Auto For Flush'),
                len(p['nozzle_diameter']), int(p.get('group_algo_with_time',False)),
                p.get('machine_load_filament_time',0), p.get('machine_unload_filament_time',0)]
        for layer in layers:
            data.extend([len(layer), *layer])
        data.extend(p.get('flush_volumes_matrix', [0]*(n*n)))
        for times in p.get('group_print_seconds', [[0,0]]*n):
            data.extend(times)
        output = subprocess.check_output([exe], input=' '.join(map(str, data)), text=True).splitlines()
        flag, *ranges = map(int, output[0].split())
        rows.append((case, 'dynamic', report['dynamic_eligible'], bool(flag), report['dynamic_eligible']==bool(flag)))
        if flag:
            actual = [r[k] for r in report['ranges'] for k in ('first_layer','last_layer')]
            rows.append((case, 'ranges', actual, ranges, actual==ranges))
        if not case.startswith('static-'):
            continue
        scores = [list(map(float, s.split())) for s in output[1:]]
        assert len(scores) == 1 << n
        best = min(r[3] for r in scores)
        selected = sum((head-1)<<i for i,head in enumerate(report['ranges'][0]['filament_map']))
        for key, reference in zip(('flush_mm3','transport_s','print_s','score'), scores[selected]):
            actual = report['suggested_cost'][key]
            rows.append((case, key, actual, reference, math.isclose(actual,reference,abs_tol=1e-6)))
        cost = report['suggested_cost']['score']
        rows.append((case, 'minimum', cost, best, math.isclose(cost,best,abs_tol=1e-6)))
    with args.csv.open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['case','field','rust','orca','passed'])
        writer.writerows(rows)
    print(len(rows), 'checks,', sum(not r[-1] for r in rows), 'differences')
    if not all(row[-1] for row in rows):
        raise SystemExit(1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='OrcaSlicer-2.5.4 source tree')
    parser.add_argument('--estimate', type=Path, default=Path('target/release/examples/estimate'))
    parser.add_argument('--csv', type=Path, required=True)
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args(), Path(tmp))
