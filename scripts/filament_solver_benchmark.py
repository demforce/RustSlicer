"""Compare Rust layer orders with OrcaSlicer v2.5.4 ToolOrderUtils.cpp on fixed-seed cases."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import random
import subprocess
import tempfile

PRELUDE = """
#include <algorithm>
#include <cassert>
#include <iostream>
#include <limits>
#include <optional>
#include <vector>
"""
MAIN = """
int main() {
    unsigned n, a, b, start;
    while (std::cin >> n >> a >> b >> start) {
        std::vector<std::vector<float>> w(n,std::vector<float>(n));
        for(auto& row:w) for(auto& x:row) std::cin >> x;
        std::vector<unsigned> current(a), next(b);
        for(auto& x:current) std::cin >> x;
        for(auto& x:next) std::cin >> x;
        float cost;
        auto seq=get_extruders_order(w,current,next,start,a<=5 && b<=5,&cost);
        for(auto x:seq) std::cout << x << " ";
        std::cout << "\\n";
    }
}
"""


def compare(args, path):
    data = (args.source / "src/libslic3r/GCode/ToolOrderUtils.cpp").read_bytes().replace(b"\r\n", b"\n")
    if hashlib.sha256(data).hexdigest() != "6bc19710ec64440aedae9d45c1f36bd71684b87e51aaf7ca2d5b8752bda2be72":
        raise ValueError("Expected unmodified v2.5.4 ToolOrderUtils.cpp")
    lines = data.decode().splitlines(keepends=True)
    source = "".join([PRELUDE, *lines[796:975], *lines[990:1018], MAIN])
    exe = path / "reference"
    subprocess.run(["c++", "-std=c++17", "-O2", "-x", "c++", "-", "-o", exe], input=source, text=True, check=True)
    rng = random.Random(254)
    cases = []
    stdin = []
    for count in [1, 2, 3, 4, 5, 6, 8, 10, 12, 21, 24]:
        for idx in range(24):
            n = count+2
            start = rng.randrange(n)
            current = rng.sample(range(n), count)
            future = rng.sample(range(n), idx % min(7, n+1))
            matrix = [0 if i == j else rng.randrange([1, 5, 800][idx % 3])/2
                      for i in range(n) for j in range(n)]
            cases.append((n, start, current, future, matrix))
            stdin.append(" ".join(map(str, [n, count, len(future), start, *matrix, *current, *future])))
    answers = subprocess.check_output([exe], input="\n".join(stdin)+"\n", text=True).splitlines()
    profile = path / "profile.json"
    for idx, ((n, start, current, future, matrix), answer) in enumerate(zip(cases, answers, strict=True)):
        profile.write_text(json.dumps(dict(filament_map=[1]*n, flush_multiplier=1, flush_volumes_matrix=matrix)))
        layers = [[start], current] + ([future] if future else [])
        report = json.loads(subprocess.check_output([args.estimate, "--order", profile], input=json.dumps(layers), text=True))
        a = report["layers"][1]["order"]
        b = list(map(int, answer.split()))
        yield [idx, start, current, future, a, b, a == b]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--estimate", type=Path, default=Path("target/release/examples/estimate"))
    parser.add_argument("--csv", type=Path, required=True)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp, options.csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case", "start", "current", "next", "rust", "orca", "passed"])
        results = list(compare(options, Path(tmp)))
        writer.writerows(results)
        print(len(results), "cases", sum(row[-1] for row in results), "matching sequences")
        if not all(row[-1] for row in results):
            raise SystemExit("Order differs")
