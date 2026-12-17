use crate::{dictation::Dictation, local_speech::dictate};
use serde::Serialize;
use std::{env, path::PathBuf};
use tauri::{Manager, State, Window, ipc::Channel};

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DictationOutcome {
    Transcript { text: String },
    Failed { message: String },
    Cancelled,
}

#[tauri::command]
pub fn start_dictation(
    window: Window,
    outcome: Channel<DictationOutcome>,
) -> Result<(), &'static str> {
    if !window.is_focused().unwrap_or(false) {
        return Err("Focus Lookout to dictate.");
    }
    let model = env::var_os("LOOKOUT_WHISPER_MODEL")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .ok_or("Set LOOKOUT_WHISPER_MODEL to a local model file.")?;
    let id = outcome.id();
    let released = window.state::<Dictation>().start(id)?;
    tauri::async_runtime::spawn(async move {
        let result = dictate(&model, released).await;
        let message = if window.state::<Dictation>().remove(id) {
            match result {
                Ok(text) => DictationOutcome::Transcript { text },
                Err(message) => DictationOutcome::Failed {
                    message: message.to_owned(),
                },
            }
        } else {
            DictationOutcome::Cancelled
        };
        let _ = outcome.send(message);
    });
    Ok(())
}

#[tauri::command]
pub fn release_dictation(state: State<'_, Dictation>, id: u32) {
    state.release(id);
}

#[tauri::command]
pub fn cancel_dictation(state: State<'_, Dictation>, id: u32) {
    state.remove(id);
}
