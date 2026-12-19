//! Compact the physical grid to the active columns and rows, then
//! expand a paired gantry into a single full-width band when appropriate.
use super::pairs;
use geo::{Coord, Rect};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Mirror,
    Collision,
    Margin,
}

#[derive(Debug, Clone)]
pub struct Zone {
    pub kind: Kind,
    pub area: Rect,
    pub head: Option<usize>,
    /// World-space affine transform for the secondary preview, per axis.
    pub sign: [f64; 2],
    pub translation: [f64; 2],
}
impl Zone {
    pub fn project(&self, point: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| self.sign[i] * point[i] + self.translation[i])
    }
}
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub primary: Option<usize>,
    pub area: Option<Rect>,
    pub available: Option<Rect>,
    pub centers: BTreeMap<usize, [f64; 2]>,
    pub roles: BTreeMap<usize, char>,
    pub zones: Vec<Zone>,
}

fn rectangle(lo: [f64; 2], hi: [f64; 2]) -> Rect {
    Rect::new(Coord::from(lo), Coord::from(hi))
}

impl Layout {
    pub(super) fn compute(
        text: &str,
        [cols, rows]: [usize; 2],
        corner: &str,
        bed: Rect,
        clearance: [f64; 2],
        margin: f64,
    ) -> Self {
        let mut out = Self::default();
        let size = cols * rows;
        let parsed: Vec<_> = pairs(text).collect();
        let primary = parsed
            .iter()
            .find(|(_, s)| s.as_deref() == Some("P"))
            .or_else(|| parsed.iter().find(|(_, s)| s.is_none()));
        let Some(&(p, _)) = primary.filter(|(h, _)| *h < size && size > 1) else {
            return out;
        };
        let cell = |h: usize| {
            let (x, y) = (h % cols, h / cols);
            [
                if corner.ends_with("right") {
                    cols - 1 - x
                } else {
                    x
                },
                if corner.starts_with("rear") {
                    rows - 1 - y
                } else {
                    y
                },
            ]
        };
        out.primary = Some(p);
        out.roles.insert(p, 'P');
        for (h, s) in parsed {
            if h >= size || h == p {
                continue;
            }
            let role = match s.as_deref() {
                Some("P") => continue,
                Some("S") => 'S',
                Some("M") => 'M',
                _ => 'C',
            };
            out.roles.insert(h, role);
        }
        let span = out
            .roles
            .iter()
            .any(|(i, r)| *i / cols == p / cols && *r == 'S');
        let mut aggregate = BTreeSet::new();
        let mut skipped = BTreeSet::new();
        if span {
            for row in 0..rows {
                if row == p / cols {
                    continue;
                }
                let tools: Vec<_> = out
                    .roles
                    .keys()
                    .copied()
                    .filter(|h| h / cols == row)
                    .collect();
                if tools.len() >= 2 && tools.iter().all(|h| out.roles[h] == out.roles[&tools[0]]) {
                    let rep = row * cols + p % cols;
                    let head = if tools.contains(&rep) { rep } else { tools[0] };
                    aggregate.insert(head);
                    skipped.extend(tools.into_iter().filter(|h| *h != head));
                }
            }
        }
        let active: [BTreeSet<_>; 2] = std::array::from_fn(|i| {
            out.roles
                .iter()
                .filter(|(_, r)| **r != 'S')
                .map(|(&h, _)| cell(h)[i])
                .collect()
        });
        let rank = |h| std::array::from_fn::<_, 2, _>(|i| active[i].range(..cell(h)[i]).count());
        let step = [
            bed.width() / active[0].len() as f64,
            bed.height() / active[1].len() as f64,
        ];
        let lo: [f64; 2] = bed.min().into();
        let hi: [f64; 2] = bed.max().into();
        let pri = rank(p);
        let mut separate = [false; 2];
        let mut secondary = vec![];
        for (&h, &r) in &out.roles {
            if r == 'S' {
                continue;
            }
            let mut k = rank(h);
            out.centers.insert(
                h,
                std::array::from_fn(|i| lo[i] + (k[i] as f64 + 0.5) * step[i]),
            );
            if h == p || skipped.contains(&h) {
                continue;
            }
            if aggregate.contains(&h) {
                k[0] = pri[0];
            }
            for i in 0..2 {
                separate[i] |= k[i] != pri[i];
            }
            secondary.push((h, r, k));
        }
        let area = |k: [usize; 2]| {
            rectangle(
                std::array::from_fn(|i| {
                    if separate[i] {
                        lo[i] + k[i] as f64 * step[i]
                    } else {
                        lo[i]
                    }
                }),
                std::array::from_fn(|i| {
                    if separate[i] {
                        lo[i] + (k[i] + 1) as f64 * step[i]
                    } else {
                        hi[i]
                    }
                }),
            )
        };
        let base = area(pri);
        out.area = Some(base);
        let center: [f64; 2] = base.center().into();
        let mut edges = [[false; 2]; 2];
        for (h, r, k) in secondary {
            let target = area(k);
            let dest: [f64; 2] = target.center().into();
            let mut sign = [1.; 2];
            let kind = if r == 'M' {
                let axis = usize::from(h / cols != p / cols);
                sign[axis] = -1.;
                for i in 0..2 {
                    if k[1 - i] == pri[1 - i] && k[i].abs_diff(pri[i]) == 1 {
                        edges[i][usize::from(k[i] < pri[i])] = true;
                    }
                }
                Kind::Mirror
            } else {
                Kind::Copy
            };
            out.zones.push(Zone {
                kind,
                head: Some(h),
                area: target,
                sign,
                translation: std::array::from_fn(|i| dest[i] - sign[i] * center[i]),
            });
        }
        let start: [f64; 2] = base.min().into();
        let end: [f64; 2] = base.max().into();
        let (mut min, mut max) = (start, end);
        for i in 0..2 {
            for (side, active) in edges[i].into_iter().enumerate() {
                if !active || clearance[i] == 0. {
                    continue;
                }
                let mut a = start;
                let mut b = end;
                if side == 0 {
                    a[i] = end[i] - clearance[i];
                    max[i] = a[i];
                } else {
                    b[i] = start[i] + clearance[i];
                    min[i] = b[i];
                }
                let mut band = |kind, a, b| {
                    out.zones.push(Zone {
                        kind,
                        head: None,
                        area: rectangle(a, b),
                        sign: [1.; 2],
                        translation: [0.; 2],
                    })
                };
                band(Kind::Collision, a, b);
                if margin > 0. {
                    if side == 0 {
                        b[i] = a[i];
                        a[i] -= margin;
                    } else {
                        a[i] = b[i];
                        b[i] += margin;
                    }
                    band(Kind::Margin, a, b);
                }
            }
        }
        out.available = (min[0] < max[0] && min[1] < max[1]).then(|| rectangle(min, max));
        out
    }

    pub(super) fn report(&self) -> Value {
        let bbox = |r: Rect| [r.min().x, r.min().y, r.max().x, r.max().y];
        let zones: Vec<_> = self
            .zones
            .iter()
            .map(|z| {
                json!({
                    "head":z.head,"bounds":bbox(z.area),"kind":format!("{:?}",z.kind),
                    "sign":z.sign,"translation":z.translation
                })
            })
            .collect();
        json!({"primary":self.primary,"area":self.area.map(bbox),"available":self.available.map(bbox),
            "centers":self.centers,"roles":self.roles,"zones":zones})
    }
}
