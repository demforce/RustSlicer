<p align="center">
  <img src="docs/assets/orca-rust.svg" width="100%" alt="Orca / Rust · Laboratorio di slicing FDM">
</p>

<p align="center">
  <a href="#windows"><img alt="Windows x64 · ZIP" src="docs/assets/windows.svg"></a>
  <a href="#linux"><img alt="Linux x64 · tar.gz" src="docs/assets/linux.svg"></a>
  <a href="LICENSE"><img alt="Licenza AGPL 3.0" src="docs/assets/license.svg"></a>
</p>

<p align="center">
  <a href="https://github.com/demforce/OrcaSlicer-in-Rust/releases"><strong>Pacchetti su GitHub</strong></a> ·
  <a href="#prima-prova">Demo A1</a> ·
  <a href="app/README.md">Guida desktop</a> ·
  <a href="docs/development.md">Sviluppo</a>
</p>

# OrcaSlicer in Rust

Apri uno STL, esamina gli strati e segui la punta dell'ugello mentre deposita il materiale. Puoi passare dallo slicing planare a quello non planare e vedere dove la testina potrebbe interferire con il pezzo.

**L'app desktop è portatile.** I pacchetti per Windows e Linux includono una demo A1 e cinque STL. Puoi usarli offline senza installare Rust, Cargo, Python o Bambu Studio.

> [!WARNING]
> **Prototipo per simulazione.** Gli ingombri della testina sono stimati. Non inviare il G-code alla stampante. L'app non si collega alla macchina.

![Simulazione A1 aperta al nono strato, con il nuovo strato azzurro, la bussola XYZ e la cronologia di stampa](docs/assets/simulazione-a1.png)

## Spazio di lavoro

La barra dei comandi e la bussola 3D usano lo stesso [UI Kit di SolidCraft](https://github.com/tangency-labs/solidcraft/tree/cd79b2e649af882975faf2d7fdead78b65ba008d/crates/ui-kit). I comandi sono organizzati per fase di stampa.

| Scheda | Operazioni |
|---|---|
| **Prepara** | Apri uno STL e imposta posizione, profilo e parametri nel pannello **Progetto**. |
| **Anteprima** | Esamina uno strato, la quota Z e la pendenza. Con **Testina** controlla gli ingombri stimati. |
| **Simulazione** | Riproduci la deposizione, verifica eventuali collisioni e salva il G-code di simulazione. |

Trascina per ruotare il pezzo, usa il tasto destro per spostare la vista e la rotellina per lo zoom. Fai clic su un asse della bussola per orientare la vista o sulla casa per tornare alla posizione iniziale.

## Installazione

Scegli **un solo pacchetto** per il tuo sistema nella sezione [Releases](https://github.com/demforce/OrcaSlicer-in-Rust/releases) di GitHub, sotto **Assets**. Se hai già lo ZIP completo del progetto con entrambi i pacchetti, passa direttamente agli [script di avvio](#avvio-dal-repository). Gli archivi automatici *Source code* contengono solo i sorgenti.

### Windows

1. Su Windows 10 o 11 x64 scarica **`OrcaRust-windows-x64.zip`**.
2. Fai clic destro sullo ZIP e scegli **Estrai tutto**. Apri la cartella `OrcaRust`.
3. Fai doppio clic su **`OrcaRust.exe`**. Non serve un programma di installazione.

L'eseguibile è privo di firma digitale. Prima di aprirlo puoi confrontare il risultato di `Get-FileHash .\OrcaRust-windows-x64.zip` in PowerShell con [SHA256SUMS](SHA256SUMS).

### Linux

Su un desktop x86-64 con glibc 2.35 o successiva, ad esempio Ubuntu 22.04 o Debian 12, estrai **`OrcaRust-linux-x64.tar.gz`** e apri **`OrcaRust`**. Dal terminale nella cartella del download bastano due comandi.

```sh
tar -xzf OrcaRust-linux-x64.tar.gz
./OrcaRust/OrcaRust
```

Se il gestore archivi ha rimosso il permesso di esecuzione, ripristinalo con `chmod +x OrcaRust/OrcaRust`. Per controllare l'archivio confronta `sha256sum OrcaRust-linux-x64.tar.gz` con [SHA256SUMS](SHA256SUMS).

### Avvio dal repository

Hai usato **Code → Download ZIP** o `git clone`? Estrai prima tutto il progetto in una cartella scrivibile.

| Sistema | Avvio dalla cartella principale |
|---|---|
| Windows x64 | Doppio clic su **`Avvia-Windows.cmd`** |
| Linux x86-64 | Esegui **`sh Avvia-Linux.sh`** |

Gli script cercano l'archivio del sistema accanto al launcher. Se manca, al primo avvio provano a scaricarlo dalla release GitHub `v0.2.0` e verificano l'hash SHA-256 prima di estrarlo. Il download richiede che la release sia pubblicata. Windows usa PowerShell, Linux usa `curl` o `wget`, `tar` e `sha256sum`. Le aperture successive usano la copia in `.portable/`. Per ripartire da zero puoi rimuovere questa cartella dopo aver chiuso il programma.

## Prima prova

1. Premi **Demo A1** sul piatto vuoto. Il programma apre il campione inclinato al nono strato, in pausa.
2. Premi **Inizio** e **Riproduci**. Il primo strato è piano. Nei successivi la quota Z segue gradualmente il colmo.
3. Premi la **barra spaziatrice** per fermarti e usa **←** e **→** per avanzare o arretrare di un fotogramma. Trascina il cursore per saltare a un altro istante.
4. Attiva **Testina** e riduci lo zoom per vedere i componenti. In caso di possibile collisione la riproduzione si ferma, il tratto viene evidenziato in rosso e l'esportazione viene bloccata.

## Configura un tuo modello

Trascina uno STL sulla finestra. Per la prima prova lascia **altezza strato 0,20 mm** e **larghezza linea 0,40 mm**. X e Y sono spostamenti aggiunti alle coordinate originali. Se il pezzo esce dal piatto, regola questi valori. Scegli la modalità e premi **Affetta**.

| Esempio incluso in [samples](samples) | Configurazione | Cosa osservare |
|---|---|---|
| `cube.stl` | Planare | Dieci strati regolari |
| `hole.stl` | Planare | Il riempimento evita il foro centrale |
| `ridge.stl` | Non planare · A1 | Crescita progressiva della pendenza e spessore locale |
| `corner.stl` | Non planare · A1 · correzione locale 0,10 mm | Riduzione del rilievo nell'angolo ripido |
| `thin-wall.stl` | Planare · linea 0,40 mm | Rifiuto previsto della parete troppo sottile |

**Geometrie supportate.** Un solo STL ASCII o binario chiuso, con sezioni rettangolari ed eventuali fori rettangolari separati. Il generatore usa un perimetro e riempimento pieno. Per il non planare servono base piana, pareti verticali e una sola quota superiore per ogni punto di materiale. La simulazione riproduce i percorsi generati dall'app. Non importa G-code esterno.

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
| [Geometria non planare](docs/non-planar.md) | Profili Bambu Lab, stime della testina, limiti angolari e collisioni |
| [Confronto A1 con Bambu Studio](docs/a1.md) | Procedura sperimentale separata, misure e verifiche ancora aperte |
| [Verifica dei risultati](docs/verification.md) | Prove di distribuzione e confronto con OrcaSlicer |
| [Sviluppo e pacchetti](docs/development.md) | Compilazione, test e preparazione delle release |

Progetto indipendente, senza affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Interfaccia basata su SolidCraft UI Kit, egui e wgpu. [Componenti e licenze](app/assets/README.md). Codice distribuito con [GNU AGPL-3.0-only](LICENSE). Le dipendenze conservano le proprie licenze.
