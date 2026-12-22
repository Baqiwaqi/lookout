use crate::speech::{Language, Preferences, catalog, download};
use serde::Serialize;
use std::{path::PathBuf, sync::Mutex};
use tauri::{Manager, State, Window, ipc::Channel};
use tokio::sync::watch;

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct SpeechModel {
    id: &'static str,
    name: &'static str,
    bytes: u32,
    installed: bool,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SpeechSettings {
    models: Vec<SpeechModel>,
    selected: Option<String>,
    external: bool,
    language: Language,
}

#[derive(Default)]
pub struct Download(Mutex<Option<watch::Sender<()>>>);

impl Download {
    fn begin(&self, cancel: watch::Sender<()>) -> Result<(), &'static str> {
        let mut active = self.0.lock().unwrap();
        if active.is_some() {
            return Err("Another download is running.");
        }
        *active = Some(cancel);
        Ok(())
    }
}

#[tauri::command]
pub fn speech_settings(window: Window) -> Result<SpeechSettings, &'static str> {
    let root = directory(&window)?;
    let settings = Preferences::load(&root)?;
    let models = catalog::MODELS
        .iter()
        .map(|model| SpeechModel {
            id: model.id,
            name: model.name,
            bytes: model.bytes,
            installed: model.installed(&root),
        })
        .collect();
    let selected = settings.active(&root).map(|model| model.id.to_owned());
    let external = selected.is_none() && settings.model_path(&root).is_some();
    Ok(SpeechSettings {
        models,
        selected,
        external,
        language: settings.language,
    })
}

#[tauri::command]
pub fn set_speech_language(window: Window, language: Language) -> Result<(), &'static str> {
    let root = directory(&window)?;
    let mut settings = Preferences::load(&root)?;
    settings.language = language;
    settings.save(&root)
}

#[tauri::command]
pub fn select_speech_model(window: Window, id: String) -> Result<(), &'static str> {
    let root = directory(&window)?;
    Preferences::load(&root)?.select(&root, &id)
}

#[tauri::command]
pub async fn download_speech_model(
    window: Window,
    state: State<'_, Download>,
    id: String,
    progress: Channel<u32>,
) -> Result<(), &'static str> {
    let root = directory(&window)?;
    let model = catalog::find(&id)?;
    let (cancel, mut cancelled) = watch::channel(());
    state.begin(cancel)?;
    let result = tokio::select! {
        _ = cancelled.changed() => Ok(false),
        result = download::install(&root, model, |percent| { let _ = progress.send(percent); }) => result.map(|()| true),
    };
    state.0.lock().unwrap().take();
    if result? {
        let mut settings = Preferences::load(&root)?;
        if settings.model_path(&root).is_none() {
            settings.select(&root, &id)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn cancel_speech_download(state: State<'_, Download>) {
    if let Some(cancel) = &*state.0.lock().unwrap() {
        let _ = cancel.send(());
    }
}

#[tauri::command]
pub fn remove_speech_model(window: Window, id: String) -> Result<(), &'static str> {
    let root = directory(&window)?;
    Preferences::load(&root)?.remove(&root, &id)
}

pub(crate) fn directory(window: &Window) -> Result<PathBuf, &'static str> {
    window
        .path()
        .app_data_dir()
        .map(|root| root.join("speech"))
        .map_err(|_| "Cannot find Lookout data folder.")
}
