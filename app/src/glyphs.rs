// Adapted from SolidCraft crates/look (cd79b2e), MIT. See assets/SolidCraft-MIT.txt.
//! SolidCraft transport controls. Other host painters are unused.
use eframe::egui;
use egui::{Color32, Rect, Stroke, pos2, vec2};
use solidcraft_ui_kit::icons::glyphs::Glyphs;

/// [`Glyphs::transport`]: a history transport mark centred on `c`.
pub fn transport_glyph(p: &egui::Painter, c: egui::Pos2, what: &str, col: Color32) {
    let tri = |dir: f32, dx: f32| {
        let pts = vec![
            pos2(c.x + dx - 4.0 * dir, c.y - 5.0),
            pos2(c.x + dx + 4.0 * dir, c.y),
            pos2(c.x + dx - 4.0 * dir, c.y + 5.0),
        ];
        p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    };
    let bar = |dx: f32| {
        p.line_segment(
            [pos2(c.x + dx, c.y - 5.0), pos2(c.x + dx, c.y + 5.0)],
            Stroke::new(1.6, col),
        )
    };
    match what {
        "first" => {
            bar(-5.0);
            tri(-1.0, 1.0);
        }
        "back" => tri(-1.0, 0.0),
        "forward" => tri(1.0, 0.0),
        // Play History: larger than the step arrows so it doesn't read as Forward, and two bars
        // while it plays.
        "play" => {
            let pts = vec![
                pos2(c.x - 4.5, c.y - 7.0),
                pos2(c.x + 6.5, c.y),
                pos2(c.x - 4.5, c.y + 7.0),
            ];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        "pause" => {
            for dx in [-3.0, 3.0] {
                p.rect_filled(
                    Rect::from_center_size(pos2(c.x + dx, c.y), vec2(3.0, 12.0)),
                    0.5,
                    col,
                );
            }
        }
        _ => {
            tri(1.0, -1.0);
            bar(5.0);
        }
    }
}

/// SolidCraft's code-drawn glyphs, as the kit draws them ([`solidcraft_ui_kit::icons::glyphs`]).
pub static GLYPHS: Glyphs = Glyphs {
    transport: transport_glyph,
    caption: |_, _, _, _, _| {},
    badge: |_, _, _, _| {},
    pin: |_, _, _, _| {},
    cross: |_, _, _| {},
    breadcrumb: |_, _, _| {},
    axis_tip: crate::compass::axis_tip_scaled,
    axis_radius: crate::compass::AXIS_RADIUS,
    pointer: |_, _| {},
    brand_mark: |_, _, _, _| {},
};

/// Make [`GLYPHS`] the glyphs the kit draws, once per process; calling it again does nothing.
pub fn install() {
    solidcraft_ui_kit::icons::glyphs::install(&GLYPHS);
}
