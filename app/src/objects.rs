use super::*;
use orca_rust_core::mesh::Transform;

type Snapshot = (Scene, [f64; 2]);

#[derive(Default)]
pub(super) struct History {
    past: Vec<Snapshot>,
    future: Vec<Snapshot>,
}

impl Session {
    pub fn desktop() -> Self {
        let profile = Profile::default();
        Self {
            profile: profile.clone(),
            ..Self::new(profile.settings([0.; 2]))
        }
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn inherit_profile(&mut self, other: &Self) {
        debug_assert!(self.non_planar);
        self.profile = other.profile.clone();
    }
    pub fn apply_profile(&mut self, profile: Profile) -> Result<(), String> {
        profile.validate()?;
        if self.profile != profile {
            if !self.non_planar {
                let mut pos = self.settings.position;
                if let Some(mesh) = self.mesh()
                    && pos == self.settings.volume.center_offset(mesh)
                {
                    pos = profile.printer.volume_mm.center_offset(mesh);
                }
                self.settings = profile.settings(pos);
                self.simulation = None;
            }
            self.profile = profile;
        }
        Ok(())
    }
    pub fn volume(&self) -> orca_rust_core::slice::Volume {
        if self.non_planar {
            self.machine.volume
        } else {
            self.settings.volume
        }
    }
    pub fn center_model(&mut self) -> Result<(), String> {
        let mesh = self.mesh().ok_or("Apri un modello.")?;
        let pos = self.volume().center_offset(mesh);
        if self.settings.position != pos {
            self.settings.position = pos;
            self.simulation = None;
        }
        Ok(())
    }
    pub fn placement_error(&self) -> Option<String> {
        self.volume()
            .check_placement(self.mesh()?, self.settings.position)
            .err()
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn replace_scene(&mut self, scene: Scene, center: bool) -> Result<(), String> {
        let mesh = scene.merged()?;
        self.history.past.push((
            std::mem::replace(&mut self.scene, scene),
            self.settings.position,
        ));
        if self.history.past.len() > 12 {
            self.history.past.remove(0);
        }
        self.history.future.clear();
        if center {
            self.settings.position = self.volume().center_offset(&mesh);
        }
        self.mesh = Some(mesh);
        self.process = None;
        self.simulation = None;
        Ok(())
    }
    pub fn can_restore(&self, redo: bool) -> bool {
        if redo {
            !self.history.future.is_empty()
        } else {
            !self.history.past.is_empty()
        }
    }
    pub fn restore(&mut self, redo: bool) -> Result<(), String> {
        let h = &mut self.history;
        let (from, to) = if redo {
            (&mut h.future, &mut h.past)
        } else {
            (&mut h.past, &mut h.future)
        };
        let Some((scene, pos)) = from.pop() else {
            return Ok(());
        };
        let mesh = scene.merged()?;
        to.push((
            std::mem::replace(&mut self.scene, scene),
            self.settings.position,
        ));
        self.mesh = Some(mesh);
        self.settings.position = pos;
        self.process = None;
        self.simulation = None;
        Ok(())
    }
    pub fn transform_item(&mut self, index: usize, transform: Transform) -> Result<(), String> {
        let mut scene = self.scene.clone();
        scene
            .items
            .get_mut(index)
            .ok_or("Oggetto assente")?
            .set_transform(transform)?;
        self.replace_scene(scene, false)
    }
    pub fn arrange(&mut self, mut scene: Scene, gap: f64) -> Result<(), String> {
        let v = self.volume();
        scene.arrange([v.x, v.y], gap, &[])?;
        self.replace_scene(scene, true)
    }
    pub fn add_objects(&mut self, additional: Scene, gap: f64) -> Result<(), String> {
        let mut next = self.scene.clone();
        for item in additional.items {
            next.push(item.name, item.mesh, item.shift)?;
        }
        self.arrange(next, gap)
    }
    pub fn open_geometry(&mut self, data: &[u8], name: &str) -> Result<(), String> {
        let scene = Scene::read(data, name)?;
        let mesh = scene.merged()?;
        if self.is_replay() {
            self.set_non_planar(false);
        }
        self.clear();
        self.scene = scene;
        self.mesh = Some(mesh);
        self.center_model()
    }
    /// The workshop slices a clone of the current mesh. Retain the source
    /// objects and profile so returning to planar mode remains reversible.
    pub fn apply_workshop(&mut self, mut result: Self) {
        result.inherit_profile(self);
        result.history = std::mem::take(&mut self.history);
        result.scene = std::mem::take(&mut self.scene);
        *self = result;
    }
}
