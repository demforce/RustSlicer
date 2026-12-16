# A1 · Confronto del G-code finale

[Novità 0.6.0 · Processo avanzato, CAD A1 e confronto aggiornato](a1-process.md)

**0.4.1 · Soglie software raggiunte. Stampa Rust ancora sospesa.** Il confronto sui file è positivo. Prima della prova fisica restano da verificare la risposta del firmware installato, gli ingombri reali e i movimenti di servizio della macchina.

**Aggiornamento successivo.** La [verifica firmware e XYZ](a1-xyz.md) aggiunge un decimo caso sulla stessa rampa. Le tabelle qui sotto conservano la prova iniziale. Il comando di riproduzione ora include anche la diagonale.

## Nove modelli, due calcoli di estrusione

Bambu Studio 02.09.02.65 per Linux ha eseguito 27 slicing planari, tre per STL. Orca Rust ha prodotto 18 esportazioni A1 sugli stessi modelli centrati. I tre solidi piani isolano le differenze di processo. Sugli altri Studio approssima la superficie con gradini e Rust varia Z lungo i cordoni.

| Campione | Studio mm³ | Rust XY mm³ | Rust XYZ mm³ | Δ XY | Retrazioni S / R | Z in deposito mm/s |
|---|---:|---:|---:|---:|---:|---:|
| Cubo | 123,811 | 125,184 | 125,184 | +1,11% | 21 / 21 | 0,000 |
| Con foro | 91,807 | 93,676 | 93,676 | +2,04% | 36 / 61 | 0,000 |
| Piano 12 mm | 279,510 | 281,850 | 281,850 | +0,84% | 21 / 21 | 0,000 |
| Rampa 0,1 mm | 279,510 | 274,794 | 274,797 | −1,69% | 21 / 21 | 0,333 |
| Rampa 0,4 mm | 250,491 | 253,626 | 253,672 | +1,25% | 24 / 21 | 1,333 |
| Onda | 250,575 | 253,626 | 253,809 | +1,22% | 25 / 21 | 2,661 |
| Cupola | 244,600 | 247,472 | 247,583 | +1,17% | 24 / 21 | 3,980 |
| Sella | 251,668 | 253,640 | 253,700 | +0,78% | 27 / 21 | 1,998 |
| Cresta | 103,214 | 104,295 | 104,587 | +1,05% | 24 / 17 | 3,332 |

**Lettura della tabella.** Studio indica la mediana delle tre prove. Δ XY confronta Rust XY con questa mediana. S / R indica i cicli di retrazione Studio e Rust, compresa la retrazione finale. Z è il massimo della componente verticale in deposito Rust. XY e XYZ indicano il metodo di dosaggio.

## Risultati rispetto alla 0.4.0

**Retrazioni.** Il piano passa da 291 a 21 retrazioni da 0,8 mm, il cubo da 191 a 21 e il foro da 321 a 61. La mediana di Studio sul foro è 36. La nuova sequenza alterna passate contigue, mantiene le retrazioni su cambi di strato e attraversamenti e conserva il sollevamento sulle superfici inclinate.

**Primo strato.** La sezione arrotondata dei perimetri porta il volume del primo strato con foro da 9,408 a 9,004 mm³. Studio ne comanda 8,912. Lo scarto scende da +5,56% a +1,03%. Sul cubo è −0,98% e sul piano −0,69%. Il dosaggio del riempimento rimane invariato.

**Soglie del protocollo.** Su cubo, piano e foro entrambe le modalità rispettano il ±3% sul volume totale e iniziale e il limite di due volte le retrazioni mediane Studio. I valori descrivono il materiale comandato. La copertura attorno al foro, l'adesione e l'eventuale filamento trascinato fra le passate richiedono riscontri reali.

## Verifiche per fase

| Fase | Risultato osservato |
|---|---|
| Profilo | BBL 02.09.00.89, 16 file di origine verificati. Coincidono i 618 parametri confrontati. Ugello 0,4 mm, PLA Basic, PEI testurizzato e processo pieno a una parete. |
| Avvio | Coincidono i comandi attivi, inclusi homing, spurgo e regione G29, esclusi commenti, spazi e stime M73 P. Le sequenze derivano da Studio. Rust ribadisce modalità e attese termiche a 65 e 220 °C. |
| Deposizione | Primo strato a 0,20 mm. Estremi XY iniziali entro 0,01 mm. Sul piano da 12 mm i comandi M204 fuori dai blocchi opzionali passano da 1.684 a 85, contro 51 di Studio. Rust usa rialzi lineari, Studio anche pulizia in retrazione e archi G3. |
| Firmware | M1003 dal secondo strato fino all'ultima retrazione. M73 L e M991 coerenti con gli strati. Verificati 176 blocchi condizionali di timelapse e controllo testina, confrontando i comandi Studio per fase e adattando Z. |
| Rientro | Dopo il servizio Rust ripristina le modalità, la quota libera e la posizione XY prima di scendere. La verifica riguarda i comandi scritti. Le posizioni di servizio esterne al piatto e i rami effettivamente eseguiti dipendono dal firmware. |
| Ventola | Spenta sul primo strato. Dal secondo interpola fra 60% e 80% in base al tempo nominale. Sul piano S201,45 come Studio. Sulla cupola scende a S196,35, mentre Studio raggiunge S204. |
| Uscita | Bilancio finale −0,8 mm entro 0,0001 mm. Stessi comandi di fine, con tre quote adattate al picco Z su quattro geometrie. Scarto massimo 0,010 mm. |

**Limiti osservati.** Picchi del blocco Rust del pezzo X/Y/Z/E di 100 / 100 / 10 / 30 mm/s e accelerazioni proiettate di 1.500 / 1.500 / 1.500 / 500 mm/s². La velocità E e l'accelerazione Z raggiungono il limite nominale. Portata massima 3,136 mm³/s su 21. Misure teoriche, esclusi i rami opzionali.

**Copertura.** Per ciascun metodo 10.054 deposizioni XZ o YZ. Nessuna muove X, Y e Z insieme. La cresta usa 8 strati Rust e 10 Studio, gli altri 10. Tutti i 18 archivi contengono il G-code atteso e la rilettura CAD non ha segnalato collisioni sul pezzo. Restano esclusi i servizi macchina.

## Metodo e riproduzione

Il volume deriva dalla somma degli E positivi in traslazione nel blocco pezzo per la sezione del filamento da 1,75 mm. Sono esclusi spurgo, riprese di sola E, pulizia in retrazione e rami opzionali delimitati da Studio. Gli archi di sollevamento senza deposito sono contati a parte. Una retrazione suddivisa fra pulizia e richiamo dell'estrusore vale un ciclo. La CLI ha segnalato un errore grafico GLFW in ambiente senza display Wayland, ha terminato con codice zero e il G-code separato coincide con quello interno a ogni 3MF.

Con Rust e dipendenze in cache, Python 3.10+ e la [versione di Studio usata](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65), eseguire dalla radice con una nuova cartella di destinazione.

```sh
python3 scripts/a1_benchmark.py --studio "$STUDIO/AppRun" \
  --bbl "$STUDIO/resources/profiles/BBL" --repeats 3 fixtures/a1-benchmark
python3 -m unittest discover -s scripts -v
cargo test --locked --test a1_export
```

La sottocartella `results/` contiene [summary.csv](results/a1-0.4.1.csv), `layers.csv` e `metrics.json` con hash SHA-256, misure, limiti osservati, istruzioni opzionali e differenze di fine stampa. Le cartelle di lavoro `rust/` e `studio/` contengono programmi macchina riservati all'analisi offline. Il completamento dello script non autorizza la stampa. Vedi il [protocollo progressivo](a1-collaudo.md).
