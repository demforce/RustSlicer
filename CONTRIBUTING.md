# Contribuire a Orca Rust

Il codice è distribuito con [AGPL-3.0-only](LICENSE). Per una segnalazione apri una [issue](https://github.com/demforce/RustSlicer/issues) con versione, piattaforma, passaggi riproducibili, risultato previsto ed effettivo. Per un problema geometrico allega un piccolo STL ridistribuibile e il profilo JSON. Rimuovi dati personali, chiavi, indirizzi di rete e percorsi privati. Indica se hai osservato il comportamento su file, in simulazione o sulla macchina.

Per una modifica includi una prova che fallisca prima della correzione. Aggiungi i casi geometrici in `tests/process.rs` e quelli di protocollo in `tests/network.rs`. I test automatici di rete usano server locali su 127.0.0.1. I campioni si rigenerano con `cargo run --locked --example process_samples`. Documenta la fonte dei profili e le licenze dei materiali. I file CAD privati restano esclusi.

## Verifiche locali

```sh
cargo fmt --check
cargo fmt --manifest-path app/Cargo.toml --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --manifest-path app/Cargo.toml --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path app/Cargo.toml
python3 -m unittest discover -s scripts
```

Per le dipendenze desktop, i pacchetti e le prove manuali consulta [Sviluppo](docs/development.md). Nella pull request descrivi le modifiche, le prove eseguite e i limiti rimasti. Per l'interfaccia includi una schermata. Le modifiche che interagiscono con stampanti devono distinguere simulazione, caricamento e avvio.

## Slicer planare offline

La libreria in `offline/src/` alimenta il desktop principale, la CLI e il desktop di riferimento. Esegui i test sia dalla radice sia dal workspace `offline/`, che usa una versione di Rust distinta. Per segnalare un problema indica quale app hai avviato. Conserva gli STL generati e i profili di prova in `offline/fixtures/`. I due profili di esempio in `offline/profiles/` fanno parte della build.

Per le modifiche a questo workspace esegui le verifiche dalla sua cartella.

```sh
cd offline
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
```
