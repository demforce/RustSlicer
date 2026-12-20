# Orca / Rust · Guida all'app desktop

[Scarica e avvia](../README.md#installazione) · [Configurazione A1](../docs/non-planar.md) · [Sviluppo](../docs/development.md)

La barra superiore raccoglie i comandi di modello, processo, ispezione, vista ed esportazione. In una finestra stretta restano le icone. Passa il puntatore sopra un’icona per leggerne la funzione o usa **Cerca comandi**. Il pulsante del pannello in alto a sinistra nasconde e riapre **Progetto**.

## Planare e scene · 0.7.0

Il pannello **Progetto** contiene il processo planare e i profili locali. In **Prepara** trascina il modello per spostare la scena in XY. Per orbitare trascina lo sfondo o tieni premuto Ctrl. In **Oggetti** seleziona un elemento per ruotarlo, scalarlo o modificarne la posizione. **Disponi** organizza i pezzi per righe con un margine. Il controllo degli ingombri è conservativo. La cronologia conserva fino a dodici modifiche degli oggetti.

Il formato 3MF geometrico supporta mesh triangolari chiuse, istanze, componenti interni ordinati, unità e trasformazioni. Il programma centra la scena all’apertura. Al salvataggio applica le trasformazioni ed esclude materiali, colori e impostazioni proprietarie. Limiti di 64 MiB compressi e decompressi, 256 voci ZIP, 1024 istanze e 500.000 facce complessive. Il motore planare ammette fino a 32 contorni per strato. I pacchetti A1 con G-code sono riservati alla rilettura.

Premi **Affetta** per visualizzare i percorsi. In **Anteprima** usa **Strato** o **Isola strato**. **Simulazione** segue i movimenti con i tempi stimati. Le stime e il prezzo facoltativo si riferiscono al processo planare. Vedi la [prova guidata e la copia del profilo su un nuovo piatto](../README.md#slicer-planare-offline).

### Passaggio all’app FDM

Nei sorgenti di `main`, **Oggetti → Salva 3MF per FDM** crea un nuovo file di geometria con una sola istanza. Le trasformazioni sono applicate ai triangoli, compresi quelli delle copie. La scena aperta resta modificabile. Per conservare nomi e oggetti separati usa **Salva geometria 3MF**. Le due operazioni non sovrascrivono file esistenti. Per aprire il modello nell’altro programma vedi la [guida al motore FDM](../README.md#motore-fdm-per-bambu-lab-a1).

## Processo avanzato

Con uno STL caricato apri **Processo avanzato · Rete** → **+ A1 non planare · CAD**. Regola qualità e materiale, poi premi **Simula A1 · CAD**. **Affetta** conserva il processo applicato. Puoi tornare al motore classico dal pannello Progetto. Consulta la [prova completa](../docs/a1-process.md).

La [guida al nuovo pannello](../docs/process.md) descrive profili, geometrie, calibrazioni, controllo di rete e limiti del G-code. Per aprirlo usa **Processo avanzato · Rete** nel pannello Progetto.

## 1 · Prepara

Seleziona **Prova demo CAD A1** per vedere la testina ricostruita, già inclusa nel programma. Con **Confronta profili A1** puoi verificare le differenze di pendenza e strato rispetto al profilo parametrico. Vedi la [guida alla testina](../docs/a1-locale.md).

Su un piatto vuoto premi **Demo A1** per caricare il campione inclinato già affettato. La simulazione è in pausa al 9° strato di 10. **Inizio** riporta la testina al primo movimento.

Per usare un altro modello trascina uno STL o un 3MF sulla finestra oppure premi **Apri file**, inserisci il percorso completo senza virgolette e conferma. Puoi anche trascinare un file sull'icona dell'eseguibile se il sistema lo consente. Al cambio di modello le impostazioni restano attive. Premi **Planare** per tornare alla modalità planare.

| Impostazione | Valore iniziale | Uso |
|---|---|---|
| X e Y | Centratura automatica | Traslazioni aggiunte alle coordinate dello STL. Riducile se il modello esce dal piatto. |
| Altezza strato | 0,20 mm | Con il profilo A1 da 0,4 mm gli spessori locali ammessi vanno da 0,08 a 0,28 mm. |
| Larghezza linea | 0,40 mm | Due pareti e riempimento rettilineo al 15% in modalità planare. |
| Slicing non planare | Disattivato | Attivalo per scegliere il profilo geometrico. La demo usa Bambu Lab A1. |
| Correzione locale | Disattivata | Se abilitata può abbassare il tetto entro la tolleranza indicata. Non modifica lo STL originale. |

Premi **Affetta** dopo ogni modifica. Il programma invalida il percorso precedente per evitare di esportare un risultato obsoleto.

![Confronto dei profili A1 sulla demo con otto strati adattivi](../docs/assets/a1-confronto.png)

## 2 · Anteprima

Scorri **Strato** e regola lo zoom. In modalità non planare puoi vedere l'intervallo Z, la pendenza massima e la direzione di salita di ogni faccia in **Pendenze locali**. Attiva **Testina** per ispezionare un movimento. Gli ingombri di **Componenti A1 · stime** sono modificabili. Per usare misure da STL consulta la [guida geometrica](../docs/non-planar.md).

### Vista 3D

Trascina lo sfondo con il tasto sinistro per orbitare, con il destro per spostarti. Usa la rotellina o i pulsanti con le lenti per lo zoom. **Adatta** centra il pezzo mantenendo l’orientamento. La casa ripristina la vista iniziale. La bussola permette di selezionare ciascuna delle sei direzioni degli assi.

## 3 · Simulazione

![Riproduzione della demo A1 con posizione della punta e materiale depositato](../docs/assets/simulazione-a1.png)

| Comando | Effetto |
|---|---|
| **Riproduci**, **Pausa**, barra spaziatrice | Avvia o ferma la stampa simulata. |
| **Indietro di un fotogramma**, **Avanti di un fotogramma**, frecce | Avanza o arretra di 1/60 s e mette in pausa. |
| Timeline, **Inizio**, **Fine**, numero dello strato | Porta la punta all'istante scelto, anche a metà di un segmento. |
| 0,1× – 32× | Regola la velocità di riproduzione. |
| **Viaggi**, **Testina** | Mostra i trasferimenti dello strato corrente e i volumi stimati. |

Il punto giallo segue le coordinate XYZ. Il disegno compatto dell’ugello è indicativo. **Testina** mostra in filo di ferro il cono e i volumi configurati. Lo strato corrente è azzurro e gli strati precedenti sono grigio-blu. Il tempo deriva dalla lunghezza dei movimenti e dalla velocità nominale e non comprende accelerazioni, riscaldamento o tempi del firmware.

Un possibile contatto ferma la riproduzione e blocca l'esportazione. Usa **Precedente** e **Successivo** per esaminare gli avvisi. Per riprodurre questo caso con la demo A1 imposta temporaneamente una sporgenza simulata di 0,65 mm, poi affetta di nuovo. Ripristina il profilo selezionando A1.

## Salva una simulazione

Premi **G-code sim.** (**G-code** nella 0.3.0) nel gruppo **Esporta**. Indica un percorso in una cartella scrivibile, per esempio `C:\Users\Nome\Documents\prova.simulation.gcode` oppure `/home/nome/prova.simulation.gcode`. **Salva G-code** crea un nuovo file e rifiuta di sovrascrivere quello esistente. Per un percorso relativo conta la cartella di lavoro da cui è stato avviato il programma.

**Solo simulazione.** Non inviare il file alla stampante.

## Esporta e rileggi il percorso A1 · 0.4.1

Nel pannello **Progetto** seleziona **Libreria non planare · A1** e scegli rampa, onda, cupola o sella. Regola misure e risoluzione e premi **Genera e simula**. Con **Esporta A1 · G-code / 3MF** confronta i volumi e scegli il formato. **Salva e verifica** rilegge il file. Seleziona **Riapri nel visualizzatore al posto del progetto** per passare alla riproduzione del percorso del pezzo.

La [guida A1](../docs/a1-export.md) descrive i controlli, i limiti e il profilo. L'importazione supporta i file A1 sperimentali prodotti da questa versione. Nessun collaudo sulla macchina reale.
