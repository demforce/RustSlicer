# Verifica iniziale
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

## Sezioni convesse singole
Il prisma triangolare STL generato da `scripts/fixtures.py` produce 10 strati a 0,20 mm via `examples/inspect.rs`. Un controllo indipendente sui movimenti esportati verifica entrambi gli estremi di ciascuna estrusione rispetto ai tre bordi interni del triangolo. I test coprono anche un quadrato ruotato, la diagnostica per un triangolo troppo piccolo per il perimetro e il rifiuto di una sezione concava. Restano invariati i tre STL rettangolari di riferimento.

## Viewport 3D wgpu
La mesh (triangoli) e i percorsi (linee a Z reale) passano al vertex shader in coordinate mondo; egui usa un allegato di profondità a 24 bit. La prova offscreen usa la stessa integrazione wgpu/egui dell'app; legge i pixel a destra e sinistra di due superfici inclinate, invertendo l'ordine di disegno, e verifica la vista dopo rotazione e ridimensionamento. Il test desktop esercita i controlli in egui e verifica che gli estremi dei percorsi coincidano con quelli usati dall'export. Linux: adapter Mesa llvmpipe (Cpu, GL), non una GPU fisica. Resta da verificare su acceleratore fisico con finestra interattiva (Linux/Windows/macOS).

Per richiedere che il test offscreen venga effettivamente eseguito anche su una macchina senza display:
```sh
EGL_PLATFORM=surfaceless ORCA_REQUIRE_WGPU_TEST=1 cargo test --manifest-path app/Cargo.toml --locked -- --nocapture
```

## Poligoni concavi, fori angolati e isole
Con OrcaSlicer v2.5.4, altezza ordinaria/iniziale 0,20 mm e larghezza esterna 0,40 mm, i due STL originali `concave-l.stl` e `diamond-hole.stl` producono ciascuno 10 strati e un ingombro esterno 7,60 × 7,60 mm in entrambe le versioni. Non è un confronto di tutti i percorsi o delle quantità estruse. `scripts/check_polygon_export.py` verifica il G-code Rust reale: 240 estrusioni per la L e 380 per il foro; nessuna entra nella rientranza o nel foro. I test Rust verificano inoltre un'isola di materiale dentro il foro e il rifiuto di un componente isolato troppo sottile.
