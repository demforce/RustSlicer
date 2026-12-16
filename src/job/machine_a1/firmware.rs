//! Only emit the three offline-rendered branches of the pinned BBL preset.
//! These are conditional firmware operations, never simulated as model moves.
use super::{Motion, Profile, Timed, decimal};

pub(super) const BEGIN: &str = "; ORCA_SERVICE_BEGIN";
pub(super) const END: &str = "; ORCA_SERVICE_END";

pub(super) fn service(layer: usize, bbox: [f64; 4], pos: [f64; 3]) -> String {
    let [x, y, z] = pos;
    let cy = decimal((bbox[1] + bbox[3]) / 2.);
    let template = match layer {
        0 | 1 => include_str!("../../../profiles/a1/early.txt"),
        2 => include_str!("../../../profiles/a1/third.txt"),
        _ => include_str!("../../../profiles/a1/late.txt"),
    };
    let mut body = template.replace("@CY@", &cy).replace("@LIFT@", &decimal(z));
    // BBL's !in_head_wrap_detect_zone branch. Use the complete
    // footprint, including line radius, for the occupancy check.
    if bbox[2] >= 226. && bbox[3] >= 224. {
        let start = body.find("M622.1 S0\n").expect("BBL mass check");
        let end = start + body[start..].find("M623\n").expect("BBL end") + 5;
        body.replace_range(start..end, "");
    }
    // A branch can leave the head at the purge station or at Z2.
    // Rejoin above the work before any descent, even if the branch was skipped.
    format!(
        "{BEGIN}\n; SKIPPABLE_START\n{body}; SKIPPABLE_END\nG90\nM83\nM204 S1500\nG1 Z{z:.6} F600\nG1 X{x:.6} Y{y:.6} F6000\n{END}\n"
    )
}

pub(super) struct Events {
    pub service_at: usize,
    pub fan: String,
}
impl Events {
    pub fn plan(moves: &[Timed], p: &Profile) -> Result<Vec<Self>, String> {
        let mut events = vec![];
        let mut start = 0;
        for layer in moves.chunk_by(|a, b| a.line.layer == b.line.layer) {
            let mut lifts = layer.windows(2).enumerate().filter(|(_, pair)| {
                pair[0].line.motion == Motion::Retract
                    && pair[1].line.motion == Motion::Travel
                    && pair[1].line.to[2] > pair[1].line.from[2]
            });
            let first = lifts.next().ok_or("Sollevamento di servizio A1 assente.")?;
            // Prefer a retracted break after the first contour. A single
            // continuous contour uses its entry lift.
            let (index, _) = lifts.find(|(i, _)| i + 2 < layer.len()).unwrap_or(first);
            let seconds = layer.iter().map(Timed::seconds).sum();
            events.push(Self {
                service_at: start + index + 1,
                fan: p.fan_speed(events.len(), seconds),
            });
            start += layer.len();
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occupied_head_wrap_zone_keeps_only_the_outer_conditions() {
        let occupied = service(3, [224., 220., 236., 232.], [226., 222., 1.2]);
        assert!(!occupied.contains("G39.3 S1"));
        assert!(occupied.contains("G1 X0 Y226 F18000"));
        assert_eq!(occupied.lines().filter(|l| *l == "M623").count(), 3);
        assert!(!occupied.contains('@'));
    }
}
