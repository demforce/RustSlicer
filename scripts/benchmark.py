"""Measure release slicing after import and Linux peak RSS including import."""
from pathlib import Path
import statistics
import subprocess
import sys


def benchmark(binary, name, mode, count):
    args = [binary, f"fixtures/{name}.stl", mode, str(count)]
    times, peaks = [], []
    for _ in range(5):
        output = subprocess.check_output(args, text=True).split()
        times.append(float(output[-4]))
        peaks.append(int(output[-2]))
    return statistics.median(times), statistics.median(peaks)


if __name__ == "__main__":
    args = sys.argv[1:]
    if args[:1] == ["--seams"]:
        args = args[1:]
        cases = [("cube", "job", 300), ("hole", "job", 20), ("hole", "walls", 20),
                 ("tube", "job", 4), ("fluted", "job", 1)]
    else:
        cases = [("cube", "job", 10000), ("hole", "job", 5000),
                 ("large", "job", 1), ("detailed", "contours", 5)]
    binaries = args or [Path("target/release/examples/bench")]
    for case in cases:
        for path in binaries:
            micros, rss = benchmark(path, *case)
            print(f"{path} {case[0]} {case[1]} {micros:.2f} us {rss} KiB", flush=True)
