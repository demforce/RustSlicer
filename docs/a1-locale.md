# Orca Rust · Bambu Lab A1 con testina CAD

Versione privata per la simulazione offline. Il pacchetto incorpora la geometria
derivata dal modello STEP fornito. Conserva questa copia in locale.

## Prima prova

1. Estrai la cartella e apri OrcaRust.exe su Windows o ./OrcaRust su Linux.
   Il programma non richiede Cargo, Python o un'applicazione CAD.
2. Scegli **Prova demo CAD A1** nel pannello a sinistra. Avvia la riproduzione
   con Spazio. Le frecce cambiano fotogramma. Trascina per ruotare la vista.
3. Scorri nel pannello per usare **Dettaglio punta** e **Vista intera**.
   **Testina** mostra o nasconde l'assieme. Con lo zoom la testina diventa
   più trasparente per rendere visibili i cordoni sotto l'ugello.
4. **Confronta profili A1** simula lo stesso STL con entrambi i profili.
   Il confronto conserva il profilo attivo, le personalizzazioni della testina
   parametrica e l'esito della verifica di esportazione.
5. Con un altro STL scegli **Non planare**, **A1**, **CAD locale** e **Simula**.
   Attiva **Testina** se necessario. Apri **Pendenze locali** per esaminare le
   singole facce. Gli avvisi bloccano l'esportazione. Il file .simulation.gcode
   serve esclusivamente a esaminare i movimenti. Non inviarlo alla stampante.

## Come interpretare il risultato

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

## Geometria e limiti

Il modello di terzi proviene da https://makerworld.com/it/models/770920 .
I 24 solidi sono registrati alla punta, con +Y verso il retro e +Z verso l'alto.
Le superfici sono triangolate con Open CASCADE (deflessione richiesta 0,008 mm,
angolo 0,07 rad). Il controllo verticale considera la superficie inferiore dei
solidi sovrapposti, lungo tutto il segmento di movimento. L'estremità del
solido 19 è modellata separatamente con un cono circoscritto a 32 lati,
punta esterna Ø 1 mm, foro Ø 0,4 mm, cono totale 53,13° e altezza 2 mm.
L'asse di estrusione rimane verticale. Il margine Z si applica al corpo.
La traversa e il limite di incidenza sono stime configurabili.

Il limite locale considera la direzione di salita e l'estensione di ciascun
triangolo. I contatti fra zone diverse sono verificati anche sui percorsi
e sui cordoni già deposti. I limiti di 4,24° verso +Y e 17,97° verso −Y
riguardano la sola testina su rampe estese con margine 0,2 mm.
Non sono limiti universali della stampante.

Il CAD contiene compenetrazioni interne. Questa verifica riguarda il rischio
di contatto con la stampa. Non certifica la meccanica reale, le tolleranze,
il cablaggio mobile o la cinematica completa. Restano i vincoli dello slicer
su fondo piatto, pareti verticali, sezioni rettangolari e tetto senza sbalzi.

## Sorgenti e riproducibilità

La cartella source include il codice e local-a1/head.bin. Il file è incorporato
alla compilazione. In sua assenza rimane disponibile il profilo parametrico.
Solo per rigenerare il file dal relativo local-a1/A1-toolhead.step già allineato
si usa python scripts/prepare_head.py con CadQuery 2.7 e NumPy.
Per confezionare la build privata usa scripts/package.py con --local-a1.
I pacchetti sono separati in dist/local-a1. La cartella local-a1 è esclusa da Git.
