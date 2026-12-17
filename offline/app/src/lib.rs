use orca_rust_core::{
    job::{Job, Settings, WallMode},
    mesh::{Mesh, Transform},
    profile::Profile,
    slice::Point2,
};

struct Model {
    source: Mesh,
    current: Mesh,
    transform: Transform,
}

pub struct Session {
    profile: Profile,
    position: Point2,
    model: Option<Model>,
    job: Option<Job>,
}

impl Session {
    pub fn new(settings: Settings) -> Self {
        Self {
            profile: Profile::from_settings(settings, WallMode::Fixed),
            position: settings.position,
            model: None,
            job: None,
        }
    }

    pub fn with_profile(profile: Profile, position: Point2) -> Result<Self, String> {
        profile.validate()?;
        Ok(Self {
            profile,
            position,
            model: None,
            job: None,
        })
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn apply_profile(&mut self, profile: Profile) -> Result<(), String> {
        profile.validate()?;
        if self.profile != profile {
            self.profile = profile;
            self.job = None;
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.model = None;
        self.job = None;
    }

    pub fn import(&mut self, data: &[u8]) -> Result<(), String> {
        self.clear();
        let source = Mesh::from_stl(data)?;
        self.model = Some(Model {
            current: source.clone(),
            source,
            transform: Transform::default(),
        });
        Ok(())
    }

    pub fn settings(&self) -> Settings {
        self.profile.settings(self.position)
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.position = settings.position;
        self.profile.printer.volume_mm = settings.volume;
        self.profile.process.layer_height_mm = settings.height;
        self.profile.process.line_width_mm = settings.width;
        self.job = None;
    }

    pub fn wall_mode(&self) -> WallMode {
        self.profile.process.wall_mode
    }

    pub fn set_wall_mode(&mut self, mode: WallMode) {
        if self.wall_mode() != mode {
            self.profile.process.wall_mode = mode;
            self.job = None;
        }
    }

    pub fn prepare(&mut self) -> Result<(), String> {
        self.job = None;
        let mesh = self.mesh().ok_or("Apri prima un modello STL.")?;
        self.job = Some(Job::prepare_with_profile(
            mesh,
            &self.profile,
            self.position,
        )?);
        Ok(())
    }

    pub fn mesh(&self) -> Option<&Mesh> {
        self.model.as_ref().map(|m| &m.current)
    }

    pub fn transform(&self) -> Option<Transform> {
        self.model.as_ref().map(|m| m.transform)
    }

    pub fn set_transform(&mut self, transform: Transform) -> Result<(), String> {
        let model = self.model.as_mut().ok_or("Apri prima un modello STL.")?;
        if transform != model.transform {
            model.current = model.source.transformed(transform)?;
            model.transform = transform;
            self.job = None;
        }
        Ok(())
    }

    pub fn center_model(&mut self) -> Result<(), String> {
        let mesh = self.mesh().ok_or("Apri prima un modello STL.")?;
        let offset = self.profile.printer.volume_mm.center_offset(mesh);
        if offset != self.position {
            self.position = offset;
            self.job = None;
        }
        Ok(())
    }

    pub fn placement_error(&self) -> Option<String> {
        self.profile
            .printer
            .volume_mm
            .check_placement(self.mesh()?, self.position)
            .err()
    }

    pub fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }
}
