use super::catalog;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Auto,
    Dutch,
    English,
}

impl Language {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dutch => "nl",
            Self::English => "en",
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Preferences {
    selected: Option<String>,
    pub language: Language,
}

const SETTINGS_ERROR: &str = "Could not read or save speech settings.";

impl Preferences {
    pub(crate) fn load(root: &Path) -> Result<Self, &'static str> {
        match fs::read(root.join("settings.json")) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| SETTINGS_ERROR),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(SETTINGS_ERROR),
        }
    }

    pub(crate) fn save(&self, root: &Path) -> Result<(), &'static str> {
        fs::create_dir_all(root).map_err(|_| SETTINGS_ERROR)?;
        let file = tempfile::NamedTempFile::new_in(root).map_err(|_| SETTINGS_ERROR)?;
        serde_json::to_writer(&file, self).map_err(|_| SETTINGS_ERROR)?;
        file.persist(root.join("settings.json"))
            .map_err(|_| SETTINGS_ERROR)?;
        Ok(())
    }

    pub(crate) fn active(&self, root: &Path) -> Option<&'static catalog::Model> {
        self.selected
            .as_deref()
            .and_then(|id| catalog::find(id).ok())
            .filter(|model| model.installed(root))
    }

    pub(crate) fn model_path(&self, root: &Path) -> Option<PathBuf> {
        self.active(root).map(|model| model.path(root)).or_else(|| {
            std::env::var_os("LOOKOUT_WHISPER_MODEL")
                .map(PathBuf::from)
                .filter(|path| path.is_file())
        })
    }

    pub(crate) fn remove(&mut self, root: &Path, id: &str) -> Result<(), &'static str> {
        let model = catalog::find(id)?;
        fs::remove_file(model.path(root)).map_err(|_| "Cannot remove this model.")?;
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
            self.save(root)?;
        }
        Ok(())
    }

    pub(crate) fn select(&mut self, root: &Path, id: &str) -> Result<(), &'static str> {
        let model = catalog::find(id)?;
        if !model.installed(root) {
            return Err("Download this model first.");
        }
        self.selected = Some(id.to_owned());
        self.save(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_catalog_models_can_be_selected_and_restored() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let model = &catalog::MODELS[0];
        let mut settings = Preferences::load(root).unwrap();
        assert!(settings.select(root, "../other").is_err());
        assert!(settings.select(root, model.id).is_err());
        let file = fs::File::create(model.path(root)).unwrap();
        file.set_len(u64::from(model.bytes)).unwrap();
        settings.language = Language::Dutch;
        settings.select(root, model.id).unwrap();
        let mut restored = Preferences::load(root).unwrap();
        assert_eq!(restored.language.code(), "nl");
        assert_eq!(restored.active(root).unwrap().id, model.id);
        restored.remove(root, model.id).unwrap();
        assert!(!model.installed(root));
        assert!(Preferences::load(root).unwrap().selected.is_none());
    }
}
