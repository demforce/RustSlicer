//! Resolve virtual filament IDs before the physical change and purge planner.
//! Slots in the JSON recipe start at one. Planner and report IDs start at zero.
mod curve;

use super::{BTreeMap, Config, Details, Job, Layer, Value, json};
use curve::Curve;
type Key = (usize, Option<usize>);

struct Gradient {
    start: f64,
    end: f64,
    curve: Option<Curve>,
}

struct Recipe {
    components: Vec<usize>,
    weights: Vec<f64>,
    gradient: Option<Gradient>,
    per_part: bool,
    same_type: bool,
}

fn snap(r: f64) -> f64 {
    (1..=10)
        .map(|q| q as f64)
        .map(|q| (r * q).round() / q)
        .min_by(|a, b| (a - r).abs().total_cmp(&(b - r).abs()))
        .unwrap()
}

fn ratios(text: &str, key: &str) -> Result<Vec<f64>, String> {
    text.split(',')
        .map(|s| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.)
                .ok_or_else(|| format!("{key} richiede proporzioni positive."))
        })
        .collect()
}

impl Recipe {
    fn parse(f: &Details, config: &Config, split: bool) -> Result<Self, String> {
        let physical = config
            .filaments
            .iter()
            .filter(|f| f.settings.get("filament_is_mixed") != "1")
            .count();
        let mut components = vec![];
        for item in f.get("filament_mixed_components").split(',') {
            let id = item
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|id| id.checked_sub(1))
                .filter(|&id| {
                    id < physical
                        && !components.contains(&id)
                        && config.filaments[id].settings.get("filament_is_mixed") != "1"
                })
                .ok_or(
                    "filament_mixed_components richiede indici fisici distinti a partire da 1.",
                )?;
            components.push(id);
        }
        let count = components.len();
        if count < 2 {
            return Err("filament_mixed_components richiede almeno due materiali.".into());
        }
        let key = "filament_mixed_sublayer_ratios";
        let mut weights = if f.get(key).is_empty() {
            vec![1.; count]
        } else {
            ratios(f.get(key), key)?
        };
        if weights.len() != count {
            return Err(format!("{key} richiede {count} proporzioni."));
        }
        let normalize = |weights: &mut Vec<f64>| -> Result<(), String> {
            let sum: f64 = weights.iter().sum();
            if !sum.is_finite() || sum <= 0. {
                return Err(format!("Somma non valida per {key}."));
            }
            for w in weights {
                *w /= sum;
            }
            Ok(())
        };
        normalize(&mut weights)?;
        if !split {
            weights.iter_mut().for_each(|w| *w = snap(*w));
            if weights.iter().all(|w| *w == 0.) {
                weights.fill(1.);
            }
            normalize(&mut weights)?;
        }
        let gradient = if f.get("filament_mixed_gradient") == "1" {
            if count != 2 {
                return Err("filament_mixed_gradient richiede due componenti.".into());
            }
            let key = "filament_mixed_gradient_range";
            let (start, end) = if f.get(key).is_empty() {
                (0.1, 0.9)
            } else {
                let values = ratios(f.get(key), key)?;
                if values.len() != 2 || values.iter().any(|&v| v as f32 >= 1. || v as f32 <= 0.) {
                    return Err(format!("{key} richiede due proporzioni fra 0 e 1 esclusi."));
                }
                (values[0] as f32 as f64, values[1] as f32 as f64)
            };
            Some(Gradient {
                start,
                end,
                curve: Curve::parse(f.get("filament_mixed_gradient_curve"))?,
            })
        } else {
            None
        };
        let per_part =
            split && gradient.is_some() && f.get("filament_mixed_gradient_per_part") == "1";
        let material = |slot: usize| match config.filaments[slot].settings.get("filament_type") {
            "" => "PLA",
            t => t,
        };
        let same_type = components
            .iter()
            .all(|&id| material(id) == material(components[0]));
        Ok(Self {
            same_type,
            components,
            weights,
            gradient,
            per_part,
        })
    }

    fn whole(&self, first: bool, mm: f64, deficit: &mut Vec<i64>) -> usize {
        // Integer deficit round-robin weighted by actual layer height.
        let units = (mm * 1e6).round() as i64;
        deficit.resize(self.components.len(), 0);
        let mut best = 0;
        for (i, &weight) in self.weights.iter().enumerate() {
            let w = if first && let Some(g) = &self.gradient {
                if i == 0 { g.start } else { 1. - g.start }
            } else {
                weight
            };
            deficit[i] += (w * units as f64).round() as i64;
            if deficit[i] > deficit[best] {
                best = i;
            }
        }
        deficit[best] -= units;
        self.components[best]
    }

    fn parts(&self, index: usize, len: usize) -> Vec<(usize, f64)> {
        let mut parts: Vec<_> = if let Some(g) = &self.gradient {
            let t = (index as f64 + 0.5) / len as f64;
            let r = g
                .curve
                .as_ref()
                .map_or_else(|| g.start + (g.end - g.start) * t, |c| c.sample(t));
            // If sorting would bury the dominant color on the visible top,
            // leave the last layer of this run entirely in that color.
            let dominant = usize::from(r < 0.5);
            if index + 1 == len && self.components[dominant] < self.components[1 - dominant] {
                return vec![(self.components[dominant], 1.)];
            }
            vec![(self.components[0], r), (self.components[1], 1. - r)]
        } else {
            self.components
                .iter()
                .copied()
                .zip(self.weights.iter().copied())
                .collect()
        };
        parts.sort_unstable_by_key(|p| p.0);
        parts
    }
}

#[derive(Default)]
pub(super) struct Mixer {
    split: bool,
    recipes: BTreeMap<usize, Recipe>,
}

#[derive(Default)]
pub(super) struct MixLayer {
    groups: BTreeMap<Key, Vec<(usize, f64)>>,
    height: f64,
}

impl MixLayer {
    pub fn portions(&self, id: usize, part: usize) -> Option<&[(usize, f64)]> {
        self.groups
            .get(&(id, None))
            .or_else(|| self.groups.get(&(id, Some(part))))
            .map(Vec::as_slice)
    }
    pub fn report(&self) -> Value {
        Value::Array(
            self.groups
                .iter()
                .map(|(&(slot, part), parts)| {
                    let components = parts
                        .iter()
                        .map(|&(id, r)| json!({"slot":id,"fraction":r,"height_mm":r*self.height}))
                        .collect::<Vec<_>>();
                    json!({"slot":slot,"part":part,"height_mm":self.height,"components":components})
                })
                .collect(),
        )
    }

    // Stable topological ordering after the flush optimizer. Each group is
    // sorted by physical ID, so dependencies cannot form a cycle.
    pub fn enforce(&self, order: &mut [usize]) {
        if !self.groups.values().any(|v| v.len() > 1) {
            return;
        }
        let mut before = [0u64; 64];
        for parts in self.groups.values() {
            for p in parts.windows(2) {
                before[p[1].0] |= 1u64 << p[0].0;
            }
        }
        let mut done = 0u64;
        for i in 0..order.len() {
            let j = order[i..]
                .iter()
                .position(|&id| before[id] & !done == 0)
                .unwrap();
            order[i..=i + j].rotate_right(1);
            done |= 1u64 << order[i];
        }
    }
}

pub(super) struct Schedule {
    pub physical: Vec<Vec<usize>>,
    pub layers: Vec<MixLayer>,
    pub info: Value,
}

impl Mixer {
    pub fn parse(c: &Config, profile: &Value) -> Result<Self, String> {
        let mut recipes = BTreeMap::new();
        let split = c.machine.get("enable_mixed_color_sublayer") == "1";
        let n = c.filaments.len();
        // Keep the historical flag-only form for unused virtual slots.
        let specified = c.filaments.iter().any(|f| {
            let d = &f.settings;
            !d.get("filament_mixed_components").is_empty()
                || !d.get("filament_mixed_sublayer_ratios").is_empty()
                || d.get("filament_mixed_gradient") == "1"
        });
        if !specified {
            return Ok(Self::default());
        }
        let require = |key: &str| {
            if profile
                .get(key)
                .and_then(Value::as_array)
                .is_some_and(|v| v.len() == n)
            {
                Ok(())
            } else {
                Err(format!(
                    "{key} richiede una voce per ciascuno dei {n} filamenti."
                ))
            }
        };
        for key in [
            "filament_is_mixed",
            "filament_mixed_components",
            "filament_mixed_sublayer_ratios",
        ] {
            require(key)?;
        }
        if c.filaments
            .iter()
            .any(|f| f.settings.get("filament_mixed_gradient") == "1")
        {
            require("filament_mixed_gradient")?;
            require("filament_mixed_gradient_range")?;
        }
        if c.filaments
            .iter()
            .any(|f| !f.settings.get("filament_mixed_gradient_curve").is_empty())
        {
            require("filament_mixed_gradient_curve")?;
        }
        for (i, f) in c.filaments.iter().enumerate() {
            if f.settings.get("filament_is_mixed") == "1" {
                let recipe = Recipe::parse(&f.settings, c, split)
                    .map_err(|e| format!("Filamento {}. {e}", i + 1))?;
                recipes.insert(i, recipe);
            }
        }
        if recipes.is_empty() {
            return Err("Per le miscele attiva filament_is_mixed.".into());
        }
        Ok(Self { recipes, split })
    }
    pub fn contains(&self, id: usize) -> bool {
        self.recipes.contains_key(&id)
    }
    pub fn per_part(&self) -> bool {
        self.recipes.values().any(|r| r.per_part)
    }

    pub fn schedule(
        &self,
        used: &[Vec<usize>],
        geometry: &[Layer],
        job: Option<&Job>,
        profile: &Value,
    ) -> Result<Option<Schedule>, String> {
        if self.recipes.is_empty() || !used.iter().flatten().any(|&id| self.contains(id)) {
            return Ok(None);
        }
        let height = |key: &str, default: f64| -> Result<f64, String> {
            let Some(v) = profile.get(key) else {
                return Ok(default);
            };
            v.as_str()
                .unwrap_or(&v.to_string())
                .parse::<f64>()
                .ok()
                .filter(|&v| v > 0. && v <= 1000.)
                .ok_or_else(|| format!("{key} non valido."))
        };
        let (first, normal) = if job.is_none() {
            let h = height("layer_height", 0.2)?;
            (height("initial_layer_print_height", h)?, h)
        } else {
            (0., 0.)
        };
        let mut appearances = BTreeMap::<Key, Vec<usize>>::new();
        let mut layers = Vec::with_capacity(used.len());
        let mut physical = Vec::with_capacity(used.len());
        for (i, ids) in used.iter().enumerate() {
            let mut plain = vec![];
            let mut seen = 0u64;
            for &id in ids {
                if id >= 64 || seen & (1u64 << id) != 0 {
                    return Err(format!("Strato {}. T{id} assente o ripetuto.", i + 1));
                }
                seen |= 1u64 << id;
                if let Some(recipe) = self.recipes.get(&id) {
                    let mut owners = 0u64;
                    if recipe.per_part
                        && i > 0
                        && let Some(layer) = geometry.get(i)
                    {
                        for p in &layer.paths {
                            if p.slot == id {
                                owners |= 1u64 << p.part;
                            }
                        }
                    }
                    if owners == 0 {
                        appearances.entry((id, None)).or_default().push(i);
                    }
                    while owners != 0 {
                        let part = owners.trailing_zeros() as usize;
                        appearances.entry((id, Some(part))).or_default().push(i);
                        owners &= owners - 1;
                    }
                } else {
                    plain.push(id);
                }
            }
            physical.push(plain);
            let mm = job.map_or(if i == 0 { first } else { normal }, |j| {
                j.layers[i].thickness
            });
            layers.push(MixLayer {
                height: mm,
                ..Default::default()
            });
        }
        let mut warnings = vec![];
        for ((id, part), indices) in appearances {
            let recipe = &self.recipes[&id];
            if !recipe.same_type {
                return Err(format!(
                    "T{id} mescola componenti con valori di filament_type diversi."
                ));
            }
            if !self.split && recipe.gradient.is_some() {
                warnings.push(format!(
                    "T{id} usa strati interi. Attiva enable_mixed_color_sublayer per il gradiente."
                ));
            }
            let mut deficit = vec![];
            let mut start = 0;
            while start < indices.len() {
                let mut end = start + 1;
                // Layer zero is never counted in gradient progress.
                if indices[start] > 0 {
                    while end < indices.len() && indices[end] == indices[end - 1] + 1 {
                        end += 1;
                    }
                }
                for (j, &i) in indices[start..end].iter().enumerate() {
                    let layer = &mut layers[i];
                    let parts = if i == 0 || !self.split {
                        vec![(recipe.whole(i == 0, layer.height, &mut deficit), 1.)]
                    } else {
                        recipe.parts(j, end - start)
                    };
                    physical[i].extend(parts.iter().map(|p| p.0));
                    layer.groups.insert((id, part), parts);
                }
                start = end;
            }
        }
        for ids in &mut physical {
            ids.sort_unstable();
            ids.dedup();
        }
        Ok(Some(Schedule {
            physical,
            layers,
            info: json!({"sublayers":self.split,"warnings":warnings}),
        }))
    }
}
