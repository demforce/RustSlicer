# OrcaSlicer in Rust — prototipo offline
Prototipo indipendente, non affiliato a OrcaSlicer, SolidCraft o Bambu Lab. Rust per core e desktop; egui/wgpu per l'interfaccia. Non incorpora codice, risorse o profili di OrcaSlicer o SolidCraft.

## Prova locale
Serve Rust 1.91.1 e un desktop con un backend grafico wgpu. Da questa cartella:

```sh
python scripts/fixtures.py fixtures
cargo run --manifest-path app/Cargo.toml --locked -- fixtures/hole.stl
```

Su Windows puoi usare `py -3` invece di `python`. Premi **Affetta modello**, regola lo zoom e passa tra gli strati. Nella vista 3D trascina con il tasto sinistro per orbitare, con il destro o centrale per spostare la vista e usa la rotella per lo zoom. **Dall’alto** riallinea l’orientamento della vista. **Salva G-code** crea un nuovo file di simulazione; non sovrascrive i file esistenti. Puoi provare anche `concave-l.stl`, `diamond-hole.stl`, `triangle.stl`, `cube.stl` e `thin-wall.stl` (quest'ultimo viene rifiutato con larghezza 0,40 mm).

Senza desktop, per provare direttamente il core:
```sh
cargo test --locked
cargo run --locked --quiet --example inspect -- fixtures/hole.stl > hole.simulation.gcode
```

## Limiti
L'import accetta STL ASCII e binario di mesh chiuse orientate; il generatore di percorsi supporta sezioni convesse e concave, fori poligonali e isole distinte. Contorni ambigui e componenti troppo sottili per un perimetro vengono rifiutati, e il riempimento delle pareti sottili non è ancora implementato. Usa un perimetro e riempimento rettilineo pieno. L'anteprima a strati e l'export leggono lo stesso insieme di movimenti. Il G-code contiene movimenti dimostrativi, **non è pronto per la stampa**: non include un preset hardware con avvio, homing, temperature, retrazioni o verifica su una stampante. Non inviarlo a una macchina.

Il supporto più ampio alla geometria e ai preset viene prima di Bambu Connect. Per Bambu Lab si prevede l'integrazione ufficiale, senza API private.

Per il porting completo, vedi la [matrice di parità del motore](docs/slicing-parity.md).

## Licenza
Il codice di questo progetto è distribuito con [GNU Affero General Public License, versione 3](LICENSE) (SPDX: `AGPL-3.0-only`). Le dipendenze conservano le proprie licenze, tra cui [iOverlay 9.3.0](https://docs.rs/crate/i_overlay/9.3.0) (MIT o Apache-2.0), usata per gli offset poligonali in Rust.
