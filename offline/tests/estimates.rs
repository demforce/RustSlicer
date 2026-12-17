mod support;
use orca_rust_core::{
    job::{Job, WallMode},
    profile::Profile,
};

#[test]
fn material_matches_export_and_layer_totals() {
    for gap in [0.3, 2.] {
        let mesh = support::stock_inner(2.07, Some(gap));
        let mut p = Profile::default();
        p.process.wall_mode = WallMode::Variable;
        let job = Job::prepare_with_profile(&mesh, &p, [10., 20.]).unwrap();
        let stats = job.estimate();
        let t = stats.total;
        assert_eq!(stats.layers.len(), job.layers().len());
        assert_eq!(
            stats.layers.iter().map(|l| l.motion_seconds).sum::<f64>(),
            t.motion_seconds
        );
        assert_eq!(
            stats.layers.iter().map(|l| l.filament_mm).sum::<f64>(),
            t.filament_mm
        );
        assert_eq!(
            stats.layers.iter().map(|l| l.weight_g).sum::<f64>(),
            t.weight_g
        );
        let code = job.simulation_gcode();
        let e: Vec<f64> = code
            .split_whitespace()
            .filter_map(|s| s.strip_prefix('E')?.parse().ok())
            .collect();
        assert!((e.iter().sum::<f64>() - t.filament_mm).abs() <= 5.01e-8 * e.len() as f64);
        assert!((t.weight_g - t.volume_mm3 * 1.24 / 1000.).abs() < 1e-10);
        assert_eq!(t.cost_eur(0.), 0.);
        assert!((t.cost_eur(20.) - t.weight_g * 0.02).abs() < 1e-10);
        let travel: f64 = job
            .layers()
            .iter()
            .flat_map(|l| &l.moves)
            .filter(|m| !m.extrude)
            .map(|m| m.length())
            .sum();
        assert!((travel - t.travel_mm).abs() < 1e-8 && travel > 20.);
        assert!(t.motion_seconds > travel / p.process.travel_mm_s);
    }
}

#[test]
fn estimation_settings_affect_statistics_only() {
    let mesh = support::stock(2., false);
    let mut p = Profile::default();
    let run = |p: &Profile| Job::prepare_with_profile(&mesh, p, [0., 0.]).unwrap();
    let before = run(&p);
    p.estimation.density_g_cm3 *= 2.;
    p.estimation.extrusion_accel_mm_s2 /= 10.;
    p.estimation.junction_deviation_mm = 0.;
    let after = run(&p);
    assert_eq!(after.simulation_gcode(), before.simulation_gcode());
    assert_eq!(
        after.estimate().total.weight_g,
        before.estimate().total.weight_g * 2.
    );
    assert!(after.estimate().total.motion_seconds > before.estimate().total.motion_seconds);
    let json = p.to_json().unwrap();
    assert!(!json.contains("price"));
    assert_eq!(Profile::from_json(&json).unwrap(), p);
}
