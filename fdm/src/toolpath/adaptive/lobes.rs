//! Find local centers separated by constrictions and measure the distance
//! to the exterior in each direction around them.
use super::{EMPTY, Field, Grid, LIMIT, Point, VecDeque};
use std::f64::consts::{PI, TAU};

const ROWS: usize = 24;
const COLS: usize = 48;
const SAMPLES: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct Center {
    pub p: Point,
    radius: f64,
}

pub(super) struct Lobe {
    center: Center,
    reach: Vec<f32>,
    warp: Vec<f32>,
}

fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn along(a: Point, v: Point, t: f64) -> Point {
    std::array::from_fn(|i| a[i] + t * v[i])
}
fn length(v: Point) -> f64 {
    v.iter().map(|d| d * d).sum::<f64>().sqrt()
}

impl Grid {
    fn nearest(&self, p: Point) -> usize {
        self.node(self.local(p).map(|v| v.round() as usize))
    }

    pub(super) fn peaks(
        &self,
        nodes: &[usize],
        max: f32,
        work: &mut usize,
    ) -> Result<Vec<Center>, String> {
        let mut offsets = vec![];
        for k in 0..27 {
            let d = [k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1];
            if self.axis.is_none_or(|a| d[a] == 0) && k != 13 {
                offsets
                    .push(d[0] + d[1] * self.stride[1] as isize + d[2] * self.stride[2] as isize);
            }
        }
        let mut peaks: Vec<_> = nodes
            .iter()
            .copied()
            .filter(|&i| {
                f64::from(self.depth[i]) >= 0.09 * f64::from(max)
                    && offsets
                        .iter()
                        .all(|&d| self.depth[i.wrapping_add_signed(d)] <= self.depth[i])
            })
            .collect();
        // An isolated peak may be next to a different body diagonally.
        if peaks.is_empty() {
            peaks.push(*nodes.iter().find(|&&i| self.depth[i] == max).unwrap());
        }
        peaks.sort_unstable_by(|&a, &b| self.depth[a].total_cmp(&self.depth[b]).then(b.cmp(&a)));
        let mut groups = vec![];
        while let Some(seed) = peaks.pop() {
            let p = self.position(seed);
            let mut plateau = vec![p];
            let mut remaining = vec![];
            for &i in peaks.iter().rev() {
                let q = self.position(i);
                let d = delta(q, p);
                let count = (2. * length(d) / self.cell).ceil() as usize;
                *work = work.checked_sub(count).ok_or(LIMIT)?;
                let cutoff = 0.8f64.powi(2) * f64::from(self.depth[i]);
                if (1..count).any(|s| {
                    f64::from(self.depth[self.nearest(along(p, d, s as f64 / count as f64))])
                        < cutoff
                }) {
                    remaining.push(i);
                } else if self.depth[i].sqrt() >= self.depth[seed].sqrt() - 1. {
                    plateau.push(q);
                }
            }
            remaining.reverse();
            peaks = remaining;
            let mean = std::array::from_fn(|a| {
                plateau.iter().map(|p| p[a]).sum::<f64>() / plateau.len() as f64
            });
            let distance = |p: &Point| length(delta(*p, mean));
            let center = plateau
                .into_iter()
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                .unwrap();
            groups.push(Center {
                p: center,
                radius: (f64::from(self.depth[seed]).sqrt() - 0.5) * self.cell,
            });
        }
        Ok(groups)
    }

    fn trace(
        &self,
        id: usize,
        centers: &[Center],
        center: Center,
        directions: &[Point],
        warp: bool,
        work: &mut usize,
    ) -> Result<Lobe, String> {
        let step = self.cell * 0.5;
        let mut reach = Vec::with_capacity(directions.len());
        for &v in directions {
            let mut r = step;
            let mut limit = f64::INFINITY;
            while r < limit {
                *work = work.checked_sub(centers.len()).ok_or(LIMIT)?;
                let p = along(center.p, v, r);
                if self.owner[self.nearest(p)] != id as u32 {
                    break;
                }
                if limit.is_infinite()
                    && centers.iter().any(|c| {
                        c.p != center.p && length(delta(c.p, p)) / c.radius < r / center.radius
                    })
                {
                    limit = 2. * r;
                }
                r += step;
            }
            reach.push([(r - step * 0.5).min(limit).ln()]);
        }
        filter(&mut reach);
        let reach: Vec<f32> = reach.iter().map(|v| v[0].exp() as f32).collect();
        let mut means = vec![];
        if warp {
            // Integrate a piecewise linear depth profile over successive
            // spherical shells, so flat parts keep their shallow dimension.
            for (&v, &range) in directions.iter().zip(&reach) {
                let mut profile = [0.; SAMPLES + 1];
                profile[0] = self.depth_at(center.p);
                let mut previous = profile[0];
                let mut sum = 0.;
                for (i, current) in profile.iter_mut().enumerate().skip(1) {
                    let t = i as f64 / SAMPLES as f64;
                    let a = (i - 1) as f64 / SAMPLES as f64;
                    let d = self.depth_at(along(center.p, v, t * f64::from(range)));
                    let slope = (d - previous) * SAMPLES as f64;
                    sum += (previous - slope * a) * (t.powi(3) - a.powi(3))
                        + 0.75 * slope * (t.powi(4) - a.powi(4));
                    *current = sum / t.powi(3);
                    previous = d;
                }
                means.push(profile);
            }
            filter(&mut means);
        }
        Ok(Lobe {
            center,
            reach,
            warp: means.into_iter().flatten().map(|v| v as f32).collect(),
        })
    }
}

fn filter<const N: usize>(samples: &mut [[f64; N]]) {
    let rows = samples.len() / COLS;
    let mut scratch = vec![[0.; N]; samples.len()];
    for _ in 0..2 {
        for (i, out) in scratch.iter_mut().enumerate() {
            out.fill(0.);
            let (r, c) = (i / COLS, i % COLS);
            for row in [r.saturating_sub(1), r, (r + 1).min(rows - 1)] {
                for col in [(c + COLS - 1) % COLS, c, (c + 1) % COLS] {
                    for (dst, src) in out.iter_mut().zip(&samples[row * COLS + col]) {
                        *dst += src;
                    }
                }
            }
            out.iter_mut().for_each(|x| *x /= 9.);
        }
        samples.copy_from_slice(&scratch);
    }
}

impl Field {
    pub(super) fn project(
        &mut self,
        bodies: Vec<Vec<Center>>,
        warp: bool,
        work: &mut usize,
    ) -> Result<(), String> {
        let grid = &mut self.grid;
        let rows = if grid.axis.is_none() { ROWS } else { 1 };
        let directions: Vec<_> = (0..rows * COLS)
            .map(|i| {
                let (s, c) = (TAU * (i % COLS) as f64 / COLS as f64).sin_cos();
                if let Some(axis) = grid.axis {
                    let mut d = [0.; 3];
                    d[(axis + 1) % 3] = c;
                    d[(axis + 2) % 3] = s;
                    d
                } else {
                    let (r, h) = (((i / COLS) as f64 + 0.5) * PI / ROWS as f64).sin_cos();
                    [r * c, r * s, h]
                }
            })
            .collect();
        let rays = bodies.iter().map(Vec::len).sum::<usize>() * directions.len();
        if rays > 16_000_000 / if warp { SAMPLES + 2 } else { 1 } {
            return Err(LIMIT.into());
        }
        for (id, group) in bodies.iter().enumerate() {
            let mut lobes = vec![];
            for &center in group {
                lobes.push(grid.trace(id, group, center, &directions, warp, work)?);
            }
            self.bodies.push(lobes);
        }
        if bodies.len() == 1 {
            grid.owner.fill(0);
            return Ok(());
        }
        // Flood outwards from all occupied nodes. Empty cross sections
        // borrow the nearest nonempty section along the selected axis.
        let mut queue = VecDeque::new();
        if let Some(axis) = grid.axis {
            self.sections = vec![usize::MAX; grid.size[axis]];
        }
        for (i, &id) in grid.owner.iter().enumerate() {
            if id == EMPTY {
                continue;
            }
            if let Some(axis) = grid.axis {
                let k = grid.xyz(i)[axis];
                self.sections[k] = k;
            }
            queue.push_back(i);
        }
        let mut prev = usize::MAX;
        for v in &mut self.sections {
            if *v == usize::MAX {
                *v = prev;
            } else {
                prev = *v;
            }
        }
        prev = usize::MAX;
        for (i, v) in self.sections.iter_mut().enumerate().rev() {
            if *v == i {
                prev = i;
            } else if *v == usize::MAX || prev - i < i - *v {
                *v = prev;
            }
        }
        while let Some(i) = queue.pop_front() {
            for (a, k) in grid.xyz(i).into_iter().enumerate() {
                if Some(a) == grid.axis {
                    continue;
                }
                let s = grid.stride[a];
                for j in [
                    if k + 1 < grid.size[a] { i + s } else { i },
                    if k > 0 { i - s } else { i },
                ] {
                    if grid.owner[j] == EMPTY {
                        grid.owner[j] = grid.owner[i];
                        queue.push_back(j);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn evaluate(&self, p: Point, value: impl Fn(Point, f64) -> f32) -> f32 {
        let grid = &self.grid;
        let q = grid.local(p);
        let node = q.map(|v| v.round() as usize);
        let section = |idx| {
            let group = &self.bodies[grid.owner[grid.node(idx)] as usize];
            let offset = |l: &Lobe| {
                let mut d = delta(p, l.center.p);
                if let Some(a) = grid.axis {
                    d[a] = 0.;
                }
                d
            };
            let sample = |l: &Lobe| value(l.center.p, l.at(offset(l), grid.axis));
            if group.len() == 1 {
                return sample(&group[0]);
            }
            let mut nearest = [(f64::INFINITY, 0); 4];
            for (i, l) in group.iter().enumerate() {
                let d = length(offset(l)) / l.center.radius;
                let k = nearest.partition_point(|(dist, _)| *dist <= d);
                if k < 4 {
                    nearest[k..].rotate_right(1);
                    nearest[k] = (d, i);
                }
            }
            let mut sum = 0.;
            let mut weight = 0.;
            for (d, i) in nearest {
                let w = 0.5 - 10. * (d - nearest[0].0);
                if w <= 0. {
                    break;
                }
                let w = w * w * (3. - 2. * w);
                sum += w * f64::from(sample(&group[i]));
                weight += w;
            }
            (sum / weight) as f32
        };
        let Some(a) = grid.axis.filter(|_| !self.sections.is_empty()) else {
            return section(node);
        };
        let k = (q[a] as usize).min(grid.size[a] - 2);
        let w = (q[a] - k as f64) as f32;
        let at = |i: usize| {
            let mut idx = node;
            idx[a] = self.sections[i];
            section(idx)
        };
        if w == 0. || self.sections[k] == self.sections[k + 1] {
            at(k)
        } else {
            at(k) * (1. - w) + at(k + 1) * w
        }
    }
}

impl Lobe {
    fn at(&self, d: Point, axis: Option<usize>) -> f64 {
        let r = length(d);
        let (row, angle) = if let Some(a) = axis {
            (0., d[(a + 2) % 3].atan2(d[(a + 1) % 3]))
        } else {
            (
                (((d[2] / r.max(1e-12)).clamp(-1., 1.).acos() / PI) * ROWS as f64 - 0.5)
                    .clamp(0., (ROWS - 1) as f64),
                d[1].atan2(d[0]),
            )
        };
        let col = angle.rem_euclid(TAU) * (COLS as f64 / TAU);
        let j = col as usize % COLS;
        let u = col.fract();
        let interpolate = |at: &dyn Fn(usize) -> f64| {
            let a = |i: usize| at(i * COLS + j) * (1. - u) + at(i * COLS + (j + 1) % COLS) * u;
            let i = row as usize;
            if row.fract() == 0. {
                a(i)
            } else {
                a(i) * (1. - row.fract()) + a(i + 1) * row.fract()
            }
        };
        let t = r / interpolate(&|i| f64::from(self.reach[i]));
        if self.warp.is_empty() {
            return t;
        }
        let mean = interpolate(&|i| {
            let start = i * (SAMPLES + 1);
            if t >= 1. {
                return f64::from(self.warp[start + SAMPLES]) / t.powi(3);
            }
            let k = t * SAMPLES as f64;
            let pos = start + k as usize;
            f64::from(self.warp[pos]) + f64::from(self.warp[pos + 1] - self.warp[pos]) * k.fract()
        });
        (4. / 3. * (1. - mean)).max(0.)
    }
}
