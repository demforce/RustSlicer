# Contribuire a Orca Rust

Il codice è distribuito con [AGPL-3.0-only](LICENSE). Per una segnalazione apri una [issue](https://github.com/demforce/OrcaSlicer-in-Rust/issues) con versione, piattaforma, passaggi riproducibili, risultato previsto ed effettivo. Per un problema geometrico allega un piccolo STL ridistribuibile e il profilo JSON. Rimuovi dati personali, chiavi, indirizzi di rete e percorsi privati. Indica se hai osservato il comportamento su file, in simulazione o sulla macchina.

Per una modifica includi una prova che fallisca prima della correzione. Aggiungi i casi geometrici in `tests/process.rs` e quelli di protocollo in `tests/network.rs`. I test automatici di rete usano server locali su 127.0.0.1. I campioni si rigenerano con `cargo run --locked --example process_samples`. Documenta la fonte dei profili e le licenze dei materiali. I file CAD privati restano esclusi.

## Verifiche locali

```sh
cargo fmt --check
cargo fmt --manifest-path app/Cargo.toml --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path app/Cargo.toml
python3 -m unittest discover -s scripts
```

Per le dipendenze desktop, i pacchetti e le prove manuali consulta [Sviluppo](docs/development.md). Nella pull request descrivi le modifiche, le prove eseguite e i limiti rimasti. Per l'interfaccia includi una schermata. Le modifiche che interagiscono con stampanti devono distinguere simulazione, caricamento e avvio.
