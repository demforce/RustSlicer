# OrcaSlicer in Rust — simulatore offline

Prototipo indipendente in Rust con interfaccia egui/wgpu. Nessuna affiliazione con OrcaSlicer, SolidCraft o Bambu Lab. Funziona senza installare OrcaSlicer.

**G-code solo per simulazione. Non inviarlo a una stampante.** Mancano preset hardware completi, avvio completo, homing e collaudo fisico. I profili con temperature possono generare comandi di riscaldamento.

## Prova locale

Con Rust 1.91.1, Python 3 e un desktop con backend grafico wgpu, esegui dalla radice del progetto

```sh
python3 scripts/fixtures.py fixtures
cargo run --manifest-path app/Cargo.toml --locked -- fixtures/transition.stl
```

Su Windows puoi usare `py -3` invece di `python3`. Premi **Affetta modello**, regola lo zoom e passa tra gli strati. L'anteprima mostra le larghezze dei segmenti e distingue per colore pareti, interstizi, facce superiori e inferiori, solido interno, ponti interni ed esterni, sbalzi, supporti, interfacce, stiratura, brim, skirt, riempimento e spostamenti. **Giunzioni** mostra i punti iniziali dei contorni chiusi. Quando modifichi le impostazioni devi affettare di nuovo. **Salva G-code** crea un nuovo file senza sovrascrivere quelli esistenti.

Per provare il core senza desktop

```sh
cargo test --locked
cargo build --release --examples --locked
target/release/examples/inspect fixtures/thin-wall.stl > frame.simulation.gcode
target/release/examples/inspect fixtures/short-ribs.stl --min-length-factor 4 --density 0 --top 0 --bottom 0 > ribs.simulation.gcode
target/release/examples/inspect fixtures/slot.stl --wall-generator classic > gap.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/walls.json > cube.simulation.gcode
target/release/examples/inspect fixtures/process.stl \
  --walls 2 --density 20 --pattern grid --angle 30 --top 3 --bottom 2 > process.simulation.gcode
```

## Bambu Lab A1 per FDM

I [preset A1 integrati](src/profile/presets/a1.json) funzionano senza scaricare un catalogo esterno. Nell’app apri **Profilo JSON… → Libreria di preset locali → Carica Bambu Lab A1**. Se una libreria è già aperta, svuotala prima di caricare quella integrata. La bozza resta invariata fino a quando premi **Sostituisci la bozza con i preset scelti**. Premi quindi **Applica bozza alla simulazione FFF**, centra il modello sul piatto e affettalo.

La selezione iniziale usa un ugello da 0,4 mm, il processo Standard da 0,20 mm e Bambu PLA Basic. Cambia stampante per scegliere un altro ugello. Lascia processo e filamento su **Predefinito** per seguire le preferenze della macchina o usa **Cerca coppie processo e filamento**. Il volume è 256 × 256 × 256 mm. Il piatto indicato dal catalogo è **Textured PEI Plate**. Puoi cambiarlo nelle impostazioni di temperatura o con `curr_bed_type`.

| Ugello | Processo iniziale | Processi | Filamenti compatibili dichiarati |
|---|---|---:|---:|
| 0,2 mm | 0,10 mm Standard | 8 | 47 |
| 0,4 mm | 0,20 mm Standard | 10 | 86 |
| 0,6 mm | 0,30 mm Strength | 6 | 86 |
| 0,8 mm | 0,40 mm Standard | 5 | 86 |

Ogni profilo di filamento può comparire in più righe. In totale sono disponibili 144 filamenti distinti. Da terminale, dopo aver compilato gli esempi, puoi usare

```sh
target/release/examples/inspect fixtures/cube.stl --bambu-a1 --center-on-bed > a1.simulation.gcode
target/release/examples/inspect fixtures/cantilever.stl --bambu-a1 --orient 1 --center-on-bed > a1-orient.simulation.gcode
target/release/examples/inspect fixtures/hole.stl --bambu-a1 --printer-variant 0.6 --center-on-bed --filament-settings-id "Generic PLA @BBL A1" > a1-hole.simulation.gcode
target/release/examples/preset_check --list-presets --bambu-a1
echo '{"printer_variant":"0.4"}' | target/release/examples/preset_check --bambu-a1
```

Per orientare un pezzo, apri **Ruota geometria → Orientamento automatico**. Scegli **Riduci area supporti** oppure **Riduci volume supporti**. Il calcolo parte dalla geometria originale e sostituisce le rotazioni correnti, comprese quelle del 3MF. Ricontrolla la posizione sul piatto, le quote dei modificatori e l’anteprima. La scelta non attiva la generazione dei supporti.

Da terminale, `--orient 1` usa i criteri della CLI di OrcaSlicer. `--orient area` e `--orient volume` usano quelli dell’app, compresa la soglia degli sbalzi del profilo. Se la macchina ha una ventola ausiliaria attiva con direzione nota, l’app può girare gli sbalzi verso la ventola. Il preset standard della A1 lascia questa correzione disattivata.

[Prove di confronto FDM](docs/verification.md#bambu-lab-a1-per-fdm). Il simulatore conserva anche i campi dei preset che non sa eseguire. Le sequenze complete di avvio, fine, cambio filamento e timelapse della A1 richiedono ulteriore lavoro. **Non inviare il risultato alla stampante.**

## Più oggetti sullo stesso piatto

Per provare due cubi e una staffa, genera gli STL e compila gli esempi come sopra. Il [file di esempio](examples/planning/plate.json) contiene il profilo comune e la lista ordinata degli oggetti.

```sh
target/release/examples/plate examples/planning/plate.json --report
target/release/examples/plate examples/planning/plate.json > plate.simulation.gcode
```

- Ogni voce di `objects` indica un `file` STL o 3MF locale, una traslazione `position` in millimetri [X,Y] e facoltativamente `rotate` in gradi attorno a Z. I percorsi relativi partono dalla cartella del JSON. Le coordinate del modello contano già nella posizione finale. Ad esempio il cubo di prova parte da (10,10) e la traslazione [10,10] lo porta a (20,20). La traslazione sostituisce quella del 3MF.
- Con `print_sequence` impostato a `"by layer"` gli oggetti condividono gli strati. Con `combine_brims` a 1 si uniscono i brim. Con valore 0 gli oggetti si dividono le zone in comune nell’ordine della lista. Uno skirt individuale attivo mantiene separati i brim.
- Con `"by object"` ogni oggetto viene completato prima di iniziare il successivo. Tra i due l’ugello simulato sale, si sposta verso la nuova partenza e poi ridiscende. Per un messaggio al cambio imposta `printing_by_object_gcode` a `"M117 Oggetto {current_object_idx}"`. Il primo cambio ha indice 1. I comandi di movimento personalizzati restano esclusi.
- Sul desktop apri **Piatto con più copie** nell’editor dei profili. Scegli quantità e passo XY, poi **Verifica** o **Salva simulazione** in un nuovo file `.gcode`. L’operazione usa la bozza, lascia intatta l’anteprima del modello singolo e mantiene la posizione della prima copia.

Si possono simulare da 1 a 64 istanze, fino a 500.000 triangoli totali, con un solo utensile. La verifica fra inviluppi convessi è prudenziale, quindi può respingere oggetti incastrati che in realtà non si toccano. Le distanze non certificano la sicurezza della macchina. Il [confronto con OrcaSlicer](docs/verification.md#piatti-con-più-oggetti) descrive altri limiti.

## Teste indipendenti e parallele

Carica [heads.json](examples/planning/heads.json) e apri **Teste indipendenti e parallele** nell’editor dei profili. Scegli la modalità e i colori, applica il profilo e centra il modello. In `iq-mirror` la testa T0 usa la parte posteriore sinistra del piatto da 320 × 300 mm. La fascia di rispetto di 30 mm riduce l’area disponibile a 160 × 120 mm. Il margine aggiuntivo di 8 mm è solo indicativo. Le altre tre zone mostrano una copia e due riflessioni. Per le macchine che definiscono aree escluse secondo il numero di teste parallele, modifica **Teste attive** per selezionare l’area corrispondente.

Per leggere le zone, le assegnazioni dei filamenti e gli avvisi di un profilo JSON, usa `--heads` con il nome facoltativo della modalità. Per simulare il modello, usa `--profile` con `--center-on-bed`.

```sh
cargo build --release --example inspect --locked
target/release/examples/inspect --heads examples/planning/heads.json
target/release/examples/inspect --heads examples/planning/heads.json mc-mirror
target/release/examples/inspect fixtures/cube.stl --center-on-bed --profile examples/planning/heads.json > example.gcode
```

**Solo simulazione.** Le copie sono proiezioni grafiche. Percorsi, tempi e consumi si riferiscono alla testa principale. Non è stata verificata la sicurezza dei movimenti simultanei. Con `imex_firmware_managed_zones` il G-code usa l’origine locale della zona. Le coordinate possono diventare negative e [OrcaSlicer può respingere il file](docs/verification.md#teste-indipendenti-e-parallele).

## Aprire un modello 3MF

In **Prepara** trascina un file 3MF sul piatto oppure inserisci il percorso e scegli **Apri STL o 3MF**. Per provare l’importazione usa [seams.3mf](examples/seams.3mf) con [seams.json](examples/seams.json). Il cubo è ruotato di 30° e centrato in X = 100 mm, Y = 100 mm. Nei primi cinque strati la giunzione segue la diagonale verde sul lato anteriore. Dal sesto strato il volume preciso sul retro impone il punto centrale. Controlla il risultato in **Giunzioni** dopo aver affettato.

```sh
target/release/examples/inspect examples/seams.3mf --profile examples/seams.json > seams.simulation.gcode
target/release/examples/paint examples/seams.3mf > seams-paint.json
```

- Il lettore riconosce una sola istanza stampabile con una o più parti, anche in documenti interni separati. Conserva la posizione XY e la rotazione sul piatto. Come per lo STL, la base torna a Z = 0. Se il modello è fuori dal piatto locale, puoi spostarlo con i controlli X e Y.
- **Dipingi il modello** → **Giunzioni** mostra le annotazioni importate, incluse le porzioni di triangolo. **Giunzione precisa** permette di modificare i volumi rettangolari allineati agli assi del modello. In `inspect` gli eventuali volumi indicati sulla riga di comando precedono quelli del file. `--seam-paint` sostituisce la pittura incorporata.
- La simulazione mantiene il profilo attivo. I profili di macchina, materiale e processo, il G-code e le anteprime del progetto non vengono caricati. Non sono gestiti progetti con più istanze stampabili, modificatori di processo diversi dal [riempimento locale](#riempimento-locale) e dalle [pareti per volume](#pareti-per-volume) o volumi di giunzione di forma arbitraria.
- Le modifiche nell’app non riscrivono il 3MF. **Salva nuovo JSON** conserva la pittura delle giunzioni per successive aperture dello stesso modello. Il secondo comando sopra estrae la pittura senza modificarla. Il file JSON non comprende i volumi.

Vedi [come sono letti i componenti](docs/parity.md#importazione-3mf) e [i confronti con OrcaSlicer](docs/verification.md#importazione-3mf).

## Dipingere i filamenti

In **Prepara** apri **Dipingi il modello** → **Filamenti**. Scegli un numero da 1 a 32 e trascina sulle facce visibili. Il tasto destro ripristina il materiale assegnato alla funzione. **Annulla** conserva fino a 16 tratti per modalità. Il selettore colora facce intere e mostra anche le suddivisioni importate. **Salva nuovo 3MF** mantiene sia i colori sia le giunzioni. Affetta di nuovo per vedere i percorsi colorati. Le tinte identificano i numeri dei filamenti e sono indicative.

Per riprodurre il caso delle due superfici usa il cubo generato con `python3 scripts/fixtures.py fixtures`. Scegli un nuovo nome se il file 3MF esiste già.

```sh
cargo build --release --examples --locked
target/release/examples/inspect fixtures/cube.stl --paint-color examples/planning/paint-faces.json --export-3mf colorato.3mf
target/release/examples/inspect colorato.3mf --profile examples/planning/paint.json --material-plan examples/planning/paint-materials.json > materiali.json
```

Nel [file delle facce](examples/planning/paint-faces.json) le chiavi partono da zero. Un numero da 1 a 32 assegna il filamento, 0 cancella, una stringa indica il codice esadecimale 3MF originale. Le facce omesse restano invariate. Nel [profilo](examples/planning/paint.json) cerca queste opzioni anche nell’editor.

| Opzione | Effetto | Valore 0 |
|---|---|---|
| `top_color_penetration_layers` | Numero di strati colorati dall’alto | Usa `top_shell_layers` |
| `bottom_color_penetration_layers` | Numero di strati colorati dal basso | Usa `bottom_shell_layers` |
| `mmu_segmented_region_max_width` | Spessore laterale in mm | Nessun limite |
| `mmu_segmented_region_interlocking_depth` | Sostituisce lo spessore sugli indici pari, a partire da 0 | Mantiene lo spessore normale |

Il [piano dei materiali](examples/planning/paint-materials.json) deve comprendere tutti i filamenti utilizzati. In `materiali.json`, `painted_mm3_by_slot` misura i volumi dipinti prima di risolvere le miscele e `layers[].model_mm3_by_slot` contiene i volumi fisici di tutto il modello. Entrambi usano gli indici a partire da zero. Il filamento 2 corrisponde quindi a T1.

**Solo simulazione.** La [proiezione dei colori](docs/verification.md#pittura-dei-filamenti) alimenta l’anteprima e il piano materiali. Il G-code resta a utensile singolo.

### Profondità del colore per regione

Apri **Prepara → Volumi e modificatori → Materiali** e scegli **Colore dalla superficie superiore** o **Colore dalla superficie inferiore**. Negli intervalli di altezza trovi le stesse chiavi in **Profondità del colore**. Il numero di strati include la faccia dipinta. Zero usa il numero di strati del guscio nella regione. Un valore maggiore può colorare anche il riempimento rado.

Per esempio, con un guscio superiore da due strati, un volume impostato a quattro può estendere la pittura a quattro strati su tutta la superficie superiore. Un secondo volume impostato a uno non riduce la profondità. La [proiezione del colore](docs/verification.md#profondità-del-colore-per-regione) usa il massimo fra le regioni del modello per ciascun verso. Per limitare l’area dipinta, seleziona le facce da colorare.

```sh
target/release/examples/inspect fixtures/cube.stl --paint-color examples/planning/paint-faces.json \
  --top 2 --bottom 2 --density 100 \
  --layer-range 0.4,1.6,0.2,top_color_penetration_layers=4 \
  --material-plan examples/planning/paint-materials.json > colore-locale.json
```

Quando i colori proiettati dall’alto e dal basso si sovrappongono, la faccia esterna conserva il suo colore. All’interno prevale il filamento dipinto con il numero più basso. Nella [simulazione dei ponti interni](docs/verification.md#ponti-interni-fra-filamenti-e-proiezioni-sovrapposte) il ponte può appoggiarsi a un riempimento rado di un altro filamento. Per simulare anche la [seconda passata a 90°](docs/verification.md#cornici-dipinte-e-secondo-strato-di-ponte) al cambio di colore, imposta `enable_extra_bridge_layer` su `internal_bridge_only` oppure `apply_to_all`.

### Gusci e incastri fra materiali

In **Prepara** dipingi due lati adiacenti del cubo con il filamento 2. Carica [joints.json](examples/planning/joints.json) nell’editor dei profili e applica la bozza. Puoi cercare le opzioni per nome e confrontare più strati dopo ogni modifica. Il modello di esempio usa travi da 0,8 mm, una rotazione di 30° e un cambio di direzione a ogni strato.

| Opzione | Predefinito | Effetto |
|---|---:|---|
| `interface_shells` | `false` | Genera superfici solide a contatto fra materiali su strati adiacenti |
| `interlocking_beam` | `false` | Crea travi alternate al contatto e disattiva i due limiti laterali della pittura |
| `interlocking_beam_width` | 0,8 mm | Larghezza della singola trave, minimo 0,01 mm |
| `interlocking_beam_layer_count` | 2 | Strati per direzione, minimo 1 |
| `interlocking_orientation` | 22,5° | Rotazione della griglia da 0 a 360° |
| `interlocking_depth` | 2 | Profondità della zona di contatto in celle, minimo 1 |
| `interlocking_boundary_avoidance` | 2 | Distanza in celle dalle superfici esposte. Con 0 le travi possono raggiungere l’esterno |

```sh
target/release/examples/inspect fixtures/cube.stl --paint-color examples/planning/joints-faces.json --export-3mf incastri.3mf
target/release/examples/inspect incastri.3mf --profile examples/planning/joints.json --material-plan examples/planning/paint-materials.json > incastri.json
```

Con un modello dipinto, i gusci, le travi o una profondità di pittura esplicita positiva attivano la generazione delle pareti per regione. In questa modalità il riempimento viene calcolato a ogni strato senza accorparlo in altezza. La modalità spirale conserva il percorso continuo. Per la quota di materiale e i limiti residui vedi il [confronto su 320 strati](docs/verification.md#gusci-e-incastri-fra-materiali). Il G-code di simulazione resta a utensile singolo.

### Stampanti a nastro

Carica [belt.json](examples/planning/belt.json) nell’editor dei profili oppure simula il cubo da terminale. Le impostazioni riprendono la geometria dei profili base di Custom, IdeaFormer e Printcepts.

```sh
cargo build --locked --release --example inspect
target/release/examples/inspect fixtures/cube.stl --profile examples/planning/belt.json > nastro.gcode
```

| Chiave | Valore iniziale | Uso |
|---|---|---|
| `belt_printer` | `false` | Attiva il taglio sul nastro e la conversione negli assi della macchina |
| `belt_printer_infinite_y` | `true` | Apre il piatto rettangolare lungo Y in entrambe le direzioni per la verifica di contenimento. La griglia disegnata rimane finita |
| `belt_slice_rotation` | `x` | Asse `x`, `y`, `z` o `none`. Solo X e Y inclinano il piano |
| `belt_slice_rotation_angle` | 45° | Rotazione della mesh da −180° a 180° |
| `belt_frame_tilt_decouple` | `false` | Rende l’angolo del telaio indipendente dalla rotazione della mesh |
| `belt_frame_tilt_angle` | 45° | Angolo indipendente da −89,9° a 89,9° |
| `gcode_remap_x`, `gcode_remap_y`, `gcode_remap_z` | `pos_x`, `pos_y`, `pos_z` | Ogni uscita seleziona un asse. Il prefisso `pos_` conserva la coordinata, `neg_` cambia il segno e `rev_` la sottrae al massimo dell’asse scelto |
| `leading_brim_length` | 0 mm | Allunga il bordo anteriore a contatto col nastro, da 0 a 100 mm |
| `extra_brim_width` | 0 mm | Estende ciascun lato del bordo, da 0 a 100 mm |
| `belt_support_floor_offset` | 0 mm | Alza o abbassa il piano che taglia i supporti, da −500 a 500 mm |
| `enable_belt_purge_tower` | `false` | Stima la torre nel piano dei materiali quando si usano almeno due filamenti fisici |
| `belt_purge_tower_width` | 35 mm | Larghezza richiesta, minimo 1 mm. La stima riserva almeno 1 mm per isola e 1 mm tra isole |
| `belt_purge_tower_object` | `false` | Marcatore interno del prisma. Esclude il brim e la generazione di un’altra torre |

L’anteprima mostra il piano di taglio. Il G-code di **sola simulazione** riporta XYZ macchina per ogni spostamento, con segmenti lineari e sollevamenti normali. L’esempio usa `rev_x`, `pos_z`, `pos_y`. L’estrusione resta calcolata sui percorsi nel piano di taglio.

Per aggiungere un bordo solo davanti e ai lati usa [belt-floor.json](examples/planning/belt-floor.json). Il profilo imposta `brim_type` su `outer_only` e `brim_width` a zero. Con `leading_edge_only` il bordo termina al primo contatto. Il brim sul nastro richiede una rotazione su X o Y con valore assoluto tra 1° e 85°. Un offset positivo riduce i supporti lasciando fermo il modello. Con valori negativi possono comparire percorsi fuori dal volume.

```sh
target/release/examples/inspect fixtures/cube.stl --center-on-bed --profile examples/planning/belt-floor.json > bordo.gcode
target/release/examples/inspect fixtures/cube.stl --center-on-bed --profile examples/planning/belt-floor.json --material-plan examples/planning/belt-purge.json > torre.json
```

Nel secondo esempio controlla `belt_purge_tower` per dimensioni, conflitti, volume assorbito e residuo. Il piano [belt-purge.json](examples/planning/belt-purge.json) usa tre filamenti. La torre è una stima, il G-code rimane a utensile singolo senza cambi o percorsi del prisma. Per più oggetti usa la sequenza per strato. I volumi anticollisione 3D e la sequenza per oggetto sono esclusi in questa modalità. Vedi [confronto e limiti](docs/verification.md#brim-supporti-e-torre-sul-nastro).

## Anteprima per resina SLA

Apri un modello, carica [resin.json](examples/planning/resin.json) nella finestra **Profilo JSON** e apri **Resina SLA**. Scegli uno strato a partire da 1 e premi **Calcola piano e maschera**. Dopo una modifica aggiorna la bozza e ripeti il calcolo. L’anteprima considera il solido orientato e lo centra sullo schermo. La simulazione FFF rimane separata.

```sh
cargo build --locked --release --example inspect
target/release/examples/inspect fixtures/cube.stl --profile examples/planning/resin.json --sla-plan > piano.json
target/release/examples/inspect fixtures/cube.stl --profile examples/planning/resin.json --sla-mask-layer 4 > strato-4.png
```

Il piano JSON riporta area, spessore, tempo di esposizione e di inclinazione per strato. Il profilo di esempio sul cubo da 8 × 8 × 2 mm produce 39 strati per un totale di 405 s, 0,128 ml di resina e 0,1408 g. Il costo è 0,004608 nella valuta del flacone. Per provare un'altra esposizione aggiungi ad esempio `--exposure-time 3`. La maschera è un PNG a 8 bit in scala di grigi alla risoluzione dello schermo.

| Impostazioni | Effetto |
|---|---|
| `initial_layer_height`, `layer_height` | Spessori in mm per il primo strato e i successivi. La griglia scarta la frazione finale incompleta |
| `initial_exposure_time`, `exposure_time`, `faded_layers` | Secondi iniziali per i primi tre strati, poi passaggio all’esposizione normale. Ogni tempo deve rientrare nei rispettivi limiti `min_` e `max_` |
| `area_fill`, `fast_tilt_time`, `slow_tilt_time` | Fino alla percentuale di schermo indicata si usa il tempo rapido, sopra si usa il tempo lento |
| `relative_correction`, `material_correction` | Fattori di scala di macchina e resina moltiplicati tra loro. Nelle liste storiche il primo valore vale per XY e il secondo per Z. I suffissi `_x`, `_y` e `_z` hanno precedenza sul rispettivo asse |
| `absolute_correction`, `elefant_foot_compensation`, `elefant_foot_min_width` | Offset in mm, poi riduzione progressiva della base con protezione dei dettagli sottili |
| `display_width`, `display_height`, `display_pixels_x`, `display_pixels_y` | Dimensioni in mm e in pixel. `display_orientation` accetta `portrait` o `landscape`. `display_mirror_x` e `display_mirror_y` specchiano la proiezione |
| `gamma_correction` | Da 0 a 1. Zero crea una maschera binaria, 1 conserva la copertura dei pixel |
| `bottle_volume`, `bottle_weight`, `material_density`, `bottle_cost` | Volume in ml, massa in kg, densità in g/ml e prezzo del flacone. Il piano segnala la differenza tra massa dichiarata e calcolata in grammi |
| Identificatori e dati del materiale | I nomi predefiniti valgono in assenza di identificatori. Il tipo, il colore, il produttore e `material_print_speed` descrivono il profilo. La velocità `slow` o `fast` determina `expUserProfile` |

Usa un profilo JSON piatto con `printer_technology` uguale a `SLA` oppure omessa. Il piano elenca le chiavi ignorate. L’archivio macchina è escluso. L’esportazione di una maschera serve per l’ispezione. Vedi [confronto e limiti](docs/verification.md#piano-sla-e-maschere).

### Base SLA

Il piano resina abilita la base per impostazione predefinita. Il profilo `resin.json` disattiva sia la base sia i supporti per isolare il modello. Con [resin-pad.json](examples/planning/resin-pad.json) si può esaminare la base sotto il pezzo e poi confrontarla con una cornice attorno al pezzo.

```sh
target/release/examples/inspect fixtures/cube.stl --sla-plan --profile examples/planning/resin-pad.json > base.json
target/release/examples/inspect fixtures/cube.stl --sla-mask-layer 1 --profile examples/planning/resin-pad.json --pad-around-object 1 --pad-around-object-everywhere 1 > cornice.png
```

| Chiave | Valore iniziale | Uso |
|---|---:|---|
| `pad_enable` | `true` | Attiva la base |
| `pad_wall_thickness` | 2 mm | Spessore del fondo e della parete. Determina il sollevamento del modello con base sottostante |
| `pad_wall_height` | 0 mm | Altezza aggiuntiva del bordo rialzato |
| `pad_wall_slope` | 90° | Inclinazione delle pareti tra 45° e 90° |
| `pad_brim_size` | 1,6 mm | Bordo esterno di almeno 0,1 mm, sufficiente per la pendenza scelta |
| `pad_max_merge_distance` | 50 mm | Distanza aggiuntiva usata per collegare più impronte |
| `pad_around_object` | `false` | Mantiene il pezzo a quota zero e ricava un’apertura nella base |
| `pad_around_object_everywhere` | `false` | Mantiene la cornice anche nelle zone prive di supporti |
| `pad_object_gap` | 1 mm | Spazio fra modello e cornice |
| `pad_object_connector_stride` | 10 mm | Passo dei connettori lungo il contorno |
| `pad_object_connector_width` | 0,5 mm | Larghezza di ciascun connettore |
| `pad_object_connector_penetration` | 0,3 mm | Penetrazione dei connettori nel pezzo |

Per ottenere una cornice senza supporti attiva entrambi i controlli `pad_around_object` e `pad_around_object_everywhere`. Con il solo primo controllo restano le zone unite ai piedi dei supporti. Una distanza, un passo o una larghezza dei connettori pari a zero disattivano i collegamenti. Nel JSON `model_mm3` e `pad_mm3` separano i volumi del pezzo e della base. Le intersezioni contano una volta sola. Per ciascuno strato `area_mm2` comprende entrambi e determina il tempo di inclinazione. Vedi [confronto e limiti](docs/verification.md#base-sla).

### Supporti SLA

Con [resin-support.json](examples/planning/resin-support.json) il cubo poggia su quattro pilastri collegati. I supporti sono attivi per impostazione predefinita. I profili di esempio del solido e della sola base li disattivano esplicitamente.

```sh
target/release/examples/inspect fixtures/cube.stl --sla-plan --profile examples/planning/resin-support.json > supporti.json
target/release/examples/inspect fixtures/cube.stl --sla-mask-layer 119 --profile examples/planning/resin-support.json > supporti.png
```

| Opzioni | Comportamento iniziale |
|---|---|
| `supports_enable`, `support_object_elevation` | Sollevamento di 5 mm sopra il piatto o la base. Con base attorno al pezzo il sollevamento è zero |
| `support_points_density_relative`, `support_points_minimal_distance` | Densità 100% e distanza minima di 1 mm tra i punti |
| `support_head_front_diameter`, `support_head_width`, `support_head_penetration` | Diametro della punta di 0,4 mm, tratto intermedio di 1 mm e penetrazione di 0,2 mm |
| `support_pillar_diameter`, `support_small_pillar_diameter_percent`, `support_pillar_widening_factor` | Pilastro da 1 mm, ridotto al 50% quando manca spazio. Il fattore di allargamento alla base è zero |
| `support_buildplate_only`, `support_base_safety_distance` | Appoggio consentito anche sul modello. Distanza del piede dal pezzo di 1 mm, con il valore speciale zero si usano 0,5 mm |
| `support_base_diameter`, `support_base_height` | Piede conico di diametro 4 mm e altezza 1 mm |
| `support_pillar_connection_mode`, `support_critical_angle` | Collegamenti a 45°. La modalità `dynamic` sceglie fra `zigzag` e `cross` in base alla distanza |
| `support_max_bridge_length`, `support_max_pillar_link_distance`, `support_max_bridges_on_pillar` | Limiti dell’anteprima di 15 mm per il tratto inclinato, 10 mm tra gli assi e tre pilastri vicini |

Il piano separa `support_mm2` per strato e `support_mm3` complessivi, al netto delle intersezioni con pezzo e base. Controlla in `supports` il numero di contatti, i pilastri appoggiati a terra, i diametri ridotti, i collegamenti e i candidati scartati. La disposizione è una stima deterministica. Un’isola può restare priva di sostegno. Vedi [prove e limiti](docs/verification.md#supporti-sla).

### Svuotamento SLA

[resin-hollow.json](examples/planning/resin-hollow.json) attiva la cavità e disattiva supporti e base per esaminare la sola parete. In questa prova la correzione verticale porta il cubo da 8 × 8 × 2 mm a 8 × 8 × 8 mm. Senza questa correzione il modello è troppo basso per la cavità.

```sh
target/release/examples/inspect fixtures/cube.stl --sla-plan --profile examples/planning/resin-hollow.json --relative-correction-z 4 > cavita.json
target/release/examples/inspect fixtures/cube.stl --sla-mask-layer 40 --profile examples/planning/resin-hollow.json --relative-correction-z 4 > cavita.png
```

| Opzione | Predefinito | Effetto |
|---|---:|---|
| `hollowing_enable` | `false` | Attiva la cavità prima del calcolo dei supporti |
| `hollowing_min_thickness` | 3 mm | Parete richiesta da 1 a 10 mm, compresi fondo e tetto |
| `hollowing_quality` | 0,5 | Da 0 a 1. Aumenta il campionamento delle pareti variabili e la precisione degli archi |
| `hollowing_closing_distance` | 2 mm | Da 0 a 10 mm. Esclude le zone strette e arrotonda gli spigoli interni |

Se manca spazio, il pezzo resta pieno e il piano mostra `hollowing.generated` uguale a `false`. `cavity_mm2` e `cavity_mm3` indicano l’area e il volume rimossi dal modello prima di aggiungere supporti e base. Un supporto interno occupa parte della cavità. Attivando `support_buildplate_only` si escludono gli appoggi sul pezzo.

**L’anteprima non aggiunge fori di drenaggio.** Le cavità chiuse possono intrappolare resina liquida. La stima del consumo copre la resina esposta. Vedi [confronto con OpenVDB e limiti](docs/verification.md#svuotamento-sla).

## Altezza variabile degli strati

In **Prepara** apri **Altezza variabile degli strati**. Scegli un valore fra 0 (dettagli fini) e 1 (velocità) e premi **Calcola profilo adattivo**. Il grafico mostra lo spessore in funzione della quota Z. Con **Leviga** puoi attenuare le variazioni usando un raggio da 1 a 10 punti. **Mantieni minimi** impedisce di aumentare gli spessori esistenti.

Per definire le quote a mano scegli **Crea profilo manuale** oppure **Modifica profilo**. Il pulsante **+** inserisce un punto fra due righe. Due punti alla stessa quota descrivono un cambio netto. Tra quote distinte lo spessore varia linearmente. Premi **Applica al modello**, poi **Affetta modello** per aggiornare l’anteprima. **Salva nuovo 3MF** conserva la curva applicata.

Per provare una parete inclinata e un cubo da 2 mm usa i modelli generati con `python3 scripts/fixtures.py fixtures`.

```sh
target/release/examples/inspect fixtures/slope.stl --adaptive-layer-height 0.25 --smooth-layer-height 3 --keep-min 1 --export-3mf slope-adaptive.3mf
target/release/examples/inspect slope-adaptive.3mf > slope.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --layer-height-profile '0;0.2;0.2;0.2;0.2;0.1;1;0.1;1;0.25;2;0.25' > steps.simulation.gcode
```

La sequenza contiene coppie di quota e spessore in millimetri. Sul cubo si ottengono un primo strato da 0,2 mm, otto da 0,1 mm e quattro da 0,25 mm. Con `--layer-height-profile off` puoi rimuovere una curva importata. Se la prima altezza o la quota finale del profilo sono incompatibili con il processo e la posa, la simulazione avvisa e usa gli intervalli Z disponibili o lo spessore nominale. Vedi [verifica delle quote Z](docs/verification.md#altezza-variabile-degli-strati).

### Intervalli Z e pennello

In **Altezza variabile degli strati** apri **Intervalli Z** e premi **Aggiungi intervallo**. Imposta i due estremi rispetto alla base del pezzo e lo spessore in millimetri. Seleziona **Pareti** per cambiare il numero di perimetri. Da **Aggiungi opzione** puoi cambiare anche larghezze, ordine e direzione delle pareti oppure scegliere densità, motivo e direzione del riempimento. Con **−** rimuovi il valore locale e ripristini quello del profilo. Conferma con **Applica intervalli**. Se hai già applicato una curva, questa determina gli spessori. Le impostazioni locali di pareti, riempimento, superfici, velocità e flusso restano valide. Per tornare agli spessori degli intervalli, usa **Rimuovi profilo**.

Per disegnare la curva apri una bozza manuale o adattiva. Regola ampiezza e intensità del pennello, poi trascina sul grafico. Il tasto sinistro riduce lo spessore, il destro lo aumenta. Con **Maiusc** premuto, il sinistro ripristina lo spessore nominale e il destro leviga la curva. Il primo strato rimane fisso. Il pennello ignora i tratti centrati dentro o immediatamente a ridosso di un intervallo. Applica la bozza prima di affettare o salvare il 3MF.

Sul cubo alto 2 mm il primo comando usa due pareti e strati da 0,1 mm fra Z 0,4 e 1,2 mm. Il secondo riduce lo spessore attorno a Z 1 mm su un altro esemplare.

```sh
target/release/examples/inspect fixtures/cube.stl --layer-range '0.4,1.2,0.1,wall_loops=2,inner_wall_line_width=110%' --export-3mf intervalli.3mf
target/release/examples/inspect fixtures/cube.stl --height-brush 'decrease,1,2,0.03' --export-3mf pennello.3mf
```

Per rinforzare solo la parte centrale del cubo, usa il 30% di Gyroid da 0,4 a 1,2 mm e lascia il resto vuoto. Il 3MF conserva le opzioni locali. Quando lo riapri, indica anche il profilo generale per lasciare visibili i quattro strati con riempimento.

```sh
target/release/examples/inspect fixtures/cube.stl --layer-range '0.4,1.2,0.2,sparse_infill_density=30%,sparse_infill_pattern=gyroid,sparse_infill_line_width=110%' --export-3mf rinforzo.3mf
target/release/examples/inspect rinforzo.3mf --sparse-infill-density 0% --top-shell-layers 0 --bottom-shell-layers 0 > rinforzo.gcode
```

In **Aggiungi opzione → Velocità e flusso** puoi rallentare la parete esterna solo in corrispondenza di un dettaglio. Questo esempio imposta 27 mm/s e il 10% di flusso in più tra 0,4 e 1,2 mm. Sul cubo cambiano i quattro strati che terminano a Z 0,6, 0,8, 1,0 e 1,2 mm. Dal successivo la parete torna a 40 mm/s e al flusso normale. Il 3MF conserva le modifiche locali. Ricarica anche il profilo generale, che abilita i rapporti di flusso aggiuntivi.

```sh
printf '%s\n' '{"outer_wall_speed":40,"set_other_flow_ratios":1,"slow_down_for_layer_cooling":0}' > parete.json
target/release/examples/inspect fixtures/cube.stl --profile parete.json --layer-range '0.4,1.2,0.2,outer_wall_speed=27,outer_wall_flow_ratio=1.1' --export-3mf parete.3mf
target/release/examples/inspect parete.3mf --profile parete.json > parete.gcode
```

In **Aggiungi opzione → Superfici e stiratura** puoi cambiare anche la finitura di un dettaglio. Sul cubo alto 2 mm, questo esempio orienta il fondo a 45° con densità 85%. Negli ultimi 0,4 mm dimezza lo spessore degli strati e riempie la superficie superiore con anelli dall’esterno verso il centro. La stiratura si applica solo all’ultimo dei 12 strati.

```sh
printf '%s\n' '{"sparse_infill_density":"25%","top_shell_layers":3,"bottom_shell_layers":3,"ironing_type":"no ironing","min_layer_height":0.07}' > facce.json
target/release/examples/inspect fixtures/cube.stl --profile facce.json --layer-range '0,0.4,0.2,bottom_layer_direction=45,bottom_surface_density=85%' --layer-range '1.6,2,0.1,top_surface_pattern=concentric,top_surface_fill_order=inward,ironing_type=topmost,ironing_spacing=0.15,ironing_flow=10%' --export-3mf facce.3mf
target/release/examples/inspect facce.3mf --profile facce.json > facce.gcode
```

Per collegare gli anelli del tetto in una spirale scegli **Spirale a rientrare**. Con `inward` la testina parte dal bordo. Con `outward` o `default` parte dal centro. Al 100% il motore varia la larghezza vicino al centro anche con pareti Classic. Al 55% mantiene la larghezza costante e distanzia gli anelli. [Confronto con OrcaSlicer](docs/verification.md#spiral-inset) e [prove su cilindri e cornici](docs/verification.md#spiral-inset-su-cilindri-e-cornici).

```sh
printf '%s\n' '{"wall_loops":2,"top_surface_pattern":"spiralinset","top_surface_density":"55%","top_surface_fill_order":"outward"}' > spirale.json
target/release/examples/inspect fixtures/cube.stl --profile spirale.json > spirale.gcode
```

Ripeti `--layer-range` per aggiungere intervalli. Con `--layer-range off` elimini quelli letti fino a quel punto. Per il pennello usa `increase`, `decrease`, `restore` o `smooth`, seguiti da quota, ampiezza (1,5–10 mm) e intensità (0,0001–1 mm). I tratti si applicano nell’ordine indicato, dopo l’eventuale calcolo adattivo e la levigatura globale. Consulta [opzioni e limiti](docs/parity.md#intervalli-z-e-pennello) e [confronto con OrcaSlicer](docs/verification.md#intervalli-z-e-pennello).

## Salvare un modello 3MF

Dopo aver dipinto le giunzioni o i filamenti, oppure modificato la posa, in **Esporta** indica un nuovo percorso con estensione `.3mf` e premi **Salva nuovo 3MF**. Puoi salvare anche prima dello slicing. Se ci sono modifiche in sospeso ai volumi, premi prima **Applica e mostra sul modello** in **Giunzione precisa**. Il salvataggio conserva l’anteprima corrente e non sovrascrive i file esistenti.

Da riga di comando puoi dipingere un tratto diagonale sul lato anteriore del cubo, aggiungere una giunzione sul retro per la metà superiore e ruotare il pezzo di −40° sul piatto.

```sh
target/release/examples/paint fixtures/cube.stl --enforce=13,0,15,2,0.5,1,2 --export-3mf=cube-painted.3mf
target/release/examples/inspect cube-painted.3mf --instance-rotation=-40 --position-x=86 --position-y=86 --seam-center=13,17,1,15,19,2 --export-3mf=seams-export.3mf
target/release/examples/inspect seams-export.3mf --profile examples/seams.json > seams-export.simulation.gcode
```

Con `--export-3mf` il comando scrive soltanto il modello e termina. Il 3MF contiene la mesh di origine, la posa, il profilo di altezza variabile, i colori, le giunzioni dipinte e i volumi applicati in ordine di priorità. Per ottenere gli stessi percorsi dopo la riapertura, carica separatamente lo stesso profilo. Le compensazioni dimensionali e il ritiro del materiale si applicano allo slicing.

L’esportazione crea un nuovo archivio. Preset di stampa, comandi macchina, anteprime e altri dati del progetto di origine restano esclusi. Un lettore che ignora i ruoli delle parti di OrcaSlicer può mostrare i volumi di giunzione e di supporto come solidi. Controlla la geometria nell’anteprima dello slicer di destinazione.

Vedi [come sono scritti i componenti](docs/parity.md#esportazione-3mf) e [le prove di riapertura](docs/verification.md#esportazione-3mf).

## Piatto e zone escluse

Da **Profilo JSON…** carica [bed.json](examples/bed.json) e applica la bozza. Il piatto misura 200 × 200 mm con origine centrale, ha un angolo smussato in alto a destra e una zona esclusa in rosso in basso a sinistra. La griglia segue le coordinate macchina ogni 10 mm. **Centra sul piatto** allinea il centro dell’ingombro XY del pezzo al centro dell’ingombro del piatto, tenendo conto di rotazioni e ritiro. Per evitare un ostacolo regola X e Y. Il posizionamento di un 3MF si conserva finché non lo modifichi.

Per provare il taglio del brim al bordo della zona esclusa con il cubo da 8 mm, esegui

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/bed.json --position-x=-87 --position-y=-100 > bed.simulation.gcode
```

Con X = −89 mm il cubo entra nella zona esclusa e lo slicing si interrompe. Gli spostamenti senza estrusione possono attraversare la zona rossa. Il simulatore non verifica l’ingombro fisico della testa.

Nel profilo JSON puoi scrivere i vertici come elenco di stringhe, per esempio `["-50x-50","50x-50","50x50","-50x50"]`, oppure come stringa separata da virgole. Usa un poligono semplice per il piatto. Per `bed_exclude_area` puoi anche collegare più contorni con un tratto percorso nei due sensi. Per lasciare libera la parte centrale di una cornice percorri il contorno interno in senso opposto a quello esterno. Il primo punto può essere ripetuto in chiusura. Sono ammessi fino a 1024 vertici, coordinate comprese tra −1000 e 1000 mm e un ingombro del piatto fino a 1000 mm per asse XY. Per il solo contorno di un piatto a nastro il limite su Y sale a 2000 mm. Per togliere la zona esclusa usa `["0x0"]` o un elenco vuoto. Vedi [verifica delle posizioni](docs/verification.md#piatto-e-zone-escluse).

### Rilevamento degli avvolgimenti e ingombro della torre

Con `enable_wrapping_detection` attivo, il contorno azzurro di `wrapping_exclude_area` riserva spazio alla testina. L’inviluppo convesso del modello può toccare il contorno. Se entra all’interno della zona, la simulazione si interrompe anche con una posizione manuale. `head_wrap_detect_zone` rimane il campo che determina il valore di `in_head_wrap_detect_zone` negli script.

Per provare **Disponi con margine** e visualizzare la torre, inserisci questi valori nel profilo JSON e prepara il cubo.

```json
{
  "enable_wrapping_detection": true,
  "wrapping_exclude_area": ["95x95","125x95","125x125","95x125"],
  "enable_prime_tower": true,
  "wipe_tower_wall_type": "rectangle",
  "wipe_tower_x": [30],
  "wipe_tower_y": [40],
  "prime_tower_width": 35,
  "prime_tower_brim_width": 3,
  "wipe_tower_rotation_angle": 15
}
```

Per eseguire lo stesso controllo da terminale salva il JSON in `torre.json` e usa

```sh
target/release/examples/inspect fixtures/cube.stl --profile torre.json --arrange 1 > torre.simulation.gcode
```

In anteprima apri **Ingombro stimato della torre**. In viola vedi il primo strato stimato, in rosso il bordo quando è segnalato un conflitto. Le coordinate indicano l’angolo anteriore sinistro prima della rotazione. `prime_tower_brim_width` a −1 calcola il bordo dall’altezza del modello. Con un solo filamento la torre abilitata compare per il rilevamento degli avvolgimenti o per `timelapse_type` a 1. La stima del dislivello mostra quanto potrebbe scendere la testa verso una torre più bassa. La simulazione non genera percorsi di spurgo. Vedi [verifiche e limiti](docs/verification.md#aree-del-piatto-e-ingombro-della-torre).

### Area dell’estrusore e disposizione

Carica [reach.json](examples/reach.json) e applica il profilo **prima** di aprire un STL. Il contorno verde indica l’area dell’estrusore. In questo esempio il centro utile è (80, 90) mm. **Centra sul piatto** usa il centro del rettangolo che racchiude il pezzo. **Disponi con margine** considera anche lo spazio per i supporti. Su un pezzo asimmetrico la posizione può cambiare leggermente. Se la posizione richiesta occupa la zona di rilevamento attiva, **Disponi con margine** cerca una posizione vicina lungo i lati o agli angoli della zona. Il controllo finale avviene durante lo slicing.

```sh
target/release/examples/inspect fixtures/bracket.stl --profile examples/reach.json --arrange=1 > reach.simulation.gcode
target/release/examples/inspect fixtures/bracket.stl --profile examples/reach.json --center-on-bed > centered.simulation.gcode
```

| Chiave | Comportamento |
|---|---|
| `extruder_printable_area` | Un poligono in mm, ad esempio `["10x15,150x15,150x165,10x165"]`. L’area utile è l’intersezione con il piatto. Senza poligono si usa il piatto intero. |
| `extruder_printable_height` | Altezza massima dell’estrusore fino a 1000 mm. Con 0 o `null` resta solo il limite fisico del piatto. |
| `extruder_offset` | Scostamento XY dell’ugello rispetto al carrello, ad esempio `["3.25x-1.5"]`. Il G-code sottrae queste coordinate da X e Y. Il modello in anteprima resta nella posizione scelta. |
| `preferred_orientation` | Rotazione Z iniziale della geometria STL da −360 a 360 gradi, modificabile con **Rotazione Z dei prossimi STL**. Il modello già aperto e le rotazioni salvate nei progetti 3MF restano invariati. |

Con un solo estrusore, una deposizione fuori dal contorno verde o oltre l’altezza dell’estrusore genera un avviso e permette di esaminare la simulazione. Restano vincolanti il piatto, la sua altezza, la zona esclusa e i volumi di collisione. Se una spirale di sollevamento esce dall’area utile, il movimento passa al sollevamento verticale.

### Aspetto del piatto

1. Apri **Profilo JSON**, inserisci il percorso di [desk.json](examples/plates/desk.json) e scegli **Carica**. Lascia il file nella stessa cartella di `desk.stl` e `desk.svg`.
2. Scegli **Applica bozza alla simulazione**. In **Piatto → Aspetto del piatto** controlla i percorsi passando sui nomi e scegli **Carica risorse**.
3. Usa **Nascondi** o **Mostra** per confrontare la vista con la griglia. Dopo una modifica ai file usa **Ricarica**. Questi comandi mantengono lo slicing già calcolato.

In **Modifica percorsi nel profilo** puoi impostare `bed_custom_model` su uno STL e `bed_custom_texture` su un PNG o SVG. Inserisci il percorso come stringa JSON, aggiorna e applica la bozza. I percorsi relativi partono dalla cartella del profilo caricato o dalla cartella di lavoro per una nuova bozza. Una stringa vuota ripristina la risorsa corrispondente del modello della stampante se il catalogo locale la specifica. Le risorse del produttore devono stare nella sua cartella accanto al catalogo, come nella distribuzione OrcaSlicer.

L’origine dello STL corrisponde al centro del piatto, con una correzione per i modelli `bbl-3dp-`. Il lato superiore della texture corrisponde a Y massimo. Se una risorsa manca, la griglia e l’altra risorsa restano disponibili. Il modello decorativo è escluso dal taglio e dalle collisioni. I percorsi personalizzati possono comparire nel blocco di configurazione esportato. Per ometterlo usa `gcode_skip_config_block`. Vedi [verifiche e limiti](docs/verification.md#risorse-del-piatto).

### Sondaggio adattivo del piatto

Apri **Sondaggio adattivo** o applica [bed_mesh.json](examples/bed_mesh.json), prepara la stampa e attiva **Sondaggio** in anteprima. I punti azzurri mostrano la griglia calcolata per il primo strato. Il rosso segnala un rettangolo che supera il bordo del piatto o tocca una zona esclusa. Verifica i limiti della sonda prima di usare i risultati. La simulazione scrive solo commenti e lascia invariati i movimenti.

```sh
target/release/examples/inspect fixtures/cube.stl --center-on-bed --profile examples/bed_mesh.json > mesh.simulation.gcode
```

| Chiave | Significato in mm |
|---|---|
| `bed_mesh_min`, `bed_mesh_max` | Limiti XY della sonda, per esempio `"5,5"` e `"195,195"`. Senza limiti espliciti valgono −99 999 e +99 999 su entrambi gli assi. |
| `bed_mesh_probe_distance` | Distanza massima fra punti su X e Y. Il valore predefinito è `"50,50"`. Un passo fra 0 e 1 viene portato a 1. |
| `adaptive_bed_mesh_margin` | Margine per lato prima del ritaglio. Vale 0 se omesso. Un valore negativo restringe la griglia. |

Sul cubo dell’esempio, con il piatto predefinito da 220 mm e zero anelli di skirt, il rettangolo va da (100, 100) a (120, 120) mm e contiene 6 × 5 punti. Con altezza dello skirt positiva anche la sua distanza entra nel calcolo. Imposta `skirt_height` a 0 per escluderla.

### Volumi di collisione

In **Profilo JSON…** carica [collision.json](examples/collision.json), applica la bozza e importa `fixtures/islands.stl`. Imposta X e Y a 0 mm. Il contorno arancione mostra l’ostacolo. Dopo lo slicing attiva la visualizzazione degli spostamenti. Tra le due isole l’ugello devia negli strati 3, 4 e 5. All’inizio del sesto sale a 1,2 mm prima di attraversare la zona libera sopra l’ostacolo.

```sh
target/release/examples/inspect fixtures/islands.stl --profile examples/collision.json > collision.simulation.gcode
```

Per ogni volume indica il poligono XY come per il piatto. Per limitarne l’altezza anteponi l’intervallo Z in mm e un punto e virgola. Per esempio `0.5..1.1;18.5x14,19.5x14,19.5x24,18.5x24` vale da 0,5 a 1,1 mm inclusi. Puoi omettere il limite inferiore o superiore. Senza intervallo si usa tutta l’altezza del piatto. Separa più volumi con `|` o un ritorno a capo. Nella shell racchiudi l’intero valore fra apici.

I volumi limitano modello, deposizione e spostamenti. Il controllo si aggiunge alla zona esclusa del piatto, che resta attraversabile senza estrusione. Il simulatore interrompe il lavoro se il modello interseca un volume, se non trova una deviazione o se rileva un contatto nei movimenti esportati. La verifica riguarda la traiettoria dell’ugello e non certifica la sicurezza meccanica della stampante. Vedi [misure e limiti](docs/verification.md#volumi-di-collisione).

## Impostazioni

Il motore elabora una mesh chiusa e orientata da uno STL ASCII o binario oppure da un 3MF. Prova anche `bracket.stl`, `slope.stl` e `nested.stl` per sezioni concave, sezioni che variano con la quota e isole dentro i fori.

| Opzione di inspect | Valori | Predefinito locale |
|---|---|---|
| `--printable-area` | Vertici XY in mm, ad esempio `-50x-50,50x-50,50x50,-50x50` | 220 × 220 mm da (0, 0) |
| `--printable-height` | Altezza massima in mm, compreso il raft. Zero usa il limite superiore di 214700 mm, restano al massimo 5000 strati | 250 mm |
| `--bed-exclude-area` | Poligono XY riservato, stesso formato del piatto | Nessuna esclusione |
| `--bed-exclude-volumes` | Una stringa con i volumi comuni | Stringa vuota |
| `--bed-exclude-volume-mode` | `shared`, `toolhead_offset` o `per_extruder` | `shared` |
| `--extruder-bed-exclude-volumes` | Volumi usati in `per_extruder`. Nel JSON anche un elenco con una sola stringa | Stringa vuota |
| `--position-x`, `--position-y` | Traslazione in mm dopo le rotazioni e la compensazione del materiale | Posizione 3MF o 0 mm |
| `--center-on-bed` | Centra il pezzo nell’area utile. Incompatibile con la posizione esplicita e con `--arrange=1` | Disattivato |
| `--orient` | 0 conserva le rotazioni, 1 sceglie la base, `area` o `volume` stimano i supporti come nell’app. Per un solo modello FDM. Se attivo esclude le rotazioni manuali e precede la disposizione | 0 |
| `--arrange` | 1 dispone il pezzo con margine intorno a `best_object_pos`, al centro per impostazione predefinita, senza cambiare orientamento. 0 conserva la posizione | 0 |
| `--rotate-x`, `--rotate-y`, `--rotate` | Rotazione della geometria sugli assi X, Y, Z in gradi. Un valore esplicito di `--rotate` sostituisce `preferred_orientation` | Per STL 0° o valore del profilo su Z |
| `--instance-rotation` | Rotazione della parte sul piatto, in gradi intorno a Z | Angolo 3MF o 0° |
| `--align-infill-direction-to-model` | 0 o 1, segue la rotazione sul piatto | 0 |
| `--wall-generator` | `arachne`, `classic` | `arachne` |
| `--walls` | 1–10 | 1 |
| `--outer-wall-line-width`, `--inner-wall-line-width` | mm o % dell'ugello, 0 eredita la larghezza generale | 0,40 mm effettivi |
| `--min-feature-size`, `--min-bead-width` | % dell'ugello | 25%, 85% |
| `--wall-transition-length` | Lunghezza della transizione in % del diametro dell’ugello, da 0 a 500 | 100% |
| `--wall-transition-angle` | Angolo limite tra i lati in gradi, da 1 a 59 | 10° |
| `--min-length-factor` | 0–25, multiplo del passo minimo per le pareti aperte Arachne | 0,5 |
| `--detect-thin-wall` | 0 o 1, per Classic | 0 |
| `--seam-position` | `aligned`, `aligned_back`, `nearest`, `back`, `random` | `aligned` |
| `--seam-left`, `--seam-center`, `--seam-right` | Volume in coordinate del modello, `xmin,ymin,zmin,xmax,ymax,zmax` in mm. Ripetibili | Nessun volume |
| `--seam-enforced`, `--seam-blocked`, `--seam-neutral` | Zone di preferenza in coordinate del modello, stesso formato dei volumi precisi | Nessuna zona |
| `--paint-color` | JSON delle facce da aggiornare, con indice da zero e numero del filamento da 1 a 32 | Conserva i colori del modello |
| `--export-3mf` | Percorso di un nuovo 3MF con geometria, colori e annotazioni per giunzioni, supporti e superficie ruvida | Nessuna esportazione 3MF |
| `--seam-paint` | File JSON di pittura associato al modello di origine | Pittura 3MF se presente |
| `--seam-gap` | mm o % dell'ugello | 10% |
| `--gap-fill` | 0 o 1, interruttore locale | 1 |
| `--gap-fill-target` | `nowhere`, `topbottom`, `everywhere` per le superfici solide | `nowhere` |
| `--density` | 0–100 % | 100 |
| `--pattern` | `rectilinear`, `alignedrectilinear`, `crosshatch`, `zigzag`, `crosszag`, `lockedzag`, `line`, `grid`, `triangles`, `tri-hexagon`, `cubic`, `quartercubic`, `adaptivecubic`, `supportcubic`, `lightning`, `honeycomb`, `3dhoneycomb`, `lateral-honeycomb`, `lateral-lattice`, `gyroid`, `tpmsd`, `tpmsfk`, `concentric`, `hilbertcurve`, `archimedeanchords`, `octagramspiral` | `rectilinear` |
| `--angle` | 0–180° | 0° |
| `--top`, `--bottom` | 0–2.147.483.647 per lato | 3 per lato |

Puoi impostare separatamente il numero di strati solidi superiori e inferiori anche nell’app. Per riempire dal basso un modello fino a 999 strati, come nei profili HueForge, usa `--bottom 999 --top 0 --density 0`. Il motore considera solo gli strati presenti nel modello, fino al limite di 5.000 strati fisici. Le due superfici possono sovrapporsi senza raddoppiare il riempimento. Vedi [confronto con OrcaSlicer](docs/verification.md#strati-solidi-profondi-e-limiti-dei-preset).

Il generatore adattivo recupera le nervature sottili con un percorso mediano. Su `slot.stl` assorbe lo spazio residuo in due passate da 0,55 mm. Classic mantiene la larghezza nominale e, con densità positiva, aggiunge una passata centrale fino alle due estremità dell’interstizio. Sulle [nervature rastremate](docs/verification.md#interstizi-classic-nelle-nervature-rastremate) Classic varia la larghezza della linea centrale e la interrompe dove trova spazio un’altra parete. Se `detect_narrow_internal_solid_infill` è attivo, il [solido interno](docs/verification.md#solido-interno-nelle-nervature-rastremate) può seguire la punta con anelli a larghezza variabile e mantenere le passate parallele nella parte larga. Il filtro `--filter-out-gap-fill` esclude i percorsi più corti della soglia in mm negli interstizi Classic e sulle superfici solide. Gli interstizi fra pareti sono indipendenti dalla selezione delle superfici con `--gap-fill-target`. Per individuare gli interstizi nelle superfici, il motore sottrae l'impronta di ogni passata con la larghezza effettiva del cordone. Elimina i frammenti di interstizio con spostamento inferiore a 0,001 mm su entrambi gli assi. Con densità zero rimangono pareti e superfici richieste. Al 100% tutti gli strati sono pieni.

Su una [nervatura a T o a croce](docs/verification.md#incroci-sottili-con-arachne) con bracci ortogonali da un solo cordone, Arachne calcola il raccordo fra i bracci. La traversa e lo stelo di una T possono avere spessori diversi. Per una croce il calcolo richiede quattro bracci dello stesso spessore. Se al centro entrano due cordoni, il motore può tracciare un [piccolo anello](docs/verification.md#anello-al-centro-di-una-croce-arachne). La lunghezza della transizione e il filtro decidono dove iniziano le due passate e se mantenerle.

Con tre pareti richieste per lato e riempimento allo 0%, nella [cornice da 2 mm](docs/verification.md#interstizi-e-parete-centrale-nelle-cornici) di `hole.stl` la terza coppia di pareti si sovrapporrebbe. Classic inserisce una linea di interstizio chiusa fra le due coppie già presenti. Arachne traccia una parete centrale che si divide agli angoli. Per confrontare i due percorsi puoi generare le simulazioni seguenti.

```sh
for modo in classic arachne
do
  target/release/examples/inspect fixtures/hole.stl --wall-generator "$modo" --wall-loops 3 --sparse-infill-density 0% --top-shell-layers 0 --bottom-shell-layers 0 --seam-gap 0% > "cornice-$modo.simulation.gcode"
done
```

Per controllare le pareti interne di un foro quadrato, prova `fixtures/hole.stl` con due perimetri. In Classic, con `wall_sequence` impostato su `inner wall/outer wall`, la stampa inizia dal foro. Invertendo l’ordine, comincia dal contorno esterno. In Arachne i raccordi interni delle cornici rettangolari allineate agli assi seguono i punti di transizione della larghezza. Puoi provare larghezze diverse solo fra due quote.

```sh
target/release/examples/inspect fixtures/hole.stl --wall-generator arachne --wall-loops 1 --sparse-infill-density 0% --top-shell-layers 0 --bottom-shell-layers 0 --seam-gap 0% --layer-range '0.2,1.4,0.15,wall_loops=2,outer_wall_line_width=0.46,inner_wall_line_width=0.42' > foro.simulation.gcode
```

Il [confronto con OrcaSlicer](docs/verification.md#pareti-interne-e-giunzioni-dei-fori-rettangolari) distingue la corrispondenza delle larghezze da quella degli estremi XY in ordine di stampa.

Su una cornice rettangolare come `hole.stl`, con Arachne e `detect_narrow_internal_solid_infill` attivo, [il cordone centrale si divide negli angoli](docs/verification.md#riempimento-a-tre-linee-intorno-ai-fori). Con tre linee sui lati, le due adiacenti alle pareti conservano la larghezza nominale. Negli angoli più ampi il motore aggiunge una breve passata dove rimane spazio fra i due rami.

Su una nervatura Arachne a cordone singolo puoi controllare [il verso delle passate e i ritorni](docs/verification.md#verso-delle-pareti-aperte-e-ritorni-fra-strati). Con `detect_overhang_wall` attivo, la nervatura orizzontale di `rib.stl` parte da sinistra sul primo strato e da destra sui successivi. Disattivando il rilevamento, parte sempre da sinistra. Se un’estremità sporge nel vuoto, con il rilevamento attivo la passata inizia dal lato appoggiato.

Su una nervatura rastremata a lati diritti, Arachne adatta il numero di cordoni allo spessore e ai giri richiesti con `wall_loops`. Con tre giri, per esempio, la sezione può passare da uno a sei cordoni. Per ripartire la variazione di larghezza su più linee interne, aumenta `wall_distribution_count`. Sopra `wall_transition_angle` il motore usa lo spessore massimo per calcolare i contorni dei cunei ripidi. Nei punti in cui un cordone si divide in due, `wall_maximum_resolution` e `wall_maximum_deviation` regolano la semplificazione del raccordo prima del calcolo del flusso. Vedi il [confronto su 158 configurazioni](docs/verification.md#nervature-rastremate-con-più-pareti) e le [prove di risoluzione e spessore](docs/verification.md#raccordi-e-posizionamento-delle-nervature).

Con un solo giro, `transition.stl` lascia una piccola zona da riempire all’estremità larga. Con due giri di parete, la nervatura inizia con una linea esterna, si divide in due linee e aggiunge una linea interna verso l’estremità larga. Per vedere come cambia il punto d’ingresso, modifica **Transizione (%)** nell’app o genera due simulazioni.

```sh
target/release/examples/inspect fixtures/transition.stl --walls 2 --wall-transition-length 50% > short.simulation.gcode
target/release/examples/inspect fixtures/transition.stl --walls 2 --wall-transition-length 200% > long.simulation.gcode
```

La transizione al 200% ritarda di 0,51 mm l’inizio della terza linea rispetto a quella al 50% con le impostazioni di partenza. Vedi [confronto su 41 casi](docs/verification.md#nervature-rastremate).

Con **Transizione (%)** a zero, le due estremità del raccordo coincidono sull’asse della nervatura. Possono restare due passate ravvicinate sulla punta. L’orientamento sul piatto influisce sul percorso, come in OrcaSlicer 2.5.4. Controlla l’anteprima delle larghezze prima di stampare. Vedi le [prove con transizione a zero](docs/verification.md#transizione-arachne-a-zero).

Per vedere dove si divide una parete, prova una nervatura lunga 20 mm che si allarga da 1,65 a 2,35 mm lungo X, con tre giri, larghezza 0,4 mm, strati da 0,2 mm e transizione a zero. Nel [confronto con OrcaSlicer](docs/verification.md#biforcazioni-sulla-griglia-arachne) il terzo giro inizia a 13,47 mm dall’estremità stretta. Ruotando il pezzo, il rilevamento degli sbalzi può cambiare la larghezza in ingresso alla biforcazione dal secondo strato.

Quando le pareti interne si toccano, il riempimento può separarsi in due zone. In anteprima, controlla il secondo strato di una nervatura da 0,28 a 2,35 mm lunga 20 mm con due giri di parete e ugello da 0,4 mm. Una linea copre la zona stretta e un anello segue il bordo della zona larga. Vedi il [confronto dei riempimenti](docs/verification.md#riempimento-fra-pareti-a-transizione-zero).

Per una cornice rettangolare sottile Arachne può tracciare un’unica parete continua. Sugli angoli adatta la larghezza allo spazio fra il bordo esterno e lo spigolo del foro. Prova `fixtures/thin-wall.stl` con [seams.json](examples/seams.json). Il [confronto su 200 cornici](docs/verification.md#cornici-a-parete-singola) misura separatamente la posizione della giunzione e la quantità di filamento.

Con `wall_loops=1` Arachne può tracciare due perimetri distinti, uno sul bordo esterno e uno attorno al foro. Nelle [cornici sottili](docs/verification.md#angoli-delle-cornici-sottili) con lati paralleli agli assi i due cordoni si allargano sui rettilinei e lasciano spazio al riempimento negli angoli più ampi. La soglia dipende anche da `wall_transition_length`. Aumentando lo spessore della cornice si ottiene una fascia continua di riempimento.

Con Arachne e `detect_narrow_internal_solid_infill` attivo, il solido interno di una cornice rettangolare stretta può dividersi agli angoli. Il calcolo usa il raccordo dell’ultima parete attorno al foro. Su `hole.stl` con [flow.json](examples/flow.json), al secondo strato la linea da 0,529 mm si divide in due rami che arrivano a 0,450 mm. Disattiva il rilevamento per confrontare le passate rettilinee. La [prova su 39 cornici](docs/verification.md#solido-interno-attorno-ai-fori) misura anche le differenze di flusso.

Sulla staffa a L, le pareti interne Arachne seguono il raccordo dell’angolo rientrante. Le righe del fondo girano lungo il bordo interno. Con [material.json](examples/material.json), al secondo strato il braccio orizzontale usa cinque anelli concentrici e il verticale mantiene le passate lunghe. Confronta i due percorsi disattivando il rilevamento dei tratti stretti.

```sh
cargo run --release --example inspect -- fixtures/bracket.stl --profile examples/material.json
cargo run --release --example inspect -- fixtures/bracket.stl --profile examples/material.json --detect-narrow-internal-solid-infill=0
```

Se accanto al braccio rimane una striscia di solido interno larga almeno un quarto del diametro dell’ugello e meno di un passo, il motore può aggiungere una linea lungo la spalla. Con ugello da 0,4 mm e strati da 0,2 mm, una striscia da 0,194 mm riceve una linea da 0,383 mm. La linea ha il ruolo **Solido interno** e dipende da `detect_narrow_internal_solid_infill`. Il [confronto su 104 sezioni](docs/verification.md#strisce-lungo-le-spalle) misura anche le larghezze per cui questa linea deve mancare.

Quando entrambi i bracci di una L o di una T sono stretti, il solido può passare da una a tre linee. Con due pareti da 0,4 mm e strati da 0,2 mm, su un braccio da 2,80 mm rimane spazio per due linee da 0,4 mm e una centrale da circa 0,615 mm. Il [confronto con OrcaSlicer](docs/verification.md#bracci-da-una-a-tre-passate) verifica le transizioni anche con il riempimento a 45°.

Il motore segue i raccordi della T anche quando i due bracci laterali usano anelli concentrici. Sulla T da 3,2 mm, con il profilo della [prova su 52 larghezze](docs/verification.md#righe-lungo-lo-stelo-della-t), attraverso lo stelo passano cinque linee lunghe al secondo strato. Le dimensioni dei raccordi possono cambiare il numero di linee.

La [prova su 34 sezioni a L e a T](docs/verification.md#sezioni-a-l-e-a-t) confronta posizione e larghezza delle righe esposte, oltre al consumo di filamento per strato e ruolo.

Con Arachne, **Fattore lunghezza** (`min_length_factor`) filtra le linee aperte delle nervature e degli interstizi fra pareti. Il primo e l'ultimo strato del modello mantengono il fattore 0,5. Su `short-ribs.stl` con fattore 4 restano quattro nervature su nove negli strati intermedi. Gli anelli chiusi restano interi.

## Superficie ruvida

Per usare più trame sullo stesso oggetto puoi [modificare la rugosità per volume o per altezza](#rugosità-locale).

In **Superficie ruvida (Fuzzy skin)** puoi scegliere le pareti e il motivo. Per provare le onde, apri `fixtures/cube.stl` e applica [fuzzy.json](examples/fuzzy.json). Il primo strato resta liscio. Dal secondo strato compaiono 12 onde lungo il contorno. La fase avanza di un quarto di periodo ogni due strati, contando anche il primo.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/fuzzy.json > ripple.simulation.gcode
target/release/examples/inspect fixtures/hole.stl --fuzzy-skin hole --fuzzy-skin-noise-type perlin --fuzzy-skin-mode combined > hole.simulation.gcode
```

| Chiave del profilo | Valori |
|---|---|
| `fuzzy_skin` | `disabled_fuzzy` per disattivare anche le aree dipinte, `none` per le sole zone dipinte, `external` per il contorno, `hole` per i fori, `all` per entrambi, `allwalls` per includere i giri interni |
| `fuzzy_skin_first_layer` | Include il primo strato, disattivato di norma |
| `fuzzy_skin_mode` | `displacement` sposta i punti, `extrusion` varia la larghezza, `combined` varia entrambe. I perimetri chiusi Classic e il motivo ondulato usano lo spostamento |
| `fuzzy_skin_thickness`, `fuzzy_skin_point_distance` | Ampiezza da 0 a 2 mm e passo medio da 0,01 a 5 mm. Predefiniti 0,2 e 0,3 mm. Sotto 0,001 mm di ampiezza la texture è inattiva |
| `fuzzy_skin_noise_type` | `classic` casuale, `perlin`, `billow`, `ridgedmulti`, `voronoi`, `ripple` ondulato |
| `fuzzy_skin_scale`, `fuzzy_skin_octaves`, `fuzzy_skin_persistence` | Scala da 0,1 a 500 mm, da 1 a 10 ottave, persistenza da 0,01 a 1. Voronoi usa solo la scala. Ridged Multi usa scala e ottave |
| `fuzzy_skin_ripples_per_layer`, `fuzzy_skin_ripple_offset`, `fuzzy_skin_layers_between_ripple_offset` | Onde per giro, sfasamento da 0 a 100% e strati per fase. Predefiniti 15, 50% e 1 |

Per dare aderenza soltanto a una parte del modello, in **Prepara** apri **Dipingi il modello** → **Superficie ruvida** e scegli **Usa solo le zone dipinte**. Trascina il pennello sulla parete e usa il tasto destro per cancellare. Puoi dipingere anche dentro un foro. Il salvataggio in 3MF conserva il disegno. Quando riapri la mesh, scegli **Solo zone dipinte** nel profilo per applicarlo.

Da terminale puoi selezionare le prime due facce del cubo e conservare la selezione in un file separato.

```sh
target/release/examples/paint fixtures/cube.stl --target=fuzzy-skin --plane=xz --enforce=4,1,4,1,10,1,2 > ruvida.json
target/release/examples/inspect fixtures/cube.stl --fuzzy-skin none --fuzzy-skin-paint ruvida.json > ruvida.simulation.gcode
```

Con `external` o `hole` la pittura estende la selezione del profilo. La gomma rimuove il colore locale. I giri più interni richiedono `allwalls`. Le superfici orizzontali non trasferiscono il colore sulle pareti.

Usa un'ampiezza contenuta sui dettagli sottili. Alcuni motivi, in particolare Voronoi, possono spostare i punti oltre l'ampiezza nominale. Controlla l'anteprima per individuare incroci tra le pareti. Il motore rifiuta i percorsi fuori piatto e mantiene il limite di un milione di movimenti.

## Una parete sulle superfici superiori

Apri `fixtures/terrace.stl` e applica [terrace.json](examples/terrace.json). Al decimo strato una base da 16 mm lascia spazio a un rilievo centrale da 8 mm. Per confrontare i due percorsi esegui

```sh
target/release/examples/inspect fixtures/terrace.stl --profile examples/terrace.json > terrace.simulation.gcode
target/release/examples/inspect fixtures/terrace.stl --profile examples/terrace.json --top-surface-expansion 0 > terrace-closed.simulation.gcode
```

Con espansione zero, la parete interna circonda il rilievo. Con 1 mm, il riempimento superiore si estende sotto il rilievo e sostituisce la parete interna dello strato esposto. Sullo strato successivo tornano due pareti. Su `stair.stl` il rilievo tocca il bordo. Arachne può lasciare aperti i tratti di parete che proseguono sotto il rilievo.

In **Pareti per strato** regola le prime due opzioni. In **Superficie superiore** trovi l'espansione, il margine e la direzione.

| Chiave del profilo | Effetto |
|---|---|
| `only_one_wall_top` | Riduce a una parete le zone superiori, anche a quote intermedie. Disattivata all'avvio. Richiede almeno uno strato superiore |
| `min_width_top_surface` | Soglia per le zone parzialmente coperte, in mm o in percentuale della larghezza della parete interna. Valore iniziale 300%. Il filtro geometrico dipende dal generatore |
| `top_surface_expansion` | Estensione in mm sotto i rilievi. Zero la disattiva. Funziona anche con il numero normale di pareti |
| `top_surface_expansion_margin` | Distanza in mm dal bordo dell'area riempibile riservata durante l'espansione, da 0 a 10. Il margine non riduce la superficie originale |
| `top_surface_expansion_direction` | `inward` riempie le aperture interne al contorno della faccia, `outward` ne estende il bordo esterno, `inward_and_outward` combina i due effetti ed è il valore iniziale |

Con `top_shell_layers=0` la parete singola e l'espansione restano inattive. Con `top_surface_density=0%` la riduzione delle pareti rimane disponibile e il simulatore omette il riempimento superiore. L'ancoraggio delle linee alla parete si aggiunge all'espansione impostata.

## Superfici e ponti interni

Sul cubo da 2 mm [examples/surfaces.json](examples/surfaces.json) genera dieci strati. L'ottavo mostra il riempimento rettilineo e un anello di sostegno. Il nono contiene il ponte interno e il decimo la superficie superiore al 60%. Per confrontare due sezioni del ponte esegui

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/surfaces.json > round.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/surfaces.json \
  --thick-internal-bridges=0 > flat.simulation.gcode
```

I pannelli **Superficie superiore**, **Superficie inferiore**, **Solido interno e sovrapposizioni** e **Ponti interni** permettono di regolare i percorsi. In **Profilo JSON…** puoi anche impostare le larghezze e i fattori di flusso per ruolo.

| Chiavi del profilo | Effetto e valori locali |
|---|---|
| `top_shell_thickness`, `bottom_shell_thickness` | Spessore minimo in mm oltre al vincolo sul numero di strati. Con zero strati il relativo guscio è disabilitato |
| `top_surface_pattern`, `bottom_surface_pattern`, `internal_solid_infill_pattern` | `monotonicline`, `monotonic`, `rectilinear`, `alignedrectilinear`, `concentric`, `spiralinset`, `hilbertcurve`, `archimedeanchords`, `octagramspiral`. Le linee monotone restano separate |
| `top_surface_fill_order`, `bottom_surface_fill_order` | Ordine per anelli concentrici, Spiral Inset, corde di Archimede e spirale a otto punte, `default`, `inward` o `outward` |
| `center_of_surface_pattern` | Origine delle curve superiori e inferiori sulla singola superficie (`each_surface`), sul modello (`each_model`) o sull'assieme (`each_assembly`) |
| `symmetric_infill_y_axis` | Specchia i tre motivi a zig zag rispetto all’asse Y. Predefinito 0 |
| `infill_shift_step` | Traslazione per coppia di strati in `crosszag` e nella fascia esterna di `lockedzag`, da 0 a 10 mm. Predefinita 0,4 mm |
| `skin_infill_depth`, `infill_lock_depth` | Spessore laterale della fascia esterna e penetrazione del nucleo nella fascia per `lockedzag`, da 0 a 100 mm. Predefiniti 2 e 1 mm |
| `skin_infill_density`, `skeleton_infill_density` | Densità della fascia e del nucleo di `lockedzag` da 0 a 100%. Predefinite 25% entrambe |
| `skin_infill_line_width`, `skeleton_infill_line_width` | Larghezze dei due cordoni di `lockedzag`, in mm o in percentuale del diametro dell’ugello. Predefinite 100%. Zero seleziona il 112,5% |
| `lightning_overhang_angle` | Angolo di sbalzo tollerato sotto le coperture interne, da 5° a 85° rispetto alla verticale. Predefinito 45° |
| `lightning_prune_angle` | Potatura dei rami a ogni strato verso il basso, da 5° a 85°. Predefinita 45° |
| `lightning_straightening_angle` | Raddrizzamento dei rami verso il basso, da 5° a 85°. Predefinito 45° |
| `infill_complete_top` | Chiude le facce orizzontali delle celle di `3dhoneycomb`. Predefinito 0 |
| `infill_overhang_angle` | Inclinazione dei rami di `lateral-honeycomb`, da 15° a 75°. Predefinita 60° |
| `lateral_lattice_angle_1`, `lateral_lattice_angle_2` | Inclinazioni rispetto a Z per `lateral-lattice`, da −75° a 75°. Predefinite −45° e 45° |
| `adaptive_infill_mode` | `disabled` (predefinito), `distance_warp`, `smooth_blend`, `stepped_shells`, `lobes`, `normal_z`, `normal_y`, `normal_x`. Solo per giroide, Schwarz D e Fischer–Koch |
| `adaptive_infill_interior_density` | Densità al centro del pezzo da 1% a 100%. Predefinita 5% |
| `adaptive_infill_gradient` | `linear` (predefinito), `quadratic` o `exponential` |
| `gyroid_optimized` | A 1, modifica il periodo verticale del giroide a bassa densità. Sperimentale, disattivato per impostazione predefinita |
| `separated_infills` | A 1, allinea il riempimento sparso a ciascun corpo dello STL. A 0 (predefinito) usa un’origine comune |
| `calib_flowrate_topinfill_special_order` | A 1, con ordine automatico, stampa per ultima la spirale centrale di Archimede della faccia superiore |
| `top_surface_density`, `bottom_surface_density` | 0–100% sopra, 10–100% sotto. La densità riguarda la faccia esposta. A 0% si omette anche la stiratura superiore |
| `top_layer_direction`, `bottom_layer_direction`, `solid_infill_direction` | Angoli in gradi. Per la faccia superiore e quella inferiore un valore negativo ripristina la direzione automatica |
| `top_surface_line_width`, `internal_solid_infill_line_width`, `sparse_infill_line_width` | Larghezze in mm o % dell'ugello |
| `infill_wall_overlap`, `top_bottom_infill_wall_overlap` | Sovrapposizione con le pareti, rispettivamente 15% e 25% |
| `detect_narrow_internal_solid_infill` | Adatta il numero e la larghezza delle passate concentriche nelle cornici, nei rettangoli e alle estremità strette del solido interno. Attivo di default |
| `minimum_sparse_infill_area` | Soglia per rendere solide le piccole zone sparse (0 mm²) |
| `fill_multiline` | Da 1 a 10 linee per gruppo per ventidue motivi sparsi. I tre motivi a zig zag e `line` usano sempre una sola linea. Il valore predefinito è 1 |
| `sparse_infill_smooth_factor` | Arrotondamento degli angoli del riempimento sparso, 0–100%. Disattivato a 0% |
| `infill_anchor`, `infill_anchor_max` | Lunghezza degli ancoraggi a un estremo (400%) e limite per i collegamenti (20 mm). Entrambi accettano mm o percentuali del passo del cordone |
| `dont_filter_internal_bridges` | Filtro dei ponti piccoli. `disabled` applica il filtro normale, `limited` riduce il margine di appoggio, `nofilter` elimina la soglia d'area. In tutti i casi serve spazio per le linee del ponte |
| `thick_internal_bridges`, `bridge_line_width` | Sezione circolare o appiattita. La larghezza predefinita è il diametro dell'ugello. Il valore esplicito 0 eredita la larghezza del solido interno per le sezioni appiattite |
| `internal_bridge_density`, `internal_bridge_flow` | Densità da 10% a 125% e moltiplicatore del flusso da 0,01 a 2 |
| `internal_bridge_angle`, `relative_bridge_angle` | 0° per la direzione automatica. Un angolo positivo può sostituirla o aggiungersi ad essa |
| `bridge_speed`, `internal_bridge_speed` | Velocità di base in mm/s e velocità interna in mm/s o % della base. Valori iniziali di 25 mm/s e 150% |

Per osservare l'effetto del filtro apri **Ponti interni → Filtro dei ponti piccoli** oppure usa [internal_bridges.json](examples/internal_bridges.json) su un blocco di lato 3,6 mm.

```sh
target/release/examples/inspect fixtures/roof-3.6.stl --profile examples/internal_bridges.json > limited.simulation.gcode
target/release/examples/inspect fixtures/roof-3.6.stl --profile examples/internal_bridges.json \
  --dont-filter-internal-bridges disabled > standard.simulation.gcode
```

Con **Limitato** compare un anello di sostegno al settimo strato e un ponte interno all'ottavo. Con **Normale** il settimo conserva il riempimento sparso e l'ottavo usa il solido ordinario. Per provare **Nessuno** usa `roof-2.4.stl` con `--bridge-line-width 0.2 --dont-filter-internal-bridges nofilter`. Su questo blocco solo **Nessuno** produce un ponte.

Per controllare dove terminano i ponti apri `terrace.stl` con lo stesso profilo. All'ottavo strato un ponte circonda il nucleo sparso. Aumenta la densità dal 20% al 21% e confronta le linee del settimo strato con quelle dell'ottavo. Ora c'è una linea d'appoggio in più per lato e le campate si accorciano. Al 10% rimane una sola linea centrale utile e il ponte attraversa tutto il nucleo.

```sh
target/release/examples/inspect fixtures/terrace.stl --profile examples/internal_bridges.json > terrace20.simulation.gcode
target/release/examples/inspect fixtures/terrace.stl --profile examples/internal_bridges.json \
  --sparse-infill-density 21% > terrace21.simulation.gcode
```

Per impostazione predefinita le isole del riempimento rettilineo condividono la stessa origine, al centro dell'ingombro del modello. Se il ponte circonda una zona rettangolare di riempimento sparso allineata agli assi, ogni campata si prolunga fino alla prima linea di appoggio, anche in diagonale. Se combini più strati, gli appoggi si calcolano prima del raggruppamento. I fori del modello rimangono liberi.

Per vedere l'effetto con i triangoli a 30°, confronta il settimo e l'ottavo strato. Sulla terrazza la direzione automatica del ponte è 120°. Con `--relative-bridge-angle 1 --internal-bridge-angle 17` passa a 137°.

```sh
target/release/examples/inspect fixtures/terrace.stl --profile examples/anchors.json \
  --pattern triangles --angle 30 > terrace30.simulation.gcode
```

### Fulmine (Lightning)

Il motivo `lightning` crea rami sotto le coperture interne. Su un pezzo alto la parte inferiore può restare vuota. La densità controlla la distanza tra gli appoggi in alto. Per ridurre il materiale negli strati più bassi, aumenta l’angolo di potatura.

```sh
target/release/examples/inspect fixtures/process.stl --profile examples/lightning.json --lightning-prune-angle 5 > fulmine-5.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/lightning.json --lightning-prune-angle 60 > fulmine-60.simulation.gcode
```

Con [questo profilo](examples/lightning.json) al 20% e senza ancoraggi, nello strato 4 del blocco da 30 × 30 × 4 mm il percorso sparso passa da circa 261 a 96 mm. Nello strato 17, subito sotto la copertura, entrambi i percorsi misurano circa 299 mm. Nell’app seleziona **Fulmine (Lightning)** e regola i tre angoli nel pannello delle linee e degli ancoraggi.

### Cubico adattivo e di supporto

Apri [adaptivecubic.json](examples/adaptivecubic.json) con `core.stl` e porta la densità al 25%. **Cubico adattivo** infittisce la griglia vicino alle superfici del modello. **Cubico di supporto** concentra le celle più piccole sotto le coperture interne e le facce rivolte verso l’alto. Entrambi producono riempimento interno e mantengono un orientamento fisso.

```sh
target/release/examples/inspect fixtures/core.stl --profile examples/adaptivecubic.json --density 25 > adattivo.simulation.gcode
target/release/examples/inspect fixtures/core.stl --profile examples/adaptivecubic.json --density 25 --pattern supportcubic > cubico-supporto.simulation.gcode
```

Con gli ancoraggi disattivati, allo strato 4 del blocco da 24 × 24 × 20 mm il riempimento sparso misura circa 230 mm nel primo caso e 98 mm nel secondo. Allo strato 90 entrambi raggiungono 230 mm. La densità imposta la dimensione delle celle più piccole e il consumo effettivo varia con la forma del pezzo.

### Tratteggio incrociato

Apri [crosshatch.json](examples/crosshatch.json) con `process.stl` e osserva gli strati da 9 a 13. Le linee parallele si piegano negli strati da 10 a 12 e riemergono perpendicolari alle precedenti. In **Linee e ancoraggi del riempimento** alza **Arrotondamento** al 100% per smussare le svolte. Gli strati rettilinei rimangono invariati. La quota di transizione dipende da densità, larghezza dei cordoni, numero di linee per gruppo e altezza del raft.

```sh
target/release/examples/inspect fixtures/process.stl --profile examples/crosshatch.json > tratteggio.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/crosshatch.json --sparse-infill-smooth-factor 100% > smussato.simulation.gcode
```

Per riprodurre questo motivo seleziona **Tratteggio incrociato** o usa `--pattern crosshatch`. Il simulatore conserva il precedente valore predefinito `rectilinear` quando il profilo omette il motivo.

### Zig zag e Linea

Apri [lockedzag.json](examples/lockedzag.json) con `process.stl`. Il profilo imposta **Zig zag a incastro**. In **Linee e ancoraggi del riempimento** abbassa la densità del nucleo al 15% e porta quella della fascia esterna al 40%. Confronta gli strati 4 e 6. Le linee del nucleo restano nella stessa posizione mentre quelle della fascia scorrono di 0,4 mm. La sovrapposizione determina quanto il nucleo si estende nella fascia. Con la densità di una delle due zone a zero, le relative linee scompaiono.

**Zig zag** mantiene la fase della griglia. **Zig zag incrociato** trasla le righe su tutta la sezione. **Linea** alterna tratti paralleli e inclinati. Tutti e quattro i motivi supportano l’origine per corpo e le sequenze di rotazione.

```sh
target/release/examples/inspect fixtures/process.stl --profile examples/lockedzag.json --skin-infill-density 40% --skeleton-infill-density 15% > incastro.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/lockedzag.json --pattern crosszag --infill-shift-step 1 --symmetric-infill-y-axis 1 > incrocio.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/lockedzag.json --pattern line > linea.simulation.gcode
```

### Nido d’ape e reticolo laterale

Apri [honeycomb.json](examples/honeycomb.json) con `process.stl`. Il profilo imposta **Nido d’ape 3D** al 20%. In **Linee e ancoraggi del riempimento** attiva **Chiudi le celle superiori** e confronta gli strati 8 e 15. Sulle facce quadrate delle celle compare una trama fitta. Il numero di strati del guscio superiore resta invariato.

Il **Nido d’ape** piano ruota di 60° a ogni strato di riempimento, salvo sequenze di rotazione esplicite. Per entrambi i motivi si può arrotondare il percorso anche con una sola linea. Nei due motivi laterali osserva il modello di lato per vedere l’inclinazione delle pareti interne. Nel reticolo un angolo di 0° genera una famiglia verticale.

```sh
target/release/examples/inspect fixtures/process.stl --profile examples/honeycomb.json --infill-complete-top 1 > celle.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/honeycomb.json --pattern honeycomb > esagoni.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/honeycomb.json --pattern lateral-honeycomb --infill-overhang-angle 45 > laterale.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/honeycomb.json --pattern lateral-lattice --lateral-lattice-angle-1=-30 --lateral-lattice-angle-2 0 > reticolo.simulation.gcode
```

### Giroide, Schwarz D e Fischer–Koch

Apri [gyroid.json](examples/gyroid.json) con `cube.stl`. Il profilo imposta la densità al 20%, la direzione a 45° e disattiva gli ancoraggi. Confronta gli strati 4 e 5. Il motivo cambia con la quota di stampa, compresa l'altezza del raft. Con **Giroide** puoi attivare **Ottimizzazione Z del giroide (sperimentale)** in **Linee e ancoraggi del riempimento**. Cambiano anche la fase e il metodo di generazione della curva. Il confronto del G-code non misura la resistenza meccanica.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/gyroid.json > giroide.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/gyroid.json --gyroid-optimized 1 > giroide-z.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/gyroid.json --pattern tpmsd > schwarz-d.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/gyroid.json --pattern tpmsfk > fischer-koch.simulation.gcode
```

Per tutti e tre i motivi puoi scegliere il numero di linee per gruppo, la sequenza di rotazione e l'origine per corpo. Le opzioni riguardano il riempimento sparso tra l'1 e il 99%. A densità molto alte le parti più piccole possono non risolversi sulla griglia di campionamento.

### Densità adattiva

Apri [adaptive_density.json](examples/adaptive_density.json) con `core.stl`. Il profilo imposta il giroide al 20% vicino alla superficie e al 5% all’interno. Confronta gli strati 5 e 50 del blocco da 24 × 24 × 20 mm. Con **Gusci a gradini** la lunghezza del riempimento sparso passa da circa 257 mm vicino alla base a 149 mm a metà altezza.

```sh
target/release/examples/inspect fixtures/core.stl --profile examples/adaptive_density.json > deformazione.simulation.gcode
target/release/examples/inspect fixtures/core.stl --profile examples/adaptive_density.json --adaptive-infill-mode stepped_shells > gusci.simulation.gcode
target/release/examples/inspect fixtures/core.stl --profile examples/adaptive_density.json --pattern tpmsd --adaptive-infill-mode normal_z --adaptive-infill-interior-density 8% --adaptive-infill-gradient quadratic > sezioni.simulation.gcode
```

Per impostare **Densità adattiva**, scegli **Giroide**, **Schwarz D** o **Fischer–Koch** e apri **Linee e ancoraggi del riempimento**. La densità sparsa deve essere compresa tra 1% e 99%. Puoi anche scegliere una densità interna più alta di quella esterna. Il gradiente quadratico conserva più a lungo la densità superficiale. Con il profilo di esempio quello esponenziale la riduce più rapidamente.

| Modalità | Effetto sul percorso |
| --- | --- |
| Deformazione per distanza | Deforma una trama continua in funzione della distanza dalle superfici, comprese base e copertura |
| Fusione graduale | Mescola le trame di due densità vicine. Possono apparire piccoli anelli |
| Gusci a gradini | Crea fasce a densità distinte e collega gli estremi vicini fra fasce adiacenti |
| Lobi | Cerca un centro per ciascuna parte collegata alle altre da una strozzatura |
| Normale Z, Y o X | Calcola la densità nelle sezioni perpendicolari all’asse scelto |

Le modalità adattive disattivano l’ottimizzazione Z del giroide. La densità locale è un obiettivo di calcolo. Consumo e spaziatura effettivi dipendono dalla forma delle celle e dalle dimensioni del pezzo.

### Origine del riempimento sparso

Per dare lo stesso motivo a due copie spostate, apri `islands.stl` e applica [separated_infills.json](examples/separated_infills.json). Al quarto strato la griglia ha la stessa posizione su entrambi i cubi. Disattiva **Centra il riempimento su ogni corpo** in **Linee e ancoraggi del riempimento** per vedere la griglia proseguire da un cubo all'altro.

```sh
target/release/examples/inspect fixtures/islands.stl --profile examples/separated_infills.json > corpi.simulation.gcode
target/release/examples/inspect fixtures/islands.stl --profile examples/separated_infills.json \
  --separated-infills 0 > insieme.simulation.gcode
```

In `body-arch.stl` i piedi dell'arco si uniscono sopra l'apertura e condividono l'origine. Il cubo sotto l'arco è separato e ha il proprio centro. Il concentrico segue sempre il contorno. L'opzione non modifica i gusci, il solido interno o l'ordine di stampa dei corpi.

### Linee e ancoraggi del riempimento

Per provare **Linee e ancoraggi del riempimento**, apri [anchors.json](examples/anchors.json) sul cubo da 8 × 8 × 2 mm. Al quinto strato la griglia ha due linee perpendicolari. Con il limite di 20 mm diventano un unico percorso con due estremi ancorati. Con un massimo di 1 mm si ottengono due percorsi con quattro ancoraggi. Impostando a zero la lunghezza a un estremo si mantengono solo i collegamenti completi.

Porta **Linee per gruppo** a 2 e la direzione a 0°. Nella griglia le due coppie di linee curvano al centro e scambiano direzione allo strato successivo. Imposta il limite degli ancoraggi a 0 per isolare le coppie. Aumentando il numero di linee cresce anche la distanza fra i gruppi per mantenere la densità richiesta. In un'area piccola il consumo effettivo dipende da quanti gruppi entrano. I gusci solidi e i ponti mantengono le proprie impostazioni.

Per addolcire le svolte, aumenta **Arrotondamento %**. Il controllo è disponibile con densità sparse dall'1 al 99% per il concentrico, la curva di Hilbert, la spirale a otto punte e, con almeno due linee per gruppo, per griglia, triangoli, tri-esagono e cubico. La risoluzione determina quanti segmenti descrivono ogni curva. Sotto 0,005 mm la precisione delle curve resta invariata. Attorno ai fori si mantengono gli spigoli che non lasciano spazio al raccordo.

Il passo usato per le percentuali tiene conto della sezione arrotondata del cordone. Con larghezza 0,4 mm e altezza 0,2 mm, il 400% vale circa 1,43 mm. Se due ancoraggi si toccherebbero, il simulatore li unisce. Sotto 0,05 mm il massimo disattiva gli ancoraggi. Nei motivi incrociati possono restare brevi raccordi diretti tra estremi vicini. Per i due motivi rettilinei a linea singola il massimo funge da interruttore dei ritorni sul contorno. Il concentrico usa anelli indipendenti.

Con i motivi incrociati, gli estremi liberi si ancorano verso il percorso più vicino lungo il bordo. Per vedere i ritorni attorno a un foro quadrato, apri `hole.stl` con [anchors.json](examples/anchors.json) e imposta la direzione a 30°. Al quinto strato la griglia segue le svolte della parete Arachne in due percorsi continui. Con la parete Classic gli angoli restano squadrati e i percorsi sono quattro.

Oltre a griglia e triangoli puoi scegliere **Tri-esagono** (`tri-hexagon`), che sfalsa una delle tre famiglie di righe di mezzo periodo. **Cubico** (`cubic`) sposta tre famiglie di righe con la quota di stampa. **Cubico a quarti** (`quartercubic`) usa due coppie di linee parallele, una per asse, con distanze variabili. La quota comprende l'eventuale raft.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/anchors.json --fill-multiline 2 --angle 0 --infill-anchor-max 0 > grid-pairs.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/anchors.json --fill-multiline 2 --angle 0 --infill-anchor-max 0 --sparse-infill-smooth-factor 100% > grid-rounded.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/anchors.json --infill-anchor-max 1 > grid-short.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/anchors.json --pattern cubic > cubic.simulation.gcode
```

### Curve e spirali

Con [plane_paths.json](examples/plane_paths.json) il cubo mostra la spirale a otto punte sul fondo, la curva di Hilbert all'interno e le corde di Archimede in alto. In **Superficie superiore** scegli **Verso il centro** o **Verso il bordo** per invertire la sequenza dei frammenti. Su **Auto** puoi attivare la sequenza di calibrazione del flusso. Il parametro `resolution` controlla la lunghezza delle corde di Archimede. Se vale zero si usa 0,01 mm per questa curva.

Con **Origine del motivo delle superfici** puoi centrare una spirale su ogni faccia oppure sul corpo a cui appartiene. Prova il fondo di `arch-0.stl` con **Per modello**. I due piedi condividono il centro perché si uniscono sopra l'apertura. In `islands.stl` i due corpi mantengono centri separati. **Intero assieme** usa il centro dello STL. La curva di Hilbert parte da un angolo e il solido interno segue sempre la singola superficie.

```sh
target/release/examples/inspect fixtures/arch-0.stl --profile examples/plane_paths.json > arch.simulation.gcode
target/release/examples/inspect fixtures/islands.stl --profile examples/plane_paths.json --center-of-surface-pattern each_assembly > islands.simulation.gcode
```

### Rinforzo delle pareti inclinate

Il selettore **Rinforzo delle pareti inclinate** controlla il solido interno fra perimetri e riempimento sparso. Il motore considera sia il numero di strati del guscio superiore e inferiore, sia lo spessore minimo in mm. Il [profilo di esempio](examples/vertical_shells.json) imposta quattro strati per lato, due pareti e riempimento rettilineo al 20%.

| Modalità | `ensure_vertical_shell_thickness` | Effetto |
|---|---|---|
| Completo | `ensure_all` | Considera anche le pareti degli strati vicini. È il valore iniziale. |
| Moderato | `ensure_moderate` | Proietta le facce esposte anche attraverso strati senza spazio per il rinforzo. |
| Solo zone critiche | `ensure_critical_only` | Interrompe la proiezione se incontra una parete e scarta le fasce più strette. |
| Nessuno | `none` | Filtra più severamente le fasce e limita la loro espansione. Le facce possono ancora richiedere sostegno interno. |

```sh
python3 scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/shell-top-3.stl --profile examples/vertical_shells.json > moderate.simulation.gcode
target/release/examples/inspect fixtures/shell-top-3.stl --profile examples/vertical_shells.json --ensure-vertical-shell-thickness ensure_critical_only > critical.simulation.gcode
```

Confronta il nono strato sul lato destro. Qui la parete si sposta verso l'interno di 0,3 mm a ogni strato. In modalità Moderato compare una fascia piena. Con Solo zone critiche le linee sparse raggiungono le pareti. La larghezza del rinforzo dipende dalla pendenza e può essere maggiore in Moderato che in Completo. [Misure e limiti](docs/verification.md#rinforzo-delle-pareti-inclinate).

### Inserisci strati solidi

Per rinforzare una sezione apri **Inserisci strati solidi** e premi **Applica strati** dopo aver inserito la sequenza. Il primo strato del modello è 1, anche in presenza di un raft. Gli strati già presenti mantengono le loro quote Z. Le facce esposte hanno precedenza sul solido interno.

| `extra_solid_infills` | Strati interessati |
|---|---|
| `5` oppure `5#` | 5, 10, 15 e così via |
| `5#2` | 5 e 6, 10 e 11, 15 e 16 e così via |
| `4,9#2,18` | Solo 4, 9, 10 e 18 |
| Campo vuoto o `0` | Nessun rinforzo aggiuntivo |

Una virgola trasforma la sequenza in un elenco esplicito. Le sovrapposizioni non raddoppiano il materiale. Con il [profilo di esempio](examples/solid_layers.json) e il cubo da 8 × 8 × 2 mm il quarto strato riceve un anello di appoggio. Il quinto è un ponte interno e il sesto è solido ordinario. La simulazione mantiene il percorso continuo in modalità vaso e ignora la sequenza in quella modalità.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/solid_layers.json > solid.simulation.gcode
target/release/examples/inspect fixtures/process.stl --profile examples/solid_layers.json \
  --extra-solid-infills '4,9#2,18' > selected.simulation.gcode
```

Per gli strati sottili il motore verifica lo spazio per il cordone del ponte su più strati sottostanti. Quando manca spazio usa il solido ordinario. [Risultati e limiti del confronto con OrcaSlicer](docs/verification.md#inserimento-di-strati-solidi).

### Combinazione del riempimento

Nel pannello **Combinazione del riempimento** attiva **Combina più strati**. La voce `infill_combination` è disattivata all'avvio. `infill_combination_max_layer_height` accetta millimetri o una percentuale del diametro dell'ugello. Con 0 o 100% il limite è il diametro. La combinazione riguarda il riempimento sparso e, a densità 100%, il solido interno. Pareti, facce esposte e ponti rimangono alla quota prevista.

Prova [combined_infill.json](examples/combined_infill.json) sul cubo da 2 mm. Con ugello da 0,4 mm e passo da 0,2 mm le righe sparse degli strati 4 e 5 vengono depositate al quinto con altezza 0,4 mm. Lo stesso vale per il sesto e il settimo. L'anello di sostegno al settimo rimane alto 0,2 mm. Impostando 80% il limite scende a 0,32 mm e ciascuno dei quattro strati conserva il proprio riempimento.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/combined_infill.json > combined.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/combined_infill.json \
  --infill-combination-max-layer-height 80% > single.simulation.gcode
```

Per verificare le altezze cerca `;TYPE:Sparse infill` e `;HEIGHT:` nel G-code di simulazione. La quota Z dello strato resta quella delle pareti. Il calcolo del flusso e del limite volumetrico usa l'altezza del singolo cordone. Nell'API Rust l'altezza del riempimento è `layer.thickness + f64::from(m.extra_height)`.

### Orientamento sul piatto

Apri `cube.stl`, applica [orientation.json](examples/orientation.json) e porta **Rotazione sul piatto (Z)** a 30°. In **Linee e ancoraggi del riempimento**, **Allinea il riempimento al modello** aggiunge quei 30° alla direzione superiore di 17°. Il risultato è 47°. Se disattivi la casella, la direzione torna a 17° e la parte resta ruotata.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/orientation.json \
  --position-x 30 --position-y 30 --instance-rotation 30 > placed.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/orientation.json \
  --position-x 30 --position-y 30 --rotate 30 > rotated.simulation.gcode
```

**Ruota geometria STL** modifica la forma di partenza rispetto agli assi del piatto. Come nell’opzione `--rotate` di OrcaSlicer, questa trasformazione lascia la direzione superiore a 17°. Il simulatore applica sempre le rotazioni nell’ordine X, Y, Z attorno al centro dell’ingombro originale, poi la rotazione sul piatto. Riporta il punto più basso sul piano di stampa. Per correggere una sporgenza dai limiti del piatto puoi spostare il modello con X e Y. Il caricamento di un nuovo STL azzera le rotazioni. Nel profilo si salva solo la scelta dell’allineamento.

L’allineamento riguarda i motivi con direzione regolabile, le sequenze per strato, le facce, la stiratura e gli angoli assoluti dei ponti. I ponti automatici seguono gli appoggi. L’angolo relativo si somma alla direzione rilevata. Se la somma di angolo assoluto e rotazione diventa negativa, il ponte usa la direzione del fondo o del solido interno, come in OrcaSlicer 2.5.4.

### Rotazione per strato

In **Rotazione per strato** puoi definire due sequenze indipendenti. **Riempimento sparso** corrisponde a `sparse_infill_rotate_template`, **Solido e superfici** a `solid_infill_rotate_template`. Premi **Applica rotazioni** per convalidarle insieme e rigenerare l'anteprima al prossimo taglio. Un campo vuoto ripristina la direzione ordinaria.

| Sequenza | Effetto |
|---|---|
| `0,30,60,90` | Ripete quattro angoli assoluti dal primo strato del modello, escluso il raft |
| `+5` | Avanza di 5° a ogni strato, iniziando da 5° |
| `+15#2` | Usa 15° per due strati, poi 30° per due strati e così via |
| `30!,+10` | Parte da 30° una sola volta e prosegue a passi di 10° |
| `+90/1mm` | Ruota di 90° per millimetro di altezza. Con strati da 0,2 mm la prima direzione è 18° |

Prova [rotations.json](examples/rotations.json) con il cubo da 2 mm. Gli strati dal quarto al settimo mostrano linee sparse a 90°, 0°, 30° e 60°. Il ponte automatico dell'ottavo strato è perpendicolare alle linee del settimo. La faccia superiore usa 75°. Con il secondo comando la direzione fissa a 17° ha precedenza su quella della sequenza.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/rotations.json > rotation.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/rotations.json \
  --top-layer-direction 17 > fixed.simulation.gcode
```

## Profilo Z sulle superfici inclinate

Apri `fixtures/incline.stl` e carica [contour.json](examples/contour.json). Il provino ha un tetto che sale di 0,8 mm su 12 mm. In **Profilo Z** attiva **Segui in Z le superfici inclinate** e confronta il sesto strato con quello ottenuto a opzione disattivata. Il visualizzatore resta in pianta e indica l’intervallo delle quote di deposizione dello strato. Per leggere le coordinate XYZ di ogni tratto usa la simulazione.

```sh
python3 scripts/fixtures.py fixtures
cargo build --release --example inspect --locked
target/release/examples/inspect fixtures/incline.stl --profile examples/contour.json > incline.simulation.gcode
```

| Chiave | Valore iniziale | Effetto |
| --- | --- | --- |
| `zaa_enabled` | 0 | Segue la mesh con le pareti interne ed esterne, la superficie superiore e la stiratura dal secondo strato del modello. |
| `zaa_min_z` | 0,05 mm | Distanza del piano di sezione dal limite inferiore dello strato. Deve essere compresa fra zero e lo spessore di ciascuno strato interessato. |
| `zaa_minimize_perimeter_height` | 35° | Abbassa il bordo delle pareti sulle facce più inclinate della soglia. Zero disattiva la correzione. |
| `zaa_dont_alternate_fill_direction` | 0 | A 1 sospende l’alternanza automatica di 90° con il profilo Z attivo. Angoli espliciti e sequenze di rotazione restano disponibili. |

Per cambiare queste quattro impostazioni su una parte del modello, apri **Prepara → Volumi e modificatori → Modifica → Profilo Z**. Puoi anche impostarle negli intervalli di altezza. Per esempio, con il profilo Z disattivato nel processo, aggiungi `--layer-range 1.2,1.4,0.2,zaa_enabled=1,zaa_min_z=0.025` per attivarlo sul settimo strato del provino da 0,2 mm.

La quota minima di sezione fra le regioni abilitate vale per tutto il pezzo dopo il primo strato. Il percorso della parete condivisa segue la regione più densa. A parità di densità prevale la prima. Per vedere come cambia la superficie superiore consulta le [prove sulle due rampe](docs/verification.md#profilo-z-per-volume-e-intervallo-di-altezza).

Il primo strato del modello rimane piano anche sopra un raft. La modalità vaso disattiva il profilo Z e i tratti con giunzione a rampa conservano la propria pendenza. Sulle punte sottili verifica l’avviso relativo agli strati con dettagli esclusi. La simulazione non controlla le collisioni fra corpo dell’ugello e modello.

## Ponti esterni e sbalzi

Per osservare un ponte di 12 mm fra due pilastri usa [examples/bridges.json](examples/bridges.json) con `arch-0.stl`, `arch-30.stl` o `arch-90.stl`. Il profilo genera il ponte all'undicesimo strato e una seconda passata al dodicesimo. Nel desktop apri **Ponti esterni e sbalzi** e **Ordine e giunzioni**. I tratti di parete interamente sospesi hanno un colore distinto dai ponti.

Con `bridge_angle=0` il motore cerca di ridurre il numero di inversioni in aria. Su una mensola obliqua può quindi seguire i bordi liberi anche se il pilastro è diritto. Sopra una cavità chiusa segue l’asse corto. Il [confronto con OrcaSlicer](docs/verification.md#direzione-dei-ponti-esterni) comprende anche angoli assoluti e relativi.

Per provare **Perimetri extra sugli sbalzi**, carica [overhangs.json](examples/overhangs.json) e confronta l'undicesimo strato di `cantilever.stl` con quello di `arch-0.stl`. Sulla mensola le linee partono dal pilastro e seguono il bordo libero. Fra i due pilastri rimangono le linee rettilinee del ponte. In modalità di giunzione allineata il motore cerca un vertice con appoggio se quello scelto cade nel vuoto.

```sh
target/release/examples/inspect fixtures/curl.stl --profile examples/curl.json > curl.simulation.gcode
target/release/examples/inspect fixtures/cantilever.stl --profile examples/overhangs.json > overhangs.simulation.gcode
target/release/examples/inspect fixtures/arch-30.stl --profile examples/bridges.json > bridge.simulation.gcode
target/release/examples/inspect fixtures/shelf.stl --walls 2 --unsupported-wall-last 1 > shelf.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `bridge_angle`, `relative_bridge_angle` | 0° attiva il calcolo automatico. 180° forza l'asse X. L'opzione relativa aggiunge l'angolo alla direzione automatica e riguarda anche i ponti interni |
| `thick_bridges`, `bridge_density`, `bridge_flow` | Sezione esterna circolare o appiattita, densità esterna dal 10% al 125%, fattore di flusso comune ai due tipi di ponte. Il fattore modifica la sezione del cordone prima del calcolo di E |
| `enable_extra_bridge_layer` | `disabled`, `external_bridge_only`, `internal_bridge_only`, `apply_to_all`. La seconda passata esterna mantiene la direzione, quella interna la ruota di 90° |
| `detect_overhang_wall`, `enable_overhang_speed` | Rilevamento dei tratti senza appoggio e rallentamento degli sbalzi parziali. La velocità del ponte limita i tratti di parete completamente sospesi |
| `slowdown_for_curled_perimeters` | Aggiunge la stima del sollevamento delle pareti esterne al calcolo delle velocità. Richiede `enable_overhang_speed`. Disattivato di default e in modalità vaso |
| `extra_perimeters_on_overhangs` | Riempie gli sbalzi non adatti a un ponte con perimetri ancorati. Disattivato di default. Richiede `detect_overhang_wall` e almeno una parete. Funziona con Arachne e Classic |
| `overhang_1_4_speed` … `overhang_4_4_speed` | Velocità al 25%, 50%, 75% e 87% di sbalzo, in mm/s o in % del riferimento della parete. Lo zero usa il riferimento |
| `set_other_flow_ratios`, `overhang_flow_ratio` | Attiva **Flussi specifici per ruolo** per applicare i moltiplicatori a pareti, sbalzi, interstizi, riempimento sparso, solido interno e primo strato. Come in OrcaSlicer la selezione è disattivata di default. I profili locali precedenti che impostano questi rapporti devono abilitarla |
| `overhang_reverse`, `overhang_reverse_threshold`, `overhang_reverse_internal_only` | Inverte gli anelli sugli strati pari oltre la soglia in mm o % della larghezza, con opzione per le sole pareti interne. Soglia zero o rilevamento disattivato estendono l'inversione a tutti gli strati pari |
| `unsupported_wall_last` | Posticipa gli anelli interamente sospesi. Le pareti isolate vengono dopo il riempimento |

### Velocità sui perimetri arricciati

Apri `curl.stl` generato da [fixtures.py](scripts/fixtures.py) e carica [curl.json](examples/curl.json). In **Ponti esterni e sbalzi** trovi **Rallenta sugli sbalzi** e **Rallenta sui perimetri arricciati**. La parete si allarga di 0,28 mm per lato a ogni strato per poi proseguire in verticale. Nel G-code simulato del secondo strato la testa percorre ogni lato a 44 mm/s e rallenta a 35 mm/s agli angoli. Al nono strato i due tratti vicini alla giunzione scendono a 25 mm/s. La velocità risale gradualmente sulla parte verticale mentre l’effetto stimato si attenua.

Con **Rallenta sugli sbalzi** la velocità varia gradualmente tra le quattro soglie, anche se la stima dell’arricciamento è spenta. Fino al 10% di sbalzo vale la velocità richiesta. Le percentuali si riferiscono alla parete del ruolo corrente tenendo conto della portata massima. Un valore risolto inferiore a 0,5 mm/s usa il 100% del riferimento. Senza stima del sollevamento, tra l’87% e il 100% si passa alla velocità dei ponti. Con la stima attiva, per le pareti si mantiene il quarto valore fino al 100%. Lungo lo stesso percorso le variazioni di velocità fino a 1 mm/s vengono ignorate. Quando la velocità calcolata torna entro 1 mm/s da quella nominale, si ripristina il valore nominale. Sulle [pareti inclinate Classic](docs/verification.md#cuciture-classic-sulle-pareti-inclinate) il punto di partenza può cadere fra due vertici.

Per confrontare i due metodi sullo stesso modello aggiungi `--slowdown-for-curled-perimeters=0` dopo il profilo. Con questa impostazione la velocità torna subito al valore nominale quando la parete è di nuovo sostenuta. Le [prove sugli sbalzi](docs/verification.md#interpolazione-delle-velocità-sugli-sbalzi) confrontano il G-code simulato con OrcaSlicer. La stima geometrica non misura il sollevamento reale del materiale.

### Ponti sui fori lamati

Con [counterbore.json](examples/counterbore.json) apri `counterbore.stl` oppure `square-counterbore.stl`. Il recesso inferiore da 8 mm si restringe a 3 mm sopra Z = 1,2 mm. Al settimo strato il profilo appoggia la parete sul bordo della lamatura e traccia due fasce di ponte a 90°. All’ottavo riprende la parete del foro piccolo.

Sul modello quadrato imposta `solid_infill_direction` a 45°. Con `detect_narrow_internal_solid_infill` attivo, osserva il secondo strato. Le passate più lunghe restano diagonali. Le serie di linee corte lungo i lati del foro lasciano posto a percorsi concentrici. Disattiva il rilevamento e riaffetta per confrontare i due riempimenti. Vedi [misure e limiti](docs/verification.md#pieno-diagonale-attorno-ai-fori).

Con le pareti Arachne segui la passata centrale sul lato del foro fino alla curva. Nei [raccordi del pieno diagonale](docs/verification.md#larghezza-del-pieno-nei-raccordi) il motore divide la linea in due e, quando rimane abbastanza spazio, aggiunge una passata corta al centro. La suddivisione dipende dallo spazio tra le pareti e dal diametro dell’ugello.

Con un [modificatore di densità su metà del modello](docs/verification.md#ponti-interni-sopra-le-lamature), confronta gli strati 7 e 8. La membrana modifica il foro solo al settimo. All’ottavo il ponte interno può proseguire oltre il bordo della lamatura fino al materiale di appoggio.

In **Ponti esterni e sbalzi → Ponti sui fori lamati** scegli il trattamento per Arachne o Classic. Nel JSON e nella CLI la chiave è `counterbore_hole_bridging`.

| Valore | Effetto |
|---|---|
| `none` | Predefinito. Mantiene il percorso ordinario delle pareti |
| `partiallybridge` | Stende i cordoni ai lati del foro passante, lasciando libero il centro |
| `sacrificiallayer` | Chiude il foro per uno strato con una membrana da rimuovere dopo la stampa |

```sh
target/release/examples/inspect fixtures/counterbore.stl --profile examples/counterbore.json > partial.simulation.gcode
target/release/examples/inspect fixtures/counterbore.stl --profile examples/counterbore.json --counterbore-hole-bridging sacrificiallayer > sacrificial.simulation.gcode
```

Con `bridge_angle=0` il ponte parziale cerca la direzione che copre meglio il gradino senza attraversare il foro. La membrana sacrificale segue l’asse corto della cavità. Con `relative_bridge_angle=1` un angolo positivo ruota i cordoni nelle zone scelte automaticamente e lascia ferme le pareti. Con l’angolo assoluto cambiano anche le zone di appoggio del ponte parziale.

Su fori circolari o ovali il motore stima separatamente le direzioni delle due fasce. Possono differire leggermente per seguire meglio il bordo libero. Per vedere l’effetto dell’angolo relativo usa lo stesso pezzo in entrambi i comandi.

```sh
target/release/examples/inspect fixtures/counterbore.stl --profile examples/counterbore.json --bridge-angle 0 > auto.simulation.gcode
target/release/examples/inspect fixtures/counterbore.stl --profile examples/counterbore.json --relative-bridge-angle 1 > relative.simulation.gcode
```

La funzione tratta lamature convesse isolate con un solo foro passante convesso. Con poco spazio per gli appoggi, isole interne o più aperture nella stessa cavità il motore conserva le pareti ordinarie. L’angolo automatico può differire da OrcaSlicer, soprattutto sulle lamature circolari. Controlla l'apertura e gli appoggi in anteprima. I risultati numerici sono nella [verifica dei fori lamati](docs/verification.md#fasce-indipendenti-sulle-lamature-curve).

## Rendi stampabili gli sbalzi

Apri **Rendi stampabili gli sbalzi** e seleziona **Aggiungi materiale sotto gli sbalzi**, oppure carica [conical.json](examples/conical.json). Il motore aggiunge una rampa sotto le sporgenze a partire dagli strati superiori. **Il materiale aggiunto fa parte del pezzo.** Può ridurre la luce di un ponte, chiudere un passaggio o riempire una cavità. Controlla l'anteprima anche se usi i supporti. Il file STL originale resta invariato.

| Opzione | Predefinito | Effetto |
|---|---:|---|
| `make_overhang_printable` | 0 | Attiva la modifica della geometria prima delle compensazioni XY |
| `make_overhang_printable_angle` | 55° | Angolo dalla verticale. A 0° l'impronta si estende verticalmente verso il basso, a 90° rimane la geometria iniziale |
| `make_overhang_printable_hole_size` | 0 mm² | Conserva le aperture cieche dal basso con area inferiore alla soglia e completamente coperte dallo strato successivo. A zero possono riempirsi |

```sh
target/release/examples/inspect fixtures/shelf.stl --profile examples/conical.json > conical.simulation.gcode
target/release/examples/inspect fixtures/recess.stl --profile examples/conical.json > recess.simulation.gcode
```

Il secondo esempio conserva l'incavo quadrato da 4 × 4 mm con la soglia del profilo di 16 mm². L'area viene misurata dopo una piccola espansione del materiale di 0,0001 mm per lato. Portando la soglia a 15,99 mm² l'incavo si riempie.

## Interpretazione dei contorni

Apri **Interpretazione dei contorni** o usa [slicing.json](examples/slicing.json). Il file `nested-solid.stl` contiene due solidi concentrici con lo stesso orientamento. Con `regular` si ottiene un blocco pieno, con `even_odd` il solido interno diventa un foro.

```sh
target/release/examples/inspect fixtures/nested-solid.stl --slicing-mode even_odd > nested.simulation.gcode
target/release/examples/inspect fixtures/crack.stl --profile examples/slicing.json > closed.simulation.gcode
target/release/examples/inspect fixtures/crack.stl --profile examples/slicing.json \
  --slice-closing-radius 0.02 > separate.simulation.gcode
```

| Chiave | Effetto |
|---|---|
| `slicing_mode` | `regular` somma gli orientamenti e riempie dove la somma è diversa da zero. `even_odd` riempie le regioni coperte da un numero dispari di contorni. `close_holes` unisce tutti i contorni come solidi |
| `slice_closing_radius` | Espande e ritira la sezione del raggio indicato in mm prima delle compensazioni XY. Il valore 0 disattiva la chiusura. Con una modalità esplicita il raggio iniziale è 0,049 mm |
| `resolution` | Tolleranza di semplificazione delle sezioni in mm. Con 0 si conserva la geometria di partenza dopo la pulizia numerica. Se la chiave manca, il profilo usa 0,01 mm con `enable_arc_fitting=enabled` e 0 negli altri casi |

Senza `slicing_mode` resta attiva la convalida rigorosa con raggio iniziale nullo. Questa modalità rifiuta incroci e orientamenti incoerenti. Tutte le modalità richiedono un STL chiuso e sezioni ricostruibili. La chiusura unisce le due isole di `crack.stl` distanti 0,08 mm con il raggio di 0,049 mm e le conserva separate con 0,02 mm.

## G-code di simulazione

Il pannello **G-code di simulazione** regola solo il file esportato. L'anteprima conserva le coordinate e le quote nominali del modello.

| Chiave | Effetto |
|---|---|
| `use_relative_e_distances` | 1 usa incrementi di filamento con M83, impostazione locale iniziale. Con 0 il file imposta M82, azzera E e scrive valori cumulativi fino al successivo azzeramento dopo una retrazione |
| `enable_arc_fitting` | `disabled` (predefinito), `enabled` per i percorsi compatibili o `sparse_infill` per il solo riempimento sparso. Sono accettati anche i valori booleani precedenti |
| `gcode_add_line_number` | Con 1 aggiunge `N1 `, `N2 ` e così via a ogni riga del G-code simulato, inclusi commenti e righe vuote. Disattivato di default |
| `high_precision_gcode` | 0 scrive XYZ con 3 decimali ed E con 5. Con 1 usa 4 e 6 decimali e riporta l'errore di arrotondamento di E relativo sul movimento successivo ad alta precisione. Struttura e interfaccia dei supporti mantengono la precisione standard per XY ed E |
| `z_offset` | Somma un valore in mm a tutte le quote Z esportate, comprese le rampe delle giunzioni a sciarpa |
| `gcode_comments` | Aggiunge una descrizione a ogni comando. Con 0 restano l'avviso di simulazione e i marcatori per strato, ruolo, altezza e larghezza |
| `gcode_label_objects` | Scrive commenti di inizio e fine oggetto indipendenti dai commenti dettagliati |
| `exclude_object` | Aggiunge comandi di esclusione per Klipper, Marlin, Marlin 2 e RepRapFirmware. Repetier mantiene solo gli eventuali commenti |
| `exclude_object_tolerance` | Tolleranza di semplificazione del contorno Klipper da 0 a 5 mm. Il valore iniziale è 0,1 mm. Con 0 conserva tutti i vertici dell'inviluppo convesso |

Nel desktop attiva **Numera le righe del G-code** oppure usa `--gcode-add-line-number 1` con `inspect`. Il [confronto con il postprocessore di OrcaSlicer](docs/verification.md#numerazione-delle-righe-del-g-code) include anche comandi al cambio di ruolo e archi.

Omettendo `high_precision_gcode` si mantiene il formato locale a 6 decimali per XYZ e 7 per E. Il simulatore non interpreta comandi personalizzati del profilo.

### Tempi di cambio e trasporto del filamento

Nel simulatore puoi usare il comando letterale `T0` negli script di avvio macchina o filamento e negli script prima o dopo il cambio strato. Il primo `T0` aggiunge `machine_load_filament_time` alla durata dello strato, alla stima complessiva e al calcolo del costo. Le ripetizioni non richiedono un altro caricamento. Gli altri utensili restano esclusi dalla generazione di percorsi.

```sh
target/release/examples/inspect fixtures/cube.stl --machine-start-gcode T0 \
  --machine-load-filament-time 5 --time-cost 12 > cubo.simulation.gcode
```

Per analizzare un **G-code di riferimento** senza numerazione, con XYZ assolute in mm, usa `estimate --transitions`. L'esempio imposta due filamenti sullo stesso estrusore e mostra il rapporto JSON per una sequenza breve.

```sh
cat > scambio.json <<'JSON'
{
  "filament_map": [1, 1],
  "single_extruder_multi_material": true,
  "enable_prime_tower": true,
  "machine_load_filament_time": 5,
  "machine_unload_filament_time": 7,
  "filament_cooling_moves": [2, 4],
  "filament_toolchange_delay": [1.5, 0]
}
JSON
printf 'T0\nG1 X20 F600\nT1\nT1\nT0\n' | target/release/examples/estimate --transitions scambio.json
```

Si ottengono tre caricamenti, due scaricamenti e 29 s di transizioni. I filamenti `T0`, `T1` sono numerati da zero, gli estrusori in `filament_map` da uno. La mappa può avere fino a 64 voci. I valori per filamento accettano uno scalare o un vettore della stessa lunghezza della mappa. Le velocità di riscaldamento e raffreddamento sono per estrusore.

- `selections` riporta la riga, l'istante, il costo temporale e gli eventuali suggerimenti termici. Per due teste usa `"filament_map":[1,2]`, `"single_extruder_multi_material":false` e `"ooze_prevention":true`. Il programma ricorda il filamento caricato su ciascuna testa. `machine_tool_change_time` vale solo per un cambio fisico.
- `exchanges` descrive per ogni coppia il volume di compressione (*ramming*) e le fasi di trasporto previste con torre `type2` attiva. Le distanze sono in mm di filamento. Le durate teoriche restano separate dal totale perché nel file reale si trovano già i movimenti e le attese.
- Il rapporto legge le opzioni pertinenti da un JSON piatto. Non esegue script, non produce comandi e non genera percorsi multimateriale. Vedi [confronto, temperature e limiti](docs/verification.md#tempi-e-trasporto-del-filamento).

### Matrice di spurgo

Con due filamenti e un ugello condiviso puoi calcolare i volumi di spurgo in mm³ prima di applicare i moltiplicatori.

```sh
cat > colori.json <<'JSON'
{"filament_map":[1,1],"filament_colour":["#000000","#FFFFFF"],
 "nozzle_flush_dataset":0,"enable_prime_tower":true,"flush_multiplier":0.5}
JSON
target/release/examples/estimate --flush-matrix colori.json
printf 'T0\nT1\nT0\n' | target/release/examples/estimate --transitions colori.json
```

La matrice `[0,560,80,0]` si legge per righe. Dal nero al bianco occorrono 560 mm³, nella direzione inversa 80. Nel rapporto `selections[].change` i volumi dopo il moltiplicatore sono 280 e 40 mm³. `flush_length` è la lunghezza in mm del filamento in ingresso. `flush_lengths` contiene le quattro porzioni per gli script. Il rapporto distingue il filamento precedente da quello rimasto nell'ugello scelto (`resident`).

- `flush_volumes_matrix` prevale sulle altre fonti. Usa un quadrato per tutti gli estrusori oppure un blocco per ciascuno, in ordine di estrusore. Le liste di volumi accettano array o stringhe separate da virgole.
- In alternativa, `flush_volumes_vector` specifica una coppia uscita e ingresso per filamento. La prima coppia completa le voci mancanti. Senza liste esplicite, il calcolo usa `filament_colour` e la tabella `nozzle_flush_dataset` (0 standard, 1 doppio standard, 2 doppio ad alto flusso). Senza colori usa 140 + 140 mm³ per il cambio.
- `filament_nozzle_map` identifica gli ugelli a partire da zero all’interno di ogni testa. Gli slot misti restano virtuali. Il rapporto include `type1_preparation` per i cambi fisici con torre di tipo 1. `tower_mm3` indica il volume previsto prima delle eventuali assegnazioni ad altri percorsi. `tower_preview_mm3` è una stima per la torre con ugello condiviso.
- Il calcolo è destinato all’analisi offline. Il simulatore continua a produrre percorsi per un solo utensile. Vedi [confronti e limiti](docs/verification.md#spurgo-e-retrazione-al-cambio).

### Piano della torre per più filamenti

Il comando `estimate --transitions` analizza anche gli strati della torre se `enable_prime_tower` è attivo. Questo esempio alterna due filamenti e accorpa gli strati intermedi.

```sh
cat > torre.json <<'JSON'
{"filament_map":[1,1],"enable_prime_tower":true,"wipe_tower_wall_type":"rectangle",
 "filament_colour":["#000000","#ffffff"],"wipe_tower_extra_flow":"125%",
 "wipe_tower_extra_spacing":"150%","wipe_tower_sparse_layers_combination":true,
 "max_layer_height":0.4,"enable_tower_interface_features":1,
 "filament_tower_interface_print_temp":[-1,245],"filament_tower_interface_pre_extrusion_length":0.8}
JSON
printf 'T0\n;LAYER_CHANGE\nT1\n;LAYER_CHANGE\n;LAYER_CHANGE\n;LAYER_CHANGE\nT0\n' |
  target/release/examples/estimate --transitions torre.json
```

Con un ugello da 0,4 mm la linea di spurgo del tipo 2 è larga 0,625 mm. Il passo è 0,625 mm al primo strato e 0,9375 mm in seguito. I due strati intermedi da 0,2 mm diventano una sola passata da 0,4 mm sul terzo strato.

- `tower_plan` stima larghezza e profondità prima della rotazione e riporta il brim separatamente. `wall_candidates` usa gli indici T da zero. Nel profilo `wipe_tower_filament` vale zero per la scelta automatica, uno per il primo filamento.
- `tower_plan.layers` distingue cambio, riempimento intermedio, salto e accorpamento. Legge `;LAYER_CHANGE` o `;LAYER:n` e la prima indicazione `;HEIGHT:` dello strato. In assenza di altezze usa il profilo. Le selezioni senza marcatori appartengono al primo strato.
- `selections[].change.tower_change` riporta il volume aggiuntivo, la pre-estrusione e le condizioni termiche. Per il tipo 1 sono parametri da usare in caso di contatto fra materiali. La sola sequenza T non identifica i punti di contatto.
- Le indicazioni di velocità, corrente e temperatura sono stime offline. Il programma non invia comandi alla macchina e non aggiunge tempi al G-code già analizzato. Vedi [verifiche e limiti](docs/verification.md#piano-della-torre-per-più-filamenti).

### Ordine dei filamenti e destinazione dello spurgo

Il comando `inspect --material-plan` genera un rapporto JSON usando i percorsi dello slicing. Il file dei materiali è separato dall’eventuale `--profile` che definisce la geometria. Il calcolo mantiene la portata del lavoro di partenza. Per confrontare solo le sequenze, `estimate --order` legge da stdin i filamenti richiesti da ciascuno strato.

```sh
target/release/examples/inspect fixtures/cube.stl --density 100 --bottom 3 --top 3 \
  --material-plan examples/planning/materials.json > piano.json
printf '[[1,0],[0,1],[0,1]]\n' | target/release/examples/estimate --order examples/planning/materials.json
```

- L’esempio assegna le pareti esterne al secondo filamento e le superfici al primo. Sul cubo di dieci strati si ottengono dieci cambi dopo la selezione iniziale. Il profilo usa numeri da uno. Gli indici T nell’input per strato e nel rapporto partono da zero e devono essere distinti nello strato. I filamenti virtuali richiedono una ricetta di miscelazione.
- Con `toolchange_ordering=cyclic`, la stringa `toolchange_cyclic_order` può indicare ad esempio `2,1`. I filamenti omessi seguono in ordine crescente. Per applicare il ciclo anche al primo strato usa `toolchange_cyclic_first_layer=1`. Il cubo ha un solo materiale di parete esterna. Il riordino fra più materiali di adesione con `first_layer_print_sequence` si può provare su liste esplicite con `--order`.
- `other_layers_print_sequence_nums=1` e `other_layers_print_sequence=[3,7,2,1]` impongono il secondo filamento prima del primo dal terzo al settimo strato inclusi. Più intervalli vanno concatenati in gruppi di uguale lunghezza. Prevale l’ultimo applicabile. Ogni elemento delle sequenze numeriche è compreso fra 0 e 16, estremi di strato inclusi, come nella CLI 2.5.4.
- `flush_into_infill`, `flush_into_support` e `flush_into_objects` consentono di usare rispettivamente riempimento sparso, supporti automatici e l’intero oggetto. In `layers[].selections[]`, `assigned_mm3` conta i percorsi interi e `credited_mm3` la quota che riduce lo spurgo. `model_mm3_by_slot` ripartisce il volume estruso nello strato, inclusi supporti e adesione.
- Il piano può includere più regioni del modello. Il G-code simulato resta a utensile singolo e non contiene i movimenti XY della torre. Vedi [confronti e limiti](docs/verification.md#ordine-dei-filamenti-e-destinazione-dello-spurgo).

### Filamenti per volume e intervallo di altezza

Nella scheda **Materiali** di **Prepara → Volumi e modificatori** attiva solo le voci da cambiare. Scegli il numero di filamento a partire da 1. Usa 0 per mantenere la scelta ereditata. Salva il 3MF per conservare i valori. Le stesse voci sono disponibili in **Intervalli di altezza → Materiali**.

| Percorso | Chiave |
|---|---|
| Parete esterna e pareti in sbalzo | `outer_wall_filament_id` |
| Pareti interne | `inner_wall_filament_id` |
| Riempimento rado | `sparse_infill_filament_id` |
| Pieno interno e ponti | `internal_solid_filament_id` |
| Superficie superiore e stiratura | `top_surface_filament_id` |
| Superficie inferiore | `bottom_surface_filament_id` |

Per esempio, [materials.json](examples/planning/materials.json) assegna la parete esterna al secondo filamento. Sul cubo con strati da 0,2 mm questo comando la riporta al primo dal terzo al settimo strato.

```sh
target/release/examples/inspect fixtures/cube.stl --density 100 --bottom 3 --top 3 \
  --layer-range 0.4,1.4,0.2,outer_wall_filament_id=1 \
  --material-plan examples/planning/materials.json > piano-locale.json
```

Nel JSON, `layers[].order` e `model_mm3_by_slot` numerano i filamenti da zero. La pittura ha la precedenza sulla selezione locale. Il piano segnala i filamenti utilizzati che mancano nella mappa o non hanno una ricetta di miscelazione valida. La [verifica con OrcaSlicer](docs/verification.md#filamenti-per-regione) confronta anche i volumi di materiale.

### Miscele e gradienti

Prepara il modello, carica [gradient.json](examples/planning/gradient.json) come bozza nell’editor dei profili e apri **Miscele e gradienti**. Seleziona lo strato e premi **Calcola miscela**. La bozza è un piano materiali separato dalle impostazioni geometriche. I pulsanti del pannello portano alle colonne da modificare in JSON.

```sh
target/release/examples/inspect fixtures/cube.stl --material-plan examples/planning/gradient.json > gradient-report.json
target/release/examples/plate examples/planning/gradient-plate.json --report > gradient-plate-report.json
printf '[[2],[2],[2],[0],[2],[2]]\n' | target/release/examples/estimate --order examples/planning/gradient.json
```

Nell’esempio il terzo filamento è virtuale. `filament_map` e `filament_is_mixed` includono anche questo slot. `filament_mixed_components` indica i filamenti fisici con numeri a partire da 1. I componenti devono essere distinti e dello stesso tipo. `filament_mixed_sublayer_ratios` accetta pesi positivi come `3,2` o la stringa vuota per parti uguali. Usa una voce per ogni slot, comprese quelle vuote.

- Con `enable_mixed_color_sublayer` disattivato si alternano strati interi tenendo conto dello spessore. Con la suddivisione attiva il primo strato resta intero.
- Con due componenti, `filament_mixed_gradient` attiva il gradiente. `filament_mixed_gradient_range` indica le proporzioni iniziale e finale del primo componente. Una curva in `filament_mixed_gradient_curve` ha precedenza sull’intervallo per i sottostrati. Separa i punti con `|` e usa il formato `x,y` oppure `x,y,pendenza_entrante,pendenza_uscente`. Una pendenza vuota o `nan` lascia il calcolo automatico.
- `filament_mixed_gradient_per_part` fa progredire il gradiente separatamente per ogni istanza del piatto. Nel [piatto di esempio](examples/planning/gradient-plate.json) i due pezzi terminano agli strati 10 e 20. Il campo `materials` del manifesto si usa con `--report` e restituisce un piano per passata.
- Nel rapporto `layers[].mixtures` mostra lo slot virtuale, la parte e gli spessori dei componenti. Gli indici del rapporto partono da zero. `model_mm3_by_slot` contiene solo volumi assegnati a filamenti fisici. Il piano non genera G-code multicolore. Vedi [confronto e limiti](docs/verification.md#miscele-e-gradienti).

### Assegnazione per due estrusori

Prepara il modello con le impostazioni geometriche abituali. Nell’editor del profilo carica [grouping.json](examples/planning/grouping.json) come bozza e apri **Assegnazione dei filamenti · due estrusori**. **Confronta assegnazioni** misura i percorsi già preparati. Le due caselle aggiornano la bozza. Puoi salvare i parametri e ripetere il confronto. Il piano non cambia la simulazione in corso.

```sh
target/release/examples/inspect fixtures/cube.stl --density 100 --bottom 3 --top 3 \
  --material-plan examples/planning/grouping.json > piano.json
printf '[[0,1],[1,0],[1,2],[0,2]]\n' | target/release/examples/estimate --order examples/planning/grouping.json
```

- In `grouping` confronta `input_cost` con `suggested_cost`. Un punteggio inferiore favorisce la proposta. Il punteggio pesa spurgo e tempi di trasporto. La durata reale della stampa dipende anche dalle traiettorie e dalla macchina.
- `enable_filament_dynamic_map` ricalcola l’assegnazione quando cambia l’insieme dei filamenti necessari. Richiede `Auto For Flush` e due diametri configurati. `ranges` riporta intervalli inclusivi di strati, ordine e mappa per intervallo. Gli strati nel JSON partono da 0, nell’editor da 1. Ogni voce di `filament_map` indica un estrusore a partire da 1, in ordine T0, T1, ecc.
- Per una sola mappa statica disattiva `enable_filament_dynamic_map`. Con `group_algo_with_time` puoi specificare nel file dei materiali anche `"group_print_seconds": [[120,2],[4,100],[20,20]]`. È un campo locale per misure o stime esplicite, una riga per filamento e una colonna per testa. I valori sono i secondi di stampa per l’intero lavoro, esclusi i cambi. Senza tabella il contributo è zero. La scelta dinamica ignora questi tempi globali.
- La ricerca considera due estrusori distinti con un ugello ciascuno dello stesso diametro. `filament_printable` usa le maschere 1 per la prima testa, 2 per la seconda e 3 per entrambe. Il rapporto principale, inclusi gli script, continua a usare la mappa in ingresso. Per provare una proposta statica copia la mappa da `grouping.ranges[0].filament_map` in un profilo dei materiali separato. [Prove e limiti](docs/verification.md#assegnazione-per-due-estrusori).

### Ugelli, caricatori e adescamento

Il [profilo di esempio](examples/planning/priming.json) usa due filamenti PLA, una testa con un ugello standard e uno ad alta portata e un caricatore da quattro posti.

```sh
target/release/examples/inspect fixtures/cube.stl --density 100 --bottom 3 --top 3 \
  --material-plan examples/planning/priming.json > piano.json
printf 'T0\nT1\nT0\n' | target/release/examples/estimate --transitions examples/planning/priming.json
```

- In entrambi i rapporti, `hardware.heads` descrive gli estrusori fisici. `extruder_ams_count` usa il formato `posti#caricatori`. Per esempio `4#1|2#2` offre otto posti. Con `has_filament_switcher` il limite per il raggruppamento sale almeno al numero di filamenti. Il piano mantiene le assegnazioni statiche richieste.
- `extruder_nozzle_stats` elenca le quantità per tipo di ugello. Per un estrusore `Hybrid`, `Standard#1|High Flow#1` genera due gruppi. Senza statistiche si usa `extruder_max_nozzle_count`. Il rapporto ricostruisce `hardware.filament_map_2` dagli indici di estrusore e dalle varianti del processo. Il valore salvato da un vecchio progetto viene ignorato.
- Con la torre di tipo 2 e `single_extruder_multi_material_priming`, il piano avvia l’adescamento con T0 e lascia T1 caricato per la prima parete del cubo. `startup.sections` contiene le posizioni iniziali in mm e i volumi di pulizia richiesti in mm³. `changes` conta i dieci cambi durante la stampa. `startup.total_changes` include anche il cambio durante l’adescamento.
- Il piatto indicato nel file dei materiali prevale sul piatto della geometria per questa stima. Con `--order` il piatto predefinito è 200 × 200 mm. I punti di partenza sono indicativi e non includono il controllo delle collisioni. Vedi [verifiche e limiti](docs/verification.md#ugelli-caricatori-e-adescamento).

### Anteprima del cambio filamento

Il [profilo di esempio](examples/planning/change.json) usa due PLA e una torre di tipo 1. Il cubo si trova al centro di un piatto da 200 mm. Il piano descrive la selezione iniziale e dieci cambi.

```sh
target/release/examples/inspect fixtures/cube.stl --density 100 --bottom 3 --top 3 \
  --position-x 86 --position-y 86 --material-plan examples/planning/change.json > cambio.json
```

- `travel_points_mm` contiene tre punti XY. Nell’esempio la posizione di scarico a X97 cadrebbe nel modello. Il passaggio si sposta a X94, a 2 mm dal bordo sinistro. `estimate --order` non dispone della geometria e considera libero l’intervallo da 0 a 255 mm.
- `change_scripts` contiene il testo espanso di `change_filament_gcode` per ogni selezione su un piano con più filamenti. Gli indici partono da zero. Prima del primo strato `layer` vale −1 e alla prima selezione `from` vale `null`. Con `manual_filament_change` la prima chiamata viene omessa. `selects_tool` verifica l’ultimo comando numerico T a inizio riga.
- Lo script e `start_end_points` possono provenire da `--profile`. I valori del file dei materiali prevalgono. Inserire qui anche i dati delle teste, le retrazioni e i valori per filamento. Sono disponibili condizioni, aritmetica, riferimenti come `{nozzle_temperature[next_extruder]}` e la forma `[next_extruder]`. Un’espressione non supportata nel ramo eseguito interrompe l’anteprima.
- Il testo generato rimane nel rapporto JSON. Il G-code di simulazione contiene al massimo lo script sorgente come commento di configurazione. Il piano non controlla le collisioni e non fornisce comandi convalidati per una stampante. Vedi [confronto e limiti](docs/verification.md#anteprima-del-cambio-filamento).

### Dati stampante e filamento

Applica [identity.json](examples/identity.json) nell’editor dei profili e apri **Dati stampante e filamento**. Il campione mostra il colore del PETG. L’ugello in acciaio temprato vale 55 HRC. Passando a `brass` compare un avviso perché il materiale richiede almeno 45 HRC. Impostando `nozzle_temperature` a 210 °C compare un secondo avviso per gli strati successivi al primo. Il simulatore lascia invariate le temperature richieste.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/identity.json > petg.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/identity.json --gcode-skip-config-block 1 > breve.simulation.gcode
target/release/examples/inspect --list-options > opzioni.tsv
```

Entrambi i file contengono il messaggio `M117 Core One PETG #287FC6`. Il primo riporta anche i dati espliciti del gruppo tra `; CONFIG_BLOCK_START` e `; CONFIG_BLOCK_END`, **incluse eventuali note**. Prima di condividere il file puoi omettere il blocco con `gcode_skip_config_block=1`. I messaggi richiesti dagli script rimangono nel file. In assenza di dati del gruppo il blocco resta vuoto e viene omesso.

Il TSV elenca nome, tipo, tecnologia e stato. `profile` indica i 193 campi del gruppo dati, compresi quelli usati solo per [analizzare i cambi di filamento](#tempi-di-cambio-e-trasporto-del-filamento), `preset` le 54 chiavi della [libreria locale](#libreria-di-preset-locali), `active` le altre chiavi riconosciute e `inactive` le [chiavi in attesa di implementazione](docs/options.md). Il supporto può essere parziale. Per esempio `print_sequence` si può usare nelle condizioni, ma il simulatore prepara un solo oggetto. I valori di essiccazione sono consultabili anche per più modalità dello stesso filamento, ad esempio `{filament_dev_ams_drying_temperature[2]}` per il terzo valore. Il programma non controlla il dispositivo.

### Dispositivi ed estensioni

Nell’editor del profilo apri **Dispositivi ed estensioni · verifica offline** oppure esegui il controllo da terminale, anche senza un modello 3D.

```sh
cargo run --locked --release --example inspect -- --integrations examples/planning/integrations.json
```

[Il profilo di esempio](examples/planning/integrations.json) usa PrusaLink con autenticazione utente, senza credenziali. Il rapporto conferma le impostazioni per l’agente e per la prima estensione. La seconda ha `reference=false` perché manca nel manifest `plugins`. La presenza di un riferimento non garantisce che l’estensione sia installata. RustSlicer rimane offline e non esegue script o plugin. [Dettagli e confronto con OrcaSlicer](docs/verification.md#dispositivi-ed-estensioni).

**Salva copia** conserva in chiaro nel JSON gli indirizzi, le credenziali e gli script del profilo. Il pulsante **Salva senza dispositivi ed estensioni** crea un nuovo file senza le 19 opzioni di questo gruppo. Prima di condividerlo controlla anche le note, i percorsi, le macro e gli altri campi liberi. La verifica CLI mostra solo i tipi predefiniti, i conteggi e gli indicatori di presenza. Per i parametri del dispositivo usa il file di profilo ed evita di passare segreti sulla riga di comando.

### Etichette ed esclusione dell'oggetto

Attiva **Etichetta oggetto nei commenti** e **Comandi di esclusione oggetto** oppure importa [labels.json](examples/labels.json). I due interruttori partono disattivati per conservare i file di simulazione esistenti. OrcaSlicer 2.5.4 attiva inizialmente le etichette nei commenti.

```sh
target/release/examples/inspect fixtures/cylinder.stl --profile examples/labels.json > cylinder.simulation.gcode
target/release/examples/inspect fixtures/bracket.stl --gcode-flavor marlin2 --exclude-object 1 > bracket.simulation.gcode
```

Per Klipper cerca `EXCLUDE_OBJECT_DEFINE` all'inizio del file. Il contorno identifica il modello sul piatto, anche se formato da più isole. Riducendo la tolleranza aumenti il dettaglio del contorno senza modificare i movimenti. Marlin e RepRapFirmware usano `M486`. L'unica istanza comprende modello, supporti e raft. Skirt e brim precedono il blocco dell'oggetto.

Il nome nei commenti viene dal progetto 3MF oppure dal nome del file, senza cartelle. L'esportazione 3MF lo conserva. Il simulatore produce i marcatori per l'analisi del file e non comunica con la stampante.

### Flusso nelle aree piccole e pressure advance

[flow.json](examples/flow.json) mostra le due regolazioni, entrambe disattivate all'avvio. I dati sono illustrativi. Per confrontare i file con e senza compensazione sullo stesso modello usa

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/flow.json > flow.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/flow.json --small-area-infill-flow-compensation 0 > plain.simulation.gcode
```

**Flusso nelle aree piccole** riduce l'estrusione in base alla lunghezza di ogni segmento o arco. Con `small_area_infill_flow_compensation` attivo, la curva di serie conserva il 61,45% del flusso su 0,4 mm, il 95,20% su 5 mm e il 100% da 10 mm in poi. Il calcolo segue il limite volumetrico e precede l'arrotondamento di E. Con i commenti attivi, cerca `Old Flow Value` per vedere l'estrusione originale in mm di filamento e la lunghezza del tratto in mm.

La correzione riguarda fondo sul primo strato, solido interno e superficie superiore con motivi rettilinei, rettilinei allineati, monotoni o a linee monotone. Include i raccordi fra le righe. Le pareti, i ponti, gli interstizi, la stiratura e il riempimento sparso mantengono il proprio flusso.

Per personalizzare `small_area_infill_flow_compensation_model` premi **Modifica dati…**. Inserisci almeno due righe con lunghezza in mm e fattore separati da una virgola. Usa il punto decimale. Entrambe le colonne devono crescere, la prima lunghezza deve essere zero e l'ultimo fattore deve essere uno. Premi **Applica dati**. In JSON puoi usare `["0,0", "1,0.5", "8,1"]` o la stringa `"0,0;1,0.5;8,1"`.

**Pressure advance** imposta un parametro del firmware per compensare i cambi di pressione durante l'estrusione. Non cambia la quantità E esportata. Con il modello adattivo, le passate a larghezza variabile del solido interno usano la sezione media ponderata per lunghezza. Il lato rettilineo e l’anello dell’angolo possono quindi avere due valori diversi anche quando condividono un estremo.

| Opzione | Uso |
|---|---|
| `enable_pressure_advance`, `pressure_advance` | Abilita il comando iniziale e imposta il valore base, compreso tra 0 e 2. Il valore di serie è 0,02 |
| `adaptive_pressure_advance` | Aggiorna il valore usando portata volumetrica e accelerazione del percorso. Richiede anche l'abilitazione generale |
| `adaptive_pressure_advance_model` | Una tripla per riga in una stringa. Inserisci PA, mm³/s e mm/s². Usa almeno due portate distinte per ciascuna accelerazione. Le misure mancanti o il modello predefinito a zeri lasciano il valore base |
| `adaptive_pressure_advance_overhangs` | Aggiorna il valore anche dentro la stessa passata, ad esempio lungo una parete rastremata |
| `adaptive_pressure_advance_bridges` | Imposta un valore fisso sui ponti esterni e sulle pareti a sbalzo. Zero usa il modello adattivo. I ponti interni seguono il modello |

Marlin e Marlin 2 usano M900, Klipper usa SET_PRESSURE_ADVANCE, RepRapFirmware usa M572 e Repetier usa M233. Il calcolo usa la velocità di estrusione dopo il limite volumetrico e il rallentamento per raffreddamento, se attivo. Vedi [confronti e limiti](docs/verification.md#compensazione-del-flusso-e-pressure-advance).

### Ugelli di grande diametro

In **Larghezza e interstizi** puoi impostare un ugello da 0,1 a 8 mm. La larghezza di linea, le pareti, i riempimenti, i supporti e il primo strato accettano da 0,15 mm a cinque volte il diametro. I ponti con larghezza esplicita hanno come massimo il diametro stesso. Le percentuali fanno riferimento all’ugello. Per esempio, con un ugello da 4 mm, `120%` corrisponde a 4,8 mm. Imposta l’altezza dello strato e quella iniziale entro il diametro dell’ugello. Il limite di 8 mm copre gli ugelli singoli osservati nei cataloghi 2.5.4.

Usa un modello abbastanza grande per la larghezza scelta. Con ugelli da 5 o 8 mm il cubo di prova da 8 mm può risultare troppo sottile. Il [confronto delle pareti](docs/verification.md#ugelli-di-grande-diametro-e-abbinamenti) include provini a dimensione variabile.

### Materiale e ritiro

Nell’app apri **Materiale e ritiro**. Se un provino da 100 mm si raffredda fino a 98 mm, imposta 98% sull’asse interessato. Il motore moltiplica le coordinate per 100/98 prima del taglio. Dopo la simulazione la sezione **Materiale depositato** mostra la stima per il lavoro completo.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/material.json > material.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/material.json \
  --pellet-modded-printer=1 --pellet-flow-coefficient=0.5 > pellet.simulation.gcode
```

| Chiave | Significato |
|---|---|
| `filament_shrink` | Percentuale XY residua, da 50% a 150%, inizialmente 100%. La scala ha origine nello zero XY del file. La traslazione sul piatto rimane invariata |
| `filament_shrinkage_compensation_z` | Percentuale Z residua con gli stessi limiti. La base resta sul piatto. Con un valore diverso da 100% il motore seleziona l’ultimo strato in base alla quota mediana. Con `precise_z_height=1` prova a raggiungere la quota finale distribuendo la correzione sugli ultimi cinque strati |
| `filament_diameter` | Diametro del filamento o del pistone in mm da 0,5 a 100, inizialmente 1,75. Per una siringa si usa il diametro interno del cilindro |
| `pellet_modded_printer`, `pellet_flow_coefficient` | Attivando i pellet, il coefficiente di avanzamento per mm³ prevale sul diametro. Il valore iniziale è 0,4157. Il diametro equivalente √(4/(π × coefficiente)) deve rientrare negli stessi limiti del filamento |
| `filament_density`, `filament_cost` | Densità in g/cm³ e prezzo al kg nella valuta scelta. Zero indica un dato mancante. Per mostrare il costo nell’app servono entrambi i valori |

La scala si applica al modello e ai suoi fori prima delle compensazioni dimensionali in mm. Verifica l’ingombro sul piatto, soprattutto se lo STL è lontano dall’origine. Il controllo del volume considera le dimensioni corrette.

La stima di un solo estrusore somma le deposizioni prima dell’arrotondamento di E. Include archi, flussi per ruolo, supporti, raft, brim e skirt. Esclude retrazioni, pulizia e movimenti a vuoto. Con densità, prezzo o pellet attivi il simulatore aggiunge anche i totali in coda al file. Vedi [misure e limiti](docs/verification.md#ritiro-e-consumo-di-materiale).

### Portata volumetrica del filamento

Nel pannello **Portata volumetrica del filamento** imposta un massimo in mm³/s. In **Ponti interni** imposta la velocità a zero per ricavarla dalla portata. Con il [profilo di esempio](examples/volumetric.json) il ponte del cubo da 8 mm passa da 31,83 a 17,19 mm/s quando attivi **Portata adattiva**. La quantità di materiale rimane invariata.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/volumetric.json > adaptive.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/volumetric.json --filament-adaptive-volumetric-speed=0 > fixed.simulation.gcode
```

- `internal_bridge_speed` accetta `0` e `0%` per la modalità automatica. Se nel profilo manca `filament_max_volumetric_speed`, questa modalità usa il valore iniziale di OrcaSlicer di 2 mm³/s. Con una velocità esplicita, il simulatore mantiene il comportamento precedente senza limite se il massimo è assente o nullo.
- `filament_adaptive_volumetric_speed` attiva il calcolo sperimentale. `volumetric_speed_coefficients` è una stringa di sei numeri separati da spazi, anche dentro un array di un elemento. Con altezza *h* e larghezza *l* del cordone in mm, il risultato in mm³/s è *a h² + b l² + c h l + d h + e l + f*. Servono coefficienti adatti al materiale e all'ugello. I numeri dell'esempio servono solo per la simulazione.
- La modalità automatica usa il minore tra massimo del filamento e risultato del calcolo. Se mancano i dati, il numero di coefficienti validi è diverso da sei o sono tutti zero, usa il massimo fisso. Il simulatore rifiuta i coefficienti non finiti e le velocità automatiche che produrrebbero un avanzamento nullo o negativo.

Come in OrcaSlicer 2.5.4, le velocità esplicite delle pareti, anche a larghezza variabile, restano soggette al massimo fisso. La velocità effettiva può cambiare per raffreddamento o risonanza. Vedi [confronto dei comandi F](docs/verification.md#portata-volumetrica-adattiva).

### Velocità delle pareti e variazione di portata

[Il profilo di esempio](examples/rates.json) abilita entrambe le funzioni sul cubo da 8 mm. Per confrontare le velocità della parete esterna con e senza regolazione della portata usa

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/rates.json > rates.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/rates.json --max-volumetric-extrusion-rate-slope=0 > resonance.simulation.gcode
```

| Opzione | Effetto sul G-code simulato |
|---|---|
| `resonance_avoidance` | Sposta la velocità della parete esterna al limite più vicino dell'intervallo. A parità di distanza sceglie il superiore. Disattivato all'avvio |
| `min_resonance_avoidance_speed`, `max_resonance_avoidance_speed` | Limiti in mm/s, inizialmente 70 e 120. Il simulatore accetta valori ordinati da 0,01 a 5000 |
| `max_volumetric_extrusion_rate_slope` | Limita la variazione della portata in mm³/s². Zero disattiva la funzione. Un valore positivo esclude la conversione in archi |
| `max_volumetric_extrusion_rate_slope_segment_length` | Lunghezza di riferimento per suddividere le rampe, da 0,5 a 5 mm. Il valore iniziale è 3 mm. Ridurlo aumenta il numero di comandi |
| `extrusion_rate_smoothing_external_perimeter_only` | Regola solo le pareti esterne e a sbalzo. Le altre estrusioni possono ancora vincolare la velocità in ingresso o in uscita |

**Attenzione al limite di portata.** OrcaSlicer 2.5.4 evita la risonanza dopo aver applicato il limite volumetrico. Nella metà superiore dell'intervallo questo può aumentare la velocità oltre il limite del filamento. Per esempio, con un cordone da 0,4 × 0,2 mm e limite di 7 mm³/s, una richiesta di 125 mm/s scende a circa 98 mm/s e poi sale a 120 mm/s. Rust riproduce questo comportamento nella simulazione. Le regolazioni successive degli sbalzi, della portata e del raffreddamento possono ancora abbassare la velocità.

Le rampe modificano la suddivisione dei movimenti esportati. L'anteprima conserva i percorsi originali. Il calcolo tiene conto del volume effettivo dei tratti corti e delle variazioni di larghezza delle pareti. Vedi [misure e limiti](docs/verification.md#risonanza-e-variazione-di-portata).

### Temperature di stampa

Apri **Temperature di stampa** e attiva **Riscaldamento automatico nel G-code simulato** oppure importa [temperature.json](examples/temperature.json). Ogni chiave termica descritta qui attiva i comandi per un estrusore. In assenza di tali chiavi i profili mantengono l'esportazione precedente. I valori sono interi in °C. I limiti dei campi seguono il formato del profilo e non indicano le temperature sicure per una macchina reale.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/temperature.json > temperature.simulation.gcode
```

Per l'ugello usa `nozzle_temperature_initial_layer` e `nozzle_temperature` (200 °C iniziali per entrambe). Seleziona un piatto con `curr_bed_type`. La configurazione conserva i valori degli altri piatti. Per il primo strato aggiungi `_initial_layer` alla chiave di tabella, per esempio `textured_plate_temp_initial_layer`.

| Piatto | Chiave dal secondo strato | Predefinito per entrambi i campi |
|---|---|---|
| Cool Plate (iniziale) | `cool_plate_temp` | 35 °C |
| Textured Cool Plate | `textured_cool_plate_temp` | 40 °C |
| Engineering Plate | `eng_plate_temp` | 45 °C |
| High Temp Plate | `hot_plate_temp` | 45 °C |
| Textured PEI Plate | `textured_plate_temp` | 45 °C |
| Supertack Plate | `supertack_plate_temp` | 35 °C |

- All'inizio la simulazione emette M190 per il piatto e M104 per l'ugello (G10 con RepRapFirmware). Klipper delega questi valori iniziali al codice di avvio. Con gli [script personalizzati](#avvio-fine-e-fotografie) il simulatore omette i comandi automatici già gestiti dalla macchina.
- Al secondo strato stampato, anche su raft, cambiano solo i valori necessari. Il valore zero omette il comando per l'ugello. Per il piatto un passaggio da una temperatura positiva a zero genera M140 S0.
- Con `support_chamber_temp_control` e `activate_chamber_temp_control` attivi e `chamber_temperature` positiva, M191 richiede l'attesa della camera. Se attiva, la ventola ausiliaria gira al massimo durante l'attesa. Il filtro parte dopo l'attesa. La sequenza finale predefinita include M104 S0 e, se si è riscaldata la camera, M141 S0.

I comandi rappresentano valori richiesti. La simulazione non stima il tempo necessario al riscaldamento. Vedi [confronto con OrcaSlicer](docs/verification.md#temperature-di-stampa).

### Raffreddamento e ventilazione

Attiva **Raffreddamento automatico nel G-code simulato** nel pannello **Raffreddamento e ventilazione** oppure importa [cooling.json](examples/cooling.json). Ogni chiave della tabella attiva la simulazione delle ventole. In assenza di queste chiavi il controllo automatico conserva le velocità programmate. Gli [script di cambio strato](#ventole-al-cambio-strato) possono emettere comandi M106 indipendentemente.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/cooling.json > cooling.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/cooling.json --slow-down-for-layer-cooling=0 > fan-only.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/fan_timing.json > timing.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `slow_down_layers` | Salita lineare dalle velocità iniziali delle pareti e del riempimento, escluso il raft |
| `slow_down_for_layer_cooling`, `slow_down_layer_time`, `slow_down_min_speed`, `dont_slow_down_outer_wall` | Per arrivare al tempo minimo in secondi rallenta prima i tratti veloci. Puoi escludere la parete esterna. Il minimo in mm/s limita il rallentamento. Zero lo rende proporzionale |
| `fan_min_speed`, `fan_max_speed`, `fan_cooling_layer_time`, `reduce_fan_stop_start_freq` | La ventola varia tra massimo e minimo in funzione del tempo dello strato dopo il rallentamento. Oltre la soglia si spegne oppure resta al minimo |
| `close_fan_the_first_x_layers`, `initial_layer_fan_speed`, `full_fan_speed_layer` | Spegnimento iniziale e salita al valore calcolato. Il valore esplicito del primo strato richiede zero strati spenti |
| `fan_speedup_time`, `fan_speedup_overhangs` | Anticipo degli aumenti in secondi, limitato per impostazione iniziale alle pareti a sbalzo. Zero lo disattiva. Per compatibilità con OrcaSlicer 2.5.4 si usa il valore assoluto, con un minimo di 0,01 s se diverso da zero |
| `fan_kickstart` | Durata in secondi dell'impulso a piena potenza per il passaggio da 0 al 100%. Per incrementi minori la durata si riduce in proporzione. Zero lo disattiva |
| `part_cooling_fan_min_pwm` | Limite inferiore in percentuale solo per comandi diversi da zero |
| `enable_overhang_bridge_fan`, `overhang_fan_speed`, `overhang_fan_threshold`, `internal_bridge_fan_speed` | Raffreddamento di ponti e sbalzi. Con `0%` la soglia comprende le pareti esterne. Gli altri valori sono `10%`, `25%`, `50%`, `75%` e `95%` |
| `support_material_interface_fan_speed`, `ironing_fan_speed` | Velocità dedicata per interfaccia e stiratura. Come sul primo strato e sui ponti interni, −1 usa la regolazione automatica e 0 spegne la ventola |
| `auxiliary_fan`, `additional_cooling_fan_speed` | Ventola ausiliaria P2, spenta durante gli strati iniziali esclusi |
| `support_air_filtration`, `activate_air_filtration`, `activate_air_filtration_during_print`, `activate_air_filtration_on_completion`, `during_print_exhaust_fan_speed`, `complete_print_exhaust_fan_speed` | Comandi indipendenti di estrazione P3 all'inizio e alla fine, se il profilo prevede la filtrazione |

In **Tempi di risposta della ventola** puoi combinare anticipo e impulso come in [fan_timing.json](examples/fan_timing.json). Le due opzioni agiscono sulla ventola del pezzo. Gli aumenti possono anticipare fino all'inizio dello strato. Un impulso può continuare nello strato seguente. Il simulatore divide i movimenti G1 quando occorre inserire un comando M106, conservando il punto finale e la quantità di filamento. Per questi comandi ignora la durata degli archi. Nei cambi di strato diretti con la stessa velocità XY e Z può unire la salita e lo spostamento in un unico G1 XYZ, salvo retrazioni, rampe o deviazioni.

Il tempo stimato per il rallentamento parte dalla prima estrusione dello strato. Le velocità delle ventole sono percentuali. La simulazione non prevede la temperatura del materiale. Vedi [misure e limiti](docs/verification.md#raffreddamento-e-ventilazione).

### Accelerazione e jerk

Apri **Accelerazione e jerk** e attiva **Includi nel G-code di simulazione**. Anche l'importazione di una delle impostazioni di movimento qui sotto attiva i comandi. I vecchi profili che le omettono conservano l'esportazione precedente. Per provare lo stesso modello con due firmware usa [dynamics.json](examples/dynamics.json).

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/dynamics.json > marlin2.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/dynamics.json --gcode-flavor klipper > klipper.simulation.gcode
```

| Impostazione | Effetto nell'esportazione |
|---|---|
| `default_acceleration`, `default_jerk` | Valori generali in mm/s² e mm/s. Zero disattiva le variazioni per percorso della grandezza corrispondente |
| `initial_layer_acceleration`, `initial_layer_jerk` | Sostituzioni per il primo strato. Il secondo ripristina i valori generali |
| Pareti, superfici e riempimenti | L'accelerazione dei ponti in percentuale si riferisce alla parete esterna. Il solido interno e lo sparso usano quella generale. Il jerk del riempimento vale anche per i ponti interni |
| `travel_acceleration`, `travel_jerk` | Le percentuali dei primi spostamenti si riferiscono a questi valori. Dopo il primo strato i viaggi brevi verso la parete esterna usano i valori della parete. La soglia è `retraction_minimum_travel` |
| `emit_machine_limits_to_gcode` | Attiva il blocco iniziale sui firmware compatibili. Disattivarlo lascia in vigore i massimi applicabili alle variazioni durante la stampa |
| `machine_max_speed_*`, `machine_max_acceleration_*`, `machine_max_jerk_*` | Limiti sugli assi X, Y, Z ed E. I limiti vettoriali accettano anche coppie JSON come `[500, 300]`. Il blocco iniziale usa il primo valore. Il calcolo del carico sull’asse Y considera entrambi |
| `input_shaping_emit` | Nel blocco iniziale Marlin 2 usa frequenza e smorzamento separati per X e Y. RepRapFirmware usa quelli di X per entrambi e accetta il tipo di filtro. `Disable` azzera frequenza e smorzamento |

Per `gcode_flavor` scegli `marlin`, `marlin2`, `reprapfirmware`, `klipper` o `repetier`. Marlin 2 applica anche `default_junction_deviation` entro `machine_max_junction_deviation` in mm. Klipper condivide un limite di accelerazione tra stampa e viaggio. Con `accel_to_decel_enable` attivo il fattore `accel_to_decel_factor` regola anche la frazione minima a velocità costante.

Queste opzioni controllano i comandi di movimento. Le velocità F, la geometria e il consumo di filamento restano invariati. Il simulatore non calcola la risposta meccanica o la durata reale e non prepara il file per una stampante.

### Carico del piatto e cambio strato

In **Materiale e ritiro** imposta la densità del filamento in g/cm³. In **Carico del piatto mobile** inserisci la forza massima Y in newton (`machine_max_force_Y`) e la massa del piatto vuoto in grammi (`machine_bed_mass_Y`). In anteprima, seleziona uno strato per leggere la massa già depositata, il contributo dello strato precedente e il limite Y in mm/s². Il [profilo di esempio](examples/bed_load.json) aggiunge un messaggio di avanzamento e un comando M201 al cambio strato.

```sh
cargo build --release --example inspect --locked
python3 -B scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/cube.stl --profile examples/bed_load.json > load.simulation.gcode
```

Al primo strato il limite è il minimo dei valori di `machine_max_acceleration_y`. Dopo la prima deposizione il motore calcola anche `forza × 1.000.000 / (massa piatto + massa stampata)` e sceglie il minore dei due limiti. Nell’esempio il limite iniziale è 1.800 mm/s², poi scende a circa 1.500 mm/s². La sola configurazione del carico non modifica le velocità. Per emettere il comando nella simulazione usa `M201 Y{round(curr_y_acceleration_limit)}` in `layer_change_gcode`.

`machine_max_printed_mass` imposta separatamente il peso massimo stampabile in grammi. Il controllo include l’ultimo strato, skirt, brim, raft e supporti. Esclude il peso del piatto e le retrazioni. Un eccesso impedisce la preparazione del lavoro. Zero disattiva il limite. Con densità zero la massa rimane sconosciuta e il programma mostra un avviso se il controllo è attivo.

I due campi di testo del profilo JSON accettano fino a 4.096 byte ciascuno. `before_layer_change_gcode` precede l’eventuale azzeramento automatico dell’estrusore e `layer_change_gcode` lo segue. Entrambi compaiono prima dei movimenti dello strato.

| Dove | Variabili e sintassi |
|---|---|
| Entrambi | `[layer_num]` parte da zero, `{layer_num+1}` parte da uno, `[total_layer_count]` comprende il raft. `[layer_z]` e `[max_layer_z]` indicano le quote del modello senza offset macchina. `[extruded_weight_total]` e `[extruded_volume_total]` sono i totali già depositati in g e mm³ |
| Dopo il cambio | `[curr_accumulated_mass]`, `[previous_layer_mass]` con alias `[curr_layer_mass]`, `[curr_y_acceleration_limit]`. Gli identificativi `current_nozzle_id`, `current_filament_id` e `most_used_physical_extruder_id` valgono zero |
| Tabelle | `{interpolate_table(layer_z, (0,4000), (2,2000))}` interpola linearmente. Sono ammessi anche `extruded_weight_total` come ingresso e coppie numeriche non negative ordinate per ascissa. L’intervallo deve coprire gli strati in cui la tabella viene usata |

Il simulatore accetta commenti, messaggi M117/M118, azzeramento G92 E0 in modalità relativa (anche dopo il primo strato con `{if layer_num != 0}`) e alcuni formati di M201, M73 L, M991 S0 P e SET_PRINT_STATS_INFO. Se incontra una riga o una variabile non supportata conserva l’intero campo nel JSON e lo segnala fra quelli inattivi. Il linguaggio completo delle macro, le chiamate esterne e i percorsi personalizzati restano esclusi. Vedi [verifica sul carico](docs/verification.md#carico-del-piatto-mobile).

Prima e dopo il cambio strato sono disponibili anche `_BEFORE_LAYER_CHANGE`, `_AFTER_LAYER_CHANGE Z={layer_z}`, `_ON_LAYER_CHANGE LAYER={layer_num + 1}`, `TIMELAPSE_TAKE_FRAME` e `DEFECT_DETECTION_DETECT`. Per riportare insieme il numero totale e quello corrente usa `SET_PRINT_STATS_INFO TOTAL_LAYER={total_layer_count} CURRENT_LAYER={layer_num+1}`. Il primo strato ha indice zero.

In `before_layer_change_gcode` puoi sollevare la testina prima del primo percorso con il [blocco dei profili Vivedino](docs/verification.md#sollevamento-iniziale-e-parcheggio-con-segno-positivo).

```gcode
{if layer_num <= 0}
G91
G1 Z+10 F1200
G90
{endif}
```

Il blocco può comparire una sola volta, fuori da altre condizioni. Accetta anche `layer_num == 0`. Z e F devono essere numeri positivi espliciti entro i limiti del [parcheggio](#parcheggio-a-fine-stampa). Gli altri assi restano fermi. La simulazione non verifica lo spazio libero sopra la testina.

### Avvio, fine e fotografie

Carica [lifecycle.json](examples/lifecycle.json) nel pannello **Profilo JSON**. L’esempio mostra il tempo e il materiale nell’intestazione, il controllo dei primi tre strati e un messaggio per foto. Per vedere solo i comandi della simulazione che interessano l’esempio esegui

```sh
cargo build --locked --release --example inspect
python3 -B scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/cube.stl --profile examples/lifecycle.json | grep -E '^([;] (Durata|Filamento)|M1[0149][0479] )'
```

| Campo | Comportamento |
|---|---|
| `file_start_gcode` | Commenti e messaggi dopo l’avviso di simulazione. `{print_time_total_sec}` usa la stima del movimento. Sono disponibili anche le componenti `print_time_day`, `print_time_hour`, `print_time_minute`, `print_time_sec`, la lunghezza in metri `used_filament_length`, il peso in grammi `total_weight` e il costo `total_cost` |
| `machine_start_gcode` | Inizio del lavoro. Un comando M104/M109, M140/M190 o M141/M191 nel ramo effettivamente emesso sostituisce la richiesta automatica iniziale per l’ugello, il piatto o la camera. Con RepRapFirmware vale anche G10 S per l’ugello |
| `filament_start_gcode`, `filament_end_gcode` | Una stringa o una lista con un solo script attivo. All’avvio del filamento `layer_num` vale −1 e `layer_z` vale 0. Alla fine valgono l’ultimo indice e la quota stampata |
| `machine_end_gcode` | Segue la fine del filamento. Se specificato, anche vuoto, sostituisce lo spegnimento predefinito dell’ugello |
| `time_lapse_gcode`, `timelapse_type`, `farthest_point_timelapse` | In modalità tradizionale (`0`, anche `2` per i vecchi profili) su CoreXY si può inserire una foto nel percorso in prossimità del punto più lontano dall’origine. Su una macchina generica resta anche la chiamata ordinaria. Per distinguere le due usa `{if timelapse_inline_photo}`. Il tipo `1` disabilita la scelta del punto più lontano. Su i3 la chiamata avviene prima del riempimento o alla fine delle estrusioni |
| `enable_wrapping_detection`, `wrapping_detection_gcode`, `wrapping_detection_layers`, `head_wrap_detect_zone` | Senza torre il controllo attivo richiama lo script a ogni strato. Per limitarlo usa `{if layer_num < wrapping_detection_layers}`. La variabile `in_head_wrap_detect_zone` segnala se il poligono di controllo interseca il contorno stimato dell’ingombro |

Sono ammessi commenti, M117/M118, condizioni `if`, `elsif`, `else`, `endif`, comandi termici e alcune forme di controllo delle ventole e di pressure advance. Per le foto sono ammessi anche `TIMELAPSE_TAKE_FRAME`, `M240` e `M971 S11 C11 O0`. I movimenti fuori dallo [spurgo iniziale](#spurgo-prima-del-primo-strato) e dal [parcheggio finale](#parcheggio-a-fine-stampa) e le macro sconosciute, anche in un ramo inattivo, disattivano tutto il campo. Un’espressione attiva con valore fuori intervallo blocca la preparazione. Il limite è 16 KiB per script e per singola espansione, 16 MiB complessivi per questi eventi. Nessun dispositivo viene azionato. Vedi [confronto e limiti](docs/verification.md#script-di-avvio-e-acquisizione).

Il simulatore può scrivere una chiamata Klipper di avvio e una di fine con parametri controllati. Ecco un esempio di profilo da importare.

```json
{
  "gcode_flavor": "klipper",
  "machine_start_gcode": "START_PRINT BED=[first_layer_bed_temperature] EXTRUDER={first_layer_temperature[0]} PROBE_COUNT_X={bed_mesh_probe_count[0]} PROBE_COUNT_Y={bed_mesh_probe_count[1]}",
  "layer_change_gcode": "SET_PRINT_STATS_INFO TOTAL_LAYER={total_layer_count} CURRENT_LAYER={layer_num+1}",
  "machine_end_gcode": "END_PRINT T_BED=[bed_temperature] COOLDOWN_TIME=120"
}
```

Sono riconosciuti anche i nomi `PRINT_START` e `PRINT_END`. Gli [argomenti ammessi](src/job/gcode/layer_change/lifecycle/klipper.rs) comprendono temperature, utensile iniziale, ingombro del primo strato e griglia adattiva. Il raffreddamento accetta secondi interi da 0 a 3.600. La simulazione scrive solo il testo della chiamata. Non esegue le macro, il sondaggio, la stampa a specchio o la duplicazione. Un argomento sconosciuto o ripetuto disattiva lo script intero. Vedi [confronto con OrcaSlicer](docs/verification.md#notifiche-di-cambio-strato-e-macro-di-stampa).

### Condizioni di pressure advance nei preset

Gli script di avvio e fine e quelli di cambio strato possono essere stringhe o liste di una sola stringa. Il simulatore conserva la forma originale anche quando risolve un conflitto fra estrusione assoluta e G92 E0. Ecco un esempio da inserire nel campo `filament_start_gcode` per selezionare il comando in base alle note della macchina e al diametro dell’ugello.

```gcode
{if printer_notes=~/.*(MK4IS|XLIS|MK4S|COREONE).*/ and nozzle_diameter[filament_extruder_id]==0.4}
M572 S0.05
{else}
M900 K0.07
{endif}
```

I confronti `=~` e `!~` verificano l’intero testo di `printer_notes`, `printer_model`, `print_preset` o `filament_type` negli script di avvio e fine. Per cercare un frammento usa `.*` ai due lati. Sono disponibili `and` e `or` anche al cambio strato. Le espressioni regolari sono limitate al sottoinsieme di `regex-lite`, con un massimo di 512 byte per espressione. Un modello non valido rende inattivo l’intero campo.

Per i vecchi profili Prusa, solo una riga di avvio filamento `M900 K` contrassegnata da `; Filament gcode LA 1.0` ammette un intero da 0 a 200. I comandi moderni mantengono il limite da 0 a 2. La forma Klipper `SET_PRESSURE_ADVANCE EXTRUDER=extruder SMOOTH_TIME=0.04` accetta da 0 a 1 secondo. Questi parametri vengono riportati nel G-code simulato. Non cambiano il calcolo del flusso.

Al cambio strato sono ammessi anche M104, M109, M140, M190, M141 e M191 con parametro S e le forme M104 T0 e M109 T0. Ogni temperatura attiva viene verificata prima dell’esportazione. Il simulatore continua a produrre i normali comandi automatici per il secondo strato. Per esempi e limiti vedi il [confronto degli script dei produttori](docs/verification.md#pressure-advance-e-temperature-negli-script).

### Condizioni nei commenti e zone del piatto

Per scegliere una zona riscaldata in `layer_change_gcode` puoi usare i limiti del piatto e del primo strato. Le coppie `print_bed_min`, `print_bed_max`, `print_bed_size` e le equivalenti `first_layer_print_min`, `first_layer_print_max`, `first_layer_print_size` usano l’indice 0 per X e 1 per Y. Ad esempio, per riscaldare la zona T0 se la stampa inizia a sinistra di X = 400 mm puoi scrivere

```gcode
{if first_layer_print_min[0] < 400}
M140 T0 S[bed_temperature_initial_layer_single]
{endif}
```

Le zone ammesse sono T0–T3. Le righe che iniziano con `;` mantengono le proprie condizioni separate da quelle dei comandi. Un comando di ventola commentato rimane un commento anche se la condizione è vera.

Negli script di avvio senza movimenti, M82 e M83 devono concordare con la modalità di estrusione del lavoro. Nelle macro LH puoi scegliere `QUIETMODE={if print_preset =~ /.*Quiet.*/ }1{else}0{endif}` in base al nome del processo. All’avvio filamento puoi impostare temperature esplicite come `M104 S210 T1` con suffisso T0, T1 o T2. Il simulatore emette i comandi e genera i percorsi per un solo estrusore. Vedi le [prove sui profili dei produttori](docs/verification.md#condizioni-nei-commenti-e-zone-del-piatto).

### Spurgo prima del primo strato

In `machine_start_gcode` puoi simulare il riscaldamento, il ritorno all’origine e lo spurgo con movimenti lineari. Questo esempio imposta temporaneamente l’estrusione relativa per tracciare una linea prima del modello.

```gcode
G90
M83
M140 S[bed_temperature_initial_layer_single]
M104 S150
G4 S10
G28
G1 Z5 F240
G1 X2 Y10 F3000
M190 S[bed_temperature_initial_layer_single]
M109 S[nozzle_temperature_initial_layer]
G1 Z0.28 F240
G92 E0
G1 Y140 E10 F1500
G92 E0
```

Dopo lo script di avvio e quello del filamento, il simulatore emette G90 e G21, poi ripristina M83 oppure M82 con G92 E0 secondo `use_relative_e_distances`. Le temperature già gestite nello script sostituiscono i comandi automatici corrispondenti. La stima del tempo comprende i movimenti e le pause esplicite. Il consumo del modello esclude lo spurgo personalizzato.

Di norma G28 precede i movimenti G0/G1. Fanno eccezione alcune sequenze di livellamento e il doppio ritorno all’origine di Sovol Zero descritti sotto. Alcuni profili affidano il ritorno all’origine al firmware. Per lo spurgo generico senza G28 servono G90 e M83 prima del movimento, M109 prima del primo parametro E e almeno un movimento con E. I limiti dei parametri sono quelli del [parcheggio](#parcheggio-a-fine-stampa), con E da −200 a 200. I comandi di avvio non verificano il reale raggiungimento della temperatura, la corsa degli assi o le collisioni. Il G-code è destinato alla sola simulazione. Vedi le [prove di avvio](docs/verification.md#spurgo-prima-del-primo-strato).

### Pulizia e spurgo all’avvio

Puoi adattare coordinate e velocità dei percorsi di [pulizia e spurgo](docs/verification.md#pulizia-e-spurgo-allavvio) conservando l’ordine dei movimenti, gli assi di ciascuna riga e il verso di estrusione. Il simulatore riconosce le passate sulla spazzola iQ TiQ2, le due linee Pragostroj e i percorsi Chuanying X1 e Flashforge Adventurer 5M. Conserva le differenze fra M104, che avvia il riscaldamento, e M109, che attende la temperatura. Non inserisce G28 nei percorsi che presuppongono una macchina già posizionata.

In alcuni avvii Qidi puoi specificare un’origine negativa di E tra −200 mm e zero escluso. Ecco un esempio per X-CF Pro.

```gcode
G28
M140 S[bed_temperature_initial_layer_single]
M190 S[bed_temperature_initial_layer_single]
M109 S[nozzle_temperature_initial_layer]
G92 E-19
G0 Y5 Z0.3 F3600
G1 X5 E0 F2400
```

`G92 E-19` fissa la coordinata senza muovere il motore. Con E assoluto, la riga successiva che specifica E0 fa avanzare il filamento di 19 mm. Con E relativo, E0 lascia fermo il motore. La modalità scelta per i percorsi del pezzo viene impostata dopo lo script. `G90 E0` nei profili X1 e Adventurer cambia la modalità degli assi senza azzerare E.

Il profilo MK3S verifica modello, diametro e versione firmware prima di `G28 W` e `G80`. Puoi usare `filament_settings_id[initial_tool]` nelle condizioni con espressioni regolari per selezionare la linea di spurgo. MK3S e Sidewinder X1 usano `M221 S{if layer_height<0.075}100{else}95{endif}`. In questo esempio lo script emette il 100% sotto 0,075 mm e il 95% dalla soglia in poi. Il simulatore conserva il comando nel G-code senza applicare il fattore del firmware alle quantità calcolate per il modello.

Sono ammesse anche la sequenza di controllo delle ventole Geeetech Thunder, la lettura del profilo Klipper `BED_MESH_PROFILE LOAD=default` prima di M190 e G28 e la velocità finale di Anycubic Chiron dopo lo spurgo e il reset di E. Il simulatore non legge una mesh dalla stampante.

### Spurgo relativo Sovol

I profili SV06 High Speed, SV06 ACE, SV06 Plus ACE, SV07 e SV08 passano a `G91` e `M83` prima delle tre passate. Puoi controllare il [percorso simulato](docs/verification.md#spurgo-relativo-sovol) nel G-code di avvio. Il ritorno usa due segmenti della stessa lunghezza dei precedenti, con X negativo. L’ugello sale di 5 mm prima di spostarsi e scende di 4,8 o 5 mm. Dopo la sincronizzazione finale `M400`, il programma ripristina le coordinate assolute e la modalità di estrusione selezionata per il pezzo.

Nei profili ACE il valore massimo di Y del piatto determina la lunghezza delle passate. Se il piatto va da −20 a 220 mm in Y, `X-{print_bed_max[1] / 6}` produce `X-36.6667`. Il simulatore controlla l’intera sequenza prima e dopo la sostituzione delle variabili.

Sono supportati anche il sollevamento iniziale MagicMaker, il secondo azzeramento di Z dopo `Z_TILT_ADJUST` di FlyingBear e il livellamento di Artillery Genius Pro e Sidewinder X2. In `M900 W[line_width] H[layer_height] D[filament_diameter]` le parentesi quadre conservano il formato della larghezza, inclusi lo zero automatico e le percentuali. La simulazione non aziona la stampante.

### Spurgo e temperature prima dello strato

Nella simulazione dei profili Anycubic Kobra S1 Max, cerca il blocco con `M204 P500` prima del primo strato. Le due passate parallele di spurgo compaiono solo una volta. Quando due movimenti consecutivi usano la stessa velocità, il secondo può omettere il parametro `F`.

Sui profili Raise3D Pro3 e Pro3 Plus **Right**, `M109 T1` indica quale ugello riscaldare. La simulazione usa le temperature dell’unico materiale selezionato. Il comando non cambia utensile. Pro3 richiede l’estrusione relativa perché lo script azzera E. Vedi il [confronto dei cambi di strato](docs/verification.md#spurgo-e-temperature-prima-dello-strato).

Per stimare la durata di un G-code Klipper usa `target/release/examples/estimate --klipper < riferimento.gcode`. Lo stimatore tiene conto della velocità in curva e del tratto minimo a velocità costante. Il tempo effettivo dipende anche dal firmware e dalle macro installate sulla macchina.

### Riscaldamento e pulizia tramite firmware

Puoi controllare nel G-code di simulazione [le temperature di attesa e di stampa](docs/verification.md#riscaldamento-e-pulizia-tramite-firmware). Su Meltingplot MBL, con ugello a 220 °C e `standby_temperature_delta` di −12 °C, vedrai `G10 P0 R208 S220`. CHX usa invece `G10 P0 S220` seguito da `M568 P0 R208 S220 A2`. Per rileggere i tempi di un file di riferimento usa `target/release/examples/estimate --reprapfirmware < riferimento.gcode`. Per i file Klipper è disponibile `--klipper`.

Su Artillery Sidewinder X3 la pulizia avviene dopo il riscaldamento a `temperature_vitrification` e prima di raggiungere la temperatura del primo strato. Le macro LONGER ricevono la velocità di spostamento in mm/s. Il simulatore conserva le chiamate alle macro nel file esportato. I movimenti interni al firmware e il tempo necessario alla loro esecuzione restano sconosciuti.

L’avvio DeltaMaker include una discesa relativa di 40 mm dopo il secondo azzeramento. È una sequenza specifica di questa macchina, destinata alla sola simulazione. La chiusura Anycubic Vyper solleva l’ugello fino a 30 mm sopra il pezzo, limitando la quota all’altezza di stampa prima di applicare l’offset Z. Quando il pezzo raggiunge il limite, il comando di sollevamento resta senza coordinate.

### Spurgo e calibrazione Qidi

Nel G-code di simulazione puoi controllare [dove inizia lo spurgo](docs/verification.md#spurgo-e-calibrazione-qidi) dei profili Qidi. Q1 Pro e X-Plus 4 calcolano il percorso dai limiti del piatto e del primo strato. Nei profili comuni Q e X3, con un primo strato di 0,2 mm e un ugello di 0,4 mm, il tratto di 85 mm estrude 3,4 mm di filamento. Al termine la retrazione di 0,4 mm viene recuperata per intero.

Q2 e Q2C generano due linee di calibrazione con portate alternate. Ender-3 V4 ne genera una. **Usa questi percorsi solo in simulazione.** La pulizia Q2 raggiunge Z = −0,1 mm e quella Q2C scende di 0,3 mm rispetto al primo strato. Con il primo strato a 0,2 mm anche Q2C scende sotto lo zero. Il simulatore conserva questi comandi solo nelle sequenze previste e non verifica la posizione reale del piatto.

Se un avvio riporta `[chamber_temperatures]`, il campo resta inattivo. Per provare la variante valida usa `[chamber_temperature]` in entrambe le occorrenze in una copia del profilo. Il file originale resta invariato.

### Offset di origine e macro RepRap

Il simulatore riconosce le [sequenze Dremel e Flashforge](docs/verification.md#offset-di-origine-e-macro-reprap) che richiamano gli offset con `M132`. Conserva l’ordine dei movimenti, le attese e le impostazioni del motore. Non accede alla memoria della stampante.

Su CONSTRUCT3D puoi verificare i limiti della griglia di sondaggio in `M557 P5`. Per esempio, con un primo strato da 94 a 106 mm su entrambi gli assi, un margine di 1,5 mm e spazio sufficiente sul piatto, il comando diventa `M557 P5 X92.5:107.5 Y92.5:107.5`. La chiusura del modello XL deseleziona l’utensile con `T-1` dopo l’ultimo spostamento.

Le chiamate `M98` supportate sono l’avvio Vivedino con temperatura, materiale, ugello e limiti del primo strato e la chiusura Meltingplot dopo il sollevamento in Z. I nomi delle macro sono fissi. Il simulatore scrive le chiamate nel G-code senza aprire o eseguire i file esterni.

Per stimare un file di riferimento RepRapFirmware usa `target/release/examples/estimate --reprapfirmware < riferimento.gcode`. In questa modalità i limiti di velocità di `M203` sono espressi in millimetri al minuto.

### Livellamento prima dello spurgo

Nel campo `machine_start_gcode` puoi inserire `G29` dopo il ritorno all’origine e prima dell’estrusione. Per esempio, il profilo Ender-3 V2 Neo contiene questa sequenza.

```gcode
G28
G29
M420 S1
G92 E0
G1 Z2.0 F3000
```

Come OrcaSlicer 2.5.4, il simulatore aggiunge 260 secondi alla durata per il primo G29 di un lavoro. La stima cambia anche se due script generano gli stessi percorsi del modello. Per un profilo Bambu Lab la stima include la pausa solo quando il G-code di riferimento abilita la misura con M622 J1 prima di G29 e la chiude con M623. Il richiamo della mesh salvata con M420 S1 e il comando Klipper BED_MESH_CALIBRATE non aggiungono questa pausa.

Sono ammesse anche alcune sequenze complete con G34 o G28 Z prima di G29, con QUAD_GANTRY_LEVEL seguito da G28 e BED_MESH_CALIBRATE, o con la calibrazione M970/M974 dei profili verificati. Le espressioni `{curr_bed_type}` e `{hot_plate_temp_initial_layer[0]}` indicano rispettivamente il nome del piatto selezionato e la temperatura iniziale del piatto ad alta temperatura per il primo filamento.

Il simulatore conserva le istruzioni nel G-code di prova. Non aziona sonde o motori e non applica compensazioni geometriche al modello. Vedi le [prove di livellamento](docs/verification.md#livellamento-prima-dello-spurgo).

### Spurgo ad arco e acquisizione Creality

In `machine_start_gcode` puoi simulare uno spurgo curvo su un piano XY. Un esempio con partenza ed arrivo a 100 mm di distanza è il seguente.

```gcode
G90
M83
G28
M109 S[first_layer_temperature]
G1 X50 Y100 Z0.3 F2400
G3 X150 Y100 R100 E4 F600
G92 E0
```

G2 percorre l’arco in senso orario, G3 in senso antiorario. Con R positivo si percorre l’arco più corto, con R negativo quello più lungo. Le due soluzioni coincidono per un semicerchio. Sono richiesti G90, G28, M109, un avvicinamento con X e Y note e i cinque parametri numerici X, Y, R, E e F sull’arco. Il simulatore verifica il raggio rispetto alla distanza tra gli estremi, stima la durata lungo la curva e controlla i volumi di collisione configurati. Il calcolo del consumo del modello esclude lo spurgo.

Gli avvii Wanhao France D12 conservano la sequenza di ripristino e la richiesta `BED_MESH_CALIBRATE ADAPTIVE=1 ADAPTIVE_MARGIN=5`. Il simulatore non salva file o variabili nel firmware e non genera misure della superficie.

Nel campo `time_lapse_gcode` sono riconosciute le sequenze complete M5001 di Creality Hi e SPARKX i7. Lo script salta il primo strato, la modalità a spirale e la stampa per oggetto. Le istruzioni inoltrate rimangono nel G-code di simulazione senza azionare la fotocamera. Vedi i [confronti con OrcaSlicer](docs/verification.md#spurgo-ad-arco-e-acquisizione-creality).

### Macro di avvio dei produttori

Puoi usare le [sequenze verificate](docs/verification.md#macro-di-avvio-dei-produttori) in `machine_start_gcode`. Il simulatore controlla l’ordine dei comandi e i parametri sia nel modello dello script sia nel ramo selezionato.

| Profili | Sequenza gestita |
| --- | --- |
| Creality K1, K2 e Hi | `START_PRINT` con temperature di ugello e piatto, primo utensile, riscaldamento e accelerazione. La testina si alza prima di M83. K2 e Hi aggiungono linee di spurgo prima di G92 E0. |
| Flashforge Guider4 | `START_GCODE`, attesa di piatto e ugello, G90, M83 e spurgo. La selezione finale del primo utensile è facoltativa. |
| RatRig V-Core 4 IDEX | G28, `IDEX_COPY` oppure `IDEX_MIRROR`, poi `START_PRINT` con due coppie di temperature e limiti del primo strato. Con un solo materiale la seconda temperatura ripete la prima. |

Le macro sono riportate nel G-code di simulazione. La loro esecuzione dipende dal firmware. La simulazione mantiene un solo utensile attivo, senza duplicare i movimenti dei carrelli.

Gli script del lavoro possono leggere `[timestamp]` nel formato `AAAAMMGG-HHMMSS` oppure i numeri `[year]`, `[month]`, `[day]`, `[hour]`, `[minute]` e `[second]`. Tutti gli eventi dello stesso lavoro usano un unico istante locale, con ripiego su UTC. Per riprodurre sia lo script sia il nome del file imposta `SOURCE_DATE_EPOCH` ai secondi Unix desiderati in UTC.

### Portata di spurgo e temperature per utensile

Per variare la velocità di spurgo puoi leggere `outer_wall_volumetric_speed` in mm³/s. Ad esempio, con un cordone di spurgo da 0,15 mm², `G1 X128 E12 F{outer_wall_volumetric_speed / 0.15 * 60}` converte la portata in mm/min. Il comando va inserito in una sequenza di avvio completa. Con un limite volumetrico nullo l’espressione restituisce zero e il simulatore rifiuta F0.

Come in OrcaSlicer, questa variabile usa la velocità della parete esterna e la sezione del cordone all’altezza nominale dello strato, con il limite di portata del filamento. Se la larghezza della parete esterna è zero usa la larghezza generale. Se entrambe sono zero usa il diametro del filamento. Nella macro anche le larghezze in percentuale si riferiscono al diametro del filamento. Il calcolo dei percorsi continua a riferirle all’ugello.

Gli script Sovol possono scegliere una coordinata in base all’ingombro del primo strato. Sovol Zero ammette `G28`, `START_PRINT`, `G28` consecutivi prima del primo movimento. Il simulatore conserva le coordinate richieste dal produttore, anche se esterne al piatto. Sulla prova con piatto stretto il profilo SV08 MAX scende a X = −1,5 mm. Vedi le [prove sui limiti del piatto](docs/verification.md#portata-di-spurgo-e-temperature-per-utensile).

Con un solo filamento `is_extruder_used[0]` vale vero. Gli indici da 1 a 63 valgono falso anche quando scegli un altro ugello fisico per la simulazione. Ecco un esempio di riscaldamento condizionale in `machine_start_gcode`.

```gcode
{if is_extruder_used[0]}M104 T0 S{nozzle_temperature_initial_layer[0]}{endif}
{if is_extruder_used[1]}M104 T1 S{nozzle_temperature_initial_layer[1]}{endif}
```

Il simulatore controlla anche la riga dell’utensile inattivo. Sono supportati M104 e M109 all’avvio e M104 con S0 alla fine. Le forme di selezione della coppia pari/dispari sono limitate alle espressioni verificate di Snapmaker. Gli script Prusa possono richiedere al firmware il parcheggio con `P0 S1` e fermare il timer con `M77`. Non viene simulato l’aggancio fisico di un altro utensile.

### Pulizia del filamento e parcheggio per asse

Gli script iQ TiQ2 eseguono la pulizia prima della stampa e tornano al limite minimo del primo strato, tenendo conto dello skirt. Al termine alzano l’ugello di 2 mm, lo puliscono e lasciano il parcheggio finale allo script macchina. In una simulazione con un solo filamento il suo indice logico è 0, anche se scegli un altro estrusore fisico. La sequenza TiQ8 comprende una pausa di 400 ms e due passaggi di pulizia. Sono ammesse solo le sequenze complete verificate.

Per i campi filamento la seconda voce `; Filament gcode` dei profili iQ viene ignorata. Una seconda voce con comandi rende lo script inattivo. La riga `" "` di alcuni profili Creality rimane nel testo simulato, comprese le virgolette.

Per il parcheggio FELIX Food puoi usare questa sequenza in `machine_end_gcode`.

```gcode
G92 E0
G1 E-{retraction_length[0]} F{retraction_speed[0]*60}
G92 E0
G91
G1 Z10 F1200
G90
G28 X
G28 Y
M107
M84
```

La lunghezza di retrazione nello script è di 0,8 mm se manca un’impostazione esplicita. Lo zero disattiva la retrazione. I valori specifici del filamento hanno precedenza su quelli della macchina. Il modello Switch aggiunge `S0` alla riga di retrazione. La simulazione non aziona l’hardware. Vedi le [prove sui profili originali](docs/verification.md#pulizia-del-filamento-e-parcheggio-per-asse).

### Parcheggio e scarico tramite firmware

Nel campo `machine_end_gcode` puoi conservare le [sequenze di fine stampa dei produttori](docs/verification.md#parcheggio-e-scarico-tramite-firmware). Ad esempio, questo blocco Flashforge riporta Z al limite superiore e X e Y all’origine, poi richiama gli offset e disabilita i motori.

```gcode
G162 Z F1800
G28 X Y
M132 X Y A B
M652
G91
M18
```

I comandi G162, M132 e M652 sono ammessi solo nelle sequenze terminali complete Flashforge e Dremel. Per Sovol, `G27 P2` chiude i movimenti espliciti. Per FLSun e M3D, `M18 S180` e `M18 S36000` impostano un intervallo di inattività. Il simulatore distingue questi comandi da `M18`, che disattiva subito i motori.

Per Qidi, `UNLOAD_FILAMENT T=[current_extruder]` seleziona il filamento logico 0 dopo `DISABLE_BOX_HEATER` e `DISABLE_ALL_SENSOR`. Dopo lo scarico puoi ancora spostare gli assi XYZ. Ulteriori comandi di estrusione invalidano lo script. È ammesso anche lo scarico Prusa `M702` senza parametri. Il tempo stimato comprende le attese esplicite e gli spostamenti con coordinate. Non include il lavoro interno delle macro di scarico e parcheggio.

Il simulatore riconosce tre eccezioni ai limiti del parcheggio generico. Kobra S1 imposta `G1 F12000` prima di `G1 X44` e `G1 Y270`. Kobra Neo e Kobra 2 Neo presentano il piatto con `G1 Y220 F3000` dopo il ritorno all’origine XY e il ripristino di G90. Volumic termina in G91 dopo la retrazione, il reset di E, lo spegnimento del piatto, M84 e M300.

### Parcheggio a fine stampa

In `machine_end_gcode` puoi simulare il sollevamento della testina e lo spostamento del piatto dopo l’ultimo oggetto. Questo esempio limita il primo sollevamento all’altezza stampabile e porta il piatto all’80% della coordinata Y massima.

```gcode
{if max_layer_z < printable_height}G1 Z{min(max_layer_z+2, printable_height)} F600 ; lift{endif}
G1 X5 Y{print_bed_max[1]*0.8} F{travel_speed*60}
M140 S0
M104 S0
M107
M84 X Y E
```

Per G0 e G1 usa una sola volta ciascuno dei parametri X, Y, Z, E e F. Di norma occorre specificare almeno un asse. Il simulatore accetta X e Y tra −10.000 e 10.000 mm, Z tra 0 e 10.000 mm, E tra −200 e 0 e F tra 1 e 120.000 mm/min. G91 rende relativi tutti gli assi, compreso E. I numeri possono avere un segno iniziale, ad esempio `Z+0.5`. In G90 con estrusione assoluta occorre fissare la posizione di E con `G92 E0` o `G92 E1` prima di ogni retrazione oppure passare a M83. Quando la retrazione automatica finale è attiva, il generatore inserisce già un reset di E che vale per la prima retrazione dello script. Un solo `G28`, `G28 X Y` o `G28 X0 Y0` può chiudere i movimenti a motori attivi, anche in modalità relativa. In coordinate assolute puoi anche usare due righe consecutive `G28 X` e `G28 Y`. Dopo G91 ripristina G90, salvo quando il ritorno all’origine è seguito dallo spegnimento dei motori. Se il parcheggio consiste nel solo ritorno all’origine, deve seguire M18 o M84.

Per calcolare F negli script di avvio e fine puoi moltiplicare le velocità in mm/s per 60. Sono disponibili `retraction_speed`, `deretraction_speed` e `machine_max_speed_x`, `machine_max_speed_y`, `machine_max_speed_z`, `machine_max_speed_e`. Ad esempio `G1 E-8 F{retraction_speed[0]*60}` usa la velocità di retrazione dell’utensile attivo.

Questi limiti servono a validare il testo generato. Il simulatore non verifica le corse fisiche, gli ingombri non dichiarati durante il parcheggio o il comportamento delle macro sul firmware. La stima dei tempi include gli spostamenti di parcheggio e approssima G28 con coordinate zero nella modalità corrente. In G91 questo comporta uno spostamento simulato nullo. La stima tiene conto anche dei movimenti con il segno positivo esplicito, che possono [dare tempi diversi in OrcaSlicer](docs/verification.md#sollevamento-iniziale-e-parcheggio-con-segno-positivo). Usa il G-code solo per la simulazione. Vedi il [confronto dei profili](docs/verification.md#parcheggio-a-fine-stampa).

### Parcheggio elicoidale

Per alzare l’ugello di 3 mm compiendo un giro orario, i profili SPARKX i7 usano questa istruzione in `machine_end_gcode`.

```gcode
G2 Z{position[2]+3} I0.86 J0.86 P1 F10000
```

La quota `position[2]` comprende l’offset Z della macchina. All’avvio del filamento vale l’offset stesso. Al termine della stampa vale la quota dell’ultimo strato più l’offset. Invece `max_layer_z` esclude l’offset. Per un limite con decimali usa `printable_height`. OrcaSlicer arrotonda `max_print_height` all’intero più vicino e la divisione per un altro intero scarta il resto.

Il simulatore accetta G2 e G3 in coordinate assolute, con una sola espressione Z, centro relativo I e J, velocità F e un giro facoltativamente indicato con P1. Non inserire X, Y, R o E. La stima tiene conto della distanza verticale e della circonferenza. Se hai configurato volumi di collisione, il simulatore controlla la porzione della curva compresa tra le quote di ciascun volume.

Con un solo filamento i profili Creality verificati impostano la temperatura iniziale e saltano il parcheggio riservato ai cambi successivi. Per i risultati vedi il [confronto del parcheggio elicoidale](docs/verification.md#parcheggio-elicoidale).

### Cambio di ruolo di estrusione

Importa [roles.json](examples/roles.json) e prepara il cubo. Nel G-code simulato cerca `; ROLE`. Prima di una parete esterna il profilo riduce il parametro di pressure advance da 0,04 a 0,03. Quando il percorso passa a un altro ruolo lo riporta a 0,04.

```sh
cargo build --locked --release --example inspect
python3 -B scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/cube.stl --profile examples/roles.json > roles.simulation.gcode
```

Nell’editor dei profili si possono modificare tre campi. A ogni transizione il simulatore inserisce le istruzioni attive prima dell’etichetta `;TYPE:`, in questo ordine.

| Ordine | Profilo | Chiave JSON |
|---|---|---|
| 1 | Macchina | `change_extrusion_role_gcode` |
| 2 | Filamento | `filament_change_extrusion_role_gcode`, stringa o lista con una sola stringa |
| 3 | Processo | `process_change_extrusion_role_gcode` |

`[extrusion_role]` indica il nuovo ruolo e `[last_extrusion_role]` quello precedente. All’inizio il precedente vale `Mixed`. Gli spostamenti, le retrazioni e il passaggio a un nuovo strato conservano l’ultimo ruolo di deposizione. In questi campi `[layer_num]` parte da **1**. Negli script di cambio strato parte da 0. La quota `[layer_z]` esclude l’offset Z della macchina.

Per limitare un comando a un ruolo, usa ad esempio `{if extrusion_role == "ExternalPerimeter"}`, poi il comando e `{endif}` su righe separate. Il [catalogo dei ruoli](src/job/gcode/layer_change/roles.rs) distingue `Perimeter` per la parete interna, `GapFill` per il riempimento degli spazi e `InternalInfill` per quello rado. I ponti esterni e interni espongono entrambi `BridgeInfill`. Il passaggio diretto tra i due resta una transizione.

Oltre ai messaggi e alle ventole, il simulatore accetta `M900 K`, `M572 D0 S` e `SET_PRESSURE_ADVANCE ADVANCE=` con parametro numerico da 0 a 2 o con una formula come `{pressure_advance[0]*0.75}`. L’eventuale regolazione adattiva automatica può emettere un comando successivo. Restano esclusi azzeramenti E, movimenti, variabili di massa e codice arbitrario. Ogni campo ammette 4.096 byte. La somma dei blocchi di cambio ruolo generati è limitata a 16 MiB per lavoro. Un campo con sintassi incompatibile viene conservato inattivo senza disabilitare gli altri. Un errore di calcolo in un ramo attivo interrompe la preparazione e indica campo, strato e transizione.

Per osservare la giunzione su una mensola, prepara il modello seguente e cerca `; ROLE 11` nel G-code simulato.

```sh
target/release/examples/inspect fixtures/cantilever.stl --profile examples/roles.json --detect-overhang-wall 0 --sparse-infill-density 100% --seam-gap 0% > cantilever.simulation.gcode
```

All’undicesimo strato la parete parte sopra il pilastro anche con il riconoscimento delle pareti a sbalzo disattivato. Gli anelli del pilastro precedono il ponte. La transizione corrispondente è `SolidInfill BridgeInfill`. Ruotando il pezzo di 180° con giunzione allineata, il ponte precede gli anelli. In questo caso il motore considera anche il viaggio verso la giunzione successiva. Vedi i confronti con OrcaSlicer sui [cambi di ruolo](docs/verification.md#cambio-di-ruolo-di-estrusione) e sulle [mensole ruotate](docs/verification.md#giunzione-e-ordine-di-stampa-sulle-mensole).

### Ventole al cambio strato

Importa [auxiliary.json](examples/auxiliary.json) e prepara il cubo. Nei primi due strati la ventola P2 resta al 12,5%. Dal terzo strato la velocità aumenta fino al 75% al sesto. Nel G-code simulato la sequenza dei valori S è `31.875`, `31.875`, `71.7188`, `111.562`, `151.406`, `191.25`. Se la temperatura impostata della camera è inferiore al minimo, lo script dell’esempio salta i comandi P2.

| Pannello | Valori letti dallo script |
|---|---|
| Raffreddamento e ventilazione → Ventola ausiliaria al cambio strato | `close_additional_fan_first_x_layers` e `additional_fan_full_speed_layer` da 0 a 1.000 strati, `first_x_layer_fan_speed` da 0 a 100% anche frazionario. La velocità finale usa `additional_cooling_fan_speed` |
| Temperature di stampa → Temperature per gli script di cambio strato | `chamber_minimal_temperature` tra 0 e 1.500 °C, `temperature_vitrification` in °C interi. Lo script può consultare anche `chamber_temperature` |
| Materiale e ritiro | `filament_vendor` indica il produttore. `is_all_bbl_filament` vale vero quando il nome è esattamente `Bambu Lab` |

La rampa dipende dalle istruzioni del profilo. Le tre opzioni iniziali della ventola, il minimo della camera, la temperatura di transizione vetrosa e il produttore da soli non attivano comandi automatici. Il raffreddamento automatico conserva la propria regola per P2 e può emettere altri comandi dopo lo script.

Usa una direttiva per riga, ad esempio `{if layer_num == 2}`, poi `M106 P3 S{during_print_exhaust_fan_speed[0]*255/100.0}` e infine `{endif}`. Sono ammessi `elsif`, `else` e fino a 16 livelli annidati. Le espressioni numeriche hanno un limite di 96 operandi, funzioni e gruppi complessivi. Comprendono confronti, logica booleana, aritmetica, `min`, `max` e `round`. Dividendo due interi si ottiene un intero. I vettori hanno un unico elemento, accessibile con `[0]` o, dopo il cambio, con `[current_filament_id]` o `[current_nozzle_id]`. I nomi disponibili sono elencati [nel lettore di espressioni](src/job/gcode/layer_change/expr.rs).

Il simulatore controlla solo i rami selezionati per ciascuno strato. Una divisione per zero o un valore S fuori da 0–255 impedisce la preparazione e indica campo e strato. Sono supportati M106 su P2, P3 e P10 e le forme di M142, M622.1, M1002, M622 e M623 usate dai [profili verificati](docs/verification.md#ventole-al-cambio-strato). I comandi specifici del produttore compaiono nel testo della simulazione. Il programma non esegue la logica interna del firmware.

### Archi G2/G3

Apri **G-code di simulazione** e seleziona **Tutti i percorsi compatibili**. Per riconoscere archi sulle pareti imposta una risoluzione positiva in **Interpretazione dei contorni**. Per confrontare la stessa parete con e senza archi usa [arcs.json](examples/arcs.json).

```sh
target/release/examples/inspect fixtures/cylinder.stl --profile examples/arcs.json > arcs.simulation.gcode
target/release/examples/inspect fixtures/cylinder.stl --profile examples/arcs.json --enable-arc-fitting disabled > lines.simulation.gcode
```

L’esportazione usa G2 per il senso orario e G3 per quello antiorario. I e J indicano il centro rispetto all’inizio del movimento. Il filamento viene calcolato sulla lunghezza dell’arco. L’anteprima e le distanze del lavoro continuano a usare i segmenti originali. La tolleranza radiale coincide con `resolution` per pareti e superfici ed è fissa a 0,04 mm per il riempimento sparso e 0,0375 mm per i supporti. A risoluzione zero restano attive le tolleranze fisse.

Gli archi di estrusione non attraversano giunzioni, cambi di ruolo, di larghezza o di velocità. Le rampe a sciarpa e il vaso a spirale restano lineari. In entrambe le modalità attive il sollevamento a spirale durante uno spostamento usa un giro elicoidale G3. Lo skirt e il brim restano lineari.

## Spostamenti e retrazione

### Ordine delle isole

Una sezione dello stesso STL può avere più parti separate. Con **Ordine delle isole** scegli la sequenza di visita. Su ogni isola il simulatore completa pareti e riempimento, rispettando `is_infill_first`, prima di passare alla successiva. A parità di visibilità e angolo, le giunzioni allineate su più isole con centri distinti favoriscono gli angoli rivolti verso il centro della sezione. La scelta funziona anche con la retrazione disattivata.

| `print_order` | Comportamento |
|---|---|
| `default` | Cerca il ciclo minimo fra i centri fino a dieci isole. Oltre dieci migliora un percorso iniziale che segue le isole più vicine |
| `snake` | Raggruppa le isole in righe e sceglie il verso di ogni riga in base all'estremità precedente, poi accorcia il ciclo |
| `best_of` | Confronta i due cicli e sceglie il più breve. A parità di lunghezza preferisce il tratto massimo più corto |
| `as_obj_list` | Con un unico STL ricalcola un percorso aperto dalla posizione precedente dell'ugello a ogni strato. Oltre quattro isole unisce i tratti più vicini senza chiudere anelli |

```sh
target/release/examples/inspect fixtures/order-grid.stl --print-order snake \
  --walls 2 --top 0 --bottom 0 --density 0 > grid.simulation.gcode
```

### Evitare l'attraversamento delle pareti

Nel pannello **Spostamenti e retrazione** attiva **Evita di attraversare le pareti** (`reduce_crossing_wall`). L'opzione è disattivata all'avvio. Per vedere le deviazioni abilita **Spostamenti** in anteprima. Con [detour.json](examples/detour.json) il modello forato ha due pareti e riempimento al 20%.

```sh
target/release/examples/inspect fixtures/hole.stl --profile examples/detour.json > detour.simulation.gcode
target/release/examples/inspect fixtures/hole.stl --profile examples/detour.json \
  --max-travel-detour-distance 10% > limited.simulation.gcode
```

`max_travel_detour_distance` limita la lunghezza aggiuntiva in millimetri o in percentuale del tragitto diretto. Per un tratto da 8 mm, sia `2` sia `25%` consentono un percorso fino a 10 mm. Con `0` o `0%` la deviazione è illimitata. Se la deviazione è troppo lunga o non c'è spazio per un percorso interno, resta il collegamento diretto.

Ogni spostamento può includere più segmenti ma comporta al massimo una retrazione e un ripristino. La soglia di retrazione si applica al percorso completo. L'opzione può aumentare sia la distanza percorsa sia il numero di retrazioni. Non garantisce l'assenza di attraversamenti fra isole separate e non esegue un controllo delle collisioni della stampante.

### Retrazione e sollevamento

Nel pannello **Spostamenti e retrazione** imposta una lunghezza positiva, oppure seleziona la retrazione firmware. Per conservare il comportamento dei profili esistenti, il simulatore parte da 0 mm. Il profilo [retraction.json](examples/retraction.json) usa 0,8 mm, sollevamento inclinato di 0,4 mm e velocità del primo strato al 60%. In anteprima abilita **Spostamenti** per visualizzare i punti di retrazione in rosso, le spirali e il conteggio degli spostamenti con retrazione sullo strato.

```sh
target/release/examples/inspect fixtures/islands.stl --profile examples/retraction.json \
  --top 0 --bottom 0 --density 0 > islands.simulation.gcode
target/release/examples/inspect fixtures/hole.stl --profile examples/retraction.json \
  --z-hop-types "Spiral Lift" --resolution 0.001 > spiral.simulation.gcode
```

| Chiave | Funzione |
|---|---|
| `retraction_length`, `retraction_minimum_travel` | Lunghezza ritratta in mm e soglia di spostamento XY in mm. Alla soglia esatta la retrazione è attiva |
| `retraction_speed`, `deretraction_speed` | Velocità di retrazione e ripristino in mm/s. Con ripristino a zero si usa la velocità di retrazione |
| `retract_restart_extra` | Filamento da aggiungere al ripristino in mm. Un valore negativo riduce il ripristino |
| `retract_when_changing_layer` | Forza la retrazione anche nei cambi di strato senza spostamento XY |
| `z_hop`, `z_hop_types` | Altezza da 0 a 5 mm. Scegli tra `Normal Lift`, `Slope Lift`, `Spiral Lift` e `Auto Lift` |
| `retract_lift_above`, `retract_lift_below` | Limiti inclusivi di quota in mm. Il limite superiore a zero disattiva il vincolo superiore |
| `retract_lift_enforce` | `All Surfaces`, `Top Only`, `Bottom Only`, `Top and Bottom`. L'opzione inferiore si riferisce al primo strato |
| `travel_slope` | Inclinazione da 1° a 90°. Con 90° il simulatore usa un sollevamento verticale |
| `reduce_infill_retraction` | Evita la retrazione e il sollevamento lungo spostamenti interni protetti. Non si applica al passaggio sopra un foro |
| `use_firmware_retraction` | Usa G10 e G11 invece dei comandi di movimento del filamento. Le quantità e le velocità di retrazione dipendono dal firmware |
| `travel_speed`, `initial_layer_travel_speed`, `travel_speed_z` | Velocità XY, primo strato in mm/s o % e velocità Z. Z a zero usa la velocità XY. Il posizionamento iniziale senza sollevamento usa la velocità XY generale |

Le undici chiavi dalla lunghezza fino a `retract_lift_enforce` accettano anche il prefisso `filament_`. I valori del filamento hanno precedenza sul profilo della macchina. Con `null` o `"nil"` resta il valore della macchina. In modalità automatica il simulatore sceglie la spirale nei cambi di strato forzati e in prossimità di sbalzi o ponti recenti. Quando il giro supera i limiti del piatto, il simulatore usa un sollevamento verticale.

### Pulizia dell'ugello durante la retrazione

Nel pannello **Spostamenti e retrazione** attiva **Pulisci ugello durante la retrazione**. Con **Spostamenti** in anteprima i tratti di pulizia appaiono in verde. [wipe.json](examples/wipe.json) distribuisce una retrazione di 0,8 mm su tre fasi. Su una parete abbastanza lunga ritrae 0,16 mm prima della pulizia, 0,56 mm percorrendo 2 mm a 60 mm/s e 0,08 mm alla fine.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/wipe.json \
  --top 0 --bottom 0 --density 0 > wipe.simulation.gcode
```

| Chiave | Funzione |
|---|---|
| `wipe`, `wipe_distance` | Abilita la pulizia e limita la distanza XY in mm. Inizialmente disattivata, distanza predefinita 1 mm. A distanza zero la retrazione avviene sul posto |
| `retract_before_wipe`, `retract_after_wipe` | Percentuali prima e dopo, inizialmente 100% e 0%. La seconda è limitata alla quota rimasta. Se il tratto è breve, la parte che supera la capacità di retrazione durante il movimento viene anticipata |
| `role_based_wipe_speed` | Attiva all'avvio. Usa la velocità dell'ultimo tratto estruso, compreso il limite di portata |
| `wipe_speed` | Con velocità per ruolo disattivata, imposta mm/s o percentuale di `travel_speed`. Valore iniziale 80%. Il minimo in entrambe le modalità è 10 mm/s |

Le prime quattro chiavi accettano anche il prefisso `filament_`. La pulizia è incompatibile con la retrazione firmware. Con lunghezza di retrazione zero è possibile pulire senza muovere il filamento né sollevare l'ugello. Per un anello chiuso l'ugello prosegue dalla giunzione nel verso di stampa. Per una linea aperta ripercorre il tratto in senso inverso. Con `reduce_crossing_wall` attivo il simulatore cerca un percorso interno dalla fine della pulizia. Se non trova una deviazione entro il limite o non dispone della geometria di quello strato, ripercorre la pulizia fino al tragitto già verificato. Il ritorno può aumentare la distanza totale oltre il limite di deviazione.

Per provare una cornice con un foro quadrato, usa [frame_wipe.json](examples/frame_wipe.json) con `fixtures/hole.stl`. Il profilo imposta esplicitamente Cross Hatch al 20% per [confrontare gli stessi percorsi di riempimento](docs/verification.md#pulizia-e-deviazioni-su-una-cornice). Senza una scelta esplicita, Rust usa il rettilineo e la CLI OrcaSlicer 2.5.4 usa Cross Hatch.

Per osservare [l’effetto degli ancoraggi sulla pulizia](docs/verification.md#ancoraggi-cross-hatch-sulla-cornice), porta la densità al 27%. Sul primo strato il riempimento inizia sul lato superiore e procede verso destra. Con il limite di viaggio di 2 mm il simulatore esegue due pulizie sul primo strato e 27 in totale.

```bash
target/release/examples/inspect fixtures/hole.stl --profile examples/frame_wipe.json --sparse-infill-density 27% > cornice.simulation.gcode
```

Per verificare le pieghe su una cornice più stretta, [la prova dei ritorni](docs/verification.md#ritorni-cross-hatch-vicino-al-foro) genera un foro da 4 mm con 1,9 mm di materiale per lato. Al 19% il primo strato contiene due percorsi separati. La prova ripete il confronto per ogni densità intera dal 10% al 30%.

```bash
python3 -B scripts/crosshatch_frame_benchmark.py /percorso/OrcaSlicer --span 1.9 --strict
```

Il simulatore sceglie [ordine e verso dei percorsi sparsi](docs/verification.md#ordine-e-verso-dei-percorsi-sparsi) dopo aver aggiunto gli ancoraggi. Fino a otto percorsi per gruppo minimizza la distanza diretta fra le estrusioni a partire dalla posizione dell'ugello. Per gruppi più grandi verifica una serie limitata di inversioni e spostamenti.

Per osservare come il rettilineo segue i raccordi della parete Arachne, [la prova sulle righe sparse](docs/verification.md#righe-rettilinee-attorno-al-foro) usa la stessa cornice. Al 10% una sola riga incontra il foro e si ferma sui due lati. Al 15% due righe passano accanto al foro senza interruzioni. Sulle cornici rettangolari a una parete, il bordo usato per tagliare il riempimento può conservare più punti della parete stampata. [La prova sul cubico](docs/verification.md#taglio-del-riempimento-sui-raccordi-arachne) misura la precisione del contorno a più spessori e angoli.

```sh
cargo run --release --example inspect -- fixtures/hole.stl --profile examples/frame_wipe.json --sparse-infill-pattern rectilinear --sparse-infill-density 15% > frame.simulation.gcode
```

### Ingresso e uscita dalla giunzione

Accanto ai comandi delle giunzioni trovi quattro opzioni per i perimetri esterni, compresi i bordi dei fori. I tre interruttori sono disattivati all'avvio. Il profilo [loop_wipe.json](examples/loop_wipe.json) li attiva tutti e imposta due pareti.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/loop_wipe.json \
  --top 0 --bottom 0 --density 0 > loop-wipe.simulation.gcode
```

| Chiave | Funzione |
|---|---|
| `wipe_before_external_loop` | Avvicina l'ugello dall'interno quando c'è una parete vicina. Se occorre ripristinare il filamento, il ripristino precede l'avvicinamento |
| `wipe_on_loops` | Con più di una parete impostata, sposta l'ugello verso il materiale al termine dell'anello |
| `wipe_inward` | Durante una pulizia per retrazione, sposta il percorso verso una parete interna vicina. Richiede `wipe` attivo e una distanza di pulizia positiva |
| `wipe_inward_distance` | Spostamento trasversale da 0 a 2 mm o da 0% a 100% della larghezza estrusa. Valore iniziale 50%. Con 0 resta la pulizia ordinaria |

L'ingresso e l'uscita funzionano anche senza retrazione. In anteprima abilita **Spostamenti** per distinguere l'ingresso azzurro, l'uscita dorata e la pulizia verde. Il limite di spostamento verso l'interno è una larghezza della parete esterna per l'ordine interno/esterno e mezza larghezza negli altri ordini. La distanza disponibile può ridurlo ulteriormente. Su una parete da 0,4 mm, il 50% sposta la pulizia di 0,2 mm. La lunghezza percorsa durante la pulizia resta regolata da `wipe_distance`.

Sui fori con angoli raccordati e più pareti, la giunzione allineata può spostarsi all'inizio del tratto rettilineo. Se la pulizia interna incontra un angolo stretto, il simulatore prova anche a traslare il percorso lungo la parete vicina, in avanti e, se possibile, in senso inverso. Se manca appoggio torna alla pulizia ordinaria.

Con `wall_sequence` impostato su `inner-outer-inner wall`, il primo strato viene percorso dall'interno verso l'esterno. Sugli strati successivi con almeno tre pareti, il simulatore procede dalla più interna fino alla terza, poi esegue la parete esterna e infine quella immediatamente adiacente.

## Compensazione dimensionale

Apri **Compensazione dimensionale** o carica [dimensions.json](examples/dimensions.json). I valori sono in millimetri per lato. Sul modello forato da 8 mm il profilo riduce il lato esterno a 7,9 mm e porta il foro quadrato da 4 a 4,2 mm prima della correzione dei primi strati.

```sh
target/release/examples/inspect fixtures/hole.stl --profile examples/dimensions.json > dimensions.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --elefant-foot-compensation 0.2 \
  --elefant-foot-compensation-layers 3 --elefant-foot-layers-density 75% > foot.simulation.gcode
```

| Chiave | Effetto |
|---|---|
| `xy_contour_compensation` | Positivo allarga il profilo esterno, negativo lo restringe |
| `xy_hole_compensation` | Positivo allarga i fori, negativo li restringe |
| `elefant_foot_compensation` | Riduzione iniziale del materiale sul piatto, disattivata con il raft |
| `elefant_foot_compensation_layers` | Numero di strati della correzione lineare. Con 0,15 mm e 3 strati si applicano 0,15, 0,10 e 0,05 mm |
| `elefant_foot_layers_density` | Densità del solido interno al secondo strato, dal 50 al 100%. Risale gradualmente al 100% anche con riduzione geometrica a zero |
| `brim_use_efc_outline` | Se attivo il brim segue il profilo dopo la riduzione del primo strato. Può avvicinarsi agli strati successivi |

La compensazione XY può unire isole o chiudere piccoli fori. Se elimina l'intera sezione o la porta fuori piatto la simulazione si interrompe. Le pareti Arachne a larghezza nominale raccordano gli angoli rientranti di 90° dove lo spazio è sufficiente. Per confrontare i profili osserva le linee centrali in anteprima tenendo conto della larghezza del cordone.

### Fori poligonali

In **Compensazione dimensionale** attiva **Converti i fori circolari in poligoni** o carica [polyholes.json](examples/polyholes.json). Il motore disegna un poligono circoscritto al foro. I lati toccano la circonferenza e gli angoli occupano spazio aggiuntivo nel materiale. Con un foro da 4 mm e un ugello da 0,4 mm ottieni otto lati. Sul modello `bushing.stl` da 6 mm il profilo di esempio limita i dodici lati calcolati a dieci.

```sh
target/release/examples/inspect fixtures/tube.stl --profile examples/polyholes.json > tube.simulation.gcode
target/release/examples/inspect fixtures/bushing.stl --hole-to-polyhole 1 \
  --hole-to-polyhole-max-edges 8 --hole-to-polyhole-twisted 0 > bushing.simulation.gcode
```

| Chiave | Effetto | Predefinito |
|---|---|---|
| `hole_to_polyhole` | Converte i fori convessi quasi circolari con più di otto vertici | 0 |
| `hole_to_polyhole_threshold` | Tolleranza in mm o % del raggio medio. Un valore elevato può includere fori ovali | 0,01 mm |
| `hole_to_polyhole_twisted` | Ruota di due quinti del passo angolare fra due vertici a ogni strato. L'orientamento si ripete ogni cinque strati | 1 |
| `hole_to_polyhole_max_edges` | Limite superiore del numero di lati, almeno tre | 50 |

Il foro deve comparire in almeno due strati consecutivi o sul primo strato del modello. Prova `blind.stl` e `shallow.stl` per confrontare un foro cieco con una cavità profonda un solo strato. Usa `--wall-maximum-deviation 0.005` per raccordi più fini. Se i vertici del poligono invadono un altro foro o escono dalla parete, aumenta il limite di lati oppure disattiva la conversione.

### Fori poligonali per volume e intervallo Z

Apri [local-polyholes.3mf](examples/local-polyholes.3mf) con il [profilo di esempio](examples/local-polyholes.json). In anteprima il foro è tondo sugli strati 1–3, esagonale sugli strati 4–7 e torna tondo sugli ultimi tre. Il modificatore copre la fascia tra 0,6 e 1,4 mm. Imposta un massimo di sei lati, una tolleranza dell’1% del raggio e un orientamento fisso.

In **Prepara → Volumi e modificatori → Modifica → Pareti → Fori poligonali** puoi cambiare le quattro opzioni. Dopo **Applica**, riaffetta e salva il 3MF per conservarle. Per applicare la stessa scelta a tutti i fori a una data altezza, usa il gruppo **Fori poligonali** negli intervalli Z. La riga di comando equivalente per una fascia è `--layer-range '0.6,1.4,0.2,hole_to_polyhole=1,hole_to_polyhole_threshold=1%,hole_to_polyhole_twisted=0,hole_to_polyhole_max_edges=6'`.

Il modificatore deve coprire il bordo del foro. Una selezione interamente nello spazio vuoto non ha effetto. Se più volumi coprono parti diverse del bordo, i valori devono coincidere. Prevalgono le impostazioni del volume su quelle dell’intervallo Z e del profilo. La prima sezione idonea fissa i valori per la sequenza continua. Se la conversione si interrompe e ricompare con la stessa geometria e gli stessi parametri, viene conservata solo la prima sequenza.

## Adesione al piatto e quota finale

In **Adesione al piatto** puoi aggiungere un bordo vicino al modello (brim) e anelli di spurgo a distanza (skirt). Entrambi sono disattivati nei profili locali per impostazione predefinita. Se selezioni un brim manuale nell'interfaccia con larghezza a zero, l'app propone 3 mm. Con il raft resta disponibile lo skirt.

Con **Dischi manuali** scegli il raggio e clicca sulla sezione del primo strato. Il centro si aggancia al bordo più vicino, anche dentro un foro. Clicca sul centro per selezionare un disco e modificare X, Y o il raggio in millimetri. Il clic destro sul centro lo elimina. Il disegno mostra la sezione del corpo orientato prima delle compensazioni e dei volumi negativi. Dopo il taglio controlla il brim nell’anteprima del primo strato.

**Salva nuovo 3MF** conserva i punti e i raggi. Il profilo di stampa rimane separato. Per riutilizzare i dischi dopo la riapertura scegli **Dischi manuali** o passa alla CLI `--brim-type painted --brim-width 3 --brim-object-gap 0.1`. La larghezza limita soltanto la penetrazione dei dischi nei fori. I punti sopra il piano di appoggio restano salvati e inattivi.

```sh
target/release/examples/inspect fixtures/hole.stl --profile examples/adhesion.json > adhesion.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --initial-layer-print-height 0.25 \
  --precise-z-height 1 --skirt-loops 1 --draft-shield enabled > shield.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `brim_type` | `no_brim`, `auto_brim`, `outer_only` esterno, `inner_only` nei fori, `outer_and_inner` su entrambi, `brim_ears` con dischi agli angoli o `painted` con dischi posizionati a mano |
| `brim_width`, `brim_object_gap`, `brim_flow_ratio` | Larghezza manuale e distanza in mm, moltiplicatore del flusso. Il bordo viene arrotondato per difetto a coppie di linee |
| `brim_ears_max_angle`, `brim_ears_detection_length`, `brim_ears_outer_only` | Angolo massimo in gradi, tolleranza di semplificazione in mm e selezione del solo contorno esterno |
| `skirt_loops`, `skirt_height`, `skirt_distance`, `skirt_type` | Da 0 a 10 anelli, numero di strati e distanza in mm. Con un unico STL, `combined` e `perobject` hanno lo stesso effetto |
| `min_skirt_length`, `skirt_start_angle`, `skirt_speed` | Filamento minimo in mm, angolo di partenza fra −180° e 180° e velocità in mm/s. Il minimo può aggiungere anelli |
| `draft_shield`, `single_loop_draft_shield` | Con almeno un anello, `enabled` estende lo skirt a tutta altezza. La seconda opzione limita a un anello gli strati dopo il primo |
| `precise_z_height`, `min_layer_height`, `max_layer_height` | In **Altezza Z finale**, 0 mantiene il passo nominale, 1 tenta di distribuire la correzione sugli ultimi cinque strati entro i limiti in mm. Senza la chiave i processi di sistema mantengono il passo nominale. Nei profili parziali caricati direttamente il simulatore accorcia l’ultimo strato alla quota del modello |

Sul cubo alto 2 mm, con il primo strato da 0,25 mm e i successivi da 0,2 mm, il passo fisso termina a 2,05 mm. La modalità precisa porta gli ultimi cinque strati a 0,19 mm. Con un minimo di 0,2 mm la correzione non è possibile e la quota resta 2,05 mm.

## Inclinazione del piatto e supporti automatici

Apri `fixtures/sloping-wall.stl` e carica [tilt.json](examples/tilt.json). In **Supporti → Inclinazione del piatto** cambia l’angolo attorno a Y da −30° a 0° e affetta di nuovo. Il fianco si allarga lungo X di 0,28 mm ogni 0,2 mm di altezza. A −30° lo stile aderente aggiunge appoggi sui primi 22 strati. A 0° il fianco rientra nella soglia di 30° e gli appoggi scompaiono.

`build_plate_tilt_x` e `build_plate_tilt_y` ammettono valori da −89° a 89°, con valore iniziale 0°. L’angolo attorno a X sposta la proiezione della sezione precedente lungo Y, quello attorno a Y lungo X. La modifica riguarda la ricerca degli sbalzi per supporti normali e ad albero. Le coordinate del pezzo e i limiti del volume restano invariati. La [cinematica del nastro](#stampanti-a-nastro) usa impostazioni separate.

```sh
target/release/examples/inspect fixtures/sloping-wall.stl --profile examples/tilt.json > tilt.simulation.gcode
target/release/examples/inspect fixtures/sloping-wall.stl --profile examples/tilt.json --build-plate-tilt-y 0 > flat.simulation.gcode
```

## Supporti manuali e dipinti

1. Apri `fixtures/arch-0.stl` e carica [supports.json](examples/supports.json). In **Supporti** attiva **Genera supporti** e scegli **Manuali**.
2. In **Prepara** apri **Dipingi il modello** e seleziona **Supporti**. Ruota la vista dal basso. Con **Forza** dipingi in verde la superficie inferiore del ponte, scegliendo **Faccia intera** oppure **Cerchio**. Puoi anche aprire [support-paint.json](examples/paint/support-paint.json) con **Apri pittura**.
3. Scegli **Fine**, affetta e controlla la base e l’interfaccia in anteprima. Con **Automatici**, usa **Blocca** in rosso per togliere i contatti indesiderati. Il tasto destro cancella il tratto. Ogni modalità conserva fino a 16 operazioni da annullare.
4. Salva un nuovo 3MF per conservare la pittura dei supporti insieme a giunzioni e filamenti. **Salva nuovo JSON** conserva la sola pittura selezionata e verifica alla riapertura la geometria e l’ordine delle facce. Il profilo di stampa va caricato separatamente.

Per provare i [volumi 3MF](docs/verification.md#volumi-3mf-per-i-supporti) apri [support-volumes.3mf](examples/support-volumes.3mf) con [supports.json](examples/supports.json). In **Prepara** il volume rosso esclude gli appoggi automatici sull’intera apertura dell’arco. Il verde forza i supporti sulla metà sinistra. Affetta e controlla i primi nove strati. **Salva nuovo 3MF** mantiene entrambi i volumi. La pittura si può modificare separatamente.

Con **Manuali**, senza zone verdi e con `enforce_support_layers` a zero, lo sbalzo rimane libero. Il raft si configura separatamente. Le zone verdi aggiungono contatti anche con il filtro dei ponti attivo. Le zone rosse agiscono sui contatti automatici. Un ramo che raggiunge un’altra zona può passare sotto una faccia rossa. La proiezione usa solo le facce rivolte verso il basso. Mantieni i distacchi dal pezzo e verifica l’anteprima, in particolare per gli alberi.

```sh
target/release/examples/inspect fixtures/arch-0.stl --profile examples/supports.json \
  --support-type 'normal(manual)' --support-paint examples/paint/support-paint.json > arch.simulation.gcode

target/release/examples/paint fixtures/arch-0.stl --target=supports --plane=xy \
  --enforce=37,34,43,34,2,23,24 > supporti.json
target/release/examples/paint fixtures/arch-0.stl --support-paint=supporti.json --export-3mf=arco.3mf
```

Il tratto va da (37, 34) a (43, 34) mm con raggio di 2 mm sulle facce 23 e 24, numerate da 1. `paint` usa le giunzioni di default. `--target=supports` e `--target=seam` scelgono la destinazione dei tratti successivi e del JSON. Anche il caricamento di un JSON seleziona la modalità corrispondente. In `inspect` usa `--support-paint` per sostituire la sola pittura dei supporti del modello. Vedi [confronto con OrcaSlicer](docs/verification.md#supporti-manuali-e-dipinti).

### Creare e modificare i volumi di supporto e negativi

In **Prepara → Volumi e modificatori** puoi aggiungere un cubo, una lastra, un cilindro, un disco, un cono, una sfera o un toro. Con **Volume da STL** inserisci il percorso di una mesh chiusa e scegli **Carica come volume**. Lo STL conserva le sue coordinate iniziali. Scegli **Forza** per aggiungere appoggi o **Escludi** per bloccare i contatti automatici. In **Supporti** verifica che **Genera supporti** sia attivo.

Per esempio, per spostare l'appoggio da sinistra a destra sull'[arco](examples/support-volumes.3mf), seleziona **2 · Forza**, scegli **Modifica**, porta il centro X da −3 a 3 mm e premi **Applica**. Affetta con [supports.json](examples/supports.json) e controlla i primi nove strati. **Duplica** crea una copia modificabile. Per eliminare il volume selezionato scegli **Rimuovi** e conferma. **Annulla** scarta la bozza corrente.

Il centro e le dimensioni sono in millimetri nelle coordinate del modello prima della posa sul piatto. Su una mesh esistente le tre dimensioni ridimensionano l'ingombro lungo X, Y e Z. Le rotazioni si applicano in quest'ordine attorno al centro, dopo il ridimensionamento. Dopo **Applica** l'app mostra il nuovo ingombro e azzera gli angoli per la prossima modifica. Gli angoli già applicati restano nella geometria. Prima di affettare o esportare, applica o annulla la bozza. Usa **Salva nuovo 3MF** per mantenere le forme e la loro funzione.

Per creare un foro o una tasca scegli **Sottrai** e premi **Applica**. Il volume viola toglie materiale anche con i supporti disattivati. Apri [negative.3mf](examples/negative.3mf) e affetta con strati da 0,2 mm. Al centro della piastra da 16 × 16 × 2 mm vedrai un foro quadrato da 4 mm nei primi cinque strati e da 8 mm nei cinque successivi. Per provare un foro passante uniforme, rimuovi il volume largo 8 mm e affetta di nuovo. Il corpo originale resta intatto.

I [volumi negativi](docs/verification.md#volumi-negativi) si applicano anche al calcolo della resina. Per più oggetti usa la stampa per oggetto. Evita di eliminare un intero strato alla base o tra due sezioni del pezzo.

Vedi [prove delle sette forme e limiti](docs/verification.md#editor-dei-volumi-di-supporto).

### Riempimento locale

Per rinforzare una zona del pezzo vai in **Prepara → Volumi e modificatori → Aggiungi volume**. Scegli una forma, premi **Riempimento**, imposta il centro e le dimensioni e premi **Applica**. Puoi anche partire da una mesh chiusa con **Volume da STL**. Il volume azzurro parte da una densità del 50%. Attiva solo i parametri da cambiare. Se due volumi si sovrappongono, per ciascuna opzione prevale l'ultimo volume che la specifica.

Apri [local-infill.3mf](examples/local-infill.3mf) con [local-infill.json](examples/local-infill.json). La piastra ha pareti continue e tre zone. A sinistra il riempimento rettilineo è al 45%. Al centro mantiene il 45% e ruota di 90°. A destra conserva la rotazione e torna al 20% del profilo. L'esempio lascia aperte le facce superiore e inferiore per rendere visibili le linee. Salva un nuovo 3MF per conservare i due volumi e i loro parametri.

| Opzioni locali | Effetto |
|---|---|
| `sparse_infill_density`, `sparse_infill_pattern`, `infill_direction` | Densità da 0 a 100%, trama e direzione in gradi |
| `infill_anchor`, `infill_anchor_max`, `fill_multiline` | Lunghezze di ancoraggio in mm o in percentuale del passo e numero di linee |
| `gyroid_optimized`, `symmetric_infill_y_axis`, `infill_shift_step` | Ottimizzazione del giroide, simmetria e spostamento tra strati nelle trame compatibili |
| `lateral_lattice_angle_1`, `lateral_lattice_angle_2`, `infill_overhang_angle` | Inclinazioni dei reticoli e angolo di sbalzo |
| `sparse_infill_speed`, `sparse_infill_flow_ratio`, `sparse_infill_line_width` | Velocità, fattore di flusso e larghezza del riempimento sparso |
| `internal_solid_infill_speed`, `internal_solid_infill_flow_ratio`, `internal_solid_infill_line_width`, `internal_solid_infill_pattern` | Velocità, flusso, larghezza e trama del pieno interno |
| `solid_infill_direction`, `top_layer_direction`, `bottom_layer_direction` | Direzione del pieno e angoli specifici delle due facce |
| `top_surface_speed`, `top_surface_line_width`, `top_solid_infill_flow_ratio`, `bottom_solid_infill_flow_ratio` | Velocità e larghezza della faccia superiore e flussi delle due facce |
| `top_surface_pattern`, `top_surface_fill_order`, `top_surface_density` | Trama, ordine e densità della faccia superiore |
| `bottom_surface_pattern`, `bottom_surface_fill_order`, `bottom_surface_density` | Trama, ordine e densità della faccia inferiore |

Per provare le velocità apri [local-rates.3mf](examples/local-rates.3mf) con [local-rates.json](examples/local-rates.json). Sul quinto strato il riempimento a sinistra passa a 25 mm/s con flusso 1,10. A destra conserva 55 mm/s e flusso 1,00. La faccia superiore usa 18 e 35 mm/s. Per attivare i fattori di flusso del riempimento sparso e del pieno interno abilita `set_other_flow_ratios` nel profilo. Le due facce mantengono fattori indipendenti. Le velocità rispettano i limiti di portata e il primo strato conserva le sue impostazioni.

La funzione agisce sul riempimento FFF e sulle facce del modello. Le pareti restano comuni alle zone se si modifica solo il riempimento. Vedi la [verifica delle velocità e dei flussi](docs/verification.md#velocità-e-flussi-locali). Restano esclusi vaso e cubico adattivo o di supporto. Per più oggetti usa la stampa per oggetto. Vedi [confronto e limiti](docs/verification.md#modificatori-di-riempimento).

### Pareti per volume

In **Prepara → Volumi e modificatori → Aggiungi volume** scegli la forma e premi **Pareti**. Il numero di pareti parte dal valore del processo. Seleziona le opzioni da sostituire, modifica i valori e premi **Applica**. Puoi passare a **Riempimento** per cambiare anche la trama nella stessa zona. Il conteggio sopra le opzioni indica quanti parametri sono attivi in ciascuna scheda. Le modifiche si salvano nel 3MF.

Prova [local-walls.3mf](examples/local-walls.3mf) con [local-walls.json](examples/local-walls.json). Sul quinto strato la metà sinistra ha tre pareti, esterna a 22 mm/s e interne a 30 mm/s, e una griglia al 42%. La metà destra mantiene due pareti a 40 mm/s e un riempimento rettilineo al 20%. Lungo il confine ciascuna zona ha il suo perimetro. Una zona non separa le pareti se cambia solo la trama del riempimento.

| Parametri | Effetto |
|---|---|
| `wall_loops`, `outer_wall_line_width`, `inner_wall_line_width` | Da 1 a 10 pareti e larghezze in mm o in percentuale del diametro dell'ugello |
| `wall_sequence`, `wall_direction`, `is_infill_first` | Ordine dei perimetri, verso e precedenza del riempimento |
| `only_one_wall_first_layer`, `only_one_wall_top`, `alternate_extra_wall` | Una sola parete alla base o in cima, oppure una parete in più a strati alterni |
| `precise_outer_wall`, `detect_thin_wall`, `unsupported_wall_last` | Precisione esterna, recupero delle pareti sottili in Classic e precedenza delle pareti sostenute |
| `outer_wall_speed`, `inner_wall_speed`, `gap_infill_speed` | Velocità delle pareti esterne, interne e degli interstizi in mm/s |
| `small_perimeter_speed`, `small_perimeter_threshold` | Velocità in mm/s o in percentuale della velocità esterna e raggio limite in mm |

Due zone con profili compatibili condividono le pareti. Come in OrcaSlicer, cambiare solo `alternate_extra_wall`, `precise_outer_wall` o `small_perimeter_threshold` può quindi lasciare invariata una parte del modello. Queste opzioni si applicano quando il volume copre l'intera sezione o quando un altro parametro, per esempio `wall_loops`, separa la zona. La larghezza del primo strato ha la precedenza. Valgono gli stessi limiti del [riempimento locale](#riempimento-locale). Vedi [confronto con OrcaSlicer](docs/verification.md#pareti-per-volume).

### Stiratura e flussi locali

Apri [local-finish.3mf](examples/local-finish.3mf) con [local-finish.json](examples/local-finish.json). Nell'anteprima dell'ultimo strato cerca le passate di stiratura. A sinistra sono distanti 0,12 mm e viaggiano a 18 mm/s, a destra sono distanti 0,18 mm e viaggiano a 26 mm/s. Le due zone condividono la parete esterna.

In **Prepara → Volumi e modificatori** seleziona un volume, premi **Modifica** e apri **Stiratura**. Prova a disattivare la stiratura in una metà, poi premi **Applica** e riaffetta. Per conservare la modifica salva il 3MF. Il profilo di processo è separato.

Le schede **Pareti** e **Stiratura** includono questi controlli.

| Scheda | Opzioni | Effetto |
|---|---|---|
| Stiratura | `ironing_type`, `ironing_pattern` | Nessuna stiratura, facce superiori, ultimo strato o pieno. Trama rettilinea o concentrica |
| Stiratura | `ironing_speed`, `ironing_flow`, `ironing_spacing`, `ironing_inset` | Velocità, flusso, passo e rientro dal bordo fisico. I valori specifici del filamento hanno la precedenza |
| Stiratura | `ironing_angle`, `ironing_angle_fixed` | Angolo fisso oppure relativo alla direzione del pieno |
| Pareti | `outer_wall_flow_ratio`, `inner_wall_flow_ratio`, `gap_fill_flow_ratio` | Fattori per pareti esterne, interne e interstizi, attivi con `set_other_flow_ratios` |
| Pareti | `filter_out_gap_fill`, `min_width_top_surface` | Lunghezza minima per riempire un interstizio e larghezza minima della superficie superiore per la parete singola |
| Pareti | `infill_wall_overlap`, `top_bottom_infill_wall_overlap` | Sovrapposizione con le pareti per il riempimento e per le facce |
| Pareti | `overhang_reverse`, `overhang_reverse_internal_only`, `overhang_reverse_threshold` | Inversione del verso sugli sbalzi, limitazione alle pareti interne e soglia |

Cambiare solo il fattore di flusso su parte di una parete continua può lasciare invariata tutta la parete. Per provare un flusso locale copri l'intera sezione oppure cambia anche la velocità della parete nella zona. Il filtro degli interstizi, la larghezza minima e le tre opzioni di inversione sono disponibili anche negli intervalli in Z. Vedi [verifica e limiti](docs/verification.md#stiratura-e-flussi-locali).

### Ponti e sbalzi locali

Apri [local-bridges.3mf](examples/local-bridges.3mf) con [local-bridges.json](examples/local-bridges.json). All'undicesimo strato, a Z = 2,2 mm, la campata dell'arco si divide in due zone da 17 e 29 mm/s. Le pareti sospese sono condivise e usano i 17 mm/s del primo modificatore.

In **Prepara → Volumi e modificatori** seleziona il volume, premi **Modifica** e apri **Ponti**. Attiva le voci da cambiare, premi **Applica** e riaffetta. Salva il 3MF per conservare le modifiche. Puoi combinare ponti, pareti, riempimento, stiratura, giunzioni e rugosità nello stesso volume. Le otto schede offrono in totale 171 opzioni, comprese le [assegnazioni dei filamenti](#filamenti-per-volume-e-intervallo-di-altezza), le [impostazioni del profilo Z](#profilo-z-sulle-superfici-inclinate), le [sequenze di angoli](#orientamento-per-volume), la [pulizia dell’ugello](#pulizia-ugello-per-volume), la [stiratura del filamento](#stiratura-del-filamento-e-velocità-locali), la [densità adattiva](#densità-per-volume), gli [strati pieni](#strati-pieni-per-volume), i [gusci](#gusci-per-volume) e il [riempimento combinato](#riempimento-combinato-per-volume).

| Opzioni della scheda Ponti | Effetto |
|---|---|
| `bridge_speed`, `internal_bridge_speed` | Velocità del ponte in mm/s e velocità interna in mm/s o in percentuale della prima. Lo zero per i ponti interni richiede un limite di portata positivo |
| `bridge_angle`, `internal_bridge_angle`, `relative_bridge_angle` | Angoli esterno e interno da 0° a 180°. Zero per il rilevamento automatico. Con angolo relativo il valore si aggiunge alla direzione rilevata |
| `bridge_line_width`, `bridge_density` | Larghezza in mm o in percentuale del diametro dell'ugello e densità del ponte esterno dal 10 al 125% |
| `bridge_flow`, `internal_bridge_flow` | Il flusso del ponte modifica la geometria del cordone. Il fattore interno regola anche il materiale estruso sulle linee interne |
| `counterbore_hole_bridging` | Ponti sui fori lamati. `none` lascia la parete ordinaria, `partiallybridge` mantiene aperto il foro pilota, `sacrificiallayer` crea una membrana da rimuovere |
| `make_overhang_printable` | [Correzione locale](#correzione-degli-sbalzi-per-volume) della geometria prima del calcolo delle pareti e dei supporti |
| `extra_perimeters_on_overhangs` | Rinforzo degli sbalzi con perimetri ancorati. Richiede il rilevamento degli sbalzi e almeno una parete |
| `detect_overhang_wall`, `overhang_flow_ratio` | Rilevamento delle pareti sospese e relativo fattore di flusso, attivo con `set_other_flow_ratios` |
| `enable_overhang_speed`, `overhang_1_4_speed` fino a `overhang_4_4_speed` | Rallentamento e quattro velocità in mm/s o in percentuale della velocità della parete |

Le stesse opzioni sono disponibili negli intervalli in Z. Cambiare solo la velocità del ponte lascia continue le pareti. Cambiare il rilevamento degli sbalzi può invece creare una parete lungo il confine del volume. Vedi [confronto e limiti](docs/verification.md#ponti-e-sbalzi-locali).

### Lamature e perimetri extra per volume

- Apri [local-counterbore.3mf](examples/local-counterbore.3mf) con [local-counterbore.json](examples/local-counterbore.json). Osserva il settimo strato a Z = 1,4 mm. Il modificatore attiva il ponte parziale sulla lamatura di diametro 8 mm e lascia libero il foro passante di 3 mm. In **Prepara → Volumi e modificatori → Modifica → Ponti** scegli `sacrificiallayer` e riaffetta per vedere la membrana. La membrana va rimossa dopo la stampa.
- Apri [local-overhangs.3mf](examples/local-overhangs.3mf) con [local-overhangs.json](examples/local-overhangs.json). All’undicesimo strato, a Z = 2,2 mm, i perimetri extra partono dal pilastro e occupano la parte a sbalzo. Disattiva **Perimetri extra sugli sbalzi** nel modificatore per confrontare le linee del ponte ordinario.

Copri con il modificatore lo strato che si estende oltre l’appoggio. Selezionare solo la cavità sottostante non cambia il ponte. Le regioni con pareti compatibili condividono la scelta del rinforzo. Prevale quella con la densità di riempimento rado più alta e, a parità di densità, la prima regione. Per mantenere la membrana sull’intero foro, seleziona la modalità sacrificale su tutta la sezione interessata. Vedi [confronti e limiti](docs/verification.md#lamature-e-perimetri-extra-per-volume).

### Correzione degli sbalzi per volume

Apri [local-conical.3mf](examples/local-conical.3mf) con [local-conical.json](examples/local-conical.json). Il modificatore copre metà della mensola e del pilastro. Osserva il decimo strato a Z = 2 mm. Sotto una sola metà della mensola compare una rampa. **Il materiale aggiunto resta nel pezzo.** Per confrontare le due versioni, disattiva **Correggi la geometria degli sbalzi** in **Prepara → Volumi e modificatori → Modifica → Ponti** e riaffetta.

Per osservare come Arachne adatta la larghezza, torna al quarto strato. Una sola linea sottile raggiunge il pilastro. Al quinto strato la rampa si allarga e compaiono due linee di circa 0,43 mm. Con Classic controlla gli interstizi agli strati 5 e 7. Il filtro sulla lunghezza minima può escluderli. Vedi [nervature sottili e rampe](docs/verification.md#nervature-sottili-e-rampe).

Puoi attivare la stessa opzione negli intervalli Z. Sul modello senza modificatore, scegli da 1,8 a 2,2 mm per aggiungere materiale al solo strato 10. Se l’intervallo parte da 2 mm, manca una sezione attiva sul pilastro e la mensola rimane sospesa. L’angolo e l’area limite degli incavi si regolano nel [profilo generale](#rendi-stampabili-gli-sbalzi). Vedi [misure e limiti](docs/verification.md#correzione-degli-sbalzi-per-volume).

### Giunzioni a sciarpa locali

Apri [local-scarf.3mf](examples/local-scarf.3mf) con [local-scarf.json](examples/local-scarf.json) e affetta. Nell'anteprima **Giunzioni** passa dal primo al secondo strato. Su una metà della piastra la sciarpa interessa il solo contorno, sull’altra anche la parete interna.

| Impostazione | Prima metà | Seconda metà |
|---|---:|---:|
| Lunghezza richiesta | 6 mm | 10 mm |
| Altezza di partenza sullo strato precedente | 30% (0,06 mm) | 20% (0,04 mm) |
| Limite di velocità | 17 mm/s | 75% di 40 mm/s (30 mm/s) |
| Moltiplicatore del flusso | 0,95 | 1 |

In **Prepara → Volumi e modificatori** seleziona il volume, premi **Modifica** e apri **Giunzioni**. Seleziona le voci da cambiare, premi **Applica** e riaffetta. Per togliere la sciarpa in una zona scegli `none`. Deselezionando la voce, la zona eredita il valore precedente. Salva il 3MF per conservare i valori locali. Il profilo JSON è separato.

Le 11 [opzioni della sciarpa](#giunzione-a-sciarpa) possono creare perimetri distinti lungo il confine del volume. La dodicesima, `seam_gap`, regola lo spazio di chiusura in mm o in percentuale del diametro dell’ugello. Da sola mantiene il perimetro condiviso. Negli intervalli in Z trovi geometria e soglie in **Pareti**, velocità e flusso in **Velocità e flusso**. Vedi [confronto e limiti](docs/verification.md#giunzioni-a-sciarpa-locali).

### Rugosità locale

Apri [local-fuzzy.3mf](examples/local-fuzzy.3mf) con [local-fuzzy.json](examples/local-fuzzy.json) e affetta. Nell’anteprima ingrandisci il bordo della piastra al secondo strato. Le due metà condividono la parete. Sul lato anteriore il rumore Perlin ha ampiezza 0,16 mm e passo medio 0,30 mm. Sul lato posteriore il rumore casuale ha ampiezza 0,08 mm e passo medio 0,22 mm. Il primo strato e il giro interno restano lisci.

In **Prepara → Volumi e modificatori** seleziona un volume, premi **Modifica** e apri **Rugosità**. Per creare una zona nuova aggiungi una forma e scegli **Rugosità**. Attiva le voci da cambiare, premi **Applica** e riaffetta. Il 3MF conserva le scelte locali. Le 12 [opzioni della superficie ruvida](#superficie-ruvida) sono disponibili anche in **Pareti** negli intervalli in Z.

Per lasciare un tratto liscio sopra una zona ruvida, aggiungi un secondo volume e imposta **Pareti da trattare** su `disabled_fuzzy`. Scegli `none` se vuoi mantenere la rugosità sulle facce dipinte. Quando due volumi si sovrappongono, il secondo modifica solo i valori attivati. Sui tratti parziali il motivo `ripple` segue il contorno fino al limite della zona. Vedi [confronto con OrcaSlicer](docs/verification.md#rugosità-locale).

### Riempimento avanzato per volume

Apri [local-zag.3mf](examples/local-zag.3mf) con [local-zag.json](examples/local-zag.json) e affetta. La metà anteriore della piastra usa Locked Zag. La fascia esterna da 1,5 mm è più fitta del nucleo. Nella metà posteriore il nido d’ape 3D ha angoli arrotondati e celle chiuse in alto. Le due metà condividono le pareti esterne.

In **Prepara → Volumi e modificatori** seleziona un volume, premi **Modifica** e apri **Riempimento**. Attiva le voci da cambiare, premi **Applica** e riaffetta. Per vedere come cambia la larghezza delle linee, prova a invertire le due larghezze in **Locked Zag**. Il profilo di esempio usa un ugello da 0,4 mm.

| Impostazione | Chiave 3MF | Valore nell’esempio |
|---|---|---|
| Spessore della fascia | `skin_infill_depth` | 1,5 mm |
| Estensione del nucleo nella fascia | `infill_lock_depth` | 0,25 mm |
| Densità della fascia e del nucleo | `skin_infill_density`, `skeleton_infill_density` | 40% e 15% |
| Larghezza delle rispettive linee | `skin_infill_line_width`, `skeleton_infill_line_width` | 125% dell’ugello (0,5 mm) e 0,36 mm |
| Arrotondamento delle curve | `sparse_infill_smooth_factor` | 65% |
| Chiusura delle celle del nido d’ape 3D | `infill_complete_top` | Attiva |

Il 3MF conserva anche le voci che la trama attuale ignora. Se un secondo volume attiva una trama compatibile, nella zona comune eredita le voci del primo. La chiusura delle celle riguarda il disegno interno del nido d’ape. Lo spessore del guscio superiore si regola a parte. Vedi [confronto e limiti](docs/verification.md#riempimento-avanzato-per-volume).

### Flusso di stampa per volume

Apri [local-flow.3mf](examples/local-flow.3mf) con [local-flow.json](examples/local-flow.json) e affetta. Nell’anteprima delle velocità confronta le due metà della piastra dal secondo strato. Le velocità diverse fanno generare due gruppi di percorsi, ciascuno con il proprio flusso.

| Valore nell’esempio | Metà anteriore | Metà posteriore |
|---|---:|---:|
| Fattore di stampa | 1,12 | 0,86 |
| Fattore aggiuntivo del primo strato | 0,83 | 1,08 |
| Prodotto dei due fattori sul primo strato | 0,9296 | 0,9288 |
| Velocità parete esterna | 24 mm/s | 32 mm/s |
| Velocità riempimento rado | 28 mm/s | 46 mm/s |

In **Prepara → Volumi e modificatori** seleziona un volume, premi **Modifica** e apri **Riempimento → Flusso del volume**. Dopo una modifica premi **Applica** e riaffetta.

- **Flusso di stampa** (`print_flow_ratio`) moltiplica il flusso delle pareti e dei riempimenti del gruppo. Un valore di 1 mantiene il flusso nominale.
- **Flusso del primo strato** (`first_layer_flow_ratio`) richiede `set_other_flow_ratios` attivo nel profilo, come nell’esempio.
- **Compensa tratti brevi** (`small_area_infill_flow_compensation`) permette di sospendere localmente la compensazione delle linee corte nelle superfici piene. Per riattivarla serve un modello di compensazione abilitato nel profilo.

Se cambi solo il flusso, due zone compatibili possono condividere gli stessi percorsi. In quel caso si applica il flusso della prima zona del gruppo. Per rendere indipendente il riempimento puoi impostare velocità diverse nelle due zone. Per le pareti puoi cambiare la velocità esterna, tenendo presente che ciò può creare un perimetro interno lungo il confine. Vedi [verifica e limiti](docs/verification.md#flusso-di-stampa-per-volume).

### Orientamento per volume

Apri [local-angles.3mf](examples/local-angles.3mf) con [local-angles.json](examples/local-angles.json). La piastra è ruotata di 30° e contiene due modificatori adiacenti. Nell’anteprima del quarto strato le linee rade del primo volume hanno un angolo di 120° rispetto all’asse X, quelle del secondo di 30°.

| Opzione | Primo volume | Secondo volume |
|---|---|---|
| Segui la rotazione del pezzo | Sì | No |
| Sequenza del riempimento rado | `0,30,60,90` | `+15#2` |
| Sequenza dei solidi | `20,45,115` | `0,90` |

In **Prepara → Volumi e modificatori** scegli un volume, premi **Modifica** e apri **Riempimento → Orientamento**. Seleziona una voce per sostituire il valore ereditato. Per sospendere una sequenza solo in quel volume, attiva la voce e lascia il testo vuoto. Premi **Applica** e riaffetta.

Le [sequenze](#rotazione-per-strato) partono dal primo strato del modello, anche se il volume inizia più in alto. Le direzioni esplicite delle facce superiore e inferiore hanno precedenza sulla sequenza dei solidi. Per ruotare il motivo insieme al pezzo usa la rotazione dell’istanza.

**Centro del motivo** governa la posizione delle curve sulle facce superiori e inferiori. Per osservarne l’effetto imposta il motivo superiore su `archimedeanchords` in un solo volume. Con `each_surface` la spirale parte dal centro della singola superficie, con `each_model` dal centro del corpo e con `each_assembly` dal centro dell’assieme. Vedi [verifica e limiti](docs/verification.md#orientamento-per-volume).

### Pulizia ugello per volume

Apri [local-wipe.3mf](examples/local-wipe.3mf) con [local-wipe.json](examples/local-wipe.json) e affetta. In anteprima abilita **Spostamenti**. Dal quarto al settimo strato il modificatore aggiunge l’ingresso azzurro e l’uscita dorata sulla parete esterna. La pulizia verde durante la retrazione passa da 60 a 23 mm/s. All’ottavo strato ritornano i valori del profilo.

In **Prepara → Volumi e modificatori** scegli il volume, premi **Modifica** e apri **Giunzioni → Pulizia ugello**. Seleziona le voci da cambiare, premi **Applica** e riaffetta. Puoi regolare le stesse sei opzioni per intervallo di altezza.

| Controllo | Effetto |
|---|---|
| Avvicinati alla giunzione dall’interno | Aggiunge un breve ingresso quando la parete interna è vicina |
| Rientra alla fine del perimetro | Sposta l’ugello verso il materiale a fine anello con più pareti impostate |
| Pulisci verso le pareti interne | Sposta la pulizia in retrazione verso una parete interna dove c’è appoggio |
| Distanza verso l’interno | Usa da 0 a 2 mm o da 0 a 100% della larghezza estrusa. Nell’esempio il 65% di 0,4 mm vale 0,26 mm |
| Usa la velocità di stampa | Usa la velocità dell’ultima estrusione |
| Velocità di pulizia | Disattiva **Usa la velocità di stampa** per impostare mm/s o una percentuale della velocità di spostamento. Il minimo è 10 mm/s |

Per la pulizia durante la retrazione attiva `wipe` nel profilo e imposta una distanza positiva. Ingresso e uscita funzionano anche senza retrazione. Se cambia solo la pulizia, due zone adiacenti possono condividere il perimetro. Il percorso usa allora le impostazioni della regione che genera l’anello, anche sulla parte che attraversa il modificatore. Vedi [confronto e limiti](docs/verification.md#pulizia-ugello-per-volume).

### Stiratura del filamento e velocità locali

Apri [local-ironing.3mf](examples/local-ironing.3mf) con [local-ironing.json](examples/local-ironing.json). Affetta e osserva la stiratura dell’ultimo strato. Il primo modificatore imposta i valori del filamento su tutta la piastra. Nella metà anteriore il secondo modifica il processo e il terzo azzera le quattro sostituzioni del filamento con `nil`.

| Parametro | Metà anteriore | Metà posteriore |
|---|---:|---:|
| Velocità | 21 mm/s | 17 mm/s |
| Flusso | 15% | 22% |
| Passo delle linee | 0,19 mm | 0,25 mm |
| Rientro dal bordo | 0,45 mm | 0,9 mm |

In **Prepara → Volumi e modificatori** scegli un volume, premi **Modifica** e apri **Stiratura → Stiratura del filamento**. Se lasci una voce deselezionata, erediti le impostazioni del filamento. Se la selezioni e scrivi `nil`, torna attivo il valore del processo in quella zona. Per provare, togli la spunta alla velocità del filamento nel terzo modificatore. Dopo **Applica** e una nuova simulazione entrambe le metà avranno velocità di 17 mm/s.

Puoi impostare queste quattro voci anche per intervallo Z. La stiratura deve essere abilitata per la superficie interessata. Le due schede seguenti aggiungono tre controlli locali.

- In **Ponti** attiva **Rallenta sui bordi sollevati** insieme al rallentamento sugli sbalzi. Il calcolo tiene conto del materiale depositato prima di entrare nel volume.
- In **Pareti** puoi cambiare la velocità e la soglia per i piccoli perimetri dei supporti. Come in OrcaSlicer, una velocità diversa può creare pareti distinte lungo il confine del modificatore. La sola soglia conserva le pareti condivise. Per cambiare la velocità dei supporti comuni al pezzo usa il profilo generale.

Vedi [confronti con OrcaSlicer](docs/verification.md#stiratura-del-filamento-e-velocità-locali).

### Densità per volume

Apri [local-density.3mf](examples/local-density.3mf) con [local-density.json](examples/local-density.json). Affetta la piastra e osserva gli strati dal quarto al settimo. I due volumi condividono le pareti e usano un giroide al 20% vicino alla superficie.

| Zona | Modalità | Gradiente | Densità interna |
|---|---|---|---:|
| Anteriore | `smooth_blend` | Quadratico | 8% |
| Posteriore | `stepped_shells` | Esponenziale | 6% |

In **Prepara → Volumi e modificatori** scegli un volume, premi **Modifica** e apri **Riempimento → Densità adattiva**. Prova a cambiare la densità interna di una metà. Dopo **Applica** riaffetta e confronta i percorsi nello strato centrale. Questi parametri funzionano con `gyroid`, `tpmsd` e `tpmsfk`. Le distanze sono calcolate rispetto alla superficie del pezzo intero. Il confine del modificatore non diventa una parete.

Su un modello con più corpi separati, attiva **Origine distinta per corpo** per centrare la trama di ciascun corpo indipendentemente. Puoi usare anche la trama `lightning`. I tre angoli di Lightning accettano valori da 5° a 85°. Il motore genera un solo insieme di rami con gli angoli e il raggio della prima regione, poi ritaglia i percorsi nelle varie zone. Per regolare tutti i rami cambia gli angoli nel profilo generale, tenendo conto di eventuali intervalli Z che partono dalla base.

Le sette impostazioni sono disponibili anche per intervallo Z. Vedi [confronto e limiti](docs/verification.md#densità-per-volume).

### Strati pieni per volume

Apri [local-solids.3mf](examples/local-solids.3mf) con il [profilo di esempio](examples/local-solids.json) e affetta. La piastra ha dieci strati. Sulla metà anteriore la sequenza `3,6#2` aggiunge materiale agli strati 3, 6 e 7. Osserva anche gli appoggi negli strati 2 e 5. Il profilo lascia aperte le facce per rendere visibili i percorsi interni in anteprima.

In **Prepara → Volumi e modificatori → Modifica → Riempimento** puoi regolare due voci.

- **Strati pieni aggiuntivi** accetta una sequenza come `4` per ripetere l’inserto ogni quattro strati o `4,8#2,15` per selezionare 4, 8, 9 e 15. Il conteggio parte dal primo strato del modello, esclude il raft e prosegue attraverso gli intervalli Z. Attiva il campo e lascialo vuoto per annullare una sequenza ereditata.
- **Area minima per il riempimento rado** rende piena ogni isola con area minore o uguale alla soglia in mm². L’area comprende la sovrapposizione con le pareti. A densità zero si possono ancora programmare gli strati pieni, mentre la soglia è inattiva.

Entrambe le opzioni sono disponibili anche per intervallo Z. Per esempio, `--layer-range '0.4,1.8,0.2,extra_solid_infills=4,8#2,minimum_sparse_infill_area=0'` imposta la sequenza e disattiva la soglia nell’intervallo. Vedi [confronto e limiti](docs/verification.md#strati-pieni-per-volume).

### Gusci per volume

Apri [local-shells.3mf](examples/local-shells.3mf) con il [profilo di esempio](examples/local-shells.json). La piastra ha due modificatori affiancati. La metà posteriore ha un fondo di due strati, la metà anteriore un tetto di due strati. L’altra faccia di ciascuna zona è aperta per mostrare il riempimento. Nell’anteprima controlla il fondo agli strati 1 e 2, l’appoggio all’8, il ponte interno al 9 e il tetto al 10.

In **Prepara → Volumi e modificatori → Modifica → Riempimento → Gusci e superfici** puoi regolare otto opzioni.

- Per ciascuna faccia scegli il numero di strati e lo spessore minimo in mm. Con strati da 0,2 mm, un minimo di 0,8 mm e un solo strato richiesto ottieni quattro strati. Con zero strati disattivi il guscio anche se hai indicato uno spessore.
- Il rinforzo delle pareti inclinate controlla dove estendere il pieno sotto e sopra gli sbalzi. Puoi scegliere `none`, `ensure_critical_only`, `ensure_moderate` o `ensure_all`.
- Nelle zone con una superficie superiore puoi impostare espansione, direzione e margine. La direzione interna estende il pieno nei fori della zona, quella esterna oltre il suo contorno. Il margine limita la crescita vicino al bordo.

Le stesse opzioni sono disponibili per intervallo Z. Salva il 3MF per conservare i valori locali. Vedi [confronto e limiti](docs/verification.md#gusci-per-volume).

### Riempimento combinato per volume

Con [local-combine.3mf](examples/local-combine.3mf) e [local-combine.json](examples/local-combine.json) puoi vedere due altezze di riempimento nello stesso pezzo. Il profilo usa strati da 0,1 mm, un ugello da 0,4 mm e un limite del 50%. Sul fronte della piastra il modificatore porta il limite al 75%.

1. Affetta il modello e osserva le linee del riempimento rado in anteprima. Il primo strato resta alto 0,1 mm su tutta la piastra.
2. Al terzo strato il retro riceve una passata da 0,2 mm. Al quarto il fronte ne riceve una da 0,3 mm. Al settimo entrambe le zone ricevono materiale, ciascuna con la sua altezza.
3. In **Prepara → Volumi e modificatori → Modifica → Riempimento → Riempimento rado** cambia **Altezza massima combinata** in mm o in percentuale del diametro dell’ugello. Con 0 il limite è automatico. Per stampare il fronte a ogni strato seleziona **Combina il riempimento di più strati** e togli la spunta da **Attivo**. Deselezionando l’opzione torni al valore ereditato.

La combinazione riguarda soltanto la parte comune a tutti gli strati del gruppo. A densità 100% si applica al pieno interno. Le pareti, le facce esterne e i ponti conservano le proprie altezze. Vedi [confronto e limiti](docs/verification.md#riempimento-combinato-per-volume).

## Supporti normali

Nel desktop apri **Supporti**, attiva **Genera supporti** e scegli **Normali**. Il profilo [supports.json](examples/supports.json) applica lo stile **Aderente**. Sul modello `arch-0` mostra la base dal primo al sesto strato e l'interfaccia dal settimo al nono. Il decimo lascia spazio sotto il ponte. Il modello `window` ha anche una base solida. Con **Solo dal piatto** la finestra rimane libera.

In **Supporti → Struttura e primo strato → Motivo della base** puoi scegliere fra i sei valori di OrcaSlicer. Il primo strato sul piatto conserva il tratteggio fitto. Il motivo della base riguarda i successivi strati di sostegno. Le interfacce hanno un selettore separato.

| Motivo | Supporti normali | Alberi organici | Alberi snelli, robusti e ibridi |
|---|---|---|---|
| Predefinito | Rettilineo | Rami cavi | Rami cavi, colonne ibride riempite |
| Rettilineo | Linee parallele | Parete e linee parallele | Linee parallele con pareti secondo la sezione |
| Rettilineo alternato | Rotazione di 90° a strati alterni | Parete e linee alternate | Linee alternate |
| Nido d’ape | Celle esagonali | Parete e celle | Celle con pareti secondo la sezione |
| Lightning | Rettilineo con avviso | Rettilineo con avviso | Ramificazioni interne sotto i contatti |
| Cavo | Rettilineo con avviso | Guscio | Guscio, anche nelle colonne ibride |

Per confrontare i motivi prova [il nido d’ape sull’arco](examples/support-honeycomb.json) e [Lightning sulla mensola](examples/support-lightning.json). Seleziona un singolo strato dopo il primo e prima dell’interfaccia. Distanza e angolo del motivo sono indipendenti dai parametri del riempimento del modello.

```sh
cargo build --locked --release --example inspect
python3 -B scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/arch-0.stl --profile examples/support-honeycomb.json > hex.simulation.gcode
target/release/examples/inspect fixtures/shelf.stl --profile examples/support-lightning.json > lightning.simulation.gcode
```

Per le differenze residue fra i due motori vedi [misure delle basi e delle interfacce](docs/verification.md#motivi-della-base-dei-supporti).

Con **Escludi i ponti dai supporti** il riempimento del ponte rimane libero. Il programma controlla separatamente le pareti. Con [bridge_supports.json](examples/bridge_supports.json) osserva la differenza tra un arco con due appoggi e uno sbalzo laterale. Su `arch-0` non servono colonne. Su `cantilever` restano due piccoli appoggi sotto gli angoli liberi.

Il profilo attiva anche i ponti spessi. Con una distanza verticale positiva il programma tiene conto del diametro dei fili tondi quando ritaglia la sommità dei supporti normali. Con distanza superiore zero e l'esclusione dei ponti disattivata, il lato inferiore del modello usa le impostazioni della superficie inferiore. Verifica gli appoggi in anteprima, soprattutto con più pareti, con la griglia o con modelli ruotati.

**Escludi piccoli sbalzi** valuta insieme le zone vicine su strati consecutivi. Una rampa può quindi ricevere supporti anche se ciascun gradino è molto stretto. Nell'esempio della mensola a 55° i supporti aderiscono agli angoli. Il primo strato contiene sia la base sia l'interfaccia, che prosegue fino al settimo. La rampa rimane parte del modello dopo il distacco dei supporti.

Con **Griglia** le colonne occupano celle centrate rispetto all'ingombro del modello. Se la distanza superiore è positiva, il contatto può essere più stretto della colonna. Su `arch-0.stl` con cordoni di supporto da 0,5 mm il settimo e l'ottavo strato includono ancora base e interfaccia. Al nono rimane solo l'interfaccia. Con l'esclusione dei ponti, verifica l'arco ruotato a 30° in anteprima. In questo caso Rust omette i supporti che OrcaSlicer lascia sotto un lato dell'arco.

Lo stile delle colonne e il motivo dell'interfaccia si impostano separatamente. Con `support_interface_pattern=grid` le linee rade si incrociano sullo stesso strato e condividono i collegamenti lungo i bordi. La [prova sulla griglia](docs/verification.md#supporti-a-griglia) confronta sei modelli con entrambi i generatori di pareti.

Con **Aderente** le colonne seguono il profilo dello sbalzo. Anche in questo caso le linee rade della base e dell'interfaccia seguono una griglia centrata sul modello. I collegamenti costeggiano i contorni e i fori. Per vederli sulla mensola, cambia l'angolo dell'esempio da 55° a 72° e confronta il terzo e l'ottavo strato. Sul piatto, `raft_first_layer_expansion` allarga la base lasciando invariata la zona di contatto.

Per verificare le pareti multiple, usa `shelf.stl` con due pareti ed esclusione dei ponti. All'ottavo strato i lati lunghi dell'interfaccia hanno una sola passata centrale. Su `cantilever.stl` con quattro pareti, osserva al terzo strato il raccordo obliquo che termina poco prima della linea orizzontale. Su `cantilever-30.stl` con tre pareti e `support_angle=90`, una linea di supporto prosegue fino al vertice superiore dello sbalzo. La [verifica](docs/verification.md#ponti-e-zone-di-contatto) confronta anche gli angoli 0° e 45° e descrive gli scarti ancora presenti con una sola parete.

```sh
target/release/examples/inspect fixtures/shelf.stl --profile examples/supports.json --bridge-no-support 1 --wall-loops 2 > shelf-pair.simulation.gcode
target/release/examples/inspect fixtures/cantilever.stl --profile examples/supports.json --bridge-no-support 1 --wall-loops 4 > cantilever-four.simulation.gcode
target/release/examples/inspect fixtures/cantilever.stl --profile examples/bridge_supports.json > cantilever.simulation.gcode
target/release/examples/inspect fixtures/window.stl --profile examples/supports.json > window.simulation.gcode
target/release/examples/inspect fixtures/arch-0.stl --enable-support 1 --support-style grid --support-line-width 0.5 > grid.simulation.gcode
target/release/examples/inspect fixtures/shelf.stl --enable-support 1 --support-style grid --support-interface-pattern grid > crossed.simulation.gcode
target/release/examples/inspect fixtures/shelf.stl --profile examples/supports.json --make-overhang-printable 1 --make-overhang-printable-angle 55 > shelf.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `enable_support`, `support_type`, `support_style` | Disattivati di default. Tipo `normal(auto)` o `normal(manual)`, stile `default` o `grid` per la griglia, `snug` per seguire lo sbalzo |
| `support_threshold_angle`, `support_threshold_overlap`, `enforce_support_layers` | Soglia rispetto all'orizzontale. A 0° conta la sovrapposizione in mm o % della larghezza esterna. È possibile forzare i primi strati |
| `support_on_build_plate_only`, `bridge_no_support`, `support_remove_small_overhang` | Limita l'origine al piatto, esclude il riempimento dei ponti e le pareti ancorate a entrambe le estremità o filtra le aree piccole |
| `support_expansion`, `support_object_xy_distance`, `support_object_first_layer_gap` | Espansione orizzontale per i supporti normali e distanze dal modello in mm per tutti gli stili, con distanza separata sul piatto |
| `support_top_z_distance`, `support_bottom_z_distance` | Distanze verticali in mm. Si lasciano liberi strati interi fino a raggiungere almeno la distanza richiesta |
| `support_interface_top_layers`, `support_interface_bottom_layers` | Numero di strati per lato da 0 a 100. −1 in basso riprende il valore superiore |
| `support_base_pattern`, `support_base_pattern_spacing`, `support_angle` | `default`, `rectilinear`, `rectilinear-grid`, `honeycomb`, `lightning`, `hollow` (anche `none` nei vecchi profili). Spazio libero fra cordoni in mm e angolo in gradi |
| `support_interface_pattern`, `support_interface_spacing`, `support_bottom_interface_spacing` | `auto`, `rectilinear`, `rectilinear_interlaced`, `concentric`, `spiralinset`, `grid`. Spazi indipendenti sopra e sotto |
| `support_line_width`, `support_speed`, `support_interface_speed` | Larghezza in mm o % dell'ugello e velocità in mm/s. Sul piatto prevalgono le impostazioni del primo strato |
| `support_flow_ratio`, `support_interface_flow_ratio` | Moltiplicatori separati, attivi con `set_other_flow_ratios` |
| `raft_first_layer_density`, `raft_first_layer_expansion` | Densità ed espansione del primo strato dei supporti o della base del raft |

## Raft

Apri **Supporti → Raft** e scegli il numero di strati. Il raft funziona anche con i supporti automatici disattivati. Con [raft.json](examples/raft.json), un ugello da 0,4 mm e strati da 0,2 mm, la base arriva a Z 0,2 mm. Seguono due interfacce a 0,5 e 0,8 mm. Dopo 0,1 mm di distacco, il primo strato del modello termina a Z 1,1 mm.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/raft.json > raft.simulation.gcode
target/release/examples/inspect fixtures/arch-0.stl --profile examples/raft.json --enable-support 1 --support-style snug --independent-support-layer-height 0 > arch-raft.simulation.gcode
```

| Chiavi | Effetto |
|---|---|
| `raft_layers` | 0 disattiva il raft. Con 1 si stampa solo il contatto. Fino a 100 strati, la metà arrotondata per eccesso forma le interfacce |
| `raft_expansion` | Espansione orizzontale in mm prima dell'eventuale adattamento alla griglia dei supporti |
| `raft_contact_distance` | Distanza in mm fra raft e modello. Con `support_top_z_distance=0` il contatto è diretto |
| `independent_support_layer_height` | Per il raft, 1 conserva la distanza esatta e 0 la arrotonda a un multiplo dell'altezza di strato. Le colonne sopra il raft seguono ancora le quote del modello |
| `raft_first_layer_density`, `raft_first_layer_expansion` | Densità della base e allargamento del piede in mm. Le interfacce usano `support_interface_spacing` e la stiratura opzionale |

Il raft viene ritagliato sul piatto. Controlla l'anteprima vicino ai bordi e nelle zone attraversate da colonne. L'altezza disponibile e il limite di strati comprendono il raft e gli eventuali strati di soli supporti.

## Supporti ad albero

In **Supporti** attiva **Genera supporti** e scegli **Ad albero**. Il profilo [trees.json](examples/trees.json) genera supporti organici. Su `tall-arch.stl` confronta il piede sul piatto, la sezione dei rami a mezza altezza e le tre interfacce sotto il ponte. La luce misura 12 mm. Con `--max-bridge-length 15` non viene sostenuta.

Apri [hybrid.json](examples/hybrid.json) con `tall-arch.stl` o `tall-ledge.stl` per confrontare le pareti dei rami in stile ibrido. La [prova di velocità](docs/verification.md#prestazioni-dei-rami-cavi) separa il tempo per preparare i percorsi dal tempo dell’intera esportazione e verifica il G-code con uno e quattro thread.

Per confrontare il piede di un albero snello con i rami che lo alimentano, apri `tall-ledge.stl` con [trees.json](examples/trees.json) e seleziona lo stile snello. In anteprima confronta gli strati 1, 40 e 79. Il contatto segue lo sbalzo, mentre i rami convergono verso il piatto. Gli stili robusto e ibrido tengono conto del raggio dei rami vicino ai pilastri. La convergenza si interrompe a 5 mm dal piatto e il raccordo fra i tratti può proseguire sotto quella quota. Su `tall-ledge.stl` prova lo stile ibrido a 30° e osserva lo strato 15. [I risultati sulle mensole e sugli archi](docs/verification.md#distanza-fra-rami-e-pilastri) mostrano l’effetto della distanza XY. [Il confronto con OrcaSlicer](docs/verification.md#convergenza-dei-rami) misura gli ingombri e il filamento per strato.

Per misurare i tempi dei supporti usa `python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --csv tempi.csv` dopo la compilazione degli esempi in release e la generazione delle geometrie di prova. Il [confronto dei tempi](docs/verification.md#tempi-dei-supporti-ad-albero) comprende l’arco alto e la parete inclinata, con gli stili organico e snello.

Su `arch-0.stl` con una parete e [trees.json](examples/trees.json), prova tre limiti di lunghezza del ponte. Con 12,01 mm il programma sostiene sia le pareti sia il riempimento. A 12,41 mm rimangono i supporti sotto il riempimento. A 13,6 mm anche il riempimento, compresi gli ancoraggi, rientra nel limite e spariscono gli alberi. Con due pareti servono ancoraggi più lunghi.

Su `long-ledge.stl` con [critical_trees.json](examples/critical_trees.json) osserva lo strato 9. Con una parete i rami organici arrivano fino ai tre bordi liberi. Con due pareti c'è spazio per un'interfaccia. I [risultati per lunghezza del ponte](docs/verification.md#lunghezza-massima-del-ponte) includono anche le differenze sugli archi ruotati.

Con **Solo zone critiche** il programma cerca gli angoli a sbalzo lontani dagli appoggi e le punte sottili o sospese. L'opzione vale per tutti e quattro gli stili ad albero. Con [critical_trees.json](examples/critical_trees.json) confronta `arch-0`, sostenuto alle due estremità, con `cantilever`, sostenuto da un lato solo. Il primo resta senza rami. Il secondo mantiene gli appoggi sotto l'estremità libera.

Per vedere la giunzione di un ramo cavo usa [branches.json](examples/branches.json) su `floating-tip.stl`. Allo strato 9 la prima parete parte dall’interno con un ancoraggio di circa 2,14 mm. La seconda lascia circa 0,054 mm tra inizio e fine. Prova `--tree-support-wall-count 1` per vedere una sola parete con ancoraggio oppure `0` per la scelta automatica. Il [confronto dei rami](docs/verification.md#pareti-dei-rami-cavi) distingue le giunzioni dal consumo di filamento.

Con [critical_trees.json](examples/critical_trees.json) apri `floating-tip.stl` e osserva lo strato 9. L'organico allarga il contatto di 0,2 mm e crea un'interfaccia. Negli stili snello, robusto e ibrido i rami arrivano direttamente sotto gli angoli dell'isola. Se disattivi **Solo zone critiche**, l'isola rientra tra gli sbalzi ordinari e torna l'interfaccia anche per questi tre stili. I [risultati della prova](docs/verification.md#solo-zone-critiche) riportano il consumo di filamento distinto per ruolo. A distanza superiore zero l'opzione mantiene le impostazioni del ponte per i tratti sospesi.

```sh
target/release/examples/inspect fixtures/tall-arch.stl --profile examples/trees.json > organic.simulation.gcode
target/release/examples/inspect fixtures/arch-0.stl --profile examples/trees.json --wall-loops 1 --max-bridge-length 12.41 > partial.simulation.gcode
target/release/examples/inspect fixtures/long-ledge.stl --profile examples/critical_trees.json --wall-loops 2 > ledge.simulation.gcode
target/release/examples/inspect fixtures/tall-arch.stl --profile examples/trees.json --support-style tree_slim > slim.simulation.gcode
target/release/examples/inspect fixtures/cantilever.stl --profile examples/critical_trees.json > critical.simulation.gcode
target/release/examples/inspect fixtures/floating-tip.stl --profile examples/critical_trees.json --support-style tree_slim > tip.simulation.gcode
target/release/examples/inspect fixtures/floating-tip.stl --profile examples/branches.json > branches.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `support_type`, `support_style` | `tree(auto)` o `tree(manual)` con `default` o `organic` per l'organico, `tree_slim` per lo snello, `tree_strong` per il robusto e `tree_hybrid` per l'ibrido |
| `support_critical_regions_only` | Disattivato di default. Con 1 limita gli alberi automatici alle zone critiche. Non modifica i supporti normali |
| `max_bridge_length` | Per gli alberi, limita separatamente la lunghezza delle pareti ancorate e le due dimensioni del riempimento del ponte, in mm. Zero disattiva il filtro. `bridge_no_support` riguarda i supporti normali |
| `tree_support_branch_angle`, `tree_support_branch_distance`, `tree_support_branch_diameter` | Inclinazione massima rispetto alla verticale, distanza fra punti e diametro dei rami per snello, robusto e ibrido |
| `tree_support_branch_angle_organic`, `tree_support_angle_slow` | Inclinazioni massima e preferita dei rami organici. Le fusioni e l'aggiramento del modello possono usare l'inclinazione massima |
| `tree_support_branch_diameter_organic`, `tree_support_tip_diameter` | Diametro del ramo e della punta organica in mm. Il diametro della punta è limitato a quello del ramo |
| `tree_support_branch_distance_organic`, `tree_support_top_rate` | Passo minimo fra punte organiche e densità di campionamento sotto le interfacce |
| `tree_support_branch_diameter_angle` | Angolo di crescita verso il basso da 0° a 15° |
| `tree_support_wall_count`, `tree_support_with_infill` | 0 sceglie in base alla sezione, 1 o 2 impongono il numero di pareti dove c'è spazio. Il comando storico di riempimento interno agisce solo sul motivo predefinito. Sui rami organici con motivo esplicito riempito viene generata una parete |
| `tree_support_auto_brim`, `tree_support_brim_width` | Bordo automatico o larghezza esplicita in mm per snello, robusto e ibrido. L'organico usa `raft_first_layer_expansion` sul piatto |

I supporti ad albero seguono le quote del modello. Verifica le zone di contatto, soprattutto nelle aperture e sulle mensole. [I confronti](docs/verification.md) mostrano gli scarti rispetto a OrcaSlicer.

## Finitura dei supporti

In **Supporti** apri **Stiratura dei supporti**. Il profilo [support_ironing.json](examples/support_ironing.json) genera tre strati pieni di interfaccia sotto il ponte di `arch-0`. La stiratura passa solo sul nono strato, subito prima dello spazio libero. La velocità è condivisa con la stiratura del modello. Il passo e il flusso si regolano separatamente.

```sh
target/release/examples/inspect fixtures/arch-0.stl --profile examples/support_ironing.json > contact.simulation.gcode
target/release/examples/inspect fixtures/arch-0.stl --profile examples/support_ironing.json --support-ironing-pattern concentric --support-ironing-flow 20% > rings.simulation.gcode
```

| Chiavi | Effetto |
|---|---|
| `support_ironing`, `support_ironing_pattern` | Riempie le interfacce superiori e stira il contatto esposto con linee `rectilinear` o anelli `concentric`. Richiede almeno uno strato superiore |
| `support_ironing_flow`, `support_ironing_spacing` | Flusso positivo fino al 100% dello spessore di strato e passo tra 0,05 e 1 mm. Con un passo inferiore si usa 0,05 mm |
| `support_interface_loop_pattern` | Aggiunge un anello dentellato sul contatto superiore dei supporti normali |
| `small_support_perimeter_threshold`, `small_support_perimeter_speed` | Raggio limite in mm e velocità in mm/s o in percentuale della velocità di struttura o interfaccia. Il raggio zero disattiva la regola e la velocità zero dimezza quella abituale |

La simulazione contrassegna entrambi i tipi di stiratura con `;TYPE:Ironing`. Il commento `;SUPPORT_IRONING` distingue le passate sui supporti. Nell'anteprima hanno un colore dedicato.

## Vaso a spirale

Attiva **Vaso a spirale** per ottenere una parete che sale senza interruzioni dopo la base. Il motore usa una sola parete, senza riempimento sparso o guscio superiore. Disattivando la modalità ritrovi le impostazioni precedenti. Per provare il [profilo di esempio](examples/vase.json) dopo la generazione dei modelli di prova e la compilazione degli esempi esegui

```sh
target/release/examples/inspect fixtures/slope.stl --profile examples/vase.json > vase.simulation.gcode
```

| Opzione | Effetto |
|---|---|
| `spiral_mode` | Attiva il vaso. Il numero di strati e lo spessore del fondo, lo skirt e il brim possono ritardare la salita |
| `spiral_mode_smooth` | Interpola le posizioni XY tra due giri successivi |
| `spiral_mode_max_xy_smoothing` | Distanza massima di interpolazione in mm (0–10) o in percentuale del diametro dell’ugello (0–1000%, predefinito 200%) |
| `spiral_starting_flow_ratio` | Frazione iniziale del flusso sul primo giro in salita, da 0 a 1 |
| `spiral_finishing_flow_ratio` | Frazione finale del flusso sul giro piano di chiusura, da 0 a 1 |

Con estrusione relativa il profilo di esempio parte dal 20%, arriva al 100% e chiude al 30%. Se c’è un solo giro in salita, manca il giro di chiusura. Con estrusione assoluta il flusso rimane nominale e il percorso termina in salita. L’anteprima distingue il fondo, i giri in salita e il bordo piano. La chiusura mantiene la quota finale. Il conteggio `total_layer_count` e le macro di cambio strato la considerano parte dell’ultimo strato.

Usa un modello con un solo contorno esterno per sezione. Sopra la base il motore conserva solo il contorno più grande, scartando fori e altre isole. Disattiva supporti, strati di supporto forzati e raft. Il file esportato è destinato alla sola simulazione.

## Posizione delle giunzioni

Carica [seams.json](examples/seams.json) con `cove.stl` e attiva **Giunzioni** nell’anteprima. La parete a L nasconde un angolo del pilastro. Passa a `low-cove.stl` per abbassare la parete da 9 a 1,2 mm. Con **Allineata sul retro** la giunzione del pilastro passa così dall’angolo riparato al retro. Su `fluted.stl` puoi seguire l’inizio della parete lungo i 40 strati della colonna.

| Posizione | Scelta del punto iniziale |
|---|---|
| Allineata | Privilegia gli angoli rientranti e le zone nascoste dal modello. Collega i punti compatibili fra strati e segue le curve |
| Allineata sul retro | Aggiunge una preferenza per le superfici rivolte verso Y positivo |
| Posteriore | Parte dalla Y massima e allinea le giunzioni vicine |
| Più vicina | Tiene conto anche della distanza dalla posizione corrente dell’ugello |
| Casuale | Sceglie un vertice con un seme ripetibile per strato |

Sulle pareti curve con almeno sei strati collegati, la simulazione adatta una curva cubica pesata e riporta ogni inizio sulla parete. Gli spigoli con svolta di almeno 55° restano fissi. Per confrontare **Più vicina** con la CLI di OrcaSlicer usa `fluted-centered.stl` con spostamento XY nullo. La posizione iniziale del modello sul piatto influisce sulla distanza dall’ugello. Per ripetere il confronto sulle otto geometrie con la stessa posizione in entrambi i programmi, passa `--centered` a [seam_benchmark.py](scripts/seam_benchmark.py). La [prova Classic](scripts/classic_seam_benchmark.py) varia separatamente rotazione, raggio, numero di facce e torsione della colonna. Vedi [misure e limiti](docs/verification.md#visibilità-e-allineamento-delle-giunzioni).

Per provare una sezione che cambia con la quota usa `fixtures/arch-0.stl` e [seams.json](examples/seams.json). I due pilastri terminano a Z = 2 mm. Al passaggio dallo strato 10 all’11, le due giunzioni interne all’apertura lasciano posto a una sola giunzione sul contorno del tetto. La [prova degli archi e delle cornici](docs/verification.md#giunzioni-attorno-alle-aperture) confronta anche l’ordine di stampa.

Nelle [cornici sottili](docs/verification.md#visibilità-delle-cuciture-sulle-cornici-sottili) la scelta della cucitura richiede di valutare anche il lato interno del foro. RustSlicer scarta i campioni troppo lontani dalle posizioni candidate e riconosce le direzioni libere attraverso un foro rettangolare passante. Le prove confrontano separatamente l’inizio della parete esterna e quello della parete attorno al foro. Se Arachne genera insieme i due contorni, la [cucitura allineata sul foro](docs/verification.md#partenza-della-cucitura-allineata-sul-foro) segue l’ordine dei vertici del generatore in caso di parità. Questo può aumentare la distanza percorsa senza estrusione.

Per misurare il tempo di preparazione con la mesh già caricata, usa `target/release/examples/bench fixtures/arch-0.stl seams 16`. Per un profilo personalizzato usa `target/release/examples/bench fixtures/arch-30.stl profile 6 examples/bridges.json`. La [serie sui ponti](docs/verification.md#visibilità-sui-ponti-e-nelle-cavità) riutilizza le 56 configurazioni del confronto con OrcaSlicer. La [prova di visibilità](docs/verification.md#prestazioni-della-visibilità-delle-giunzioni) confronta dieci modelli, il picco di memoria e il G-code prodotto con uno e quattro thread.

Per misurare la sola [generazione del G-code in memoria](docs/verification.md#tempo-di-esportazione-del-g-code) usa `target/release/examples/bench fixtures/cylinder.stl export 15 examples/arcs.json`. Il programma prepara una volta il lavoro e riporta il tempo medio delle 15 esportazioni in microsecondi. La misura esclude il caricamento del modello e la scrittura su disco.

Con **Sfalsa le giunzioni interne** il punto di partenza avanza lungo il perimetro di almeno una larghezza del cordone. Con tre pareti sul cubo si possono osservare i due inizi interni lungo i lati, anche quando il segmento originale era molto lungo. Il profilo di prova azzera lo spazio di chiusura e disattiva il rilevamento delle pareti a sbalzo per isolare la misura.

```sh
target/release/examples/inspect fixtures/cove.stl --profile examples/seams.json --seam-position aligned_back > cove.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json --wall-loops 3 --staggered-inner-seams 1 > stagger.simulation.gcode
```

### Giunzione precisa

Per scegliere un punto anche a metà di un lato, apri **Giunzione precisa** sotto le rotazioni del modello. Premi **Aggiungi volume**, regola i limiti minimi e massimi nelle coordinate originali del modello e scegli **Applica e mostra sul modello**. Controlla il riquadro dorato numerato. Dopo lo slicing attiva **Giunzioni** per verificare i punti di partenza. I volumi seguono il pezzo durante rotazioni, spostamenti e compensazione del ritiro. Per conservarli insieme al modello premi **Salva nuovo 3MF**. Il profilo JSON contiene solo le impostazioni del processo.

Il riquadro deve coprire un tratto della linea centrale della parete esterna o di un foro. **Centro** sceglie la metà della lunghezza coperta, anche se il tratto attraversa uno spigolo. **Sinistra** sceglie l’inizio e **Destra** la fine percorrendo il perimetro in senso antiorario, indipendentemente dal verso di stampa. Se ci sono più tratti disgiunti prevale il più lungo. Fra i tre tipi di punto preciso vale il primo volume applicabile. Usa **Sposta su** per cambiare la precedenza e applica di nuovo.

Sul cubo da 8 mm il primo comando posiziona la giunzione sul lato posteriore a X = 13,5 mm. Il secondo sceglie X = 15 mm nella metà inferiore e X = 12 mm nella metà superiore.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-center=12,17,0,15,19,2 > precise.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-left=12,17,0,15,19,1 --seam-right=12,17,1,15,19,2 > split.simulation.gcode
```

Dove nessun riquadro è applicabile resta attiva la scelta automatica. Un volume che impone un punto preciso viene saltato se racchiude l’intero anello. A fine calcolo viene indicato il numero di volumi rimasti inutilizzati. Sono esclusi i percorsi aperti, gli interstizi e il vaso a spirale. Resta da implementare l’importazione di modificatori arbitrari da 3MF.

### Zone di preferenza

Per lasciare al motore la scelta del punto all’interno di una zona, in **Giunzione precisa** scegli uno dei tre tipi seguenti. Il colore del volume nella vista del modello corrisponde a quello del titolo nel pannello.

| Tipo | Colore | Effetto |
|---|---|---|
| Preferisci | Verde | Sceglie fra i punti della zona. Le modalità allineate cercano il centro o uno spigolo del tratto con più candidati |
| Evita | Rosso | Esclude la zona se esiste un’alternativa. Se tutto il perimetro è bloccato l’app avvisa e ripristina la scelta automatica |
| Neutra | Azzurro | Annulla le preferenze dei volumi successivi sulla porzione coperta. Permette di riaprire un tratto di parete bloccato |

Un punto preciso dorato ha sempre precedenza su queste zone. Fra zone sovrapposte prevale la prima in elenco. L’ordine conta solo nella parte in comune. Il resto di ogni zona mantiene il proprio effetto. La modalità **Casuale** distribuisce le partenze lungo i tratti consentiti con un seme ripetibile.

Il primo esempio invita la giunzione sul lato posteriore del cubo. Il secondo esclude l’intero contorno tranne una finestra di 3 mm. In questo caso il volume neutro va indicato prima del blocco.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-enforced=12,17,0,15,19,2 > preferred.simulation.gcode
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-neutral=12,17,0,15,19,2 --seam-blocked=9,9,0,19,19,2 \
  --seam-position=random > window.simulation.gcode
```

Per confrontare i risultati con OrcaSlicer vedi la [verifica delle zone](docs/verification.md#zone-di-preferenza-della-giunzione).

### Dipingere le giunzioni

In **Prepara** apri il modello e scegli **Dipingi il modello** → **Giunzioni**. Ruota la vista per mostrare il lato interessato. **Vista** e **Altezza** cambiano solo la telecamera. Con **Faccia intera** il triangolo sotto il cursore diventa giallo. Con **Cerchio** regola il **Raggio** da 0,1 a 20 mm. Un clic disegna un disco, un trascinamento traccia una fascia continua. Il pennello suddivide solo la pittura e può attraversare i bordi fra triangoli visibili. Con **Forza** scegli in verde le zone preferite, con **Blocca** escludi in rosso quelle indesiderate. **Gomma** e tasto destro cancellano il colore. **Annulla** recupera fino a 16 modifiche, incluso **Cancella tutto**.

Le modifiche si applicano subito. Scegli **Fine** per tornare alla vista del piatto e **Affetta modello** per controllare i punti di giunzione. L’ordine di precedenza è punto preciso, zona di preferenza, pittura, scelta automatica. Se l’intero perimetro è bloccato si torna alla scelta automatica con un avviso.

Per conservare la pittura prima di cambiare modello o chiudere l’app, indica il percorso e scegli **Salva nuovo JSON**. Il file deve avere un nome libero. **Apri pittura** sostituisce le etichette sullo stesso modello, anche dopo averlo ruotato nell’app. Il file conserva i colori delle facce nell’ordine della mesh e una firma delle coordinate che impedisce di caricarli per errore su una mesh diversa. Il file originale resta invariato. I riquadri e il profilo di stampa si impostano separatamente.

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-paint examples/paint.json > painted.simulation.gcode
```

L’esempio forza il lato anteriore ed esclude quello posteriore. La pittura agisce sulle pareti chiuse. Il secondo esempio traccia una diagonale di raggio 0,5 mm sullo stesso cubo. Puoi usare anche il [file già pronto](examples/paint_curve.json).

```sh
cargo build --locked --release --examples
target/release/examples/paint fixtures/cube.stl --plane=xz \
  --enforce=13,0,15,2,0.5,1,2 > diagonal.json
target/release/examples/inspect fixtures/cube.stl --profile examples/seams.json \
  --seam-paint diagonal.json > diagonal.simulation.gcode
```

Per ogni tratto indica le due coordinate del punto iniziale e quelle del punto finale, il raggio in mm e uno o più numeri di faccia dello STL a partire da 1. Per un disco ripeti il punto iniziale. La CLI opera sulle facce indicate, anche se nascoste. Le coordinate si riferiscono allo STL originale. I piani disponibili sono `xz` (predefinito), `xy` e `yz`. Per modificare un file usa `--seam-paint=diagonal.json` prima dei nuovi tratti. Le opzioni `--enforce`, `--block` e `--erase` si applicano in ordine. Scrivi il risultato in un file diverso per conservare l’originale.

Su una cornice puoi dipingere un lato del foro lasciando automatica la giunzione esterna. Il [confronto sulle cornici ruotate](docs/verification.md#giunzioni-sulle-cornici-ruotate) misura separatamente le due posizioni con Classic e Arachne. Su una cornice uniforme a parete singola Arachne tiene conto dell’angolo di transizione nel raccordo del foro. In modalità allineata, a parità di costo sul foro raccordato il motore privilegia lo spigolo che rimane nascosto su più strati. La [prova di stabilità](docs/verification.md#stabilità-delle-giunzioni-allineate) misura le variazioni di posizione dopo piccolissime rotazioni del modello. Il [confronto dei vertici con OrcaSlicer](docs/verification.md#raccordi-e-visibilità-dei-fori) mostra anche i casi in cui i due programmi scelgono giunzioni diverse sullo stesso percorso.

Il [confronto dei pennelli](docs/verification.md#pennello-circolare-e-triangoli-suddivisi) usa progetti 3MF per OrcaSlicer e gli stessi triangoli in formato STL con JSON per Rust.

## Giunzione a sciarpa

Puoi impostare la sciarpa anche [per volume o intervallo di altezza](#giunzioni-a-sciarpa-locali). La stampa a nastro e il vaso a spirale escludono la rampa.

In **Giunzione a sciarpa** scegli solo i contorni oppure contorni e fori. Dal secondo strato la prima passata sale lungo il percorso e la seconda completa il cordone alla quota finale. **Giunzioni** mostra in giallo gli inizi a sciarpa e in bianco le giunzioni normali. L'anteprima resta in pianta. Per una prova da terminale usa [examples/scarf.json](examples/scarf.json).

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/scarf.json > scarf.simulation.gcode
```

| Chiavi del profilo | Effetto |
|---|---|
| `seam_slope_type`, `seam_slope_inner_walls` | `none`, `external` o `all` e abilitazione separata delle pareti interne |
| `seam_slope_conditional`, `scarf_angle_threshold`, `scarf_overhang_threshold` | Controllo degli angoli e stima dello sbalzo sulla giunzione. Le soglie iniziali sono 155° e 40% della larghezza |
| `seam_slope_min_length`, `seam_slope_steps`, `seam_slope_entire_loop` | Lunghezza della rampa in mm, passi minimi e opzione per coprire tutto l'anello |
| `seam_slope_start_height` | Altezza iniziale in mm o % dello spessore corrente |
| `scarf_joint_speed`, `scarf_joint_flow_ratio` | Limite in mm/s o % della velocità della parete e moltiplicatore del flusso |
| `small_perimeter_threshold`, `small_perimeter_speed` | Raggio equivalente in mm e velocità in mm/s o % di quella esterna. Sui piccoli anelli la velocità specifica ha precedenza sul limite della sciarpa |

## Profili JSON

Apri **Profilo JSON…** e carica [examples/walls.json](examples/walls.json). Filtra le chiavi, modifica il valore JSON e premi **Aggiorna bozza**, poi **Applica bozza alla simulazione**. **Salva copia** salva la bozza in un file nuovo. Le chiavi grigie vengono conservate senza effetto sui percorsi. La CLI segnala le chiavi inattive del profilo su stderr e rifiuta opzioni esplicite sconosciute. Le opzioni esplicite prevalgono sul file. Usa ad esempio `--wall-generator=classic` per sostituire `wall_generator`.

Il simulatore usa un estrusore alla volta. Puoi caricare un profilo piatto oppure combinare preset da file locali. Al cambio strato sostituisce [alcune variabili](#carico-del-piatto-e-cambio-strato) nei comandi di simulazione. Non esegue macro generiche. Vedi [copertura e limiti](docs/parity.md) e [confronti con OrcaSlicer 2.5.4](docs/verification.md).

### Un filamento su una macchina con più estrusori

Apri [individual.json](examples/planning/individual.json) e usa **Estrusore e teste parallele → Estrusore per il filamento 1**. Il secondo ugello ha diametro 0,6 mm e offset 2, −3 mm. Il primo ha diametro 0,4 mm e offset nullo. La scelta resta modificabile perché la bozza conserva entrambe le configurazioni. Nella libreria puoi scegliere l’estrusore prima di cercare un processo o un filamento compatibile.

```sh
cargo build --locked --release --examples
for id in 1 2
do
  target/release/examples/inspect fixtures/cube.stl --profile examples/planning/individual.json \
    --filament-map "$id" > "ugello-$id.simulation.gcode"
done
tr -d '\n' < examples/planning/individual.json | target/release/examples/preset_check
```

Per le macchine con 2–10 estrusori indica un solo numero in `filament_map`, contando da 1. Usa `Manual` anche in OrcaSlicer per mantenere la stessa assegnazione. Con la mappa esplicita e senza modalità, RustSlicer usa `Manual` per questa simulazione. La ricerca tramite `preset_check --suggest` accetta la stessa mappa insieme ai nomi dei preset.

Il campo `tool.id` del controllo indica la scelta. `physical`, `printer_row` e `process_row` partono da 0. Nell’esempio il secondo estrusore corrisponde alla porta fisica 0 e alla prima riga del processo. La simulazione non cambia utensile durante la stampa. La modalità IMEX usa la propria testa primaria. Controlla gli avvisi di compatibilità prima di interpretare i [risultati](docs/verification.md#scelta-di-un-estrusore).

### Nomi, durata e pause

Carica [examples/export.json](examples/export.json), affetta il cubo e premi **Usa nome del profilo**. Il nome suggerito sostituisce solo l'ultimo componente della destinazione. Controlla il percorso e usa **Salva G-code** per creare una nuova simulazione. Da terminale puoi scegliere una cartella esistente con `--simulation-dir`. Senza questa opzione il G-code resta su stdout.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
mkdir simulazioni
target/release/examples/inspect fixtures/cube.stl --profile examples/export.json --simulation-dir simulazioni
```

- `filename_format` accetta campi come `{input_filename_base}`, `{filament_type[initial_tool]}`, `{filament_name}`, `{plate_number}`, `{layer_height}`, `{print_time}`, `{total_weight}`, `{total_cost}` e `{timestamp}`. La CLI rifiuta i percorsi, le estensioni incompatibili con il formato scelto e i nomi già presenti. Un segnaposto non disponibile impedisce la scelta automatica del nome. Si può comunque esportare con nome manuale.
- `time_cost` è il costo orario della macchina, aggiunto al costo del filamento. La stima misura i movimenti simulati e le attese esplicite supportate. Esclude riscaldamento, attese manuali e tempi di esecuzione dei dispositivi. Per i limiti minimi `machine_min_extruding_rate` e `machine_min_travel_rate` si usa il primo valore in mm/s. RepRapFirmware ignora entrambi.
- `disable_m73` a `false` inserisce percentuale e minuti residui prima della numerazione. Se la chiave manca restano solo gli eventuali messaggi del profilo. La stima è disponibile con `time_cost`, `filename_format` o avanzamento attivo.
- Per una pausa allo strato 3 imposta `machine_pause_gcode` a `"M25"` e `pause_layers` a `[3]`. Per messaggi separati usa `template_custom_gcode` e `custom_gcode_layers`. Le due liste sono estensioni locali con numerazione da 1 e massimo 512 strati distinti ciascuna. La CLI accetta anche `--pause-layers 2,6`. Senza lista non viene inserito alcun evento. Uno script non supportato resta inattivo e blocca un evento che lo richieda.
- `enable_power_loss_recovery` accetta `printer_configuration`, `enable` e `disable`. L'esportatore simula M413 per Marlin 2 e M1003 per i modelli Bambu Lab. Per questi ultimi `scan_first_layer` aggiunge la sequenza di scansione prima del secondo strato. Nessun comando viene inviato alla stampante.

Vedi [risultati e limiti del confronto](docs/verification.md#esportazione-e-durata).

### Miniature e simulazione in 3MF

Carica [examples/previews.json](examples/previews.json), applica il profilo e premi **Disponi con margine**. Dopo il taglio usa **Usa nome del profilo** e **Salva .gcode.3mf**. Da terminale esegui

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
mkdir -p simulazioni
target/release/examples/inspect fixtures/bracket.stl --profile examples/previews.json --arrange 1 --simulation-dir simulazioni
```

Il file `simulazioni/bracket.simulation.gcode.3mf` contiene una mesh orientata, una miniatura PNG da 300 × 300, il G-code di simulazione e un riepilogo del piatto. Per conservare posa, colori e giunzioni modificabili usa il salvataggio separato del modello. Senza `--simulation-dir`, la CLI continua a scrivere testo G-code su stdout anche se il profilo seleziona il pacchetto. **Il risultato è destinato alla sola simulazione.**

- `best_object_pos` accetta due frazioni fra 0 e 1, per esempio `"0.25,0.75"`. L’origine si trova in basso a sinistra. **Centra sul piatto** e le posizioni esplicite restano indipendenti dalla preferenza.
- `thumbnails` accetta un elenco JSON o una stringa come `"48x48/PNG, 300x200/JPG, 96x96/QOI"`. Sono disponibili anche `BTT_TFT` e `COLPIC`. Ogni lato deve misurare da 1 a 999 pixel. Il limite complessivo è di 16 immagini e quattro milioni di pixel. Il lato maggiore in ColPic si riduce a 512 pixel se necessario.
- `thumbnails_format` sceglie il formato delle dimensioni prive di suffisso, con PNG come predefinito. Una lista vuota o assente disattiva le immagini incorporate nel testo. Il pacchetto 3MF mantiene la propria icona.
- `use_3mf` attiva l’estensione `.gcode.3mf` e il salvataggio del pacchetto. La destinazione deve essere nuova. Per i risultati del confronto con OrcaSlicer vedi [miniature e disposizione](docs/verification.md#miniature-e-disposizione).

### Libreria di preset locali

Apri **Profilo JSON…** e inserisci il percorso di [examples/presets.json](examples/presets.json). Apri **Libreria di preset locali**, scegli **Aggiungi alla libreria**, poi seleziona **Workshop 0.4**. Lascia processo e filamento su **Predefinito**. Premi **Sostituisci la bozza con i preset scelti**. A questo punto puoi modificare i valori, salvare una copia del profilo combinato o applicarlo alla simulazione.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
target/release/examples/inspect fixtures/cube.stl --preset-library examples/presets.json --printer-model Workshop --printer-variant 0.4 > workshop.simulation.gcode
echo '{"printer_settings_id":"Workshop 0.4"}' | target/release/examples/preset_check examples/presets.json
```

La macchina sceglie il processo Quality e il filamento Blue. Il filamento eredita il tipo PETG e l’identificativo F200 dalla base. Il colore iniziale è `#287FC6`. La macchina usa un ugello High Flow e il piatto Textured PEI a 80 °C sul primo strato e 75 °C sui successivi. Per cambiare i valori predefiniti puoi specificare `--print-settings-id`, `--filament-settings-id` o `--curr-bed-type`. Se due macchine corrispondono allo stesso modello e variante, usa `--printer-settings-id` con il nome esatto.

Ogni file della libreria contiene un documento OrcaSlicer con `type` e `name`, oppure un array di documenti. Ripeti `--preset-library` per aggiungere file singoli, incluse le basi necessarie. Il risolutore cerca solo fra i nomi caricati, nell’ambito di `machine`, `process` o `filament`. Rifiuta duplicati nella stessa categoria, riferimenti espliciti mancanti e cicli. La libreria rimane in memoria per la sessione. In CLI `--profile` indica le modifiche locali al risultato e i parametri espliciti hanno l’ultima parola.

Se il progetto non specifica il processo e quello predefinito manca o esclude la stampante dalla propria lista, la libreria cerca in ordine alfabetico il primo processo visibile che dichiari la compatibilità con la stampante e superi i controlli senza avvisi. Se anche il materiale predefinito è incompatibile, la libreria può abbinare una variante con lo stesso identificativo e tipo. Controlla i nomi scelti nell’avviso prima di usare la simulazione. Per selezionare un processo preciso usa `--print-settings-id`. I [formati storici supportati](docs/verification.md#formati-e-preferenze-dei-preset) si applicano ai documenti della libreria.

Se scegli solo la stampante e il processo predefinito manca o la esclude, la libreria esaurisce prima le varianti con lo stesso ID. Quando il filamento predefinito esclude la stampante può passare a un ID diverso. Richiede stesso produttore, tipo e genitore, una lista esplicita di stampanti compatibili e una sola alternativa con il punteggio migliore. L’avviso indica i due ID. Verifica temperatura e portata del materiale proposto. Per imporre un materiale usa `--filament-settings-id`.

#### Correggere conflitti nella bozza FFF

Nel pannello dei profili scegli una correzione, verifica i campi e applica la bozza. In CLI aggiungi `--resolve-conflict` dopo la selezione. Puoi ripetere l’opzione per conflitti distinti. La correzione si applica al profilo risolto e non modifica il catalogo. Una scelta non pertinente viene rifiutata. Senza correzioni rimangono i normali controlli.

| Valore | Effetto nella simulazione |
|---|---|
| `firmware` | Mantiene G10/G11, disattiva la pulizia e porta la retrazione prima della pulizia al 100%, incluse le impostazioni del filamento attive |
| `wipe` | Disattiva la retrazione firmware e conserva la pulizia |
| `relative` | Usa E relativa e corregge maiuscole e minuscole degli azzeramenti al cambio strato |
| `absolute` | Usa E assoluta e rimuove i soli azzeramenti autonomi di E dai due script di cambio strato |
| `fan-defaults` | Per le sole velocità oltre il 100% ripristina aspirazione durante e dopo la stampa al 60% e 80%, raffreddamento massimo al 100% |
| `fan-cap` | Porta al 100% le sole velocità sopra il limite negli stessi tre campi |
| `cut-default` | Riporta a 18 mm la retrazione della macchina al taglio se supera il massimo |
| `bed-height` | Usa l’altezza della macchina quando il limite dell’estrusore oltre 1.000 mm la duplica e non esiste un’area distinta |
| `layer-fit` | Riduce solo le altezze superiori al diametro dell’ugello. Usa il massimo della macchina se applicabile, altrimenti il 75% del diametro rispettando il minimo |
| `support-current` | In una simulazione con un solo filamento, porta a 0 le sole assegnazioni di supporti e interfacce che richiedono un filamento assente. Lo zero segue il filamento corrente |
| `bed-first` | Per ciascun piatto con temperatura iniziale non valida, copia la temperatura positiva e valida degli strati successivi dello stesso piatto |
| `shrink-z-default` | Riporta al 100% la compensazione Z fuori intervallo |
| `shrink-z-xy` | Copia la compensazione XY valida nel campo Z fuori intervallo |

Gli script iniziali rimangono invariati. Nessuna conversione automatica da PWM a percentuale. Per un valore diverso modifica il singolo campo. Esempio con i profili estratti da OrcaSlicer 2.5.4 per Linux o dai sorgenti della stessa versione.

```sh
target/release/examples/inspect fixtures/cube.stl --center-on-bed \
  --preset-vendor "$profiles/RH3D.json" \
  --printer-settings-id 'E3NG v1.2S - 0.4 nozzle' \
  --resolve-conflict firmware > firmware.simulation.gcode

target/release/examples/inspect fixtures/cube.stl --center-on-bed \
  --preset-vendor "$profiles/SeeMeCNC.json" \
  --printer-settings-id 'SeeMeCNC BOSSdelta 500 0521 0.4 nozzle' \
  --resolve-conflict bed-height > height.simulation.gcode
```

Vedi [prove delle correzioni, abbinamenti e limiti](docs/verification.md#preferenze-e-conflitti-dei-preset).

`preset_check` accetta una selezione JSON per riga. Senza file di libreria verifica profili piatti. Restituisce gli errori o un riepilogo con il processo selezionato (`print_settings_id`), gli avvisi dei preset, le chiavi inattive, il piatto, il colore, il diametro dell’ugello e l’altezza dello strato. Questo controllo precede l’apertura di una mesh. La [verifica sui profili ufficiali](docs/verification.md#libreria-locale-di-preset) descrive i limiti delle condizioni e il trattamento dei valori per variante.

#### Cataloghi dei produttori e ricerca di profili compatibili

Con i [sorgenti di OrcaSlicer 2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.4/resources/profiles) puoi indicare direttamente un catalogo come `resources/profiles/Afinia.json`. Mantieni accanto al file la directory `Afinia/`. Per le basi condivise conserva anche `OrcaFilamentLibrary.json` e la directory omonima. La libreria carica solo i documenti locali indicati negli elenchi di stampanti, processi e filamenti. Ignora URL e immagini. Il formato binario `.opc` resta escluso.

Apri **Libreria di preset locali** e premi **Carica catalogo produttore** a libreria vuota. Puoi poi aggiungere altri file locali. Filtra i nomi per `0.42mm` e scegli il processo Extra Draft. Premi **Cerca compatibili** accanto a **Stampante**. Per la ricerca inversa scegli prima una macchina e usa il pulsante accanto a **Processo** o **Filamento**. Il filtro dei tre elenchi non limita la ricerca di compatibilità.

Per partire da un processo senza selezionare la macchina, premi **Scegli stampante automaticamente**. Il comando sceglie la prima combinazione verificata senza avvisi. Privilegia quelle che conservano il materiale predefinito, poi segue l’ordine alfabetico. Controlla la selezione prima di sostituire la bozza. Se il processo non dichiara una lista o una condizione di compatibilità, usa la selezione manuale.

I risultati mostrano diametro dell’ugello e altezza dello strato. Le combinazioni con conflitti noti o errori vengono escluse. Quelle con avvisi compaiono dopo le altre con l’indicazione **Da verificare**. Passa sul nome per vedere il motivo. Quando il filamento predefinito è incompatibile, **+ filamento** indica una variante compatibile con lo stesso identificativo e tipo. Passa sul nome per vedere quale. Il clic seleziona entrambi i preset senza cambiare la bozza. Un filamento scelto esplicitamente viene sempre mantenuto. Usa **Sostituisci la bozza con i preset scelti** e poi applicala per provare le impostazioni sul modello.

Da CLI, nella radice di RustSlicer, imposta il percorso del catalogo. Puoi ottenere l’elenco, cercare le stampanti per un processo e infine generare una simulazione con la macchina scelta.

```sh
vendor=/percorso/OrcaSlicer/resources/profiles/Afinia.json
target/release/examples/preset_check --list-presets --preset-vendor "$vendor"
echo '{"print_settings_id":"0.42mm Extra Draft @Afinia H+1(HS) 0.6 nozzle"}' |
  target/release/examples/preset_check --suggest machine --preset-vendor "$vendor"
target/release/examples/inspect fixtures/cube.stl --center-on-bed \
  --preset-vendor "$vendor" --printer-settings-id "Afinia H+1(HS) 0.6 nozzle" \
  --print-settings-id "0.42mm Extra Draft @Afinia H+1(HS) 0.6 nozzle" > draft.simulation.gcode
```

Per la scelta automatica indica solo il nome del processo ed eventualmente il filamento. La CLI segnala le scelte su stderr. Per modificare anche altri parametri scegli la stampante esplicitamente.

```sh
target/release/examples/inspect fixtures/cube.stl --center-on-bed --preset-vendor "$vendor" \
  --print-settings-id "0.42mm Extra Draft @Afinia H+1(HS) 0.6 nozzle" \
  --auto-printer > automatico.simulation.gcode
```

Con una lista JSON usa ad esempio `echo '{"printer_settings_id":"Workshop 0.4"}' | target/release/examples/preset_check --suggest filament examples/presets.json`. Le ricerche su un solo selettore sono `machine`, `process` e `filament`. Se la risposta per una stampante include `filament` diverso da `null`, passa quel nome a `inspect` con `--filament-settings-id`. Indica solo i selettori nella richiesta. La ricerca sostituisce a turno quello richiesto, conserva le altre scelte e usa i valori predefiniti per i campi omessi. Parte dalle condizioni iniziali del simulatore, senza modifiche alla bozza o geometria del modello. Vedi [verifica dei cataloghi e limiti](docs/verification.md#cataloghi-dei-produttori-e-ricerca).

#### Ricerca congiunta di processo e filamento

Nel pannello **Libreria di preset locali**, scegli la stampante e, se necessario, l’estrusore. Attiva **Includi i filamenti di OrcaFilamentLibrary** per cercare anche nella libreria comune accanto al catalogo del produttore. Premi **Cerca coppie processo e filamento**. Se hai già fissato il processo o il materiale, la ricerca mantiene quella scelta. Per riaprire la ricerca a tutte le alternative, riporta il selettore su **Predefinito**.

Ogni risultato mostra un processo e un filamento verificati insieme. Selezionarlo aggiorna entrambi i campi. La bozza cambia solo premendo **Sostituisci la bozza con i preset scelti**. Verifica la bobina e le temperature suggerite. Un materiale alternativo può avere una formulazione diversa.

```sh
vendor=/percorso/OrcaSlicer/resources/profiles/Flashforge.json
echo '{"printer_settings_id":"Flashforge Creator 5 0.25 nozzle","filament_map":[4]}' |
  target/release/examples/preset_check --suggest combination --shared-filaments --preset-vendor "$vendor"

target/release/examples/inspect fixtures/cube.stl --center-on-bed --shared-filaments \
  --preset-vendor "$vendor" --printer-settings-id 'Flashforge Creator 5 0.25 nozzle' \
  --filament-map 4 --print-settings-id '0.12mm Standard @FF C5 0.25 nozzle' \
  --filament-settings-id 'Generic PLA High Speed @System' > quarto.simulation.gcode
```

La ricerca propone al massimo una coppia senza avvisi di preset per processo. Se un profilo specifico per la macchina o la sua base diretta usa lo stesso alias, il generico della libreria comune viene escluso. Le opzioni inattive restano elencate dal controllo del profilo. Vedi [criteri, prove e limiti](docs/verification.md#ricerca-congiunta-e-libreria-comune).

#### Nomi storici e filamenti per funzione

Il filtro della libreria cerca anche i nomi precedenti del produttore. Seleziona il risultato con il nome attuale. Per vedere le corrispondenze o verificare una scelta da terminale usa lo stesso catalogo dell’esempio precedente.

```sh
target/release/examples/preset_check --list-renames --preset-vendor "$vendor"
echo '{"print_settings_id":"0.42mm Extra Draft Afinia H+1(HS) 0.6 nozzle","printer_settings_id":"Afinia H+1(HS) 0.6 nozzle"}' |
  target/release/examples/preset_check --preset-vendor "$vendor"
echo '{"extruder":1,"inner_wall_filament_id":2,"support_filament":0}' |
  target/release/examples/preset_check
```

Nel terzo esempio `assignments` indica per la parete interna l’indice configurato 2 e quello usato 1. L’app mostra gli stessi dati in **Filamenti per funzione**. Il simulatore dispone di un solo materiale e segnala gli indici non disponibili. Con le chiavi attuali, 0 eredita il materiale dell’oggetto per pareti, superfici e riempimenti, oppure quello attivo per i supporti. L’indice 1 seleziona esplicitamente il primo materiale.

All’importazione il lettore aggiorna anche le vecchie opzioni e le relative modifiche salvate nel progetto. Per esempio `wall_filament` con valore 1 diventa `outer_wall_filament_id` con valore 0. Se sono presenti entrambi i nomi, prevale il valore della chiave attuale. Vedi [verifiche e limiti](docs/verification.md#nomi-storici-e-filamenti-per-funzione).

### Aggiornare un progetto senza perdere le modifiche locali

Apri [filament-project.json](examples/filament-project.json) con la libreria precedente e scegli **Aggiorna dai preset di sistema**. In alternativa esegui

```sh
target/release/examples/inspect fixtures/cube.stl --profile examples/filament-project.json --preset-library examples/presets.json --refresh-presets > filamento.simulation.gcode
```

Il progetto conserva tre pareti, la temperatura dell’ugello di 235 °C dopo il primo strato e la formula del piatto. Il messaggio `M117 Piatto 80 / 75 C` mostra le due temperature del piatto. Le tre voci di `different_settings_to_system` elencano nell’ordine le modifiche a processo, filamento e stampante. Dentro ogni voce separa i nomi con `;`. L’editor aggiorna queste liste quando modifichi una bozza associata ai preset. Senza una lista di modifiche l’aggiornamento mantiene i valori del progetto.

Per passare a un altro modello caricato nella libreria usa **Passa alla stampante compatibile scelta** oppure `--switch-printer "Nome del preset"` al posto di `--refresh-presets`. Il progetto di partenza deve dichiarare la destinazione in `upward_compatible_machine` o indicare il preset di sistema da cui deriva la variante scelta. Il passaggio sostituisce le opzioni della macchina e mantiene le modifiche locali a processo e filamento.

Il campione di colore nel desktop rappresenta una sola bobina. Per visualizzare una sfumatura usa `"filament_multi_colour": ["#2354B8 #A84197 #E87930"]` e `"filament_colour_type": ["0"]`. Usa `["1"]` per le bande. La simulazione gestisce ancora un solo filamento e un solo ugello. Vedi [verifiche e limiti delle assegnazioni](docs/verification.md#progetti-e-compatibilità).

## API e licenza

`Job::prepare` usa i valori locali. `prepare_with` accetta `Process`, `prepare_configured` aggiunge `WallSettings` e `prepare_profile` accetta anche `Motion`. L'anteprima e l'export condividono la sequenza immutabile `PrintLayer::moves`. Ogni `PrintLayer` espone anche `retractions` con indice del movimento e forma del sollevamento. Ogni `Move` espone `role`, `width`, `seam`, `small_perimeter` e le frazioni di quota e flusso in `scarf` o `spiral`. L'export usa l'area della sezione del cordone per il calcolo di E. Le distanze per tipo di percorso vanno su stderr.

Codice distribuito con [GNU Affero General Public License, versione 3](LICENSE) (SPDX `AGPL-3.0-only`). Le dipendenze conservano le proprie licenze. Il catalogo delle chiavi è ricavato dal sorgente pubblico di OrcaSlicer. Il motore è implementato in Rust e non incorpora il motore C++ o i preset dei produttori.
