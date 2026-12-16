mod support;
use orca_rust_core::{job::Job, profile::Profile, scene::Scene};
use std::sync::Arc;
fn pair() -> Scene {
    let mut s = Scene::default();
    let m = Arc::new(support::stock(2., true));
    for name in ["Caffè & A", "<B>"] {
        s.push(name.into(), m.clone(), [0.; 3]).unwrap()
    }
    s
}
#[test]
fn overlapping_objects_block_planning() {
    assert!(pair().merged().is_err())
}
#[test]
fn arrangement_is_atomic() {
    let mut s = pair();
    assert!(s.arrange([12., 12.], 1., &[]).unwrap_err().contains("<B>"));
    assert_eq!(s.items[0].shift, [0.; 3])
}
#[test]
fn arrangement_respects_reserved_strip() {
    let mut s = pair();
    s.arrange([40., 40.], 2., &[[[0., 0.], [8., 8.]]]).unwrap();
    assert_eq!(s.items[0].shift, [10., 2., 0.]);
    assert_eq!(s.items[1].shift, [20., 2., 0.])
}
#[test]
fn core_round_trip_and_slice() {
    let mut s = pair();
    s.arrange([40., 40.], 2., &[]).unwrap();
    let bytes = s.export([2., 3.]).unwrap();
    let r = Scene::read(&bytes, "").unwrap();
    assert_eq!(r.items.len(), 2);
    for (a, b) in r.items.iter().zip(&s.items) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.name, b.name)
    }
    let m = r.merged().unwrap();
    assert_eq!(m.bounds(), [[4., 5., 0.], [22., 13., 2.]]);
    let p = Profile::default();
    let j = Job::with_profile(&m, p.settings(), p).unwrap();
    assert_eq!(j.layers().len(), 10);
    for l in j.layers() {
        assert!(
            l.moves
                .iter()
                .all(|m| !m.extrude || m.to[0] <= 12. || m.to[0] >= 14.)
        )
    }
}
#[test]
fn thread_count_invariant() {
    let m = support::stock(1., true);
    let p = Profile::default();
    let run = |n| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
            .install(|| {
                Job::with_profile(&m, p.settings(), p)
                    .unwrap()
                    .simulation_gcode()
            })
    };
    assert_eq!(run(1), run(4))
}
#[test]
fn convex_annulus_preserves_outer_diameter() {
    let mut path = vec![];
    for r in [10., 3.] {
        let mut ring = (0..96)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / 96.;
                [r * a.cos(), r * a.sin()]
            })
            .collect::<Vec<_>>();
        if r < 10. {
            ring.reverse()
        }
        path.push(ring)
    }
    let area = orca_rust_core::geometry::inset(&vec![path], 0.2);
    let [lo, hi] = orca_rust_core::geometry::bounds(&area);
    assert!((hi[0] - lo[0] - 19.6).abs() < 0.001)
}
#[test]
fn calibration_sheet_round_trip() {
    use orca_rust_core::calibration::{QUOTES, Sheet};
    let mut s = Sheet::read(include_bytes!("../calibration/misure.csv"), false).unwrap();
    assert!(s.report().is_err());
    for (i, (_, n)) in QUOTES.into_iter().enumerate() {
        s.values[i] = std::array::from_fn(|_| n.to_string())
    }
    s.values[3] = ["10,1".into(), "10,2".into(), "10,3".into()];
    assert!(s.report().unwrap().contains("diametri 0.200"));
    for json in [true, false] {
        assert_eq!(s, Sheet::read(&s.write(json).unwrap(), json).unwrap())
    }
}
#[test]
fn profile_version_and_round_trip() {
    use orca_rust_core::profile::Preset;
    let p = Profile::a1_simulation();
    let mut preset = Preset {
        version: 1,
        profile: p,
        settings: p.settings(),
        material: "PLA".into(),
        plate: "PEI liscio".into(),
    };
    assert_eq!(
        Preset::decode(&preset.encode().unwrap()).unwrap().profile,
        p
    );
    preset.version = 2;
    assert!(preset.encode().is_err())
}
#[test]
fn documented_combinations_are_simulations() {
    let m = support::stock(2., false);
    for n in [0.2, 0.4, 0.6, 0.8] {
        for mat in ["PLA", "PETG", "TPU"] {
            let p = Profile::a1(n, mat);
            if n == 0.2 && mat == "TPU" {
                assert!(p.is_err());
                continue;
            }
            let p = p.unwrap();
            let job = Job::with_profile(&m, p.settings(), p).unwrap();
            assert!(job.marlin_gcode().is_err());
            assert!(job.layers().iter().enumerate().all(|(i, l)| {
                l.moves
                    .iter()
                    .all(|m| job.flow(i, m) <= p.filament.max_flow + 1e-8)
            }))
        }
    }
}
