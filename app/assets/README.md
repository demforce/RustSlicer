# Componenti dell’interfaccia

Il desktop usa [SolidCraft, revisione cd79b2e](https://github.com/tangency-labs/solidcraft/tree/cd79b2e649af882975faf2d7fdead78b65ba008d) come dipendenza. Il progetto è indipendente da Tangency Labs.

- `solidcraft-ui-kit`, `solidcraft-theme` e `solidcraft-ui-text` forniscono la barra multifunzione, le schede, le superfici dei pannelli, la bussola, il sistema di icone e gli stili.
- [fonts.rs](../src/fonts.rs), [compass.rs](../src/compass.rs) e i comandi di riproduzione in [glyphs.rs](../src/glyphs.rs) sono adattati da `crates/look/src`, con [licenza MIT](SolidCraft-MIT.txt). I caratteri incorporati conservano le licenze [IBM Plex Sans](ibm-plex-sans/OFL.txt) e [IBM Plex Mono](ibm-plex-mono/OFL.txt).
- Le patch di egui ed eframe provengono da `vendor/egui` della stessa revisione, con [licenza MIT](egui-MIT.txt). La patch di winit è distribuita con licenza Apache 2.0.
- Le icone dello slicer in [art.rs](../src/art.rs) sono originali. Il logo e gli SVG di SolidCraft soggetti alla licenza del marchio sono esclusi.
