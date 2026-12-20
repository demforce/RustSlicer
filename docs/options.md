# Copertura delle opzioni e priorità

Il catalogo 2.5.4 contiene 882 chiavi. Il lettore ne riconosce 882. Sono attive 635 chiavi, 193 riguardano dati del profilo o integrazioni offline e 54 la libreria dei preset. Una chiave riconosciuta può avere copertura parziale. Questo conteggio non misura la parità funzionale. La [mappa funzionale](parity.md) riporta i limiti e le funzioni prive di una chiave di profilo.

## Priorità per i preset FFF

Il controllo dei preset singoli registra 552 rifiuti. Fra questi, 257 processi funzionano già con almeno una macchina indicata dal produttore. Ogni preset compare una sola volta. Per gli errori di larghezza e altezza, il gruppo tiene conto del vincolo comune a tutte le macchine provate. Il CSV conserva anche il primo errore. Correggerlo può far emergere altri vincoli.

| Gruppo | Vincolo | Rifiutati singolarmente | Accettati con macchina | Simulati dopo una scelta esplicita | Da verificare |
|---:|---|---:|---:|---:|---:|
| 1 | Riferimenti predefiniti mancanti | 16 | 0 | 16 | 0 |
| 2 | Retrazione firmware e azzeramento di E | 12 | 0 | 12 | 0 |
| 3 | Ventole e retrazione al taglio fuori intervallo | 32 | 0 | 32 | 0 |
| 4 | Abbinamento di ugello, larghezza e altezza | 267 | 257 | 10 | 0 |
| 5 | Valori fuori limite, incompatibili o da verificare | 11 | 0 | 11 | 0 |
| 7 | Più estrusori o più valori per opzione | 214 | 0 | 214 | 0 |

Le simulazioni con modifiche esplicite coprono 295 preset aggiuntivi. Per **0 preset** manca ancora un riscontro tra quelli descritti nella tabella. La colonna `simulated_with` del CSV indica le scelte provate. Le simulazioni dei singoli materiali usano la macchina di base.

Il controllo con macchina include le coppie con avvisi. La scelta automatica richiede una combinazione senza avvisi. Per gli estrusori multipli si contano solo le simulazioni senza incompatibilità dichiarate.

## Risultati per gruppo

La [ricerca congiunta e la libreria comune](verification.md#ricerca-congiunta-e-libreria-comune) coprono i 38 preset prima incompatibili e i 21 con soli avvisi. Su 585 assegnazioni, 457 superavano già i controlli senza avvisi, 114 usano una coppia esplicita e 14 richiedono di assegnare i supporti al filamento corrente. La [scelta di un estrusore](verification.md#scelta-di-un-estrusore) resta necessaria.

Le [notifiche di cambio strato e le macro di stampa](verification.md#notifiche-di-cambio-strato-e-macro-di-stampa) attivano 519 campi su 257 delle 585 assegnazioni. Gli script inattivi prima e dopo il cambio strato scendono da 238 a 24. I movimenti G0–G3 sono identici nella prova sul cubo.

Il gruppo [pressure advance e temperature](verification.md#pressure-advance-e-temperature-negli-script) copre 209 dichiarazioni in più, comprese tutte le 74 assegnate al pressure advance. Sulle 585 assegnazioni migliorano altri 50 script, 42 all’avvio del filamento e 8 prima del cambio strato.

Le [condizioni nei commenti e le zone del piatto](verification.md#condizioni-nei-commenti-e-zone-del-piatto) coprono altre 52 dichiarazioni. Il [parcheggio a fine stampa](verification.md#parcheggio-a-fine-stampa) ne aggiunge 320 e porta il totale a 7.218 su 8.001. Sulle 585 simulazioni gli script di fine macchina inattivi scendono da 366 a 278.

Lo [spurgo prima del primo strato](verification.md#spurgo-prima-del-primo-strato) attiva 141 delle 173 dichiarazioni candidate e altre 6 con M191 o M900, per un totale di 7.365 su 8.001. Restano 32 dichiarazioni nel gruppo dei movimenti lineari.

Le [macro di avvio dei produttori](verification.md#macro-di-avvio-dei-produttori) coprono altre 72 dichiarazioni, 36 Creality, 24 RatRig e 12 Flashforge. Il parser accetta 7.437 dichiarazioni su 8.001. Restano 564 campi inattivi in 282 sequenze approssimative, tra cui 346 campi di avvio macchina.

Il [sollevamento iniziale e il parcheggio con segno positivo](verification.md#sollevamento-iniziale-e-parcheggio-con-segno-positivo) coprono 9 dichiarazioni prima del cambio strato e 29 a fine stampa. Rimangono inattivi 3 dei 31 casi con segno positivo. Il parser accetta 7.475 campi su 8.001. I 526 rimanenti si distribuiscono in 267 sequenze approssimative.

La [portata di spurgo e le temperature per utensile](verification.md#portata-di-spurgo-e-temperature-per-utensile) coprono altre 15 dichiarazioni di avvio e 9 di fine stampa. Il parser accetta 7.499 campi su 8.001. Restano 502 dichiarazioni inattive in 258 sequenze approssimative. Di queste, 29 dichiarazioni leggono la portata della parete esterna e 15 verificano quali utensili sono attivi.

Il [livellamento prima dello spurgo](verification.md#livellamento-prima-dello-spurgo) aggiunge 59 dichiarazioni, comprese 2 che richiedevano solo il nome del piatto. Gli avvii macchina riconosciuti salgono a 448 su 720 e il totale a 7.558 su 8.001. Le 443 dichiarazioni inattive si distribuiscono in 240 sequenze approssimative. Di queste dichiarazioni, 94 includono comandi di livellamento.

Lo [spurgo ad arco e l’acquisizione Creality](verification.md#spurgo-ad-arco-e-acquisizione-creality) coprono 28 avvii SeeMeCNC, 18 Wanhao France e 8 script di acquisizione. Il parser riconosce 7.612 dichiarazioni su 8.001. Ne restano 389 in 237 sequenze approssimative.

Il [parcheggio elicoidale](verification.md#parcheggio-elicoidale) e le condizioni di fine stampa coprono 14 dichiarazioni macchina e 9 di avvio filamento. Il parser accetta 7.635 dichiarazioni su 8.001. Ne restano 366 in 229 sequenze approssimative. Di queste, 226 riguardano l’avvio macchina.

La [pulizia del filamento e il parcheggio per asse](verification.md#pulizia-del-filamento-e-parcheggio-per-asse) coprono le ultime 23 dichiarazioni filamento e 6 script macchina. Il parser riconosce 7.664 campi su 8.001. I 337 campi inattivi comprendono 224 avvii macchina e 79 parcheggi. Rimangono 220 sequenze approssimative.

Il [parcheggio e lo scarico tramite firmware](verification.md#parcheggio-e-scarico-tramite-firmware) coprono i 18 parcheggi individuati e altri 27 script di chiusura. Il parser riconosce 580 dichiarazioni di fine stampa su 614 e 7.709 campi su 8.001. Ne restano 292 in 190 sequenze approssimative.

La [pulizia e lo spurgo all’avvio](verification.md#pulizia-e-spurgo-allavvio) coprono i 22 avvii individuati e altri 9 script. Il parser riconosce 527 avvii macchina su 720 e 7.740 campi su 8.001. Ne restano 261 in 176 sequenze approssimative.

Lo [spurgo relativo Sovol](verification.md#spurgo-relativo-sovol) e le sequenze MagicMaker, FlyingBear, Artillery e Goofoo aggiungono 21 avvii. Il parser ne riconosce 548 su 720 e accetta 7.761 dichiarazioni su 8.001. Ne restano 240 in 164 sequenze approssimative.

Gli [offset di origine e le macro RepRap](verification.md#offset-di-origine-e-macro-reprap) coprono 12 delle 14 dichiarazioni individuate con una riga mancante e i 7 avvii Dremel e Flashforge. Il parser accetta 564 avvii su 720 e 583 chiusure su 614. Sul totale di 8.001 dichiarazioni ne riconosce 7.780. Restano 221 dichiarazioni in 148 sequenze approssimative.

Lo [spurgo Qidi e la calibrazione della portata](verification.md#spurgo-e-calibrazione-qidi) coprono sei dei sette avvii Qidi, altri tre avvii e una chiusura. Il settimo profilo Qidi usa una variabile che OrcaSlicer 2.5.4 rifiuta. Il parser accetta 573 avvii su 720 e 584 chiusure su 614. Riconosce 7.790 dichiarazioni su 8.001. Ne restano 211 in 138 sequenze approssimative.

Il [riscaldamento tramite firmware](verification.md#riscaldamento-e-pulizia-tramite-firmware) copre i cinque avvii brevi Artillery X3, Meltingplot e LONGER. Con DeltaMaker e la chiusura Vyper il parser riconosce 579 avvii su 720 e 585 chiusure su 614. Riconosce 7.797 dichiarazioni su 8.001. Restano 204 dichiarazioni in 132 sequenze approssimative.

Lo [spurgo Anycubic e il riscaldamento Raise3D](verification.md#spurgo-e-temperature-prima-dello-strato) completano le 484 dichiarazioni prima del cambio strato. Il parser riconosce 7.803 dichiarazioni su 8.001. Le 198 rimanenti si raggruppano in 129 sequenze approssimative. Per i [sei cambi di strato ancora inattivi](../scripts/pending_layer_audit.py), cinque Qidi richiedono i movimenti di ripresa e Prusa INDX usa `used_tools`, rifiutata dal riferimento sul cubo a un utensile.

Per i sei FLSun il [rapporto sugli script](../scripts/hook_backlog.py) con `--features` riporta in `purge_radii_mm` la riga e i raggi iniziale e finale di ogni arco. Tre profili hanno raggi uguali, uno presenta scarti inferiori a 0,001 mm e due uno scarto di 20 mm. Verificare il controllo delle collisioni prima di abilitare gli archi. Le colonne `compiled_omissions` e `compiled_pairs` riportano le righe omesse dalle sole copie di prova.

I [supporti manuali e dipinti](verification.md#supporti-manuali-e-dipinti) portano i preset importabili a 11.660 su 12.212. Tutti i 19 processi e le 8 macchine recuperate generano percorsi senza avvisi sul cubo. L’[analisi degli utensili](../scripts/preset_tool_audit.py) ha identificato 211 macchine e 15 processi per la prova successiva.

Gli [strati solidi profondi e i limiti dei preset](verification.md#strati-solidi-profondi-e-limiti-dei-preset) portano i preset importabili a 11.633 su 12.212. Gli undici nuovi casi comprendono sei processi HueForge, quattro stampanti e un filamento. Altri 21 preset generano percorsi con una correzione esplicita.

Le [preferenze e i conflitti dei preset](verification.md#preferenze-e-conflitti-dei-preset) portano i preset importabili a 11.622 su 12.212. I cinque nuovi Volumic richiedono di controllare il materiale segnalato. Altri 44 preset generano il cubo dopo una correzione esplicita. Per tre Cubicon e una Creality serve anche scegliere i preset. Tra i riferimenti mancanti restano nove Volumic e tre Z-Bolt con due ugelli.

Gli [ugelli di grande diametro e gli abbinamenti](verification.md#ugelli-di-grande-diametro-e-abbinamenti) portano i preset importabili a 11.617 su 12.212. La selezione automatica genera G-code identico alla selezione esplicita per 255 processi rifiutati da soli e 28 importabili con avviso. Altri 15 processi importabili superano il diametro dell’ugello iniziale e restano senza abbinamento verificato.

I [formati e le preferenze dei preset](verification.md#formati-e-preferenze-dei-preset) e i diametri delle siringhe portano i preset accettati da 11.474 a 11.569 su 12.212. I 95 nuovi casi generano G-code di simulazione sul cubo. Per 29 macchine il processo predefinito assente viene sostituito con avviso. La selezione di un singolo materiale non verifica la sua combinazione con ogni macchina.

Nei [14.875 preset ufficiali](verification.md#analisi-dei-preset-ufficiali) compaiono 14.030 volte `inherits` e 10.747 volte `compatible_printers`. La libreria locale risolve ora varianti, impostazioni predefinite, ereditarietà e liste di compatibilità. Vedi i [risultati sui preset](verification.md#libreria-locale-di-preset). Le frequenze contano file che dichiarano la chiave, senza espandere i valori ereditati.

Il [gruppo esportazione](verification.md#esportazione-e-durata) copre nove chiavi. Su 999 preset che indicano un formato del nome, 923 includono il tempo di stampa. La stima del movimento serve anche al costo e ai messaggi di avanzamento.

Dopo le [opzioni di progetto e filamento](verification.md#progetti-e-compatibilità), la libreria accettava 11.243 preset su 12.212 selezionabili. Il completamento dei [motivi dei supporti](verification.md#motivi-della-base-dei-supporti) porta il totale a 11.379. Sono valori di una chiave esistente, quindi non cambia il numero di chiavi riconosciute.

Le [miniature e la disposizione](verification.md#miniature-e-disposizione) coprono altre quattro chiavi presenti in 431 preset. Tutte le 70 dichiarazioni di `bed_custom_texture` e le 69 di `bed_custom_model` sono vuote nel campione. Per queste due opzioni i valori predefiniti sono nei file dei modelli di stampante.

Con le [12 opzioni di avvio, fine e acquisizione](verification.md#script-di-avvio-e-acquisizione) passano 3.395 dichiarazioni di avvio filamento su 3.521. Di queste, 1.043 contengono istruzioni. I movimenti restano il limite principale per gli script di avvio macchina. Vedi [analisi degli script](verification.md#analisi-degli-script).

Il [caricamento dei 72 cataloghi e la ricerca](verification.md#cataloghi-dei-produttori-e-ricerca) portano le validazioni singole a 11.456 su 12.212. Per 199 dei 322 processi respinti singolarmente si ottengono 307 combinazioni con macchina e materiale verificate sul cubo. Per altri due si può scegliere esplicitamente un materiale diverso. La ricerca inversa trova alternative per 32 delle 73 stampanti con un processo predefinito assente.

Il [recupero dei nomi e delle assegnazioni](verification.md#nomi-storici-e-filamenti-per-funzione) porta il totale a 11.459. Fra i preset già accettati, 7.729 hanno meno campi inattivi. Le 26 impostazioni di raffreddamento fuori scala restano escluse. I nomi precedenti di un’opzione non aggiungono chiavi al conteggio.

Con le [aree del piatto e la stima della torre](verification.md#aree-del-piatto-e-ingombro-della-torre) passano altri 19 preset macchina e il totale arriva a 11.478. Le 16 opzioni di questo gruppo compaiono in 1.643 file. Le quattro distanze della testa contribuiscono alla stima del dislivello. La verifica fra istanze è descritta più avanti.

Il [gruppo tempi e trasporto](verification.md#tempi-e-trasporto-del-filamento) aggiunge 30 chiavi presenti in 2.687 file. In 8.743 preset già accettati restano meno campi inattivi. Si possono analizzare cambi già presenti nel G-code. Lo slicing genera ancora un solo utensile.

Il [calcolo degli spurghi](verification.md#spurgo-e-retrazione-al-cambio) copre altre 39 chiavi presenti in 4.428 file. Fra i preset ancora validi, 9.249 hanno meno campi inattivi. La verifica delle distanze al taglio esclude 14 macchine e il totale passa a 11.464.

Il [piano della torre](verification.md#piano-della-torre-per-più-filamenti) aggiunge 22 chiavi presenti in 1.445 file. Restano validi gli stessi 11.464 preset. In 6.441 di questi diminuiscono i campi inattivi. Il rapporto usa le selezioni già presenti nel G-code di riferimento.

Il [piano dei materiali](verification.md#ordine-dei-filamenti-e-destinazione-dello-spurgo) aggiunge 14 chiavi presenti in 582 file. In 947 degli stessi 11.464 preset diminuiscono i campi inattivi. Il piano usa le estrusioni reali dello slicing e lascia invariato il G-code a un utensile.

Il [gruppo ugelli e caricatori](verification.md#ugelli-caricatori-e-adescamento) copre altre 11 chiavi, inclusa la mappa derivata `filament_map_2`. Sono presenti in 325 file. Restano validi gli stessi 11.464 preset, con meno campi inattivi in 801 di questi.

Il [gruppo cambio filamento e compatibilità](verification.md#anteprima-del-cambio-filamento) aggiunge sei chiavi. In 811 degli stessi 11.464 preset diminuiscono i campi inattivi. Il piano include i punti di passaggio e l’anteprima degli script supportati.

Le due [risorse del piatto](verification.md#risorse-del-piatto) consentono di visualizzare texture e modelli locali. I 458 modelli dei cataloghi dichiarano 806 riferimenti utilizzabili. Fra gli 11.464 preset validi, 52 hanno meno campi inattivi.

La [verifica offline di dispositivi ed estensioni](verification.md#dispositivi-ed-estensioni) aggiunge 19 chiavi. I 167 valori di `post_process` sono vuoti e le altre cinque opzioni delle estensioni non compaiono nel campione. I campi dei dispositivi compaiono 1.000 volte. Negli stessi 11.464 preset validi, 880 hanno meno chiavi inattive. Restano da implementare le connessioni, il caricamento delle estensioni e l’esecuzione degli script.

La [scelta della mappa per due estrusori](verification.md#assegnazione-per-due-estrusori) aggiunge due opzioni. Tre file dichiarano `group_algo_with_time` e uno lo attiva. `enable_filament_dynamic_map` è un’opzione di progetto assente dai preset analizzati. Gli stessi 11.464 preset restano validi e 48 hanno meno chiavi inattive. Le mappe sono proposte offline.

Per scegliere i prossimi gruppi ho distinto la presenza di una chiave dal valore scritto nel file. Nel CSV `nonzero` esclude campi vuoti, falsi, nulli, zero e liste con soli valori di questo tipo. È un criterio di priorità approssimativo, perché anche zero può avere un significato. Le 753 dichiarazioni di `interface_shells` sono tutte disattivate. Solo due file su 61 attivano `interlocking_beam`. Per entrambi serve la gestione di più regioni.

I [piatti con più oggetti](verification.md#piatti-con-più-oggetti) aggiungono `combine_brims` e `printing_by_object_gcode`. Su 158 dichiarazioni di script, 60 azzerano l’estrusore e 98 sono vuote. Il profilo controlla anche l’ordine di stampa e la distanza fra oggetti. Restano validi gli stessi 11.464 preset e in 96 diminuiscono i campi inattivi.

Le [teste indipendenti e parallele](verification.md#teste-indipendenti-e-parallele) aggiungono 17 chiavi, con 63 dichiarazioni in dieci file. I nove preset Xplorer portano il totale a 11.473. Altri quattro preset già validi hanno meno chiavi inattive. Le simulazioni con abbinamento di macchina, processo e materiale passano da 311 a 326.

Il [piano delle miscele](verification.md#miscele-e-gradienti) aggiunge sette opzioni di progetto assenti dai preset esaminati. Su dati sintetici coincidono 208 sequenze con il codice C++ e 110 strati di parete esterna con la CLI. La simulazione dei movimenti usa ancora un solo filamento.

La [pittura dei filamenti](verification.md#pittura-dei-filamenti) aggiunge quattro chiavi per l’anteprima e il piano dei materiali. Le 874 dichiarazioni provengono da 455 file. Solo due dei 265 preset che dichiarano la larghezza laterale la impostano a un valore positivo, 5 mm. La profondità alternata è sempre zero. Con l’ereditarietà diminuiscono le chiavi inattive in 954 degli stessi 11.473 preset validi.

I [gusci fra materiali e gli incastri](verification.md#gusci-e-incastri-fra-materiali) condividono la suddivisione in regioni prima della generazione delle pareti. Le sette chiavi hanno 1.111 dichiarazioni. Dopo l’ereditarietà diminuiscono i campi inattivi in 3.744 degli stessi 11.473 preset validi. Il confronto misura 320 strati e resta da ridurre lo scarto di volume sui gusci sopra un riempimento rado.

Le [stampanti a nastro](verification.md#stampanti-a-nastro) aggiungono nove chiavi di geometria e movimento. I tre profili base Custom, IdeaFormer e Printcepts usano la stessa rotazione di 45° su X e la stessa mappa degli assi. Un quarto file IdeaFormer imposta la lunghezza illimitata su Y. Le 19 dichiarazioni coprono sette delle nove chiavi. Sono ora validi 11.474 preset, incluso il piatto da 2.000 mm di IdeaFormer. In cinque preset già validi diminuiscono i campi inattivi. I [test dedicati](verification.md#brim-supporti-e-torre-sul-nastro) coprono le ultime sei chiavi FFF, assenti nei preset esaminati.

Il [piano SLA](verification.md#piano-sla-e-maschere) riunisce 41 opzioni di materiale, esposizione, correzioni e schermo. Lo stesso taglio alimenta la stima dei tempi e le maschere. I confronti coprono 288 piani e 96 immagini. La [base SLA](verification.md#base-sla) aggiunge 12 chiavi e un controllo su 192 piani. Le 19 opzioni dei [supporti SLA](verification.md#supporti-sla) condividono il calcolo dei contatti, delle sezioni e delle maschere. Le quattro opzioni dello [svuotamento SLA](verification.md#svuotamento-sla) condividono la geometria della cavità. La frequenza nei preset FFF non misura la diffusione delle opzioni SLA.


Generato con `python3 -B scripts/option_backlog.py --frequency frequency.csv --csv priorities.csv --presets catalog.csv pairs.csv rejected.csv --simulations references.csv conflicts.csv heights.csv assignments.csv` dopo la compilazione di `inspect` in release.
