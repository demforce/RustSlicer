# A1 · Esportazione sperimentale e rilettura

[Novità 0.6.0 · Processo avanzato, CAD A1 e confronto aggiornato](a1-process.md)

[Confronto del G-code finale](a1-confronto.md) · [Protocollo di collaudo progressivo](a1-collaudo.md)

> [!WARNING]
> I file contengono comandi macchina reali. Non inviarli direttamente alla stampante. Il profilo e il CAD sono stati verificati via software. Restano aperte le prove su firmware e hardware A1. L'app non si connette alla macchina.

## Prima prova senza installare nulla

1. Avvia il pacchetto desktop 0.4.1. Nel pannello **Progetto** apri **Libreria non planare · A1**, seleziona **Onda** e premi **Genera e simula**. In alternativa usa **Prova demo CAD A1**.
2. Verifica gli strati con la timeline. **Testina** mostra o nasconde il CAD. Con un tuo STL usa **Non planare**, **A1**, **CAD integrato** e **Affetta**.
3. Premi **Esporta A1 · G-code / 3MF** nel pannello del progetto. Confronta i volumi XY e XYZ e scegli il metodo di estrusione.
4. Scegli **Bambu 3MF** oppure **G-code**. Inserisci un percorso scrivibile nuovo, per esempio `C:\Users\Nome\Documents\onda.gcode.3mf` oppure `/home/nome/onda.gcode`. Il programma protegge i file esistenti.
5. Seleziona **Riapri nel visualizzatore al posto del progetto** e premi **Salva e verifica**. Il salvataggio confronta i byte riletti e riesegue la simulazione anche quando lasci la casella vuota. Per riaprire in seguito, trascina il file nella finestra o usa **Apri file**.

![Confronto delle due estrusioni per il campione Onda](assets/a1-export.png)

Il comando **G-code sim.** nella barra superiore rimane separato e produce il precedente file di sola simulazione. La rilettura A1 accetta il formato sperimentale v2 e i file v1 prodotti da Orca Rust 0.4.0, con una piastra e un file di massimo 96 MiB. Il visualizzatore usa il G-code racchiuso nel 3MF. Aprire il progetto in un altro slicer e riaffettarlo genera un percorso differente.

## Profilo e calcolo

| Voce | Implementazione |
|---|---|
| Macchina | A1 con testina CAD, ugello 0,4 mm, Bambu PLA Basic da 1,75 mm, PEI testurizzato. Una sola bobina. |
| Geometria | Fondo piano, pareti verticali, impronta rettangolare con eventuali fori rettangolari e tetto senza sbalzi. Linea da 0,40 mm. |
| Transizione | Primo strato piano da 0,20 mm. La quota cresce per interpolazione fino alla superficie finale. Lo spessore locale ammesso è 0,08–0,28 mm. |
| Estrusione | Sui perimetri iniziali si usa la sezione (larghezza − altezza) × altezza + π × (altezza / 2)². Sugli altri tratti si usa larghezza × spessore verticale medio. Il volume è la sezione per la lunghezza scelta e il rapporto di flusso 0,98. E relativo è il volume diviso per la sezione del filamento. |
| Proiezione XY | Predefinita. Integra lo spessore verticale sull'impronta orizzontale. |
| Percorso XYZ | Usa la lunghezza spaziale come se la sezione restasse perpendicolare alla tangente. Aumenta il volume sui tratti inclinati. Il confronto non costituisce una calibrazione. |
| Limiti | Vincoli per asse XYZE e portata fino a 21 mm³/s. Massimi aggiuntivi del percorso modello di 40 mm/s in deposito, 100 mm/s nei viaggi XY e 10 mm/s nei sollevamenti verticali. |
| Sequenze | Avvio e fine derivati dal [profilo incorporato](../profiles/a1/README.md). L'area di livellamento e le quote di uscita dipendono dal percorso. L'export riserva i primi 5 mm in Y per le linee frontali e richiede Z massima del deposito inferiore a 156 mm per il ramo finale disponibile. |

Il motore Rust rappresenta gli spostamenti XYZ, le deposizioni, le retrazioni e le riprese come segmenti distinti. Si ispira al concetto di percorso esplicito di [FullControl](https://github.com/FullControlXYZ/fullcontrol). Funziona offline senza dipendere da Python, FullControl o Bambu Studio.

## Transizioni e firmware

Il riempimento procede a serpentina nelle fasce della stessa larghezza. Sui raccordi laterali tra passate opposte adiacenti si evita la retrazione sotto la soglia del profilo. Il rialzo resta attivo sugli strati inclinati. La ventola di parte segue il tempo nominale di strato.

Il formato v2 comprende M1003 e le sequenze condizionali di timelapse e controllo testina estratte da Studio. Il visualizzatore ne controlla il contenuto e il rientro, ed esclude il tempo e il moto condizionale dal disegno. Solo il firmware della macchina può determinare i rami attivi.

## Cosa viene controllato

La simulazione preventiva verifica pendenza e interferenze con i cordoni. L'esportatore rilegge le istruzioni scritte, controlla sequenze, estrusione, limiti di moto, progressione di Z e possibili contatti. Il 3MF include mesh chiusa del pezzo dopo le eventuali correzioni, miniature, ingombri, profilo, intervallo degli strati, massa e tempo nominale del modello. CRC32 e MD5 rilevano errori di trasferimento e non certificano la provenienza di un file.

La riproduzione ricostruisce il blocco del pezzo dai comandi G1 con i relativi avanzamenti. La posizione iniziale assume la seconda linea di calibrazione. Se il firmware la salta, la Y iniziale può differire fino al primo posizionamento XY. Riscaldamento, spurgo, livellamento, parcheggio, accelerazioni reali e comandi condizionali del firmware restano fuori dalla timeline. Il tempo mostrato prima dell'esportazione usa le velocità della simulazione generica e può differire dalla rilettura.

Il CAD ricostruito è una stima. Per un file creato con il profilo STEP opzionale riusa lo stesso profilo in lettura. Il codice non incorpora la geometria della testina nel file. Servono ancora riscontri fisici su ingombri, origine, controllo Z, adesione, portata e compatibilità delle sequenze con il firmware specifico. L'assenza di avvisi non garantisce una stampa sicura.

## Regressione offline

```sh
cargo test --locked --test a1_export
cargo run --locked --example a1_lab -- fixtures/prova-a1
```

Il secondo comando richiede una nuova sottocartella in una directory esistente. Genera quattro STL e i due formati per ciascuna modalità. Con i valori iniziali da 12 × 12 mm, base 1,6 mm, rilievo 0,4 mm e quattro celle per lato, ogni modello produce 10 strati e 3.238 movimenti del pezzo inclusi i comandi di sola estrusione.
