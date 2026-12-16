"""Package an already built Windows release, without signing or publishing."""
from pathlib import Path
import json
import shutil
import hashlib
import subprocess
import sys
import zipfile

ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'dist'
VERSION='0.2.0-beta.1'


def notices(target):
    meta=json.loads(subprocess.check_output(['cargo','metadata','--locked','--format-version','1',
             '--manifest-path',str(ROOT/'app/Cargo.toml'),'--filter-platform',target]))
    texts={}
    lines=[]
    for pkg in sorted(meta['packages'],key=lambda x:x['name']):
        directory=Path(pkg['manifest_path']).parent
        lines.append(f"{pkg['name']} {pkg['version']}  {pkg['license']}  {pkg['repository'] or ''}")
        if pkg['source'] is None:
            continue
        for path in sorted(directory.rglob('*')):
            if path.is_file() and path.name.upper().startswith(('LICENSE','LICENCE','COPYING','NOTICE','OFL','UFL','COPYRIGHT','HACK-REGULAR.TXT','EMOJI-ICON-FONT-MIT-LICENSE')):
                text=path.read_text(errors='replace').strip()
                if text:
                    texts.setdefault(text,[]).append(pkg['name']+'/'+path.name)
    return '\n'.join(lines)+'\n\n'+'\n\n'.join(', '.join(v)+'\n'+k for k,v in texts.items())


def main(target):
    folder=OUT/'portable'
    if folder.exists():
        raise SystemExit('Use a clean dist directory')
    folder.mkdir(parents=True)
    (folder/'calibration').mkdir()
    exe=ROOT/'app/target'/target/'release/orca-rust-desktop.exe'
    shutil.copy(exe,folder/exe.name)
    for path in ['README.md','CHANGELOG.md','LICENSE','calibration/README.md','calibration/analizza.py',
                 'calibration/A1-40x24x4.stl','calibration/misure.csv','calibration/A1-40x24x4.3mf']:
        shutil.copy(ROOT/path,folder/path)
    (folder/'THIRD-PARTY.txt').write_text(notices(target),encoding='utf-8')
    delete=[]
    with zipfile.ZipFile(OUT/f'OrcaRust-{VERSION}-win-x64.zip','w') as archive:
        for p in sorted(folder.rglob('*')):
            if p.is_file():
                name=p.relative_to(folder).as_posix()
                archive.writestr(zipfile.ZipInfo(name),p.read_bytes(),compress_type=zipfile.ZIP_DEFLATED)
                delete.append('Delete "$INSTDIR\\'+name.replace('/','\\')+'"')
    (OUT/'remove.nsh').write_text('\n'.join(delete)+'\n')
    shutil.copy(ROOT/'packaging/windows.nsi',OUT)
    subprocess.run(['makensis','windows.nsi'],cwd=OUT,check=True)
    (OUT/'SHA256SUMS.txt').write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest()+'  '+p.name+'\n'
        for p in sorted(OUT.iterdir()) if p.suffix in ('.exe','.zip')))
    with zipfile.ZipFile(next(OUT.glob('*.zip'))) as archive:
        if archive.testzip() is not None or archive.read(exe.name)!=exe.read_bytes():
            raise ValueError('Portable verification failed')


if __name__=='__main__':
    main(sys.argv[1] if len(sys.argv)>1 else 'x86_64-pc-windows-msvc')
