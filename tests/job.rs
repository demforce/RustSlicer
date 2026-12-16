use orca_rust_core::{
    job::{Job, Settings},
    slice::Volume,
};
mod support;
use support::{stock, stock_inner};
const SETTINGS: Settings = Settings {
    volume: Volume {
        x: 100.,
        y: 100.,
        z: 100.,
    },
    position: [10., 10.],
    height: 0.2,
    width: 0.4,
};
#[test]
fn export_uses_exactly_the_preview_destinations_and_is_simulation_only() {
    let job = Job::prepare(&stock(2., true), SETTINGS).unwrap();
    assert_eq!(job.layers().len(), 10);
    assert!((job.layers()[0].z - 0.2).abs() < 1e-8);
    assert!((job.layers()[9].z - 2.).abs() < 1e-8);
    let code = job.simulation_gcode();
    assert!(code.starts_with("; SIMULATION ONLY"));
    assert!(
        !code
            .lines()
            .any(|l| l.starts_with("M104") || l.starts_with("M109") || l.starts_with("G28"))
    );
    let moves = code
        .lines()
        .filter(|l| l.starts_with("G1 X"))
        .collect::<Vec<_>>();
    let preview = job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .collect::<Vec<_>>();
    assert_eq!(moves.len(), preview.len());
    assert!(preview.iter().any(|m| m.extrude));
    for (line, m) in moves.iter().zip(preview) {
        assert!(line.starts_with(&format!("G1 X{:.6} Y{:.6}", m.to[0], m.to[1])));
        assert_eq!(line.contains(" E"), m.extrude);
        if m.extrude {
            let mid = [(m.from[0] + m.to[0]) / 2., (m.from[1] + m.to[1]) / 2.];
            assert!(!(12. ..16.).contains(&mid[0]) || !(12. ..16.).contains(&mid[1]));
        }
    }
}
#[test]
fn invalid_extrusion_width_and_volume_are_errors() {
    assert!(
        Job::prepare(
            &stock(2., false),
            Settings {
                width: 100.,
                ..SETTINGS
            }
        )
        .is_err()
    );
    assert!(
        Job::prepare(
            &stock(2., false),
            Settings {
                position: [95., 0.],
                ..SETTINGS
            }
        )
        .is_err()
    );
    assert!(
        Job::prepare(
            &stock(2., true),
            Settings {
                width: 0.4,
                ..SETTINGS
            }
        )
        .is_ok()
    );
}

#[test]
fn thin_wall_is_diagnosed_instead_of_generating_bad_toolpaths() {
    let result = Job::prepare(&stock_inner(2., Some(0.3)), SETTINGS).unwrap_err();
    assert!(result.contains("troppo sottile"));
}

fn shaped_stock(hole: bool, height: impl Fn(f64, f64) -> f64) -> orca_rust_core::mesh::Mesh {
    let source = stock(2., hole);
    let mut stl = vec![0; 80];
    stl.extend((source.face_count() as u32).to_le_bytes());
    for face in source.triangles() {
        stl.extend([0; 12]);
        for &[x, y, z] in face {
            let top = if z == 0. { 0. } else { height(x, y) };
            for v in [x, y, top - 5.] {
                stl.extend((v as f32).to_le_bytes());
            }
        }
        stl.extend([0; 2]);
    }
    orca_rust_core::mesh::Mesh::from_stl(&stl).unwrap()
}

#[test]
fn non_planar_splits_at_ridge_and_integrates_local_thickness() {
    let roof = |x: f64, y: f64| 2. - (x - y).abs() / 8.;
    let mesh = shaped_stock(false, roof);
    let job = Job::prepare_non_planar(&mesh, SETTINGS).unwrap();
    assert!(job.is_non_planar());
    assert_eq!(job.layers().len(), 10);
    let mut cursor = ([0., 0.], 0.);
    for (i, layer) in job.layers().iter().enumerate() {
        let mut ridge = false;
        for m in &layer.moves {
            assert_eq!(cursor, (m.from, m.from_z));
            cursor = (m.to, m.to_z);
            if !m.extrude {
                assert_eq!(m.thickness, 0.);
                if m.from != m.to {
                    assert_eq!((m.from_z, m.to_z), (layer.z, layer.z));
                }
                continue;
            }
            let mut average = 0.;
            for ([x, y], z) in [(m.from, m.from_z), (m.to, m.to_z)] {
                let step = (roof(x, y) - 0.2) / 9.;
                assert!((z - (0.2 + i as f64 * step)).abs() < 1e-8);
                average += step / 2.;
                ridge |= (x - y).abs() < 1e-8 && (11. ..17.).contains(&x);
            }
            assert!((m.thickness - if i == 0 { 0.2 } else { average }).abs() < 1e-8);
            assert!((m.from[0] - m.from[1]) * (m.to[0] - m.to[1]) >= -1e-8);
        }
        assert!(ridge);
    }
}

#[test]
fn non_planar_export_matches_preview_including_vertical_travel_and_holes() {
    let mesh = shaped_stock(true, |x, _| 2. - x / 8.);
    let job = Job::prepare_non_planar(&mesh, SETTINGS).unwrap();
    let code = job.simulation_gcode();
    assert!(code.starts_with("; SIMULATION ONLY"));
    let mut lines = code.lines().filter(|l| l.starts_with("G1 "));
    for m in job.layers().iter().flat_map(|l| &l.moves) {
        let line = lines.next().unwrap();
        if m.from == m.to {
            assert!(!m.extrude);
            assert_eq!(line, format!("G1 Z{:.6} F600", m.to_z));
            continue;
        }
        assert!(line.starts_with(&format!(
            "G1 X{:.6} Y{:.6} Z{:.6}",
            m.to[0], m.to[1], m.to_z
        )));
        assert_eq!(line.contains(" E"), m.extrude);
        if m.extrude {
            let len = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]);
            let e = len * 0.4 * m.thickness / (std::f64::consts::PI * 0.875_f64.powi(2));
            assert!(line.ends_with(&format!(" E{e:.7} F1200")));
            assert!(
                m.from[0].max(m.to[0]) <= 12.
                    || m.from[0].min(m.to[0]) >= 16.
                    || m.from[1].max(m.to[1]) <= 12.
                    || m.from[1].min(m.to[1]) >= 16.
            );
        }
    }
    assert!(lines.next().is_none());
}

#[test]
fn non_planar_rejects_insufficient_local_height_and_out_of_volume() {
    let mesh = shaped_stock(false, |x, _| if x == 0. { 0.25 } else { 2. });
    assert!(
        Job::prepare_non_planar(&mesh, SETTINGS)
            .unwrap_err()
            .contains("0,02")
    );
    let mut small = SETTINGS;
    small.volume.z = 1.;
    assert!(Job::prepare_non_planar(&stock(2., false), small).is_err());
    assert!(
        !Job::prepare(&stock(2., false), SETTINGS)
            .unwrap()
            .is_non_planar()
    );
}

#[test]
fn bambu_profiles_use_active_tool_and_lift_above_the_roof() {
    use orca_rust_core::machine::BAMBU;
    let a1 = BAMBU[0];
    assert_eq!(a1.name, "A1");
    assert_eq!((a1.volume.x, a1.volume.y, a1.volume.z), (256., 256., 256.));
    assert_eq!(
        (a1.head.nozzle_height, a1.head.radius, a1.head.rod_height),
        (4.76, 73., 25.)
    );
    let s = Settings {
        position: [50., 50.],
        ..SETTINGS
    };
    let mesh = shaped_stock(false, |x, y| 2. - (x - y).abs() / 8.);
    for machine in BAMBU {
        let job = machine.prepare(&mesh, s).unwrap();
        assert_eq!(job.layers().len(), 10);
        let last = job.layers().last().unwrap();
        assert!((last.max_slope_deg - 10.02499).abs() < 0.001);
        assert!(last.z > 2.);
    }
    assert!(
        a1.prepare(&stock(256., false), s)
            .unwrap_err()
            .contains("sollevare")
    );
    let x1 = BAMBU.iter().find(|m| m.name == "X1").unwrap();
    assert!(x1.prepare(&mesh, SETTINGS).unwrap_err().contains("esclusa"));
}

#[test]
fn inclination_uses_both_axes_and_the_more_restrictive_angle() {
    let mesh = shaped_stock(false, |x, y| 2. - (x - y).abs() / 8.);
    let mut machine = orca_rust_core::machine::BAMBU[0];
    machine.head.incidence_deg = 9.;
    assert!(
        machine
            .prepare(&mesh, SETTINGS)
            .unwrap_err()
            .contains("10.02°")
    );
    machine.head.incidence_deg = 20.;
    machine.head.cone_deg = 162.;
    assert_eq!(machine.head.slope_limit(), 9.);
    assert!(
        machine
            .prepare(&mesh, SETTINGS)
            .unwrap_err()
            .contains("9.00°")
    );
    machine.head.cone_deg = f64::NAN;
    assert!(machine.prepare(&mesh, SETTINGS).is_err());
}

#[test]
fn angular_ramp_adds_layers_or_reports_insufficient_thickness() {
    let mut machine = orca_rust_core::machine::BAMBU[0];
    let mesh = shaped_stock(false, |x, _| 2. - x / 8.);
    machine.head.step_deg = 0.75;
    let job = machine.prepare(&mesh, SETTINGS).unwrap();
    assert_eq!(job.layers().len(), 11);
    for pair in job.layers().windows(2) {
        assert!(pair[1].max_slope_deg - pair[0].max_slope_deg <= machine.head.step_deg);
    }
    machine.head.step_deg = 0.5;
    assert!(
        machine
            .prepare(&mesh, SETTINGS)
            .unwrap_err()
            .contains("0,08")
    );
    machine.head.step_deg = 5.;
    let thin = shaped_stock(false, |x, _| 0.39 - x / 800.);
    assert_eq!(machine.prepare(&thin, SETTINGS).unwrap().layers().len(), 3);
}

#[test]
fn timeline_tracks_every_g1_partial_extrusion_and_reverse_seek() {
    use orca_rust_core::{job::simulation::Simulation, machine::BAMBU};
    let mesh = shaped_stock(false, |x, y| 2. - (x - y).abs() / 8.);
    for (machine, mesh) in [(None, stock(2., true)), (Some(BAMBU[0]), mesh)] {
        let sim = Simulation::prepare(&mesh, SETTINGS, machine).unwrap();
        assert!(sim.alerts().is_empty(), "{:?}", sim.alerts().first());
        let code = sim.exportable().unwrap().simulation_gcode();
        let mut xyz = [0_f64; 3];
        let mut seconds = 0.;
        let mut commands = 0;
        for line in code.lines().filter(|l| l.starts_with("G1 ")) {
            let from = xyz;
            let mut feed = 0.;
            for token in line.split_whitespace().skip(1) {
                let value = token[1..].parse::<f64>().unwrap();
                match &token[..1] {
                    "X" => xyz[0] = value,
                    "Y" => xyz[1] = value,
                    "Z" => xyz[2] = value,
                    "F" => feed = value,
                    _ => {}
                }
            }
            seconds += (xyz[0] - from[0])
                .hypot(xyz[1] - from[1])
                .hypot(xyz[2] - from[2])
                * 60.
                / feed;
            let step = &sim.steps()[commands];
            assert!((step.end - seconds).abs() < 0.0001);
            for (to, exported) in step.to.iter().zip(xyz) {
                assert!((to - exported).abs() <= 0.000001);
            }
            assert_eq!(step.thickness > 0., line.contains(" E"));
            commands += 1;
        }
        assert_eq!(commands, sim.steps().len());
        let end = sim.frame(sim.duration());
        assert_eq!(sim.visible(end).count(), commands);
        let i = sim.steps().iter().position(|m| m.thickness > 0.).unwrap();
        let step = &sim.steps()[i];
        let halfway = sim.frame((sim.start_time(i) + step.end) / 2.);
        let (last, from, to) = sim.visible(halfway).last().unwrap();
        assert_eq!(last, i);
        for j in 0..3 {
            assert!((to[j] - (from[j] + step.to[j]) * 0.5).abs() < 1e-8);
        }
        assert_eq!(sim.visible(sim.frame(0.)).count(), 0);
        assert!(
            sim.visible(sim.frame(sim.start_time(i)))
                .all(|(n, _, _)| sim.steps()[n].thickness == 0.)
        );
        assert_eq!(
            sim.frame(sim.start_time(sim.layer_steps(1).start)).step,
            sim.layer_steps(1).start
        );
    }
}

#[test]
fn collision_preview_preserves_block_and_refers_only_to_existing_material() {
    use orca_rust_core::{job::simulation::Simulation, machine::BAMBU};
    let mesh = shaped_stock(false, |x, y| 2. - (x - y).abs() / 8.);
    let mut machine = BAMBU[0];
    machine.head.nozzle_height = 0.65;
    assert!(
        machine
            .prepare(&mesh, SETTINGS)
            .unwrap_err()
            .contains("testina")
    );
    let sim = Simulation::prepare(&mesh, SETTINGS, Some(machine)).unwrap();
    assert!(sim.exportable().is_none());
    assert!(sim.alerts().windows(2).all(|a| a[0].time <= a[1].time));
    let event = sim.alerts().iter().find(|a| a.obstacle.is_some()).unwrap();
    assert!(event.time > 0.);
    for a in sim.alerts() {
        assert!(a.time >= sim.start_time(a.step) && a.time <= sim.steps()[a.step].end);
        if let Some(obstacle) = a.obstacle {
            assert!(obstacle < a.step);
            assert!(sim.steps()[obstacle].thickness > 0.);
            assert!(sim.steps()[obstacle].end <= a.time);
        }
    }
}

#[test]
fn partial_ribbon_ends_at_the_nozzle_and_rests_on_the_previous_layer() {
    use orca_rust_core::{job::simulation::Simulation, machine::BAMBU};
    let mesh = shaped_stock(false, |x, _| 2. - x / 8.);
    let sim = Simulation::prepare(&mesh, SETTINGS, Some(BAMBU[0])).unwrap();
    let i = sim
        .layer_steps(9)
        .find(|&i| sim.steps()[i].thickness > 0.)
        .unwrap();
    let frame = sim.frame(sim.start_time(i) * 0.75 + sim.steps()[i].end * 0.25);
    let [top, bottom] = sim.ribbon(i, sim.from(i), frame.position).unwrap();
    for (axis, coordinate) in frame.position.iter().enumerate() {
        assert!(((top[2][axis] + top[3][axis]) / 2. - coordinate).abs() < 1e-8);
    }
    for j in 0..4 {
        assert!((bottom[j][2] - (0.2 + 8. * (top[j][2] - 0.2) / 9.)).abs() < 1e-8);
    }
    assert!(sim.ribbon(0, sim.from(0), sim.steps()[0].to).is_none());
}

#[test]
fn correction_respects_tolerance_and_validates_rebuilt_paths() {
    use orca_rust_core::machine::BAMBU;
    let mesh = shaped_stock(false, |x, _| 8. - 3. * x / 8.);
    let mut m = BAMBU[0];
    assert!(m.prepare(&mesh, SETTINGS).is_err());
    m.max_drop = 0.05;
    assert!(m.prepare(&mesh, SETTINGS).is_err());
    m.max_drop = 0.12;
    let job = m.prepare(&mesh, SETTINGS).unwrap();
    let report = job.correction().unwrap();
    assert!(report.max_drop > 0.08 && report.max_drop <= m.max_drop);
    assert_eq!(report.flat, 0);
    assert!(job.local_slopes().iter().all(|l| l.angle < l.limit));
    assert!(job.simulation_gcode().contains("SURFACE ADJUSTED"));
    assert!(
        m.prepare(&stock(2., true), SETTINGS)
            .unwrap()
            .correction()
            .is_none()
    );
    m.max_drop = 0.;
    assert!(m.prepare(&mesh, SETTINGS).is_err());
}

#[test]
fn corrective_planar_cap_and_collision_recheck() {
    use orca_rust_core::{job::simulation::Simulation, machine::BAMBU};
    let mut m = BAMBU[0];
    let thin = shaped_stock(false, |x, _| 0.31 - x / 800.);
    assert!(m.prepare(&thin, SETTINGS).is_err());
    m.max_drop = 0.015;
    let job = m.prepare(&thin, SETTINGS).unwrap();
    assert_eq!(job.correction().unwrap().flat, 2);
    assert_eq!(job.layers().len(), 2);
    assert!(job.layers().iter().all(|l| l.max_slope_deg == 0.));
    let ridge = shaped_stock(false, |x, y| 2. - (x - y).abs() / 8.);
    m.head.nozzle_height = 0.65;
    let blocked = Simulation::prepare(&ridge, SETTINGS, Some(m)).unwrap();
    assert!(blocked.exportable().is_none());
    assert!(!blocked.alerts().is_empty());
    m.max_drop = 0.6;
    let corrected = Simulation::prepare(&ridge, SETTINGS, Some(m)).unwrap();
    assert!(corrected.alerts().is_empty());
    assert!(
        corrected
            .exportable()
            .unwrap()
            .correction()
            .unwrap()
            .max_drop
            <= 0.6
    );
}

#[test]
fn one_steep_corner_does_not_change_the_opposite_face() {
    let mesh = shaped_stock(false, |x, y| if x == 8. && y == 0. { 11.1 } else { 9. });
    let mut m = orca_rust_core::machine::BAMBU[0];
    m.max_drop = 0.1;
    let job = m.prepare(&mesh, SETTINGS).unwrap();
    let report = job.correction().unwrap();
    assert_eq!(report.faces, 1);
    assert_eq!(report.flat, 0);
    assert!(report.max_drop < 0.05);
    let unchanged = job.local_slopes().iter().find(|l| l.angle == 0.).unwrap();
    assert_eq!(unchanged.center[2], 9.);
}

#[test]
fn component_stl_bounds_are_relative_to_tip_and_failure_is_atomic() {
    let mut h = orca_rust_core::machine::BAMBU[0].head;
    h.offset = [1., -2.];
    let mut stl = vec![0; 80];
    let cube = stock(2., false);
    stl.extend((cube.face_count() as u32).to_le_bytes());
    for face in cube.triangles() {
        stl.extend([0; 12]);
        for &[x, y, z] in face {
            for n in [x + 26., y, z + 12.] {
                stl.extend((n as f32).to_le_bytes());
            }
        }
        stl.extend([0; 2]);
    }
    let mesh = orca_rust_core::mesh::Mesh::from_stl(&stl).unwrap();
    h.fit_component(4, &mesh).unwrap();
    assert_eq!(h.parts()[4].min, [26., 0., 12.]);
    let saved = h;
    assert!(h.fit_component(4, &cube).is_err());
    assert_eq!(saved, h);
}

const A1_CONFIG: &str = include_str!("support/a1-config.txt");

#[test]
fn a1_planar_thermal_retraction_and_raster_regression() {
    let job = Job::prepare(&stock(2., false), SETTINGS).unwrap();
    let code = job.a1_planar_body(A1_CONFIG).unwrap();
    assert!(code.contains("G21\nG90\nM83\nM190 S65\nM109 S220\n"));
    assert!(code.contains("M140 S65\nM104 S220\nM106 S204"));
    assert_eq!(code.matches("; CHANGE_LAYER").count(), 10);
    assert_eq!(code.matches("G1 E-0.8 F1800").count(), 11);
    assert_eq!(code.matches("G1 E0.8 F1800").count(), 10);
    assert!(code.contains("G1 Z0.600000 F600\nG1 X10.200000 Y10.200000 F30000\nG1 Z0.200000 F600"));
    assert!(code.ends_with("G1 E-0.8 F1800\nM106 S0\n"));
    assert!(job.simulation_gcode().starts_with("; SIMULATION ONLY"));
}

#[test]
fn a1_planar_rejects_nonplanar_bad_config_and_partial_final_layer() {
    let mesh = stock(2., false);
    let job = Job::prepare(&mesh, SETTINGS).unwrap();
    for config in [
        String::new(),
        A1_CONFIG.replace("A1 0.4 nozzle", "A1 mini 0.4 nozzle"),
        A1_CONFIG.replace("nozzle_temperature = 220", "nozzle_temperature = 300"),
        A1_CONFIG.replace("filament_flow_ratio = 0.98", "filament_flow_ratio = NaN"),
    ] {
        assert!(job.a1_planar_body(&config).is_err());
    }
    for job in [
        Job::prepare_non_planar(&mesh, SETTINGS).unwrap(),
        Job::prepare(&stock(1.95, false), SETTINGS).unwrap(),
    ] {
        assert!(job.a1_planar_body(A1_CONFIG).is_err());
    }
}

#[test]
fn a1_caps_flow_even_below_cooling_minimum_and_preserves_hole() {
    let job = Job::prepare(&stock(2., true), SETTINGS).unwrap();
    let config = A1_CONFIG.replace(
        "filament_max_volumetric_speed = 21",
        "filament_max_volumetric_speed = 1",
    );
    let code = job.a1_planar_body(&config).unwrap();
    let mut last = [0_f64; 2];
    let mut e = 0.;
    for line in code.lines().filter(|s| s.starts_with("G1 X")) {
        let v: Vec<f64> = line
            .split_whitespace()
            .skip(1)
            .map(|w| w[1..].parse().unwrap())
            .collect();
        if v.len() == 4 {
            let d = (last[0] - v[0]).hypot(last[1] - v[1]);
            assert!(v[2] * std::f64::consts::PI * 0.875_f64.powi(2) * v[3] / (60. * d) <= 1.);
            assert!(
                !(12.0..16.0).contains(&((last[0] + v[0]) / 2.))
                    || !(12.0..16.0).contains(&((last[1] + v[1]) / 2.))
            );
            e += v[2];
        }
        last = [v[0], v[1]];
    }
    assert!((e * std::f64::consts::PI * 0.875_f64.powi(2) - 94.08).abs() < 1e-4);
}

#[cfg(local_a1)]
#[test]
fn cad_adapts_layers_preserving_surface_and_export_guard() {
    use orca_rust_core::{job::simulation::Simulation, machine::BAMBU, mesh::Mesh};
    let mut m = BAMBU[0].with_cad(true).unwrap();
    let mesh = Mesh::from_stl(include_bytes!("../samples/ridge.stl")).unwrap();
    let sim = Simulation::prepare(&mesh, SETTINGS, Some(m)).unwrap();
    let plan = sim.cad_layers().unwrap();
    assert_eq!(plan.nominal, 10);
    assert!(plan.minimum >= 0.08 && plan.maximum <= 0.28);
    assert!(sim.layer_count() < plan.nominal);
    assert!(sim.alerts().is_empty(), "{:?}", sim.alerts().first());
    let job = sim.exportable().unwrap();
    assert!(job.simulation_gcode().contains("A1 LOCAL CAD"));
    assert!(job.correction().is_none());
    assert_eq!(job.layers()[0].max_slope_deg, 0.);
    for pair in job.layers().windows(2) {
        assert!(pair[1].max_slope_deg - pair[0].max_slope_deg <= m.head.step_deg);
    }
    for line in job
        .layers()
        .last()
        .unwrap()
        .moves
        .iter()
        .filter(|l| l.extrude)
    {
        assert!((line.to_z - (2. - (line.to[0] - line.to[1]).abs() / 8.)).abs() < 1e-7);
    }
    m.head.step_deg = 0.1;
    assert!(m.prepare(&mesh, SETTINGS).is_err());
    m.max_drop = 0.001;
    assert!(m.prepare(&mesh, SETTINGS).is_err());
}

#[cfg(local_a1)]
#[test]
fn cad_rechecks_bounded_correction_when_no_step_count_fits() {
    let mesh = shaped_stock(false, |x, _| 0.6 + x / 8.);
    let mut m = orca_rust_core::machine::BAMBU[0].with_cad(true).unwrap();
    let mut settings = SETTINGS;
    settings.height = 0.24;
    assert!(m.prepare(&mesh, settings).is_err());
    m.max_drop = 0.05;
    assert!(m.prepare(&mesh, settings).is_err());
    m.max_drop = 0.3;
    let job = m.prepare(&mesh, settings).unwrap();
    assert!(
        job.correction()
            .is_some_and(|c| c.max_drop > 0.2 && c.max_drop <= 0.3)
    );
    assert!(
        job.cad_layers()
            .is_some_and(|p| p.minimum >= 0.08 && p.maximum <= 0.28000001)
    );
}
