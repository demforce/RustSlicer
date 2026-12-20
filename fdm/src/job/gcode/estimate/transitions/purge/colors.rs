//! Directional colour purge estimate from OrcaSlicer v2.5.4 FlushVolCalc,
//! FlushVolPredictor and Plater::get_min_flush_volumes. The ordered tables
//! in flush.tsv come from resources/flush (AGPL-3.0, scripts/flush_tables.py).
use super::super::{Filament, number};
use crate::profile::Details;
use std::f64::consts::{FRAC_PI_4, PI, TAU};
use std::sync::LazyLock;

type Rgb = [u8; 3];
type Lab = [f64; 3];

fn rgb(s: &str) -> Result<Rgb, String> {
    let s = s.trim_start_matches('#');
    if !matches!(s.len(), 6 | 8) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("filament_colour: atteso RRGGBB o RRGGBBAA.".into());
    }
    if s.ends_with("00") && s.len() == 8 {
        return Ok([255; 3]);
    }
    Ok(std::array::from_fn(|i| {
        u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()
    }))
}

fn lab(color: Rgb) -> Lab {
    let [r, g, b] = color.map(|c| {
        let v = f64::from(c) / 255.;
        if v > 0.04045 {
            ((v + 0.055) / 1.055).powf(2.4)
        } else {
            v / 12.92
        }
    });
    let convert = |v: f64| {
        if v > 0.008856 {
            v.cbrt()
        } else {
            7.787 * v + 0.137931
        }
    };
    let x = convert((0.412453 * r + 0.357580 * g + 0.180423 * b) / 0.950489);
    let y = convert(0.212671 * r + 0.715160 * g + 0.072169 * b);
    let z = convert((0.019334 * r + 0.119193 * g + 0.950227 * b) / 1.088840);
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

// CIEDE2000 with unit weights. Correct hue differences across the 0° boundary.
fn distance([l, a, b]: Lab, [m, d, e]: Lab) -> f64 {
    let ratio = |c: f64| {
        let v = c.powi(7);
        (v / (v + 25_f64.powi(7))).sqrt()
    };
    let scale = 1. + 0.5 * (1. - ratio((a.hypot(b) + d.hypot(e)) / 2.));
    let polar = |x: f64, y: f64| ((x * scale).hypot(y), y.atan2(x * scale).rem_euclid(TAU));
    let (c1, h1) = polar(a, b);
    let (c2, h2) = polar(d, e);
    let c = (c1 + c2) / 2.;
    let neutral = c1 * c2 == 0.;
    let delta = match h2 - h1 {
        _ if neutral => 0.,
        v if v > PI => v - TAU,
        v if v < -PI => v + TAU,
        v => v,
    };
    let h = if neutral {
        h1 + h2
    } else {
        (h1 + delta / 2.).rem_euclid(TAU)
    };
    let rad = f64::to_radians;
    let t =
        1. - 0.17 * (h - rad(30.)).cos() + 0.24 * (2. * h).cos() + 0.32 * (3. * h + rad(6.)).cos()
            - 0.20 * (4. * h - rad(63.)).cos();
    let theta = rad(30.) * (-((h - rad(275.)) / rad(25.)).powi(2)).exp();
    let light = ((l + m) / 2. - 50.).powi(2);
    let dl = (m - l) / (1. + 0.015 * light / (20. + light).sqrt());
    let dc = (c2 - c1) / (1. + 0.045 * c);
    let dh = 2. * (c1 * c2).sqrt() * (delta / 2.).sin() / (1. + 0.015 * c * t);
    (dl * dl + dc * dc + dh * dh - 2. * ratio(c) * (2. * theta).sin() * dc * dh).sqrt()
}

struct Table {
    palette: Vec<Lab>,
    rows: Vec<Vec<Option<f64>>>,
}
static TABLES: LazyLock<Vec<Table>> = LazyLock::new(|| {
    include_str!("flush.tsv")
        .trim()
        .split("\n\n")
        .map(|text| {
            let mut palette = Vec::new();
            let mut rows = Vec::new();
            for row in text.lines() {
                let mut cells = row.split_whitespace();
                palette.push(lab(rgb(cells.next().unwrap()).unwrap()));
                rows.push(cells.map(|s| s.parse().ok()).collect());
            }
            Table { palette, rows }
        })
        .collect()
});

struct Color {
    light: f32,
    value: f32,
    chroma: [f32; 2],
    lab: Lab,
}
impl Color {
    fn new(rgb: Rgb) -> Self {
        let [r, g, b] = rgb.map(|c| f32::from(c) / 255.);
        let value = r.max(g).max(b);
        let cut = value - r.min(g).min(b);
        let hue = if cut == 0. {
            0.
        } else if value == r {
            (g - b) / cut
        } else if value == g {
            (b - r) / cut + 2.
        } else {
            (r - g) / cut + 4.
        };
        let (sin, cos) = (60. * hue).to_radians().sin_cos();
        Self {
            lab: lab(rgb),
            light: 0.3 * r + 0.59 * g + 0.11 * b,
            value,
            chroma: [cos * cut, sin * cut],
        }
    }
    fn fallback(&self, to: &Self) -> f64 {
        let mut hs = (self.chroma[0] - to.chroma[0])
            .hypot(self.chroma[1] - to.chroma[1])
            .min(1.2);
        let dl = to.light - self.light;
        let light = if dl >= 0. {
            560. * dl.powf(0.7)
        } else {
            hs = hs.min(0.67 * to.value + 0.33 * self.value);
            -80. * dl
        };
        let hue = 230. * hs;
        f64::from(
            (light * light + hue * hue + light * hue)
                .sqrt()
                .max(60.)
                .trunc(),
        )
    }
}

fn base(f: &Details, head: &Details) -> f64 {
    let level = f.get("enable_long_retraction_when_cut");
    let machine = number(head, "retraction_distances_when_cut");
    // get_min_flush_volumes initializes a missing column to false. An
    // explicitly nullable entry, in contrast, follows the printer switch.
    let flag = f
        .entries()
        .find(|&(key, _)| key == "filament_long_retractions_when_cut")
        .map_or("0", |(_, values)| values[0].as_str());
    let retract = match flag {
        "0" => 0.,
        "1" if level == "2" => f
            .get("filament_retraction_distances_when_cut")
            .parse()
            .unwrap_or(machine),
        _ if level != "0" && head.get("long_retractions_when_cut") == "1" => machine,
        _ => 0.,
    };
    (number(head, "nozzle_volume").trunc() - FRAC_PI_4 * 1.75 * 1.75 * retract.trunc()).trunc()
}

pub(super) fn matrix(filaments: &[Filament], heads: &[Details]) -> Result<Vec<f64>, String> {
    let colors = filaments
        .iter()
        .map(|f| rgb(f.settings.get("filament_colour")).map(Color::new))
        .collect::<Result<Vec<_>, _>>()?;
    let n = colors.len();
    let mut result = Vec::with_capacity(n * n * heads.len());
    for head in heads {
        let id = number(head, "nozzle_flush_dataset") as usize;
        let table = &TABLES[id];
        // First match in file order within Delta E 5, not the nearest.
        let indices: Vec<_> = colors
            .iter()
            .map(|c| table.palette.iter().position(|&p| distance(p, c.lab) <= 5.))
            .collect();
        for (i, src) in colors.iter().enumerate() {
            let from = &filaments[i].settings;
            let minimum = base(from, head);
            for (j, dst) in colors.iter().enumerate() {
                let to = &filaments[j].settings;
                if i == j
                    || from.get("filament_is_mixed") == "1"
                    || to.get("filament_is_mixed") == "1"
                {
                    result.push(0.);
                    continue;
                }
                if to.get("filament_is_support") == "1" {
                    result.push(230.);
                    continue;
                }
                let lookup = indices[i]
                    .zip(indices[j])
                    .and_then(|(a, b)| table.rows[a][b]);
                let volume = match (id, lookup) {
                    (0, v) => v.unwrap_or_else(|| src.fallback(dst)) + minimum,
                    (_, Some(v)) => v,
                    (_, None) => {
                        // The dual-nozzle heuristic compares byte luminance
                        // against the fractional thresholds in FlushVolCalc.
                        let factor =
                            if src.light * 255. > 180. / 255. && dst.light * 255. < 75. / 255. {
                                1.3
                            } else {
                                1.
                            };
                        src.fallback(dst) * factor + minimum
                    }
                };
                let floor = if from.get("filament_is_support") == "1" {
                    700.
                } else {
                    0.
                };
                result.push(volume.trunc().clamp(floor, 20000.));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn ciede2000_reference_pairs() {
        for (a, b, expected) in [
            ([50., 2.6772, -79.7751], [50., 0., -82.7485], 2.0425),
            ([50., 0., 0.], [50., -1., 2.], 2.3669),
            ([50., 2.49, -0.001], [50., -2.49, 0.0009], 7.1792),
        ] {
            assert!((super::distance(a, b) - expected).abs() < 0.0001);
        }
    }
}
