# A1 · Come confrontare testina reale e STEP

**Lavora a macchina ferma, fredda e scollegata per le misure.** Il centro della faccia terminale dell'ugello è lo zero. Guardando la A1 dal davanti, X cresce a destra, Y verso il retro e Z verso l'alto. Le quote del modello fornito sono riferimenti da verificare. Non sono tolleranze ufficiali.

## 1 · Preparare due viste in scala

Registra tipo di hotend, diametro nominale, calza, convogliatori, eventuali accessori e piatto. Non smontare la testina. Se la punta è nascosta o sporca, registra il limite della misura. Non forzare gli assi per ottenere una visuale.

Scatta una foto frontale e una da destra con la fotocamera all'altezza della punta e perpendicolare al piano di misura. Includi una scala millimetrata nello stesso piano del dettaglio senza appoggiarla all'ugello. Evita il grandangolo. Ripeti tre volte riposizionando la scala. Una foto di lato a tutta altezza aiuta a rilevare cavi e accessori assenti nel CAD.

## 2 · Misurare i punti più bassi

In ogni foto misura una distanza nota sulla scala in pixel. Dividi i millimetri noti per i pixel e moltiplica per la distanza fra punta e dettaglio in pixel. Registra X e Z dalla vista frontale, Y e Z da quella laterale. Se le due Z non concordano entro l'incertezza, ripeti la misura. Non stimare le superfici nascoste.

| Riferimento STEP | Quote rispetto alla punta in mm |
|---|---|
| Ugello 19 | Faccia esterna Ø 1,00. Foro nominale Ø 0,40. Cono da Ø 1 a Ø 3 in 2,00 di altezza, angolo totale 53,13° |
| Involucro 22 | Z minimo +2,70. X da −11,50 a +11,50. Y da −8,80 a +10,20 |
| Corpo 23 | Z minimo +5,40. X da −28,50 a +28,50. Y da −17,72 a +72,00 |
| Testina intera | X da −28,50 a +34,50. Y da −20,50 a +72,00. Altezza 166,40 |

Gli estremi di ciascun solido sono globali. Non tutti i punti della sua impronta raggiungono lo Z minimo. Verifica separatamente i due lati, la calza, i condotti, la traversa, il tubo PTFE e gli accessori. Il CAD semplifica alcuni di questi elementi.

## 3 · Interpretare la misura

Considera il valore Z più basso delle ripetizioni e sottrai l'incertezza di lettura, prospettiva e montaggio. Per esempio, 2,75 mm con incertezza complessiva 0,10 mm dà 2,65 mm, sotto i 2,70 del CAD. In questo caso il CAD può sovrastimare lo spazio disponibile. Se una parte sporge di più in X o Y, scende più in basso o resta nascosta, segnala la zona come da verificare.

Il margine Z di 0,20 mm dell'app non è una tolleranza di misura. Per ogni posizione e componente diverso dalla punta deve restare spazio sopra il materiale già depositato anche sottraendo incertezze e margine. Se l'errore è ignoto o il margine residuo non è positivo, fermati. Due foto da sole non possono certificare il volume spazzato.

## 4 · Osservare i servizi della macchina

Usa preferibilmente un filmato esistente. Per un nuovo riferimento, togli prima righello, strumenti e supporti dalla zona mobile. Se la macchina è in condizioni normali, usa solo una stampa piana ordinaria riaffettata in Bambu Studio con il profilo ufficiale della tua A1, seguendo le istruzioni Bambu Lab. Sorveglia dall'esterno senza introdurre mani o strumenti. Non lanciare il G-code Rust. Non richiamare manualmente coordinate o macro.

Registra con una camera fissa esterna, includendo testina, piatto mobile e cavo. Annota l'ora di avvio, pulizia e spurgo, passaggio al primo strato, terzo strato, eventuale timelapse, rientro e parcheggio. Un'opzione non osservata resta da verificare. Non attivare funzioni per forzarne l'esecuzione.

Nell'avvio Studio compaiono movimenti davanti e dietro il piatto. Nei servizi condizionali compaiono X −48,2 a sinistra e X 261, Y 250 presso l'angolo posteriore destro. Sono indizi per leggere il filmato, mai posizioni da raggiungere manualmente. Osserva il lato sinistro e il pulitore, il bordo posteriore, i passaggi in prossimità del telaio e il ritorno sopra il pezzo. Sulla A1 il piatto si muove in Y. Valuta le posizioni rispetto a esso, non soltanto al telaio.

**Arresto.** A contatto inatteso, sfregamento, cavo in tensione, allarme, distacco o perdita di passi, arresta la stampa dai normali comandi e attendi arresto e raffreddamento prima di ispezionare. Annota fase e ora. Non riprovare per riprodurre l'anomalia.

Conserva foto originali, scala, tre letture per punto, posizione XY, incertezza, video e opzioni di stampa. Oscura seriale, codici di accesso e dati di rete. Una prova piana regolare non dimostra la sicurezza della stampa non planare.
