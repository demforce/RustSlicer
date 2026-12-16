<p align="center">
  <img src="docs/assets/orca-rust.svg" width="100%" alt="Orca / Rust · Laboratorio di slicing FDM">
</p>

<p align="center">
  <a href="https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/OrcaRust-windows-x64.zip"><img alt="Scarica per Windows x64 · ZIP" src="docs/assets/windows.svg"></a>
  <a href="https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/OrcaRust-linux-x64.tar.gz"><img alt="Scarica per Linux x64 · tar.gz" src="docs/assets/linux.svg"></a>
  <a href="LICENSE"><img alt="Licenza AGPL 3.0" src="docs/assets/license.svg"></a>
</p>

<p align="center">
  <a href="https://github.com/demforce/OrcaSlicer-in-Rust/releases/tag/v0.3.0"><strong>Novità della v0.3.0</strong></a> ·
  <a href="#prima-prova">Demo CAD A1</a> ·
  <a href="#avvio-dal-repository">Avvio dal repository</a> ·
  <a href="app/README.md">Guida desktop</a> ·
  <a href="docs/development.md">Sviluppo</a>
</p>

# OrcaSlicer in Rust

Simula una stampa FDM strato per strato. Apri uno STL, scegli lo slicing planare o non planare e segui la testina mentre il materiale si deposita. Se un movimento rischia di urtare il pezzo, la simulazione si ferma sul tratto interessato.

**La v0.3.0 include la testina 3D della Bambu Lab A1 ricostruita in Rust.** I pacchetti portatili funzionano offline, senza compilazione, programmi CAD o file STEP esterni.

> [!WARNING]
> **Nessun collaudo sulla macchina reale.** La geometria è una stima. Non inviare direttamente i file alla stampante.

## Processo avanzato e A1 non planare · 0.6.0

**I pulsanti di download e i launcher puntano ancora alla release 0.3.0.** Per provare le nuove funzioni usa il pacchetto 0.6.0 estratto direttamente o [compila i sorgenti](docs/development.md). Avvia **OrcaRust.exe** su Windows o **./OrcaRust** su Linux.

Per il primo test apri `samples/ridge.stl` → **Processo avanzato · Rete** → **+ A1 non planare · CAD** → **Simula A1 · CAD**. Regola pareti, giunzione e riempimento, poi verifica il percorso nella timeline. Se ci sono avvisi di collisione l'esportazione A1 viene bloccata.

[Prova guidata e confronto con Bambu Studio](docs/a1-process.md) · 48 archivi verificati offline. Sui dieci casi con riempimento pieno del nuovo motore lo scarto di volume resta entro il 2,61%. Con tre pareti e griglia al 30% rimangono differenze fino al 9,60% e più retrazioni.

![Simulazione A1 da un 3MF prodotto con il processo avanzato](docs/assets/a1-process.png)

### Altri profili e calibrazioni

Trascina `samples/polyhole.stl` nella finestra. Apri **Processo avanzato · Rete** → **Qualità**, attiva Polyholes, seleziona Triangoli e premi **Genera percorsi**. In **Calibrazione** puoi generare una torre anche senza STL.

![Anteprima del processo con triangoli, polyholes e scarf](docs/assets/process.png)

- [Guida e limiti del processo](docs/process.md) · 27 profili, sei calibrazioni, pareti, supporti, brim, nastro e carrelli indipendenti.
- [Collegamento ai server di stampa](docs/process.md#rete) · Moonraker, OctoPrint e PrusaLink. Solo operazioni esplicite. Prove eseguite su server simulati.
- [Come contribuire](CONTRIBUTING.md) · test di regressione e segnalazione di problemi.

I piatti planari e a nastro producono un corpo di analisi in `.gcode.txt`, senza sequenze di avvio e arresto. Il piatto A1 non planare passa dalla simulazione CAD e consente di esportare G-code e 3MF sperimentali.

## A1 sperimentale · 0.4.1 e successive

La 0.4.1 riduce le retrazioni, corregge il dosaggio dei perimetri iniziali e integra le sequenze condizionali di Studio. Il [confronto aggiornato](docs/a1-confronto.md) riporta i risultati sui nove modelli. La versione in sviluppo include la [libreria parametrica, l’esportazione G-code e 3MF e la rilettura A1](docs/a1-export.md).

**Libreria non planare · A1** → **Onda** → **Genera e simula** → **Esporta A1 · G-code / 3MF** → **Salva e verifica**. Seleziona la riapertura per esaminare il file salvato nella timeline.

![Esportazione sperimentale A1 e confronto dei volumi XY e XYZ](docs/assets/a1-export.png)

## Testina integrata

![Demo CAD A1 con testina 3D, strati adattivi e posizione XYZ della punta nella cronologia di stampa](docs/assets/a1-integrata.png)

## Installazione

Scegli un solo download. Estrai l'intero archivio in una cartella scrivibile.

| Download della v0.3.0 | Avvio |
|---|---|
| [Windows 10 e 11 x64 · ZIP](https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/OrcaRust-windows-x64.zip) | Apri la cartella `OrcaRust` e fai doppio clic su **OrcaRust.exe**. |
| [Linux x86-64 · TAR.GZ](https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/OrcaRust-linux-x64.tar.gz) | Dalla cartella estratta esegui **`./OrcaRust`**. Servono un desktop e glibc 2.35 o successiva. |
| [Progetto completo · ZIP](https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/OrcaRust-completo.zip) | Include sorgenti, entrambi i pacchetti e la guida offline **INIZIA-QUI.html**. Usa i [launcher](#avvio-dal-repository). |

<details>
<summary>Verifica dei download e comandi di estrazione</summary>

### Windows

L'eseguibile è privo di firma digitale. Confronta il risultato di `Get-FileHash .\OrcaRust-windows-x64.zip` in PowerShell con [SHA256SUMS](https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/SHA256SUMS). Fai clic destro sullo ZIP e scegli **Estrai tutto**.

### Linux

Confronta il risultato di `sha256sum OrcaRust-linux-x64.tar.gz` con [SHA256SUMS](https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/SHA256SUMS). Nella cartella del download esegui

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

Gli script cercano il pacchetto accanto al launcher. Gli archivi automatici dei sorgenti di GitHub non contengono i binari, quindi al primo avvio il launcher scarica il pacchetto della piattaforma dalla release `v0.3.0`. Verifica il codice SHA-256 prima di estrarlo in `.portable/`. Le aperture successive funzionano offline. Windows usa PowerShell, Linux usa `curl` o `wget`, `tar` e `sha256sum`.

## Prima prova

1. A piatto vuoto, scegli **Prova demo CAD A1** nel pannello a sinistra. Si apre `ridge.stl` in pausa, con la testina già visibile. Il pulsante **Demo A1** nella barra superiore usa il profilo parametrico.
2. Premi **Inizio** e **Riproduci**. Il primo strato è piano. Nei successivi il rilievo cresce gradualmente fino alla superficie del pezzo.
3. Premi **Spazio** per la pausa e **←** o **→** per muoverti di un fotogramma. Trascina il cursore per saltare a un istante preciso.
4. Scegli **Dettaglio punta** per osservare la deposizione. Con **Vista intera** torni all'assieme completo. Scorri il pannello se i comandi sono fuori vista.
5. Apri **Confronta profili A1** per confrontare i due calcoli sullo stesso pezzo senza cambiare la simulazione attiva.

### Cosa cambia con il CAD integrato

La stessa geometria 3D serve a disegnare la testina e a verificare lo spazio disponibile lungo i movimenti. Il limite di pendenza dipende dalla direzione di salita e dall'estensione della superficie. Il programma adatta il numero degli strati rispettando i vincoli di spessore e di variazione angolare.

| Demo `ridge.stl` a 0,20 mm | Parametrico | CAD integrato |
|---|---:|---:|
| Strati | 10 | 8 |
| Pendenza massima | 10,02° | 10,02° |
| Durata simulata | 120,7 s | 97,0 s |
| Avvisi | 0 | 0 |

I risultati si riferiscono a questa demo. Entrambi i profili conservano la superficie finale. La **Correzione locale automatica** è un'opzione separata che può abbassare il rilievo entro la tolleranza impostata.

[Apri la schermata di confronto](docs/assets/a1-confronto.png) · [Geometria, limiti e profilo STEP opzionale](docs/a1-locale.md)

## Spazio di lavoro

La barra dei comandi e la bussola 3D usano lo stesso [UI Kit di SolidCraft](https://github.com/tangency-labs/solidcraft/tree/cd79b2e649af882975faf2d7fdead78b65ba008d/crates/ui-kit).

| Scheda | Operazioni |
|---|---|
| **Prepara** | Apri uno STL e imposta posizione, profilo e parametri nel pannello **Progetto**. |
| **Anteprima** | Esamina uno strato, la quota Z e la pendenza. Con **Testina** controlla gli ingombri stimati. |
| **Simulazione** | Riproduci la deposizione, verifica eventuali collisioni e salva il G-code di simulazione. |

Trascina per ruotare il pezzo, usa il tasto destro per spostare la vista e la rotellina per lo zoom. Fai clic su un asse della bussola per orientare la vista o sulla casa per tornare alla posizione iniziale.

## Configura un tuo modello

Trascina uno STL sulla finestra. Per la prima prova lascia **altezza strato 0,20 mm** e **larghezza linea 0,40 mm**. X e Y sono spostamenti aggiunti alle coordinate originali. Se il pezzo esce dal piatto, regola questi valori. Per usare la testina 3D scegli **Non planare → A1 → CAD integrato → Simula**. Attiva **Testina** per vedere il modello in movimento.

| Esempio incluso in [samples](samples) | Configurazione | Cosa osservare |
|---|---|---|
| `cube.stl` | Planare | Dieci strati regolari |
| `hole.stl` | Planare | Il riempimento evita il foro centrale |
| `ridge.stl` | Non planare · A1 | Crescita progressiva della pendenza e spessore locale |
| `corner.stl` | Non planare · A1 · correzione locale 0,10 mm | Riduzione del rilievo nell'angolo ripido |
| `thin-wall.stl` | Planare · linea 0,40 mm | Rifiuto previsto della parete troppo sottile |

**Processo classico.** Un solo STL ASCII o binario chiuso, con sezioni rettangolari ed eventuali fori rettangolari separati. Il generatore usa un perimetro e riempimento pieno. Per il non planare servono base piana, pareti verticali e una sola quota superiore per ogni punto di materiale. La simulazione riproduce i percorsi generati dall'app. Il lettore riconosce i file sperimentali A1 prodotti da Orca Rust. Il [piatto avanzato](docs/a1-process.md) supporta anche contorni poligonali e fori circolari.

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
| [Sviluppo e pacchetti](docs/development.md) | Compilazione, test e preparazione delle release |

Progetto indipendente, senza affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Interfaccia basata su SolidCraft UI Kit, egui e wgpu. [Componenti e licenze](app/assets/README.md). Codice distribuito con [GNU AGPL-3.0-only](LICENSE). Le dipendenze conservano le proprie licenze.
