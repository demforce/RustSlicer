#[path = "support/polygons.rs"]
mod polygons;
use geo::{Contains, Line, LineString, Polygon};
use orca_rust_core::{
    job::{Job, Move, Settings},
    mesh::Mesh,
    slice::Volume,
};
use polygons::{Prism, models, stl};

const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 220.,
        y: 220.,
        z: 250.,
    },
    position: [0., 0.],
    height: 0.2,
    width: 0.4,
};

fn check_perimeters(moves: &[Move], material: &[Polygon]) {
    let count = material
        .iter()
        .map(|p| 1 + p.interiors().len())
        .sum::<usize>();
    let mut runs = moves.split(|m| !m.extrude).filter(|r| !r.is_empty());
    for _ in 0..count {
        let wall = runs.next().unwrap();
        assert!(wall.len() >= 3);
        assert_eq!(wall[0].from, wall.last().unwrap().to);
    }
    let mut rows = vec![Vec::new(); material.len()];
    for span in runs {
        let [m] = span else {
            panic!("expected a single infill span")
        };
        assert_eq!(m.from[1], m.to[1]);
        assert!(m.from[0] < m.to[0]);
        let part = material
            .iter()
            .position(|p| p.contains(&geo::Point::from(m.from)))
            .unwrap();
        rows[part].push(m.from[1]);
    }
    for ys in rows {
        assert!(ys.len() > 1);
        assert!(
            ys.windows(2)
                .all(|pair| (0.0..=SETTINGS.width + 1e-6).contains(&(pair[1] - pair[0])))
        );
    }
}

#[test]
fn polygon_paths_stay_in_material_and_match_export() {
    for (name, parts) in models() {
        let mesh = Mesh::from_stl(&stl(&parts)).unwrap();
        let job = Job::prepare(&mesh, SETTINGS).unwrap_or_else(|e| panic!("{name}: {e}"));
        let material: Vec<_> = parts
            .iter()
            .map(|p| {
                Polygon::new(
                    LineString::from(p.outer.clone()),
                    if p.hole.is_empty() {
                        vec![]
                    } else {
                        vec![LineString::from(p.hole.clone())]
                    },
                )
            })
            .collect();
        assert_eq!(job.layers().len(), 10, "{name}");
        let code = job.simulation_gcode();
        assert_eq!(
            code,
            Job::prepare(&mesh, SETTINGS).unwrap().simulation_gcode()
        );
        let mut lines = code.lines().filter(|s| s.starts_with("G1 X"));
        let mut last = [0., 0.];
        for layer in job.layers() {
            check_perimeters(&layer.moves, &material);
            let mut diagonal = false;
            for m in &layer.moves {
                assert_eq!(m.from, last);
                last = m.to;
                assert!(m.to.iter().all(|v| (0.0..=220.).contains(v)));
                let line = lines.next().unwrap();
                assert!(line.starts_with(&format!("G1 X{:.6} Y{:.6} ", m.to[0], m.to[1])));
                assert_eq!(line.contains(" E"), m.extrude);
                if m.extrude {
                    let segment = Line::new(m.from, m.to);
                    assert!(
                        material.iter().any(|p| p.contains(&segment)),
                        "{name}: {m:?} crosses a boundary"
                    );
                    diagonal |= m.from[0] != m.to[0] && m.from[1] != m.to[1];
                }
            }
            assert!(diagonal || name == "elbow");
        }
        assert!(lines.next().is_none());
    }
}

#[test]
fn rejects_thin_polygon_ring() {
    let outer = vec![[10., 16.], [16., 10.], [22., 16.], [16., 22.]];
    let hole = vec![[10.3, 16.], [16., 10.3], [21.7, 16.], [16., 21.7]];
    let mesh = Mesh::from_stl(&stl(&[Prism { outer, hole }])).unwrap();
    assert!(
        Job::prepare(&mesh, SETTINGS)
            .unwrap_err()
            .contains("troppo sottile")
    );
}

#[test]
fn diamond_inset_is_perpendicular_to_the_edge_after_translation() {
    let (_, parts) = models()
        .into_iter()
        .find(|(name, _)| *name == "diamond")
        .unwrap();
    let mesh = Mesh::from_stl(&stl(&parts)).unwrap();
    let job = Job::prepare(
        &mesh,
        Settings {
            position: [15., 20.],
            width: 0.6,
            ..SETTINGS
        },
    )
    .unwrap();
    let wall = &job.layers()[0].moves[1..=4];
    for m in wall {
        let [x, y] = m.to;
        let clearance = (6. - (x - 31.).abs() - (y - 36.).abs()) / std::f64::consts::SQRT_2;
        assert!((clearance - 0.3).abs() < 1e-5);
    }
}

use orca_rust_core::{job::MoveRole, profile::Profile};

#[test]
fn stepped_surfaces_are_solid_only_over_the_exposed_area() {
    let mut profile = Profile::default();
    profile.process.bottom_solid_layers = 2;
    for recess in [false, true] {
        for inverted in [false, true] {
            let mesh = Mesh::from_stl(&polygons::terrace(recess, inverted)).unwrap();
            let job = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
            assert_eq!(job.layers().len(), 24);
            let skins = if inverted { 12..14 } else { 9..12 };
            for (i, layer) in job.layers().iter().enumerate() {
                let mut solid = false;
                let mut sparse = false;
                for m in &layer.moves {
                    match m.role {
                        MoveRole::SolidInfill => solid = true,
                        MoveRole::SparseInfill => sparse = true,
                        _ => continue,
                    }
                    if skins.contains(&i) {
                        let inside = (0..2).all(|k| {
                            (16. - 1e-5..=28. + 1e-5).contains(&m.from[k])
                                && (16. - 1e-5..=28. + 1e-5).contains(&m.to[k])
                        });
                        assert_eq!(inside, (m.role == MoveRole::SolidInfill) == recess);
                    }
                }
                assert_eq!(
                    solid,
                    !(2..21).contains(&i) || skins.contains(&i),
                    "layer {i}"
                );
                assert_eq!(sparse, (2..21).contains(&i), "layer {i}");
            }
        }
    }
}

#[test]
fn two_walls_and_clipped_rasters_stay_in_each_polygon() {
    for (name, parts) in models() {
        let mesh = Mesh::from_stl(&stl(&parts)).unwrap();
        let profile = Profile::default();
        let job = Job::prepare_with_profile(&mesh, &profile, [0., 0.]).unwrap();
        assert!(job.warnings().is_empty(), "{name}");
        let material: Vec<_> = parts
            .iter()
            .map(|p| {
                Polygon::new(
                    LineString::from(p.outer.clone()),
                    if p.hole.is_empty() {
                        vec![]
                    } else {
                        vec![LineString::from(p.hole.clone())]
                    },
                )
            })
            .collect();
        let rings = material
            .iter()
            .map(|p| 1 + p.interiors().len())
            .sum::<usize>();
        for layer in job.layers() {
            for role in [MoveRole::OuterWall, MoveRole::InnerWall] {
                let runs: Vec<_> = layer
                    .moves
                    .split(|m| m.role != role)
                    .filter(|r| !r.is_empty())
                    .collect();
                assert_eq!(runs.len(), rings, "{name}");
                for run in runs {
                    assert_eq!(run[0].from, run.last().unwrap().to);
                }
            }
            for m in layer.moves.iter().filter(|m| m.extrude) {
                let segment = Line::new(m.from, m.to);
                assert!(
                    material.iter().any(|p| p.contains(&segment)),
                    "{name}: {m:?}"
                );
            }
        }
    }
}
