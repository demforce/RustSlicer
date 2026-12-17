<p align="center">
  <img src="docs/assets/orca-rust.svg" width="100%" alt="Orca / Rust · Laboratorio di slicing FDM">
</p>

# RustSlicer

<p align="center">
  <a href="https://github.com/demforce/RustSlicer/releases/download/v0.6.0/OrcaRust-windows-x64.zip"><img alt="Scarica per Windows x64 · ZIP" src="docs/assets/windows.svg"></a>
  <a href="https://github.com/demforce/RustSlicer/releases/download/v0.6.0/OrcaRust-linux-x64.tar.gz"><img alt="Scarica per Linux x64 · tar.gz" src="docs/assets/linux.svg"></a>
  <a href="LICENSE"><img alt="Licenza AGPL 3.0" src="docs/assets/license.svg"></a>
</p>

**Orca / Rust 0.6.0** porta il processo avanzato nei pacchetti per Windows e Linux. Apri uno STL, regola pareti e riempimento, poi segui la testina della Bambu Lab A1 lungo i percorsi non planari. Puoi riaprire i file A1 esportati dall’app e verificare la traiettoria nella simulazione.

> [!WARNING]
> **Simulazione e ricerca.** I percorsi e gli ingombri della testina non sono stati convalidati su una stampante reale. Non inviare direttamente i file generati alla macchina.

| Obiettivo | Da dove partire |
| --- | --- |
| Provare la demo A1 senza compilare | [Scarica la v0.6.0](#installazione) per Windows o Linux. I launcher usano questa versione. |
| Simulare il processo avanzato, controllare le collisioni e rileggere un 3MF A1 | Apri il [campione inclinato](#processo-avanzato) nell’app 0.6.0. |
| Scegliere pareti e riempimento, ispezionare i percorsi in 3D e stimare il costo | [Compila lo slicer planare separato](#slicer-planare-offline) dalla cartella `offline/` dei sorgenti. |

![Simulazione CAD della testina A1 e cronologia del percorso](docs/assets/a1-process.png)

## Processo avanzato

Estrai il [pacchetto per il tuo sistema](#installazione), avvia l’app e apri il file `samples/ridge.stl` nella cartella estratta.

1. Seleziona **Processo avanzato · Rete** → **+ A1 non planare · CAD**.
2. Regola pareti, giunzione e riempimento. Premi **Simula A1 · CAD**.
3. Controlla la cronologia in **Simulazione**. Gli avvisi di collisione bloccano l’esportazione sperimentale A1 in G-code e 3MF.

Per provare i fori circolari apri `samples/polyhole.stl`, attiva **Polyholes** in **Qualità** e premi **Genera percorsi**. In **Calibrazione** puoi generare una torre anche senza STL. I piatti planari e a nastro esportano percorsi di analisi in `.gcode.txt`, senza sequenze di avvio e arresto.

- [Guida desktop](app/README.md) e [prova A1 con confronto Bambu Studio](docs/a1-process.md)
- [Profili, supporti, calibrazioni e limiti del processo](docs/process.md)
- [Connessioni a Moonraker, OctoPrint e PrusaLink](docs/process.md#rete), provate su server simulati

### Compilazione dai sorgenti

Per ricompilare la versione pubblicata installa [Rustup](https://rustup.rs/). La prima compilazione scarica Rust 1.99.1 e le [dipendenze desktop](docs/development.md#compilazione-locale), incluso SolidCraft.

```sh
git clone --branch v0.6.0 https://github.com/demforce/RustSlicer.git
cd RustSlicer
cargo run --locked --manifest-path app/Cargo.toml -- samples/ridge.stl
```

## Slicer planare offline

Nel progetto completo, il workspace `offline/` comprende una CLI e un desktop dedicati alla sola simulazione planare. I profili locali per A1 e Generic FDM conservano le impostazioni di slicing, la densità del materiale e le accelerazioni. Il prezzo in €/kg vale solo per la sessione corrente.

Dalla radice del repository esegui questi comandi. Rustup seleziona Rust 1.91.1 nella cartella `offline/`.

```sh
cd offline
cargo run --locked --example polygon_fixtures -- fixtures
cargo run --locked -p orca-rust-desktop -- fixtures/step.stl
```

Premi **Affetta modello** e abbassa il cursore allo strato 18. Puoi ruotare la vista, isolare lo strato e confrontare le sue stime con il totale. Per ottenere lo stesso calcolo dalla CLI, esegui da `offline/` il comando seguente.

```sh
cargo run --locked --quiet --example inspect -- --center --stats-json --price-per-kg 24.90 fixtures/step.stl
```

[Guida e profili](offline/README.md) · [Anteprima 3D](offline/docs/assets/preview.png) · [Verifiche e limiti delle stime](offline/docs/verification.md#navigazione-3d-e-stime-di-stampa)

## Installazione

La [release portatile v0.6.0](https://github.com/demforce/RustSlicer/releases/tag/v0.6.0) include il processo avanzato, la testina CAD A1 e sette STL di esempio. Puoi avviarla senza Rust o programmi CAD. Lo slicer planare in `offline/` è disponibile separatamente nei sorgenti.

Scegli un solo download. Verifica il file con le [impronte SHA-256](SHA256SUMS) e poi estrai l’intero archivio in una cartella scrivibile.

| Download della v0.6.0 | Avvio |
|---|---|
| [Windows 10 e 11 x64 · ZIP](https://github.com/demforce/RustSlicer/releases/download/v0.6.0/OrcaRust-windows-x64.zip) | Apri la cartella `OrcaRust` e fai doppio clic su **OrcaRust.exe**. |
| [Linux x86-64 · TAR.GZ](https://github.com/demforce/RustSlicer/releases/download/v0.6.0/OrcaRust-linux-x64.tar.gz) | Dalla cartella estratta esegui **`./OrcaRust`**. Servono un desktop e glibc 2.35 o successiva. |
| [Progetto completo · ZIP](https://github.com/demforce/RustSlicer/releases/download/v0.6.0/OrcaRust-completo.zip) | Include sorgenti, entrambi i pacchetti e la guida offline **INIZIA-QUI.html**. Usa i [launcher](#avvio-dal-repository). |

<details>
<summary>Verifica dei download e comandi di estrazione</summary>

### Windows

L'eseguibile è privo di firma digitale. Confronta il risultato di `Get-FileHash .\OrcaRust-windows-x64.zip` in PowerShell con [SHA256SUMS](https://github.com/demforce/RustSlicer/releases/download/v0.6.0/SHA256SUMS). Fai clic destro sullo ZIP e scegli **Estrai tutto**.

### Linux

Confronta il risultato di `sha256sum OrcaRust-linux-x64.tar.gz` con [SHA256SUMS](https://github.com/demforce/RustSlicer/releases/download/v0.6.0/SHA256SUMS). Nella cartella del download esegui

```sh
tar -xzf OrcaRust-linux-x64.tar.gz
./OrcaRust/OrcaRust
```

Se il gestore archivi ha rimosso il permesso di esecuzione, ripristinalo con `chmod +x OrcaRust/OrcaRust`.

</details>

### Avvio dal repository

Se hai scelto **Code → Download ZIP**, estrai prima tutto il progetto. Anche con `git clone` puoi avviare l'app dalla cartella principale senza installare Rust o Cargo.

| Sistema | Comando |
|---|---|
| Windows x64 | Doppio clic su **Avvia-Windows.cmd** |
| Linux x86-64 | **`sh Avvia-Linux.sh`** |

Gli script cercano il pacchetto accanto al launcher. Gli archivi automatici dei sorgenti di GitHub non contengono i binari, quindi al primo avvio il launcher scarica il pacchetto della piattaforma dalla release `v0.6.0`. Verifica il codice SHA-256 prima di estrarlo in `.portable/`. Le aperture successive funzionano offline. Windows usa PowerShell, Linux usa `curl` o `wget`, `tar` e `sha256sum`.

## Prima prova

1. A piatto vuoto, scegli **Prova demo CAD A1** nel pannello a sinistra. Si apre `ridge.stl` in pausa, con la testina già visibile. Il pulsante **Demo A1** nella barra superiore usa il profilo parametrico.
2. Premi **Inizio** e **Riproduci**. Il primo strato è piano. Nei successivi il rilievo cresce gradualmente fino alla superficie del pezzo.
3. Premi **Spazio** per la pausa e **←** o **→** per muoverti di un fotogramma. Trascina il cursore per saltare a un istante preciso.
4. Scegli **Dettaglio punta** per osservare la deposizione. Con **Vista intera** torni all'assieme completo. Scorri il pannello se i comandi sono fuori vista.
5. Apri **Confronta profili A1** per confrontare i due calcoli sullo stesso pezzo senza cambiare la simulazione attiva.

[Guida alla testina e al profilo STEP opzionale](docs/a1-locale.md) · [Schermata della demo](docs/assets/a1-integrata.png) · [Confronto dei profili](docs/assets/a1-confronto.png)

## Risoluzione dei problemi

<details>
<summary>Non trovo l'eseguibile o il primo download non parte</summary>

Controlla se hai scaricato il pacchetto della piattaforma o soltanto i sorgenti. Se hai già il pacchetto, estrailo e avvia direttamente l'eseguibile. Se il controllo SHA-256 fallisce, verifica che archivio e sorgenti appartengano alla stessa versione. Non usare un archivio con hash diverso.

</details>

<details>
<summary>La finestra non si apre o rimane vuota</summary>

Usa una sessione desktop con driver grafici aggiornati. Su Linux servono X11 o Wayland e un backend grafico compatibile, ad esempio Vulkan o OpenGL. Avvia il programma da terminale per leggere la diagnostica. I pacchetti x64 non sono destinati a sistemi ARM o Linux con musl.

</details>

<details>
<summary>Non riesco a salvare la simulazione</summary>

Dopo una modifica premi di nuovo **Affetta**. Controlla gli avvisi nella scheda **Simulazione**. Premi **G-code** e inserisci un percorso scrivibile e un nuovo nome con estensione `.simulation.gcode`. Il programma protegge i file esistenti dalla sovrascrittura.

</details>

## Documentazione

| Guida | Contenuto |
|---|---|
| [App desktop](app/README.md) | Impostazioni, comandi della timeline, esportazione |
| [Firmware e traiettorie XYZ](docs/a1-xyz.md) | Rampa diagonale, 3.136 scenari condizionali e [misure sulla A1](docs/a1-misure.md) |
| [A1 non planare 0.6.0](docs/a1-process.md) | Percorsi avanzati, simulazione CAD e confronto su 72 slicing Studio |
| [Confronto G-code A1](docs/a1-confronto.md) | Nove modelli, 27 riferimenti Studio e 18 esportazioni Rust |
| [Collaudo progressivo A1](docs/a1-collaudo.md) | Criteri di arresto, riferimento ufficiale e prove ancora bloccate |
| [Export A1 0.4.1](docs/a1-export.md) | Profili, calcolo dei volumi, 3MF e controlli sul G-code |
| [Testina A1](docs/a1-locale.md) | Ricostruzione integrata, limiti e profilo STEP opzionale |
| [Geometria non planare](docs/non-planar.md) | Profili Bambu Lab, stime della testina, limiti angolari e collisioni |
| [Confronto A1 con Bambu Studio](docs/a1.md) | Procedura sperimentale separata, misure e verifiche ancora aperte |
| [Verifica dei risultati](docs/verification.md) | Prove di distribuzione e confronto con OrcaSlicer |
| [Slicer planare offline](offline/README.md) | Navigazione 3D, profili JSON, stime e CLI |
| [Sviluppo e pacchetti](docs/development.md) | Compilazione, test e preparazione delle release |

[Come contribuire](CONTRIBUTING.md) · [Segnala un problema](https://github.com/demforce/RustSlicer/issues)

Progetto indipendente, senza affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Interfaccia basata su SolidCraft UI Kit, egui e wgpu. [Componenti e licenze](app/assets/README.md). Codice distribuito con [GNU AGPL-3.0-only](LICENSE). Le dipendenze conservano le proprie licenze.
