# Verifica del motore di slicing

## Riproduzione

Linux x86_64, AMD EPYC 9V74 con 5 CPU virtuali, Rust 1.91.1, Python 3.12. Eseguire dalla radice del progetto. Il confronto richiede un eseguibile locale della CLI ufficiale OrcaSlicer v2.5.4. Il core e il desktop funzionano senza OrcaSlicer.

```sh
for manifest in Cargo.toml app/Cargo.toml; do
  cargo fmt --manifest-path "$manifest" --check
  cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
  cargo test --locked --manifest-path "$manifest"
done
cargo build --manifest-path app/Cargo.toml --locked
python3 scripts/fixtures.py fixtures
cargo build --release --locked --examples
python3 -B scripts/reference_suite.py /percorso/OrcaSlicer
python3 -B scripts/wall_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/taper_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/short_wall_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/scarf_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/material_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/material_benchmark.py /percorso/OrcaSlicer --models --strict --repeats 3
python3 -B scripts/concave_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/shoulder_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/shoulder_benchmark.py /percorso/OrcaSlicer --stem --strict --repeats 3
python3 -B scripts/shoulder_benchmark.py /percorso/OrcaSlicer --arms --strict --repeats 3
python3 -B scripts/shoulder_benchmark.py /percorso/OrcaSlicer --arms --angle 45 --strict --repeats 3
python3 -B scripts/concave_clearance.py
python3 -B scripts/concave_clearance.py --arms
python3 -B scripts/contour_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv main-final.csv
python3 -B scripts/contour_benchmark.py /percorso/OrcaSlicer --strict --extra --repeats 3 --csv extra-final.csv
python3 -B scripts/curl_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv squares.csv --layers squares.json
python3 -B scripts/curl_benchmark.py /percorso/OrcaSlicer --strict --facets --repeats 3 --csv curved.csv --layers curved.json
python3 -B scripts/rate_benchmark.py /percorso/OrcaSlicer --repeats 3
python3 -B scripts/rate_benchmark.py /percorso/OrcaSlicer --models
python3 -B scripts/temperature_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/temperature_benchmark.py /percorso/OrcaSlicer --models --strict --repeats 3
python3 -B scripts/cooling_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/cooling_benchmark.py /percorso/OrcaSlicer --models
python3 -B scripts/fan_timing_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/fan_timing_benchmark.py /percorso/OrcaSlicer --models
python3 -B scripts/flow_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/flow_benchmark.py /percorso/OrcaSlicer --models
python3 -B scripts/bead_count_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/corner_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/corner_clearance.py
python3 -B scripts/dynamics_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/dynamics_benchmark.py /percorso/OrcaSlicer --models --strict --repeats 3
python3 -B scripts/arc_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/arc_benchmark.py /percorso/OrcaSlicer --sweep --strict
python3 -B scripts/vase_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/seam_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/seam_benchmark.py /percorso/OrcaSlicer --centered --strict
python3 -B scripts/classic_seam_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/facet_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/facet_benchmark.py /percorso/OrcaSlicer --original --strict
python3 -B scripts/surface_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/rotation_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/orientation_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv orientation.csv
python3 -B scripts/precise_seam_benchmark.py /percorso/OrcaSlicer --strict --repeats 4 --csv precise.csv
python3 -B scripts/seam_zone_benchmark.py /percorso/OrcaSlicer --require-eligible --csv axis.csv
python3 -B scripts/seam_zone_benchmark.py /percorso/OrcaSlicer --rotated --require-eligible --csv rotated.csv
python3 -B scripts/seam_zone_benchmark.py /percorso/OrcaSlicer --random --strict --csv random.csv
python3 -B scripts/seam_zone_benchmark.py /percorso/OrcaSlicer --random --rotated --strict --csv turn.csv
python3 -B scripts/paint_benchmark.py /percorso/OrcaSlicer --csv paint.csv
python3 -B scripts/paint_benchmark.py /percorso/OrcaSlicer --rotated --csv paint-rotated.csv
python3 -B scripts/paint_benchmark.py /percorso/OrcaSlicer --random --strict --csv paint-random.csv
python3 -B scripts/paint_benchmark.py /percorso/OrcaSlicer --random --rotated --strict --csv paint-turn.csv
python3 -B scripts/frame_seam_benchmark.py /percorso/OrcaSlicer --strict --repeats 7 --csv frame-paint.csv
python3 -B scripts/frame_seam_benchmark.py /percorso/OrcaSlicer --repeats 3 --group sweep --csv frame-sweep.csv
python3 -B scripts/frame_seam_benchmark.py /percorso/OrcaSlicer --repeats 3 --group sizes --csv frame-sizes.csv
python3 -B scripts/frame_seam_benchmark.py /percorso/OrcaSlicer --repeats 5 --group aspect --csv frame-aspect.csv
python3 -B scripts/seam_stability.py /percorso/OrcaSlicer --csv stabilita.csv
python3 -B scripts/fillet_benchmark.py /percorso/OrcaSlicer --strict --csv fillet.csv
python3 -B scripts/benchmark.py --seams /percorso/bench-precedente target/release/examples/bench
python3 -B scripts/paint_timing.py /percorso/OrcaSlicer
python3 -B scripts/paint_timing.py /percorso/OrcaSlicer --split --strict
for group in strokes patches encoding boxes faces combined; do
  python3 -B scripts/threemf_benchmark.py /percorso/OrcaSlicer --group "$group" --csv "3mf-$group.csv"
done
python3 -B scripts/threemf_timing.py /percorso/OrcaSlicer
for group in strokes patches encoding boxes faces combined; do
  python3 -B scripts/threemf_benchmark.py /percorso/OrcaSlicer --rust-export --group "$group" --csv "export-$group.csv"
done
python3 -B scripts/placed_wall_benchmark.py /percorso/OrcaSlicer --rust-export --strict --csv export-walls.csv
python3 -B scripts/threemf_export_benchmark.py /percorso/OrcaSlicer --timing --csv export-poses.csv
for group in strokes patches encoding; do
  python3 -B scripts/split_paint_benchmark.py /percorso/OrcaSlicer --group "$group" --csv "$group.csv"
  python3 -B scripts/split_paint_benchmark.py /percorso/OrcaSlicer --group "$group" --rotated --csv "$group-rotated.csv"
done
for mode in aligned_back nearest back; do
  python3 -B scripts/split_paint_benchmark.py /percorso/OrcaSlicer --position "$mode" --csv "strokes-$mode.csv"
done
python3 -B scripts/taper_benchmark.py /percorso/OrcaSlicer --paint --strict
python3 -B scripts/placed_wall_benchmark.py /percorso/OrcaSlicer --strict --csv placed.csv
python3 -B scripts/placed_wall_benchmark.py /percorso/OrcaSlicer --rectangles --csv rectangles.csv
python3 -B scripts/infill_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/infill_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/infill_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/infill_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --rings
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --smooth --strict
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --smooth --anchors
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --smooth --shapes
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --smooth --voids
python3 -B scripts/multiline_benchmark.py /percorso/OrcaSlicer --smooth --timings
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer --groups
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/lightning_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --depth
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --shapes --strict
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/octree_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/crosshatch_frame_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/crosshatch_frame_benchmark.py /percorso/OrcaSlicer --span 1.9 --strict --repeats 3
python3 -B scripts/crosshatch_frame_benchmark.py /percorso/OrcaSlicer --extended
python3 -B scripts/crosshatch_frame_benchmark.py /percorso/OrcaSlicer --spans
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/crosshatch_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/zigzag_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/honeycomb_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer --settings
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer --depth
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/adaptive_density_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/tpms_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/tpms_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/tpms_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/tpms_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/tpms_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer --shells --strict
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer --surfaces --strict
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer --interactions
python3 -B scripts/separated_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --centers
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --anchors
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --voids
python3 -B scripts/plane_benchmark.py /percorso/OrcaSlicer --timings
python3 -B scripts/combined_infill_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/combined_infill_benchmark.py /percorso/OrcaSlicer --shapes
python3 -B scripts/vertical_shell_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/vertical_shell_benchmark.py /percorso/OrcaSlicer --models --strict --repeats 3
python3 -B scripts/solid_layer_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/solid_layer_benchmark.py /percorso/OrcaSlicer --models --repeats 3
python3 -B scripts/solid_layer_benchmark.py /percorso/OrcaSlicer --steps --strict --repeats 3
python3 -B scripts/internal_bridge_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/internal_bridge_benchmark.py /percorso/OrcaSlicer --strict --ledges
python3 -B scripts/anchor_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/pocket_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/pocket_benchmark.py /percorso/OrcaSlicer --combined
python3 -B scripts/top_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/fuzzy_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/frame_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/bridge_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/extra_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/conical_benchmark.py /percorso/OrcaSlicer --sweep
python3 -B scripts/tilt_benchmark.py /percorso/OrcaSlicer --strict detailed --csv tilt-normal.csv
python3 -B scripts/tilt_benchmark.py /percorso/OrcaSlicer --sweep --strict detailed --csv tilt-grid.csv
python3 -B scripts/tilt_benchmark.py /percorso/OrcaSlicer --trees --strict presence --csv tilt-tree.csv
python3 -B scripts/support_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/grid_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/grid_benchmark.py /percorso/OrcaSlicer --angles
python3 -B scripts/grid_benchmark.py /percorso/OrcaSlicer --walls
python3 -B scripts/bridge_support_benchmark.py /percorso/OrcaSlicer --sweep
python3 -B scripts/tree_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/branch_benchmark.py /percorso/OrcaSlicer --strict --csv branches.csv
python3 -B scripts/branch_clearance.py
RAYON_NUM_THREADS=2 python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --repeats 9 --csv tempi.csv
python3 -B scripts/critical_tree_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/critical_tree_benchmark.py /percorso/OrcaSlicer --tips
python3 -B scripts/critical_tree_benchmark.py /percorso/OrcaSlicer --bridges
python3 -B scripts/critical_tree_benchmark.py /percorso/OrcaSlicer --rotated
python3 -B scripts/ironing_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/raft_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/adhesion_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/dimension_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/polyhole_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/mode_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/travel_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/order_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/detour_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/wipe_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/frame_wipe_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/frame_wipe_benchmark.py /percorso/OrcaSlicer --sweep --repeats 3
python3 -B scripts/frame_wipe_benchmark.py /percorso/OrcaSlicer --dense
python3 -B scripts/bore_benchmark.py /percorso/OrcaSlicer --strict --repeats 3
python3 -B scripts/bore_benchmark.py /percorso/OrcaSlicer --transitions --strict
python3 -B scripts/frame_infill_benchmark.py /percorso/OrcaSlicer --sweep --strict --repeats 3
python3 -B scripts/sparse_route_benchmark.py /percorso/OrcaSlicer --repeats 3
python3 -B scripts/sparse_route_benchmark.py /percorso/OrcaSlicer --sweep --repeats 3
python3 -B scripts/sparse_route_benchmark.py /percorso/OrcaSlicer --models --repeats 3
python3 -B scripts/loop_wipe_benchmark.py /percorso/OrcaSlicer
python3 scripts/benchmark.py
```

Sono passati 462 test del core e 43 del desktop, inclusa la tessellazione egui senza display. Non sono stati verificati GPU interattiva, Windows, macOS o stampa fisica.

## Confronto con OrcaSlicer

AppImage ufficiale Linux Ubuntu 24.04 x86_64 verificata con SHA-256 `aea86c5739040cec064a9e39b60ed3ac2eaa9e8955d2f5a72a2dc021cb91f594`. Impostazioni in `scripts/reference_suite.py`. Strati da 0,20 mm, linee da 0,40 mm, generatore Classic, direzione iniziale 0°, compensazione del piede d'elefante e archi disattivati. Risoluzione Orca fissata a 0,001 mm. Con il valore predefinito di 0,01 mm la semplificazione del cilindro da 128 lati produceva una differenza di diametro di circa 0,020 mm.

Superati 11 confronti per un totale di 820 strati. Il parser verifica conteggio, quote Z e dimensioni XY dell'inviluppo delle pareti esterne su ogni strato, con tolleranza XY di 0,01 mm. La differenza massima osservata è circa 0,0005 mm. Per foro, isole, staffa concava e isola annidata controlla l'intero segmento di ogni estrusione contro le zone escluse. Le due prove con due pareti e densità 20% verificano anche pareti interne e presenza del riempimento sparso negli strati da 4 a 17. Il caso da 153.856 triangoli genera lo stesso G-code con uno e più thread Rayon.

Lunghezze XY in mm. Ogni coppia riporta Rust / Orca. Lo spostamento iniziale da origini differenti è escluso. Il confronto delle lunghezze è diagnostico e non richiede percorsi identici.

| Caso | Strati | Estrusione | Spostamenti |
|---|---:|---:|---:|
| Cubo | 10 | 1777,3 / 1777,1 | 75,8 / 75,8 |
| Foro | 10 | 1240,3 / 1266,9 | 213,6 / 262,2 |
| Cilindro | 10 | 5584,4 / 5645,4 | 211,4 / 240,8 |
| Staffa | 10 | 3184,9 / 3184,9 | 261,6 / 196,2 |
| Isole | 10 | 3554,6 / 3554,2 | 210,7 / 320,3 |
| Isola annidata | 10 | 6946,1 / 6704,6 | 477,8 / 1177,9 |
| Pendenza | 20 | 5651,8 / 5651,4 | 264,4 / 264,4 |
| Cilindro dettagliato | 300 | 166947,1 / 168966,3 | 5960,2 / 7222,9 |
| Cilindro denso | 400 | 222629,1 / 225518,3 | 8195,4 / 8385,6 |
| Griglia 20% | 20 | 24092,3 / 24091,9 | 1033,0 / 1121,6 |
| Rettilineo 20% | 20 | 24160,9 / 24160,5 | 939,2 / 941,7 |

In Classic con riempimento pieno, la visita completa di ogni isola porta gli spostamenti da 343,2 a 210,7 mm per due isole separate e da 397,2 a 477,8 mm per l'isola annidata. Sul modello annidato, mantenere le giunzioni nello stesso angolo per contorni concentrici limita il tragitto diretto fra le due pareti della cornice a circa 3,7 mm.

La cornice da 0,30 mm è un controllo separato. Entrambi i generatori Classic senza recupero rifiutano il modello. Entrambi i generatori adattivi producono dieci strati.

## Pareti, interstizi e giunzioni

`scripts/wall_benchmark.py` confronta 14 casi di dieci strati ciascuno, con tre ripetizioni per caso. Il profilo misto usa [walls.json](../examples/walls.json) sul cubo, sostituendo il generatore per la prova Classic. Gli altri casi usano i parametri della prova geometrica con il generatore indicato.

Ogni coppia riporta Rust / OrcaSlicer. Larghezza media ponderata per lunghezza, lunghezza XY totale del ruolo, somma delle estrusioni E positive su quei segmenti e tempo mediano della CLI. Per `slot` Classic si misura il solo interstizio. Per tutte le altre righe si misurano le pareti esterne.

| Modello | Generatore | Larghezza mm | Lunghezza mm | Filamento mm | CLI ms |
|---|---|---:|---:|---:|---:|
| cube | arachne | 0,4000/0,4000 | 303,60/303,60 | 9,0143/9,0143 | 3,52/209,57 |
| bracket | arachne | 0,4000/0,4000 | 542,86/542,86 | 16,1183/16,1183 | 3,94/193,45 |
| thin-wall | arachne | 0,3829/0,3829 | 305,75/306,81 | 8,6440/8,6737 | 15,90/202,19 |
| rib | arachne | 0,3829/0,3829 | 147,00/147,00 | 4,1559/4,1559 | 2,25/171,32 |
| medium | arachne | 0,4571/0,4571 | 145,00/145,00 | 4,9934/4,9934 | 2,63/161,44 |
| split | arachne | 0,3500/0,3500 | 299,60/299,60 | 7,6499/7,6499 | 2,37/207,87 |
| taper | arachne | 0,4808/0,4808 | 146,12/146,13 | 5,3207/5,3207 | 2,06/219,99 |
| fin | arachne | 0,3964/0,3965 | 384,10/384,15 | 11,2901/11,2937 | 7,04/196,66 |
| transition | arachne | 0,4837/0,4837 | 244,49/244,48 | 8,9611/8,9603 | 3,08/209,54 |
| slot | arachne | 0,5500/0,5500 | 299,60/299,60 | 12,6323/12,6323 | 2,13/157,83 |
| slot | classic | 0,3429/0,3429 | 142,00/142,00 | 3,5422/3,5422 | 2,35/179,72 |
| hole | arachne | 0,4000/0,4000 | 476,25/476,25 | 14,1405/14,1405 | 14,17/257,45 |
| profile | arachne | 0,4557/0,4557 | 301,36/301,36 | 10,3434/10,3433 | 3,70/209,12 |
| profile | classic | 0,4557/0,4557 | 301,36/301,36 | 10,3434/10,3434 | 4,47/209,86 |

Tutti i casi superano i controlli per strato. Le quote Z devono concordare entro 0,00001 mm. Larghezza media, lunghezza e consumo di filamento del ruolo scelto hanno una tolleranza del 2,5% rispetto al riferimento. Per `taper` e `transition` sono richieste almeno tre larghezze in Rust. Con un solo giro di parete, su `transition` lo scarto di filamento delle pareti esterne scende da 1,27% a 0,01% circa. Su `slot` il percorso Classic passa da 139 a 142 mm, come nel riferimento. La cornice da 0,30 mm mostra ancora uno scarto di circa 0,34% sul filamento. Il profilo misto controlla anche la presenza delle pareti interne, la loro larghezza entro 0,002 mm e la loro lunghezza entro 0,02 mm.

Il controllo dell'inviluppo XY entro 0,011 mm riguarda cubo, staffa, cornice, nervature da 0,30, 0,50 e 0,70 mm, striscia, foro e profilo misto. Per cubo e staffa si verifica anche la posizione della prima giunzione allineata rispetto al centro dell'inviluppo, entro 0,20 mm. I test Rust verificano separatamente il calcolo di E, l'esclusione del foro, il raccordo della nervatura, l'ordine delle pareti e la ripetibilità delle giunzioni casuali.

I tempi CLI comprendono avvio, caricamento e scrittura. OrcaSlicer esegue ulteriori operazioni, incluse le statistiche di stampa. Queste misure non isolano la velocità dei due algoritmi. Gli scarti sulle linee e sui viaggi rimangono significativi e il confronto non misura la qualità fisica dei pezzi.

### Nervature rastremate

[La prova](../scripts/taper_benchmark.py) genera 41 nervature, ciascuna alta 2 mm. Usa due giri di parete salvo il caso `one-loop`, un ugello da 0,4 mm, strati da 0,2 mm e nessuna compensazione di ritiro. Varia le larghezze alle estremità da 0,20 a 1,75 mm, la lunghezza, l’orientamento, l’inclinazione dell’asse, il minimo del cordone, la precisione della parete esterna e la lunghezza della transizione. In `mixed` la larghezza iniziale è esplicitamente 0,4 mm e le successive sono 0,45 mm all’esterno e 0,42 mm all’interno.

Per ogni strato lo script interseca le deposizioni con 19 sezioni trasversali dal 5% al 95% della lunghezza nominale. Confronta i cordoni per ruolo e larghezza, indipendentemente dal verso di stampa. Un caso supera `--strict` se tutte le 190 sezioni coincidono entro 0,01 mm in larghezza, lo scarto di filamento è al massimo l’1% e la somma degli scarti assoluti per ruolo resta entro il 2% del consumo di riferimento. Per confrontare con la versione precedente, aggiungere `--baseline /percorso/inspect-precedente`.

| Confronto con OrcaSlicer 2.5.4 | Rust precedente | Rust attuale |
|---|---:|---:|
| Sezioni con lo stesso numero di cordoni e gli stessi ruoli | 5.650/7.790 | 7.790/7.790 |
| Sezioni che rispettano anche la tolleranza di larghezza | 2.762/7.790 | 7.790/7.790 |
| Mediana dello scarto di filamento | 4,7642% | 0,0004% |
| Mediana della somma degli scarti per ruolo | 22,3656% | 0,0005% |
| Casi entro tutte le soglie | 1/41 | 41/41 |

La mediana dei tempi CLI, tre esecuzioni per caso, è 2,26 ms prima e 2,10 ms dopo la modifica, contro 193,63 ms per OrcaSlicer. Include l’avvio e l’esportazione. Il confronto non impone lo stesso ordine dei percorsi, le stesse giunzioni o la stessa forma dei raccordi fra le sezioni campionate.

Per misurare la sola preparazione del lavoro Rust si usa `RAYON_NUM_THREADS=1 target/release/examples/bench fixtures/transition.stl walls 2000`. La prova parte dalla mesh già caricata, richiede due giri con le altre impostazioni predefinite e termina prima della generazione del G-code. Su una CPU logica fissa si alternano le due versioni per dieci serie, scartando la prima. Mediane in microsecondi per lavoro, prima / dopo.

| STL | µs prima / dopo |
|---|---:|
| transition | 112,82 / 17,71 |
| cube | 28,16 / 28,7 |
| rib | 25,78 / 25,77 |
| taper | 36,61 / 37,31 |
| fin | 234,49 / 224,86 |

Il vantaggio su `transition` deriva dal calcolo diretto della bisettrice per una sezione che passa da uno a tre cordoni. `taper` resta a un solo cordone. Con un solo giro su `transition` il calcolo diretto lascia una piccola zona di riempimento presso il lato largo. I tempi della tabella precedente riguardano il caso a due giri.

### Nervature corte

[La prova](../scripts/short_wall_benchmark.py) affetta `short-ribs.stl` con una parete, senza riempimento o superfici solide. Accanto a un blocco di riferimento ci sono nove nervature larghe 0,30 mm. Le linee centrali misurano da 0,10 a 2,40 mm. Per ciascuno dei dieci strati si confrontano la posizione rispetto al blocco, la lunghezza, la larghezza e il filamento estruso per ciascuna nervatura. Le tolleranze sono 0,002 mm per posizione e lunghezza, 0,001 mm per larghezza e 0,000021 mm per filamento.

Valori Rust / OrcaSlicer. I conteggi sono per singolo strato. Le due colonne finali sommano solo le nervature sui dieci strati.

| `min_length_factor` | Primo | Intermedio | Ultimo | Percorso mm | Filamento mm |
|---|---:|---:|---:|---:|---:|
| 0 | 9/9 | 9/9 | 9/9 | 65,80010/65,80000 | 1,86024/1,86040 |
| 0,5 | 9/9 | 9/9 | 9/9 | 65,80010/65,80000 | 1,86024/1,86040 |
| 1 | 9/9 | 8/8 | 9/9 | 65,00010/65,00000 | 1,83763/1,83776 |
| 2 | 9/9 | 6/6 | 9/9 | 61,56011/61,56000 | 1,74037/1,74048 |
| 4 | 9/9 | 4/4 | 9/9 | 55,56007/55,56000 | 1,57074/1,57080 |
| 8 | 9/9 | 2/2 | 9/9 | 43,56005/43,56000 | 1,23149/1,23152 |
| 12 | 9/9 | 1/1 | 9/9 | 32,36004/32,36000 | 0,91485/0,91488 |
| 16 | 9/9 | 0/0 | 9/9 | 13,16002/13,16000 | 0,37205/0,37208 |
| 25 | 9/9 | 0/0 | 9/9 | 13,16002/13,16000 | 0,37205/0,37208 |

Le due implementazioni selezionano le stesse nervature sui 90 strati confrontati. Con passo 0,34 mm e fattore 2 la soglia è 0,68 mm. Una linea lunga 0,36 mm supera la soglia perché il filtro include anche i 0,36 mm fra gli estremi. In stampa simulata compare una sola passata da 0,36 mm. La mediana dei tempi CLI sui nove profili è 4,17/183,92 ms con avvio e I/O.

## Visibilità e allineamento delle giunzioni

[Il confronto](../scripts/seam_benchmark.py) usa [seams.json](../examples/seams.json) con ugello da 0,4 mm, strati da 0,2 mm e spazio di chiusura nullo. Confronta `aligned`, `aligned_back`, `back` e `nearest` su otto modelli, poi aggiunge due prove di sfalsamento con tre pareti. In totale sono 68 combinazioni tra Arachne e Classic. L’opzione `--baseline /percorso/inspect-precedente` ripete ogni prova con un altro eseguibile Rust. Qui la versione di confronto include già l’allineamento con spline cubiche, prima delle modifiche al calcolo degli angoli Classic e alla visibilità su fori e pareti inclinate.

Per ogni anello si misura la distanza XY tra i punti iniziali del primo segmento estruso, dopo una sola traslazione per modello rispetto al centro dell’ingombro globale delle pareti esterne. Si controllano anche quote Z, chiusura dei percorsi, numero di anelli e corrispondenza degli ingombri per ruolo. La soglia di 0,4 mm equivale a un diametro di ugello. Ogni inizio pesa allo stesso modo.

| Posizione STL | Generatore | Entro 0,4 mm prima | Entro 0,4 mm ora | Errore medio prima / ora (mm) |
|---|---|---:|---:|---:|
| Originale | Arachne | 894/984 | 944/984 | 0,828 / 0,467 |
| Originale | Classic | 854/984 | 944/984 | 1,218 / 0,445 |
| Centrata | Arachne | 934/984 | 984/984 | 0,378 / 0,017 |
| Centrata | Classic | 894/984 | 984/984 | 0,770 / 0,000 |

Nella serie storica gli inizi entro la soglia passano da 1748 a 1888 su 1968. I due generatori ora concordano sull’angolo posteriore di `slope` con `aligned_back` e su tutte le giunzioni di `hole` entro il diametro dell’ugello. Le 80 differenze residue riguardano `fluted` con `nearest`. Rust conserva il centro del modello a (15, 15) mm mentre la CLI di OrcaSlicer lo sposta a (100, 100) mm. Il primo spostamento parte dall’origine e condiziona gli strati successivi. La traslazione dei percorsi dopo il calcolo non elimina questo effetto.

Con `--centered` lo script trasla i vertici dello stesso STL binario a (100, 100) mm prima di consegnarlo ai due programmi e verifica che gli ingombri siano centrati entro 0,01 mm. Gli inizi entro la soglia passano da 1828 a 1968 su 1968. La modalità `--strict` impone la soglia di 0,4 mm su ogni inizio, salvo `fluted` con `nearest` nella serie storica. Impone inoltre un salto massimo di 0,25 mm tra strati sulla colonna nelle tre modalità con allineamento. I valori in tabella sono arrotondati al millesimo di millimetro.

### Colonna scanalata

[La prova dedicata](../scripts/facet_benchmark.py) usa `fluted-centered.stl` generato direttamente a (100, 100) mm. L’arrotondamento dei vertici STL a 32 bit può produrre leggere differenze rispetto alla traslazione di un file già salvato. L’opzione `--original` riproduce il caso storico.

| Generatore | Modalità | Inizi entro 0,4 mm prima → ora | Scarto massimo ora (mm) | Movimenti parete Rust / Orca | CLI prima / ora / Orca (ms) |
|---|---|---:|---:|---:|---:|
| Arachne | `back` | 40/40 → 40/40 | 0,0022 | 1959/1960 | 146,26 / 145,19 / 220,27 |
| Arachne | `aligned_back` | 40/40 → 40/40 | 0,0021 | 1959/1960 | 320,74 / 205,56 / 309,91 |
| Arachne | `aligned` | 40/40 → 40/40 | 0,0023 | 1959/1960 | 230,69 / 218,66 / 358,30 |
| Arachne | `nearest` | 40/40 → 40/40 | 0,0087 | 1920/1920 | 217,61 / 203,31 / 326,59 |
| Classic | `back` | 40/40 → 40/40 | 0,0006 | 3495/3495 | 74,60 / 71,91 / 182,49 |
| Classic | `aligned_back` | 40/40 → 40/40 | 0,0007 | 3496/3496 | 165,32 / 134,91 / 299,38 |
| Classic | `aligned` | 0/40 → 40/40 | 0,0007 | 3496/3496 | 152,74 / 138,13 / 378,44 |
| Classic | `nearest` | 40/40 → 40/40 | 0,0006 | 3456/3456 | 165,26 / 132,79 / 542,51 |

Tutti i 320 inizi della colonna centrata sono entro 0,01 mm. In Classic con `aligned` lo scarto massimo scende da 10,3967 a 0,0007 mm. Il salto massimo fra strati è 0,1149 mm contro 0,1150 mm in OrcaSlicer. In Arachne il conteggio coincide su 39 strati su 40 nelle tre modalità con allineamento, con un movimento in meno quando la giunzione coincide con un vertice.

Lo scarto di contorno misura in entrambe le direzioni la distanza da ogni vertice e punto medio al segmento finito più vicino. Il massimo in Arachne è 0,00168 mm e l’errore relativo massimo sul filamento per strato è 0,0096%. In Classic sono rispettivamente 0,00069 mm e 0,0008%. Il controllo `--strict` ammette 0,025 mm sul contorno, 0,5% sul filamento e due movimenti di differenza sull’intero modello. Impone inoltre 0,25 mm sul salto fra strati salvo `nearest`, e 0,025 mm sulla posizione della giunzione per tutte le modalità tranne `nearest` con `--original`.

### Variazioni geometriche in Classic

[La prova parametrica](../scripts/classic_seam_benchmark.py) varia un parametro per volta rispetto alla colonna di raggio 6 mm con 48 facce e torsione di 0,045 radianti ogni 0,5 mm. Le 48 geometrie comprendono 20 rotazioni iniziali da 0° a 38°, nove raggi fra 5 e 8 mm, nove conteggi da 36 a 56 facce e dieci torsioni fra −0,05 e 0,06 radianti ogni 0,5 mm. Il caso iniziale è comune alla prova precedente. I totali delle tre prove restano separati.

Con `aligned` gli inizi entro 0,025 mm passano da 680 a 1920 su 1920. Tutte le 48 varianti rispettano anche i limiti di 0,25 mm sul salto e 0,5% sul filamento della parete esterna per strato. Lo scarto XY massimo è 0,0007 mm e l’errore massimo sul filamento è 0,001%.

I tempi CLI della colonna e della serie storica sono mediane di tre esecuzioni con avvio ed esportazione. La mediana dei 68 casi storici passa da 2,62 a 3,36 ms contro 187,45 ms in OrcaSlicer. Il campionamento aggiuntivo ha un costo. Su `hole` con Arachne e `aligned` si passa da 3,08 a 8,55 ms. Le due applicazioni svolgono operazioni diverse. Le prove misurano la geometria simulata. La qualità delle superfici stampate richiede una verifica fisica.

## Ritiro e consumo di materiale

[Il confronto](../scripts/material_benchmark.py) parte da [material.json](../examples/material.json). Il primo gruppo varia separatamente le percentuali residue XY e Z fra 50 e 150 sul cubo da 8 × 8 × 2 mm. Include anche diametro, densità, costo, quattro coefficienti per pellet, quota Z fissa, Classic e brim. Il secondo gruppo mantiene il profilo al 96% in XY e al 95% in Z su 15 geometrie. Si confrontano i percorsi lineari di un singolo estrusore senza retrazione.

Per i pellet la [GUI di OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/Tab.cpp#L2235) aggiorna il diametro usando [Preset.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.hpp#L436). La CLI da sola conserva il diametro specificato. Lo script passa alla CLI di riferimento il valore equivalente √(4/(π × coefficiente)). Il simulatore Rust lo ricava dal coefficiente anche in modalità CLI.

Per XY si corregge solo la traslazione che porta al punto (100, 100) il centro del file originale. Un nuovo centraggio dopo la scala nasconderebbe gli errori di posizione. Ogni riga termina con quattro segni, uno per ciascuna verifica.

| Verifica | Criterio | Cubo | Altri STL |
|---|---|---:|---:|
| XY | Estremi dei percorsi di parete su ogni strato entro 0,01 mm | 30/30 | 15/15 |
| Z | Stesso numero di strati e quote entro 0,00011 mm | 30/30 | 15/15 |
| E | Avanzamento sulle deposizioni entro l’1% e totale Rust ricalcolato dal file entro 0,0005 mm | 30/30 | 15/15 |
| Totali | Lunghezza, volume, peso e costo entro l’1% più 0,0051 nelle rispettive unità per l’arrotondamento a due decimali di OrcaSlicer | 30/30 | 15/15 |

- Lo scarto massimo sugli estremi XY è 0,0001 mm e sulle quote Z è 0,00005 mm. Il confronto degli estremi non misura la coincidenza di ogni singolo segmento.
- Sul cubo del profilo si ottengono 11 strati, 48,32219 / 48,32216 mm di avanzamento (Rust / OrcaSlicer) e 0,1441 g stimati. Lo scarto massimo di E sui 30 casi è 0,0122% con brim. La spaziatura del riempimento sparso resta quella dell’altezza nominale anche sugli ultimi cinque strati corretti, come in [Fill.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Fill/Fill.cpp#L1103). I ponti interni rettangolari al 100% paralleli agli assi partono a mezzo passo dalla griglia del modello.
- Su `transition` Rust passa da 11,33938 a 10,78012 mm contro 10,78007 mm nel riferimento. Lo scarto scende da 5,19% a 0,0004% grazie al [calcolo delle transizioni](#nervature-rastremate). Su `bracket` lo scarto scende da 1,3210% a 0,0033% dopo la modifica del [riempimento delle sezioni concave](#sezioni-a-l-e-a-t).
- Sulla nervatura da 0,30 mm di `fin` il residuo dell’offset poteva collassare in bordi sovrapposti sulla griglia intera. Prima della pulizia, 50 esecuzioni release hanno prodotto tre file diversi e alcune hanno perso la nervatura sugli ultimi cinque strati. Dopo la pulizia si ottiene un unico file identico in 100 esecuzioni debug e 100 release. Sul settimo strato i due programmi usano una linea larga 0,378854 mm. Lo scarto di E dell’intero modello è 0,0066%.
- Mediana dei tempi CLI, tre esecuzioni per profilo. Cubo 2,98 / 174,20 ms, altri modelli 4,01 / 187,12 ms. Includono avvio ed esportazione. OrcaSlicer svolge operazioni aggiuntive, fra cui la produzione delle statistiche su disco. Questi tempi non isolano la velocità del motore.

## Sezioni a L e a T

[Il confronto](../scripts/concave_benchmark.py) genera prismi di 14 × 14 × 2 mm. Per ciascuna forma prova nove larghezze dei bracci tra 3 e 7 mm, le quattro direzioni ortogonali, da una a tre pareti, Classic, Arachne, il rilevamento dei tratti stretti disattivato e il ritiro del profilo [material.json](../examples/material.json). Il caso di base usa Arachne, due pareti e nessun ritiro. Per includere la versione precedente si aggiunge `--baseline /percorso/inspect-precedente`.

Per ogni faccia esposta si misurano le intersezioni dei percorsi con tre sezioni perpendicolari alle righe, a 1,5, 7 e 11,7 mm dal bordo iniziale del modello prima del ritiro. Si corregge la traslazione della CLI, mantenendo la scala. Ogni incrocio deve avere un solo corrispondente a meno di 0,02 mm di distanza, con una differenza di larghezza inferiore a 0,01 mm. Il denominatore somma il maggiore dei due conteggi di ciascun caso, per includere anche le righe in eccesso. Si richiedono inoltre lo stesso numero di strati, uno scarto totale di E entro l’1% e la somma degli scarti assoluti per strato e ruolo entro il 2% del consumo di riferimento.

| Confronto con OrcaSlicer 2.5.4 | Prima dei raccordi | Con raccordi e bracci | Con recupero delle strisce |
|---|---:|---:|---:|
| Incroci entro entrambe le tolleranze | 3.707/3.762 | 3.725/3.725 | 3.725/3.725 |
| Mediana dello scarto totale di E | 1,3140% | 0,1082% | 0,0158% |
| Mediana della somma degli scarti per strato e ruolo | 1,8923% | 0,1176% | 0,0393% |
| Casi entro tutte le soglie | 2/34 | 33/34 | 34/34 |

Sulla staffa a L da 5 mm con ritiro, il primo strato passa da undici a dieci righe lunghe sul fondo. Sul secondo strato cinque anelli concentrici sostituiscono le passate corte sul braccio orizzontale. Il consumo per gli undici strati è 87,58599 mm prima della modifica, 86,44687 mm dopo e 86,44403 mm in OrcaSlicer. I percorsi di viaggio possono differire. Sul caso Classic a densità piena della tabella iniziale, ad esempio, gli spostamenti di Rust sono più lunghi di 65,4 mm.

Sul caso `L-3`, il terzo e il nono strato ricevono una linea da circa 10,2 mm larga 0,383 mm accanto al braccio verticale. Lo scarto assoluto di filamento scende dall’1,0813% allo 0,0031%. La corrispondenza delle sezioni campionate non assicura percorsi identici né verifica il pezzo stampato.

La mediana dei tempi CLI, tre esecuzioni per caso, è 4,22 ms prima del recupero delle strisce e 4,47 ms dopo, contro 195,47 ms per OrcaSlicer. I tempi includono avvio ed esportazione e i due programmi svolgono quantità di lavoro diverse.

[Il controllo delle zone escluse](../scripts/concave_clearance.py) usa soltanto Rust, con direzioni di riempimento di 0°, 17°, 30°, 45°, 73°, 90°, 125° e 155° alle due precisioni di esportazione. Verifica gli interi segmenti dopo l’arrotondamento delle coordinate. Su 288 lavori, 216.740 segmenti hanno lunghezza positiva e restano nel materiale. La misura riguarda le linee centrali.

### Strisce lungo le spalle

[La prova](../scripts/shoulder_benchmark.py) confronta le versioni successive del motore Rust con la CLI ufficiale 2.5.4. Usa lo stesso profilo di base del confronto sulle sezioni a L e a T. Per ciascuna forma la larghezza dei bracci varia da 2,80 a 5,35 mm a intervalli di 0,05 mm.

Sul terzo e sul nono strato il programma cerca le linee di solido interno che attraversano la mezzeria di ciascuna spalla con la punta esterna libera. Per essere libera, la punta deve comparire una volta sola fra gli estremi dei segmenti di solido interno dello strato. Questo esclude anche gli anelli chiusi che iniziano proprio sulla punta. Per ogni spalla e strato confronta il numero, la posizione Y, la larghezza e la lunghezza del tratto principale. Le tolleranze sono rispettivamente 0,01 mm, 0,005 mm e 0,1 mm sulle tre misure geometriche. Un caso senza linee su entrambi i programmi supera la prova. Il consumo di filamento viene misurato separatamente sull’intero lavoro.

| Confronto con OrcaSlicer 2.5.4 | Prima del recupero | Con recupero | Con bracci da una a tre passate |
|---|---:|---:|---:|
| Casi entro le soglie geometriche | 50/104 | 102/104 | 104/104 |
| Linee corrispondenti | 0/158 | 152/158 | 158/158 |
| Mediana dello scarto totale di E | 0,4363% | 0,0327% | 0,0327% |

Fra le 158 linee abbinate lo scarto massimo misurato è 0,0005 mm in Y, 0,0005 mm in larghezza e 0,0548 mm in lunghezza. I due casi recuperati hanno bracci da 2,80 mm. Prima della modifica allo stelo, lo scarto di filamento superava l’1% su cinque sezioni a T fra 3,20 e 3,45 mm per differenze sugli strati con scansione perpendicolare. Ora tutti i 104 casi superano sia la verifica geometrica sia quella del consumo, con mediana dello scarto di E dello 0,0298% e massimo dello 0,2580%. L’opzione `--strict` impone il limite dell’1% su ciascun lavoro in tutte e tre le modalità della prova.

### Righe lungo lo stelo della T

Con `--stem` si usano le 52 sezioni a T della prova sulle spalle. Una linea orizzontale a 9 mm dal bordo inferiore nel piano XY attraversa lo stelo sul secondo e sull’ottavo strato. Si contano solo le passate di solido interno. Sull’ottavo strato può esserci un ponte. Per ogni strato devono coincidere il numero di passate, la posizione X entro 0,01 mm e la larghezza entro 0,005 mm. Gli scarti massimi si riferiscono alle passate abbinate. Le passate in eccesso o mancanti fanno fallire il caso.

| Confronto con OrcaSlicer 2.5.4 | Prima | Con raccordi campionati e recupero dei residui |
|---|---:|---:|
| Casi entro le soglie geometriche | 37/52 | 52/52 |
| Passate corrispondenti | 297/414 | 414/414 |
| Scarto massimo di posizione | 0,3517 mm | 0,0031 mm |
| Scarto massimo di larghezza | 0,0274 mm | 0,0004 mm |
| Mediana dello scarto totale di E | 0,0764% | 0,0399% |
| Scarto massimo di E | 1,6573% | 0,2580% |
| Lavori con E entro l’1% | 47/52 | 52/52 |

Sulla T da 3,20 mm il recupero dei residui accanto ai raccordi aumenta da quattro a cinque le passate lunghe del secondo strato. Il consumo totale sui dieci strati passa da 56,34249 a 57,23205 mm, contro 57,28837 mm in OrcaSlicer. Sulla T da 3,45 mm lo scarto scende dall’1,4074% allo 0,1214%. Su quella da 3,50 mm aumenta dallo 0,2173% allo 0,2205%.

Sulle 34 sezioni a L e a T del confronto più ampio restano entro soglia tutti i 3.725 incroci sulle facce. La mediana dello scarto totale di E aumenta dallo 0,0158% allo 0,0162%. Quella della somma degli scarti assoluti per strato e ruolo scende dallo 0,0393% allo 0,0331%.

Nella prova `--stem` la mediana dei tempi CLI su tre esecuzioni per caso è 4,42 ms prima, 4,49 ms dopo e 184,04 ms per OrcaSlicer. Questi tempi includono l’avvio e l’esportazione. Il lavoro svolto dai programmi è diverso e la misura non isola le prestazioni del motore.

### Bracci da una a tre passate

Con `--arms` la [stessa prova](../scripts/shoulder_benchmark.py) misura i percorsi a 2 mm da ciascuna estremità libera delle sezioni a L e a T, sugli strati 2, 3, 8 e 9. I bracci vanno da 1,90 a 2,80 mm a intervalli di 0,05 mm, con misure aggiuntive a 2,12, 2,13, 2,53, 2,54, 2,81, 2,82 e 2,83 mm. Per superare la prova devono coincidere il numero di incroci e la posizione di ciascun incrocio entro 0,01 mm, con larghezza entro 0,005 mm. Il denominatore include gli incroci extra. Il confronto usa la CLI ufficiale 2.5.4 e due versioni di Rust, prima e dopo l’adattamento della larghezza sui bracci interi.

| Direzione iniziale | Casi prima → dopo | Incroci prima → dopo | Mediana dello scarto totale di E prima → dopo |
|---|---:|---:|---:|
| 0° | 0/52 → 52/52 | 164/1.354 → 1.120/1.120 | 0,6844% → 0,1829% |
| 45° | 0/52 → 52/52 | 2/1.230 → 1.120/1.120 | 1,6482% → 0,1927% |

In entrambe le direzioni le posizioni coincidono a quattro decimali e lo scarto massimo di larghezza è 0,0027 mm. Sul braccio da 2,80 mm, due linee da 0,4 mm racchiudono una linea da circa 0,615 mm. Le connessioni all’incrocio sono diverse. Sulla L da 2,80 mm a 0° lo scarto assoluto di filamento scende dallo 0,9658% allo 0,0566%. Sulla T corrispondente passa dallo 0,1075% allo 0,2602% con 51,56930 mm prima, 51,37986 mm dopo e 51,51392 mm in OrcaSlicer.

Ripetendo la prova dopo la modifica allo stelo si ottengono ancora 1.120/1.120 incroci e 52/52 casi per ciascuna direzione. La mediana dello scarto di E è 0,1829% a 0° e 0,1905% a 45°.

La verifica con `concave_clearance.py --arms` aggiunge 416 lavori sulle stesse otto direzioni e due precisioni della prova più ampia. Tutti i 222.426 segmenti di estrusione rimangono nel materiale. Il controllo riguarda le linee centrali e non misura la sovrapposizione delle estrusioni.

Tempi mediani della CLI prima e dopo l’adattamento sui bracci interi, misurati prima della modifica allo stelo. Valori in millisecondi su tre esecuzioni consecutive per caso e per programma. Ogni esecuzione include avvio ed esportazione. OrcaSlicer esegue anche operazioni aggiuntive, fra cui la scrittura delle statistiche. Questi tempi non isolano la velocità del motore.

| Direzione iniziale | Rust prima | Rust dopo | OrcaSlicer 2.5.4 |
|---|---:|---:|---:|
| 0° | 3,91 | 4,06 | 191,37 |
| 45° | 3,64 | 3,82 | 181,43 |

## Profilo Z e punte sottili

[Il confronto](../scripts/contour_benchmark.py) legge i movimenti XYZ ed E esportati con [contour.json](../examples/contour.json). Il primo gruppo include tre rampe con tre quote minime, tre pendenze con ripiano e tre soglie di riduzione della parete, più tre altezze di un prisma piano. Il secondo gruppo aggiunge sei tetti a punta con due direzioni di riempimento, alternanza, stiratura e due pareti con o senza riduzione in cima. Si usano sia Arachne sia Classic, ugello da 0,4 mm, strato da 0,2 mm, nessun arco e nessuna riduzione della velocità per raffreddamento.

Per superare il confronto, ciascuna combinazione di strato e tipo di estrusione deve essere presente da entrambe le parti e avere gli stessi estremi Z entro 0,001 mm. Per lunghezza 3D e filamento si sommano gli errori assoluti dei singoli gruppi e si dividono per il totale di riferimento. Entrambi gli errori devono essere entro l’1%. I confronti dei singoli segmenti sono diagnostici e seguono l’ordine di deposito nel gruppo. Si confrontano entrambe le estremità Z, contando anche i movimenti in eccesso. Si includono le estrusioni verticali. Si escludono spostamenti, ritrazioni e ripristini a ugello fermo.

| Casi | Prima | Con profilo Z | Gruppi con estremi Z entro 0,001 mm | Segmenti in ordine con quote entro 0,001 mm |
| --- | ---: | ---: | ---: | ---: |
| Rampe, ripiani, prismi | 14/42 | 42/42 | 797/797 | 9.573/9.713 |
| Punte, direzioni, stiratura e due pareti | 0/36 | 36/36 | 1.048/1.048 | 17.084/17.728 |
| Totale | 14/78 | 78/78 | 1.845/1.845 | 26.657/27.441 |

Per ripetere anche la colonna iniziale, aggiungere `--baseline /percorso/inspect-precedente` a entrambi i comandi. La versione Rust precedente ignorava le quattro opzioni e non completava sei casi. Un errore di slicing compare nel CSV e vale zero corrispondenze e 100% di errore sui totali. Le mediane dei tempi Rust e dello scarto Z escludono le esecuzioni senza risultato.

L’errore mediano sul filamento scende dal 9,88415% allo 0,00026%. Il massimo residuo è 0,95199% sul ripiano Classic alto 3 mm con soglia 35°. Sullo spigolo fra pendenza e ripiano la scelta della normale modifica la quota di una parete. OrcaSlicer esegue anche una breve estrusione verticale. Il massimo errore sulla lunghezza è 0,18373%. I 784 segmenti con quote o suddivisioni diverse non sono una misura di errore dimensionale del pezzo. Mancano prove di stampa e verifiche di collisione.

La mediana dei tempi CLI, tre esecuzioni per profilo con due thread Rayon, è di 4,35 ms in Rust e 241,94 ms in OrcaSlicer 2.5.4. I tempi comprendono avvio, lettura ed esportazione, con operazioni diverse nelle due CLI. Per isolare il costo in Rust, con mesh e profilo già caricati, un thread, nove serie alternate di 100 chiamate a `Job::prepare_profile` dopo il riscaldamento, `incline.stl` richiede 258,79 µs a profilo Z disattivato e 502,62 µs a profilo Z attivo. Sullo stesso tetto, con Arachne, i movimenti di estrusione passano da 179 a 403, come i 403 del riferimento.

## Velocità sui perimetri arricciati

[Lo script](../scripts/curl_benchmark.py) confronta il G-code simulato con OrcaSlicer 2.5.4 per [curl.json](../examples/curl.json). I provini hanno una parete da 0,4 mm senza superfici né riempimento, 12 strati di allargamento e 9 verticali a passo 0,2 mm. Per il quadrato il parametro iniziale è il semilato, per i poligoni regolari è il raggio. Si provano 2 e 5 mm con incrementi di 0,12, 0,18, 0,22, 0,28, 0,32, 0,38 e 0,43 mm. La riduzione di velocità per tempo minimo di strato è disattivata.

Il controllo richiede gli stessi ruoli per strato, errore di filamento totale entro 0,5% e scarto temporale entro 2%. Per quest’ultimo si sommano gli scarti assoluti dei tempi di deposizione per ruolo e strato e si divide per il tempo totale di deposizione del riferimento. Ogni durata è lunghezza XY divisa per velocità comandata. Viaggi, accelerazione e risposta fisica della stampante sono esclusi. La colonna delle sequenze esatte richiede anche lo stesso ordine delle velocità in ogni ruolo dopo aver unito i tratti consecutivi alla stessa velocità. È una misura separata dal criterio di superamento.

| Serie | Entro soglia | Sequenze esatte per strato | Scarto temporale mediano | Massimo |
|---|---:|---:|---:|---:|
| Quadrati, Arachne e Classic | 28/28 | 534/588 | 0,0658% | 0,4853% |
| 8, 16 e 32 lati, Arachne e Classic | 84/84 | 1409/1764 | 0,0622% | 0,8884% |

Con `--baseline /percorso/inspect-precedente` si confronta anche la versione prima della nuova opzione, che conservava la chiave senza applicarla. Lo scarto temporale mediano su 112 casi scende dal 26,6516% allo 0,0622%. Gli strati con sequenza identica passano da 675 a 1943 su 2352. Lo scarto massimo di filamento è 0,00681%. Con l’opzione disattivata il confronto fra le due versioni Rust verifica l’identità byte per byte del G-code. La differenza temporale maggiore è sull’ottagono Classic con raggio iniziale di 2 mm e passo radiale 0,32 mm. Rust emette 312 tratti e OrcaSlicer 332. Solo 3 strati su 21 hanno la stessa sequenza.

Con due thread Rayon, su tre esecuzioni per profilo, la mediana delle mediane CLI è di 12,32 ms in Rust e 302,60 ms in OrcaSlicer 2.5.4. Include avvio e I/O, con formati di uscita diversi. Non misura il rapporto fra le velocità dei motori. Per isolare la pianificazione Rust su `fixtures/curl.stl` si cronometra `Job::prepare_profile` con modello e profilo già caricati, un thread Rayon e nove serie da 100 lavori dopo il riscaldamento. La mediana è di 1,211 ms con l’opzione disattivata e 1,204 ms con l’opzione attiva. La differenza è inferiore alla variabilità fra le serie.

## Risonanza e variazione di portata

[Il confronto](../scripts/rate_benchmark.py) usa [rates.json](../examples/rates.json) su un cubo da 8 × 8 × 2 mm. Per ciascuno strato e ruolo confronta la sequenza delle velocità di deposizione, raggruppando tratti consecutivi alla stessa velocità. La tolleranza è 1 mm/min e il numero di cambi deve coincidere. Confronta anche il tempo totale di deposizione per ruolo e strato entro 5 ms, ricostruito dai tratti XY del G-code. Esclude i viaggi, i comandi senza spostamento e le accelerazioni. Il parametro `--strict` rende fatale anche un solo caso fuori soglia.

| Campione | Sequenze di velocità | Tempi di deposizione | Casi con entrambi i controlli superati |
| --- | ---: | ---: | ---: |
| Cubo, 16 profili senza limite di variazione | 496 / 496 | 496 / 496 | 16 / 16 |
| Cubo, 22 profili con rampe | 680 / 682 | 682 / 682 | 20 / 22 |
| 15 modelli aggiuntivi | 300 / 428 | 310 / 428 | 3 / 15 |

Il confronto con la stessa simulazione Rust senza le due regolazioni verifica ogni estremo originale e la somma delle quantità E di tutti i frammenti entro 10⁻⁸ mm di filamento. Verifica inoltre la progressione dei punti e la distanza dal tratto entro 0,00015 mm in alta precisione o 0,0015 mm in precisione normale. Superano questi controlli tutti i 53 casi. I movimenti di deposizione aggiunti sono 1.980 sui cubi e 1.173 sugli altri modelli.

Sul cubo i due scarti di velocità riguardano il settimo strato, subito prima dell'anello di ancoraggio del ponte interno. Con segmenti da 0,5 mm si misurano 59 e 60 mm/s, con segmenti da 2 mm 78 e 79 mm/s, rispettivamente in Rust e OrcaSlicer 2.5.4. Lo scarto temporale massimo è 0,308 ms. L'anello rettangolare include nel calcolo della larghezza media l'area in più ai vertici smussati. La larghezza passa da 0,382920 a 0,383247 mm, lo stesso valore del riferimento a sei decimali. Sul secondo strato del profilo di esempio la parete esterna accelera da 67 a 86 mm/s e rallenta fino a 56 mm/s. Con il solo controllo di risonanza la velocità sarebbe 120 mm/s.

Nella prova estesa superano entrambi i controlli `rib`, `medium` e `slot`. Su `thin-wall` coincidono nove sequenze su dieci e tutti i tempi. Su `split` lo scarto massimo è 3,177 ms ma due sequenze differiscono. Su `transition` nessuna delle 20 sequenze coincide. Lo scarto massimo di durata per ruolo e strato è 1,055 s su `window`. Lunghezza e ordine delle passate, cambi di larghezza e soglie di appoggio influenzano le rampe.

Il regolatore Rust propaga i limiti avanti e indietro usando il volume del tratto. Attraversa viaggi fino a 3 mm in XY, esamina fino a 128 movimenti dello strato successivo e lascia inalterate le passate dei ponti esterni e della stiratura. OrcaSlicer usa una finestra di righe di G-code e coordina le velocità a partire da valori E già arrotondati. Rust calcola il volume prima dell'arrotondamento di E. Le misure riguardano la simulazione e non verificano le vibrazioni reali della stampante. La mediana delle mediane di tre avvii CLI per ciascuna configurazione del cubo è 3,276 ms per Rust e 230,708 ms per OrcaSlicer. I tempi comprendono avvio ed esportazione, con carichi di lavoro diversi e altre prove in parallelo.

## Temperature di stampa

[Il confronto](../scripts/temperature_benchmark.py) estrae i comandi di ugello, piatto, camera e ventole P2 e P3 nel G-code dei due programmi. Registra l'inizio della deposizione su ogni strato per distinguere una modifica prima o dopo la prima estrusione. Il controllo richiede gli stessi comandi e valori nello stesso ordine rispetto a tali eventi. Ignora spazi, commenti e distanza percorsa all'interno dello strato. La sequenza termica di chiusura segue quella predefinita della CLI. La simulazione omette homing e comandi motori.

| Prova | Sequenze coincidenti | Comandi di riferimento | CLI Rust / OrcaSlicer 2.5.4 (ms) |
|---|---:|---:|---:|
| Cubo e modelli bassi, varianti di configurazione | 38/38 | 408 | 2,898 / 204,643 |
| Quindici geometrie con [temperature.json](../examples/temperature.json) | 15/15 | 225 | 4,093 / 204,669 |

Tre esecuzioni per caso, mediana dei tempi mediani. I tempi includono avvio, slicing e scrittura con funzionalità diverse. Il secondo gruppo comprende pareti sottili, rastremazioni, fessure, isole e ponti. Il primo copre cinque firmware, sei piatti con valori predefiniti e personalizzati, temperature nulle, raft, camera, filtro e anticipo delle ventole.

Prima della correzione, i quattro STL binari da 0,2, 0,4, 0,6 e 1,2 mm producevano uno strato in eccesso. Il conteggio degli strati parziali confronta ora la quota superiore e il piano nominale alla stessa precisione della sezione STL. I quattro casi producono rispettivamente 1, 2, 3 e 6 strati, come nel riferimento. Il test del core conserva il residuo di 0,0001 mm su un pezzo alto 0,4001 mm.

La CLI 2.5.4 usa `close_fan_the_first_x_layers` per ritardare la ventola ausiliaria durante la stampa. Nel caso `placeholder_only` la sequenza rimane invariata impostando `close_additional_fan_first_x_layers=4`, `additional_fan_full_speed_layer=7` e `first_x_layer_fan_speed=8`. [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L3811) espone questi tre parametri al codice personalizzato. Rust li conserva come inattivi. Il ciclo P2 al massimo durante M191 è indipendente dal ritardo per la stampa.

## Raffreddamento e ventilazione

[La prova](../scripts/cooling_benchmark.py) confronta il G-code di Rust e OrcaSlicer 2.5.4 sul cubo da 8 × 8 × 2 mm con [cooling.json](../examples/cooling.json). Il controllo richiede la stessa sequenza M106, gli stessi valori PWM della ventola del pezzo durante l'estrusione di ciascun ruolo per strato e la stessa sequenza di comandi pressure advance con ruolo e strato. Confronta gli insiemi delle velocità per ruolo e strato entro 1 mm/min e la durata di ogni strato entro 0,005 s. Ricostruisce le durate dalle lunghezze XY e dalle velocità effettive a partire dalla prima estrusione. I casi di confronto usano tratti rettilinei senza retrazioni né pulizia.

**24 configurazioni su 24** superano tutti i controlli, con 745 confronti di velocità su 745 entro la tolleranza. Il divario massimo sulle durate è 0,0020 s. Tre esportazioni Rust per configurazione hanno prodotto lo stesso testo. La mediana dei tempi mediani della CLI è 2,87 ms per Rust e 173,71 ms per OrcaSlicer. I tempi includono avvio, slicing ed esportazione, con funzionalità diverse nei due programmi.

| Caso | Comandi M106 Rust / Orca | Velocità entro 1 mm/min | Scarto massimo sulla durata |
|---|---:|---:|---:|
| Profilo di esempio | 5 / 5 | 31 / 31 | < 0,0001 s |
| Rampa con valore iniziale e ventola ausiliaria | 12 / 12 | 31 / 31 | < 0,0001 s |
| Parete esterna esclusa dal rallentamento | 5 / 5 | 31 / 31 | 0,0020 s |
| Rallentamento proporzionale | 5 / 5 | 31 / 31 | 0,0001 s |
| Pareti esterne, ponte interno e stiratura | 25 / 25 | 32 / 32 | < 0,0001 s |

La soglia di cinque secondi usa il margine dello 0,1% del riferimento. Sul secondo strato la parete interna passa da 3900 a 2127 mm/min e quella esterna da 2700 a 2127 mm/min. Con E relativo il riferimento attribuisce tempo anche al precedente valore E quando cambia la velocità all'inizio di un percorso. Rust ne riproduce l'effetto sul calcolo del rallentamento senza estrudere altro filamento. Le prove Rust verificano l'invarianza delle coordinate e dei valori E del cubo con e senza rallentamento. Il verso di visita delle righe monotone e delle righe sparse collegate ora segue il sistema di riferimento del riempimento nei rettangoli singoli. Per più isole resta la scelta dell'estremità vicina. L'anello di ancoraggio chiuso dei ponti interni parte dal vertice più vicino.

**Prova estesa.** L'opzione `--models` esamina 15 geometrie, sei soglie per l'arco e un arco con supporti. Su 22 casi, 14 concordano sulle ventole, 7 sul pressure advance e 5 su tutti i controlli (`rib`, `medium`, `split`, `taper`, `slot`). Le velocità rientrano nella soglia in 759 confronti su 915. Su `thin-wall` coincidono le velocità ma la durata differisce fino a 0,0105 s. Su `transition` lo scarto arriva a 0,4547 s. Nelle sei prove di soglia sull'arco le velocità coincidono in 65 confronti su 65 per ciascuna prova. I comandi delle ventole e i valori per ruolo coincidono per le soglie dal 10% al 95%. Con soglia 0% Rust emette 70 comandi M106 contro 72. Con supporti si misurano 20 strati contro 24. Nel rapporto `inf` indica insiemi di velocità di cardinalità diversa, un ruolo mancante o un numero di strati diverso.

Il modello di tempo non integra le accelerazioni. Il costo dei sollevamenti, della pulizia a velocità variabile, delle rampe di giunzione e degli archi è stimato. Gli sbalzi usano fasce discrete di copertura del cordone. Non si misurano raffreddamento fisico o qualità di stampa.

### Anticipo e impulso della ventola

[La prova](../scripts/fan_timing_benchmark.py) confronta la sequenza dei comandi M106, inclusi P2 e P3, e il tempo di ogni comando nel G-code dei due programmi. Usa [fan_timing.json](../examples/fan_timing.json) e conta i secondi di movimento lineare a partire dalla prima estrusione di ogni strato, escludendo il posizionamento iniziale e le pause tra strati. Somma i tempi degli strati precedenti. La soglia è 5 ms per comando. Se la sequenza cambia, il rapporto indica `inf`.

| Casi | Sequenza identica | Entro 5 ms | Movimenti aggiunti in Rust |
| --- | ---: | ---: | ---: |
| Cubo da 8 × 8 × 2 mm, 31 profili | 31 / 31 | 31 / 31 | 140 |
| 12 geometrie e 6 soglie sull'arco | 16 / 18 | 3 / 18 | 101 |

Per ogni configurazione il test confronta anche Rust con lo stesso profilo senza anticipo né impulso. Ogni tratto conserva velocità, strato, punto finale e filamento entro 10⁻⁸ mm. Controlla l'allineamento dei punti di divisione entro 0,001 mm o 0,0001 mm in alta precisione. Tutti i 49 confronti superano questi controlli.

Sul cubo l'errore massimo riportato è 0,005 ms. Con anticipo e impulso impostati entrambi a 0,2 s, sul ponte interno entrambi i programmi passano da S102 a S255 circa 186 ms prima della richiesta originale e tornano a S229 dopo 98 ms. L'anticipo effettivo dipende dai confini dei movimenti. Entro il 10% da un estremo il comando coincide con l'estremo. In caso di anticipo all'interno di un tratto, il conteggio dell'impulso parte dalla fine del tratto originale. Sui 31 profili la mediana delle mediane di tre esecuzioni CLI è 3,232 ms in Rust e 200,008 ms in OrcaSlicer. I tempi includono avvio ed esportazione e i programmi eseguono quantità di lavoro diverse.

Con `--models` rientrano nella soglia `slot`, `split` e `taper`. Su `thin-wall` lo scarto arriva a 25,17 ms e su `islands` a 1,428 s. I tempi cumulativi includono anche le differenze di lunghezza, ordine e velocità dei percorsi. Sulla mensola Rust emette 9 comandi contro 12. Sull'arco con soglia 0% e anticipo limitato agli sbalzi ne emette 96 contro 99. Gli archi G2/G3 aggiornano la posizione senza essere divisi e senza contribuire al tempo del programmatore della ventola. Le prove comparative usano percorsi lineari. La simulazione non misura la risposta fisica della ventola.

## Compensazione del flusso e pressure advance

[Il confronto](../scripts/flow_benchmark.py) esporta due volte lo stesso modello con [flow.json](../examples/flow.json), prima senza correzione e poi con la curva scelta. Per ogni ruolo solido di ogni strato misura il rapporto tra filamento corretto e originale nei due programmi e confronta i rapporti in punti percentuali. Verifica inoltre la sequenza dei comandi PA, inclusi strato e ruolo. Il riferimento usa `slow_down_for_layer_cooling=0` per confrontare le velocità programmate. Le estrusioni possono avere segmentazioni diverse.

Sul cubo da 8 × 8 × 2 mm, **27/27** configurazioni rispettano la soglia di 0,02 punti percentuali. Lo scarto massimo misurato è 0,00024 punti. Anche i comandi PA coincidono in **27/27** casi. Si provano cinque firmware, PA statico e adattivo, una, due e tre curve, limite volumetrico, precisione relativa, Classic, quattro motivi a righe e il concentrico. I valori qui sotto sono in mm di filamento per fondo, solido interno e faccia superiore complessivi.

| Curva | Rust | OrcaSlicer 2.5.4 |
|---|---:|---:|
| Disattivata | 18,919869 | 18,920516 |
| Predefinita | 17,981102 | 17,981709 |
| Due punti, da 0,2 a 1 su 8 mm | 15,287616 | 15,288119 |
| Tre punti, 0,5 a 1 mm e 1 a 8 mm | 16,585552 | 16,586109 |
| Solo fino a 0,5 mm | 18,740851 | 18,741481 |

La mediana delle mediane di tre esportazioni CLI è 2,87 ms per Rust e 176,27 ms per OrcaSlicer. I tempi includono avvio ed esportazione, con ulteriori attività di preparazione macchina e stima nella CLI ufficiale. Non isolano il costo del calcolo del flusso.

[La prova sulle nervature](../scripts/bead_count_benchmark.py) genera 29 barre da 15 mm, larghe da 0,65 a 1,80 mm, con due pareti richieste. Una sezione trasversale a metà lunghezza misura ogni cordone su ciascuno dei dieci strati. **29/29** barre coincidono per numero, ruolo e larghezza entro 0,001 mm, con scarto massimo osservato di 0,000002 mm. Le sequenze PA coincidono su tutte le barre. A 1,10 mm si ottengono due pareti da 0,55 mm. A 1,11 mm si aggiunge il cordone centrale da circa 0,353 mm fra due esterni da 0,4 mm.

**Limiti sui modelli complessi.** La serie esplorativa `--models` riporta la sequenza PA identica su **8/15** modelli. Sette non hanno percorsi solidi da compensare. Fra gli otto che ne hanno, solo `islands` rispetta la stessa soglia di 0,02 punti su ogni ruolo e strato. Lo scarto massimo è 0,26628 punti su `fin`, 0,97924 su `cylinder` e 1,18735 su `hole` (prima 18,56984). Per `hole` si usano 7,368399 contro 7,371798 mm di filamento solido prima della compensazione e 5,836480 contro 5,887625 mm dopo. La forma e la sequenza delle passate attorno ai fori, nei raccordi e sulle superfici strette restano da allineare. Le misure riguardano il G-code, senza verifica meccanica della pressione.

### Solido interno attorno ai fori

[La prova](../scripts/corner_benchmark.py) genera 39 cornici quadrate alte 2 mm, con un foro di lato 4 mm. Usa [flow.json](../examples/flow.json), un ugello da 0,4 mm, dieci strati da 0,2 mm e da una a tre pareti. Con due pareti lo spessore della cornice va da 1,90 a 2,50 mm a passi di 0,05 mm. Con una o tre si sottraggono o aggiungono 0,71416 mm, circa due passi. Il controllo esamina tutti i segmenti estrusi rispetto al foro e tutte le quote Z. Le larghezze si misurano attraversando ogni lato a metà lunghezza.

Per ogni cornice la prova prende lo scarto massimo fra Rust e OrcaSlicer sugli strati 2, 3, 8 e 9 per il solido interno e sugli strati 1 e 10 per le facce. Le percentuali indicano lo scarto assoluto rispetto al valore di OrcaSlicer. Il confronto della correzione usa il rapporto fra E con e senza compensazione. La colonna «prima» usa l'eseguibile Rust precedente alla modifica dei raccordi, fornito tramite `--baseline /percorso/inspect-precedente`. Quando manca un ruolo si assegna uno scarto del 100% e, se il numero di attraversamenti cambia, lo scarto sulla larghezza diventa infinito.

| Grandezza | Mediana prima | Mediana attuale | Massimo attuale |
|---|---:|---:|---:|
| Lunghezza XY del solido interno | 20,94192% | 0,76614% | 4,74255% |
| Filamento interno senza compensazione | 10,65078% | 1,11975% | 4,42404% |
| Filamento interno con compensazione | 14,50560% | 1,59390% | 5,44573% |
| Correzione del flusso interno, punti percentuali | 13,17386 | 0,84510 | 2,72663 |
| Larghezza sui quattro lati, mm | numero di cordoni diverso | 0,00146 | 0,01369 |
| Filamento delle due facce con compensazione | 4,59830% | 0,39293% | 1,25267% |

Con `--strict` passano **39/39** casi, contro **0/39** prima. Le soglie locali sono 5% su XY e filamento interno senza compensazione, 6% sul filamento interno corretto, 3 punti sulla correzione, 0,02 mm sulle larghezze con uguale numero di cordoni e 2% sul filamento delle facce. L’identità della sequenza di pressure advance è una misura separata. I comandi per ruolo e strato coincidono in **7/39** casi, prima 4/39. La segmentazione e l’ordine dei percorsi influiscono sulla sequenza di comandi anche quando i consumi sono vicini.

Sul secondo strato di `hole.stl` il percorso del solido interno passa da 24,000 a 29,477 mm contro 29,470 mm nel riferimento. La linea da 0,529 mm si divide in due rami da circa 0,450 mm al vertice. Rust emette 56 segmenti contro 51. Il filamento corretto dello strato passa da 0,93373 a 0,87604 mm contro 0,88887 mm. Le prove Rust verificano anche una cornice rettangolare ruotata di 30° e 45°, il taglio dei soli anelli chiusi e il ritorno lungo il foro con righe monotone.

[La prova di tenuta del foro](../scripts/corner_clearance.py) usa soltanto Rust con `gap_fill_target=everywhere`, giunzione del 10%, foro rettangolare da 7 × 4 mm e rotazioni di 0°, 15°, 30°, 45°, 75° e 90°. Prima della correzione degli interstizi, su 24 modelli il lettore trovava estrusioni positive senza spostamento XY dopo l’arrotondamento. Ora supera **126/126** casi. Nessuno dei 119.724 segmenti di estrusione analizzati, compresi 9.600 segmenti di interstizio, attraversa il foro. La prova controlla la linea centrale di ciascun segmento.

La mediana dei 39 tempi CLI, ciascuno mediana di tre esecuzioni con compensazione, passa da 3,99 a 4,52 ms. La CLI di OrcaSlicer richiede 178,34 ms. I tempi includono l’avvio e l’esportazione. La CLI ufficiale svolge anche altre operazioni. Mancano misure su stampe fisiche e una generalizzazione dei raccordi a cornici irregolari o con più fori.

## Accelerazione, jerk e limiti macchina

[Il confronto](../scripts/dynamics_benchmark.py) esporta il cubo da 8 × 8 × 2 mm in dieci strati con [dynamics.json](../examples/dynamics.json) ed E assoluto. Confronta in ordine i comandi M201–M205, M207, M566, M593, SET_VELOCITY_LIMIT e SET_INPUT_SHAPER insieme ai cambi di strato e ai marcatori dei ruoli di stampa. Ignora commenti, spaziatura e marcatori Custom. La sequenza coincide in **50/50 casi**, per 6.313 comandi di movimento considerati per ciascun programma.

| Firmware | Comandi nel caso base per programma | Configurazioni coincidenti |
|---|---:|---:|
| Marlin | 182 | 10/10 |
| Marlin 2 | 145 | 10/10 |
| Klipper | 91 | 10/10 |
| RepRapFirmware | 143 | 10/10 |
| Repetier | 139 | 10/10 |

Le varianti coprono blocco iniziale omesso, filtro MZV e disattivazione esplicita, soglia dei viaggi a zero, limiti ridotti, decelerazione al 60% con valori assoluti per i primi spostamenti, decelerazione e sostituzioni iniziali disattivate, accelerazione o jerk generali a zero. La mediana delle mediane di tre esecuzioni CLI è 2,49 ms per Rust e 165,06 ms per OrcaSlicer 2.5.4. I tempi comprendono avvio, lettura ed esportazione. OrcaSlicer esegue ulteriori operazioni di preparazione macchina e stima dei tempi. Il dato non isola la velocità del motore.

Con `--models` il controllo ricostruisce accelerazione di stampa e jerk X/Y effettivi nel G-code Marlin 2 a ogni movimento XY con incremento positivo di E. Confronta gli insiemi di valori per strato e ruolo, contando anche ruoli mancanti. Coincidono **450/450** combinazioni su 13 modelli, inclusi ponti, pareti sottili, rastremazioni e il riempimento dell'interstizio di `slot` in modalità Classic. Questo secondo controllo ammette differenze nella geometria e nella sequenza dei viaggi.

## Archi G2/G3

[Il confronto](../scripts/arc_benchmark.py) parte da [arcs.json](../examples/arcs.json) e usa la CLI di OrcaSlicer 2.5.4. Per ciascun modello esporta la versione lineare e quella con archi. Il controllo ricostruisce la lunghezza di G2 e G3 a partire dal centro relativo I/J e verifica i raggi dopo l’arrotondamento. Confronta per ogni strato e ruolo di estrusione la distanza e il filamento dei due programmi con tolleranza dell’1%. Verifica anche che entrambi usino almeno un arco oppure nessuno, e che la modalità limitata al riempimento sparso non modifichi le pareti.

Le 26 prove principali superano tutte le soglie. Lo scarto massimo fra i programmi è 0,3769% per la distanza e 0,3769% per il filamento. Le colonne con due conteggi riportano Rust / OrcaSlicer. Le frecce indicano i byte prima e dopo l’attivazione degli archi. I tre motivi sparsi sono al 20% sul cilindro.

| Modello | Archi | Comandi di estrusione | Byte Rust | Byte OrcaSlicer | Scarto massimo E |
|---|---:|---:|---:|---:|---:|
| Cilindro | 20/20 | 30/30 | 27367 → 2508 | 47602 → 27979 | 0,0604% |
| Due pareti | 40/40 | 60/60 | 54994 → 4865 | 69504 → 30460 | 0,0604% |
| Cilindro a 0,001 mm | 0/0 | 640/640 | 27367 → 27367 | 47603 → 47602 | 0,0002% |
| Tubo | 20/10 | 500/720 | 41300 → 22596 | 52313 → 52212 | 0,0805% |
| Giroide | 664/623 | 959/963 | 115196 → 53573 | 115417 → 71953 | 0,3769% |
| Schwarz D | 638/632 | 1019/670 | 204313 → 55376 | 124385 → 61864 | 0,0604% |
| Fischer–Koch | 534/534 | 1006/997 | 113608 → 53698 | 115410 → 73107 | 0,0692% |

La prova estesa `--sweep` verifica 48 profili sul cilindro con i tre motivi, angoli di 0°, 30°, 45° e 90° e densità di 15%, 20%, 30% e 40%. Tutti rispettano le stesse soglie. Gli scarti massimi sono 0,9161% in distanza e 0,9186% in filamento. I conteggi e gli estremi degli archi possono differire.

Una verifica separata associa ogni arco Rust alle corde del corrispondente file Rust lineare. Controlla il senso di rotazione e la distanza radiale sui vertici e all’interno dei segmenti. Ammette fino a tre unità dell’ultima cifra XY per gli arrotondamenti. Lo scarto radiale massimo sulle 48 prove è 0,040110 mm. Questo dato riguarda la trasformazione dei segmenti Rust, senza misurare la coincidenza punto per punto con OrcaSlicer.

Su tre esecuzioni per profilo principale il G-code Rust è rimasto identico. Le mediane dei tempi mediani della CLI sono 4,28 ms per Rust e 193,36 ms per OrcaSlicer. Includono avvio ed esportazione. La dimensione dei file include intestazioni e impostazioni macchina quando presenti. Rust produce una simulazione con meno elaborazioni. Le misure non isolano la velocità dell’algoritmo e non verificano il comportamento del firmware o la stampa fisica.

## Vaso a spirale

[Lo script](../scripts/vase_benchmark.py) confronta il G-code di Rust con quello di OrcaSlicer 2.5.4 usando [vase.json](../examples/vase.json) e varianti su sei modelli. Le prove includono pareti inclinate, cilindro, fori, isole separate, base Classic o Arachne, senso orario, strati da 0,1 e 0,2 mm, offset Z, diverse altezze del fondo e dello skirt, estrusione assoluta o relativa e limiti di interpolazione in mm o percentuale. Per l’estrusione relativa la CLI di OrcaSlicer richiede anche il comando di cambio strato `G92 E0`.

Tutti i 23 casi hanno superato le verifiche su 276 giri, compresi quelli piani di chiusura. Dopo una sola traslazione XY per modello, calcolata dal centro del rettangolo che racchiude le pareti esterne, devono coincidere il numero di giri e il numero di movimenti per giro. Si conserva anche l’ultimo movimento con flusso nullo. Si ignora un eventuale marcatore finale vuoto dopo un unico giro in salita.

| Grandezza | Scarto massimo misurato | Tolleranza |
|---|---:|---:|
| Distanza XY fra estremi corrispondenti | 0,00053 mm | 0,002 mm |
| Quota Z | 0,000501 mm | 0,0011 mm |
| Filamento per movimento | 0,0000453 mm | 0,00005 mm |
| Filamento totale per giro | 0,015% | 1% |

Su tre esecuzioni per caso il G-code Rust è rimasto identico. La mediana dei tempi mediani della CLI è stata di 2,23 ms per Rust e 167,72 ms per OrcaSlicer. I tempi includono avvio ed esportazione e OrcaSlicer esegue ulteriori elaborazioni. Non isolano il costo del calcolo della spirale. La verifica riguarda la parete dopo la base ed esclude il fondo, le strutture di adesione, gli spostamenti, le retrazioni, le velocità e i comandi termici. Non misura la qualità fisica di stampa.

## Giunzioni a sciarpa

Otto confronti di dieci strati con [scarf.json](../examples/scarf.json). Le due colonne riportano le pareti esterne in mm, Rust / OrcaSlicer. I valori includono il primo strato senza sciarpa e la sovrapposizione degli strati successivi.

| Caso | Percorso XY | Filamento |
|---|---:|---:|
| partial | 356,520/356,520 | 9,00833/9,00835 |
| full | 576,120/576,120 | 9,00839/9,00840 |
| corners | 303,600/303,600 | 9,01428/9,01429 |
| smooth | 541,806/541,798 | 14,50940/14,50921 |
| contour | 529,171/529,172 | 14,13458/14,13456 |
| both | 582,091/582,087 | 14,13040/14,13024 |
| small | 356,520/356,520 | 9,00833/9,00835 |
| flow | 356,520/356,520 | 8,84892/8,84892 |

Il test controlla la presenza della rampa e confronta larghezza media, lunghezza XY ed estrusione per strato entro l'1%. Sul cubo controlla anche ogni movimento della parete esterna dopo il primo strato. Le tolleranze sono 0,00051 mm per le quote iniziale e finale, 0,01 mm/min per F, 0,0011 mm per la lunghezza XY e 0,000011 mm per E. Il profilo base produce 20 segmenti di parete esterna al secondo strato.

Le prove `partial` e `full` usano rispettivamente 6 mm e l'anello completo. Con la modalità condizionale la rampa si attiva sul cilindro (`smooth`) e rimane disattivata sul cubo (`corners`). Le prove `contour` e `both` confrontano l'inclusione dei fori. `small` applica la velocità specifica dei piccoli perimetri. `flow` modifica flusso, altezza iniziale, velocità e numero di passi.

## Superfici e ponti interni

`scripts/surface_benchmark.py` confronta 16 profili sul cubo da 8 × 8 × 2 mm in modalità Arachne. Per ciascuno dei 160 strati verifica le quote Z entro 0,00001 mm, l'insieme dei ruoli e, **per ogni ruolo**, larghezza media ponderata, lunghezza XY ed estrusione E entro l'1%. Per i ponti interni e il riempimento sparso controlla anche la direzione del tratto più lungo, indipendentemente dal verso, con tolleranza di circa 0,057°. Tutti i profili superano questi controlli.

Filamento in mm per ruolo, Rust / OrcaSlicer. `mixed` usa [surfaces.json](../examples/surfaces.json). Nell'ottavo strato l'anello di sostegno consuma 0,7737 / 0,7775 mm e il riempimento sparso 0,7569 / 0,7569 mm. Il ponte si trova nel nono strato.

| Profilo | Faccia inferiore | Faccia superiore | Ponte interno |
|---|---:|---:|---:|
| default | 4,5869/4,5869 | 4,5577/4,5577 | 0,0000/0,0000 |
| mixed | 2,5683/2,5683 | 2,5653/2,5551 | 6,1417/6,1417 |
| aligned | 2,5683/2,5683 | 2,5653/2,5551 | 6,1417/6,1417 |
| flat | 2,5683/2,5683 | 2,5653/2,5551 | 4,3636/4,3636 |
| narrow | 2,5683/2,5683 | 2,5653/2,5551 | 4,4225/4,4225 |
| dense | 2,5683/2,5683 | 2,5653/2,5551 | 6,1096/6,1096 |
| light | 2,5683/2,5683 | 2,5653/2,5551 | 4,5543/4,5538 |
| relative | 2,5683/2,5683 | 2,5653/2,5551 | 6,1997/6,1997 |
| hollow | 2,5683/2,5683 | 2,5653/2,5551 | 6,1417/6,1417 |
| open | 4,5869/4,5869 | 0,0000/0,0000 | 0,0000/0,0000 |
| rings | 4,5732/4,5674 | 4,5732/4,5674 | 0,0000/0,0000 |
| widths | 4,3316/4,3316 | 4,5819/4,5819 | 0,0000/0,0000 |
| no_overlap | 4,3639/4,3639 | 4,3406/4,3406 | 0,0000/0,0000 |
| half | 4,5869/4,5869 | 1,9736/1,9736 | 0,0000/0,0000 |
| angle | 4,5869/4,5869 | 4,5638/4,5638 | 0,0000/0,0000 |
| texture | 3,3537/3,3537 | 3,2894/3,2894 | 0,0000/0,0000 |

Le varianti da `aligned` a `hollow` modificano il profilo misto. In ordine si provano il riempimento allineato, la sezione appiattita, il diametro 0,32 mm, la densità 110%, il ponte al 90% con flusso 0,8 e angolo 30°, la rotazione relativa di 30° e l'interno vuoto. Le prove successive variano la trama delle facce, le larghezze, le sovrapposizioni e la direzione.

### Riempimento multilinea

[Il confronto](../scripts/multiline_benchmark.py) usa [anchors.json](../examples/anchors.json) al 20%, con gli otto motivi sparsi. Sul cubo di 8 × 8 × 2 mm combina 2 o 3 linee e una rotazione di 0° o 45°. Si controllano il numero degli strati, le quote Z entro 0,00001 mm, la presenza del riempimento sparso, la larghezza media ponderata entro 0,001 mm e le differenze di lunghezza XY e filamento entro il 2% su **ogni strato**. Con `--strict` il superamento di questi limiti interrompe la verifica con un errore.

| Configurazione | Entro i limiti | Stesso numero di percorsi per strato | Distanza campionata ≤ 0,02 mm |
|---|---:|---:|---:|
| Cubo, ancoraggi disattivati | 32/32 | 29/32 | 13/32 |
| Cubo, ancoraggi 400%, limite 20 mm | 18/32 | 24/32 | 1/32 |
| Sei forme, due configurazioni | 75/96 | 57/96 | non misurata |

La distanza è il massimo fra le distanze di estremi e punti medi dal percorso opposto, in entrambe le direzioni, inclusi i raccordi. È una misura separata dal controllo su lunghezza ed estrusione. Sul cubo senza ancoraggi gli scarti massimi per strato sono 1,339% in XY e 1,324% in filamento. Possono cambiare l'estremità che riceve il raccordo e l'arrotondamento dell'angolo del concentrico. Attivando gli ancoraggi cambiano anche le lunghezze dei ganci e il numero di percorsi.

La serie `--shapes` usa `nested`, `hole`, `bracket`, `cylinder`, `process` e `terrace`. Passano 40/48 casi con due linee a 30° senza ancoraggi e 35/48 con tre linee a 0° e ancoraggi. Sull'ottavo strato di `terrace` l'area riservata al ponte interno può cambiare il numero di anelli concentrici. Con due linee resta riempimento sparso solo in Rust. Con tre linee lo scarto locale in estrusione arriva al 101,123%, con totali di 46,714/45,592 mm di filamento sparso sul modello.

La prova Rust `--voids` ripete l'esportazione su quattro modelli con vuoti, otto motivi e densità del 15, 35, 70 e 95%. Le tre varianti usano 2 linee a 17° senza ancoraggi, 3 a 45° con limite 1 mm e 10 a 90° con limite 20 mm. I 384 casi producono G-code identico fra le ripetizioni, senza attraversare i vuoti verificati con un'estrusione sparsa.

Con `--timings` si usano due linee a 30° su `process` e cinque esecuzioni per CLI. Le coppie riportano Rust/OrcaSlicer 2.5.4. I tempi comprendono l'avvio e l'esportazione delle due applicazioni, che hanno funzioni diverse. Non isolano i tempi degli algoritmi di riempimento.

| Motivo | Mediana CLI ms | Filamento sparso mm | Spostamenti totali mm |
|---|---:|---:|---:|
| Rettilineo | 7,764 / 237,053 | 214,36579 / 214,36584 | 1126,322 / 991,969 |
| Rettilineo allineato | 7,685 / 194,683 | 214,36579 / 214,36591 | 1217,590 / 1103,616 |
| Griglia | 18,119 / 203,603 | 206,59474 / 209,02425 | 1226,759 / 1482,664 |
| Triangoli | 16,639 / 235,631 | 207,26149 / 206,62727 | 1506,403 / 1235,175 |
| Tri-esagono | 34,353 / 246,718 | 210,33923 / 209,64158 | 1282,129 / 1172,490 |
| Cubico | 28,335 / 191,290 | 209,01772 / 208,76951 | 1279,435 / 1206,377 |
| Cubico a quarti | 11,198 / 223,701 | 192,80861 / 192,48717 | 1651,104 / 1524,006 |
| Concentrico | 4,230 / 171,846 | 237,60139 / 237,47264 | 782,783 / 2691,991 |

### Arrotondamento del riempimento sparso

L'opzione `--smooth` del [confronto](../scripts/multiline_benchmark.py) usa griglia, triangoli, tri-esagono, cubico e concentrico. I primi quattro motivi usano gruppi da 2 e 3 linee. Il concentrico comprende anche la linea singola. Per ogni combinazione si provano 25%, 50% e 100% a 0° con risoluzione di 0,001 mm. Al 100% si ripete la prova a 45° e poi a 0° con risoluzioni di 0,01 e 0,025 mm. Si applicano gli stessi limiti per strato della prova multilinea.

| Configurazione | Entro i limiti | Stesso numero di percorsi per strato | Distanza campionata ≤ 0,02 mm |
|---|---:|---:|---:|
| Cubo, ancoraggi disattivati | 66/66 | 66/66 | 37/66 |
| Cubo, ancoraggi 400%, limite 20 mm | 38/66 | 42/66 | 21/66 |
| Sei forme, 30°, 100%, senza ancoraggi | 56/66 | 41/66 | non misurata |

Sul cubo senza ancoraggi lo scarto massimo per strato è 0,299% in XY e 0,288% in filamento. Il numero di percorsi può coincidere anche quando si uniscono estremi diversi. Il controllo della distanza include questi brevi raccordi. Con gli ancoraggi attivi la scelta del lato del gancio rimane una fonte di scarto. Su `terrace` sette combinazioni superano i limiti, fra cui il concentrico a una linea con uno scarto locale di filamento del 172,320% e consumo totale sparso 28,677/28,013 mm. Gli altri scarti riguardano `nested`, `hole` e `bracket`.

La prova `--smooth --voids` ripete i 384 confronti di riproducibilità Rust con il fattore al 100%, compresi i motivi in cui il parametro è inattivo. Nessuna differenza fra le esportazioni o attraversamento dei vuoti verificati. La prova `--rings` misura gli anelli singoli senza arrotondamento su sette modelli a quattro densità. Passano 19/28 casi. Il primo anello parte a mezzo passo del cordone dalla parete anche alle basse densità. Sul cubo al 20% la lunghezza sparsa totale passa da 115,223 a 160,609 mm contro 160,592 mm nel riferimento. Su `hole` al 15% il nucleo prima vuoto riceve 5,602 mm di filamento sparso contro 5,595 mm nel riferimento.

Con `--smooth --timings` si usano cinque esecuzioni per CLI in release e si riportano le mediane Rust/OrcaSlicer 2.5.4. Su `process` le linee sono a coppie, al 20%, a 30° con ancoraggi. Il cubico denso usa `nested` al 95%, a 17° senza ancoraggi. Prima di calcolare gli offset, Rust ritaglia le linee centrali già arrotondate su una regione allargata di metà della larghezza del gruppo. In una singola esecuzione prima di questa modifica, il caso denso richiedeva 8,03 s. Il tempo delle CLI include avvio ed esportazione e dipende anche dalle altre funzioni eseguite.

| Motivo | Mediana CLI ms | Filamento sparso mm | Spostamenti totali mm |
|---|---:|---:|---:|
| Griglia | 35,791 / 205,400 | 206,60809 / 206,02080 | 1614,014 / 1622,256 |
| Triangoli | 23,740 / 193,325 | 205,45994 / 204,78175 | 1523,364 / 1241,401 |
| Tri-esagono | 53,692 / 203,533 | 208,41833 / 207,96484 | 1370,650 / 1196,593 |
| Cubico | 60,102 / 225,661 | 207,04963 / 206,64337 | 1338,772 / 1220,133 |
| Cubico denso | 64,768 / 314,763 | 41,70121 / 41,61755 | 1278,548 / 1094,332 |
| Concentrico | 19,271 / 206,818 | 228,37327 / 228,37264 | 801,053 / 2406,188 |

### Fulmine (Lightning)

[Il confronto](../scripts/lightning_benchmark.py) parte da [lightning.json](../examples/lightning.json) e dalla CLI ufficiale OrcaSlicer 2.5.4 per Linux. Il primo controllo richiede, su ogni strato, una differenza massima di 0,001 mm nella larghezza media ponderata e del 2% nella lunghezza XY e nel filamento E del riempimento sparso. Se uno solo dei due motori genera riempimento in uno strato, lo scarto indicato è 100%. Il controllo geometrico confronta in entrambe le direzioni gli estremi e i punti medi dei segmenti con il percorso più vicino dopo il centraggio dei modelli. La tolleranza è 0,02 mm. Con `--strict` uno scarto in uno dei due controlli causa l’uscita con errore.

| Serie | Larghezza, XY ed E | Geometria |
| --- | ---: | ---: |
| Tre blocchi al 10–60%, combinazione, larghezza, rotazione, raft e strati da 0,1 mm | 22/26 | 17/26 |
| Sbalzo, potatura e raddrizzamento a 5°, 25°, 60° e 85° | 24/24 | 21/24 |
| Gruppi da 1 a 3 linee, arrotondamento e ancoraggi | 24/24 | 18/24 |
| Sette forme al 20% e al 40% | 5/14 | 2/14 |
| **Totale** | **75/88** | **58/88** |

Le serie ripetono alcune configurazioni. Su `process` al 20% la potatura a 5° richiede 115,37577 / 115,37572 mm di filamento sparso (Rust / OrcaSlicer). A 60° scende a 74,87005 / 74,87008 mm. Su `core` al 60% ci sono invece 58 / 59 strati con riempimento sparso e 203,56145 / 198,86097 mm di filamento. Su `terrace` al 20% lo scarto su E raggiunge il 32,66% in un singolo strato anche se il totale è 13,64011 / 13,82310 mm. I 192 casi di `--voids` verificano in Rust la ripetibilità e l’assenza di percorsi nei vuoti esaminati.

| Modello al 20% | Filamento sparso in mm, Rust / OrcaSlicer | Mediana CLI in ms, Rust / OrcaSlicer |
| --- | ---: | ---: |
| `cube` | 1,71954 / 1,71953 | 3,681 / 175,574 |
| `process` | 89,57683 / 89,57681 | 10,591 / 218,910 |
| `core` | 96,31476 / 95,70538 | 10,583 / 212,075 |

Le mediane su cinque esecuzioni includono avvio, lettura ed esportazione. La CLI Rust esegue una simulazione con meno funzionalità di OrcaSlicer. Questi tempi non isolano il costo del generatore Lightning.

### Cubico adattivo e di supporto

[Il confronto](../scripts/octree_benchmark.py) usa [adaptivecubic.json](../examples/adaptivecubic.json) e la CLI ufficiale OrcaSlicer 2.5.4. Controlla a ogni strato la larghezza media ponderata entro 0,001 mm, il percorso XY e il filamento E del riempimento sparso entro il 2%. Confronta anche estremi e punti medi con il percorso più vicino nei due sensi, entro 0,02 mm dopo il centraggio dei modelli. Con `--strict` uno scarto in uno dei due controlli causa l’uscita con errore.

| Prova per i due motivi | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, quattro angoli e quattro densità, combinazione, larghezza, sequenza di rotazione, raft e strati da 0,1 mm | 42/42 | 42/42 |
| `--settings`, quattro densità, tre larghezze e gruppi da due e tre linee su `process` | 18/18 | 14/18 |
| `--depth`, 100 strati su `core` al 15%, 25% e 40%, ancoraggio massimo 0 o 20 mm | 11/12 | 4/12 |
| `--shapes`, otto solidi a 30° e 45° con origine per corpo | 32/32 | 32/32 |
| `--anchors`, tre angoli, gruppi da una a tre linee, ancoraggio massimo 0 o 20 mm | 30/36 | 12/36 |
| Totale | 133/140 | 104/140 |

Gli angoli diversi verificano l’invarianza della griglia e ripetono la stessa geometria. Sei casi oltre il 2% riguardano il cubo con due linee e ancoraggio massimo di 20 mm, con uno scarto massimo per strato del 3,426% su E. L’altro caso riguarda `supportcubic` su `core` al 25% con ancoraggi, con il 3,576% su E. Le differenze di percorso interessano anche gli estremi interni, le svolte dei gruppi e gli ancoraggi alle pareti.

Su `core` al 25% senza ancoraggi, il filamento per il riempimento sparso scende da 671,256 a 484,203 mm passando da cubico adattivo a cubico di supporto in Rust. In OrcaSlicer passa da 671,246 a 484,076 mm. Le 192 prove `--voids` in Rust verificano ripetibilità e assenza di attraversamenti dei vuoti esaminati.

Tempi mediani in millisecondi su cinque esecuzioni per CLI al 20%, senza ancoraggi. Ogni cella indica Rust / OrcaSlicer. I tempi includono avvio e scrittura del G-code. Le due CLI svolgono quantità diverse di lavoro e queste misure non isolano la velocità del motore.

| Motivo | `cube` | `process` | `core` |
|---|---:|---:|---:|
| Cubico adattivo | 3,098 / 189,245 | 3,981 / 167,594 | 7,203 / 219,353 |
| Cubico di supporto | 2,303 / 147,393 | 4,403 / 158,724 | 8,125 / 189,822 |

### Tratteggio incrociato

[Il confronto](../scripts/crosshatch_benchmark.py) usa [crosshatch.json](../examples/crosshatch.json) e la CLI ufficiale OrcaSlicer 2.5.4. A ogni quota controlla la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E del riempimento sparso entro il 2%. Confronta inoltre estremi e punti medi con il tratto più vicino, nei due sensi, entro 0,02 mm dopo il centraggio dei modelli. Con `--strict` basta uno scarto fuori soglia per terminare con errore.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, quattro angoli e quattro densità, combinazione, larghezza, sequenza di rotazione, raft e strati da 0,1 mm | 21/21 | 21/21 |
| `--settings`, otto densità fra 3% e 80%, gruppi da una a tre linee con arrotondamento 0%, 40% e 100% | 17/17 | 13/17 |
| `--shapes`, otto solidi a 30° e 45° con origine per corpo | 16/16 | 15/16 |
| `--anchors`, tre direzioni, gruppi da una a tre linee, ancoraggio massimo 0 o 20 mm | 16/18 | 11/18 |

Le prove riutilizzano alcune combinazioni. Entrambi i casi oltre il 2% impiegano tre linee con ancoraggio massimo di 20 mm sul cubo. A 30° lo scarto massimo per strato sul filamento è 4,95%, a 45° è 3,77%. In entrambi i casi cambiano le connessioni fra estremi vicini al bordo. Ulteriori scarti geometrici interessano i gruppi da tre linee su `process.stl`, la densità 80%, `bracket` a 45° e alcuni raccordi in `--anchors`.

Su `process.stl` al 20%, a quota 2,2 mm, l’arrotondamento al 100% riduce la lunghezza da 561,446 a 524,328 mm in Rust e da 561,426 a 524,308 mm in OrcaSlicer. Le linee rettilinee degli strati 9 e 13 mantengono la stessa lunghezza. I test verificano il passaggio da tre strati di transizione a partire dallo strato 8 al 29% a tre strati a partire dal 10 al 30%.

Le 192 prove Rust di `--voids` hanno verificato la ripetibilità e l’assenza di cordoni nei vuoti selezionati con e senza arrotondamento, fino a dieci linee per gruppo. Sono passati anche i 14 confronti delle pareti e degli interstizi e gli 8 delle giunzioni a sciarpa.

Tempi mediani di cinque esecuzioni CLI in ms inclusi avvio ed esportazione. OrcaSlicer svolge ulteriori operazioni di preparazione della stampa. Queste misure non isolano la velocità del generatore di percorsi.

| Modello | Filamento sparso in mm Rust / Orca | Tempo in ms Rust / Orca |
|---|---:|---:|
| Cubo 8 × 8 × 2 mm | 2,97465 / 2,97465 | 2,805 / 158,750 |
| `process.stl` 30 × 30 × 4 mm | 186,64265 / 186,64267 | 8,844 / 191,263 |

### Ancoraggi Cross Hatch sulla cornice

[La prova](../scripts/crosshatch_frame_benchmark.py) confronta il G-code simulato con OrcaSlicer 2.5.4. Usa [una parete Arachne e pulizia da 2 mm](../examples/frame_wipe.json), dieci strati da 0,2 mm senza strati pieni e un foro quadrato da 4 mm. Varia la densità dal 10% al 30% a incrementi di un punto. Lo spessore indica la distanza fra il bordo del foro e il bordo esterno del modello. Con `--baseline /percorso/inspect` si può ripetere il confronto con la versione Rust precedente alla correzione dei ritorni a due intersezioni e delle pieghe Cross Hatch.

Per ogni strato si controllano la distanza dei punti estremi e medi dal percorso opposto in entrambi i versi entro 0,001 mm, il numero di percorsi, la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E del riempimento sparso entro lo 0,5%. Il controllo dell’ordine verifica separatamente inizio e fine di ogni percorso entro 0,025 mm. Un profilo deve rispettare tutti i limiti a ogni quota e superare anche [le verifiche di pulizia e di partenza sul foro](#pulizia-e-deviazioni-su-una-cornice). Si escludono gli attraversamenti del foro durante riempimento, viaggi e pulizie. Con `--strict` il primo profilo discordante rende negativa la prova.

| Spessore | Strati entro 0,001 mm, prima / ora | Strati nello stesso ordine e verso, prima / ora | Profili con pulizie e partenza concordi, prima / ora | Profili con tutti i controlli superati, prima / ora |
|---|---:|---:|---:|---:|
| 2 mm | 162 / 210 su 210 | 178 / 210 su 210 | 11 / 21 su 21 | 4 / 21 su 21 |
| Altri dieci spessori | 1.215 / 1.623 su 2.100 | 1.438 / 1.619 su 2.100 | 95 / 124 su 210 | 17 / 82 su 210 |

Sulla cornice da 2 mm lo scarto geometrico massimo campionato passa da 1,428733 a 0,000803 mm. Gli scarti massimi per strato sono 0,03819% sulla lunghezza e 0,00183% sul filamento. Al 27% il primo ancoraggio inizia sul lato superiore anziché sul destro. Le pulizie passano da 25 a 27 come nel riferimento. La prova Rust ripetuta spostando il centro da (14, 14) a (12, 12), (100, 100) e (180, 180) mm rispetta le stesse tolleranze per tutte le 21 densità.

La serie esplorativa `--spans`, prima della modifica dei ritorni descritta sotto, prova 1,7, 1,8, 1,9, 2,1, 2,2, 2,5, 2,8, 3, 3,5 e 4 mm. A 2,5 mm passano tutte le 21 densità. A 3 mm la partenza sul foro differisce anche quando il riempimento e i conteggi sono corretti. Per esempio al 12% il primo vettore differisce di 0,170 mm. La regola per scegliere il verso dell’ancoraggio rimane approssimata. A 4 mm e 16% un profilo prima concorde supera la tolleranza geometrica sul secondo strato. A 2,8 mm e 25% la modifica successiva recupera la corrispondenza delle pulizie su due strati e corregge lo scarto geometrico.

Sulla cornice da 2 mm, in una prova separata con tre esecuzioni per densità e `RAYON_NUM_THREADS=2`, la mediana dei tempi mediani CLI è 11,36 ms per Rust e 202,10 ms per OrcaSlicer. I tempi comprendono avvio e I/O e i due programmi svolgono operazioni diverse. Per valutare la variazione rispetto alla versione Rust precedente si sono alternati i due eseguibili con un solo thread, un avvio preliminare e 16 misure per densità. La mediana dei 21 tempi mediani passa da 10,083 a 10,571 ms. Ripetendo il confronto con entrambi gli eseguibili nella stessa cartella, passa da 10,266 a 10,220 ms. La variazione cambia segno fra le due prove. Questi tempi non dimostrano un miglioramento di velocità del motore.

### Ritorni Cross Hatch vicino al foro

La serie usa [lo stesso confronto](../scripts/crosshatch_frame_benchmark.py) e le soglie della sezione precedente. La nuova base è la versione con gli ancoraggi Cross Hatch corretti sulla cornice da 2 mm. Per provare un singolo spessore si usa `--span` con il valore in mm. La serie `--extended` comprende altre sedici misure da 1,65 a 5 mm alle densità 15%, 19%, 20%, 22%, 25%, 27% e 30%.

| Serie | Profili concordi, prima → ora | Strati entro 0,001 mm, prima → ora | Strati nello stesso ordine e verso, prima → ora | Pulizie e partenza concordi, prima → ora |
|---|---:|---:|---:|---:|
| 2 mm | 21 → 21 su 21 | 210 → 210 su 210 | 210 → 210 su 210 | 21 → 21 su 21 |
| Dieci spessori, `--spans` | 82 → 139 su 210 | 1623 → 1887 su 2100 | 1619 → 1883 su 2100 | 124 → 171 su 210 |
| Sedici spessori, `--extended` | 3 → 33 su 112 | 519 → 864 su 1120 | 514 → 859 su 1120 | 32 → 77 su 112 |
| Totale | 106 → 193 su 343 | 2352 → 2961 su 3430 | 2343 → 2952 su 3430 | 177 → 269 su 343 |

La cornice da 1,9 mm è inclusa in `--spans`. Su questo modello si passa da 1 a 21 profili conformi su 21. Al 19% sul primo strato due raccordi di uguale lunghezza lasciavano libero un tragitto di 9,669 mm lungo due angoli esterni. Ora il riempimento forma due percorsi separati. La lunghezza XY passa da 33,752 a 26,658 mm, contro 26,655 mm nel riferimento. Il filamento passa da 1,00215 a 0,79151 mm, come nel riferimento a cinque decimali. Il massimo errore relativo per strato su E scende dal 26,61253% allo 0,00112%.

A 2,8 mm e densità 27%, sugli strati rettilinei la prima riga intera passa a circa 0,353 mm dal contorno usato per il raccordo. Un ritorno sul bordo superiore del foro collega le due serie di righe interrotte. Al 28% rimangono circa 0,251 mm. Il controllo della distanza impedisce di depositare il secondo tratto troppo vicino al primo.

Tutti i profili già conformi restano entro le tolleranze. Sui 343 profili la mediana dello scarto geometrico massimo campionato passa da 0,793325 a 0,000694 mm. Lo scarto geometrico massimo rimane 1,602922 mm. L’errore relativo massimo sul filamento per strato passa dal 26,61253% al 6,62330%, ora a 1,95 mm e 19%. I profili con almeno uno strato oltre il 5% passano da 29 a 7.

Restano 150 profili discordanti. A 3 mm persiste lo scarto sulla partenza della parete del foro, a 4 mm e 16% quello sull’ancoraggio del secondo strato. Non si osservano attraversamenti del foro. I 343 G-code di simulazione Rust coincidono byte per byte con uno e quattro thread.

Sulla cornice da 1,9 mm con tre esecuzioni per densità e `RAYON_NUM_THREADS=2`, la mediana dei 21 tempi mediani CLI è 10,30 ms per Rust e 186,92 ms per OrcaSlicer 2.5.4. I tempi comprendono avvio e I/O e i due programmi svolgono operazioni diverse. In una prova separata con un solo thread, alternando le due versioni Rust dopo un avvio preliminare e misurando 16 esecuzioni per versione e densità, la mediana passa da 9,984 a 9,934 ms. La mediana delle variazioni percentuali per densità è −0,026%. I tempi risultano sostanzialmente invariati.

### Zig zag e Linea

[Il confronto](../scripts/zigzag_benchmark.py) legge i G-code del simulatore e di OrcaSlicer 2.5.4 per i quattro motivi sparsi a partire dal [profilo di prova](../examples/lockedzag.json). Controlla a ogni quota larghezza media ponderata entro 0,001 mm, lunghezza XY e filamento E entro il 2%. Il controllo geometrico confronta in entrambe le direzioni estremi e punti medi con il tratto più vicino, entro 0,02 mm dopo il centraggio dei modelli. Con `--strict` qualsiasi caso fuori tolleranza causa un errore.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, quattro angoli e quattro densità, combinazione, larghezza, sequenza di rotazione, raft e strati da 0,1 mm | 84/84 | 82/84 |
| `--settings`, simmetria, traslazione, profondità, sovrapposizione, densità e larghezze su `process.stl` | 23/23 | 18/23 |
| `--shapes`, otto solidi a 30° e 45° con origine per corpo | 58/64 | 53/64 |
| `--anchors`, tre direzioni, gruppi da una o tre linee, ancoraggio massimo 0 o 20 mm | 48/48 | 48/48 |

Le quattro prove riutilizzano alcune combinazioni. Sul cubo al 60% a 30° differiscono alcuni raccordi brevi per Zig zag e Zig zag incrociato. Tutti i cinque scarti geometrici in `--settings` riguardano il motivo a incastro con ancoraggi. I sei casi oltre il 2% riguardano il motivo a incastro su `bracket` e `hole` e Linea su `bracket` e `body-arch`. Lo scarto massimo di filamento su un singolo strato è 9,33% per Linea a 30° su `body-arch`. Il totale sparso è 33,61916 mm in Rust e 34,56685 mm in OrcaSlicer.

Per Linea al 20% sul cubo a 45°, la direzione automatica del ponte interno è 125,21° in entrambi i programmi. Sono passati i 384 controlli Rust di ripetibilità e assenza di cordoni nei vuoti selezionati con `--voids`, i 14 confronti delle pareti e degli interstizi e gli 8 sulle giunzioni a sciarpa.

Tempi mediani di cinque esecuzioni CLI in ms sul cubo da 8 × 8 × 2 mm e su `process.stl` da 30 × 30 × 4 mm. Includono avvio ed esportazione. OrcaSlicer svolge ulteriori operazioni di preparazione della stampa. Le misure non isolano la velocità del generatore di percorsi.

| Motivo | Cubo Rust / Orca | `process` Rust / Orca |
|---|---:|---:|
| Zig zag | 2,496 / 165,737 | 3,957 / 169,673 |
| Zig zag incrociato | 2,430 / 165,819 | 3,842 / 174,328 |
| Zig zag a incastro | 3,685 / 172,001 | 6,135 / 178,908 |
| Linea | 2,425 / 175,404 | 5,020 / 169,613 |

### Nido d’ape e reticolo laterale

[Il confronto](../scripts/honeycomb_benchmark.py) legge il G-code prodotto dal simulatore e da OrcaSlicer 2.5.4 per i quattro motivi sparsi del [profilo di prova](../examples/honeycomb.json). Confronta a ogni quota la presenza dei percorsi, la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E entro il 2%. Per la geometria misura in entrambi i sensi la distanza di estremi e punti medi dalla linea più vicina dopo aver allineato i centri dei modelli. Con `--strict` anche uno scarto geometrico oltre 0,02 mm causa un errore.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, quattro direzioni, quattro densità, combinazione, larghezza, sequenza di rotazione, raft e strati da 0,1 mm | 84/84 | 83/84 |
| `--settings`, inclinazioni, chiusura delle celle, gruppi e arrotondamento su `process.stl` | 20/20 | 14/20 |
| `--shapes`, otto solidi a 30° e 45° con origine per corpo | 62/64 | 56/64 |
| `--anchors`, da una a tre linee, tre direzioni, ancoraggio massimo 0 o 20 mm | 60/72 | 38/72 |

Le prove riutilizzano alcune combinazioni di impostazioni. Sul cubo al 60% con nido d’ape piano a 45°, un raccordo breve dello strato 4 si trova sul lato superiore in Rust e sul lato destro in OrcaSlicer. Su `terrace.stl` restano differenze ai bordi del ponte interno dello strato 8. Per il nido d’ape a 45° lo scarto di filamento su quello strato è del 16,52%, con un totale sparso di 27,92682 mm in Rust e 27,95787 mm in OrcaSlicer sull’intero pezzo. Tutti i 12 casi oltre la soglia del 2% nella prova degli ancoraggi usano il massimo di 20 mm.

Le 576 prove Rust di `--voids` hanno verificato la ripetibilità del file e l’assenza di cordoni sparsi attraverso i vuoti selezionati. Includono gruppi fino a dieci linee, arrotondamento al 100% e celle chiuse. Sono passati anche i 14 confronti delle pareti e degli interstizi e gli 8 sulle giunzioni a sciarpa.

Tempi mediani di cinque esecuzioni CLI in ms sul cubo da 8 × 8 × 2 mm e su `process.stl` da 30 × 30 × 4 mm. Includono avvio ed esportazione. OrcaSlicer esegue ulteriori operazioni di preparazione della stampa. Queste misure non isolano la velocità del generatore di percorsi.

| Motivo | Cubo Rust / Orca | `process` Rust / Orca |
|---|---:|---:|
| Nido d’ape | 2,701 / 161,556 | 8,167 / 168,005 |
| Nido d’ape 3D | 2,750 / 165,534 | 8,255 / 170,884 |
| Nido d’ape laterale | 3,173 / 161,137 | 3,717 / 159,676 |
| Reticolo laterale | 2,649 / 161,901 | 3,918 / 185,275 |

### Densità adattiva

[Il confronto](../scripts/adaptive_density_benchmark.py) usa [adaptive_density.json](../examples/adaptive_density.json), la CLI Rust in release e OrcaSlicer 2.5.4 per Linux. Per il riempimento sparso si verifica su ciascuno strato la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E entro il 2%. Si controllano anche la quota Z e la presenza di materiale sullo stesso strato. Il confronto geometrico verifica, nei due sensi, che estremi e punti medi di ogni segmento siano entro 0,02 mm dalla traiettoria più vicina dopo il centraggio dei pezzi. Con `--strict` il comando termina con errore se uno dei due controlli fallisce.

| Prova | Larghezza, XY ed E | Geometria |
| --- | ---: | ---: |
| Cubo, tre motivi, sette modalità e tre gradienti | 63/63 | 63/63 |
| Giroide, otto modifiche per modalità | 56/56 | 55/56 |
| Blocco da 24 × 24 × 20 mm, tre motivi e sette modalità | 21/21 | 19/21 |
| Giroide su sette forme in ciascuna modalità | 46/49 | 40/49 |
| **Totale** | **186/189** | **177/189** |

La serie `--settings` cambia una sola impostazione alla volta rispetto al profilo iniziale. Verifica angolo, combinazione, due linee per gruppo, densità interna al 40% o al 20%, ottimizzazione del giroide, ancoraggi e raft. Nella serie `--depth` le due differenze geometriche riguardano Schwarz D e Fischer–Koch con gusci a gradini. Per il giroide con gusci a gradini, la lunghezza del percorso sparso sullo strato 50 è 149,474 / 149,458 mm (Rust / OrcaSlicer). Includere i collegamenti brevi fra gusci porta il consumo totale del giroide da 550,758 a 561,188 mm di filamento in Rust, contro 561,188 mm nel riferimento.

I tre casi oltre la soglia del 2% sono `distance_warp_bracket` e due prove su `terrace`. Sul pezzo a L lo scarto massimo su E supera di poco la soglia e viene arrotondato a 2,000% nel rapporto. Sulla terrazza raggiunge il 15,056% con `smooth_blend` e il 6,770% con `normal_y`. Con `smooth_blend` il totale sparso è 18,29861 / 18,29155 mm. Il confronto strato per strato evidenzia quindi scarti locali poco visibili nel totale. La prova `--voids` verifica la ripetibilità e l’assenza di attraversamenti dei vuoti di controllo in 336 configurazioni Rust.

Tempi mediani su cinque esecuzioni CLI sul blocco da 30 × 30 × 4 mm con giroide al 20% all’esterno, 5% all’interno, gradiente lineare e ancoraggi disattivati. Includono avvio, lettura ed esportazione. OrcaSlicer esegue ulteriori operazioni di preparazione alla stampa. Il confronto non isola il tempo del generatore e non misura la resistenza meccanica.

| Modalità | Filamento sparso in mm, Rust / OrcaSlicer | Mediana CLI in ms, Rust / OrcaSlicer |
| --- | ---: | ---: |
| `distance_warp` | 152,60675 / 152,60670 | 64,564 / 221,819 |
| `smooth_blend` | 109,75629 / 109,75627 | 42,493 / 179,490 |
| `stepped_shells` | 82,26979 / 82,26968 | 27,552 / 174,820 |
| `lobes` | 171,11678 / 171,11673 | 66,155 / 223,308 |
| `normal_z` | 143,59950 / 143,59957 | 78,910 / 227,269 |
| `normal_y` | 101,01574 / 101,01571 | 58,743 / 234,285 |
| `normal_x` | 117,32816 / 117,32819 | 63,322 / 196,560 |

### Giroide, Schwarz D e Fischer–Koch

[La prova](../scripts/tpms_benchmark.py) confronta il G-code per il riempimento sparso con OrcaSlicer 2.5.4. Include il giroide normale, la variante sperimentale `gyroid_optimized`, Schwarz D e Fischer–Koch. Controlla le quote Z entro 0,00001 mm, la presenza del ruolo, la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E entro il 2% su ogni strato. La colonna geometria confronta nei due sensi estremi e punti medi di ogni segmento entro 0,02 mm. Con `--strict` anche una differenza geometrica fa fallire la prova.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, densità 10–60%, direzioni 0°, 30°, 45°, 90°, combinazione, larghezza, sequenza di rotazione, raft e strati da 0,1 mm | 84/84 | 82/84 |
| `--shapes`, otto solidi a 30° e 45° con origine per corpo | 60/64 | 41/64 |
| `--anchors`, da una a tre linee per gruppo, tre direzioni, ancoraggio massimo 0 o 20 mm | 59/72 | 38/72 |

Nella prova degli ancoraggi passano tutti i 36 casi con ancoraggi disattivati e tutti i 12 casi a linea singola con ancoraggi attivi. I 13 casi oltre soglia usano più linee con ancoraggi. Sulla terrazza i quattro scarti oltre soglia riguardano il riempimento residuo accanto al ponte. Per il giroide a 30° il filamento dello strato peggiore differisce del 23,26%, mentre il totale sparso è 20,09466 mm in Rust e 20,11369 mm in OrcaSlicer. I 384 casi Rust di `--voids` verificano la ripetibilità del file e l'assenza di cordoni sparsi attraverso i vuoti di controllo.

Tempi mediani di cinque esecuzioni CLI in ms sul cubo da 8 × 8 × 2 mm e su `process.stl` da 30 × 30 × 4 mm, con il [profilo di prova](../examples/gyroid.json). Includono avvio ed esportazione. La CLI di OrcaSlicer completa operazioni aggiuntive rispetto al simulatore.

| Motivo | Cubo Rust / Orca | `process` Rust / Orca |
|---|---:|---:|
| Giroide | 3,023 / 206,181 | 15,936 / 221,726 |
| Schwarz D | 3,139 / 156,242 | 27,187 / 237,594 |
| Giroide con ottimizzazione Z | 4,255 / 185,343 | 21,193 / 187,675 |
| Fischer–Koch | 3,354 / 161,035 | 22,670 / 177,381 |

### Riempimento separato per corpo

[Il confronto](../scripts/separated_benchmark.py) con OrcaSlicer 2.5.4 applica [separated_infills.json](../examples/separated_infills.json). La prova usa il 20% di densità, ancoraggi disattivati e risoluzione di 0,001 mm, salvo le variazioni indicate. Confronta sul G-code per ruolo e strato le quote Z entro 0,00001 mm, la presenza, la larghezza media ponderata entro 0,001 mm, la lunghezza XY e il filamento E entro il 2%. Per la geometria allinea una volta sola l'intero STL, quindi confronta gli estremi e il punto medio di ciascun segmento in entrambi i sensi entro 0,02 mm. Con `--strict` anche uno scarto di sola geometria fa fallire la prova.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| `islands`, undici motivi a 0° e 30°, origine comune o per corpo | 44/44 | 43/44 |
| `--shapes`, sette parti sfalsate, parte dentro un foro, arco con e senza cubo sotto | 44/44 | 33/44 |
| `--shells`, arco al 32%, 1–5 strati inferiori, 1–3 pareti, larghezze di 0,4 e 0,48 mm | 25/25 | 25/25 |
| `--surfaces`, Hilbert e due spirali, tre origini, solido interno e due facce esterne | 27/27 | 27/27 |
| `--interactions`, ancoraggi, doppie linee, triple arrotondate, rotazione e combinazione | 52/55 | 36/55 |

Su `islands` al settimo strato la griglia separata a 30° ha un collegamento in più da 0,109 mm per cubo. Gli scarti di filamento oltre soglia nelle prove combinate riguardano il tri-esagono triplo (2,49%), il cubico a quarti doppio (2,32%) e Hilbert doppio (2,69%). Sul concentrico a strati combinati, con passo di 0,35708 mm e altezza di 0,4 mm la larghezza passa a 0,44292 mm e i due programmi consumano 9,19810 mm di filamento sparso.

Sopra l'apertura dell'arco con due pareti da 0,4 mm e tre strati inferiori le linee sparse si fermano a 0,796, 0,796 e 0,111 mm dal bordo dell'apertura. Con una parete da 0,48 mm le distanze diventano 0,486, 0,486 e 0,111 mm. Calcolare la sovrapposizione sul passo della parete più interna riduce lo scarto massimo per strato nella lunghezza XY dei 25 casi dall'1,022% allo 0,050%.

Mediane di cinque esecuzioni CLI in ms su `order-large.stl` con dodici cubi a 30°. I tempi includono l'avvio e i file. La CLI di OrcaSlicer esegue anche operazioni che il simulatore non implementa.

| Motivo | Origine comune Rust / Orca | Per corpo Rust / Orca |
|---|---:|---:|
| Griglia | 8,750 / 202,100 | 9,940 / 245,346 |
| Cubico | 8,584 / 241,154 | 7,726 / 202,551 |
| Hilbert | 8,827 / 223,632 | 8,845 / 197,588 |
| Corde di Archimede | 26,800 / 284,175 | 17,120 / 191,438 |

### Hilbert, corde di Archimede e spirale a otto punte

[La prova](../scripts/plane_benchmark.py) confronta il G-code per ruolo e strato con OrcaSlicer 2.5.4. Verifica quote Z, presenza, larghezza media ponderata entro 0,001 mm, lunghezza XY ed estrusione E entro il 2%. Per la geometria confronta nei due sensi estremi e punti medi di ogni segmento entro 0,02 mm. Con ordine imposto controlla anche inizio e fine. Per la calibrazione verifica che l'ultimo percorso parta dal centro. Il confronto geometrico non richiede lo stesso ordine degli spostamenti intermedi.

| Prova | Larghezza, XY ed E | Geometria |
|---|---:|---:|
| Cubo, quattro ruoli, angoli di 0°, 30°, 45° e 90°, ordini forzati e calibrazione | 57/57 | 57/57 |
| `--centers`, tre origini su isole, arco e terrazza, sopra e sotto | 54/54 | 45/54 |
| `--anchors`, 1–3 linee sparse, fattore 75%, ancoraggi a 0 e 20 mm | 49/54 | 46/54 |
| `--shapes`, sei solidi e quattro ruoli a 30° | 70/72 | Non misurata |

La differenza di posizione nella prova delle origini riguarda le facce superiori della terrazza. Nei gruppi da due linee restano differenze nei collegamenti di Hilbert e Archimede. La cornice di `hole.stl` conserva la curva interna quando il materiale ha spazio per più di due passi. Nei tre casi lo scarto massimo per strato sul filamento del solido interno è sceso dal 24,96% all'1,50% circa.

Sulla terrazza i sei angoli dei ponti interni coincidono entro 0,1°. Agli strati 8 e 18 Hilbert e la spirale a otto punte danno 120°. Le corde di Archimede danno rispettivamente 126,19° e 41,84°. Per Hilbert e la spirale a otto punte il filamento sparso residuo allo strato 8 differisce ancora del 26,32% e del 5,36% rispettivamente. Sommando tutti gli strati, gli scarti scendono sotto lo 0,14%. Il controllo Rust `--voids` ripete ogni esportazione a linea singola e a gruppi con arrotondamento. In 288 configurazioni il G-code è ripetibile e nessuna linea sparsa attraversa i vuoti di controllo.

Tempi mediani in ms su cinque esecuzioni di `process.stl` (30 × 30 × 4 mm) con `resolution=0.001`, angolo di 30° e ancoraggi disattivati. Ogni prova cambia il motivo del solo ruolo indicato. I tempi includono avvio dei processi ed esportazione. La CLI ufficiale svolge anche operazioni assenti dalla simulazione.

| Motivo | Sparso Rust / Orca | Superiore Rust / Orca |
|---|---:|---:|
| Hilbert | 6,572 / 174,232 | 10,420 / 279,231 |
| Corde di Archimede | 31,254 / 201,361 | 16,771 / 239,243 |
| Spirale a otto punte | 4,683 / 173,702 | 4,896 / 192,599 |

### Ancoraggi e motivi sparsi

[La prova](../scripts/infill_benchmark.py) parte da [anchors.json](../examples/anchors.json). Confronta il rettilineo alternato e allineato, la griglia, i triangoli, il tri-esagono, il cubico e il cubico a quarti. Per ogni motivo verifica otto coppie di lunghezze e limiti. Varia anche angolo, rotazione per strato, densità, larghezza, altezza, combinazione e raft. Sul cubo da 8 × 8 × 2 mm passano **105 configurazioni su 105**, per 448 strati con riempimento sparso. Si controllano tutte le quote Z entro 0,00001 mm, la presenza del ruolo e la larghezza media ponderata per strato entro 0,001 mm. La lunghezza XY e il filamento devono concordare entro il 2% su ogni strato. Gli scarti massimi sono 1,110% e 1,088%, entrambi sulla griglia con rotazione.

Nei 56 casi con limite zero si confrontano anche le posizioni delle righe, indipendentemente da ordine e verso. Si verifica il numero di segmenti e la distanza in entrambi i sensi da estremi e punti medi, con tolleranza 0,02 mm. I raccordi lungo il bordo del quadrato lunghi al massimo due passi si misurano separatamente. L'errore massimo delle righe è 0,00070 mm. Includendo i raccordi passano **52 casi su 56**. L'opzione facoltativa `--strict` segnala i quattro scarti oltre soglia e termina con errore. Sono la griglia a 30° (0,02747 mm), la griglia con rotazione (0,04309 mm), i triangoli al 35% (0,21758 mm) e il tri-esagono con larghezza di 0,45 mm (0,35595 mm).

Con `--shapes` si confrontano due angoli su sei forme. Passano **82 casi su 84** entro le stesse soglie di larghezza, lunghezza e consumo per strato, contro 70 nella versione precedente. Sulla terrazza passano 14 casi su 14. Restano fuori due configurazioni a triangoli, l'isola annidata a 30° (2,346% in XY e 2,328% sul filamento) e la staffa a 0° (2,664% e 2,676%).

Lo script conta anche i percorsi sparsi continui per strato. Un cambio di ruolo o una distanza superiore a 0,001 mm fra due estremi consecutivi inizia un nuovo percorso. Il numero coincide su tutti gli strati in **78 casi su 84** (prima 74). La prova misura separatamente la continuità perché due percorsi di uguale lunghezza possono richiedere un numero diverso di spostamenti. Con griglia a 30° attorno al foro quadrato, il quinto strato passa da quattro percorsi a due, come in OrcaSlicer. I ritorni seguono la parete Arachne e misurano, insieme alle righe, 34,773 / 34,766 mm. La distanza minima fra le linee centrali sul raccordo è 0,28993 / 0,28990 mm. Sul lato rettilineo esterno resta almeno 0,303 mm.

Il controllo `--voids` ripete l'esportazione Rust su foro, isola annidata, staffa e isole separate. Tutte le **336 configurazioni** danno file identici tra due esecuzioni e nessun tratto sparso attraversa le zone escluse.

Nella versione qui misurata il percorso partiva dall'estremo libero più vicino all'ugello. Il [confronto successivo](#ordine-e-verso-dei-percorsi-sparsi) verifica anche l'ordine delle altre catene. Per isolare l'effetto dell'ordine di visita si confrontano due versioni Rust con gli stessi ancoraggi, su sette forme e sette motivi. Gli spostamenti diminuiscono in 36 casi su 49, restano uguali in 11 e aumentano in due, al massimo di 2,912 mm. Sul modello `process` con griglia e una parete il percorso a vuoto scende da 6.050,320 a 1.062,475 mm. La versione con due pareti usa i parametri della tabella Classic in apertura.

Con `--timings` si misurano cinque esecuzioni per configurazione, verificando che il G-code Rust sia riproducibile. Tempi mediani delle CLI in release, compresi avvio ed esportazione. La CLI Rust produce una simulazione su stdout. OrcaSlicer scrive file e statistiche. Le misure non isolano la velocità del solo algoritmo. Ogni coppia riporta Rust / OrcaSlicer. Il filamento riguarda il solo riempimento sparso e gli spostamenti includono l'intero modello, escluso il posizionamento iniziale.

| Motivo su `process` | CLI ms | Filamento mm | Spostamenti mm |
|---|---:|---:|---:|
| Rettilineo | 3,901 / 183,726 | 214,7418 / 214,7418 | 780,549 / 881,874 |
| Rettilineo allineato | 3,561 / 185,236 | 214,7418 / 214,7418 | 780,345 / 997,954 |
| Griglia | 4,292 / 216,801 | 215,2843 / 215,2845 | 1.057,800 / 4.220,753 |
| Triangoli | 3,382 / 174,805 | 211,5036 / 211,5036 | 849,408 / 860,966 |
| Tri-esagono | 3,449 / 171,883 | 206,8103 / 206,8103 | 638,836 / 626,828 |
| Cubico | 7,643 / 186,270 | 207,1010 / 207,0859 | 939,249 / 978,361 |
| Cubico a quarti | 3,900 / 169,840 | 212,8645 / 212,7662 | 958,314 / 882,018 |

Il tubo alto 40 mm ha 200 strati. Con `--timings` si usano `long-tube.stl` e `anchors.json` a 30°. Lo scarto di filamento sparso è inferiore all'1,2% per tutti e tre i motivi. Con i triangoli Rust richiede circa 601 mm di spostamenti in più sul modello completo.

| Motivo su `long-tube` | CLI ms | Filamento mm | Spostamenti mm |
|---|---:|---:|---:|
| Griglia | 49,022 / 614,609 | 657,9836 / 657,8836 | 5.183,660 / 7.298,841 |
| Triangoli | 44,504 / 663,111 | 700,5769 / 709,0274 | 5.907,444 / 5.306,004 |
| Cubico | 42,217 / 596,538 | 616,2988 / 617,0058 | 4.724,655 / 5.393,823 |

Per isolare il riuso dei contorni si sono alternati tre eseguibili Rust in release con gli stessi parametri. Ogni colonna riporta la mediana di 30 esecuzioni dopo quattro di riscaldamento, con output verso il dispositivo nullo. La prima versione precede gli smussi e i nuovi ancoraggi. La seconda applica le correzioni e ricalcola i contorni a ogni strato. La terza riusa il contorno sulle sezioni identiche. Le differenze sulle stampe brevi risentono dell'avvio della CLI e del carico della macchina.

| Modello e motivo | Prima, ms | Correzioni, ms | Correzioni e riuso, ms |
|---|---:|---:|---:|
| `long-tube`, griglia | 71,130 | 70,805 | 44,096 |
| `long-tube`, triangoli | 70,026 | 68,985 | 44,176 |
| `long-tube`, cubico | 66,513 | 63,836 | 39,797 |
| `terrace`, griglia | 4,115 | 3,888 | 4,106 |
| `hole`, griglia | 2,247 | 2,566 | 2,530 |
| `cylinder`, cubico | 12,716 | 13,050 | 12,875 |

Con e senza riuso il G-code coincide byte per byte in **240 configurazioni**. La prova incrocia cinque motivi, combinazione attiva e disattiva e otto forme (`hole`, `nested`, `bracket`, `cylinder`, `terrace`, `step`, `tall-arch`, `process`). Per ogni combinazione si parte da `anchors.json` a 30°, si ripete a 17° con sovrapposizione nulla e infine con rotazione `0,30,87` e larghezza sparsa di 0,45 mm.

Il calcolo degli ancoraggi ha un costo. Con [combined_infill.json](../examples/combined_infill.json) e la griglia su `process` la mediana Rust nella prova iniziale è passata da 2,245 a 2,592 ms. Sul cilindro passa da 19,306 a 20,912 ms. Con lo stesso profilo rettilineo, sulla forma annidata passa da 3,457 a 3,775 ms. Sono 30 coppie di esecuzioni alternate dopo quattro di riscaldamento, confrontando la versione precedente agli ancoraggi con quella attuale e inviando l'output al dispositivo nullo.

### Rinforzo delle pareti inclinate

Il [confronto dei gusci](../scripts/vertical_shell_benchmark.py) legge i G-code di Rust e OrcaSlicer 2.5.4. Il [profilo](../examples/vertical_shells.json) usa due pareti Arachne da 0,4 mm, quattro strati per lato da 0,2 mm, direzioni iniziali a 0° e riempimento rettilineo al 20%. Le 20 rampe alte 4 mm hanno una sola parete mobile. Lo spostamento orizzontale per strato varia da 0,1 a 1 mm a passi di 0,1 mm nei due versi. Ogni geometria viene provata con tutti e quattro i valori di `ensure_vertical_shell_thickness`.

Si confrontano le quote Z entro 0,0001 mm e la presenza per strato dei sei ruoli di riempimento, superfici e ponti. Lo scarto sul filamento è la somma degli scarti assoluti per strato e ruolo, divisa per il consumo totale di riferimento di questi ruoli. Ogni lavoro deve rispettare l'1%. Per le rampe si controlla anche la posizione X dell'estremità destra delle linee orizzontali sparse più lunghe di 3 mm, ordinate per Y e misurate dal lato sinistro fisso. La tolleranza è di 0,001 mm. Il controllo riguarda gli strati 5, 7, 9, 11, 13 e 15. La serie `--models` usa 12 forme diverse e omette solo quest'ultimo controllo.

| Serie | Ruoli uguali | Tutti i controlli | Scarto mediano | Scarto massimo | CLI Rust / OrcaSlicer in ms |
|---|---|---|---|---|---|
| Rampe | 80/80 | 80/80 | 0,1667% | 0,7288% | 6,68 / 218,40 |
| Altre forme | 48/48 | 48/48 | 0,0488% | 0,8578% | 4,91 / 223,47 |

Con il motore precedente la chiave era inattiva. Passava un solo lavoro su 80, con uno scarto mediano del 7,9738% e 540 estremità su 2400 entro la tolleranza. Ora rientrano tutte le 2400 estremità, con scarto massimo di 0,00046 mm. Sul nono strato di `shell-top-3` la distanza minima tra il bordo destro e il termine di una riga sparsa è 1,6964 mm in Completo, 2,4179 mm in Moderato e 0,7214 mm nelle altre due modalità. I valori di riferimento sono rispettivamente 1,696, 2,418 e 0,721 mm.

Nella simulazione `shell-top-9` con `none` lo strato 17 ha una fascia tra il ponte e la faccia superiore. Un singolo cordone da 0,383 mm sostituisce 24 brevi estrusioni. A pendenza inversa il ponte lungo il bordo libero si arresta prima della faccia finale.

Nella serie con geometrie diverse, i quattro casi di `recess` mancavano del solido interno al settimo strato. La copertura dell'incavo quadrato da 4 mm ora si estende per distanza, con angoli arrotondati. Resta solido in tutti e quattro gli angoli. Il controllo dei ruoli e del consumo non implica lo stesso numero di tratti. In modalità Completo, al settimo strato, il ponte è composto da 35 segmenti in Rust contro 64 nel riferimento, con 3,4358 e 3,4268 mm di filamento. Le parti di solido agli angoli consumano 0,0744 e 0,0240 mm.

I tempi includono avvio ed esportazione e riportano la mediana delle mediane di tre avvii. Gli eseguibili svolgono operazioni diverse. Per ogni configurazione i tre G-code Rust devono coincidere byte per byte. I risultati riguardano simulazioni e non misurano la resistenza meccanica o la qualità di stampa.

### Inserimento di strati solidi

[Il confronto](../scripts/solid_layer_benchmark.py) legge i G-code Rust e OrcaSlicer 2.5.4. Il [profilo di partenza](../examples/solid_layers.json) usa due pareti, due strati di fondo e due di copertura, riempimento rettilineo al 20% e `extra_solid_infills` impostato a `5#2`.

Il controllo richiede lo stesso numero di strati e le stesse quote Z entro 0,0001 mm. Per ciascuno strato confronta la presenza di sei ruoli, ossia sparso, solido interno, ponte interno, faccia inferiore, faccia superiore e ponte esterno. Somma gli scarti assoluti di filamento per strato e ruolo e li divide per il consumo di riferimento dei sei ruoli. Ogni prova richiede uno scarto entro l’1% e la corrispondenza dei ruoli. La variante `--steps` verifica anche gli appoggi. L’opzione `--strict` rende bloccante ogni mancata corrispondenza.

| Serie | Strati con ponti interni uguali | Ruoli uguali | Scarto mediano | Scarto massimo | Tutti i controlli | CLI Rust / OrcaSlicer in ms |
|---|---:|---:|---:|---:|---:|---:|
| Cubo da 8 × 8 × 2 mm | 40/40 | 40/40 | 0,0001% | 0,4629% | 40/40 | 3,25 / 194,38 |
| 15 forme, due sequenze | 30/30 | 30/30 | 0,1354% | 1,1740% | 28/30 | 4,67 / 203,64 |
| Gradino, tre conteggi di pareti e otto densità | 24/24 | 24/24 | 0,2688% | 0,8134% | 24/24 | 4,06 / 216,31 |

I tempi riportano la mediana delle mediane di tre avvii per configurazione. Includono avvio ed esportazione, con operazioni diverse nelle due CLI. Le tre simulazioni Rust dello stesso caso devono essere identiche byte per byte.

- Sul cubo, il quinto strato di `5#2` diventa un ponte interno dopo un anello di appoggio al quarto. Il sesto strato riceve solido interno ordinario. Il consumo per i sei ruoli è 28,19150 mm in Rust e 28,19148 mm in OrcaSlicer. Senza inserimenti è 20,46586 mm in entrambi. La prova include raft, gusci disattivati, densità 0% e 100%, strati combinati, rotazioni e intervalli sovrapposti.
- Con strati da 0,1 mm e `4#2`, l’esame del solo strato sottostante produceva ponti ai livelli 4, 8, 12, 16 e 19. Il controllo della profondità li sostituisce con solido ordinario come nel riferimento. Con `4,7,11,16` e cordone da 0,37 mm i ponti sono al 7°, 11° e 16° strato. Portando la larghezza a 0,38 mm il settimo torna solido ordinario.
- Con `--models` il ripiano di `stair` da due pareti al 20% riceve un ponte al nono strato e solido ordinario al decimo con `5#2`. Restano sopra l’1% la cornice `hole` con `5#2` (1,1740%) e il tubo `tube` con `3,7#2,12` (1,0952%). Lo scarto sulla cornice si concentra nello sparso (0,4953 mm contro 0,4777 al terzo strato) e quello sul tubo nei passaggi pieni (12,0467 mm contro 11,8670 al secondo strato). Le stesse differenze si osservano su questi due strati anche disattivando gli inserimenti.
- Con `--steps` la mediana delle coordinate X degli estremi sinistri dei segmenti di ponte interno lunghi più di 5 mm al nono strato, misurata rispetto al bordo sinistro del gradino, coincide entro 0,001 mm in 24 casi su 24. Lo scarto massimo è 0,00048 mm. Con due pareti al 20% l’appoggio passa da 3,6822 mm a 2,4688 mm contro 2,4690 mm nel riferimento. Prima della correzione, in nove casi la sottrazione del ponte lasciava una striscia di larghezza inferiore a un milionesimo di millimetro. La sovrapposizione con la parete la trasformava in 16–20 tratti superflui di solido interno. Il ritaglio usa ora la maschera originale del ponte e scarta questi residui prima di applicare la sovrapposizione. La misura degli estremi non verifica tutte le singole svolte.

### Combinazione del riempimento

[Lo script di confronto](../scripts/combined_infill_benchmark.py) usa [il profilo al 20%](../examples/combined_infill.json), lo ripete al 100% e varia la profondità dei gusci, il limite in mm o %, l'altezza del primo strato, la correzione di Z, il raft, le rotazioni, le larghezze e la stiratura. La soglia minima per le aree sparse è impostata esplicitamente a 0 mm². La prova `small_area` la porta a 15 mm² per convertire in solido il nucleo del pilastro.

**51 casi su 51** superano i controlli. Per ogni strato devono coincidere insieme dei ruoli, quota Z e altezze dei cordoni per ruolo entro 0,00001 mm. Sul riempimento sparso e sul solido interno si confrontano larghezza media ponderata, lunghezza XY ed estrusione per ruolo e strato entro il 2%. L'errore massimo osservato è rispettivamente 1,88%, 1,90% e 1,16%. Per le righe rettilinee la direzione del tratto più lungo deve concordare entro 0,02° a meno del verso. Lo scarto peggiore è 0,0072°. Per gli anelli quadrati si controllano entrambi gli assi. Con la stiratura su tutti i solidi si verificano anche le quote dove il ruolo è presente.

Sul cubo da 8 × 8 × 2 mm il confronto con OrcaSlicer dà i valori seguenti. Ogni coppia riporta Rust / OrcaSlicer e solo il ruolo indicato. Al 20% si combinano i gruppi 4–5 e 6–7. Al 100% si combinano quattro coppie tra il secondo e il nono strato. Le facce superiore e inferiore restano separate.

| Ruolo | Combinazione | Percorso XY mm | Filamento mm |
|---|---|---:|---:|
| Sparso al 20% | Spenta | 97,342 / 97,330 | 2,8902 / 2,8902 |
| Sparso al 20% | Accesa | 47,600 / 47,594 | 2,4868 / 2,4868 |
| Solido interno al 100% | Spenta | 1177,306 / 1177,152 | 35,9760 / 35,9760 |
| Solido interno al 100% | Accesa | 676,554 / 676,560 | 35,9550 / 35,9550 |

Con `--shapes` coincidono le quote, i ruoli e le altezze su **36 casi su 36**, 18 geometrie con due densità. Il consumo per ruolo è diagnostico in questa serie. Con i ritorni sul contorno, al 20% lo scarto di filamento sparso dell'isola annidata scende dal 28,95% allo 0,13% (14,4437 / 14,4245 mm). Sulla staffa concava scende dal 22,39% allo 0,17% (6,1633 / 6,1530 mm) e sul cilindro dall'11,47% a meno dello 0,01% (11,4074 / 11,4074 mm). Sulla terrazza i due motori consumano 19,0463 mm di filamento sparso. Prima della proiezione obliqua Rust ne consumava 19,9044 mm (+4,51%). Lo scarto maggiore per lo sparso è ora sul modello con foro (2,0595 / 2,0334 mm, 1,28%). Al 100% lo scarto massimo di solido interno è il 2,93% sulla staffa. Sui casi `nested` e `cylinder` al 100% si imposta una larghezza del solido di 0,45 mm per entrambi i motori. A 0,4 mm la CLI di riferimento rifiuta il passo adattato.

La combinazione riduce il percorso di stampa sul cubo. Il costo del calcolo dipende anche dalle intersezioni fra strati. Tempi mediani della CLI Rust in release, in millisecondi, per 30 esecuzioni alternate dopo quattro di riscaldamento per configurazione. Il profilo è quello di esempio, variando `infill_combination` e `sparse_infill_density`. Le misure includono avvio ed esportazione verso il dispositivo nullo.

| Modello | 20% spenta / accesa | 100% spenta / accesa |
|---|---:|---:|
| cube | 1,552 / 1,587 | 1,464 / 1,376 |
| process | 2,112 / 2,088 | 4,114 / 4,477 |
| terrace | 2,540 / 3,010 | 1,961 / 1,807 |
| tall-arch | 3,321 / 3,473 | 4,423 / 4,065 |
| cylinder | 12,257 / 20,242 | 3,825 / 3,932 |
| post | 1,992 / 2,067 | 2,166 / 2,042 |

### Orientamento sul piatto

[Il confronto delle direzioni](../scripts/orientation_benchmark.py) usa Arachne e Classic. Per simulare una rotazione dell’istanza in OrcaSlicer 2.5.4 lo script genera un oggetto 3MF con una matrice nell’elemento `build`. Rust riceve un STL con gli stessi vertici e l’angolo ricavato dai coefficienti della matrice in precisione singola. Le rotazioni nominali sono 30°, −40°, 90° e −127,5°. Per esempio a −40° la matrice restituisce circa −40,0000013°. Con un ponte a 40° la somma è negativa, perciò la direzione segue il solido o il fondo. Il test Rust verifica anche la somma esattamente nulla.

Si confrontano le direzioni rispetto al piatto o all’istanza sul blocco da 16 × 16 × 2 mm, le sequenze di rotazione, le facce, la stiratura fissa e relativa, i ponti interni e tre modalità di ponte sopra una luce di 12 mm. Quattro controlli per generatore ruotano la geometria di un blocco da 8 × 8 × 4 mm sugli assi X, Y o Z, con `--ensure-on-bed=1` nel riferimento. La versione precedente di Rust riceve uno STL già ruotato mediante `--baseline`.

| Controllo | Prima | Con orientamento |
|---|---:|---:|
| Configurazioni entro tutte le soglie | 16/72 | 72/72 |
| Direzioni per strato e ruolo | 414/1208 | 1208/1208 |

Per ogni ruolo di riempimento si prendono i tratti lunghi almeno il 99% del più lungo. Si confrontano i due insiemi di angoli in entrambi i versi, modulo 180°, con tolleranza 0,02°. Questo include i lati perpendicolari dell’anello sotto il ponte interno. Si controllano anche la presenza dei ruoli, le quote Z entro 0,00001 mm, i limiti XY per strato rispetto al centro dell’ingombro complessivo entro 0,01 mm e il filamento totale entro il 2%. Scarti massimi rilevati di 0,01434°, 0,000495 mm in XY e 0,8514% sul filamento. Scarto mediano sul filamento di 0,1461%. Su tre esecuzioni per profilo, la mediana dei tempi mediani della CLI è di 3,38 ms in Rust e 215,84 ms in OrcaSlicer. Il caricamento dei file è incluso e i due programmi eseguono operazioni diverse. Il G-code Rust coincide byte per byte nelle tre ripetizioni.

### Pareti e giunzioni sui pezzi ruotati

[La prova delle pareti](../scripts/placed_wall_benchmark.py) usa le stesse quattro rotazioni e dieci strati. Confronta per ogni strato larghezza media ponderata, lunghezza e consumo del ruolo indicato entro il 2,5%. Per le giunzioni si verifica la posizione iniziale rispetto al centro del contorno con tolleranza 0,2 mm. Il confronto iniziale usa la versione con rotazione della mesh prima delle modifiche alle pareti.

| Caso | Prima | Dopo |
|---|---:|---:|
| Nervatura da 0,30 mm, parete esterna | 4/4 | 4/4 |
| Nervatura da 0,28 a 1,30 mm, parete esterna | 3/4 | 4/4 |
| Stessa nervatura, cordone solido all’estremità larga | 0/4 | 4/4 |
| Striscia da 1,10 mm, pareti Arachne e interstizio Classic | 8/8 | 8/8 |
| Cubo, giunzioni allineate, posteriori e più vicine | 19/24 | 24/24 |
| Rettangoli aggiuntivi 16 × 8 e 4 × 8 mm, giunzioni allineate | 7/16 | 14/16 |

I primi cinque gruppi passano da 34 a 44 casi su 44. Sulla nervatura rastremata lo scarto massimo della larghezza media esterna scende da 3,14% a meno di 0,002%. Nella zona solida stretta la lunghezza differisce al massimo dello 0,44%. Qui l’ordine di percorrenza influisce sull’ultima larghezza. Rust lo stima dall’asse della zona. Nel gruppo aggiuntivo `--rectangles`, sul pezzo da 4 × 8 mm restano due giunzioni allineate su un altro vertice. La distanza è di 7,60 mm con Classic a −127,5° e 8,41 mm con Arachne a −40°. Le misure riguardano percorsi simulati.

Confronto separato con la versione precedente all’orientamento, su un solo thread e senza caricare di nuovo lo STL a ogni iterazione. Mediana di sette serie alternate di 2.000 preparazioni ciascuna, in microsecondi per lavoro. Il comando usa `target/release/examples/bench fixtures/transition.stl job 2000` con `RAYON_NUM_THREADS=1`. La modalità `job` richiede un giro di parete, `walls` ne richiede due. Le misure riguardano queste piccole mesh, senza rotazione e senza esportazione.

| Modello e modalità | Prima (µs) | Dopo (µs) |
|---|---:|---:|
| `transition` job | 500,27 | 81,21 |
| `transition` walls | 19,33 | 18,97 |
| `rib` job | 27,14 | 26,64 |
| `cube` job | 29,11 | 24,48 |

### Giunzione precisa

[Il confronto](../scripts/precise_seam_benchmark.py) genera per OrcaSlicer 2.5.4 un progetto 3MF con corpo, parti modificatrici e metadati `precise_seam_type`. Rust usa lo stesso corpo STL, le stesse coordinate dei volumi e la rotazione dell’istanza ricavata dalla matrice 3MF. Le tre scelte Centro, Sinistra e Destra sono provate con Arachne e Classic. Il [profilo](../examples/seams.json) azzera lo spazio di chiusura. Si confrontano dieci strati da 0,2 mm per caso.

Gli anelli devono essere chiusi e coincidere per ruolo e ingombro entro 0,1 mm. Il confronto delle partenze è relativo al centro del pezzo, indipendente dall’ordine di stampa. La tolleranza è 0,002 mm. Per ciascun ruolo di parete e ciascuno strato si verificano anche larghezza media ponderata per lunghezza, lunghezza totale ed estrusione E entro lo 0,5%.

| Caso | Configurazioni | Partenze verificate |
|---|---:|---:|
| Rettangolo 4 × 8 mm a 0°, 30°, −40° e −127,5° | 24 | 240 |
| Spigolo attraversato dal volume alle stesse rotazioni | 24 | 240 |
| Due tratti disgiunti | 6 | 60 |
| Cornice con un foro quadrato | 6 | 120 |
| Tre pareti | 6 | 180 |
| Due volumi in ordine di priorità | 6 | 60 |
| Quota limitata fra 0,5 e 1,5 mm | 6 | 60 |
| Precedenza sulle altre quattro modalità automatiche | 24 | 240 |
| Totale | **102** | **1.200** |

Passano **102 casi su 102**. Le **1.200 partenze** coincidono entro 0,002 mm, con distanza massima di 0,000574 mm e scarto massimo sugli altri tre indicatori inferiore allo 0,013%. La colonna `automatic` indica quante partenze Rust senza modificatori raggiungerebbero gli stessi punti espliciti di OrcaSlicer. Non misura la corrispondenza fra i due algoritmi automatici, che resta 14/16 sui rettangoli della serie separata.

La prova di riuso dei percorsi impiega una torre di 8 × 8 × 100 mm, un thread e dodici coppie di esecuzioni CLI alternate. Si confrontano due build con le stesse scelte di giunzione. Nella prima si ricalcolano i punti e i movimenti a ogni strato in presenza di modificatori. Nella seconda si verifica che anche i volumi mantengano la stessa sezione prima di riutilizzare i percorsi. In tutti e tre i casi l’output simulato è identico byte per byte.

| Volumi sulla torre | Senza riuso, ms | Con riuso, ms |
|---|---:|---:|
| Centro, tutta l’altezza | 21,35 | 18,65 |
| Sinistra e destra, cambio a 49,5 mm | 23,10 | 19,02 |
| Centro, pezzo inclinato di 3° attorno a X | 50,22 | 48,91 |

La mediana include avvio, lettura, preparazione ed esportazione. Sul pezzo inclinato il riuso è disattivato alle quote interessate e la piccola variazione di durata non dimostra un’accelerazione. La verifica separata senza volumi ripete 32 combinazioni di modelli, profili e generatori rispetto alla versione precedente. Restano invariati 30 file simulati e i due messaggi di parete troppo sottile di Classic per `rib` e `short-ribs`.

### Zone di preferenza della giunzione

[La prova](../scripts/seam_zone_benchmark.py) confronta con OrcaSlicer 2.5.4 i tre modificatori Preferisci, Evita e Neutra. Il campione è un prisma di 8 × 8 × 2 mm, dieci strati, una parete da 0,4 mm senza spazio di chiusura. Si provano venti combinazioni di volumi a 0° e sette di queste a 30°, −40° e −127,5°, ciascuna con Arachne e Classic. Si includono regioni disgiunte, finestre ricavate dentro un blocco, un punto preciso prioritario, una zona attiva per soli cinque strati e l’intero perimetro bloccato.

Il controllo di ammissibilità riporta ogni partenza nelle coordinate locali del modello. Verifica il miglior livello di preferenza disponibile su un campionamento indipendente del contorno a passo 0,05 mm, con tolleranza 0,0008 mm per asse per l’arrotondamento del G-code. Le zone sono allineate alla griglia nella geometria di prova. Per il punto preciso si verifica direttamente la posizione. Quando tutto il contorno è bloccato ogni punto è ammesso. Si controllano anche la chiusura e la quota delle pareti, la larghezza media ponderata per lunghezza, la lunghezza e il consumo E. Lo scarto massimo sugli ultimi tre indicatori è inferiore allo 0,008% su tutti i 410 casi, entro il limite dello 0,5%.

Per le quattro modalità deterministiche, `--strict` richiede anche lo stesso punto di partenza entro 0,002 mm. `--require-eligible` richiede ammissibilità e rispetto delle soglie sulle pareti e registra separatamente le differenze di posizione. Nella serie casuale le sequenze di numeri pseudocasuali differiscono. Si richiede solo l’appartenenza alla regione prevista insieme ai controlli sulle pareti.

| Modalità | Casi superati | Partenze Rust ammesse | Partenze entro 0,002 mm dal riferimento |
|---|---:|---:|---:|
| Allineata | 74/82 | 820/820 | 750/820 |
| Allineata sul retro | 72/82 | 820/820 | 730/820 |
| Posteriore | 80/82 | 820/820 | 800/820 |
| Più vicina | 82/82 | 820/820 | 820/820 |
| Casuale | 82/82 | 820/820 | 23/820, dato diagnostico |

Complessivamente **4.100 partenze Rust su 4.100** sono ammesse. Nel confronto deterministico **3.100 su 3.280** coincidono entro 0,002 mm, pari a **308 configurazioni complete su 328**. Gli scarti principali riguardano scelte tra estremi equivalenti, il conteggio dei campioni vicino agli spigoli e il passaggio da uno strato con zona preferita a uno senza. Il massimo di 10,7482 mm si verifica quando i due motori scelgono angoli opposti. Sul caso `height` in modalità posteriore, per entrambi i generatori la curva di OrcaSlicer esce dal tratto preferito di 0,083–0,200 mm sui cinque strati interessati. Rust sceglie un punto interno o sul bordo a ogni quota. Le due deviazioni già note del test automatico `--rectangles` restano riproducibili.

Mediana dei tempi CLI misurati sull’insieme delle 410 configurazioni, una esecuzione per caso e due thread Rayon, 2,78 ms in Rust e 209,23 ms in OrcaSlicer. Comprendono avvio e I/O. Rust carica STL e opzioni, OrcaSlicer apre un progetto 3MF con modificatori e produce anche le statistiche. Questi tempi non misurano il solo calcolo delle giunzioni. Le 102 simulazioni con punti precisi mantengono lo stesso output byte per byte della versione precedente.

### Pittura delle giunzioni

[Il confronto](../scripts/paint_benchmark.py) genera lo stesso elenco di triangoli per entrambi i motori. OrcaSlicer 2.5.4 riceve un 3MF con gli attributi `paint_seam` 4 e 8, Rust lo STL e un JSON legato all’ordine delle facce. Si usa il [profilo senza spazio di chiusura](../examples/seams.json). Il campione ha dieci strati da 0,2 mm e una parete da 0,4 mm. La cornice ha due anelli per strato che si abbinano in base all’ingombro. Si provano sia Classic sia Arachne.

La soglia sulle partenze è 0,002 mm. Per superare un caso devono coincidere tutte le partenze e lo scarto massimo per strato su larghezza media pesata, lunghezza totale e filamento della parete esterna deve restare entro lo 0,5%. Il massimo misurato su queste tre quantità è 0,00755%. I casi con `--random` verificano soltanto gli intervalli permessi e le quantità depositate, perché i semi casuali sono diversi.

| Prova | Configurazioni superate | Partenze entro 0,002 mm |
|---|---:|---:|
| Allineata | 82/82 | 900/900 |
| Allineata sul retro | 74/82 | 820/900 |
| Più vicina | 81/82 | 899/900 |
| Posteriore | 80/82 | 880/900 |
| Totale deterministico | 317/328 | 3.499/3.600 |

Il gruppo senza rotazione raggiunge 1.629/1.680 partenze e quello con angoli di 30°, −40° e −127,5° raggiunge 1.870/1.920. Le cornici con foro quadrato presentano 11 scarti. Dieci riguardano il pareggio in modalità posteriore sul foro Classic e uno la giunzione più vicina in Arachne. Gli altri 90 scarti riguardano spigoli vicini a una zona bloccata. La prova diagnostica sulle pareti rettangolari ruotate senza pittura è distinta da queste serie.

Per una verifica indipendente della geometria, il programma riporta le partenze nelle coordinate della faccia anteriore e calcola i limiti della striscia o del triangolo alla quota di campionamento. Con `--stripes --strict` e con `--stripes --rotated --strict` coincidono **800 partenze su 800**. Tutte le 200 partenze casuali aggiuntive dei due motori cadono nella regione dipinta, con tolleranza 0,001 mm. La verifica geometrica è limitata a questi campioni.

La [prova dei cunei](../scripts/taper_benchmark.py) con `--paint` colora le due facce di un lato lungo. In **41 casi su 41** coincidono numero e ruolo dei cordoni e le larghezze sono entro 0,01 mm in tutte le 7.790 sezioni. Scarto mediano del filamento totale 0,0004%. La prova include pareti sottili aperte, su cui la pittura non può spostare una giunzione. Il confronto verifica la conservazione del deposito.

[La misura dei tempi](../scripts/paint_timing.py) usa una striscia inclinata di 2 mm sulla faccia di un prisma, con allineamento e Arachne. Dopo un avvio di riscaldamento per CLI si prende la mediana di 21 esecuzioni Rust e 7 OrcaSlicer per configurazione. Il G-code Rust resta identico fra le ripetizioni.

| Strati | Pittura | Rust, ms | OrcaSlicer, ms | Scarto massimo XY, mm |
|---:|---|---:|---:|---:|
| 10 | No | 2,035 | 196,397 | 0 |
| 10 | Sì | 2,135 | 198,859 | 0,000447 |
| 500 | No | 14,650 | 214,247 | 0 |
| 500 | Sì | 15,559 | 246,083 | 0,000488 |

I tempi includono avvio, lettura, preparazione ed esportazione. OrcaSlicer carica un progetto e produce anche statistiche e comandi di macchina. Questi dati non isolano la velocità del motore di slicing. Le simulazioni non verificano la finitura di un pezzo fisico.

### Pennello circolare e triangoli suddivisi

[La prova](../scripts/split_paint_benchmark.py) usa un prisma di 8 × 8 × 2 mm, dieci strati da 0,2 mm, parete singola da 0,4 mm senza spazio di chiusura e giunzione allineata. Ogni configurazione è provata con Classic e Arachne, a 0°, 30°, −40° e −127,5°. Per le prime due serie il [programma di pittura](../examples/paint.rs) genera la suddivisione dei triangoli anteriori. Lo script trasferisce gli stessi codici `paint_seam` nel 3MF letto da OrcaSlicer 2.5.4. La terza serie imposta a mano ogni figlio dei sette tipi di suddivisione e tre alberi annidati. La prova verifica l’interpretazione della stessa pittura e la posizione delle giunzioni. Non confronta la geometria generata da due pennellate indipendenti nelle interfacce grafiche.

| Serie | Configurazioni superate | Partenze entro 0,002 mm |
|---|---:|---:|
| Dieci tratti verticali e obliqui | 80/80 | 800/800 |
| Dischi, tratti brevi e incrociati, blocco e gomma | 88/96 | 936/960 |
| Figli singoli e codici annidati | 166/176 | 1.686/1.760 |
| Totale allineato | 334/352 | 3.422/3.520 |

I due generatori ottengono ciascuno 1.711 corrispondenze su 1.760. I contorni sono chiusi alla precisione del G-code. Lo scarto relativo massimo per strato fra lunghezza, larghezza media pesata e filamento è 0,00752% per eccesso. Il limite è 0,5%. Il confronto distingue la posizione esatta dalla sola presenza di una giunzione sul lato anteriore lontano dagli spigoli. Quest’ultimo indicatore coincide su tutti i 3.520 strati.

Le differenze riguardano il tratto breve `short` (24 partenze con scarto fino a 0,00384 mm), la divisione `6-1` a 30° (8 partenze, massimo 0,129 mm) e la combinazione di pittura verde e rossa `nested-1` (66 partenze, massimo 0,601 mm). In particolare, il raccordo fra più strati non viene applicato alle sezioni che contengono entrambi i colori.

La serie aggiuntiva sui dieci tratti con il pezzo a 0° raggiunge 200/200 partenze in modalità allineata sul retro, 200/200 con la giunzione più vicina e 172/200 con quella posteriore. In quest’ultima modalità la scelta dell’estremo su una parete parallela a X può spostare la giunzione fino a 1,347 mm. In totale, includendo queste tre modalità, coincidono **3.994 partenze su 4.120** e **390 configurazioni su 412**.

[La prova dei tempi](../scripts/paint_timing.py) con `--split --strict` impiega un tratto di raggio 0,5 mm fra X = −1 e X = 1 mm sull’intera altezza di un prisma. Dopo un avvio di riscaldamento per programma si confrontano le mediane di 21 chiamate a Rust e 7 a OrcaSlicer con Arachne, due thread Rayon per Rust. La creazione delle annotazioni JSON è misurata separatamente su 7 esecuzioni.

| Strati | Cifre di pittura | Creazione JSON, ms | Rust, ms | OrcaSlicer, ms | Scarto massimo XY, mm |
|---:|---:|---:|---:|---:|---:|
| 10 | 1.990 | 2,242 | 3,980 | 216,900 | 0,000328 |
| 500 | 27.636 | 11,712 | 19,111 | 288,273 | 0,000500 |

Il G-code di simulazione Rust è identico fra le ripetizioni. Sul prisma da 500 strati senza pittura le mediane sono 4,757 e 300,984 ms. Le misure includono avvio, caricamento ed esportazione. I formati di ingresso e le funzioni di macchina eseguite dai due programmi sono diversi. I tempi non sono una misura isolata del motore di slicing.

### Giunzioni sulle cornici ruotate

Questa sezione descrive la prima correzione del verso di stampa e della tangente. La [prova successiva](#stabilità-delle-giunzioni-allineate) aggiorna i risultati con i nuovi criteri per le cornici rettangolari.

[La prova](../scripts/frame_seam_benchmark.py) passa lo stesso 3MF a entrambe le CLI con il [profilo senza spazio di chiusura](../examples/seams.json). Il modello di 8 × 8 × 2 mm ha due lati adiacenti dipinti di verde oppure un foro quadrato da 4 mm, con o senza la faccia anteriore del foro dipinta. Si abbinano le partenze per strato e ingombro rispetto al centro del pezzo. Ogni partenza deve essere entro 0,002 mm. Lo scarto relativo per strato sul totale della lunghezza, sul filamento e sulla larghezza media pesata delle pareti esterne deve rimanere entro lo 0,5%. Il controllo tiene conto anche della parete del foro.

La serie principale usa 0°, 30°, −40° e −127,5° con giunzione allineata o allineata sul retro, Classic e Arachne. Restano confermate **32 configurazioni su 32** e **480 partenze su 480**. Nessuna giunzione si sposta fra strati. Lo scarto massimo per le tre misure di parete resta sotto lo 0,00755%. Per confrontare una versione precedente si aggiunge `--baseline /percorso/inspect`. Il riferimento Rust qui usato comprende già le prime correzioni alle giunzioni delle cornici, prima della revisione del verso di stampa e della tangente.

La serie `--group sweep` usa solo la giunzione allineata. Comprende 32 angoli, con passi di 5° fra 0° e 90° e altri 13 orientamenti. Alcune configurazioni sono comuni alle due serie e i risultati non vanno sommati.

| Modello | Configurazioni prima | Configurazioni ora | Partenze prima | Partenze ora |
|---|---:|---:|---:|---:|
| Due lati contigui dipinti | 64/64 | 64/64 | 640/640 | 640/640 |
| Foro dipinto | 57/64 | 57/64 | 1.200/1.280 | 1.200/1.280 |
| Cornice senza pittura | 40/64 | 59/64 | 1.030/1.280 | 1.230/1.280 |
| Totale | **161/192** | **180/192** | **2.870/3.200** | **3.070/3.200** |

Sul contorno esterno coincidono 1.900/1.920 partenze, sul foro 1.170/1.280. Sulle cornici senza pittura, Arachne passa da 12 a 31 configurazioni complete su 32 e Classic resta a 28. Nessuna delle 192 configurazioni perde partenze rispetto alla versione precedente. Lo scarto delle misure di parete resta inferiore allo 0,00756%.

La serie `--group sizes` verifica altre sei cornici senza pittura, da 8 × 8 a 24 × 24 mm con spessore da 2 a 4 mm, ciascuna a 21 angoli. Su 252 configurazioni si passa da 123 a **148** corrispondenze complete. Arachne passa da 67 a 92 su 126, Classic resta a 56. Le partenze entro 0,002 mm passano da 3.738 a **4.008/5.040**, di cui 2.470/2.520 esterne e 1.538/2.520 sul foro. La misura di parete peggiore differisce di meno dello 0,01149%. In quattro configurazioni Arachne si perdono corrispondenze sul foro. Riguardano la cornice da 8 × 8 mm a 70° e quella da 24 × 24 mm a 40°, 55° e 70°, entrambe spesse 3 mm.

Su queste cornici la giunzione allineata resta fissa per tutti e dieci gli strati in Rust. Su una cornice da 8 × 16 mm a 5° OrcaSlicer cambia spigolo al nono strato e ritorna al decimo. Lo script controlla sempre lo spostamento fra strati in Rust con limite di 0,002 mm. Con `--strict` impone anche la coincidenza di tutte le partenze con il riferimento.

Tempi CLI in ms sulla serie principale con due thread Rayon. Per ciascuna configurazione si alternano sette esecuzioni per versione Rust e si misura un’esecuzione di OrcaSlicer 2.5.4. La tabella riporta le mediane per geometria.

| Modello | Rust precedente | Rust attuale | OrcaSlicer |
|---|---:|---:|---:|
| Due lati contigui dipinti | 1,94 | 2,23 | 206,08 |
| Foro dipinto | 12,36 | 6,26 | 237,55 |

Le misure comprendono avvio e I/O, con carichi di lavoro diversi fra i programmi. OrcaSlicer esporta anche le statistiche. Le altre due serie hanno tre esecuzioni Rust per versione e altri lavori in parallelo. I loro tempi sono solo indicativi.

### Raccordi e visibilità dei fori

[La prova dei raccordi](../scripts/fillet_benchmark.py) confronta i vertici delle linee centrali nel G-code di simulazione di Rust con quelli di OrcaSlicer 2.5.4. Usa sei cornici rettangolari con un foro, quattro rotazioni dell’istanza (0°, 45°, −40°, −127,5°), quattro valori di `wall_transition_angle` (5°, 10°, 15°, 20°) ed entrambi i versi di stampa. Entrambi i programmi ricevono lo stesso 3MF e il profilo Arachne con una parete da 0,4 mm, senza riempimento e senza spazio di chiusura, su dieci strati da 0,2 mm.

Per ciascuno dei due anelli si ammette uno spostamento ciclico dell’indice iniziale, conservando il verso di stampa e il numero di vertici. La soglia è 0,002 mm su ogni vertice rispetto al centro del pezzo e 0,5% sulle tre misure di parete per strato. Le partenze si misurano a parte. Aggiungere `--baseline /percorso/inspect` per ottenere le colonne `before_*` del CSV.

| Misura | Prima | Ora |
|---|---:|---:|
| Configurazioni con geometria entro soglia | 48/192 | **192/192** |
| Distanza massima fra vertici, mm | 0,038827 | 0,000624 |
| Scarto massimo delle misure di parete | 0,0149% | 0,0080% |
| Partenze entro 0,002 mm | 3.160/3.840 | 3.720/3.840 |

Una geometria coincidente può avere una giunzione diversa. I 120 scarti sulle partenze rimangono nel conteggio anche quando la geometria supera la prova. Le distanze includono l’arrotondamento del G-code. Non sono misure di precisione di un pezzo fisico.

[Il confronto dei tempi](../scripts/benchmark.py) con `--seams` esegue il codice Rust in modalità release, con due thread Rayon e modello già importato. La mediana di cinque processi è calcolata sui tempi medi per lavoro. Il profilo predefinito usa riempimento rettilineo al 100%, una parete, tre strati inferiori e superiori. La modalità `walls` cambia il numero di pareti a due. Il picco di memoria Linux include l’importazione.

| Modello | Lavori per processo | Prima, ms | Ora, ms | Picco prima, KiB | Picco ora, KiB |
|---|---:|---:|---:|---:|---:|
| Cubo | 300 | 0,047 | 0,033 | 4.968 | 4.684 |
| Cornice | 20 | 8,056 | 4,260 | 8.500 | 5.744 |
| Cornice, due pareti | 20 | 6,582 | 3,599 | 8.536 | 5.608 |
| Tubo | 4 | 37,698 | 36,498 | 8.928 | 7.224 |
| Colonna scanalata | 1 | 339,307 | 322,411 | 9.356 | 8.260 |

Questi tempi escludono l’esportazione. Il risparmio sulla cornice è del 47% con una parete e del 45% con due. I tempi più brevi risentono del carico della macchina. A parità di correzioni geometriche, la sola ottimizzazione della visibilità conserva il G-code Rust byte per byte nei 662 casi di esportazione 3MF. La verifica di spazio libero su 126 cornici controlla 117.804 segmenti, di cui 9.600 di riempimento degli interstizi, senza intrusioni nel foro.

### Stabilità delle giunzioni allineate

[La prova sulle cornici](../scripts/frame_seam_benchmark.py) confronta la versione con i raccordi corretti con quella che usa la proiezione X per ordinare i vertici e assegna una preferenza agli spigoli che restano nascosti su più strati. L’opzione `--baseline /percorso/inspect` aggiunge i risultati della versione precedente. Le soglie restano 0,002 mm sulle partenze e 0,5% sulle misure di parete, su dieci strati. Ogni configurazione deve rispettarle su entrambi gli anelli a ogni quota.

| Serie | Configurazioni prima | Ora | Partenze prima | Ora |
|---|---:|---:|---:|---:|
| `sizes` Arachne | 92/126 | **106/126** | 2.180/2.520 | **2.320/2.520** |
| `sizes` Classic | 56/126 | 56/126 | 1.828/2.520 | 1.828/2.520 |
| `aspect` Arachne | 74/120 | **99/120** | 1.900/2.400 | **2.150/2.400** |

Su `sizes` nessuna configurazione perde corrispondenze. Arachne guadagna 40 partenze sul contorno esterno e 100 sul foro. La cornice da 8 × 8 mm con bordo da 3 mm a 70° torna a coincidere con OrcaSlicer. Restano diversi i punti sul foro della cornice da 24 × 24 mm a 40°, 55° e 70°. Le prove `paint` e `sweep` confermano 32/32 e 180/192 configurazioni. La prova dei raccordi conferma 192/192 geometrie e 3.720/3.840 partenze.

La serie indipendente `aspect` comprende cornici da 18 × 10, 24 × 8 e 20 × 12 mm, anche scambiando i lati, con bordo rispettivamente da 2, 2 e 3 mm. Ogni cornice è ruotata da 3° a 88° a passi di 5°, poi a −13° e −78°. Il contorno esterno passa da 960 a 1.150 partenze coincidenti su 1.200, il foro da 940 a 1.000 su 1.200. Ventotto configurazioni migliorano e tre perdono la corrispondenza sul foro, 10 × 18 mm a −78°, 8 × 24 mm a 88° e 12 × 20 mm a 78°. Nessuna giunzione Rust si sposta fra strati. Lo scarto relativo massimo sulle tre misure di parete resta sotto lo 0,00363%.

La seconda esecuzione di `aspect` conferma tutte le misure di percorso e di posizione della prima esecuzione. Per ogni configurazione si alternano cinque avvii di ciascuna versione di Rust con due thread Rayon. La mediana dei tempi per configurazione passa da 6,591 a 6,621 ms. La mediana di OrcaSlicer 2.5.4, con un avvio per configurazione, è 234,104 ms. I tempi comprendono avvio, lettura del 3MF ed esportazione. OrcaSlicer esegue anche operazioni aggiuntive, fra cui la scrittura delle statistiche.

[La prova di stabilità](../scripts/seam_stability.py) ripete i quattro casi segnalati in `sizes` dopo la correzione del raccordo. Per ciascuno varia l’angolo dell’istanza di ±0,000005°, ±0,00001° e ±0,0001°. Riporta le coordinate nel sistema locale del modello usando l’angolo effettivo del 3MF. Confronta tutte le partenze dei due anelli sui dieci strati con la posa nominale dello stesso motore. Le due versioni Rust restano entro 0,002 mm in **24/24** variazioni, con spostamento massimo inferiore a 0,000002 mm. OrcaSlicer 2.5.4 resta entro soglia in **18/24** variazioni. Negli altri sei casi cambia spigolo, con uno spostamento massimo di 18,3082 mm. Questa prova misura la stabilità locale. La tabella sopra continua a contare come errori le differenze dalla posa nominale di OrcaSlicer.

### Importazione 3MF

Questa sezione riporta la misura storica della prima versione con importazione 3MF, precedente alla correzione delle giunzioni sulle cornici. La prova di esportazione sotto riporta i risultati aggiornati sui file scritti da Rust.

[La prova](../scripts/threemf_benchmark.py) confronta tre ingressi dello stesso modello in Rust, con Classic e Arachne. Il primo è uno STL con pittura JSON, volumi e posa indicati da riga di comando. Il secondo è un 3MF con tutte le parti nel documento principale. Il terzo è lo stesso progetto salvato da OrcaSlicer 2.5.4 con `--export-3mf`, che separa le parti in documenti sotto `3D/Objects/`. Si verifica anche la sequenza completa dei codici di pittura, indipendentemente dallo slicing.

Tutte le 662 configurazioni mantengono sia il centro sul piatto sia le partenze rispetto al centro entro 0,00001 mm dal riferimento STL. I codici coincidono per entrambi i formati 3MF. Il G-code di simulazione è identico byte per byte allo STL in 662/662 casi con il documento unico e in 660/662 dopo il salvataggio in OrcaSlicer. I due scarti riguardano il tratto incrociato `cross` a −127,5° con i due generatori.

Per confrontare i motori si passa **lo stesso 3MF salvato da OrcaSlicer** a entrambe le CLI con lo stesso profilo esplicito. Per ogni quota si abbinano i contorni per ruolo e ingombro, si sottrae il centro del modello e si misura la distanza XY tra le giunzioni. Una configurazione supera la prova se ogni distanza è al massimo 0,002 mm e lo scarto relativo per strato e ruolo resta entro lo 0,5% per lunghezza, larghezza media pesata e consumo di filamento.

| Serie | Configurazioni superate | Partenze entro 0,002 mm |
|---|---:|---:|
| Tratti verticali e obliqui | 80/80 | 800/800 |
| Dischi, tratti brevi e incrociati, blocco e gomma | 84/96 | 930/960 |
| Figli singoli e codici annidati | 166/176 | 1.686/1.760 |
| Volumi di giunzione precisa | 102/102 | 1.200/1.200 |
| Facce intere | 152/160 | 1.560/1.680 |
| Triangoli suddivisi con sei tipi di volume | 48/48 | 480/480 |
| Totale | **632/662** | **6.656/6.880** |

Lo scarto relativo massimo per le tre misure di parete è inferiore allo 0,013%. Le 224 partenze divergenti si concentrano su `hole` e `bend4` ruotati (120, fino a 7,601 mm), su `6-1` e `nested-1` (74, fino a 0,601 mm) e sui tratti `short`, `block` ed `erase` (30, fino a 0,798 mm). L’opzione `--strict` impone il superamento di tutte le configurazioni della serie scelta.

Nell’[esempio](../examples/seams.3mf) con [profilo a parete singola](../examples/seams.json) entrambi i programmi seguono il tratto dipinto per cinque strati e spostano la giunzione al centro del volume sul lato opposto al sesto. Su dieci strati lo scarto massimo è inferiore a 0,000466 mm.

[La misura dei tempi](../scripts/threemf_timing.py) separa l’importazione da memoria con validazione della mesh dalla simulazione completa. Su 153.856 triangoli si usa la mediana di cinque processi, ciascuno con tre letture dei byte già in memoria. Il picco è la mediana di `VmHWM` del processo Linux.

| File | Dimensione, byte | Importazione Rust, ms | Picco, KiB |
|---|---:|---:|---:|
| STL binario | 7.692.884 | 130,066 | 77.416 |
| 3MF salvato da OrcaSlicer | 1.153.351 | 449,794 | 82.840 |

Su un prisma di 8 × 8 mm con un tratto diagonale di raggio 0,5 mm si ripete la lettura 50 volte per processo. Per le CLI si usa Arachne con un avvio di riscaldamento e poi la mediana di 21 chiamate Rust con due thread Rayon e 7 chiamate OrcaSlicer. I tempi delle CLI comprendono avvio, caricamento e generazione del G-code. Le funzioni di macchina e il lavoro di esportazione differiscono fra i due programmi.

| Strati | Importazione Rust, ms | CLI Rust, ms | CLI OrcaSlicer, ms | Scarto massimo XY, mm |
|---:|---:|---:|---:|---:|
| 10 | 0,188 | 3,698 | 221,959 | 0,000328 |
| 500 | 2,200 | 16,752 | 253,385 | 0,000500 |

Il profilo attivo resta quello scelto in Rust. La verifica copre una sola istanza stampabile, la posa, i triangoli dipinti e i volumi di giunzione a parallelepipedo. Per i limiti relativi alle altre parti del progetto vedi [Importazione 3MF](parity.md#importazione-3mf).

### Esportazione 3MF

Con `--rust-export` lo [script di confronto](../scripts/threemf_benchmark.py) passa a `inspect` lo STL, la posa, i volumi e la pittura. Il programma Rust crea il 3MF con `--export-3mf`. Entrambi i motori affettano direttamente questo file con le stesse impostazioni esplicite della prova di importazione. Ogni configurazione deve rispettare il limite di 0,002 mm per ogni partenza e dello 0,5% per lunghezza, larghezza media pesata e consumo di filamento di ogni ruolo e strato.

| Serie | Configurazioni superate | Partenze entro 0,002 mm |
|---|---:|---:|
| Tratti verticali e obliqui | 80/80 | 800/800 |
| Dischi, tratti brevi e incrociati, blocco e gomma | 88/96 | 936/960 |
| Figli singoli e codici annidati | 166/176 | 1.686/1.760 |
| Volumi di giunzione precisa | 102/102 | 1.200/1.200 |
| Facce intere | 160/160 | 1.680/1.680 |
| Triangoli suddivisi con sei tipi di volume | 48/48 | 480/480 |
| Totale | **644/662** | **6.782/6.880** |

Il G-code di simulazione Rust è identico byte per byte prima e dopo l’esportazione per **662/662** configurazioni. La colonna `identical_inline` registra questo controllo. Una seconda lettura dopo un salvataggio intermedio in OrcaSlicer dà 660/662 file identici (`identical_export`), con i due casi `cross` a −127,5° entro 0,00001 mm. I codici delle facce coincidono in tutte le prove.

Rispetto a OrcaSlicer, lo scarto massimo per le tre misure di parete resta sotto lo 0,013%. Sono rientrate nella tolleranza tutte le 120 partenze prima divergenti su `hole` e `bend4`. Restano 98 partenze oltre la soglia, su `6-1` e `nested-1` (74, fino a 0,601 mm) e `short` (24, fino a 0,00384 mm).

[Le prove di parete](../scripts/placed_wall_benchmark.py) su 3MF scritti da Rust coprono quattro angoli del piatto, 30°, −40°, 90° e −127,5°. I **44/44** casi preservano il G-code Rust e rientrano nei limiti del 2,5% e di 0,2 mm per le giunzioni del cubo. Gli scarti percentuali massimi su dieci strati sono arrotondati per eccesso.

| Geometria | Casi | Larghezza | Lunghezza | Filamento |
|---|---:|---:|---:|---:|
| Parete sottile da 0,3 mm | 4 | 0% | 0,0088% | 0,0012% |
| Parete a larghezza variabile | 4 | 0,0014% | 0,0032% | 0,0006% |
| Tasca piena nella transizione | 4 | 0,0421% | 0,4310% | 0,3786% |
| Fessura Arachne e riempimento interstizi Classic | 8 | 0,0004% | 0,0094% | 0,0005% |
| Cubo, tre modalità di giunzione e due generatori | 24 | 0,0003% | 0,0076% | 0,0006% |

[La prova delle pose](../scripts/threemf_export_benchmark.py) aggiunge un secondo volume alla parte dipinta, applica otto rotazioni XYZ e tre rotazioni del piatto, poi risalva ogni 3MF in OrcaSlicer e infine in Rust. Il controllo indipendente applica le matrici standard ai vertici leggendo l’XML, senza usare gli angoli ausiliari. Per tutte le 24 pose i codici di pittura e l’ordine dei due volumi sono invariati. La distanza massima di un vertice dal vertice più vicino della stessa parte è inferiore a 0,000000012 mm.

Nell’[esempio creato con i due comandi Rust](../README.md#salvare-un-modello-3mf), il cubo è ruotato di −40° e centrato in X = 100 mm, Y = 100 mm. In Arachne entrambi i programmi passano dalla diagonale dipinta al volume preciso al sesto strato. Lo scarto massimo fra le dieci partenze è inferiore a 0,000574 mm.

L’opzione `--timing` misura la mediana di sette esportazioni da riga di comando per programma e modello, dopo un avvio di riscaldamento. La prova verifica che la firma delle facce e le annotazioni lette da Rust coincidano prima e dopo l’esportazione Rust. Le dimensioni si riferiscono ai file prodotti nell’ultima ripetizione.

| Ingresso | Rust, ms | OrcaSlicer, ms | 3MF Rust, byte | 3MF OrcaSlicer, byte |
|---|---:|---:|---:|---:|
| `examples/seams.3mf` | 4,025 | 164,091 | 2.091 | 10.636 |
| `dense.stl`, 153.856 triangoli | 300,669 | 1.078,682 | 1.636.395 | 1.153.351 |

Le misure comprendono avvio, lettura, elaborazione della geometria e scrittura del 3MF. Rust genera un archivio di geometria e giunzioni con compressione DEFLATE di livello 2. OrcaSlicer salva anche le impostazioni del progetto e usa file separati per gli oggetti. La prova non misura il tempo di slicing.

### Rotazione per strato

[La prova](../scripts/rotation_benchmark.py) confronta il cubo da 8 × 8 × 2 mm in modalità Arachne con OrcaSlicer 2.5.4. Superati **61 casi su 61** e **613 confronti di direzione**. I casi includono le due sequenze indipendenti, i motivi rettilinei normali e allineati, le interpolazioni deterministiche, le direzioni imposte, la stiratura fissa e relativa, il raft e la correzione di Z.

Per ogni strato lo script confronta la quota entro 0,00001 mm e la presenza di sei ruoli del modello. Per ogni ruolo presente considera il segmento più lungo, con direzione equivalente a meno di 180° e tolleranza 0,02°. Per l'anello quadrato di sostegno verifica invece entrambi i lati, dato che non esiste una direzione prevalente. La tolleranza del 2% sul filamento si applica al totale di ciascun ruolo per profilo. Non garantisce lo stesso scarto su ogni singolo strato.

| Caso | Scarto massimo in gradi | Scarto massimo di E per ruolo |
|---|---:|---:|
| [Profilo di esempio](../examples/rotations.json) | 0,00955 | 0,86% |
| Ciclo solido `0,30,60` | 0,00717 | 0,05% |
| Gradini solidi `+5#5` | 0,00788 | 1,90% |
| Gradini sparsi `+5#5` | 0,00902 | 0,62% |
| Ponte interno fisso a 47° | 0,00810 | 0,02% |
| Facce fisse a 87° e 17° | 0,00810 | 0,02% |
| Stiratura relativa di 25° | 0,00810 | 0,02% |
| Raft di tre strati | 0,00717 | 0,05% |
| Primo strato da 0,3 mm e correzione di Z | 0,00688 | 0,02% |

Prima del ritaglio obliquo sul contorno interno, la faccia a 87° aveva due righe in più agli angoli. Il consumo per quella faccia è sceso da 4,588 a 4,368 mm, contro 4,368 mm in OrcaSlicer. Per la stiratura fissa a 25° l'estensione sulla fascia delle pareti porta il consumo da 0,435 a 0,480 mm, contro 0,480 mm. Con primo strato da 0,3 mm e passo da 0,2 mm, l'accumulo delle quote usato per scegliere i piani mediani produce dieci strati, gli ultimi cinque da 0,18 mm.

Tempi mediani della CLI Rust in release, in millisecondi, con il profilo di esempio privato delle due sequenze e con il profilo completo. Per ogni modello sono state alternate 30 esecuzioni per configurazione dopo quattro di riscaldamento. Le misure includono avvio ed esportazione verso il dispositivo nullo. La rotazione modifica i percorsi generati e il numero di spostamenti.

| Modello | Senza sequenze | Con sequenze |
|---|---:|---:|
| cube | 1,564 | 1,596 |
| process | 2,116 | 2,451 |
| hole | 1,671 | 1,634 |
| terrace | 2,400 | 2,305 |

### Filtro dei ponti interni

[La prova](../scripts/internal_bridge_benchmark.py) confronta le tre modalità di `dont_filter_internal_bridges` su 34 configurazioni Arachne. Si parte dal [profilo rettilineo al 20%](../examples/internal_bridges.json), con strati da 0,2 mm, larghezza nominale 0,4 mm, una parete e tre strati per guscio. Si variano la sezione del modello, la larghezza del solido e del ponte, il numero di pareti, la densità, la sovrapposizione, la sezione del filamento e il secondo strato di ponte.

Il confronto richiede la stessa sequenza di quote Z entro 0,00001 mm e gli stessi strati per ciascuno dei tre ruoli. Con `--strict` richiede anche lo stesso consumo di filamento entro il 10% per ruolo, sommato sull'intero modello. Prima del filtro coincidevano gli strati in 59 casi su 102 e il controllo completo riusciva in 55. Con il filtro **102 su 102** superano entrambe le verifiche. Lo scarto massimo è del 5,48% sul solido della cornice forata. Sul riempimento sparso della stessa cornice il ritorno lungo il foro riduce lo scarto dal 59,48% all'1,28%.

Le coppie riportano Rust / OrcaSlicer v2.5.4. Gli strati sono numerati da 1. Le ultime tre colonne indicano i mm di filamento per ruolo.

| Caso | Modalità | Strati del ponte | Ponte | Solido | Sparso |
|---|---|---|---:|---:|---:|
| `base_3.34` | `limited` | -/- | 0,0000/0,0000 | 2,1402/2,1746 | 0,3152/0,3152 |
| `base_3.36` | `limited` | 8/8 | 0,8472/0,8472 | 1,8782/1,9107 | 0,2964/0,2964 |
| `base_3.6` | `disabled` | -/- | 0,0000/0,0000 | 2,6692/2,6692 | 0,3461/0,3461 |
| `base_3.6` | `limited` | 8/8 | 0,9224/0,9224 | 2,2808/2,2848 | 0,3249/0,3249 |
| `base_3.85` | `disabled` | -/- | 0,0000/0,0000 | 3,1611/3,1612 | 0,3758/0,3758 |
| `base_3.88` | `disabled` | 8/8 | 1,0102/1,0102 | 2,7277/2,7314 | 0,3582/0,3582 |
| `thin_2.4` | `limited` | -/- | 0,0000/0,0000 | 0,8868/0,8868 | 0,2036/0,2036 |
| `thin_2.4` | `nofilter` | 8/8 | 0,1368/0,1368 | 0,8083/0,8123 | 0,1824/0,1824 |
| `strip_3.36x12` | `disabled` | 8/8 | 3,5555/3,5555 | 8,1268/8,1271 | 1,9534/1,9534 |
| `double_3.6` | `limited` | 8,9/8,9 | 1,8448/1,8448 | 1,6135/1,6175 | 0,3249/0,3249 |
| `frame` | `disabled` | -/- | 0,0000/0,0000 | 9,9050/10,4790 | 2,3408/2,3112 |
| `cube` | `disabled` | 8/8 | 6,1417/6,1417 | 14,2674/14,2700 | 2,8902/2,8902 |

Con i parametri di base il lato del quadrato che permette un ponte passa da circa 3,86 mm con `disabled` a 3,35 mm con `limited`. A 2,4 mm di lato, riducendo il diametro del ponte a 0,2 mm, solo `nofilter` genera il ponte. Nel caso `double` il secondo strato compare solo se il primo è ammesso. Si controllano separatamente nei test Rust due isole di dimensioni diverse sullo stesso piatto, la continuità del percorso lungo il foro e il rispetto del limite di ancoraggio.

### Appoggio dei ponti sulle terrazze

La variante `--ledges --strict` confronta nove geometrie a sezione variabile nelle tre modalità del filtro. Gli strati del ponte coincidevano già in 27 casi su 27. Con la nuova proiezione delle pareti e la ricerca degli appoggi sulla trama stampata, gli strati di tutti e tre i ruoli coincidono in **27 casi su 27** (prima 26) e il controllo del filamento passa da **15 a 27**. Lo scarto massimo per ruolo è del 7,14% sul solido interno di `lip`. Con `nofilter` all'undicesimo strato dello stesso modello il ponte ora attraversa il centro, eliminando il tratto sparso residuo di 3,85 mm.

| Modello | Filtro | Strati del ponte Rust / Orca | Ponte mm | Solido mm | Sparso mm |
|---|---|---|---:|---:|---:|
| `ridge` | `nofilter` | 8,18/8,18 | 37,0087/37,0349 | 62,1040/62,1109 | 46,7938/47,4672 |
| `rim` | `nofilter` | 8,18/8,18 | 39,4952/39,5237 | 61,9897/61,9952 | 44,7672/44,7672 |
| `step` | `limited` | 8,18/8,18 | 30,5662/31,1332 | 61,9142/61,9109 | 44,1002/44,1002 |
| `terrace` | `disabled` | 8,18/8,18 | 31,0875/31,2767 | 61,3869/61,3851 | 23,5018/23,5018 |
| `lip` | `nofilter` | 11,18/11,18 | 16,0764/16,0642 | 16,6043/16,9262 | 13,6031/13,5678 |
| `arch-0` | `disabled` | 18/18 | 16,1257/16,1258 | 35,9358/36,5407 | 17,8501/17,8259 |

[La prova degli ancoraggi](../scripts/anchor_benchmark.py) ripete sette combinazioni di forma e filtro con densità 10%, 15%, 20%, 21%, 25%, 30% e 40%, lungo X e lungo Y. La misura riguarda la coppia centrale di linee di ponte all'ottavo strato (undicesimo per `lip`). Su ciascun lato si cerca l'estremità più vicina al centro del modello. Una linea continua che attraversa il centro dà zero. La soglia è 0,001 mm per lato. Si controllano anche quote, strati per ruolo e consumo di filamento come in `--strict`.

Le estremità coincidono entro la soglia in **98 casi su 98**, con scarto massimo 0,0005 mm. Lo scarto massimo di filamento per ruolo è del 2,13%. Nell'eseguibile precedente coincidevano gli strati in 86 casi e nessuno superava il controllo delle estremità. I risultati riguardano nuclei rettangolari con linee trasversali continue. La prova non verifica gli ancoraggi obliqui o irregolari.

La tabella riporta la media delle due distanze dal centro in mm con `infill_direction=0`. Tra il 20% e il 21% su `terrace` diventa disponibile un appoggio più esterno, quindi il ponte si accorcia.

| Modello | Filtro | Densità | Prima | Rust | OrcaSlicer |
|---|---|---:|---:|---:|---:|
| `terrace` | `disabled` | 10% | 3,7750 | 0,0000 | 0,0000 |
| `terrace` | `disabled` | 20% | 3,7750 | 1,6104 | 1,6100 |
| `terrace` | `disabled` | 21% | 3,7750 | 3,2258 | 3,2260 |
| `rim` | `nofilter` | 21% | 5,3467 | 3,2258 | 3,2260 |
| `lip` | `nofilter` | 20% | 2,1681 | 0,0000 | 0,0000 |
| `lip` | `nofilter` | 21% | 2,1681 | 1,5254 | 1,5250 |

Si sono alternati gli eseguibili Rust `inspect` in release con lo stesso profilo `internal_bridges.json`. Entrambi applicano il filtro limitato. Le mediane in ms includono avvio, lettura e serializzazione su dispositivo nullo, con 30 misure dopo quattro avvii di riscaldamento. La ricerca degli appoggi e la proiezione del guscio aggiungono lavoro sulle terrazze. Le differenze fra queste misure molto brevi risentono anche del carico della macchina.

| Modello | Prima | Con ricerca degli appoggi |
|---|---:|---:|
| `roof-3.34` | 1,323 | 1,432 |
| `roof-3.6` | 1,391 | 1,607 |
| `hole` | 1,788 | 1,747 |
| `ridge` | 2,165 | 2,422 |
| `step` | 2,811 | 2,943 |
| `terrace` | 2,334 | 2,479 |
| `lip` | 1,897 | 1,984 |
| `arch-0` | 2,421 | 2,573 |
| `process` | 2,231 | 2,194 |

### Ponti obliqui e motivi incrociati

[La prova](../scripts/pocket_benchmark.py) usa `terrace.stl` con [anchors.json](../examples/anchors.json), sette motivi e nove angoli (0°, 15°, 30°, 45°, 60°, 90°, 120°, 135° e 150°). Si confrontano le quote dei venti strati e, all'ottavo, il ponte interno e lo sparso residuo. La larghezza media ponderata deve concordare entro 0,001 mm, il percorso XY e il filamento entro il 2%. Si misura anche la direzione del tratto di ponte più lungo entro 0,02°, ignorando il verso. La modalità predefinita richiede le quote e le misure del ponte. Con `--strict` si richiedono anche sparso e direzione.

| Controllo su 63 configurazioni | Solo appoggi lungo gli assi | Con proiezione obliqua | Con smussi e nuovi ancoraggi |
|---|---:|---:|---:|
| Ponte, larghezza, XY ed E | 8 | 63 | 63 |
| Sparso, larghezza, XY ed E | 5 | 61 | 62 |
| Direzione del ponte | 30 | 57 | 57 |
| Tutti i controlli | 4 | 56 | 57 |

Sul ponte lo scarto massimo è 1,474% sia in XY sia sul filamento. I sei casi fuori soglia con `--strict` sono quattro griglie (0°, 45°, 90°, 135°) e i triangoli a 60° per la direzione, il cubico a 60° per direzione e sparso. Con il tri-esagono a 30° entrambi i motori lasciano 3,44 mm di linee sparse, prima 6,84 mm in Rust. La lunghezza totale del ponte da sola non rileva queste differenze.

Con `--combined` si ripetono i 63 confronti dopo aver abilitato `infill_combination` al 100% del diametro dell'ugello. Il controllo richiede anche gli stessi ruoli e altezze di riempimento su tutti gli strati. In **63 casi su 63** coincidono queste misure e il ponte supera le soglie. La direzione rimane entro 0,02° in 57 casi. Sullo sparso si considera lo scarto massimo fra ottavo e nono strato, perché la combinazione può spostare l'estrusione al nono. Passano **57 casi su 63** per lo sparso (prima 36) e **52 con tutti i controlli** di `--strict` (prima 34). Al nono strato con triangoli a 30° il percorso sparso aumenta da 19,711 a 31,419 mm rispetto ai 31,415 mm del riferimento. Il cubico a 60° resta il caso più distante con uno scarto del 48,671% in XY sullo sparso.

Sulle 63 configurazioni la mediana della CLI è 3,945 ms per Rust e 192,170 ms per OrcaSlicer 2.5.4. La misura include l'avvio e la produzione del G-code. I programmi svolgono quantità diverse di lavoro e la prova non isola i tempi del solo algoritmo.

Costo aggiuntivo della proiezione con `anchors.json`, angolo di 30° e CLI Rust in release. Tempi mediani in ms per 30 coppie alternate dopo quattro di riscaldamento, con output verso il dispositivo nullo. Ogni cella indica prima / dopo. Le variazioni sul cubo, che non ha aperture intermedie, danno un'indicazione del rumore della misura.

| Modello | Rettilineo | Griglia | Triangoli |
|---|---:|---:|---:|
| `cube` | 1,512 / 1,568 | 1,694 / 1,633 | 1,367 / 1,494 |
| `terrace` | 2,357 / 2,787 | 2,456 / 2,960 | 2,289 / 2,963 |
| `step` | 2,556 / 3,573 | 2,820 / 3,443 | 2,542 / 3,190 |

### Solido interno in una cornice

Quattro prove aggiuntive su `hole.stl` confrontano `detect_narrow_internal_solid_infill` disattivato (0) e attivo (1). Il test richiede che entrambe le versioni accorcino il percorso e aumentino la larghezza media quando si attiva l'opzione. Controlla le quote e i ruoli per strato. Le differenze numeriche fra motori sono diagnostiche. Valori in mm, Rust / OrcaSlicer, per i soli percorsi del solido interno.

| Generatore | Rilevamento | Larghezza | Percorso XY | Filamento |
|---|---:|---:|---:|---:|
| classic | 0 | 0,4104/0,4104 | 730,8032/730,9280 | 22,3318/22,3431 |
| classic | 1 | 0,4572/0,4534 | 575,0400/601,6075 | 19,8100/20,5354 |
| arachne | 0 | 0,4104/0,4104 | 730,8032/730,9280 | 22,3318/22,3431 |
| arachne | 1 | 0,4572/0,4553 | 575,0400/611,1339 | 19,8100/20,9579 |

La versione Rust usa tre anelli a larghezza uniforme. OrcaSlicer varia anche le larghezze negli angoli. Con l'opzione attiva il consumo interno in Rust è inferiore di circa il 3,5% in Classic e il 5,5% in Arachne.

## Parete singola sui gradini ed espansione

[La prova](../scripts/top_benchmark.py) confronta 60 configurazioni di 20 strati con OrcaSlicer v2.5.4. I modelli hanno una faccia superiore intermedia al decimo strato o una pendenza continua di controllo. La prova imposta lo spessore minimo dei gusci a zero in entrambi i programmi e la larghezza iniziale a 0,40 mm. Di base ci sono due pareti, un solo strato superiore e inferiore, densità interna zero e nessuna retrazione. Le varianti `sparse` usano riempimento al 20%.

Su tutti i 1.200 strati si controllano la quota Z, la presenza dei ruoli di parete, gli inviluppi XY rispetto all'angolo del contorno esterno e, per ogni ruolo, la lunghezza e il filamento estruso. Le tolleranze sono 0,00001 mm su Z, 0,01 mm in XY e 1% su lunghezza e filamento. Al decimo strato si verificano anche lunghezza e filamento della faccia superiore con tolleranza 3% in 44 configurazioni e 5% in 16 casi di soglia, zona stretta o controllo. Gli errori percentuali indicano il massimo fra lunghezza e filamento.

La nuova esecuzione supera le 60 configurazioni dopo la correzione delle giunzioni sulle pareti accorciate. Sul gradino `stair` un anello ricostruito poteva mantenere il primo lato e il numero di vertici originali. Inserire la giunzione del vecchio anello nel nuovo aggiungeva un tratto di andata e ritorno sopra la faccia superiore. Il [controllo del segmento](../src/toolpath/seams.rs) scarta la posizione se non appartiene più al percorso. Con Arachne a due pareti il percorso interno sul decimo strato scende da 43,332 a 19,409 mm contro 19,406 mm nel riferimento. Con tre pareti passa da 83,807 a 35,961 mm contro 35,956 mm. Con Classic a tre pareti scende da 59,500 a 35,538 mm contro 35,538 mm. La prova Rust controlla la lunghezza e gli estremi anche con giunzione posteriore, allineata al retro o più vicina.

Estratto dei risultati con lunghezze al decimo strato in mm, Rust / OrcaSlicer. `grow` attiva 1 mm di espansione. `threshold` usa il ripiano da 1 mm di `rim.stl`.

| Caso | Pareti interne | Faccia superiore | Scarto XY pareti mm | Errore pareti | Errore faccia |
|---|---:|---:|---:|---:|---:|
| `arachne_terrace` | 27,640/27,640 | 510,867/510,860 | 0,0005 | 0,01% | 0,00% |
| `arachne_terrace_three` | 52,423/52,424 | 510,867/510,860 | 0,0005 | 0,01% | 0,00% |
| `arachne_profile` | 0,000/0,000 | 584,549/584,722 | 0,0005 | 0,01% | 0,03% |
| `arachne_step_grow` | 0,000/0,000 | 367,647/367,858 | 0,0005 | 0,01% | 0,06% |
| `arachne_stair` | 19,409/19,406 | 243,730/243,738 | 0,0005 | 0,02% | 0,00% |
| `arachne_stair_grow` | 12,606/12,604 | 271,002/263,412 | 0,0005 | 0,02% | 2,88% |
| `arachne_inward_edge` | 12,606/12,604 | 251,116/251,124 | 0,0005 | 0,02% | 0,73% |
| `arachne_edge_margin` | 12,606/12,604 | 267,372/266,552 | 0,0005 | 0,02% | 0,31% |
| `arachne_threshold_300%` | 51,640/51,640 | 174,032/174,012 | 0,0005 | 0,01% | 0,01% |
| `arachne_threshold_1.3` | 59,332/59,328 | 113,748/109,424 | 0,0005 | 0,01% | 3,95% |
| `arachne_slope_sparse` | 35,732/35,728 | 0,000/0,000 | 0,0005 | 0,01% | 0,00% |
| `classic_terrace` | 27,308/27,312 | 525,981/525,976 | 0,0005 | 0,01% | 0,00% |
| `classic_stair` | 19,197/19,198 | 251,116/251,124 | 0,0005 | 0,00% | 0,00% |
| `classic_stair_grow` | 0,000/0,000 | 273,015/265,104 | 0,0000 | 0,00% | 2,98% |
| `classic_threshold_175%` | 51,308/51,312 | 175,512/175,492 | 0,0005 | 0,01% | 0,01% |
| `classic_threshold_300%` | 59,160/59,160 | 110,539/107,664 | 0,0000 | 0,00% | 3,16% |

Tutti i casi superano i controlli. Con il profilo [terrace.json](../examples/terrace.json), sul rilievo centrale scompare il giro interno da 27,64 mm. Sulla scala con espansione Arachne conserva circa 12,6 mm di parete interna aperta e Classic elimina l'intero anello. Con soglia 300% sul ripiano da 1 mm la riduzione avviene solo per Arachne. Con 1,3 mm entrambi conservano il giro interno lungo. Qui si osserva lo scarto massimo della faccia superiore, 3,95% per Arachne. Gli inviluppi da soli non verificano il tracciato di ogni singola linea.

Sul profilo di esempio il G-code Rust è identico su tre esecuzioni. La mediana dei tempi CLI è 2,46/199,19 ms con avvio, lettura e scrittura. Il confronto include costi di avvio e funzionalità differenti. I test Rust verificano separatamente l'appoggio sulla sezione sottostante, i tagli nel mezzo di un segmento, la continuità in corrispondenza della vecchia giunzione e l'isolamento tra isole vicine.

## Ponti sui fori lamati

I risultati più recenti sono nella sezione [Fasce indipendenti sulle lamature curve](#fasce-indipendenti-sulle-lamature-curve). Le due serie precedenti documentano l’introduzione delle modalità di ponte e la prima ricerca della direzione.

### Prima implementazione

[Il confronto](../scripts/counterbore_benchmark.py) usa OrcaSlicer 2.5.4 e il [profilo di prova](../examples/counterbore.json). Il primo confronto usa come base la versione Rust che conservava la chiave nel JSON senza applicarla. Le prove variano il generatore tra Arachne e Classic, la modalità tra ponte parziale e sacrificale e la sezione tra quadrata e circolare a 48 lati. La lamatura si apre dal basso fino a Z = 1,2 mm. Al settimo strato, Z = 1,4 mm, il foro si restringe.

```sh
python3 -B scripts/counterbore_benchmark.py /percorso/OrcaSlicer --fixed --strict
python3 -B scripts/counterbore_benchmark.py /percorso/OrcaSlicer --repeats 3 --csv main.csv
python3 -B scripts/counterbore_benchmark.py /percorso/OrcaSlicer --sweep --csv sweep.csv
```

Per misurare la variazione si aggiunge `--baseline /percorso/inspect_precedente`. Lo script controlla le dieci quote e la presenza del ponte solo al settimo strato, senza ruoli di parete sospesa su quello strato. Confronta la larghezza media del ponte ponderata per lunghezza entro 0,001 mm, il percorso XY e il filamento dei ponti entro lo 0,5%, il filamento delle pareti sul gradino entro il 3% e quello dello strato e dell’intero pezzo entro il 5%. Per i tratti di ponte lunghi almeno 1,5 mm richiede uguale conteggio e confronta le proiezioni degli estremi sulla normale al tratto più lungo del riferimento, entro 0,02 mm. Questo test non impone lo stesso ordine di visita né la stessa lunghezza per ogni singolo tratto.

Si controllano i segmenti di estrusione rispetto all’apertura di ogni strato, con margine di 0,01 mm e cerchio inscritto per le sezioni sfaccettate. Solo un ponte sacrificale al settimo strato deve attraversare il foro piccolo. Non si sono rilevati attraversamenti imprevisti nei 240 casi. Il controllo riguarda gli assi dei cordoni, senza simulare la deformazione del materiale.

| Serie | Parziale | Sacrificale | Totale | Mediana errore E del ponte, prima → ora |
|---|---:|---:|---:|---:|
| Principale, 8 mm e foro da 3 mm | 14/16 | 16/16 | 30/32 | 52,21092% → 0,00026% |
| Estesa, `--sweep` | 89/104 | 101/104 | 190/208 | 45,94060% → 0,00023% |
| Totale | 103/120 | 117/120 | 220/240 | 45,94060% → 0,00023% |

Nella serie principale le direzioni prescritte a 45°, 90° e 180° superano tutti i controlli, 24 casi su 24 con `--fixed`. I due scarti riguardano il ponte parziale circolare automatico. La prima versione Rust usava una direzione comune per le due fasce, mentre OrcaSlicer genera tratti a circa 63° con una piccola differenza tra i lati. Al settimo strato del modello circolare Arachne a 90°, il filamento per i ponti parziali è 2,67437 mm in Rust e 2,67464 mm nel riferimento. Per lo strato sacrificale i valori sono 4,94626 e 4,94627 mm.

La serie estesa varia l’apertura da 6 a 10 mm e il foro da 2 a 4 mm, anche spostato di 0,5 mm, con direzione automatica oppure 30°, 90° o 135°. Comprende prove separate con ponti spessi, flusso 0,8, densità del ponte 75%, riempimento rettilineo 15%, una o tre pareti. Dei 18 casi discordanti, 12 riguardano la direzione automatica sulle sezioni circolari, quattro il conteggio dei segmenti sopra soglia su una lamatura da 7 mm e due il consumo sul gradino quadrato Arachne al 15% di riempimento. In questi ultimi manca parte del solido interno attorno al ponte.

Nessun caso superava tutte le soglie nella versione precedente. Sui 240 casi la mediana dell’errore sul filamento delle pareti al settimo strato passa dal 23,14970% allo 0,01507%. Sull’intero pezzo la mediana cambia poco, da 1,58790% a 1,58513%. Lo scarto massimo sull’intero pezzo passa dal 5,78441% al 3,11075%. Le 240 simulazioni Rust coincidono byte per byte con uno e quattro thread.

Nella serie principale con tre esecuzioni per profilo e `RAYON_NUM_THREADS=2`, la mediana dei tempi mediani CLI è 53,35 ms per Rust prima della modifica, 50,67 ms dopo e 264,34 ms per OrcaSlicer. I dati comprendono avvio e I/O di programmi con funzioni diverse. Non misurano il solo motore geometrico. La serie estesa è stata eseguita contemporaneamente ad altre verifiche.

Lo script di controllo dei supporti sotto i ponti supera le 72 verifiche ordinarie. Con `--strict` restano fuori tolleranza sei prove diagnostiche, `lip`, `rotated` e `diagonal` per entrambi i generatori. Il confronto con l’eseguibile Rust precedente conferma gli stessi risultati numerici per tutte le 78 prove.

### Direzione sulle lamature inclinate

La prima serie `--directions` confrontava il calcolo a direzione comune con la versione Rust che sceglieva l’asse in base all’ingombro XY. Le tolleranze sono le stesse della serie principale.

```sh
python3 -B scripts/counterbore_benchmark.py /percorso/OrcaSlicer --directions --csv directions.csv
```

Le prove automatiche modificano il fattore di scala Y (0,75, 1 oppure 1,2) prima di ruotare il pezzo di 0°, 15°, 30°, 45°, 65° o 90°. Altre tre configurazioni applicano un angolo relativo di 30°, 45° o 90° al modello iniziale. Si provano entrambe le forme, i due generatori e le due modalità. Otto casi coincidono con la serie principale. Alcune rotazioni di sezioni simmetriche producono la stessa geometria.

| Sezione | Trattamento | Prima | Ora |
|---|---|---:|---:|
| Quadrata o rettangolare | Parziale | 8/42 | 41/42 |
| Quadrata o rettangolare | Sacrificale | 18/42 | 40/42 |
| Circolare o ellittica | Parziale | 0/42 | 0/42 |
| Circolare o ellittica | Sacrificale | 26/42 | 42/42 |
| Totale | | 52/168 | 123/168 |

Nessuna prova prima superata è uscita dalle tolleranze. Sui 24 casi con angolo relativo si passa da 12 a 18. Nei 168 casi la mediana dell’errore sul filamento del ponte passa dall’1,48138% allo 0,00033% e il massimo dal 36,53% al 17,50%. Sul filamento dell’intero pezzo la mediana sale dall’1,484% all’1,508%. Per le pareti sul gradino l’errore massimo sale dal 5,19% all’8,56%.

- In Classic la sezione rettangolare a 45° con fattore 0,75 supera la soglia del 5% sul filamento complessivo dello strato, con uno scarto del 5,10%. Sul quadrato ruotato di 15° entrambi i generatori iniziano il ponte sacrificale dal lato opposto. Un tratto terminale resta sotto la soglia di misura di 1,5 mm sull’altro lato.
- Nei ponti parziali su cerchi e ovali OrcaSlicer può inclinare separatamente le due fasce. Le direzioni equivalenti per simmetria possono inoltre essere scelte in ordine diverso. Sul modello circolare Arachne automatico i due motori usano 2,67955 e 2,67900 mm di filamento per i ponti. La versione a direzione comune stendeva i cordoni a 48,75°, contro circa 63,75° e 63,1° di OrcaSlicer. Sugli ovali la differenza può anche cambiare il numero di passate.

Per verificare le aperture si riportano i segmenti nel sistema locale del pezzo prima della deformazione. Per le posizioni delle righe si usano le coordinate di stampa. In una prova Classic su un’ellisse a 65° OrcaSlicer arrotonda gli estremi di un segmento alla stessa posizione XY e avanza di 0,00001 mm di filamento. Il lettore conserva il punto e il contributo al consumo (`orca_rounded` nel CSV). L’eccezione vale solo per il riferimento in questa prova comparativa e richiede un ruolo noto.

La serie principale resta a 30/32, la serie estesa a 190/208. L’errore massimo sul filamento del ponte nella serie principale scende dallo 0,173% allo 0,021% e in quella estesa dallo 0,641% allo 0,395%. Nelle tre serie, 408 prove comprese le ripetizioni, non si osservano attraversamenti imprevisti. I file di simulazione Rust coincidono byte per byte con uno e quattro thread.

La serie principale è stata ripetuta tre volte con due thread Rust. La tabella riporta le mediane per profilo, aggregate per forma, in millisecondi di esecuzione CLI.

| Sezione | Rust precedente | Rust attuale | OrcaSlicer 2.5.4 |
|---|---:|---:|---:|
| Quadrata | 12,72 | 13,34 | 202,54 |
| Circolare | 59,61 | 55,27 | 271,98 |
| Tutte | 31,48 | 47,23 | 262,65 |

La mediana complessiva cade tra due gruppi di tempi distanti e risente di una misura da 53,30 ms sul quadrato a 180°. Calcolando invece la differenza per ciascuna coppia di profili Rust, la mediana delle differenze è +0,10 ms sui 32 casi e +0,61 ms sugli otto automatici. Questi tempi includono avvio e I/O. Le serie estesa e delle direzioni sono state eseguite in parallelo ad altre verifiche.

### Fasce indipendenti sulle lamature curve

Per misurare la modifica si ripetono le tre serie di [counterbore_benchmark.py](../scripts/counterbore_benchmark.py) aggiungendo `--baseline` con l’eseguibile Rust a direzione comune. Restano invariati i criteri di confronto con OrcaSlicer 2.5.4. La serie principale usa tre esecuzioni per profilo, le altre una sola.

| Serie | Prima | Ora |
|---|---:|---:|
| Principale | 30/32 | 32/32 |
| Estesa | 190/208 | 192/208 |
| Direzioni | 123/168 | 153/168 |
| Totale, comprese le prove comuni | 343/408 | 377/408 |

Nessuna prova che superava le soglie è peggiorata al punto di uscirne. Nelle 408 prove non si rilevano attraversamenti imprevisti e il G-code Rust con uno e quattro thread coincide byte per byte.

Le 42 prove di ponte parziale su cerchi e ovali nella serie delle direzioni sono quelle in cui cambia il calcolo delle fasce. Le altre 126 riguardano i quadrilateri o la membrana sacrificale.

| Verifica sulle 42 prove | Prima | Ora |
|---|---:|---:|
| Uguale numero di tratti lunghi | 30/42 | 40/42 |
| Posizione entro 0,02 mm sulla normale | 0/42 | 40/42 |
| Tutti i criteri rispettati | 0/42 | 30/42 |
| Mediana dello scarto massimo sulla normale | 1,05211 mm | 0,00238 mm |
| Mediana dell’errore sul filamento dei ponti | 0,03065% | 0,00254% |
| Mediana dell’errore sul filamento delle pareti al gradino | 1,37829% | 0,59242% |
| Mediana dell’errore sul filamento dell’intero pezzo | 1,61495% | 1,61566% |

Per il foro circolare da 3 mm centrato nella lamatura da 8 mm si ottengono due direzioni di circa 63,06° e 63,75°. In Arachne i ponti consumano 2,67906 mm di filamento in Rust e 2,67900 mm nel riferimento. Con 90° relativi si misurano 2,87032 e 2,87031 mm. Le 24 prove di angolo relativo sulle due forme superano i controlli.

Restano dodici differenze nelle 42 prove. In dieci casi sugli ovali schiacciati al 75% le direzioni e il numero di tratti rientrano nelle tolleranze, ma le estremità delle passate occupano lunghezze diverse sugli appoggi. Ad esempio sull’ovale ruotato di 30° in Arachne il consumo del ponte scende da 2,02126 a 1,78659 mm contro 1,75788 mm di OrcaSlicer. Negli altri due casi, sul cerchio sfaccettato ruotato di 65°, la scelta tra direzioni simmetriche cambia anche il numero di tratti. Le tre differenze sui quadrilateri rimangono quelle della versione a direzione comune.

Il controllo geometrico aggiuntivo verifica direttamente le facce del foro, usando sezioni a 12, 24, 48 e 96 lati, anche decentrate, con entrambi i generatori e tre impostazioni di angolo. Considera i segmenti interi del G-code, con margine di 0,002 mm nelle coordinate locali del modello.

```sh
python3 -B scripts/counterbore_clearance.py
python3 -B scripts/counterbore_clearance.py --inspect /percorso/inspect_precedente
```

Nei 96 lavori tutti i 285.106 segmenti rimangono fuori dall’apertura prevista. Sulle pareti del gradino si contano inoltre le svolte tra segmenti contigui dello stesso ruolo, entrambi più lunghi di 0,02 mm, con coseno dell’angolo minore o uguale a −0,75. Si passa da 123 svolte in 36 lavori a sei svolte in sei lavori. Restano sui profili Arachne a 12 e 96 lati con fattore Y 0,85, rotazione di 117° e foro spostato di −0,3 mm. Questa misura segnala possibili ripiegamenti del percorso. Non misura la larghezza effettiva del materiale depositato.

Tempi CLI della serie principale con due thread Rust, in millisecondi, avvio e I/O inclusi. Ogni valore è la mediana dei tempi mediani dei profili del gruppo.

| Sezione | Rust precedente | Rust attuale | OrcaSlicer 2.5.4 |
|---|---:|---:|---:|
| Quadrata | 15,04 | 13,55 | 226,73 |
| Circolare | 65,01 | 57,69 | 286,89 |
| Tutte | 52,50 | 33,66 | 265,99 |

Le mediane aggregate sono sensibili alla separazione dei tempi tra i due tipi di sezione. Confrontando i profili a coppie la mediana delle differenze Rust è −0,63 ms. I programmi svolgono operazioni diverse e il confronto non isola il tempo del motore geometrico. Le altre serie sono state eseguite in parallelo ad altre verifiche.

## Ponti e sbalzi

Lo script [bridge_benchmark.py](../scripts/bridge_benchmark.py) confronta 21 casi in modalità Arachne. Le prove esterne usano due pilastri larghi 4 mm separati da 12 mm, con una profondità di 8 mm. La prima passata del ponte si trova a Z = 2,2 mm. Per `ledge` si toglie il secondo pilastro. Le ultime due prove usano il cubo con riempimento rettilineo al 20%.

Tutti i casi superano i controlli sulla presenza dei ruoli per strato, sulle quote Z e sulla direzione del tratto più lungo dei ponti. Per ogni ruolo di ponte e per la parete a sbalzo si confrontano la larghezza ponderata, la lunghezza XY e il filamento per strato entro l'1%. La tolleranza su F è 0,01 mm/min con portata massima fissata a 2 mm³/s per entrambi i programmi. La tabella riporta i totali in mm, Rust / OrcaSlicer. Le prime 19 righe riportano i ponti esterni e le ultime due quelli interni.

| Caso | Percorso del ponte | Filamento del ponte | Filamento delle pareti a sbalzo |
|---|---:|---:|---:|
| span | 271,4775/271,4660 | 8,0605/8,0605 | 0,6888/0,6888 |
| rotated | 271,4775/271,4733 | 8,0605/8,0605 | 0,6888/0,6888 |
| vertical | 271,4775/271,4660 | 8,0605/8,0605 | 0,6888/0,6888 |
| ledge | 249,2213/249,2060 | 7,3997/7,3997 | 0,9145/0,9145 |
| double_wall | 262,5057/262,4960 | 7,7941/7,7941 | 1,3777/1,3777 |
| regular_wall | 271,4775/271,4660 | 8,0605/8,0605 | 0,0000/0,0000 |
| thick | 217,1656/217,1700 | 11,3458/11,3458 | 1,2121/1,2121 |
| thin | 352,9394/352,9250 | 8,1315/8,1314 | 0,6888/0,6888 |
| inherit | 217,1648/217,1560 | 8,2536/8,2536 | 0,6888/0,6888 |
| round_thin | 244,3249/244,3300 | 8,1694/8,1694 | 0,7757/0,7757 |
| light | 325,7873/325,7880 | 7,7384/7,7384 | 0,6888/0,6888 |
| heavy | 271,4775/271,4660 | 8,8666/8,8666 | 0,7577/0,7577 |
| open | 231,7587/231,7500 | 6,8812/6,8812 | 0,6888/0,6888 |
| dense | 297,9471/297,9350 | 8,8464/8,8464 | 0,6888/0,6888 |
| absolute | 279,2660/279,2300 | 8,2918/8,2918 | 0,6888/0,6888 |
| relative | 279,0525/279,0127 | 8,2854/8,2850 | 0,6888/0,6888 |
| extra | 557,5069/558,5848 | 16,5531/16,5861 | 0,6888/0,6888 |
| profile | 488,6422/488,6440 | 20,4233/20,4232 | 0,9212/0,9212 |
| sparse | 254,2475/255,9460 | 7,5489/7,5999 | 0,6888/0,6888 |
| internal | 235,1114/235,1120 | 12,2834/12,2834 | 0,0000/0,0000 |
| crossed | 237,3314/237,3411 | 12,3994/12,3993 | 0,0000/0,0000 |

Con `rotated` e `vertical` l'asse del ponte ruota con il pezzo di 30° e 90°. `profile` usa [bridges.json](../examples/bridges.json) con due passate circolari, velocità di base 23 mm/s e rapporto di flusso del ponte 0,8. Lo scarto maggiore sul percorso del ponte esterno è circa lo 0,66% con riempimento sparso. All'undicesimo strato del modello ruotato la rimozione delle strisce residue sui bordi del ponte riduce il consumo del solido interno sui pilastri da 3,6586 a 3,4037 mm in Rust. Il riferimento usa 3,4037 mm.

Lo stesso script controlla l'ordine e il verso di due anelli negli strati 9 e 10 in altre 12 prove. Usa il cubo, una sporgenza di 0,6 mm (`lip`) e una mensola su tutti i lati di 4 mm (`shelf`). Per ogni modello prova l'ordine esterno-interno, il rinvio delle pareti senza appoggio, l'inversione automatica e l'inversione delle sole pareti interne a soglia zero. Verifica ruolo, posizione prima o dopo il riempimento, segno dell'area e lunghezza di ogni anello entro 0,01 mm. L'ordine relativo fra solido e ponte può differire. Il confronto non misura la deformazione o la tenuta dei ponti stampati.

## Perimetri extra sugli sbalzi

[La prova](../scripts/extra_benchmark.py) confronta 27 configurazioni per ciascuno dei due generatori. Il profilo di partenza usa una parete, strati da 0,2 mm e una portata massima di 2 mm³/s. Si verifica la presenza del ponte e delle pareti a sbalzo su ciascuno dei 20 strati, la quota Z entro 0,00001 mm, la velocità F entro 0,01 mm/min e il primo ruolo sulle mensole. La soglia dell'1% riguarda lunghezza XY, filamento e larghezza media ponderata per ciascuno dei tre ruoli sullo strato della sporgenza. Alle pareti a sbalzo concorrono sia i rinforzi sia i tratti sospesi degli anelli ordinari.

Selezione dei risultati in mm, Rust / OrcaSlicer v2.5.4. Lo scarto massimo comprende anche le grandezze non riportate in tabella.

| Caso | Sbalzi XY | Sbalzi E | Larghezza sbalzi | Ponte XY | Solido XY | Scarto massimo |
|---|---:|---:|---:|---:|---:|---:|
| `arachne_arch-0_span` | 23,2000/23,2000 | 0,6888/0,6888 | 0,4000/0,4000 | 271,4780/271,4779 | 115,2896/115,2904 | 0,00% |
| `arachne_arch-30_rot` | 23,2000/23,1998 | 0,6888/0,6888 | 0,4000/0,4000 | 271,4775/271,4770 | 115,2907/115,2908 | 0,00% |
| `arachne_arch-90_span` | 23,2000/23,2000 | 0,6888/0,6888 | 0,4000/0,4000 | 271,4780/271,4779 | 117,5834/117,5834 | 0,00% |
| `arachne_cantilever_off` | 30,8000/30,8000 | 0,9145/0,9145 | 0,4000/0,4000 | 249,2220/249,2219 | 57,6448/57,6452 | 0,00% |
| `arachne_cantilever_base` | 285,6598/285,9116 | 8,4816/8,4891 | 0,4000/0,4000 | 0,0000/0,0000 | 59,0470/59,0472 | 0,09% |
| `arachne_cantilever-30_rot` | 288,2746/289,6455 | 8,5593/8,5999 | 0,4000/0,4000 | 0,0000/0,0000 | 59,0471/59,0474 | 0,47% |
| `arachne_cantilever_profile` | 289,8456/290,0941 | 8,6059/8,6133 | 0,4000/0,4000 | 0,0000/0,0000 | 39,5518/39,5520 | 0,09% |
| `classic_cantilever_profile` | 283,3119/283,3125 | 8,4119/8,4119 | 0,4000/0,4000 | 0,0000/0,0000 | 39,2078/39,2080 | 0,00% |
| `arachne_cantilever_three` | 293,4799/293,7285 | 8,7138/8,7212 | 0,4000/0,4000 | 0,0000/0,0000 | 23,3850/23,3852 | 0,08% |
| `arachne_cantilever_sparse` | 285,6598/285,9116 | 8,4816/8,4891 | 0,4000/0,4000 | 0,0000/0,0000 | 0,0000/0,0000 | 0,09% |
| `arachne_cantilever_raster` | 285,6598/285,9116 | 8,4816/8,4891 | 0,4000/0,4000 | 0,0000/0,0000 | 62,5800/62,5799 | 0,09% |
| `arachne_cantilever_long_rows` | 285,6598/285,9116 | 8,4816/8,4891 | 0,4000/0,4000 | 0,0000/0,0000 | 58,9962/58,9961 | 0,09% |
| `arachne_cantilever_thick` | 238,9240/239,1850 | 12,4826/12,4962 | 0,4000/0,4000 | 0,0000/0,0000 | 57,9324/57,9324 | 0,11% |
| `arachne_cantilever_thin` | 354,3835/354,5801 | 8,3696/8,3742 | 0,3270/0,3269 | 0,0000/0,0000 | 64,8202/64,7804 | 0,06% |
| `classic_cantilever_thin` | 354,3835/354,5801 | 8,1647/8,1693 | 0,3200/0,3200 | 0,0000/0,0000 | 64,8202/64,7804 | 0,06% |
| `arachne_cantilever_light` | 347,2829/347,1493 | 8,4319/8,4288 | 0,3349/0,3349 | 0,0000/0,0000 | 64,6940/64,6542 | 0,06% |
| `arachne_cantilever_overlap` | 290,4864/291,5551 | 8,6249/8,6567 | 0,4000/0,4000 | 0,0000/0,0000 | 59,0470/59,0472 | 0,37% |
| `arachne_shelf_base` | 596,1468/597,0476 | 17,7004/17,7271 | 0,4000/0,4000 | 0,0000/0,0000 | 131,0078/131,0077 | 0,15% |
| `classic_shelf_profile` | 593,9451/593,9459 | 17,6350/17,6350 | 0,4000/0,4000 | 0,0000/0,0000 | 120,7134/120,7134 | 0,00% |
| `arachne_lip_closed` | 98,3522/89,6542 | 2,9202/2,6619 | 0,4000/0,4000 | 0,0000/0,0000 | 131,0078/131,0077 | 9,70% |

In 52 casi su 54 lo scarto massimo è dello 0,47% o inferiore. Le due prove diagnostiche sul labbro da 0,6 mm mostrano uno scarto del 9,70% rispetto al riferimento. Rust completa il primo anello di rinforzo e collega il successivo. OrcaSlicer lascia aperto un lato di 8,193 mm ed effettua uno spostamento. L'opzione `--strict` applica la soglia dell'1% anche a queste due prove e segnala entrambe.

Lo script misura anche la posizione della prima estrusione di rinforzo lungo l'asse della mensola e richiede che in Rust inizi sul pilastro. Sul modello allineato questa estrusione parte 0,5185/0,5184 mm prima del bordo. Con rotazione di 30° inizia 0,3071 mm prima del bordo in Rust e 8,1756 mm oltre in OrcaSlicer. Una lunghezza totale simile può corrispondere a due ordini di deposizione diversi. Le misure non verificano la resistenza delle pareti stampate.

Con [overhangs.json](../examples/overhangs.json) sulla mensola a un pilastro la mediana delle tre esecuzioni CLI in modalità Arachne è 4,15/209,33 ms. I tempi comprendono avvio e I/O. OrcaSlicer esegue anche operazioni assenti dal simulatore.

## Correzione della geometria degli sbalzi

[La prova](../scripts/conical_benchmark.py) confronta 31 casi per ciascun generatore, Arachne e Classic. Isola una sola parete, senza riempimento, gusci solidi, supporti o classificazione dei tratti sospesi. Il confronto allinea una sola volta i centri degli ingombri dell'intero pezzo. Su ciascuno strato misura in entrambe le direzioni la distanza degli estremi e del punto medio di ogni segmento dalla linea più vicina dell'altro motore. È una misura campionata. Le soglie sono 0,05 mm per la distanza, 0,001 mm per la larghezza media ponderata per lunghezza, 1% per lunghezza XY e filamento E e 0,00001 mm per la quota Z.

Tutti i 62 casi rientrano nei limiti. Nella selezione seguente la prima colonna numerica riporta la lunghezza delle pareti sul primo strato in mm, Rust / OrcaSlicer. Le altre colonne mostrano gli scarti massimi tra gli strati.

| Caso | XY iniziale | Distanza mm | Larghezza mm | XY | E |
|---|---:|---:|---:|---:|---:|
| `arachne_disabled` | 30,3600/30,3600 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_angle_0` | 62,3600/62,3600 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_angle_30` | 54,0536/54,0536 | 0,00014 | 0,00000 | 0,001% | 0,000% |
| `arachne_angle_45` | 47,9672/47,9672 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_shelf` | 41,8016/41,8016 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_angle_70` | 30,3600/30,3600 | 0,00000 | 0,00000 | 0,000% | 0,001% |
| `arachne_angle_90` | 30,3600/30,3600 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_first` | 41,8016/41,8016 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_fine` | 41,8088/41,8088 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_xy` | 43,0016/43,0016 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_foot` | 40,6016/40,6016 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_arch-30` | 65,4864/65,4764 | 0,03188 | 0,00000 | 0,035% | 0,035% |
| `arachne_tall-arch` | 44,7200/44,7200 | 0,03188 | 0,00006 | 0,035% | 0,035% |
| `arachne_tall-ledge` | 22,3600/22,3600 | 0,03188 | 0,00011 | 0,021% | 0,026% |
| `arachne_tube` | 62,7069/62,6663 | 0,02629 | 0,00000 | 0,065% | 0,065% |
| `arachne_square_below` | 30,3600/30,3600 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `arachne_square_profile` | 47,6251/47,6251 | 0,00002 | 0,00000 | 0,000% | 0,000% |
| `arachne_round_profile` | 62,7069/62,6663 | 0,02033 | 0,00000 | 0,065% | 0,065% |
| `classic_shelf` | 41,8016/41,8016 | 0,00014 | 0,00000 | 0,001% | 0,000% |
| `classic_tall-arch` | 44,7200/44,7200 | 0,00010 | 0,00000 | 0,000% | 0,000% |
| `classic_square_profile` | 47,9200/47,9200 | 0,00000 | 0,00000 | 0,000% | 0,000% |
| `classic_tube` | 62,7069/62,7069 | 0,01313 | 0,00000 | 0,000% | 0,000% |

La mensola a 55° misura 41,8016 mm anche con primo strato da 0,3 mm. In quel caso il piano di campionamento coincide con il gradino a 1,8 mm. Prima della correzione lo strato apparteneva alla sezione superiore e la lunghezza iniziale saliva a 44,0864 mm. Sull'arco alto, il raccordo delle nervature riduce la distanza massima da 0,13224 a 0,03188 mm. Lo scarto maggiore sulla larghezza media è 0,00011 mm sulla mensola alta. Per l'incavo quadrato la soglia passa da 15,99 a 16 mm² tra `square_below` e `square_profile`.

Su `tall-arch.stl` con Arachne e angolo di 55° la mediana di tre avvii CLI è 6,36/260,85 ms. Le tre esportazioni Rust sono identiche. Le misure includono avvio e I/O. OrcaSlicer svolge anche altre operazioni, incluse le statistiche di stampa.

### Supporti sulle rampe

Il confronto usa [supports.json](../examples/supports.json), strati sincronizzati, rilevamento degli sbalzi attivo e riempimento al 100%. Le 20 prove principali e le 54 aggiunte da `--sweep` verificano le quote Z entro 0,00001 mm, gli indici esatti degli strati con base e interfaccia e il filamento complessivo per ciascuno dei due ruoli entro il 15%. L'opzione aggiunge 18 angoli intermedi per arco, sbalzo laterale e mensola. La distribuzione su un singolo strato può differire di più.

Prima di collegare le linee rade sui contorni e correggere l'espansione sul piatto, 12 casi su 74 superavano il 15%. Ora tutti i 74 casi rispettano le soglie. La media degli scarti massimi per modello e angolo scende dall'8,31% a circa l'1,20%. Lo scarto maggiore si osserva su `cantilever_59`, dove l’errore sul filamento dell’interfaccia è salito dal 7,70% al 9,44%. La tabella riporta una selezione dei risultati Rust / OrcaSlicer. L'ultima colonna indica lo scarto maggiore tra i due ruoli.

| Modello e angolo | Strati di base | Strati di interfaccia | E base mm | E interfaccia mm | Δ E |
|---|---:|---:|---:|---:|---:|
| `arch-0_55` | 0/0 | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `arch-0_70` | 4/4 | 8/8 | 13,701/13,877 | 15,747/15,748 | 1,27% |
| `arch-0_90` | 6/6 | 3/3 | 20,905/20,935 | 11,213/11,214 | 0,14% |
| `cantilever_55` | 2/2 | 8/8 | 3,524/3,576 | 1,012/0,995 | 1,69% |
| `cantilever_59` | 3/3 | 8/8 | 4,552/4,579 | 1,572/1,436 | 9,44% |
| `cantilever_65` | 4/4 | 8/8 | 14,449/14,682 | 14,801/14,857 | 1,59% |
| `cantilever_70` | 4/4 | 9/9 | 15,911/16,148 | 15,505/15,540 | 1,46% |
| `cantilever_90` | 6/6 | 3/3 | 22,494/22,514 | 10,524/10,524 | 0,09% |
| `shelf_55` | 1/1 | 7/7 | 6,230/6,347 | 1,715/1,675 | 2,38% |
| `shelf_59` | 2/2 | 7/7 | 8,700/9,496 | 2,362/2,377 | 8,38% |
| `shelf_64` | 3/3 | 7/7 | 21,494/21,912 | 26,700/26,780 | 1,91% |
| `shelf_70` | 3/3 | 8/8 | 24,421/24,806 | 30,179/30,200 | 1,55% |
| `shelf_72` | 4/4 | 8/8 | 28,784/29,144 | 33,569/33,605 | 1,23% |
| `shelf_90` | 5/5 | 3/3 | 39,741/40,052 | 21,397/21,405 | 0,78% |
| `tall-arch_30` | 0/0 | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `tall-arch_70` | 74/74 | 9/9 | 149,766/149,797 | 16,823/16,823 | 0,02% |
| `tall-arch_90` | 76/76 | 3/3 | 153,774/153,805 | 11,213/11,214 | 0,02% |

Con `tall-arch.stl` a 70° e supporti attivi le mediane di tre esecuzioni CLI sono 24,62/274,23 ms. Le esportazioni Rust coincidono byte per byte. Il tempo include avvio, slicing, G-code e I/O. OrcaSlicer elabora inoltre le statistiche di stampa.

Sulla mensola a 59° lo scarto massimo passa dal 28,26% all'8,38%. A 72° scende dal 18,29% all'1,23%. I test Rust verificano che i percorsi circondino il foro senza attraversarlo al terzo e all'ottavo strato. Controllano anche che l'espansione della base mantenga i tratti dell'interfaccia. Rimangono differenze nella posizione degli ancoraggi e nella quantità di materiale agli angoli. Il confronto non verifica la resistenza o il distacco dei supporti.

## Supporti e inclinazione del piatto

[Il confronto](../scripts/tilt_benchmark.py) usa OrcaSlicer 2.5.4 per Linux e [tilt.json](../examples/tilt.json) con Arachne, una parete, passo verticale di 0,2 mm e G-code ad alta precisione. La distanza superiore è 0,2 mm e quella laterale 0,35 mm. Le altezze dei supporti seguono quelle del pezzo. Il filtro dei piccoli sbalzi è spento. Sugli alberi `max_bridge_length=0` evita di escludere i contatti come ponti.

La mensola sporge di 3 mm con soglia 3°. Le due rampe avanzano di 0,28 o 0,38 mm per strato con soglia 30°. Per ciascuno dei quattro orientamenti del pezzo si provano piatto orizzontale, inclinazioni positive e negative attorno a X e attorno a Y. L’angolo è di 45° per la mensola e 30° per le rampe. La serie aggiuntiva varia l’avanzamento da 0,25 a 0,48 mm per strato con passo di 0,01 mm e inclinazione attorno a Y di −30° o −45°.

Il controllo **presenza** richiede gli stessi strati con supporti. **Ruoli** distingue anche base e interfaccia su ogni strato. **Dettaglio** aggiunge uno scarto massimo di 0,5 mm per ogni estremo XY rispetto al centro delle pareti esterne dello strato e un errore sul filamento entro il 5%. L’errore è la somma degli scarti assoluti per strato e ruolo, divisa per il consumo totale dei supporti di riferimento. Le frecce confrontano la versione che conservava le chiavi senza applicarle con la prima versione che le usa. Per gli alberi vedi anche la [verifica successiva](#pareti-dei-rami-cavi).

| Serie | Presenza | Ruoli | Dettaglio | Errore mediano di filamento sui casi attivi |
|---|---:|---:|---:|---:|
| Aderente e griglia | 96 → 120/120 | 80 → 120/120 | 80 → 120/120 | 0,79% |
| Griglia su 24 rampe | 22 → 48/48 | 9 → 48/48 | 0 → 48/48 | 0,47% |
| Organic e Tree slim | 80 → 120/120 | 48 → 116/120 | 32 → 48/120 | 10,81% |

I due gruppi da 120 comprendono ciascuno 48 casi in cui nessun supporto è previsto. Per gli alberi solo questi 48 superano il controllo di dettaglio. Sul fianco da 0,38 mm con inclinazione sfavorevole, tutte e quattro le rotazioni di Tree slim differiscono nei ruoli. A rotazione zero sullo strato 20 OrcaSlicer estrude 0,0897 mm di filamento della base accanto all’interfaccia, Rust solo l’interfaccia. La corrispondenza delle quote non garantisce il medesimo percorso dei rami.

Per i supporti normali lo scarto massimo degli estremi è 0,286 mm nel primo gruppo e 0,001 mm nella serie aggiuntiva. Nel caso a griglia da 0,28 mm con Y a −30° la base prosegue accanto all’interfaccia agli strati 10 e 21. Con avanzamento di 0,40 mm e Y a −45° il ritaglio prima della proiezione a griglia evita una cella in più al piede del pezzo.

Con inclinazione nulla sono stati confrontati anche i G-code di Rust con quelli precedenti per le tre serie di [grid_benchmark.py](../scripts/grid_benchmark.py). I 193 risultati Arachne e i 168 Classic coincidono byte per byte.

Tempi mediani di sette lanci successivi delle CLI su `sloping-wall.stl` con Y a −30°, in ms, Linux x86-64, Rust in release con due thread Rayon. Il tempo comprende avvio, caricamento e scrittura del G-code. OrcaSlicer esegue ulteriori operazioni, tra cui l’esportazione delle statistiche, e il confronto non misura il rapporto fra le velocità dei soli motori.

| Stile | Rust | OrcaSlicer 2.5.4 |
|---|---:|---:|
| Aderente | 9,18 | 219,39 |
| Griglia | 12,90 | 230,68 |
| Organic | 27,81 | 268,40 |
| Tree slim | 112,20 | 255,15 |

A geometria e profilo già caricati, su un solo thread, la mediana di nove gruppi di dieci chiamate a `Job::prepare_profile` è 1,23 ms con piatto orizzontale e 4,00 ms a −30° in stile aderente. La seconda misura comprende la generazione di 22 strati di supporti assenti nella prima. I tempi delle serie estese sono indicativi perché alcune esecuzioni si sovrappongono alle verifiche di compilazione.

## Supporti normali automatici

[Il confronto](../scripts/support_benchmark.py) usa 25 configurazioni, ciascuna su 20 strati. In OrcaSlicer imposta `independent_support_layer_height=0` per confrontare le stesse quote. Le 25 prove verificano Z entro 0,00001 mm, presenza della base e dell'interfaccia sugli stessi strati e larghezza media per ruolo entro 0,001 mm. In 23 casi, di cui 22 con stile aderente e uno a griglia, il test verifica anche la lunghezza estrusa XY e il filamento E con tolleranza 5% per ruolo e strato e i quattro estremi dei percorsi con tolleranza 0,5 mm rispetto al centro delle pareti. Confronta la direzione del tratto più lungo dal secondo strato quando il motivo ha una direzione prevalente. Per i due angoli speculari di `skip_ledge` accetta entrambe le diagonali. Le ultime due righe riportano scarti diagnostici senza soglie sulla quantità o sull'inviluppo.

Ogni coppia riporta Rust / OrcaSlicer. Le colonne del filamento sommano le estrusioni positive sul modello intero per ciascun ruolo. Lo scarto percentuale è il massimo fra lunghezza XY ed E su un singolo strato e ruolo. I valori nulli in `skip_span` e `plate_only` indicano che entrambi i programmi omettono i supporti.

| Caso | Base E mm | Interfaccia E mm | Scarto max XY o E | Scarto max bordi mm | Verifica |
|---|---:|---:|---:|---:|---|
| snug | 20,906/20,935 | 11,213/11,214 | 0,26% | 0,001 | con soglie |
| vertical | 18,993/19,118 | 11,441/11,441 | 1,13% | 0,001 | con soglie |
| rotated | 18,871/18,939 | 10,513/10,513 | 0,58% | 0,000 | con soglie |
| skip_span | 0,000/0,000 | 0,000/0,000 | 0,00% | 0,000 | con soglie |
| zero_gap | 22,804/22,833 | 10,371/10,448 | 0,73% | 0,022 | con soglie |
| large_gap | 20,906/20,935 | 7,476/7,476 | 0,26% | 0,001 | con soglie |
| no_interface | 26,600/26,629 | 0,000/0,000 | 0,26% | 0,001 | con soglie |
| clearance | 19,647/19,941 | 9,773/9,773 | 2,58% | 0,001 | con soglie |
| angle | 18,993/19,118 | 11,441/11,441 | 1,13% | 0,001 | con soglie |
| wider | 23,373/23,402 | 12,510/12,510 | 0,26% | 0,001 | con soglie |
| flows | 18,815/18,841 | 8,971/8,971 | 0,26% | 0,001 | con soglie |
| alternating | 20,024/20,053 | 11,213/11,214 | 0,26% | 0,001 | con soglie |
| dense | 20,906/20,935 | 22,090/21,375 | 3,36% | 0,178 | con soglie |
| rectilinear | 20,906/20,935 | 10,458/10,459 | 0,26% | 0,001 | con soglie |
| crossed | 20,906/20,935 | 11,327/11,327 | 0,26% | 0,001 | con soglie |
| concentric | 20,906/20,935 | 10,371/10,448 | 0,73% | 0,022 | con soglie |
| interlaced | 20,906/20,935 | 10,458/10,243 | 2,12% | 0,161 | con soglie |
| expansion | 25,761/25,823 | 13,377/13,389 | 0,25% | 0,001 | con soglie |
| narrow_foot | 16,036/16,044 | 11,213/11,214 | 0,13% | 0,001 | con soglie |
| ledge | 22,494/22,514 | 10,523/10,524 | 0,16% | 0,001 | con soglie |
| skip_ledge | 11,643/11,739 | 0,500/0,500 | 0,92% | 0,001 | con soglie |
| plate_only | 0,000/0,000 | 0,000/0,000 | 0,00% | 0,000 | con soglie |
| grid | 31,905/31,933 | 18,613/18,613 | 0,15% | 0,000 | con soglie |
| window | 5,694/5,694 | 18,689/19,046 | 8,71% | 0,400 | diagnostica |
| bottom_gap | 1,898/1,898 | 22,427/22,784 | 8,71% | 0,400 | diagnostica |

Il massimo scarto nei 23 casi con soglie è 3,36% per lunghezza o filamento e 0,178 mm sui bordi. Sul modello con finestra e [profilo di esempio](../examples/supports.json) i due programmi generano interfacce agli strati 4–5 e 9–11. La base occupa gli strati 6–8. Il primo contatto inferiore è più corto in Rust.

Con l'espansione orizzontale di 1 mm il ritaglio del contatto riduce lo scarto massimo per strato dal 13,08% allo 0,25%. Anche la base senza espansione e la mensola rientrano ora nelle soglie. Su `skip_ledge` il filamento dell'interfaccia è sceso da 10,523 a 0,500 mm, lo stesso valore di OrcaSlicer a tre decimali. I due appoggi rimasti si trovano sotto gli angoli liberi. Lo scarto massimo per strato è passato dal 2007,81% allo 0,92% e quello sui bordi da 10,080 a 0,001 mm. Le velocità di raffreddamento, la resistenza e la facilità di distacco non sono state valutate.

### Supporti a griglia

[La prova](../scripts/grid_benchmark.py) confronta sei modelli, venti configurazioni e due generatori di pareti. Confronta solo base e interfaccia dei supporti normali a griglia. Per ogni ruolo richiede gli stessi strati, scarti di lunghezza XY ed estrusione E entro il 5% per strato, larghezza media entro 0,001 mm ed estremi XY entro 0,5 mm rispetto al centro del pezzo. La tolleranza su Z è 0,00001 mm. I supporti seguono le quote del modello.

Prima della modifica 40 casi su 240 rientravano nelle soglie. Ora sono 230, di cui 115 con Arachne e 115 con Classic. I casi con ruoli presenti su strati diversi scendono da 24 a 10. Fra i 230 casi concordi, lo scarto massimo su XY o E è 4,70% sull'arco a 30° con espansione di 1 mm. Lo scarto massimo sugli estremi è 0,258 mm sullo sbalzo a 30° con distanza di interfaccia di 0,3 mm.

La tabella riporta una selezione Arachne. I valori di E sono in mm di filamento Rust / OrcaSlicer sulla versione aggiornata. Le percentuali indicano lo scarto massimo per ruolo e strato. Se mancano interi strati di un ruolo, lo scarto percentuale viene omesso.

| Caso | E base | E interfaccia | Δ XY o E prima | Δ XY o E dopo |
|---|---:|---:|---:|---:|
| `arch-0_default` | 31,905/31,933 | 18,613/18,613 | 10,62% | 0,15% |
| `cantilever_default` | 30,918/30,937 | 17,433/17,433 | 7,08% | 0,10% |
| `shelf_default` | 45,477/45,766 | 27,104/27,105 | 19,40% | 0,99% |
| `arch-90_default` | 32,425/32,734 | 18,430/18,988 | 32,73% | 2,94% |
| `cantilever-30_default` | 36,082/36,275 | 20,289/20,289 | 6,42% | 0,86% |
| `arch-30_default` | 36,616/37,024 | 19,256/19,256 | 38,72% | 1,87% |
| `arch-0_wide` | 39,406/39,704 | 18,903/18,903 | — | 1,41% |
| `cantilever_skip` | 28,794/28,989 | 12,598/12,649 | 33,82% | 1,04% |
| `cantilever-30_angled` | 34,665/35,150 | 18,829/18,644 | 10,63% | 2,22% |
| `shelf_crossed` | 45,477/45,766 | 24,176/24,568 | 19,40% | 1,59% |
| `arch-30_skip` | 0,000/19,535 | 0,000/7,792 | — | — |

Con cordoni da 0,5 mm su `arch-0`, le colonne laterali continuano a fianco dell'interfaccia agli strati 7 e 8. Il nono contiene solo l'interfaccia. Su `shelf_crossed` le due direzioni dell'interfaccia condividono il contorno, anche attorno al pilastro. All'ottavo strato i percorsi misurano circa 271,4 mm in Rust e 275,8 mm in OrcaSlicer, distribuiti rispettivamente su quattro e tre catene.

Le dieci prove diagnostiche riguardano `arch-30` con `bridge_no_support=1`. Rust riconosce due estremità appoggiate ed esclude il ponte. OrcaSlicer mantiene sei strati di base e tre di interfaccia. Con una parete Arachne gli appoggi seguono un solo lato dell'arco. Con `--strict` queste differenze fanno fallire la prova.

Con `--angles` lo script esegue una prova separata dello stesso arco Arachne con una parete. Cambia la rotazione dell'STL tenendo fisso l'angolo del riempimento. Su 25 orientamenti, compresi 0°, 30° e 90° già provati, otto concordano. Rust omette i supporti in tutti i casi. OrcaSlicer li genera in 17 casi, con 27,327 mm di filamento a 30°, zero a 30,001° e 27,326 mm a 30,01°. La prova misura le differenze di percorso. Non stabilisce quale campata sia stampabile senza supporti.

#### Direzione della griglia e numero di pareti

Con `--walls` lo script esamina `shelf`, `cantilever`, `cantilever-30` e `tall-ledge`, con esclusione dei ponti, da una a quattro pareti e linee a 0°, 45° e 90°. È una serie separata con alcune configurazioni in comune con la precedente. Con Arachne e Classic, 90 casi su 96 rispettavano le soglie. Ora le rispettano tutti e 96. Lo scarto massimo per strato e ruolo su lunghezza o filamento è 3,71%.

Su `cantilever-30` con griglia verticale e da una a tre pareti lo scarto massimo passa dal 9,30% allo 0,54%. Un foro divide una riga in due. Il riempimento ora conserva i ritorni brevi su entrambi i lati del foro e segue il bordo inclinato prima di collegare la riga successiva. Al terzo strato la base passa da 85,60 a 94,39 mm contro 94,38 mm in OrcaSlicer. Dal secondo al sesto strato il test Rust richiede quattro percorsi di 8,00, 14,93, 31,74 e 39,71 mm, ciascuno entro 0,02 mm dalla misura del riferimento.

Con tre pareti e griglia verticale la lunghezza totale della base su `cantilever-30` passa da 1.174,403 a 1.218,312 mm contro 1.222,357 mm nel riferimento. Gli spostamenti scendono da 717,219 a 699,148 mm. Con il metodo di misura descritto sotto, tre serie di 30 esecuzioni CLI danno 4,208/4,246, 4,313/4,336 e 4,143/4,632 ms prima e dopo la correzione. La mediana aumenta da 0,023 a 0,489 ms a seconda della serie.

Altre 270 configurazioni a griglia su cinque modelli, con due, tre o quattro pareti e direzioni da 0° a 170° a intervalli di 10°, producono G-code identico fra due esecuzioni Rust. Con i supporti disattivati i 15 casi di controllo coincidono anche con il binario precedente.

#### Costo dei percorsi a griglia

Le misure storiche della prima revisione della griglia, prima della correzione dei ritorni brevi, usano [supports.json](../examples/supports.json) con `--support-style=grid --bridge-no-support=1`, il numero di pareti e l'angolo indicati. Confrontano le build release Rust prima e dopo l'intervento. Ogni serie alterna l'ordine degli eseguibili, scarta i primi quattro avvii di ciascuno e riporta la mediana dei 30 successivi, con uscita e diagnostica su `/dev/null`. I tempi in ms includono avvio, importazione ed esportazione. L'ultima colonna confronta quella revisione con OrcaSlicer 2.5.4 a quote sincronizzate.

| Modello | Pareti | Angolo | Serie 1 prima/dopo | Serie 2 prima/dopo | Serie 3 prima/dopo | Δ max XY o E |
|---|---:|---:|---:|---:|---:|---:|
| `shelf` | 2 | 0° | 2,846/3,306 | 2,822/2,957 | 3,104/3,225 | 4,52% |
| `cantilever-30` | 3 | 0° | 4,351/4,554 | 4,624/5,040 | 4,432/4,340 | 0,86% |
| `cantilever-30` | 4 | 45° | 4,360/4,744 | 5,466/5,584 | 4,784/5,020 | 2,22% |
| `cantilever-30` | 3 | 90° | 4,198/4,459 | 4,598/5,008 | 4,299/4,691 | 9,30% |
| `tall-ledge` | 2 | 0° | 6,321/5,959 | 7,400/7,185 | 7,011/7,084 | 1,04% |

Le mediane aumentano in 12 serie su 15, fino a 0,460 ms. Su `tall-ledge` la lunghezza della base passa da 4.017,650 a 5.779,980 mm contro 5.786,347 mm in OrcaSlicer. Gli spostamenti senza estrusione passano da 1.428,537 a 2.773,334 mm contro 2.952,767 mm.

### Ponti e zone di contatto

[Il confronto dedicato](../scripts/bridge_support_benchmark.py) esamina 39 configurazioni per ciascuno dei generatori Arachne e Classic. Con `--sweep` si arriva a 96 per generatore. La prova estesa varia larghezza dei supporti, spazio fra le linee di interfaccia, sovrapposizione sulle pareti, spessore dei ponti e direzione dei supporti. Include anche lo sbalzo ruotato di 30°. Confronta separatamente base, interfaccia, ponte esterno e superficie inferiore dopo il primo strato. Misura gli estremi dei percorsi rispetto al centro delle pareti dell'intero modello. Questo consente di controllare anche uno strato con sole pareti a sbalzo.

Tutte le 186 prove con soglie superano i controlli. Lo script richiede gli stessi ruoli sugli stessi strati, quote Z entro 0,00001 mm, larghezza media per ruolo e strato entro 0,001 mm, estremi entro 0,5 mm e scarti su lunghezza estrusa XY e filamento entro il 5%. Lo scarto massimo è 4,93% sullo sbalzo ruotato con quattro pareti Arachne e supporti a 45°. Quello sui bordi è 0,485 mm sulla mensola con quattro pareti e ponti spessi. I valori sono in mm di filamento Rust / OrcaSlicer. La tabella mostra una selezione delle prove Arachne.

| Caso | Base | Interfaccia | Ponte | Faccia inferiore | Scarto max XY o E |
|---|---:|---:|---:|---:|---:|
| `arch-0` | 0,000/0,000 | 0,000/0,000 | 8,061/8,061 | 0,000/0,000 | 0,00% |
| `arch-0_no_shell` | 19,727/19,756 | 10,142/10,142 | 0,000/0,000 | 0,000/0,000 | 0,28% |
| `cantilever` | 11,643/11,739 | 0,500/0,500 | 7,400/7,400 | 0,000/0,000 | 0,92% |
| `cantilever_thick` | 11,643/11,739 | 0,333/0,333 | 10,416/10,416 | 0,000/0,000 | 0,92% |
| `shelf` | 21,607/21,994 | 0,999/0,999 | 15,706/16,129 | 0,000/0,000 | 2,62% |
| `shelf_no_shell` | 39,741/40,052 | 21,396/21,405 | 0,000/0,000 | 0,000/0,000 | 1,19% |
| `shelf_overlap` | 21,174/21,572 | 0,723/0,723 | 15,929/16,352 | 0,000/0,000 | 2,59% |
| `direct` | 22,804/22,833 | 10,371/10,448 | 0,000/0,000 | 8,302/8,302 | 0,73% |
| `direct_half` | 22,804/22,833 | 10,371/10,448 | 0,000/0,000 | 3,711/3,711 | 0,73% |
| `excluded` | 0,000/0,000 | 0,000/0,000 | 8,061/8,061 | 0,000/0,000 | 0,00% |
| `round_1` | 20,906/20,935 | 7,476/7,476 | 11,346/11,346 | 0,000/0,000 | 0,26% |
| `round_1.2` | 20,906/20,935 | 3,738/3,738 | 11,912/11,912 | 0,000/0,000 | 0,26% |

Il profilo [bridge_supports.json](../examples/bridge_supports.json) corrisponde ai casi `arch-0_thick`, `cantilever_thick` e `shelf_thick`. Con l'esclusione disattivata sul ponte di 12 mm, i fili tondi riducono a due i tre strati di interfaccia previsti. Portando `bridge_flow` da 1 a 1,2 ne rimane uno solo. A distanza superiore zero, `direct` usa il motivo della faccia inferiore. Con `bridge_no_support=1`, `excluded` mantiene l'estrusione da ponte.

#### Da due a quattro pareti

Sul modello `shelf` con due pareti il percorso dell'interfaccia ripassava vicino a una linea già tracciata. All'ottavo strato i due programmi ora usano circa 76,7 mm di percorso XY. La prova Rust controlla che una sola passata su ciascun lato attraversi la mezzeria e che la lunghezza dell’interfaccia sia compresa fra 76,5 e 78 mm. Sullo sbalzo con quattro pareti verifica che il raccordo obliquo si fermi a 0,8 passi dalla linea orizzontale.

Per ogni generatore si provano `cantilever` e `shelf` con due, tre e quattro pareti in sei configurazioni ciascuno. Confrontando i due binari release Rust con gli stessi risultati di OrcaSlicer, le prove entro tutte le soglie sono passate da 3 su 72 a 72 su 72. La media degli scarti massimi per caso su XY ed E è scesa dal 13,86% all'1,78% dopo la correzione dei tratti sovrapposti. Con il nuovo ordine di scansione sale leggermente all'1,83%. Lo scarto massimo è passato dal 36,35% al 3,20%.

Le coppie seguenti riportano i consumi Rust / OrcaSlicer in mm di filamento. L'ultima colonna comprende anche le differenze sul ponte. Considerando soltanto i supporti Arachne con due pareti, il massimo scarto su `shelf` scende dal 32,18% all'1,77% e su `cantilever` dal 9,56% all'1,73%.

| Generatore e caso | Base | Interfaccia | Ponte | Scarto max XY o E |
|---|---:|---:|---:|---:|
| `arachne_pair` | 19,518/19,713 | 3,634/3,634 | 6,727/6,727 | 1,73% |
| `arachne_cantilever_3` | 20,231/20,348 | 4,843/4,843 | 6,050/6,050 | 1,00% |
| `arachne_cantilever_3_tight` | 20,231/20,348 | 5,505/5,665 | 6,050/6,050 | 2,85% |
| `arachne_cantilever_4` | 20,345/20,581 | 5,572/5,644 | 5,355/5,355 | 1,92% |
| `arachne_frame` | 33,016/33,394 | 6,835/6,836 | 14,757/15,102 | 2,29% |
| `arachne_shelf_3` | 34,268/34,615 | 10,187/10,187 | 14,086/14,087 | 1,55% |
| `arachne_shelf_4` | 35,509/35,849 | 11,144/11,216 | 13,059/13,294 | 1,77% |
| `classic_pair` | 19,556/19,751 | 3,689/3,689 | 6,716/6,716 | 1,74% |
| `classic_frame` | 33,053/33,428 | 6,910/6,910 | 14,706/15,051 | 2,29% |
| `classic_shelf_3` | 34,303/34,647 | 10,250/10,251 | 14,037/14,038 | 1,54% |
| `classic_shelf_4` | 35,550/35,887 | 11,211/11,283 | 13,014/13,248 | 1,77% |

#### Sbalzo ruotato

Sul modello `cantilever-30` i supporti avevano collegamenti mancanti o ripetuti. Il motore segue ora il verso della scansione verticale di OrcaSlicer nel sistema ruotato e anticipa le giunzioni a T verso la riga successiva. Le 36 configurazioni con più pareti che prima fallivano rientrano tutte nelle stesse tolleranze. La media degli scarti massimi su XY ed E passa dal 9,21% all'1,35%. Lo scarto massimo sugli estremi passa da 1,238 a 0,430 mm.

Si aggiungono 18 prove con linee di supporto a 90°, incluse sei su questo pezzo. Tutte superano le soglie. I test Rust misurano anche le lunghezze delle singole catene di estrusione dal secondo al sesto strato. Con tre pareti e righe orizzontali si ottengono due bordi separati e una catena principale di circa 39,7 mm. A 90° una riga prosegue lungo il lato inclinato e raggiunge lo spigolo superiore. Le due catene misurano circa 11,5 e 34,8 mm.

| Generatore e caso | Base | Interfaccia | Ponte | Scarto max XY o E |
|---|---:|---:|---:|---:|
| `arachne_cantilever-30_2` | 17,913/17,948 | 3,990/3,867 | 6,727/6,727 | 3,22% |
| `arachne_cantilever-30_2_wide` | 19,135/19,172 | 4,372/4,369 | 6,727/6,727 | 0,32% |
| `arachne_cantilever-30_3` | 19,548/19,588 | 4,947/4,947 | 6,037/6,050 | 0,38% |
| `arachne_cantilever-30_3_vertical` | 18,865/18,892 | 5,124/5,122 | 6,037/6,050 | 0,27% |
| `arachne_cantilever-30_4_angled` | 19,032/19,253 | 5,550/5,757 | 5,355/5,355 | 4,93% |
| `classic_cantilever-30_2_overlap` | 17,704/17,749 | 3,782/3,682 | 6,763/6,763 | 2,76% |
| `classic_cantilever-30_3_vertical` | 18,893/18,935 | 5,177/5,172 | 6,040/6,040 | 0,45% |
| `classic_cantilever-30_4_thick` | 20,249/20,280 | 4,076/4,076 | 6,718/6,718 | 0,30% |

#### Scarti ancora aperti

Le altre sei prove sono diagnostiche. Con `--strict` lo script applica loro le stesse soglie.

- Con una parete in Arachne lo scarto massimo sullo sbalzo a 30° è 12,22%. Sull'arco a 30° OrcaSlicer lascia una base sul primo strato senza colonne superiori. Rust la omette.
- Sul bordo di 0,6 mm la base differisce del 3,54%. Il ponte in Rust usa 2,149 mm di filamento contro 2,571 mm. La differenza del 16,40% riguarda i collegamenti lungo la zona interna del ponte.

#### Tempi e spostamenti

Su `tall-ledge`, con supporti aderenti ed esclusione dei ponti, la mediana di tre esecuzioni CLI è 7,49/203,15 ms con Arachne e 7,28/181,07 ms con Classic. I file Rust coincidono byte per byte nelle tre ripetizioni per generatore. Le misure includono avvio e I/O. OrcaSlicer esegue anche operazioni assenti dal simulatore, perciò il confronto non misura la velocità del solo motore di slicing.

Per misurare il costo della modifica abbiamo alternato due versioni release della CLI `inspect`, prima e dopo la correzione dei percorsi obliqui. Le prove usano [supports.json](../examples/supports.json) con `--bridge-no-support=1`, `--wall-loops` e `--support-angle` come indicato. Ogni serie esclude i primi quattro avvii di ciascun binario e riporta la mediana dei 30 successivi, con uscita e diagnostica su `/dev/null`. I tempi in ms includono importazione ed esportazione. Ogni coppia riporta prima / dopo.

| Modello | Pareti | Angolo | Serie 1 | Serie 2 | Serie 3 |
|---|---:|---:|---:|---:|---:|
| `shelf` | 2 | 0° | 3,561/3,555 | 3,602/3,719 | 3,980/4,482 |
| `cantilever-30` | 3 | 0° | 4,130/4,293 | 4,063/4,204 | 4,260/4,448 |
| `cantilever-30` | 4 | 45° | 3,817/3,901 | 4,009/4,143 | 4,272/4,306 |
| `cantilever-30` | 3 | 90° | 4,241/4,392 | 4,807/4,781 | 4,132/4,130 |
| `tall-ledge` | 2 | 0° | 7,258/7,634 | 9,210/8,479 | 6,944/7,027 |

Sul modello ruotato con tre pareti e linee orizzontali l’aumento della mediana varia fra 0,141 e 0,188 ms nelle tre serie. Con le linee a 90° il segno della variazione dipende dalla serie. Gli spostamenti senza estrusione aumentano con tre pareti e diminuiscono con quattro pareti e linee a 45°. La tabella riporta la lunghezza XY in mm sull'intero pezzo, prima / dopo, senza lo spostamento iniziale.

| Modello | Pareti | Angolo | Spostamenti | Base | Interfaccia |
|---|---:|---:|---:|---:|---:|
| `shelf` | 2 | 0° | 590,636/625,849 | 1111,991/1111,991 | 230,216/230,216 |
| `cantilever-30` | 3 | 0° | 648,865/694,650 | 621,037/658,363 | 166,616/166,616 |
| `cantilever-30` | 4 | 45° | 630,216/592,972 | 680,622/641,012 | 198,538/186,909 |
| `cantilever-30` | 3 | 90° | 652,712/668,337 | 607,702/635,380 | 172,569/172,569 |
| `tall-ledge` | 2 | 0° | 2953,051/2823,313 | 4630,715/4651,163 | 123,885/122,385 |

In 270 prove aggiuntive, due esportazioni Rust per configurazione coincidono byte per byte e il lettore G-code non rileva estrusioni nulle o coordinate non finite. Le prove usano `cantilever`, `cantilever-30`, `arch-30`, `shelf` e `tube` con due, tre e quattro pareti e angoli da 0° a 170° a intervalli di 10°. Sui 15 casi con supporti disattivati e impostazioni predefinite, salvo il numero di pareti, l'uscita coincide anche con quella della versione precedente. Questi controlli di stabilità non misurano la corrispondenza con OrcaSlicer.

## Supporti ad albero automatici

[Il confronto](../scripts/tree_benchmark.py) usa 23 configurazioni, quote sincronizzate con il modello e le stesse impostazioni generali del confronto sui supporti normali. In tutti i casi verifica il numero di strati e le quote entro 0,00001 mm. In dieci prove controlla inoltre gli strati di ciascun ruolo, la larghezza media per strato entro 0,001 mm, i quattro estremi delle interfacce entro 0,5 mm e il filamento complessivo di ciascun ruolo entro il 10%. Le altre tredici prove riportano gli scarti senza soglie sulle estrusioni.

Ogni coppia riporta Rust / OrcaSlicer. I valori E sommano il filamento estruso in mm per il ruolo indicato. Gli strati contano quelli in cui compare il ruolo, compreso il piede per la base. I due ruoli possono comparire nello stesso strato.

| Caso | Base E mm | Strati base | Interfaccia E mm | Strati interfaccia | Verifica |
|---|---:|---:|---:|---:|---|
| default | 22,666/25,022 | 6/6 | 9,766/9,766 | 3/3 | con soglie |
| organic | 83,655/83,114 | 76/76 | 9,766/9,766 | 3/3 | con soglie |
| ledge | 85,598/90,737 | 76/76 | 10,546/10,546 | 3/3 | con soglie |
| one_wall | 80,801/80,231 | 76/76 | 9,766/9,766 | 3/3 | con soglie |
| plate_only | 83,655/83,114 | 76/76 | 9,766/9,766 | 3/3 | con soglie |
| larger_gap | 22,666/25,022 | 6/6 | 6,511/6,511 | 2/2 | con soglie |
| short_span | 0,000/0,000 | 0/0 | 0,000/0,000 | 0/0 | con soglie |
| slim | 190,532/197,436 | 76/76 | 17,613/19,337 | 3/3 | con soglie |
| vertical | 22,970/25,264 | 6/6 | 10,941/10,941 | 3/3 | con soglie |
| manual_brim | 22,666/25,022 | 6/6 | 9,766/9,766 | 3/3 | con soglie |
| strong | 199,453/170,621 | 76/76 | 17,613/19,358 | 3/3 | diagnostica |
| hybrid | 199,453/172,055 | 76/76 | 17,613/19,337 | 3/3 | diagnostica |
| hybrid_shelf | 58,377/54,399 | 5/5 | 19,578/26,772 | 3/3 | diagnostica |
| slim_ledge | 237,829/179,075 | 76/76 | 20,301/20,634 | 3/3 | diagnostica |
| window | 5,558/21,084 | 3/8 | 14,906/15,037 | 5/5 | diagnostica |
| window_plate | 10,731/20,589 | 8/8 | 3,924/2,325 | 3/3 | diagnostica |
| rotated | 23,119/27,584 | 6/6 | 10,025/10,025 | 3/3 | diagnostica |
| no_roof | 84,898/84,619 | 79/79 | 0,000/0,000 | 0/0 | diagnostica |
| two_walls | 113,499/119,930 | 76/76 | 9,766/9,766 | 3/3 | diagnostica |
| thicker | 94,449/91,968 | 76/76 | 9,766/9,766 | 3/3 | diagnostica |
| steep | 152,357/102,466 | 76/76 | 9,766/9,766 | 3/3 | diagnostica |
| preferred | 87,381/122,746 | 76/76 | 9,766/9,766 | 3/3 | diagnostica |
| sparse_tips | 71,483/69,127 | 76/76 | 9,766/9,766 | 3/3 | diagnostica |

Sul modello `tall-arch` la luce del ponte è 12 mm a 16 mm dal piatto. Con [trees.json](../examples/trees.json) lo scarto sulla base passa da +5,28% a +0,65%. Senza interfaccia il consumo passa da 112,702 a 84,898 mm contro 84,619 mm. Sullo sbalzo alto `ledge` lo scarto peggiora da +0,30% a −5,66%. Il G-code Rust del caso `organic` coincide su tre esecuzioni.

Nel caso `window` con due interfacce inferiori, Rust inizia i rami sulla base del modello mentre OrcaSlicer aggiunge percorsi fino al piatto. Restano 3 strati di base contro 8. Con `steep` a 20° il simulatore mantiene più rami separati e consuma circa il 49% in più per la base. Le dieci prove con soglie non garantiscono l’equivalenza delle singole diramazioni.

### Pareti dei rami cavi

Questa sezione documenta la prima implementazione dei rami cavi. Per i risultati dopo la pulizia delle curve e il calcolo parallelo vedi [Tempi dei supporti ad albero](#tempi-dei-supporti-ad-albero).

[La prova](../scripts/branch_benchmark.py) confronta cinque modelli, quattro stili e tre valori di `tree_support_wall_count` (0, 1, 2). Il profilo [branches.json](../examples/branches.json) riproduce il caso snello con due pareti su `floating-tip`. Con `--strict` servono le stesse quote Z entro 0,00001 mm e gli stessi ruoli di supporto per strato. Tutte le 60 configurazioni superano questi controlli sia prima sia dopo. Sull’isola con appoggio diretto si richiedono anche gli stessi conteggi per strato di giunzioni aperte, possibili ancoraggi e percorsi. Superano questa prova tutte e nove le combinazioni di stile non organico e numero di pareti, prima nessuna. Per misurare anche la versione precedente si aggiunge `--baseline /percorso/inspect-precedente`.

Per gli altri indicatori si escludono il piede sul piatto e le interfacce. Dal G-code si ricostruiscono i percorsi continui. Una distanza fra estremi di 0,15 passi con tolleranza 0,005 mm suggerisce una giunzione aperta. Una distanza di almeno il 75% della larghezza indica un possibile ancoraggio. La colonna comune somma i minimi dei due conteggi strato per strato. Queste stime non verificano la posizione dei punti né la forma dei percorsi.

| Indicatore | Rust prima | Rust ora | OrcaSlicer 2.5.4 | Conteggio comune ora |
|---|---:|---:|---:|---:|
| Giunzioni aperte | 0 | 2579 | 2234 | 1837 |
| Possibili ancoraggi | 0 | 4606 | 3592 | 3118 |

Per calcolare l’errore sul filamento si sommano gli scarti assoluti di E della base per strato e si divide per il consumo di riferimento negli stessi strati. Sulle 60 configurazioni la mediana varia da 15,76% a 15,90%. Le differenze di segno opposto tra strati possono compensarsi nei totali della prima tabella. Nell’organico incidono in particolare le sezioni delle punte subito sotto l’interfaccia.

| Stile | Errore mediano prima → dopo |
|---|---:|
| Organico | 7,02% → 18,62% |
| Snello | 13,83% → 8,10% |
| Robusto | 18,19% → 14,44% |
| Ibrido | 18,88% → 15,96% |

Sulle 120 prove con piatto inclinato e alberi coincidono la presenza in 120 casi e i ruoli in 116. Il controllo di dettaglio passa da 48 a 51 casi, inclusi 48 senza estrusioni. L’errore mediano dei 72 casi attivi, qui comprensivo di piede e interfaccia e separato per ruolo, varia da 10,81% a 9,77%.

Per confrontare la posizione dei percorsi sono stati campionati 90 strati di `floating-tip`, `arch-0` e `tall-arch`, con stili organico e snello e una o due pareti. Si usano tutti gli strati della base sopra il piede per i primi due modelli. Per l’arco alto si prendono il 2°, i multipli di 10 fino al 70° e gli ultimi tre sotto l’interfaccia. Dopo aver centrato le pareti esterne, si campiona ogni linea a intervalli uguali di al massimo 0,02 mm. Si calcola la percentuale dei punti di un programma entro 0,2 mm da un punto dell’altro e si fa la media delle due direzioni per strato. La mediana dei 90 valori passa dal 41,01% al 45,34%. Per l’organico passa dal 36,49% al 41,03%, per lo snello dal 48,45% al 48,48%. La misura riguarda solo la posizione delle linee centrali su questi strati.

[La prova di distanza](../scripts/branch_clearance.py) controlla solo Rust su archi a 0°, 17°, 45° e 73°, con i quattro stili, tre conteggi di pareti e larghezze di 0,4 e 0,5 mm. Misura la distanza minima di ogni segmento della base sopra il piede da entrambi i pilastri. Su 96 lavori e 460714 segmenti il difetto massimo rispetto a 0,35 mm più mezzo cordone è 0,000742 mm, entro la tolleranza di 0,002 mm.

Tempi mediani di sette lanci delle CLI in ms, Linux x86-64, Rust in release con due thread Rayon. L’ordine delle due versioni Rust si alterna. Sono compresi avvio, lettura e scrittura del G-code. OrcaSlicer produce anche statistiche e comandi di stampa, quindi questi tempi non isolano la velocità dei soli algoritmi. Ogni versione Rust emette G-code identico nei sette lanci.

| Modello | Stile | Rust prima | Rust ora | OrcaSlicer 2.5.4 |
|---|---|---:|---:|---:|
| tall-arch | organic | 54,65 | 99,34 | 411,44 |
| tall-arch | tree_slim | 95,05 | 280,23 | 448,46 |
| sloping-wall | organic | 29,76 | 65,57 | 326,61 |
| sloping-wall | tree_slim | 127,37 | 478,41 | 334,07 |

### Tempi dei supporti ad albero

[La prova](../scripts/branch_timing.py) confronta la versione precedente dei rami cavi con quella che ripulisce le curve della parete interna, riusa lo spazio libero nelle sezioni ripetute e calcola le impronte indipendenti in parallelo. Per includere la prima versione si aggiunge `--baseline /percorso/inspect-precedente`. Per ciascuna configurazione si alternano le due CLI Rust e si lancia OrcaSlicer 2.5.4 per ogni ripetizione. Si verificano la stabilità del G-code per ciascuna versione Rust e la corrispondenza delle quote e dei ruoli di supporto rispetto al riferimento.

Tempi mediani in ms su nove esecuzioni, Linux x86-64, release, due thread Rayon. I profili usano il conteggio automatico delle pareti, [trees.json](../examples/trees.json) sull’arco e [tilt.json](../examples/tilt.json) con supporti ad albero e limite del ponte zero sulla parete inclinata. Sono inclusi avvio, importazione ed esportazione. OrcaSlicer calcola anche statistiche e comandi di stampa. Le differenze di tempo non misurano il rapporto fra le velocità dei soli motori.

| Geometria | Stile | Rust prima | Rust ora | OrcaSlicer | Δ Rust |
|---|---|---:|---:|---:|---:|
| tall-arch | organic | 93,59 | 76,34 | 368,80 | -18,4% |
| tall-arch | tree_slim | 231,70 | 133,94 | 351,79 | -42,2% |
| sloping-wall | organic | 51,71 | 46,73 | 367,15 | -9,6% |
| sloping-wall | tree_slim | 338,73 | 110,27 | 272,81 | -67,4% |

A parità di pulizia geometrica, la versione con riuso e parallelismo produce G-code identico byte per byte alla versione seriale nelle 307 configurazioni delle cinque serie (23 alberi, 60 zone critiche, 44 punte, 120 inclinazioni, 60 rami cavi). Le serie hanno casi in comune. Il test Rust sulla parete inclinata confronta inoltre uno e quattro thread. Nelle 96 prove di distanza dopo la pulizia sono stati controllati 343.572 segmenti. Il difetto massimo resta 0,000742 mm rispetto alla tolleranza di 0,002 mm.

**Effetti sul percorso.** Nelle 60 configurazioni dei rami cavi coincidono gli strati per ruolo. Sulle nove punte ad appoggio diretto coincidono anche i conteggi per strato di ancoraggi, giunzioni e percorsi. L’errore mediano sul filamento della base sopra il piede è 15,90% → 16,32%, con 18,62% → 18,62% per l’organico, 8,10% → 12,21% per lo snello, 14,44% → 15,15% per il robusto e 15,96% → 18,28% per l’ibrido. Sui 90 strati già campionati, la mediana della vicinanza bidirezionale entro 0,2 mm resta al 45,34%. Su altri 88 strati della parete inclinata con una e due pareti resta al 75,74%.

Su `shelf` con `tree_slim` e sole zone critiche, agli strati da 2 a 5 la versione precedente generava ogni volta 16 ancoraggi con meno di 0,02 mm di percorso oltre i sei passi iniziali. Sia Rust aggiornato sia OrcaSlicer ne producono zero. La base passa da 73,323 a 69,083 mm contro 80,824 mm di riferimento. Lo scarto aumenta dal 9,28% al 14,53%. Restano differenze nella forma dei rami e nel numero di anelli.

Nel confronto con piatto inclinato la presenza coincide in 120 casi e i ruoli in 116. Le prove di dettaglio superate scendono da 51 a 48, tutte senza estrusioni. Su tre rotazioni della rampa da 0,28 mm con stile snello gli estremi XY restano entro 0,5 mm ma l’errore sul filamento supera il 5%. La mediana sui 72 casi attivi passa dal 9,77% al 9,78%.

### Solo zone critiche

[Il confronto](../scripts/critical_tree_benchmark.py) usa [critical_trees.json](../examples/critical_trees.json) e la CLI ufficiale 2.5.4. Verifica 14 forme con quattro stili e aggiunge quattro casi di contatto diretto con e senza filtro. Confronta tutte le quote Z entro 0,00001 mm e gli indici esatti degli strati che contengono base o interfaccia. A distanza superiore zero verifica anche gli indici dei ponti e delle superfici inferiori.

Con il filtro gli strati coincidono in 60 casi su 60 rispetto a 31 su 60 prima di implementarlo. Con `--strict` anche gli indici di base e interfaccia devono coincidere separatamente e il filamento complessivo per ruolo deve rientrare nel 10% del riferimento. Sull'isola sospesa queste soglie si applicano sempre.

Con il controllo separato di pareti e riempimento gli indici coincidono anche per ciascun ruolo in tutti e 60 i casi. Dopo la pulizia delle pareti interne passano 47 prove su 60 entro il 10% di filamento rispetto alle 48 precedenti. In 33 casi entrambi i programmi omettono i supporti. Fra i 27 casi con supporti, 14 rientrano nelle soglie e 13 mostrano differenze. Sullo sbalzo `organic_long-ledge`, entrambi i programmi ora usano solo rami.

| Caso | Strati con supporto Rust/Orca | E base mm | E interfaccia mm | Δ massimo E per ruolo |
|---|---:|---:|---:|---:|
| `organic_arch-0` | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `organic_cantilever` | 9/9 | 24,118/27,878 | 10,546/10,546 | 13,49% |
| `organic_cantilever-30` | 9/9 | 26,467/30,171 | 10,478/10,478 | 12,28% |
| `organic_tall-ledge` | 79/79 | 85,598/90,737 | 10,546/10,546 | 5,66% |
| `organic_short-ledge` | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `organic_long-ledge` | 9/9 | 14,968/14,885 | 0,000/0,000 | 0,56% |
| `organic_floating-tip` | 9/9 | 9,684/9,035 | 2,528/2,530 | 7,18% |
| `tree_slim_floating-tip` | 9/9 | 27,409/27,823 | 0,000/0,000 | 1,49% |
| `tree_strong_floating-tip` | 9/9 | 27,409/27,823 | 0,000/0,000 | 1,49% |
| `tree_hybrid_floating-tip` | 9/9 | 27,409/27,823 | 0,000/0,000 | 1,49% |
| `tree_slim_long-ledge` | 9/9 | 21,378/22,729 | 8,798/8,951 | 5,94% |
| `tree_strong_shelf` | 8/8 | 75,586/82,580 | 38,410/41,040 | 8,47% |
| `tree_hybrid_tall-ledge` | 79/79 | 243,658/179,075 | 20,301/20,634 | 36,06% |
| `direct_0_arch-0` | 10/10 | 26,459/28,865 | 9,917/9,993 | 8,33% |
| `direct_1_arch-0` | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |

Con 0,4 mm di larghezza la fascia di appoggio si estende per 0,5 mm. Gli sbalzi da 3,49 e 3,51 mm hanno quindi un vertice rispettivamente a 2,99 e 3,01 mm oltre la fascia. In tutti e quattro gli stili solo il secondo riceve supporti.

In `direct_0` e `direct_1` il limite di lunghezza del ponte è zero e sono attive tre interfacce superiori. Senza il filtro, lo strato 11 dell'arco usa una superficie inferiore a contatto con i supporti. Con il filtro il ponte rimane libero. Il test Rust verifica anche che la chiave non cambi il G-code dei supporti normali.

#### Isola sospesa

Con `--tips` il confronto esegue 11 configurazioni per ognuno dei quattro stili sulla stessa isola di 4 × 4 mm, a 2 mm dal piatto. Le configurazioni includono il profilo di partenza e singole modifiche a filtro, vincolo al piatto, numero di interfacce, inclinazione di allargamento, diametro, pareti, bordo, distanza Z, spaziatura dell'interfaccia e larghezza del cordone. Alcune opzioni hanno effetto solo su determinati stili. I quattro casi di partenza compaiono anche nelle 60 prove sopra.

Le configurazioni che superano entrambe le soglie passano da 3 a 44 su 44. Lo scarto massimo per ruolo è 7,54% su `organic_gap`. Con il profilo iniziale gli stili snello, robusto e ibrido sostengono l'isola direttamente negli strati da 1 a 9. L'organico usa sei strati di rami e tre di interfaccia. Il confronto non richiede la stessa disposizione dei singoli rami o lo stesso numero di anelli.

| Variante | Strati con supporto Rust/Orca | E base mm | E interfaccia mm | Δ massimo E per ruolo |
|---|---:|---:|---:|---:|
| `organic_no_roof` | 9/9 | 14,015/13,853 | 0,000/0,000 | 1,17% |
| `organic_gap` | 8/8 | 8,413/9,099 | 2,528/2,530 | 7,54% |
| `organic_dense` | 9/9 | 9,684/10,224 | 3,273/3,277 | 5,28% |
| `organic_wide` | 9/9 | 10,009/10,175 | 2,926/2,926 | 1,63% |
| `tree_slim_ordinary` | 9/9 | 18,322/17,473 | 8,417/8,370 | 4,86% |
| `tree_slim_thin` | 9/9 | 25,821/25,143 | 0,000/0,000 | 2,70% |
| `tree_strong_brim` | 9/9 | 24,330/24,686 | 0,000/0,000 | 1,44% |
| `tree_hybrid_single` | 9/9 | 19,936/20,079 | 0,000/0,000 | 0,72% |

In 120 prove di stabilità precedenti alla modifica delle pareti dei rami, due esportazioni Rust per configurazione coincidono byte per byte e il lettore G-code non rileva movimenti non finiti o estrusioni nulle. Le prove combinano quattro stili, cinque modelli (`floating-tip`, `cantilever-30`, `shelf`, `arch-30`, `long-ledge`) e sei profili che comprendono anche la stiratura e le interfacce a griglia. Questi controlli non misurano il distacco dei supporti o la qualità di stampa.

### Lunghezza massima del ponte

Con `--bridges` il confronto verifica 48 archi con luce di 12 mm a 0° e 90°, 16 sbalzi con una, due, tre o quattro pareti e 14 varianti di `long-ledge`. Usa gli alberi organici, il filtro delle zone critiche disattivato sugli archi e attivo sugli sbalzi. Controlla le quote Z e gli indici di ogni strato che contiene rami o interfacce, separati per ruolo. Con `--strict` impone anche il limite del 10% sul filamento totale di ciascun ruolo. I valori E sono in mm di filamento.

| Verifica | Prima | Adesso |
|---|---:|---:|
| Strati con supporti | 52/78 | 78/78 |
| Strati per ruolo | 42/78 | 78/78 |
| Strati per ruolo e filamento entro il 10% | 26/78 | 76/78 |

Nell'arco con una parete, la parte sospesa del perimetro misura 11,6 mm. Due prolungamenti di 0,4 mm portano la lunghezza a 12,4 mm. Il riempimento con gli ancoraggi occupa circa 13,576 mm. La tabella mostra prima la riduzione del contatto e poi la scomparsa del supporto. Con due pareti la seconda soglia sale a circa 14,586 mm. Sullo sbalzo da 3,51 mm il riempimento occupa circa 7,35005 mm in direzione trasversale. Tra `below` (7,35 mm) e `above` (7,36 mm) scompare l'interfaccia ma i bordi liberi restano sostenuti.

| Caso | Strati con supporto Rust/Orca | E base mm | E interfaccia mm | Δ massimo E per ruolo |
|---|---:|---:|---:|---:|
| `arch_0_1_12.01` | 9/9 | 23,861/25,022 | 9,766/9,766 | 4,64% |
| `arch_0_1_12.41` | 9/9 | 22,661/25,123 | 8,840/8,840 | 9,80% |
| `arch_0_1_13.6` | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `arch_0_2_13.6` | 9/9 | 19,773/21,293 | 7,963/7,963 | 7,14% |
| `arch_0_2_14.7` | 0/0 | 0,000/0,000 | 0,000/0,000 | 0,00% |
| `long-ledge_1` | 9/9 | 14,659/14,885 | 0,000/0,000 | 1,52% |
| `long-ledge_2` | 9/9 | 9,126/8,781 | 1,384/1,384 | 3,94% |
| `ledge-6_1` | 9/9 | 19,491/20,653 | 0,000/0,000 | 5,63% |
| `ledge-9_1` | 9/9 | 25,719/25,583 | 0,000/0,000 | 0,53% |
| `below` | 9/9 | 8,597/9,144 | 2,982/2,982 | 5,98% |
| `above` | 9/9 | 14,659/14,885 | 0,000/0,000 | 1,52% |
| `no_bottom` | 9/9 | 8,597/9,144 | 2,982/2,982 | 5,98% |
| `zero_gap` | 10/10 | 10,745/11,405 | 0,866/0,865 | 5,79% |
| `gap` | 8/8 | 12,500/14,120 | 0,000/0,000 | 11,48% |
| `large_tip` | 9/9 | 8,623/11,230 | 1,258/1,598 | 23,21% |

Le prove `gap` (distanza superiore 0,4 mm) e `large_tip` (diametro della punta 1,2 mm) superano la soglia sul materiale. Su `large_tip` lo scarto riguarda anche i piccoli dischi d'interfaccia. Le verifiche confrontano gli strati e il filamento complessivo. La forma e la posizione dei singoli rami possono differire.

#### Archi ruotati

Con `--rotated` si ripetono le 24 combinazioni di pareti e soglie sull'arco a 30°. Il controllo degli estremi dopo il ritaglio porta gli strati per ruolo da 22 a 24 corrispondenze e le prove entro il 10% di filamento da 16 a 18. Con una parete e limite di 16 mm rimane un solo bordo sostenuto da rami. Con due pareti compare anche una striscia di interfaccia. Nei sei casi con limite di 12 o 12,01 mm la base usa il 14,70% di filamento in meno del riferimento.

| Caso | Strati con supporto Rust/Orca | E base mm | E interfaccia mm | Δ massimo E per ruolo |
|---|---:|---:|---:|---:|
| `arch_30_1_12` | 9/9 | 23,528/27,584 | 10,025/10,025 | 14,70% |
| `arch_30_1_12.41` | 9/9 | 23,179/25,489 | 9,468/9,517 | 9,06% |
| `arch_30_1_16` | 9/9 | 12,230/12,814 | 0,000/0,000 | 4,55% |
| `arch_30_2_16` | 9/9 | 20,570/21,631 | 1,359/1,399 | 4,90% |
| `arch_30_3_16` | 9/9 | 23,179/25,480 | 9,468/9,648 | 9,03% |

Il comando diagnostico `python3 -B scripts/critical_tree_benchmark.py /percorso/OrcaSlicer --angles` usa un limite di 20 mm. Varia la rotazione da 0° a 90° con passo di 5°, il numero di pareti da una a tre e l'opzione `detect_overhang_wall`. La prova termina con errore quando differiscono gli strati per ruolo.

| Configurazione | Strati con supporti | Strati per ruolo | Anche filamento entro il 10% |
|---|---:|---:|---:|
| Prima del nuovo filtro | 53/114 | 30/114 | 12/114 |
| Rilevamento disattivato | 57/57 | 57/57 | 57/57 |
| Rilevamento attivo | 44/57 | 30/57 | 14/57 |
| Totale attuale | 101/114 | 87/114 | 71/114 |

Con il rilevamento disattivato entrambi i programmi omettono tutti gli alberi. Con il rilevamento attivo, Rust omette gli appoggi presenti nel riferimento a 15° con una parete, a 25° con due e a 60° con una o due. A 40°, 45° e 55° aggiunge supporti con una, due e tre pareti. In altre 14 prove cambiano gli strati per ruolo. L'arrotondamento degli estremi può modificare la classificazione dei tratti quasi collineari. Anche quando il numero di pareti è uguale, l'esito a 30° con tre pareti e soglia di 20 mm differisce dalla prova a 16 mm perché cambia l'area del riempimento da sostenere.

#### Tempi di generazione degli alberi

Tempi mediani in ms della CLI Rust in release, prima e dopo il nuovo filtro. Ogni riga alterna l'ordine degli eseguibili, scarta i primi quattro avvii di ciascuno e misura i 30 successivi, con uscita e diagnostica su `/dev/null`. Il profilo è `trees.json`, salvo `long-ledge` che usa `critical_trees.json`. Le colonne indicano le modifiche a `wall_loops` e `max_bridge_length`.

| Modello | Pareti | Limite mm | Prima | Adesso |
|---|---:|---:|---:|---:|
| `long-ledge` | 1 | 10 | 5,485 | 7,589 |
| `arch-0` | 2 | 12,41 | 3,197 | 11,227 |
| `arch-30` | 2 | 16 | 14,646 | 11,717 |
| `tall-arch` | 1 | 10 | 42,201 | 42,386 |

Il costo dipende anche dai percorsi aggiunti o rimossi. Su `arch-0` il vecchio filtro eliminava tutti gli alberi. Ora il simulatore genera nove strati di supporti. Su `arch-30` la zona di contatto si riduce.

## Finitura dei supporti

[Il confronto](../scripts/ironing_benchmark.py) parte da [support_ironing.json](../examples/support_ironing.json) e usa gli stessi strati del modello. Verifica 20 quote entro 0,00001 mm, la presenza dei ruoli per strato, l’altezza del cordone di stiratura, la sua larghezza media entro 0,001 mm, la velocità e la direzione rettilinea. Nelle prove `speed` e `absolute` confronta anche le velocità di struttura e interfaccia dopo il primo strato. Le prime 20 prove richiedono scarti entro l’1% sia per la lunghezza XY della stiratura sia per il filamento corrispondente, entro 0,15 mm per gli estremi XY e entro il 5% per il filamento di ogni strato d’interfaccia. Le ultime quattro riportano queste misure senza applicare le soglie.

Le colonne E riportano millimetri di filamento Rust/OrcaSlicer. Gli scarti sono i massimi per strato. La numerazione degli strati parte da 1. In `off` mancano le interfacce superiori. In `loop` la stiratura è disattivata per isolare l'effetto dell'anello dentellato.

| Prova | Strato stirato | E stiratura | E interfacce | Δ stiratura XY o E | Δ estremi mm | Δ E interfacce |
|---|---:|---:|---:|---:|---:|---:|
| default | 9 | 2,9481/2,9481 | 21,3746/21,3750 | 0,00% | 0,045 | 0,00% |
| vertical | 9 | 2,9372/2,9372 | 22,1406/22,1406 | 0,00% | 0,050 | 0,00% |
| rotated | 9 | 2,9736/2,9738 | 22,5250/22,5420 | 0,01% | 0,015 | 0,08% |
| flow | 9 | 5,8322/5,8323 | 21,3746/21,3750 | 0,00% | 0,045 | 0,00% |
| dense | 9 | 5,9226/5,9226 | 21,3746/21,3750 | 0,00% | 0,025 | 0,00% |
| wide | 9 | 1,1581/1,1581 | 21,3746/21,3750 | 0,00% | 0,113 | 0,00% |
| angle | 9 | 2,9736/2,9738 | 22,5250/22,5420 | 0,01% | 0,022 | 0,08% |
| concentric | 9 | 2,9745/2,9514 | 21,3746/21,3750 | 0,78% | 0,000 | 0,00% |
| off | — | 0,0000/0,0000 | 0,0000/0,0000 | 0,00% | 0,000 | 0,00% |
| two | 9 | 2,9481/2,9481 | 14,2497/14,2499 | 0,00% | 0,045 | 0,00% |
| gap | 8 | 2,9372/2,9372 | 21,3746/21,3750 | 0,00% | 0,050 | 0,00% |
| width | 9 | 3,6931/3,6931 | 21,8864/21,8869 | 0,00% | 0,045 | 0,00% |
| ratios | 9 | 2,9481/2,9481 | 16,0309/16,0312 | 0,00% | 0,045 | 0,00% |
| speed | 9 | 2,9481/2,9481 | 21,3746/21,3750 | 0,00% | 0,045 | 0,00% |
| absolute | 9 | 2,9481/2,9481 | 21,3746/21,3750 | 0,00% | 0,045 | 0,00% |
| loop | — | 0,0000/0,0000 | 11,0954/11,0949 | 0,00% | 0,000 | 0,02% |
| grid | 9 | 4,9765/4,9762 | 36,5547/37,9805 | 0,01% | 0,045 | 3,75% |
| organic | 9 | 2,7902/2,7902 | 21,3746/21,3746 | 0,00% | 0,045 | 0,00% |
| rectilinear | 9 | 2,9743/2,9744 | 22,4603/22,4726 | 0,00% | 0,045 | 0,06% |
| interlaced | 9 | 2,9743/2,9744 | 22,4603/22,4726 | 0,00% | 0,045 | 0,06% |
| rings (diagnostica) | 9 | 2,9481/2,9481 | 22,2582/22,4268 | 0,00% | 0,045 | 0,75% |
| crossed (diagnostica) | 9 | 2,9372/2,9372 | 22,3611/21,6671 | 0,00% | 0,050 | 3,20% |
| bottom (diagnostica) | 11 | 2,9372/2,9372 | 28,8501/28,2138 | 0,00% | 0,050 | 14,48% |
| slim (diagnostica) | 9 | 4,4273/4,5288 | 36,0269/37,2548 | 2,24% | 0,101 | 4,11% |

La posizione finale delle pareti sullo strato precedente può cambiare il verso della prima passata sui supporti. Su `wide` lo scarto degli estremi XY passa da 0,001 a 0,113 mm con il nuovo ordine delle isole. Rimane entro il limite di 0,15 mm e il consumo di filamento di stiratura coincide a quattro decimali.

Con `flow` si passa dal 10% al 20% di flusso. Il cordone passa da 0,02 a 0,04 mm di altezza e la velocità da 20 a 17 mm/s. Con `gap` il contatto scende di uno strato. Nel caso `bottom` sulla finestra coincidono la quota e la direzione della stiratura, ma resta uno scarto del 14,48% su uno strato d’interfaccia. Con l’albero snello resta uno scarto del 2,24% sulla stiratura. Queste prove misurano la geometria e il materiale previsto, senza misurare la finitura fisica o la facilità di distacco.

## Raft

[Il confronto](../scripts/raft_benchmark.py) parte da [raft.json](../examples/raft.json), con primo strato da 0,2 mm e larghezza iniziale di 0,4 mm. Verifica il numero di strati e tutte le quote Z entro 0,00001 mm. Per il primo strato del modello verifica il filamento delle pareti esterne e della superficie inferiore entro il 2,5%. Per le estrusioni prima del modello confronta la larghezza media per ruolo entro 0,001 mm, oltre all’altezza e alla velocità della stiratura.

Nelle 25 prove con soglie si controllano anche i ruoli, le direzioni principali delle interfacce rettilinee, la lunghezza XY e il filamento E per ruolo e strato entro il 2% e i quattro estremi XY entro 0,2 mm. La soglia iniziale di 0,15 mm sui bordi è stata portata a mezzo ugello dopo aver verificato il caso `iron_2`. Le due passate piene partono da lati opposti e le estremità libere sporgono rispetto ai raccordi. Lo scarto misurato è di 0,161 mm. La lunghezza e il consumo di filamento mantengono le stesse soglie.

Le coppie indicano Rust/OrcaSlicer. I valori E sommano il filamento in mm prima del primo strato del modello. Le ultime due prove riportano gli scarti per i ruoli presenti in entrambi i programmi senza applicare le soglie su lunghezze e bordi.

| Prova | Z primo strato modello mm | E base | E interfacce | E stiratura | Δ massimo XY o E | Δ estremi mm |
|---|---:|---:|---:|---:|---:|---:|
| raft_1 | 0,500 | 0,000/0,000 | 5,216/5,236 | 0,000/0,000 | 0,39% | 0,000 |
| raft_2 | 0,800 | 18,204/18,316 | 7,353/7,382 | 0,000/0,000 | 0,61% | 0,000 |
| raft_3 | 1,100 | 18,204/18,316 | 15,910/15,939 | 0,000/0,000 | 0,61% | 0,000 |
| raft_4 | 1,400 | 22,341/22,486 | 15,910/15,939 | 0,000/0,000 | 0,80% | 0,001 |
| raft_5 | 1,700 | 22,341/22,486 | 24,467/24,495 | 0,000/0,000 | 0,80% | 0,001 |
| raft_6 | 2,000 | 26,478/26,657 | 24,467/24,495 | 0,000/0,000 | 0,80% | 0,001 |
| rounded | 1,200 | 18,204/18,316 | 15,910/15,939 | 0,000/0,000 | 0,61% | 0,000 |
| gap | 1,250 | 18,204/18,316 | 15,910/15,939 | 0,000/0,000 | 0,61% | 0,000 |
| zero | 1,000 | 18,204/18,316 | 15,910/15,939 | 0,000/0,000 | 0,61% | 0,000 |
| direct | 1,000 | 18,204/18,316 | 15,874/15,924 | 0,000/0,000 | 0,69% | 0,021 |
| density | 1,100 | 13,000/13,086 | 15,910/15,939 | 0,000/0,000 | 0,66% | 0,000 |
| expansion | 1,100 | 34,949/35,079 | 33,370/33,437 | 0,000/0,000 | 0,38% | 0,000 |
| flange | 1,100 | 28,188/28,328 | 15,910/15,939 | 0,000/0,000 | 0,49% | 0,000 |
| first | 1,150 | 22,678/22,838 | 15,910/15,939 | 0,000/0,000 | 0,70% | 0,000 |
| width | 1,100 | 19,347/19,451 | 17,958/18,026 | 0,000/0,000 | 0,70% | 0,000 |
| spacing | 1,100 | 17,825/17,906 | 15,195/15,268 | 0,000/0,000 | 0,88% | 0,000 |
| interface | 1,100 | 18,204/18,316 | 21,605/21,635 | 0,000/0,000 | 0,61% | 0,000 |
| solid | 1,100 | 18,204/18,297 | 35,370/35,382 | 0,000/0,000 | 0,51% | 0,047 |
| iron | 1,100 | 18,204/18,297 | 35,370/35,382 | 4,498/4,498 | 0,51% | 0,047 |
| iron_2 | 0,800 | 18,204/18,297 | 16,272/16,277 | 4,498/4,498 | 0,51% | 0,161 |
| snug | 1,100 | 16,401/16,508 | 14,039/14,134 | 0,000/0,000 | 0,99% | 0,000 |
| hole | 1,100 | 18,204/18,316 | 15,910/15,939 | 0,000/0,000 | 0,61% | 0,000 |
| islands | 1,100 | 36,408/36,631 | 31,820/31,867 | 0,000/0,000 | 0,61% | 0,000 |
| thin | 1,100 | 12,187/12,244 | 7,913/7,948 | 0,000/0,000 | 1,01% | 0,000 |
| arch_grid | 1,200 | 42,647/42,645 | 31,820/31,867 | 0,000/0,000 | 0,82% | 0,001 |
| angle (diagnostica) | 1,100 | 29,413/29,652 | 26,593/27,092 | 0,000/0,000 | 2,89% | 0,216 |
| arch (diagnostica) | 1,200 | 33,427/33,727 | 18,585/18,770 | 0,000/0,000 | 2,29% | 0,150 |

Con tre strati il contatto termina a 0,8 mm. La distanza di 0,1 mm porta il primo strato del modello a 1,1 mm. Arrotondandola a uno strato intero si arriva a 1,2 mm. Sull'arco le colonne attraversano questa distanza. Nelle zone esterne al contatto l'altezza del cordone passa da 0,2 a 0,5 mm. Il caso con griglia ruotata di 30° mostra gli scarti più alti, fino al 2,89% sul singolo strato e 0,216 mm sul bordo. Le prove con colonne impiegano quote sincronizzate. In `arch_grid` le cinque righe della base sul secondo strato si uniscono con quattro svolte per un totale di 31,43 mm. Il controllo esclude ritorni aggiuntivi sulle due righe al bordo.

## Brim, skirt e quota finale

[Il confronto](../scripts/adhesion_benchmark.py) usa larghezza iniziale di 0,4 mm salvo variazioni esplicite, limite di portata di 20 mm³/s e rallentamento per raffreddamento disattivato in OrcaSlicer. Ogni prova controlla il numero degli strati, le quote Z entro 0,00001 mm, i ruoli per strato, le velocità e la larghezza media entro 0,001 mm.

Le prime 33 prove verificano anche il numero di percorsi continui e applicano tre soglie. Per ogni ruolo e strato lo scarto massimo sulla lunghezza estrusa XY o sul filamento E è dell'1%. Gli estremi del percorso devono coincidere entro 0,1 mm e il punto di partenza del primo skirt entro 0,2 mm rispetto al centro delle pareti. Le ultime tre righe sono diagnostiche. Le coppie indicano Rust/OrcaSlicer in mm di filamento. Lo scarto sul punto di partenza vale zero quando lo skirt è assente.

| Prova | E skirt | E brim | Δ massimo XY o E | Δ estremi mm | Δ inizio mm |
|---|---:|---:|---:|---:|---:|
| skirt | 1,351/1,350 | 0,000/0,000 | 0,05% | 0,000 | 0,125 |
| triple | 11,890/11,885 | 0,000/0,000 | 0,05% | 0,000 | 0,091 |
| touch | 2,028/2,018 | 0,000/0,000 | 0,49% | 0,000 | 0,000 |
| shield | 14,924/14,917 | 0,000/0,000 | 0,05% | 0,000 | 0,069 |
| minimum | 7,412/7,411 | 0,000/0,000 | 0,02% | 0,000 | 0,129 |
| speed | 1,351/1,350 | 0,000/0,000 | 0,05% | 0,000 | 0,000 |
| fallback | 1,351/1,350 | 0,000/0,000 | 0,05% | 0,000 | 0,125 |
| first | 7,960/7,958 | 0,000/0,000 | 0,02% | 0,000 | 0,046 |
| precise | 2,123/2,122 | 0,000/0,000 | 0,04% | 0,000 | 0,117 |
| taller | 1,044/1,044 | 0,000/0,000 | 0,05% | 0,000 | 0,123 |
| min_z | 1,636/1,636 | 0,000/0,000 | 0,05% | 0,000 | 0,125 |
| max_z | 1,044/1,044 | 0,000/0,000 | 0,05% | 0,000 | 0,123 |
| perobject | 2,188/2,187 | 0,000/0,000 | 0,02% | 0,000 | 0,125 |
| slope | 36,278/36,265 | 0,000/0,000 | 0,04% | 0,000 | 0,125 |
| off | 0,000/0,000 | 0,000/0,000 | 0,00% | 0,000 | 0,000 |
| narrow | 0,000/0,000 | 0,000/0,000 | 0,00% | 0,000 | 0,000 |
| pair | 0,000/0,000 | 2,030/2,029 | 0,05% | 0,000 | 0,000 |
| outer | 0,000/0,000 | 9,716/9,709 | 0,07% | 0,000 | 0,000 |
| inner | 0,000/0,000 | 1,285/1,285 | 0,05% | 0,000 | 0,000 |
| both | 0,000/0,000 | 11,001/10,994 | 0,07% | 0,000 | 0,000 |
| gap | 0,000/0,000 | 10,163/10,155 | 0,08% | 0,000 | 0,000 |
| flow | 0,000/0,000 | 7,773/7,767 | 0,07% | 0,000 | 0,000 |
| wide | 0,000/0,000 | 11,230/11,222 | 0,07% | 0,000 | 0,000 |
| closed | 0,000/0,000 | 9,725/9,718 | 0,07% | 0,000 | 0,000 |
| auto | 0,000/0,000 | 4,965/4,958 | 0,14% | 0,000 | 0,000 |
| ears | 0,000/0,000 | 4,410/4,386 | 0,55% | 0,001 | 0,000 |
| threshold | 0,000/0,000 | 0,000/0,000 | 0,00% | 0,000 | 0,000 |
| ear_gap | 0,000/0,000 | 6,667/6,647 | 0,29% | 0,049 | 0,000 |
| corners | 0,000/0,000 | 5,512/5,482 | 0,55% | 0,001 | 0,000 |
| profile | 5,783/5,776 | 11,031/11,020 | 0,12% | 0,011 | 0,094 |
| cylinder | 2,430/2,429 | 14,054/14,052 | 0,03% | 0,003 | 0,140 |
| bracket | 4,952/4,948 | 15,227/15,217 | 0,08% | 0,011 | 0,090 |
| raft | 2,149/2,149 | 0,000/0,000 | 0,00% | 0,000 | 0,000 |
| arch | 2,337/2,334 | 3,531/3,555 | 0,67% | 0,000 | 0,077 |
| nested | 3,312/3,311 | 33,285/33,294 | 0,04% | 0,009 | 0,044 |
| islands | 3,126/3,125 | 35,082/35,069 | 0,04% | 0,006 | 0,034 |

Il profilo [adhesion.json](../examples/adhesion.json) genera anelli esterni e interni sul modello forato. Lo scarto maggiore nelle prove con soglie riguarda i dischi agli angoli. Nella prova `precise` entrambi i programmi terminano a Z 2 mm. Alzando il minimo a 0,2 mm nella prova `min_z`, terminano a Z 2,05 mm.

## Precisione XY e correzione dei primi strati

[Il confronto](../scripts/dimension_benchmark.py) usa 28 configurazioni con soglie e tre diagnostiche. Tutte le prove confrontano il numero degli strati, le quote Z entro 0,00001 mm e la presenza dei ruoli selezionati su ciascuno strato. Si considerano la parete esterna, lo skirt e il brim. Sul cubo si aggiunge il solido interno per verificare la rampa di densità.

Per i primi 28 casi lo scarto ammesso sugli estremi XY di pareti e anelli rispetto al centro delle prime pareti è di 0,01 mm. Sul modello forato si misura con la stessa tolleranza la distanza fra lati opposti del foro e fra i punti più interni dei raccordi, proiettati sugli assi XY. La larghezza media di ciascun ruolo per strato deve concordare entro 0,001 mm. La lunghezza estrusa XY e il filamento E devono concordare entro l'1%. La prima coppia indica la distanza X tra le linee centrali estreme della parete sul primo strato del modello, in mm, Rust/OrcaSlicer. Le altre colonne riportano gli scarti massimi. Il trattino indica un controllo non applicabile.

| Prova | Distanza X | Δ estremi mm | Δ foro mm | Δ larghezza mm | Δ XY o E |
|---|---:|---:|---:|---:|---:|
| larger | 7,900/7,900 | 0,0000 | — | 0,0000 | 0,01% |
| smaller | 7,400/7,400 | 0,0000 | — | 0,0000 | 0,01% |
| classic | 7,800/7,800 | 0,0000 | — | 0,0000 | 0,01% |
| bore | 7,600/7,600 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| plug | 7,600/7,600 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| wide | 7,500/7,500 | 0,0000 | 0,0007 | 0,0000 | 0,00% |
| fine | 7,600/7,600 | 0,0000 | 0,0001 | 0,0000 | 0,00% |
| grow | 8,000/8,000 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| shrink | 7,400/7,400 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| thicken | 7,800/7,800 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| thin | 7,400/7,400 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| first | 7,200/7,200 | 0,0000 | — | 0,0000 | 0,01% |
| three | 7,200/7,200 | 0,0003 | — | 0,0000 | 0,01% |
| combined | 7,200/7,200 | 0,0000 | — | 0,0000 | 0,01% |
| frame | 7,200/7,200 | 0,0000 | 0,0000 | 0,0000 | 0,00% |
| brim | 7,200/7,200 | 0,0001 | — | 0,0000 | 0,07% |
| follow | 7,200/7,200 | 0,0001 | — | 0,0000 | 0,08% |
| skirt | 7,200/7,200 | 0,0005 | — | 0,0000 | 0,05% |
| profile | 7,200/7,200 | 0,0001 | 0,0000 | 0,0000 | 0,08% |
| density | 7,600/7,600 | 0,0000 | — | 0,0000 | 0,01% |
| ramp | 7,300/7,300 | 0,0000 | — | 0,0000 | 0,01% |
| minimum | 7,600/7,600 | 0,0000 | — | 0,0000 | 0,01% |
| rib | 14,700/14,700 | 0,0000 | — | 0,0000 | 0,00% |
| slot | 14,450/14,450 | 0,0000 | — | 0,0000 | 0,00% |
| narrow | 7,700/7,700 | 0,0000 | — | 0,0000 | 0,35% |
| bracket | 13,200/13,200 | 0,0000 | — | 0,0000 | 0,00% |
| islands | 18,000/18,000 | 0,0000 | — | 0,0000 | 0,00% |
| raft | 7,600/7,600 | 0,0000 | — | 0,0000 | 0,01% |
| fin (diagnostica) | 15,450/15,084 | 0,1830 | — | 0,0002 | 0,93% |
| cylinder (diagnostica) | 15,162/15,162 | 0,0002 | — | 0,0000 | 0,00% |
| nested (diagnostica) | 19,600/19,600 | 0,0000 | — | 0,0000 | 0,00% |

Con [dimensions.json](../examples/dimensions.json) la distanza iniziale fra le linee centrali esterne è 7,2 mm in entrambi i programmi. Il raccordo delle pareti sui fori riduce lo scarto massimo sugli angoli da 0,092 mm a meno di 0,001 mm nelle prove incluse. Nella diagnostica `fin` la parete Rust conserva una nervatura più lunga. La distanza complessiva fra le estremità differisce di 0,366 mm. Sul cilindro lo scarto per lato è sceso da 0,0188 a 0,0002 mm. Queste misure riguardano il percorso simulato. Il risultato fisico dipende anche da materiale, flusso e calibrazione.

## Fori poligonali

[Lo script](../scripts/polyhole_benchmark.py) confronta 21 configurazioni a due valori di `wall_maximum_deviation`, 0,025 mm e 0,005 mm. Misura solo il percorso della parete del foro, escludendo l'esterno del pezzo. Il riconoscimento delle pareti a sbalzo è disattivato per evitare cambi di ruolo sul foro ruotato. Le quote Z devono concordare entro 0,00001 mm e il foro deve esistere sugli stessi strati. Vengono confrontati per strato la larghezza media entro 0,001 mm, la lunghezza XY e il filamento E entro l'1%.

Per ogni strato lo script misura anche la distanza dal centro della parete esterna al percorso interno in 180 direzioni a intervalli di 2°. Chiude il tratto mancante alla giunzione solo per questa misura. Come limite di regressione usa il doppio della deviazione configurata, 0,05 o 0,01 mm. L'obiettivo più severo per il profilo ordinario è 0,03 mm. Aggiungendo `--strict` anche questo obiettivo diventa vincolante.

**Quattro casi superano 0,03 mm** con la deviazione ordinaria, indicati in grassetto. Il massimo è 0,0368 mm con il foro allargato di 0,2 mm per lato. Con deviazione di 0,005 mm tutti i casi restano entro 0,01 mm. Il raccordo dei vertici e la semplificazione delle polilinee possono spostare i singoli tratti anche quando la lunghezza complessiva è molto vicina.

La tabella riporta la lunghezza cumulativa del percorso in mm Rust/OrcaSlicer e lo scarto massimo per strato sulla lunghezza o sul filamento con la deviazione ordinaria. Le ultime due colonne indicano il massimo scarto radiale in mm con ciascuna deviazione.

| Prova | Strati con foro | Lunghezza | Δ XY o E | Δ r a 0,025 | Δ r a 0,005 |
|---|---:|---:|---:|---:|---:|
| off | 10 | 137,758/137,369 | 0,29% | 0,0250 | 0,0019 |
| twisted | 10 | 144,611/144,610 | 0,02% | 0,0199 | 0,0029 |
| fixed | 10 | 144,611/144,600 | 0,01% | 0,0199 | 0,0020 |
| classic | 10 | 145,403/145,408 | 0,01% | 0,0005 | 0,0005 |
| cap | 10 | 150,562/150,697 | 0,12% | 0,0118 | 0,0061 |
| larger | 10 | 205,041/204,769 | 0,15% | 0,0236 | 0,0056 |
| **profile** | 10 | 207,049/206,889 | 0,10% | 0,0315 | 0,0048 |
| percent | 10 | 147,924/147,907 | 0,04% | 0,0203 | 0,0035 |
| absolute | 10 | 147,924/147,907 | 0,04% | 0,0203 | 0,0035 |
| reject | 10 | 139,333/138,927 | 0,29% | 0,0254 | 0,0016 |
| octagon | 10 | 134,521/134,522 | 0,00% | 0,0004 | 0,0005 |
| shallow | 1 | 13,776/13,736 | 0,29% | 0,0250 | 0,0019 |
| blind | 6 | 86,766/86,767 | 0,02% | 0,0199 | 0,0029 |
| **first** | 10 | 145,446/145,431 | 0,07% | 0,0361 | 0,0046 |
| **expand** | 10 | 156,243/156,182 | 0,06% | 0,0368 | 0,0050 |
| shrink | 10 | 133,363/133,370 | 0,03% | 0,0258 | 0,0047 |
| nozzle | 10 | 210,685/210,701 | 0,01% | 0,0255 | 0,0028 |
| raft | 10 | 144,611/144,610 | 0,02% | 0,0199 | 0,0029 |
| five | 10 | 157,735/157,600 | 0,10% | 0,0232 | 0,0042 |
| four | 10 | 172,652/172,604 | 0,06% | 0,0269 | 0,0046 |
| **triangle** | 10 | 221,331/221,462 | 0,08% | 0,0313 | 0,0074 |

Le prove `profile` e `larger` usano il foro da 6 mm con limite di dieci lati nel primo caso. Sul foro ovale le tolleranze di 2% e 0,04 mm permettono la conversione. Con 0,01 mm il foro mantiene la forma ovale. Il foro cieco inizia sul quinto strato. La cavità `shallow` sull'ultimo strato resta circolare.

Su `long-tube.stl` alto 40 mm il percorso del foro misura 2.892,215 mm in Rust e 2.892,180 mm in OrcaSlicer su 200 strati. Lo scarto radiale massimo è 0,0201 mm. Il tempo mediano delle CLI su tre esecuzioni è 67,21/717,22 ms, con avvio, importazione ed esportazione. Il file Rust è identico nelle tre prove. Le due CLI eseguono operazioni diverse e il confronto non isola il tempo del motore.

In una misura separata sulla stessa geometria, con [polyholes.json](../examples/polyholes.json) e il comportamento predefinito per gli sbalzi, il riuso della geometria ogni cinque strati ha ridotto la mediana della CLI Rust da 227,59 a 94,51 ms su cinque esecuzioni. Il G-code ha lo stesso SHA-256 prima e dopo l'ottimizzazione.

## Regole di riempimento, chiusura e formato di esportazione

[Il confronto](../scripts/mode_benchmark.py) verifica 41 configurazioni Arachne, 39 da dieci strati e due da 400 strati. In ciascuno strato confronta il numero dei percorsi esterni separati, gli estremi XY di ogni percorso rispetto al centro del pezzo, la larghezza media ponderata, la lunghezza XY e il filamento E delle pareti esterne. Per Z considera i movimenti effettivi della parete, dato che il marcatore di strato di OrcaSlicer omette l’offset.

Le 24 prove geometriche usano tutte e tre le regole su gusci concentrici con orientamento uguale e alternato, un foro, due solidi sovrapposti e due isole distanti 0,08 mm. La tabella riporta una selezione di risultati. Le coppie di valori indicano Rust / OrcaSlicer.

| Prova | Modalità | Percorsi per strato | Filamento totale delle pareti esterne, mm |
|---|---|---:|---:|
| Gusci concordi | regular | 1 | 13,76489/13,76490 |
| Gusci concordi | even_odd | 2 | 21,26642/21,26640 |
| Isola dentro un foro | regular | 3 | 46,90782/46,90780 |
| Isola dentro un foro | close_holes | 1 | 23,26610/23,26606 |
| Sovrapposizione | regular | 1 | 12,53349/12,53280 |
| Sovrapposizione | even_odd | 2 | 17,98476/17,98480 |
| Fessura, raggio 0,020 mm | regular | 2 | 18,02856/18,02859 |
| Fessura, raggio 0,041 mm | regular | 1 | 13,81240/13,81240 |

Sul cilindro le sei prove richiedono anche lo stesso numero di segmenti per strato. I due motori generano 64 segmenti con risoluzione 0, 0,001 e 0,01 mm, 32 con 0,05 e 0,1 mm e 16 con 0,2 mm. Il confronto campiona il raggio ogni 2° dopo aver chiuso il piccolo spazio della giunzione. Il massimo scarto radiale sui sei casi è 0,00049 mm. A 0,2 mm i due profili inizialmente avevano gli stessi estremi ma erano ruotati fra loro. Usare come inizio della semplificazione il vertice successivo al punto più alto della curva in Y ha ridotto lo scarto radiale da 0,14720 a 0,00047 mm.

Altre nove prove coprono [slicing.json](../examples/slicing.json) e otto combinazioni di formato standard o ad alta precisione, E assoluto o relativo e offset Z di −0,02337 o +0,01237 mm. Per E relativo la CLI di riferimento richiede `G92 E0` nel codice di cambio strato. Il test usa un profilo temporaneo e confronta le estrusioni positive, senza retrazioni né spurgo.

Su `dense.stl` (153.856 triangoli, 400 strati) i due motori generano 64 segmenti di parete per strato a entrambe le risoluzioni. Prima della revisione della semplificazione Arachne il motore Rust ne generava 128 a 0,001 mm. Il benchmark ripete ciascuna configurazione tre volte con G-code ad alta precisione e verifica che le tre esportazioni Rust siano identiche.

| Risoluzione mm | Filamento delle pareti mm | Scarto radiale massimo mm | Scarto massimo di E per strato | Mediana CLI ms |
|---|---:|---:|---:|---:|
| 0,001 | 580,64028/580,62880 | 0,00022 | 0,002% | 211,44/1369,25 |
| 0,01 | 580,62680/580,62560 | 0,00009 | 0,000% | 215,47/1232,71 |

Ripetendo solo questo confronto, le mediane sono 290,39/982,63 ms a 0,001 mm e 198,47/989,88 ms a 0,01 mm. I risultati geometrici sono invariati. I tempi comprendono avvio, lettura e scrittura. La CLI di OrcaSlicer produce anche statistiche e comandi di macchina. I tempi delle due CLI non isolano la fase di slicing.

Tutte le prove superano le soglie di 0,00001 mm per Z, 0,001 mm per la larghezza, 0,005 mm per gli estremi XY, 0,025 mm per il raggio dei cilindri e 0,1% per lunghezza e filamento. Le prove del core verificano separatamente l'accumulo dell'errore su 10.000 incrementi di E, le quote delle giunzioni a sciarpa e il mantenimento dei fori in caso di semplificazione non valida.

## Retrazioni e movimenti in Z

[Il confronto](../scripts/travel_benchmark.py) usa [retraction.json](../examples/retraction.json) su modelli di dieci strati. Le prime 30 configurazioni verificano le coppie di retrazione e ripristino per strato, le velocità, le lunghezze e la retrazione finale. Il test legge i comandi G1 con E relativo o assoluto, gli azzeramenti e i comandi G10/G11. Per i sollevamenti verifica la quota massima e il ritorno alla quota di stampa entro 0,00051 mm. Sulle spirali confronta anche il numero di segmenti, la salita e la lunghezza delle corde. La distanza ritratta e quella ripristinata devono concordare entro 0,000021 mm. In tutte le 32 prove il consumo di filamento depositato sulle pareti esterne deve rimanere entro lo 0,5% del riferimento.

Risultati selezionati in ordine Rust / OrcaSlicer. Il conteggio riguarda i cicli completati ed esclude il ritiro finale. In modalità firmware i comandi omettono la distanza E.

| Caso | Cicli | Sollevamenti | Filamento ritratto mm |
|---|---:|---:|---:|
| profile | 20/20 | 20/20 | 16,0000/16,0000 |
| normal | 10/10 | 10/10 | 8,0000/8,0000 |
| no_force | 1/1 | 1/1 | 0,8000/0,8000 |
| disabled | 0/0 | 0/0 | 0,0000/0,0000 |
| never | 0/0 | 0/0 | 0,0000/0,0000 |
| no_hop | 20/20 | 0/0 | 16,0000/16,0000 |
| limits | 20/20 | 7/7 | 16,0000/16,0000 |
| limits_change | 10/10 | 3/3 | 8,0000/8,0000 |
| offset | 20/20 | 20/20 | 16,0000/16,0000 |
| bottom | 20/20 | 2/2 | 16,0000/16,0000 |
| top | 20/20 | 0/0 | 16,0000/16,0000 |
| firmware | 20/20 | 20/20 | 0,0000/0,0000 |
| reload | 20/20 | 20/20 | 24,0000/24,0000 |
| speed | 20/20 | 20/20 | 16,0000/16,0000 |
| spiral | 20/20 | 20/20 | 16,0000/16,0000 |
| spiral_coarse | 20/20 | 20/20 | 16,0000/16,0000 |
| override | 20/20 | 20/20 | 9,4000/9,4000 |
| auto_order | 20/20 | 20/20 | 16,0000/16,0000 |
| bore_order | 20/20 | 20/20 | 16,0000/16,0000 |
| infill | 20/20 | 20/20 | 16,0000/16,0000 |
| reduce | 20/20 | 20/20 | 16,0000/16,0000 |
| crossing (diagnostica) | 100/102 | 100/102 | 80,0000/81,6000 |
| concealed (diagnostica) | 60/62 | 60/62 | 48,0000/49,6000 |

Le 30 configurazioni superano i controlli. Nella prova `limits_change` gli spostamenti fra strati sul cubo restano sotto la soglia di 2 mm. La retrazione forzata solleva l’ugello tre volte fra i limiti inclusivi di 0,4 e 0,8 mm. Sul modello con due isole i due motori generano 78 segmenti per spirale con inclinazione 3° e risoluzione 0,001 mm. La sostituzione per filamento riduce la retrazione da 0,8 a 0,47 mm e il totale da 16 a 9,4 mm.

Anche senza retrazione forzata il conteggio coincide sul modello con due isole e su quello con un foro e una sola parete. Restano due casi diagnostici sul foro con riempimento al 15% e soglia di 0,1 mm. Entrambi i programmi eliminano 40 retrazioni interne quando la riduzione è attiva. In Rust restano due retrazioni in meno in entrambe le configurazioni. Un test separato verifica che le retrazioni sugli attraversamenti del foro rimangano attive.

## Ordine delle isole

[Il confronto dei percorsi](../scripts/order_benchmark.py) verifica quattro strategie su cinque combinazioni di geometria e densità. Per ciascuno dei dieci strati controlla la quota, l'appartenenza di ciascun segmento all'isola, una sola visita per isola e la successione di parete interna, parete esterna e riempimento quando previsto. Per i due tipi di parete confronta la larghezza media ponderata, la lunghezza e il filamento entro lo 0,5%. Per tutto il modello richiede lo stesso numero di retrazioni con ripristino e uno scarto massimo del 5% sulla lunghezza degli spostamenti, escludendo l'avvicinamento iniziale da origini differenti.

Tutte e 20 le prove superano le soglie, compreso il controllo obbligatorio della sequenza su ciascuno dei 200 strati. In modalità `as_obj_list` la coda dei collegamenti fra estremità sostituisce la ricerca ripetuta del vicino dalla sola ultima isola. La colonna «Strati» conta le sequenze identiche su dieci. I tre metodi `default`, `snake` e `best_of` hanno dato gli stessi risultati sui modelli di prova e sono riuniti sotto «Ciclo».

| Modello | Metodo | Densità | Strati | Spostamenti XY mm Rust / Orca | Retrazioni Rust / Orca |
|---|---|---:|---:|---:|---:|
| islands | Ciclo | 0% | 10 | 86,49/86,51 | 20/20 |
| islands | Ciclo | 15% | 10 | 286,66/290,73 | 20/20 |
| islands | `as_obj_list` | 0% | 10 | 55,44/55,46 | 11/11 |
| islands | `as_obj_list` | 15% | 10 | 246,59/250,64 | 20/20 |
| order-grid | Ciclo | 0% | 10 | 538,74/538,80 | 60/60 |
| order-grid | `as_obj_list` | 0% | 10 | 462,84/462,90 | 51/51 |
| order-scatter | Ciclo | 0% | 10 | 1079,33/1072,19 | 70/70 |
| order-scatter | `as_obj_list` | 0% | 10 | 943,71/980,70 | 61/61 |
| order-large | Ciclo | 0% | 10 | 1457,92/1471,18 | 120/120 |
| order-large | `as_obj_list` | 0% | 10 | 1203,57/1185,18 | 111/111 |

Sul gruppo da dodici isole con `as_obj_list` il percorso prima della nuova concatenazione misurava 1.347,52 mm. Ora misura 1.203,57 mm, con 111 retrazioni in entrambe le versioni. Anche quando l'ordine coincide, le posizioni delle giunzioni possono variare. In modalità predefinita la mediana CLI di tre esecuzioni sullo stesso modello è 19,33/553,51 ms. I tempi includono avvio e I/O e risentono del carico della macchina.

## Deviazioni attorno alle pareti

[Il confronto delle deviazioni](../scripts/detour_benchmark.py) usa Arachne e dieci strati. In ciascuna delle 29 prove si confronta anche la stessa configurazione Rust senza deviazioni. Le coordinate dei segmenti estrusi, i ruoli e le larghezze devono restare identici. La variazione di E ammessa per segmento è 0,000000101 mm per gli arrotondamenti dopo l'azzeramento di E assoluto. Le pareti esterne devono usare la stessa quantità di filamento del riferimento entro lo 0,5%.

Per le prime 18 prove il test richiede che gli spostamenti XY totali concordino entro il maggiore fra 0,01 mm e il 2%. Confronta anche retrazioni, ripristini, sollevamenti e numero di spostamenti con retrazione composti da più tratti. Su 15 di queste configurazioni si confrontano anche tutti i punti dei tragitti XY, registrati rispetto al centro delle pareti esterne, entro 0,002 mm. Sono esclusi da quest'ultima verifica `solid`, `nested` e `slope`. Tutti i controlli superano le soglie.

Le colonne riportano Rust / OrcaSlicer. «Vuoto» conta i segmenti di viaggio che entrano nel foro quadrato, nella rientranza della staffa o nel cerchio inscritto nel foro del manicotto. Il trattino indica i modelli senza questa verifica. Si esclude il posizionamento iniziale dalla misura XY. Le colonne «Cicli» e «Più tratti» contano le retrazioni con ripristino e quante di queste includono almeno due segmenti XY. Uno spostamento senza retrazione può comunque deviare, come mostra `no_pull`.

| Prova | XY mm | Vuoto | Cicli | Più tratti | Sollevamenti |
|---|---:|---:|---:|---:|---:|
| direct | 0,360/0,360 | — | 1/1 | 0/0 | 0/0 |
| unlimited | 8,297/8,307 | — | 10/10 | 9/9 | 0/0 |
| threshold | 8,297/8,307 | — | 10/10 | 9/9 | 0/0 |
| short_cap | 0,360/0,360 | — | 1/1 | 0/0 | 0/0 |
| long_cap | 8,297/8,307 | — | 10/10 | 9/9 | 0/0 |
| solid | 74,801/74,935 | — | 20/20 | 19/19 | 0/0 |
| corner | 7,064/7,074 | 0/0 | 10/10 | 9/9 | 0/0 |
| corner_limit | 0,360/0,359 | 0/0 | 1/1 | 0/0 | 0/0 |
| across | 100,040/100,081 | — | 20/20 | 19/19 | 0/0 |
| direct_across | 65,028/65,028 | — | 20/20 | 0/0 | 0/0 |
| percent_10 | 65,028/65,028 | — | 20/20 | 0/0 | 0/0 |
| percent_80 | 100,040/100,081 | — | 20/20 | 19/19 | 0/0 |
| zero_percent | 100,040/100,081 | — | 20/20 | 19/19 | 0/0 |
| no_pull | 100,040/100,081 | — | 0/0 | 0/0 | 0/0 |
| normal | 100,040/100,081 | — | 20/20 | 19/19 | 20/20 |
| slope | 100,040/100,081 | — | 20/20 | 19/19 | 20/20 |
| firmware | 100,040/100,081 | — | 20/20 | 19/19 | 20/20 |
| nested | 392,495/398,916 | — | 30/30 | 29/29 | 0/0 |

Sul cubo vuoto la soglia di retrazione di 0,7 mm si confronta con tutto il tragitto. Nove cambi di strato superano la soglia solo con la deviazione. Il limite di 0,8 mm la esclude mentre quello di 1 mm la ammette. Tra due isole il limite del 10% conserva la linea retta, quello dell'80% e il valore zero consentono il tragitto con deviazione.

Le altre undici prove verificano la geometria depositata e l'assenza di attraversamenti dei vuoti con deviazioni illimitate nei modelli indicati. Le lunghezze e i conteggi sono diagnostici perché cambiano le giunzioni o gli estremi del riempimento. Le tre prove di controllo con foro quadrato e deviazioni disattivate devono avere almeno un attraversamento per motore.

| Prova | XY mm | Vuoto | Cicli | Più tratti | Sollevamenti |
|---|---:|---:|---:|---:|---:|
| profile | 289,975/296,229 | 0/0 | 100/100 | 55/50 | 100/100 |
| profile_direct | 261,860/261,017 | 15/2 | 100/100 | 0/0 | 100/100 |
| solid_bore | 255,321/450,220 | 0/0 | 50/90 | 29/29 | 0/0 |
| solid_direct | 217,317/331,752 | 10/19 | 50/90 | 0/0 | 0/0 |
| sparse_bore | 152,769/217,602 | 0/0 | 30/40 | 29/38 | 0/0 |
| sparse_direct | 134,984/180,381 | 5/11 | 30/40 | 0/0 | 0/0 |
| solid_corner | 260,150/180,918 | 0/0 | 80/68 | 19/23 | 0/0 |
| corner_direct | 254,254/167,109 | 0/4 | 80/68 | 0/0 | 0/0 |
| sparse_corner | 157,880/187,794 | 0/0 | 20/21 | 19/20 | 0/0 |
| round_bore | 236,147/208,385 | 0/0 | 20/20 | 19/19 | 0/0 |
| top | 81,894/81,254 | — | 39/39 | 19/17 | 0/0 |

Con [detour.json](../examples/detour.json) si usano due pareti e riempimento al 20%. Gli attraversamenti del foro passano da 15 a zero in Rust e da 2 a zero in OrcaSlicer. Gli spostamenti aumentano di 28,115 mm in Rust e di 35,212 mm nel riferimento. La mediana di tre esecuzioni CLI di questa prova è 33,80/215,16 ms, inclusi avvio e I/O. I tempi comprendono funzioni diverse nei due programmi e non isolano la pianificazione delle deviazioni.

Sul modello con isole annidate la selezione delle giunzioni tiene conto del verso della prima faccia incontrata dai raggi di visibilità. Entrambi i motori visitano prima la cornice e poi l’isola centrale. Le traiettorie restano diverse. Sul manicotto si verifica che il foro resti libero. La prova non garantisce che le due strategie producano la stessa finitura fisica.

## Prestazioni

Confronto con il commit `6368c3f`, compilando lo stesso `examples/bench.rs` anche nella copia del vecchio core. Per confrontare le due versioni passare i percorsi dei due binari a `python3 scripts/benchmark.py`. Mediana di cinque processi in modalità release. Il tempo esclude import e serializzazione. La memoria è il picco di RSS Linux (VmHWM) dell'intero processo, incluso l'import. Ogni risultato dipende dalla macchina e dal carico.

| Caso | Tempo iniziale → attuale | Picco KiB iniziale → attuale |
|---|---:|---:|
| Cubo, percorsi completi | 16,27 → 20,94 µs | 1192 → 3080 |
| Foro, percorsi completi | 32,19 → 36,48 µs | 1220 → 3272 |
| Prisma 120 × 120 × 240 mm, percorsi completi | 21,30 → 0,649 ms | 34408 → 3488 |
| 96.192 triangoli, 300 strati, soli contorni | 163,73 → 8,650 ms | 41064 → 41608 |

Il benchmark del core usa `Job::prepare` con i valori predefiniti di ogni versione. L'indice per quota riduce le intersezioni ai triangoli attivi. L'ordine di emissione resta quello degli strati. La memoria cala del 90% sul prisma grazie alla condivisione di percorsi ripetuti. Il picco cresce sui piccoli modelli e resta pressoché invariato sul modello dettagliato. Rimangono i limiti di 30 milioni di intersezioni candidate, 5.000 strati e un milione di movimenti logici.


## Pulizia durante la retrazione

[Il confronto](../scripts/wipe_benchmark.py) parte da [wipe.json](../examples/wipe.json) e legge le coordinate, il movimento del filamento e la velocità nel G-code dei due motori. I 27 casi verificati superano i controlli. La tolleranza è 0,002 mm sui segmenti XY, 0,000021 mm di filamento per fase o segmento e 0,01 mm/min sulla velocità. Sul cubo si confrontano anche le direzioni. Sulle nervature aperte, uniformi e rastremate, si verifica che ciascuna pulizia ripercorra a ritroso il segmento appena depositato. Il lato di partenza della nervatura può cambiare fra i due motori. Sul modello forato si confrontano velocità e totali di ciascuna pulizia perché i due motori suddividono le curve in modo diverso. Il consumo di filamento depositato sulle pareti esterne deve coincidere entro lo 0,5%.

Risultati Rust / OrcaSlicer su dieci strati. L'ultima colonna comprende solo il filamento ritratto mentre l'ugello si muove in XY, compresa la pulizia finale.

| Caso | Pulizie | Segmenti | Distanza XY mm | Filamento mm |
|---|---:|---:|---:|---:|
| cube_profile | 10/10 | 10/10 | 20,00000/20,00030 | 5,60000/5,60000 |
| islands | 20/20 | 20/20 | 39,99999/40,00060 | 11,20000/11,20000 |
| hole | 20/20 | 40/40 | 40,00000/40,00036 | 11,20000/11,20000 |
| order_large | 120/120 | 120/120 | 239,99996/240,00363 | 67,20000/67,20000 |
| rib | 10/10 | 10/10 | 20,00000/20,00000 | 5,60000/5,60000 |
| taper | 10/10 | 10/10 | 20,00000/20,00000 | 5,60000/5,60000 |
| short_rib | 10/10 | 10/10 | 147,00000/147,00000 | 5,60000/5,60000 |
| cube_only | 10/10 | 10/10 | 20,00000/20,00030 | 0,00000/0,00000 |
| cube_corner | 10/10 | 20/20 | 90,00000/90,00105 | 5,60000/5,60000 |
| cube_clipped | 10/10 | 40/40 | 303,60105/303,60105 | 5,60000/5,60000 |
| cube_terminal | 1/1 | 1/1 | 2,00000/2,00003 | 0,56000/0,56000 |
| cube_capped | 10/10 | 10/10 | 2,50000/2,50002 | 0,62500/0,62500 |
| cube_during | 10/10 | 10/10 | 20,00000/20,00030 | 8,00000/8,00000 |
| cube_override | 10/10 | 10/10 | 12,50000/12,50020 | 1,20000/1,20000 |
| thin | 10/10 | 10/10 | 20,00000/20,00001 | 5,60000/5,60000 |
| bracket | 10/10 | 20/20 | 20,00000/19,99881 | 5,60000/5,60000 |
| linked | 30/34 | 60/103 | 59,99999/67,99913 | 16,80000/19,04000 |

Sul modello `order-large` entrambi i programmi generano 120 pulizie in ciascuna delle tre esecuzioni. Il tempo mediano delle CLI è 8,30/232,10 ms, inclusi avvio e I/O. OrcaSlicer svolge anche elaborazioni assenti dal simulatore. Questi tempi non misurano il costo della sola pulizia.

Il caso `cube_flow` imposta 2 mm³/s di portata massima su entrambi i motori. Dal secondo strato la velocità di pulizia segue la velocità effettiva della parete, circa 28 mm/s sui 35 richiesti. Le altre prove usano un limite di 12 mm³/s. Con `cube_capped` restano solo 0,25 mm a 80 mm/s. La retrazione durante quel tratto scende a 0,0625 mm e la quota prima della pulizia sale a 0,6575 mm. Il totale per evento resta di 0,8 mm.

Le ultime tre righe sono diagnostiche. `linked` non specifica il motivo del riempimento. Rust usa il rettilineo e OrcaSlicer 2.5.4 usa Cross Hatch. Si conserva la prova dei valori predefiniti e si confrontano separatamente i profili con lo stesso motivo.

### Pulizia e deviazioni su una cornice

[Il confronto dedicato](../scripts/frame_wipe_benchmark.py) usa `hole.stl`, dieci strati da 0,2 mm, una parete Arachne e riempimento al 20% senza strati pieni. Varia quattro motivi, due versi delle pareti e tre lunghezze di pulizia (0,5, 1 e 2 mm). Per ripetere il confronto con una versione precedente si può aggiungere `--baseline /percorso/inspect`. La base storica per la tabella seguente è la versione dopo il riordino dei percorsi sparsi e prima della ricostruzione del contorno interno Arachne.

Passano **24 casi su 24**, per 744 pulizie. Si confrontano il numero di pulizie a ogni quota, il vettore iniziale della parete del foro entro 0,002 mm, la distanza di ogni pulizia entro 0,003 mm, il filamento per fase entro 0,00003 mm e la velocità entro 0,01 mm/min. Il consumo sulle pareti esterne deve coincidere entro lo 0,5%. Nessun movimento a vuoto o di pulizia attraversa il foro. La misura esclude il posizionamento iniziale. Il conteggio dei segmenti e la lunghezza di viaggio sono diagnostici.

| Motivo al 20%, antiorario, 2 mm | Pulizie Rust / Orca | Segmenti Rust / Orca | Viaggio Rust precedente (mm) | Viaggio Rust / Orca (mm) |
|---|---:|---:|---:|---:|
| Rettilineo | 30/30 | 60/60 | 118,801 | 118,801/125,385 |
| Rettilineo allineato | 30/30 | 60/60 | 167,035 | 167,035/180,163 |
| Griglia | 30/30 | 60/60 | 150,138 | 84,799/139,312 |
| Cross Hatch | 34/34 | 103/103 | 194,493 | 194,401/205,482 |

Su [Cross Hatch](../examples/frame_wipe.json) la pulizia misura 68,0000/67,9991 mm, con 19,04000/19,04000 mm di filamento ritratto durante il movimento. L'ordine e la suddivisione dei raccordi possono cambiare. Sulle 24 configurazioni il viaggio senza pulizia passa da 4.347,828 mm nella base storica a 3.909,244 mm dopo la ricostruzione del contorno e a 3.936,268 mm dopo la modifica Cross Hatch (+0,69% rispetto alla versione precedente). OrcaSlicer percorre 4.270,193 mm.

La prova esplorativa `--sweep` include anche giroide, nido d’ape, cubico e triangoli. Usa il verso antiorario e 2 mm di pulizia a cinque densità dal 10 al 30%. Quattro profili si sovrappongono alla serie precedente. I conteggi coincidono a ogni quota e le fasi rispettano le tolleranze in **36 casi su 40**. Nessun movimento a vuoto o di pulizia attraversa il foro. Nei 40 lavori il viaggio senza pulizia passa da 6.072,503 a 5.735,800 mm (−5,54%). In OrcaSlicer misura 6.233,522 mm.

| Motivo | Iniziale | Dopo i ritorni | Dopo il riordino | Con il contorno e gli ancoraggi aggiornati | Densità con conteggi diversi |
|---|---:|---:|---:|---:|---|
| Rettilineo | 2/5 | 5/5 | 5/5 | 5/5 | — |
| Rettilineo allineato | 2/5 | 5/5 | 5/5 | 5/5 | — |
| Griglia | 4/5 | 4/5 | 4/5 | 4/5 | 30% |
| Cross Hatch | 3/5 | 3/5 | 3/5 | 5/5 | — |
| Giroide | 3/5 | 3/5 | 5/5 | 5/5 | — |
| Nido d’ape | 2/5 | 2/5 | 3/5 | 3/5 | 25%, 30% |
| Cubico | 0/5 | 3/5 | 3/5 | 5/5 | — |
| Triangoli | 1/5 | 4/5 | 4/5 | 4/5 | 25% |

Con `--dense` si provano gli stessi otto motivi a ogni densità intera dal 10% al 30%, compresi i 40 casi di `--sweep`. Passano **153 profili su 168**. Erano 133 nella base storica e 143 dopo la ricostruzione del contorno Arachne. Tutti i dieci nuovi casi concordi usano Cross Hatch. Nessun caso già superato in questa serie esce dalle tolleranze. Le 15 differenze si distribuiscono tra nido d'ape (6), triangoli (4), griglia (3) e giroide (2).

Nelle 5.359 pulizie Rust e nei viaggi non si osservano attraversamenti del foro. Il viaggio senza pulizia passa da 24.224,898 a 24.224,048 mm, contro 26.297,767 mm in OrcaSlicer. Il G-code Rust coincide byte per byte con uno e quattro thread in tutti i 168 casi.

### Ordine e verso dei percorsi sparsi

[Il confronto](../scripts/sparse_route_benchmark.py) legge il G-code di Rust e OrcaSlicer 2.5.4. Un percorso è una sequenza continua di estrusioni sparse. Per ogni strato verifica che il numero di percorsi coincida e che i due estremi di ciascuno, nello stesso ordine e verso, distino al massimo 0,025 mm dai corrispondenti nel riferimento. Allinea i centri dei modelli una sola volta. Per superare la prova un profilo deve rispettare il criterio a ogni quota e, sulla cornice, anche i controlli sulla pulizia. Le tre serie sono esplorative. Con `--strict` le differenze producono un codice di uscita diverso da zero.

La tabella isola la modifica all'ordine di visita, prima della ricostruzione del contorno. La base, specificata con `--baseline /percorso/inspect`, è la versione Rust con i ritorni attorno ai fori già corretti. Questo confronto richiede gli stessi tratti depositati a meno degli arrotondamenti di esportazione. La distanza diretta somma i salti dall'ultima estrusione della parete all'inizio del riempimento e fra i percorsi sparsi. Il viaggio XY comprende tutti i movimenti senza deposito, incluse pulizie, deviazioni e cambi di strato, escluso il posizionamento iniziale. L'ultimo estremo può cambiare il costo del passaggio allo strato successivo.

| Serie | Strati concordi prima | Strati concordi ora | Profili concordi ora | Distanza diretta in mm, prima / ora / Orca | Viaggio XY in mm, prima / ora / Orca |
|---|---:|---:|---:|---:|---:|
| `--models`, prisma | 64/480 | 187/480 | 1/24 | 37.833,824 / 30.135,342 / 31.778,397 | 51.456,512 / 43.822,538 / 44.314,365 |
| `--sweep`, cornice | 251/400 | 265/400 | 19/40 | 2.184,089 / 2.146,321 / 2.237,127 | 8.631,114 / 8.540,220 / 8.714,906 |
| Giroide sulla cornice | 160/210 | 191/210 | 13/21 | 1.331,929 / 1.285,350 / 1.268,723 | 4.825,974 / 4.654,260 / 4.915,696 |

Il prisma `process.stl` misura 30 × 30 × 4 mm. Usa una parete, venti strati senza facce piene, direzione 17°, densità 15%, 30% e 45%. Gli otto motivi sono rettilineo, griglia, triangoli, cubico, giroide, nido d’ape, nido d’ape 3D e Cross Hatch. Si disattivano ancoraggi, deviazioni, pulizia e retrazione. In tutti i 24 profili il viaggio diminuisce. Nel totale la distanza diretta diminuisce del 20,35% e il viaggio del 14,84% rispetto alla base. Al quinto strato con triangoli al 30%, i 25 percorsi richiedono 114,8 mm di collegamenti diretti nella base, 62,3 mm ora e 62,1 mm nel riferimento. Una distanza simile può corrispondere a ordini diversi. Per la griglia al 30% e al 45% cambia anche il numero di percorsi rispetto a OrcaSlicer.

La cornice usa [il profilo con pulizia](../examples/frame_wipe.json). Le due serie condividono cinque profili. Sul giroide dal 10% al 30% a incrementi di un punto, 19 profili su 21 superano i controlli sulla pulizia. Restano diversi il 16% e il 29%. Nella serie con otto motivi i segmenti depositati da Rust sono identici alla base su tutti i 400 strati, confrontando gli estremi senza tener conto del verso e mantenendo le molteplicità. Sul prisma sono identici in 476 strati su 480 e sul giroide in 208 su 210. Invertendo un tratto entro la soglia di esportazione di 0,001 mm per asse si può conservare l'altro estremo. Sui segmenti residui il massimo scarto campionato in entrambi i versi agli estremi e a metà è rispettivamente 0,000845 e 0,000902 mm.

Sulle tre serie il G-code Rust coincide byte per byte con e senza la cache degli ordini e con uno o quattro thread. Sul prisma la mediana dei tempi CLI, tre esecuzioni per profilo, è 7,70 ms per la base, 7,82 ms per Rust aggiornato e 229,76 ms per OrcaSlicer. I tempi comprendono avvio e I/O e risentono del carico della macchina. Le applicazioni svolgono operazioni diverse.

Per isolare il costo della ricerca si è ripetuta la prova sul prisma con `RAYON_NUM_THREADS=1`, un avvio preliminare e nove esecuzioni per profilo alternando le tre versioni. La mediana dei 24 tempi mediani è 5,630 ms nella base, 8,508 ms con ricerca senza cache e 6,711 ms con cache. La cache riduce il costo per gli strati ripetitivi. La pianificazione richiede comunque più tempo della versione iniziale, soprattutto quando cambiano gli estremi fra strati. I risultati riguardano il G-code simulato. Il tempo di stampa e la qualità fisica non sono stati misurati.

Ripetendo `--sweep` dopo la ricostruzione del contorno e la modifica degli ancoraggi, concordano **329 strati su 400 e 26 profili su 40**. La distanza diretta è di 2.107,661 mm e il viaggio XY di 8.204,103 mm. Questa prova comprende anche variazioni della geometria depositata. Il confronto con la base del solo riordino non è applicabile.

Con gli ancoraggi Cross Hatch aggiornati, nella stessa serie concordano **335 strati su 400 e 29 profili su 40**. La distanza diretta misura 2.106,517 mm e il viaggio XY 8.205,517 mm.

### Righe rettilinee attorno al foro

[La verifica geometrica](../scripts/frame_infill_benchmark.py) usa [la stessa cornice](../examples/frame_wipe.json) con pulizia da 2 mm. Imposta il rettilineo alternato o allineato in entrambi i versi delle pareti. Con `--sweep` prova ogni densità intera dal 10% al 30%. L'opzione `--baseline` accetta il percorso di un eseguibile `inspect` precedente. La base è la stessa della prova di pulizia sulla cornice.

Con il limite ridotto da 0,02 mm a **0,001 mm** passano **84 profili su 84**, contro 32 su 84 nella base. Il confronto include tutti i controlli sulla pulizia. In entrambe le versioni il numero di percorsi sparsi continui coincide su 840 strati su 840. Per le righe e i raccordi si misura in entrambi i sensi la distanza da ogni estremo e punto medio al segmento più vicino, a parità di quota. La verifica del foro considera ogni segmento per intero.

| Metrica sugli 840 strati | Massimo precedente | Massimo attuale | Limite |
|---|---:|---:|---:|
| Scarto campionato delle linee centrali | 0,019544 mm | 0,000682 mm | 0,001 mm |
| Scarto di larghezza media ponderata | 0,000000 mm | 0,000000 mm | 0,001 mm |
| Errore relativo sulla lunghezza sparsa | 0,0996% | 0,0290% | 0,5% |
| Errore relativo sul filamento sparso | 0,0926% | 0,0117% | 0,5% |

Al quinto strato con densità 10%, prima della correzione dei ritorni, il percorso di 12,17 mm girava attorno al foro. Ora i due tratti indipendenti misurano in totale 2,63 mm, come in OrcaSlicer. Al 15% due righe rimangono intere accanto al foro. Al 25% i raccordi seguono gli angoli smussati della parete interna.

### Taglio del riempimento sui raccordi Arachne

[La prova](../scripts/bore_benchmark.py) mantiene un foro quadrato da 4 mm al centro di una cornice a una parete, alta 2 mm. Varia lo spessore di materiale fra foro ed esterno da 1,7 a 4 mm in 14 misure e la direzione del riempimento fra 0°, 17° e 45°. Il cubico al 28% sposta le righe a ogni quota. Sono disattivati gli ancoraggi, le retrazioni, la pulizia e le deviazioni. Restano le brevi cuciture fra estremi vicini.

Con la stessa metrica del rettilineo, lo scarto campionato rispetta il limite di 0,001 mm in **420 strati su 420** rispetto a 256 prima della modifica. Passano tutte le 42 configurazioni, contro zero nella base. Si richiedono anche lo stesso numero di percorsi a ogni quota, larghezza entro 0,001 mm, lunghezza e consumo entro lo 0,5% e nessun tratto attraverso il foro.

| Massimo sui 420 strati | Prima | Dopo |
|---|---:|---:|
| Distanza campionata | 0,147547 mm | 0,000991 mm |
| Errore sulla lunghezza sparsa | 0,26189% | 0,08854% |
| Errore sul filamento sparso | 0,25115% | 0,00444% |

La variante `--transitions` fissa la direzione del riempimento a 0° e varia `wall_transition_angle` da 1° a 59° a passi di un grado, con spessori di 2 e 3,5 mm. Rispetta gli stessi limiti in **118 profili su 118**, contro 9 nella base. Per la sola distanza campionata passano 1180 strati su 1180 contro 650, con un massimo attuale di 0,000855 mm. I due profili a 10° sono presenti anche nella serie principale. La prova copre il caso in cui il punto di transizione cade vicino a un campione intermedio o alla bisettrice del raccordo.

Nella serie principale di 42 profili la mediana dei tempi CLI su tre esecuzioni per profilo è di 11,10 ms per Rust e 213,98 ms per OrcaSlicer 2.5.4. La misura include l'avvio e i file, con altre verifiche in esecuzione. Le funzionalità delle due applicazioni sono diverse. Si misurano i percorsi simulati, senza prove di stampa fisica. Il campionamento non garantisce uno scarto massimo fra i punti esaminati.

## Ingresso, uscita e pulizia sulla giunzione

[Il confronto](../scripts/loop_wipe_benchmark.py) usa [loop_wipe.json](../examples/loop_wipe.json), dieci strati e la riduzione di velocità per raffreddamento disattivata in OrcaSlicer. Tutti i 45 casi superano i controlli. Per 40 casi il confronto riguarda i singoli segmenti. Si confrontano i vettori XY di ogni movimento di ingresso, uscita e pulizia entro 0,002 mm e le velocità entro 0,1 mm/min. Per le dodici isole quadrate si ammettono rotazioni di 90° perché può cambiare l'angolo di partenza. Tutti i tratti di una pulizia devono concordare con la stessa rotazione. La tolleranza è di 0,000021 mm di filamento per segmento di pulizia e per fase di retrazione o ripristino. Si verifica anche il consumo per ruolo delle pareti entro lo 0,5% o 0,0001 mm per i valori prossimi a zero.

Risultati Rust / OrcaSlicer. Le ultime due colonne includono solo i segmenti eseguiti durante la pulizia per retrazione.

| Caso | Ingressi | Uscite | Pulizie | Segmenti | Distanza XY mm |
|---|---:|---:|---:|---:|---:|
| profile | 10/10 | 10/10 | 20/20 | 30/30 | 40,0000/39,9982 |
| order-large | 120/120 | 120/120 | 240/240 | 360/360 | 480,0000/479,9788 |
| islands | 20/20 | 20/20 | 40/40 | 60/60 | 80,0000/79,9965 |
| no_pull | 10/10 | 10/10 | 0/0 | 0/0 | 0,0000/0,0000 |
| terminal | 10/10 | 10/10 | 1/1 | 2/2 | 2,0000/1,9998 |
| outer_first | 0/0 | 0/0 | 20/20 | 30/30 | 40,0000/40,0016 |
| sandwich | 0/0 | 0/0 | 30/30 | 40/40 | 60,0000/60,0020 |
| one_wall | 0/0 | 0/0 | 10/10 | 10/10 | 20,0000/20,0003 |
| zero_gap | 10/10 | 10/10 | 20/20 | 30/30 | 40,0000/39,9979 |
| clockwise | 10/10 | 10/10 | 20/20 | 30/30 | 40,0000/39,9982 |
| corner | 0/0 | 0/0 | 20/20 | 50/50 | 180,0000/179,9924 |
| short | 0/0 | 0/0 | 20/20 | 20/20 | 3,0000/3,0010 |
| four | 10/10 | 10/10 | 40/40 | 50/50 | 80,0000/79,9991 |
| wide | 10/10 | 10/10 | 20/20 | 30/30 | 40,0000/40,0018 |
| coarse | 10/10 | 10/10 | 20/20 | 30/30 | 40,0000/39,9896 |
| bracket | 10/10 | 10/10 | 20/20 | 60/60 | 40,0000/39,9918 |
| fin | 10/10 | 10/10 | 30/30 | 40/40 | 60,0000/59,9982 |
| hole | 20/20 | 20/20 | 40/40 | 60/60 | 61,5378/61,5320 |
| thin-wall | 0/0 | 10/10 | 10/10 | 10/10 | 20,0000/20,0004 |
| tube | 20/20 | 20/20 | 40/40 | 200/150 | 80,0000/79,9980 |

Su `order-large` il G-code Rust è identico su tre esecuzioni. Il tempo mediano delle CLI è 14,60/195,30 ms, compresi avvio, importazione ed esportazione. OrcaSlicer produce anche statistiche e comandi per la macchina. I tempi non isolano l'algoritmo delle giunzioni.

Per le ultime cinque righe si verificano separatamente i conteggi di ingresso, uscita e pulizia. Su ciascuna pulizia si controllano la lunghezza totale entro 0,003 mm, la velocità entro 0,1 mm/min e il filamento per fase entro 0,0003 mm. La suddivisione in segmenti e i singoli vettori XY possono differire.

Sulla staffa concava il percorso traslato porta la pulizia da 21,7880 a 40,0000 mm. Sul foro quadrato lo scarto cumulativo cala da 0,2560 a 0,0058 mm su 40 pulizie. Sul manicotto l'eliminazione dei falsi interstizi riduce le pulizie da 50 a 40. Il test Rust verifica anche un manicotto con coordinate iniziali diverse e controlla che non venga generato alcun interstizio. Sul foro quadrato verifica il contenimento dei tratti nei due sensi di percorrenza con deviazioni e sollevamento a spirale.

### Costo della pulizia interna in Rust

Confronto separato fra due compilazioni release di `inspect`, prima e dopo le modifiche a nervature, fori e pulizia. Entrambe usano il profilo base di `loop_wipe_benchmark.py` con due pareti e senza superfici solide o riempimento. Si alterna l'ordine dei due eseguibili, si scartano due avvii per ciascuno e si misura la mediana dei successivi 20 avvii (8 per il manicotto lungo). I tempi includono lettura STL e generazione del G-code con uscita su `/dev/null`. Due serie indipendenti danno i risultati seguenti.

| Modello | Prima → dopo, serie 1 (ms) | Prima → dopo, serie 2 (ms) |
|---|---:|---:|
| cube | 1,77 → 2,01 | 1,38 → 1,49 |
| bracket | 10/10 | 10/10 | 20/20 | 60/60 | 40,0000/39,9918 |
| hole | 20/20 | 20/20 | 40/40 | 60/60 | 61,5378/61,5320 |
| tube | 20/20 | 20/20 | 40/40 | 200/150 | 80,0000/79,9980 |
| order-large | 120/120 | 120/120 | 240/240 | 360/360 | 480,0000/479,9788 |
| long-tube | 389,52 → 87,40 | 381,88 → 91,30 |

Sui due manicotti la pulizia dei contorni evita di calcolare assi mediani per interstizi numerici. Negli altri quattro casi i tempi aumentano di 0,11–0,46 ms. La misura riguarda l'intero processo e non separa il costo dei singoli controlli geometrici.

## Raccordi e larghezza variabile nelle cornici

[La prova](../scripts/frame_benchmark.py) confronta sedici configurazioni Arachne con OrcaSlicer v2.5.4. Usa `hole.stl` con due pareti e `nested.stl` con tre pareti e un'isola nel foro. Tutti i dieci strati di ciascun caso superano i controlli su Z entro 0,00001 mm, sulla lunghezza di ogni giro orario entro l'1% e sulle grandezze aggregate delle pareti interne entro l'1%. La prova distingue i giri dalla loro lunghezza e dal verso per rendere il confronto indipendente dall'ordine di stampa.

Su `hole.stl` il secondo giro attorno al foro misura 19,6304 mm contro 19,6099 mm. Prima del raccordo misurava 20,5880 mm. Con larghezza interna richiesta di 0,46 mm il passaggio da larghezza costante a raccordo variabile riduce lo scarto di quel giro dal 7,22% allo 0,40%. Con larghezza esterna di 0,48 mm lo scarto scende dal 7,44% allo 0,38%.

La tabella riporta in mm il giro orario più lungo e le misure di tutte le pareti interne sull'ultimo strato, Rust / OrcaSlicer. Le due colonne finali riportano gli scarti relativi massimi su tutti gli strati. Nei nomi con due larghezze la prima è quella interna.

| Caso | Giro foro | Larghezza media | Percorso interno | Filamento interno | Scarto giri foro | Scarto pareti interne |
|---|---:|---:|---:|---:|---:|---:|
| `hole_default` | 19,6304/19,6099 | 0,4000/0,4000 | 46,9624/46,9419 | 1,3944/1,3938 | 0,10% | 0,04% |
| `hole_inner` | 20,1072/20,1888 | 0,6111/0,6132 | 47,2413/47,3246 | 2,2317/2,2441 | 0,40% | 0,55% |
| `hole_outer` | 20,3669/20,4454 | 0,5355/0,5364 | 47,0923/47,1722 | 1,9289/1,9356 | 0,38% | 0,35% |
| `hole_narrow` | 19,1643/19,1235 | 0,3500/0,3500 | 47,0963/47,0555 | 1,2025/1,2015 | 0,21% | 0,09% |
| `hole_regular` | 19,4972/19,4383 | 0,4000/0,4000 | 47,0004/46,9415 | 1,3955/1,3938 | 0,30% | 0,13% |
| `hole_fine` | 19,6591/19,6051 | 0,4000/0,4000 | 46,9911/46,9371 | 1,3952/1,3936 | 0,28% | 0,12% |
| `nested_default` | 61,8764/61,8763 | 0,4000/0,4000 | 305,1212/305,1353 | 9,0594/9,0598 | 0,02% | 0,00% |
| `nested_inner` | 62,4382/62,4380 | 0,4600/0,4600 | 303,9495/303,9640 | 10,5410/10,5415 | 0,02% | 0,00% |
| `nested_outer` | 62,3758/62,3756 | 0,4000/0,4000 | 303,5575/303,5763 | 9,0130/9,0135 | 0,03% | 0,01% |
| `nested_narrow` | 61,0961/61,0959 | 0,3500/0,3500 | 307,0749/307,0867 | 7,8408/7,8410 | 0,02% | 0,00% |
| `nested_regular` | 61,7424/61,7045 | 0,4000/0,4000 | 305,5388/305,4765 | 9,0719/9,0700 | 0,07% | 0,02% |
| `nested_fine` | 61,9035/61,8837 | 0,4000/0,4000 | 305,1771/305,1498 | 9,0611/9,0602 | 0,03% | 0,01% |
| `hole_0.45_0.48` | 20,4198/20,4845 | 0,5454/0,5482 | 46,9279/46,9911 | 1,9608/1,9742 | 0,32% | 0,68% |
| `hole_0.49_0.48` | 20,4685/20,5233 | 0,5532/0,5556 | 46,8072/46,8609 | 1,9859/1,9975 | 0,27% | 0,58% |
| `hole_0.5_0.5` | 20,9243/20,9244 | 0,5765/0,5750 | 46,2614/46,2587 | 2,0524/2,0467 | 0,10% | 0,28% |
| `hole_0.5_0.6` | 21,2278/21,2456 | 0,4758/0,4733 | 46,1599/46,1786 | 1,6614/1,6524 | 0,10% | 0,54% |

## Superficie ruvida

[La prova](../scripts/fuzzy_benchmark.py) confronta 50 configurazioni con OrcaSlicer v2.5.4 per Linux. Le quote Z devono concordare entro 0,00001 mm. Lo script misura lunghezza XY, filamento estruso e larghezza media ponderata per lunghezza sulle pareti esterne, incluse le porzioni a sbalzo. Esclude il primo strato quando la sua texture è disabilitata. Per il telaio forato e il prisma da 30 mm ripete il controllo sulle pareti interne. La tolleranza relativa è dell'1,5% per le onde e del 5% per i motivi a campionamento casuale. Il riferimento genera punti diversi a ogni esecuzione.

Sul cubo verifica anche il profilo sinusoidale sulla parte centrale del lato superiore in pianta. Controlla frequenza e fase a ogni strato con almeno 15 campioni e uno scarto mediano massimo di 0,001 mm per ciascun motore. Sul modello forato controlla quali pareti sono ruvide e il verso di ogni giro quando è attiva l'inversione degli sbalzi. Per i soli fori usa soglie del 10% e del 100% della larghezza, così la decisione è verificabile su entrambi i lati della soglia. Sul ponte da 12 mm richiede che entrambe le pareti sospese restino rettilinee per oltre 10 mm.

I valori sono Rust / OrcaSlicer in mm per le pareti esterne. L'ultima colonna comprende anche gli scarti sulle pareti interne quando misurati.

| Caso | Percorso | Filamento | Larghezza | Scarto massimo |
|---|---:|---:|---:|---:|
| `arachne_disabled_fuzzy` | 428,6262/428,6262 | 12,7265/12,7264 | 0,4000/0,4000 | 0,04% |
| `arachne_hole` | 447,7094/444,9284 | 13,2931/13,2105 | 0,4000/0,4000 | 0,63% |
| `arachne_allwalls` | 482,1488/479,5241 | 14,3156/14,2376 | 0,4000/0,4000 | 0,76% |
| `arachne_steep_bore` | 447,7092/446,0537 | 13,2931/13,2439 | 0,4000/0,4000 | 0,37% |
| `arachne_classic` | 307,6794/303,8546 | 9,1354/9,0218 | 0,4000/0,4000 | 1,26% |
| `arachne_perlin` | 281,3893/279,5846 | 8,3548/8,3012 | 0,4000/0,4000 | 0,65% |
| `arachne_billow` | 289,3741/288,2059 | 8,5919/8,5572 | 0,4000/0,4000 | 0,41% |
| `arachne_ridgedmulti` | 290,7070/289,2282 | 8,6315/8,5875 | 0,4000/0,4000 | 0,51% |
| `arachne_voronoi` | 319,4992/319,1080 | 9,4863/9,4747 | 0,4000/0,4000 | 0,12% |
| `arachne_ripple` | 295,5502/294,6165 | 8,7753/8,7475 | 0,4000/0,4000 | 0,32% |
| `arachne_extrusion` | 271,3879/270,2800 | 9,4771/9,3588 | 0,4629/0,4593 | 1,26% |
| `arachne_combined` | 282,4098/281,5956 | 9,8787/9,9155 | 0,4636/0,4664 | 0,60% |
| `arachne_span` | 1039,7719/1038,2418 | 30,8721/30,8266 | 0,4000/0,4000 | 0,15% |
| `classic_voronoi` | 313,4849/313,3560 | 9,3077/9,3039 | 0,4000/0,4000 | 0,04% |
| `classic_combined` | 307,1138/308,4882 | 9,1186/9,1594 | 0,4000/0,4000 | 0,45% |
| `classic_phase` | 282,5500/282,1362 | 8,3893/8,3770 | 0,4000/0,4000 | 0,15% |
| `arachne_dense` | 2268,0286/2267,3694 | 67,3407/67,3210 | 0,4000/0,4000 | 0,04% |
| `arachne_profile` | 281,9249/282,5224 | 8,3707/8,3885 | 0,4000/0,4000 | 0,21% |

Tutti i 50 casi superano i controlli. Lo scarto massimo della prova è 2,20% su `classic_allwalls`. Con texture disattivata lo scarto massimo sulle pareti interne del modello forato scende dal 2,08% allo 0,04% dopo la correzione dei raccordi. Il confronto delle somme non garantisce che i singoli punti coincidano.

Le mediane di tre avvii CLI sono 3,98/200,40 ms per il cubo con le onde di [fuzzy.json](../examples/fuzzy.json) e 73,57/274,06 ms per `process.stl` con due pareti Perlin, passo 0,1 mm e ampiezza 0,08 mm su 20 strati. In entrambi i casi lo script isola le pareti azzerando gusci e riempimento. Le tre esportazioni Rust coincidono byte per byte. I tempi comprendono avvio e I/O e i due programmi svolgono quantità di lavoro diverse.

## Piatto e zone escluse

Il riferimento è OrcaSlicer 2.5.4 per Linux x86_64. [Lo script](../scripts/bed_benchmark.py) scrive un solo 3MF per coppia, assegna la traslazione nella matrice dell’istanza e disattiva orientamento e disposizione nella CLI di riferimento. Se la disposizione è automatica il riferimento può spostare il pezzo lontano dall’ostacolo. Le verifiche usano coordinate assolute, senza ricentrare il G-code.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/bed_benchmark.py /percorso/OrcaSlicer --repeats 3 --strict --csv bed.csv
python3 -B scripts/bed_benchmark.py /percorso/OrcaSlicer --repeats 3 --foundations --strict --csv foundations.csv
python3 -B scripts/bed_benchmark.py /percorso/OrcaSlicer --repeats 3 --edges --csv edges.csv
```

Per ciascuna configurazione si provano Classic e Arachne. Si confrontano la decisione di affettare o rifiutare, il numero di strati e, per ogni strato, i quattro estremi XY delle pareti esterne e la quota Z con tolleranza 0,002 mm. Si verifica la presenza degli stessi ruoli fra parete esterna, brim, supporto e interfaccia. Per i brim è richiesta anche una lunghezza entro lo 0,5%. Per i casi con supporti o raft è obbligatoria la produzione di materiale di supporto in entrambi i programmi.

| Serie | Casi concordi | Entrambi generano G-code | Entrambi rifiutano |
|---|---:|---:|---:|
| Limiti XY e Z, origine negativa, disco, smusso, zona esclusa, foro e brim | 58/58 | 34 | 24 |
| Raft e quattro tipi di supporto, a (−22, −24) e (20, 20) mm | 20/20 | 20 | 0 |
| Intaglio e contatto al bordo della zona esclusa | 6/10 | 4 | 2 |

Per i 58 lavori accettati da entrambi, differenza massima misurata sugli estremi delle pareti e sulle quote di strato pari a 0,000000 mm dopo la formattazione del G-code. Sui due generatori la lunghezza del brim è identica per ciascuna posizione.

| Posizione del quadrato di lato 10 mm | Brim Rust (mm) | Brim OrcaSlicer (mm) | Scarto assoluto |
|---|---:|---:|---:|
| Libero | 518,086 | 517,705 | 0,074% |
| A 1 mm dal bordo | 399,274 | 397,784 | 0,375% |
| A 2 mm dalla zona esclusa | 436,118 | 436,537 | 0,096% |

I quattro risultati discordanti riguardano il piatto con intaglio fra X = 99 e 101 mm a partire da Y = 95 mm. Con il centro del pezzo in (100, 100) o (100, 93) gli spigoli del quadrato rientrano ma il pezzo attraversa l’intaglio. [BuildVolume.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/BuildVolume.cpp) può usare l’inviluppo convesso per le forme personalizzate. Rust verifica il contorno concavo e rifiuta entrambe le posizioni. Con il centro in (85, 100) entrambi accettano il pezzo. Entrambi respingono il contatto diretto con il lato di una zona esclusa e accettano una separazione di 0,01 mm.

[Il controllo geometrico](../src/bed.rs) avviene sulla mesh dopo l’applicazione della posa e del ritiro. Quando l’ingombro non basta a decidere, verifica le facce proiettate, comprese quelle che racchiudono l’intera esclusione. Una cornice con un foro passante può circondare l’area riservata. Per i piatti circolari discretizzati, il riconoscimento usa il centro del rettangolo d’ingombro, errore radiale fino a 0,005 mm e freccia delle corde fino a 3 mm. Il ritaglio di brim, supporti e raft segue i lati del poligono fornito.

Con un contorno o un’esclusione espliciti, il controllo finale esamina le linee centrali di estrusione rispetto al contorno e considera anche metà larghezza del cordone per la distanza dall’esclusione. Se un percorso generato come lo skirt esce dall’area valida, il lavoro viene rifiutato. Gli archi tornano a segmenti se il rettangolo del percorso ampliato della tolleranza potrebbe oltrepassare il bordo o invadere l’esclusione. L’analisi precede l’arrotondamento del G-code. Il limite di altezza riguarda il pezzo e gli strati, senza verifica meccanica dei sollevamenti e dell’offset Z della macchina.

Il consumo di supporti è una misura diagnostica. Sommando gli incrementi positivi di E per `Support` e `Support interface` sull’intera stampa, lo scarto assoluto resta sotto lo 0,29% per raft, snug e griglia. Per gli alberi organici Rust usa il 6,77% in meno e per gli alberi sottili l’11,06–11,08% in meno. La presenza dei ruoli coincide anche quando cambiano forma e quantità del materiale.

| Serie, soli lavori accettati da entrambi | Mediana CLI Rust (ms) | Mediana CLI OrcaSlicer (ms) |
|---|---:|---:|
| Piatto e brim | 3,638 | 220,853 |
| Supporti e raft | 5,577 | 215,145 |
| Casi limite | 2,911 | 175,921 |

Tempi di processo da avvio a uscita su piccoli modelli. Mediana di tre esecuzioni per caso e poi mediana fra i casi. Le misure comprendono caricamento e generazione del G-code. OrcaSlicer esporta anche statistiche e svolge operazioni aggiuntive. Questi tempi non isolano la velocità del motore di slicing.

## Volumi di collisione

[Il confronto](../scripts/collision_benchmark.py) usa OrcaSlicer 2.5.4 e la versione release di `inspect`. Genera per ogni prova lo stesso progetto 3MF con posizione fissa sul piatto, senza orientamento o disposizione automatici. Prova sia Classic sia Arachne con [una sola parete](../examples/seams.json), spostamenti a 60 mm/s in XY e 10 mm/s in Z, senza retrazione o sollevamento. I modelli comprendono due isole diagonali, una cornice e un arco.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/collision_benchmark.py /percorso/OrcaSlicer --repeats 3 --csv main.csv
python3 -B scripts/collision_benchmark.py /percorso/OrcaSlicer --repeats 3 --edges --csv edges.csv
```

| Serie | Esito concorde | G-code da entrambi | Strati con spostamenti XY coincidenti | Segmenti a contatto Rust / OrcaSlicer | Casi conformi a tutti i criteri |
|---|---:|---:|---:|---:|---:|
| Intervalli Z, sovrapposizioni, modalità e intersezioni del modello | 46/46 | 36 | 338/380 | 0 / 20 | 24/46 |
| Barriera, due ostacoli, passaggi ai bordi | 6/8 | 6 | 40/60 | 0 / 18 | 0/8 |

Un caso supera tutti i criteri se entrambi rifiutano il lavoro oppure entrambi esportano tutti gli strati con gli stessi spostamenti XY e nessun contatto. L’opzione `--strict` rende le differenze osservate errori di esecuzione. Il confronto XY richiede pari numero e ordine di segmenti senza estrusione e distanza fra i punti corrispondenti entro 0,002 mm. Esclude i tratti puramente verticali. Il controllo indipendente dei contatti interseca invece ogni segmento G0 o G1, dalla prima estrusione compresa, con gli intervalli chiusi X, Y e Z degli ostacoli. Conta una volta ogni segmento interessato, anche in caso di più ostacoli. Esclude l’avvio e l’avvicinamento alla prima parete. I 38 contatti nel G-code di riferimento sono osservazioni geometriche con questi profili. La prova non valuta gli avvisi della GUI o il comportamento della macchina.

- Nella serie principale gli spostamenti coincidono su 320/320 strati con due isole, 0/20 nella cornice e 18/40 sotto l’arco. Le posizioni delle giunzioni e l’ordine dei tratti incidono sulla misura.
- Nel caso `middle` l’ostacolo occupa X da 97 a 103 mm, Y da 90 a 110 mm e Z da 0,5 a 1,1 mm. All’inizio del sesto strato OrcaSlicer collega (94,8, 94,8, 1,0) a (105,2, 105,2, 1,2) mm con una diagonale che interseca l’ostacolo. Rust sale prima a 1,2 mm e poi si sposta in XY. La proiezione XY coincide.
- In `sealed` l’ostacolo unisce due lati opposti del piatto. Rust rifiuta il lavoro per entrambi i generatori. Il riferimento genera sette segmenti a contatto per ciascun lavoro. In `two` entrambi evitano i due ostacoli con percorsi diversi, per un totale XY di 385,85 mm in Rust e 440,53 mm in OrcaSlicer.

Sui lavori accettati da entrambi, le mediane dei tempi CLI sono 4,207 ms in Rust e 213,841 ms in OrcaSlicer per la serie principale, 3,837 e 201,651 ms per i casi limite. Si calcola la mediana delle tre esecuzioni per lavoro, poi la mediana fra lavori. Su questi modelli piccoli il tempo include avvio, caricamento ed esportazione, con attività diverse nei due programmi. Per misurare la sola velocità di slicing servono misure interne.

Il [controllo del volume](../src/bed/collision.rs) verifica la mesh alla quota effettiva, compreso il raft, e cerca anche ostacoli completamente racchiusi nel solido. La [ricerca del percorso](../src/travel/collision.rs) considera tutto l’intervallo Z di un sollevamento e può rifiutare un passaggio possibile con una manovra verticale diversa. Con i volumi attivi il simulatore controlla anche le coordinate arrotondate del G-code. Usa un solo ugello, senza ricostruire l’ingombro della testa, la posizione iniziale sconosciuta o eventuali macro della stampante. I test Rust separati coprono sollevamenti, pulizia, supporti e raft.

## Giunzioni attorno alle aperture

[Il confronto](../scripts/opening_seam_benchmark.py) con OrcaSlicer 2.5.4 passa a entrambi i programmi un unico 3MF con posizione e rotazione fisse. Usa [una parete](../examples/seams.json) da 0,4 mm, strati da 0,2 mm, giunzione allineata, nessuno spazio finale, senza riempimento, supporti, retrazione o sollevamento. Il rilevamento delle pareti a sbalzo è disattivato per misurare la scelta delle giunzioni indipendentemente dal cambio di ruolo.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/opening_seam_benchmark.py /percorso/OrcaSlicer --repeats 5 --strict --csv arch.csv
python3 -B scripts/opening_seam_benchmark.py /percorso/OrcaSlicer --repeats 5 --frames --csv frame.csv
python3 -B scripts/frame_seam_benchmark.py /percorso/OrcaSlicer --group sizes --csv sizes.csv
```

Per ripetere il confronto con la versione Rust precedente si aggiunge `--baseline /percorso/inspect_precedente`. Per ogni strato lo script associa gli anelli tramite gli estremi XY. Controlla la distanza delle partenze entro 0,002 mm e l’ordine dei due anelli. La lunghezza totale, la larghezza media pesata sulla lunghezza e il filamento delle pareti devono rientrare nello 0,5% per strato. Per superare la prova, tutte le misure e l’ordine devono coincidere in ogni strato. La colonna `ordered` conta gli strati con due partenze corrette nell’ordine corretto. La colonna `roof` conta le partenze del singolo anello sopra l’arco. Con `--strict` anche una sola configurazione fuori soglia fa fallire la prova.

Gli archi hanno due pilastri da 4 × 8 mm, una luce di 12 mm e un tetto spesso 2 mm. Le altezze dell’apertura sono 1,2, 2, 3, 4 e 6 mm. Si provano 12 rotazioni per altezza con Classic e Arachne. Le cornici hanno lo stesso insieme di altezze e un bordo spesso 2 mm attorno a un foro quadrato da 4, 6, 8, 10, 12, 16 o 20 mm, senza rotazione.

| Misura | Versione precedente | Con le nuove giunzioni |
|---|---:|---:|
| Archi conformi in ogni strato | 2/120 | 120/120 |
| Partenze sui pilastri | 1.620/3.888 | 3.888/3.888 |
| Coppie di partenze in ordine sui pilastri | 32/1.944 | 1.944/1.944 |
| Partenze sopra l’apertura | 650/1.200 | 1.200/1.200 |
| Cornici conformi in ogni strato | 42/70 | 43/70 |
| Partenze sulle cornici | 1.906/2.268 | 1.916/2.268 |
| Coppie di partenze in ordine sulle cornici | 772/1.134 | 782/1.134 |

Il [campionamento della visibilità](../src/toolpath/seams/visibility.rs) considera l’ombra del tetto sulle facce dei pilastri anche per mesh con pochi vertici. Nelle sezioni con due isole, l’ordine predefinito segue la Y decrescente dei centroidi arrotondati e poi la X crescente, senza rotazione verso l’origine. Sopra l’apertura i vertici a pari merito del rettangolo seguono l’ordine del generatore. Lo scarto relativo massimo fra le tre misure di parete è inferiore allo 0,006% sugli archi e allo 0,00057% sulle cornici.

Nessuna delle 190 configurazioni perde partenze rispetto al confronto precedente. Sulle cornici passano 22/35 casi Classic e 21/35 Arachne. Il miglioramento riguarda il foro Classic da 6 mm con altezza di 2 mm. Il vertice anteriore sinistro resta in ombra attraverso gli strati centrali, mentre al posteriore sinistro la stima di visibilità arriva a 1 su uno di questi strati. In Arachne i quattro raccordi del foro hanno punteggi equivalenti sugli strati centrali. Rust conserva il raccordo posteriore destro, OrcaSlicer sceglie quello anteriore sinistro. Una distanza piccola nel punteggio può quindi portare a una differenza di diversi millimetri sulla posizione della giunzione.

| Mediane CLI in ms | Rust precedente | Rust attuale | OrcaSlicer 2.5.4 |
|---|---:|---:|---:|
| Archi | 4,942 | 8,549 | 261,648 |
| Cornici | 6,999 | 7,373 | 233,150 |

Su questi archi l’aumento misurato è di 3,607 ms. La stima di visibilità più dettagliata ha un costo anche per pezzi molto piccoli. Il confronto alterna cinque esecuzioni per ciascuna versione Rust e usa un’esecuzione di riferimento per configurazione. Sono mediane fra configurazioni dei tempi di processo, compresi avvio, caricamento ed esportazione, durante altre prove sulla stessa macchina. Il costo del solo motore di slicing non è isolato e i programmi eseguono operazioni diverse.

Sulla serie separata di 252 cornici ruotate si confermano 162 configurazioni complete e 4.148 partenze su 5.040. Sui 32 casi con pittura e cornici si confermano 480 partenze su 480. Il confronto delle otto geometrie centrate resta a 1.968 su 1.968 entro 0,4 mm. Sui 41 modelli con pareti rastremate le 7.790 misure trasversali rimangono entro la tolleranza di 0,01 mm.

Ripetendo la [prova dei volumi di collisione](#volumi-di-collisione), la corrispondenza degli spostamenti XY nella serie principale sale da 338 a **370 su 380 strati**. Sotto l’arco coincidono ora 40 strati su 40, nella cornice 10 su 20. Per il foro Arachne la distanza XY è di 44,23 mm in Rust e 228,25 mm in OrcaSlicer dalla prima estrusione. La serie dei casi limite resta a 40 su 60 strati. Sulle due serie insieme le decisioni coincidono in 52 casi su 54 e il controllo indipendente trova ancora zero contatti nel G-code Rust e 38 nel riferimento. I risultati riguardano il simulatore a ugello singolo.

## Prestazioni della visibilità delle giunzioni

[Il confronto dei tempi](../scripts/seam_timing.py) misura la preparazione del lavoro con una parete Arachne e il profilo [seams.json](../examples/seams.json). Il comando [bench](../examples/bench.rs) carica e orienta la mesh e legge il profilo prima di avviare il cronometro. Il tempo comprende il calcolo delle sezioni e delle traiettorie fino alla restituzione di `Job`. La scrittura del G-code avviene solo nella verifica separata dei risultati.

Per la versione di riferimento si usa lo stato precedente all’ottimizzazione, già dotato delle giunzioni sugli archi. Prima di compilarlo si copia il nuovo `examples/bench.rs` anche nella cartella della versione precedente, così entrambe eseguono la stessa prova. La variabile `PREV` indica la cartella degli eseguibili `bench` e `inspect` precedenti.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/seam_timing.py --baseline "$PREV" --threads 1 --csv worker1.csv
python3 -B scripts/seam_timing.py --baseline "$PREV" --threads 4 --csv worker4.csv
export RAYON_NUM_THREADS=2
python3 -B scripts/opening_seam_benchmark.py /percorso/OrcaSlicer --baseline "$PREV/inspect" --identical --strict --repeats 3 --csv arch.csv
python3 -B scripts/opening_seam_benchmark.py /percorso/OrcaSlicer --baseline "$PREV/inspect" --identical --frames --repeats 3 --csv frame.csv
```

Per ogni modello si alterna l’ordine delle due versioni per nove coppie di processi. Ogni processo misura da 1 a 16 preparazioni sulla stessa mesh, compresa la prima inizializzazione. La tabella riporta la mediana dei nove tempi medi per lavoro. Il picco di memoria residente del processo, letto da `VmHWM` su Linux, comprende anche il caricamento. Le misure di prestazione si eseguono dopo i test e i confronti con il riferimento.

| Modello | Prima, 1 thread (ms) | Ora, 1 thread (ms) | Prima, 4 thread (ms) | Ora, 4 thread (ms) |
|---|---:|---:|---:|---:|
| `arch-0` | 4,18 | 2,61 | 3,63 | 2,14 |
| `arch-30` | 9,12 | 2,80 | 5,09 | 2,12 |
| `tall-arch` | 11,20 | 8,44 | 5,61 | 3,27 |
| `hole` | 4,85 | 3,39 | 3,06 | 2,01 |
| `octagon` | 10,43 | 5,86 | 5,25 | 2,96 |
| `tube` | 72,34 | 32,33 | 24,62 | 11,65 |
| `blind` | 68,93 | 25,95 | 28,96 | 21,38 |
| `bushing` | 72,10 | 25,31 | 29,52 | 14,05 |
| `long-tube` | 342,04 | 53,82 | 111,41 | 40,85 |
| `fluted` | 376,53 | 217,34 | 261,89 | 250,53 |

Con 1 thread il tempo scende su 10 modelli su 10. La riduzione percentuale mediana fra modelli è del 49,59%. L’incremento mediano del picco di memoria è di 0,52 MiB. Il massimo incremento è di 2,83 MiB su `fluted`.

Con 4 thread il tempo scende su 10 modelli su 10. La riduzione percentuale mediana fra modelli è del 42,66%. L’incremento mediano del picco di memoria è di 0,48 MiB. Il massimo incremento è di 2,56 MiB su `fluted`.

La cache della sequenza casuale rimane in memoria per tutta la durata del processo dopo il primo utilizzo. Le liste di triangoli sono invece locali al modello. I tempi dipendono dal sistema e dalla frequenza di riuso dei dati. Questi risultati riguardano il profilo a una parete e non stimano il guadagno su una stampa completa con supporti e riempimenti.

Si controllano separatamente i file esportati da Classic e Arachne in modalità `aligned`, `aligned_back` e `nearest`. Sui dieci modelli i 60 G-code con uno e con quattro thread coincidono byte per byte con quelli della versione precedente a un thread. Con `--identical` coincidono anche i testi completi nelle 190 prove delle aperture. Rispetto a OrcaSlicer 2.5.4 si confermano 120 archi su 120 e 43 cornici su 70, con le soglie della [prova delle aperture](#giunzioni-attorno-alle-aperture). Restano confermate 1.968 partenze su 1.968 sulle geometrie centrate e 7.790 misure trasversali su 7.790 sulle pareti rastremate.

## Etichette ed esclusione dell'oggetto

Con la CLI ufficiale OrcaSlicer 2.5.4 e il binario Rust di rilascio, dalla radice del progetto

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/label_benchmark.py /percorso/OrcaSlicer --strict --csv labels.csv --outlines points.json
```

[Lo script](../scripts/label_benchmark.py) confronta la sequenza di commenti e comandi di esclusione, compresi i cambi di strato. Verifica gli identificatori di oggetto e copia, l'ordine dei vertici, la chiusura del contorno e le coordinate di centro e vertici con tolleranza euclidea di 0,001 mm. Per ciascun caso ripete la simulazione Rust con le due opzioni spente e confronta i byte dopo aver tolto le sole righe dei marcatori. Il file `points.json` conserva le coordinate dei tre modelli curvi.

Tutte le 56 coppie hanno superato le verifiche su 774 strati, 2.710 marcatori e 1.371 vertici esclusa la ripetizione del primo punto. La distanza massima fra coordinate corrispondenti è 0,000672 mm. In tutti i casi il G-code Rust depurato dei marcatori coincide con la simulazione di controllo.

| Modello | Vertici con 0 mm | 0,01 mm | 0,1 mm | 0,5 mm | 1 mm | 2 mm |
|---|---:|---:|---:|---:|---:|---:|
| `cylinder` | 64 | 64 | 32 | 16 | 8 | 8 |
| `tube` | 48 | 48 | 32 | 16 | 8 | 8 |
| `fluted` | 816 | 64 | 32 | 8 | 8 | 4 |

La tabella riporta i conteggi comuni ai due motori. Le prove comprendono le quattro combinazioni degli interruttori per ciascuno dei cinque firmware, isole, fori, sporgenze, raft, skirt, brim, supporti, compensazione del ritiro, un nome con segni di interpunzione e quattro progetti 3MF con orientamenti diversi. Per il vaso i due motori usano la stessa modalità di estrusione in ogni confronto. E assoluto produce 10 strati, E relativo aggiunge un undicesimo giro sul bordo. Le prove riguardano il file di simulazione di una sola istanza. Non verificano la cancellazione su hardware né l'equivalenza di tutti i movimenti tra i due motori.

## Area e altezza dell’estrusore

Dalla radice del progetto, con i modelli generati e il binario di rilascio, esegui

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/reach_benchmark.py /percorso/OrcaSlicer --strict --csv reach.csv
```

[Il confronto](../scripts/reach_benchmark.py) usa Arachne e Classic, una sola istanza e una tolleranza di 0,001 mm. Per verificare la rotazione iniziale degli STL della GUI, la CLI di OrcaSlicer 2.5.4 riceve una rotazione Z esplicita equivalente. Le prove con angolo diverso da zero misurano anche il centro e i vertici di `EXCLUDE_OBJECT_DEFINE` nello spazio del piatto, separatamente dalle coordinate del carrello.

| Prova | Casi superati | Differenza massima nei movimenti o nell’ingombro per strato | Differenza massima nel contorno Klipper |
|---|---:|---:|---:|
| Due isole 3MF a posizione fissa | 48/48 | 0 mm | — |
| Centratura geometrica STL | 24/24 | 0 mm | — |
| Rotazione e disposizione STL | 36/36 | 0,0001 mm | 0,000612 mm |
| Margine per supporti normali | 6/6 | 0 mm | 0,000426 mm |
| Margine per supporti ad albero | 6/6 | 0 mm | 0,000481 mm |

Sulla coppia di isole si confrontano la successione per strato delle destinazioni G1 con XY, le spirali G3 con I, J e Z e il conteggio complessivo di 550 spirali per ciascun motore. Per esempio, con bordo destro a X = 102 mm su 19 spostamenti, entrambi producono 9 spirali senza offset, 19 con offset (5, −2) mm e 0 con offset (−4, 7) mm. Sui 3MF a posizione fissa si verificano anche gli avvisi locali di area e altezza, rispettivamente in 36 e 16 casi. La CLI di riferimento a singolo ugello esporta comunque il file.

Sugli STL si confrontano gli estremi XY delle pareti esterne e la quota nominale di ogni strato. Per il contorno Klipper lo script confronta il centro, il numero di vertici e la massima distanza dal vertice più vicino in entrambi i versi. Sul pezzo a L ruotato di 30° l’uso del solo rettangolo geometrico introduceva uno scarto di 0,0279 mm su Y. La disposizione con margine riproduce lo spostamento del centro anche attivando supporti normali o ad albero. Le misure riguardano il posizionamento e i sollevamenti, senza verifica meccanica della testa o confronto delle singole linee di supporto.

## Griglia di sondaggio adattiva

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/mesh_benchmark.py /percorso/OrcaSlicer --strict --csv base.csv
python3 -B scripts/mesh_benchmark.py /percorso/OrcaSlicer --foundations --csv support.csv
```

[Lo script](../scripts/mesh_benchmark.py) passa alla CLI ufficiale 2.5.4 un commento fisso in `machine_start_gcode` con i segnaposto di OrcaSlicer. Legge in entrambi gli esportati le otto coordinate degli estremi del primo strato e dell’area di sondaggio, il conteggio su ciascun asse e l’algoritmo. La soglia è 0,001 mm per coordinata, con corrispondenza esatta per i conteggi e l’algoritmo. Il testo di riferimento usa sei cifre significative. La simulazione Rust calcola i dati direttamente dal lavoro e lascia inattive le macro importate.

| Serie Arachne con Marlin e Klipper | Casi superati | Scarto massimo in mm |
|---|---:|---:|
| Otto modelli con tre margini | 48/48 | 0,000409 |
| Passo nei due assi, limiti e offset del carrello | 30/30 | 0 |
| Piatti con origini e contorni diversi | 8/8 | 0 |
| Cinque rotazioni di un’istanza 3MF | 10/10 | 0,000033 |
| Brim, skirt e compensazioni | 36/36 | 0,000363 |
| Altezza dello skirt sullo sbalzo | 4/4 | 0 |
| Raft da uno a tre strati | 18/18 | 0,000318 |
| Supporto normale a griglia e aderente | 12/12 | 0,000296 |
| Albero sottile | 2/6 | 0,303081 |
| Albero organico | 0/6 | 1,001772 |

Le prime sei righe formano la serie principale. Le altre quattro costituiscono la serie `--foundations`. In totale 168/178 casi superano tutte le soglie. Il conteggio per asse e l’interpolazione bicubica coincidono in 178/178 prove. Sulla base cilindrica la stima iniziale con rettangolo ampliato differiva di 0,0024 mm. Il calcolo dei giunti arrotondati sull’inviluppo riduce lo scarto massimo a 0,000409 mm. Le differenze residue oltre soglia provengono dai supporti ad albero. Sullo sbalzo alto `tall-ledge`, con albero sottile, il bordo anteriore passa da Y = 89,300198 mm a 92,342185 mm in Rust, contro 92,6406 mm in OrcaSlicer. La griglia è di 6 × 4 in entrambi i casi. La corrispondenza dei conteggi è limitata a queste configurazioni. Uno scarto di ingombro può cambiare anche il conteggio con un passo diverso.

I test Rust coprono inoltre intersezione vuota, rettangoli oltre il piatto, zone escluse, limiti non validi, anteprima ridotta e identità dei comandi della simulazione con e senza i commenti. Il profilo di esempio e le quattro chiavi equivalenti sulla CLI con `--gcode-flavor klipper` producono lo stesso file sul cubo centrato. Nessun test muove una sonda reale.

## Convergenza dei rami

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/tree_root_benchmark.py /percorso/OrcaSlicer --strict --csv roots.csv
python3 -B scripts/tree_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/branch_clearance.py
python3 -B scripts/branch_clearance.py --tall
python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --baseline /percorso/inspect-precedente --repeats 7 --csv tempi.csv
```

Questa sezione documenta la prima implementazione della convergenza. I risultati dopo il controllo del raggio e lo smussamento sono [nella sezione seguente](#distanza-fra-rami-e-pilastri).

[La prova](../scripts/tree_root_benchmark.py) confronta i G-code di Rust e OrcaSlicer 2.5.4. Con `--baseline /percorso/inspect-precedente` misura anche il comportamento precedente sugli stessi file. Ogni stile usa un arco e una mensola, con altezza di 2, 6, 10, 16 o 24 mm e rotazioni di 0°, 30° e 90°. Altre otto varianti per modello a 16 mm e 0° cambiano diametro, inclinazione, conicità, brim, distanza o pareti. Si usano Arachne, strati sincronizzati da 0,2 mm e G-code ad alta precisione senza archi.

Per ogni strato con rami si misura lo scarto massimo fra i quattro estremi XY delle linee centrali di `Support`, rispetto al centro del rettangolo delle pareti esterne dello stesso strato. Le prime due misure sono lo scarto sul piatto e la media degli scarti su tutti gli strati con rami. Per il filamento si sommano le differenze assolute di E per strato e si divide per il consumo dei rami in OrcaSlicer. L’interfaccia è conteggiata separatamente nel CSV. La tabella riporta le mediane per modello e configurazione prima e dopo il cambio di traiettoria dei rami.

| Stile | Casi | Scarto sul piatto in mm | Scarto medio in mm | Errore di filamento |
|---|---:|---:|---:|---:|
| Snello | 46 | 2,468 → 0,507 | 2,258 → 0,734 | 12,44% → 8,38% |
| Robusto | 46 | 3,181 → 0,458 | 2,526 → 0,819 | 16,60% → 9,19% |
| Ibrido | 46 | 3,107 → 1,124 | 2,478 → 1,176 | 16,84% → 12,09% |
| Tutti | 138 | 2,555 → 0,610 | 2,407 → 0,837 | 15,58% → 9,62% |

La presenza di rami e interfaccia coincide in ogni strato dei 138 casi. La prova copre 8.508 strati con rami. La modalità `--strict` richiede gli stessi ruoli e limita le tre mediane complessive a 1 mm, 1 mm e 11%. Lo scarto medio migliora in 135 casi, l’errore di filamento in 96. La mensola alta 16 mm a 30° con stile ibrido peggiora dall’11,85% al 34,40% di errore di filamento. A 90° lo stesso modello raggiunge uno scarto di 3,919 mm su uno strato. La coincidenza degli estremi da sola non garantisce sezioni o stabilità equivalenti.

Le due prove di distanza controllano 369.267 segmenti in 96 lavori e 2.777.459 segmenti in altri 120 lavori con pilastri alti 16 mm. La seconda include la rotazione di 30°. Entrambe provano quattro stili, tre conteggi di pareti e larghezze di 0,4 e 0,5 mm. Sui rami sopra il primo strato la distanza minima richiesta dal pilastro è 0,35 mm più metà larghezza, con tolleranza 0,002 mm. Lo scarto massimo per difetto è 0,000870 mm. Sono esclusi il piede sul piatto e l’interfaccia.

| Mediana CLI in ms su 7 esecuzioni | Rust precedente | Rust attuale | OrcaSlicer |
|---|---:|---:|---:|
| Arco alto, snello | 161,39 | 157,69 | 459,10 |
| Parete inclinata, snello | 152,31 | 182,63 | 526,75 |
| Arco alto, organico | 87,38 | 87,76 | 488,31 |
| Parete inclinata, organico | 66,68 | 69,88 | 538,35 |

[La misura dei tempi](../scripts/branch_timing.py) alterna l’ordine dei due eseguibili Rust e verifica la ripetibilità del G-code per ciascuna versione. Lo stile organico serve da controllo. I tempi comprendono avvio e I/O, con forte variabilità tra esecuzioni e funzioni aggiuntive nella CLI ufficiale. Sulla parete inclinata con albero snello si osserva un rallentamento del 20%. I tempi non isolano il costo del solo algoritmo di convergenza.

## Distanza fra rami e pilastri

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/tree_root_benchmark.py /percorso/OrcaSlicer --strict --csv roots.csv
python3 -B scripts/tree_root_benchmark.py /percorso/OrcaSlicer --clearance --strict --csv gaps.csv
python3 -B scripts/tree_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/branch_clearance.py
python3 -B scripts/branch_clearance.py --tall
python3 -B scripts/branch_clearance.py --gaps
python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --hybrid --baseline /percorso/inspect-precedente --repeats 7 --csv hybrid.csv
```

[Lo stesso confronto](../scripts/tree_root_benchmark.py) con OrcaSlicer 2.5.4 ora include una serie aggiuntiva con `--clearance`. Alle coppie altezza e rotazione di 8 mm e 17°, 14 mm e 45°, 18 mm e 73° si applicano distanze XY di 0,1, 0,6 e 1,2 mm. Si provano mensola e arco, con stili snello, robusto e ibrido. L’opzione `--baseline` confronta entrambi gli eseguibili Rust con il medesimo G-code di riferimento. Le metriche e le soglie sono quelle della prova di convergenza. I valori iniziali sono quelli precedenti al cambio di direzione vicino alle pareti e al raccordo fra i rami. Lo stile snello serve da controllo.

| Serie o stile | Casi | Mediana dello scarto sul piatto in mm | Mediana dello scarto medio in mm | Mediana dell’errore di filamento |
|---|---:|---:|---:|---:|
| Serie iniziale | 138 | 0,610 → 0,628 | 0,837 → 0,743 | 9,62% → 8,23% |
| Distanze variabili | 54 | 0,637 → 0,589 | 0,918 → 0,737 | 10,22% → 9,56% |
| Entrambe, snello | 64 | 0,467 → 0,467 | 0,747 → 0,747 | 9,22% → 9,22% |
| Entrambe, robusto | 64 | 0,511 → 0,632 | 0,819 → 0,730 | 9,04% → 8,99% |
| Entrambe, ibrido | 64 | 1,124 → 0,632 | 1,119 → 0,718 | 11,49% → 8,53% |
| Entrambe, robusto e ibrido | 128 | 0,800 → 0,632 | 0,922 → 0,718 | 10,27% → 8,75% |

Le quote e la presenza di rami e interfaccia coincidono in 192/192 lavori. Sui 7.928 strati con rami degli stili modificati, lo scarto massimo fra gli estremi XY di uno strato scende da 3,919 a 3,457 mm. Su 128 configurazioni lo scarto medio migliora in 82, peggiora in 32 e resta uguale in 14. L’errore di filamento migliora in 77 e peggiora in 41. Lo stile robusto peggiora sul piatto per la mediana, anche se la media scende da 0,979 a 0,739 mm.

Per la mensola alta 16 mm a 30° in stile ibrido, Rust passa da 239,32 a 204,43 mm di filamento per i rami. OrcaSlicer ne usa 178,06 mm. L’errore calcolato strato per strato passa dal 34,40% al 14,81% e lo scarto sul piatto da 2,748 a 0,938 mm. Con due pilastri alla stessa rotazione e altezza, l’errore di filamento sale dal 9,80% al 12,72%. Lo scarto di filamento più elevato dopo la modifica è del 29,67% sull’arco a 0° con rami da 3 mm in stile ibrido.

[La verifica delle distanze](../scripts/branch_clearance.py) misura i segmenti sopra il primo strato escludendo l’interfaccia. Sull’arco usa entrambi i pilastri, sulla mensola il solo pilastro di appoggio. La soglia è la distanza richiesta più metà della larghezza del cordone, con tolleranza 0,002 mm. La serie `--gaps` usa le stesse geometrie e distanze della prova supplementare. Nei 96 lavori bassi, 120 alti e 54 con distanze variabili, per un totale di 4.710.818 segmenti, gli scarti massimi per difetto sono rispettivamente 0,000742, 0,000880 e 0,000935 mm. Il controllo riguarda la simulazione e non misura la stabilità durante la stampa. Anche l’arco ibrido alto rientra ora fra i 13 casi obbligatori di [tree_benchmark.py](../scripts/tree_benchmark.py).

| Stile ibrido, mediana CLI in ms | Esecuzioni | Rust precedente | Rust attuale | OrcaSlicer |
|---|---:|---:|---:|---:|
| Arco alto | 7 | 135,06 | 161,53 | 435,40 |
| Mensola alta | 7 | 141,00 | 155,53 | 296,05 |
| Arco alto | 21 | 159,64 | 193,81 | 428,54 |
| Mensola alta | 21 | 137,52 | 147,68 | 403,77 |

La ripetizione con `--repeats 21` conferma un aumento del tempo mediano del 21,4% sull’arco e del 7,4% sulla mensola. [Lo script](../scripts/branch_timing.py) verifica l’identità dei G-code di ogni versione Rust nelle ripetizioni. I tempi includono avvio, elaborazione ed esportazione. Le due CLI offrono funzioni diverse. Nel CSV dei tempi, a differenza dei due confronti degli ingombri, la colonna dell’errore di filamento riguarda solo i rami sopra il primo strato.

## Prestazioni dei rami cavi

Per confrontare la versione precedente, compilare gli esempi in una seconda copia del progetto con la stessa versione di Rust e lo stesso profilo di compilazione. Usare anche in quella copia i file aggiornati `examples/bench.rs` ed `examples/hybrid.json`, necessari per la modalità `hybrid`. La cartella indicata da `PREV` contiene gli eseguibili `bench` e `inspect` precedenti.

```sh
cargo build --locked --release --examples
export PREV=/percorso/precedente/target/release/examples
python3 -B scripts/branch_speed.py --baseline "$PREV" --verify --csv exports.csv
python3 -B scripts/branch_speed.py --baseline "$PREV" --repeats 9 --batch 3 --csv speed.csv
export RAYON_NUM_THREADS=2
python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --hybrid --baseline "$PREV/inspect" --identical --repeats 21 --csv hybrid.csv
python3 -B scripts/branch_timing.py /percorso/OrcaSlicer --baseline "$PREV/inspect" --identical --repeats 7 --csv control.csv
```

[Lo script di confronto](../scripts/branch_speed.py) esegue nove coppie di processi in ordine alternato. Ogni processo carica il modello e il profilo ibrido una volta, poi misura tre chiamate di preparazione, incluse la prima inizializzazione del pool di thread e la distruzione dei lavori. La tabella usa la mediana delle nove medie per lavoro. Il picco di memoria residente comprende l’intero processo e deriva da `VmHWM` su Linux.

| Modello | Thread | Prima in ms | Dopo in ms | Riduzione | Picco RSS prima → dopo in KiB |
|---|---:|---:|---:|---:|---:|
| `tall-arch` | 1 | 152,90 | 105,67 | 30,89% | 11696 → 11504 |
| `tall-arch` | 2 | 139,15 | 77,80 | 44,09% | 11772 → 12656 |
| `tall-arch` | 4 | 191,71 | 87,90 | 54,15% | 12220 → 13704 |
| `tall-ledge` | 1 | 136,77 | 95,41 | 30,24% | 10724 → 10632 |
| `tall-ledge` | 2 | 115,60 | 56,19 | 51,40% | 10816 → 11300 |
| `tall-ledge` | 4 | 128,18 | 56,66 | 55,80% | 11128 → 12200 |

Con un solo thread la verifica dei segmenti evita il calcolo della relazione topologica completa quando non ci sono intersezioni con i bordi. Con due e quattro thread si aggiunge il calcolo parallelo delle pareti cave. Il costo in memoria arriva a 1.484 KiB in più sul modello ad arco con quattro thread. L’ordine di esecuzione alternato riduce gli effetti del carico della macchina, ma i tempi dipendono anche dal numero di thread effettivamente disponibili.

La seconda misura usa la CLI completa, due thread Rust, il profilo [hybrid.json](../examples/hybrid.json) e la CLI ufficiale di OrcaSlicer 2.5.4. Comprende caricamento del modello, avvio del processo ed esportazione. La percentuale confronta le mediane delle due versioni Rust. La CLI di OrcaSlicer esegue anche operazioni aggiuntive.

| Modello, 21 esecuzioni | Prima in ms | Dopo in ms | Riduzione | OrcaSlicer in ms |
|---|---:|---:|---:|---:|
| `tall-arch` | 190,89 | 131,12 | 31,31% | 587,97 |
| `tall-ledge` | 174,89 | 124,18 | 29,00% | 558,82 |

I quattro controlli CLI da sette esecuzioni danno 116,40 → 89,17 ms per l’arco organico, 187,34 → 113,04 ms per l’arco snello, 80,33 → 58,67 ms per la parete inclinata organica e 125,75 → 96,89 ms per quella snella. La dispersione dei tempi è elevata, soprattutto nei processi CLI. In ogni serie, `--identical` verifica la ripetibilità e l’identità del G-code fra versioni Rust. Le differenze di forma e di materiale rispetto a OrcaSlicer restano quelle descritte nella prova precedente.

Il confronto `--verify` legge il G-code completo della versione precedente con un thread e lo confronta byte per byte con le esportazioni attuali a uno e quattro thread. Le 252 configurazioni comprendono 138 casi di convergenza, 54 con distanze variabili e 60 con diverse quantità di pareti, comprese punte a contatto diretto. Il resoconto CSV registra dimensione e SHA-256 di ogni risultato. I test Rust confrontano inoltre un arco su più gruppi di strati con larghezza iniziale di 0,55 mm, larghezza dei rami di 0,5 mm e combinazione degli strati di riempimento, anche con due strati di raft. I test geometrici comprendono fori, contatti sul bordo, tangenze e passaggi fra componenti separate.

Il controllo indipendente delle distanze sulle pareti dei rami sopra il primo strato conferma gli stessi 369.267 segmenti su 96 archi bassi e 2.797.135 segmenti su 120 archi alti. Gli scarti massimi per difetto di 0,000742 e 0,000880 mm rientrano nella tolleranza di 0,002 mm.

## Portata volumetrica adattiva

Con Rust 1.91.1, due thread Rayon e la CLI Linux di OrcaSlicer 2.5.4 si possono ripetere le prove con

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/volumetric_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv volumetric.csv
python3 -B scripts/wall_benchmark.py /percorso/OrcaSlicer --repeats 3
python3 -B scripts/scarf_benchmark.py /percorso/OrcaSlicer
```

[Lo script](../scripts/volumetric_benchmark.py) legge `F` in mm/min dal G-code e divide per 60. A parità di strato e ruolo confronta in entrambi i versi gli insiemi di coppie distinte di larghezza e velocità. Le tolleranze sono 0,00001 mm sulla larghezza e 0,001 mm/s sulla velocità. Controlla la quota Z degli strati interessati e verifica che le tre esportazioni Rust siano identiche.

| Ruolo | Casi superati | Strati | Coppie per programma | Scarto massimo in mm/s |
|---|---:|---:|---:|---:|
| Ponti interni, Arachne e Classic | 64/64 | 66 | 66 | 0,000017 |
| Pareti esterne, Arachne | 8/8 | 80 | 290 | 0,000434 |

Sul cubo da 8 mm il [profilo di prova](../examples/volumetric.json) dà 2,16 mm³/s per un cordone circolare di diametro 0,4 mm. Entrambi i programmi producono `F1031.324`. Disattivando il modello si ottiene `F1909.859` con il limite fisso di 4 mm³/s. Le prove isolano anche i sei termini del polinomio, variano flussi, altezze e larghezze e comprendono due strati di ponte. Una stringa vuota nella CLI di riferimento richiede virgolette esplicite, altrimenti il parser può consumare l'opzione seguente. Lo script controlla il massimo effettivamente salvato da OrcaSlicer.

Sulle pareti esterne gli otto controlli ripetuti senza portata adattiva confermano le stesse coppie in ciascun programma. Lo scarto maggiore di velocità si osserva sulla transizione da una a più linee. Il CSV riporta anche il consumo di filamento E del ruolo, separato dal criterio sulle velocità. Lo scarto relativo massimo su E è inferiore allo 0,0001% per i ponti. Sulla cornice `thin-wall` le linee agli angoli differiscono e Rust estrude 8,6440 mm contro 8,6737 mm, lo 0,343% in meno.

La mediana dei 72 tempi mediani di tre esecuzioni è 3,32 ms per Rust e 214,24 ms per OrcaSlicer. I tempi includono l'avvio dei processi, la lettura del modello e l'esportazione. Rust scrive una simulazione su standard output, OrcaSlicer produce anche statistiche e file su disco. Queste cifre descrivono il costo dei due comandi su modelli piccoli.

## Cornici a parete singola

La prova usa il profilo [seams.json](../examples/seams.json) con G-code ad alta precisione e il generatore Arachne. Ogni STL è una cornice alta 2 mm. Per il confronto con una versione precedente si può aggiungere `--baseline /percorso/inspect` a entrambi i comandi.

```sh
cargo build --release --example inspect --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/thin_frame_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv standard.csv
python3 -B scripts/thin_frame_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --sweep --csv options.csv
```

La serie principale combina 12 spessori da 0,20 a 0,68 mm, due ingombri (8 × 8 e 14 × 8 mm) e cinque rotazioni tra 0° e 67,5°. La seconda varia, una alla volta, distanza di giunzione, precisione della parete esterna, risoluzione, deviazione, altezza strato, larghezza minima, angolo di transizione e verso.

Per superare la prova ogni strato deve avere la stessa quota, scarto di lunghezza entro 0,01 mm, larghezza media ponderata e massima entro 0,001 mm e scarto relativo del filamento entro lo 0,05%. La distanza tra le linee centrali è campionata in entrambe le direzioni ai vertici e ai punti medi, con limite di 0,005 mm. Solo questa misura richiude il tratto mancante alla giunzione. Il controllo di continuità in Rust verifica che la singola parete rimanga nella cornice e non attraversi il foro. La posizione iniziale viene conteggiata a parte con tolleranza di 0,002 mm, dopo aver allineato i centri dei modelli.

| Serie | Casi entro le soglie | Giunzioni coincidenti | Scarto massimo di filamento | Distanza massima campionata |
| --- | ---: | ---: | ---: | ---: |
| Spessori e rotazioni | 120/120 | 1.110/1.200 | 0,000684% | 0,000142 mm |
| Opzioni | 80/80 | 767/780 | 0,005437% | 0,001346 mm |

Il confronto con OrcaSlicer 2.5.4 per Linux x86-64 copre 1.980 strati. In 183 casi la giunzione coincide su tutti gli strati. Dei 103 inizi diversi, 80 appartengono alle cornici da 14 × 8 mm con spessore di 0,50 o 0,55 mm. Il confronto non copre fori decentrati, variazioni di spessore o forme curve.

La mediana dei massimi scarti percentuali di filamento sui 200 casi scende da 0,109079% a 0,000117% rispetto al binario locale precedente alla modifica delle cornici. Su `thin-wall.stl` la prova generale delle pareti dà 8,6737 mm di filamento in entrambi i programmi e 306,80 mm di percorso in Rust contro 306,81 mm nel riferimento. I tempi CLI includono avvio, caricamento e scrittura dei due programmi, che svolgono operazioni diverse.

### Costo della visibilità sulle cornici

Per le superfici rivolte all’esterno, senza preferenza per il retro, un campione completamente visibile e l’assenza di campioni danno lo stesso punteggio. Nella versione di questa prova, sulle mesh fino a 128 triangoli, con al massimo 131.072 coppie punto-triangolo, il motore esclude le sonde la cui sfera di ricerca non può raggiungere alcuna superficie rientrante. Se tutte le sonde sono escluse, evita la generazione dei 30.000 campioni. Per ripetere la misura, conservare nella cartella di confronto gli eseguibili `bench` e `inspect` compilati in release dal commit `e393145`.

```sh
cargo build --release --examples --locked
python3 -B scripts/seam_timing.py --baseline /percorso/confronto --frames --threads 1 --repeats 21 --csv timing.csv
python3 -B scripts/seam_timing.py --baseline /percorso/confronto --threads 1 --repeats 3 --csv general.csv
```

Su 12 cornici, ogni misura usa la mediana di 21 avvii alternati per versione con un solo thread Rayon. Ogni avvio prepara 16 lavori sulla stessa mesh già caricata. La riduzione mediana del tempo, calcolata sui dodici scarti percentuali, è del 7,25%. Otto configurazioni migliorano e quattro rallentano, con estremi dal 26,04% di tempo in meno al 7,86% in più. La riduzione mediana del picco di memoria residente è di 430 KiB. Ripetendo il confronto con nove avvii la riduzione mediana del tempo è del 9,71%. I tempi variano con il carico della macchina.

Il G-code completo rimane identico al commit di riferimento per i 200 casi di geometria e per le 36 esportazioni della prova di velocità sulle cornici. Anche le 60 esportazioni della serie generale sulle giunzioni coincidono. Le due serie di velocità verificano i risultati sia con uno sia con quattro thread.

## Carico del piatto mobile

Il riferimento è OrcaSlicer 2.5.4 per Linux x86-64. [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L6140) espone massa cumulativa e massa dell’ultimo strato prima della nuova deposizione. [Il calcolo del limite Y](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L6326) usa il valore minimo tra i modi di macchina e, quando sono presenti forza, massa del piatto e massa stampata, lo limita in base al carico. La soglia di attivazione per questi parametri è 0,0001. Il controllo finale del peso massimo usa la massa dell’intero lavoro. Il simulatore a un estrusore conta il materiale depositato senza gli spostamenti di retrazione.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/bed_load_benchmark.py /percorso/OrcaSlicer --strict --csv bed-load.csv
python3 -B scripts/dynamics_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/wall_benchmark.py /percorso/OrcaSlicer --repeats 1
python3 -B scripts/scarf_benchmark.py /percorso/OrcaSlicer
```

[Lo script](../scripts/bed_load_benchmark.py) parte da [seams.json](../examples/seams.json) e inserisce due righe di controllo tramite i segnaposto di cambio strato. Le sei geometrie sono `cube`, `thin-wall`, `rib`, `split`, `islands` e `hole`. Ciascuna prova dieci combinazioni di opzioni e cinque limiti di massa da 0,001 a 0,1 g. Per i casi rifiutati lo script richiede un errore Rust specifico senza G-code su stdout e il codice −102 della CLI di riferimento, che scrive il file prima di eseguire il controllo. Quel codice è condiviso da altri errori di stampa. Per isolare la causa si usano gli stessi modelli e profili anche senza limite.

| Confronto | Risultato |
|---|---:|
| Decisione di accettare o rifiutare il lavoro | 90/90, inclusi 17 rifiuti |
| Strati accettati con indice, quote, conteggio, identificativi e limite Y arrotondato uguali | 730/730 |
| Massimo scarto nei campi di massa, tolleranza 0,00001 g | 0,000001 g |
| Massimo scarto del limite Y nei segnaposto, tolleranza 0,01 mm/s² | 0 mm/s² |
| Sequenze con M201 a tabella, avanzamento strato e limite Y | 6/6 lavori, 300 comandi |
| Regressioni su accelerazioni e jerk | 50/50 |

La serie controlla le grandezze serializzate nel G-code. Non misura la forza di un motore reale. I casi a tabella confrontano M201 sugli assi X e Y con ingressi rispettivamente `layer_z` ed `extruded_weight_total`. I test Rust coprono anche azzeramento relativo, brim, rifiuto delle estrapolazioni e disattivazione dell’intero campo quando la sintassi non è supportata. La [guida ai campi di simulazione](../README.md#carico-del-piatto-e-cambio-strato) descrive i limiti dell’interprete.

## Ventole al cambio strato

[Il confronto](../scripts/layer_fan_benchmark.py) usa OrcaSlicer 2.5.4 per Linux x86-64. [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L5717) definisce durata, velocità iniziale e strato a piena velocità della ventola ausiliaria. [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4055) fornisce i dati della camera e del filamento. La rampa è scritta nel profilo macchina. [CoolingBuffer.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/CoolingBuffer.cpp#L868) gestisce separatamente i comandi automatici.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/layer_fan_benchmark.py /percorso/OrcaSlicer --source /percorso/OrcaSlicer-2.5.4 --strict --csv layer-fan.csv
python3 -B scripts/cooling_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/fan_timing_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/temperature_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/bed_load_benchmark.py /percorso/OrcaSlicer --strict
```

Senza `--source` lo script verifica i 15 casi di [auxiliary.json](../examples/auxiliary.json). Con l’albero sorgente del tag v2.5.4 legge anche il campo `layer_change_gcode` dai tre file per ugello da 0,4 mm in `resources/profiles`. Isola questo campo dai restanti parametri del preset e lo applica al cubo con la geometria di [seams.json](../examples/seams.json). Il test con ugello da 0,2 mm usa lo stesso script, strati da 0,1 mm e larghezza 0,22 mm. Per il produttore, la CLI di OrcaSlicer riceve un profilo filamento tramite `--load-filaments`.

| Script | Casi | Strati | Righe uguali | M106 | M142 |
|---|---:|---:|---:|---:|---:|
| Esempio locale | 15/15 | 160 | 310 | 150 | 0 |
| Bambu Lab P2S | 15/15 | 160 | 836 | 143 | 9 |
| Bambu Lab X2D | 15/15 | 160 | 477 | 144 | 13 |
| Artillery M1 Pro | 15/15 | 160 | 190 | 30 | 0 |
| Totale | 60/60 | 640 | 1.813 | 467 | 22 |

Due commenti delimitano il blocco personalizzato. Il confronto verifica la sequenza integrale dei comandi fra i delimitatori per ogni strato, inclusi gli azzeramenti espliciti del profilo Artillery. Elimina spazi esterni e commenti salvo le righe diagnostiche AUX dell’esempio. Gli azzeramenti automatici durante le retrazioni e il raffreddamento esterno al blocco restano fuori da questa misura. Il confronto riguarda il G-code simulato e non certifica il comportamento del firmware.

Le varianti includono durata iniziale nulla, superiore alla stampa o uguale allo strato a piena velocità, rampa decrescente, percentuali frazionarie, camera a 39 e 40 °C e transizione vetrosa a 50 e 51 °C. Con camera a 35 °C, transizione a 65 °C e velocità al 75%, X2D emette `M142 P1 R40 S45 U0.75 V0.5 O50` per il materiale generico. Per Bambu Lab emette `M142 P1 R50 S55 U0.75 V0.5 O55` con ugello da 0,4 mm e `M142 P1 R45 S50 U0.75 V0.5 O50` con ugello da 0,2 mm.

Le serie automatiche confermano 24/24 casi di raffreddamento, 31/31 casi di temporizzazione entro 5 ms, 38/38 casi termici e 90/90 casi di carico del piatto. I test Rust verificano anche i rami inattivi, i limiti dell’interprete, i valori fuori intervallo, la conservazione nel JSON degli script incompatibili e la rigenerazione del lavoro dopo modifiche nell’app.

## Cambio di ruolo di estrusione

[Lo script di confronto](../scripts/role_benchmark.py) legge il G-code simulato e quello della CLI ufficiale OrcaSlicer 2.5.4 per Linux x86-64. Il profilo unisce [seams.json](../examples/seams.json) e [roles.json](../examples/roles.json). Una riga di controllo per strato espone indice, quota e conteggio. Le prove con supporti usano `independent_support_layer_height=0` su entrambi i motori per confrontare le stesse quote.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/role_benchmark.py /percorso/OrcaSlicer --strict --csv roles.csv
python3 -B scripts/role_benchmark.py /percorso/OrcaSlicer --anchors --strict --csv role-anchors.csv
python3 -B scripts/internal_bridge_benchmark.py /percorso/OrcaSlicer --strict
python3 -B scripts/flow_benchmark.py /percorso/OrcaSlicer --strict
```

Per ciascun motore il controllo ricostruisce le transizioni dai tag `;TYPE:` e verifica il blocco atteso prima di ogni nuova estrusione. Controlla ruolo precedente e successivo, filamento, quota, indice dello strato, ordine dei tre campi, comando M900 condizionale e assenza di ripetizioni dopo uno spostamento o un cambio strato. Una transizione errata rispetto ai percorsi dello stesso motore interrompe la prova. Il confronto tra motori misura poi le sequenze di comandi per strato. Con `--strict` anche una sola sequenza diversa fa fallire la prova.

| Serie | Blocchi verificati in ciascun motore | Strati con la stessa sequenza | Lavori con la stessa sequenza nel corso delle modifiche |
|---|---:|---:|---:|
| Arachne e Classic, 20 casi per generatore | 869 | 480/480 | 34/40 → 36/40 → 40/40 |
| Cubo Arachne, 60 configurazioni di riempimento | 1.245 | 600/600 | 35/60 → 60/60 |

La prima serie include pareti sottili, una fessura con gap fill Classic, isole, archi, tre ordini delle pareti, skirt, brim, stiratura, ponti e supporti. Dopo la prima modifica agli anelli dei ponti interni coincidevano 472 strati su 480. Gli otto scarti riguardavano il modello `cantilever`, nei casi `overhang` e `support` dei due generatori. La [modifica successiva](#giunzione-e-ordine-di-stampa-sulle-mensole) anticipa il riempimento del pilastro al ponte sullo strato 11. Questo corregge anche il ruolo precedente nel primo blocco dello strato 12. Entrambe le serie superano ora il controllo stretto.

La seconda serie combina 0°, 45° e 90°, da uno a quattro strati superiori e densità del 10, 15, 20, 30 e 40%. Quindici prove con un solo strato superiore fungono da controllo senza anello. Sotto il ponte interno il simulatore confronta i due ordini possibili fra un singolo anello rettangolare e la scansione rettilinea continua. Stima i trasferimenti rispetto a un punto di taglio riproducibile, proietta l’ingresso effettivo sul bordo più vicino e applica il taglio della giunzione. Il metodo riprende la separazione fra [ordinamento](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/ShortestPath.cpp#L1429) e [scelta dell’ingresso](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L8587). L’ordinamento di collezioni arbitrarie resta parziale.

Con `--baseline /percorso/inspect-precedente` si può usare come confronto una versione che include già i tre campi di cambio ruolo. La prima modifica agli anelli portava la somma delle distanze di viaggio riportate da Rust da 8.547,54 a 8.553,46 mm (+0,07%) sulle 60 configurazioni e da 6.269,68 a 6.270,14 mm sulla serie generale. Con la modifica alle mensole la serie generale scende a **5.954,68 mm** (−5,03% rispetto ai 6.270,14 mm). Le distanze sono arrotondate a 0,01 mm per lavoro. Il confronto di sequenza non misura l’uguaglianza di ogni coordinata o l’effetto fisico del pressure advance.

Dopo la modifica, la serie dei ponti interni supera 102/102 confronti sugli strati dei ruoli e sulle quantità di filamento entro la tolleranza del 10%. Le regressioni sul flusso e sul pressure advance superano 27/27 confronti, il raffreddamento 24/24 e il carico del piatto 90/90. La serie su pareti e fessure supera le verifiche di tutti i 14 casi.

## Giunzione e ordine di stampa sulle mensole

Il [benchmark](../scripts/cantilever_benchmark.py) genera una mensola alta 4 mm con pilastro da 4 × 8 mm e sbalzo di 12 mm. Per ogni rotazione combina Arachne e Classic, `aligned`, `aligned_back`, `back` e `nearest`, con `detect_overhang_wall` attivo e disattivo. Usa il profilo `overhang` del confronto di cambio ruolo, una parete, riempimento pieno, spazio di chiusura nullo e strati da 0,2 mm. Il riferimento è la CLI ufficiale di OrcaSlicer 2.5.4 per Linux x86-64.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/cantilever_benchmark.py /percorso/OrcaSlicer --repeats 3 --csv rotated-beams.csv
python3 -B scripts/seam_benchmark.py /percorso/OrcaSlicer --centered --strict
python3 -B scripts/bridge_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/support_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/wall_benchmark.py /percorso/OrcaSlicer --repeats 1
```

Per ripetere il confronto prima e dopo, aggiungi `--baseline /percorso/inspect-precedente` al primo benchmark. La versione precedente comprende già l’ordinamento dell’anello dei ponti interni. Il controllo riporta l’ingresso della prima parete dello strato 11 nel sistema locale del modello, ricavando il centro da tutti i segmenti della parete, compresi quelli a sbalzo. Verifica che il punto cada nell’impronta del pilastro con tolleranza 0,001 mm e che la lunghezza estrusa del ponte differisca da OrcaSlicer al massimo dell’1%. La distanza della giunzione e le sequenze di ruolo sono misure separate.

| Rotazione | Giunzione entro 0,4 mm | Sequenza identica su tutti i 20 strati |
|---|---:|---:|
| 0° | 16/16 | 16/16 |
| 30° | 15/16 | 16/16 |
| 90° | 4/16 | 16/16 |
| 180° | 15/16 | 0/16 |
| 210° | 16/16 | 14/16 |
| 270° | 16/16 | 16/16 |
| **Rust con confronto locale** | **82/96** | **78/96** |
| Rust precedente | 63/96 | 18/96 |

La giunzione cade sopra il pilastro in 96 lavori su 96 in entrambi i motori, rispetto a 78 in Rust prima della modifica. Lo scarto massimo sulla lunghezza del ponte è 0,0061%. Le 14 giunzioni oltre la tolleranza si trovano all’altro angolo sostenuto. L’ordine differisce agli strati 11 e 12 in 18 lavori. A 180° la versione precedente riproduceva l’ordine di OrcaSlicer. Il confronto locale dei trasferimenti privilegiava il solido prima del ponte su questa geometria. Il [confronto esteso alla giunzione successiva](#direzione-dei-ponti-esterni) corregge 12 dei 16 casi a 180°. A 210° lo scarto riguarda Classic con giunzione allineata, con e senza rilevamento delle pareti a sbalzo. Il risultato dipende dalla direzione della scansione e dal taglio degli anelli.

Nel confronto sulle mensole lo script somma i movimenti XY senza estrusione dal G-code, escludendo il posizionamento iniziale verso origini di piatto diverse. Il totale scende da 24.982,12 a **21.169,58 mm** (−15,26%) in Rust. OrcaSlicer percorre 24.708,77 mm. La definizione di viaggio è diversa da quella del riepilogo di `inspect` usato nella serie generale.

Sui 96 lavori la lunghezza totale dei tratti estrusi coincide con la versione Rust precedente a 0,0001 mm e differisce da OrcaSlicer al massimo dello 0,57%. Questa misura somma le lunghezze XY dei cordoni. Per il materiale depositato contano anche larghezza, altezza e flusso.

Con tre esecuzioni per configurazione, la mediana delle mediane dei tempi CLI è 5,095 ms per Rust, 4,251 ms per la versione Rust precedente e 269,429 ms per OrcaSlicer. I tempi includono avvio, lettura e scrittura. I due programmi caricano risorse diverse. Il confronto non isola il tempo del motore geometrico e non stima la durata di stampa.

Come controllo, sui medesimi 96 profili sono state alternate le due CLI Rust, con due avvii di riscaldamento e dieci misure per caso e versione. La mediana delle differenze fra i tempi mediani per caso è +0,675 ms con i binari in cartelle diverse. Con copie dei binari nella stessa cartella si misurano +0,013 e +0,024 ms nelle due prove invertendo il primo eseguibile avviato. La variabilità fra le prove impedisce di attribuire lo scarto dei tempi alla sola modifica del pianificatore.

La serie separata delle giunzioni con posizionamento centrato mantiene 1.968/1.968 ingressi entro 0,4 mm. Passano anche i 14 confronti sulle pareti, i 102 sui ponti interni e i 27 sul flusso. Per i supporti normali passano i 23 casi con soglie vincolanti. I due casi diagnostici `window` e `bottom_gap` conservano uno scarto massimo per strato dell’8,71% sulle misure XY ed E e di 0,400 mm sugli estremi.

## Direzione dei ponti esterni

Il [benchmark della direzione](../scripts/bridge_direction_benchmark.py) confronta i G-code di Rust e della CLI ufficiale di OrcaSlicer 2.5.4 per Linux x86-64. Il modello ha 20 strati da 0,2 mm, una parete, riempimento al 100%, risoluzione di 0,001 mm e giunzione senza spazio di chiusura. Lo script richiede che il ruolo `Bridge` compaia soltanto sullo strato 11 a Z 2,2 mm. Per ciascun caso confronta l’angolo del segmento più lungo modulo 180°, la somma delle lunghezze XY e il filamento E del ponte, inclusi i raccordi. Con `--strict` basta uno scarto angolare superiore a 0,1° o uno scarto di lunghezza o filamento superiore all’1% per far fallire la prova.

```sh
cargo build --locked --release --example inspect
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/bridge_direction_benchmark.py /percorso/OrcaSlicer --strict --repeats 3 --csv bridge-direction.csv
python3 -B scripts/cantilever_benchmark.py /percorso/OrcaSlicer --csv bridge-order.csv
python3 -B scripts/cantilever_benchmark.py /percorso/OrcaSlicer --sweep --csv bridge-sweep.csv
python3 -B scripts/extra_benchmark.py /percorso/OrcaSlicer
```

Per ripetere il confronto con la versione Rust che valutava solo il viaggio locale e stimava la direzione dagli appoggi, aggiungi `--baseline /percorso/inspect-precedente` ai primi tre benchmark. Per ciascun modello si provano i generatori Arachne e Classic, con direzione automatica a 0°, 17°, 47°, 90° e 150° di rotazione. Sui modelli ruotati di 17° ci sono due controlli aggiuntivi, angolo assoluto di 37° e relativo di 25°.

| Geometria | Angoli entro 0,1° prima | Ora | Errore angolare massimo | Scarto massimo XY | Scarto massimo E |
|---|---:|---:|---:|---:|---:|
| Mensola da 10 mm inclinata di 21,8° | 2/14 | 14/14 | 0,00564° | 0,54% | 0,54% |
| Mensola da 12 mm inclinata di −14,0° | 2/14 | 14/14 | 0,00220° | 0,20% | 0,20% |
| Labbro da 2 mm | 6/14 | 14/14 | 0,00379° | 0,81% | 0,81% |
| Cavità ellittica da 10 × 4 mm | 14/14 | 14/14 | 0,00482° | 0,43% | 0,43% |

L’angolo coincide entro la soglia in **56/56** casi, rispetto a 24/56. Il controllo di XY ed E entro l’1% passa da 34/56 a **56/56**. Lo scarto massimo per entrambe le misure scende dall’11,70% allo 0,81%. Con angolo assoluto di 37° sulla prima mensola, limitare l’intervallo al contorno interno riporta le passate da 20 a 19. La corrispondenza delle misure aggregate non garantisce lo stesso punto di partenza o lo stesso verso di percorrenza.

### Ordine delle passate e giunzione successiva

Sulla [serie di 96 mensole](#giunzione-e-ordine-di-stampa-sulle-mensole) le sequenze di cambio ruolo identiche sui 20 strati passano da **78 a 90**. L’inclusione della giunzione fissa successiva nella stima riduce i viaggi da 21.169,58 a 21.162,80 mm. La lunghezza totale estrusa cambia di al massimo 0,0001 mm per lavoro. Il punto di giunzione dello strato 11 resta sostenuto in 96 casi su 96 e dista al massimo 0,4 mm da quello di riferimento in 82. Nei quattro casi a 180° con `nearest` e nei due casi Classic a 210° con `aligned`, Rust stampa ancora il solido prima del ponte, con differenze nei comandi degli strati 11 e 12.

Con `--sweep` si provano 36 rotazioni a intervalli di 10°, per entrambi i generatori, con giunzione allineata e rilevamento degli sbalzi attivo. Questa serie condivide 12 configurazioni con la precedente. La lunghezza del ponte differisce da OrcaSlicer al massimo dello 0,0061%. Le giunzioni sono sostenute in 72 casi su 72 e rientrano nella soglia di 0,4 mm in 59. Le sequenze identiche passano da 41 a 43 su 72. Gli scarti sulle altre rotazioni mostrano il limite del confronto fra due soli ordini locali.

Con perimetri extra e sovrapposizione nulla, due bordi coincidenti lasciavano un residuo largo circa 0,000000015 mm. Dopo la correzione, il ponte spurio da 7,2072 mm scompare in Arachne e Classic. Il [benchmark dei rinforzi](../scripts/extra_benchmark.py) supera le 52 prove vincolanti. I due casi diagnostici sul labbro da 0,6 mm con rinforzi conservano uno scarto del 9,70%. Il labbro da 2 mm della serie sulla direzione viene invece stampato senza rinforzi.

I controlli separati sui cambi di ruolo coincidono su 480/480 e 600/600 strati. Passano anche i 21 casi sui ponti e i 12 sull’ordine delle pareti, i 102 sui ponti interni, i 14 sulle pareti, i 27 sul flusso e i 23 sui supporti normali con soglie vincolanti. Le giunzioni della serie centrata restano entro 0,4 mm in 1.968/1.968 casi.

### Tempi sulle 56 configurazioni dei ponti

Con tre avvii per ciascuna configurazione, la mediana dei tempi mediani della CLI è **8,303 ms** per Rust aggiornato, **6,765 ms** per Rust precedente e **233,884 ms** per OrcaSlicer. Le tre esportazioni di ciascuna versione Rust coincidono byte per byte per ogni caso. La misura include l’avvio del processo, il caricamento e l’esportazione. Il carico di inizializzazione delle due applicazioni è diverso.

In una seconda prova, con i due eseguibili Rust nella stessa cartella, due avvii di riscaldamento e dieci misure alternate per versione e configurazione, le mediane complessive sono 9,325 e 6,834 ms. A parità di configurazione la versione aggiornata è più lenta in 30 casi su 56. La mediana delle 56 differenze fra i tempi mediani per caso è +0,022 ms, con estremi di −13,314 e +15,637 ms. La mediana delle differenze e la differenza fra mediane complessive misurano quantità diverse. I dati non dimostrano un miglioramento di velocità del motore.

## Numerazione delle righe del G-code

Il [profilo di OrcaSlicer 2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L4467) disattiva di default `gcode_add_line_number`. L’[applicazione desktop](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/BackgroundSlicingProcess.cpp#L987) applica la [numerazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PostProcessor.cpp#L236-L263) sull’esportazione finale. Rust applica la stessa trasformazione nel desktop e in `inspect`. Ogni riga fisica riceve un prefisso da `N1 ` in avanti, compresi intestazione di simulazione, commenti, righe vuote, comandi generati dai profili e totali. Le verifiche di collisione leggono le coordinate già arrotondate prima dell’aggiunta dei prefissi. Il test in [bed.rs](../tests/bed.rs) riproduce un’intersezione a Z 0,700 mm dovuta all’arrotondamento da 0,6996 mm e richiede lo stesso errore e lo stesso numero di riga nelle due modalità.

```sh
cargo build --release --locked --example inspect
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/line_number_benchmark.py
```

La CLI di OrcaSlicer non esegue questo passaggio del desktop. Per verificare la trasformazione originale abbiamo compilato in isolamento il corpo di `gcode_add_line_number` a partire da `std::fstream fs;` con C++17, passando come `gcode_file` il percorso del file temporaneo. Lo script accetta questo eseguibile con `--oracle /percorso/numeratore` e la versione Rust precedente con `--baseline /percorso/inspect`. Il postprocessore riceve la simulazione Rust senza prefissi, così il confronto isola la numerazione dalle differenze nei percorsi fra i due slicer.

Su **8 esportazioni e 6.978 righe**, ogni byte coincide con il risultato del postprocessore e la modalità predefinita conserva l’output precedente. Il confronto include pareti sottili, riempimento degli interstizi, cambi di ruolo e un tubo con archi. Sui sette casi lineari il lettore ricostruisce anche gli stessi movimenti e rifiuta una sequenza che passa da N1 a N3. Il tubo con G2/G3 è verificato solo a livello di byte. L’esportazione resta destinata alla simulazione.

## Visibilità sui ponti e nelle cavità

Prima dell’intervento, su una mensola obliqua e una cavità ellittica ruotate di 17° con Arachne e direzione automatica, `Field::exposure` compare rispettivamente nel 35,6% e nel 59,5% delle pile campionate durante la preparazione. La funzione interna `Field::trace` compare nel 21,1% e nel 53,1%. Sono quote inclusive su 850 e 884 campioni di CPU con due thread. Non si sommano e non misurano il tempo trascorso.

Il [campo di visibilità](../src/toolpath/seams/visibility.rs) verifica se il piano di una faccia lascia l’intera mesh sul lato interno. Il limite passa da 128 a 2.048 triangoli grazie alla verifica dei nodi dell’indice. Resta il tetto di 131.072 coppie punto-triangolo per escludere in anticipo intere zone di ricerca. Il [filtro delle direzioni](../src/toolpath/seams/visibility/blockers.rs) esclude altri triangoli tramite le coordinate baricentriche e conserva le direzioni con possibili intersezioni in una maschera di 15 bit. Restano invariati i pesi dei 25 raggi e la preferenza opzionale per il retro. I test confrontano i piani con l’esame di tutti i vertici su 256 facce e la visibilità con il tracciamento completo su una cavità di 384 facce.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
taskset -c 2 python3 -B scripts/seam_timing.py --baseline /percorso/precedente --bridges --csv bridges-time.csv
taskset -c 2 python3 -B scripts/seam_timing.py --baseline /percorso/precedente --csv general-time.csv
taskset -c 2 python3 -B scripts/seam_timing.py --baseline /percorso/precedente --frames --csv frames-time.csv
```

La cartella di confronto contiene `bench` e `inspect` compilati dopo la modifica alla direzione dei ponti, con la stessa versione di [bench.rs](../examples/bench.rs) per leggere il profilo JSON. Il [benchmark](../scripts/seam_timing.py) alterna l’ordine dei due eseguibili su una CPU logica, con un thread Rayon. Ogni misura è la media per lavoro in un nuovo processo, con mesh e profilo già caricati. Include la copia delle impostazioni e la preparazione di `Job`. Avvio, lettura dei file e scrittura del G-code restano fuori dal timer. Per ogni configurazione si usa la mediana di nove misure per versione. Sui ponti si preparano sei lavori per misura, due per la cavità ellittica. Le altre serie usano il profilo `seams.json` con un numero di lavori variabile secondo il modello.

| Serie | Casi più rapidi | Mediana prima (ms) | Mediana ora (ms) | Riduzione mediana per caso | Picco RSS mediano prima → ora (KiB) |
|---|---:|---:|---:|---:|---:|
| Tutti i ponti | 39/56 | 3,935 | 3,715 | 6,78% | 7.460 → 7.490 |
| Mensola da 10 mm | 8/14 | 3,940 | 3,721 | 3,52% | 7.488 → 7.526 |
| Mensola da 12 mm | 10/14 | 3,896 | 3,556 | 6,92% | 7.446 → 7.468 |
| Labbro da 2 mm | 7/14 | 1,872 | 1,827 | −0,17% | 6.452 → 6.446 |
| Cavità ellittica | 14/14 | 32,453 | 25,813 | 20,57% | 10.066 → 9.684 |
| Dieci modelli delle giunzioni | 8/10 | 10,508 | 8,486 | 13,53% | 8.768 → 8.480 |
| Cornici Arachne a cordone singolo | 10/12 | 1,777 | 1,657 | 3,62% | 7.402 → 7.442 |

Le colonne dei tempi aggregano ciascuna versione separatamente. La riduzione è la mediana delle percentuali calcolate a coppie sullo stesso caso. I 28 ponti Arachne migliorano del 10,19% in mediana e i 28 Classic dello 0,42%. Sul tubo lungo il tempo scende da 52,711 a 33,273 ms. I maggiori aumenti nelle tre serie riguardano il labbro Classic a 150° (da 1,952 a 2,171 ms), la colonna scanalata (da 213,453 a 231,667 ms) e la cornice quadrata da 0,50 mm a 0° (da 1,241 a 1,268 ms).

Abbiamo ripetuto i tre casi più lenti rispetto alla versione precedente per 31 coppie alternate sulla stessa CPU, con 18 lavori sul labbro, 24 sulla cornice e uno sulla colonna per misura. Le mediane passano da 1,723 a 1,669 ms sul labbro (−3,13%), da 1,043 a 1,048 ms sulla cornice (+0,41%) e da 211,984 a 213,241 ms sulla colonna (+0,59%). Nelle ultime due prove la nuova versione è più rapida in 14 coppie su 31. Il rallentamento dell’8,53% sulla colonna non si ripete nella stessa misura.

Fuori dal timer, lo script confronta il G-code integrale di **152 esportazioni** con la versione Rust precedente. Con uno e quattro thread coincidono tutti i byte, incluse estrusione e corse a vuoto, sui 56 ponti, sui dieci modelli con sei combinazioni di generatore e giunzione e sulle dodici cornici con tre modalità di giunzione. Il CSV riporta l’impronta SHA-256 delle esportazioni di riferimento concatenate per riga.

Il confronto con la CLI ufficiale 2.5.4 conferma i 56 ponti entro 0,1° per la direzione ed entro l’1% per XY ed E, con massimi rispettivamente di 0,00564° e 0,81%. Sulle otto geometrie centrate, la distanza dalla giunzione di riferimento resta entro 0,4 mm in 984/984 punti Arachne e 984/984 Classic. Nella serie separata delle 96 mensole, tutte le giunzioni dello strato 11 restano sostenute, 82 sono entro 0,4 mm e 90 sequenze di ruoli coincidono. Sui 14 confronti delle pareti, la nervatura sottile Arachne conserva 147,00 mm di percorso e la fessura Classic 142,00 mm di riempimento, come nel riferimento.

### Tempo complessivo della CLI sui 56 ponti

Una singola esecuzione per caso nel confronto di qualità dà mediane di 9,660 ms per la CLI Rust precedente, 10,802 ms per quella aggiornata e 297,292 ms per OrcaSlicer. I programmi caricano profili diversi e generano file diversi. Questi tempi includono l’avvio e le operazioni su disco e variano con il carico della macchina.

Per isolare la variazione fra le due versioni di Rust, abbiamo misurato nuovamente ciascun caso su due CPU logiche con due thread Rayon. Ogni versione ha eseguito due esportazioni di riscaldamento e dieci misurate, alternando l’ordine fra le versioni. Il timer parte prima di creare il processo e si ferma dopo la scrittura del G-code. Le mediane dei 56 tempi mediani passano da **7,614 a 7,401 ms**. La differenza mediana a parità di caso è −0,187 ms e la riduzione percentuale mediana è il **4,10%**. La versione aggiornata è più rapida in 40 casi su 56. Il beneficio osservato dipende dalla geometria e dal metodo di misura.

## Analisi dei preset ufficiali

L’[elenco delle priorità](options.md) raggruppa le opzioni che condividono una dipendenza del motore. Abbiamo esaminato anche la frequenza delle chiavi nei file JSON di macchina, filamento e processo del tag v2.5.4. Il campione comprende 1.941 preset macchina, 9.135 filamento e 3.799 processo, per un totale di **14.875 file**. Nessun file candidato è stato saltato. La misura conta una volta la chiave dichiarata in ciascun file, inclusi i preset di base. Non misura la frequenza di utilizzo da parte delle persone.

```sh
cargo build --release --examples --locked
target/release/examples/inspect --list-options > opzioni.tsv
python3 -B scripts/preset_frequency.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv frequenze.csv
python3 -B scripts/option_backlog.py > docs/options.md
```

Per ripetere l’analisi serve l’archivio dei sorgenti del tag con una directory radice e il percorso `resources/profiles/<produttore>/<tipo>/`. Il CSV separa le frequenze per tipo di preset. L'archivio usato ha SHA-256 `ad7cd914c98f879152ed85c90e36209cd922ee88c19f8bee56d98171e817290d`.

| Chiave inattiva | File | Dipendenza da affrontare |
|---|---:|---|
| `inherits` | 14.030 | Ricerca locale della base, precedenza dei valori e cicli |
| `compatible_printers` | 10.747 | Identità della macchina e liste esplicite |
| `filament_start_gcode` | 3.521 | Eventi di inizio ed eventuali movimenti personalizzati |
| `printer_variant` | 1.176 | Associazione fra profilo macchina e variante |
| `default_print_profile` | 1.155 | Risoluzione del profilo di processo |
| `compatible_printers_condition` | 1.116 | Espressioni sulle proprietà della macchina |
| `default_filament_colour` | 1.108 | Precedenza del colore scelto sulla proposta del profilo |
| `filename_format` | 999 | Segnaposto ammessi e validazione del nome |

## Dati del profilo e messaggi

Il gruppo [dati del profilo](../src/profile/details.rs) comprende **36 chiavi**. Il test estrae solo queste chiavi dai preset. Ne trova almeno una in 6.446 file per 18.874 occorrenze. Escludendo 392 voci con cardinalità diversa da uno nei campi per singolo utensile o variante, il lettore accetta tutte le **18.482 voci di 6.374 file**. La prova non include le altre opzioni né la risoluzione dei profili ereditati. Il colore duplicato in un’unica stringa nel preset Creality Sermoon D3 Pro viene normalizzato se i due codici coincidono. Le liste di modalità di essiccazione restano indipendenti dal numero di utensili, come in [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L11469). In 271 file la temperatura AMS ha più di un valore.

```sh
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/profile_info_benchmark.py /percorso/OrcaSlicer --csv dati.csv
python3 -B scripts/material_limits.py /percorso/OrcaSlicer-2.5.4 | rustfmt --edition 2024 --emit stdout | diff -u src/profile/limits.rs -
```

Sul cubo di dieci strati il [confronto](../scripts/profile_info_benchmark.py) passa `printer_model` e `filament_ids` mediante preset temporanei alla CLI ufficiale e gli altri 34 valori mediante parametri. Con il blocco attivo coincidono i 36 valori selezionati. Con `gcode_skip_config_block=1` entrambi i programmi omettono il blocco. Coincidono **720 messaggi** generati dalle due prove e, in una terza simulazione, altri dieci messaggi e due vettori di lunghezza diversa per l’essiccazione. Il confronto esclude gli altri campi del blocco completo di OrcaSlicer.

Le verifiche locali coprono anche le note multilinea, le chiavi private escluse dall’esportazione, gli indici errati, i colori e gli avvisi. Quando `nozzle_hrc` è zero si usano i valori del file `resources/info/nozzle_info.json` distribuito con OrcaSlicer. Ottone, acciaio inossidabile, acciaio temprato e carburo di tungsteno valgono rispettivamente 2, 20, 55 e 85 HRC. Una durezza ignota non produce un confronto. Le temperature consigliate derivano da [MaterialType.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/MaterialType.cpp). Gli avvisi non modificano le traiettorie e non certificano la sicurezza della macchina.

## Ordine dei percorsi e giunzione successiva

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/cantilever_benchmark.py /percorso/OrcaSlicer --baseline /percorso/precedente/inspect --csv mensole.csv
python3 -B scripts/cantilever_benchmark.py /percorso/OrcaSlicer --baseline /percorso/precedente/inspect --sweep --csv rotazioni.csv
```

La base Rust comprende l’ottimizzazione della visibilità e la numerazione delle righe. Per ogni mensola il [benchmark](../scripts/cantilever_benchmark.py) confronta la sequenza dei ruoli su tutti i 20 strati. All’undicesimo controlla l’appoggio della prima estrusione della parete esterna e la sua distanza dalla giunzione di OrcaSlicer. Le due serie condividono alcuni casi.

| Serie | Ordine prima | Ordine ora | Giunzione entro 0,4 mm | Appoggio | Viaggio totale prima → ora (mm) |
|---|---:|---:|---:|---:|---:|
| Sei angoli, quattro giunzioni, rilevamento attivo o spento, due generatori | 90/96 | 96/96 | 82/96 | 96/96 | 21.162,80 → 21.160,87 |
| Ogni 10°, giunzione allineata, rilevamento attivo, due generatori | 43/72 | 43/72 | 59/72 | 72/72 | 21.350,28 → 21.347,72 |

Nella prima serie si risolvono quattro casi a 180° con la giunzione più vicina e due casi Classic a 210° con la giunzione allineata. Nella seconda serie Classic guadagna 210° e 220° ma perde 190° e 200° agli strati 11 e 12. Nessuna variazione della lunghezza estrusa rispetto alla base alla precisione di 0,0001 mm. Lo scarto massimo della lunghezza dei ponti rispetto a OrcaSlicer è 0,0061%. Il confronto locale fra due ordini in Rust copre solo un sottoinsieme del pianificatore [ShortestPath.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/ShortestPath.cpp#L1429). La corrispondenza dei ruoli non implica che tutti i punti delle traiettorie coincidano.

### Controlli finali del lotto

La build di prova supera 646 test del motore e 62 del desktop. La compilazione di entrambi passa i controlli di formato e Clippy con gli avvisi trattati come errori. I confronti con OrcaSlicer 2.5.4 includono anche 14 casi di pareti Arachne o Classic ripetuti tre volte, 40 casi di cambio ruolo (869 eventi su 480 strati), 60 casi delle ventole (640 coppie di strati) e 56 ponti. Sui ponti gli scarti massimi sono 0,00564° per la direzione e 0,81% per percorso e filamento. Il controllo separato della numerazione copre 6.978 righe in otto simulazioni.

Sul lotto dei 56 ponti, la prima esecuzione per caso misura 9,16 ms per la CLI Rust precedente, 11,07 ms per la nuova e 281,03 ms per OrcaSlicer in mediana. Le CLI comprendono avvio e scrittura del file e hanno flussi di caricamento diversi. Per confrontare le due versioni Rust abbiamo alternato l’ordine su due CPU logiche con due thread Rayon, due esportazioni di riscaldamento e dieci misurate per versione e per caso. La tabella mostra la mediana delle differenze fra i tempi mediani dello stesso caso.

| Posizione degli eseguibili Rust | Variazione della nuova CLI per caso |
|---|---:|
| Base copiata, nuova nella directory di compilazione | +0,475 ms |
| Entrambi copiati nella stessa directory temporanea | −0,001 ms |
| Entrambi sotto `target/release/examples` | +0,424 ms |

Due serie su tre indicano un rallentamento. Le prove non isolano la causa né la parte del tempo dovuta al motore di slicing. Serve una misura interna delle fasi di calcolo prima di attribuire la variazione a una modifica specifica.

## Libreria locale di preset

Il [risolutore](../src/profile/presets.rs) indicizza i preset per tipo e nome. Il caricamento della libreria avviene solo dai file indicati. Un riferimento si risolve per nome, anche se assomiglia a un percorso. Se manca un file di base o c’è un ciclo, la bozza precedente resta invariata. Il limite di espansione è di 64 livelli e 512 visite per preset. I profili di base con `instantiation=false` restano disponibili per l’ereditarietà e non compaiono fra le scelte del desktop.

Come in [PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L8042), il motore applica prima la base, poi le inclusioni nell’ordine dichiarato, infine le opzioni del profilo scelto. Per le inclusioni Rust usa i valori espliciti della catena. OrcaSlicer sottrae i valori uguali ai propri predefiniti. Non viene importato automaticamente il catalogo dei produttori. I profili con lo stesso nome e tipo provenienti da raccolte diverse vanno disambiguati prima del caricamento.

La selezione per `printer_model` e `printer_variant` richiede un solo risultato, oppure si indica il nome esatto. Le scelte esplicite del processo e del filamento hanno precedenza sui predefiniti della macchina. Il lettore risolve il colore e il piatto anche nel formato precedente. La scelta del piatto da sola lascia spento il riscaldamento. La temperatura di 0 °C per gli strati dopo il primo produce un avviso se la macchina dichiara il supporto per più piatti.

Per le impostazioni per variante, [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L10126) definisce quattro insiemi distinti. Il [generatore](../scripts/preset_columns.py) ne estrae le chiavi. Per ciascun preset si cerca la colonna del primo estrusore corrispondente al tipo di alimentazione e al volume dell’ugello. In assenza di una corrispondenza si usa la prima colonna disponibile per quell’estrusore. Le coppie normale/silenzioso rimangono unite. Le liste di essiccazione seguono invece il filamento. Il controllo di `filament_dev_value_count` verifica il numero di valori di un solo filamento e omette gli indici dal G-code. Restano esclusi la commutazione fra utensili, il cambio fisico del materiale e la gestione completa degli ugelli ibridi.

### Compatibilità e verifica con la CLI ufficiale

In [Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L902) una lista esplicita non vuota prevale sulla condizione. Un profilo macchina utente può corrispondere anche tramite la sua base diretta. Il motore conserva separatamente i vincoli del processo e quelli del filamento. Le incompatibilità generano avvisi. Le condizioni non interpretabili generano un avviso specifico e la relativa chiave è segnalata fra quelle inattive. Il [valutatore](../src/profile/presets/condition.rs) supporta un sottoinsieme delle espressioni booleane e usa `regex-lite` per confrontare l'intera stringa. Nessuna macro generica viene eseguita.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/preset_columns.py /percorso/OrcaSlicer-2.5.4 | diff -u src/profile/presets/columns.rs -
python3 -B scripts/preset_benchmark.py /percorso/OrcaSlicer /percorso/OrcaSlicer-2.5.4.tar.gz --csv condizioni.csv
python3 -B scripts/preset_library_audit.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv importazioni.csv
```

Delle 1.116 occorrenze di `compatible_printers_condition` nell’archivio ufficiale, 965 sono vuote. I 151 valori non vuoti contengono 42 espressioni distinte. Il [benchmark](../scripts/preset_benchmark.py) confronta gli avvisi di Rust con la valutazione delle stesse espressioni in commenti di cambio strato di OrcaSlicer 2.5.4. Su 40 combinazioni di note della stampante, diametro e modalità multimateriale si ottengono **1.680 decisioni coincidenti su 1.680**. Ogni espressione dà almeno un risultato positivo. Un secondo confronto verifica 13 valori del blocco di configurazione e dieci messaggi della macchina. La prova misura le espressioni e i valori esportati. La selezione automatica del desktop di OrcaSlicer e le esclusioni per produttore restano fuori dal confronto.

### Importazione dei profili ufficiali

L’[analisi](../scripts/preset_library_audit.py) carica i documenti per produttore usando le basi comuni di OrcaFilamentLibrary. La selezione esclude i modelli macchina descrittivi e i profili di base non istanziabili. Ogni richiesta di prova seleziona un solo preset. Per una macchina si aggiungono anche gli eventuali profili predefiniti. Per i processi e i materiali isolati si usano i parametri iniziali del simulatore, compreso l’ugello da 0,4 mm. Il controllo è limitato a risoluzione e applicazione del profilo, senza mesh.

| Tipo | Selezionati | Accettati | Respinti | Accettati con avvisi sui preset | Accettati con chiavi inattive |
|---|---:|---:|---:|---:|---:|
| Macchina | 1.201 | 737 | 464 | 127 | 737 |
| Processo | 3.281 | 2.839 | 442 | 163 | 2.824 |
| Filamento | 7.730 | 7.557 | 173 | 0 | 7.557 |
| Totale | 12.212 | 11.133 | 1.079 | 290 | 11.118 |

La prima implementazione del lettore accettava 7.376 richieste. La selezione delle colonne e le conversioni dei formati precedenti portano il totale a **11.133 (91,16%)**. Le ultime due colonne si sovrappongono. Fra le chiavi inattive possono rientrare anche metadati del catalogo. Il risultato non indica la percentuale di parità nel G-code. I primi errori più frequenti sono larghezza del ponte incompatibile con l’altezza dello strato (254), più diametri ugello (112), più valori di accelerazione ponte senza variante applicabile (95) e processo predefinito assente (72). Alcuni profili di processo richiedono un ugello diverso per superare la convalida.

### Regressioni

Il motore supera 657 test e il desktop 63. Clippy non riporta avvisi con tutti i target. Il confronto con la build precedente sul cubo produce file identici per tutti i 67 esempi JSON preesistenti. La CLI ufficiale conferma 40 sequenze di cambio ruolo su 40, 14 casi di pareti nei limiti del benchmark e 56 ponti entro 0,1° per la direzione e l’1% per lunghezza e consumo. Passano anche i confronti sui 36 dati del profilo e sui due vettori di essiccazione.

Sui 56 ponti, la prima esecuzione per caso durante la verifica di qualità misura 10,098 ms per la CLI Rust precedente, 11,446 ms per quella nuova e 315,698 ms per OrcaSlicer in mediana. Un controllo separato, dopo le compilazioni, alterna i due eseguibili Rust nella stessa directory su due CPU logiche, con due esecuzioni di riscaldamento e dieci misurate per versione e per caso. La nuova CLI risulta più rapida in 44 casi e la differenza mediana a coppie è di −0,452 ms. La variabilità fra i metodi di misura impedisce di attribuire al lettore un guadagno stabile di prestazioni.

## Esportazione e durata

Il gruppo copre nove chiavi di OrcaSlicer 2.5.4. Ho confrontato la [costruzione del nome](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L5747), le [statistiche](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L5920), il [tempo in forma breve](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Utils.hpp#L578), il [calcolo del tempo di movimento](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L5507), la [velocità agli angoli](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L8068) e gli [eventi del secondo strato](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L6916).

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
RAYON_NUM_THREADS=2 python3 -B scripts/export_benchmark.py /percorso/OrcaSlicer --archive /percorso/OrcaSlicer-2.5.4.tar.gz --output risultati
```

[Lo script](../scripts/export_benchmark.py) legge 14.875 preset dall'archivio sorgente. Per ogni formato distinto usa il cubo e dati di prova con un solo piatto e un filamento. Verifica la creazione di un file di simulazione e il rifiuto della sovrascrittura. Per le pause richiede un solo evento allo strato 3.

| Campo esplicito | Varianti accettate | Preset corrispondenti | Casi esclusi |
|---|---:|---:|---|
| `filename_format` | 57/58 | 969/999 | Un formato per cinque filamenti |
| `machine_pause_gcode` non vuoto | 16/18 | 500/503 | Due G5 e uno script con movimenti relativi e assoluti |

Il file `formats.csv` misura l'accettazione dei modelli di nome e degli script isolati. La CLI di OrcaSlicer esporta come `plate_1.gcode`. Non abbiamo verificato l'identità di tutti i nomi con la GUI. Per questa simulazione `plate_number` vale 01 e i nomi del piatto e del progetto sono vuoti. La data usa il fuso locale quando disponibile e UTC altrimenti. Le durate positive inferiori al secondo usano `0s` nel nome per evitare il carattere non portabile `<`.

### Tre confronti della durata

Il file `duration.csv` contiene 12 modelli, fra cui le nervature, le pareti sottili e le transizioni di larghezza. Si usano Arachne, un perimetro, strati da 0,2 mm, piatto da 200 × 200 mm, profilo Marlin 2 e due identificazioni macchina. Sei casi attivano i comandi Bambu Lab tramite un preset minimo. Ogni modello viene affettato due volte con OrcaSlicer, mantenendo gli stessi parametri di processo e sostituendo gli script nella seconda prova con commenti. Il riferimento temporale è `summary.time` di `plate_1.statistics.json`. Le colonne di errore nel CSV conservano il segno. La tabella usa gli errori percentuali assoluti.

| Confronto | Mediana | Massimo |
|---|---:|---:|
| [Stima Rust](../examples/estimate.rs) sui comandi prodotti da OrcaSlicer | 0,061% | 0,119% |
| Percorsi propri di ciascun motore, senza script di avvio e fine | 1,671% | 25,759% |
| Simulazione Rust rispetto a OrcaSlicer con i suoi script predefiniti | 21,800% | 48,866% |

Sul cubo i tempi sono 76,210 s in Rust, 75,941 s in OrcaSlicer senza script e 79,980 s con gli script predefiniti. Su `thin-wall` i valori sono 12,944 s, 12,907 s e 16,966 s. Sul caso peggiore `medium` diventano 6,430 s, 8,661 s e 12,575 s. Su una nervatura aperta Rust alterna il verso fra strati. In `rib` il riferimento torna spesso allo stesso estremo con una retrazione e un viaggio. La differenza sui pezzi brevi è accentuata dal sollevamento iniziale e dal ritorno a X zero dell'esportazione standard.

[Il pianificatore](../src/job/gcode/estimate.rs) usa il G-code finale prima della numerazione. Applica velocità, limiti per asse, accelerazioni, jerk o deviazione agli angoli di Marlin 2, archi e retrazioni esplicite. Due passaggi limitano la velocità raggiungibile in accelerazione e frenata. Il costo totale aggiunge alla materia prima il tempo in ore per `time_cost`. Il confronto usa 12 unità monetarie all'ora e prezzo del materiale nullo. Un test Rust separato verifica la somma con materiale a pagamento.

Su tutti i 12 casi lo script confronta la sequenza di M413, M1003, M976 e M400 P100 e controlla che M73 sia assente quando disabilitato o proceda da 0 a 100 senza regressioni. Il controllo riguarda i comandi selezionati. Le posizioni di tutti i messaggi intermedi possono differire. Il simulatore è limitato alla modalità normale, coordinate XYZ assolute, un filamento e un piatto. Non modella il tempo di riscaldamento, le attese manuali, le retrazioni interne del firmware o la dinamica completa di Klipper. Questi risultati confrontano stime software e non misurano il tempo su una stampante reale.

### Controlli di regressione e costo della stima

Con Rust 1.91.1, Linux x86_64 e build release, 67 profili precedenti sul cubo producono gli stessi byte della versione precedente. Il confronto della numerazione con il codice di OrcaSlicer controlla 6.978 righe in otto esportazioni. Passano i 14 casi di pareti Arachne e Classic, inclusi interstizi e larghezze variabili, i 56 casi di direzione dei ponti e i 40 casi di messaggi ai cambi di ruolo. I test automatizzati sono 669 nel motore e 64 nel desktop.

Per la durata della CLI ho alternato i tre eseguibili o profili su ciascuno dei 12 STL, con due thread Rayon, CPU 1 e 2, tre avvii di riscaldamento e 15 prove misurate per configurazione. Il costo include l'avvio del processo con stdout scartato. La mediana delle mediane per modello è 1,97 ms prima del gruppo, 1,86 ms ora e 2,05 ms con costo orario e avanzamento abilitati. La mediana degli aumenti calcolati per singolo modello con le opzioni attive è 0,074 ms. Sono casi piccoli e la variabilità tra esecuzioni è rilevante. Non si può dedurre un'accelerazione generale da questi tempi.

## Progetti e compatibilità

Questa verifica usa OrcaSlicer 2.5.4 per Linux, la sua libreria ufficiale e la versione release di RustSlicer. Il progetto di prova è un JSON piatto abbinato a preset locali. Il G-code Rust serve solo per la simulazione.

### Le 15 opzioni

| Impostazioni | Comportamento verificabile | Limiti |
|---|---|---|
| `preset_names`, `preset_name`, `upward_compatible_machine` | La lista moderna ha precedenza su quella storica separata da punti e virgola. Si può selezionare una macchina associata senza ambiguità oppure passare a un successore esplicito, anche tramite la sua variante utente diretta. | Niente scoperta in rete. Il cambio elimina le modifiche della vecchia macchina. |
| `different_settings_to_system` | Tre colonne per processo, filamento e macchina. L’importazione ammette anche le due colonne della CLI quando manca quella del materiale. L’editor marca le modifiche e l’aggiornamento riprende dalla libreria i valori conosciuti che non sono stati modificati. | Se la lista è vuota il progetto rimane invariato. Se il preset manca si cerca il suo genitore in `inherits_group`. |
| `filament_map_mode`, `filament_map`, `filament_self_index`, `physical_extruder_map`, `filament_nozzle_map`, `filament_volume_map` | `Auto For Flush`, `Auto For Match`, `Manual`, `Nozzle Manual`. Per ugelli ibridi la mappa di volume sceglie la colonna Standard (0) o High Flow (1). | Un filamento e un estrusore logico numerati da 1, con estrusore fisico e ugello numerati da 0. Mancano l’ottimizzazione delle associazioni multiple e i cambi reali. |
| `filament_printable`, `filament_extruder_compatibility` | La maschera di stampabilità verifica il bit dell’estrusore selezionato. I tre bit corrispondenti del campo di compatibilità distinguono incompatibilità, avviso critico e avviso. | La CLI riconosce Bambu Lab dal prefisso del modello o del nome macchina. Nel desktop anche l’assegnazione manuale a un estrusore escluso viene rifiutata. I livelli di compatibilità del dispositivo restano avvisi. |
| `filament_multi_colour`, `filament_colour_type` | Campione desktop a sfumatura (0) o a bande (1) per una bobina. Si usa il colore principale se manca l’elenco. | Fino a 64 colori. Nessuna miscelazione di filamenti. |
| `bed_temperature_formula` | Primo filamento o massimo, con calcoli separati per il primo strato e per i successivi. Le espressioni accedono alle temperature del piatto selezionato. | Con una sola bobina le due formule coincidono. Solo il test della funzione di selezione usa più coppie di temperature. |

I riferimenti principali sono [Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L1183), [PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L5730) e la [composizione nella CLI](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/OrcaSlicer.cpp#L3003). Le 750 associazioni tra chiavi e categorie sono estratte dal sorgente. Includono anche opzioni inattive, così l’aggiornamento può conservare modifiche a campi che il motore non interpreta ancora. Per stampabilità e valori esportati si vedano [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L102), [PartPlate.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PartPlate.cpp#L3703) e [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L8338).

### Confronto con la CLI

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
orca=/percorso/OrcaSlicer
archive=/percorso/OrcaSlicer-2.5.4.tar.gz
python3 -B scripts/preset_owners.py /percorso/OrcaSlicer-2.5.4 | diff -u src/profile/presets/project/owners.rs -
python3 -B scripts/project_benchmark.py "$orca" --csv project.csv
python3 -B scripts/preset_library_audit.py "$archive" --csv catalog.csv
python3 -B scripts/preset_benchmark.py "$orca" "$archive" --csv rules.csv
```

- Su un cubo di dieci strati si incrociano due modelli, due formule del piatto e quattro modalità di assegnazione. Nei 16 casi coincidono 3.080 messaggi, 192 controlli sui campi della configurazione finale, inclusa la loro assenza, e 32 comandi per il piatto a 67 e 52 °C. In modalità `Nozzle Manual` il riferimento può presentare vettori vuoti alle espressioni. Per `filament_map`, `filament_nozzle_map` e `filament_volume_map` in questa modalità si confronta soltanto la configurazione finale.
- Le 32 combinazioni di modello, modalità e maschera da 0 a 3 producono gli stessi 24 successi e 8 rifiuti. I rifiuti riguardano il modello Bambu Lab P1S con le maschere 0 e 2. Sei modifiche esplicite finiscono nelle stesse tre colonne in entrambi i programmi.
- Restano concordi 1.680 decisioni di compatibilità su 42 espressioni. Per i ruoli coincidono 869 eventi su 480 strati. Sui 56 casi di orientamento dei ponti lo scarto massimo è 0,00564° e la differenza massima di lunghezza è 0,81%. Nei 14 confronti delle pareti lo scarto massimo sul filamento riportato è 0,0036 mm sul caso `fin`.
- I 68 JSON di controllo producono G-code identico byte per byte alla versione Rust precedente. Su 12 piccoli modelli e due CPU, cinque serie di 15 misure per modello dopo tre riscaldamenti danno differenze mediane appaiate fra −0,083 e +0,014 ms. Sono tempi dell’intero processo CLI con entrambi i binari nella stessa cartella. Una prima prova con i binari in cartelle diverse dava +0,284 ms. La variabilità impedisce di concludere che il nuovo codice sia più veloce.

### Importazione dei preset

| Tipo | Selezionabili | Accettati prima | Accettati ora |
|---|---:|---:|---:|
| Stampante | 1.201 | 737 | 747 |
| Processo | 3.281 | 2.839 | 2.839 |
| Filamento | 7.730 | 7.557 | 7.657 |
| Totale | 12.212 | 11.133 | 11.243 |

Nessun preset già accettato è stato perso. Il lettore della libreria gestisce anche coppie di limiti macchina nel formato storico `"0,0"`, temperature decimali e percentuali per le ventole. Per le vecchie opzioni intere riprende la parte intera come [Config.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Config.hpp#L1116), con controllo della sintassi del suffisso. Il lettore dei profili modificati manualmente continua a richiedere i tipi previsti.

Questo controllo si ferma prima dello slicing. Fra gli accettati, 11.228 contengono almeno una chiave inattiva e 310 generano avvisi di preset. Dei 969 rifiuti, 254 riguardano lo spessore dei ponti, 138 il motivo della base dei supporti (95 `lightning`, 38 `honeycomb`, 5 `hollow`) e 27 i supporti `normal(manual)`. Si conta solo il primo errore di ciascun profilo.

## Miniature e disposizione

Per riprodurre le verifiche servono Python 3 con Pillow, g++ con C++17, il sorgente di OrcaSlicer 2.5.4, il relativo archivio e la CLI della stessa versione. Eseguire dalla radice del progetto.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
orca=/percorso/OrcaSlicer
archive=/percorso/OrcaSlicer-2.5.4.tar.gz
python3 -B scripts/preview_benchmark.py "$orca" /percorso/OrcaSlicer-2.5.4 --csv thumb.csv --archive "$archive"
```

**Posizione sul piatto.** [Arrange.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Arrange.cpp#L999) trasforma le frazioni di `best_object_pos` in un punto dell’area di disposizione. Si confronta il centro del rettangolo che racchiude la parete esterna del primo strato del cubo da 8 mm su un piatto da 200 × 200 mm, senza brim. Il margine di 1 mm del piatto è indipendente dall’espansione dell’inviluppo del corpo, di 1, 6 o 12 mm a seconda dei supporti. La prima implementazione applicava il margine dei supporti anche al piatto, con scarti fino a 11 mm. Tenendo separate le due distanze, i centri coincidono nei 42 casi alla precisione del G-code. La verifica riguarda 14 coppie di coordinate, senza supporti, con supporti normali e con supporti ad albero.

| Preferenza XY | Senza supporti | Normali | Ad albero |
|---|---:|---:|---:|
| 0% e 100% | 6 / 194 mm | 11 / 189 mm | 17 / 183 mm |
| 25% e 75% | 50,5 / 149,5 mm | 50,5 / 149,5 mm | 50,5 / 149,5 mm |
| 50% e 50% | 100 / 100 mm | 100 / 100 mm | 100 / 100 mm |

La simulazione mantiene orientamento e ordine di visita. Se il controllo del corpo nella posizione preferita fallisce, riprova al centro. La verifica finale dei percorsi resta attiva. Non ricerca una posizione libera fra altri pezzi e zone escluse. Piatti irregolari, skirt, brim e riduzioni di margine su piatti piccoli richiedono altre prove.

**Immagini.** Il [renderer Rust](../src/job/gcode/preview/raster.rs) proietta la mesh orientata, usa un buffer di profondità per la visibilità e campiona quattro punti per pixel fino a 320 pixel sul lato maggiore. L’illuminazione è locale. La CLI di riferimento eseguita qui non fornisce la funzione di rendering richiesta da [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4345). Il confronto separa la codifica dei pixel dalla scelta della vista.

- Lo [script](../scripts/preview_benchmark.py) compila gli encoder BTT TFT e ColPic di [Thumbnails.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/Thumbnails.cpp#L139) con un adattatore che riceve gli stessi pixel RGBA dell’anteprima PNG. La copia finale dell’adattatore BTT è limitata alla lunghezza effettiva della stringa, con tre byte aggiuntivi per riga oltre ai pixel. I payload sono identici byte per byte per entrambi i formati sui modelli `cube`, `bracket`, `hole` e `cylinder` a 48 × 48, 144 × 96 e 300 × 300. La prova non copre il ridimensionamento ColPic oltre 512 pixel o l’eventuale colore di sfondo esplicito.
- Per PNG, JPG e QOI si controllano la struttura dei blocchi, la lunghezza dichiarata, la divisione in righe da 78 caratteri e le dimensioni. Il test Rust rilegge tutti e tre i formati. JPG usa qualità 85. Si vedano [le convenzioni di esportazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/Thumbnails.hpp#L46). Il confronto non misura la somiglianza visiva con il desktop di OrcaSlicer.
- Le simulazioni senza una lista esplicita di miniature conservano l’uscita precedente. Il valore predefinito [in OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L8619) è 48 × 48 e 300 × 300 in PNG. Con un profilo Bambu Lab e blocco di configurazione attivo si omettono le immagini nel testo. Si conserva sempre l’avviso di simulazione in testa, anche per BTT TFT. Le dimensioni in Rust sono intere. La rasterizzazione ha un limite cumulativo di 128 milioni di campioni nei rettangoli dei triangoli.

**Pacchetto.** [Il salvataggio con `use_3mf`](../src/job/gcode/preview/bundle.rs) genera una nuova mesh del corpo orientato e compensato e incorpora la simulazione. La verifica confronta un archivio generato tramite `--export-3mf` da OrcaSlicer con quello Rust. Si controllano la leggibilità degli XML, il riferimento a `Metadata/plate_1.gcode`, la relazione del piatto e il checksum dei byte del G-code secondo [bbs_3mf.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Format/bbs_3mf.cpp#L6798). OrcaSlicer con `--info` rilegge il cubo Rust come corpo chiuso a 12 facce. I profili completi, le annotazioni modificabili e il trasferimento alla stampante restano fuori dal pacchetto della simulazione. Non sono state eseguite prove su dispositivi.

**Compatibilità e tempi.** Le 86 combinazioni esplicite delle quattro nuove chiavi in 431 preset ufficiali vengono lette senza errori quando isolate dalle altre opzioni. Sul catalogo intero restano accettati gli stessi 11.243 preset. Il G-code di 69 profili di controllo rimane identico. Due CPU, 12 piccoli modelli e 15 esecuzioni per modello dopo tre di riscaldamento, alternando le configurazioni, danno mediane dei tempi CLI di 1,99 ms prima, 1,92 ms dopo e 8,48 ms con due PNG da 48 e 300 pixel. La mediana delle differenze appaiate dovute alle miniature è +6,46 ms. La misura include l’avvio del programma e la scrittura su uscita scartata. Lo scarto a miniature disattivate è troppo piccolo per concludere che le prestazioni siano migliorate.

## Analisi degli script

`python3 -B scripts/script_frequency.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv actions.csv` esamina le dichiarazioni dei preset senza espandere ereditarietà o espressioni. Ogni riga è contata per preset. Dopo aver escluso i commenti, si cercano parentesi graffe o quadre, prefissi G0–G3, G28 o G29 e comandi M104, M109, M140 o M190. È una stima testuale della complessità. Un preset può rientrare in più colonne.

| Chiave | Dichiarazioni | Vuote o soli commenti | Con espressioni possibili | Movimento o homing | Temperature |
|---|---:|---:|---:|---:|---:|
| `file_start_gcode` | 38 | 38 | 0 | 0 | 0 |
| `filament_end_gcode` | 2.041 | 1.997 | 5 | 5 | 0 |
| `filament_start_gcode` | 3.521 | 2.369 | 1.071 | 15 | 479 |
| `time_lapse_gcode` | 179 | 105 | 25 | 17 | 0 |
| `machine_end_gcode` | 614 | 18 | 232 | 454 | 430 |
| `machine_start_gcode` | 720 | 16 | 666 | 553 | 556 |

La lettura testuale serve a scegliere le priorità. Per misurare la compatibilità con il sottoinsieme implementato si usa il lettore Rust come descritto nella sezione seguente.

## Script di avvio e acquisizione

[Il confronto](../scripts/lifecycle_benchmark.py) usa la CLI di OrcaSlicer 2.5.4 per Linux sul cubo da 10 strati, un solo utensile e nessuna torre. Per ogni macchina si carica un profilo minimo con il nome del modello. I messaggi M117 espongono i valori calcolati dagli interpreti. La verifica richiede la stessa sequenza e gli stessi valori, ignorando commenti e spazi ai bordi delle righe.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/lifecycle_benchmark.py /percorso/OrcaSlicer --archive /percorso/OrcaSlicer-2.5.4.tar.gz --csv events.csv
```

| Prova | Casi coincidenti | Dati confrontati |
|---|---:|---|
| Acquisizione e controllo della testina | 32/32 | Due modelli (generico e Bambu Lab P1S), i3/CoreXY, punto più lontano attivo o spento, controllo attivo o spento, modalità tradizionale o fluida. Un poligono attraversa il contorno, l’altro è interamente interno. Ordine dei messaggi, indici, quote, stato del punto più lontano e del controllo |
| Temperature | 8/8 | Stessi due modelli, avvio senza temperature esplicite, con solo ugello, solo piatto o entrambi. Messaggi e comandi di temperatura, compresi i cambi successivi |
| Filtrazione e pressure advance | 12/12 | Filtrazione accesa o spenta con velocità 0, 51 e 100%. Comandi fra i due messaggi di controllo, compresa la selezione del coefficiente per diametro ugello |

In totale coincidono 52 sequenze e 1.256 eventi selezionati. I test Rust verificano separatamente l’inserimento della foto durante l’estrusione, i limiti numerici, le condizioni, le statistiche e il rifiuto di un comando sconosciuto in un ramo inattivo. Il confronto non misura la distanza esatta dal vertice di scatto, i tempi di attesa, il G-code completo o la qualità di una fotografia.

Il riferimento per avvio e chiusura è [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4405). Il [valore di velocità della ventola](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4076) viene troncato dopo la conversione in scala 0–255. I [dati di intestazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L1399) usano le stime Rust per il movimento e il consumo. Il peso dipende dalla densità del profilo.

Per [la posizione della foto](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L6369) Rust cerca il vertice più lontano dall’origine sulle pareti esterne, poi su riempimento o supporti. Usa un estremo di estrusione a meno di 0,5 mm dal punto scelto. Un arco che lo comprende termina prima del messaggio. Su i3 si usa il passaggio al riempimento o la fine delle estrusioni. La modalità fluida esclude il punto più lontano. Mancano parcheggio, torre, ritrazioni specifiche e sincronizzazione con la fotocamera. Per [la zona della testina](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L3976) si considera il bordo esterno dell’unione fra rettangolo del modello e inviluppo convesso dei percorsi del primo strato. Contatti tangenti e sporgenze sottili possono differire.

### Lettura degli script ufficiali

Il file `events.presets.csv` riporta il risultato di `preset_check` per ciascuna chiave isolata. I conteggi includono dichiarazioni vuote e commenti. L’ultima colonna considera solo dichiarazioni accettate con almeno una riga diversa da commenti o spazi. La lettura non esegue i rami e non verifica i movimenti.

| Campo | Dichiarazioni | Accettate | Con istruzioni accettate |
|---|---:|---:|---:|
| `file_start_gcode` | 38 | 38 | 0 |
| `machine_start_gcode` | 720 | 16 | 0 |
| `filament_start_gcode` | 3.521 | 3.395 | 1.043 |
| `filament_end_gcode` | 2.041 | 2.030 | 33 |
| `machine_end_gcode` | 614 | 18 | 0 |
| `time_lapse_gcode` | 179 | 154 | 49 |
| `wrapping_detection_gcode` | 34 | 29 | 0 |

Le cinque opzioni associate sono accettate in tutte le 439 dichiarazioni. Gli script macchina reali con movimenti, cambio di modalità o macro di firmware restano inattivi per intero. I comandi termici sono confrontati con profili mirati. Anche i cinque script non vuoti per il controllo della testina richiedono funzioni ancora mancanti.

La verifica con ereditarietà conferma gli stessi 11.243 preset accettati su 12.212 selezionabili. In 8.608 preset diminuisce il numero di chiavi inattive, per un totale di 16.535 occorrenze in meno. I 70 esempi precedenti che si possono applicare direttamente al cubo generano lo stesso G-code byte per byte.

### Costo degli script

Su Linux x86-64 con due CPU e due thread Rayon, 12 modelli, tre avvii di riscaldamento e 15 prove per modello in ordine ruotato, la mediana delle mediane CLI è di 1,97 ms nella versione precedente, 1,89 ms in quella corrente senza profilo e 2,26 ms con [l’esempio completo](../examples/lifecycle.json). La mediana delle differenze per modello è di +0,37 ms con il profilo. Il dato comprende avvio del processo, lettura JSON, temperature, statistiche e G-code. Le oscillazioni fra processi brevi impediscono di attribuire il piccolo scarto fra versioni a un miglioramento del motore.

Le serie precedenti confermano 38/38 sequenze termiche con 408 comandi di riferimento, 40/40 sequenze di cambio ruolo, 56/56 direzioni dei ponti entro 0,1° e 1.680/1.680 decisioni di compatibilità dei preset. Nei 14 casi delle pareti la maggiore differenza di larghezza media riportata a quattro decimali è di 0,0001 mm sulla pinna.

## Motivi della base dei supporti

[Il confronto](../scripts/support_base_benchmark.py) usa OrcaSlicer 2.5.4 per Linux e la CLI Rust in release. Confronta la quota di ogni strato, la presenza distinta di base e interfaccia, la lunghezza XY dei tratti estrusi e la quantità di filamento per ruolo. La quantità della base comprende il primo strato. Le differenze percentuali riportate sotto sono in valore assoluto, rispetto al filamento del riferimento. La modalità `--strict` richiede gli stessi strati per ciascun ruolo e limita al 5% lo scarto totale della base normale. I percorsi ad albero sono misurati separatamente.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/support_base_benchmark.py /percorso/OrcaSlicer --strict --csv base.csv
python3 -B scripts/support_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/tree_benchmark.py /percorso/OrcaSlicer
python3 -B scripts/raft_benchmark.py /percorso/OrcaSlicer
```

La serie principale usa i sei valori di `support_base_pattern` con i due stili normali su `arch-0`, gli alberi organici, snelli e robusti su `tall-arch` e quelli ibridi su `shelf`. Si aggiungono sei casi di nido d’ape a 30° e 90° su `arch-0`, `arch-30` e `cantilever`, e quattro su `shelf` con nido d’ape o Lightning e spazi liberi di 1 e 4 mm. In entrambi i programmi si sincronizzano gli strati da 0,2 mm e si usa una larghezza di 0,4 mm. I tempi CSV comprendono avvio, elaborazione ed esportazione, inclusi i costi della CLI ufficiale. Una sola esecuzione per caso durante le verifiche di compilazione non consente una stima affidabile delle prestazioni relative.

In tutti i 46 confronti coincidono gli insiemi di strati della base e dell’interfaccia. I valori nella tabella sono percentuali sul consumo di filamento. Le mediane tengono conto di tutti gli scenari, comprese le sostituzioni di motivo.

| Stile | Casi | Mediana base | Massimo base | Massimo interfaccia |
|---|---:|---:|---:|---:|
| Aderente | 12 | 0,14% | 0,67% | 0,47% |
| Griglia | 6 | 0,09% | 0,09% | <0,01% |
| Organico | 6 | 4,32% | 7,06% | <0,01% |
| Snello | 6 | 7,83% | 9,84% | 6,98% |
| Robusto | 6 | 9,91% | 11,53% | 7,08% |
| Ibrido | 10 | 1,03% | 10,51% | 1,23% |
| Tutti | 46 | 1,00% | 11,53% | 7,08% |

La mediana delle interfacce è 0,23%. Le basi entro il 10% sono 42 su 46. Su `tall-arch` con alberi robusti il riferimento usa meno materiale di Rust per il rettilineo (+10,53% in Rust), la griglia alternata (+11,53%) e il nido d’ape (+10,61%). Su `shelf` con nido d’ape a 1 mm Rust deposita il 10,51% in meno. Le misure aggregate non dimostrano l’uguaglianza dei tratti né la resistenza fisica dei supporti.

Sul nido d’ape aderente dell’arco, dopo il piede si misurano 64,58 mm di percorso per strato in entrambi i programmi. Sulla mensola ibrida, l’espansione della colonna e il rinforzo della prima interfaccia portano lo scarto sul totale del filamento di contatto dal 26,87% della prima prova all’1,23%. I test Rust verificano separatamente passo, direzione, distanze, continuità in Z delle celle, indipendenza dal motivo del modello, primo strato e base del raft.

### Ripetibilità e tempi dei supporti

Sui 71 esempi JSON precedenti applicabili direttamente al cubo il G-code resta identico byte per byte. Le serie separate sui supporti confermano 23 controlli sui normali, 13 sugli alberi e 25 sul raft. I casi diagnostici includono anche differenze maggiori, per esempio su `window` gli alberi occupano tre strati di base in Rust e otto in OrcaSlicer.

La prova di prestazioni alterna i due eseguibili Rust sullo stesso modello, con due CPU e due thread Rayon. Dopo il primo avvio, si prende la mediana di otto esportazioni CLI complete in ms. Si verifica anche il G-code con un solo thread. Nei 24 casi attuali i byte coincidono fra le esecuzioni e fra uno e due thread. Con il motivo predefinito il solo caso che cambia rispetto all’eseguibile precedente è la mensola ibrida.

| Modello e stile | Precedente | Predefinito | Cavo | Nido d’ape | Lightning |
|---|---:|---:|---:|---:|---:|
| Arco aderente | 12,38 | 7,97 | 11,27 | 9,40 | 8,28 |
| Arco a 30°, griglia | 9,87 | 9,61 | 17,32 | 19,34 | 9,72 |
| Mensola ibrida | 8,20 | 10,51 | 11,99 | 11,53 | 9,69 |
| Arco alto, snello | 92,33 | 102,31 | 90,07 | 155,81 | 140,77 |
| Arco alto, robusto | 85,88 | 93,03 | 88,95 | 185,07 | 142,47 |
| Arco alto, organico | 67,68 | 72,88 | 58,90 | 72,68 | 73,41 |

I tempi risentono dell’avvio del processo e delle oscillazioni del sistema, visibili anche in casi che producono lo stesso percorso. Sull’arco alto il nido d’ape con alberi robusti costa circa il doppio rispetto alla base predefinita. Il profilo Lightning sugli organici usa il rettilineo.

### Abbinamento dei preset di processo

```sh
python3 -B scripts/preset_library_audit.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv catalog.csv
python3 -B scripts/preset_pair_audit.py /percorso/OrcaSlicer-2.5.4.tar.gz catalog.csv --csv pairs.csv
```

Con i nuovi motivi passano 11.379 preset su 12.212 selezionabili. Prima ne passavano 11.243. Restano invariati tutti i successi precedenti. Dei 138 rifiuti sul motivo di base vengono recuperati 95 `lightning`, 36 `honeycomb` e 5 `hollow`. Gli altri due profili a nido d’ape mostrano ora una larghezza del ponte insufficiente. I totali sono 763/1.201 stampanti, 2.959/3.281 processi e 7.657/7.730 filamenti.

[La seconda prova](../scripts/preset_pair_audit.py) riguarda solo i 322 processi rifiutati singolarmente. Legge la prima lista `compatible_printers` lungo la catena di ereditarietà e riprova ogni processo con le stampanti selezionabili del produttore che vi compaiono. Il motore mantiene la convalida geometrica e gli avvisi. Sono accettate 278 delle 519 coppie. Per 181 processi esiste almeno una coppia accettata, per 158 almeno una senza avvisi di preset. Restano 141 processi senza una coppia valida. La lettura non esegue lo slicing e può conservare opzioni inattive.

Fra i 256 processi con larghezza del ponte insufficiente in isolamento, 165 passano con una macchina dichiarata compatibile. Per esempio, un profilo con strati da 0,42 mm e ugello previsto da 0,6 mm può fallire con l’ugello predefinito da 0,4 mm. Questo risultato dipende dalla selezione della stampante e si tiene separato dal totale dei profili singoli.

## Cataloghi dei produttori e ricerca

[PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L859) separa il catalogo locale dalle basi di `OrcaFilamentLibrary`. [Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L940) controlla prima le liste, compreso il genitore diretto delle stampanti utente, poi le condizioni se non c’è una lista. La ricerca Rust usa gli stessi controlli di applicazione della libreria. Le condizioni non valutabili restano visibili con un avviso. I conflitti dichiarati vengono esclusi dai suggerimenti, ma si possono ancora esaminare scegliendo manualmente i nomi.

Il [lettore](../src/profile/presets/vendor.rs) richiede esplicitamente il catalogo. Non visita cartelle arbitrarie, non scarica le risorse descritte da URL e rifiuta riferimenti esterni, collegamenti simbolici sotto la radice del catalogo, nomi o tipi discordanti e voci duplicate. I documenti sono limitati a 4 MiB ciascuno, 16.384 voci per catalogo e 128 MiB complessivi, inclusa la libreria comune. Una base condivisa continua a cercare i propri antenati nella libreria comune anche se il produttore ha una base omonima. La libreria rimane in memoria per la sessione. Il caricamento dei cataloghi e la ricerca avvengono in background nell’editor.

Per ripetere le verifiche usa la cartella `resources/profiles` del sorgente estratto e l’archivio della stessa versione. Compila gli esempi con `cargo build --release --examples --locked` e genera i modelli con `python3 -B scripts/fixtures.py fixtures`.

```sh
profiles=/percorso/OrcaSlicer-2.5.4/resources/profiles
archive=/percorso/OrcaSlicer-2.5.4.tar.gz
orca=/percorso/OrcaSlicer
python3 -B scripts/preset_library_audit.py "$archive" --csv catalog.csv
python3 -B scripts/preset_pair_audit.py "$archive" catalog.csv --csv pairs.csv
python3 -B scripts/preset_vendor_audit.py "$profiles" catalog.csv --csv vendors.csv
python3 -B scripts/preset_slice_audit.py "$profiles" vendors.csv --csv slices.csv
python3 -B scripts/preset_benchmark.py "$orca" "$archive" --csv rules.csv
python3 -B scripts/project_benchmark.py "$orca" --csv project.csv
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

### Verifica dei preset selezionabili

Sono stati letti i 72 cataloghi JSON di OrcaSlicer 2.5.4, compresa la libreria comune. La scansione dei file singoli e l’importazione tramite indice concordano sui 12.212 nomi selezionabili e sull’esito di ciascuna validazione. Non ci sono regressioni rispetto alla versione precedente. Il risultato misura la possibilità di applicare le opzioni riconosciute alla simulazione. Fra i preset accettati, 11.441 hanno almeno una chiave inattiva e 313 hanno avvisi sui preset.

| Categoria | Selezionabili | Accettati prima | Accettati ora |
|---|---:|---:|---:|
| Stampante | 1.201 | 763 | 835 |
| Processo | 3.281 | 2.959 | 2.959 |
| Filamento | 7.730 | 7.657 | 7.662 |
| Totale | 12.212 | 11.379 | 11.456 |

I 77 profili recuperati si suddividono secondo il primo errore precedente. L’altezza dell’estrusore vuota vale zero in 36 casi. In altri 16 la griglia ha tre coppie nulle e margine nullo o assente, interpretati come sondaggio disattivato. Altri 13 avevano percentuali sulle ventole di estrazione, 6 duplicavano il limite superiore di strato, 3 indicavano più preferenze di filamento e 3 usavano il suffisso `mm` per l’ancoraggio. Il lettore conserva tutte le preferenze e usa la prima per il singolo filamento salvo scelta esplicita. Le correzioni numeriche riguardano solo la libreria. I valori per ugelli fisici distinti restano separati. Il lettore gestisce anche la firma UTF-8 iniziale, presente per esempio in un processo BenFab.

### Verifica delle combinazioni

Dei 322 processi rifiutati da soli, 201 superano la validazione con almeno una macchina fra quelle indicate dal produttore. Le 519 coppie provate comprendono 309 successi. In 23 di questi successi il filamento predefinito è incompatibile. Con il filamento predefinito restano 286 suggerimenti senza avvisi per 178 processi.

La [ricerca](../src/profile/presets/search.rs) propone anche un’altra variante quando il filamento predefinito è incompatibile, a condizione che coincidano `filament_id` e `filament_type` e che la nuova combinazione superi i controlli senza avvisi. La scelta esplicita di un filamento esclude questa sostituzione. Questa regola locale limita le sostituzioni rispetto a OrcaSlicer, che in alcuni percorsi di selezione può usare il primo filamento compatibile visibile.

Con questa regola rientrano 15 combinazioni Qidi, 3 Artillery e 3 Creality. In totale la ricerca propone 307 abbinamenti per 199 processi diversi. La [prova di slicing](../scripts/preset_slice_audit.py) apre il catalogo con la CLI per ogni combinazione e centra il cubo da 8 × 8 × 2 mm. Tutti i 307 casi producono strati e movimenti di estrusione. Il tempo CLI nel CSV comprende l’avvio e la lettura del catalogo, con altre prove in esecuzione. Non è una misura del solo motore geometrico.

Restano due processi Flashforge Adventurer A5 da 0,42 e 0,56 mm. Il materiale predefinito non ammette la macchina e non ha una variante compatibile con lo stesso identificativo. Selezionando esplicitamente stampante e processo, la ricerca per filamento propone 22 alternative in ciascun caso. Con `Flashforge PLA Basic @FF Adventurer A5` si ottengono rispettivamente 6 e 4 strati. Queste due prove sono separate dai suggerimenti automatici di stampante.

La ricerca inversa è stata provata anche su 73 stampanti che riferiscono un processo predefinito assente dalla libreria. Per 32 macchine ci sono 188 alternative valide e senza avvisi. Il primo risultato di ciascuna delle 32 ricerche produce una simulazione sul cubo. I risultati abbinati non vengono sommati alle validazioni singole.

### Controlli contro OrcaSlicer 2.5.4

La verifica dei cataloghi usa i dati ufficiali e il validatore Rust. Per il confronto diretto con l’eseguibile di riferimento, [il test delle condizioni](../scripts/preset_benchmark.py) confronta 42 espressioni su 40 configurazioni. Coincidono 1.680 decisioni su 1.680, i 13 campi macchina e 10 messaggi di cambio strato. Il confronto sui progetti verifica 32 assegnazioni, di cui 8 rifiutate. I 14 casi Arachne e Classic superano le soglie del confronto delle pareti. Su 73 esempi di profilo applicati direttamente al cubo il G-code prodotto da Rust è identico byte per byte alla versione precedente.

Le prove non misurano il comportamento su hardware. La simulazione riguarda una sola macchina, un estrusore e un filamento per lavoro. Il confronto delle espressioni non copre le esclusioni per produttore, la scelta automatica di tutti i preset o il caricamento della cache `.opc`.

## Nomi storici e filamenti per funzione

Il confronto usa OrcaSlicer 2.5.4 per Linux. Le verifiche sui cataloghi confrontano i JSON pubblicati con il comportamento del lettore Rust. I test su assegnazioni, raffreddamento e opzioni storiche eseguono anche la CLI di OrcaSlicer. Tutto il G-code Rust è di simulazione.

### Recupero dei preset

[Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L3900) cerca il nome esatto prima di consultare i nomi precedenti. [PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L8180) ricava il nome storico togliendo il primo `@` se mancano sia l’alias sia i nomi precedenti. Il [lettore Rust](../src/profile/presets/history.rs) distingue le tre categorie. Legge anche le liste `renamed_from` con virgolette e separatori interni. Un nome attuale ha precedenza su una corrispondenza storica. Se due preset rivendicano lo stesso vecchio nome senza un nome esatto, la selezione restituisce un errore. I preset utente non ridefiniscono l’indice storico di sistema.

Il [controllo sui 72 cataloghi](../scripts/preset_history_audit.py) ricava dai manifesti 1.800 corrispondenze esplicite e 10.521 derivate. Per ciascuna confronta la risposta di `preset_check` con il nome vecchio e con quello attuale. Le 12.321 coppie concordano, comprese 397 che producono lo stesso errore. I test Rust coprono anche compatibilità, ereditarietà, ricerca inversa e aggiornamento di progetti.

Delle 73 stampanti con processo predefinito assente, sette Z-Bolt ritrovano il processo. Ora sono accettate S300, S400 e S600 con ugello da 0,4 mm. Le quattro Dual richiedono più ugelli. La scansione completa dà 838 stampanti, 2.959 processi e 7.662 filamenti accettati, in totale 11.459 su 12.212. Dei profili accettati, 361 hanno avvisi e 11.444 contengono ancora campi inattivi. Nessun profilo prima accettato è stato escluso. Il numero di campi inattivi scende in 826 stampanti, 2.943 processi e 3.960 filamenti, contando anche l’ereditarietà. Questi 7.729 profili comprendono valori predefiniti e opzioni equivalenti.

### Conversione delle opzioni

La [tabella di conversione](../src/profile/legacy.rs) segue [PrintConfigDef::handle_legacy](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L9769). Copre 26 nomi aggiuntivi, di cui 13 per i selettori del filamento. Le conversioni precedono la composizione dei preset e valgono anche per le colonne di `different_settings_to_system`. Prevale la grafia attuale in caso di doppia dichiarazione. Il catalogo conta ogni chiave attuale una volta sola.

Le altre 13 conversioni comprendono ordine delle pareti, direzione e ancoraggio del riempimento, supporti, parete superiore, flusso della base, raffreddamento, camera, miniature e timelapse. Nei 14.875 JSON originali, 1.043 file dichiarano almeno uno dei 13 nomi. Ci sono 499 occorrenze di `wall_infill_order`, 485 di `chamber_temperatures`, 87 di `rotate_solid_infill_direction`, sette di `thumbnail_size` e due di `sparse_infill_anchor`. Per queste ultime OrcaSlicer legge il prefisso numerico di `2,5` come 2. Il trattamento è circoscritto alla vecchia opzione di ancoraggio.

[Il confronto delle conversioni](../scripts/legacy_benchmark.py) carica otto profili nell’eseguibile OrcaSlicer e legge i valori attuali dalla configurazione esportata. Su 19 valori delle 13 chiavi, inclusi cinque ordini delle pareti, il simulatore Rust produce lo stesso G-code byte per byte con le opzioni precedenti e con quelle ricavate da OrcaSlicer. Il confronto verifica la conversione delle impostazioni. La geometria ha prove separate.

### Materiale richiesto e disponibile

La [normalizzazione di OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L10373) applica `extruder` ai sei selettori del modello omessi o impostati a zero. Il [simulatore](../src/profile/assignments.rs) distingue le due pareti, i riempimenti sparso e solido interno e le due superfici. I selettori del corpo dei supporti e dell’interfaccia sono separati. Per le vecchie opzioni del modello, il valore 1 diventa 0. Per i supporti e per le chiavi attuali resta 1.

I messaggi di cambio strato e la configurazione esportata conservano i valori configurati. Un indice superiore a 1 genera un avviso e il materiale effettivo è il primo. La preferenza `support_interface_not_for_body` è disponibile nei messaggi e nel profilo. Con un solo materiale il simulatore non può separare fisicamente corpo e interfaccia come in [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L7093). Non vengono emessi cambi utensile.

[Il confronto diretto](../scripts/assignment_benchmark.py) su 22 configurazioni verifica 220 messaggi e 47 campi esportati. Tutti concordano. Per le ventole verifica inoltre 18 combinazioni di valore e filtrazione attiva o disattiva. OrcaSlicer e Rust accettano i 12 casi con 0 o 100 e respingono i sei con 255 o 1.000. Restano quindi esclusi 24 profili Cubicon e due RH3D fuori dall’intervallo 0–100. Il messaggio Rust ora riporta chiave, valore e intervallo.

### Controlli di regressione

Su 73 profili di esempio il G-code Rust sul cubo coincide byte per byte con quello precedente. Le 307 combinazioni proposte per 199 processi superano la simulazione. Restano concordi 1.680 decisioni di compatibilità, 32 assegnazioni di progetto e 24 casi di raffreddamento.

I 14 casi per le pareti superano i controlli in tre ripetizioni. Sul modello sottile la larghezza media è 0,3829 mm in entrambi i programmi e la lunghezza è 306,80 contro 306,81 mm. Per il riempimento della fessura Classic si misurano 0,3429 mm e 142,00 mm in entrambi. Sulle geometrie centrate, le 984 giunzioni Arachne e le 984 Classic sono tutte entro 0,4 mm dalla posizione di riferimento. Gli scarti medi sono 0,017 mm e 0,000 mm alla precisione del report, invariati dal controllo precedente.

La mediana dei 14 tempi mediani per caso, con tre ripetizioni senza altre prove in parallelo, è circa 3,36 ms per Rust e 197,8 ms per OrcaSlicer. Il dato include avvio, lettura e scrittura della CLI su piccoli modelli di dieci strati. I due programmi caricano risorse differenti. Questa misura non isola il tempo degli algoritmi e non predice la prestazione su modelli grandi.

Dopo la compilazione degli esempi in release e la generazione delle geometrie con `scripts/fixtures.py`, imposta `profiles` alla directory `resources/profiles` della versione 2.5.4 e `orca` al suo eseguibile.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/preset_history_audit.py "$profiles" --csv history.csv
python3 -B scripts/assignment_benchmark.py "$orca" --csv assignment.csv
python3 -B scripts/legacy_benchmark.py "$orca" --csv legacy.csv
python3 -B scripts/cooling_benchmark.py "$orca" --strict
python3 -B scripts/seam_benchmark.py "$orca" --centered --strict
python3 -B scripts/wall_benchmark.py "$orca" --repeats 3
```

## Aree del piatto e ingombro della torre

Nella versione 2.5.4 le 16 opzioni di questo gruppo compaiono 4.698 volte in 1.643 dei 14.875 profili JSON esaminati. Il conteggio comprende 11 opzioni per la torre, quattro per le distanze della testa e una per il rilevamento degli avvolgimenti. Il trattamento dei contorni complessi estende una chiave già riconosciuta.

### Poligoni e posizionamento

[PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L13998) riceve i contorni di `bed_exclude_area` come un percorso unico. Alcune macchine lo usano per rappresentare una cornice o più aree separate. Il [lettore Rust](../src/bed.rs) elimina i duplicati consecutivi, verifica il contorno e per i percorsi che ripassano da un vertice applica la regola di riempimento non nullo. I tratti di collegamento percorsi in entrambi i versi si annullano. Le intersezioni proprie, i risultati vuoti e le aree degeneri rimangono errori. I controlli delle facce e dei cordoni, la griglia, il ritaglio di brim e raft, la verifica degli archi e il sondaggio usano la stessa geometria. Il contorno rosso comprende gli anelli interni.

[PartPlate.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PartPlate.cpp#L7784) riserva `wrapping_exclude_area` durante la disposizione. [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L1593) verifica anche l’intersezione con l’inviluppo convesso del modello. In Rust, a rilevamento attivo, la [disposizione automatica](../src/bed/arrange.rs) cerca la più vicina fra otto alternative attorno al rettangolo della zona, senza rotazione. Se non trova una posizione la CLI e l’app segnalano l’errore. Per un posizionamento manuale è ammesso il contatto al bordo. Una sovrapposizione con area positiva blocca lo slicing. La verifica considera un solo inviluppo convesso per l’intera mesh. Può essere conservativa con più corpi distanti.

Il [confronto a coordinate fisse](../scripts/bed_regions_benchmark.py) impiega le cinque geometrie dei preset da 0,4 mm di Anycubic Kobra 3, Kobra 3 Max, Qidi Q1 Pro, X-Plus 4 e X-Max 4. I 46 casi sulle zone escluse e i 16 sulla zona di rilevamento concordano con OrcaSlicer nelle modalità Classic e Arachne. Sono 30 accettazioni e 32 rifiuti. Nelle prove accettate coincidono ingombri delle pareti e quote Z alla precisione del report. Nelle serie precedenti passano 58 casi ordinari su 58 e 20 casi di raft e supporti su 20. Restano 6 su 10 nei casi limite. Per `notch-across` e `notch-tip` Rust continua a respingere il modello che attraversa la rientranza, con entrambi i generatori.

I 19 preset macchina prima respinti per queste geometrie superano la validazione e la simulazione del cubo centrato con i rispettivi preset predefiniti. Le validazioni singole passano da 11.459 a 11.478 su 12.212, senza perdite. I campi inattivi diminuiscono in 838 stampanti e 2.943 processi già accettati. La ricerca suggerisce 315 combinazioni per 207 processi respinti singolarmente. Tutte le combinazioni proposte generano percorsi sul cubo. Sono prove del simulatore, senza stampa su hardware.

### Stima preliminare della torre

Il [calcolo in Rust](../src/bed/tower.rs) segue [WipeTowerEstimate.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTowerEstimate.cpp#L42) per un solo filamento. Per attivare la stima occorre `enable_prime_tower` e almeno una fra modalità timelapse fluida e rilevamento degli avvolgimenti. In assenza di entrambe il flag effettivo viene azzerato nel lavoro. Il profilo modificabile conserva la scelta.

| Opzioni | Comportamento verificabile |
|---|---|
| `wipe_tower_type`, `wipe_tower_wall_type`, `prime_tower_width` | Profondità minima interpolata per altezza, profondità di 10 mm per il solo rilevamento Type 1, rettangolo, cono o ingombro quadrato delle nervature |
| `wipe_tower_rib_width`, `wipe_tower_extra_rib_length`, `wipe_tower_cone_angle` | Proiezione delle nervature e unione della base ellittica a 40 segmenti con il rettangolo Type 2 |
| `prime_tower_brim_width`, `wipe_tower_rotation_angle`, `wipe_tower_x`, `wipe_tower_y` | Bordo automatico o esplicito arrotondato al passo del primo strato, rotazione attorno all’origine locale e traslazione su un solo piatto |
| `extruder_clearance_radius`, `extruder_clearance_dist_to_rod`, `extruder_clearance_height_to_rod`, `extruder_clearance_height_to_lid` | Dislivello teorico massimo fra modello e torre in funzione della distanza dall’ugello e dalla testa e della fascia Y percorsa dalla barra |

Il dislivello segue la [regola della torre compatta](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L1216), con il rettangolo ruotato maggiorato del bordo e di due diametri dell’ugello. La distanza include la portata della spirale. Il valore è indicativo per una discesa ipotetica. Foto e rilevamento normalmente mantengono la torre alla quota del lavoro. L’app disegna l’impronta e segnala conflitti stimati. La simulazione non produce estrusioni della torre, non calcola la sequenza di spurgo e non verifica i movimenti fisici fra oggetti.

[Il confronto delle impostazioni](../scripts/tower_benchmark.py) verifica le 15 chiavi della torre e della testa su 30 combinazioni. Tutti i 450 valori esportati concordano con la CLI di riferimento. Le dimensioni nel CSV sono stime Rust. La verifica della geometria usa test Rust sulle formule, senza confronto diretto dei percorsi di spurgo.

### Bordo di adesione con ugello fine

Con il preset Kobra 3 da 0,2 mm e bordo di 5 mm, gli arrotondamenti ripetuti moltiplicavano i punti intermedi da 126 a 11.532 in otto iterazioni. La prima esecuzione ha superato il limite di 60 s del controllo. Il [generatore del bordo](../src/toolpath/adhesion/brim.rs) ora riduce i punti quasi allineati con tolleranza 0,00005 mm quando un anello supera 512 punti e conserva solo semplificazioni valide. Con due thread, cinque esecuzioni consecutive della CLI in release sul cubo hanno prodotto G-code identico, con mediana di 126,8 ms compreso il caricamento del catalogo. Il bordo misura 944,75 mm di percorso.

Passano 34 casi del [confronto di skirt e brim](../scripts/adhesion_benchmark.py), oltre a tre casi diagnostici separati. Nel nuovo caso `fine`, con impostazioni esplicite e ugello da 0,2 mm, il filamento per il bordo è 8,977 mm contro 8,965 mm, con scarto massimo fra lunghezza e consumo dello 0,13%. Su 73 esempi di profilo, 72 simulazioni coincidono byte per byte con la versione precedente. In `bed.json` cambia il campionamento delle curve del bordo. La lunghezza passa da 437,685436 a 437,685402 mm e il G-code dalla prima parete esterna in poi è identico.

Per ripetere le verifiche dopo la compilazione in release, imposta `orca` al percorso del programma di riferimento e `profiles` alla directory `resources/profiles` dei sorgenti v2.5.4.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/bed_regions_benchmark.py "$orca" "$profiles" --csv regions.csv
python3 -B scripts/tower_benchmark.py "$orca" --csv tower.csv
python3 -B scripts/bed_benchmark.py "$orca" --csv bed.csv
python3 -B scripts/bed_benchmark.py "$orca" --edges --csv edges.csv
python3 -B scripts/bed_benchmark.py "$orca" --foundations --csv foundations.csv
python3 -B scripts/adhesion_benchmark.py "$orca"
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

## Tempi e trasporto del filamento

Usare la CLI Linux di OrcaSlicer 2.5.4, la sorgente del tag e i binari Rust in release. Per ogni prova il cubo ha dieci strati. I file sono di simulazione.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/thermal_benchmark.py "$orca" --csv thermal.csv
python3 -B scripts/exchange_benchmark.py "$orca" --csv exchange.csv
python3 -B scripts/export_benchmark.py "$orca" --output results
python3 -B scripts/preset_frequency.py "$archive" --csv frequency.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv > options.md
```

Le 30 opzioni aggiunte compaiono direttamente in 2.687 file su 14.875. Dopo la risoluzione dei preset ereditati, 8.743 dei 11.478 preset già validi hanno meno chiavi inattive. Sono 848 macchine, 2.918 processi e 4.977 materiali. Le occorrenze inattive scendono di 34.723. Il totale dei preset accettati resta 11.478 su 12.212, senza perdite. Le 315 combinazioni già selezionate dalla ricerca sui cataloghi producono ancora il cubo. Gli export dei 73 profili di esempio sul cubo restano identici byte per byte alla versione precedente.

### Tempi di cambio

Il riferimento è [process_T](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L7584). Il [lettore Rust](../src/job/gcode/estimate/transitions.rs) conserva l'ultimo filamento di ogni testa. La prima selezione carica, la ripetizione della selezione attiva non costa nulla. Un cambio sullo stesso estrusore scarica e ricarica. Al ritorno su un'altra testa si paga il cambio fisico e si verifica se il filamento richiesto sia già presente. `M702 C` segnala che lo scaricamento è già avvenuto. `G4 S` usa secondi, anche frazionari, e ha precedenza su `P` in millisecondi.

| Prova | Risultato | Cosa si confronta |
|---|---:|---|
| Valori dei campi | 4/4 | Undici valori letti con segnaposto a ogni strato, inclusi valori predefiniti e limiti |
| Caricamento iniziale | 8/8 | Differenza di durata con 5 o 100 s, senza selezione, all'avvio, a ogni strato o in entrambe le posizioni |
| Cambi di materiale | 12/12 | Due e tre materiali alternativamente sullo stesso estrusore, in sei configurazioni termiche |
| Preriscaldamento | 24/24 | Conteggio per filamento, temperatura e anticipo al secondo, con e senza tempi macchina |

Le prove a due e tre materiali usano veri profili filamento e selezioni esplicite negli script di OrcaSlicer. Il programma di confronto verifica la mappa effettiva nell'export. Con 5 s di carico e 7 s di scarico si ottengono rispettivamente 245 e 365 s aggiuntivi, inclusi i 5 s iniziali. I 13 s di cambio testa non intervengono. Le due chiavi `machine_hotend_change_time` e `machine_prepare_compensation_time` restano dati di profilo e sono disponibili alle macro. Nel riferimento non producono una pausa autonoma in queste prove.

Il [preriscaldamento anticipato](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L1059) usa `ooze_prevention`, `preheat_time` e `preheat_steps`. Il rapporto distingue l'istante assoluto `at_s` dall'anticipo `lead_s` misurato a ritroso dal cursore dell'esportatore. Se più selezioni sono consecutive, il cursore resta all'ultimo movimento. Le prove confrontano le combinazioni dei valori riportati nei commenti M104, senza imporre la posizione esatta della riga. I test Rust verificano separatamente l'uso delle temperature iniziali, il valore di riposo esplicito, la variazione `standby_temperature_delta` e lo spegnimento all'ultimo uso.

Il ciclo termico `idle_cycle` stima, con `enable_pre_heating`, le finestre di inattività completa tra due utilizzi della stessa testa. Usa velocità di raffreddamento e riscaldamento positive, temperatura ambiente di 25 °C e obiettivo ridotto di `filament_preheat_temperature_delta`. Segue l'[intersezione delle due rampe](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L2409) e sceglie un istante sul percorso. Le due analisi termiche sono indipendenti. Le finestre parziali, i gruppi di ugelli dinamici, le eccezioni XL e X2D e la riscrittura del G-code restano fuori ambito. I casi a più teste sono verificati con sequenze Rust sintetiche.

### Trasporto e compressione

Il [piano di scambio](../src/job/gcode/estimate/transitions/exchange.rs) segue [WipeTower2.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTower2.cpp#L1195). Per un ugello condiviso, `filament_ramming_parameters` comincia con due moltiplicatori percentuali seguiti da campioni di flusso di 0,25 s. I punti di controllo dopo la barra verticale appartengono all'editor. Con più teste la durata è il rapporto fra volume e portata quando il profilo attiva la compressione. Per ogni coppia si calcolano una sola volta le fasi di trasporto. Il profilo uscente determina scarico, raffreddamento, stampaggio e attesa. Il nuovo profilo determina le tre velocità di carico.

Il [confronto della torre](../scripts/exchange_benchmark.py) assegna il filamento 2 alla parete esterna e il primo ai riempimenti. OrcaSlicer genera la torre in estrusione relativa. Si confrontano i dieci cambi completi di ciascuna configurazione, escludendo lo scarico terminale senza caricamento. Le 12 varianti comprendono da zero a venti cicli di raffreddamento, due prove con stampaggio, una curva breve, attese frazionarie, tubo e parcheggio modificati, variazioni di velocità e compressione disattivata.

- 120 cambi su 120 entro le soglie. Nei 1.860 passaggi, incluse le attese, la differenza massima sulla distanza E è inferiore a 0,0001 mm.
- Per la durata nominale dei passaggi, ricostruita dalle distanze e dagli avanzamenti stampati nel file, lo scarto massimo per cambio è di 0,004304 s. La soglia è 0,1 s. La somma esclude accelerazione, spostamenti di riposizionamento e la fase di compressione.
- La compressione predefinita vale 20,575 mm³. Lo scarto massimo sul volume ricostruito dal G-code è inferiore a 0,0003 mm³, con soglia 0,002 mm³.

Queste verifiche misurano il piano dell'asse E. Restano da generare la geometria XY della torre, i percorsi a più materiali, la gestione dello spurgo e le transizioni dei dispositivi. Le spinte di stampaggio fino a 5 mm sono aggregate perché la loro suddivisione dipende dallo spazio laterale. Il lettore assume una mappa statica e usa i limiti di movimento predefiniti aggiornati dalle istruzioni riconosciute nel file.

La prova indipendente sulle 12 geometrie di [esportazione e durata](#esportazione-e-durata) dà un errore assoluto mediano dello 0,061% sui movimenti dei file di riferimento, con massimo dello 0,119%. Confrontando i due lavori generati separatamente, l'errore mediano sale al 21,8% e il massimo al 48,866%. Senza gli script iniziali e finali del riferimento i due valori scendono all'1,671% e al 25,759%. Il confronto dei tempi aggiuntivi isola il costo dei cambi dalle differenze nei percorsi.

## Spurgo e retrazione al cambio

Il lettore riconosce 39 nuove chiavi. Compaiono direttamente in 3.421 file filamento, 590 macchina e 417 processo. Il [rapporto sui cambi](../README.md#matrice-di-spurgo) valuta configurazioni statiche e sequenze di selezione già presenti nel G-code. Le verifiche usano la CLI Linux di OrcaSlicer 2.5.4 e il cubo da dieci strati.

```sh
cargo build --locked --release --examples
orca=/percorso/OrcaSlicer
python3 -B scripts/flush_color_benchmark.py "$orca" --csv colors.csv
python3 -B scripts/purge_benchmark.py "$orca" --csv purge.csv
python3 -B scripts/thermal_benchmark.py "$orca" --csv thermal.csv
python3 -B scripts/exchange_benchmark.py "$orca" --csv exchange.csv
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

| Prova | Risultato | Criterio |
|---|---:|---|
| Matrici da colore | 1.578/1.578 celle | Stesso volume intero in mm³, diagonale compresa |
| Profili e macro | 10/10 | Identici 29 valori in ciascuno dei dieci strati |
| Validazione degli intervalli | 17/17 | Stesso esito di accettazione o rifiuto per il campo in prova |
| Torre di tipo 1 | 77/77 selezioni | 14 valori per selezione, scarto assoluto inferiore a 0,001 |
| Torre di tipo 2 | 77/77 selezioni | Stessa soglia, inclusa la selezione iniziale |
| Regressioni su tempi e trasporto | 48/48 e 120/120 | Stesse soglie del [confronto precedente](#tempi-e-trasporto-del-filamento) |
| Pareti | 14/14 casi | Soglie geometriche di [wall_benchmark.py](../scripts/wall_benchmark.py) |

Il [confronto colore](../scripts/flush_color_benchmark.py) legge la matrice originale da un commento per riga ripetuto a ogni strato. Verifica prima che le dieci copie siano uguali. Per ciascuna delle tre tabelle prova sedici configurazioni con colori di riferimento, varianti vicine, valori fuori tabella, trasparenze, materiale di supporto, volume dell'ugello e retrazione al taglio. Il [calcolo Rust](../src/job/gcode/estimate/transitions/purge/colors.rs) cerca il primo colore entro la soglia CIEDE2000 di 5. Per le coppie mancanti usa tinta, saturazione, valore e luminanza. La tabella standard aggiunge il volume residuo dell'ugello. Le altre due lo aggiungono soltanto nella stima fuori tabella. I casi trasparenti con alfa zero usano il bianco. Per il supporto valgono 230 mm³ in entrata e almeno 700 in uscita.

Le [tabelle originali AGPL-3.0 di OrcaSlicer 2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/tree/v2.5.4/resources/flush) sono riordinate in [flush.tsv](../src/job/gcode/estimate/transitions/purge/flush.tsv) mantenendo l'ordine della ricerca. Si possono rigenerare e verificare con il comando seguente.

```sh
python3 -B scripts/flush_tables.py /percorso/OrcaSlicer-2.5.4/resources | cmp - src/job/gcode/estimate/transitions/purge/flush.tsv
```

In [get_min_flush_volumes](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/Plater.cpp#L1252) l'assenza di `filament_long_retractions_when_cut` lascia disattivata la riduzione del volume, mentre `nil` usa il valore macchina. Con 60 mm³, 14 mm di retrazione abilitata e passaggio da nero a #545454 la tabella standard dà rispettivamente 296 e 262 mm³. La formula usa il diametro fisso di 1,75 mm. La conversione finale in millimetri di filamento usa il diametro effettivo in ingresso.

Il [confronto dei cambi](../scripts/purge_benchmark.py) usa due PLA e sette varianti per generatore. Rust ricostruisce la matrice dai colori e ne verifica entrambe le direzioni rispetto a OrcaSlicer. Il file esportato contiene nel blocco di configurazione anche valori arrotondati dopo l'applicazione del moltiplicatore. Il confronto usa i valori originali delle macro. Il test copre le selezioni, le retrazioni, la lunghezza totale, le due metà, le quattro porzioni, la portata e la temperatura. Lo scarto massimo fra le lunghezze riportate nei CSV è 0,00044 mm.

- [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L5480) e [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L11203) distinguono il moltiplicatore rapido del tipo 1 da quello ordinario del tipo 2. La riduzione per `grab_length` è 2,4 mm³ per mm. Per il primo tipo uno spurgo positivo ha un minimo di 100 mm³.
- I [test Rust](../tests/transitions.rs) verificano separatamente matrici per testa, memoria degli ugelli, slot virtuali, valori mancanti, preparazione e raffreddamento, minimi e stima di volume della torre. I confronti CLI su due filamenti condividono un ugello e non misurano il comportamento fisico di più teste.
- `wiping_volumes_extruders` e `deretract_speed_extruder_change` sono dati del profilo. Il simulatore non aggiunge movimenti per queste opzioni. La preparazione calcolata non aggiunge tempi al G-code analizzato. Mancano ancora la distribuzione dello spurgo, i percorsi XY della torre e la generazione dei cambi multimateriale.

### Impatto sulla libreria

Dei 12.212 preset selezionabili ne passano 11.464, di cui 843 macchine, 2.959 processi e 7.662 filamenti. Fra i preset validi in entrambe le versioni, 9.249 hanno meno campi inattivi. Le 14 macchine escluse rispetto alle 11.478 validazioni precedenti hanno una distanza al taglio fuori dai [limiti 10–18 mm](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L6182). Otto preset Anycubic usano 0 mm e sei Creality usano 28 o 30 mm. La CLI di riferimento rifiuta questi tre valori anche in preset macchina minimi. Il controllo riguarda il campo della macchina. Il valore specifico del filamento segue regole diverse.

Le combinazioni macchina e processo accettate sono 313 su 519. Con il materiale predefinito si completano 311 simulazioni su 311 per 203 processi distinti, quattro combinazioni in meno rispetto alla versione precedente. Per i 73 profili di esempio del controllo, l'output del cubo coincide byte per byte con la versione precedente.

## Piano della torre per più filamenti

Il [rapporto sulle selezioni](../README.md#piano-della-torre-per-più-filamenti) usa i cambi effettivi di un G-code di riferimento. Le 22 nuove chiavi e gli alias storici `wipe_tower_extruder` e `prime_tower_fillet_wall` sono disponibili anche nei profili. Le tre percentuali accettano valori numerici e stringhe con il simbolo di percentuale. Il blocco di configurazione conserva l'unità e le macro ricevono il numero.

```sh
cargo build --locked --release --examples
orca=/percorso/OrcaSlicer
python3 -B scripts/tower_plan_benchmark.py "$orca" --csv fullplan.csv
python3 -B scripts/tower_benchmark.py "$orca" --csv tower.csv
python3 -B scripts/tower_size_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv size.csv
```

Il [confronto CLI](../scripts/tower_plan_benchmark.py) sul cubo da dieci strati usa OrcaSlicer 2.5.4 per Linux. Le verifiche sui movimenti leggono direttamente il G-code di riferimento. Il confronto riguarda l'analisi di una sequenza nota. Non misura la capacità di generare la stessa sequenza a partire dalla mesh.

| Prova | Risultato | Criterio |
|---|---:|---|
| Macro | 4/4 | 22 campi identici per ciascuno dei dieci strati |
| Blocco di configurazione | 3/3 | 22 valori e unità identici per variante |
| Limiti di validazione | 20/20 | Stessa accettazione o stesso rifiuto della CLI |
| Movimenti di spurgo di tipo 2 | 70/70 | Scarto inferiore a 0,001 mm sulla larghezza, 0,002 mm sul passo e 1 mm/min sull'avanzamento iniziale. Stessa corrente iniziale e finale e stessa pre-estrusione |
| Altezza stampata della torre | 120/120 | Per entrambi i generatori, sei configurazioni e dieci strati. Zero per uno strato omesso. Scarto inferiore a 0,00001 mm |
| Griglia di tipo 2 | 21/21 | Stesso numero di intervalli e scarto inferiore a 0,002 mm sulla distanza fra le linee |
| Dimensioni di tipo 1 | 768/768 | Scarto massimo inferiore a 0,0000031 mm su larghezza, profondità e brim rispetto alle funzioni C++ |
| Torre a un filamento | 30/30 | 450 valori del profilo confrontati con la CLI, più presenza o assenza dell'anteprima |

### Geometria e strati

Per verificare le dimensioni prima dello slicing, [tower_size_benchmark.py](../scripts/tower_size_benchmark.py) controlla gli hash di `WipeTower.cpp` e `WipeTower.hpp` della versione 2.5.4 e compila le funzioni di stima originali con un compilatore C++17. Il programma temporaneo richiama le funzioni di profondità, nervature e brim con i dati del test. Le prove combinano due larghezze, due altezze di strato, quattro diametri di ugello, tre passi, due estensioni, una o due categorie di adesione, una o due teste e pareti rettangolari o nervate. Il confronto isola queste funzioni dal resto del processo di slicing.

- [Tipo 1](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTower.cpp#L1763). Il calcolo arrotonda le linee per eccesso e tiene conto di `prime_tower_infill_gap`. Se tutti i filamenti appartengono alla stessa categoria di adesione, sottrae il contributo di spurgo più piccolo. Per la torre nervata calcola la profondità una seconda volta dopo aver scelto la larghezza del corpo.
- [Tipo 2](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTowerEstimate.cpp#L203). La portata aggiuntiva aumenta il passo e riduce la lunghezza richiesta per unità di volume. L'effetto si annulla nella stima dell'ingombro. Con ugello condiviso e spurgo in torre, il rettangolo usa direttamente il volume stimato. La torre nervata usa anche il fattore di spaziatura.
- [Strati intermedi](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTower.cpp#L53). Il salto prevale sull'accorpamento. Il timelapse fluido e il rilevamento degli avvolgimenti disattivano entrambi. L'accorpamento preserva il primo strato e rispetta il limite dell'ugello ricevente. Quando il limite è zero vale il 75% del diametro. Nei test il primo, il secondo e il decimo strato cambiano filamento. Con un massimo di 0,6 mm le sette passate intermedie da 0,2 mm diventano tre passate da 0,6, 0,6 e 0,2 mm.

### Interfaccia e limiti

Nel [secondo generatore](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTower2.cpp#L1352) il campo `filament_tower_interface_purge_volume` rappresenta millimetri di filamento. Il rapporto moltiplica la lunghezza per l'area della sezione e riporta il volume aggiuntivo separatamente dal volume principale. Il valore di temperatura −1 seleziona il massimo consigliato. La pre-estrusione richiede sia distanza sia lunghezza positive. Il rapporto mostra la distanza richiesta, che il generatore XY può limitare alla larghezza disponibile.

Il piano distingue i candidati alla parete, le aperture di ingresso, le nervature arrotondate, l'area di stiratura e la struttura a profondità costante. Queste indicazioni descrivono i criteri del generatore. Mancano la costruzione dei poligoni, l'individuazione geometrica dei contatti per il tipo 1, i vincoli effettivi di accelerazione e flusso su ciascun movimento, il trasferimento dello spurgo su altri percorsi e l'emissione dei cambi in Rust. La stima del dislivello in anteprima resta limitata al caso a un solo filamento.

Le opzioni aggiunte compaiono in 974 file processo, 297 filamento e 174 macchina. Sui 12.212 preset selezionabili restano validi gli stessi 11.464, con meno campi inattivi in 6.441 di questi. Le 311 combinazioni per 203 processi completano la simulazione. Tutti i 73 profili di controllo producono lo stesso output sul cubo rispetto alla versione precedente. Passano anche i 14 confronti sulle pareti e le verifiche di regressione su colori, spurgo, tempi e trasporto.

## Ordine dei filamenti e destinazione dello spurgo

Il [piano dei materiali](../README.md#ordine-dei-filamenti-e-destinazione-dello-spurgo) prevede le selezioni a partire dai percorsi di RustSlicer. Il confronto esegue separatamente OrcaSlicer 2.5.4 per Linux sullo stesso cubo. Un secondo test chiama direttamente le funzioni della versione C++ con matrici asimmetriche.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/material_plan_benchmark.py /percorso/OrcaSlicer --csv order.csv
python3 -B scripts/filament_solver_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv solver.csv
```

| Prova | Risultato | Criterio |
|---|---:|---|
| Ordine delle due funzioni di stampa | 110/110 | 11 configurazioni per 10 strati. Parete esterna sul secondo filamento, superfici e riempimento solido sul primo |
| Script e comandi T | 22/22 | Sequenze complete delle chiamate e degli indici T nel G-code della CLI rispetto alle selezioni del piano |
| Profili | 17/17 | Una macro con 14 campi su dieci strati, 14 verifiche nel blocco di configurazione e due rifiuti per valori fuori intervallo |
| Selezioni durante lo spurgo | 4/4 | Controllo, oggetto dedicato, riempimento riassegnabile con una o due pareti |
| Spurgo esterno | 42/42 | Scarto massimo 0,00106 mm³ per selezione rispetto a `flush_length` moltiplicato per la sezione del filamento da 1,75 mm. Tolleranza di 0,003 mm³ |
| Algoritmo di ordinamento | 264/264 | Stesso vettore ordinato del C++ per un gruppo di ugelli, con matrici a costo nullo, pareggi e costi variabili |

### Ordine e costi

Sul cubo con due materiali l’ordine automatico produce dieci cambi dopo la selezione iniziale. Il ciclo crescente ne produce 18 e quello inverso 19. Il vincolo `[3,7,2,1]` ne produce 14. Con il cambio manuale, la prima selezione rimane nel piano e salta lo script. Le opzioni `first_layer_sequence_choice` e `other_layers_sequence_choice` descrivono la scelta nell’editor. Il calcolo usa le liste effettive. Una lista incompleta non elimina i percorsi rimanenti. Un numero di gruppi incompatibile con la lunghezza della lista viene segnalato da `ignored_invalid_ranges`.

[Il confronto C++](../scripts/filament_solver_benchmark.py) verifica l’hash di [ToolOrderUtils.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrderUtils.cpp#L797) e compila le funzioni interessate con C++17. Il campione deterministico usa 24 casi per ciascuna dimensione di 1, 2, 3, 4, 5, 6, 8, 10, 12, 21 e 24 filamenti. Fino a cinque filamenti sia sullo strato corrente sia sul successivo, il confronto considera il costo di entrambi gli strati e a parità di costo preferisce meno cambi. Altrimenti, fino a venti filamenti correnti, usa programmazione dinamica con partenza fissata. Oltre venti procede scegliendo il prossimo cambio meno costoso. Rust riusa le soluzioni per gruppi e strati equivalenti. La tabella di programmazione dinamica può richiedere 100 MiB nel caso di venti filamenti e una partenza esterna al gruppo.

### Volume riassegnabile

[La prova sulla CLI](../scripts/material_plan_benchmark.py) usa una torre di tipo 1, due colori PLA, moltiplicatore 2 e riempimento crosshatch al 20%. Con due pareti di colori diversi il piano assegna al riempimento **18,387 mm³** in dieci strati. La riduzione ricavata dalle lunghezze arrotondate nel G-code è di **18,393 mm³**. Con una sola parete il riempimento riassegnabile non obbliga a cambiare filamento. Lo stesso vale per un oggetto interamente dedicato allo spurgo. La sequenza si riduce alla sola selezione iniziale. Il confronto del volume misura lo spurgo esterno, escludendo il materiale della torre.

La [raccolta dei materiali necessari](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L850) tratta separatamente pareti e riempimenti. [L’assegnazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L3506) usa percorsi interi e limita il volume accreditato alla richiesta. I test Rust verificano la conservazione del volume, la riserva della torre di tipo 2, l’esclusione dei materiali solubili e da supporto, la protezione del corpo del supporto e la maschera dell’oggetto. La capacità `support_fast_purge_mode` è informativa e viene omessa dal blocco di configurazione. Il profilo sceglie la modalità con `prime_volume_mode`.

Il rapporto usa una sola istanza e una sola regione. Per i gap deduce la presenza di pareti interne dai percorsi dello strato. La selezione automatica del supporto preferisce il primo materiale utilizzabile. Restano da confrontare più istanze, più teste sulla CLI, l’adesione fra materiali di regioni diverse e i casi misti con più vincoli di supporto. Mancano la ricalibrazione del flusso per ciascuna bobina e l’emissione dei percorsi riordinati. Le prove misurano il piano offline.

Le 14 chiavi compaiono in 332 file processo e 250 macchina. Rimangono validi gli stessi 11.464 preset su 12.212, con meno campi inattivi in 947 di questi. Le 311 combinazioni per 203 processi completano la simulazione. Tutti i 73 profili di controllo producono G-code identico alla versione precedente. Passano anche i 14 confronti sulle pareti.

## Ugelli, caricatori e adescamento

Il [profilo di esempio](../examples/planning/priming.json) si può usare sia sul cubo con `inspect --material-plan` sia con `estimate --order`. Il programma produce un piano offline. I test confrontano separatamente l’inventario, le selezioni, le posizioni di partenza e i dati dei profili.

```sh
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/priming_benchmark.py /percorso/OrcaSlicer --csv priming.csv
python3 -B scripts/nozzle_inventory_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv inventory.csv
```

| Prova | Risultato | Criterio |
|---|---:|---|
| Gruppi e caricatori | 288/288 | Stessa capacità, limite di raggruppamento e lista ordinata di tipi e quantità del C++ |
| Macro | 6/6 | Dieci campi e il flag di adescamento effettivo su dieci strati per ciascuna variante |
| Configurazione | 66/66 | Undici valori per sei varianti, inclusa la sostituzione di una mappa obsoleta |
| Utensile di partenza | 18/18 | Stesso `initial_tool` e stesso flag di adescamento su tutti gli strati |
| Selezioni | 18/18 | Indici T del piano nello stesso ordine della CLI, inclusi i cambi manuali |
| Presenza della sequenza | 18/18 | Sezioni nel piano quando il G-code di Orca contiene il blocco di adescamento |
| Origine delle sezioni | 12/12 | Scarto inferiore a 0,001 mm per coordinata sui tre piatti rettangolari |

### Inventario e varianti

[Il confronto degli inventari](../scripts/nozzle_inventory_benchmark.py) controlla gli hash di quattro file della versione 2.5.4 e compila con C++17 le funzioni che leggono quantità, calcolano la capacità e costruiscono i gruppi. Lo script fornisce i campi di configurazione necessari e sostituisce le chiamate Boost per la separazione su un solo carattere e i messaggi diagnostici. Il campione combina sei tipi di ugello, sei stringhe di inventario, quattro configurazioni di caricatore e due stati del selettore. Include ripetizioni, tipi sconosciuti e quantità con testo finale. Ogni prova riguarda la prima testa. In Rust una coppia AMS malformata genera un errore esplicito.

La regola di [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L1550) usa tutti i gruppi per un estrusore ibrido. Per gli altri estrusori seleziona il gruppo del tipo richiesto, anche se la quantità disponibile è zero. [FilamentGroupUtils.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/FilamentGroupUtils.cpp#L88) conta una bobina esterna in assenza di posti AMS. Il limite viene esposto per il confronto e non cambia l’assegnazione manuale del piano.

- [PrintApply.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintApply.cpp#L1642) ricalcola `filament_map_2`. Se le statistiche descrivono più tipi che teste e la mappa dei volumi ha la lunghezza attesa, il piano usa il tipo indicato per ciascun filamento. Una variante ibrida si cerca come standard. Senza corrispondenza vale l’indice della testa da zero. Per il cambio sono supportate le colonne di retrazione per variante e le sostituzioni del filamento. Senza `filament_map` il piano assegna l’unico filamento a `master_extruder_id`.
- [GCodeProcessor.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L2166) limita il preriscaldamento su macchine con selettore e sistemi di trascinamento diversi. Con primo ugello da almeno 0,6 mm il limite è 40 °C sotto la temperatura di stampa, altrimenti 20 °C sotto. Una richiesta più fredda resta invariata. Il rapporto `--transitions` mostra per i cicli di inattività l’indirizzo della testa fisica T o del filamento I secondo `handle_hotend_as_extruder`. I test Rust verificano questi casi senza inviare comandi.
- `extruder_nozzle_count`, `extruder_nozzle_volume_type` e `filament_max_temperature_drop_when_ec` sono campi di compatibilità nella [versione di riferimento](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L6367). Sono disponibili nelle macro e nei profili. L’inventario usa `extruder_nozzle_stats` e il modello termico conserva la regola del selettore.

### Avvio

[Il confronto sulla CLI](../scripts/priming_benchmark.py) usa due filamenti PLA, due tipi di torre, due ordini, cambio manuale o automatico e adescamento attivo o disattivo. Per il tipo 2 include altri due piatti con origine spostata. Le coordinate sono lette dall’ultimo movimento XY prima di ciascun caricamento. Sul piatto predefinito da 220 mm di RustSlicer l’esempio inizia a (4,4 mm, 0,26 mm) e (64,4 mm, 0,26 mm). I test Rust coprono anche un piatto circolare e tre filamenti usati su quattro disponibili.

[WipeTower2.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/WipeTower2.cpp#L1232) assegna sezioni larghe al massimo 60 mm. Il piano richiede 20 mm³ di pulizia per le sezioni intermedie. L’ultima dipende dalla matrice e da `prime_volume`. Il rapporto lascia questi volumi separati dallo spurgo nel modello e sulla torre. La geometria completa delle linee, l’estrusione in eccesso per completare una riga, l’interferenza col pezzo e i movimenti fisici restano da realizzare. La stima del ciclo termico è approssimata. La scelta dinamica fra più mappe di filamenti resta da implementare.

Le undici chiavi compaiono in 290 file processo e 35 macchina. Sono accettati gli stessi 11.464 preset su 12.212. In 801 di questi diminuiscono i campi inattivi. Passano le 311 simulazioni per 203 processi e i 14 confronti sulle pareti. Il G-code dei 73 profili di controllo rimane identico. Il confronto dell’ordine dei filamenti conserva 195 verifiche sulla CLI e 264 sequenze C++ coincidenti.

## Anteprima del cambio filamento

```sh
python3 -B scripts/vase_benchmark.py /percorso/OrcaSlicer --strict --repeats 1
python3 -B scripts/change_script_benchmark.py /percorso/OrcaSlicer --csv changes.csv
python3 -B scripts/change_script_audit.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv scripts.csv
python3 -B scripts/preset_frequency.py /percorso/OrcaSlicer-2.5.4.tar.gz --csv frequency.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv
```

[Il confronto con la CLI](../scripts/change_script_benchmark.py) passa 800 controlli su 800. La prova usa il cubo da 8 × 8 × 2 mm, dieci strati e due PLA. I 16 piani combinano due tipi di torre con otto casi. Oltre ai valori predefiniti coprono cambio manuale, adescamento, tre percorsi XY, retrazione con sollevamento e taglio con accelerazioni personalizzate. Lo script di riferimento scrive una riga di commento e la selezione T. Per ciascun piano si confrontano le sequenze di 46 variabili, il ramo condizionale e i comandi T su tutte le selezioni, 175 in totale. Lo scarto numerico ammesso è inferiore a 0,001 nelle unità del campo. I controlli delle 16 sequenze per ciascuna delle 48 colonne danno 768 confronti.

Gli altri 32 controlli riguardano macro, blocco di configurazione e valori oltre i limiti dell’interfaccia. [PrintApply.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintApply.cpp#L1411) imposta `has_scarf_joint_seam` se è attiva la cucitura a sciarpa. Rust verifica l’unica regione del modello. Il flag storico `brim_ears` è distinto da `brim_type=brim_ears` che seleziona il generatore. `bbl_calib_mark_logo` e `ironing_expansion` sono dati accessibili nelle macro e nei profili. La CLI conserva anche ±101 mm per l’espansione, oltre ai limiti di ±100 mm dichiarati in [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L5269). Questi campi storici non modificano le traiettorie.

In modalità vaso il giro piano finale è una passata aggiuntiva alla quota dell’ultimo strato. Prima della correzione il cubo da 2 mm generava undici chiamate a `layer_change_gcode`. Ora il confronto verifica le dieci chiamate di Orca, l’indice da 0 a 9, le quote da 0,2 a 2 mm, il totale di dieci strati e il flag della cucitura richiesta. Il profilo mantiene il flag anche quando la modalità vaso sopprime la cucitura sul percorso. La simulazione mantiene un blocco di movimenti separato per mostrare il bordo. Questo blocco non aggiunge una pausa, un cambio strato o una foto. Sul [confronto in modalità vaso](../scripts/vase_benchmark.py) tutti i 23 casi rispettano le tolleranze sui movimenti e il limite dell’1% per il filamento per giro.

### Percorso e variabili

Per il calcolo dei tre punti di [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L324), il test trasla di 86 mm il cubo lungo entrambi gli assi. Il modello si estende da 96 a 104 mm. Il margine di 2 mm porta i due passaggi a X94 e X106. A parità di distanza prevale il passaggio a destra. Se mancano una coppia di punti `start_end_points` o i quattro vertici dell’area esclusa, i punti predefiniti sono (54, 0), (54, 0) e (54, 245). Il test Rust verifica anche un modello vicino alla taglierina che impedisce il passaggio a sinistra.

Il piano fornisce solo testo. Il calcolo di `z_after_toolchange` approssima la quota con lo Z dello strato e il sollevamento per la torre di tipo 1. `fan_speed` vale zero. La ricostruzione delle posizioni dopo movimenti arbitrari, gli stati del firmware e le variabili locali degli script complessi restano da realizzare. I limiti sono 16 KiB per il testo di partenza, 16 livelli di condizioni, 96 termini per espressione, 64 KiB di testo per selezione e 16 MiB per piano. La valutazione legge solo i campi esposti dal piano.

### Copertura sui preset

[L’analisi dei preset](../scripts/change_script_audit.py) considera i campi dichiarati nei file originali. Con due PLA e quattro selezioni su tre strati, i 550 file macchina con `change_filament_gcode` si dividono in 233 stringhe vuote, 275 anteprime riuscite e 42 non supportate. Dei 77 testi distinti non vuoti, 48 sono stati espansi. Il conteggio misura l’espansione per i rami attraversati in questo scenario. Non verifica il comportamento su hardware o l’equivalenza con Orca di ciascuno script. L’analisi non esegue il testo generato.

Sui 12.212 preset selezionabili restano validi gli stessi 11.464, con meno campi inattivi in 811 casi. Passano le 311 simulazioni per 203 processi e le 14 prove sulle pareti. Dei 73 profili di controllo, 72 generano file identici. In `scarf.json` si aggiunge solo un blocco finale di configurazione con `has_scarf_joint_seam = 1`. I movimenti restano identici in tutti i casi.

## Risorse del piatto

```sh
python3 -B scripts/bed_asset_benchmark.py /percorso/OrcaSlicer --csv fields.csv
cargo run --manifest-path app/Cargo.toml --locked --example bed_audit -- \
  /percorso/OrcaSlicer-2.5.4/resources/profiles \
  /percorso/distribuzione-2.5.4/resources/profiles > assets.tsv
```

Il primo percorso di `bed_audit` indica i manifest JSON del sorgente e le cartelle dei preset. Il secondo indica le cartelle dei produttori con le risorse grafiche. Se il primo percorso contiene anche i file grafici basta un solo argomento. L’esempio usa lo stesso lettore e le stesse funzioni di rasterizzazione dell’app. L’uscita riporta un campo per riga. `missing_key` indica un modello senza una risorsa dichiarata per quel campo. `error` indica un errore durante la lettura o la conversione di una risorsa dichiarata.

| Formato | Riferimenti dai 458 modelli | File distinti verificati |
|---|---:|---:|
| STL | 409 | 256 |
| SVG | 363 | 220 |
| PNG | 34 | 10 |
| Totale | 806 | 486 |

Tutti gli 806 riferimenti della distribuzione Linux 2.5.4 hanno prodotto immagini con pixel visibili alla risoluzione di prova di 192 pixel sul lato maggiore. Per gli STL si controllano la vista dall’alto e quella obliqua. I test unitari verificano anche l’ordine delle superfici sovrapposte, le coordinate della texture su un piatto concavo con origine negativa, il margine dei piatti Bambu, la trasparenza, i file mancanti e lo scarto dei risultati obsoleti dopo un cambio profilo. Queste prove non misurano la somiglianza visiva con il rendering OpenGL di OrcaSlicer.

Il [confronto CLI](../scripts/bed_asset_benchmark.py) passa 15 controlli su 15. Per ogni caso si confrontano le macro sui dieci strati e i due campi del blocco di configurazione. Il campione comprende percorsi Windows, spazi, Unicode, estensioni non supportate e file assenti. I percorsi personalizzati hanno precedenza per singolo campo su `bed_model` e `bed_texture` del catalogo. Il caricamento dei preset conserva i riferimenti senza aprire gli STL e le immagini. Fra i 12.212 preset selezionabili restano validi gli stessi 11.464, con meno campi inattivi in 52 casi. I 73 profili di regressione producono G-code identico.

[BedShapeDialog.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/BedShapeDialog.cpp#L621) definisce i formati. [PartPlate.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PartPlate.cpp#L5228) prepara il poligono della texture. La vista Rust usa una triangolazione del contorno, con un’estensione anteriore di 12 mm sulle stampanti riconosciute come Bambu Lab con piatto rettangolare. Come in [3DBed.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/3DBed.cpp#L642), l’origine del modello è spostata al centro del piatto con Z a −0,45 mm. Per i nomi con `bbl-3dp-` la correzione usa metà delle coordinate massime del piatto, equivalenti al terzo vertice di un rettangolo ordinato dal basso a sinistra.

L’app genera le due viste dello STL in un thread di lavoro e le conserva fino al cambio delle risorse. Le texture arrivano a 2.048 pixel e le viste dello STL a 1.280 pixel. I limiti dei file sono 64 MiB per lo STL, 32 MiB per il PNG e 4 MiB per lo SVG. Si accettano solo file regolari. Gli SVG usano i caratteri di sistema e ignorano immagini collegate o incorporate. Una mesh decorativa aperta può essere visualizzata. Per lo slicing restano obbligatorie le verifiche di chiusura e orientamento.

## Dispositivi ed estensioni

La verifica riguarda i profili locali di OrcaSlicer 2.5.4. Il programma Rust non contatta host, non apre la Web UI e non carica plugin. Non è stato eseguito alcun comando di postprocessing. Per riprodurre le prove servono il sorgente di OrcaSlicer 2.5.4, g++ con C++17 e la libreria di intestazioni nlohmann/json (prova con 3.11.3).

```sh
cargo build --locked --release --example inspect
target/release/examples/inspect --integrations examples/planning/integrations.json
python3 -B scripts/integration_benchmark.py /percorso/OrcaSlicer-2.5.4/src \
  --include /percorso/include --csv fields.csv
cargo test --locked --test integrations --test profile_info
```

[Lo script](../scripts/integration_benchmark.py) verifica gli hash dei sorgenti e compila le funzioni C++ per leggere i riferimenti e le impostazioni delle estensioni. Estrae anche il ciclo di ricerca nel manifest di [PluginManager.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/plugin/PluginManager.hpp#L479). Per 34 profili sintetici confronta l’agente, la sequenza di slicing e la validità dei tre documenti di configurazione. Il confronto degli host legge le tabelle e i valori iniziali di [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L211).

| Verifica | Corrispondenze |
|---|---:|
| Presenza di riferimenti e configurazioni per agente e sequenza | 68/68 |
| Validità JSON per processo, stampante e materiale | 102/102 |
| Tipi di host e valore predefinito | 18/18 |
| Autenticazione PrusaLink e valore predefinito | 3/3 |

I 191 confronti sono ripetibili senza avviare la GUI. Gli altri test Rust coprono il contenuto delle configurazioni, la rimozione delle opzioni dalla copia, l’ordine dei comandi e l’assenza di valori privati nei messaggi e nel G-code. Il primo riferimento valido per nome determina la chiave del plugin. Se manca l’UUID si usa il nome locale. A parità di chiave, tipo e capacità prevale l’ultima configurazione. Il tipo esplicito precede il formato storico senza tipo. Un documento illeggibile resta nel profilo e produce un avviso durante la simulazione. La ricerca tra plugin installati e il recupero dei relativi valori di base restano da realizzare.

[PostProcessor.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PostProcessor.cpp#L425) suddivide le stringhe già deserializzate alle interruzioni di riga e ignora le righe vuote. Il piano Rust conserva gli argomenti, inclusi i punti e virgola interni a ciascuna stringa dell’array JSON. [PhysicalPrinterDialog.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PhysicalPrinterDialog.cpp#L631) determina i campi per servizio. La presenza di credenziali indica solo che i campi corrispondenti sono compilati. Il piano usa il ripiego locale della Web UI anche per ElegooLink, senza interrogare la stampante. Il controllo della revoca è una preferenza del profilo, applicabile in OrcaSlicer su Windows.

Il campione di 14.875 file contiene 167 dichiarazioni vuote di `post_process`. Non contiene riferimenti a plugin nelle cinque opzioni restanti del gruppo estensioni. Fra i 12.212 preset selezionabili restano validi gli stessi 11.464, con meno opzioni inattive in 880. Le 311 coppie di profili usate per lo slicing completano la simulazione. I 73 G-code di controllo coincidono byte per byte con quelli della versione precedente. Sul cubo anche il profilo di esempio, che seleziona due estensioni, produce lo stesso G-code della configurazione predefinita e un avviso separato. Nei 14 confronti delle pareti con la CLI di OrcaSlicer lo scarto massimo osservato sul filamento è 0,0036 mm sul caso `fin`. I tempi includono l’avvio della CLI e sono stati rilevati una sola volta per caso.

## Assegnazione per due estrusori

La [ricerca Rust](../src/job/gcode/estimate/transitions/materials/grouping.rs) propone una mappa separata per il piano offline. [FilamentGroup.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/FilamentGroup.cpp#L103) converte in punteggio il volume di spurgo e aggiunge il tempo di trasporto del filamento. Il coefficiente è 1,26 × 180 × 2 / 1.000, ossia 0,4536 per mm³. Il volume è il costo della matrice per ugello prima della ridistribuzione nel pezzo. Il trasporto comprende il primo caricamento di ciascuna testa, con scarico e ricarica al cambio di materiale sulla stessa testa. Una testa già caricata con il materiale richiesto evita un altro caricamento.

Con `group_algo_with_time` si sommano anche i tempi di stampa dei filamenti usati, una sola volta per lavoro. [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L1599) lascia vuota la tabella delle durate in OrcaSlicer 2.5.4. Rust adotta lo stesso valore iniziale e ammette una tabella locale facoltativa `group_print_seconds`. I test con tempi espliciti confrontano il calcolo C++ con dati forniti dal programma di prova.

[Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L5141) condiziona la scelta dinamica al valore di progetto `enable_filament_dynamic_map`, al modo automatico per spurgo e a più estrusori senza slot misti in uso. Il piano Rust accetta soltanto slot fisici. [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L2184) raggruppa gli strati consecutivi per insieme di filamenti. La proposta mantiene lo stato degli ugelli tra gli intervalli e usa indici di strato globali per le sequenze personalizzate. Prima dell’esordio di un filamento la mappa riporta già la sua prima testa. Un filamento mai usato è associato alla prima testa. In modalità dinamica i tempi di stampa complessivi sono esclusi dal calcolo.

### Riproduzione

Servono g++ con GNU C++17, i sorgenti originali e l’eseguibile di OrcaSlicer 2.5.4. La prova delle prestazioni richiede anche il precedente eseguibile Rust `inspect`. Copiare il nuovo eseguibile nella stessa cartella con il nome `current` e scegliere due core disponibili per `taskset`.

```sh
cargo build --release --locked --examples
cargo test --locked --test grouping
python3 -B scripts/grouping_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv fields.csv
python3 -B scripts/filament_solver_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv order.csv
python3 -B scripts/material_plan_benchmark.py /percorso/OrcaSlicer --csv materials.csv
taskset -c 1,2 python3 -B scripts/grouping_performance.py /percorso/precedente/inspect --inspect /percorso/precedente/current --repeats 100 --csv performance.csv
```

[Il confronto per due teste](../scripts/grouping_benchmark.py) controlla gli hash di sette file e compila le funzioni originali di riordino per ugello, simulazione dei cambi, valutazione dei tempi e punteggio. Il programma di prova enumera tutte le assegnazioni binarie per 32 casi con 2–5 filamenti fisici, otto strati, matrici intere asimmetriche e tempi di stampa attivi o disattivi. Usa un canale per testa senza precaricamento. Le sequenze indipendenti delle due teste possono quindi essere valutate separatamente. La prova confronta anche la condizione di attivazione e gli intervalli ricavati dal codice originale.

| Controllo | Corrispondenze |
|---|---:|
| Spurgo, trasporto, contributo di stampa e punteggio della mappa statica scelta | 128/128 |
| Minimo fra tutte le assegnazioni statiche provate | 32/32 |
| Attivazione dinamica | 48/48 |
| Intervalli con cambio di insieme e permutazioni dello stesso insieme | 1/1 |

I 209 confronti verificano questi calcoli isolati. La scelta delle teste nei singoli intervalli segue una ricerca locale Rust. Restano da confrontare le decisioni del selettore completo e i casi con più ugelli per estrusore. A parità di punteggio si preferisce cambiare meno assegnazioni. Una ricerca locale può mancare l’ottimo globale. Il limite è dieci filamenti per intervallo e un milione di combinazioni per strato sommate sull’intero lavoro. Oltre il limite il rapporto restituisce `search_limit`. Il programma controlla capacità AMS e maschere di stampabilità, senza verificare collisioni, compatibilità termica o disponibilità dei materiali sulla macchina.

Il [cubo di dieci strati](../README.md#assegnazione-per-due-estrusori) parte da una mappa artificiale con tre filamenti sulla prima testa. Lo spurgo calcolato passa da 1.500 a 90 mm³ e il trasporto da 162 a 30 s. Il termine di confronto è la mappa iniziale del profilo. Questi valori sono stime del piano offline. Il G-code rimane una simulazione con un solo utensile. La verifica della libreria mantiene gli stessi 11.464 preset validi su 12.212 e riduce i campi inattivi in 48 di essi. Le 311 coppie di profili completano la simulazione e i 73 G-code di controllo coincidono byte per byte con quelli della versione precedente.

### Prestazioni del piano materiali

Il confronto della CLI di OrcaSlicer sul piano esistente supera 195 controlli su 195. La prova del riordino per singolo ugello riproduce 264 sequenze C++ su 264. Nel test Rust con due caricatori da un posto e maschere di stampabilità `[1,3,2]`, gli strati `[[0,1],[1,2]]` richiedono al secondo filamento di cambiare testa. Le mappe sono `[1,2,2]` e `[1,1,2]`. Il materiale residuo in entrambi gli ugelli comporta 230 mm³ di spurgo. Il calcolo addebita una sola volta lo scarico del filamento spostato e stima 44 s complessivi di trasporto.

[La prova di durata](../scripts/grouping_performance.py) alterna le due versioni sullo stesso cubo con riempimento al 100%, tre strati inferiori e tre superiori. I numeri sono mediane di 100 esecuzioni per profilo e per versione dopo tre avvii di riscaldamento. Entrambi gli eseguibili sono nella stessa cartella, con due thread Rayon e affinità ai core 1 e 2. La misura include l’avvio del processo, lo slicing e la produzione del rapporto. I tempi assoluti dipendono dal carico della macchina, soprattutto su lavori così brevi. Il rapporto di base coincide in tutte le esecuzioni dopo aver escluso la nuova sezione `grouping`.

| Profilo | Versione precedente (ms) | Con il nuovo codice (ms) |
|---|---:|---:|
| materials.json | 2,0823 | 2,0291 |
| change.json | 2,0177 | 2,0389 |
| priming.json | 1,8011 | 1,8302 |
| grouping.json | 1,7154 | 1,7738 |

## Piatti con più oggetti

Dalla radice del progetto, con la CLI Linux di OrcaSlicer 2.5.4 e gli esempi Rust in release, esegui

```sh
python3 scripts/fixtures.py fixtures
cargo build --locked --release --examples
cargo test --locked --test instances
cargo test --locked --manifest-path app/Cargo.toml --test session copies_use_the_draft_profile
target/release/examples/plate examples/planning/plate.json --report
RAYON_NUM_THREADS=2 python3 -B scripts/instance_benchmark.py /percorso/OrcaSlicer --repeats 3 \
    --csv fields.csv --clearances clearances.csv --timings performance.csv
```

Lo [script](../scripts/instance_benchmark.py) trasla le coordinate di ogni STL prima di passarlo ai due programmi. In OrcaSlicer disattiva disposizione e orientamento automatici. Ogni piatto contiene due o tre parallelepipedi da 8 × 8 × 2 mm. Imposta Arachne con una parete da 0,4 mm, strati da 0,2 mm e riempimento al 100%. Confronta il G-code lineare con estrusione assoluta. Il secondo passaggio ha riprodotto i due CSV geometrici senza variazioni.

| Prova | RustSlicer | OrcaSlicer 2.5.4 |
|---|---:|---:|
| Strati con due o tre oggetti per strato | 10 | 10 |
| Strati con due oggetti in sequenza | 20 | 20 |
| Indici dello script con tre oggetti in sequenza | 1, 2 | 1, 2 |
| Lunghezza delle pareti esterne di due oggetti | 607,20 mm | 607,20 mm |
| Lunghezza delle pareti esterne di tre oggetti | 910,80 mm | 910,80 mm |
| Brim separati da 3 mm con 4 mm fra i modelli | 592,306 mm | 592,005 mm |
| Brim combinato con le stesse impostazioni | 591,668 mm | 591,321 mm |

Nei dieci casi coincidono le quote degli strati, gli indici dei cambi e i rettangoli delle pareti esterne alle coordinate esportate. La differenza massima nella lunghezza del filamento delle pareti esterne è 0,00007 mm. Sui sei piatti con brim la differenza relativa massima della lunghezza del suo percorso è inferiore allo 0,07%. Il controllo ammette 0,011 mm sugli estremi XY, il 2,5% su percorso e filamento delle pareti e l’1% sulla lunghezza del brim. Controlla inoltre che l’unione accorci il percorso nel caso con sovrapposizione. Sono verifiche geometriche su forme semplici. Non misurano la qualità fisica dell’adesione.

A compilazioni concluse, con tre ripetizioni per piatto e due thread Rayon, la mediana delle dieci mediane CLI è stata di **6,48 ms per RustSlicer** e **322,46 ms per OrcaSlicer**. Le mediane dei singoli casi vanno da 3,74 a 9,38 ms per Rust e da 226,97 a 569,50 ms per OrcaSlicer. I tempi includono l’avvio e la lettura dei file. Rust scrive sullo standard output, OrcaSlicer genera un file. Questi modelli sono piccoli e i tempi di avvio pesano sul confronto. Non si può dedurne il rapporto di velocità dei motori su modelli complessi.

Per le distanze il test usa [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L930) con raggio di 40 mm e senza skirt. Per oggetti da 2 mm e altezza ugello di 2,5 mm entrambi respingono il distacco di 3 mm e accettano 4 e 7 mm. Con altezza ugello di 1 mm respingono 31 e 39 mm e accettano 40 e 41 mm. I test Rust controllano anche la sovrapposizione in Y, il limite della barra e l’esenzione dell’ultimo oggetto da tale limite.

Il percorso di riferimento in [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4726) cambia posizione prima di scendere sul nuovo oggetto. RustSlicer effettua il trasferimento verso l’inizio del primo percorso alla quota massima raggiunta più il maggiore fra salto Z e altezza strato nominale. L’estrusore e i comandi di avvio e fine sono condivisi. La numerazione e la stima del tempo comprendono l’intero programma. L’indice per lo script fra oggetti parte da 1. I comandi ammessi comprendono messaggi, attese M400, temperature e azzeramento G92 E0. Il simulatore non esegue script esterni.

Le 158 dichiarazioni di `printing_by_object_gcode` nei 14.875 preset sono state accettate in isolamento. Le 98 vuote e le 60 contenenti `;BETWEEN_OBJECTS` seguito da `G92 E0` danno due forme distinte. Entrambe sono state provate con tre copie verificando temperatura, numerazione, avanzamento M73 e costo. I preset selezionabili accettati restano 11.464 su 12.212. Per 96 diminuiscono le chiavi inattive. Sono riuscite le 311 simulazioni su 203 processi, i 14 confronti delle pareti con OrcaSlicer e la verifica byte per byte di 73 profili su un solo modello rispetto alla versione precedente.

**Limiti.** Il piatto usa un profilo comune e un utensile. L’ordine sequenziale segue il JSON. Il controllo usa inviluppi convessi e può respingere incastri o brim sovrapposti. La stampa per strato condivide geometria, superfici e riempimento. La pittura delle facce segue gli indici dei triangoli, mentre i volumi di giunzione e la modalità vaso richiedono la sequenza per oggetto. Gli skirt individuali usano l’intera proiezione del modello. Per le etichette, i supporti esterni seguono l’oggetto più vicino all’inizio del percorso. In sequenza le miniature e il sondaggio iniziale rappresentano il primo oggetto. Il lettore 3MF importa una sola istanza stampabile per file. L’esportazione del piatto produce G-code di simulazione. Manca una verifica fisica sulla macchina.

## Teste indipendenti e parallele

Per ripetere il confronto servono il sorgente originale del tag v2.5.4, la CLI della stessa versione, Python 3 e g++ con C++17. Le prove sono offline. I file prodotti servono solo alla simulazione.

```sh
cargo build --release --examples --locked
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
source_dir=/percorso/OrcaSlicer-2.5.4
orca=/percorso/OrcaSlicer
python3 -B scripts/head_benchmark.py "$source_dir" --csv fields.csv
python3 -B scripts/head_modes.py "$orca" "$source_dir/resources/profiles" --csv modes.csv --timings performance.csv
python3 -B scripts/head_offsets.py "$orca" --csv offsets.csv --timings xy-times.csv --repeats 7
target/release/examples/inspect --heads examples/planning/heads.json > report.json
target/release/examples/inspect fixtures/cube.stl --center-on-bed --profile examples/planning/heads.json > example.gcode
```

**Geometria.** [head_benchmark.py](../scripts/head_benchmark.py) controlla le impronte dei quattro sorgenti e compila le funzioni originali di [IMEXHelpers.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/IMEXHelpers.cpp#L293) e [IMEXZones.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/IMEXZones.cpp#L17) con un adattatore per vettori e configurazione. Il campione comprende 19 elenchi di teste, quattro angoli di origine, due impostazioni di gestione delle coordinate e margini da 0 e 7 mm. Il piatto va da (−20, −10) a (380, 310) mm. Nei **304 casi** coincidono la testa principale, le assegnazioni di filamento, il rettangolo principale, i centri, gli spostamenti di origine e i rettangoli ordinati delle copie, delle riflessioni e delle fasce di distanza e margine. La soglia assoluta è 10⁻⁸. Il test esamina anche tabelle incomplete e riferimenti fuori griglia. L’ispezione può mostrare una configurazione che l’applicazione respinge se manca la testa principale.

**Avvio.** [head_modes.py](../scripts/head_modes.py) confronta la CLI reale con il simulatore su nove preset Xplorer di Vivedino, con ugelli da 0,4, 0,6 e 0,8 mm. Rust carica il preset macchina dalla libreria e centra il cubo. Alla CLI di riferimento si passano le sole opzioni IMEX del preset. Entrambi usano un messaggio di prova al posto dello script di avvio macchina. In **39 modalità su 39** coincidono il comando `SET_PRINT_MODE MODE=…`, il successivo `M117 {imex_mode} {imex_mode_index}` espanso e il loro ordine. I due CSV di geometria e avvio sono stati riprodotti senza differenze. I tempi grezzi comprendono l’avvio dei processi con caricamenti e opzioni differenti. Non permettono di stimare il guadagno di velocità del motore.

**Coordinate locali.** [head_offsets.py](../scripts/head_offsets.py) usa Arachne con una parete da 0,4 mm, dieci strati da 0,2 mm e nessun brim. La modalità specchio divide il piatto da 220 × 220 mm in due zone. Attivando la gestione delle zone nel firmware si sottrae il centro (55, 110) mm della prima zona prima della riduzione per la distanza fra ugelli. La vista del piatto resta in coordinate fisiche. Il confronto verifica gli estremi XY della parete esterna di ogni strato contro quelli attesi con tolleranza 0,011 mm. La differenza massima misurata è 0 mm alle cifre esportate.

| Origine XY del cubo in mm | Gestione firmware | Minimo XY della parete in entrambi i file | RustSlicer | CLI OrcaSlicer |
|---|---|---|---|---|
| 60, 120 | No | 60,2 e 120,2 | Simulato | Accettato |
| 60, 120 | Sì | 5,2 e 10,2 | Simulato | Accettato |
| 10, 10 | No | 10,2 e 10,2 | Simulato | Accettato |
| 10, 10 | Sì | −44,8 e −99,8 | Simulato con avviso | Respinto, codice −102 |

Il [controllo del G-code](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/GCodeProcessor.cpp#L3076) confronta il rettangolo delle estrusioni con i limiti del piatto. La [CLI](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/OrcaSlicer.cpp#L7227) può quindi rifiutare il risultato dopo aver scritto il file. Nell’ultima prova il file temporaneo serve esclusivamente a diagnosticare le coordinate. Solo tre esportazioni su quattro sono accettate da entrambi. Rust controlla la posizione fisica e avvisa quando gli estremi delle estrusioni nelle coordinate locali escono dai limiti XY. Lo script verifica separatamente le coordinate, il codice di uscita e la presenza dell’avviso. Una ripetizione ha prodotto lo stesso CSV.

**Tempi CLI.** Con riempimento al 100%, tre strati inferiori e superiori e due thread Rayon, le sette ripetizioni dei tre casi accettati da entrambi danno 21 misure per programma. La mediana è **4,27 ms per RustSlicer** (2,82–27,62 ms) e **216,97 ms per OrcaSlicer** (181,42–291,48 ms). Il file `xy-times.csv` include anche il quarto caso, escluso dalle statistiche per entrambi i programmi. Il tempo comprende l’avvio del processo. Rust emette la simulazione sullo standard output, OrcaSlicer scrive su disco. Queste misure sul cubo da 8 × 8 × 2 mm non isolano la velocità del motore di slicing.

**Preset e regressioni.** Le 17 chiavi hanno 63 dichiarazioni esplicite in dieci file. I preset accettati passano da 11.464 a 11.473 su 12.212, senza perdite. I nuovi preset sono i nove Xplorer. Nei quattro preset Elegoo OrangeStorm Giga già validi diminuiscono i campi inattivi. Passano 328 abbinamenti su 519 e riescono le 326 simulazioni selezionate su 203 processi. Sono riusciti i 14 confronti delle pareti e 73 simulazioni con un singolo modello producono lo stesso G-code della versione precedente byte per byte.

**Limiti.** Le zone di collisione riducono lo spazio disponibile. La fascia aggiuntiva del carrello ha solo valore indicativo. Le altre teste sono proiezioni in anteprima. I movimenti, il consumo e i tempi sono calcolati per la testa principale. Non si simulano collisioni dinamiche o estrusioni multicolore simultanee. Per la selezione della modalità il generatore accetta solo un comando letterale `SET_PRINT_MODE` con nome alfanumerico o trattino basso. Gli script di modalità diversi sono segnalati ed esclusi. Le prove non includono il collaudo di una macchina fisica.

## Miscele e gradienti

Il [piano dei materiali](../src/job/gcode/estimate/transitions/materials/mixing.rs) risolve i filamenti virtuali prima di scegliere gli utensili. Le sette impostazioni di progetto riguardano componenti, proporzioni, attivazione del gradiente, intervallo, curva, progressione per parte e suddivisione in sottostrati. Non compaiono nei 14.875 preset ufficiali analizzati. Per esercitarle sono stati creati profili sintetici.

```sh
cargo build --release --examples --locked
cargo test --locked --test mixing
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
source_dir=/percorso/OrcaSlicer-2.5.4
orca=/percorso/OrcaSlicer
python3 -B scripts/mixing_benchmark.py "$source_dir" --csv fields.csv
python3 -B scripts/mixing_cli.py "$orca" --csv cli.csv
target/release/examples/inspect fixtures/cube.stl --material-plan examples/planning/gradient.json > report.json
target/release/examples/plate examples/planning/gradient-plate.json --report > plate.json
```

**Sequenze e spessori.** [mixing_benchmark.py](../scripts/mixing_benchmark.py) verifica le impronte di quattro sorgenti del tag v2.5.4. Compila con g++ C++17 le funzioni di [FilamentMixer.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/FilamentMixer.cpp#L172) e [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L2315) con un adattatore per opzioni e strati. L’adattatore inverte l’ordine fisico prima di applicare i vincoli sui componenti. Il test copre 13 ricette, quattro sequenze con e senza interruzioni, due altezze del primo strato e le due modalità di suddivisione. In **208 casi su 208**, per 1.924 strati, coincidono gli indici ordinati dei materiali e le altezze con tolleranza assoluta di 10⁻⁸ mm. La verifica riguarda la risoluzione di una miscela per volta su un oggetto. Un test Rust separato verifica due ricette con un componente in comune.

**CLI completa.** [mixing_cli.py](../scripts/mixing_cli.py) carica tre profili PLA, inclusa la posizione virtuale, e assegna la miscela alle pareti e ai riempimenti del cubo da 8 × 8 × 2 mm. Imposta Arachne con una parete da 0,4 mm, riempimento al 100% e strati da 0,2 mm. Per OrcaSlicer attiva la torre e annota i cambi di materiale tramite `next_extruder`. La verifica legge il materiale e il commento `;HEIGHT:` al primo movimento di estrusione di ogni passata della parete esterna. Il piano Rust coincide con i file di OrcaSlicer su **110 strati su 110** di undici ricette. Sulle 180 passate lo scarto massimo degli spessori è 0,000000482 mm arrotondato per eccesso. La soglia è 0,000001 mm. Entrambi i confronti sono stati ripetuti e hanno riprodotto i CSV byte per byte.

| Strato del cubo, da 1 | Spessori T0 e T1 nel piano Rust, mm | Spessori T0 e T1 nel G-code di OrcaSlicer, mm |
|---|---|---|
| 1 | 0,2 e 0 | 0,2 e 0 |
| 2 | 0,16145405 e 0,03854595 | 0,161454 e 0,038546 |
| 3 | 0,14148148 e 0,05851852 | 0,141481 e 0,0585185 |

La tabella usa la curva con tangenti di [gradient.json](../examples/planning/gradient.json). Nel [piatto con due istanze](../examples/planning/gradient-plate.json) il primo materiale misura 0,10000 mm sul pezzo da 2 mm e 0,12858 mm su quello da 4 mm al sesto strato. Rust usa la parte di appartenenza di ogni percorso anche senza etichette nel G-code. I test verificano il riavvio del gradiente dopo un’interruzione, lo strato superiore nel colore dominante quando richiesto, il rifiuto di componenti incompatibili nelle miscele usate e la conservazione del volume totale.

**Limiti.** Il piano ripartisce il volume già misurato in base alla frazione di spessore. Confronta gli spessori e l’ordine sulla parete esterna. Non rigenera le estrusioni, le traiettorie Z o il G-code della torre per i sottostrati. I percorsi misti restano esclusi dalla destinazione dello spurgo. Il calcolo per parte usa le istanze disgiunte del manifesto e può distinguere più altezze. Mancano le regioni dipinte e la separazione dei volumi interni a un singolo modello 3MF. Il confronto non misura la resa fisica del colore, né stabilisce un rapporto di velocità fra la generazione di un piano e quella del G-code completo.

**Regressioni.** Restano validi gli stessi 11.473 preset su 12.212. Riescono le 326 simulazioni su 203 processi e i 14 confronti delle pareti. Il G-code di 73 profili di controllo sul cubo coincide byte per byte con quello della versione precedente.

## Pittura dei filamenti

Il riferimento è OrcaSlicer 2.5.4. [TriangleSelector.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/TriangleSelector.cpp#L1735) definisce la codifica dei triangoli. [MultiMaterialSegmentation.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/MultiMaterialSegmentation.cpp#L1193) sceglie la larghezza laterale su ciascuno strato. Le righe 1241–1245 e 1400–1522 determinano il numero di strati e il progressivo arretramento del colore.

La [mappa delle facce](../src/mesh/filaments.rs) distingue il colore dalla pittura delle giunzioni. Il 3MF accetta anche `slic3rpe:mmu_segmentation` e salva `paint_color`. Il codice 0 indica una faccia libera, 4 e 8 indicano i primi due filamenti, da 0C a EC i successivi fino a 17 e da 0FC a EFC quelli da 18 a 32. Le suddivisioni sono ricorsive fino a 24 livelli. Il documento limita a un milione di cifre la pittura complessiva.

La [proiezione](../src/job/color.rs) usa la faccia laterale più vicina sul piano di taglio e le intersezioni verticali visibili sopra e sotto il percorso. Una superficie senza colore ripristina il materiale della funzione anche sopra una parete dipinta. Per ogni strato di penetrazione oltre il primo, il limite interno arretra di una larghezza della parete esterna più il passo dei cordoni. Con larghezza laterale zero non c’è limite. La profondità alternata, se positiva, sostituisce la larghezza agli indici 0, 2, 4 e successivi del modello. L’anteprima e il piano dividono gli stessi movimenti in intervalli. Supporti, raft, skirt e brim sono esclusi. La simulazione mantiene un utensile e non usa l’adattamento ad archi sugli strati con intervalli colorati.

```sh
cargo build --release --examples --locked
python3 scripts/fixtures.py fixtures
python3 -B scripts/color_cli.py /percorso/OrcaSlicer --csv colori.csv
cargo test --locked --test colors --test threemf
cargo test --manifest-path app/Cargo.toml --locked --bins paint::tests
```

[La prova](../scripts/color_cli.py) esporta il cubo da 8 × 8 × 2 mm in dodici 3MF, poi rilegge ciascuno con entrambi i programmi. Usa Arachne, una parete, larghezza 0,4 mm, strati da 0,2 mm, riempimento al 100%, tre strati inferiori e superiori e due filamenti PLA. I casi comprendono le due superfici singole, profondità implicite ed esplicite, quattro pareti con larghezze fisse e alternate, tutto il cubo, un singolo lato, un triangolo e una porzione di triangolo.

Per OrcaSlicer si misurano le estrusioni XY con E relativo positivo nei ruoli di parete e riempimento del modello, senza la torre. Con due diametri uguali la frazione di lunghezza di filamento equivale alla frazione di volume. In Rust si leggono i volumi fisici da `model_mm3_by_slot`. Il controllo automatico richiede gli stessi insiemi di utensili a ogni strato. Il CSV riporta separatamente lo scarto assoluto in punti percentuali sulla quota del secondo filamento, senza arrotondare prima della differenza.

| Misura sul cubo | Risultato |
|---|---:|
| Strati con gli stessi filamenti | 120 su 120 |
| Strati con entrambi i filamenti | 46 |
| Scarto assoluto medio della quota di T1 su tutti gli strati | 0,432 punti percentuali |
| Scarto assoluto medio sui soli 46 strati con due filamenti | 1,127 punti percentuali |
| Scarto assoluto massimo | 2,379 punti percentuali |
| Quota di T1 nel caso peggiore, `top` indice 8 | Rust 66,084% e OrcaSlicer 68,463% |

Il primo confronto su dieci casi coincideva in 82 strati su 100. Le 18 differenze provenivano dalle superfici libere sopra e sotto le pareti dipinte. Dopo la correzione coincidono anche i due casi aggiunti con copertura parziale. Il confronto non verifica ordine, continuità fra regioni, spurgo né stampa fisica. Il campionamento delle linee centrali ha passo massimo 0,1 mm e 14 bisezioni per transizione rilevata. Può perdere dettagli più sottili. OrcaSlicer opera su poligoni, filtra le regioni strette, ricostruisce le pareti di contatto e gestisce gli incastri a travi. Restano da confrontare superfici inclinate, cavità chiuse e strati di spessore variabile.

I [test Rust](../tests/colors.rs) verificano anche le copie sul piatto, la conservazione del volume, la sostituzione del filamento virtuale con quelli fisici e il rifiuto delle assegnazioni non valide. I test desktop simulano clic e cancellazione con egui. Su 12.212 preset il lettore accetta gli stessi 11.473 della versione precedente. In 954 diminuiscono le chiavi inattive, di 1.904 occorrenze complessive dopo l’ereditarietà. Le simulazioni con profili abbinati riescono per 326 combinazioni che coprono 203 processi. Su 73 profili di controllo senza pittura il G-code del cubo resta identico byte per byte.

### Confronto sui modelli forati

```sh
python3 -B scripts/color_cli.py /percorso/OrcaSlicer --bores --csv fori.csv
```

Per verificare le regole definite sul cubo, il secondo gruppo usa una cornice quadrata con lato esterno 8 mm e foro 4 mm e un tubo a 48 lati con diametri 16 e 4 mm. Su entrambi si colorano a turno la parete esterna, quella del foro, entrambe con profondità alternata e le due superfici orizzontali. La penetrazione è di tre strati dall’alto e due dal basso.

| Geometria | Strati con gli stessi filamenti | Scarto medio assoluto della quota di T1 in punti percentuali | Massimo |
|---|---:|---:|---:|
| Cubo | 120/120 | 0,432 | 2,379 |
| Cornice | 40/40 | 2,232 | 12,107 |
| Tubo | 40/40 | 0,966 | 3,461 |
| Insieme | 200/200 | 0,899 | 12,107 |

Le due esecuzioni in release producono CSV identici. Sui soli 96 strati con due filamenti lo scarto medio assoluto è di 1,872 punti percentuali. Nella cornice con entrambe le pareti colorate e fasce da 0,65 mm, gli strati di indice 1, 3, 5 e 7 assegnano il 76,666% a T1 in Rust e il 64,559% in OrcaSlicer. Questo caso è il primo da riprovare quando saranno disponibili le pareti interne di separazione fra materiali. Il dato sulla corrispondenza dei filamenti da solo non rileva il problema.

## Gusci e incastri fra materiali

Questa verifica aggiorna i risultati della sezione precedente. Lo stesso [script](../scripts/color_cli.py) confronta i volumi del piano materiali Rust e il G-code prodotto dalla CLI di OrcaSlicer 2.5.4. La serie iniziale copre 200 strati. I 120 strati aggiuntivi provano quattro configurazioni dei gusci e otto degli incastri su un cubo da 8 × 8 × 2 mm. Per ciascuna configurazione lo script esporta il modello in 3MF e lo riapre in entrambi i programmi.

```sh
cargo build --release --examples --locked
python3 scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/color_cli.py /percorso/OrcaSlicer --csv cubo.csv
python3 -B scripts/color_cli.py /percorso/OrcaSlicer --bores --csv fori.csv
python3 -B scripts/color_cli.py /percorso/OrcaSlicer --joints --csv incastri.csv
cargo test --locked --test colors
cargo test --locked --lib job::color::beams
```

Per i gusci il cubo ha un solo strato superiore e inferiore, il 15% di riempimento e quattro strati di penetrazione dall’alto oppure dal basso. Si confrontano i casi con e senza `interface_shells`. Per le travi si dipingono due lati adiacenti e si usa il 100% di riempimento. Le prove variano larghezza, orientamento, altezza, profondità e distanza dal bordo. Sono impostati anche i due limiti laterali per verificare la precedenza delle travi.

Lo scarto di volume riportato è la differenza assoluta fra le percentuali di T1 sul modello, in punti percentuali. Ogni strato ha lo stesso peso. L’ultima colonna misura la presenza degli stessi filamenti senza considerare l’ordine di deposizione.

| Prova | Media | Massimo | Strati con gli stessi filamenti |
|---|---:|---:|---:|
| Cubo originale | 0,218 | 2,379 | 120/120 |
| Cornice | 0,532 | 2,078 | 40/40 |
| Tubo | 0,279 | 1,474 | 40/40 |
| Gusci fra materiali | 1,042 | 10,253 | 40/40 |
| Incastri | 1,948 | 7,630 | 80/80 |
| Insieme | 0,800 | 10,253 | 320/320 |

Sui 200 strati già presenti lo scarto medio scende da 0,899 a 0,293 punti. Migliorano 51 strati, peggiorano 29 e 120 rimangono invariati alla precisione del CSV. Nel caso `hole-bands`, agli indici 1, 3, 5 e 7, la quota Rust passa da 76,666% a 64,650% contro il 64,559% di OrcaSlicer. La regressione maggiore riguarda il triangolo suddiviso di `split-top` all’indice 9, con scarto passato da 0,106 a 1,667 punti. Sull’intero campione il caso più distante è `floor-1` all’indice 1, con 49,083% contro 59,336%. La media sui 183 strati con due filamenti è 1,399 punti. Le prove non stabiliscono l’equivalenza dei percorsi, delle quantità totali, dei cambi fisici o dell’adesione fra materiali.

### Come vengono costruite le regioni

- Il [motore delle regioni](../src/job/color/regions.rs) usa la sezione corretta del modello prima di pianificare le pareti. Quando le superfici di un prisma sono uniformi, calcola il limite interno per offset. Per colori misti sui lati o superfici inclinate, raggruppa intervalli di una griglia con passo massimo 0,08 mm, semplifica e ritaglia sul contorno. In assenza di una profondità esplicita, di gusci e di travi resta attiva la proiezione sui singoli movimenti descritta sopra.
- Come in [PrintObject.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintObject.cpp#L1952), un guscio di interfaccia confronta la stessa regione negli strati adiacenti. Per decidere dove servono ponti si usa anche il profilo completo di appoggio. Ogni regione conserva lo stato del riempimento dello strato precedente. Le sezioni identiche possono condividere il piano delle pareti.
- La [griglia degli incastri](../src/job/color/beams.rs) segue [InterlockingGenerator.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Feature/Interlocking/InterlockingGenerator.cpp#L44) e [VoxelUtils.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Feature/Interlocking/VoxelUtils.cpp#L24). Si lavora a coppie in una griglia ruotata, con celle larghe due travi e alte due gruppi di strati. L’intersezione delle zone dilatate identifica il contatto. Si escludono le celle prossime all’aria in funzione della distanza richiesta. In ogni cella la prima metà spetta alla prima regione e la seconda all’altra. Le due metà cambiano asse ogni gruppo di strati.
- I [test](../tests/colors.rs) verificano la precedenza sulle profondità laterali, il fondo appoggiato, i limiti dei parametri e la ripetibilità. Le prove geometriche controllano la conservazione dell’area, la separazione fra materiali, la fase delle travi, le superfici esterne e la traslazione del pezzo. Il piano considera il primo filamento come materiale predefinito della parete esterna per il confronto con le zone libere.
- Restano approssimati i dettagli sotto il passo della griglia, il recupero dei bordi sottili di `handleThinAreas`, la dilatazione vicino ai vertici e le interazioni fra tre o più materiali. Con regioni esplicite sono esclusi l’accorpamento verticale del riempimento e la riduzione locale delle pareti sui gradini. Il vaso mantiene un percorso continuo. Lo slicing con regioni conserva più geometria in memoria e applica limiti di lavoro. Il G-code resta destinato alla sola simulazione con un utensile.

Le sette chiavi riducono i campi inattivi in 3.744 degli stessi 11.473 preset accettati su 12.212. Il calo dopo l’ereditarietà è di 5.024 occorrenze. Le 326 simulazioni abbinate coprono 203 processi. Il G-code del cubo senza pittura è invariato su 73 profili di controllo.

## Stampanti a nastro

Il [profilo di prova](../examples/planning/belt.json) riprende la geometria dei tre file `fdm_belt_common.json` di Custom, IdeaFormer e Printcepts. Il nastro ruota il modello attorno a X di 45°. Il G-code applica la rotazione inversa, poi seleziona `rev_x`, `pos_z`, `pos_y` e infine trasforma la posizione nel telaio inclinato. Il percorso geometrico conserva la lunghezza usata per l’estrusione. Il profilo accetta anche una rotazione Y o Z, nessuna rotazione, angoli negativi e un’inclinazione indipendente del telaio.

### Prova riproducibile

Servono la versione Linux 2.5.4 di OrcaSlicer, il suo albero dei sorgenti, g++ con C++17 ed Eigen 3.4. Eseguire dalla radice del progetto.

```sh
cargo test --locked --test belt
cargo build --locked --release --examples
python3 -B scripts/fixtures.py fixtures
export RAYON_NUM_THREADS=2
python3 -B scripts/belt_benchmark.py /percorso/OrcaSlicer-2.5.4 --eigen /usr/include/eigen3 --csv benchmark.csv
python3 -B scripts/belt_cli.py /percorso/orca-slicer --repeats 3 --csv cli.csv
```

[Il confronto delle coordinate](../scripts/belt_benchmark.py) controlla le impronte SHA-256 dei nove file upstream e compila le funzioni C++ originali di rotazione, inversione, rimappatura e trasformazione del telaio. Il programma di prova fornisce i contenitori della configurazione, i tipi Eigen e la conversione in radianti. Usa la stessa origine e gli stessi massimi XYZ per entrambi i programmi. Su **3.744 punti** (4 assi inclusa l’identità, 26 coppie di angoli, 9 rimappature e 4 punti) la differenza massima per coordinata è 1,279 × 10⁻¹³ mm. Soglia 10⁻⁸ mm. Due esecuzioni hanno prodotto CSV identici.

[Il confronto CLI](../scripts/belt_cli.py) usa il solido `cube.stl` da 8 × 8 × 2 mm. Imposta un solo perimetro Arachne da 0,4 mm, strati da 0,2 mm, zero riempimento, zero gusci orizzontali, nessun bordo e nessuna compensazione del piede. Per ciascuna estrusione positiva con spostamento XYZ, misura le coordinate iniziali e finali e somma E relativo. I movimenti di sola alimentazione sono esclusi. Le tre ripetizioni per configurazione hanno restituito metriche geometriche stabili.

| Configurazione | Casi | Strati per caso in entrambi i programmi | Scarto massimo sugli estremi XYZ |
|---|---:|---:|---:|
| Nessuna rotazione, Z a 90° | 2 | 10 | 0 mm |
| X o Y a ±30° | 4 | 28 | 0,00050 mm |
| X o Y a ±45° | 4 | 34 | 0,00042 mm |
| X o Y a ±60° | 4 | 39 | 0,00049 mm |
| X a 45°, telaio a −30° o 60° | 2 | 34 | 0,00042 mm |

Su **16 casi e 492 strati** la differenza massima di filamento per caso è 0,00123%. Con la configurazione X a 45° RustSlicer usa 18,92932 mm e OrcaSlicer 18,92913 mm. Prima di allineare la griglia al piano inclinato RustSlicer generava 35 strati e usava 19,372 mm. La correzione calcola la quota più bassa del nastro sotto l’ingombro ruotato, include il margine di 10 mm moltiplicato per il valore assoluto della pendenza e conserva la fase degli strati quando salta le sezioni vuote iniziali. Le sezioni troppo strette alle due estremità sono filtrate con il limite geometrico delle pareti.

La mediana dei 16 tempi mediani di CLI è 4,83 ms per RustSlicer e 194,27 ms per OrcaSlicer. I tempi includono l’avvio e l’esportazione. Il file è piccolo e i due programmi eseguono operazioni di inizializzazione diverse. Questi tempi non isolano il costo del motore di slicing. Il confronto verifica gli estremi e il materiale totale. Ordine dei segmenti, giunzioni e qualità fisica richiedono prove separate.

### Preset e limiti

Le nove chiavi hanno 19 dichiarazioni in quattro file della libreria FFF. Cinque macchine già accettate perdono sei campi inattivi ciascuna. Il profilo IdeaFormer IR3 V2 da 250 × 2.000 mm porta a 11.474 i preset accettati su 12.212. Il limite di 2.000 mm riguarda la lunghezza disegnata del piatto a nastro. Sul piatto rettangolare aperto il controllo del pezzo ammette Y da −100.000 a 100.000 mm e mantiene i vincoli fisici su X, altezza ed esclusioni. Restano i limiti di 5.000 strati e un milione di movimenti.

I profili da 0,4 mm di MyBeltPrinter, IdeaFormer IR3 V2 e BabyBelt Pro abbinati ai rispettivi processi da 0,20 mm producono tutti 34 strati sul cubo centrato. I 73 profili di controllo convenzionali producono un G-code identico byte per byte alla versione precedente. Passano anche i 14 confronti delle pareti e le 326 simulazioni suggerite dai cataloghi per 203 processi.

**Solo simulazione a utensile singolo.** I movimenti generati usano XYZ completi, segmenti lineari e sollevamento normale. Gli script ammessi conservano le proprie coordinate. L’anteprima resta nel piano di taglio. Per adesione, supporti e stima della torre sul nastro vedi la verifica seguente. L’anteprima dei limiti degli estrusori e le etichette delle singole parti su piatti multipli non sono convalidate per il telaio inclinato. Sono escluse le sequenze per oggetto con più pezzi e le zone anticollisione 3D.

## Brim, supporti e torre sul nastro

I tre confronti usano OrcaSlicer 2.5.4 per Linux o il codice della stessa versione. Il cubo misura 8 × 8 × 2 mm. Per rigenerare le tabelle dalla radice del progetto, dopo la [preparazione dei modelli](../scripts/fixtures.py), indica l’eseguibile CLI e la radice dei sorgenti estratti.

```sh
cargo build --locked --release --example inspect
export RAYON_NUM_THREADS=2
python3 -B scripts/belt_adhesion_cli.py "$orca" --csv brim.csv
python3 -B scripts/belt_support_cli.py "$orca" --csv support.csv
python3 -B scripts/belt_prism_benchmark.py "$source_dir" --csv prism.csv
```

### Adesione

Il [confronto dei bordi](../scripts/belt_adhesion_cli.py) usa una parete Arachne da 0,4 mm senza superfici piene né riempimento, strati da 0,2 mm e distanza dal pezzo nulla salvo dove indicato. Misura i tratti di estrusione del brim in XYZ e somma E in modalità relativa. Le sette rotazioni sono X a 15°, 30°, ±45° e 60° e Y a ±45°. Come in [BeltBrim.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/BeltBrim.cpp), il bordo segue l’impronta sul piano inclinato. Il motore calcola le distanze sulla superficie e riporta le strisce sulla griglia degli strati. Anche le sezioni iniziali troppo strette per una parete contribuiscono all’impronta.

| Estensione e modalità | Lunghezze uguali a 0,00001 mm | Scarto massimo assoluto |
|---|---:|---:|
| Anteriore 2 mm | 7/7 | 0 mm |
| Solo laterale 1 mm per lato | 2/7 | 46 mm |
| Anteriore e laterale insieme | 7/7 | 0 mm |
| Insieme, bordo da 1,5 mm e distanza di 0,1 mm | 0/7 | 0,27504 mm |
| Insieme con `leading_edge_only` | 6/7 | 8 mm |

Il numero di strati coincide in 35 prove su 35 e la lunghezza in 22. Su X a 45° le due estensioni insieme producono 63 tratti e 126 mm in entrambi i programmi, con sette strati di bordo prima dei 34 del modello. Per il bordo servono 4,44499 mm di filamento in RustSlicer e 4,44514 in OrcaSlicer. Nel caso solo laterale a −45° su X e +45° su Y il taglio dei contorni produce 56 mm contro 10. A 15° su X con il bordo limitato al primo contatto si misurano 22 mm contro 30. Restano da allineare questi tagli e la discretizzazione dei raccordi. Il profilo con bordo dipinto usa l’involucro esterno. Le prove non coprono una pittura manuale, il raft o la modalità vaso.

### Piano di appoggio dei supporti

Il [confronto dei supporti](../scripts/belt_support_cli.py) usa X a 45° e una soglia di 55°. Per ogni coppia la tabella riporta i millimetri di filamento di base e interfaccia sommati, in ordine RustSlicer / OrcaSlicer. Il CSV separa le due quantità.

| Modello e stile | −0,1 mm | 0 mm | +1,5 mm | +20 mm |
|---|---:|---:|---:|---:|
| Cubo, snug | 0,76 / 4,42 | 0,74 / 3,73 | 0,24 / 1,11 | 0 / 0 |
| Sbalzo, snug | 49,21 / 67,23 | 49,01 / 64,29 | 28,57 / 34,05 | 0 / 0 |
| Cubo, tree_slim | 17,94 / 18,81 | 17,15 / 21,43 | 8,62 / 0 | 0 / 0 |
| Sbalzo, tree_slim | 112,31 / 85,97 | 111,49 / 84,49 | 73,37 / 39,79 | 0 / 0 |

Quattro ulteriori prove a −10 mm danno errore −102 in OrcaSlicer per percorsi fuori dall’area. RustSlicer consente ancora la simulazione. Il CSV lascia vuote le misure di riferimento mancanti. Il piano di [BeltFloorContext.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/BeltFloorContext.cpp) è il riferimento per il margine. RustSlicer ritaglia corpo e interfacce già costruiti prima di generare i tratti. Gli alberi non cercano ancora nuovi punti di appoggio sul nastro, la base resta limitata all’area disegnata e mancano strati di soli supporti precedenti al modello. Il margine non sposta il pezzo.

### Torre e bilancio dello spurgo

Il [benchmark C++17](../scripts/belt_prism_benchmark.py) verifica l’impronta SHA-256 di [BeltPurgeTower.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/BeltPurgeTower.cpp) ed estrae i calcoli geometrici in un programma senza interfaccia grafica. Combina X e Y, 30°, 45° e 60°, larghezze richieste di 1, 25, 35 e 75 mm, due o tre filamenti fisici e spurgo fisso o a matrice. Il cubo è centrato su 220 × 220 mm. In **96 casi su 96** coincidono numero di isole, larghezza, volume massimo di cambio, altezza, lunghezza e coordinate del centro. Lo scarto massimo misurato è zero.

La capacità è una stima indipendente. A ogni strato RustSlicer interseca il prisma a metà spessore, applica il fattore 0,85 e assegna il volume dopo le altre destinazioni di spurgo. Un conflitto con l’area di stampa, le esclusioni o l’ingombro del modello azzera la capacità. Si verifica in tutti i casi che il volume richiesto sia uguale alla somma di volume già assegnato, torre e residuo esterno entro 0,0000001 mm³. Con [belt-floor.json](../examples/planning/belt-floor.json) e [belt-purge.json](../examples/planning/belt-purge.json) il piano stima 57 cambi e 2.155,5 mm³ assorbiti da due isole da 17 mm, distanti 1 mm, alte 17,617 mm e lunghe 64,827 mm. La verifica C++ riguarda il dimensionamento. Sono esclusi la sequenza dei cambi, la capacità effettiva e i percorsi della torre. **Il G-code rimane una simulazione a utensile singolo.**

Due esecuzioni hanno prodotto CSV identici per i tre benchmark. I 16 casi di cinematica conservano tutti i 492 strati della CLI. Su tre ripetizioni per caso, la mediana dei tempi mediani è 4,00 ms in RustSlicer e 201,48 ms in OrcaSlicer, compreso l’avvio dei processi. Questi tempi riguardano il cubo senza le nuove funzioni. I tre profili ufficiali del nastro generano ancora 34 strati ciascuno.

### Copertura dei profili

Le sei opzioni sono assenti dai 14.875 file originali esaminati. Il numero di preset accettati resta 11.474 su 12.212. Restano validi 328 abbinamenti su 519 e riescono le 326 simulazioni selezionate con 203 processi distinti. I 73 G-code di controllo a oggetto singolo sono identici alla versione precedente. Il catalogo conta ora 567 chiavi attive, 185 di profilo e 54 di preset. Le [76 chiavi inattive](options.md) riguardano la resina. Questa classificazione riguarda il lettore delle opzioni. Una chiave può avere effetti parziali o limitati all’analisi offline.

## Piano SLA e maschere

Il primo blocco per la resina usa un modello orientato, centrato sullo schermo e appoggiato a quota zero. Il [profilo di esempio](../examples/planning/resin.json) esercita tutte le 41 nuove opzioni. Otto descrivono il profilo e il materiale e 33 incidono sulla stima, sulla convalida o sulla maschera. In modalità FFF le opzioni SLA sono segnalate come inattive. Nel piano SLA la voce `ignored` elenca le chiavi non utilizzate.

### Come ripetere il confronto

Il [benchmark](../scripts/resin_benchmark.py) richiede Python con Pillow, un compilatore C++17 e gli header AGG. Le prove sono state eseguite su Linux con Pillow 13 e il pacchetto Debian `libagg-dev` 2.7.0.r145. Indicare in `source_dir` la radice dei sorgenti OrcaSlicer 2.5.4. Lo script controlla i file C++ tramite SHA-256 prima di compilarne i frammenti di riferimento.

```sh
cargo build --locked --release --example inspect
cargo test --locked --test resin
export RAYON_NUM_THREADS=2
python3 -B scripts/resin_benchmark.py "$source_dir" --agg /usr/include/agg2 --out risultati-sla
```

Il confronto esegue il codice C++ di riferimento senza avviare l’interfaccia grafica o esportare un archivio di stampa. RustSlicer legge gli STL generati dal benchmark e genera il piano JSON oppure il PNG. Per il riferimento si forniscono direttamente le aree analitiche o i vertici noti delle sezioni. Questo isola gli algoritmi di pianificazione e proiezione. La prova non copre il taglio di una mesh complessa da parte di OrcaSlicer.

### Esposizione e consumo

Il riferimento usa la griglia e il calcolo dei tempi di [SLAPrintSteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrintSteps.cpp#L530) in ordine di quota. Le tre coppie di spessori iniziale e normale sono 0,1/0,05, 0,3/0,2 e 0,2/0,1 mm. Vengono provate le coppie di esposizioni 26/2, 5/5, 1/4 e 15/10 secondi, transizioni di 3, 10 e 20 strati, soglie di 0%, 18,75%, 25% e 50%. Lo schermo misura 16 × 16 mm. Il quadrato da 8 × 8 mm e la versione con foro passante da 4 × 4 mm occupano esattamente il 25% e il 18,75% dello schermo.

| Misura | Esito |
|---|---:|
| Piani con lo stesso numero di strati rapidi e lenti | 288/288 |
| Durate per strato coincidenti | 6.432/6.432 |
| Scarto massimo sul tempo totale | 0 s |
| Scarto massimo sul volume | 0,00000229 mm³ |

OrcaSlicer memorizza lo spessore di ciascuna sezione in precisione singola. RustSlicer mantiene lo spessore nominale in doppia precisione. La prima esposizione si ripete per tre strati. Se il valore iniziale supera quello normale, il decremento per strato è la differenza divisa per `faded_layers + 1`. Altrimenti si passa direttamente al valore normale. Il confronto con `area_fill` include l’uguaglianza tra i casi rapidi. La [convalida](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrint.cpp#L680) distingue i limiti iniziali da quelli normali. L’impostazione `material_print_speed` alimenta il metadato [expUserProfile](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Format/SL1.cpp#L410).

Le stime economiche sono calcoli locali. La massa è il volume in ml moltiplicato per la densità in g/ml. Il costo è la frazione di flacone consumata moltiplicata per il prezzo. Il peso indicato sul flacone serve a verificare la coerenza di densità e volume. I test coprono anche le precedenze delle [correzioni storiche](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L10566), il fattore combinato per asse, la crescita del contorno con riduzione del foro e la compensazione progressiva della base. Le correzioni dimensionali non sono confrontate numericamente con il motore C++ su forme arbitrarie.

### Maschere a 8 bit

Il confronto usa [RasterBase.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/RasterBase.hpp#L73), [SL1.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Format/SL1.cpp#L482) e [AGGRaster.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/AGGRaster.hpp). Per AGG di Debian il programma di prova assegna i percorsi a variabili prima di passarli per riferimento a `add_path`. Ogni configurazione combina orientamento verticale o orizzontale, quattro combinazioni di specchiatura e gamma 0, 0,5 o 1. Lo schermo misura 20 × 12 mm. Il foro è decentrato e il triangolo scaleno presenta tre inclinazioni diverse.

| Modello | Risoluzione iniziale | Maschere con tutti i pixel uguali | Pixel confrontati |
|---|---|---:|---:|
| Quadrato con foro | 200 × 120 | 24/24 | 576.000 |
| Quadrato con foro | 203 × 121 | 24/24 | 589.512 |
| Triangolo | 200 × 120 | 24/24 | 576.000 |
| Triangolo | 203 × 121 | 24/24 | 589.512 |

Una prima implementazione a otto campioni verticali differiva su 8.333 pixel, inclusi otto con gamma zero. L’integrazione dell’area dei trapezi sulla griglia a 1/256 di pixel azzera le differenze su **2.331.024 pixel**. Si confrontano i livelli di grigio dopo la decodifica PNG. I CSV dei due benchmark sono identici tra due esecuzioni.

### Limiti e regressioni

Questa prima serie di prove considera un solido senza elevazione, base, supporti, fori di drenaggio o svuotamento. Per confrontarlo con OrcaSlicer occorre disattivare esplicitamente le opzioni predefinite `pad_enable` e `supports_enable` nel riferimento. Per questo motivo i tempi e il volume si riferiscono unicamente al modello. Non si generano archivi macchina. I limiti locali comprendono 5.000 strati, spessori da 0,001 a 10 mm, display da 1 a 1.000 mm per asse e da 100 a 32.768 pixel per lato, con un massimo complessivo di 64 milioni di pixel. Le maschere vengono calcolate singolarmente. La finestra desktop mostra una copia ridotta a 1.024 pixel sul lato maggiore.

Prima di aggiungere la base, il catalogo riportava 600 opzioni attive, 193 di profilo, 54 di preset e 35 inattive. Il controllo sui profili FFF conferma 11.474 preset accettati su 12.212 e 328 combinazioni valide su 519. Le 326 simulazioni selezionate con 203 processi distinti riescono. Su 73 profili di controllo i G-code FFF sono identici alla versione precedente.

## Base SLA

Il [profilo di prova](../examples/planning/resin-pad.json) imposta il fondo a 1 mm, il bordo rialzato a 0,5 mm e la pendenza a 60°. Il modello è centrato e privo di supporti. Il piano aggiunge `pad_mm3`, `pad` e, per ogni strato, le aree `model_mm2` e `pad_mm2`. La loro somma determina il passaggio dall’inclinazione veloce a quella lenta. Le informazioni su prezzo e massa usano il consumo complessivo.

| Cubo da 8 × 8 × 2 mm | Sollevamento | Strati | Pezzo | Base | Tempo |
|---|---:|---:|---:|---:|---:|
| Base sotto il modello | 1 mm | 59 | 128 mm³ | 131,266 mm³ | 925 s |
| Cornice attorno al modello, ovunque | 0 mm | 39 | 128 mm³ | 84,357 mm³ | 625 s |

[SLAPrintSteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrintSteps.cpp#L727) ricava l’impronta dalle sezioni alla base del pezzo quando mancano supporti o la base circonda il modello. Il campionamento usa il passo normale entro la somma di spessore e altezza del bordo. Su un prisma a sezione costante basta un taglio. Come in [ConcaveHull.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/ConcaveHull.cpp), si usano i centri dei rettangoli di ingombro delle isole. La soglia di unione è la distanza richiesta più 3,6 volte lo spessore. Una doppia compensazione arrotonda il profilo esterno. Le sezioni della parete inclinata e della cavità vengono ricavate direttamente a ogni quota.

In modalità `pad_around_object`, la base esclude l’impronta allargata della distanza dal pezzo. Gli incavi nell’impronta formano i connettori. [Pad.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/Pad.cpp#L230) elimina le parti senza piedi di supporto quando `pad_around_object_everywhere` è disattivato. In assenza di supporti la cornice risulta quindi vuota. I connettori penetrano nel pezzo ma il loro volume comune viene attribuito una sola volta al modello.

### Confronto delle sezioni

Il [benchmark della base](../scripts/resin_pad_benchmark.py) richiede le stesse dipendenze Python della prova SLA ed Eigen 3.4. Usa i sorgenti di OrcaSlicer 2.5.4 e la versione di Clipper2 inclusa in `deps_src`.

```sh
cargo build --locked --release --example inspect
cargo test --locked --test resin_pad
export RAYON_NUM_THREADS=2
python3 -B scripts/resin_pad_benchmark.py "$source_dir" --eigen /usr/include/eigen3 --csv pad.csv
python3 -B scripts/fixtures.py fixtures
python3 -B scripts/resin_pad_fixtures.py > fixtures_pad.csv
```

Il programma C++ estrae dal sorgente originale la configurazione, la convalida, il calcolo dell’estensione, la costruzione dei connettori e la chiusura del contorno. In questa prova seriale le allocazioni di Clipper2 usano la libreria standard. L’impronta di riferimento è un quadrato noto di lato 8 mm. Per il confronto delle aree si intersecano analiticamente le pareti parallele ai punti medi degli strati da 0,1 mm. La verifica riguarda queste formule e le sezioni, senza passare per la triangolazione della base o per un archivio macchina.

| Configurazione | Casi | Strati | Scarto massimo sul volume della base |
|---|---:|---:|---:|
| Base sotto il pezzo | 24 | 696 | 0,003047 mm³ |
| Cornice senza connettori o filtrata | 72 | 1.440 | 0,003051 mm³ |
| Cornice con connettori | 96 | 1.920 | 0,003051 mm³ |

Le 192 combinazioni valide comprendono spessori di 0,6 e 1,2 mm, bordi rialzati di 0 e 0,4 mm, pendenze di 45°, 60° e 90°, estensioni di 1,6 e 2,4 mm e otto modalità di contatto. Il numero di strati, il sollevamento e il conteggio dei connettori coincidono in ogni caso. Su 4.056 strati lo scarto massimo di area è 0,002358 mm². Tra i casi con volume di riferimento positivo lo scarto relativo massimo è 0,00419%. Tre casi aggiuntivi con bordo insufficiente sono rifiutati da entrambe le convalide.

Inizialmente i punti di tangenza allineati lungo un lato venivano interpretati come angoli e alteravano il passo dei connettori. Eliminando questi punti prima della distribuzione, i conteggi coincidenti passano da 168 a 192 e lo scarto massimo di volume scende da 2,49613 a 0,003051 mm³.

### Controlli interni e limiti

Il [controllo su 12 modelli](../scripts/resin_pad_fixtures.py) combina le due disposizioni della base su archi, boccola, staffa, sbalzo, cilindro, aletta, foro, isole separate, scanalatura, cuneo e cubo. Nei 24 piani con 1.416 strati complessivi la somma delle aree per gli spessori coincide con il consumo dichiarato entro 0,000001 mm³. La differenza relativa massima fra l’area geometrica del primo strato e quella ricostruita dai livelli di grigio del PNG è 0,03866%, sul cuneo con cornice. Questo è un controllo interno di RustSlicer. I 288 piani e le 96 maschere del confronto precedente conservano i risultati con `pad_enable` disattivato.

Le prove C++ non coprono impronte concave, isole annidate o il collegamento ai piedi dei supporti. L’ordine dei vertici può modificare la posizione dei connettori. La simulazione limita la base a 20.000 connettori, richiede spessore positivo e riutilizza la griglia del modello sollevato. Un bordo più alto della sommità del pezzo non aggiunge esposizioni sopra l’ultima quota del modello.

## Supporti SLA

La [simulazione](../src/profile/resin/tree.rs) usa la stessa griglia di esposizione per pezzo, base e supporti. Quando la base è sotto il modello, i piedi poggiano sul fondo pieno e determinano l’impronta. Con una base attorno al pezzo l’elevazione è zero. La distanza di sicurezza dei piedi deve coprire lo spazio fra modello e base. Senza base attorno al pezzo, il sollevamento deve essere sufficiente per la testa. Sono gli stessi controlli di [SLAPrint.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrint.cpp#L641).

Il campionamento delle zone nuove usa l’area di riferimento di 11,1 mm² per punto al 100% in [SupportPointGenerator.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportPointGenerator.hpp#L38). RustSlicer distribuisce i candidati su una griglia e verifica la distanza dai contatti già accettati. Per le aree sottili prive di candidati cerca un punto interno. Un ostacolo può richiedere un diametro ridotto o un appoggio sulla sommità di una sezione già stampata. La modalità limitata al piatto scarta quest’ultimo caso.

Il piano aggiunge ai volumi del pezzo e della base la parte dei supporti che resta dopo le sottrazioni geometriche. Le tre aree determinano l’inclinazione, la resina, il peso e il costo. Il [profilo di esempio](../examples/planning/resin-support.json) usa 10 mm di sollevamento oltre a 2 mm di base. Sul cubo da 8 × 8 × 2 mm genera quattro pilastri e otto collegamenti.

### Prove riproducibili

Servono Python con Pillow, g++ con C++17, Eigen 3.4 e i sorgenti di OrcaSlicer 2.5.4. Gli script verificano l’impronta SHA-256 dei file C++ prima dell’estrazione.

```sh
cargo build --locked --release --example inspect
cargo test --locked --test resin_support
python3 -B scripts/resin_support_benchmark.py /percorso/OrcaSlicer-2.5.4 --eigen /usr/include/eigen3 --csv support.csv
python3 -B scripts/resin_link_benchmark.py /percorso/OrcaSlicer-2.5.4 --eigen /usr/include/eigen3 --csv links.csv
python3 -B scripts/resin_support_fixtures.py > fixtures_support.csv
```

Il [confronto dei pilastri](../scripts/resin_support_benchmark.py) compila la conversione `make_support_cfg` e le funzioni `sphere`, `pinhead`, `cylinder` e `halfcone` di [SupportTreeMesher.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportTreeMesher.cpp). Il programma di prova fornisce i contenitori della configurazione e delle mesh, posiziona un singolo pilastro verticale e integra le sezioni triangolari alla mezzeria di ogni strato di 0,05 mm. La simmetria assiale permette di unire le sezioni concentriche prendendo la maggiore. All’altezza del modello il contatto è interamente interno al solido. La densità dell’1% nell’esempio Rust isola un contatto. Si confrontano otto valori geometrici, l’area di ogni sezione libera e il volume totale di supporto.

| Misura | Risultato |
|---|---:|
| Combinazioni di testa, pilastro, piede ed elevazione | 81 |
| Conversioni dei parametri entro 10⁻¹² | 648 su 648 |
| Sezioni confrontate | 11.880 |
| Scarto massimo di area | 0,000000979 mm² |
| Scarto massimo di volume | 0,000000578 mm³ |
| Scarto relativo massimo di volume | 0,00000409% |

La prima approssimazione usava la tangente ideale tra due sfere. Il codice C++ forma ciascuna calotta con anelli distanziati uniformemente in quota e unisce due anelli con un tronco di cono. Il calcolo Rust interpola gli stessi anelli con 45 vertici. Lo scarto residuo include le differenze di precisione delle coordinate e delle quote.

Il [confronto dei collegamenti](../scripts/resin_link_benchmark.py) compila `interconnect` di [SupportTreeBuildsteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportTreeBuildsteps.cpp#L315). Il programma fornisce due pilastri verticali di uguale altezza, spazio libero tra i due e un contatore dei segmenti. Il modello Rust ha due quadrati da 2 mm di lato, distanti 4 o 6 mm fra i centri. Si provano 30°, 45° e 60°, elevazioni di 8, 12 e 16 mm, distanze massime di 5 e 10 mm e le tre modalità. Nei 144 casi il numero di segmenti coincide con il C++, per un totale di 215 collegamenti.

Il [controllo interno](../scripts/resin_support_fixtures.py) su 12 modelli con le tre modalità verifica il bilancio di resina e ricostruisce l’area della sezione a 6 mm dai livelli di grigio del PNG. Nei 36 piani con 10.404 strati la differenza relativa massima fra area ricostruita e area geometrica è 0,08230%. Le due esecuzioni producono gli stessi CSV.

### Limiti e prossime priorità

Le prove C++ isolano la geometria dei pilastri e il numero di collegamenti. Restano da confrontare la posizione automatica dei punti, le normali, le diramazioni inclinate, gli ostacoli 3D e il volume dei collegamenti. La scelta dei punti non riproduce il campionamento di Poisson né la propagazione dei carichi. I pilastri sono verticali e la verifica degli ostacoli usa le sezioni del modello. I candidati scartati sono visibili nel rapporto. Anche con zero scarti il piano può lasciare aree senza sostegno.

La simulazione applica il limite di lunghezza ai segmenti inclinati e il limite dei ponti al numero di pilastri vicini. OrcaSlicer usa questi due controlli anche per instradare le teste verso pilastri esistenti. In Rust il fattore di allargamento aumenta linearmente il raggio verso il piede. [SupportTree.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportTree.hpp#L57) indica ancora come incompleta la regola per i pilastri che confluiscono. Per contenere memoria e tempi il piano limita i pilastri a 4.096 e i tratti di collegamento a 20.000. L’anteprima è destinata all’ispezione e non produce un archivio macchina.

Dopo il blocco dei supporti il lettore riconosceva 878 chiavi, di cui 631 attive, 193 di profilo e 54 di preset. Le ultime quattro chiavi riguardavano lo svuotamento. La parità funzionale richiede anche il completamento delle opzioni parziali e delle funzioni senza chiave di profilo. Le 73 simulazioni FFF di controllo conservano lo stesso G-code. Restano validi 11.474 preset su 12.212 e 328 combinazioni su 519. Le 326 simulazioni selezionate con 203 processi distinti riescono.

Il confronto FFF con la CLI di OrcaSlicer 2.5.4 copre 14 casi di pareti Arachne e Classic. Sugli output arrotondati lo scarto massimo della larghezza media è 0,0001 mm e quello della lunghezza è 0,05 mm, entrambi sull’aletta `fin`. Lo scarto di filamento sullo stesso caso è 0,0036 mm. Il file `results/walls.log` riporta anche i tempi di un singolo avvio della CLI per caso, comprensivi del caricamento. Per misurare le prestazioni del solo algoritmo servono più ripetizioni e misure interne.

## Svuotamento SLA

Le quattro impostazioni di [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L9721) agiscono prima dei supporti. [Hollowing.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/Hollowing.cpp#L79) usa la qualità per passare da 3,5 a 8 campioni per mm. La prima superficie interna dista dalla parete esterna lo spessore richiesto più la distanza di chiusura. Una seconda operazione amplia la cavità della sola distanza di chiusura. Questa combinazione esclude dettagli troppo stretti per ospitare il volume interno.

[RustSlicer](../src/profile/resin/hollow.rs) unisce le sezioni identiche contigue in intervalli di quota. I piani di campionamento separano le facce orizzontali per preservare i gradini e i vuoti. Per una sfera di raggio `R` e un intervallo distante `dz` dal centro, il raggio dell’offset orizzontale è `sqrt(R² − dz²)`. L’erosione interseca le sezioni ridotte degli intervalli raggiunti dalla sfera. La dilatazione unisce le sezioni allargate. Le cavità si sottraggono prima delle correzioni dimensionali. Supporti e maschere condividono la stessa sezione cava anche quando il modello è sollevato.

Gli [11 test](../tests/resin_hollow.rs) verificano fra l’altro il guscio di un cubo da 8 mm con pareti da 1 mm. La cavità misura 216 mm³ e il guscio 296 mm³. Con chiusura di 1 mm la cavità ha la forma di un cubo da 4 mm dilatato da una sfera di raggio 1 mm. La verifica analitica ammette 0,4 mm³ di scarto su questa forma arrotondata. Altre prove coprono un foro passante, due parti separate in quota, pareti inclinate, traslazione, supporti interni, correzioni e limiti del profilo.

### Confronto con OpenVDB

Il [benchmark](../scripts/resin_hollow_benchmark.py) estrae le funzioni di [OpenVDBUtils.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/OpenVDBUtils.cpp) e la parte di `generate_interior` che calcola la scala e chiama `generate_interior_verbose`. Verifica i sorgenti di OrcaSlicer 2.5.4 tramite SHA-256. Fornisce una sola componente connessa per modello, i contenitori della mesh, le callback di avanzamento e l’integrazione del volume dei triangoli. La misura C++ precede l’inversione delle normali e la semplificazione finale. In Rust si sommano le aree rimosse sulle sezioni moltiplicate per lo spessore di 0,05 mm.

Prova eseguita su Debian 13 con Python, Pillow, g++ in C++17, Eigen 3.4, OpenVDB 10.0.1, Boost, Imath e TBB. Il comando usa i nomi delle librerie condivise di questa distribuzione. Solo il confronto C++ dipende da OpenVDB.

```sh
cargo build --locked --release --example inspect
cargo test --locked --test resin_hollow
python3 -B scripts/resin_hollow_benchmark.py /percorso/OrcaSlicer-2.5.4 --eigen /usr/include/eigen3 --csv hollow.csv
```

Per ciascun modello si combinano pareti da 1 e 1,5 mm, qualità 0, 0,5 e 1 e chiusure da 0, 0,5 e 1 mm. I 72 piani coprono 11.340 strati. Entrambi i calcoli trovano una cavità in 54 casi. Su questi lo scarto relativo mediano del volume rimosso è **1,08156%**. I 18 casi senza cavità sono esclusi dal calcolo percentuale. La soglia di regressione dello script è il 5% per questa serie.

| Modello | Casi | Scarto massimo in mm³ | Scarto relativo massimo |
|---|---:|---:|---:|
| Cubo da 10 mm | 18 | 19,7657 | 4,60276% |
| Prisma 16 × 16 × 10 mm con foro quadrato da 4 mm | 18 | 32,8027 | 2,63630% |
| Tronco di piramide quadrata da 12 a 8 mm, alto 10 mm | 18 | 7,0594 | 1,88376% |
| Lastra 8 × 8 × 1,5 mm | 18 | 0 | Nessuna cavità |

Il massimo relativo riguarda il cubo con qualità 0, spessore 1,5 mm e chiusura 0,5 mm. OpenVDB ricostruisce una superficie su voxel. Rust mantiene spigoli netti sugli intervalli prismatici e approssima le pareti variabili con sezioni a quote discrete. Lo scarto riportato riguarda il volume della cavità. Non costituisce una garanzia sullo spessore locale o sulla quantità di resina liquida intrappolata. Il piano limita la griglia a 5.000 sezioni, con limiti aggiuntivi sul numero di coordinate e sulle operazioni geometriche. Mancano ancora fori di drenaggio, esportazione della mesh cava e archivio di stampa.

### Dal catalogo alle funzioni

Il catalogo 2.5.4 contiene 882 chiavi riconosciute. Delle 76 SLA, 68 agiscono sull’anteprima e otto descrivono il profilo. Nel totale figurano 635 chiavi attive, 193 di profilo e 54 di preset. Con lo svuotamento disattivato, i PNG di controllo di solido, base e supporti sono identici alla versione precedente. Restano invariati i 73 G-code FFF di controllo. Le 326 simulazioni con 203 processi distinti riescono.

La [classificazione](../scripts/preset_backlog.py) usa gli esiti di `preset_library_audit.py` e `preset_pair_audit.py`. I 738 rifiuti su 12.212 preset selezionabili comprendono 205 processi che si risolvono selezionando una macchina dichiarata compatibile. Le [priorità](options.md) raggruppano i primi errori per tipo di intervento. Il CSV delle chiavi inattive contiene solo l’intestazione. Il file `rejected.csv` conserva per ogni preset rifiutato il fornitore, il primo errore e l’esito di un eventuale abbinamento.

```sh
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv --presets catalog.csv pairs.csv rejected.csv > options.md
```

## Formati e preferenze dei preset

La [libreria](../src/profile/presets/formats.rs) normalizza le dichiarazioni numeriche prima dell’ereditarietà. I documenti di progetto e le stringhe di G-code mantengono il proprio contenuto. La prova usa i 72 cataloghi dei produttori della versione 2.5.4. La scansione dei file singoli e quella dei manifesti concordano su tutti i 12.212 nomi selezionabili.

| Primo ostacolo nella versione precedente | Stampanti recuperate | Processi recuperati | Materiali recuperati |
|---|---:|---:|---:|
| Spazi nei campi numerici | 2 | 2 | 0 |
| Coppie XY per la griglia del piatto e offset con X maiuscola | 8 | 0 | 0 |
| Velocità assolute con suffisso percentuale | 0 | 3 | 0 |
| Distanza di taglio nulla con entrambe le opzioni disattivate | 8 | 0 | 0 |
| Preferenze in una stringa con più nomi | 2 | 0 | 0 |
| Processo predefinito assente, alternativa compatibile con avviso | 29 | 0 | 0 |
| Diametro della siringa | 2 | 0 | 39 |
| Totale | 51 | 5 | 39 |

Il [controllo delle differenze](../scripts/preset_recovery_audit.py) conserva gli 11.474 preset già accettati. Diventano validi 904 profili macchina, 2.964 processi e 7.701 materiali. I 95 nuovi casi generano sul cubo 1.171 strati e 53.027 movimenti XY con campo E. Due esecuzioni danno gli stessi risultati, inclusi gli hash del G-code. Ogni prova seleziona un solo preset e usa le sue preferenze e i valori iniziali per i campi omessi. Una prova con il solo materiale non certifica la compatibilità con una macchina particolare. Degli 11.569 preset accettati, 389 generano avvisi e 9.732 contengono almeno una chiave senza effetto sulla simulazione.

### Importazione e scelta del processo

- [Config.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Config.hpp#L933) legge il prefisso numerico dei valori in virgola mobile. Nei tre processi Flashforge Guider 2s, `sparse_infill_speed` e `support_speed` sono `100%`. In [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L7628) sono velocità assolute. La libreria importa 100 mm/s e conserva le percentuali effettive come `internal_bridge_speed`. Suffissi arbitrari rimangono errori.
- Per `bed_mesh_min`, `bed_mesh_max` e `bed_mesh_probe_distance` sono ammesse anche coppie JSON di numeri finiti. Per `extruder_offset` la libreria estende la [sintassi dei punti](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Config.hpp#L1620) leggendo entrambe le coordinate anche con X maiuscola. I valori per utensili diversi restano separati.
- La distanza nulla di Anycubic viene conservata solo quando `enable_long_retraction_when_cut` e `long_retractions_when_cut` sono entrambi esplicitamente a zero. Negli altri casi si applica [l’intervallo da 10 a 18 mm](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L6182). Le velocità di ventilazione a 255 restano fuori dal [limite percentuale](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L2395).
- Prima di separare i nomi con `;` si controllano nome completo e alias. Si rispettano i nomi fra virgolette. Il primo nome deve esistere. In assenza del processo predefinito della macchina, il criterio locale si ispira a [PreferedPrintProfileMatch](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L8967). Per evitare scelte arbitrarie fra produttori, Rust richiede una lista o condizione verificata e un profilo combinato valido senza avvisi. Fra le alternative visibili prende la prima in ordine alfabetico. Un processo scelto esplicitamente, una preferenza del progetto o un errore di ereditarietà impediscono la sostituzione. L’avviso è temporaneo. Il JSON conserva la preferenza originale e il nome selezionato. Il criterio locale non riproduce lo stato di selezione della GUI di OrcaSlicer.

### Diametro della siringa

Il [calcolo dell’area](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Extruder.hpp#L76) usa πd²/4. Il volume depositato diviso per quest’area determina i millimetri di avanzamento. I materiali FELIX Food dichiarano un diametro di 25,4 mm in 24 casi e 31,22 mm in 15. Il limite superiore locale di simulazione passa da 5 a 100 mm, anche nell’analisi dei cambi. Rimane il minimo locale di 0,5 mm. [OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L12488) verifica un minimo di 1 mm. Il diametro equivalente dei pellet conserva i limiti precedenti.

Il [confronto con la CLI ufficiale](../scripts/feed_diameter_benchmark.py) somma l’avanzamento delle pareti esterne su dieci strati e ricava il volume dalle quote E dei due G-code. Combina cubo, staffa e foro, generatori Arachne e Classic, E assoluto e relativo, diametri 1,75, 25,4 e 31,22 mm. Sui 36 casi lo scarto relativo mediano è 0,025%. Nei 24 casi con siringa è 0,074%. Il massimo è 0,56% sul foro Arachne con E relativo e diametro 25,4 mm, con 34,011 mm³ contro 34,203 mm³. La prova isola il diametro su geometrie comuni. Non verifica il comportamento fisico di una pasta alimentare. La macchina FELIX da 2 mm supera ora il controllo del diametro ma resta fuori dai limiti del primo strato.

### Controlli incrociati

Fra i 643 rifiuti residui, 215 processi superano il controllo con almeno una macchina compatibile. Le coppie accettate sono 338 su 514. La ricerca tramite cataloghi propone 336 combinazioni senza avvisi per 213 processi. Tutte le 336 combinazioni generano G-code sul cubo. Il gruppo di processi esaminato comprende solo quelli rifiutati singolarmente e varia quando cambia l’importazione. I 73 G-code di controllo coincidono byte per byte con la versione precedente. Superati anche i 14 confronti delle pareti con la CLI 2.5.4.

Usare lo stesso archivio upstream per entrambi i cataloghi. Generare `previous-catalog.csv` con `preset_library_audit.py` nella versione precedente. Il percorso `profiles` indica la directory estratta `resources/profiles`. Tutti i G-code di Rust sono destinati alla simulazione.

```sh
python3 -B scripts/preset_library_audit.py "$archive" --csv catalog.csv
python3 -B scripts/preset_recovery_audit.py "$profiles" previous-catalog.csv catalog.csv --csv recovery.csv
python3 -B scripts/preset_pair_audit.py "$archive" catalog.csv --csv pairs.csv
python3 -B scripts/preset_vendor_audit.py "$profiles" catalog.csv --csv vendors.csv
python3 -B scripts/preset_slice_audit.py "$profiles" vendors.csv --csv slices.csv
python3 -B scripts/feed_diameter_benchmark.py "$orca" --csv feed.csv
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

## Ugelli di grande diametro e abbinamenti

RustSlicer importa 11.617 dei 12.212 preset selezionabili in OrcaSlicer 2.5.4. I 72 manifesti e la scansione dei file singoli concordano su ciascun esito. Tutti gli 11.569 preset precedenti superano ancora il controllo di importazione. Il controllo segnala avvisi su 441 dei profili accettati. In 9.775 resta almeno una chiave senza effetto sulla simulazione. La verifica del G-code richiede anche il modello e la configurazione della stampante.

| Prova | Risultato |
|---|---|
| Importazione per categoria | 947 stampanti, 2.969 processi e 7.701 materiali |
| Nuovi preset importabili | 43 stampanti e 5 processi |
| Simulazione dei 48 nuovi casi | 41 direttamente sul cubo da 8 × 8 × 2 mm, 5 sullo stesso cubo con la macchina selezionata automaticamente e 2 su un campione da 64 × 64 × 16 mm |
| Regressioni sulle pareti Arachne e Classic | 14 confronti superati con la CLI ufficiale |
| G-code dei 73 profili di controllo | Identici byte per byte alla versione precedente |

### Dimensioni e volume

Il precedente massimo di 1,2 mm per la larghezza di linea impediva di usare più famiglie di ugelli. La [regola della larghezza massima](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/libslic3r.h#L78) usa cinque volte il diametro. [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L12642) riserva ai ponti un limite distinto. Nel [motore](../src/job.rs) il massimo proporzionale vale per linea generale, primo strato, entrambe le pareti, superfici, riempimenti, supporti e le due larghezze Locked Zag quando attive. Il minimo locale resta 0,15 mm. Il limite locale dell’ugello sale a 8 mm, il massimo nei cataloghi a ugello singolo. Il desktop condivide questi limiti e permette di impostare anche il diametro del pistone fino a 100 mm.

[Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L2736) confronta le altezze del primo strato e degli strati successivi con il diametro effettivo. Il simulatore controlla entrambe le quote prima di generare percorsi. Un processo con nome privo di stampante e diametro può restare una bozza con avviso se supera il diametro iniziale di 0,4 mm. Restano attivi i controlli sulla sezione del cordone e sul ponte. Rust accetta ancora larghezza uguale allo spessore su un cordone ordinario, mentre il controllo upstream di diverse larghezze esplicite richiede un valore maggiore.

Il [confronto con la CLI di OrcaSlicer](../scripts/wide_benchmark.py) usa quadrati pieni e con foro, lato pari a venti diametri, una parete, quattro strati, altezza del 50% e larghezza del 120% del diametro. Gli ugelli misurano 1, 1,2, 1,6, 1,75, 2, 3, 4, 5 e 8 mm. Da 2 mm in su il diametro di alimentazione è 31,22 mm. Sui 36 casi Arachne e Classic, 144 strati in totale, le larghezze lette dal G-code coincidono con quelle richieste. Lo scarto relativo massimo è 0,0140% sulla lunghezza della parete e 0,0138% sull’avanzamento. Entrambi i massimi si osservano con foro e Arachne da 1,2 mm. Queste prove isolano le pareti. Non misurano la qualità fisica di estrusione né la portata sostenibile.

### Scelta automatica e limiti dei cataloghi

La [selezione facoltativa della stampante](../src/profile/presets/search.rs) richiede un processo con lista o condizione di compatibilità. Fra i risultati verificati senza avvisi privilegia il materiale predefinito e poi l’ordine alfabetico. Il selettore conserva la scelta esplicita del filamento. Il comando CLI accetta i soli selettori di processo ed eventuale filamento. La ricerca desktop avviene in background e aggiorna la selezione senza sostituire la bozza. Si tratta di una regola locale per la simulazione offline. Il confronto con la scelta esplicita misura la coerenza interna di RustSlicer.

Quando invece è la macchina a specificare un processo predefinito assente o riservato ad altre stampanti, la libreria può trovare un processo verificato e, se necessario, una variante dello stesso filamento per identificativo e tipo. Segnala ogni sostituzione. Per esempio Artillery M1 Pro 0.2 specifica un processo Genius da 0,4 mm con primo strato da 0,25 mm. Il risultato locale indica il processo High Quality da 0,06 mm e la variante PLA Basic per M1 Pro da 0,2 mm. Le scelte esplicite mantengono la precedenza. Rimangono differenze rispetto allo stato della sessione e alle preferenze gestite da [PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L8992).

- Fra i 595 rifiuti singoli ci sono 312 processi. Con le macchine dichiarate passano 388 delle 504 coppie provate, relative a 257 processi. Per due processi Flashforge Adventurer A5 restano avvisi. La ricerca senza avvisi offre 386 combinazioni per 255 processi. Sul cubo piccolo 384 generano percorsi. Le due Ginger G1 da 5 e 8 mm richiedono un modello più largo.
- Altri 43 processi importabili superano il diametro iniziale. Per 28 esiste un abbinamento automatico, inclusi i cinque processi nuovi. I 15 rimanenti richiedono una configurazione compatibile prima dello slicing. La verifica più restrittiva può quindi fermare simulazioni precedentemente accettate con un ugello troppo piccolo.
- [La verifica della scelta automatica](../scripts/auto_printer_audit.py) abbina 283 processi, di cui 50 con più candidati e 21 con variante del materiale. Per ugelli da 4 mm in su usa il campione più largo. I 283 G-code coincidono byte per byte con la scelta esplicita degli stessi preset su 1.540 strati. Anche i due nuovi preset macchina Ginger G1 da 5 e 8 mm generano percorsi sul campione grande.
- Dei 30 processi con errori di larghezza o altezza che rimangono rifiutati su tutte le macchine provate, 15 richiedono più estrusori o più valori per opzione. Dieci processi Creality e LONGER specificano strati da 0,24 o 0,28 mm con ugello da 0,2 mm. Cinque dipendono da una SeeMeCNC con altezza di estrusione di 2.100 mm contro il [limite upstream di 1.000](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L1165). Il [riepilogo delle priorità](options.md) registra la causa comune nella colonna `error_with_machine` del CSV e conserva l’errore originale.

Ripetere i controlli della sezione precedente con il catalogo prodotto dalla versione prima della modifica. Generare `recovery.csv` prima del confronto automatico.

```sh
python3 -B scripts/wide_benchmark.py "$orca" --csv wide.csv
python3 -B scripts/auto_printer_audit.py "$profiles" catalog.csv recovery.csv --csv auto.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv --presets catalog.csv pairs.csv rejected.csv > options.md
```

## Preferenze e conflitti dei preset

La scansione dei file di OrcaSlicer 2.5.4 passa da **11.617 a 11.622 preset importabili su 12.212**. Restano validi tutti i preset già accettati. Fra i 590 rifiutati singolarmente, 257 processi superano il controllo in coppia con una macchina. Su altri 48 preset lo slicing del cubo riesce dopo una scelta esplicita. Il controllo delle coppie verifica la configurazione prima della geometria. Le prove qui sotto producono G-code di simulazione, senza verifica su hardware.

### Materiale e processo predefiniti

[PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L9048) privilegia alias, preferenze della stampante e tipo di filamento. Il [risolutore locale](../src/profile/presets/formats.rs) restringe la sostituzione con ID diverso alla scelta della sola stampante, in assenza di una combinazione valida con lo stesso ID. Richiede un processo implicito mancante o incompatibile, un filamento la cui lista esclude la stampante, stesso produttore diverso da Generic, tipo e genitore uguali, compatibilità esplicita e un vincitore unico fra i candidati meglio classificati. Il controllo della nuova combinazione deve superare la validazione senza avvisi prima di aggiungere il messaggio che documenta la scelta. La ricerca di una stampante a partire da un processo mantiene la precedente regola di identità del materiale.

La [verifica dei 21 riferimenti mancanti](../scripts/preset_reference_audit.py) distingue quattro casi.

| Preset | Esito sul cubo da 2 mm di altezza |
|---|---|
| 5 Volumic Performance | 100 strati complessivi, identici alla selezione esplicita. Il processo diventa `Compatible speed - 0.10mm`. Il filamento passa da `Volumic UNIVERSAL Ultra` a `Volumic UNIVERSAL Ultra (Performance)`. Il messaggio segnala il cambio da OFpumhCM a OFkGp50Y. I due profili impostano 225 e 220 °C e portate massime di 22 e 36 mm³/s. |
| 3 Cubicon xCeler | Selezionare il processo `cubicon default @` seguito dal nome completo della stampante e usare `fan-defaults`. Le tre simulazioni coincidono con le percentuali esplicite. |
| 1 Creality Ender-3 V2 Neo | La coppia esplicita `0.20mm Standard @Creality Ender3V2Neo` e `Generic PLA @Creality` produce 10 strati in due esecuzioni identiche. Il materiale è diverso da quello originario. |
| 9 Volumic IDRE e 3 Z-Bolt S1000 Dual | Ogni file dichiara due ugelli. La prova li identifica e si ferma prima della simulazione. |

### Correzioni esplicite

La [verifica dei conflitti](../scripts/preset_conflict_audit.py) riproduce il rifiuto di 44 preset originali. Le sette scelte in [conflicts.rs](../src/profile/conflicts.rs) generano **82 simulazioni identiche byte per byte alle modifiche manuali**, su 870 strati e 45.529 movimenti di estrusione rilevati. Una seconda esecuzione riproduce i digest SHA-256. I profili di solo materiale usano la macchina di base del simulatore. Gli esempi non dimostrano la compatibilità con ogni macchina.

| Impostazioni | Preset | Scelte provate | Verifica |
|---|---:|---:|---|
| Retrazione e pulizia RH3D | 10 | 20 | Con `firmware` si contano 234 G10 e 224 G11, inclusa una retrazione finale per stampa. Con `wipe` si contano 224 pulizie e nessun G10/G11. |
| Estrusione Dremel | 2 | 4 | In relativa i 22 cambi strato hanno tutti l’azzeramento. In assoluta rimangono gli azzeramenti generati fuori dai due script, compresi quelli dopo le retrazioni. |
| Aspirazione Cubicon e raffreddamento RH3D | 26 | 52 | Ripristino delle percentuali predefinite oppure limite al 100%, solo per i valori superiori a 100. |
| Retrazione al taglio Creality | 6 | 6 | Ripristino a 18 mm. Il cubo verifica l’importazione e l’esportazione. Non richiede cambi utensile. |

[PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L12533) vieta pulizia e retrazione firmware insieme. [Tab.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/Tab.cpp#L7022) offre due alternative se la retrazione prima della pulizia è inferiore al 100%. Il simulatore offre entrambe per ogni conflitto rilevato. Le correzioni dei valori oltre il massimo sono strumenti locali basati sui valori definiti per [aspirazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L2395), [raffreddamento](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L5639) e [taglio](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L6182). Il catalogo originale rimane invariato. Si registrano nel progetto solo i cambiamenti effettivi.

### Confronto con la CLI di OrcaSlicer 2.5.4

Il [confronto degli azzeramenti](../scripts/layer_reset_benchmark.py) usa entrambi gli script di cambio strato, entrambe le modalità di estrusione e otto grafie di G92 E0. Coincidono 32 esiti su 32, con 100 azzeramenti nei dieci casi accettati e 22 rifiuti. [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L2786) distingue maiuscole e minuscole. Il simulatore segnala ogni azzeramento con lettere minuscole anche se nello stesso campo esiste una riga corretta. Non impone la presenza di un azzeramento a tutti i profili Marlin relativi. I comandi non supportati mantengono inattivo l’intero script. Le correzioni non riscrivono gli script di avvio.

I test di regressione confrontano direttamente le CLI sulle geometrie di prova. I 73 profili di controllo producono lo stesso G-code della versione Rust precedente. Gli 82 confronti delle correzioni usano due selezioni in RustSlicer. I test delle due CLI usano configurazioni comuni e non richiedono a OrcaSlicer di aprire i 44 preset contraddittori.

- [Spostamenti e retrazioni](../scripts/travel_benchmark.py) superano 30 casi con soglie. Restano due casi diagnostici, con 100 contro 102 e 60 contro 62 retrazioni completate.
- [Pulizia](../scripts/wipe_benchmark.py) supera 27 casi con soglie. Dei tre diagnostici, `linked` mostra la differenza maggiore, 30 pulizie contro 34.
- [Raffreddamento](../scripts/cooling_benchmark.py) supera 24 casi con 745 confronti di velocità.
- [Pareti Arachne e Classic](../scripts/wall_benchmark.py) superano le soglie su 14 casi, tre esecuzioni per caso. Su `thin-wall` la larghezza media è 0,3829 mm in entrambi, le lunghezze 306,80 e 306,81 mm, il consumo 8,6737 mm in entrambi. La mediana dei 14 tempi mediani della CLI è 3,11 ms per RustSlicer e 200,40 ms per OrcaSlicer. I tempi comprendono avvio ed esportazione su piccoli modelli e non isolano la velocità del motore.

Sulle 386 combinazioni suggerite senza avvisi il cubo produce percorsi per 384. Le due eccezioni note riguardano ugelli Ginger G1 da 5 e 8 mm e il campione troppo piccolo. Fra i 590 rifiuti singoli rimangono **285 casi** dopo aver separato i 257 processi con almeno una macchina e le 48 configurazioni esplicite. I prossimi gruppi condividono controlli di altezza e larghezza per dieci processi, nove limiti di altezza SeeMeCNC e sei configurazioni HueForge con molti strati solidi. Per ultimi restano i supporti manuali e la gestione di più estrusori.

Per riprodurre le verifiche servono i CSV della scansione descritta nella sezione precedente, il catalogo precedente ai cinque recuperi, i profili estratti e la CLI 2.5.4.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/preset_recovery_audit.py "$profiles" previous-catalog.csv catalog.csv --csv recovery.csv
python3 -B scripts/preset_reference_audit.py "$profiles" rejected.csv recovery.csv --csv references.csv
python3 -B scripts/preset_conflict_audit.py "$profiles" rejected.csv --csv conflicts.csv
python3 -B scripts/layer_reset_benchmark.py "$orca" --csv resets.csv
python3 -B scripts/travel_benchmark.py "$orca"
python3 -B scripts/wipe_benchmark.py "$orca"
python3 -B scripts/cooling_benchmark.py "$orca"
python3 -B scripts/wall_benchmark.py "$orca" --repeats 3
```

## Strati solidi profondi e limiti dei preset

### Risultato sul catalogo FFF

Sui 72 cataloghi di OrcaSlicer 2.5.4 per Linux, la lettura per file e quella dai manifesti concordano su tutti i 12.212 nomi. RustSlicer accetta **11.633 preset singoli** (956 macchine, 2.975 processi e 7.702 filamenti). Tutti gli 11.622 casi già accettati restano tali. Fra i preset importati, 447 hanno avvisi e 9.790 hanno almeno una chiave inattiva. L’importazione verifica la configurazione prima di caricare una mesh.

Gli undici nuovi casi producono percorsi sul cubo in due esecuzioni con gli stessi hash. Cinque processi Creality e uno LH Stinger usano molti strati solidi inferiori. Gli altri cinque riguardano il formato dei valori ereditati. Il riferimento è la normalizzazione di [Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L555) e la gestione delle varianti in [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L10657).

- Le due Elegoo Neptune 2D e la Lulzbot Taz Pro S dichiarano un solo diametro. In assenza di indici o varianti esplicite la libreria riduce i valori identici ripetuti e le coppie identiche di limiti normale e silenzioso. Mantiene gli elenchi di ugelli e le differenze fra utensili.
- Flashforge Guider 2s specifica le coordinate XY dello stesso offset come due numeri. Il filamento predefinito esclude questa macchina. Selezionando esplicitamente `Generic PLA @Flashforge G3U` il cubo viene esportato due volte senza avvisi di compatibilità.
- Con un solo diametro del filamento e senza indice del materiale, la libreria usa il primo valore dei due interruttori `enable_overhang_bridge_fan` e `slow_down_for_layer_cooling`. Le velocità di ventilazione rimangono distinte per variante nel preset PolyLite PLA Pro Metallic di Snapmaker.

Fra i 579 rifiuti singoli ci sono 257 processi che superano la validazione con una macchina dichiarata (389 coppie accettate su 497 provate). Le 387 combinazioni suggerite senza avvisi producono 385 simulazioni sul cubo. Rimangono i due limiti geometrici già osservati con gli ugelli Ginger da 5 e 8 mm. Le scelte esplicite coprono altri 69 preset distinti, inclusi i 21 seguenti. La [lista delle priorità](options.md#priorità-per-i-preset-fff) associa le prove tramite produttore, categoria e nome, escludendo gli abbinamenti già contati. Restano 253 casi. I gruppi seguenti riflettono il primo ostacolo noto. I gruppi possono quindi cambiare dopo le correzioni.

1. I supporti manuali riguardano 19 processi e 8 macchine che li selezionano. Dopo l’ereditarietà dei preset, 13 casi hanno i supporti disattivati e 14 li attivano. Le prove dovranno distinguere l’assenza di aree indicate dall’utente dalla generazione automatica sugli sbalzi.
2. Altri 214 casi riguardano valori multipli. Per 174 il primo ostacolo è il diametro degli ugelli, per 30 il tipo di estrusore e per 10 il tipo di volume dell’ugello. La verifica dovrà tenere distinti gli ugelli fisici e le varianti dello stesso utensile.
3. Le 12 macchine con riferimenti mancanti (nove Volumic e tre Z-Bolt) richiedono anche la gestione di due ugelli.

### Correzioni esplicite

La CLI di OrcaSlicer rifiuta un limite dell’estrusore di 2.100 mm anche con macchina alta 2.100 mm e rifiuta uno strato di 0,24 mm con ugello da 0,2 mm. Le cinque scelte seguenti appartengono a RustSlicer. L’app e la CLI modificano solo la bozza risolta. [Lo script di confronto](../scripts/preset_height_audit.py) verifica prima il rifiuto, poi confronta l’esportazione con la modifica manuale dei campi in RustSlicer. Tutti i 22 confronti su 21 preset coincidono byte per byte, per un totale di 208 strati per esecuzione. Due esecuzioni danno gli stessi hash.

| Scelta | Casi | Effetto osservato |
|---|---:|---|
| `bed-height` | 9 | Quattro macchine SeeMeCNC e cinque processi associati mantengono 2.100 mm di volume. Solo il limite duplicato dell’estrusore passa a zero. La scelta richiede lo stesso limite oltre 1.000 mm, senza un’area distinta né una lista di più ugelli |
| `layer-fit` | 10 | I sei processi Creality passano a 0,16 mm e i quattro LONGER a 0,15 mm. Rimane il primo strato da 0,2 mm. In tre casi la selezione include esplicitamente `Generic PLA @Creality` |
| `bed-first` | 1 | La temperatura iniziale non numerica della piastra PEI testurizzata per Bambu ASA X1 da 0,6 mm diventa 100 °C, come negli strati successivi |
| `shrink-z-default` o `shrink-z-xy` | 2 | Per Generic ABS Prusa CORE One INDX lo 0,22% in Z diventa 100% oppure 99,78% come in XY. Il cubo discretizzato genera gli stessi percorsi nei due casi. Su altre altezze il risultato può cambiare |

Per i limiti si vedano [altezza dell’estrusore](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L1165), [volume](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/BuildVolume.cpp#L101) e [ritiro Z](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L3322). [Slicing.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Slicing.cpp#L46) ricava il massimo mancante dal 75% del diametro, rispettando il minimo. La correzione locale usa questa regola anche per un massimo ereditato superiore al diametro. Verificare sempre macchina, materiale e temperature prima di usare una configurazione. Le prove sono simulazioni offline.

### Confronto diretto con OrcaSlicer 2.5.4

OrcaSlicer definisce gli strati [inferiori](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L1539) e [superiori](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L8171) come interi [non negativi](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L12526). Nell’API Rust `Process.top` e `Process.bottom` passano da `u8` a `usize`, con massimo `i32::MAX`. I chiamanti con valori tipizzati `u8` possono usare `usize::from`. Il valore predefinito rimane 3 per lato. Il calcolo limita la finestra alle sezioni disponibili e, quando un lato copre tutto il modello, conserva solo i vicini necessari. Per finestre profonde rimane il limite di complessità delle sezioni conservate.

[La prova degli strati solidi](../scripts/deep_shell_benchmark.py) confronta le CLI su prismi di 8 × 8 mm, con 10, 40 o 270 strati da 0,2 mm. Usa dodici configurazioni con Arachne e Classic, comprese sovrapposizioni e richieste di 257 e 999 strati. L’opzione `ensure_vertical_shell_thickness` è disattivata. Le tre ripetizioni Rust producono esportazioni identiche per ciascun caso.

- **24/24 casi** con gli stessi piani Z entro 0,0001 mm e gli stessi tipi di riempimento su 2.680 strati. Per ogni caso si sommano gli scarti assoluti di filamento per strato e tipo di riempimento, poi si divide per il consumo dei riempimenti di OrcaSlicer. Il massimo è 0,224664% con soglia 1%.
- La mediana dei tempi mediani per caso è 6,53 ms per RustSlicer e 185,20 ms per OrcaSlicer. I tempi includono l’avvio e l’esportazione sulle piccole geometrie di prova. Per valutare il solo motore su modelli complessi occorrono misure separate.
- Regressioni superate su 40 casi di strati solidi, 80 di pareti verticali (2.400 righe entro 0,001 mm) e 14 di pareti Arachne e Classic. I 73 profili di controllo producono G-code identico alla versione Rust precedente.

Per ripetere le prove, rigenerare catalogo, coppie, frequenze e rifiuti come nelle sezioni precedenti. `previous-catalog.csv` è il catalogo con 11.622 preset accettati. `preferred-recovery.csv` conserva i cinque recuperi Volumic della sezione precedente per ricontrollare i riferimenti mancanti.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/preset_recovery_audit.py "$profiles" previous-catalog.csv catalog.csv --csv recovery.csv
python3 -B scripts/preset_reference_audit.py "$profiles" rejected.csv preferred-recovery.csv --csv references.csv
python3 -B scripts/preset_conflict_audit.py "$profiles" rejected.csv --csv conflicts.csv
python3 -B scripts/preset_height_audit.py "$profiles" catalog.csv pairs.csv --csv heights.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv --presets catalog.csv pairs.csv rejected.csv --simulations references.csv conflicts.csv heights.csv > options.md
python3 -B scripts/deep_shell_benchmark.py "$orca" --csv deep.csv --repeats 3
python3 -B scripts/solid_layer_benchmark.py "$orca" --strict
python3 -B scripts/vertical_shell_benchmark.py "$orca" --strict
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

## Supporti manuali e dipinti

### Codice di riferimento e impiego

OrcaSlicer 2.5.4 definisce quattro modalità in [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L494). Il [lettore Rust](../src/support.rs) gestisce `normal(manual)`, `tree(manual)` e i [nomi storici](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L9855) `normal` e `tree`. Le modalità automatiche restano disponibili. Il campo pubblico `Support.manual` vale `false` di default. Chi costruisce la struttura specificando tutti i campi deve aggiungerlo.

L’[editor](../app/src/paint.rs) usa la stessa suddivisione dei triangoli di OrcaSlicer per supporti e giunzioni. Le due mappe, la cronologia e il salvataggio JSON sono indipendenti. La CLI e l’app conservano i tre canali del 3MF quando si esporta un modello con giunzioni, supporti e filamenti. Per i supporti importano [paint_supports](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Format/bbs_3mf.cpp#L355) e [slic3rpe:custom_supports](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Format/3mf.cpp#L140) ed esportano il primo formato. La [prova sul modello di esempio](../README.md#supporti-manuali-e-dipinti) crea un tratto circolare che attraversa due facce. Il JSON riletto dal 3MF è identico all’originale. Le due simulazioni producono lo stesso G-code con sei strati di base e tre di interfaccia. Senza pittura il supporto sparisce.

La [proiezione](../src/toolpath/supports/paint.rs) suddivide le facce orientate verso il basso fra piani di taglio successivi, come in [PrintObject.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintObject.cpp#L5505). Si applicano posizione, orientamento e altezza del modello. Ogni contatto forzato viene limitato alla sezione corrente esposta. I contatti automatici vengono tagliati dalle aree di esclusione. Il filtro dei ponti e quello per le piccole isole agiscono prima dei contatti dipinti. I distacchi, la sagoma del piatto e le collisioni sono controllati anche per i contatti forzati.

- Per i supporti normali, [SupportMaterial.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/SupportMaterial.cpp#L1408) espande le esclusioni di 0,1 mm e [aggiunge gli appoggi](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/SupportMaterial.cpp#L1738) dove ci sono zone forzate. La modalità manuale conserva il comportamento dei ponti anche con distacco Z superiore nullo.
- Per gli alberi, gli appoggi forzati si allargano del diametro della punta nel caso [organico](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/TreeSupport3D.cpp#L319) e di 0,8 mm per gli [altri stili](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/TreeSupport.cpp#L1277). Il motore sottrae poi la sezione sottostante. Le esclusioni crescono di 0,2 mm.
- Mancano ancora i volumi 3MF separati per imporre o vietare appoggi e le punte di supporto sulle facce verticali. L’algoritmo per le ramificazioni differisce da quello di OrcaSlicer. I test seguono le quote degli strati del pezzo e non verificano la stabilità fisica dei supporti.

### Risultati delle CLI

[Il confronto](../scripts/manual_support_benchmark.py) usa lo stesso 3MF nelle due CLI. L’arco ha una luce di 12 mm, profondità di 8 mm e 20 strati da 0,2 mm. Include facce intere e suddivise, superfici rivolte in alto, blocchi parziali e totali, supporti disattivati, filtri dei ponti, strati iniziali forzati, rotazione di 90°, intradosso inclinato e distacco nullo. Si misura anche la corrispondenza tra le estrusioni per strato e funzione del 3MF e dello STL con JSON in RustSlicer.

Su ciascun caso il confronto verifica le quote Z entro 0,0001 mm e la presenza di base, interfaccia e ponti per strato. L’errore L1 somma le differenze assolute di filamento per strato e funzione fra base e interfaccia, poi divide per il consumo dei supporti di OrcaSlicer. Lo scarto dei contorni usa gli estremi X e Y di ogni funzione rispetto al centro delle pareti. Le soglie sono 5% e 0,5 mm. Il controllo `--strict-normal` richiede che tutti i casi normali le rispettino. I risultati degli alberi restano diagnostici.

| Stile | Entro tutte le soglie | Osservazioni |
|---|---:|---|
| Aderente | 16/16 | Errore L1 massimo 1,57237%. Scarto massimo degli estremi 0,072 mm |
| Griglia | 11/11 | Su una faccia suddivisa un bordo orizzontale terminava sulla linea della griglia. Escludendo la cella esterna l’errore L1 scende dal 27,70% all’1,12% e lo scarto degli estremi da 2,86 mm a 0,00055 mm |
| Organico | 4/11 | Nella prova con mezzo ponte dipinto OrcaSlicer genera anche ramificazioni su tre strati con interfaccia. La base differisce anche sugli altri casi con appoggi |
| Snello | 4/11 | Con 12 strati iniziali forzati si osservano differenze di funzione su sette coppie strato e funzione. Anche quando coincidono gli strati, le diramazioni possono cambiare posizione |

Sui **49 casi e 980 strati**, 35 casi rispettano tutte le soglie. Il G-code di RustSlicer rimane identico nelle tre ripetizioni per caso. Il consumo per strato e funzione dei supporti coincide tra 3MF e STL con JSON in tutti i casi. La mediana dei tempi mediani per caso è 8,48 ms per RustSlicer e 189,65 ms per OrcaSlicer. I tempi comprendono avvio, lettura del modello ed esportazione su geometrie piccole. Non isolano il costo del calcolo dei supporti.

Per entrambi gli stili ad albero i quattro casi entro soglia sono quelli senza appoggi. Restano da migliorare i 14 casi ad albero che estrudono materiale. Il test richiede per tutti i casi che le due CLI concordino sulla presenza o assenza di supporti. Sono simulazioni offline.

### Catalogo e regressioni

I 72 manifesti e la scansione dei file concordano su 12.212 nomi. I preset accettati individualmente passano da 11.633 a **11.660**, ossia 964 macchine, 2.994 processi e 7.702 filamenti. Fra questi 447 hanno avvisi e 9.799 contengono almeno una chiave inattiva. I 27 recuperi sono 19 processi e 8 macchine di Prusa, M3D, Kingroon e LH. Le simulazioni del cubo coprono 295 strati per esecuzione, senza avvisi e con hash ripetibili. La prova del cubo controlla il profilo e l’esportazione. L’arco verifica i percorsi effettivi dei supporti.

Dei 552 preset rifiutati da soli, 257 processi superano il controllo con una macchina (389 abbinamenti su 470) e 69 preset distinti sono simulabili dopo una scelta esplicita. I suggerimenti senza avvisi generano 385 simulazioni su 387. Restano le due eccezioni note con il piccolo campione per Ginger. I 73 profili di controllo restano identici alla versione Rust precedente. Le prove precedenti su supporti normali e alberi superano rispettivamente 23 e 13 casi con soglie. Sui 46 casi dei motivi della base coincidono gli strati di base e interfaccia. Il consumo rientra nel 10% per 42 basi e tutte le interfacce. I 14 confronti sulle pareti superano le soglie.

L’[analisi dei profili ereditati](../scripts/preset_tool_audit.py) individua 226 preset ancora da verificare. I 15 processi fanno riferimento a 24 abbinamenti con macchine. Fra le 211 macchine rimanenti, 178 dichiarano due diametri, 22 ne dichiarano quattro, 10 ne dichiarano cinque e una ne dichiara otto. Le prime 178 usano tutte lo stesso diametro per entrambi gli ugelli. La Snapmaker U1 mista dichiara 0,4 e 0,6 mm. Il conteggio delle voci in `nozzle_diameter` serve a raggruppare il lavoro. Due diametri uguali possono avere offset, estrusori, temperature e script diversi.

Per riprodurre le prove usare i cataloghi e i risultati delle scelte esplicite descritti nella sezione precedente, rigenerando `previous-catalog.csv` con la versione che accettava 11.633 preset.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/preset_recovery_audit.py "$profiles" previous-catalog.csv catalog.csv --csv recovery.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv --presets catalog.csv pairs.csv rejected.csv --simulations references.csv conflicts.csv heights.csv > options.md
python3 -B scripts/preset_tool_audit.py "$archive" rejected.csv pairs.csv --csv tools.csv
python3 -B scripts/manual_support_benchmark.py "$orca" --csv manual.csv --repeats 3 --strict-normal
python3 -B scripts/support_benchmark.py "$orca"
python3 -B scripts/tree_benchmark.py "$orca"
python3 -B scripts/support_base_benchmark.py "$orca" --strict --csv base.csv
python3 -B scripts/wall_benchmark.py "$orca" --repeats 1
```

## Scelta di un estrusore

La prova copre il lavoro di un singolo filamento su una macchina con più ugelli. La scelta in `filament_map` parte da uno. In [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L4778) la seconda mappa parte da zero e tiene conto della variante di processo. In [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L157) la mappa fisica di lunghezza diversa dal numero di estrusori lascia invariati gli indici. La simulazione mantiene distinti i due riferimenti anche nelle variabili `current_extruder_id` e `curr_physical_extruder_id`.

- La [proiezione](../src/profile/presets/tools.rs) seleziona separatamente la macchina, il processo e la variante del filamento. La ricerca di compatibilità può leggere il numero complessivo di ugelli e i diametri indicizzati. Con una scelta esplicita, l’assenza di una modalità equivale a `Manual` in RustSlicer. Se la modalità è automatica, RustSlicer conserva la scelta esplicita per la simulazione. La CLI di OrcaSlicer ha riassegnato al primo estrusore una richiesta sul secondo con la modalità automatica.
- Il piano mantiene il riferimento del modello. Il G-code sottrae l’offset dell’utensile. In `toolhead_offset` i prismi di collisione si spostano della differenza rispetto alla testa di riferimento, come in [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L14156). Le esclusioni fisse restano sul piatto. L’assenza di una zona specifica non copia quella dell’ugello 1.
- I [test degli estrusori](../tests/heads.rs) includono varianti in ordini diversi, limiti normale e silenzioso, ID logici e fisici invertiti, stampa su due aree distinte, maschere di compatibilità, vettori CSV e rifiuto delle assegnazioni ambigue. La [ricerca](../tests/presets.rs) prova anche i nomi ereditati.

### Prova sul catalogo FFF

L’[audit](../scripts/preset_single_tool_audit.py) tratta separatamente le 211 macchine e le 24 coppie macchina e processo dei 15 processi individuati nel passaggio precedente. Prova tutti gli estrusori dichiarati, da 2 a 8 per profilo. Controlla indice, diametro e numero di estrusori, quindi affetta il cubo centrato sul piatto. Per ogni esportazione controlla l’intestazione, la mappa logica e fisica, la presenza di strati e movimenti di estrusione e l’assenza di coordinate infinite o indefinite. Il CSV riporta anche l’impronta SHA-256. Questa prova misura la copertura di RustSlicer. Il confronto geometrico con OrcaSlicer usa i modelli della sezione successiva.

Per nove macchine Volumic manca il riferimento a `Performance 150 - 0.15mm`. L’audit imposta esplicitamente `Full performance DUAL - 0.15mm` sulle IDRE e `Full performance - 0.15mm` sulle varianti COPY e MIRROR, con `Volumic UNIVERSAL Ultra (Performance)`. Questa scelta vale solo per la prova. Con `--try-filaments` lo script riprova le selezioni incompatibili cercando un materiale nella stessa libreria. Ordina prima per assenza di avvisi, poi per presenza di PLA nel nome e infine per nome. La scelta può cambiare il tipo di materiale. Nessun preset salvato viene modificato.

| Esito della selezione | Primo giro | Con i filamenti suggeriti |
|---|---:|---:|
| G-code senza avvisi di preset | 321 | 457 |
| G-code con avvisi, senza incompatibilità dichiarata | 38 | 46 |
| G-code con incompatibilità dichiarata | 220 | 76 |
| Assegnazioni respinte | 6 | 6 |
| Totale | 585 | 585 |

Le sei assegnazioni respinte riguardano gli estrusori 2, 3 e 4 delle Flashforge Creator 5 e Creator 5 Pro da 0,25 mm. Il processo dichiara `print_extruder_id = [1]`. RustSlicer segnala la riga mancante per evitare di applicare i parametri di un altro utensile. I quattro processi compatibili elencati dal produttore per queste due macchine specificano tutti il solo estrusore 1.

Fra i **226 preset distinti** si trovano 167 casi con almeno un abbinamento senza avvisi e 21 con soli avvisi. Per 38 preset, tutti gli abbinamenti simulati riportano incompatibilità. Sono 27 macchine RatRig, 6 iQ, 2 Flashforge, una Snapmaker e 2 processi iQ. Il riepilogo delle [priorità](options.md) esclude dal conteggio dei recuperi i risultati incompatibili. L’assenza di avvisi di preset lascia aperte le verifiche di geometria, script inattivi e sicurezza della macchina.

La scansione del catalogo rimane a **11.660 preset accettati individualmente su 12.212**. Dei 552 rimanenti, 257 processi superano il controllo con una macchina e 257 preset hanno almeno una simulazione con scelta esplicita, di cui 69 già documentati e 188 nuovi. Questi tre gruppi misurano verifiche diverse.

### Confronto diretto con OrcaSlicer 2.5.4

Il [benchmark](../scripts/single_tool_benchmark.py) affetta cubo, staffa e fessura con Arachne. Ogni modello usa i due estrusori a turno e le tre coppie di diametri 0,4/0,4, 0,4/0,6 e 0,6/0,4 mm. Gli offset sono (0, 0) e (2, −3) mm. Entrambe le CLI ricevono la macchina con due ugelli e la mappa manuale. La prova verifica che ciascuna abbia conservato l’assegnazione. Le soglie per strato sono quelle del [confronto delle pareti](../scripts/wall_benchmark.py), incluse le cuciture su cubo e staffa. Sul cubo si controllano anche le coordinate assolute del percorso.

Tutte le **18 configurazioni** superano le soglie su dieci strati. Nelle tre ripetizioni per configurazione RustSlicer produce G-code identico. Sulle pareti esterne, gli scarti assoluti massimi fra le metriche aggregate per modello sono circa 0,000001 mm per la larghezza media pesata sulla lunghezza, 0,00406 mm per la lunghezza totale e 0,000061 mm per il filamento. Sul cubo le coordinate estreme coincidono su tutti gli strati alla precisione del G-code. Anche i 14 casi del benchmark generale delle pareti passano.

La mediana dei tempi mediani delle 18 configurazioni è **4,47 ms per RustSlicer** e **240,24 ms per OrcaSlicer**. Le misure includono avvio della CLI e operazioni sui file. Sono tre piccoli modelli e parte della prova si è svolta insieme a controlli di catalogo. Il rapporto tra i tempi non misura il solo motore geometrico.

Per riprodurre le prove, partire dalla lista `tools.csv` della sezione precedente, prima di registrare le nuove scelte esplicite. Usare le versioni release e i profili originali del tag v2.5.4.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/single_tool_benchmark.py "$orca" --csv single.csv --repeats 3
python3 -B scripts/preset_single_tool_audit.py "$profiles" tools.csv --csv individual.csv
python3 -B scripts/preset_single_tool_audit.py "$profiles" tools.csv --try-filaments --csv alternatives.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv \
  --presets catalog.csv pairs.csv rejected.csv \
  --simulations references.csv conflicts.csv heights.csv alternatives.csv > options.md
```

## Ricerca congiunta e libreria comune

Il punto di partenza è il CSV delle 585 assegnazioni della [prova precedente](#scelta-di-un-estrusore). Restavano 76 incompatibilità, 46 altri avvisi e 6 assegnazioni respinte. La [prova delle coppie](../scripts/preset_combination_audit.py) conserva stampante e numero di estrusore. Se il preset in esame è un processo, ne conserva anche il nome. Registra i nomi scelti, verifica ciascuna proposta su una nuova configurazione, affetta il cubo centrato e controlla l’estrusore riportato dal G-code. Non invia comandi a una stampante.

| Esito sulle 128 assegnazioni | Numero | Verifica |
|---|---:|---|
| Coppia con materiale del produttore | 32 | Processo e filamento espliciti |
| Coppia con materiale della libreria comune | 82 | 54 Generic ABS, 20 Generic PLA e 8 Generic PLA High Speed |
| Supporti sul filamento corrente | 14 | G-code identico impostando a mano `support_interface_filament=0` |

Le 128 esportazioni comprendono **1.438 strati e 61.563 movimenti di estrusione**. Si tratta di 60 preset distinti. Uno aveva già un altro utensile senza avvisi. Gli altri 59 comprendono i 38 prima incompatibili e i 21 con soli avvisi. Per le due Flashforge Creator 5 da 0,25 mm gli estrusori 2, 3 e 4 usano ora le righe 1, 2 e 3 del processo espanso, numerate da zero. Sulle 14 Snapmaker il processo specificava un secondo filamento per l’interfaccia, pur avendo i supporti disabilitati. La correzione è facoltativa e resta registrata tra le modifiche di progetto.

Il [rapporto delle assegnazioni](../scripts/preset_assignment_report.py) riunisce i 457 risultati senza avvisi di preset e i 128 nuovi risultati, controllando nuovamente ciascuna combinazione. Si ottengono **585 simulazioni per 226 preset**, con 5.472 strati e 237.202 movimenti di estrusione. Il risultato dipende dalle scelte esplicite documentate. La ricerca può proporre filamenti diversi da quelli predefiniti. Non dimostra l’idoneità della bobina né la sicurezza del G-code per la macchina.

### Criteri e verifiche sul sorgente

- In [PresetBundle.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PresetBundle.cpp#L8180) l’alias esplicito ha la precedenza. Se manca, vale il prefisso prima della prima chiocciola senza spazi finali. [Preset.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Preset.cpp#L4441) esclude il profilo generico della libreria comune quando esiste un profilo specifico con lo stesso alias per la stampante o per la sua base diretta. Il profilo specifico può trovarsi anche nella libreria comune. RustSlicer applica queste esclusioni attivando `--shared-filaments`. I nomi locali hanno precedenza e la catena delle basi comuni rimane separata da quella del produttore.
- [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L10618) estende i gruppi di varianti al numero di estrusori. Per il [processo con una sola colonna](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L11658) RustSlicer espande il caso predefinito con ID 1. Salta i nomi vuoti e ripete il primo gruppo per le posizioni mancanti. Una tabella a più colonne priva dell’ID richiesto resta un errore.
- Il [confronto C++](../scripts/preset_shared_benchmark.py) controlla le impronte dei tre file del tag v2.5.4 e compila le funzioni di esclusione ed espansione con il blocco di derivazione dell’alias. Il programma di prova fornisce contenitori minimi e funzioni di separazione e pulizia dei testi ASCII. I risultati coincidono in **28/28** verifiche su alias e stampanti e **26/26** confronti degli indici del processo. Questa verifica riguarda le singole funzioni, separatamente dalla prova con le CLI.
- La ricerca congiunta offre una coppia per processo, solo dopo la normale validazione senza avvisi. L’ordine è una scelta locale. Privilegia il processo predefinito e, per i filamenti, il nome predefinito, la coppia ID e tipo, il tipo, il catalogo locale, Generic PLA, gli altri generici e infine l’ordine alfabetico. Il limite è 32.768 verifiche complete per richiesta. L’indice in memoria conserva solo i campi di ricerca delle bobine, viene ricostruito dopo un’aggiunta o un cambio di catalogo e lascia i controlli finali alla risoluzione completa.

### Copertura residua

I controlli dei singoli preset rimangono a 11.660 su 12.212. Dei 552 esclusi dalla verifica individuale, 257 processi superano il controllo insieme a una macchina e 295 preset hanno una simulazione con scelte esplicite. L’azzeramento dei casi senza una di queste prove lascia aperta la parità funzionale.

In questa prova, prima di estendere il supporto agli script, su 585 assegnazioni restavano 125 nomi di impostazioni inattive. Di questi, 117 non sono chiavi del catalogo PrintConfig del tag in esame e includono metadati come `from`. Gli altri otto sono script. Le frequenze maggiori sono 585 per l’avvio della macchina, 529 per la fine, 146 prima del cambio strato e 92 al cambio strato. Lo script resta inattivo per intero se include comandi o espressioni non supportati.

### Misure e riproduzione

La costruzione dell’indice è differita alla prima ricerca. Sul gruppo RatRig di 72 richieste nello stesso processo, il tempo della CLI è sceso da 2.431 a 296 ms rispetto alla prima versione della ricerca congiunta. Le proposte selezionate e le impronte del G-code sono rimaste identiche su tutte le 128 assegnazioni. Una sola richiesta BBL è invece salita da 448 a 884 ms. Sono misure singole comprensive del caricamento dei cataloghi e soggette al carico della macchina.

La regressione sui 73 profili locali conserva lo stesso G-code. Passano i 14 confronti delle pareti e le 18 configurazioni del confronto diretto con due ugelli. Sulle 18 configurazioni la mediana dei tempi mediani delle tre ripetizioni è 3,56 ms per RustSlicer e 175,11 ms per OrcaSlicer 2.5.4. Valgono gli stessi limiti di misura documentati nella sezione precedente.

Usare il file `alternatives.csv` della prova precedente come elenco iniziale di avvisi ed errori. Rigenerare `recheck.csv` con i nuovi binari per controllare i percorsi conservati. La prova C++ richiede g++ con C++17 e i sorgenti del tag indicato.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/preset_shared_benchmark.py /percorso/OrcaSlicer-2.5.4 --csv shared.csv
python3 -B scripts/preset_single_tool_audit.py "$profiles" tools.csv --try-filaments --csv recheck.csv
python3 -B scripts/preset_combination_audit.py "$profiles" alternatives.csv --csv combinations.csv
python3 -B scripts/preset_assignment_report.py "$profiles" recheck.csv combinations.csv \
  --csv assignments.csv --inactive inactive.csv
python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv \
  --presets catalog.csv pairs.csv rejected.csv \
  --simulations references.csv conflicts.csv heights.csv assignments.csv > options.md
```

## Notifiche di cambio strato e macro di stampa

Il riferimento è OrcaSlicer 2.5.4 per Linux. [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L3817) definisce il numero di strati, gli utensili usati e i limiti di stampa. Lo stesso file [inserisce le notifiche](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L6256) prima e dopo il cambio strato. RustSlicer genera le chiamate nel G-code di simulazione. Il firmware e i corpi delle macro non vengono eseguiti.

### Risultati sui preset

Il [rapporto aggiornato](../scripts/preset_assignment_report.py) ripete l’esportazione del cubo per le 585 assegnazioni a singolo filamento della prova precedente. I 226 preset mantengono le stesse scelte esplicite di macchina, processo, materiale e utensile. Una stessa dichiarazione può essere ereditata da più preset e usata da più assegnazioni.

| Campo | Inattivo prima | Inattivo ora | Attivazioni |
|---|---:|---:|---:|
| `before_layer_change_gcode` | 146 | 12 | 134 |
| `layer_change_gcode` | 92 | 12 | 80 |
| `machine_start_gcode` | 585 | 443 | 142 |
| `machine_end_gcode` | 529 | 366 | 163 |
| Avvio e fine del filamento | 50 | 50 | 0 |
| Foto e rilevamento anomalie | 56 | 56 | 0 |
| Totale | 1.458 | 939 | 519 |

Sono cambiate **257 esportazioni per 92 preset**. In tutte le 257 prove coincidono, riga per riga, i 150.347 comandi G0, G1, G2 e G3. Le altre 328 esportazioni conservano lo stesso SHA-256 dell’intero file. Le 585 simulazioni contano 5.472 strati e 237.202 movimenti di estrusione. In 76 assegnazioni nessuno degli otto script risulta più inattivo. Questo conteggio comprende le assegnazioni in cui alcuni campi sono assenti o vuoti.

Nel catalogo singolo diminuisce il numero di campi inattivi in 279 macchine, per un totale di 513 attivazioni. Restano invariati accettazione, errori e numero di avvisi nei 12.212 preset selezionabili. Sono accettati direttamente 11.660 preset. Restano invariati anche i risultati delle 470 coppie processo e macchina e il G-code dei 73 profili di controllo locali.

### Confronto con la CLI

La [prova delle notifiche](../scripts/layer_hook_benchmark.py) confronta 12 casi per ciascuna delle varianti Marlin e Klipper sul cubo da dieci strati. Coincidono **24 sequenze su 24**, per 302 righe controllate. Il confronto esclude commenti e spazi finali, mantiene l’ordine e gli spazi interni e controlla la posizione di G92 E0. Comprende gli eventi prima e dopo il cambio strato, le temperature, la selezione iniziale T0, le coordinate del primo strato e la griglia con parametri impliciti ed espliciti. Nella [prova precedente degli script](../scripts/lifecycle_benchmark.py) coincidono ancora 52 sequenze su 52, per 1.256 eventi.

Le chiamate di avvio e di fine accettano [firme specifiche](../src/job/gcode/layer_change/lifecycle/klipper.rs). In una simulazione con un solo filamento un secondo elemento di temperatura assente usa il primo valore nelle firme a due temperature. Un parametro di temperatura protetto dalla condizione `is_extruder_used[1]` viene invece omesso. L’indice del filamento logico resta zero anche se la macchina usa una seconda testina. L’espansione di COPY e MIRROR verifica solo gli argomenti scritti nel file. La simulazione non produce il secondo percorso.

Passano anche i 14 casi delle pareti e le 18 prove con scelta di un estrusore. In queste ultime gli scarti massimi assoluti sono 0,000001 mm di larghezza, 0,004054 mm di lunghezza del percorso e 0,000061 mm di filamento, arrotondati per eccesso alla precisione riportata per la lunghezza. La mediana dei tempi mediani di tre esecuzioni per caso è 3,43 ms per RustSlicer e 182,52 ms per OrcaSlicer. I tempi includono l’avvio delle CLI e riguardano piccoli modelli di prova.

### Lavori successivi

La [classificazione degli script](../scripts/hook_backlog.py) esamina separatamente ogni dichiarazione esplicita, comprese quelle nelle basi ereditabili. Configura l’estrusione relativa per valutare G92 E0. I campi compilati passano da 6.319 a 6.637 su 8.001, inclusi campi vuoti e commenti. I 318 nuovi casi comprendono 89 dichiarazioni prima del cambio strato, 25 dopo, 80 di avvio e 124 di fine. Nessun campo prima compilato viene perso. Questa prova misura l’accettazione della sintassi isolata. La validità dei parametri durante la preparazione dipende anche dal modello e dal profilo completo.

Delle 1.364 dichiarazioni rimanenti, 1.080 contengono comandi di movimento o homing. Conviene analizzare prima i 74 casi di pressure advance, i 65 termici e le 39 chiamate a macro di stampa riconosciute dal nome. Le famiglie sono stime basate sui comandi presenti, con precedenza per i movimenti. Un singolo script può richiedere più estensioni. Nei 24 casi rimasti al cambio strato sulle 585 assegnazioni servono anche temperature per testina e logica condizionale della ventola della stazione di parcheggio.

Per ripetere le prove con i CSV della sezione precedente, impostare `previous_check` sul binario `preset_check` precedente a questa modifica. Omettere `--previous` per misurare soltanto la versione corrente.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/layer_hook_benchmark.py "$orca" --csv hooks.csv
python3 -B scripts/lifecycle_benchmark.py "$orca" --csv lifecycle.csv
python3 -B scripts/hook_backlog.py "$archive" --previous "$previous_check" --csv backlog.csv
python3 -B scripts/preset_assignment_report.py "$profiles" recheck.csv combinations.csv \
  --reslice target/release/examples/inspect --csv assignments.csv --inactive inactive.csv
```

## Pressure advance e temperature negli script

Il riferimento è OrcaSlicer 2.5.4 per Linux. La [prova sugli script dei produttori](../scripts/pressure_hook_benchmark.py) legge 18 file originali da `resources/profiles` e inserisce un singolo campo alla volta in una configurazione comune. Le due CLI usano il cubo da dieci strati e un piatto da 200 × 200 mm. Il confronto isola le righe fra due messaggi di controllo e verifica l’ordine dei comandi senza commenti e spazi esterni. Include gli strati in cui una condizione non produce alcun comando. Per conservare i punti e virgola interni, la CLI di OrcaSlicer riceve gli script del filamento in un file di configurazione.

| Prova | Configurazioni | Eventi |
|---|---:|---:|
| Avvio filamento, diametri da 0,4 a 0,8 mm, note del modello e varianti Prusa | 31 | 31 |
| Avvio macchina Anycubic, BLOCKS, RatRig e Co Print | 4 | 4 |
| Prima del cambio strato SeeMeCNC, Prusa e Raise3D | 9 | 90 |
| Dopo il cambio strato Vivedino ed Elegoo | 2 | 20 |
| Totale | 46 | 145 |

Coincidono **46 sequenze su 46**, per 376 comandi. I casi comprendono le due scale di M900, M572, SMOOTH_TIME, il cambio di temperatura, il riscaldamento sul solo T0, le ventole per PLA, PETG e ABS e la massa cumulativa di M74 con densità di 1,24 g/cm³. Le altre prove sugli script confermano le 24 sequenze delle notifiche e le 52 di avvio e fine. Passano i 90 casi del carico del piatto, con 730 coppie di strati e 17 rifiuti previsti.

[PlaceholderParser.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PlaceholderParser.cpp#L754) confronta tutta la stringa per gli operatori `=~` e `!~`. Il [valutatore Rust](../src/job/gcode/layer_change/expr.rs) compila una volta le espressioni ammesse, incluse le ricerche su note con più righe. Accetta gli operatori su note, modello e tipo di filamento, con limite di 512 byte per il modello di ricerca e 16 KiB per il testo. Rimangono escluse le espressioni non gestite da `regex-lite`. La quota `position[2]` segue la [posizione iniziale del generatore G-code](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L2253) e vale zero solo nel contesto supportato di avvio filamento. Le chiamate simulate non azionano riscaldatori o motori.

### Copertura delle dichiarazioni

La [scansione isolata](../scripts/hook_backlog.py) passa da 6.637 a **6.846 dichiarazioni compilate su 8.001**. Restano inclusi anche commenti, stringhe vuote e profili di base. Nessun campo prima compilato viene perso. La classificazione per famiglia considera prima i comandi di movimento, poi il pressure advance, le temperature e gli altri comandi.

| Gruppo | Inattive prima | Recuperate | Inattive ora |
|---|---:|---:|---:|
| Pressure advance | 74 | 74 | 0 |
| Temperature | 65 | 46 | 19 |
| Macro della stampante | 39 | 25 | 14 |
| Commenti o campi vuoti | 19 | 2 | 17 |
| Altri comandi e ventole | 87 | 62 | 25 |
| Movimenti o homing | 1.080 | 0 | 1.080 |
| Totale | 1.364 | 209 | 1.155 |

Nel catalogo singolo diminuiscono di 446 i campi inattivi in 179 preset di filamento e 208 macchine. L’accettazione, gli errori e il numero di avvisi rimangono invariati per tutti i 12.212 preset selezionabili. Restano 11.660 preset accettati direttamente. Le 470 coppie di processo e macchina hanno gli stessi risultati.

La [ripetizione delle 585 assegnazioni](../scripts/preset_assignment_report.py) mantiene gli stessi materiali e utensili. Cambiano 50 esportazioni per 12 preset. Si attivano 42 script di avvio filamento e 8 prima del cambio strato. Le occorrenze inattive per gli otto campi scendono da 939 a 889. Sono identiche tutte le 32.588 righe di movimento G0–G3 delle 50 esportazioni cambiate. Le altre 535 esportazioni e i 73 profili di controllo locali conservano lo stesso SHA-256. I totali restano 5.472 strati e 237.202 movimenti di estrusione.

Passano anche i 14 confronti delle pareti e le 18 prove con scelta di un estrusore. Su queste ultime la mediana dei tempi mediani di tre esecuzioni per caso è 2,92 ms per RustSlicer e 170,48 ms per OrcaSlicer. Il confronto include l’avvio delle due CLI e vale per i modelli piccoli della prova.

Per le verifiche di regressione usare i comandi della sezione precedente con la versione delle notifiche come riferimento. Per i casi specifici di questo gruppo usare i profili estratti dal tag v2.5.4.

```sh
export RAYON_NUM_THREADS=2
python3 -B scripts/pressure_hook_benchmark.py "$orca" "$profiles" --csv pressure.csv
python3 -B scripts/bed_load_benchmark.py "$orca" --strict --csv load.csv
```
