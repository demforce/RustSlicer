# Geometria non planare per Bambu Lab

## Origine dei dati

Il riferimento è il [catalogo BBL di Bambu Studio](https://github.com/bambulab/BambuStudio/blob/master/resources/profiles/BBL.json), versione 02.09.00.89. La tabella in [machine.rs](../src/machine.rs) riporta i dati geometrici dei 16 modelli elencati, per ugello da 0,4 mm. Usa i valori dei [profili macchina](https://github.com/bambulab/BambuStudio/tree/master/resources/profiles/BBL/machine) con le impostazioni ereditate dai file comuni. Non sono inclusi script macchina.

Per la [A1](https://github.com/bambulab/BambuStudio/blob/master/resources/profiles/BBL/machine/Bambu%20Lab%20A1%200.4%20nozzle.json) si usano i seguenti valori.

| Dato | Valore | Uso nella simulazione |
|---|---:|---|
| Volume | 256 × 256 × 256 mm | Limiti delle coordinate, rialzo compreso |
| `nozzle_height` | 4,76 mm | Distanza verticale presunta dalla punta alla base della testina |
| `extruder_clearance_max_radius` | 73 mm | Raggio massimo ammesso per i componenti A1 |
| `extruder_clearance_height_to_rod` | 25 mm | Altezza prudenziale della traversa dalla punta |
| `min_layer_height`, `max_layer_height` | 0,08 e 0,28 mm | Intervallo degli spessori verticali |

Per i modelli con due estrusori si considera la zona raggiungibile dal primo, compresa la sua altezza utile. La seconda punta e i cambi utensile non sono simulati. Per P1 e X1 si esclude in modo prudenziale l'angolo 18 × 28 mm mediante i rettangoli di ingombro dei triangoli. In CLI, i modelli con spazi richiedono le virgolette, ad esempio `--non-planar "A1 mini"`. Le coordinate STL in CLI hanno offset zero.

Nel core, `Machine::prepare` applica volume, zone escluse e limiti di spessore del profilo scelto. `Job::prepare_with_head` usa il volume del chiamante e il minimo generico di 0,02 mm. `Job::prepare_non_planar` usa quest'ultima modalità con l'ingombro predefinito della A1.

## Assemblaggio A1

Il [profilo A1 di Bambu Studio](https://github.com/bambulab/BambuStudio/blob/211e4497b37cabce91e8cc64bf078f20ea7ec844/resources/profiles/BBL/machine/Bambu%20Lab%20A1.json) identifica la geometria del piatto. Nell'indice di quella revisione ho trovato un [hotend generico](https://github.com/bambulab/BambuStudio/blob/211e4497b37cabce91e8cc64bf078f20ea7ec844/resources/profiles/BBL/bbl-3dp-hotend.stl) con ingombro di 4,1 × 3,5 × 12 unità STL. Il profilo alternativo [CAD integrato](a1-locale.md) usa un modello 3D ricostruito separatamente. Le dieci scatole in [assembly.rs](../src/machine/assembly.rs) sono stime modificabili, senza validazione fisica. Rappresentano il blocco riscaldante, i due convogliatori, due ventole, il sensore, il dissipatore, il carrello, il gruppo estrusore e motore e la copertura frontale.

In **Componenti A1 · stime** i limiti minimi e massimi in mm sono relativi al supporto, con origine alla base del blocco. Per ottenere le coordinate nel riferimento della punta il motore aggiunge lo scostamento XY e la sporgenza in Z. La simulazione usa assi fissi rispetto al piatto, con +Z verso l'alto. L'opzione **Testina** mostra gli spigoli dei volumi usati nel calcolo.

Per sostituire una stima, indica il percorso di un file STL chiuso del singolo componente e scegli **Misura ingombro da STL** nella relativa sezione. Il file deve essere già orientato come la stampante e posizionato in mm rispetto alla punta in (0, 0, 0). L'import ricava il parallelepipedo minimo allineato agli assi e conserva la posizione. Non ricentra il pezzo e non riproduce cavità o smussi. Il controllo verifica che i volumi non si compenetrino tra loro o con il cono, che restino nel raggio del profilo e che ci sia spazio per il margine. Un'importazione rifiutata lascia invariato il componente. Le scatole possono intersecarsi anche quando le forme vere combaciano. Le impostazioni restano in memoria per la sessione.

## Angoli e strati

L'asse dell'ugello è fisso lungo −Z. L'incidenza è l'angolo fra la normale uscente della superficie e +Z. Si calcola su ogni triangolo superiore, anche quando il percorso corre lungo una curva di livello. La pendenza deve essere inferiore sia all'incidenza ammessa sia a 90° meno metà dell'angolo totale del cono esterno. Il controllo di collisione può escludere anche pendenze inferiori.

La sezione **Pendenze locali** mostra per ogni triangolo superiore la pendenza, il limite, il componente che lo determina, il centro XY e il verso di massima salita. Per una faccia T, l'insieme degli spostamenti orizzontali tra due punti di T è un esagono convesso T − T. Si interseca questo esagono con la proiezione XY di ogni componente. Se la massima proiezione lungo la salita vale d > 0, il componente impone un limite di `atan2(quota inferiore − margine, d)`. Il limite finale è il minimo tra i valori ottenuti, il vincolo della traversa e quelli dell'ugello. La verifica lungo le traiettorie controlla anche gli ostacoli appartenenti a triangoli diversi. Invertire il verso di percorrenza, a parità di superficie, non ruota la testina.

**Ipotesi modificabili, senza validazione hardware**. Il cono esterno iniziale è di 60°, il diametro esterno della punta è 0,60 mm e l'incidenza limite è 20°. Il foro da 0,4 mm da solo non determina queste dimensioni. Il limite di 20° non è un valore certificato da Bambu Lab. Il centro dell'ingombro coincide inizialmente con la punta in XY. Gli scostamenti X e Y spostano il centro della testina rispetto alla punta attiva. Le modifiche valgono per la sessione e la selezione di un modello ricarica i valori iniziali.

Con primo strato piano di altezza `h`, superficie locale `H(x,y)` e `N` strati, la quota dello strato di indice `i` è

```text
Z(i,x,y) = h + i / (N − 1) × (H(x,y) − h)
```

Per una superficie inclinata si richiedono almeno tre strati. Ad ogni XY lo spessore dopo il primo strato è costante e vale `(H − h)/(N − 1)`. Per esempio con h = 0,20 mm e N = 10, in un punto alto 1,10 mm si depositano altri nove strati da 0,10 mm. Al colmo alto 2 mm sono nove strati da 0,20 mm.

La pendenza angolare cresce più rapidamente al primo passaggio. Per limitarne l'aumento a Δ (inizialmente 5°) si impone `N − 1 ≥ tan(angolo massimo della superficie) / tan(Δ)`. Se servono più strati, lo spessore e l'estrusione vengono ricalcolati. Se manca spazio per lo spessore minimo anche in un solo vertice, la preparazione si ferma.

## Verifica dell'ingombro

La simulazione confronta ogni segmento di estrusione con i triangoli della superficie nel riferimento della punta. Le cinque facce del prisma percorso da ciascun triangolo relativo vengono ritagliate contro i piani dell'ingombro. Questo include gli ostacoli a metà movimento. Per questa interpolazione lineare il dislivello relativo positivo massimo si raggiunge all'ultimo strato. Lo stesso vale rispetto allo strato precedente, sottraendo un passo locale. Se si cambia la legge di interpolazione, questa semplificazione deve essere rivalutata.

- La punta e il cono sono approssimati con un tronco di cono a sezione ottagonale circoscritta, prolungato verso l'alto. Sullo strato precedente si verifica l'intero ingombro. Sullo strato corrente viene ammesso il contatto entro il raggio esterno della punta più metà larghezza linea, per rappresentare la zona di deposizione.
- Sulla A1 ogni componente occupa la propria impronta dalla quota inferiore verso l'alto, dato che il pezzo è pieno sotto la superficie. Gli altri modelli mantengono l'ingombro generico a base quadrata. La traversa viene trattata come un piano sull'intero piatto. Da entrambe le altezze si sottrae il margine, inizialmente 0,20 mm. Si considera l'intera superficie corrente, anche dove il materiale deve ancora essere depositato. Sono possibili falsi positivi.
- Gli spostamenti orizzontali avvengono sopra la superficie più alta dello strato, con lo stesso margine. Le salite e discese verticali agli estremi dei percorsi allontanano la testina dalla superficie rispetto alla posizione di deposizione.

Questi controlli riguardano il modello ideale. Non descrivono il CAD effettivo di convogliatori, sensori e supporti, i limiti del telaio, la deformazione del materiale o la dinamica degli assi. Nessun collaudo fisico è stato eseguito. **Non inviare il G-code alla stampante.**

## Collisioni durante la riproduzione

La vista **Simulazione** aggiunge un controllo progressivo a quello preventivo sulla superficie completa. Calcola gli avvisi una volta, in ordine di deposizione, così la velocità di riproduzione e i salti nel tempo non cambiano l'esito.

Prima di registrare il materiale di un movimento, il simulatore confronta il percorso della testina con la superficie dei cordoni già deposti. Ogni cordone è una striscia di larghezza nominale con due triangoli superiori, a quota variabile lungo il percorso. Le estremità sono piane. Si conservano lo strato precedente e la parte già completata dello strato corrente. Con l'impronta XY costante e le quote strettamente crescenti di questo generatore, lo strato precedente copre quelli più vecchi. La salita iniziale di uno strato parte ancora dalla zona di contatto dell'ultimo cordone dello strato precedente.

Per ciascun movimento si registra il primo possibile contatto. Il simulatore restringe per bisezione il tratto percorso fino al contatto e associa l'istante al movimento e al cordone interessato. Durante l'ispezione, entrambi sono evidenziati in rosso. Un avviso etichettato **Verifica preventiva** indica invece l'inizio di un segmento rifiutato dal controllo sull'intera superficie. Può riferirsi a materiale ancora da depositare. Entrambi i tipi di avviso bloccano l'export desktop e CLI per i profili macchina.

La simulazione rappresenta geometria e tempi nominali. Non modella il materiale fuso, gli effetti termici, le accelerazioni o l'ingombro di componenti assenti dal profilo.

## Correzione locale

La modalità predefinita conserva la geometria richiesta. In **Correzione locale automatica** si può consentire una riduzione massima in Z, inizialmente 0,10 mm. Nel core il parametro è `Machine::max_drop`. Lo zero disattiva la correzione. L'originale STL rimane intatto, ma la superficie riprodotta dal G-code di simulazione può diventare più bassa.

1. Per ogni triangolo oltre limite il motore riduce il gradiente mantenendo il vertice più basso. Applica la stessa quota ai vertici condivisi e verifica di nuovo le facce adiacenti.
2. Se rimane un'interferenza con una zona vicina, riduce progressivamente il rilievo della faccia coinvolta. Quando serve prova una superficie piana nella zona incompatibile. Per una rampa sottile che non ammette tre strati, prova un tetto piano a due strati.
3. Ogni proposta rispetta la tolleranza rispetto alle quote originali. Dal momento che la triangolazione XY rimane invariata, il massimo scostamento si trova sui vertici. Sono ricalcolati numero di strati, transizione, estrusione, spostamenti, interferenze preventive e contatti con il materiale già deposto.
4. Trovata una soluzione, il motore prova a ridurre la modifica tra l'ultimo tentativo rifiutato e quello ammesso. Si ferma dopo otto bisezioni o quando la differenza scende a 0,001 mm. Vengono accettate soltanto soluzioni verificate.

La ricerca è locale e limitata a dodici passaggi di modifica. Non garantisce l'ottimo globale. Se non trova una soluzione, mantiene il blocco. Quando il percorso originale è disponibile si può ancora ispezionarlo nella simulazione. Il riepilogo delle modifiche compare nell'app e in un commento del G-code. L'appiattimento riguarda la superficie ideale della zona interessata, con gli stessi limiti geometrici del generatore non planare.
