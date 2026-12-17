# Slicer planare offline

Dalla versione 0.7.0, l’[app principale](../README.md#slicer-planare-offline) e la sua CLI usano direttamente questa libreria. Le istruzioni qui sotto sono per il desktop di riferimento e la CLI STL di questo workspace.

Apri uno STL, posizionalo sul piatto e controlla i percorsi in 3D. Il desktop e la CLI usano lo stesso motore Rust e gli stessi profili locali per Bambu Lab A1 e Generic FDM.

> [!WARNING]
> **G-code di sola simulazione.** Non inviarlo alla stampante. Per la simulazione CAD non planare consulta la [guida dell’app principale](../README.md).

![Anteprima del gradino allo strato 18 su 24 con stime di tempo e materiale](docs/assets/preview.png)

## Prova locale

Esegui i comandi di questa guida dalla cartella `offline/`. Rustup legge il file `rust-toolchain.toml` e seleziona Rust 1.91.1. La prima compilazione richiede la rete per scaricare le dipendenze. Per l’interfaccia serve un desktop con driver compatibili con wgpu. La CLI funziona anche senza ambiente grafico.

```sh
cargo run --locked --example polygon_fixtures -- fixtures
cargo run --locked -p orca-rust-desktop -- fixtures/step.stl
```

Premi **Affetta modello** e porta il cursore allo strato 18. Le due pareti circondano il riempimento rado del rialzo. **Salva G-code** crea un nuovo file di simulazione e protegge i file esistenti.

Per provare la CLI e generare anche i campioni rettangolari usa Python 3 (`py -3` su Windows).

```sh
python3 ../scripts/fixtures.py fixtures
cargo run --locked --quiet --example inspect -- --center --stats fixtures/ring.stl > ring.simulation.gcode
```

Con `elbow.stl` puoi esaminare una sezione concava. `islands.stl` contiene due regioni separate. Per affettare `thin-wall.stl` attiva **Larghezza variabile**.

## Posizionare un modello

Il desktop centra ogni nuovo STL sul piatto della stampante attiva. **X** e **Y** sono spostamenti in millimetri rispetto alle coordinate dello STL. **Centra sul piatto** ricalcola entrambi senza cambiare orientamento e dimensioni.

- In **Rotazione e scala** inserisci gli angoli in gradi o usa i pulsanti **−90°** e **+90°**. Le rotazioni seguono l'ordine X, Y, Z.
- **Scala uniforme** accetta da 0,01% a 10000%. Il 100% corrisponde alla dimensione originale. La riga **XYZ** mostra gli ingombri finali in millimetri.
- **Ripristina** annulla rotazioni e scala e ricentra il modello. Ogni modifica riparte dalla mesh originale, senza alterare il file STL.

Durante le trasformazioni il centro dell'ingombro XY rimane fermo e la quota minima si appoggia al piatto. Se il modello supera il volume disponibile, appare in rosso e **Affetta modello** viene disabilitato. Per correggere la posizione usa **Centra sul piatto**. Se il modello è troppo grande, riduci la scala o cambia orientamento. Il controllo del volume non garantisce che ogni sezione sia affettabile.

La CLI conserva per impostazione predefinita le coordinate XY dello STL. Aggiungi `--center` per riprodurre la centratura del desktop oppure specifica `--x` e/o `--y` per gli spostamenti manuali. Un asse omesso ha spostamento zero. `--scale` è una percentuale e gli angoli sono in gradi. Nei numeri decimali usa il punto.

```sh
cargo run --locked --quiet --example inspect -- --center --rotate-z 45 --scale 200 fixtures/elbow.stl
cargo run --locked --quiet --example inspect -- --preset generic --center --rotate-x 90 --rotate-z 90 fixtures/elbow.stl
cargo run --locked --quiet --example inspect -- --x 112 --y 112 --rotate-z 45 --scale 200 fixtures/elbow.stl
```

## Navigazione 3D

![Modello ad anello nella vista Prepara](docs/assets/model.png)

In **Prepara** il modello appare come un solido. In **Anteprima** ogni tratto estruso ha la larghezza e lo spessore calcolati per la stampa.

| Azione | Comando |
| --- | --- |
| Ruotare la vista | Trascina con il tasto destro. Funziona anche il sinistro sullo sfondo o ovunque in anteprima. |
| Spostare la vista | Trascina con il tasto centrale o con Maiusc e il tasto sinistro. |
| Ingrandire intorno al puntatore | Usa la rotella. |
| Cambiare angolazione | **Iso**, **Alto**, **Fronte**, **Lato** |
| Inquadrare il modello o l'intero piatto | **Inquadra** (F) o **Piatto** (Home) |
| Spostare il modello sul piatto | In **Prepara** trascina il modello con il tasto sinistro. Nelle viste frontale e laterale puoi spostarlo solo in orizzontale. |

Dopo lo slicing vedi tutti gli strati. Abbassa il cursore per nascondere quelli sopra lo strato selezionato. **Isola strato** nasconde anche quelli inferiori. **Spostamenti** mostra i percorsi senza estrusione. Questi comandi e i movimenti della camera lasciano invariato il lavoro. **Salva G-code** esporta sempre tutti gli strati.

## Statistiche di stampa

In **Anteprima** trovi le stime per il modello intero e per il singolo strato selezionato. Inserisci un **Prezzo €/kg** per vedere il costo del materiale. Il prezzo vale solo per la sessione corrente e puoi cambiarlo senza affettare di nuovo. Lascia il campo vuoto per nascondere il costo.

```sh
cargo run --locked --quiet --example inspect -- --center --stats --price-per-kg 24.90 fixtures/step.stl > step.simulation.gcode
cargo run --locked --quiet --example inspect -- --center --stats-json fixtures/step.stl > fixtures/step.json
```

Con `--stats` la CLI scrive il riepilogo su stderr e il G-code su stdout. Con `--stats-json` scrive su stdout solo il JSON con il totale (`total`) e gli strati in ordine di stampa (`layers`). Entrambi i formati accettano `--price-per-kg` per la singola esecuzione. Il prezzo da solo attiva il riepilogo testuale.

Il JSON riporta `motion_seconds`, `travel_mm` (spostamenti XY senza estrusione), `volume_mm3`, `filament_mm`, `weight_g` e, solo se specifichi un prezzo, `cost_eur`. Il volume di ogni tratto estruso è il prodotto di lunghezza, larghezza effettiva e spessore dello strato. Il diametro del filamento determina la lunghezza consumata e la densità determina il peso.

La durata simula i movimenti. Il calcolo tiene conto di accelerazione e frenata lungo il percorso e limita la velocità in curva in base alla deviazione di giunzione. Ogni salita Z parte e termina da ferma. Sono esclusi riscaldamento, homing, retrazioni e tempi specifici del firmware.

## Profili locali

Desktop e CLI partono con **Bambu Lab A1** e ugello da 0,40 mm. I due profili sono incorporati nella build. Per personalizzarli puoi salvare una copia dal desktop o modificare una copia dei JSON di esempio.

| Profilo | Volume XYZ (mm) | Ugello (mm) | Filamento iniziale (mm) |
| --- | --- | --- | --- |
| [Bambu Lab A1](profiles/a1.json) | 256 × 256 × 256 | 0,40 di serie, anche 0,20, 0,60 e 0,80 | 1,75 |
| [Generic FDM](profiles/generic.json) | 220 × 220 × 250, modificabile | 0,40 di serie, modificabile | 1,75 |

Le dimensioni e i diametri della A1 provengono dalla [guida Bambu Lab, pagina 22](https://cdn1.bambulab.com/documentation/quick-start-a75adcb1d5d5e/Quick%20Start%20Guide%20for%20A1.pdf#page=22). Entrambi i profili iniziano con strati da 0,20 mm e larghezza fissa da 0,40 mm. Le velocità di estrusione, spostamento e asse Z (20, 60 e 10 mm/s) sono valori di simulazione del progetto.

### Dal desktop

1. Scegli la stampante e l'ugello. Cambiando ugello, la larghezza della linea si allinea al diametro e l'altezza dello strato si riduce se necessario.
2. Apri **Parametri stampante e velocità** per modificare nome, filamento e velocità. Con Generic puoi anche modificare le tre dimensioni del volume. Regola altezza, larghezza e **Larghezza variabile** sotto il modello.
3. In **Profilo locale (JSON)** indica un percorso come `fixtures/locale.json`. **Salva profilo** crea un nuovo file senza sovrascrivere. **Carica profilo** ripristina stampante e impostazioni di slicing. **Ripristina predefiniti** riporta ai valori iniziali della stampante selezionata.

Lo STL, la posizione XY, gli angoli e la scala restano nella sessione. Se cambi profilo, controlla il nuovo piatto e premi di nuovo **Affetta modello** per aggiornare anteprima ed export. Un caricamento fallito conserva il profilo e il lavoro precedenti.

### Dalla CLI

```sh
cargo run --locked --quiet --example inspect -- fixtures/cube.stl
cargo run --locked --quiet --example inspect -- --preset generic fixtures/cube.stl
cargo run --locked --quiet --example inspect -- --profile profiles/a1.json fixtures/ring.stl
cargo run --locked --quiet --example inspect -- --preset a1 --variable-width fixtures/thin-wall.stl
```

Usa una sola opzione tra `--preset` e `--profile`. Puoi aggiungere `--variable-width` per forzare la modalità variabile solo per questa esecuzione. Per confrontare un modello centrato nel desktop aggiungi `--center` alla CLI e usa lo stesso profilo.

### Formato e limiti

Il file è JSON UTF-8 fino a 64 KiB, con `version` pari a 3. Il caricamento delle versioni 1 e 2 aggiunge i valori predefiniti per le stime e conserva le impostazioni precedenti, incluse la singola parete e il riempimento pieno della versione 1. Il salvataggio crea una copia in versione 3. Tutti i campi degli esempi sono obbligatori. Campi sconosciuti o valori fuori intervallo causano un errore.

- `printer` contiene modello, nome (1–80 caratteri), volume XYZ, ugello e diametro del filamento (1–3 mm). Con Generic ogni dimensione può variare da 0,01 a 1000 mm e l'ugello da 0,15 a 1,20 mm.
- `process` contiene larghezza (0,15–1,20 mm), altezza (da 0,02 mm fino al minore tra larghezza e diametro dell'ugello), `wall_mode` (`fixed` o `variable`) e tre velocità (0,01–500 mm/s). L'export converte le velocità in mm/min per F e usa il diametro del filamento per calcolare E.
- `estimation` contiene le impostazioni di **Materiale e accelerazioni**. I valori iniziali sono ipotesi di simulazione comuni ai due profili. Cambiarli aggiorna le stime al prossimo slicing e lascia invariato il G-code.

| Campo | Valore iniziale | Intervallo |
| --- | ---: | ---: |
| `density_g_cm3` | 1,24 g/cm³ (PLA) | 0,01–30 |
| `extrusion_accel_mm_s2` | 1000 mm/s² | 0,01–100000 |
| `travel_accel_mm_s2` | 2000 mm/s² | 0,01–100000 |
| `z_accel_mm_s2` | 100 mm/s² | 0,01–100000 |
| `junction_deviation_mm` | 0,02 mm | 0–10 |

## Pareti e riempimento

Per vedere le superfici a quote intermedie apri `step.stl`, premi **Affetta modello** e passa allo strato 11 di 24. La parte esposta del gradino è piena, mentre sotto il rialzo resta il riempimento rado. Con `recess.stl` la zona piena si trova al centro, sotto il fondo della cavità.

I due profili incorporati usano gli stessi valori interi. Puoi cambiarli sul desktop, nel blocco `process` del JSON o per una singola esecuzione della CLI.

| Desktop | JSON | CLI | Predefinito | Intervallo |
| --- | --- | --- | ---: | ---: |
| Pareti | `wall_count` | `--walls` | 2 | 1–10 |
| Densità riempimento | `infill_density_percent` | `--infill` | 15% | 0–100% |
| Strati superiori | `top_solid_layers` | `--top-layers` | 3 | 0–20 |
| Strati inferiori | `bottom_solid_layers` | `--bottom-layers` | 3 | 0–20 |

```sh
cargo run --locked --quiet --example inspect -- --profile profiles/a1.json --walls 3 --infill 50 --top-layers 2 --bottom-layers 4 fixtures/step.stl > custom.simulation.gcode
```

Le opzioni hanno precedenza sul profilo e lasciano invariato il file. Se una regione può contenere meno pareti di quelle richieste, il programma completa quelle possibili e avvisa nel pannello e su stderr. Se manca lo spazio per la prima parete e la modalità variabile non può recuperarla, lo slicing si interrompe.

In anteprima il verde acqua indica la parete esterna, il blu le pareti interne, l'arancione il pieno e il viola il riempimento rado. Dopo ogni modifica premi di nuovo **Affetta modello**.

Il riempimento rettilineo alterna X e Y tra gli strati. A 0% rimangono pareti e superfici solide, a 100% tutto l'interno è pieno. La densità è nominale e dipende dal numero di linee intere che entrano in ogni zona. Le superfici superiori e inferiori si estendono anche sotto gradini e sopra rientranze. Il programma non genera supporti o percorsi specifici per i ponti.

## Pareti sottili

La modalità predefinita usa una larghezza fissa. Con **Larghezza variabile**, una parete isolata può ricevere una sola passata centrale. Il pannello mostra la larghezza effettiva o l'intervallo di larghezze nello strato selezionato. Cambiare modalità invalida anteprima ed export.

```sh
cargo run --locked --quiet --example inspect -- --variable-width fixtures/thin-wall.stl > thin.simulation.gcode
cargo run --locked --quiet --example inspect -- --variable-width fixtures/taper.stl > taper.simulation.gcode
```

La modalità variabile gestisce strisce rettangolari o rastremate simmetriche e anelli convessi con lati corrispondenti paralleli. La larghezza ammessa va dal maggiore tra 0,15 mm e l'altezza di strato impostata fino alla larghezza nominale. Le altre regioni seguono il percorso ordinario. Restano esclusi i recuperi di ramificazioni e sporgenze sottili collegate a zone più spesse.

## Geometrie e limiti
Il programma importa un singolo STL ASCII o binario con mesh chiusa e orientata. Accetta sezioni poligonali semplici, convesse o concave, con fori e regioni separate. I cilindri seguono le facce dello STL. Il percorso compatibile con i vecchi profili mantiene il generatore rettangolare originale e il riempimento orizzontale.

Il core rifiuta contorni che si toccano o si intersecano, isole dentro fori e dettagli troppo sottili per il perimetro. I limiti sono 32 contorni per strato, 5.000 strati e un milione di movimenti XY per modello. Vedi le [prove di verifica](docs/verification.md).

Anteprima ed export usano gli stessi movimenti. **Il G-code è solo per simulazione.** I profili locali non includono sequenze di avvio, homing, temperature o retrazioni. Il G-code non è stato verificato su una stampante. Non inviarlo a una macchina.

## Sviluppo e test

Il [core](src/lib.rs) importa e trasforma la mesh, calcola le sezioni e costruisce un [lavoro di stampa](src/job.rs). L’anteprima, le [stime](src/job/estimate.rs) e l’export leggono i movimenti dello stesso lavoro. La [sessione desktop](app/src/lib.rs) lo invalida quando cambia il modello o il profilo. Il prezzo e i comandi della camera non cambiano i percorsi.

Il workspace condivide un solo lockfile tra core, esempi CLI e desktop. Per eseguire le verifiche di tutti i componenti usa questi comandi da `offline/`.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
cargo build --locked --workspace --all-targets
```

Consulta il [registro delle verifiche](docs/verification.md) per i confronti con OrcaSlicer v2.5.4 e le prove del desktop su Linux.

## Licenza

Progetto indipendente, senza affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Codice distribuito con [GNU AGPL-3.0-only](../LICENSE). Le dipendenze conservano le proprie licenze.
