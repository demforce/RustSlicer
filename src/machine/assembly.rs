//! Parametric collision solids in the nozzle frame. The A1 layout is an
//! editable simulation hypothesis, not metrology or a manufacturer's CAD.
use super::Toolhead;
use crate::mesh::{Mesh, Point};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub min: Point,
    pub max: Point,
}

impl Part {
    const fn new(name: &'static str, min: Point, max: Point) -> Self {
        Self { name, min, max }
    }

    pub fn corners(&self) -> [Point; 8] {
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if i & (1 << j) == 0 {
                    self.min[j]
                } else {
                    self.max[j]
                }
            })
        })
    }

    fn overlaps(&self, other: &Self) -> bool {
        (0..3).all(|j| self.min[j] < other.max[j] && other.min[j] < self.max[j])
    }
}

// Local coordinates relative to the nozzle mount. Z=0 at the lower face
// of the heater. The nozzle protrusion and XY offsets are applied once below.
#[rustfmt::skip]
pub const A1_PARTS: [Part; 10] = [
    Part::new("Blocco riscaldante",[-7.,-8.,0.],[7.,8.,14.]),
    Part::new("Convogliatore sinistro",[-24.,-20.,1.2],[-8.,9.,12.]),
    Part::new("Convogliatore destro",[8.,-20.,1.2],[24.,9.,12.]),
    Part::new("Ventola pezzo",[-24.,-32.,12.],[24.,-10.,42.]),
    Part::new("Sensore",[24.,-6.,4.],[32.,12.,18.]),
    Part::new("Dissipatore",[-9.,-9.,14.],[9.,9.,37.]),
    Part::new("Ventola hotend",[-26.,-10.,14.],[-9.,10.,37.]),
    Part::new("Carrello",[-36.,13.,13.],[36.,35.,65.]),
    Part::new("Estrusore e motore",[-20.,-10.,37.],[22.,13.,75.]),
    Part::new("Copertura frontale",[-33.,-37.,15.],[33.,-32.,75.]),
];

impl Toolhead {
    /// Fit a registered, closed STL in tip coordinates, in millimetres.
    /// Keep a conservative box, preserving alignment across component files.
    pub fn fit_component(&mut self, index: usize, mesh: &Mesh) -> Result<(), String> {
        let mut candidate = *self;
        let part = candidate
            .assembly
            .as_mut()
            .and_then(|parts| parts.get_mut(index))
            .ok_or("Componente testina inesistente.")?;
        let origin = [self.offset[0], self.offset[1], self.nozzle_height];
        part.min = [f64::INFINITY; 3];
        part.max = [f64::NEG_INFINITY; 3];
        for p in mesh.triangles().iter().flatten() {
            for axis in 0..3 {
                let value = p[axis] - origin[axis];
                part.min[axis] = part.min[axis].min(value);
                part.max[axis] = part.max[axis].max(value);
            }
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    /// Physical bounds in mm relative to the active nozzle tip.
    pub fn parts(&self) -> Vec<Part> {
        if self.cad {
            return Vec::new();
        }
        let [x, y] = self.offset;
        let z = self.nozzle_height;
        if let Some(parts) = &self.assembly {
            return parts
                .iter()
                .map(|p| {
                    let shift = |[a, b, c]: Point| [a + x, b + y, c + z];
                    Part::new(p.name, shift(p.min), shift(p.max))
                })
                .collect();
        }
        let r = self.radius;
        vec![Part::new(
            "Corpo testina",
            [x - r, y - r, z],
            [x + r, y + r, z + self.rod_height],
        )]
    }

    pub(super) fn validate_assembly(&self) -> Result<(), String> {
        let parts = self.parts();
        for (i, p) in parts.iter().enumerate() {
            if !(0..3)
                .all(|j| p.min[j].abs() <= 2000. && p.max[j].abs() <= 2000. && p.min[j] < p.max[j])
                || p.min[2] <= self.clearance
            {
                return Err(format!(
                    "Dimensioni o distanza dalla punta non valide per {}.",
                    p.name
                ));
            }
            if self.assembly.is_some() && p.corners().iter().any(|c| c[0].hypot(c[1]) > self.radius)
            {
                return Err(format!(
                    "{} supera il raggio massimo della testina.",
                    p.name
                ));
            }
            if let Some(other) = parts[..i].iter().find(|other| p.overlaps(other)) {
                return Err(format!(
                    "Interferenza interna tra {} e {}.",
                    other.name, p.name
                ));
            }
            if p.min[2] < self.nozzle_height {
                let radial = 0_f64
                    .clamp(p.min[0], p.max[0])
                    .hypot(0_f64.clamp(p.min[1], p.max[1]));
                let radius = self.tip_diameter / 2.
                    + p.max[2].min(self.nozzle_height) * (self.cone_deg / 2.).to_radians().tan();
                if radial < radius {
                    return Err(format!("Interferenza interna tra ugello e {}.", p.name));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::BAMBU;
    #[test]
    fn assembly_uses_nozzle_origin_and_detects_internal_interference() {
        let mut h = BAMBU[0].head;
        h.validate().unwrap();
        assert_eq!(h.parts()[0].min[2], 4.76);
        h.offset = [1., -2.];
        assert_eq!(h.parts()[0].min, [-6., -10., 4.76]);
        h.assembly.as_mut().unwrap()[1].max[0] = 0.;
        let error = h.validate().unwrap_err();
        assert!(error.contains("Convogliatore") && error.contains("riscaldante"));
    }
}
