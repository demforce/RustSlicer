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
    licenses = {}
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
    embedded = b"A1CAD01\0" in binary.read_bytes()
    if embedded != local_a1:
        raise ValueError("Il profilo incorporato e l'opzione --local-a1 non corrispondono")
    folder = DIST / "local-a1" if local_a1 else DIST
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
        # Keep corresponding source alongside the binaries, even for offline copies.
        source = app / "source"
        for pattern in ("Cargo.*", "build.rs", ".gitignore", "src/**/*.rs", "tests/**/*.rs", "tests/support/*.txt",
                        "examples/*.rs", "app/Cargo.*", "app/src/**/*.rs", "app/tests/*.rs",
                        "rust-toolchain.toml", "app/assets/**/*.txt", "app/assets/**/*.ttf",
                        "app/assets/README.md",
                        "scripts/*.py", "samples/*.stl", "LICENSE", "docs/portable.txt",
                        "docs/development.md"):
            for path in ROOT.glob(pattern):
                dest = source / path.relative_to(ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, dest)
        if local_a1:
            (source / "local-a1").mkdir()
            for name in ("head.bin", "A1-toolhead.step"):
                shutil.copyfile(ROOT / "local-a1" / name, source / "local-a1" / name)
            shutil.copyfile(ROOT / "docs/a1-locale.md", source / "docs/a1-locale.md")
            local = (ROOT / "docs/a1-locale.md").read_text(encoding="utf-8")
            readme = app / "LEGGIMI.txt"
            readme.write_text(local + "\n\n" + readme.read_text(encoding="utf-8"), encoding="utf-8")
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
