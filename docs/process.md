# Processo avanzato · 0.6.0

Nel pannello **Progetto** apri **Processo avanzato · Rete**. Trascina un file STL oppure scegli **Calibrazione**. Seleziona un profilo, regola i parametri e premi **Genera percorsi**. Il calcolo avviene in un thread separato. Cambiare profilo, geometria o piatto invalida l'anteprima.

![Foro poligonale con giunzione scarf e riempimento triangolare](assets/process.png)

**Piatto A1 non planare.** Scegli **+ A1 non planare · CAD**, regola la qualità e premi **Simula A1 · CAD**. La [guida dedicata](a1-process.md) descrive i controlli sulla proiezione, la rilettura e le differenze rispetto a Bambu Studio. Il piatto usa il profilo A1 integrato. La selezione della sola stampante Bambu nel menu generico mantiene il processo planare.

**Piatti planari e a nastro.** **Esporta corpo** scrive solo il blocco di processo in un nuovo file `.gcode.txt`. Contiene istruzioni reali, omette avvio, homing, verifica delle temperature raggiunte, uscita e parcheggio. Le velocità sono nominali e i trasferimenti non includono il controllo anticollisione. Non inviare il file alla macchina. I profili di dimensione e dialetto restano da verificare sul modello reale.

## Tre prove senza stampante

1. Trascina `samples/polyhole.stl`. In **Qualità** scegli tre pareti, Sandwich, Scarf 15 mm, Polyholes, rotazione e triangoli. Genera e osserva lo strato 13. Il foro nominale da 8 mm ha 16 lati con ugello da 0,4 mm. In rosa vedi i tratti della giunzione.
2. Trascina `samples/overhang.stl`. Attiva i supporti. Per un'altezza di 0,20 mm e distacco Z di 0,20 mm controlla lo strato 49, l'interfaccia, e il 50, lo spazio libero prima della mensola. Prova **Laterale** e sposta il cursore. Seleziona il profilo CR-30 e rigenera per vedere il piano inclinato.
3. In **Stampante** scegli IDEX o IQEX e poi **Copia** o **Specchio**. Disattiva **Dettaglio** per osservare i margini rossi e le corsie. Duplica il piatto per confrontare due configurazioni sullo stesso STL.

## Strumenti di calibrazione

Nella scheda **Calibrazione**, apri **Misure del provino A1** per registrare X, Y, Z e i due diametri del [provino con foro](../calibration/README.md). Ogni quota richiede tre letture in millimetri. La scheda mostra la media, lo scarto dal nominale, la differenza tra massimo e minimo e l’ovalizzazione del foro. I dati della prova restano separati dalle impostazioni del piatto. Per conservarli scegli un nuovo nome con estensione `.csv` o `.json` e premi **Salva nuova scheda**. L’importazione sostituisce le misure solo dopo la lettura del file.

Seleziona prova, valore iniziale, passo, altezza della fascia e numero di fasce. Le quote si arrotondano a strati interi. Ogni fascia richiede almeno quattro strati. In anteprima usa la vista laterale per la torre. Il primo strato conserva il limite di velocità iniziale. I profili JSON permettono di salvare i valori scelti dopo una prova.

| Prova | Geometria e parametro |
|---|---|
| Temperatura | Torre con ponti ripetuti. Varia il setpoint dell'ugello in °C |
| Flusso | Gradini pieni con superfici esposte. Varia il moltiplicatore di E |
| Retrazione | Due colonne separate. Varia la lunghezza di richiamo e ripresa in mm |
| Pressure advance | Spigoli a velocità controllata. Klipper SET_PRESSURE_ADVANCE, Marlin M900, Prusa M572 se supportato dal firmware |
| Velocità | Imposta mm/s sulle linee della fascia. Rifiuta una sequenza che supererebbe la portata |
| Portata volumetrica | Converte mm³/s in velocità dalla sezione arrotondata del cordone, dal flusso e dall'altezza |

Il programma genera i provini e le variazioni. La scelta del parametro migliore richiede misure. I comandi per la pressione dipendono dal firmware. Non trasferire un valore tra dialetti senza verificarne le unità.

## Contorni e riempimenti

Il motore elabora poligoni, isole e fori ottenuti dalle sezioni dello STL. Il centro della parete esterna dista mezza larghezza dal bordo. Nel percorso planare, **Parete precisa** mantiene una larghezza intera fra i primi due centri solo con l’ordine interna → esterna, come in OrcaSlicer Classic. Il percorso A1 CAD sperimentale conserva il proprio comportamento. Il sandwich con almeno tre pareti deposita la seconda, l'esterna e poi le restanti dal secondo strato. Sul primo procede dall'interno.

Le giunzioni possono essere anteriori, posteriori, vicine al punto precedente o sfalsate. Lo scarf interessa le pareti esterne dal secondo strato. Due rampe complementari condividono il materiale del tratto iniziale. La lunghezza è limitata al 45% del contorno. I polyholes convertono i fori riconosciuti come circolari in poligoni circoscritti con rotazione opzionale su cinque fasi. Verifica le pareti sottili intorno ai fori e i dettagli inferiori alla larghezza di linea.

Sono disponibili linee alternate, griglia, triangoli e concentrico. Il riempimento è ritagliato sul nucleo interno. Le superfici superiori e inferiori usano linee piene. La densità è un obiettivo di spaziatura. I tratti incrociati e i dettagli sottili possono produrre scostamenti. Il limite è un milione di tratti.

## Supporti e adesione

Lo sbalzo si misura dalla verticale. **Riduci gli sbalzi** taglia la geometria oltre l'angolo ammesso, a partire dalla sezione inferiore già corretta. Lo STL originale resta intatto. Disattiva questa opzione per conservare la mensola. I supporti sono colonne con interfaccia più densa, distacco XY e distanza verticale arrotondata per eccesso. **Forza** include anche le porzioni sporgenti entro soglia. **Blocca** prevale. I rettangoli sono espressi in coordinate di sezione e valgono su tutta l'altezza.

Il raggio delle orecchie controlla i dischi di brim sui vertici convessi del primo strato. La mesh limita il sondaggio al rettangolo che comprende percorsi, copie e adesione, con margine e bordi esclusi configurabili. Verifica tali bordi sulla macchina, tenendo conto dello scostamento della sonda. Il comando è disponibile per Klipper e Marlin con G29 bilineare. Nel caso di altri dialetti è disponibile l'anteprima.

## Stampanti e piatti

La libreria comprende 16 profili dimensionali Bambu, Prusa MK4S e MINI+, Creality Ender-3 V2, K1 e CR-30, Voron 2.4 e Trident, Sovol SV06, Anycubic Kobra 2 e due configurazioni generiche a carrelli indipendenti. Si assume filamento da 1,75 mm. Verificare piatto, corsa, zone escluse e firmware. Le dimensioni nominali non includono tutti gli accessori, le aree di servizio e i vincoli specifici di ciascun produttore.

**Nastro.** Si ruota il modello nel piano YZ prima del sezionamento, con angolo fra 20° e 80°. Si ritagliano i supporti contro il piano mobile. In vista laterale si vede la linea inclinata del nastro. In uscita X è trasversale, Y misura la distanza lungo il portale e Z l'avanzamento del nastro. Questa convenzione deve corrispondere alla cinematica della macchina. Il limite di lunghezza del piatto è sostituito dai limiti computazionali di 100.000 sezioni, 30 milioni di coppie triangolo-strato e un milione di segmenti. Niente copie, calibrazione, orecchie o mesh in questa modalità.

**IDEX e IQEX.** Due o quattro carrelli su corsie orizzontali equidistanti. La modalità è indipendente per piatto. Gli utensili dispari sono riflessi in modalità specchio. Il motore controlla gli ingombri rispetto ai margini X delle corsie e genera un solo percorso primario. La sincronizzazione è a carico del firmware. L'export parallelo richiede le istruzioni reali di attivazione e ripristino del profilo. Le macro devono corrispondere al passo delle corsie e alla riflessione mostrata. Non sono simulati la dinamica dei carrelli o i portali indipendenti lungo Y.

**Profili.** Ogni piatto ha un insieme di impostazioni. Lo STL corrente è condiviso. Salva un file JSON per piatto. Controlla prima dell'uso eventuali macro presenti nei profili importati. Il formato è specifico di Orca Rust. I profili non includono credenziali.

## Rete

Inserisci l'origine del server con schema, host ed eventuale porta. Configura la chiave API se necessaria. Con **Stato** esegui una lettura puntuale. Caricamento, avvio di un file remoto, pausa, ripresa e annullamento richiedono conferma separata. Il caricamento usa il nome del file locale. Può sostituire un file omonimo a seconda del server. Per avviare un lavoro usa il nome esatto sul server. L'app non verifica il contenuto di un file già presente sul server.

| Servizio | Interfaccia testata con server locale simulato |
|---|---|
| Klipper con Moonraker | Stato oggetti, upload su `/server/files/upload` e comandi di stampa |
| OctoPrint | `/api/job`, file in archivio locale e selezione per avvio |
| PrusaLink | API v1 con chiave, archivio USB, comandi sul lavoro identificato dal server |

Solo file macchina esterni già verificati, fino a 64 MiB, nome semplice con estensione `.gcode`. Le simulazioni e gli export sperimentali riconosciuti vengono rifiutati. Usa HTTPS con certificato attendibile. Su HTTP la chiave passa in chiaro. La chiave resta in memoria durante la sessione. Niente ricerca automatica, reindirizzamenti o connessione al cloud Bambu. Nei test sono stati usati esclusivamente server su loopback.

## Riferimenti e contributi

Implementazione Rust basata su [geo](https://docs.rs/geo/0.31.0/geo/) per gli offset e le operazioni booleane e [ureq](https://docs.rs/ureq/) per HTTP. Riferimenti nel progetto [OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer) includono [PerimeterGenerator.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/src/libslic3r/PerimeterGenerator.cpp), [PrintObject.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/src/libslic3r/PrintObject.cpp), [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/src/libslic3r/GCode.cpp) e [OctoPrint.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/src/slic3r/Utils/OctoPrint.cpp). Grazie a Joseph Robertson (@HarrierPigeon) per il lavoro sul nastro e a Clifford (@cgarwood82) per IDEX/IQEX in OrcaSlicer.

Questa versione copre un sottoinsieme dei processi di OrcaSlicer. Per contribuire leggi [CONTRIBUTING.md](../CONTRIBUTING.md).
