# OrcaSlicer in Rust

Beta offline 0.2.0-beta.1 per STL e 3MF geometrici, con un solo estrusore. Il motore è scritto in Rust e usa i_overlay per i poligoni, boostvoronoi per gli assi mediani e Rayon per il calcolo parallelo. Il desktop usa egui e wgpu. È un progetto indipendente, senza affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Non incorpora codice, risorse o profili di questi prodotti.

**Il desktop si apre in simulazione Bambu Lab A1.** Nessun profilo è stato collaudato su hardware. Per la A1 usa lo [STL del provino](calibration/A1-40x24x4.stl) con il profilo della macchina in OrcaSlicer o Bambu Studio. Segui la [procedura di misura](calibration/README.md). Non inviare i file di simulazione o il G-code generico Marlin alla A1.

## Windows x64

Estrai tutto lo ZIP portabile oppure esegui il setup per utente. Avvia `orca-rust-desktop.exe` o usa il collegamento OrcaRust nel menu Start. Servono un driver grafico compatibile con wgpu e Windows x64 moderno. La build GNU è cross-compilata, priva di firma e ancora da provare su Windows. Non sono richiesti rete, accesso alla stampante o privilegi amministrativi. Conserva sessioni e progetti fuori dalla cartella del programma. Per rimuovere l’installazione usa **App installate**. I profili in `%APPDATA%\OrcaRust` vengono conservati.

## Preparare la scena

Apri un modello o usa **Calibrazione guidata → Carica provino**. Per aggiungere un altro file scrivi il percorso e premi **Aggiungi**. In **Oggetti** seleziona le parti con le caselle o clicca sui numeri in 3D, con Maiusc per estendere la selezione. Puoi rinominare, duplicare, eliminare, appoggiare e disporre. Ctrl+Z e Ctrl+Y agiscono sulla scena fino a 12 modifiche. I profili non fanno parte di questa cronologia.

![Due istanze del provino](docs/multi.png)

La disposizione per righe usa rettangoli XY e margini conservativi. Se gli ingombri 3D si sovrappongono l’operazione viene rifiutata. L’importazione 3MF accetta il sottoinsieme Core con mesh triangolari chiuse, componenti interni ordinati, unità e trasformazioni. Esce un oggetto per istanza, con trasformazioni applicate. Geometria ricentrata all’apertura. Limiti di 64 MiB compressi e decompressi, 256 parti ZIP, 1024 istanze, profondità 32, 1,2 milioni di nodi XML per documento, 500.000 facce finali e un milione di facce nelle risorse espanse. Materiali, colori, progetto proprietario, più piatti e comandi incorporati non sono conservati. Salvare su un nuovo file.

## Processo e anteprima

La scelta iniziale è A1 standard, PLA e ugello da 0,4 mm. Scegli l’ugello prima di modificare il processo. La A1 mini non è selezionabile. Per PLA e PETG sono disponibili 0,2 / 0,4 / 0,6 / 0,8 mm, per TPU 0,4 / 0,6 / 0,8 mm. Valori da Orca 2.5.4 per geometria e materiale, velocità e accelerazioni locali. Usa **Profili locali** per salvare copie JSON v1 e ripristinare la base. I preset non vengono caricati automaticamente all’avvio.

In **Avanzata** i rapporti di larghezza sono multipli della linea nominale. L’angolo dei supporti si misura dalla verticale, la densità è una frazione e il distacco Z viene arrotondato verso l’alto a strati interi. I rami possono non raggiungere il piatto. Controlla gli avvisi in anteprima. I filtri per oggetto usano gli ingombri XY e possono escludere supporti esterni. Le esportazioni usano il lavoro intero al momento del clic. Attendi il messaggio di salvataggio prima di chiudere. Non inviare simulazioni ad alcuna stampante.

## Prova locale

Con Rust 1.91.1, Python 3.10+ e un desktop con un backend grafico wgpu, dalla radice del progetto esegui

```sh
python3 scripts/fixtures.py fixtures
cargo run --manifest-path app/Cargo.toml --locked -- fixtures/gear.stl
```

Su Windows puoi usare `py -3` al posto di `python3`. Per modelli complessi aggiungi `--release` a `cargo run`.

![Preparazione del provino nella vista 3D](docs/prepare.png)

1. Trascina un file STL oppure digita il percorso e premi **Apri**. Il modello si centra automaticamente sul piatto. Gli offset globali X e Y si sommano agli spostamenti per oggetto. Imposta rotazioni XYZ e scala relative, poi premi **Applica alla selezione**. La base viene portata a Z zero.
2. Trascina nella vista 3D per orbitare, usa il tasto destro per traslare la vista e la rotella per lo zoom. **Piatto** e **Modello** cambiano inquadratura. **Centra sul piatto** cambia la posizione di stampa.
3. Scegli processo e materiale. Standard usa strati da 0,20 mm e due pareti. Il riempimento è Grid al 15% per A1 e rettilineo al 20% per Marlin. **Larghezza adattiva** abilita la variazione del numero e della larghezza dei cordoni. Fine usa 0,12 mm e tre pareti. Classico usa una parete fissa e riempimento pieno. Puoi regolare il numero di strati pieni superiori e inferiori, il tipo di riempimento, la densità, le velocità e il flusso.
4. Premi **Affetta modello**. Puoi annullare il calcolo dalla barra di avanzamento. In anteprima scegli strato e colore per tipo, larghezza, velocità o flusso volumetrico. Se manca un'isola, **Vai alla prossima omissione** seleziona lo strato interessato. Passa sul cerchio rosso per leggere posizione e dimensioni. **Riproduci** simula i movimenti XY a velocità programmata dal livello selezionato. L'animazione non include tempi di riscaldamento, accelerazione, retrazione o salita Z.
5. Con **Salva simulazione** esporti i movimenti dell'anteprima. Il programma crea un nuovo file senza sovrascrivere quelli esistenti. Se modifichi modello o parametri, affetta di nuovo prima di esportare.

![Anteprima del primo strato del provino A1, tema chiaro](docs/preview.png)

## Bambu Lab A1

Il profilo iniziale riproduce alcuni parametri geometrici di A1 Standard con ugello da 0,4 mm. Usa un volume di 256 × 256 × 256 mm, filo da 1,75 mm, larghezza di linea di 0,42 mm, primo strato da 0,50 mm di larghezza con compensazione di 0,075 mm, cinque strati superiori, tre inferiori e pareti fisse inizialmente. Materiale e velocità restano stime generiche.

Per trasferire la geometria apri **Esporta STL trasformato**, scegli un percorso libero e premi **Crea STL**. Controlla il posizionamento nello slicer di destinazione, che può ricentrare il file. Lo STL contiene la mesh trasformata, senza parametri di stampa. Non sono incluse sequenze di avvio o fine per firmware Bambu. L'interfaccia e il motore bloccano l'export Marlin quando è selezionata la A1.

## Profilo di stampa sperimentale

**Marlin sperimentale** abilita un export separato per una cartesiana Marlin 2 con origine nell'angolo del piatto, volume 220 × 220 × 250 mm, ugello da 0,4 mm e filamento da 1,75 mm. È un profilo generico scelto per lo sviluppo. Non viene rilevato alcun hardware. Non è previsto l'invio diretto del file.

- PLA parte da 205/60 °C, PETG da 235/75 °C. Adegua il materiale alle specifiche del produttore. Il programma limita la velocità in base al flusso massimo e applica una velocità ridotta al primo strato. Dal secondo strato la ventola usa il valore impostato e passa al 100% su ponti e sbalzi.
- L'export usa millimetri, coordinate assolute, estrusione relativa, attesa delle temperature, homing, accelerazione, retrazione, ripristino e spegnimento finale. Verifica firmware, origine e ingombri reali, limiti termici e meccanici, livellamento, offset, raffreddamento, adescamento e sequenze di avvio e fine prima di qualunque prova fisica. Non è inclusa una procedura specifica di livellamento o spurgo.
- I controlli software rifiutano profili incompatibili, percorsi fuori piatto, spessori fuori intervallo e regioni sottili omesse. Non verificano collisioni con la macchina, adesione o stabilità degli sbalzi. Verifica l'intero file con un visualizzatore indipendente.
- Le stime usano una sezione rettangolare del cordone, la densità del materiale e un profilo di velocità trapezoidale con arresto ad ogni segmento. Includono le retrazioni e possono sovrastimare i tempi dei tratti curvi. Escludono riscaldamento, homing e tempi del firmware.

## Motore e limiti

- STL binario o ASCII con orientamento coerente e bordi chiusi, fino a 64 MiB e 500.000 triangoli. Sono scartati i triangoli con vertici coincidenti prima della verifica topologica. Una mesh non manifold, un contorno ambiguo o uno strato vuoto possono interrompere il lavoro. Limiti di 5.000 strati, 30 milioni di intersezioni candidate e 2 milioni di movimenti.
- Sezioni concave, isole e fori multipli. Perimetri da offset e riempimento ritagliato sul materiale. Rettilineo alternato, Grid ortogonale e Gyroid campionato in funzione di Z. La densità è un obiettivo approssimativo, soprattutto nelle regioni piccole.
- La larghezza adattiva distribuisce più cordoni su anelli e pareti rastremate, cambia il numero di linee al variare dello spessore e usa un asse mediano di Voronoi su curve e ramificazioni strette. La transizione fra conteggi, i raccordi e le tasche irregolari possono divergere da Arachne. Dettagli troppo piccoli possono scomparire anche su isole conservate. Le isole interamente omesse sono segnalate. Se non resta un percorso sullo strato il calcolo fallisce.
- Le superfici derivano dalle sezioni vicine. Per i ponti si confrontano direzioni X e Y con appoggio alle estremità. Gli sbalzi sono stimati dalla proiezione dello strato precedente. I supporti sperimentali sono facoltativi e utilizzabili solo in simulazione.
- Il desktop carica e verifica lo STL in background. L'annullamento del calcolo è controllato tra le fasi e gli strati. Le sezioni e i percorsi sono memorizzati per l'ultimo lavoro. Cambiando solo velocità o materiale si riusano entrambi, cambiando riempimento o larghezza si riusano le sezioni. Cambiando mesh, posizione, volume, raggio di chiusura o altezza strato si ricalcolano le sezioni. I risultati obsoleti vengono scartati.
- Nessun multimateriale o collegamento Bambu Connect in questa versione.

## CLI e regressioni

```sh
cargo test --locked
cargo test --locked --manifest-path app/Cargo.toml
python3 -m unittest discover -s scripts
cargo run --release --locked --quiet --example inspect -- calibration/A1-40x24x4.stl a1 > prova.simulation.gcode
cargo run --release --locked --quiet --example inspect -- fixtures/gear.stl gyroid > gear.simulation.gcode
python3 scripts/benchmark.py
python3 scripts/benchmark.py --orca /percorso/OrcaSlicer
```

La CLI centra lo STL o il 3MF, scrive solo simulazioni su stdout e le stime su stderr. Senza opzioni usa il processo standard Marlin con pareti adattive. Accetta `classic`, `grid`, `gyroid`, `a1` `a1-adaptive`, `tree` e `support`. L'API storica `Job::prepare` conserva la modalità classica. Usa `Job::with_profile` o `Engine::prepare` per i profili configurabili.

Consulta [Verifiche e confronto con OrcaSlicer](docs/verification.md) per casi di prova, misure e differenze osservate.

## Licenza

Il codice del progetto è distribuito con [GNU Affero General Public License, versione 3](LICENSE) (SPDX `AGPL-3.0-only`). Le dipendenze conservano le proprie licenze.
