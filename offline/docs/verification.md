# Verifiche dello slicer planare offline

Esegui i comandi da `offline/`. Per la versione attuale segui le [istruzioni di compilazione e test](../README.md#sviluppo-e-test) e la [prova 3D con stime](#navigazione-3d-e-stime-di-stampa). Le prove storiche documentano l’evoluzione del prototipo, incluse le configurazioni iniziali con due lockfile. Il workspace ora usa solo `offline/Cargo.lock`.

## Verifica iniziale
- Rust 1.91.1, Linux. Test core e desktop; test dell'interfaccia egui in un contesto headless con tessellazione della schermata iniziale e di due layer. Non equivale a un collaudo interattivo su hardware GPU. Build desktop Linux; Windows/macOS non verificati.
- Baseline: AppImage ufficiale OrcaSlicer v2.5.4 per Linux x86_64, SHA-256 verificato contro il metadato dell'asset GitHub prima dell'estrazione. Usata in modalità CLI offline solo su STL sintetici originali.
- Con condizioni allineate (altezza iniziale e ordinaria 0,20 mm; larghezza parete esterna 0,40 mm), il cubo e il rettangolo con foro producono entrambi 10 strati in Rust e in Orca. Il primo strato presenta lo stesso ingombro esterno dei percorsi (7,60 × 7,60 mm). I test Rust verificano separatamente che il foro non riceva estrusione; non si afferma che tutti i percorsi interni coincidano.
- Parete di 0,30 mm: Orca genera 10 strati, il prototipo Rust la rifiuta con una diagnostica e non emette G-code. Non interoperabile con tutti i modelli.

Comando di riferimento, per ogni fixture:
```sh
OrcaSlicer --slice 0 --export-statistics --outputdir ref \
  --layer-height=0.2 --initial-layer-print-height=0.2 \
  --outer-wall-line-width=0.4 --use-relative-e-distances=0 fixtures/cube.stl
cargo run --locked --quiet --example inspect -- fixtures/cube.stl > cube.simulation.gcode
python3 ../scripts/compare_reference.py cube.simulation.gcode ref/plate_1.gcode
```

### Baseline effettiva e controllo pareti
Il blocco di configurazione nei G-code di riferimento riporta: ugello 0,40 mm, Arachne, rilevamento pareti sottili disattivato, feature minima 25%, larghezza minima del cordone 85% anche al primo strato; larghezza della linea del primo strato automatica. Con `--wall-generator=arachne --detect-thin-wall=0` il caso da 0,30 mm genera 10 layer; con `--wall-generator=classic --detect-thin-wall=0` è rifiutato per primo strato vuoto. Il pezzo di controllo con foro genera 10 layer con entrambi i generatori. Nel G-code Rust del foro, un controllo indipendente delle 700 traiettorie non trova incroci tra le 380 estrusioni e l'interno del foro; 219 traiettorie di solo spostamento lo attraversano, come consentito.

## Collaudo desktop Linux

Prova con Rust 1.91.1 su Debian 13 x86_64. Eseguibile nativo egui/wgpu su X11 con Xvfb, backend GL e rendering software Mesa. Eventi di mouse e tastiera inviati con XTest, controllo visivo della finestra a 1130 × 735 e 740 × 480. Restano da verificare GPU fisiche, Wayland, Windows e macOS.

### Procedura ripetibile

Da una sessione grafica Linux, in `offline/`, usare una cartella nuova per gli export. Per ripetere la prova con Xvfb, eseguire l'app e gli strumenti di interazione sullo stesso display virtuale con `WGPU_BACKEND=gl` e `LIBGL_ALWAYS_SOFTWARE=1`.

```sh
python3 ../scripts/fixtures.py fixtures
out=$(mktemp -d "$PWD/fixtures/verifica.XXXXXX")
for name in cube hole; do
  cargo run --locked --quiet --example inspect -- "fixtures/$name.stl" > "$out/$name.cli"
done
printf 'Cartella per gli export desktop: %s\n' "$out"
cargo run --locked --manifest-path app/Cargo.toml -- fixtures/hole.stl
```

1. Impostare **X e Y a 0 mm** per allinearsi a `inspect`. Nella versione iniziale il desktop partiva da 95 mm su entrambi gli assi. Ora centra ogni STL all’apertura. Usare altezza 0,20 mm e larghezza 0,40 mm.
2. Affettare il modello, passare dal primo all'ultimo strato, attivare e disattivare gli spostamenti. A 740 × 480 il comando Zoom resta accessibile su una seconda riga. A 12× il modello resta visibile anche vicino all'origine del piatto.
3. Cambiare larghezza a 0,80 mm. L'anteprima e il pulsante di salvataggio scompaiono fino al nuovo slicing. Dopo aver affettato, le linee riflettono la nuova larghezza. Ripristinare 0,40 mm, affettare e salvare come `hole.simulation.gcode` nella cartella indicata.
4. Aprire `fixtures/cube.stl` con **Apri STL**, affettare e tentare di salvare sul file del foro. L'app segnala che il file esiste e ne conserva il contenuto. Salvare quindi come `cube.simulation.gcode`.
5. Aprire e affettare `fixtures/thin-wall.stl`. La parete da 0,30 mm genera il messaggio «Una parete è troppo sottile per la larghezza di estrusione selezionata.» e il salvataggio resta indisponibile. Anche il foro con X a 211 mm viene rifiutato perché esce dal piatto.
6. Chiudere l'app e confrontare i file nella stessa shell.

```sh
for name in cube hole; do
  cmp "$out/$name.cli" "$out/$name.simulation.gcode" || exit 1
  grep -c '^;LAYER:' "$out/$name.simulation.gcode"
done
```

| Modello | Strati | Estrusioni | Spostamenti XY senza estrusione | Desktop e CLI |
| --- | ---: | ---: | ---: | --- |
| Cubo | 10 | 220 | 190 | Identici byte per byte |
| Rettangolo con foro | 10 | 380 | 320 | Identici byte per byte |

Il controllo dei segmenti XY esportati conferma che nessuna estrusione entra nel foro (12 < X < 16 e 12 < Y < 16 mm). Il test del core verifica ora l'intero segmento di ogni estrusione rettilinea. I test desktop coprono anche visibilità del modello e del comando Zoom, larghezza delle linee e invalidazione dell'export quando il nuovo slicing fallisce.

Verifiche superate per entrambi i manifest Cargo con `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (9 test core e 4 desktop) e `cargo build --locked`. I file restano esclusivamente di simulazione.

## Sezioni poligonali

Il core usa `geo` 0.33.1 in Rust per controllare le intersezioni, calcolare i perimetri e ritagliare il riempimento. Per ogni regione il perimetro segue il bordo del materiale a metà larghezza di linea, il riempimento parte a una larghezza. I vertici usano giunzioni a spigolo con limite per gli angoli acuti. Se il perimetro scompare, si divide o perde una sporgenza sottile, la preparazione si interrompe senza rendere disponibile un lavoro parziale. Il controllo è conservativo e può rifiutare punte molto acute.

### Riproduzione

```sh
cargo run --locked --example polygon_fixtures -- fixtures
cargo test --locked
cargo test --locked --manifest-path app/Cargo.toml
cargo run --locked --manifest-path app/Cargo.toml -- fixtures/ring.stl
```

Per ripetere il confronto desktop, impostare X e Y a zero, altezza 0,20 mm e larghezza 0,40 mm. Affettare i quattro modelli indicati nella colonna Desktop e salvare ciascuno in una nuova cartella con il nome del modello seguito da `.simulation.gcode`. Confrontare i file con l'uscita di `inspect` come nella procedura precedente.

| File STL | Geometria | Strati | Desktop e CLI |
| --- | --- | ---: | --- |
| `diamond.stl` | Quadrato ruotato di 45° | 10 | Solo CLI |
| `triangle.stl` | Triangolo | 10 | Solo CLI |
| `hexagon.stl` | Esagono | 10 | Solo CLI |
| `cylinder.stl` | Cilindro a 64 facce laterali | 10 | Identici byte per byte |
| `elbow.stl` | Profilo a L | 10 | Identici byte per byte |
| `ring.stl` | Anello ottagonale | 10 | Identici byte per byte |
| `islands.stl` | Triangolo ed esagono separati | 10 | Identici byte per byte |

Per tutti e sette i modelli da 2 mm, i test verificano chiusura dei perimetri, distanza tra righe, continuità dei movimenti, ripetibilità e corrispondenza con il G-code. Ogni segmento di estrusione deve essere contenuto in una singola regione del materiale originale. Gli spostamenti senza estrusione possono attraversare i vuoti. Sul quadrato ruotato e traslato si verifica anche la distanza perpendicolare dal bordo con larghezza 0,60 mm.

Casi di rifiuto verificati con contorni incrociati o tangenti, orientamento errato, isole annidate, anello sottile, strozzatura e sporgenza da 0,30 mm. Gli export di `cube.stl` e `hole.stl` coincidono byte per byte con quelli salvati prima dell'estensione.

Rust 1.91.1, Linux x86_64, Xvfb e Mesa software. Superati 15 test del core e 4 del desktop, formattazione, Clippy con avvisi trattati come errori e build offline con entrambi i lockfile. Il confronto con OrcaSlicer descritto nella verifica iniziale riguarda ancora solo i modelli rettangolari.

## Larghezza variabile per pareti isolate

Le prove precedenti sul rifiuto delle pareti sottili si riferiscono alla modalità fissa, ancora predefinita per `Job::prepare`, desktop e CLI. Il core espone anche `Job::prepare_with_mode(mesh, settings, WallMode::Variable)`. Ogni `Move` contiene la larghezza effettiva in millimetri nel campo `width`, pari a zero negli spostamenti senza estrusione. Anteprima e calcolo di E usano questo valore.

Per ripetere il confronto generare gli STL come indicato nel README. Aprire ciascun modello nell'app, impostare X e Y a zero, altezza 0,20 mm e larghezza 0,40 mm. Attivare **Larghezza variabile**, affettare e salvare in un file nuovo. Confrontare con l'uscita di `inspect --variable-width` per lo stesso STL.

| Modello | Strati | Estrusioni per strato | Larghezze in anteprima | Desktop e CLI |
| --- | ---: | ---: | --- | --- |
| `thin-wall.stl` | 10 | 4 | 0,300 mm | Identici byte per byte |
| `taper.stl` | 10 | 17 | 0,226–0,373 mm | Identici byte per byte |

L'anello quadrato da 0,30 mm riceve un unico percorso chiuso per strato. La striscia rastremata misura da 0,22 a 0,38 mm alle estremità. Il percorso si ferma a mezza larghezza dai bordi e usa la larghezza al centro di ogni segmento, con variazioni fino a 0,01 mm per segmento. Le prove su Linux con Xvfb e Mesa software hanno verificato anche che il cambio di modalità rimuova il comando di salvataggio fino al nuovo slicing.

I test controllano le distanze perpendicolari sulle pareti ruotate, gli spessori diversi sui quattro lati, i limiti di larghezza, la convivenza con regioni ordinarie e il volume di estrusione per segmento. Il confronto con Arachne si limita ai 10 strati del caso da 0,30 mm registrati nella verifica iniziale. Il metodo geometrico locale è sperimentale e produce solo G-code di simulazione.

## Profili locali di simulazione

Le prove precedenti con il piatto da 220 × 220 mm si ripetono selezionando **Generic FDM**. Il nuovo profilo iniziale è Bambu Lab A1 con volume da 256 × 256 × 256 mm e ugello da 0,40 mm.

### Confronto tra desktop e CLI

1. Aprire `fixtures/ring.stl` sul desktop, azzerare X e Y e scegliere A1. Impostare nome `a1local`, ugello 0,60 mm, filamento 1,80 mm, strato 0,25 mm, larghezza 0,60 mm e modalità variabile. Impostare rispettivamente 32,5, 89 e 8 mm/s per estrusione, spostamento e Z.
2. Salvare il profilo in `fixtures/local.json`, passare a Generic e ricaricare il file. Verificare che cambino i parametri e il piatto e che il modello resti nella stessa posizione.
3. Affettare, salvare in `fixtures/a1.simulation.gcode` e confrontare con la CLI. Usare nomi nuovi se i file esistono già.

```sh
cargo run --locked --quiet --example inspect -- --profile fixtures/local.json fixtures/ring.stl > fixtures/a1.cli
cmp fixtures/a1.cli fixtures/a1.simulation.gcode
```

I due file sono identici byte per byte, con 8 strati e velocità F1950, F5340 e F480 in mm/min. Il caricamento di un file non JSON lascia disponibile l'anteprima valida. Il ripristino riporta l'ugello della A1 a 0,40 mm. A 740 × 480 pixel il pannello scorre fino ai comandi di esportazione.

Con l'anello a X = 215 mm e Y = 0 mm la preparazione riesce sulla A1. Il passaggio a Generic mantiene la posizione, rimuove l'export precedente e segnala subito che il modello supera il bordo del piatto.

### Regressioni

Per cubo, rettangolo con foro e i sette modelli poligonali, l'uscita predefinita, i due preset espliciti e i due JSON di esempio coincidono byte per byte con le simulazioni precedenti. Anche i riferimenti di `thin-wall.stl` e `taper.stl` coincidono in modalità variabile. Specificare insieme `--preset` e `--profile` restituisce un errore senza scrivere G-code su stdout.

```sh
for manifest in Cargo.toml app/Cargo.toml; do
  cargo fmt --manifest-path "$manifest" --check
  cargo clippy --locked --offline --all-targets --manifest-path "$manifest" -- -D warnings
  cargo test --locked --offline --all-targets --manifest-path "$manifest"
  cargo build --locked --offline --manifest-path "$manifest"
done
```

Con le dipendenze già presenti in locale, superati 25 test del core, 2 della CLI e 7 del desktop, oltre a formattazione, Clippy e build. Ambiente Linux x86_64, Rust 1.91.1, Xvfb e Mesa software. Nessuna prova sulla stampante fisica.

## Pareti multiple, riempimento e superfici esposte

Le prove delle sezioni precedenti documentano il comportamento prima dei profili versione 2. Per riprodurre il percorso originale dalla CLI usare un profilo versione 1 oppure aggiungere `--walls 1 --infill 100 --top-layers 0 --bottom-layers 0`. Anche `Job::prepare` e `Job::prepare_with_mode` mantengono questa configurazione.

### Geometria

- Le linee centrali delle pareti sono distanziate di una larghezza nominale a partire da mezza larghezza dal bordo. Si controllano anche i fori e la conservazione di ogni contorno dopo l'offset. Il riempimento inizia dopo l'ultima parete effettiva di ogni regione.
- Nel cubo da 8 mm, due pareti da 0,40 mm lasciano 6,40 mm interni. I test verificano 0, 2 e 8 righe rade alle densità 0%, 15% e 50%. Con il 100% la distanza tra le righe non supera la larghezza della linea.
- Per ogni zona interna si intersecano le sezioni degli strati adiacenti richiesti sopra e sotto. Solo il materiale presente in tutte queste sezioni può ricevere riempimento rado. Il resto viene riempito una sola volta, anche quando si sovrappongono le superfici superiori e inferiori.
- I modelli `step.stl` e `recess.stl` sono alti 4,80 mm con un cambio di sezione a 2,40 mm. A 0,20 mm risultano 24 strati. Con tre strati superiori, gli strati 10–12 hanno pieno locale sotto il gradino o la cavità. I test specchiano i modelli in Z e verificano la copertura inferiore negli strati 13–14 quando si richiedono due strati inferiori.
- Il conteggio degli strati tiene conto dell'arrotondamento delle coordinate STL a 32 bit. Il test a 4,8001 mm conserva lo strato parziale numero 25.

### Confronto tra desktop e CLI

Generare le fixture come indicato nel README. Sul desktop impostare X e Y a zero. Salvare ogni simulazione in un nuovo file. I seguenti confronti hanno dato file identici byte per byte.

| Modello | Parametri | Risultato |
| --- | --- | --- |
| `step.stl` | A1 predefinita | 24 strati, pareti e riempimenti visibili nella legenda |
| `step.stl` | 3 pareti, 50%, 2 strati superiori e 4 inferiori | Stesso risultato con il JSON salvato dal desktop e le quattro opzioni CLI |
| `ring.stl` | Profilo precedente con 5 pareti | 3 pareti possibili su 5 nei 10 strati, avviso sul desktop e su stderr |

```sh
cargo run --locked --quiet --example inspect -- fixtures/step.stl > fixtures/step.cli
cargo run --locked --quiet --example inspect -- --walls 3 --infill 50 --top-layers 2 --bottom-layers 4 fixtures/step.stl > fixtures/custom.cli
cargo run --locked --quiet --example inspect -- --profile fixtures/custom.json --walls 5 fixtures/ring.stl > fixtures/reduced.cli
for name in step custom reduced; do
  cmp "fixtures/$name.cli" "fixtures/$name.simulation.gcode" || exit 1
done
```

Sul desktop la modifica dei quattro parametri invalida il lavoro. A 740 × 480 pixel l'avviso resta visibile scorrendo fino a **Salva G-code**. La CLI rifiuta 11 pareti senza produrre G-code. I profili versione 1 hanno riprodotto i file di riferimento dei nove modelli ordinari, delle due pareti sottili in modalità variabile e del profilo locale A1 da 0,60 mm.

Superati 33 test del core, 3 della CLI e 8 del desktop, formattazione, Clippy con avvisi trattati come errori e build offline con entrambi i lockfile. Ambiente Linux x86_64 con Rust 1.91.1, Xvfb e rendering software. I nuovi percorsi sono verificati su geometrie sintetiche, senza collaudo su stampante o confronto puntuale con OrcaSlicer.

## Posizionamento, rotazione e scala

Il core conserva gli estremi XYZ di ogni mesh e li usa per il controllo del volume e la centratura. La sessione conserva la mesh originale per ricalcolare ogni trasformazione in modo indipendente. La vista del modello e il generatore dei percorsi leggono la stessa mesh trasformata. Le rotazioni di un quarto di giro usano valori esatti per preservare i lati paralleli agli assi.

### Verifica sulla versione desktop nativa

Aprire `fixtures/elbow.stl` e usare strati da 0,20 mm. La tabella riporta gli ingombri trasformati e gli spostamenti XY in millimetri. I due export del desktop coincidono byte per byte con quelli della CLI.

| Profilo | Rotazioni e scala | Ingombro XYZ | Spostamenti XY | Strati |
| --- | --- | --- | --- | ---: |
| A1 | Z 45°, 200% | 33,94 × 22,63 × 4,00 | 112, 112 | 20 |
| Generic | X 90°, Z 90°, 100% | 2,00 × 12,00 × 12,00 | 94, 94 | 60 |

1. Con A1 impostare rotazione Z e scala come nella prima riga, affettare e salvare come `fixtures/placed.simulation.gcode`. Portare X a 225 mm. Il modello diventa rosso, l'anteprima viene chiusa e il salvataggio scompare.
2. Cambiare stampante in Generic. Angoli, scala e spostamenti restano invariati. Premere **Centra sul piatto** e verificare X e Y a 94 mm.
3. Premere **Ripristina** e usare i pulsanti +90° su X e Z. Affettare e salvare come `fixtures/turned.simulation.gcode`. Il comando di esportazione è raggiungibile anche a 740 × 480 pixel scorrendo il pannello.

```sh
cargo run --locked --quiet --example inspect -- --center --rotate-z 45 --scale 200 fixtures/elbow.stl > fixtures/placed.cli
cargo run --locked --quiet --example inspect -- --preset generic --center --rotate-x 90 --rotate-z 90 fixtures/elbow.stl > fixtures/turned.cli
cmp fixtures/placed.cli fixtures/placed.simulation.gcode
cmp fixtures/turned.cli fixtures/turned.simulation.gcode
```

La prima simulazione coincide anche con quella ottenuta sostituendo `--center` con `--x 112 --y 112`. Scala nulla, spostamento fuori piatto, ingombro eccessivo e centratura combinata con uno spostamento esplicito causano un errore senza G-code su stdout. Senza opzioni di posizionamento le simulazioni di riferimento delle versioni 1 e 2 dei profili sono rimaste invariate.

Superati 37 test del core, 4 della CLI e 10 del desktop, formattazione, Clippy con avvisi trattati come errori e build offline con entrambi i lockfile. Prove native su Linux x86_64, Rust 1.91.1, Xvfb e rendering software. Restano i limiti geometrici del prototipo e l'uso per sola simulazione.

## Navigazione 3D e stime di stampa

### Prova sul desktop e confronto con la CLI

1. Aprire `fixtures/step.stl` con A1 da 0,40 mm e centratura automatica. Affettare e verificare che l'anteprima parta dallo strato 24 di 24. Inserire 24,90 €/kg.
2. Ruotare e traslare la vista, scendere allo strato 18 e attivare **Isola strato** e **Spostamenti**. Le statistiche dello strato cambiano con il cursore. Il totale rimane invariato. Esportare in `fixtures/scene.simulation.gcode`.
3. In **Prepara** impostare densità 1,50 g/cm³, accelerazione di estrusione 500 mm/s² e deviazione di giunzione 0,01 mm. Salvare in `fixtures/test7.json`, ripristinare i valori predefiniti e ricaricare il file. Verificare che il prezzo sia assente dal JSON. Affettare di nuovo e confrontare le stime con la seconda riga della tabella.

| Profilo | Movimento | Filamento | Volume | Peso | Spostamenti XY | Costo |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A1 predefinita | 834,34 s | 405,43 mm | 975,17 mm³ | 1,209 g | 11658,48 mm | 0,0301 € |
| A1 modificata | 848,48 s | 405,43 mm | 975,17 mm³ | 1,463 g | 11658,48 mm | 0,0364 € |

```sh
cargo run --locked --quiet --example inspect -- --center --stats --price-per-kg 24.90 fixtures/step.stl > fixtures/scene.cli
cargo run --locked --quiet --example inspect -- --center --profile fixtures/test7.json --stats --price-per-kg 24.90 fixtures/step.stl > fixtures/test7.cli
cmp fixtures/scene.cli fixtures/scene.simulation.gcode
cmp fixtures/scene.cli fixtures/test7.cli
cargo run --locked --quiet --example inspect -- --center --stats-json fixtures/step.stl
```

I G-code coincidono byte per byte anche senza `--stats`. Con `--stats-json` la somma dei 24 valori di ogni grandezza coincide con il totale entro la tolleranza numerica. Senza prezzo il campo `cost_eur` è assente. Con prezzo zero vale zero sia nel totale sia in ogni strato.

Con `ring.stl` centrato nella vista dall'alto, trascinando dal foro si ruota la vista e X e Y restano a 112 mm. Trascinando dalla superficie si sposta il modello. Fuori piatto il modello appare rosso e lo slicing viene bloccato. Provati anche i comandi F e Home e la finestra a 740 × 480 pixel.

### Verifiche automatiche

I test coprono accelerazione e frenata su più segmenti, profili triangolari e trapezoidali, tratti rettilinei, inversioni e angoli retti. Il consumo di filamento è confrontato con la somma dei valori E del G-code tenendo conto dell'arrotondamento, anche con larghezza variabile e ultimo strato parziale. Le prove desktop controllano la selezione sulla mesh, lo spostamento al primo fotogramma, gli intervalli dei percorsi visibili e la conservazione del lavoro durante la navigazione e la modifica del prezzo.

Superati 58 test (41 core, 4 CLI e 13 desktop), formattazione, Clippy con avvisi trattati come errori e build offline con entrambi i lockfile. Le simulazioni di riferimento dei profili versione 1 e 2 restano invariate. Prove native su Linux x86_64 con Rust 1.91.1, Xvfb e rendering software Mesa. Nessuna misura su stampante fisica.
