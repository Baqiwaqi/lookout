use crate::{
    click_ipc::{Clicks, InputAction, Target},
    conversation::{Conversation, Outcome},
    desktop_overlay::{self, Layout},
    live_screen::LiveScreen,
    screen_consent,
};
use lookout::Point;
use lookout_inference::{Chat, CodexTurn, LocalVision};
use lookout_observation::DesktopCapture;
use serde::{Deserialize, Serialize};
use std::{env, time::Instant};
use tauri::{Manager, Window, ipc::Channel};
use tokio::sync::watch;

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
        click_id: Option<String>,
        proposal: Option<InputAction>,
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
    LiveUnavailable,
    LocalFailed,
    RequestFailed,
}

fn outcome_without_marker(outcome: Outcome, codex: bool) -> AskOutcome {
    match outcome {
        Outcome::Answer {
            text, used_screen, ..
        } => AskOutcome::Answer {
            text,
            used_screen,
            marker: None,
            click_id: None,
            proposal: None,
        },
        Outcome::Cancelled => AskOutcome::Cancelled,
        Outcome::CaptureFailed => AskOutcome::Error {
            code: AskErrorCode::CaptureFailed,
        },
        Outcome::RequestFailed => AskOutcome::Error {
            code: if codex {
                AskErrorCode::CodexFailed
            } else {
                AskErrorCode::RequestFailed
            },
        },
    }
}

pub struct LocalModel(Option<Chat>);

impl LocalModel {
    pub fn configured() -> Self {
        Self(Self::qwen())
    }

    fn qwen() -> Option<Chat> {
        let port = env::var("LOOKOUT_LOCAL_PORT").ok()?.parse::<u16>().ok()?;
        let key = env::var_os("LOOKOUT_LOCAL_KEY_FILE")
            .map(std::fs::read_to_string)
            .transpose()
            .ok()?;
        Chat::new(
            &format!("http://127.0.0.1:{port}/v1"),
            "qwen3-vl-4b".into(),
            key.map(|s| s.trim().to_owned()),
        )
        .ok()
    }
}

pub enum Agent {
    Codex,
    Chat { server: String, model: Chat },
    Unconfigured,
}

impl Agent {
    pub(crate) fn server(&self) -> Option<&str> {
        match self {
            Self::Codex => Some("OpenAI via Codex"),
            Self::Chat { server, .. } => Some(server),
            Self::Unconfigured => None,
        }
    }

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
    start(window, request, outcome, Sharing::Off, false);
}

#[tauri::command]
pub fn ask_with_screen(window: Window, request: AskRequest, outcome: Channel<AskOutcome>) {
    start(window, request, outcome, Sharing::Once, false);
}

#[derive(Clone, Copy)]
enum Sharing {
    Off,
    Once,
    Live(u32),
}

#[tauri::command]
pub fn ask_live(window: Window, request: AskRequest, outcome: Channel<AskOutcome>, id: u32) {
    start(window, request, outcome, Sharing::Live(id), false);
}

#[tauri::command]
pub fn point_locally(
    window: Window,
    request: AskRequest,
    outcome: Channel<AskOutcome>,
    id: Option<u32>,
) {
    start(
        window,
        request,
        outcome,
        id.map_or(Sharing::Once, Sharing::Live),
        true,
    );
}

#[tauri::command]
pub fn stop(state: tauri::State<'_, Conversation>, id: u32) {
    state.cancel(Some(id));
}

#[tauri::command]
pub fn dismiss_overlay(clicks: tauri::State<'_, Clicks>) {
    clicks.clear();
    desktop_overlay::dismiss();
}

fn start(
    window: Window,
    request: AskRequest,
    outcome: Channel<AskOutcome>,
    sharing: Sharing,
    local: bool,
) {
    let fail = |code| {
        let _ = outcome.send(AskOutcome::Error { code });
    };
    if request.question.trim().is_empty() {
        return fail(AskErrorCode::EmptyQuestion);
    }
    let agent = window.state::<Agent>();
    if !local && agent.server().is_none() {
        return fail(AskErrorCode::ModelNotConfigured);
    };
    let Some(turn) = window.state::<Conversation>().start(outcome.id(), local) else {
        return fail(AskErrorCode::Busy);
    };
    desktop_overlay::dismiss();
    window.state::<Clicks>().begin(outcome.id());
    let access = sharing.authorize(&window.state::<LiveScreen>(), local, || {
        window.is_focused().unwrap_or(false)
            && window.gtk_window().is_ok_and(|parent| {
                if local {
                    screen_consent::local(&parent, false)
                } else {
                    agent
                        .server()
                        .is_some_and(|server| screen_consent::confirm(&parent, server))
                }
            })
    });
    let Access {
        source,
        revoked,
        direct,
    } = match access {
        Ok(access) => access,
        Err(reason) => {
            drop(turn);
            let _ = outcome.send(reason);
            return;
        }
    };
    let layout = source.as_ref().and_then(|_| Layout::current());
    let exclude = layout
        .as_ref()
        .and_then(|l| l.window_bounds(&window.gtk_window().ok()?));
    tauri::async_runtime::spawn(async move {
        let agent = window.state::<Agent>();
        let ask = async {
            if local {
                let models = window.state::<LocalModel>();
                let vision = LocalVision {
                    fallback: models.0.as_ref(),
                    exclude,
                };
                return turn.ask(&vision, source.as_ref(), &request.question).await;
            }
            match agent.inner() {
                Agent::Codex => {
                    let codex = direct.unwrap_or_else(|| {
                        let stream = outcome.clone();
                        CodexTurn::new(move |delta| {
                            let _ = stream.send(AskOutcome::Delta {
                                text: delta.to_owned(),
                            });
                        })
                    });
                    turn.ask(&codex, source.as_ref(), &request.question).await
                }
                Agent::Chat { model, .. } => {
                    turn.ask(model, source.as_ref(), &request.question).await
                }
                Agent::Unconfigured => unreachable!(),
            }
        };
        let reply = match revoked {
            Some(mut stopped) => tokio::select! {
                biased;
                _ = stopped.changed() => Outcome::Cancelled,
                result = ask => result,
            },
            None => ask.await,
        };
        let result = match reply {
            Outcome::Answer {
                text,
                used_screen,
                highlight: Some(highlight),
            } => {
                let mut target = None;
                if let (Some(layout), Some(capture)) = (layout, source.as_ref())
                    && let Some(size) = capture.original_size()
                    && let Some(position) =
                        layout.locate(size, &highlight.point, highlight.frame_size())
                {
                    let live = match sharing {
                        Sharing::Live(id) => Some((id, local)),
                        _ => None,
                    };
                    target = Target::prepare(&layout, capture, &highlight, live);
                    let check = sharing.target_check(&window, local, capture, &highlight.point);
                    let parent = window.clone();
                    let _ = window.run_on_main_thread(move || {
                        if let Ok(gtk) = parent.gtk_window() {
                            desktop_overlay::show(&gtk, layout, position, check);
                        }
                    });
                }
                let input = highlight.input;
                let proposal = input.as_ref().map(InputAction::from);
                let marker = tokio::task::spawn_blocking(move || match source {
                    Some(source) => source
                        .marked_preview(highlight.frame, &highlight.point)
                        .ok(),
                    None => {
                        lookout_observation::marked_preview(highlight.frame, &highlight.point).ok()
                    }
                })
                .await
                .ok()
                .flatten();
                let click_id = target.zip(marker.as_deref()).and_then(|(target, preview)| {
                    window
                        .state::<Clicks>()
                        .offer(outcome.id(), target, preview, input)
                });
                AskOutcome::Answer {
                    click_id,
                    proposal,
                    text,
                    used_screen,
                    marker,
                }
            }
            Outcome::RequestFailed if local => AskOutcome::Error {
                code: AskErrorCode::LocalFailed,
            },
            reply => outcome_without_marker(reply, matches!(agent.inner(), Agent::Codex)),
        };
        let _ = outcome.send(result);
    });
}

#[derive(Default)]
struct Access {
    direct: Option<CodexTurn>,
    source: Option<DesktopCapture>,
    revoked: Option<watch::Receiver<()>>,
}

impl Sharing {
    fn target_check(
        self,
        window: &Window,
        local: bool,
        capture: &DesktopCapture,
        point: &Point,
    ) -> Option<impl Fn() -> bool + use<>> {
        let Self::Live(id) = self else { return None };
        let target = capture.target_patch(point);
        let host = window.clone();
        Some(move || {
            let frame = host.state::<LiveScreen>().latest(id, Instant::now(), local);
            matches!((&target, frame), (Some(patch), Some(frame)) if patch.matches(&frame))
        })
    }

    fn authorize(
        self,
        live: &LiveScreen,
        local: bool,
        confirm: impl FnOnce() -> bool,
    ) -> Result<Access, AskOutcome> {
        match self {
            Self::Off => Ok(Access::default()),
            Self::Once if !confirm() => Err(AskOutcome::Cancelled),
            Self::Once => Ok(Access {
                source: Some(DesktopCapture::default()),
                ..Access::default()
            }),
            Self::Live(id) => {
                let snapshot =
                    live.snapshot(id, Instant::now(), local)
                        .ok_or(AskOutcome::Error {
                            code: AskErrorCode::LiveUnavailable,
                        })?;
                Ok(Access {
                    source: Some(DesktopCapture::live(snapshot.frame)),
                    revoked: Some(snapshot.revoked),
                    direct: snapshot.direct,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn only_a_confirmed_screen_request_gets_a_capture_source() {
        let live = LiveScreen::default();
        let unexpected = || panic!("Unexpected prompt");
        assert!(matches!(
            Sharing::Off.authorize(&live, false, unexpected),
            Ok(Access { source: None, .. })
        ));
        assert!(matches!(
            Sharing::Once.authorize(&live, false, || false),
            Err(AskOutcome::Cancelled)
        ));
        assert!(matches!(
            Sharing::Once.authorize(&live, false, || true),
            Ok(Access {
                source: Some(_),
                revoked: None,
                direct: None,
            })
        ));
        assert!(matches!(
            Sharing::Live(1).authorize(&live, false, unexpected),
            Err(AskOutcome::Error {
                code: AskErrorCode::LiveUnavailable
            })
        ));
    }

    #[test]
    fn webview_can_send_only_the_question() {
        let request = from_value::<AskRequest>(json!({"question": "Where does it go?"})).unwrap();
        assert_eq!(request.question, "Where does it go?");

        for input in [
            json!({"question": "Where?", "proposal": "click"}),
            json!({"question": "Where?", "type_text": "unreviewed"}),
            json!({"question": "Where?", "history": []}),
            json!({"question": "Where?", "screen": true}),
            json!({"question": "Where?", "apiKey": "fixture"}),
        ] {
            assert!(AskRequest::deserialize(&input).is_err(), "{input}");
        }
    }
}
