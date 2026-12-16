mod support;
use orca_rust_core::{
    geometry::{self as geo, Path, Shapes},
    infill::Pattern,
    job::{Engine, Job, Progress, Role},
    mesh::Mesh,
    profile::{Machine, Printer, Profile},
};
use std::sync::Arc;
use support::{stock, stock_inner};
fn coupon() -> Mesh {
    Mesh::from_stl(include_bytes!("../calibration/A1-40x24x4.stl")).unwrap()
}
fn slice(mesh: &Mesh, profile: Profile) -> Job {
    let mut s = profile.settings();
    s.position = mesh.centered_offset([s.volume.x, s.volume.y]);
    Job::with_profile(mesh, s, profile).unwrap()
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> Path {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}
fn join(gap: f64) -> Shapes {
    geo::close_gaps(
        &vec![vec![rect(1., 1., 4., 5.)], vec![rect(5. + gap, 1., 4., 5.)]],
        0.049,
    )
}

#[test]
fn closing_heals_sub_resolution_slots() {
    let result = join(0.06);
    assert_eq!(result.len(), 1);
    assert!(geo::contains(&result, [5.03, 3.]));
}
#[test]
fn intentional_clearance_is_preserved() {
    let result = join(0.15);
    assert_eq!(result.len(), 2);
    assert!(!geo::contains(&result, [5.07, 3.]));
}
#[test]
fn zero_closing_keeps_exact_vertices() {
    let shape = vec![vec![rect(0., 0., 1., 1.)]];
    assert_eq!(geo::close_gaps(&shape, 0.), shape);
}
#[test]
fn a1_has_explicit_simulation_target() {
    let p = Profile::a1_simulation();
    assert_eq!(p.printer.machine, Machine::BambuA1);
    assert_eq!(p.printer.volume, Printer::A1.volume);
    assert_eq!(p.settings().width, 0.42);
    assert_eq!(p.process.pattern, Pattern::Grid);
    let code = slice(&coupon(), p).simulation_gcode();
    assert!(code.contains("A1 GEOMETRY ONLY"));
    for cmd in ["M104", "M140", "G28", "M109", "M190", "M204"] {
        assert!(!code.lines().any(|l| l.starts_with(cmd)))
    }
}
#[test]
fn a1_rejects_marlin_even_with_changed_dimensions() {
    let mut p = Profile::a1_simulation();
    p.printer.volume = Printer::MARLIN.volume;
    let job = slice(&coupon(), p);
    assert!(job.marlin_gcode().unwrap_err().contains("A1"));
}
#[test]
fn a1_first_layer_and_subsequent_dimensions() {
    let job = slice(&coupon(), Profile::a1_simulation());
    assert_eq!(job.layers().len(), 20);
    for (i, l) in job.layers().iter().enumerate() {
        let points: Path = l
            .moves
            .iter()
            .filter(|m| m.role == Role::Outer)
            .map(|m| m.to)
            .collect();
        let [lo, hi] = geo::bounds(&vec![vec![points]]);
        let inset = if i == 0 { 0.325 } else { 0.21 };
        for j in 0..2 {
            assert!((hi[j] - lo[j] - [40., 24.][j] + 2. * inset).abs() < 0.0001);
            assert!((lo[j] + hi[j] - 256.).abs() < 0.0001);
        }
        assert!((l.z - (i + 1) as f64 * 0.2).abs() < 1e-8);
        assert!(
            l.moves
                .iter()
                .filter(|m| m.extrude)
                .all(|m| m.width == if i == 0 { 0.5 } else { 0.42 })
        );
    }
}
#[test]
fn coupon_bore_remains_empty_over_all_layers() {
    let job = slice(&coupon(), Profile::a1_simulation());
    for m in job
        .layers()
        .iter()
        .flat_map(|l| &l.moves)
        .filter(|m| m.extrude)
    {
        let near = geo::project([128., 128.], m.from, m.to);
        assert!(geo::distance(near, [128., 128.]) >= 5. + m.width / 2. - 0.015);
    }
}
#[test]
fn binary_stl_round_trip_preserves_orientation_and_placement() {
    let m = coupon().transformed([90., 0., 90.], 1.2).unwrap();
    let mut bytes = vec![];
    m.write_stl(&mut bytes, m.centered_offset([256.; 2]))
        .unwrap();
    let copy = Mesh::from_stl(&bytes).unwrap();
    assert_eq!(copy.face_count(), m.face_count());
    let [a, b] = copy.bounds();
    assert_eq!(a[2], 0.);
    for i in 0..2 {
        assert!((a[i] + b[i] - 256.).abs() < 1e-4)
    }
}
#[test]
fn binary_stl_invalid_position_writes_nothing() {
    let mut output = vec![];
    assert!(coupon().write_stl(&mut output, [0., f64::NAN]).is_err());
    assert!(output.is_empty());
}
#[test]
fn cancellation_does_not_replace_cache() {
    let mesh = Arc::new(coupon());
    let profile = Profile::default();
    let mut s = profile.settings();
    s.position = [80., 80.];
    let mut engine = Engine::default();
    let progress = Progress::default();
    engine
        .prepare_tracked(mesh.clone(), s, profile, &progress)
        .unwrap();
    assert_eq!(progress.fraction(), 1.);
    let cancelled = Progress::default();
    cancelled.cancel();
    let mut other = s;
    other.height = 0.1;
    assert!(
        engine
            .prepare_tracked(mesh.clone(), other, profile, &cancelled)
            .is_err()
    );
    engine.prepare(mesh, s, profile).unwrap();
    assert_eq!((engine.slices, engine.plans), (1, 1));
}
#[test]
fn changing_gap_tolerance_invalidates_sections() {
    let mesh = Arc::new(stock(1., true));
    let mut engine = Engine::default();
    let mut profile = Profile::default();
    let s = profile.settings();
    engine.prepare(mesh.clone(), s, profile).unwrap();
    profile.process.closing_radius = 0.;
    engine.prepare(mesh.clone(), s, profile).unwrap();
    profile.process.foot_compensation = 0.05;
    engine.prepare(mesh, s, profile).unwrap();
    assert_eq!((engine.slices, engine.plans), (2, 3));
}
#[test]
fn invalid_first_layer_and_gap_settings_fail() {
    for bad in [f64::NAN, f64::INFINITY, -1., 2.] {
        let mesh = stock(2., false);
        let mut p = Profile::default();
        p.process.first_width = Some(bad);
        assert!(Job::with_profile(&mesh, p.settings(), p).is_err());
        p.process.first_width = None;
        p.process.closing_radius = bad;
        assert!(Job::with_profile(&mesh, p.settings(), p).is_err());
    }
}
#[test]
fn multi_lane_bands_preserve_cross_section() {
    for (thickness, count) in [(0.7, 2), (0.85, 2), (1.15, 3), (1.5, 4)] {
        let job = slice(&stock_inner(0.6, Some(thickness)), Profile::default());
        for layer in job.layers() {
            let lines = layer.moves.iter().filter(|m| m.extrude).collect::<Vec<_>>();
            assert_eq!(lines.len(), count * 4, "{thickness}");
            assert!(
                lines
                    .iter()
                    .all(|m| (m.width * count as f64 - thickness).abs() < 1e-5)
            );
        }
    }
}
#[test]
fn adaptive_rotation_matrix_keeps_extrusions_on_material() {
    for deg in [0., 11., 30., 45., 67., 90., 135., 179.] {
        for width in [0.30, 0.75, 1.10, 1.42] {
            let m = stock_inner(0.4, Some(width))
                .transformed([0., 0., deg], 1.)
                .unwrap();
            let job = slice(&m, Profile::default());
            let (s, c) = deg.to_radians().sin_cos();
            for mv in job.layers()[0].moves.iter().filter(|m| m.extrude) {
                for t in [0., 0.25, 0.5, 0.75, 1.] {
                    let [x, y]: [f64; 2] =
                        std::array::from_fn(|i| mv.from[i] + (mv.to[i] - mv.from[i]) * t - 110.);
                    let d = (x * c + y * s).abs().max((y * c - x * s).abs());
                    assert!(d < 4. && d > 4. - width - 1e-5);
                }
            }
        }
    }
}
