"""Build a portable archive from a release binary. No runtime Python required."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def notices(target):
    metadata = subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--manifest-path", str(ROOT / "app/Cargo.toml"), "--filter-platform", target
    ])
    result = ["OrcaRust | Componenti di terze parti"]
    licenses = {(ROOT / "profiles/a1/README.md").read_text(encoding="utf-8"): ["Bambu Studio A1"]}
    for dep in json.loads(metadata)["packages"]:
        if not dep["source"]:
            continue
        name = f'{dep["name"]} {dep["version"]}'
        result.append(f'{name} | {dep["license"]} | {dep["repository"] or "https://crates.io/crates/" + dep["name"]}')
        folder = Path(dep["manifest_path"]).parent
        files = [p for p in folder.iterdir()
                 if p.is_file() and p.name.lower().startswith(("license", "copying", "notice"))]
        if dep["name"] == "epaint_default_fonts":
            files.extend((folder / "fonts").glob("*.txt"))
        for path in sorted(files):
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            licenses.setdefault(text, []).append(name)
    for path in sorted((ROOT / "app/assets").rglob("*.txt")):
        licenses.setdefault(path.read_text(encoding="utf-8").strip(), []).append(
            str(path.relative_to(ROOT)))
    for text, owners in licenses.items():
        result.append("\n" + ", ".join(owners) + "\n\n" + text)
    return "\n".join(result) + "\n"


def package(binary, target, local_a1=False):
    windows = target in ("x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc")
    if not windows and target != "x86_64-unknown-linux-gnu":
        raise ValueError(f"Target non supportato: {target}")
    platform = "windows-x64" if windows else "linux-x64"
    executable = "OrcaRust.exe" if windows else "OrcaRust"
    with binary.open("rb") as stream:
        if not stream.read(4).startswith(b"MZ" if windows else b"\x7fELF"):
            raise ValueError("Il binario non corrisponde alla piattaforma scelta")
    # head.bin is now a separate, optional runtime asset. Never bundle
    # a previous executable with an embedded copy of the private geometry.
    data = binary.read_bytes()
    if b"A1CAD01\0\x8c\x16\0\0\0\0\xc0@" in data:
        raise ValueError("Il binario incorpora il vecchio CAD privato")
    asset = ROOT / "local-a1/head.bin"
    if local_a1 and hashlib.sha256(asset.read_bytes()).hexdigest() != (
        "31cb9591c456cc838f07835aa29d471cf55bf937d08df34b111181b15eb02582"
    ):
        raise ValueError("Il profilo STEP non corrisponde alla testina verificata")
    folder = DIST / "v0.7.0"
    if local_a1:
        folder = folder / "local-a1"
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        app = Path(tmp) / "OrcaRust"
        app.mkdir()
        shutil.copyfile(binary, app / executable)
        (app / executable).chmod(0o755)
        shutil.copyfile(ROOT / "LICENSE", app / "LICENSE")
        shutil.copyfile(ROOT / "docs/portable.txt", app / "LEGGIMI.txt")
        (app / "THIRD_PARTY.txt").write_text(notices(target), encoding="utf-8")
        for sample in sorted((ROOT / "samples").glob("*.stl")):
            (app / "samples").mkdir(exist_ok=True)
            shutil.copyfile(sample, app / "samples" / sample.name)
        shutil.copyfile(ROOT / "calibration/A1-40x24x4.stl", app / "samples/A1-40x24x4.stl")
        # Keep corresponding source alongside the binaries, even for offline copies.
        source = app / "source"
        for pattern in ("calibration/*.csv", "calibration/*.3mf", "calibration/*.stl",
                        "calibration/*.py", "calibration/README.md", "fdm/scripts/coupon.py",
                        "fdm/scripts/fixtures.py", "Cargo.*", ".gitignore", "src/**/*.rs", "tests/**/*.rs", "tests/support/*.txt",
                        "examples/*.rs", "app/Cargo.*", "app/src/**/*.rs", "app/src/*.wgsl", "app/tests/*.rs",
                        "offline/Cargo.toml", "offline/Cargo.lock", "offline/rust-toolchain.toml",
                        "offline/src/**/*.rs", "offline/examples/*.rs", "offline/tests/**/*.rs",
                        "offline/app/Cargo.toml", "offline/app/src/**/*.rs", "offline/app/src/*.wgsl",
                        "offline/app/tests/*.rs", "offline/profiles/a1.json", "offline/profiles/generic.json",
                        "offline/README.md", "offline/docs/*.md", "offline/docs/assets/*.png",
                        "docs/assets/planar.png",
                        "rust-toolchain.toml", "app/assets/**/*.txt", "app/assets/**/*.ttf",
                        "app/assets/README.md",
                        "scripts/*.py", "samples/*.stl", "LICENSE", "docs/portable.txt",
                        "docs/development.md", "docs/a1-locale.md", "docs/a1-export.md",
                        "profiles/a1/*", "docs/assets/a1-export.png",
                        "docs/a1-confronto.md", "docs/a1-collaudo.md", "docs/results/a1-0.4.0.csv",
                        "docs/results/a1-0.4.1.csv", "docs/results/a1-xyz.csv", "docs/a1-misure.md",
                        "docs/a1-xyz.md", "docs/process.md", "docs/assets/process.png", "CONTRIBUTING.md",
                        "docs/a1-process.md", "docs/results/a1-060-*.csv", "docs/assets/a1-process.png"):
            for path in ROOT.glob(pattern):
                dest = source / path.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, dest)
        if local_a1:
            shutil.copyfile(asset, app / "head.bin")
            readme = app / "LEGGIMI.txt"
            readme.write_text(
                "COPIA PRIVATA · Include head.bin derivato dallo STEP A1. "
                "Conserva questa copia in locale.\n\n" + readme.read_text(encoding="utf-8"),
                encoding="utf-8",
            )
        for path in app.rglob("*"):
            if path.name != executable or path.is_dir():
                path.chmod(0o755 if path.is_dir() else 0o644)
        app.chmod(0o755)
        archive = Path(shutil.make_archive(str(folder / (("OrcaRust-A1-" if local_a1 else "OrcaRust-") + platform)),
                                          "zip" if windows else "gztar", tmp, app.name))
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name
    (folder / (archive.name + ".sha256")).write_text(checksum + "\n", encoding="ascii")
    print(checksum)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("target")
    cli.add_argument("binary", type=Path)
    cli.add_argument("--local-a1", action="store_true")
    args = cli.parse_args()
    package(args.binary, args.target, args.local_a1)
