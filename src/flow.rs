//! Filament calibration curves. Data are shared by the editor and prepared jobs.
use crate::{
    job::Role,
    surface::{Pattern, Surface},
};
use std::{fmt, str::FromStr, sync::Arc};

// Piecewise cubic Hermite interpolation with secant end slopes. Only the two
// points of the current span and their immediate neighbors affect a sample.
// The accessor lets the pressure model interpolate along the second axis
// without constructing a new table for each extrusion.
fn interpolate<T>(rows: &[(f64, T)], x: f64, value: impl Fn(&T) -> f64) -> f64 {
    let right = rows.partition_point(|(key, _)| *key < x);
    if right == 0 || right == rows.len() {
        return value(&rows[right.min(rows.len() - 1)].1);
    }
    let left = right - 1;
    let (a, b) = (value(&rows[left].1), value(&rows[right].1));
    let span = rows[right].0 - rows[left].0;
    let t = (x - rows[left].0) / span;
    // Express the tangent in units of this span, so even very large
    // profile coordinates cannot overflow the weighted harmonic mean.
    let d = b - a;
    let tangent = |width: f64, delta: f64| {
        if delta.signum() != d.signum() || delta == 0. || d == 0. {
            return 0.;
        }
        let scale = span.max(width);
        let (u, v) = (span / scale, width / scale);
        3. * (u + v) / ((u + 2. * v) / d + (2. * u + v) * (v / u) / delta)
    };
    let start = if left == 0 {
        d
    } else {
        let w = rows[left].0 - rows[left - 1].0;
        tangent(w, a - value(&rows[left - 1].1))
    };
    let end = if right + 1 == rows.len() {
        d
    } else {
        let w = rows[right + 1].0 - rows[right].0;
        tangent(w, value(&rows[right + 1].1) - b)
    };
    // Evaluate the four Hermite basis functions individually. At PA
    // rounding boundaries regrouping the terms can change the last digit.
    let square = t * t;
    let cube = square * t;
    let y = (2. * cube - 3. * square + 1.) * a
        + (cube - 2. * square + t) * start
        + (3. * square - 2. * cube) * b
        + (cube - square) * end;
    y.clamp(a.min(b), a.max(b))
}

fn fields<const N: usize>(text: &str) -> Result<Vec<[f64; N]>, String> {
    let mut points = Vec::new();
    for row in text
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let error =
            || format!("Servono {N} numeri non negativi separati da virgola nella riga «{row}».");
        let mut words = row.split(',');
        let mut point = [0.; N];
        for v in &mut point {
            *v = words
                .next()
                .ok_or_else(error)?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.)
                .ok_or_else(error)?;
        }
        if words.next().is_some() {
            return Err(error());
        }
        points.push(point);
    }
    Ok(points)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SmallArea {
    pub enabled: bool,
    pub model: Compensation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Compensation(Arc<[(f64, f64)]>);

impl Default for Compensation {
    fn default() -> Self {
        Self(Arc::from([
            (0., 0.),
            (0.2, 0.4444),
            (0.4, 0.6145),
            (0.6, 0.7059),
            (0.8, 0.7619),
            (1.5, 0.8571),
            (2., 0.8889),
            (3., 0.9231),
            (5., 0.9520),
            (10., 1.),
        ]))
    }
}

impl FromStr for Compensation {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let points = fields::<2>(text)?;
        if points.len() < 2 || points[0][0] != 0. || points.last().unwrap()[1] != 1. {
            return Err(
                "Servono almeno due coppie, lunghezza iniziale 0 e fattore finale 1.".into(),
            );
        }
        if points.windows(2).any(|p| {
            let [[x, y], [u, v]] = [p[0], p[1]];
            u <= x || v <= y || !((v - y) / (u - x)).is_finite()
        }) {
            return Err("Lunghezze e fattori devono crescere a ogni riga.".into());
        }
        Ok(Self(points.into_iter().map(|[x, y]| (x, y)).collect()))
    }
}

impl fmt::Display for Compensation {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (x, y) in self.0.iter() {
            writeln!(out, "{x},{y};")?;
        }
        Ok(())
    }
}

impl Compensation {
    pub fn factor(&self, length: f64) -> f64 {
        if length <= 0. || length >= self.0.last().unwrap().0 {
            return 1.;
        }
        interpolate(&self.0, length, |&y| y)
    }
}

impl SmallArea {
    pub(crate) fn applies(&self, surface: &Surface, role: Role, first: bool) -> bool {
        let rows = |p| {
            matches!(
                p,
                Pattern::Rectilinear
                    | Pattern::Aligned
                    | Pattern::Monotonic
                    | Pattern::MonotonicLine
            )
        };
        self.enabled
            && matches!(role, Role::Solid | Role::Top | Role::Bottom)
            && ((first && rows(surface.bottom.pattern))
                || (role == Role::Solid && rows(surface.internal))
                || (role == Role::Top && rows(surface.top.pattern)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pressure {
    pub enabled: bool,
    pub value: f64,
    pub adaptive: bool,
    pub within: bool,
    pub bridges: f64,
    pub model: Measurements,
}

impl Default for Pressure {
    fn default() -> Self {
        Self {
            enabled: false,
            value: 0.02,
            adaptive: false,
            within: false,
            bridges: 0.,
            model: Default::default(),
        }
    }
}

impl Pressure {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if [self.value, self.bridges]
            .iter()
            .any(|v| !(0.0..=2.).contains(v))
        {
            return Err("Il valore di pressure advance deve essere tra 0 e 2.".into());
        }
        Ok(())
    }
}

type FlowCurve = Vec<(f64, f64)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measurements(Arc<[(f64, FlowCurve)]>);

impl FromStr for Measurements {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let mut points = fields::<3>(text)?;
        // Orca's uncalibrated filament preset uses two all-zero placeholder rows.
        if points.iter().all(|p| *p == [0.; 3]) {
            return Ok(Self::default());
        }
        points.sort_by(|a, b| a[2].total_cmp(&b[2]).then(a[1].total_cmp(&b[1])));
        let mut models = Vec::new();
        for group in points.chunk_by(|a, b| a[2] == b[2]) {
            let mut curve = FlowCurve::new();
            for &[pa, flow, accel] in group {
                if pa >= 2. || flow <= pa || accel <= flow {
                    return Err("Usa PA inferiore a 2, portata maggiore di PA e accelerazione maggiore della portata.".into());
                }
                if let Some(&(x, y)) = curve.last()
                    && (x == flow || !((pa - y) / (flow - x)).is_finite())
                {
                    return Err(
                        "Portate duplicate o troppo vicine per la stessa accelerazione.".into(),
                    );
                }
                curve.push((flow, pa));
            }
            if curve.len() < 2 {
                return Err("Inserisci almeno due portate per ogni accelerazione.".into());
            }
            models.push((group[0][2], curve));
        }
        Ok(Self(models.into()))
    }
}

impl fmt::Display for Measurements {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (accel, curve) in self.0.iter() {
            for (flow, pa) in curve {
                writeln!(out, "{pa},{flow},{accel}")?;
            }
        }
        Ok(())
    }
}

impl Measurements {
    pub fn predict(&self, flow: f64, accel: f64) -> Option<f64> {
        if self.0.is_empty() {
            return None;
        }
        let value = interpolate(&self.0, accel, |curve| interpolate(curve, flow, |&pa| pa));
        value.is_finite().then(|| (value * 1000.).round() / 1000.)
    }
}
