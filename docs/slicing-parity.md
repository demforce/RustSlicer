# Parità del motore di slicing: OrcaSlicer v2.5.4

**Baseline:** [release stabile v2.5.4](https://github.com/OrcaSlicer/OrcaSlicer/releases/tag/v2.5.4), commit `74449c731fb5ebcbb13dd950aa2016feef83a76c`. La release ufficiale serve da oracolo offline. Nessuna invocazione di OrcaSlicer o core C++ nell'app Rust distribuita.

**Stato:** *parziale* indica una funzione che passa casi specifici, non parità; *da fare* indica che manca il porting o la verifica. Nessuna famiglia è oggi in parità completa. Il G-code Rust è di sola simulazione.

## Inventario riproducibile

`python scripts/inventory_reference.py /percorso/OrcaSlicer/src/libslic3r > inventario.json` controlla tre impronte SHA-256 prima di leggere le dichiarazioni. Baseline rilevata: **34** chiavi comuni, **741** FFF, **76** SLA, **31** voci nel registro di infill e **12** nomi di metodi SLA, inclusi gli orchestratori. Non sommare questi conteggi per ottenere un numero di feature: ci sono alias, parametri combinati, impostazioni solo UI e condizioni su stampante o profilo. Le dichiarazioni generate dinamicamente e le feature senza opzioni richiedono anche l'ispezione del flusso. Il precedente elenco delle chiavi emerse da un singolo G-code rimane una fixture, non l'inventario.

## Matrice di porting

| Famiglia e riferimento | Stato | Casi minimi di parità |
| --- | --- | --- |
| [Import, regioni, piatti, stratificazione](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/PrintObjectSlice.cpp) | Parziale: STL chiuso, una mesh, sezioni a quota fissa, forme concave, fori, isole | Quote variabili, primo strato separato, volumi negativi e modificatori, regioni e oggetti multipli, piatti separati, ritiro/XY/piede d'elefante, limiti geometrici e oggetti sospesi. Confronta contorni, intersezioni e quota per strato. |
| [Pareti Classic](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/PerimeterGenerator.cpp), [Arachne](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/Arachne/WallToolPaths.cpp) | Parziale: un perimetro di larghezza fissa | Conteggio/larghezze e ordine pareti, extra pareti e gap fill, pareti sottili/variabili, passaggi da una linea a più linee, ponti/pareti sporgenti. Prove contrapposte con Classic e Arachne. |
| [Superfici, ponti e infill](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/Fill/FillBase.cpp) | Parziale: raster rettilineo pieno uniforme | Superfici superiori, inferiori e interne; direzione, densità, ancoraggio, pattern per regione e ruolo, adaptive, cubic, lightning, TPMS, pattern interni e per supporto. Per ogni voce registrata: almeno un caso isolato e uno combinato; testa bridge, ironing e gradienti dove applicabili. |
| [Supporti, adesione e fasi oggetto](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/PrintObject.cpp) | Da fare | Normali e albero, rilevamento sporgenze, paint-on/blocchi e rinforzi, interfacce e materiali, gap Z/XY; brim, orecchie, raft e skirt. Controlla copertura e assenza di collisioni. |
| [G-code, impostazioni e ordine](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/GCode.cpp) | Da fare per stampa; export XY/Z/E solo simulazione | Seam, ordine e collisioni, travel, retrazioni, velocità/accelerazione, portata, temperature, cooling, pressione, macro e profili, spiral vase, archi, fuzzy skin e statistiche. Prima simulazione validata per profilo, poi prova fisica autorizzata. |
| [Processi avanzati e pipeline](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/Print.cpp) | Da fare | Cambio utensile/filamento, selezione estrusori, purge/wipe, movimenti fra oggetti, belt, IMEX, interlocking, mixing e punti di estensione supportati. Verifica tool, geometrie di esclusione e stati della pipeline. |
| [Pipeline SLA](https://github.com/OrcaSlicer/OrcaSlicer/blob/74449c731fb5ebcbb13dd950aa2016feef83a76c/src/libslic3r/SLAPrintSteps.cpp) | Da analizzare separatamente, sorgente presente | Verificare che cosa è invocabile dalla release prima di assegnare la parità. Se esposto: hollowing e fori di drenaggio, punti/albero di supporto, pad, maschere raster e statistiche, senza usare il G-code FFF come oracolo. |

## Regola del collaudo

Congelare preset, hardware, seme quando applicabile, STL/3MF originali e SHA della release. Misurare separatamente: quote e contorni, ruoli e quantità per strato, distanza dalle zone vuote, ordine estrusori, volumi/tempi dichiarati e limiti del profilo. Per feature non deterministiche, definire tolleranze e invarianti prima di confrontare. Non richiedere uguaglianza byte-per-byte se il comportamento è equivalente. Non usare dati di produzione o inviare input a una stampante per i test automatici.

**Prossimo incremento:** ruoli di estrusione e pareti Classic multiple configurabili. Test: cubo con 1/2/3 pareti, cavità con foro e parete troppo sottile; confrontare perimetri distinti, ingombro, aree escluse e ordine, senza spostare l'export dalla simulazione.
