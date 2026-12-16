# Profilo A1 incorporato

Configurazioni, sequenze macchina e modelli dei metadati derivano da [Bambu Studio 02.09.02.65](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65), Bambu Lab e autori di Bambu Studio, distribuito con [licenza AGPL-3.0](https://github.com/bambulab/BambuStudio/blob/v02.09.02.65/LICENSE.txt). La licenza è inclusa nella radice di questo pacchetto.

Il file `sources.json` registra la versione BBL 02.09.00.89, gli hash dei profili e le variazioni di processo. Il profilo di partenza è 0.20mm Standard per A1, PLA Basic, ugello da 0,4 mm. Fra le variazioni ci sono una sola parete, linea da 0,4 mm, riempimento pieno e nessun supporto. `project.json` e `config.txt` descrivono questa base di confronto. L'app determina separatamente traiettorie non planari, dosaggio e velocità effettive.

Per ricreare i file con la CLI Bambu Studio della stessa versione, esegui dalla radice del progetto con un percorso di lavoro nuovo.

```sh
python3 scripts/a1_snapshot.py --studio "$STUDIO/AppRun" fixtures/a1-preset "$STUDIO/resources/profiles/BBL"
```

Lo script usa `samples/ridge.stl` come riferimento, verifica i preset, estrae le sequenze espanse e parametrizza l'area di livellamento, le quote finali e i metadati di piastra. Il driver usa un solo ramo della sequenza finale. Il profilo è sperimentale e non convalidato sul firmware della stampante.

La versione 0.4.1 estrae anche le sequenze condizionali dei primi due strati, del terzo e dei successivi in `early.txt`, `third.txt` e `late.txt`. Il programma adatta la quota di servizio e il centro Y e omette il ramo interno di rilevamento quando l'ingombro occupa la zona BBL. Il ritorno al percorso viene aggiunto dal driver Rust.
