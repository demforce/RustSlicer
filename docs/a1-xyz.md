# A1 · Firmware, passate diagonali e riscontro fisico

[Novità 0.6.0 · Processo avanzato, CAD A1 e confronto aggiornato](a1-process.md)

**La stampa sperimentale resta sospesa.** Il firmware dichiarato è 01.09.00.00. Nessuna connessione alla stampante e nessuna osservazione dei movimenti reali. Per le misure sulla macchina vedi la [scheda di riscontro](a1-misure.md).

## Cosa può dire Bambu Studio

Bambu Studio 02.09.02.65 per Linux identifica la A1 standard come N2S. La tabella locale `resources/printers/N2S.json` contiene le voci 00.00.00.00 e 01.01.50.01. Manca una voce esatta per 01.09.00.00. Questo da solo non indica incompatibilità. La tabella di base dichiara timelapse, livellamento e recupero dei passi. Il campo `support_wrapping_detection` è falso, mentre il modello di G-code include comandi G39 condizionali. I due dati non consentono di dedurre se il controllo si attivi, né quali movimenti compia.

**Controllo dei comandi.** Per ciascuno dei 196 blocchi di servizio dei 20 file Rust il test considera 16 combinazioni teoriche. I quattro bit in `branches.csv` indicano, in ordine, timelapse, controllo al terzo strato, rilevamento e superamento della soglia di massa. L'analisi ipotizza la semantica booleana di M622 J1 e M623. Verifica annidamento, quote esplicite, assenza di estrusione nei movimenti di servizio e ripristino di G90, M83, accelerazione, Z e XY. Le sequenze condizionali coincidono con Studio per fase, normalizzando il sollevamento.

Tutti i 3.136 scenari ripristinano la posizione comandata. Fra questi, 1.568 includono M971, 160 includono G39 e 272 includono G39.3. I gruppi possono sovrapporsi. Sono scenari possibili nel modello logico, senza stima delle frequenze reali. L'analisi non assegna una posizione fisica nota dopo i comandi proprietari. Anche un rientro esplicito lascia incerto il tragitto percorso dalla macchina. Il confronto di avvio e fine controlla i comandi scritti, senza espandere i loro rami.

Per chiudere la verifica servono evidenze riferite alla versione della macchina. Un filmato di una stampa ufficiale documenta i movimenti visibili. Per confermare stati interni, offset, condizioni di recupero e gestione delle macro occorrono documentazione del produttore o dati sincronizzati di un banco qualificato. Un filmato o la sola versione firmware non bastano. Evitare interruzioni provocate, comandi singoli o alterazioni delle protezioni.

## Traiettorie XYZ con estrusione

Dieci casi su nove STL, con 30 slicing Studio e 20 esportazioni Rust. La prova Diagonal usa lo stesso STL della rampa 12 × 12 mm, alta da 1,6 a 2 mm. Solo il percorso diagnostico Rust cambia il riempimento a −45°. Studio resta il riferimento planare e non riproduce la traiettoria tridimensionale. Il percorso di prova è disponibile nel laboratorio e non cambia la modalità standard del desktop. I 18 G-code precedenti sono identici byte per byte.

| Misura sulla rampa diagonale | Risultato |
|---|---|
| Primo strato | Piano a Z 0,20 mm. Scarto volume +0,20% rispetto a Studio |
| Strati 2–10 | 312 segmenti XYZ con E positivo per strato, 2.808 per metodo. 1.404 salite e 1.404 discese |
| Picchi sui soli segmenti XYZ | Z 0,943 mm/s e portata 3,112 mm³/s. Sul pezzo intero 1,333 mm/s e 3,136 mm³/s |
| Retrazioni | 411 nella prima prova, 21 dopo la correzione dei collegamenti fra passate, 24 in Studio |
| Dosaggio XY | 255,872 mm³, scarto +2,15% rispetto alla mediana Studio di 250,491 mm³ |
| Dosaggio XYZ | 255,897 mm³, scarto +2,16%. Stessa geometria, cambia il calcolo di E |
| Rilettura | 4.672 movimenti per file sulla rampa diagonale. Zero avvisi sul pezzo con CAD integrato e STEP |

Il controllo indipendente rilegge gli estremi arrotondati di ogni deposito. Per lo strato i da 1 a 10, Z in mm deve seguire 0,2 + (i − 1) × (1,4 + (X − 122) / 30) / 9. Controlla entrambe le direzioni, il dosaggio, la portata e i limiti nominali per asse. Non misura la dinamica reale. Il passo perpendicolare tra passate opposte adiacenti resta entro la larghezza di linea. Il breve trasferimento diagonale avviene a testina sollevata. Il test esclude i fori e i pezzi multipli.

## Riproduzione

Usare la [configurazione di laboratorio](a1-confronto.md) e una directory nuova. Il secondo comando usa il file privato di geometria [registrato](a1-locale.md) ed è opzionale.

```sh
python3 scripts/a1_benchmark.py --studio "$STUDIO/AppRun" \
  --bbl "$STUDIO/resources/profiles/BBL" --firmware 01.09.00.00 --repeats 3 fixtures/a1-xyz
cargo run --release --locked --example a1_step_check -- local-a1/head.bin fixtures/a1-xyz/rust/*.3mf
```

[Tabella dei risultati](results/a1-xyz.csv). In `results/`, `xyz.csv` riporta ogni segmento tridimensionale con la riga relativa al blocco del modello, `layers.csv` riporta gli strati, `metrics.json` comprende gli hash dei file e le versioni. La CLI ha segnalato GLFW in assenza di display. Tutte le elaborazioni sono terminate con successo, il G-code interno coincide con quello separato e Studio ha riconosciuto come chiusa la geometria dei 20 archivi Rust. Rilettura di tutti i 20 file con entrambi i CAD senza avvisi sul pezzo. Restano esclusi i movimenti di servizio.
