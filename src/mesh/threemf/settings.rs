//! Only part roles and the object name are needed. Ignore printer,
//! filament, or process metadata to the current simulation profile.
use super::{
    SeamBox, SeamTarget, Triangle,
    xml::{attr, id, required, walk},
};
use std::collections::BTreeMap;

use crate::{mesh::SupportVolumeKind, profile::legacy};

#[derive(Clone)]
pub(super) enum Modifier {
    Seam(SeamTarget),
    Support(SupportVolumeKind),
    Negative,
    Infill(BTreeMap<String, String>),
}

pub(super) type Roles = BTreeMap<u32, Option<Modifier>>;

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
                    "negative_part" => Some(Modifier::Negative),
                    "support_enforcer" => Some(Modifier::Support(SupportVolumeKind::Enforcer)),
                    "support_blocker" => Some(Modifier::Support(SupportVolumeKind::Blocker)),
                    "modifier_part" => {
                        modifiers.push(key);
                        None
                    }
                    s if s.starts_with("precise_seam_") => Some(Modifier::Seam(target(s)?)),
                    _ => return Err("Il progetto contiene una parte 3MF non supportata.".into()),
                };
                if roles.len() >= 4096 || roles.insert(key, role).is_some() {
                    return Err("Parti 3MF eccessive o duplicate.".into());
                }
                part = Some(key);
            }
            (b"config/object/part", b"metadata") if selected => {
                let key = part.ok_or("Parte 3MF mancante.")?;
                let Some(name) = attr(tag, b"key")? else {
                    return Ok(());
                };
                if modifiers.last() != Some(&key) {
                    if name == "precise_seam_type" {
                        return Err("Ruolo del modificatore 3MF incoerente.".into());
                    }
                    return Ok(());
                }
                if matches!(
                    name.as_ref(),
                    "name"
                        | "matrix"
                        | "source_file"
                        | "source_object_id"
                        | "source_volume_id"
                        | "source_offset_x"
                        | "source_offset_y"
                        | "source_offset_z"
                        | "source_in_inches"
                        | "source_in_meters"
                ) {
                    return Ok(());
                }
                let value = required(tag, b"value")?;
                let role = roles.get_mut(&key).unwrap();
                if name == "precise_seam_type" && role.is_none() {
                    *role = Some(Modifier::Seam(target(&value)?));
                } else if crate::mesh::InfillVolume::OPTIONS.contains(&legacy::current(&name)) {
                    if value.len() > crate::mesh::InfillVolume::value_limit(legacy::current(&name))
                    {
                        return Err("Parametro del modificatore troppo lungo.".into());
                    }
                    let Modifier::Infill(options) =
                        role.get_or_insert_with(|| Modifier::Infill(BTreeMap::new()))
                    else {
                        return Err("Modificatore 3MF con ruoli misti.".into());
                    };
                    if options
                        .insert(name.into_owned(), value.to_string())
                        .is_some()
                    {
                        return Err("Parametro del modificatore duplicato.".into());
                    }
                } else if !(matches!(role, Some(Modifier::Seam(_)))
                    || name == "extruder" && value == "0")
                {
                    return Err(format!(
                        "Opzione del modificatore 3MF non supportata: {name}"
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    for id in &modifiers {
        if let Some(Some(Modifier::Infill(options))) = roles.get_mut(id) {
            legacy::migrate_modifier(options);
        }
    }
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
