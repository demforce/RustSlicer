"""Offline comparison of an A1 planar Rust job and an independent Studio slice."""
import argparse
import math
from pathlib import Path
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile

from a1_profiles import COMMON, digest, import_profiles, save

ROOT = Path(__file__).resolve().parents[1]
VERSION = "02.09.02.65"
AREA = math.pi * 0.875**2


def require(condition, message):
    if not condition:
        raise ValueError(message)


def split_once(text, marker):
    require(text.count(marker) == 1, f"Delimitatore assente o ambiguo: {marker.strip()}")
    return text.split(marker)


def studio_blocks(code, overrides=None):
    header, executable = split_once(code, "; EXECUTABLE_BLOCK_START\n")
    require(f"; BambuStudio {VERSION}\n" in header, "Versione Studio inattesa")
    _, config = split_once(header, "; CONFIG_BLOCK_START\n")
    config, _ = split_once(config, "; CONFIG_BLOCK_END\n")
    params = dict(s[2:].split(" = ", 1) for s in config.splitlines()
                  if s.startswith("; ") and " = " in s)
    for k, v in (COMMON | (overrides or {})).items():
        require(params.get(k) == v, f"Studio ha cambiato {k} in {params.get(k)}")
    executable, _ = split_once(executable, "; EXECUTABLE_BLOCK_END\n")
    for line in executable.splitlines():
        require(not set("[]{}").intersection(line.split(";")[0]), "Macro non risolta")
    start, rest = split_once(executable, "; MACHINE_START_GCODE_END\n")
    initial, sep, rest = rest.partition("; CHANGE_LAYER\n")
    require(sep and "G90\nG21\nM83 " in initial, "Modalità assi o estrusione inattesa")
    model, end = split_once(rest, "; MACHINE_END_GCODE_START\n")
    model, tail = split_once(model, "M981 S0 P20000")
    shutdown = {line.split(";")[0].strip() for line in end.splitlines()}
    home = any(line.strip().split(" ")[0] == "G28" for line in start.splitlines())
    require({"M104 S0", "M140 S0"} <= shutdown and home,
            "Sequenze macchina incomplete")
    prefix = start + "; MACHINE_START_GCODE_END\n" + initial
    suffix = "M981 S0 P20000" + tail + "; MACHINE_END_GCODE_START\n" + end
    # Studio's progress estimates are tied to the reference toolpath.
    def strip_time(block):
        return "".join(line for line in block.splitlines(True) if not line.startswith("M73 P"))
    return config, params, strip_time(prefix), sep + model, strip_time(suffix)


def measure(model, candidate=False):
    """Read model-only G-code in absolute XYZ / relative E mode, ignoring purge and wipe E."""
    pos = {}
    layers = []
    feed = 0
    peak = 0
    retract = 0
    balance = 0
    skipping = False
    for raw in model.splitlines():
        line = raw.strip()
        if line == "; SKIPPABLE_START":
            require(not skipping, "Blocco opzionale annidato")
            skipping = True
        if line == "; SKIPPABLE_END":
            require(skipping, "Fine blocco opzionale inattesa")
            skipping = False
        if skipping:
            continue
        if line == "; CHANGE_LAYER":
            layers.append(dict(z=None, xy_mm=0., volume_mm3=0., moves=0,
                               bounds=[math.inf, math.inf, -math.inf, -math.inf]))
        words = line.split(";")[0].split()
        if not words or words[0] in ("G90", "M83", "G21", "G17"):
            continue
        op = words[0]
        require(op not in ("M82", "G91"), "Cambio di modalità non supportato")
        if op.startswith("M"):
            continue
        require(op in ("G0", "G1", "G3"), f"Comando inatteso: {op}")
        args = {w[0]: float(w[1:]) for w in words[1:]}
        require(all(math.isfinite(v) for v in args.values()), "Valore non finito")
        prev = pos.copy()
        pos.update({k: v for k, v in args.items() if k in "XYZ"})
        feed = args.get("F", feed)
        e = args.get("E", 0)
        if op == "G3":
            require(not e and "X" not in args and "Y" not in args, "Arco non supportato")
        if e < 0:
            retract -= e
        if e <= 0 or not ("X" in args or "Y" in args):
            balance += e
            continue
        require(layers and all(k in pos and k in prev for k in "XYZ"), "Coordinate mancanti")
        length = math.hypot(pos["X"]-prev["X"], pos["Y"]-prev["Y"])
        layer = layers[-1]
        z = pos["Z"]
        require(length > 0 and feed > 0 and prev["Z"] == z and layer["z"] in (None, z),
                "Estrusione non planare o senza lunghezza")
        if candidate:
            require(abs(balance) < 1e-6, "Ripresa dopo retrazione non bilanciata")
        layer["z"] = z
        layer["xy_mm"] += length
        layer["volume_mm3"] += e * AREA
        layer["moves"] += 1
        peak = max(peak, e * AREA * feed / (60 * length))
        for i, axis in enumerate("XY"):
            bounds = layer["bounds"]
            bounds[i] = min(bounds[i], prev[axis], pos[axis])
            bounds[i+2] = max(bounds[i+2], prev[axis], pos[axis])
    require(not skipping and layers and all(l["moves"] for l in layers), "Strato o blocco incompleto")
    return dict(layers=layers, volume_mm3=sum(l["volume_mm3"] for l in layers),
                xy_mm=sum(l["xy_mm"] for l in layers), peak_mm3_s=peak,
                retracted_mm=retract, final_balance_mm=balance)


def compare(blocks, body):
    _, params, prefix, model, suffix = blocks
    studio = measure(model)
    rust = measure(body, candidate=True)
    require(abs(studio["final_balance_mm"] - rust["final_balance_mm"]) < 1e-4,
            "Stato di retrazione diverso da Studio prima della sequenza finale")
    require(abs(rust["final_balance_mm"] + float(params["retraction_length"])) < 1e-6,
            "Retrazione finale errata")
    require(rust["peak_mm3_s"] <= float(params["filament_max_volumetric_speed"]) + 1e-4,
            "Superata portata volumetrica")
    for i, (a, b) in enumerate(zip(studio["layers"], rust["layers"], strict=True), 1):
        require(abs(a["z"]-b["z"]) < 1e-5, f"Quota diversa allo strato {i}")
        require(max(abs(x-y) for x, y in zip(a["bounds"], b["bounds"])) <= 0.01,
                f"Ingombri diversi allo strato {i}")
    report = dict(studio=studio, rust=rust, volume_delta_percent=100 * (
        rust["volume_mm3"]/studio["volume_mm3"]-1))
    candidate = ("; EXPERIMENTAL OFFLINE COMPARISON ONLY - DO NOT PRINT\n"
                 + prefix + body + suffix)
    return report, candidate


def studio_reference(studio, bbl, stl, output, overrides=None):
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    presets = import_profiles(bbl, output)
    if overrides:
        save(output / "process.json", presets["process"] | overrides)
    require(stl.suffix.lower() == ".stl" and stl.stat().st_size <= 64 * 1024**2,
            "Serve uno STL da massimo 64 MiB")
    data = stl.read_bytes()
    (output / "model.stl").write_bytes(data)
    with tempfile.TemporaryDirectory() as settings, (output / "studio.log").open("wb") as log:
        subprocess.run([str(studio.resolve()), "--datadir", settings, "--load-settings",
                        "machine.json;process.json", "--load-filaments", "filament.json",
                        "--orient", "0", "--arrange", "1", "--slice", "0", "--export-3mf",
                        "reference.3mf", "--outputdir", str(output), "model.stl"],
                       cwd=output, stdout=log, stderr=subprocess.STDOUT, check=True)
    with ZipFile(output / "reference.3mf") as archive:
        raw = archive.read("Metadata/plate_1.gcode")
    require(raw == (output / "plate_1.gcode").read_bytes(), "G-code diverso nel 3MF")
    return data, raw


def run(studio, bbl, stl, output):
    output = output.resolve()
    data, raw = studio_reference(studio, bbl, stl, output)
    reference = raw.decode("utf-8").replace("\r\n", "\n")
    blocks = studio_blocks(reference)
    config = blocks[0]
    body = subprocess.run(["cargo", "run", "--locked", "--offline", "--quiet",
                           "--example", "a1_planar", "--", str(output / "model.stl")],
                          cwd=ROOT, input=config, text=True, stdout=subprocess.PIPE,
                          check=True).stdout
    report, candidate = compare(blocks, body)
    report.update(stl_sha256=digest(data), studio_version=VERSION,
                  reference_sha256=digest(raw), candidate_sha256=digest(candidate.encode()))
    save(output / "comparison.json", report)
    (output / "a1.offline.gcode.txt").write_bytes(candidate.encode())
    print(f'{len(report["rust"]["layers"])} strati, scarto volume '
          f'{report["volume_delta_percent"]:+.2f}% · {output / "comparison.json"}')


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--studio", required=True, type=Path)
    cli.add_argument("--bbl", required=True, type=Path)
    cli.add_argument("stl", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    try:
        run(args.studio, args.bbl, args.stl, args.output)
    except (OSError, ValueError, KeyError, BadZipFile, subprocess.CalledProcessError) as error:
        cli.error(str(error))
