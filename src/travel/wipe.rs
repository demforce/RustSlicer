//! Wipe over the last deposited path, before any lift or change of Z.
use crate::{
    job::{Move, Role},
    medial::{length, mix},
    scarf::Amount,
};

/// Geometry belongs to the printed loop, even if the speed is inherited
/// from the next region. Keep these values through path reordering.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct WallWipe {
    pub entry: bool,
    pub exit: bool,
    pub inward: Option<Amount>,
    pub inner_first: bool,
    pub loops: Option<u8>,
}

impl WallWipe {
    pub fn new(w: &crate::walls::WallSettings, loops: Option<u8>) -> Self {
        Self {
            entry: w.wipe_before_external_loop,
            exit: w.wipe_on_loops,
            inward: (w.wipe_inward && w.wipe_inward_distance.value > 0.)
                .then_some(w.wipe_inward_distance),
            inner_first: w.sequence == crate::walls::Sequence::InnerOuter,
            loops,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wipe {
    pub enabled: bool,
    pub distance: f64,
    /// Percent of total pullback.
    pub before: f64,
    pub after: f64,
    pub role_speed: bool,
    pub speed: Amount,
}

impl Default for Wipe {
    fn default() -> Self {
        Self {
            enabled: false,
            distance: 1.,
            before: 100.,
            after: 0.,
            role_speed: true,
            speed: Amount {
                value: 80.,
                percent: true,
            },
        }
    }
}

impl Wipe {
    pub fn active(self) -> bool {
        self.enabled && self.distance > 1e-6
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        if !self.distance.is_finite()
            || self.distance < 0.
            || !(0.0..=100.).contains(&self.before)
            || !(0.0..=100.).contains(&self.after)
            || !(0.0..=5000.).contains(&self.speed.value)
        {
            return Err("Parametri di pulizia ugello non validi.".into());
        }
        Ok(())
    }

    /// Keep the requested final pull. Shift any excess that won't fit
    /// into the available XY travel time to the initial pull.
    pub(crate) fn split(self, total: f64, capacity: f64) -> [f64; 3] {
        let after = total * (self.after.min(100. - self.before) / 100.);
        let available = (total - after - total * (self.before / 100.)).max(0.);
        let during = capacity.min(available);
        [(total - after - during).max(0.), during, after]
    }
}

pub(super) struct Source<'a> {
    pub moves: &'a [Move],
    pub start: usize,
    pub support: Option<&'a super::inward::Support>,
}

/// Append the clipped wipe and the following approach. An empty approach
/// indicates the terminal pull. Return the index where the lift starts.
pub(super) fn append(
    out: &mut Vec<Move>,
    source: Source,
    approach: &[Move],
    mut remaining: f64,
    detour: Option<(&crate::toolpath::WipeRoutes, usize, Amount)>,
    budget: &mut usize,
) -> Result<usize, String> {
    let mut charge = || {
        *budget = budget
            .checked_sub(1)
            .ok_or("Troppi movimenti di pulizia.")?;
        Ok::<(), String>(())
    };
    let start = out.len();
    let mut tip = source.moves.last().unwrap().to;
    let deposited = if source.moves.last().unwrap().role == Role::SeamExit {
        &source.moves[..source.moves.len() - 1]
    } else {
        source.moves
    };
    let targets = source
        .support
        .and_then(|support| support.targets(deposited, source.start, tip, remaining));
    let closed = deposited[0].seam || length(tip, deposited[0].from) < 1e-6;
    for i in 0..targets.as_ref().map_or(deposited.len(), Vec::len) {
        // Follow a loop in print order, bridging the clipped seam directly
        // to the first vertex. Reverse open strokes from the final point.
        let target = if let Some(points) = &targets {
            points[i]
        } else if closed {
            deposited[i].to
        } else {
            deposited[deposited.len() - i - 1].from
        };
        let d = length(tip, target);
        if d < 1e-8 {
            continue;
        }
        let next = if d <= remaining {
            target
        } else {
            mix(tip, target, remaining / d)
        };
        charge()?;
        out.push(Move::transit(tip, next, Role::Wipe));
        tip = next;
        remaining -= d;
        if remaining <= 1e-8 {
            break;
        }
    }
    let lift = out.len();
    if let Some(first) = approach.first() {
        if let Some((routes, layer, limit)) = detour {
            let target = if first.role.travel() {
                approach.last().unwrap().to
            } else {
                first.from
            };
            if length(tip, target) > 1e-6
                && let Some(via) = routes.approach(layer, tip, target, limit)
            {
                // Charge only legs in addition to the pre-wipe route.
                let reserved = if first.role.travel() {
                    approach.len()
                } else {
                    0
                };
                for _ in reserved..via.len() + 1 {
                    charge()?;
                }
                for to in via.into_iter().chain([target]) {
                    out.push(Move::transit(tip, to, Role::Travel));
                    tip = to;
                }
                return Ok(lift);
            }
            // The corridor was checked from the pre-wipe position. Retrace
            // the same segments to rejoin it without cutting across a void.
            for i in (start..lift).rev() {
                charge()?;
                out.push(Move::transit(out[i].to, out[i].from, Role::Travel));
            }
            if first.role.travel() {
                out.extend_from_slice(approach);
            }
        } else if !first.role.travel() {
            // Stationary layer change now needs an approach to its seam.
            if tip != first.from {
                charge()?;
                out.push(Move::transit(tip, first.from, Role::Travel));
            }
        } else {
            out.extend_from_slice(approach);
            out[lift].from = tip;
        }
    }
    Ok(lift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_path_reverses_and_respects_budget_and_length() {
        let path = [
            Move::transit([0., 0.], [8., 0.], Role::Gap),
            Move::transit([8., 0.], [8., 1.], Role::Gap),
        ];
        let travel = [Move::transit([8., 1.], [2., 4.], Role::Travel)];
        let mut out = Vec::new();
        let mut budget = 2;
        assert_eq!(
            append(
                &mut out,
                Source {
                    moves: &path,
                    start: 0,
                    support: None
                },
                &travel,
                3.,
                None,
                &mut budget
            ),
            Ok(2)
        );
        assert_eq!(out[0].from, [8., 1.]);
        assert_eq!(out[0].to, [8., 0.]);
        assert_eq!(out[1].to, [6., 0.]);
        assert_eq!(out[2].from, out[1].to);
        assert_eq!(budget, 0);
        assert!(
            append(
                &mut out,
                Source {
                    moves: &path,
                    start: 0,
                    support: None
                },
                &travel,
                3.,
                None,
                &mut budget
            )
            .is_err()
        );
    }
    #[test]
    fn unavailable_corridor_retraces_the_wipe_before_following_the_old_route() {
        let path = [Move::transit([0., 0.], [8., 0.], Role::Gap)];
        let travel = [
            Move::transit([8., 0.], [8., 4.], Role::Travel),
            Move::transit([8., 4.], [5., 4.], Role::Travel),
        ];
        let mut out = vec![];
        let mut budget = 2;
        let lift = append(
            &mut out,
            Source {
                moves: &path,
                start: 0,
                support: None,
            },
            &travel,
            2.,
            Some((
                &Default::default(),
                0,
                Amount {
                    value: 0.,
                    percent: false,
                },
            )),
            &mut budget,
        )
        .unwrap();
        assert_eq!(lift, 1);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].to, [6., 0.]);
        assert_eq!(out[1].to, [8., 0.]);
        assert!(out.windows(2).all(|p| p[0].to == p[1].from));
        assert_eq!(out[3].to, [5., 4.]);
        assert_eq!(budget, 0);
    }
}
