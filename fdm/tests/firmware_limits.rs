use orca_rust_core::{dynamics::Flavor, job::gcode::Estimate, profile::Motion};

fn replay(flavor: Flavor, code: &str) -> f64 {
    let mut profile = Motion::default();
    profile.dynamics.flavor = flavor;
    Estimate::motion_seconds(&profile, code)
}

#[test]
fn klipper_m204_requires_both_accelerations_or_s() {
    let k = |cmd: &str| replay(Flavor::Klipper, &format!("{cmd}\nG1 X100 E1 F6000"));
    assert_eq!(k("M204 P500"), k(""));
    assert_eq!(k("M204 T300"), k(""));
    assert_eq!(k("M204 P500 T300"), k("M204 S300"));
    assert_eq!(k("M204 T500 P300"), k("M204 S300"));
    assert_eq!(k("M204 P500 T100 S300"), k("M204 S300"));
    assert!((k("M204 S500") - 1.2).abs() < 1e-8);
    assert!((replay(Flavor::Marlin, "M204 P500\nG1 X100 E1 F6000") - 1.2).abs() < 1e-8);
}

#[test]
fn klipper_velocity_is_a_path_limit_and_leaves_pure_e_alone() {
    let k = |cmd: &str| replay(Flavor::Klipper, cmd);
    let controls = "SET_VELOCITY_LIMIT VELOCITY=50 ACCEL=500";
    let movement = "G1 X60 Y80 F6000";
    let code = format!("{controls}\n{movement}");
    assert!((k(&code) - 2.1).abs() < 1e-8);
    assert_eq!(
        replay(Flavor::Marlin, &code),
        replay(Flavor::Marlin, movement)
    );
    assert_eq!(k(&format!("{controls}\nG1 E50 F6000")), k("G1 E50 F6000"));
    assert!((k("G1 E50 F6000") - 0.52).abs() < 1e-8);
    assert_eq!(k("G1 X100 E200 F6000"), k("G1 X100 F6000"));
    assert!(k("G1 X100 E-200 F6000") > k("G1 X100 F6000"));
}

#[test]
fn short_runs_preserve_cruise_across_collinear_moves() {
    let k = |limits: &str, moves: &str| {
        replay(
            Flavor::Klipper,
            &format!("SET_VELOCITY_LIMIT ACCEL=1000 {limits}\n{moves}"),
        )
    };
    let line = "G1 X10 F9000";
    let half = k("", line);
    let peak = 5000_f64.sqrt();
    assert!((half - (10. / peak + peak / 1000.)).abs() < 1e-9);
    assert!((half - k("", "G1 X2 F9000\nG1 X6\nG1 X10")).abs() < 1e-9);
    assert!((k("MINIMUM_CRUISE_RATIO=0", line) - 0.2).abs() < 1e-9);
    assert_eq!(k("ACCEL_TO_DECEL=500", line), half);
    assert!(k("ACCEL_TO_DECEL=250", line) > half);
    for cmd in [
        "ACCEL_TO_DECEL=250 MINIMUM_CRUISE_RATIO=0.5",
        "MINIMUM_CRUISE_RATIO=0.5 ACCEL_TO_DECEL=250",
        "MINIMUM_CRUISE_RATIO=1",
    ] {
        assert_eq!(k(cmd, line), half);
    }
}

#[test]
fn klipper_corners_use_both_segments_and_stop_at_pure_extrusions() {
    let k = |code: &str| replay(Flavor::Klipper, code);
    let line = "G1 X100 F6000";
    let turn = format!("{line}\nG1 Y100");
    let slow = format!("SET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=0\n{turn}");
    let late = format!("{line}\nSET_VELOCITY_LIMIT SQUARE_CORNER_VELOCITY=0\nG1 Y100");
    assert_eq!(k(&slow), 2. * k(line));
    assert_eq!(k(&late), k(&slow));
    assert!(k(&turn) < k(&slow));
    assert!(k("G1 X100 F6000\nG1 X200 E10") > k("G1 X100 F6000\nG1 X200"));
    assert_eq!(k("G1 X100 F6000\nG1 E5"), k(line) + k("G1 E5 F6000"));
}
