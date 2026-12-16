use crate::geometry::{Path, Shapes, bounds, clip};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

#[derive(serde::Serialize, serde::Deserialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    #[default]
    Rectilinear,
    Grid,
    Gyroid,
}

pub fn raster(area: &Shapes, pitch: f64, vertical: bool, solid: bool) -> Vec<Path> {
    if area.is_empty() {
        return vec![];
    }
    let [lo, hi] = bounds(area);
    let (x, y) = if vertical { (1, 0) } else { (0, 1) };
    let span = hi[y] - lo[y];
    let n = if solid {
        (span / pitch - 1e-5).ceil()
    } else {
        (span / pitch).round()
    }
    .max(1.) as usize;
    let spacing = span / n as f64;
    let lines: Vec<_> = (0..n)
        .map(|i| {
            let mut a = lo;
            a[y] += (i as f64 + 0.5) * spacing;
            a[x] -= 1.;
            let mut b = a;
            b[x] = hi[x] + 1.;
            vec![a, b]
        })
        .collect();
    let mut paths = clip(&lines, area);
    paths.sort_by(|a, b| {
        a[0][y]
            .total_cmp(&b[0][y])
            .then(a[0][x].total_cmp(&b[0][x]))
    });
    let mut i = 0;
    let mut reverse = false;
    while i < paths.len() {
        let mut j = i + 1;
        while j < paths.len() && (paths[j][0][y] - paths[i][0][y]).abs() < 1e-5 {
            j += 1
        }
        if reverse {
            paths[i..j].reverse();
        }
        for line in &mut paths[i..j] {
            if (line[0][x] > line.last().unwrap()[x]) != reverse {
                line.reverse()
            }
        }
        i = j;
        reverse = !reverse;
    }
    paths
}

/// Solve sin(x)cos(y)+sin(y)cos(z)+sin(z)cos(x)=0 for y.
/// Swap axes with a quarter-turn complement near vertical tangents.
pub fn gyroid(area: &Shapes, pitch: f64, z: f64) -> Result<Vec<Path>, String> {
    if area.is_empty() {
        return Ok(vec![]);
    }
    let k = TAU / (2.4 * pitch);
    let phase = z * k;
    let swap = phase.sin().abs() > phase.cos().abs();
    let (s, c) = if swap {
        (phase.cos(), phase.sin())
    } else {
        phase.sin_cos()
    };
    let [lo, hi] = bounds(area);
    let (x, y) = if swap { (1, 0) } else { (0, 1) };
    let n = ((hi[x] - lo[x]) * k * 6.).ceil().max(2.) as usize;
    let first = (lo[y] * k / TAU).floor() as i32 - 2;
    let last = (hi[y] * k / TAU).ceil() as i32 + 2;
    if n * (last - first + 1) as usize > 500_000 {
        return Err("Gyroid troppo denso per questa sezione.".into());
    }
    let mut waves = [Vec::new(), Vec::new()];
    for i in 0..=n {
        let u = lo[x] + (hi[x] - lo[x]) * i as f64 / n as f64;
        let a = if swap { FRAC_PI_2 - u * k } else { u * k };
        let angle = (-s * a.cos() / a.sin().hypot(c)).clamp(-1., 1.).asin();
        let delta = a.sin().atan2(c.abs());
        for (wave, root) in waves.iter_mut().zip([angle, PI - angle]) {
            let b = (root - delta) * c.signum();
            let v = if swap { FRAC_PI_2 - b } else { b };
            wave.push((u, v));
        }
    }
    let mut lines = vec![];
    for j in first..=last {
        for wave in &waves {
            lines.push(
                wave.iter()
                    .map(|&(u, v)| {
                        let b = (v + j as f64 * TAU) / k;
                        if swap { [b, u] } else { [u, b] }
                    })
                    .collect(),
            );
        }
    }
    Ok(clip(&lines, area))
}
