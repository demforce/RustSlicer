#[allow(dead_code)]
mod support;
use orca_rust_core::{
    job::{Job, Process, Role, Settings},
    profile::{Motion, Profile},
    slice::Volume,
    walls::WallSettings,
};
use serde_json::{Value, json};

fn config(extra: Value) -> Result<(Settings, Process, WallSettings, Motion), String> {
    let mut data: Value = serde_json::from_str(include_str!("../examples/contour.json")).unwrap();
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let mut s = Settings {
        volume: Volume {
            x: 100.,
            y: 100.,
            z: 100.,
        },
        position: [10., 10.],
        height: 0.2,
        width: 0.4,
    };
    let (mut p, mut w) = (Process::default(), WallSettings::default());
    let (m, ignored) = Profile::from_json(&data.to_string())?.apply(&mut s, &mut p, &mut w)?;
    assert!(ignored.is_empty(), "{ignored:?}");
    Ok((s, p, w, m))
}

fn roof(base: f64, slope: f64, offset: f64) -> orca_rust_core::mesh::Mesh {
    let mut faces = support::stock(base, false).triangles().to_vec();
    for p in faces.iter_mut().flatten() {
        if p[2] > 0. {
            p[2] += slope * p[0];
        }
        p[2] += offset;
    }
    support::from_faces(faces)
}

fn job(base: f64, slope: f64, extra: Value) -> Job {
    let (s, p, w, m) = config(extra).unwrap();
    Job::prepare_profile(&roof(base, slope, 0.), s, p, w, m).unwrap()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.00001, "{a} versus {b}");
}

#[test]
fn profile_defaults_validation_and_off_switch() {
    let c = Motion::default().surface.contour;
    assert!(!c.enabled && !c.fixed_direction);
    assert_eq!((c.minimum, c.wall_angle), (0.05, 35.));
    for invalid in [
        json!({"zaa_min_z":-0.1}),
        json!({"zaa_min_z":0.21}),
        json!({"zaa_minimize_perimeter_height":91}),
        json!({"zaa_dont_alternate_fill_direction":"oops"}),
    ] {
        assert!(config(invalid).is_err());
    }
    let off = job(1., 0.1, json!({"zaa_enabled":0}));
    let other = job(
        1.,
        0.1,
        json!({"zaa_enabled":0,"zaa_min_z":0.19,
        "zaa_minimize_perimeter_height":1,"zaa_dont_alternate_fill_direction":0}),
    );
    assert_eq!(off.simulation_gcode(), other.simulation_gcode());
    assert!(
        off.layers()
            .iter()
            .all(|l| l.moves.iter().all(|m| !m.contoured()))
    );
}

#[test]
fn inclined_skin_and_wall_follow_the_nearest_surface_after_translation() {
    let (s, p, w, m) = config(json!({"z_offset":0.25})).unwrap();
    let part = Job::prepare_profile(&roof(1., 0.1, -3.), s, p, w, m).unwrap();
    let layers = part.layers();
    assert_eq!(layers.len(), 9);
    assert!(layers[0].moves.iter().all(|m| !m.contoured()));
    let left = layers[5]
        .moves
        .iter()
        .find(|m| m.role == Role::OuterWall && (m.from[1] - m.to[1]).abs() > 6. && m.from[0] < 14.)
        .unwrap();
    close(left.from[0], 10.7);
    close(layers[5].z + f64::from(left.contour[1]), 1.07);
    assert_eq!(layers[5].moves.iter().filter(|m| m.seam).count(), 1);
    assert!(
        layers[4]
            .moves
            .iter()
            .any(|m| m.role == Role::Top && m.contour[1] > 0.)
    );
    assert!(
        layers
            .iter()
            .flat_map(|l| l.moves.iter())
            .all(|m| match m.role {
                Role::OuterWall | Role::InnerWall =>
                    m.contour.iter().all(|&d| (-0.15001..=0.).contains(&d)),
                Role::Top => m.contour.iter().all(|&d| (-0.15001..=0.05001).contains(&d)),
                _ => !m.contoured(),
            })
    );
    assert!(part.simulation_gcode().contains("Z1.3200"));
}

#[test]
fn a_steep_wall_takes_the_nozzle_radius_into_account_only_above_the_threshold() {
    let lowest = |angle: u8| {
        let part = job(
            1.,
            0.75,
            json!({"zaa_minimize_perimeter_height":angle,"top_shell_layers":0}),
        );
        part.layers()[6]
            .moves
            .iter()
            .filter(|m| m.role == Role::OuterWall)
            .flat_map(|m| m.contour)
            .map(f64::from)
            .reduce(f64::min)
            .unwrap()
    };
    close(lowest(0), 0.);
    close(lowest(60), 0.);
    close(lowest(35), -0.12);
}

#[test]
fn distance_extrusion_and_export_share_the_same_three_dimensional_segments() {
    let part = job(1., 0.1, json!({"use_relative_e_distances":1}));
    let (mut length, mut projected, mut volume) = (0., 0., 0.);
    for layer in part.layers() {
        for m in layer.moves.iter().filter(|m| m.extrude) {
            let xy = (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]);
            let segment = xy.hypot(f64::from(m.contour[1]) - f64::from(m.contour[0]));
            if m.role == Role::OuterWall {
                length += segment;
                projected += xy;
            }
            let pitch = m.width - layer.thickness * (1. - std::f64::consts::FRAC_PI_4);
            volume += segment * pitch * (layer.thickness + f64::from(m.contour[1]));
        }
    }
    assert!(length > projected + 0.01);
    close(length, part.distance(Role::OuterWall));
    let usage = part.usage();
    close(usage.volume_cm3 * 1000., volume);
    let code = part.simulation_gcode();
    let total: f64 = code
        .lines()
        .filter(|l| l.starts_with("G1 X"))
        .flat_map(str::split_whitespace)
        .filter_map(|word| word.strip_prefix('E')?.parse::<f64>().ok())
        .sum();
    assert!((usage.length - total).abs() < 0.0001);
    assert_eq!(usage.length, part.usage().length);
}

#[test]
fn flat_caps_scale_flow_at_both_sides_of_the_nominal_height_but_not_for_ironing() {
    let mut totals = Vec::new();
    for h in [1.94, 2., 2.04] {
        let j = job(
            h,
            0.,
            json!({"ironing_type":"top","ironing_spacing":0.15,"use_relative_e_distances":1}),
        );
        assert_eq!(j.layers().len(), 10);
        let last = &j.layers()[9];
        for m in last.moves.iter().filter(|m| m.extrude) {
            let target = if m.role == Role::OuterWall {
                h.min(2.)
            } else {
                h
            };
            close(last.z + f64::from(m.contour[1]), target);
        }
        let code = j.simulation_gcode();
        let sum = |role: &str| -> f64 {
            code.rsplit_once(role)
                .unwrap()
                .1
                .split(";TYPE:")
                .next()
                .unwrap()
                .lines()
                .filter(|l| l.starts_with("G1 X"))
                .flat_map(str::split_whitespace)
                .filter_map(|word| word.strip_prefix('E')?.parse::<f64>().ok())
                .sum()
        };
        totals.push((sum(";TYPE:Top surface"), sum(";TYPE:Ironing")));
    }
    close(totals[0].0 / totals[1].0, 0.7);
    close(totals[2].0 / totals[1].0, 1.2);
    close(totals[0].1, totals[2].1);
    assert!(totals[1].1 > 0.);
}

#[test]
fn fixed_direction_removes_alternation_but_keeps_an_explicit_angle() {
    for (fixed, angle, along_x) in [(0, 0, false), (1, 0, true), (1, 90, false)] {
        let part = job(
            2.,
            0.,
            json!({"zaa_dont_alternate_fill_direction":fixed,"solid_infill_direction":angle}),
        );
        let last = part.layers().last().unwrap();
        let m = last
            .moves
            .iter()
            .find(|m| m.role == Role::Top && (m.from[0] - m.to[0]).hypot(m.from[1] - m.to[1]) > 5.)
            .unwrap();
        assert_eq!((m.from[0] - m.to[0]).abs() > 5., along_x);
    }
}

#[test]
fn tapered_tip_ends_at_the_last_printable_wall_and_reports_a_warning() {
    for (mode, n) in [("classic", 43), ("arachne", 44)] {
        let part = job(1., 1., json!({"wall_generator":mode}));
        assert_eq!(part.layers().len(), n);
        assert!(part.warning().is_some());
        if mode == "classic" {
            let tip = part
                .layers()
                .last()
                .unwrap()
                .moves
                .iter()
                .find(|m| m.role == Role::OuterWall)
                .unwrap();
            close(tip.width, 0.360721);
        }
    }
}

#[test]
fn shared_xy_roofs_follow_the_first_hit_and_leave_solid_infill_planar() {
    // Two separate plates with an air gap between them would create empty
    // layers. Add an independent post to carry the intervening sections.
    let mut faces = Vec::new();
    for (x, z, h) in [(0., 0., 1.94), (0., 2.05, 0.95), (12., 0., 3.)] {
        faces.extend(
            support::stock(h, false)
                .triangles()
                .iter()
                .map(|tri| tri.map(|[u, v, w]| [u + x, v, w + z])),
        );
    }
    let (s, p, w, m) = config(json!({"top_shell_layers":2})).unwrap();
    let part = Job::prepare_profile(&support::from_faces(faces), s, p, w, m).unwrap();
    let layer = &part.layers()[9];
    let mut found = false;
    for movement in layer.moves.iter().filter(|m| m.extrude) {
        if movement.to[0] < 20. && movement.role == Role::Top {
            close(layer.z + f64::from(movement.contour[1]), 1.94);
            found = true;
        } else if movement.to[0] > 20. {
            assert!(!movement.contoured());
        }
    }
    assert!(found);
    assert!(part.distance(Role::Solid) > 0.);
    assert!(
        part.layers()
            .iter()
            .flat_map(|l| l.moves.iter())
            .filter(|m| m.role == Role::Solid)
            .all(|m| !m.contoured())
    );
}

#[test]
fn raft_and_first_model_layer_stay_flat_while_the_roof_moves_with_the_part() {
    let part = job(
        1.,
        0.1,
        json!({"raft_layers":2,"raft_contact_distance":0.2}),
    );
    let layers = part.layers();
    assert!(layers.len() > 9);
    let first = layers.len() - 9;
    assert!(
        layers[..=first]
            .iter()
            .flat_map(|l| l.moves.iter())
            .all(|m| !m.contoured())
    );
    let left = layers[first + 5]
        .moves
        .iter()
        .find(|m| m.role == Role::OuterWall && m.to[0] < 11. && (m.from[1] - m.to[1]).abs() > 6.)
        .unwrap();
    close(f64::from(left.contour[1]), -0.13);
}

#[test]
fn scarf_and_vase_have_only_one_z_ramp() {
    let vase = job(2., 0., json!({"spiral_mode":1,"bottom_shell_layers":2}));
    assert!(
        vase.layers()
            .iter()
            .flat_map(|l| l.moves.iter())
            .any(|m| m.spiral.is_some())
    );
    assert!(
        vase.layers()
            .iter()
            .flat_map(|l| l.moves.iter())
            .all(|m| !m.contoured())
    );
    let scarf = job(
        1.94,
        0.,
        json!({"seam_slope_type":"external","seam_slope_min_length":6,
        "seam_slope_steps":6,"seam_slope_start_height":"20%"}),
    );
    let last = scarf.layers().last().unwrap();
    assert!(last.moves.iter().any(|m| m.scarf.is_some()));
    assert!(
        last.moves
            .iter()
            .any(|m| m.role == Role::Top && m.contoured())
    );
    assert!(
        last.moves
            .iter()
            .filter(|m| m.scarf.is_some())
            .all(|m| !m.contoured())
    );
}
