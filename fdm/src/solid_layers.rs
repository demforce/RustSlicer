//! Additional internal solids, indexed from one on the model (excluding the raft).
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SolidLayers {
    text: Arc<str>,
    selection: Selection,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Selection {
    #[default]
    Off,
    Periodic(u32, u32),
    // Sorted, disjoint half-open ranges. Even a very large count need not
    // allocate storage proportional to the layer number or model height.
    Listed(Arc<[(u32, u32)]>),
}

impl SolidLayers {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn contains(&self, layer: usize) -> bool {
        let Ok(layer) = u32::try_from(layer) else {
            return false;
        };
        match &self.selection {
            Selection::Off => false,
            Selection::Periodic(every, count) => layer >= *every && layer % every < *count,
            Selection::Listed(ranges) => {
                let i = ranges.partition_point(|&(_, end)| end <= layer);
                ranges.get(i).is_some_and(|&(start, _)| start <= layer)
            }
        }
    }
}

fn entry(token: &str) -> Result<(u32, u32), String> {
    let parse = |s: &str| {
        let s = s.trim();
        s.parse::<u32>()
            .ok()
            .filter(|&v| v <= i32::MAX as u32 && !s.starts_with('+'))
            .ok_or_else(|| "Usa numeri interi, ad esempio 5, 5#2 oppure 4,9#2,18.".to_string())
    };
    let (start, count) = token.split_once('#').unwrap_or((token, ""));
    Ok((
        parse(start)?,
        if count.trim().is_empty() {
            1
        } else {
            parse(count)?
        },
    ))
}

impl std::str::FromStr for SolidLayers {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let mut pattern = text;
        for quote in ['\'', '"'] {
            if let Some(inner) = text.strip_prefix(quote).and_then(|s| s.strip_suffix(quote)) {
                pattern = inner.trim();
                break;
            }
        }
        let selection = if pattern.is_empty() {
            Selection::Off
        } else if pattern.contains(',') {
            let mut ranges = Vec::new();
            for token in pattern.split(',') {
                let (start, count) = entry(token)?;
                if start > 0 && count > 0 {
                    ranges.push((start, start + count));
                }
            }
            ranges.sort_unstable();
            ranges.dedup_by(|next, prev| {
                if next.0 <= prev.1 {
                    prev.1 = prev.1.max(next.1);
                    true
                } else {
                    false
                }
            });
            Selection::Listed(ranges.into())
        } else {
            match entry(pattern)? {
                (0, _) | (_, 0) => Selection::Off,
                (n, k) => Selection::Periodic(n, k),
            }
        };
        Ok(Self {
            text: text.into(),
            selection,
        })
    }
}
