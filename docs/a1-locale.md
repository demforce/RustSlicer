# Testina A1 · CAD integrato e profilo STEP opzionale

Dalla versione 0.3.0 la testina 3D è inclusa nell'applicazione per Windows
e Linux. Il modello è generato in Rust all'avvio della prima simulazione CAD.
Funziona offline senza programmi CAD, Cargo o Python.

## Prima prova

1. Estrai la cartella e apri OrcaRust.exe su Windows o ./OrcaRust su Linux.
2. Seleziona **Prova demo CAD A1** nel pannello a sinistra. Il pulsante
   **Demo A1** sulla barra apre invece il profilo parametrico classico.
3. Premi Spazio per riprodurre o mettere in pausa. Le frecce cambiano fotogramma.
   Trascina per ruotare la vista. Scorri nel pannello per usare **Dettaglio punta**
   e **Vista intera**. Con lo zoom la testina diventa più trasparente.
4. **Confronta profili A1** simula lo stesso STL con entrambi i profili
   mantenendo il profilo attivo, i parametri e la verifica di esportazione.
5. Con un altro STL scegli **Non planare**, **A1**, **CAD integrato** e **Simula**.
   Attiva **Testina** se necessario. Apri **Pendenze locali** per vedere le singole
   facce. Gli avvisi bloccano l'esportazione. Il file .simulation.gcode serve
   esclusivamente a esaminare i movimenti. Non inviarlo alla stampante.

## Come si sceglie la geometria

**CAD integrato** è la ricostruzione procedurale di ugello, hotend, condotti,
carrello e accessori. Le quote sono derivate dal [modello A1 fornito](https://makerworld.com/it/models/770920).
I raggi inferiori sono modellati con sezioni raccordate. Alloggiamenti,
accessori, cavità e cavo sono semplificati. Il calcolo delle collisioni usa la
stessa triangolazione della vista 3D.

**CAD da STEP** è opzionale. Per usare i 24 solidi triangolati del modello di
riferimento, chiudi l'app e metti il file verificato head.bin accanto a OrcaRust.exe
o OrcaRust. Se usi i launcher del repository, inseriscilo in local-a1/head.bin
nella radice del progetto. Anche la versione privata precedente contiene
questo file in source/local-a1/. Riavvia l'app e verifica l'etichetta in alto.
Rimuovendo il file si torna al CAD integrato al prossimo avvio.

È supportato il file A1 già convertito e allineato alla punta, con SHA-256
`31cb9591c456cc838f07835aa29d471cf55bf937d08df34b111181b15eb02582`.
Il programma verifica formato, lunghezza, CRC e limiti geometrici. In caso
di errore mostra un avviso e usa la ricostruzione. I file STEP generici e
lo ZIP di MakerWorld richiedono una conversione esterna. Il pacchetto standard
esclude il modello originale e head.bin.

## Strati e verifiche

Il primo strato è piano. Il programma sceglie quanti passi usare fino al tetto
dello STL, considerando lo spessore locale (0,08–0,28 mm e comunque entro la
larghezza della linea), l'incremento angolare e lo spazio sotto la punta.
Il rilievo cresce gradualmente e lo spessore varia in XY. La demo ridge.stl a
0,20 mm usa 8 strati con il CAD e 10 con il profilo parametrico. Entrambi
raggiungono 10,02° e mantengono la superficie finale.

Per autorizzare anche una modifica della superficie simulata, attiva
**Correzione locale automatica** e imposta la massima riduzione Z in mm.
Ogni soluzione candidata viene ricontrollata. Se la tolleranza è insufficiente,
la simulazione resta bloccata o riporta un errore. Lo STL originale resta intatto.

L'origine è al centro della punta. +Y è verso il retro, +Z verso l'alto.
La punta esterna misura Ø 1 mm, il foro nominale Ø 0,4 mm. Il cono totale
misura 53,13° con altezza 2 mm. Per il contatto in estrusione si usa un cono
circoscritto a 32 lati. L'asse rimane verticale. Il margine Z si applica al corpo.
La traversa e il limite di incidenza sono stime configurabili.

Il limite locale considera la direzione di salita e l'estensione di ciascun
triangolo. I contatti fra zone diverse sono verificati anche sui percorsi
e sui cordoni già deposti. I limiti di 4,24° verso +Y e 17,97° verso −Y
riguardano la sola testina su rampe estese con margine 0,2 mm.
Confrontando le due geometrie su 360 direzioni, lo scarto massimo per questa
specifica prova è inferiore a 0,004°. I contatti puntuali possono differire,
in particolare vicino agli accessori e alle aperture. Il CAD di terzi contiene
compenetrazioni interne. Nessuna prova sulla macchina reale.

Restano i vincoli dello slicer su fondo piatto, pareti verticali, sezioni
rettangolari e tetto senza sbalzi.
