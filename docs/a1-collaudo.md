# A1 · Protocollo di collaudo progressivo

**Stato attuale — consentire soltanto l'analisi offline e il riferimento ufficiale.** Tenere i file sperimentali Orca Rust 0.4.1 fuori dalla stampante. Le prove successive descrivono un piano subordinato alla verifica della configurazione e alla revisione tecnica del candidato.

## 0 · Identificare la macchina e il campione

Registrare A1 standard, versione firmware, versione Studio, diametro e tipo dell'ugello, piatto, accessori, filamento e lotto, alimentazione della bobina e opzioni di calibrazione. Annotare data, operatore e identificatore della prova. Il confronto copre un ugello da 0,4 mm, PLA Basic, PEI testurizzato e un solo materiale. Non estendere i risultati alla A1 mini.

Prima di qualunque prova fisica seguire i controlli previsti dal produttore. Verificare che il piatto sia montato correttamente, pulito e libero, la macchina in buono stato e i movimenti privi di ostacoli. Mantenere attive le protezioni di fabbrica. Preparare l'arresto dai normali comandi della macchina e sorvegliare tutta la prova.

## 1 · Stabilire il riferimento ufficiale

Usare solo lo STL piano Flat da 12 × 12 × 2 mm. Importarlo da zero in Bambu Studio, scegliere il profilo ufficiale per la A1 effettiva, controllare piatto, materiale e anteprima, quindi riaffettare. Usare il normale flusso di stampa supportato da Bambu Lab. Evitare di caricare 3MF preaffettati e G-code del laboratorio.

Eseguire tre prove separate a impostazioni costanti. A pezzo freddo annotare dimensioni X/Y, altezza al centro e presso i quattro angoli, massa se misurabile, foto della faccia inferiore e difetti. Conservare il progetto generato da Studio e gli hash. Se il profilo ufficiale differisce dal processo pieno del confronto, usarlo solo per valutare la macchina. Per confrontare quantità e dimensioni creare anche un riferimento Studio con lo stesso processo pieno documentato.

**Avanzamento.** Tre prove consecutive con adesione stabile, primo strato continuo, nessun contatto, allarme, distacco o perdita di passi. Se il riferimento è instabile, risolvere la causa con le procedure ufficiali e ripetere la serie.

## 2 · Chiudere le verifiche tecniche prima di usare Rust

Consulta il [rapporto firmware e XYZ](a1-xyz.md) e la [procedura di misura](a1-misure.md).

- La 0.4.1 supera i controlli numerici di retrazione e volume. Verificare anche la distribuzione locale intorno al foro e i trasferimenti brevi senza retrazione. Confermare i risultati per ogni nuovo candidato.
- Verificare per la versione firmware registrata i rami di calibrazione, l'ingresso e l'uscita dal modello, lo stato dei limiti software, il recupero dopo interruzione, i controlli opzionali della testina e il formato accettato. Conservare evidenze da documentazione del produttore o da un banco qualificato. Evitare la copia manuale di macro, la disattivazione delle protezioni e le prove a vuoto improvvisate.
- Misurare gli ingombri reali riferiti alla punta, inclusi convogliatori, calza, traversa e accessori. Confrontarli con il CAD impiegato. Dimostrare un margine libero positivo anche sottraendo incertezza della misura e variazioni di montaggio per tutte le parti che non devono toccare il pezzo.
- Congelare versione dell'esportatore, profilo, STL e SHA-256 del candidato. Rigenerare il confronto, riaprire il file definitivo e controllare la corrispondenza fra file singolo e 3MF. Verificare anche la traiettoria completa nei passaggi fra sequenze macchina e modello.

**Fermo attuale.** Le verifiche di questa fase sono ancora aperte. Senza evidenza documentata per ciascun punto e approvazione tecnica specifica del candidato, concludere qui il collaudo.

## 3 · Qualificare il percorso piano Rust

Solo dopo la chiusura della fase 2 e su banco presidiato. Usare il candidato piano Flat con dosaggio XY. Confrontare le stesse misure del riferimento Studio a processo allineato. Ripetere poi con il campione Hole, verificando il contorno del foro e il primo strato. Ispezionare ogni pezzo prima del successivo.

**Criteri di progetto proposti.** Sul piano e sul foro, prima del banco, richiedere scarto del volume comandato entro ±3% sia totale sia al primo strato e al massimo il doppio delle retrazioni mediane Studio. Sono soglie interne per intercettare anomalie, prive di valore di certificazione. La 0.4.1 rispetta queste soglie nei tre controlli piani. La fase 2 resta aperta.

## 4 · Introdurre una sola variazione per volta

| Ordine | Campione con dosaggio XY | Osservazione principale |
|---|---|---|
| A | Gentle, rampa da 0,10 mm | Inizio della variazione Z dopo il primo strato. Picco nominale attuale di 0,33 mm/s. |
| B | Ramp, rampa da 0,40 mm | Continuità dei cordoni in salita e discesa lungo X. Picco attuale di 1,33 mm/s. |
| C | Wave, onda da 0,40 mm | Inversioni di Z, eventuali accumuli sulle creste e segni nelle valli. |
| D | Saddle, poi Dome | Cambi di direzione e luce residua del corpo. La cupola arriva a 3,98 mm/s di Z in deposito nella versione analizzata. |
| E | Ridge, cresta da 8 mm di lato | Transizione adattiva a otto strati e tratto più ripido. Ripetere i controlli di pendenza e interferenza sul candidato effettivo. |

Per ogni modello verificare nuovamente offline il file esatto. Confrontare le quote del pezzo freddo con il profilo atteso agli stessi punti, usando la base come riferimento. Per Gentle misurare a X locale 1 e 11 mm, a metà profondità. La differenza teorica è 0,083 mm. Se la misura non risolve tale differenza, classificare la prova come inconcludente.

**Criteri fisici proposti.** Definire prima della prova strumento e incertezza. Richiedere tre repliche consecutive senza anomalie per ogni gradino, errore di quota assoluto più incertezza entro 0,10 mm in ogni punto e, per Gentle, errore sul dislivello più incertezza entro 0,03 mm. Verificare anche che il dislivello abbia il segno previsto. Soglie da qualificare sul banco, indipendenti dai limiti ufficiali Bambu Lab.

## 5 · Estensioni separate

Ripetere il confronto XY e XYZ solo dopo la qualifica del dosaggio XY, mantenendo invariati modello e processo. La differenza di volume è al massimo 0,28% sui campioni attuali. Un confronto di massa richiede uno strumento capace di distinguerla. La prova diagonale X+Y+Z ha superato la verifica offline. Restano da effettuare la misura sincronizzata della traiettoria e la revisione prima di una prova fisica. Il metodo di estrusione XYZ da solo non copre quel caso.

## Quando fermarsi

**Arrestare la prova** in caso di sfregamento, urto, rumore anomalo, distacco, accumulo sulla punta, estrusione assente o irregolare, errore termico, allarme firmware o movimento inatteso. Usare i comandi di arresto previsti dal produttore. Tenere le mani fuori dall'area di movimento e attendere la messa in sicurezza e il raffreddamento prima dell'ispezione.

Registrare fase, ora, strato, evento, foto, log e hash. Nessuna ripresa automatica dopo un'anomalia. Individuare la causa, ripetere il controllo offline e tornare all'ultimo gradino superato. Un cambio di firmware, ugello, piatto, accessori o profilo richiede una nuova valutazione dalla fase 0. Nessuna prova singola autorizza altri file.
