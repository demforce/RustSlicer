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
fn rejects_inconsistent_or_invalid_measurements() {
    use orca_rust_core::calibration::Sheet;
    let bytes = include_str!("../calibration/misure.csv");
    for broken in [
        bytes.replacen(",X,40,", ",X,41,", 1),
        bytes.replacen(",Foro X,", ",Foro Y,", 1),
        bytes.replacen("Bambu Lab A1", "Other printer", 1),
        bytes.lines().take(5).collect::<Vec<_>>().join("\n"),
    ] {
        assert!(Sheet::read(broken.as_bytes(), false).is_err());
    }
    let mut sheet = Sheet {
        values: std::array::from_fn(|_| std::array::from_fn(|_| "1".into())),
        ..Sheet::default()
    };
    for invalid in ["NaN", "inf", "0", "-1"] {
        sheet.values[2][1] = invalid.into();
        assert!(sheet.report().is_err());
    }
}
