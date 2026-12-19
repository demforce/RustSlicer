//! One printable instance owns the model, raft and supports. A disconnected
//! shell or a seam modifier is never a separate cancellation target.
use crate::{dynamics::Flavor, mesh::Mesh, profile::Motion};
use geo::{Coord, Polygon, Simplify};
use std::fmt::Write;

#[derive(Debug, Default)]
pub(crate) struct Labels {
    pub(super) header: String,
    pub(super) comment: String,
    pub(super) start: String,
    pub(super) stop_comment: String,
    pub(super) end: String,
}

impl Labels {
    pub(crate) fn new(
        mesh: &Mesh,
        offset: [f64; 2],
        motion: &Motion,
        index: usize,
    ) -> Option<Self> {
        let options = motion.gcode;
        let flavor = motion.dynamics.flavor;
        let exclude = options.exclude_object && flavor != Flavor::Repetier;
        if !options.label_objects && !exclude {
            return None;
        }
        let name = mesh.object_name();
        let mut labels = Labels::default();
        if options.label_objects {
            labels.comment = format!("; printing object {name} id:{index} copy 0\n");
            labels.stop_comment = format!("; stop printing object {name} id:{index} copy 0\n");
        }
        if exclude {
            let id = instance_name(name, index);
            match flavor {
                Flavor::Klipper => {
                    let center = mesh.xy_bounds(offset).center();
                    let header = &mut labels.header;
                    write!(
                        header,
                        "EXCLUDE_OBJECT_DEFINE NAME={id} CENTER={},{} POLYGON=[",
                        number(center.x),
                        number(center.y)
                    )
                    .unwrap();
                    for (i, p) in outline(mesh, offset, options.exclude_tolerance)
                        .iter()
                        .enumerate()
                    {
                        if i > 0 {
                            header.push(',');
                        }
                        write!(header, "[{},{}]", number(p.x), number(p.y)).unwrap();
                    }
                    header.push_str("]\n");
                    labels.start = format!("EXCLUDE_OBJECT_START NAME={id}\n");
                    writeln!(labels.end, "EXCLUDE_OBJECT_END NAME={id}").unwrap();
                }
                Flavor::Marlin | Flavor::Marlin2 | Flavor::RepRapFirmware => {
                    labels.header = if flavor == Flavor::RepRapFirmware {
                        format!("M486 S{index} A\"{id}\"\nM486 S-1\n")
                    } else {
                        format!("M486 S{index}\nM486 A{id}\nM486 S-1\n")
                    };
                    labels.start = format!("M486 S{index}\n");
                    labels.end.push_str("M486 S-1\n");
                }
                Flavor::Repetier => unreachable!(),
            }
        }
        Some(labels)
    }
}

fn instance_name(name: &str, index: usize) -> String {
    let mut tag = String::new();
    let mut delimiter = false;
    for c in name.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
            if delimiter && !tag.is_empty() {
                tag.push('_');
            }
            tag.push(c);
            delimiter = false;
        } else {
            delimiter = true;
        }
    }
    let stem = tag.trim_matches('_');
    if stem.is_empty() {
        format!("id_{index}_copy_0")
    } else {
        format!("{stem}_id_{index}_copy_0")
    }
}

fn number(value: f64) -> String {
    // Keep six decimal places of precision regardless of the plate origin.
    let v = (value * 1e6).round() / 1e6;
    if v == 0. { "0".into() } else { v.to_string() }
}

fn outline(mesh: &Mesh, [dx, dy]: [f64; 2], tolerance: f64) -> Vec<Coord> {
    let mut hull = mesh.projected_hull([dx, dy]);
    // Use the same anchor for the closed Douglas-Peucker pass after any
    // permutation of the source triangles.
    hull.pop();
    let first = hull
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)))
        .unwrap()
        .0;
    hull.rotate_left(first);
    hull.push(hull[0]);
    if tolerance == 0. {
        return hull;
    }
    Polygon::new(hull.into(), vec![])
        .simplify(tolerance)
        .into_inner()
        .0
        .0
}
