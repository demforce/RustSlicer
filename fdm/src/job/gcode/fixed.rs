//! Fixed precision fields in the move writer. Keep the simulator's trailing
//! zeros, signed zero and rounding, including when a precision changes.
use std::fmt::Write;

pub(super) fn fixed(code: &mut String, prefix: &str, value: f64, digits: usize) {
    code.push_str(prefix);
    const SCALE: [f64; 8] = [1., 10., 100., 1e3, 1e4, 1e5, 1e6, 1e7];

    // Below 2^52 every half-integer is representable. Multiplication
    // can round onto a halfway point but never across one. At a tie,
    // format the original value to avoid rounding it twice.
    if (1..SCALE.len()).contains(&digits) {
        let scaled = value.abs() * SCALE[digits];
        let whole = scaled as i64;
        let half = whole as f64 + 0.5;
        if scaled < (1_u64 << 52) as f64 && scaled != half {
            let mut units = (whole + i64::from(scaled > half)) as u64;
            // Up to 16 digits, a decimal point and a sign.
            let mut buf = [b'0'; 18];
            let dot = buf.len() - digits - 1;
            buf[dot] = b'.';
            let mut start = buf.len();
            while units != 0 {
                start -= 1;
                if start == dot {
                    start -= 1;
                }
                buf[start] = b'0' + (units % 10) as u8;
                units /= 10;
            }
            start = start.min(dot - 1);
            if value.is_sign_negative() {
                start -= 1;
                buf[start] = b'-';
            }
            code.push_str(std::str::from_utf8(&buf[start..]).unwrap());
            return;
        }
    }
    write!(code, "{value:.digits$}").unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(value: f64, digits: usize) {
        let mut line = String::from("G1");
        fixed(&mut line, " X", value, digits);
        assert_eq!(
            line,
            format!("G1 X{value:.digits$}"),
            "{value:?} at {digits}"
        );
    }

    #[test]
    fn signs_padding_and_large_coordinates_match_display() {
        for digits in 0..=9 {
            for value in [
                0.,
                -0.,
                f64::MIN_POSITIVE,
                -1e-12,
                0.0000099,
                0.00999999,
                -0.99999996,
                1.,
                9.99999999,
                99.99996,
                12345.6789,
                -1e12,
                1e17,
                f64::MAX,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NAN,
            ] {
                check(value, digits);
            }
        }
    }

    #[test]
    fn decimal_midpoints_and_neighbors_match_the_unscaled_value() {
        for digits in 1..=7 {
            let scale = 10_f64.powi(digits as i32);
            for units in (0..1000).map(f64::from).chain([
                999_999.,
                9_999_999.,
                123_456_789_012.,
                (1u64 << 52) as f64 - 1.,
                (1u64 << 52) as f64,
            ]) {
                let half = (units + 0.5) / scale;
                for v in [half.next_down(), half, half.next_up()] {
                    check(v, digits);
                    check(-v, digits);
                }
            }
        }
    }
}
