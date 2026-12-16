use serde::{Deserialize, Serialize};
pub const FIELDS: [&str; 15] = [
    "data",
    "stampante",
    "firmware",
    "ugello_mm",
    "materiale",
    "piatto",
    "slicer_versione",
    "profilo",
    "strumento",
    "quota",
    "nominale_mm",
    "lettura_1_mm",
    "lettura_2_mm",
    "lettura_3_mm",
    "note",
];
pub const QUOTES: [(&str, f64); 5] = [
    ("X", 40.),
    ("Y", 24.),
    ("Z", 4.),
    ("Foro X", 10.),
    ("Foro Y", 10.),
];
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Sheet {
    pub metadata: [String; 10],
    pub values: [[String; 3]; 5],
}
fn number(s: &str) -> Result<f64, String> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
        .ok_or("Letture mancanti o non valide".into())
}
impl Sheet {
    pub fn report(&self) -> Result<String, String> {
        use std::fmt::Write;
        let mut out = String::new();
        let mut hole = 0.;
        for ((name, n), row) in QUOTES.into_iter().zip(&self.values) {
            let mut v = row
                .iter()
                .map(|x| number(x))
                .collect::<Result<Vec<_>, _>>()?;
            v.sort_by(f64::total_cmp);
            let avg = v.iter().sum::<f64>() / 3.;
            writeln!(
                out,
                "{name}  {avg:.3}  {:+.3}  Δ {:.3}",
                avg - n,
                v[2] - v[0]
            )
            .unwrap();
            if name == "Foro X" {
                hole = avg
            }
            if name == "Foro Y" {
                hole = (hole - avg).abs()
            }
        }
        Ok(format!("{out}Differenza diametri {hole:.3} mm"))
    }
    pub fn read(data: &[u8], json: bool) -> Result<Self, String> {
        if data.len() > 1024 * 1024 {
            return Err("Scheda oltre 1 MiB".into());
        }
        if json {
            return serde_json::from_slice(data).map_err(|e| e.to_string());
        }
        let mut s = Self::default();
        let mut seen = [false; 5];
        let delim = if data
            .split(|b| *b == 10)
            .next()
            .unwrap_or_default()
            .contains(&b';')
        {
            b';'
        } else {
            b','
        };
        let mut csv = csv::ReaderBuilder::new().delimiter(delim).from_reader(data);
        if !csv.headers().map_err(|e| e.to_string())?.iter().eq(FIELDS) {
            return Err("Intestazione CSV errata".into());
        }
        for (index, r) in csv.records().enumerate() {
            let r = r.map_err(|e| e.to_string())?;
            let i = QUOTES
                .iter()
                .position(|&(k, _)| k == &r[9])
                .ok_or("Quota ignota")?;
            if seen[i] || number(&r[10])? != QUOTES[i].1 {
                return Err("Duplicato o nominale errato".into());
            }
            seen[i] = true;
            let meta = std::array::from_fn(|k| r[if k == 9 { 14 } else { k }].to_owned());
            if index > 0 && s.metadata != meta {
                return Err("Metadati diversi fra le righe".into());
            }
            s.metadata = meta;
            s.values[i] = std::array::from_fn(|j| r[11 + j].to_owned());
        }
        if seen.contains(&false) {
            return Err("Quote mancanti".into());
        }
        Ok(s)
    }
    pub fn write(&self, json: bool) -> Result<Vec<u8>, String> {
        if json {
            return serde_json::to_vec_pretty(self).map_err(|e| e.to_string());
        }
        let mut w = csv::Writer::from_writer(Vec::new());
        w.write_record(FIELDS).map_err(|e| e.to_string())?;
        for ((k, n), v) in QUOTES.into_iter().zip(&self.values) {
            let mut row = self.metadata[..9].to_vec();
            row.extend([k.into(), n.to_string()]);
            row.extend(v.clone());
            row.push(self.metadata[9].clone());
            w.write_record(row).map_err(|e| e.to_string())?;
        }
        w.into_inner().map_err(|e| e.to_string())
    }
}
