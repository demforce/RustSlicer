//! Schedule part fan changes against the *exported* linear moves of one
//! layer. The planner consumes only the simulator's own motion commands.
//! Auxiliary fans, pressure advance and machine limits keep their order.
use super::{Gcode, Motion};
use std::fmt::Write;

pub(super) fn write(out: &mut String, format: Gcode, pwm: u8) {
    write!(out, "M106 S{pwm}").unwrap();
    format.finish(
        out,
        if pwm == 0 {
            "disable fan"
        } else {
            "enable fan"
        },
    );
}

type Position = [f64; 4];

#[derive(Default)]
struct Clock {
    position: Position,
    speed: f64,
}

fn axis(c: u8) -> Option<usize> {
    match c {
        b'X' => Some(0),
        b'Y' => Some(1),
        b'Z' => Some(2),
        b'E' => Some(3),
        _ => None,
    }
}

impl Clock {
    fn advance(&mut self, line: &str) -> f64 {
        let mut words = line.split_ascii_whitespace();
        let kind = words.next();
        let linear = match kind {
            Some("G1") => true,
            // Arcs update the starting position of the next line, but do
            // not consume time in the reference fan scheduler.
            Some("G2" | "G3" | "G92") => false,
            _ => return 0.,
        };
        let from = self.position;
        for word in words {
            let letter = word.as_bytes()[0];
            if letter == b';' {
                break;
            }
            if letter == b'F' {
                self.speed = word[1..].parse::<f64>().unwrap() / 60.;
            } else if let Some(i) = axis(letter) {
                self.position[i] = word[1..].parse().unwrap();
            }
        }
        if !linear || self.speed <= 0. {
            return 0.;
        }
        let [dx, dy, dz] = std::array::from_fn(|i| self.position[i] - from[i]);
        (dx * dx + dy * dy + dz * dz).sqrt() / self.speed
    }
}

struct Request {
    offset: usize,
    pwm: u8,
    early: bool,
}

struct Span {
    start: f64,
    end: f64,
    offset: usize,
    next: usize,
    from: Position,
}

struct Change {
    offset: usize,
    fraction: f64,
    pwm: u8,
    boost: bool,
}

impl Change {
    fn before(offset: usize, pwm: u8) -> Self {
        Self {
            offset,
            fraction: 0.,
            pwm,
            boost: false,
        }
    }

    fn at(span: &Span, seconds: f64, pwm: u8) -> Self {
        let t = (seconds - span.start) / (span.end - span.start);
        // Keep short tails intact. This also avoids losing extrusion to
        // rounding when the change coincides with an endpoint.
        if t < 0.1 {
            Self::before(span.offset, pwm)
        } else if t > 0.9 {
            Self::before(span.next, pwm)
        } else {
            Self {
                offset: span.offset,
                fraction: t,
                pwm,
                boost: false,
            }
        }
    }
}

struct Pulse {
    end: f64,
    pwm: u8,
}

pub(super) struct Schedule {
    format: Gcode,
    lead: f64,
    only_overhangs: bool,
    kick: f64,
    last: u8,
    pending: Option<Pulse>,
    clock: Clock,
    requests: Vec<Request>,
    spans: Vec<Span>,
    changes: Vec<Change>,
}

// FanMover compares integer percentages recovered from the PWM command.
fn percent(pwm: u8) -> u8 {
    (u16::from(pwm) * 100 / 255) as u8
}

impl Schedule {
    pub fn new(motion: &Motion) -> Option<Self> {
        let c = motion.cooling;
        if !c.enabled || (c.advance == 0. && c.kickstart == 0.) {
            return None;
        }
        Some(Self {
            format: motion.gcode,
            lead: if c.advance == 0. {
                0.
            } else {
                c.advance.abs().max(0.01)
            },
            only_overhangs: c.overhangs_only,
            kick: c.kickstart,
            last: 0,
            pending: None,
            clock: Clock {
                position: [
                    -motion.gcode.extruder_offset[0],
                    -motion.gcode.extruder_offset[1],
                    0.,
                    0.,
                ],
                ..Default::default()
            },
            requests: Vec::new(),
            spans: Vec::new(),
            changes: Vec::new(),
        })
    }

    pub fn request(&mut self, offset: usize, pwm: u8, overhang: bool) {
        self.requests.push(Request {
            offset,
            pwm,
            early: self.lead > 0. && (!self.only_overhangs || overhang),
        });
    }

    fn place(&mut self, start: usize) {
        let entry = self.last;
        let mut cursor = 0;
        let mut time = 0.;
        for request in self.requests.drain(..) {
            let pwm = request.pwm;
            let target = percent(pwm);
            let previous = self.last;
            // A repeated request (e.g. after clamping to minimum PWM)
            // must not cancel the pending return from full power.
            if target == previous {
                continue;
            }
            self.last = target;
            let early = request.early && target > previous;
            while cursor < self.spans.len() && self.spans[cursor].offset < request.offset {
                time = self.spans[cursor].end;
                cursor += 1;
            }
            // A new command interrupts a pulse whose target was not reached.
            if let Some(p) = self.pending.take()
                && p.end <= time
            {
                let idx = self.spans[..cursor].partition_point(|s| s.end < p.end);
                if let Some(span) = self.spans.get(idx) {
                    self.changes.push(Change::at(span, p.end, p.pwm));
                }
            }
            let mut change = Change::before(request.offset, pwm);
            let mut kick_from = time;
            if early {
                let due = time - self.lead;
                let idx = self.spans[..cursor].partition_point(|s| s.end <= due);
                if due <= 0. {
                    change.offset = start;
                    kick_from = 0.;
                } else if let Some(span) = self.spans.get(idx) {
                    change = Change::at(span, due, pwm);
                    // The reference consumes the split line before counting
                    // time towards the end of an advanced startup pulse.
                    kick_from = if change.offset == span.offset && change.fraction == 0. {
                        span.start
                    } else {
                        span.end
                    };
                }
                // Suppress a short slowdown in the look-ahead window.
                while self.changes.last().is_some_and(|c| {
                    (c.offset, c.fraction) >= (change.offset, change.fraction)
                        && percent(c.pwm) < target
                }) {
                    self.changes.pop();
                }
            }
            // The baseline is the requested steady speed, even when a
            // previous full-power startup pulse is still in progress.
            let baseline = if early {
                self.changes.last().map_or(entry, |c| percent(c.pwm))
            } else {
                previous
            };
            let rise = target.saturating_sub(baseline);
            if self.kick > 0. && rise > if early { 0 } else { 10 } {
                change.boost = true;
                self.pending = Some(Pulse {
                    end: kick_from + self.kick * (f64::from(rise) / 100.),
                    pwm,
                });
            }
            self.changes.push(change);
        }
        if let Some(p) = &mut self.pending {
            let idx = self.spans.partition_point(|s| s.end < p.end);
            if let Some(span) = self.spans.get(idx) {
                self.changes.push(Change::at(span, p.end, p.pwm));
                self.pending = None;
            } else if let Some(span) = self.spans.last() {
                p.end -= span.end;
            }
        }
    }

    pub fn flush(&mut self, code: &mut String, start: usize) {
        self.spans.clear();
        self.changes.clear();
        let track = self.pending.is_some() || !self.requests.is_empty();
        let mut offset = start;
        let mut seconds = 0.;
        for line in code[start..].split_inclusive('\n') {
            let next = offset + line.len();
            if line.starts_with('G') {
                let from = self.clock.position;
                let duration = self.clock.advance(line);
                if track && duration > 0. {
                    self.spans.push(Span {
                        start: seconds,
                        end: seconds + duration,
                        offset,
                        next,
                        from,
                    });
                    seconds += duration;
                }
            }
            offset = next;
        }
        if !track {
            return;
        }
        self.place(start);
        if self.changes.is_empty() {
            return;
        }
        self.changes.sort_by(|a, b| {
            a.offset
                .cmp(&b.offset)
                .then_with(|| a.fraction.total_cmp(&b.fraction))
        });
        let head = self.changes[0].offset;
        let source = code.split_off(head);
        let mut pos = head;
        for changes in self.changes.chunk_by(|a, b| a.offset == b.offset) {
            let offset = changes[0].offset;
            code.push_str(&source[pos - head..offset - head]);
            pos = offset;
            let mut fraction = 0.;
            for c in changes {
                if c.fraction > fraction {
                    let span = &self.spans[self.spans.partition_point(|s| s.offset < offset)];
                    fragment(
                        code,
                        &source[offset - head..span.next - head],
                        span.from,
                        self.format.relative,
                        fraction,
                        c.fraction,
                    );
                    fraction = c.fraction;
                    pos = span.next;
                }
                write(code, self.format, if c.boost { 255 } else { c.pwm });
            }
            if fraction > 0. {
                fragment(
                    code,
                    &source[offset - head..pos - head],
                    [0.; 4],
                    self.format.relative,
                    fraction,
                    1.,
                );
            }
        }
        code.push_str(&source[pos - head..]);
    }
}

// Split only the numeric fields of a generated G1, retaining its original
// precision and modal feed. Round cumulative relative E before subtraction
// so every split contributes to exactly the original number of E units.
fn fragment(out: &mut String, line: &str, from: Position, relative: bool, a: f64, b: f64) {
    let (body, comment) = line
        .trim_end()
        .split_once(" ;")
        .unwrap_or((line.trim_end(), ""));
    for (i, word) in body.split_ascii_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let key = word.as_bytes()[0];
        let Some(k) = axis(key) else {
            out.push_str(word);
            continue;
        };
        let end: f64 = word[1..].parse().unwrap();
        let digits = word.split_once('.').map_or(0, |(_, s)| s.len());
        let value = if relative && key == b'E' {
            super::relative_part(end, digits, a, b)
        } else if b == 1. {
            out.push_str(word);
            continue;
        } else {
            from[k] + (end - from[k]) * b
        };
        write!(out, "{}{value:.digits$}", char::from(key)).unwrap();
    }
    if !comment.is_empty() {
        out.push_str(" ;");
        out.push_str(comment);
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cooling::Cooling;

    fn schedule(lead: f64, kick: f64, relative: bool) -> Schedule {
        Schedule::new(&Motion {
            cooling: Cooling {
                enabled: true,
                advance: lead,
                kickstart: kick,
                ..Cooling::default()
            },
            gcode: Gcode {
                relative,
                ..Gcode::default()
            },
            ..Motion::default()
        })
        .unwrap()
    }

    #[test]
    fn only_overhangs_move_early_and_only_within_the_layer() {
        let line = "G1 X10.000 Y0 Z0 E1.00000 F600\n";
        for (is_wall, expected) in [
            (
                true,
                "G1 X7.500 Y0 Z0 E0.75000 F600\nM106 S153\nG1 X10.000 Y0 Z0 E0.25000 F600\n",
            ),
            (false, "G1 X10.000 Y0 Z0 E1.00000 F600\nM106 S153\n"),
        ] {
            let mut fan = schedule(0.25, 0., true);
            let mut out = line.to_owned();
            fan.request(out.len(), 153, is_wall);
            fan.flush(&mut out, 0);
            assert_eq!(out, expected);
            let start = out.len();
            out.push_str("G1 X11.000 F600\n");
            fan.request(out.len(), 204, true);
            fan.flush(&mut out, start);
            assert_eq!(&out[start..], "M106 S204\nG1 X11.000 F600\n");
        }
    }

    #[test]
    fn absolute_e_reset_arcs_and_three_axis_splits() {
        let mut fan = schedule(-0.5, 0., false);
        let mut code = "G2 X4.000 Y3.000 I2 J0 E20.00000 F600\nG92 E0\nG1 X10.000 Y3.000 Z8.000 E1.00000 F600 ; move\n".to_string();
        fan.request(code.len(), 102, true);
        fan.flush(&mut code, 0);
        assert!(code.ends_with("G92 E0\nG1 X7.000 Y3.000 Z4.000 E0.50000 F600 ; move\nM106 S102\nG1 X10.000 Y3.000 Z8.000 E1.00000 F600 ; move\n"));
        assert_eq!(code.matches("G2 ").count(), 1);
    }

    #[test]
    fn pulse_continues_across_layer_boundaries_and_preserves_wipe_retraction() {
        let mut fan = schedule(0., 1., true);
        let mut out = String::from("G1 X1.000 F600\n");
        fan.request(0, 102, false);
        fan.flush(&mut out, 0);
        assert_eq!(out, "M106 S255\nG1 X1.000 F600\n");
        let start = out.len();
        out.push_str("G1 X7.000 E-0.12345 F600\n");
        fan.request(start, 102, false);
        fan.flush(&mut out, start);
        let values = out[start..]
            .lines()
            .filter_map(|line| line.split_once(" E"))
            .map(|(_, e)| e.split_whitespace().next().unwrap().parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(values.len(), 2);
        assert!((values.iter().sum::<f64>() + 0.12345).abs() < 1e-10);
        assert!(out[start..].starts_with("G1 X4.000 "));
        assert!(out[start..].contains("\nM106 S102\nG1 X7.000 "));
    }

    #[test]
    fn small_increase_and_interrupted_pulse_never_restore_a_stale_target() {
        let mut fan = schedule(0., 1., true);
        let mut out = String::new();
        fan.request(0, 25, false);
        out.push_str("G1 X1.000 F600\n");
        fan.request(out.len(), 204, false);
        out.push_str("G1 X2.000 F600\n");
        fan.request(out.len(), 0, false);
        out.push_str("G1 X22.000 F600\n");
        fan.flush(&mut out, 0);
        assert_eq!(
            out,
            "M106 S25\nG1 X1.000 F600\nM106 S255\nG1 X2.000 F600\nM106 S0\nG1 X22.000 F600\n"
        );
    }
}
