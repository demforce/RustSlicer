# Verifiche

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
