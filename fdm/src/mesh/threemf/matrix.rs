use super::super::Point;

// The twelve 3MF coefficients are the three basis vectors followed by
// the origin. Only the translation is expressed in the model's unit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Matrix(pub [Point; 4]);
impl Matrix {
    pub const ID: Self = Self([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.; 3]]);
    pub fn parse(raw: Option<&str>, unit: f64) -> Result<Self, String> {
        let Some(raw) = raw else { return Ok(Self::ID) };
        let mut nums = raw.split_ascii_whitespace();
        let err = "Trasformazione 3MF non valida.";
        let mut m = Self::ID;
        for row in &mut m.0 {
            for x in row {
                *x = nums.next().ok_or(err)?.parse().map_err(|_| err)?;
                if !x.is_finite() || x.abs() > 1e9 {
                    return Err(err.into());
                }
            }
        }
        m.0[3] = m.0[3].map(|v| v * unit);
        let [[a, b, c], [d, e, f], [g, h, i], _] = m.0;
        if nums.next().is_some()
            || (a * (e * i - h * f) - b * (d * i - f * g) + c * (d * h - e * g)).abs() < 1e-18
        {
            return Err(err.into());
        }
        Ok(m)
    }
    pub fn apply(self, p: Point) -> Point {
        let [a, b, c, t] = self.0;
        std::array::from_fn(|i| a[i] * p[0] + b[i] * p[1] + c[i] * p[2] + t[i])
    }
    pub fn compose(self, child: Self) -> Self {
        let mut linear = self;
        linear.0[3] = [0.; 3];
        let mut result = child.0.map(|axis| linear.apply(axis));
        result[3] = self.apply(child.0[3]);
        Self(result)
    }

    /// Keep a Z rotation editable in the normal placement controls.
    /// Factor tilt, reflection and scale into the source geometry.
    pub fn placement(mut self) -> (Self, f64, Point) {
        let t = self.0[3];
        self.0[3] = [0.; 3];
        let [a, b, c, _] = self.0;
        let angle = a[1].atan2(a[0]).to_degrees();
        let (s, co) = super::rotation(angle);
        // Orca often stores rotations rounded to single precision.
        if a[2] == 0.
            && b[2] == 0.
            && c == [0., 0., 1.]
            && b[0] == -a[1]
            && b[1] == a[0]
            && (a[0].hypot(a[1]) - 1.).abs() < 1e-7
        {
            self = Self::ID;
        } else if angle != 0. {
            for [x, y, _] in &mut self.0[..3] {
                (*x, *y) = (co * *x + s * *y, co * *y - s * *x);
            }
        }
        (self, angle, t)
    }
}
