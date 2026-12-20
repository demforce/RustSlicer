# Verifiche

[Confronto del G-code finale](a1-confronto.md) · [Protocollo di collaudo progressivo](a1-collaudo.md)

## Desktop integrato · 0.7.0

- 73 test del core, 17 del desktop, 58 del workspace di riferimento e 13 test Python. Controlli di formattazione e Clippy con avvisi trattati come errori.
- Con `samples/cube.stl` centrato e profilo A1 predefinito, il desktop Linux e la CLI mostrano 10 strati, 84,2 s di movimento, 41,30 mm di filamento e 0,123 g. La [schermata](assets/planar.png) mostra lo strato 5 con prezzo di 25 €/kg. Il test di integrazione confronta il G-code e i tempi con quelli del motore condiviso.
- Provati il salvataggio e la riapertura di una scena 3MF con due oggetti, il rifiuto di sovrapposizioni, la cronologia e il passaggio dal profilo planare al piatto A1 e ritorno. I 3MF con G-code non entrano nell’importatore geometrico.
- `--self-test` include una scena planare con due cubi oltre alle prove CAD e processo avanzato. Verificati Linux x64 anche con glibc 2.35 e l’eseguibile Windows x64 con Wine 10. Restano da verificare Windows nativo e qualsiasi uso su stampante fisica.

## [A1 non planare e processo avanzato · 0.6.0](a1-process.md)

- Pacchetti portatili x64 compilati con Rust 1.99.1. Il comando `--self-test` ha completato la simulazione CAD e il controllo del processo avanzato su Linux e con l’eseguibile Windows sotto Wine 10. Rimane da provare l’interfaccia su Windows nativo.
- Linux richiede al massimo simboli glibc 2.35. Verificato `--self-test` anche con il loader e le librerie glibc di Ubuntu 22.04. Aperto `samples/ridge.stl` dal pacchetto estratto su Linux con Xvfb e rendering software.
- Superati 70 test del core, 13 del desktop e 13 Python. Formattazione e Clippy verificati in entrambi i progetti Rust. Compilazione Linux e Windows x64 con MinGW.
- 72 slicing Studio, 48 G-code Rust con i corrispondenti 3MF. Rilettura con CAD integrato e STEP locale. La configurazione Sandwich con griglia al 30% mostra differenze di volume e retrazioni ancora aperte.
- La prova separata dei vecchi percorsi planari su cubo e foro ha dato +1,32% e +2,48%. Verificati anche 970 movimenti della cresta, di cui 360 con XY e Z simultanei.
- Prova grafica Linux con `samples/ridge.stl` dal piatto avanzato alla riapertura del 3MF. Nessuna prova sulla stampante.

## Processo avanzato · 0.5.0

- Superati 64 test Rust del core e delle integrazioni, 12 test desktop e 13 test Python. Controllati formattazione e Clippy.
- L'app Linux ha generato un corpo di processo di 25 strati per `samples/polyhole.stl` con parete precisa, sandwich, scarf da 15 mm, rotazione dei polyholes e triangoli. Controllata anche la finestra a 800 × 540.
- In `tests/process.rs` si verificano anche i provini, il distacco dei supporti e la mensola sul nastro. In `tests/network.rs` tre server di loopback ricevono le richieste HTTP di stato e controllo. Nessuna comunicazione con stampanti reali.
- La build Windows usa MinGW e l'autotest sotto Wine. Restano aperti Windows nativo, convalida dei firmware, misure fisiche e integrazione con server reali.

## A1 · Estensione della prova XYZ

- Superati 51 test Rust del core, 12 desktop e 13 Python. Verificati formattazione e Clippy.
- [Firmware e XYZ](a1-xyz.md) su 10 casi e 9 STL. Tutti i 20 archivi Rust sono stati riletti con il CAD integrato e lo STEP registrato. La verifica del firmware installato resta aperta.

## Esportazione sperimentale A1 0.4.1

- Superati 49 test Rust del core, 12 desktop e 11 Python. Verificati formattazione e Clippy.
- [Confronto completo](a1-confronto.md) sui nove modelli con [misure 0.4.1](results/a1-0.4.1.csv) e [riferimento 0.4.0](results/a1-0.4.0.csv). Tre esecuzioni Studio per modello e due modalità di estrusione Rust. I 18 archivi Rust hanno superato la verifica geometrica di Studio con `--info`.
- Verificata anche la rilettura di 36 file precedenti in formato v1. Nell'interfaccia Linux l'onda XY produce un 3MF identico a quello automatico, con 3.238 comandi G1 del modello e 121,6 s nominali.
- Non è stata eseguita nessuna prova fisica. Rimangono da verificare macchina, firmware e Windows nativo.

## Esportazione sperimentale A1 0.4.0

- Superati 46 test Rust del core, 12 del desktop e 4 Python. Verificati formattazione e Clippy.
- [Quattro campioni parametrici](a1-export.md) per due metodi di estrusione. Tutti gli otto 3MF contengono lo stesso G-code del corrispondente file separato. Bambu Studio 02.09.02.65 con `--info` ha letto le otto mesh e riconosciuto una parte chiusa di 96 facce per file. Questa prova riguarda esclusivamente la geometria.
- Dall'interfaccia Linux il campione Onda in proiezione XY produce lo stesso 3MF della prova automatizzata. La rilettura nel visualizzatore mostra 10 strati, 3.832 movimenti e 162,7 s nominali senza avvisi.
- Autotest Linux e Windows x64 sotto Wine. Restano aperti Windows nativo, interpretazione del G-code da parte del firmware e prove fisiche sulla A1.

## Testina integrata 0.3.0

- Superati 51 test Rust e 4 Python. Verificati anche la formattazione e Clippy con gli avvisi trattati come errori.
- La demo CAD sul pacchetto Linux mostra 8 strati, una pendenza massima di 10,02° e zero avvisi. Le schermate della testina e del confronto provengono dal pacchetto standard senza file CAD esterni.
- Gli autotest degli eseguibili estratti sono passati su Linux x86-64 e sotto Wine per Windows x64. La prova su Windows nativo rimane aperta.
- Sulle rampe estese in 360 direzioni, con margine di 0,2 mm e considerando solo la testina, lo scarto massimo tra limite geometrico ricostruito e riferimento STEP è inferiore a 0,004°. La prova non garantisce lo stesso risultato su ostacoli locali. Vedi [limiti del modello A1](a1-locale.md).

## Interfaccia desktop 0.2.0

- Su Linux x86-64, con Rust 1.99.1, sono passati 42 test Rust e 4 test Python. I test grafici senza schermo coprono le tre schede, le finestre di dialogo in modalità compatta, le sei direzioni della bussola e il blocco del comando di esportazione in presenza di collisioni.
- Con una sessione X11 virtuale sono stati verificati il caricamento della demo, la vista del solido, lo slicing non planare e il salvataggio del G-code di simulazione in un nuovo file di 985 righe. Lo screenshot del README proviene dalla build Linux di rilascio.
- Il binario Windows x64 è compilato con MinGW. Sotto Wine sono stati provati il test integrato, la finestra, la demo A1, la riproduzione, la pausa e l’allineamento della bussola. Manca il collaudo su Windows nativo.
- Queste prove riguardano il software. I profili geometrici restano stime senza validazione fisica.

## Pacchetti desktop 0.1.0

- Su Linux x86-64 con desktop virtuale X11 è stata verificata la demo incorporata con apertura, riproduzione e pausa. La chiusura normale con il messaggio WM_DELETE_WINDOW termina con codice zero. La distruzione forzata della finestra X11 durante una prova ha causato un errore in winit.
- Il binario Windows x64 è stato compilato con MinGW e provato sotto Wine 10. Sono stati verificati il caricamento della demo e la riproduzione. Rimane aperto il collaudo su Windows nativo.
- Entrambi i binari eseguono il test integrato `--self-test`. Sono stati verificati l'uso degli archivi locali in un percorso con spazi, il riutilizzo della cache e il rifiuto di archivi alterati. Per Windows è stata provata la parte PowerShell del launcher separatamente dall'eseguibile.
- Il confronto A1 con Bambu Studio è documentato [qui](a1.md). La validazione hardware resta aperta.

## Verifica iniziale del prototipo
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
python scripts/compare_reference.py cube.simulation.gcode ref/plate_1.gcode
```

### Baseline effettiva e controllo pareti
Il blocco di configurazione nei G-code di riferimento riporta: ugello 0,40 mm, Arachne, rilevamento pareti sottili disattivato, feature minima 25%, larghezza minima del cordone 85% anche al primo strato; larghezza della linea del primo strato automatica. Con `--wall-generator=arachne --detect-thin-wall=0` il caso da 0,30 mm genera 10 layer; con `--wall-generator=classic --detect-thin-wall=0` è rifiutato per primo strato vuoto. Il pezzo di controllo con foro genera 10 layer con entrambi i generatori. Nel G-code Rust del foro, un controllo indipendente delle 700 traiettorie non trova incroci tra le 380 estrusioni e l'interno del foro; 219 traiettorie di solo spostamento lo attraversano, come consentito.

### Pareti Classic nel Workshop

Con l'AppImage ufficiale OrcaSlicer v2.5.4 verificata tramite SHA-256, il file
`samples/cube.stl` ha prodotto 10 strati in tutte e sei le configurazioni.
Misura sul quinto strato: distanza tra i centri dei segmenti verticali
estrusi sul lato sinistro (dall'esterno verso l'interno, distinta dall'ordine
di deposizione). Larghezza esterna e interna 0,40 mm, strati a 0,20 mm.

| Ordine | Precise Wall off | Precise Wall on |
| --- | --- | --- |
| Interna → esterna | 0,357 / 0,357 mm | 0,400 / 0,357 mm |
| Esterna → interna | 0,357 / 0,357 mm | 0,357 / 0,357 mm |
| Sandwich | 0,357 / 0,357 mm | 0,357 / 0,357 mm |

```sh
AppRun --slice 0 --export-statistics --outputdir ref --wall-generator=classic \
  --detect-thin-wall=0 --layer-height=0.2 --initial-layer-print-height=0.2 \
  --outer-wall-line-width=0.4 --inner-wall-line-width=0.4 --wall-loops=3 \
  --only-one-wall-top=0 --only-one-wall-first-layer=0 --precise-outer-wall=1 \
  --wall-sequence='inner-outer-inner wall' --use-relative-e-distances=0 samples/cube.stl
cargo test --locked --test process classic_precise_wall_spacing_matches_stable_orca
```

Per gli altri ordini usare `inner wall/outer wall` e `outer wall/inner wall`.
La regressione Rust controlla l'uscita strutturata di `Plate::slice`, lo
stesso motore del Workshop; non usa il CLI legacy. Non è una verifica di
parità completa né un collaudo di stampa.
Un controllo separato delle sei esportazioni `Plan::gcode` ha confermato
le stesse distanze entro 0,001 mm, contando solo movimenti con deposizione.

### Contorni del Workshop: concavità, foro e isole

Confronto offline tra il Workshop (`Plate::slice` e `Plan::gcode`,
base `8dab3db8`) e OrcaSlicer v2.5.4 Classic (AppImage ufficiale x86-64
verificata tramite SHA-256). Le tre mesh provengono dal generatore di fixture
di `offline/` a `94dac1c`; non sono stati riusati i suoi risultati.
Entrambi i motori estrudono su 10 strati a 0,20 mm.

| Modello | Ingombro esterno Workshop / Orca (mm), strato 5 | Segmenti con estrusione Workshop / Orca |
| --- | --- | --- |
| Elbow | 11,600 × 11,600 / 11,600 × 11,600 | 475 / 449 |
| Ring | 11,567 × 11,567 / 11,568 × 11,568 | 1276 / 744 |
| Islands | 17,569 × 6,528 / 17,569 × 6,528 | 398 / 521 |

Campionando ogni segmento a un passo massimo di 0,025 mm non sono state
osservate estrusioni nel vuoto del foro, nella rientranza o tra le isole;
entrambe le isole ricevono materiale. È un confronto geometrico, non
parità del singolo percorso, del flusso o della stampa. La modalità Planare
predefinita di v0.7.0 e il CLI legacy non sono stati collaudati qui.

```sh
cargo run --locked --example contour_probe -- /tmp/contours/workshop
for model in elbow ring islands; do
  mkdir -p "/tmp/contours/orca/$model"
  AppRun --slice 0 --export-statistics --outputdir "/tmp/contours/orca/$model" \
    --wall-generator=classic --detect-thin-wall=0 --layer-height=0.2 \
    --initial-layer-print-height=0.2 --outer-wall-line-width=0.4 \
    --inner-wall-line-width=0.4 --wall-loops=3 --only-one-wall-top=0 \
    --only-one-wall-first-layer=0 --precise-outer-wall=0 --enable-support=0 \
    --skirt-loops=0 --brim-type=no_brim --use-relative-e-distances=0 \
    "/tmp/contours/workshop/$model.stl"
done
python scripts/check_workshop_contours.py /tmp/contours/workshop /tmp/contours/orca
```
