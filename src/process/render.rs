use super::*;
use std::fmt::Write;
impl Plan {
    /// Emit the primary tool only. Slave tools move synchronously in firmware.
    /// No homing, start/end macros or proprietary printer commands are inferred.
    pub fn gcode(&self) -> Result<String, String> {
        let p = &self.plate;
        let printer = &p.printer;
        let mut out = String::from(
            "; ORCA RUST PROCESS · EXPERIMENTAL BODY ONLY · NOT FOR DIRECT PRINTING\nG21\nG90\nM83\n",
        );
        writeln!(out, "M140 S{:.0}", p.bed).unwrap();
        if let Some([a, b, c, d]) = self.probe {
            writeln!(out, "; Mesh [{a:.3},{b:.3}] [{c:.3},{d:.3}]").unwrap();
            if printer.dialect == Dialect::Klipper {
                let n = |s: f64| ((s / 40.).ceil() as usize + 1).clamp(3, 9);
                writeln!(out,"BED_MESH_CALIBRATE MESH_MIN={a:.3},{b:.3} MESH_MAX={c:.3},{d:.3} PROBE_COUNT={},{}",n(c-a),n(d-b)).unwrap()
            } else if printer.dialect == Dialect::Marlin {
                writeln!(out, "G29 L{a:.3} F{b:.3} R{c:.3} B{d:.3}").unwrap()
            } else {
                return Err("Mesh attiva solo per Klipper o Marlin bilineare".into());
            }
        }
        let codes = &printer.parallel_codes;
        if p.mode != Mode::Single {
            let start = &codes[if p.mode == Mode::Copy { 1 } else { 2 }];
            check(
                !start.trim().is_empty() && !codes[0].trim().is_empty(),
                "Configura i comandi paralleli del firmware prima di esportare",
            )?;
            writeln!(
                out,
                "; Parallel {:?} x{} pitch {:.4}\n{start}\nG90\nM83",
                p.mode,
                printer.heads,
                printer.size[0] / printer.heads as f64
            )
            .unwrap();
        }
        let mut last = None;
        let mut band = None;
        for (i, l) in self.layers.iter().enumerate() {
            let t = l.tune;
            writeln!(out, "; LAYER {} Z {:.5}", i + 1, l.z).unwrap();
            if band != Some(t.band) {
                band = Some(t.band);
                writeln!(
                    out,
                    "; BAND {} flow {:.5} retract {:.4} speed {:.4}\nM104 S{:.0}",
                    t.band + 1,
                    t.flow,
                    t.retract,
                    t.speed,
                    t.temperature
                )
                .unwrap();
                if t.pressure > 0. || p.sweep.kind == Calibration::Pressure {
                    match printer.dialect {
                        Dialect::Klipper => {
                            writeln!(out, "SET_PRESSURE_ADVANCE ADVANCE={:.6}", t.pressure)
                        }
                        Dialect::Prusa => writeln!(out, "M572 S{:.6}", t.pressure),
                        Dialect::Marlin => {
                            writeln!(out, "M900 K{:.6}", t.pressure)
                        }
                        _ => {
                            return Err(
                                "Seleziona un firmware con pressure advance configurato".into()
                            );
                        }
                    }
                    .unwrap();
                }
            }
            let mut role = None;
            for line in &l.lines {
                let a = self.machine_point(line.a);
                let [x, y, z] = self.machine_point(line.b);
                if role != Some(line.role) {
                    writeln!(out, "; TYPE {:?}", line.role).unwrap();
                    role = Some(line.role);
                }
                if last.is_none_or(|v: [f64; 3]| (0..3).any(|j| (v[j] - a[j]).abs() > 1e-6)) {
                    if last.is_some() && t.retract > 0. {
                        writeln!(out, "G1 E-{:.5} F1800", t.retract).unwrap()
                    }
                    writeln!(
                        out,
                        "G0 X{:.6} Y{:.6} Z{:.6} F{:.0}",
                        a[0],
                        a[1],
                        a[2],
                        p.travel * 60.
                    )
                    .unwrap();
                    if last.is_some() && t.retract > 0. {
                        writeln!(out, "G1 E{:.5} F1800", t.retract).unwrap()
                    }
                }
                writeln!(
                    out,
                    "G1 X{x:.6} Y{y:.6} Z{z:.6} E{:.8} F{:.2}",
                    line.filament,
                    line.speed * 60.
                )
                .unwrap();
                last = Some([x, y, z]);
            }
        }
        if p.mode != Mode::Single {
            writeln!(out, "{}", codes[0]).unwrap();
        }
        Ok(out)
    }
}
