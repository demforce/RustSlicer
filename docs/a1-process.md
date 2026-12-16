# A1 non planare · Processo avanzato 0.6.0

**Uso sperimentale offline.** Nessun file è stato inviato alla stampante. La compatibilità con il firmware A1 01.09.00.00 e gli ingombri fisici restano da verificare. I risultati riguardano il percorso del pezzo. Homing, spurgo, calibrazioni, movimenti interni delle macro e parcheggio non sono simulati.

## Prova nell'app

1. Apri `samples/ridge.stl` e scegli **Processo avanzato · Rete** → **+ A1 non planare · CAD**. Il nuovo piatto conserva pareti, ordine, posizione della giunzione, polyholes, riempimento e strati pieni. Usa il profilo A1 con ugello da 0,4 mm, PLA Basic a 220 °C, PEI testurizzato a 65 °C, flusso 0,98 e retrazione 0,8 mm.
2. In **Stampante** imposta lo spostamento rispetto al centro del piatto. In **Qualità** scegli pareti, densità e disegno. In **Materiale** regola le velocità. I limiti macchina, il raffreddamento e la portata possono ridurle. I massimi sono 40 mm/s in deposito e 100 mm/s nei trasferimenti XY.
3. Premi **Simula A1 · CAD**. La finestra del processo si chiude al termine del calcolo. Controlla la cronologia, la posizione XYZ e gli avvisi nella scheda **Simulazione**. **Affetta** ripete il piatto applicato. Le modifiche nel pannello diventano attive alla successiva simulazione riuscita. **Torna al processo classico** annulla l'anteprima.
4. Se la verifica consente l'esportazione usa **Esporta A1 · G-code / 3MF** → **Salva e verifica**. Riapri il file per vedere la traiettoria scritta, inclusi i trasferimenti, le retrazioni e le velocità effettive comandate. La durata prima dell'esportazione è indicativa.

![Rilettura del 3MF creato dal piatto avanzato in Linux](assets/a1-process.png)

La prova grafica con la configurazione iniziale su `ridge.stl` ha prodotto 8 strati, 849 comandi G1 del pezzo e zero avvisi. Ripetuta la rilettura con la testina privata registrata da STEP. La distribuzione pubblica usa il CAD ricostruito in Rust.

## Come funziona

Il motore genera pareti e riempimenti distinti per strato. Le linee vengono tagliate sui bordi dei triangoli della superficie e proiettate in Z. La prima quota è 0,20 mm. Per lo strato con indice i da 1 a N−1 la quota è `0,20 + (quota_finale − 0,20) × i / (N−1)`. Il pianificatore adatta N ai limiti di pendenza e spessore locale di 0,08–0,28 mm. La spaziatura XY delle pareti usa l'altezza nominale. L'estrusione integra lo spessore del singolo tratto. Nel processo avanzato i contorni chiusi iniziali di ogni strato usano la sezione arrotondata, le passate aperte usano la sezione rettangolare. Si può scegliere la lunghezza proiettata XY o quella spaziale XYZ.

Il controllo preventivo verifica la superficie alla quota dello strato e il percorso effettivo di quel livello. Il controllo progressivo conserva anche i cordoni più vecchi ancora raggiungibili. Un avviso blocca entrambe le modalità di esportazione. La rilettura controlla anche il CRC, i parametri, le facce e la progressione locale dei G1 arrotondati. La configurazione Studio riporta i parametri comuni di pareti, densità, disegno e strati pieni. Il commento `ORCA_PROCESS` conserva le opzioni specifiche di Rust. Riaffettare il modello con Studio produce un percorso diverso.

Sono richiesti fondo piano, pareti verticali e una sola superficie superiore per ciascun punto di materiale. Sono disponibili sei riempimenti, ordine Sandwich, parete precisa, giunzione e polyholes anche ruotati. Scarf, supporti, orecchie, correzione automatica della superficie, calibrazioni, mesh adattiva, nastro e carrelli multipli restano esclusi dal flusso A1 CAD. Il motore blocca le combinazioni non supportate e i modelli oltre i limiti di calcolo. Il flusso standard conserva la correzione automatica.

## Confronto con Bambu Studio 02.09.02.65 per Linux

Tre esecuzioni planari indipendenti di Studio per caso con BBL 02.09.00.89. Per ciascun confronto il test verifica l'identità dello STL, i profili effettivi, i comandi iniziali e finali, i servizi condizionali, il primo strato, volume, retrazioni, assi e portata. Studio ha segnalato un avviso GLFW senza display, ha completato lo slicing e ha scritto file verificabili. I valori Studio sono mediane. Il campione diagonale riusa la rampa.

| Configurazione | Slicing Studio | File Rust XY e XYZ | Scarto di volume totale | Scarto assoluto massimo sul primo strato |
|---|---:|---:|---:|---:|
| [Classico, pieno](results/a1-060-classic.csv) | 30 | 20 | −1,69% … +2,16% | 1,03% |
| [Avanzato, pieno](results/a1-060-advanced.csv) | 30 | 20 | −2,61% … +1,35% | 1,03% |
| [Avanzato, griglia 30%](results/a1-060-sandwich.csv) | 12 | 8 | −9,60% … −9,27% | 0,42% |

Gli strumenti di regressione applicano ai tre solidi piani le soglie del 3% per primo strato e volume complessivo e di 2× per le retrazioni. Superate per entrambi i motori. I 20 G-code e i corrispondenti 3MF classici coincidono byte per byte con la prova precedente. Nel confronto avanzato pieno i due programmi usano una parete e tre strati pieni sopra e sotto. Nel confronto classico il preset conservava cinque strati superiori. Le differenze di configurazione cambiano anche le mediane di Studio.

| Avanzato pieno | Studio mm³ | Rust XY mm³ | Rust XYZ mm³ | Retrazioni Studio / Rust |
|---|---:|---:|---:|---:|
| Cubo | 123,523 | 122,883 | 122,883 | 21 / 21 |
| Foro | 90,708 | 90,042 | 90,042 | 38 / 61 |
| Piano | 278,745 | 278,337 | 278,337 | 21 / 21 |
| Rampa lieve | 278,745 | 271,471 | 271,475 | 21 / 21 |
| Rampa | 249,726 | 250,823 | 250,869 | 24 / 21 |
| Onda | 249,810 | 250,844 | 251,026 | 25 / 21 |
| Cupola | 243,837 | 245,307 | 245,419 | 24 / 21 |
| Sella | 250,903 | 250,847 | 250,905 | 29 / 21 |
| Cresta | 102,974 | 102,691 | 102,979 | 25 / 17 |
| Diagonale | 249,726 | 253,070 | 253,094 | 24 / 21 |

### Differenze aperte con il riempimento parziale

Tre pareti, due strati pieni sopra e sotto, griglia al 30%. Rust usa Sandwich e strati curvi. Studio usa l'ordine del profilo BBL e forma la superficie con gradini planari. Lo scarto confronta i volumi comandati per due geometrie di deposizione diverse. Non usarlo per aumentare il moltiplicatore del flusso.

| Griglia | Studio mm³ | Rust XY mm³ | Rust XYZ mm³ | Retrazioni Studio / Rust |
|---|---:|---:|---:|---:|
| Rampa | 201,658 | 182,863 | 182,882 | 23 / 83 |
| Onda | 201,678 | 182,907 | 182,982 | 27 / 83 |
| Cupola | 195,777 | 177,034 | 177,094 | 31 / 83 |
| Sella | 202,301 | 182,887 | 182,927 | 37 / 83 |

Sulla rampa Studio deposita 26,7 e 33,2 mm³ agli strati 7 e 8 dove Rust mantiene un interno parziale. Le retrazioni Rust sono da 2,24 a 3,61 volte quelle di Studio. Restano da approfondire la transizione tra griglia e superfici piene e i collegamenti tra passate. Studio inserisce inoltre un comando ventola M106 S255 nel ramo timelapse sulla rampa allo strato 7 e su cupola e sella allo strato 8. Il test registra queste differenze in `service_fans` e confronta separatamente la sequenza di movimento. Nessuna equivalenza di raffreddamento è stata dimostrata.

I 48 archivi hanno superato la verifica di integrità, la lettura geometrica di Studio con `--info` e il replay con il CAD integrato e quello derivato dallo STEP. Nessun avviso sul percorso del pezzo. I 472 blocchi di servizio sono stati analizzati in 7.552 combinazioni teoriche. La tabella N2S di Studio non contiene una voce esatta per 01.09.00.00. Vedi [limiti del confronto firmware](a1-xyz.md) e [protocollo di collaudo](a1-collaudo.md).

## Riprodurre il confronto

Usa tre directory di destinazione nuove. Lo STEP privato è facoltativo e serve soltanto per l'ultima verifica.

```sh
STUDIO=/percorso/squashfs-root
for mode in classic advanced sandwich; do
    case "$mode" in
      classic) set -- ;;
      advanced) set -- --advanced ;;
      sandwich) set -- --sandwich ;;
    esac
    python3 scripts/a1_benchmark.py --studio "$STUDIO/bin/bambu-studio" \
      --bbl "$STUDIO/resources/profiles/BBL" --firmware 01.09.00.00 \
      --repeats 3 "$@" "fixtures/$mode"
done
cargo run --locked --release --example a1_step_check -- local-a1/head.bin \
  fixtures/{classic,advanced,sandwich}/rust/*.3mf
```
