"""Generate the implementation queue from the Rust profile reader's current coverage."""
import argparse
import csv
from collections import Counter
from pathlib import Path
import re
import subprocess

# The first matching family owns the key, even when it also has downstream uses.
# Review new and legacy fields separately instead of assuming they are switches.
GROUPS = [
    ("Profili di macchina e materiale", "Verificare le proprietà residue del materiale e dei preset. La formula del piatto richiede più filamenti per distinguere il primo dal più caldo.",
     r"default_.*|printer_variant|printer_technology|preset_names?|filament_colour_type|filament_dev_value_count|filament_printable|extruder_type|fan_direction|support_multi_bed_types|cooling_filter_enabled|support_cooling_filter|bed_temperature_formula"),
    ("Compatibilità ed ereditarietà", "Confrontare le differenze da un preset di sistema e la compatibilità tra modelli. Per queste operazioni serve una raccolta di profili di riferimento.",
     r"inherits.*|different_settings_to_system|.*compatible.*"),
    ("Estensioni e postprocessori", "In [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L1314) i tre campi di configurazione sono stringhe contenenti array JSON. Verificare insieme le precedenze per macchina, processo e materiale. Le [altre tre opzioni](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L6006) sono liste. Separare il controllo delle liste dall’esecuzione di programmi esterni.",
     r".*(?:plugin|post_process).*"),
    ("Servizi e dispositivi", "Verificare prima la scelta del servizio e i parametri locali. Mantenere le credenziali fuori da esportazioni, macro e log. Le operazioni di rete richiedono prove separate.",
     r".*(?:printhost|print_host|host_type|printer_agent|flashforge).*"),
    ("Assegnazione dei filamenti", "Prima confrontare tempi e volumi sul piano statico. Per la scelta dinamica servono più estrusori, assegnazione automatica per spurgo e filamenti senza miscele. [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L5141) controlla questi requisiti. In questo ramo [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L3108) disabilita il criterio temporale.",
     r"enable_filament_dynamic_map|group_algo_with_time"),
    ("Oggetti multipli e adesione", "Usare le istanze del piatto e verificare prima distanze e sequenza. [GCode.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode.cpp#L4726) espande lo script fra oggetti consecutivi. [Brim.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Brim.cpp#L61) combina le basi solo con ordine per strato e senza skirt o protezione individuale attivi.",
     r"extruder_clearance_.*|printing_by_object_gcode|combine_brims"),
    ("Modalità delle teste indipendenti", "Leggere la tabella delle modalità e le liste degli utensili, poi determinare testina principale, raggruppamento e percorsi dei filamenti. [IMEXHelpers.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/IMEXHelpers.cpp#L302) usa gli stessi dati per copia e specchio. Si può verificare questa fase senza muovere testine simultaneamente.",
     r"is_imex|imex_(?:mode_.*|parallel_mode|gantry_count|tools_per_gantry|tool_layout|head_filament_map)"),
    ("Miscelazione e gradienti", "Riutilizzare le assegnazioni di `filament_is_mixed` e il piano dei materiali. [FilamentMixer.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/FilamentMixer.cpp#L807) verifica insieme componenti, proporzioni, intervalli e curve. Provare prima la scelta di un componente per strato, poi la suddivisione in sottostrati. [ToolOrdering.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/GCode/ToolOrdering.cpp#L2619) conserva intero il primo strato e dà precedenza alla curva rispetto all’intervallo lineare. A sottostrati disattivati, [Print.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Print.cpp#L2328) segnala che il gradiente non verrà stampato. Per i gradienti per parte servono i confini dei singoli volumi.",
     r"filament_mixed_.*|enable_mixed_color_sublayer"),
    ("Colore delle superfici e delle pareti", "Usare le stesse regioni dipinte per il colore sulle facce orizzontali e sui lati. In [MultiMaterialSegmentation.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/MultiMaterialSegmentation.cpp#L1240) la profondità zero eredita gli strati del guscio corrispondente. Una profondità maggiore si estende al riempimento. Sui lati il [taglio](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/MultiMaterialSegmentation.cpp#L1193) mantiene la fascia esterna. Sugli strati con indice pari a partire da zero, una profondità di incastro non nulla sostituisce la larghezza. Le travi disattivano questo taglio.",
     r"(?:top|bottom)_color_penetration_layers|mmu_segmented_.*"),
    ("Gusci tra regioni", "Confrontare ogni regione con la regione corrispondente degli strati adiacenti per classificare le superfici di contatto. [PrintObject.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintObject.cpp#L1952) esclude questa funzione in modalità spirale.",
     r"interface_shells"),
    ("Incastri a travi", "Riutilizzare i contorni di regioni a contatto. [InterlockingGenerator.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Feature/Interlocking/InterlockingGenerator.cpp#L44) lavora per coppie di regioni con estrusori esterni diversi e usa celle larghe due travi e alte due gruppi di strati. Verificare insieme rotazione, profondità e distanza dal bordo.",
     r"interlocking_.*"),
    ("Ingombri delle teste indipendenti", "Applicare la geometria dei carrelli alle zone utilizzabili sul piatto, verificare gli ingombri delle copie e mostrare le esclusioni. [PartPlate.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/slic3r/GUI/PartPlate.cpp#L746) elenca le dipendenze. I movimenti simultanei richiedono una verifica successiva.",
     r".*imex.*|.*parallel_printheads.*"),
    ("Adesione e supporti sul nastro", "Il piano inclinato usato per il taglio fornisce già il riferimento geometrico. [BeltBrim.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/BeltBrim.cpp#L501) usa insieme l’estensione anteriore e l’allargamento laterale. Il margine di [BeltFloorContext.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/Support/BeltFloorContext.cpp) riguarda solo i supporti. Provare uno sbalzo e un bordo sottile con angoli di entrambi i segni.",
     r"belt_support_floor_offset|leading_brim_length|extra_brim_width"),
    ("Torre sul nastro", "I tre controlli di [BeltPurge.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/BeltPurge.cpp) dipendono dalla geometria della base e dalla gestione dello spurgo tra materiali. Verificare insieme abilitazione, larghezza e oggetto dedicato.",
     r"(?:enable_)?belt_purge_tower.*"),
    ("Commutazione di filamento e utensile", "Estendere la mappa da un solo utensile a più estrusori, ugelli e filamenti. I selettori per funzione sono disponibili per un utensile. Verificare le transizioni effettive prima di generare percorsi multimateriale.",
     r".*extruder.*|.*filament_id|.*filament_map.*|enable_filament_dynamic_map|filament_(?:nozzle_map|volume_map|self_index)|.*(?:first_layer|other_layers)_.*sequence.*|toolchange_.*|.*filament_switcher|group_algo_with_time|support_filament|support_interface_filament|support_interface_not_for_body|manual_filament_change|change_filament_gcode|(?!machine_tool_change_time$).*(?:toolchange|tool_change).*|grab_length|ooze_prevention|standby_temperature_delta|.*(?:loading|stamping|cooling_tube|retract|retraction|ramming|filament_change|filament_cooling|filament_pre_cooling|filament_swap|temperature_drop).*"),
    ("Script e sequenze macchina", "Il campo rimasto dipende dalla selezione degli utensili. Prima di accettare script di movimento servono inoltre ricostruzione delle coordinate, tempi e controlli di collisione.",
     r"(?:file|filament|machine)_(?:start|end)_gcode|.*(?:timelapse|time_lapse|wrapping|head_wrap).*|start_end_points"),
    ("Preparazione e cambi di utensile", "La stima dei movimenti, il costo orario e i limiti minimi sono disponibili. Separare le attese di preparazione dai cambi fisici. Per stimare caricamento e scaricamento occorre conoscere le transizioni fra utensili.",
     r"time_cost|machine_.*(?:time|rate)|preheat_.*|enable_pre_heating|filament_preheat_temperature_delta"),
    ("Spurgo e torre", "La stima dell’ingombro per un filamento è disponibile. Per generare la torre servono le transizioni per strato, i volumi da distribuire e i vincoli termici.",
     r".*(?:tower|flush|purge|wiping|prime_volume).*"),
]

SLA_GROUPS = [
    ("Resina, preset e costo del materiale", "Riunire dati del flacone, densità, identificatori e selezione dei profili. Verificare costo e massa su un volume noto e distinguere i millilitri dai grammi. [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L9290) definisce campi, unità e valori iniziali.",
     r"(?:default_sla_.*_profile|sla_.*_settings_id|bottle_.*|material_(?:colour|type|vendor|density|print_speed))"),
    ("Resina, esposizione e tempi per strato", "Controllare insieme i limiti di esposizione in [SLAPrint.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrint.cpp#L680). Il calcolo in [SLAPrintSteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrintSteps.cpp#L1027) usa la somma delle aree del modello e dei supporti e la confronta con una percentuale dello schermo. Provare la soglia esatta, lo strato iniziale e la transizione graduale.",
     r"(?:.*exposure_time|faded_layers|initial_layer_height|area_fill|.*_tilt_time|display_(?:width|height))"),
    ("Resina, correzioni dimensionali", "Riusare le sezioni della mesh. Confrontare le scale combinate di macchina e materiale sui tre assi e poi compensare il perimetro. [SLAPrint.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrint.cpp#L1080) distingue le vecchie liste dalle correzioni per asse.",
     r"(?:(?:material|relative|absolute)_correction(?:_[xyz])?|elefant_foot_min_width)"),
    ("Resina, maschere dello schermo", "Proiettare le sezioni corrette sulla griglia di pixel. Usare un modello asimmetrico per distinguere rotazione e specchio. Verificare anche la gamma sui bordi con copertura parziale usando [AGGRaster.hpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/AGGRaster.hpp).",
     r"(?:display_.*|gamma_correction)"),
    ("Resina, base di adesione", "Le prime sei chiavi controllano abilitazione, spessore, altezza, pendenza, bordo e distanza di unione. Con supporti disattivati [SLAPrintSteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrintSteps.cpp#L727) ricava la sagoma dalle sezioni alla base del modello. Verificare insieme il sollevamento del modello pari allo spessore, l’area della base per strato e il suo contributo a volume e tempo. [Pad.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/Pad.cpp#L520) controlla che il bordo sia almeno 0,1 mm e sufficiente per la pendenza. Le altre sei chiavi riguardano il caso a quota zero con base attorno al pezzo, estensione, distanza e tre parametri dei connettori. Aggiungere i piedi dei supporti quando la struttura è disponibile.",
     r"pad_.*"),
    ("Resina, punti e teste di contatto", "Riutilizzare le sezioni del piano SLA. Cercare isole e superfici insufficientemente sostenute. [SupportPointGenerator.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportPointGenerator.cpp#L585) impone una distanza minima anche quando aumenta la densità. Verificare insieme abilitazione, elevazione, scelta dei punti e geometria dei contatti. La base attorno al modello annulla il sollevamento.",
     r"supports_enable|support_object_elevation|support_points_.*|support_head_.*"),
    ("Resina, pilastri e piedi", "Collegare prima i contatti che raggiungono direttamente il piatto. [SLAPrint.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLAPrint.cpp#L63) converte i diametri in raggi. Il diametro ridotto è una percentuale di quello del pilastro. Integrare le impronte dei piedi nella base SLA e ricontrollare la distanza dal pezzo.",
     r"support_(?:base_.*|buildplate_only|pillar_diameter|small_pillar_diameter_percent|pillar_widening_factor)"),
    ("Resina, collegamenti tra pilastri", "Aggiungere collegamenti a zig zag, incrociati e dinamici. [SupportTreeBuildsteps.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/SupportTreeBuildsteps.cpp#L341) usa la distanza e l’angolo per ricavare lunghezza e dislivello. Controllare le collisioni e il numero di ponti ammessi per pilastro.",
     r"support_(?:critical_angle|max_bridge_length|max_bridges_on_pillar|max_pillar_link_distance|pillar_connection_mode)"),
    ("Resina, svuotamento", "Gestire insieme le quattro chiavi perché condividono la stessa cavità. [PrintConfig.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/PrintConfig.cpp#L9721) parte da svuotamento disattivato, parete di 3 mm, qualità 0,5 e chiusura di 2 mm. [Hollowing.cpp](https://github.com/OrcaSlicer/OrcaSlicer/blob/v2.5.4/src/libslic3r/SLA/Hollowing.cpp#L80) usa una scala da 3,5 a 8 voxel per mm. Erode di spessore più chiusura e poi riespande della sola chiusura. Verificare prima cubi pieni, pareti troppo sottili per ospitare una cavità e volumi degli strati terminali. Poi confrontare colli stretti, mesh concave, supporti interni e maschere. I fori di drenaggio richiedono dati geometrici separati.",
     r"hollowing_.*"),
]


def report(binary, frequency=None, output=None, presets=None, simulations=None):
    records = subprocess.check_output([binary, '--list-options'], text=True).splitlines()
    rows = [r.split('\t') for r in records]
    counts = Counter(r[3] for r in rows)
    definitions = GROUPS + SLA_GROUPS
    groups = [[] for _ in definitions]
    resin = sum(family == 'sla' and state == 'inactive' for _, _, family, state in rows)
    for key, _, family, state in rows:
        if state != 'inactive':
            continue
        is_resin = family == 'sla'
        for index, (_, _, pattern) in enumerate(SLA_GROUPS if is_resin else GROUPS,
                                                start=len(GROUPS) if is_resin else 0):
            if re.fullmatch(pattern, key):
                groups[index].append(key)
                break
        else:
            raise ValueError(f'Classificare {key}')
    remaining = [(group, keys) for group, keys in zip(definitions, groups) if keys]
    if frequency:
        with frequency.open() as stream:
            records = {r['key']: r for r in csv.DictReader(stream)}
        if len(records) != len(rows) or any(records[key]['status'] != status for key, _, _, status in rows):
            raise ValueError('Rigenerare le frequenze con la stessa versione di inspect')
        with output.open('w', newline='') as stream:
            writer = csv.writer(stream)
            writer.writerow(['priority', 'group', 'key', 'type', 'family', 'machine', 'filament', 'process', 'total', 'nonzero'])
            for i, ((title, _, _), keys) in enumerate(remaining, 1):
                for key in sorted(keys, key=lambda k: (-int(records[k]['total']), k)):
                    writer.writerow([i, title, key] + [records[key][k] for k in
                                    ('type', 'family', 'machine', 'filament', 'process', 'total')]
                                    + [records[key].get('nonzero', '')])
    print('# Copertura delle opzioni e priorità\n')
    print(f"Il catalogo 2.5.4 contiene {len(rows)} chiavi. Il lettore ne riconosce {len(rows)-counts['inactive']}. "
          f"Sono attive {counts['active']} chiavi, {counts['profile']} riguardano dati del profilo o integrazioni offline "
          f"e {counts['preset']} la libreria dei preset. "
          "Una chiave riconosciuta può avere copertura parziale. Questo conteggio non misura la parità funzionale. "
          "La [mappa funzionale](parity.md) riporta i limiti e le funzioni prive di una chiave di profilo.\n")
    if remaining:
        print(f"Restano {counts['inactive']} chiavi inattive, "
              f"{counts['inactive']-resin} comuni o FFF e {resin} per la resina.\n")
    if presets:
        from preset_backlog import report as preset_report
        preset_report(*presets, simulations=simulations)
    print("## Risultati per gruppo\n")
    print("La [ricerca congiunta e la libreria comune](verification.md#ricerca-congiunta-e-libreria-comune) "
          "coprono i 38 preset prima incompatibili e i 21 con soli avvisi. Su 585 assegnazioni, 457 superavano già "
          "i controlli senza avvisi, 114 usano una coppia esplicita e 14 richiedono di assegnare i supporti al "
          "filamento corrente. La [scelta di un estrusore](verification.md#scelta-di-un-estrusore) resta necessaria.\n")
    print("Le [notifiche di cambio strato e le macro di stampa](verification.md#notifiche-di-cambio-strato-e-macro-di-stampa) "
          "attivano 519 campi su 257 delle 585 assegnazioni. Gli script inattivi prima e dopo il cambio strato "
          "scendono da 238 a 24. I movimenti G0–G3 sono identici nella prova sul cubo.\n")
    print("Il gruppo [pressure advance e temperature](verification.md#pressure-advance-e-temperature-negli-script) "
          "copre 209 dichiarazioni in più, comprese tutte le 74 assegnate al pressure advance. Sulle 585 assegnazioni "
          "migliorano altri 50 script, 42 all’avvio del filamento e 8 prima del cambio strato.\n")
    print("Le [condizioni nei commenti e le zone del piatto](verification.md#condizioni-nei-commenti-e-zone-del-piatto) "
          "coprono altre 52 dichiarazioni. Il [parcheggio a fine stampa](verification.md#parcheggio-a-fine-stampa) "
          "ne aggiunge 320 e porta il totale a 7.218 su 8.001. Sulle 585 simulazioni gli script di fine macchina "
          "inattivi scendono da 366 a 278.\n")
    print("Lo [spurgo prima del primo strato](verification.md#spurgo-prima-del-primo-strato) attiva 141 delle 173 "
          "dichiarazioni candidate e altre 6 con M191 o M900, per un totale di 7.365 su 8.001. "
          "Restano 32 dichiarazioni nel gruppo dei movimenti lineari.\n")
    print("Le [macro di avvio dei produttori](verification.md#macro-di-avvio-dei-produttori) coprono altre 72 "
          "dichiarazioni, 36 Creality, 24 RatRig e 12 Flashforge. Il parser accetta 7.437 dichiarazioni su 8.001. "
          "Restano 564 campi inattivi in 282 sequenze approssimative, tra cui 346 campi di avvio macchina.\n")
    print("Il [sollevamento iniziale e il parcheggio con segno positivo](verification.md#sollevamento-iniziale-e-parcheggio-con-segno-positivo) "
          "coprono 9 dichiarazioni prima del cambio strato e 29 a fine stampa. Rimangono inattivi 3 dei 31 casi con segno positivo. "
          "Il parser accetta 7.475 campi su 8.001. I 526 rimanenti si distribuiscono in 267 sequenze approssimative.\n")
    print("La [portata di spurgo e le temperature per utensile](verification.md#portata-di-spurgo-e-temperature-per-utensile) "
          "coprono altre 15 dichiarazioni di avvio e 9 di fine stampa. Il parser accetta 7.499 campi su 8.001. "
          "Restano 502 dichiarazioni inattive in 258 sequenze approssimative. Di queste, 29 dichiarazioni leggono la "
          "portata della parete esterna e 15 verificano quali utensili sono attivi.\n")
    print("Il [livellamento prima dello spurgo](verification.md#livellamento-prima-dello-spurgo) aggiunge 59 "
          "dichiarazioni, comprese 2 che richiedevano solo il nome del piatto. Gli avvii macchina riconosciuti "
          "salgono a 448 su 720 e il totale a 7.558 su 8.001. Le 443 dichiarazioni inattive si distribuiscono "
          "in 240 sequenze approssimative. Di queste dichiarazioni, 94 includono comandi di livellamento.\n")
    print("Lo [spurgo ad arco e l’acquisizione Creality](verification.md#spurgo-ad-arco-e-acquisizione-creality) "
          "coprono 28 avvii SeeMeCNC, 18 Wanhao France e 8 script di acquisizione. Il parser riconosce 7.612 "
          "dichiarazioni su 8.001. Ne restano 389 in 237 sequenze approssimative.\n")
    print("Il [parcheggio elicoidale](verification.md#parcheggio-elicoidale) e le condizioni di fine stampa "
          "coprono 14 dichiarazioni macchina e 9 di avvio filamento. Il parser accetta 7.635 dichiarazioni su "
          "8.001. Ne restano 366 in 229 sequenze approssimative. Di queste, 226 riguardano l’avvio macchina.\n")
    print("La [pulizia del filamento e il parcheggio per asse](verification.md#pulizia-del-filamento-e-parcheggio-per-asse) "
          "coprono le ultime 23 dichiarazioni filamento e 6 script macchina. Il parser riconosce 7.664 campi su 8.001. "
          "I 337 campi inattivi comprendono 224 avvii macchina e 79 parcheggi. Rimangono 220 sequenze approssimative.\n")
    print("Il [parcheggio e lo scarico tramite firmware](verification.md#parcheggio-e-scarico-tramite-firmware) "
          "coprono i 18 parcheggi individuati e altri 27 script di chiusura. Il parser riconosce 580 dichiarazioni "
          "di fine stampa su 614 e 7.709 campi su 8.001. Ne restano 292 in 190 sequenze approssimative.\n")
    print("La [pulizia e lo spurgo all’avvio](verification.md#pulizia-e-spurgo-allavvio) coprono i 22 avvii "
          "individuati e altri 9 script. Il parser riconosce 527 avvii macchina su 720 e 7.740 campi su 8.001. "
          "Ne restano 261 in 176 sequenze approssimative.\n")
    print("Lo [spurgo relativo Sovol](verification.md#spurgo-relativo-sovol) e le sequenze MagicMaker, FlyingBear, "
          "Artillery e Goofoo aggiungono 21 avvii. Il parser ne riconosce 548 su 720 e accetta 7.761 dichiarazioni "
          "su 8.001. Ne restano 240 in 164 sequenze approssimative.\n")
    print("Gli [offset di origine e le macro RepRap](verification.md#offset-di-origine-e-macro-reprap) "
          "coprono 12 delle 14 dichiarazioni individuate con una riga mancante e i 7 avvii Dremel e Flashforge. "
          "Il parser accetta 564 avvii su 720 e 583 chiusure su 614. Sul totale di 8.001 dichiarazioni ne "
          "riconosce 7.780. Restano 221 dichiarazioni in 148 sequenze approssimative.\n")
    print("Lo [spurgo Qidi e la calibrazione della portata](verification.md#spurgo-e-calibrazione-qidi) "
          "coprono sei dei sette avvii Qidi, altri tre avvii e una chiusura. Il settimo profilo Qidi usa una "
          "variabile che OrcaSlicer 2.5.4 rifiuta. Il parser accetta 573 avvii su 720 e 584 chiusure su 614. "
          "Riconosce 7.790 dichiarazioni su 8.001. Ne restano 211 in 138 sequenze approssimative.\n")
    print("Il [riscaldamento tramite firmware](verification.md#riscaldamento-e-pulizia-tramite-firmware) "
          "copre i cinque avvii brevi Artillery X3, Meltingplot e LONGER. Con DeltaMaker e la chiusura Vyper "
          "il parser riconosce 579 avvii su 720 e 585 chiusure su 614. Riconosce 7.797 dichiarazioni su 8.001. "
          "Restano 204 dichiarazioni in 132 sequenze approssimative.\n")
    print("Lo [spurgo Anycubic e il riscaldamento Raise3D](verification.md#spurgo-e-temperature-prima-dello-strato) "
          "completano le 484 dichiarazioni prima del cambio strato. Il parser riconosce 7.803 dichiarazioni su 8.001. "
          "Le 198 rimanenti si raggruppano in 129 sequenze approssimative. "
          "Per i [sei cambi di strato ancora inattivi](../scripts/pending_layer_audit.py), cinque Qidi richiedono "
          "i movimenti di ripresa e Prusa INDX usa `used_tools`, rifiutata dal riferimento sul cubo a un utensile.\n")
    print("Per i sei FLSun il [rapporto sugli script](../scripts/hook_backlog.py) con `--features` riporta "
          "in `purge_radii_mm` la riga e i raggi iniziale e finale di ogni arco. Tre profili hanno raggi uguali, "
          "uno presenta scarti inferiori a 0,001 mm e due uno scarto di 20 mm. Verificare il controllo delle "
          "collisioni prima di abilitare gli archi. Le colonne `compiled_omissions` e `compiled_pairs` riportano "
          "le righe omesse dalle sole copie di prova.\n")
    print("I [supporti manuali e dipinti](verification.md#supporti-manuali-e-dipinti) portano i preset importabili "
          "a 11.660 su 12.212. Tutti i 19 processi e le 8 macchine recuperate generano percorsi senza avvisi sul cubo. "
          "L’[analisi degli utensili](../scripts/preset_tool_audit.py) ha identificato 211 macchine e 15 processi "
          "per la prova successiva.\n")
    print("Gli [strati solidi profondi e i limiti dei preset](verification.md#strati-solidi-profondi-e-limiti-dei-preset) "
          "portano i preset importabili a 11.633 su 12.212. Gli undici nuovi casi comprendono sei processi HueForge, "
          "quattro stampanti e un filamento. Altri 21 preset generano percorsi con una correzione esplicita.\n")
    print("Le [preferenze e i conflitti dei preset](verification.md#preferenze-e-conflitti-dei-preset) portano i preset importabili "
          "a 11.622 su 12.212. I cinque nuovi Volumic richiedono di controllare il materiale segnalato. "
          "Altri 44 preset generano il cubo dopo una correzione esplicita. Per tre Cubicon e una Creality serve anche scegliere i preset. "
          "Tra i riferimenti mancanti restano nove Volumic e tre Z-Bolt con due ugelli.\n")
    print("Gli [ugelli di grande diametro e gli abbinamenti](verification.md#ugelli-di-grande-diametro-e-abbinamenti) "
          "portano i preset importabili a 11.617 su 12.212. La selezione automatica genera G-code identico alla selezione esplicita "
          "per 255 processi rifiutati da soli e 28 importabili con avviso. Altri 15 processi importabili superano il diametro "
          "dell’ugello iniziale e restano senza abbinamento verificato.\n")
    print("I [formati e le preferenze dei preset](verification.md#formati-e-preferenze-dei-preset) e i diametri delle siringhe "
          "portano i preset accettati da 11.474 a 11.569 su 12.212. I 95 nuovi casi generano G-code di simulazione sul cubo. "
          "Per 29 macchine il processo predefinito assente viene sostituito con avviso. "
          "La selezione di un singolo materiale non verifica la sua combinazione con ogni macchina.\n")
    print("Nei [14.875 preset ufficiali](verification.md#analisi-dei-preset-ufficiali) compaiono "
          "14.030 volte `inherits` e 10.747 volte `compatible_printers`. "
          "La libreria locale risolve ora varianti, impostazioni predefinite, ereditarietà e liste "
          "di compatibilità. Vedi i [risultati sui preset](verification.md#libreria-locale-di-preset). "
          "Le frequenze contano file che dichiarano la chiave, senza espandere i valori ereditati.\n")
    print("Il [gruppo esportazione](verification.md#esportazione-e-durata) copre nove chiavi. "
          "Su 999 preset che indicano un formato del nome, 923 includono il tempo di stampa. "
          "La stima del movimento serve anche al costo e ai messaggi di avanzamento.\n")
    print("Dopo le [opzioni di progetto e filamento](verification.md#progetti-e-compatibilità), "
          "la libreria accettava 11.243 preset su 12.212 selezionabili. Il completamento dei "
          "[motivi dei supporti](verification.md#motivi-della-base-dei-supporti) porta il totale a 11.379. "
          "Sono valori di una chiave esistente, quindi non cambia il numero di chiavi riconosciute.\n")
    print("Le [miniature e la disposizione](verification.md#miniature-e-disposizione) coprono altre quattro chiavi "
          "presenti in 431 preset. Tutte le 70 dichiarazioni di `bed_custom_texture` e le 69 di "
          "`bed_custom_model` sono vuote nel campione. Per queste due opzioni i valori predefiniti sono nei file dei modelli di stampante.\n")
    print("Con le [12 opzioni di avvio, fine e acquisizione](verification.md#script-di-avvio-e-acquisizione) "
          "passano 3.395 dichiarazioni di avvio filamento su 3.521. Di queste, 1.043 contengono istruzioni. "
          "I movimenti restano il limite principale per gli script di avvio macchina. "
          "Vedi [analisi degli script](verification.md#analisi-degli-script).\n")
    print("Il [caricamento dei 72 cataloghi e la ricerca](verification.md#cataloghi-dei-produttori-e-ricerca) "
          "portano le validazioni singole a 11.456 su 12.212. Per 199 dei 322 processi respinti singolarmente "
          "si ottengono 307 combinazioni con macchina e materiale verificate sul cubo. "
          "Per altri due si può scegliere esplicitamente un materiale diverso. "
          "La ricerca inversa trova alternative per 32 delle 73 stampanti con un processo predefinito assente.\n")
    print("Il [recupero dei nomi e delle assegnazioni](verification.md#nomi-storici-e-filamenti-per-funzione) "
          "porta il totale a 11.459. Fra i preset già accettati, 7.729 hanno meno campi inattivi. "
          "Le 26 impostazioni di raffreddamento fuori scala restano escluse. "
          "I nomi precedenti di un’opzione non aggiungono chiavi al conteggio.\n")
    print("Con le [aree del piatto e la stima della torre](verification.md#aree-del-piatto-e-ingombro-della-torre) "
          "passano altri 19 preset macchina e il totale arriva a 11.478. "
          "Le 16 opzioni di questo gruppo compaiono in 1.643 file. Le quattro distanze della testa "
          "contribuiscono alla stima del dislivello. La verifica fra istanze è descritta più avanti.\n")
    print("Il [gruppo tempi e trasporto](verification.md#tempi-e-trasporto-del-filamento) aggiunge 30 chiavi "
          "presenti in 2.687 file. In 8.743 preset già accettati restano meno campi inattivi. "
          "Si possono analizzare cambi già presenti nel G-code. Lo slicing genera ancora un solo utensile.\n")
    print("Il [calcolo degli spurghi](verification.md#spurgo-e-retrazione-al-cambio) copre altre 39 chiavi "
          "presenti in 4.428 file. Fra i preset ancora validi, 9.249 hanno meno campi inattivi. "
          "La verifica delle distanze al taglio esclude 14 macchine e il totale passa a 11.464.\n")
    print("Il [piano della torre](verification.md#piano-della-torre-per-più-filamenti) aggiunge 22 chiavi "
          "presenti in 1.445 file. Restano validi gli stessi 11.464 preset. In 6.441 di questi diminuiscono i campi inattivi. "
          "Il rapporto usa le selezioni già presenti nel G-code di riferimento.\n")
    print("Il [piano dei materiali](verification.md#ordine-dei-filamenti-e-destinazione-dello-spurgo) aggiunge 14 chiavi "
          "presenti in 582 file. In 947 degli stessi 11.464 preset diminuiscono i campi inattivi. "
          "Il piano usa le estrusioni reali dello slicing e lascia invariato il G-code a un utensile.\n")
    print("Il [gruppo ugelli e caricatori](verification.md#ugelli-caricatori-e-adescamento) copre altre 11 chiavi, inclusa "
          "la mappa derivata `filament_map_2`. Sono presenti in 325 file. Restano validi gli stessi 11.464 preset, "
          "con meno campi inattivi in 801 di questi.\n")
    print("Il [gruppo cambio filamento e compatibilità](verification.md#anteprima-del-cambio-filamento) aggiunge sei chiavi. "
          "In 811 degli stessi 11.464 preset diminuiscono i campi inattivi. Il piano include i punti di passaggio "
          "e l’anteprima degli script supportati.\n")
    print("Le due [risorse del piatto](verification.md#risorse-del-piatto) consentono di visualizzare texture e modelli locali. "
          "I 458 modelli dei cataloghi dichiarano 806 riferimenti utilizzabili. Fra gli 11.464 preset validi, "
          "52 hanno meno campi inattivi.\n")
    print("La [verifica offline di dispositivi ed estensioni](verification.md#dispositivi-ed-estensioni) aggiunge 19 chiavi. "
          "I 167 valori di `post_process` sono vuoti e le altre cinque opzioni delle estensioni non compaiono nel campione. "
          "I campi dei dispositivi compaiono 1.000 volte. Negli stessi 11.464 preset validi, 880 hanno meno chiavi inattive. "
          "Restano da implementare le connessioni, il caricamento delle estensioni e l’esecuzione degli script.\n")
    print("La [scelta della mappa per due estrusori](verification.md#assegnazione-per-due-estrusori) aggiunge due opzioni. "
          "Tre file dichiarano `group_algo_with_time` e uno lo attiva. `enable_filament_dynamic_map` è un’opzione di progetto assente dai preset analizzati. "
          "Gli stessi 11.464 preset restano validi e 48 hanno meno chiavi inattive. Le mappe sono proposte offline.\n")
    print("Per scegliere i prossimi gruppi ho distinto la presenza di una chiave dal valore scritto nel file. "
          "Nel CSV `nonzero` esclude campi vuoti, falsi, nulli, zero e liste con soli valori di questo tipo. "
          "È un criterio di priorità approssimativo, perché anche zero può avere un significato. "
          "Le 753 dichiarazioni di `interface_shells` sono tutte disattivate. Solo due file su 61 attivano "
          "`interlocking_beam`. Per entrambi serve la gestione di più regioni.\n")
    print("I [piatti con più oggetti](verification.md#piatti-con-più-oggetti) aggiungono `combine_brims` e `printing_by_object_gcode`. "
          "Su 158 dichiarazioni di script, 60 azzerano l’estrusore e 98 sono vuote. "
          "Il profilo controlla anche l’ordine di stampa e la distanza fra oggetti. Restano validi gli stessi 11.464 preset e in 96 diminuiscono i campi inattivi.\n")
    print("Le [teste indipendenti e parallele](verification.md#teste-indipendenti-e-parallele) aggiungono 17 chiavi, con 63 dichiarazioni in dieci file. "
          "I nove preset Xplorer portano il totale a 11.473. Altri quattro preset già validi hanno meno chiavi inattive. "
          "Le simulazioni con abbinamento di macchina, processo e materiale passano da 311 a 326.\n")
    print("Il [piano delle miscele](verification.md#miscele-e-gradienti) aggiunge sette opzioni di progetto assenti dai preset esaminati. "
          "Su dati sintetici coincidono 208 sequenze con il codice C++ e 110 strati di parete esterna con la CLI. "
          "La simulazione dei movimenti usa ancora un solo filamento.\n")
    print("La [pittura dei filamenti](verification.md#pittura-dei-filamenti) aggiunge quattro chiavi per l’anteprima e il piano dei materiali. "
          "Le 874 dichiarazioni provengono da 455 file. Solo due dei 265 preset che dichiarano la larghezza laterale la impostano a un valore positivo, 5 mm. "
          "La profondità alternata è sempre zero. Con l’ereditarietà diminuiscono le chiavi inattive in 954 degli stessi 11.473 preset validi.\n")
    print("I [gusci fra materiali e gli incastri](verification.md#gusci-e-incastri-fra-materiali) condividono la suddivisione in regioni prima della generazione delle pareti. "
          "Le sette chiavi hanno 1.111 dichiarazioni. Dopo l’ereditarietà diminuiscono i campi inattivi in 3.744 degli stessi 11.473 preset validi. "
          "Il confronto misura 320 strati e resta da ridurre lo scarto di volume sui gusci sopra un riempimento rado.\n")
    print("Le [stampanti a nastro](verification.md#stampanti-a-nastro) aggiungono nove chiavi di geometria e movimento. "
          "I tre profili base Custom, IdeaFormer e Printcepts usano la stessa rotazione di 45° su X e la stessa mappa degli assi. "
          "Un quarto file IdeaFormer imposta la lunghezza illimitata su Y. Le 19 dichiarazioni coprono sette delle nove chiavi. "
          "Sono ora validi 11.474 preset, incluso il piatto da 2.000 mm di IdeaFormer. In cinque preset già validi diminuiscono i campi inattivi. "
          "I [test dedicati](verification.md#brim-supporti-e-torre-sul-nastro) coprono le ultime sei chiavi FFF, assenti nei preset esaminati.\n")
    print("Il [piano SLA](verification.md#piano-sla-e-maschere) riunisce 41 opzioni di materiale, esposizione, correzioni e schermo. "
          "Lo stesso taglio alimenta la stima dei tempi e le maschere. I confronti coprono 288 piani e 96 immagini. "
          "La [base SLA](verification.md#base-sla) aggiunge 12 chiavi e un controllo su 192 piani. Le 19 opzioni dei [supporti SLA](verification.md#supporti-sla) condividono il calcolo dei contatti, delle sezioni e delle maschere. Le quattro opzioni dello [svuotamento SLA](verification.md#svuotamento-sla) condividono la geometria della cavità. La frequenza nei preset FFF non misura la diffusione delle opzioni SLA.\n")
    metrics = frequency is not None
    if remaining:
        metrics = frequency and all('nonzero' in r for r in records.values())
        if metrics:
            print("Le due colonne finali contano le dichiarazioni nei file originali. Uno stesso preset "
                  "può contribuire più volte al totale di un gruppo. I dati provengono dal catalogo FFF.\n")
        print('| Priorità | Gruppo | Chiavi |' + (' Dichiarazioni | Con valore diverso da zero |' if metrics else ''))
        print('|---:|---|---:|' + ('---:|---:|' if metrics else ''))
        for i, ((title, _, _), keys) in enumerate(remaining, 1):
            line = f'| {i} | {title} | {len(keys)} |'
            if metrics:
                for field in ('total', 'nonzero'):
                    line += f" {sum(int(records[k][field]) for k in keys)} |"
            print(line)
        for (title, advice, _), keys in remaining:
            print(f'\n## {title}\n\n{advice}\n')
            print(', '.join(f'`{k}`' for k in keys))
    options = ' --frequency frequency.csv --csv priorities.csv' if metrics else ''
    if presets:
        options += ' --presets catalog.csv pairs.csv rejected.csv'
    if simulations:
        options += ' --simulations ' + ' '.join(p.name for p in simulations)
    print(f'\nGenerato con `python3 -B scripts/option_backlog.py{options}` dopo la compilazione di `inspect` in release.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inspect', type=Path, default=Path('target/release/examples/inspect'))
    parser.add_argument('--frequency', type=Path, help='CSV from preset_frequency.py')
    parser.add_argument('--csv', type=Path, help='Write inactive keys by dependency group and frequency')
    parser.add_argument('--presets', type=Path, nargs=3, metavar=('CATALOG', 'PAIRS', 'REJECTED'),
                        help='Include preset audit and pair results, writing first failures to REJECTED')
    parser.add_argument('--simulations', type=Path, nargs='+', help='Include verified corrected presets in the queue')
    args = parser.parse_args()
    if args.simulations and not args.presets:
        parser.error('Use --simulations together with --presets')
    if bool(args.frequency) != bool(args.csv):
        parser.error('Use --frequency and --csv together')
    report(args.inspect, args.frequency, args.csv, args.presets, args.simulations)
