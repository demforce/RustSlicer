use crate::{
    job::{Job, Move, Role},
    profile::{Machine, Printer},
};
use std::{f64::consts::PI, fmt::Write};

#[derive(Debug, Default, Clone, Copy)]
pub struct Estimate {
    pub seconds: f64,
    pub filament_mm: f64,
    pub grams: f64,
    pub bridges: usize,
    pub overhangs: usize,
    pub omitted: usize,
}
impl Job {
    fn extrusion(&self, i: usize, m: &Move) -> f64 {
        let cross = PI * (self.profile.printer.diameter * 0.5).powi(2);
        m.length() * m.width * self.layers[i].thickness * self.profile.filament.multiplier / cross
    }
    fn retract(&self, i: usize, j: usize, m: &Move) -> bool {
        !m.extrude
            && self.profile.printer.retract > 0.
            && (i > 0 || j > 0)
            && (m.length() >= 2. || j == 0)
    }
    pub fn estimate(&self) -> Estimate {
        let mut result = Estimate::default();
        let a = self.profile.process.acceleration;
        let printer = self.profile.printer;
        for (i, l) in self.layers.iter().enumerate() {
            result.omitted += l.omitted;
            result.seconds += l.thickness / 5.;
            for (j, m) in l.moves.iter().enumerate() {
                result.filament_mm += self.extrusion(i, m);
                result.bridges += usize::from(m.role == Role::Bridge);
                result.overhangs += usize::from(m.role == Role::Overhang);
                // Trapezoidal velocity, assuming a full stop at each endpoint.
                let v = self.speed(i, m);
                let d = m.length();
                result.seconds += if d < v * v / a {
                    2. * (d / a).sqrt()
                } else {
                    d / v + v / a
                };
                if self.retract(i, j, m) {
                    result.seconds += 2. * printer.retract / printer.retract_speed;
                }
            }
        }
        result.grams = result.filament_mm
            * PI
            * (printer.diameter * 0.5).powi(2)
            * self.profile.filament.density_g_cm3
            / 1000.;
        result
    }
    pub fn simulation_gcode(&self) -> String {
        self.encode(false)
    }

    /// Experimental Marlin 2 Cartesian profile. No printer connection.
    pub fn marlin_gcode(&self) -> Result<String, String> {
        let p = self.profile;
        let printer = p.printer;
        let f = p.filament;
        if printer.machine != Machine::Marlin {
            return Err("Bambu Lab A1: profilo per sola simulazione. Esporta lo STL e usa il profilo ufficiale.".into());
        }
        if p.process.supports.mode != crate::supports::Mode::Off {
            return Err("Supporti sperimentali: solo simulazione.".into());
        }
        if printer.volume != Printer::MARLIN.volume
            || printer.nozzle != 0.4
            || printer.diameter != 1.75
            || !(0.08..=0.30).contains(&self.settings.height)
            || !(0.30..=0.60).contains(&self.settings.width)
            || p.process
                .first_width
                .is_some_and(|w| !(0.30..=0.60).contains(&w))
            || !(180..=245).contains(&f.nozzle_temp)
            || f.bed_temp > 90
            || p.process.travel > 180.
            || p.process.speed > 100.
            || p.process.acceleration > 1500.
            || p.process.bridge > 60.
            || p.process.first > 40.
            || printer.retract > 5.
            || f.max_flow > 12.
            || !(0.8..=1.2).contains(&f.multiplier)
        {
            return Err("Parametri incompatibili con Marlin 220 × 220 × 250, ugello 0,4 e filamento 1,75 mm.".into());
        }
        for l in self.layers.iter() {
            if l.omitted > 0 {
                return Err(format!(
                    "Regioni sottili omesse a Z {:.3} mm: solo simulazione.",
                    l.z
                ));
            }
            if l.thickness < 0.06
                || l.z > printer.volume.z
                || l.moves.iter().any(|m| {
                    let margin = m.width * 0.5;
                    (m.extrude && !(0.26..=0.65).contains(&m.width))
                        || [m.from, m.to]
                            .iter()
                            .flatten()
                            .any(|v| !(margin - 1e-6..=220. - margin + 1e-6).contains(v))
                })
            {
                return Err(format!(
                    "Percorso o spessore fuori profilo a Z {:.3} mm.",
                    l.z
                ));
            }
        }
        Ok(self.encode(true))
    }
    fn encode(&self, hardware: bool) -> String {
        let mut code = String::new();
        let f = self.profile.filament;
        let printer = self.profile.printer;
        let acc = self.profile.process.acceleration;
        if hardware {
            let bed = f.bed_temp;
            let nozzle = f.nozzle_temp;
            writeln!(
                code,
                "; EXPERIMENTAL Marlin 2 Cartesian 220x220x250 / 0.4 / 1.75
; Verify machine, material, offsets and bed before printing
G21
G90
M83
M107
M140 S{bed}
M190 S{bed}
G28
G1 Z5 F300
M104 S{nozzle}
M109 S{nozzle}
M204 P{acc:.0} T{acc:.0}
G92 E0"
            )
            .unwrap();
        } else {
            code.push_str("; SIMULATION ONLY - NOT FOR PRINTERS\nG21\nG90\nM83\n");
            if printer.machine == Machine::BambuA1 {
                code.push_str("; A1 GEOMETRY ONLY - NOT MACHINE CODE FOR BAMBU LAB\n");
            }
        }
        writeln!(
            code,
            "; PREVIEW {} {:.7} {:.4}",
            self.layers.iter().map(|l| l.moves.len()).sum::<usize>(),
            self.estimate().filament_mm,
            f.max_flow
        )
        .unwrap();
        let mut role = None;
        let mut fan = 0;
        for (i, l) in self.layers.iter().enumerate() {
            writeln!(code, ";LAYER:{i}").unwrap();
            if l.omitted > 0 {
                writeln!(code, "; WARNING omitted thin regions: {}", l.omitted).unwrap();
            }
            for [x, y] in &l.unresolved {
                writeln!(
                    code,
                    "; WARNING support X{x:.3} Y{y:.3} no clear foundation"
                )
                .unwrap();
            }
            if !hardware {
                writeln!(code, "G1 Z{:.6} F300", l.z).unwrap();
            }
            for (j, m) in l.moves.iter().enumerate() {
                let retract = hardware && self.retract(i, j, m);
                let rate = printer.retract_speed * 60.;
                if retract {
                    writeln!(code, "G1 E-{:.4} F{rate:.0}", printer.retract).unwrap();
                }
                if hardware && j == 0 && i > 0 {
                    writeln!(code, "G1 Z{:.6} F300", l.z).unwrap();
                }
                let label = if m.role == Role::Overhang && !m.contour {
                    "Sbalzo interno"
                } else {
                    m.role.label()
                };
                if role != Some(label) {
                    writeln!(code, ";TYPE:{label}").unwrap();
                    role = Some(label);
                }
                if hardware && i > 0 && m.extrude {
                    let next = if matches!(m.role, Role::Bridge | Role::Overhang) {
                        255
                    } else {
                        (f.fan as u16 * 255 + 50) / 100
                    };
                    if next != fan {
                        writeln!(code, "M106 S{next}").unwrap();
                        fan = next;
                    }
                }
                write!(code, "G1 X{:.6} Y{:.6}", m.to[0], m.to[1]).unwrap();
                if m.extrude {
                    write!(code, " E{:.7}", self.extrusion(i, m)).unwrap();
                }
                writeln!(code, " F{:.2}", self.speed(i, m) * 60.).unwrap();
                if hardware && i == 0 && j == 0 {
                    writeln!(code, "G1 Z{:.6} F300", l.z).unwrap();
                }
                if retract {
                    writeln!(code, "G1 E{:.4} F{rate:.0}", printer.retract).unwrap();
                }
            }
        }
        if hardware {
            let end = (self.layers.last().unwrap().z + 5.).min(printer.volume.z);
            writeln!(
                code,
                "M400\nM104 S0\nM140 S0\nM107\nG1 Z{end:.6} F300\nM400\nM84"
            )
            .unwrap();
        }
        if !hardware {
            code.push_str("; END SIMULATION\n");
        }
        code
    }
}
