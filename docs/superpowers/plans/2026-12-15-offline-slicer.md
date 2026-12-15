# Offline slicer Implementation Plan
> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans.

**Goal:** Importare un STL, visualizzare gli strati, esportare il percorso verificato.
**Architecture:** Core senza GPU né accesso rete; desktop e CLI consumano lo stesso modello immutabile dei percorsi. Isolare preset e serializzazione dal calcolo dei contorni.
**Tech Stack:** Rust, Cargo, UI egui/eframe con wgpu.
**Spec:** docs/superpowers/specs/2026-12-15-offline-slicer.md

## Global Constraints
Un solo STL, FDM a singolo estrusore, niente C++, rete, stampa, supporti, 3MF, multimateriale. Non generare un file presentato come stampabile finché il preset e i percorsi non sono verificati.

## Review Focus
File malformato o enorme; mesh aperta; intersezioni su un vertice o bordo esatti; foro che deve restare vuoto; modello fuori volume o parete non rappresentabile. Ogni limite deve produrre un errore esplicito, non un export parziale.

## Task 1: STL e geometria (Cargo.toml, src/mesh.rs, tests/mesh.rs)
- [ ] Scrivere test rossi per STL binario/ASCII, troncato, facce non finite, bordo aperto, scheletro non manifold, limite dimensione.
- [ ] Implementare Mesh::from_stl e Point3/Triangle; verificare parsing, orientamento e chiusura topologica.
- [ ] Eseguire i test e verificare import su fixture sintetiche.

## Task 2: Layer e percorsi (src/slice.rs, tests/slice.rs)
- [ ] Testare strati del cubo, due contorni con foro, parete sottile, modello fuori volume e casi sul piano.
- [ ] Produrre SliceJob e Layer; concatenare gli incroci deterministici tra facce e piano e calcolare percorsi perimetrali e riempimento con supporto iniziale documentato ai soli casi verificati.
- [ ] Verificare le fixture contro l’esatta baseline OrcaSlicer v2.5.4, distinguendo test sintetici da risultati Orca.

## Task 3: Export (src/gcode.rs, tests/export.rs)
- [ ] Testare che preview ed export leggano lo stesso SliceJob e che la serializzazione non ammetta coordinate fuori volume.
- [ ] Serializzare i movimenti tipizzati con il preset FDM esplicito; non pilotare hardware.
- [ ] Verificare contenuto e limiti con parser indipendente.

## Task 4: Desktop (app/src/main.rs)
- [ ] Collegare import, modifica posizione, preparazione e anteprima layer a un modello di stato testabile; invalidare l’export dopo cambi a geometria/profilo.
- [ ] Aggiungere viewport egui/wgpu, cursore e tasto di export; collaudare maschera/errore/anteprima/export su desktop con fixture.
- [ ] Eseguire fmt, clippy, test e build; documentare limiti e prove effettive.

## Stato del prototipo
Core, export di simulazione e UI desktop implementati per sezioni rettangolari. Eseguiti test headless; la sessione grafica nativa resta da collaudare. Controllo comparativo parziale in docs/verification.md. Ruling: limitare esplicitamente le geometrie esportabili e usare un profilo solo di simulazione fino alla verifica di un preset hardware, per non promettere la stampabilità. Nessun invio o integrazione Bambu in questa fase.
