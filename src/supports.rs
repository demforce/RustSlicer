//! Contacts are traced down to a foundation before committing a branch.
use crate::{
    geometry as g, infill,
    job::{Progress, Role, Section, Settings},
    slice::Point2,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Off,
    Normal,
    Tree,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Supports {
    pub mode: Mode,
    pub plate_only: bool,
    pub angle: f64,
    pub xy: f64,
    pub gap: f64,
    pub density: f64,
    pub interface: u8,
    pub radius: f64,
    pub lean: f64,
    pub bridge: f64,
}
impl Default for Supports {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            plate_only: true,
            angle: 45.,
            xy: 0.4,
            gap: 0.2,
            density: 0.2,
            interface: 2,
            radius: 1.,
            lean: 30.,
            bridge: 8.,
        }
    }
}
impl Supports {
    pub fn valid(self) -> bool {
        (10.0..=85.).contains(&self.angle)
            && (0.0..=4.).contains(&self.xy)
            && (0.0..=2.).contains(&self.gap)
            && (0.05..=1.).contains(&self.density)
            && self.interface <= 10
            && (0.5..=4.).contains(&self.radius)
            && (0.0..=60.).contains(&self.lean)
            && (0.0..=50.).contains(&self.bridge)
    }
}
#[derive(Default)]
pub(crate) struct Layer {
    pub paths: Vec<(Role, g::Path)>,
    pub warnings: Vec<Point2>,
}
fn disk([x, y]: Point2, r: f64, tree: bool) -> g::Path {
    if !tree {
        return vec![
            [x - r, y - r],
            [x + r, y - r],
            [x + r, y + r],
            [x - r, y + r],
        ];
    }
    (0..16)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 16.;
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}
fn step(a: Point2, b: Point2, max: f64) -> Point2 {
    let t = (max / g::distance(a, b).max(1e-8)).min(1.);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
pub(crate) fn build(
    data: &[Section],
    s: Settings,
    p: Supports,
    progress: &Progress,
) -> Result<Vec<Layer>, String> {
    let mut out: Vec<Layer> = (0..data.len()).map(|_| Layer::default()).collect();
    if p.mode == Mode::Off {
        return Ok(out);
    }
    let tree = p.mode == Mode::Tree;
    let w = s.width;
    let pitch = (w / p.density).clamp(w * 2., 6.);
    let gap = (p.gap / s.height - 1e-7).ceil() as usize;
    let mut nodes = vec![Vec::<(Point2, f64, bool)>::new(); data.len()];
    let mut operations = 0;
    let mut node_count = 0;
    for i in (1..data.len()).rev() {
        progress.check()?;
        let below = &data[i - 1].area;
        let unsupported = g::difference(
            &data[i].area,
            &g::inset(below, -s.height * p.angle.to_radians().tan()),
        );
        for part in unsupported {
            let region = vec![part];
            let [a, b] = g::bounds(&region);
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            if (0..2).any(|k| {
                let mut l = mid;
                let mut r = mid;
                l[k] = a[k] - w - s.height * p.angle.to_radians().tan();
                r[k] = b[k] + w + s.height * p.angle.to_radians().tan();
                r[k] - l[k] <= p.bridge && g::contains(below, l) && g::contains(below, r)
            }) {
                continue;
            }
            let Some(top) = i.checked_sub(1 + gap) else {
                out[i].warnings.push(mid);
                continue;
            };
            let mut contacts = 0;
            for line in infill::raster(&region, pitch, false, false) {
                for points in line.windows(2) {
                    let n = (g::distance(points[0], points[1]) / pitch).ceil().max(1.) as usize;
                    for j in 0..n {
                        contacts += 1;
                        let t = (j as f64 + 0.5) / n as f64;
                        let seed =
                            std::array::from_fn(|k| points[0][k] * (1. - t) + points[1][k] * t);
                        let mut pos = seed;
                        let mut route = vec![];
                        let mut rooted = false;
                        for k in (0..=top).rev() {
                            operations += 1 + nodes[k].len();
                            if operations > 4_000_000 {
                                return Err("Supporti troppo complessi, ridurre la densità.".into());
                            }
                            if k % 16 == 0 {
                                progress.check()?
                            }
                            let age = top - k;
                            let radius = if tree {
                                (p.radius + age as f64 * s.height * 0.05).min(2. * p.radius)
                            } else {
                                pitch * 0.5
                            };
                            let radius = radius.max(w);
                            let safe = |q: Point2| {
                                let d = radius * (if tree { 1. } else { std::f64::consts::SQRT_2 })
                                    + p.xy;
                                q[0] >= radius
                                    && q[1] >= radius
                                    && q[0] <= s.volume.x - radius
                                    && q[1] <= s.volume.y - radius
                                    && !g::contains(&data[k].area, q)
                                    && data[k]
                                        .area
                                        .iter()
                                        .flatten()
                                        .flat_map(g::edges)
                                        .all(|(a, b)| g::distance(q, g::project(q, a, b)) >= d)
                            };
                            // Move a blocked contact inward by no more than one
                            // tip radius. The footprint still covers the sample.
                            if age == 0 && !safe(pos) {
                                for offset in [radius * 0.5, radius * 0.95] {
                                    if let Some(q) = disk(seed, offset, true)
                                        .into_iter()
                                        .find(|q| safe(*q) && g::contains(&data[i].area, *q))
                                    {
                                        pos = q;
                                        break;
                                    }
                                }
                            }
                            if tree && age >= p.interface as usize && age > 0 {
                                let reach =
                                    (s.height * p.lean.to_radians().tan()).min(radius * 0.6);
                                if let Some(&(near, _, _)) = nodes[k].iter().min_by(|a, b| {
                                    g::distance(pos, a.0).total_cmp(&g::distance(pos, b.0))
                                }) {
                                    let next = step(pos, near, reach);
                                    if safe(next) {
                                        pos = next;
                                    }
                                    if g::distance(pos, near) < w * 0.5 {
                                        rooted = true;
                                        break;
                                    }
                                }
                                if !safe(pos)
                                    && let Some(q) =
                                        disk(pos, reach, true).into_iter().find(|q| safe(*q))
                                {
                                    pos = q
                                }
                            }
                            if !safe(pos) {
                                if !p.plate_only
                                    && g::contains(&data[k].area, pos)
                                    && route.len() > gap
                                {
                                    route.truncate(route.len() - gap);
                                    rooted = true;
                                }
                                break;
                            }
                            route.push((k, (pos, radius, age < (p.interface as usize))));
                            rooted = k == 0;
                        }
                        if rooted {
                            for (k, node) in route {
                                node_count += 1;
                                if node_count > 125_000 {
                                    return Err("Oltre 125.000 sezioni di supporto".into());
                                }
                                nodes[k].push(node)
                            }
                        } else {
                            out[i].warnings.push(seed)
                        }
                    }
                }
            }
            if contacts == 0 {
                out[i].warnings.push(mid)
            }
        }
    }
    let mut count = 0;
    for (i, list) in nodes.into_iter().enumerate() {
        progress.check()?;
        let mut body = vec![];
        let mut skin = vec![];
        for (q, r, face) in list {
            let dest = if face { &mut skin } else { &mut body };
            dest.push(disk(q, r, tree));
        }
        let skin = g::normalize(&skin);
        let body = g::difference(&g::normalize(&body), &skin);
        for (area, role) in [(body, Role::Support), (skin, Role::Interface)] {
            if area.is_empty() {
                continue;
            }
            let role = if i == 0 { Role::Foot } else { role };
            let inner = g::inset(&area, w * 0.5);
            for mut path in inner.iter().flatten().cloned() {
                path.push(path[0]);
                count += path.len();
                out[i].paths.push((role, path));
            }
            let spacing = if role == Role::Support { pitch } else { w };
            for path in infill::raster(&g::inset(&area, w), spacing, i % 2 == 1, false) {
                count += path.len();
                out[i].paths.push((role, path));
            }
            if count > 2_000_000 {
                return Err("Troppi movimenti di supporto.".into());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    fn rect(x: f64, w: f64) -> g::Region {
        vec![vec![[x, 10.], [x + w, 10.], [x + w, 20.], [x, 20.]]]
    }
    fn sample(mode: Mode, bridge: bool, plate_only: bool) -> Vec<Layer> {
        let sections = (0..12)
            .map(|k| {
                let area = if k >= 10 || (!plate_only && k == 0) {
                    vec![rect(10., 12.)]
                } else if bridge {
                    vec![rect(10., 4.), rect(18., 4.)]
                } else {
                    vec![rect(10., 4.)]
                };
                Section {
                    z: (k + 1) as f64 * 0.2,
                    thickness: 0.2,
                    area,
                }
            })
            .collect::<Vec<_>>();
        build(
            &sections,
            Profile::default().settings(),
            Supports {
                mode,
                plate_only,
                ..Default::default()
            },
            &Progress::default(),
        )
        .unwrap()
    }
    #[test]
    fn off_is_empty() {
        assert!(
            sample(Mode::Off, false, true)
                .iter()
                .all(|l| l.paths.is_empty())
        )
    }
    #[test]
    fn anchored_bridge_is_clear() {
        assert!(
            sample(Mode::Normal, true, true)
                .iter()
                .all(|l| l.paths.is_empty())
        )
    }
    #[test]
    fn shelf_gap_and_interface() {
        let l = sample(Mode::Normal, false, true);
        assert!(l[9].paths.is_empty());
        assert!(l[8].paths.iter().any(|p| p.0 == Role::Interface));
        assert!(l[0].paths.iter().any(|p| p.0 == Role::Foot))
    }
    #[test]
    fn branches_clear_model() {
        let layers = sample(Mode::Tree, false, true);
        for l in &layers[..9] {
            assert!(!l.paths.is_empty());
            for (_, p) in &l.paths {
                assert!(p.iter().all(|q| q[0] > 14.4))
            }
        }
    }
    #[test]
    fn model_foundation_retains_gap() {
        let l = sample(Mode::Normal, false, false);
        assert!(l[0].paths.is_empty() && l[1].paths.is_empty() && !l[2].paths.is_empty())
    }
}
#[test]
fn shelf_contacts_shift_clear_of_sidewall() {
    let data: Vec<_> = (0..12)
        .map(|i| {
            let end = if i < 10 { 14. } else { 26. };
            Section {
                z: (i + 1) as f64 * 0.2,
                thickness: 0.2,
                area: vec![vec![vec![[10., 10.], [end, 10.], [end, 18.], [10., 18.]]]],
            }
        })
        .collect();
    for mode in [Mode::Normal, Mode::Tree] {
        let result = build(
            &data,
            crate::profile::Profile::default().settings(),
            Supports {
                mode,
                ..Default::default()
            },
            &Progress::default(),
        )
        .unwrap();
        assert!(result[10].warnings.is_empty());
        assert!(
            result[..9].iter().all(|l| !l.paths.is_empty()
                && l.paths.iter().flat_map(|(_, p)| p).all(|p| p[0] >= 14.59))
        )
    }
}
