//! Orca's paint_color and Prusa's mmu_segmentation share the triangle
//! subdivision format with seam painting but have extended leaf states.
use super::{
    Mesh, Triangle,
    paint::{MAX_NODES, divide},
};
use std::{collections::BTreeMap, sync::Arc};

const INVALID: &str = "Pittura dei filamenti non valida.";
const HEX: &[u8] = b"0123456789ABCDEF";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilamentMap {
    codes: Arc<BTreeMap<usize, Arc<str>>>,
    digits: usize,
}

fn nibble(bytes: &mut std::iter::Rev<std::slice::Iter<'_, u8>>) -> Result<u8, String> {
    let c = bytes.next().ok_or(INVALID)?;
    HEX.iter()
        .position(|v| v == c)
        .map(|i| i as u8)
        .ok_or_else(|| INVALID.into())
}

fn visit(
    bytes: &mut std::iter::Rev<std::slice::Iter<'_, u8>>,
    triangle: Triangle,
    depth: usize,
    emit: &mut impl FnMut(Triangle, u8),
) -> Result<(), String> {
    let code = nibble(bytes)?;
    if code & 3 == 0 {
        let id = if code == 12 {
            let next = nibble(bytes)?;
            if next == 15 {
                18 + nibble(bytes)?
            } else {
                3 + next
            }
        } else {
            code >> 2
        };
        if id > 32 {
            return Err(INVALID.into());
        }
        emit(triangle, id);
    } else {
        if depth >= 24 || !matches!(code, 1 | 2 | 3 | 5 | 6 | 9 | 10) {
            return Err(INVALID.into());
        }
        // The last child is stored adjacent to its parent.
        for child in divide(triangle, code)
            .into_iter()
            .take(1 + (code & 3) as usize)
            .rev()
        {
            visit(bytes, child, depth + 1, emit)?;
        }
    }
    Ok(())
}

impl FilamentMap {
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }
    pub fn faces(&self) -> impl Iterator<Item = usize> + '_ {
        self.codes.keys().copied()
    }
    pub fn code(&self, face: usize) -> Option<&str> {
        self.codes.get(&face).map(AsRef::as_ref)
    }
    pub fn set_code(&mut self, face: usize, code: &str) -> Result<(), String> {
        let digits = self.digits - self.code(face).map_or(0, str::len);
        if code == "0" {
            Arc::make_mut(&mut self.codes).remove(&face);
            self.digits = digits;
            return Ok(());
        }
        if code.len() > MAX_NODES - digits {
            return Err("Troppi dati di pittura dei filamenti.".into());
        }
        let mut bytes = code.as_bytes().iter().rev();
        visit(&mut bytes, [[0.; 3]; 3], 0, &mut |_, _| {})?;
        if bytes.next().is_some() {
            return Err(INVALID.into());
        }
        Arc::make_mut(&mut self.codes).insert(face, Arc::from(code));
        self.digits = digits + code.len();
        Ok(())
    }
    pub fn set(&mut self, face: usize, slot: u8) -> Result<(), String> {
        let digit = |i: u8| HEX[i as usize] as char;
        let code = match slot {
            0..=2 => digit(slot * 4).to_string(),
            3..=17 => format!("{}C", digit(slot - 3)),
            18..=32 => format!("{}FC", digit(slot - 18)),
            _ => return Err("Filamento fuori intervallo (0–32).".into()),
        };
        self.set_code(face, &code)
    }
    pub(super) fn append_at(&mut self, map: &Self, offset: usize) -> Result<(), String> {
        if self.digits + map.digits > MAX_NODES {
            return Err("Troppi dati di pittura dei filamenti.".into());
        }
        self.digits += map.digits;
        Arc::make_mut(&mut self.codes)
            .extend(map.codes.iter().map(|(i, c)| (i + offset, c.clone())));
        Ok(())
    }
}

impl Mesh {
    pub fn filament_map(&self) -> &FilamentMap {
        &self.filaments
    }
    pub fn set_filament_paint(&mut self, map: FilamentMap) -> Result<(), String> {
        if map
            .codes
            .last_key_value()
            .is_some_and(|(&i, _)| i >= self.face_count())
        {
            return Err("Indice della faccia fuori dai limiti del modello.".into());
        }
        self.filaments = map;
        Ok(())
    }
    pub fn visit_filament_face(&self, face: usize, mut emit: impl FnMut(Triangle, u8)) {
        if let Some(&t) = self.faces.get(face) {
            if let Some(code) = self.filaments.code(face) {
                visit(&mut code.as_bytes().iter().rev(), t, 0, &mut emit)
                    .expect("validated filament code");
            } else {
                emit(t, 0);
            }
        }
    }
}
