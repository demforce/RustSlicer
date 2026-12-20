# Prima prova dimensionale con Bambu Lab A1

Il [provino STL](A1-40x24x4.stl) è un blocco con foro passante al centro. Le dimensioni nominali sono 40 × 24 × 4 mm e il diametro del foro è 10 mm. Ha una base piana e non richiede supporti. Il lato lungo identifica X. Il file contiene solo geometria, senza comandi macchina.

## Prima della prova

1. Esegui configurazione e calibrazione iniziali della A1 secondo le istruzioni del produttore. Verifica fisicamente diametro dell'ugello, piatto e materiale.
2. Apri **lo STL** in OrcaSlicer o Bambu Studio. Seleziona Bambu Lab A1, il diametro effettivo e il profilo corrispondente al filamento e al piatto installati. Il confronto software ha usato A1 con ugello da 0,4 mm, Generic PLA e 0.20mm Standard. Se la tua configurazione differisce, annota i parametri reali.
3. Mantieni la scala al 100%, il lato maggiore parallelo a X e il foro verticale. Centra il pezzo e controlla che appoggi sul piatto. Affetta con il profilo della macchina. Con strati iniziali e ordinari da 0,20 mm sono previsti 20 strati.
4. Esamina il primo strato e il foro in anteprima. Usa il flusso di stampa ufficiale della stampante e presidia la prova. Interrompi in caso di anomalie. I file di simulazione Rust e il G-code Marlin generico sono incompatibili con questa prova.

## Misure da registrare

A pezzo freddo, misura tre volte X, Y, Z e il diametro interno sui due assi. Per X e Y misura a metà altezza, evitando lo schiacciamento del primo strato. Azzera il calibro prima delle misure. Registra le letture in millimetri in [misure.csv](misure.csv), insieme a firmware, materiale, profilo, orientamento, strumento e osservazioni. Per ogni quota calcola lo scarto come media meno nominale. La differenza fra i diametri medi X e Y indica l'ovalizzazione del foro.

La precisione delle traiettorie simulate non è una tolleranza garantita sul pezzo fisico. Questa prova misura la combinazione di stampante, filamento e slicer usato per la stampa. Per convalidare un eventuale futuro export diretto A1 dal motore Rust occorrerà una seconda prova dedicata.

## Riproduzione software

Il modello è generato da `python3 fdm/scripts/coupon.py provino.stl` dalla radice del progetto. Il file incluso ha 1.024 triangoli. Per la simulazione integrata apri il file STL o [3MF](A1-40x24x4.3mf) dal menu File. In **Processo avanzato · Rete → Calibrazione → Misure del provino A1** puoi importare o salvare una scheda CSV o JSON. I dati delle misure restano separati dai parametri di slicing.

## Calcolo delle deviazioni

Conserva una copia del CSV per ciascun pezzo. Lascia invariate le intestazioni e le quote nominali, inserisci le 15 letture e salva in UTF-8. Il programma accetta sia CSV con virgole e punto decimale sia CSV con punto e virgola e virgola decimale. Dalla cartella del provino esegui con Python 3

```sh
python3 analizza.py misure.csv
```

Per ogni quota ottieni media, scarto con segno e intervallo fra la misura massima e la minima. L'ultima riga riporta la differenza assoluta tra i due diametri medi. Il modello CSV vuoto viene rifiutato. Non è impostata una soglia di accettazione fisica.

## Verifiche fisiche

Il file 3MF accanto allo STL contiene lo stesso provino geometrico. La simulazione con suffisso `.simulation.gcode` serve esclusivamente per l’ispezione e non va inviata a una macchina. Nel programma di destinazione riseleziona A1 standard, ugello effettivo, piatto, materiale, processo, orientamento, adesione, supporti e calibrazioni. Controlla il foro, l’anteprima di tutti gli strati e l’assenza di movimenti fuori volume.

**Collaudo fisico in attesa.** Prima di ogni prova occorrono autorizzazione esplicita, presenza sul posto e conferma di modello, firmware, ugello, materiale, piatto, stato delle calibrazioni e condizioni ambientali. Archivia checksum, impostazioni, foto e letture grezze per tre pezzi freddi per variante. Registra separatamente il controllo affettato nello slicer ufficiale e la geometria riesportata da Rust e riaffettata con gli stessi parametri. Entrambe le prove usano percorsi del programma ufficiale. La terza prova, diretta, resta esclusa finché mancano formato A1 convalidato, sequenze di avvio e fine, limiti macchina e verifica indipendente su hardware.

### Ordine di lavoro proposto

Usa campioni separati con identico orientamento, stesso lotto di filamento e medesima altezza strato. Le varianti si configurano nello slicer di destinazione. Nessun cambio automatico lungo Z. Controlla ogni variante nel riepilogo e nell’anteprima prima di qualsiasi prova autorizzata. Se la variante supera i limiti documentati dal produttore, omettila.

1. Temperatura sul provino. Confronta nominale e ±5 °C a velocità e ventola costanti. Scarta delaminazioni, fili e superfici irregolari. Questo controllo visivo non misura la resistenza.
2. Flusso sul piano superiore. Con temperatura scelta confronta rapporto nominale e ±2%. Cerca chiusura fra linee senza creste. Solo dopo aver scelto il campione, usa **Profili locali → Correzione di flusso**, salva con nome nuovo e carica esplicitamente la copia. Conserva la versione precedente.
3. Retrazione. Duplica a 20 mm di distanza, mantieni fissi temperatura, flusso e velocità di spostamento. Confronta valore base e ±0,1 mm nel programma di destinazione. Controlla fili e lacune alla ripartenza. Se il profilo non consente la variazione, salta il confronto.
4. Dimensioni. Ripeti il provino singolo e usa la scheda CSV o JSON. Registra parametri e variante nel campo profilo. Le proposte non si ricavano automaticamente dagli errori dimensionali, che dipendono anche da ritiro, strumento e orientamento.

### Matrice fisica preliminare

Sono obiettivi di progetto proposti, da confermare prima delle prove. Non costituiscono garanzie della macchina.

| Pezzo | Criterio su ogni ripetizione |
|---|---|
| Provino | Scarto assoluto XYZ e foro ≤ 0,20 mm, differenza tra diametri ≤ 0,15 mm e intervallo delle letture ≤ 0,10 mm |
| Pareti 0,30 e 0,54 mm | Continuità su 10 mm senza interruzioni, misurare spessore in tre punti |
| Ponte 4 mm | Nessun filo staccato e freccia ≤ 0,30 mm |
| Mensola con supporti | Rimozione senza fratture e scarto sottosuperficie ≤ 0,30 mm |
| Accoppiamento | Perno nominale 9,7 mm libero nel foro da 10 mm, documentare gioco reale |
| 3DBenchy | Completamento, camino aperto e dimensioni principali entro ±0,30 mm rispetto al CAD |

Usa strumenti con risoluzione adeguata e registra gli esiti inconcludenti. Il perno di riscontro e il modello esterno non sono forniti.
