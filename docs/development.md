# Sviluppo e pacchetti portatili

Il programma desktop funziona anche senza toolchain. Questi comandi servono per modificare e ricompilare i sorgenti. I comandi partono dalla cartella che contiene `Cargo.toml` e `app/`.

## Compilazione locale

Il file `rust-toolchain.toml` seleziona Rust 1.99.1 con Cargo per lo sviluppo. Su Windows usa il target MSVC e i Build Tools C++ con Windows SDK. Su Linux servono un linker C, un desktop X11 o Wayland e driver compatibili con wgpu. L’interfaccia usa [SolidCraft UI Kit e il relativo tema](../app/assets/README.md), con le patch di egui 0.37 e winit della stessa revisione. I due manifest hanno lockfile separati. La prima compilazione richiede la rete e spazio per il repository Git di SolidCraft. Conserva `app/Cargo.lock` per mantenere allineate le dipendenze DirectX di wgpu e gpu-allocator su Windows.

```sh
cargo run --locked --manifest-path app/Cargo.toml -- samples/hole.stl
cargo run --locked --quiet --example inspect -- samples/ridge.stl --non-planar A1
cargo run --locked --quiet --example inspect -- samples/corner.stl --non-planar A1 --max-drop 0.1
```

Per rigenerare gli STL in una cartella temporanea usa `python3 scripts/fixtures.py fixtures`. Su Windows puoi sostituire `python3` con `py -3`. I sette modelli in `samples/` sono già pronti. Il desktop incorpora `samples/ridge.stl` e `samples/cube.stl` durante la compilazione. Mantieni la cartella `offline/` accanto a `app/`. La libreria planare è una dipendenza locale del core e incorpora i profili JSON. Il desktop di riferimento usa il proprio workspace e Rust 1.91.1.

## Motore FDM e programmi desktop

La radice contiene l’app principale e dipende da `offline/` per il pianificatore planare. Il progetto `fdm/` ha il proprio motore, i profili A1 e un secondo desktop. Compilalo con Rust 1.91.1. Gli alias in `.cargo/config.toml` partono dalla radice. I comandi della [guida FDM](../fdm/README.md) partono da `fdm/`.

```sh
cargo +1.91.1 test --locked --manifest-path fdm/Cargo.toml --test polygons --test walls
cargo +1.91.1 test --locked --manifest-path fdm/app/Cargo.toml
cargo +1.91.1 fdm calibration/A1-40x24x4.3mf --bambu-a1 --center-on-bed > provino.simulation.gcode
```

Per controllare il passaggio fra le due app, duplica il provino STL in **Oggetti**, disponi le copie e salva con **Salva 3MF per FDM**. Apri il file con `cargo +1.91.1 fdm-ui scena.3mf`. In anteprima devono essere visibili due pezzi con i fori liberi. Il test `export_for_fdm_keeps_positions_without_changing_editable_instances` confronta tutti i triangoli esportati nei due formati.

## Regressione

```sh
cargo fmt --check
cargo fmt --manifest-path app/Cargo.toml --check
cargo test --locked
cargo test --locked --manifest-path app/Cargo.toml
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --manifest-path app/Cargo.toml --all-targets -- -D warnings
python3 -m unittest discover -s scripts -v
```

`OrcaRust --self-test` importa il modello incorporato, prepara la simulazione non planare A1 e restituisce codice zero se riesce senza avvisi. Genera e rilegge G-code e 3MF in memoria senza aprire finestre o scrivere programmi macchina su disco. Prova anche la finestra reale con **Demo A1**, **Inizio** e **Riproduci**. Per gli script di confronto usa Python 3.10 o successivo.

## Creare gli archivi

Compila su ciascuna piattaforma. Per mantenere la compatibilità Linux con glibc 2.35 usa un ambiente di compilazione Ubuntu 22.04 o controlla i simboli richiesti dal binario con `objdump -T`. Un sistema più recente può produrre un eseguibile incompatibile con distribuzioni precedenti.

**Linux x86-64**

```sh
cargo build --manifest-path app/Cargo.toml --release --locked
app/target/release/orca-rust-desktop --self-test
python3 scripts/package.py x86_64-unknown-linux-gnu app/target/release/orca-rust-desktop
```

**Windows x64, PowerShell**

```powershell
cargo build --manifest-path app/Cargo.toml --release --locked
$p = Start-Process app/target/release/orca-rust-desktop.exe -ArgumentList --self-test -PassThru -Wait
if ($p.ExitCode -ne 0) { throw "Demo A1 non riuscita" }
py -3 scripts/package.py x86_64-pc-windows-msvc app/target/release/orca-rust-desktop.exe
```

Per una compilazione incrociata con MinGW usa il target `x86_64-pc-windows-gnu` in Cargo e in `package.py`, indicando il percorso dell'eseguibile sotto la directory di quel target. Il pacchetto contiene i sorgenti corrispondenti, gli esempi, la licenza e le note sulle dipendenze. Lo script usa la cache locale di Cargo e scrive l'archivio e il relativo file `.sha256` in `dist/v0.7.0/`. Con `--local-a1` crea una copia privata nella sottocartella `local-a1` con head.bin accanto al programma. Per riprodurre l'asset originale si usa scripts/prepare_head.py solo sullo STEP allineato indicato nello script. Le build standard generano il CAD direttamente in Rust.

Il comando `--self-test` verifica anche la demo CAD, segnala il profilo caricato e fallisce se il file opzionale è corrotto.

## Preparare una nuova versione

1. Scegli un tag nuovo e aggiorna la versione dell'app, il README e i riferimenti al tag in entrambi gli script di avvio.
2. Crea i pacchetti finali e riunisci le impronte di tutti gli archivi pubblicati in `SHA256SUMS` nella radice del repository. Includi anche lo ZIP completo se presente. Non riutilizzare i valori di un'altra compilazione.
3. Prova l'estrazione in una cartella con spazi. Copia gli archivi accanto agli script e verifica i due avvii. Controlla che un archivio alterato venga rifiutato a cache vuota.
4. Per distribuire su GitHub, associa al tag del codice verificato i due archivi originali e `SHA256SUMS`. I nomi attesi sono `OrcaRust-windows-x64.zip` e `OrcaRust-linux-x64.tar.gz`. Evita di ricomprimere gli archivi dopo la verifica.
5. Prova un clone pulito e verifica anche la seconda apertura senza rete. I launcher usano prima un archivio locale e poi la release del tag indicato. Non scaricano aggiornamenti automatici.
