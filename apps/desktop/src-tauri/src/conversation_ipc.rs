use crate::{
    conversation::{Conversation, Outcome},
    desktop_overlay::{self, Layout},
    screen_consent,
};
use lookout_inference::{Chat, CodexTurn};
use lookout_observation::DesktopCapture;
use serde::{Deserialize, Serialize};
use std::env;
use tauri::{Manager, Window, ipc::Channel};

#[derive(Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct AskRequest {
    pub question: String,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskOutcome {
    Delta {
        text: String,
    },
    Answer {
        text: String,
        used_screen: bool,
        marker: Option<String>,
    },
    Cancelled,
    Error {
        code: AskErrorCode,
    },
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AskErrorCode {
    EmptyQuestion,
    Busy,
    ModelNotConfigured,
    CodexFailed,
    CaptureFailed,
    RequestFailed,
}

impl From<Outcome> for AskOutcome {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Answer {
                text,
                used_screen,
                marker,
            } => Self::Answer {
                text,
                used_screen,
                marker: marker.map(|m| m.preview),
            },
            Outcome::Cancelled => Self::Cancelled,
            Outcome::CaptureFailed => Self::Error {
                code: AskErrorCode::CaptureFailed,
            },
            Outcome::RequestFailed => Self::Error {
                code: AskErrorCode::RequestFailed,
            },
        }
    }
}

pub enum Agent {
    Codex,
    Chat { server: String, model: Chat },
    Unconfigured,
}

impl Agent {
    pub fn configured() -> Self {
        match env::var("LOOKOUT_AGENT").as_deref() {
            Ok("codex") => return Self::Codex,
            Ok("chat") | Err(env::VarError::NotPresent) => {}
            _ => return Self::Unconfigured,
        }
        let Ok(name) = env::var("LOOKOUT_MODEL") else {
            return Self::Unconfigured;
        };
        let server =
            env::var("LOOKOUT_BASE_URL").unwrap_or_else(|_| "http://127.0.0.1:11434/v1".into());
        if !name.trim().is_empty()
            && let Ok(model) = Chat::new(&server, name, env::var("LOOKOUT_API_KEY").ok())
        {
            return Self::Chat { server, model };
        }
        Self::Unconfigured
    }
}

#[tauri::command]
pub fn agent_name(agent: tauri::State<'_, Agent>) -> &'static str {
    match agent.inner() {
        Agent::Codex => "Codex · OpenAI",
        Agent::Chat { .. } => "Chat",
        Agent::Unconfigured => "No model",
    }
}

#[tauri::command]
pub fn ask(window: Window, request: AskRequest, outcome: Channel<AskOutcome>) {
    start(window, request, outcome, false);
}

#[tauri::command]
pub fn ask_with_screen(window: Window, request: AskRequest, outcome: Channel<AskOutcome>) {
    start(window, request, outcome, true);
}

#[tauri::command]
pub fn stop(state: tauri::State<'_, Conversation>, id: u32) {
    state.cancel(Some(id));
}

#[tauri::command]
pub fn dismiss_overlay() {
    desktop_overlay::dismiss();
}

fn start(window: Window, request: AskRequest, outcome: Channel<AskOutcome>, screen: bool) {
    let fail = |code| {
        let _ = outcome.send(AskOutcome::Error { code });
    };
    if request.question.trim().is_empty() {
        return fail(AskErrorCode::EmptyQuestion);
    }
    let agent = window.state::<Agent>();
    let server = match agent.inner() {
        Agent::Codex => "OpenAI via Codex",
        Agent::Chat { server, .. } => server.as_str(),
        Agent::Unconfigured => return fail(AskErrorCode::ModelNotConfigured),
    };
    let Some(turn) = window.state::<Conversation>().start(outcome.id()) else {
        return fail(AskErrorCode::Busy);
    };
    desktop_overlay::dismiss();
    let source = match capture_source(screen, || {
        window.is_focused().unwrap_or(false)
            && window
                .gtk_window()
                .is_ok_and(|parent| screen_consent::confirm(&parent, server))
    }) {
        Ok(source) => source,
        Err(cancelled) => {
            drop(turn);
            let _ = outcome.send(cancelled);
            return;
        }
    };
    let layout = source.as_ref().and_then(|_| Layout::current());
    tauri::async_runtime::spawn(async move {
        let agent = window.state::<Agent>();
        let reply = match agent.inner() {
            Agent::Codex => {
                let stream = outcome.clone();
                let codex = CodexTurn::new(move |delta| {
                    let _ = stream.send(AskOutcome::Delta {
                        text: delta.to_owned(),
                    });
                });
                turn.ask(&codex, source.as_ref(), &request.question).await
            }
            Agent::Chat { model, .. } => turn.ask(model, source.as_ref(), &request.question).await,
            Agent::Unconfigured => unreachable!(),
        };
        if let Outcome::Answer {
            marker: Some(marker),
            ..
        } = &reply
            && let Some(layout) = layout
            && let Some(size) = source.and_then(|s| s.original_size())
            && let Some(position) = layout.locate(size, marker)
        {
            let parent = window.clone();
            let _ = window.run_on_main_thread(move || {
                if let Ok(gtk) = parent.gtk_window() {
                    desktop_overlay::show(&gtk, layout, position);
                }
            });
        }
        let result = match reply {
            Outcome::RequestFailed if matches!(agent.inner(), Agent::Codex) => AskOutcome::Error {
                code: AskErrorCode::CodexFailed,
            },
            reply => reply.into(),
        };
        let _ = outcome.send(result);
    });
}

fn capture_source(
    screen: bool,
    confirm: impl FnOnce() -> bool,
) -> Result<Option<DesktopCapture>, AskOutcome> {
    if !screen {
        return Ok(None);
    }
    if !confirm() {
        return Err(AskOutcome::Cancelled);
    }
    Ok(Some(DesktopCapture::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn only_a_confirmed_screen_request_gets_a_capture_source() {
        assert!(matches!(
            capture_source(false, || panic!("Unexpected prompt")),
            Ok(None)
        ));
        assert!(matches!(
            capture_source(true, || false),
            Err(AskOutcome::Cancelled)
        ));
        assert!(matches!(capture_source(true, || true), Ok(Some(_))));
    }

    #[test]
    fn webview_can_send_only_the_question() {
        let request = from_value::<AskRequest>(json!({"question": "Where does it go?"})).unwrap();
        assert_eq!(request.question, "Where does it go?");

        for input in [
            json!({"question": "Where?", "history": []}),
            json!({"question": "Where?", "screen": true}),
            json!({"question": "Where?", "apiKey": "fixture"}),
        ] {
            assert!(AskRequest::deserialize(&input).is_err(), "{input}");
        }
    }
}
