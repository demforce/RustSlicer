"""Audit Rust non-planar simulation against BBL limits. Never connects to a printer."""
import argparse
import csv
import json
import math
from pathlib import Path
import subprocess

from a1_compare import AREA, ROOT, require
from a1_profiles import digest


def audit(code, machine, filament):
    require(code.startswith("; SIMULATION ONLY - NOT FOR PRINTERS\n"), "Serve la simulazione Rust")
    require(machine["printer_model"] == "Bambu Lab A1"
            and machine["nozzle_diameter"] == ["0.4"], "Profilo incompatibile")
    dims = {"nozzle_height": 4.76, "extruder_clearance_max_radius": 73,
            "extruder_clearance_height_to_rod": 25, "printable_height": 256}
    for key, value in dims.items():
        require(float(machine[key]) == value, f"Geometria nominale inattesa: {key}")
    limits = {k: float(machine[f"machine_max_speed_{k.lower()}"][0]) for k in "XYZE"}
    flow = float(filament["filament_max_volumetric_speed"][0])
    peaks = dict.fromkeys("XYZE", 0.)
    position = (0., 0., 0.)
    combined = {}
    peak_flow = peak_z = 0.
    total = xyz = 0
    for line, raw in enumerate(code.splitlines(), 1):
        if raw.startswith(";") or raw in ("G21", "G90", "M83"):
            continue
        op, *words = raw.split()
        require(op == "G1", f"Comando inatteso alla riga {line}")
        values = {w[0]: float(w[1:]) for w in words}
        require(all(math.isfinite(v) for v in values.values()) and values["F"] > 0,
                f"Valore non valido alla riga {line}")
        dest = tuple(values.get(k, p) for k, p in zip("XYZ", position))
        require(all(0 <= p <= 256 for p in dest), f"Fuori volume alla riga {line}")
        delta = [b-a for a, b in zip(position, dest)]
        length = math.hypot(*delta)
        require(length > 0, f"Movimento nullo alla riga {line}")
        seconds = length * 60 / values["F"]
        e = values.get("E", 0.)
        require(0 <= e * AREA / seconds <= flow, f"Portata fuori limite alla riga {line}")
        peak_flow = max(peak_flow, e * AREA / seconds)
        for k, d in zip("XYZE", delta + [e]):
            speed = abs(d) / seconds
            require(speed <= limits[k] + 1e-8, f"Velocità {k} oltre il limite alla riga {line}")
            peaks[k] = max(peaks[k], speed)
        dx, dy, dz = delta
        if e and dz and (dx or dy):
            combined[line] = (position, dest)
            xyz += int(bool(dx and dy))
            peak_z = max(peak_z, abs(dz) / seconds)
        position = dest
        total += 1
    require(combined, "Nessuna estrusione con variazione simultanea XY e Z")
    return dict(moves=total, xy_with_z=len(combined), all_three_axes=xyz,
                max_combined_z_mm_s=peak_z, max_mm_s=peaks, limits_mm_s=limits,
                peak_mm3_s=peak_flow, limit_mm3_s=flow, nominal_mm=dims,
                physical_geometry_verified=False, firmware_verified=False), combined


def deviations(rows, segments):
    """Point-to-segment residuals for externally registered samples, in bed coordinates."""
    errors = []
    covered = set()
    for row in rows:
        line = int(row["line"])
        require(line in segments, f"Riga fuori dai tratti combinati: {line}")
        a, b = segments[line]
        p = [float(row[k]) for k in "xyz"]
        require(all(math.isfinite(x) for x in p), "Campione non valido")
        d = [v-u for u, v in zip(a, b)]
        t = sum((x-u)*v for x, u, v in zip(p, a, d)) / sum(v*v for v in d)
        nearest = [u + v*min(1., max(0., t)) for u, v in zip(a, d)]
        errors.append(math.dist(p, nearest))
        covered.add(line)
    require(errors, "Traccia vuota")
    return dict(samples=len(errors), segments_sampled=len(covered),
                max_mm=max(errors), rms_mm=math.sqrt(sum(x*x for x in errors)/len(errors)))


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("profiles", type=Path, help="Cartella prodotta da a1_compare.py")
    cli.add_argument("stl", type=Path)
    cli.add_argument("--trace", type=Path, help="Campioni misurati CSV con colonne line,x,y,z")
    cli.add_argument("--firmware")
    args = cli.parse_args()
    if bool(args.trace) != bool(args.firmware):
        cli.error("Specificare insieme traccia e versione firmware")
    code = subprocess.run(["cargo", "run", "--quiet", "--locked", "--offline",
                           "--example", "inspect", "--", str(args.stl.resolve()), "--non-planar", "A1"],
                          cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True).stdout
    machine, filament = (json.loads((args.profiles / name).read_bytes())
                         for name in ("machine.json", "filament.json"))
    report, combined = audit(code, machine, filament)
    report.update(simulation_sha256=digest(code.encode()), firmware=args.firmware)
    if args.trace:
        with args.trace.open(newline="") as stream:
            report["observed"] = deviations(csv.DictReader(stream), combined)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
