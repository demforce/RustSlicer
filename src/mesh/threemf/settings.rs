//! Only part roles and the object name are needed. Ignore printer,
//! filament, or process metadata to the current simulation profile.
use super::{
    SeamBox, SeamTarget, Triangle,
    xml::{attr, id, required, walk},
};
use std::collections::BTreeMap;

pub(super) type Roles = BTreeMap<u32, Option<SeamTarget>>;

fn target(s: &str) -> Result<SeamTarget, String> {
    Ok(match s {
        "precise_seam_left" => SeamTarget::Left,
        "precise_seam_center" => SeamTarget::Center,
        "precise_seam_right" => SeamTarget::Right,
        "precise_seam_enforced" => SeamTarget::Enforced,
        "precise_seam_blocked" => SeamTarget::Blocked,
        "precise_seam_neutral" => SeamTarget::Neutral,
        _ => return Err("Tipo di giunzione 3MF non supportato.".into()),
    })
}
pub(super) fn roles(data: &[u8], object: u32) -> Result<(Roles, Option<String>), String> {
    let mut label = None;
    let mut roles = Roles::new();
    let mut selected = false;
    let mut part = None;
    let mut modifiers = Vec::new();
    walk(data, b"config", |parent, name, tag| {
        match (parent, name) {
            (b"config", b"object") => {
                selected = id(tag, b"id")? == object;
                part = None;
            }
            (b"config/object", b"metadata")
                if selected && attr(tag, b"key")?.as_deref() == Some("name") =>
            {
                label = attr(tag, b"value")?.map(|n| n.into_owned());
            }
            (b"config/object", b"part") if selected => {
                let key = id(tag, b"id")?;
                if attr(tag, b"last_triangle_id")?
                    .as_deref()
                    .is_some_and(|s| s != "0")
                {
                    return Err("Parti 3MF per intervallo di facce non supportate.".into());
                }
                let role = match attr(tag, b"subtype")?.as_deref().unwrap_or("normal_part") {
                    "normal_part" => None,
                    "modifier_part" => {
                        modifiers.push(key);
                        None
                    }
                    s if s.starts_with("precise_seam_") => Some(target(s)?),
                    _ => return Err("Il progetto contiene una parte 3MF non supportata.".into()),
                };
                if roles.len() >= 4096 || roles.insert(key, role).is_some() {
                    return Err("Parti 3MF eccessive o duplicate.".into());
                }
                part = Some(key);
            }
            (b"config/object/part", b"metadata")
                if selected && attr(tag, b"key")?.as_deref() == Some("precise_seam_type") =>
            {
                let key = part.ok_or("Parte 3MF mancante.")?;
                if modifiers.last() != Some(&key) {
                    return Err("Ruolo del modificatore 3MF incoerente.".into());
                }
                roles.insert(key, Some(target(&required(tag, b"value")?)?));
            }
            _ => {}
        }
        Ok(())
    })?;
    if modifiers.iter().any(|k| roles[k].is_none()) {
        return Err("Il 3MF contiene un modificatore non supportato.".into());
    }
    Ok((roles, label))
}

// Accept only closed boxes. A bounding box of an arbitrary modifier
// would silently enforce a seam over the wrong area.
pub(super) fn seam_box(faces: Vec<Triangle>, target: SeamTarget) -> Result<SeamBox, String> {
    let err = "Il volume di giunzione 3MF deve essere un parallelepipedo allineato agli assi del modello.";
    let mesh = super::Mesh::validate(faces)?;
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for v in mesh.triangles().iter().flatten() {
        for i in 0..3 {
            min[i] = min[i].min(v[i]);
            max[i] = max[i].max(v[i]);
        }
    }
    let mut corners = 0u8;
    for face in mesh.triangles() {
        let mut common = 0x3f;
        for v in face {
            let mut sides = 0u8;
            let mut index = 0;
            for i in 0..3 {
                if (v[i] - min[i]).abs() < 1e-7 {
                    sides |= 1 << (2 * i);
                }
                if (v[i] - max[i]).abs() < 1e-7 {
                    sides |= 2 << (2 * i);
                    index |= 1 << i;
                }
            }
            if sides.count_ones() == 3 {
                corners |= 1 << index;
            }
            common &= sides;
        }
        if common == 0 {
            return Err(err.into());
        }
    }
    if corners != 255 {
        return Err(err.into());
    }
    Ok(SeamBox { min, max, target })
}
