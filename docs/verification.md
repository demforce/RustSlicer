# Verifica della beta offline 0.2.0-beta.1

## Ambiente e stato

Debian 13 x86_64, CPU AMD EPYC 9V74, quota di quattro CPU, 16 GiB di RAM disponibili nel cgroup, Rust e Cargo 1.91.1, Python 3.12.14. Release ottimizzata per le misure. Desktop Linux su Xvfb 1440 × 960 con Vulkan Mesa lavapipe software. Nessuna GPU fisica o macchina Windows provata. La cartella Git iniziale era pulita e precedente ai 48 file di progetto dello ZIP. Confronto eseguito prima del ripristino. Nessun file esterno del riferimento viene distribuito.

Il confronto usa l’AppImage Linux x86_64 ufficiale v2.5.4 verificata con lo SHA-256 riportato nella sezione storica. Eseguito il binario estratto con le librerie locali, senza avviare servizi di stampa. Modello CreativeTools e checksum nella sezione storica. Il commit del modello non include un file LICENSE. Il modello non è incluso, né lo sono i G-code del riferimento. La disponibilità pubblica non è prova di una licenza di ridistribuzione.

## Risultati riprodotti e nuovi

| Misura | Prima, ZIP | Beta |
|---|---:|---:|
| Test distinti | 39 motore + 5 desktop + 14 Python | 55 motore + 7 desktop + 167 Python = 229 |
| Sintetici, entrambi gli assi entro 0,01 mm | 90/90 | 90/90 |
| A1 con profili di riferimento, ingombri coincidenti | 20/20 | 20/20 |
| Benchy adattivo generico, entro 0,01 mm | 120/240 | 124/240 |
| Mediana e massimo XY in mm | 0,0105 / 0,159 | 0,0100 / 0,105 |
| Contorni, mediana / p95 / max in mm | 0,00270 / 0,02466 / 0,90565 | 0,00273 / 0,02436 / 0,90565 |
| Omissioni | 2 | 2 |
| Simulazione Benchy in byte | 4.746.632 | 4.781.818 |

La [suite finale](reports/tests.log) conta una volta sola le ripetizioni Rust debug/release. 62 funzioni Rust e 19 metodi Python espliciti, più tre metodi parametrizzati e le relative famiglie di input. I 148 casi Python generati sono 72 geometrie, 24 rifiuti 3MF/ZIP, 24 stati modali e 28 righe G-code non valide. I cicli interni e le campagne aggiuntive non aumentano il conteggio. Le righe di confronto con errore XY 1 mm in fondo al log sono dati sintetici del test negativo. Il risultato effettivo della suite è OK. Superati fmt e Clippy con avvisi come errori. La prima misura di 39 test riguarda la configurazione debug. Il nuovo test di regressione del residuo da 0,12 mm ha poi fallito sul motore precedente prima della correzione.

### Diagnosi del confronto ancora rosso

[CSV prima](before/layers.csv) · [CSV dopo](after/layers.csv) · [Stadi Rust](after/stages.csv) · [A1](a1/layers.csv) · [Sovrapposizione XY prima](before/xy.svg) · [XY dopo](after/xy.svg) · [Contorni dopo](after/contours.svg).

La soglia è invariata. Il file per strato contiene Z, dimensioni arrotondate e grezze degli assi esportati, errori XY, tratti continui, isole, fori, tratti aperti, omissioni e massimi delle due distanze campionate. La classificazione topologica sui percorsi è una stima per annidamento con chiusura della cucitura entro 0,1 mm. Non interviene nella verifica degli ingombri. Le distanze includono anche i fori e usano una sola traslazione globale. Le colonne mesh in stages.csv contano le sezioni reali normalizzate. L’offset è il primo arretramento nominale sulla sezione grezza, prima della semplificazione e delle scelte adattive.

- Strato 31, Z 6,2 mm. La sezione misura 48,873150 mm in X e il primo offset 48,472937. Prima il recupero dei residui ingrossava una linea sottile e spostava l’estremo a 48,619. Dopo la correzione l’asse pianificato misura 48,470775, l’export 48,471 e Orca 48,460. Restano 0,011 mm. La prova su un rettangolo 2 × 0,12 mm isola il difetto.
- Le due isole omesse a 2,4 e 6,4 mm hanno diagonali dei rettangoli di circa 0,00054 e 0,05203 mm. Sono sotto la risoluzione di deposizione scelta. Non è dimostrato che entrambe provengano da geometria intenzionale. La simulazione le segnala e Marlin resta bloccato.
- Si è scartata una variante con 125 strati conformi perché alterava il diametro delle due isole forate del sintetico da 44,600 a 44,579 mm. La versione consegnata preserva gli anelli regolari. Peggior errore allo strato 136, X 37,879 contro 37,774. La maggiore distanza locale, circa 0,906 mm, resta allo strato 48.
- [Copertura](after/coverage.csv) per primo strato da 0,20 mm e larghezza 0,40 mm. Superficie in mm² e volume in mm³ da E con sezione rettangolare. Le impronte hanno estremità piane, perciò la stima dei vuoti include anche lo spazio alle estremità. Anello eccentrico entro 0,004 mm e T coincidente, curva S a 0,012 mm e Y a 0,054. Per pareti 0,56 e 0,61 mm il numero di cordoni diverge. Nessuna equivalenza Arachne dimostrata.
- [Supporti](after/supports.csv) su sei geometrie per due modalità. Sulla mensola il riposizionamento dei contatti riduce da quattro a zero i punti irrisolti per modalità. Ponte corto, palo e rampa restano liberi. Sull’arco restano 88 punti irrisolti tradizionali e 80 ad albero, nella cavità 36 per modalità solo dal piatto. Non si presume stabilità fisica. Limiti dedicati di 125.000 sezioni di supporto e 4 milioni di operazioni di ricerca per limitare la memoria supplementare. Il tetto di 2 milioni di movimenti resta condiviso.

### Prestazioni

Tre esecuzioni per cella, mediana in secondi. Il primo benchmark isolato prima delle modifiche ha dato 0,993 s. Per il confronto seguente sono stati rieseguiti i due binari sullo stesso host, con log separati in [before](before) e [after](after). I tempi dipendono anche dal carico. Il processo CLI usa il generico adattivo. Il desktop usa il preset di apertura A1 classico, che segnala cinque sezioni omesse sul Benchy. La lettura dello schermo rileva il pulsante attivo e il cambio della scheda di anteprima a intervalli di circa 20 ms, includendo il rendering. La RSS è il massimo di processo CLI riportato da Linux in KiB.

| Caso | CLI prima → dopo | RSS prima → dopo | Avvio e import desktop | Clic fino all’anteprima |
|---|---|---|---|---|
| Benchy, 225.706 facce | 0,818 → 0,883 | 98.364 → 114.224 | 0,401 → 0,556 | 1,027 → 1,023 |
| Due copie, 451.412 facce | 1,686 → 1,738 | 165.500 → 173.380 | 0,710 → 0,975 | 2,204 → 2,113 |
| 100 cubi in uno STL, 1.200 facce | 0,103 → 0,105 | 9.792 → 10.416 | 0,090 → 0,104 | 0,174 → 0,192 |

Sulla singola barca le mediane interne della beta sono circa 259 ms per caricamento e unione, 562 ms per sezioni e pianificazione, 2,6 ms per stima e 50 ms per export. Le mediane separate non sono additive. L’unione crea un’altra copia delle facce anche nel caso singolo. È una causa plausibile del costo maggiore in memoria e avvio. Il file doppio ha dato dimensioni diverse fra esecuzioni, 9.435.860 e 9.435.720 byte. Il determinismo è quindi aperto su mesh complesse. Ripetere il diff dei percorsi Voronoi su due copie separando il conteggio dei thread dalla variabilità fra processi. Sul singolo Benchy le simulazioni confrontate in debug e release hanno lo stesso SHA-256 `c70a1c8b0a81b007cd65d442e0dc42c5e35ad99497e1847f8273fc3bf70f4de0`.

### Desktop, trasferimento e profili

Test reale Linux con STL e 3MF, percorso “Città prova/Foro città.3mf”, due istanze, annulla modifica, cambio tema, slicing, esportazione e controllo di 11.736 movimenti. Provati [annullamento](reports/cancel.png) e [ripartenza](reports/restart.png) sul Benchy. Un’uscita forzata con xdotool windowclose ha generato un errore X11 BadWindow in winit. Le chiusure via WM_DELETE_WINDOW durante le prove ripetute sono terminate regolarmente. Temi, finestra ridotta e fattori di scala 1 / 1,5 / 2 verificati anche in egui senza display. Nessun test nativo dei DPI Windows.

Trimesh 5.2.5 conferma il provino 40 × 24 × 4 mm e, in uscita dal caso in pollici con trasformazione annidata, due geometrie con ingombro 55,5 × 15 × 2 mm e volume 260 mm³. I valori grezzi del lettore sul file iniziale sono in pollici. Gli STL e 3MF prodotti non contengono impostazioni di macchina.

Il [catalogo Bambu Studio](https://github.com/bambulab/BambuStudio/blob/e80c5de18619d4a242c687fe2684c53fe4501ed9/resources/profiles/BBL.json) distingue A1 e mini con quattro diametri ciascuna. I valori numerici di simulazione provengono dai [preset Orca v2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.4/resources/profiles/BBL), risolti seguendo inherits. [Estratto numerico](reports/profiles.log). Nessun preset macchina proprietario incluso.

| Ugello A1 mm | Altezza ammessa mm | Standard mm | Larghezza ordinaria / iniziale mm | Filamenti |
|---|---|---|---|---|
| 0,2 | 0,04–0,14 | 0,10 | 0,22 / 0,25 | PLA, PETG |
| 0,4 | 0,08–0,28 | 0,20 | 0,42 / 0,50 | PLA, PETG, TPU |
| 0,6 | 0,12–0,42 | 0,30 | 0,62 / 0,62 | PLA, PETG, TPU |
| 0,8 | 0,16–0,56 | 0,40 | 0,82 / 0,82 | PLA, PETG, TPU |

Selezione locale per piatto PEI liscio e testurizzato con temperature nominali coincidenti nei dati letti. Area esclusa del preset 0,4 vuota. Nessuna modellazione dei volumi di movimento della testa. Il confronto integrale con profilo esterno riguarda solo il provino 0,4 PLA. Le velocità non replicano il firmware. Le altre dieci combinazioni hanno solo test software. Il preset utente è una copia completa versionata, senza migrazione automatica dell’ereditarietà. L’originale resta ripristinabile.

**Collaudo fisico in attesa.** Il lettore indipendente verifica i file della beta e segnala le istruzioni fuori dal sottoinsieme supportato, inclusi gli archi R e i reset XYZ. Non è un emulatore firmware. Ricalcola filamento, quota, volume di lavoro, movimenti XY e picco di portata con diametro 1,75 mm. Tolleranza di 0,02 mm³/s per arrotondamento dei comandi. Provino 819,920706 mm contro stima 819,920706 mm arrotondata. [Marlin](reports/marlin.log) generico verificato separatamente. [Cinque alterazioni](reports/negative.log) respinte. Nessun comando inviato. Vedi [kit e matrice](../calibration/README.md).

## Riproduzione

Dalla radice dei sorgenti, Rust 1.91.1 e Python 3.12. I test base richiedono le dipendenze Cargo già in cache per esecuzione senza rete. Prima di scollegarsi, eseguire cargo fetch per entrambi i manifest con --locked. Gli script di confronto esterno richiedono Orca, profili e modelli specificati nella sezione storica. Le misure e i casi estesi usano anche NumPy, SciPy e Shapely 2.2.0.

```bash
set -e
for m in Cargo.toml app/Cargo.toml; do
  cargo fmt --manifest-path "$m" --check
  cargo clippy --locked --manifest-path "$m" --all-targets -- -D warnings
  cargo test --locked --manifest-path "$m"
done
cargo test --release --locked
cargo build --release --locked --manifest-path app/Cargo.toml
python3 -m unittest discover -s scripts
python3 scripts/benchmark.py --repeat 3
OUT=$(mktemp -d)
cargo run --release --locked --example inspect -- calibration/A1-40x24x4.3mf a1 > "$OUT/a1.simulation.gcode"
python3 scripts/validate.py --a1 "$OUT/a1.simulation.gcode"
ORCARUST_TEST_MARLIN="$OUT/test.marlin.gcode" cargo test --locked --test advanced marlin_lifecycle
python3 scripts/validate.py "$OUT/test.marlin.gcode"
```

Campagne aggiuntive, con ORCA, PROFILES e BENCHY impostati a percorsi assoluti. Il confronto Benchy deve ancora terminare con codice non nullo.

```bash
python3 scripts/benchmark.py --repeat 3 --orca "$ORCA"
python3 scripts/verify_a1.py --profiles "$PROFILES" --orca "$ORCA" --contours --report "$OUT/a1"
python3 scripts/cases.py "$OUT/cases" "$ORCA"
python3 scripts/stress.py "$BENCHY" "$OUT/stress"
mkdir "$OUT/cli"
cp target/release/examples/inspect "$OUT/cli/"
for f in "$BENCHY" "$OUT/stress/double.stl" "$OUT/stress/many.stl"; do
  python3 scripts/timings.py "$OUT/cli" "$f"
done
# Su un display Xvfb isolato 1440x960 senza WM, con python-xlib
python3 scripts/desktop_timing.py app/target/release/orca-rust-desktop "$BENCHY" "$OUT/stress/double.stl" "$OUT/stress/many.stl"
cargo run --release --locked --example diagnose -- "$BENCHY" > "$OUT/stages.csv"
target/release/examples/inspect "$BENCHY" > "$OUT/benchy.simulation.gcode"
"$ORCA" --slice 0 --export-statistics --outputdir "$OUT" --layer-height=0.2 --initial-layer-print-height=0.2 --outer-wall-line-width=0.4 --use-relative-e-distances=0 "$BENCHY"
python3 scripts/compare_reference.py "$OUT/benchy.simulation.gcode" "$OUT/plate_1.gcode" --contours --report "$OUT/after"
```

### Distribuzione

Linux con MinGW-w64 GCC 14 posix, binutils e NSIS 3.11 in PATH. Avviare da una cartella dist pulita. Il programma di confezionamento non cancella una cartella portable già presente. Su Windows usare x86_64-pc-windows-msvc con MSVC e NSIS, come in GitHub Actions. La pipeline non è stata eseguita.

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --locked --manifest-path app/Cargo.toml --target x86_64-pc-windows-gnu
python3 packaging/build.py x86_64-pc-windows-gnu
(cd dist && sha256sum -c SHA256SUMS.txt)
7zz t dist/*setup.exe
```

Pacchetti reali non firmati. Il wrapper NSIS x86 Unicode contiene il programma PE32+ x64. Controllati CRC, estrazione e identità del binario con quello dello ZIP. Nessuna installazione, disinstallazione, prova di aggiornamento o esecuzione su Windows. L’installer è per utente, con percorso fisso in LocalAppData e rimozione dei soli nomi installati. La procedura è ripetibile, senza garanzia di identità bit per bit fra toolchain o timestamp diversi. La prova nativa deve includere avvio da percorso accentato, salvataggio e riapertura di progetti, profilo utente, accesso ai due temi, cambio DPI, aggiornamento sopra un’installazione precedente e conservazione dei file personali alla rimozione.

AGPL-3.0-only per il progetto. Nuove dipendenze dirette zip 4.6.1 MIT, roxmltree 0.21.3 MIT o Apache-2.0, serde e serde_json MIT o Apache-2.0, csv Unlicense o MIT. Metadati delle dipendenze Windows e testi di licenza disponibili in THIRD-PARTY.txt nei pacchetti, comprese le risorse tipografiche di egui. Le librerie Python per misure aggiuntive non sono incorporate nel binario.

---

# Verifica storica 0.1.0

Le sezioni seguenti documentano la sessione precedente. Non descrivono lo stato dei nuovi pacchetti.

# Verifica geometrica e prestazioni

Confronto locale fra il motore Rust e [OrcaSlicer v2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/releases/tag/v2.5.4). Linux x86_64, Rust 1.91.1, CLI release, AppImage ufficiale Ubuntu 24.04 x86_64 estratta con librerie WebKitGTK 4.1 locali. SHA-256 verificato prima dell'estrazione, `aea86c5739040cec064a9e39b60ed3ac2eaa9e8955d2f5a72a2dc021cb91f594`.

| Caso | Strati entro 0,01 mm in XY | Scarto massimo XY | Esito |
|---|---:|---:|---|
| Sei modelli sintetici | 90 / 90 | 0,003 mm | Superato |
| Provino A1 con profili ufficiali nel riferimento | 20 / 20 | 0,000 mm | Superato alla risoluzione di 0,001 mm |
| 3DBenchy con pareti adattive | 120 / 240 | 0,159 mm | Fuori tolleranza |
| Stampa e misure sulla A1 | — | — | Hardware non disponibile |

## Come interpretare le misure

Per ogni strato si confrontano la quota Z e le due dimensioni del rettangolo che racchiude gli assi dei cordoni esterni, compresi i percorsi sottili e le pareti a sbalzo. Le dimensioni vengono arrotondate a 0,001 mm. Lo scarto XY è il maggiore dei due errori assoluti. Il confronto fallisce se mancano contorni o strati, se le quote Z differiscono di oltre 0,001 mm o se anche un solo strato supera la soglia XY. Due pezzi con lo stesso ingombro possono avere fori e profili interni differenti.

L'opzione `--contours` richiede NumPy e SciPy. Calcola anche distanze bidirezionali campionate tra contorni. Si allineano una volta i centri dei rettangoli globali, senza rotazioni né ricentraggio strato per strato. Si campionano i segmenti a passo massimo 0,05 mm e si proiettano i punti sui segmenti vicini individuati con un indice spaziale. I risultati sono approssimati e dipendono anche dalle etichette delle pareti nei file. Non sono una misura esatta di Hausdorff. Le distanze dei contorni sono una diagnostica separata dal criterio sugli ingombri. Nessuna di queste misure garantisce tolleranze sul pezzo fisico.

## Sei modelli sintetici

```sh
python3 scripts/benchmark.py --orca /percorso/OrcaSlicer --repeat 3
```

Per entrambi i programmi sono stati usati strati da 0,20 mm e larghezza esterna nominale di 0,40 mm. La tabella riporta gli ingombri del primo strato in millimetri e i tempi mediani di tre esecuzioni complete in millisecondi. I tempi includono l'avvio e operazioni differenti, tra cui caricamento profili ed esportazione delle statistiche in OrcaSlicer. Non consentono di isolare la velocità dei due algoritmi.

| Modello | Strati | Rust XY | Orca XY | Rust ms | Orca ms |
|---|---:|---|---|---:|---:|
| Cubo | 10 | 7,600 × 7,600 | 7,600 × 7,600 | 4,4 | 149,3 |
| Foro | 10 | 7,600 × 7,600 | 7,600 × 7,600 | 4,6 | 165,8 |
| Parete 0,30 mm | 10 | 7,700 × 7,700 | 7,700 × 7,700 | 5,2 | 173,1 |
| Cilindro | 20 | 19,579 × 19,579 | 19,578 × 19,578 | 19,1 | 197,5 |
| Ingranaggio | 20 | 19,466 × 19,466 | 19,466 × 19,466 | 30,7 | 316,7 |
| Due isole forate | 20 | 44,600 × 19,600 | 44,597 × 19,597 | 63,6 | 336,2 |

Senza l'opzione `--orca` il benchmark verifica solo conteggio e ingombro iniziale di Rust rispetto ai valori attesi. Con il riferimento verifica anche tutti gli strati.

## Provino Bambu Lab A1

Usare la directory dei [profili sorgente della stessa versione](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.4/resources/profiles) contenente `BBL.json` e la sottocartella `BBL`.

```sh
python3 scripts/verify_a1.py --profiles /percorso/OrcaSlicer/resources/profiles \
  --orca /percorso/OrcaSlicer --contours
```

Lo script risolve le ereditarietà dei preset in file temporanei e invoca OrcaSlicer in modalità rigorosa, con rotazione automatica disattivata. Verifica gli identificativi attivi `Bambu Lab A1 0.4 nozzle`, `0.20mm Standard @BBL A1` e `Generic PLA @BBL A1`. Nessun avviso dal riferimento. Il profilo Rust usa le impostazioni geometriche locali a pareti fisse. L'ugello da 0,4 mm e il PLA sono ipotesi per il confronto.

Il [provino originale](../calibration/A1-40x24x4.stl) misura 40 × 24 × 4 mm con foro da 10 mm. Gli assi delle pareti misurano 39,350 × 23,350 mm al primo strato e 39,580 × 23,580 mm negli altri 19. Distanza mediana dei contorni 0,000 mm, 95° percentile 0,00467 mm, massimo campionato 0,01403 mm. I test verificano separatamente che le estrusioni rispettino il foro.

**Collaudo fisico da eseguire.** La [procedura di misura](../calibration/README.md) riguarda un pezzo affettato col profilo della macchina in OrcaSlicer o Bambu Studio. Il motore Rust esporta solo simulazioni per A1 e consente di salvare lo STL trasformato. Non è stato generato o convalidato un file macchina A1 dal motore Rust.

## 3DBenchy

[STL originale di CreativeTools](https://github.com/CreativeTools/3DBenchy/blob/b542785f9642ab39db8a778a0ccc934b3ebd829a/Single-part/3DBenchy.stl), SHA-256 `6ab57f1c3f8e86bc3cbd302c6fa6270acf06277c6335454e922419c25d42e97e`, non ridistribuito. Su 225.706 triangoli, 552 hanno vertici coincidenti e vengono rimossi. Si confrontano il processo adattivo generico Rust e Arachne in OrcaSlicer. I profili A1 non sono coinvolti in queste misure.

```sh
mkdir -p ref
OrcaSlicer --slice 0 --export-statistics --outputdir ref \
  --layer-height=0.2 --initial-layer-print-height=0.2 \
  --outer-wall-line-width=0.4 --use-relative-e-distances=0 3DBenchy.stl
cargo run --release --locked --quiet --example inspect -- 3DBenchy.stl > benchy.simulation.gcode
python3 scripts/compare_reference.py benchy.simulation.gcode ref/plate_1.gcode --contours
```

- Il confronto restituisce un errore per il superamento di 0,01 mm. Il [CSV dei 240 strati](benchy-xy.csv) riporta i due ingombri, lo scarto massimo per strato e l'esito. Scarto mediano 0,0105 mm. Lo scarto maggiore è allo strato 31, Z 6,2 mm, con misura X di 48,619 contro 48,460 mm.
- Distanza campionata dei contorni mediana 0,00270 mm, 95° percentile 0,02466 mm, massimo 0,90565 mm. Le differenze locali rimangono significative anche dove gli ingombri sono simili.
- Le isole omesse scendono da nove a due, agli strati 12 e 32 contando da uno. Sono molto più piccole della larghezza stampabile. Il desktop le evidenzia e l'esportazione Marlin resta bloccata. La corrispondenza completa con Arachne resta da raggiungere, soprattutto nelle transizioni e ramificazioni.
- Tre prove alternate dei due eseguibili Rust release prima e dopo le modifiche, stesso STL e uscita su dispositivo nullo. Mediana da 5,227 s a 1,019 s, circa 5,1 volte più veloce in questa prova. Il file di simulazione passa da 34.154.650 a 4.746.632 byte. Sono cambiati sia il calcolo sia i percorsi emessi. Le build Rust debug e release aggiornate hanno generato file di simulazione identici sul modello.

## Verifiche locali

39 test Rust per il motore, 5 per il desktop e 14 test Python. Controllate formattazione e analisi Clippy con avvisi trattati come errori. I casi includono pareti curve e a forcella, variazioni da uno a tre cordoni, anelli fino a quattro cordoni, rotazioni, spessori minimi, tolleranze sui vuoti, esportazione STL, annullamento, cache, G-code con archi, cambio stampante e calcolo delle misure del provino.

Con Xvfb e Vulkan software Mesa lavapipe sono stati provati il modello 3D, l'anteprima Gyroid, la selezione degli strati, la riproduzione, la colorazione per larghezza e la navigazione fra omissioni sul 3DBenchy. Nessuna prova su GPU fisica, Windows, macOS o stampanti. Il workflow GitHub Actions è configurato per test e regressioni sintetiche, con confronto OrcaSlicer opzionale tramite `reference`. I risultati riportati sono locali.
