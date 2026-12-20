use crate::{
    click_ipc::{Clicks, InputAction},
    conversation::{Conversation, Outcome, Turn},
    desktop_overlay::{self, Layout},
    live_screen::LiveScreen,
    screen_consent,
    screen_ipc::{DesktopScreen, Highlight},
};
use lookout::{Ending, Point, Reply, Step, StepOutcome};
use lookout_inference::{Chat, CodexTurn, LocalVision};
use lookout_observation::DesktopCapture;
use serde::{Deserialize, Serialize};
use std::{
    env,
    future::pending,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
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
    Working {
        step: u32,
    },
    Step {
        number: u32,
        text: String,
        marker: Option<String>,
        click_id: Option<String>,
        proposal: InputAction,
    },
    Answer {
        text: String,
        used_screen: bool,
        marker: Option<String>,
        click_id: Option<String>,
        steps: u32,
        ending: TaskEnding,
    },
    Cancelled {
        steps: u32,
    },
    Error {
        code: AskErrorCode,
        steps: u32,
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

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum TaskEnding {
    Answered,
    Stuck,
    Declined,
    Budget,
    Failures,
    NeedsLive,
    LiveEnded,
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

    pub(crate) fn server(&self) -> Option<&str> {
        match self {
            Self::Codex => Some("OpenAI via Codex"),
            Self::Chat { server, .. } => Some(server),
            Self::Unconfigured => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Sharing {
    Off,
    Once,
    Live(u32),
}

impl Sharing {
    pub(crate) fn target_check(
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
            Self::Once if !confirm() => Err(AskOutcome::Cancelled { steps: 0 }),
            Self::Once => Ok(Access {
                source: Some(DesktopCapture::default()),
                ..Access::default()
            }),
            Self::Live(id) => {
                let snapshot =
                    live.snapshot(id, Instant::now(), local)
                        .ok_or(AskOutcome::Error {
                            code: AskErrorCode::LiveUnavailable,
                            steps: 0,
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

#[derive(Default)]
struct Access {
    direct: Option<CodexTurn>,
    source: Option<DesktopCapture>,
    revoked: Option<watch::Receiver<()>>,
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
    let Some(turn) = claim_turn(&window, &request.question, &outcome, local) else {
        return;
    };
    desktop_overlay::dismiss();
    window.state::<Clicks>().begin(outcome.id());
    let access = sharing.authorize(&window.state::<LiveScreen>(), local, || {
        confirm_sharing(&window, local)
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
    let exclude = excluded_window(&window, layout.as_ref());
    let screen = DesktopScreen {
        window,
        outcome,
        sharing,
        local,
        layout,
        source: source.map(Arc::new),
        revoked,
        steps: 0,
        exclude,
    };
    tauri::async_runtime::spawn(run_task(turn, request.question, screen, direct));
}

fn claim_turn(
    window: &Window,
    question: &str,
    outcome: &Channel<AskOutcome>,
    local: bool,
) -> Option<Turn> {
    let fail = |code| {
        let _ = outcome.send(AskOutcome::Error { code, steps: 0 });
        None
    };
    if question.trim().is_empty() {
        return fail(AskErrorCode::EmptyQuestion);
    }
    if !local && window.state::<Agent>().server().is_none() {
        return fail(AskErrorCode::ModelNotConfigured);
    }
    let Some(turn) = window.state::<Conversation>().start(outcome.id(), local) else {
        return fail(AskErrorCode::Busy);
    };
    Some(turn)
}

fn confirm_sharing(window: &Window, local: bool) -> bool {
    window.is_focused().unwrap_or(false)
        && window.gtk_window().is_ok_and(|parent| {
            if local {
                screen_consent::local(&parent, false)
            } else {
                window
                    .state::<Agent>()
                    .server()
                    .is_some_and(|server| screen_consent::confirm(&parent, server))
            }
        })
}

fn excluded_window(window: &Window, layout: Option<&Layout>) -> Arc<Mutex<Option<[f64; 4]>>> {
    Arc::new(Mutex::new(
        layout.and_then(|l| l.window_bounds(&window.gtk_window().ok()?)),
    ))
}

async fn run_task(
    turn: Turn,
    question: String,
    mut screen: DesktopScreen,
    direct: Option<CodexTurn>,
) {
    let window = screen.window.clone();
    let outcome = screen.outcome.clone();
    let ended = screen.revoked.clone();
    let codex = matches!(window.state::<Agent>().inner(), Agent::Codex);
    let live_ended = AtomicBool::new(false);
    let finished = tokio::select! {
        biased;
        finished = ask_model(turn, &question, &mut screen, direct) => finished,
        never = cancel_when_live_ends(&window, ended, outcome.id(), &live_ended) => never,
    };
    let live_ended = live_ended.load(Ordering::Relaxed);
    let result = final_outcome(finished, &mut screen, live_ended, codex).await;
    let _ = outcome.send(result);
}

async fn ask_model(
    turn: Turn,
    question: &str,
    screen: &mut DesktopScreen,
    direct: Option<CodexTurn>,
) -> Outcome {
    let window = screen.window.clone();
    if screen.local {
        let models = window.state::<LocalModel>();
        let exclude = screen.exclude.clone();
        let vision = LocalVision {
            fallback: models.0.as_ref(),
            exclude: &exclude,
        };
        return turn.run(&vision, screen, question).await;
    }
    match window.state::<Agent>().inner() {
        Agent::Codex => {
            let codex = direct.unwrap_or_else(|| streaming_codex(screen.outcome.clone()));
            turn.run(&codex, screen, question).await
        }
        Agent::Chat { model, .. } => turn.run(model, screen, question).await,
        Agent::Unconfigured => unreachable!(),
    }
}

fn streaming_codex(stream: Channel<AskOutcome>) -> CodexTurn {
    CodexTurn::new(move |delta| {
        let _ = stream.send(AskOutcome::Delta {
            text: delta.to_owned(),
        });
    })
}

async fn cancel_when_live_ends(
    window: &Window,
    ended: Option<watch::Receiver<()>>,
    id: u32,
    live_ended: &AtomicBool,
) -> Outcome {
    if let Some(mut ended) = ended {
        let _ = ended.changed().await;
        live_ended.store(true, Ordering::Relaxed);
        window.state::<Conversation>().cancel(Some(id));
    }
    pending::<Outcome>().await
}

async fn final_outcome(
    finished: Outcome,
    screen: &mut DesktopScreen,
    live_ended: bool,
    codex: bool,
) -> AskOutcome {
    let Outcome {
        task,
        used_screen,
        capturing,
    } = finished;
    let steps = carried_out(&task.steps);
    let live = matches!(screen.sharing, Sharing::Live(_));
    let ending = task_ending(task.ending, live, !task.steps.is_empty() && live_ended);
    match (task.ending, ending) {
        (Ending::Failed, _) => AskOutcome::Error {
            code: error_code(capturing, screen.local, codex),
            steps,
        },
        (_, None) => AskOutcome::Cancelled { steps },
        (_, Some(ending @ (TaskEnding::Answered | TaskEnding::Stuck))) => {
            let (marker, click_id) = present_reply(task.reply, screen).await;
            AskOutcome::Answer {
                text: task.result,
                used_screen,
                marker,
                click_id,
                steps,
                ending,
            }
        }
        (_, Some(ending)) => AskOutcome::Answer {
            text: String::new(),
            used_screen,
            marker: None,
            click_id: None,
            steps,
            ending,
        },
    }
}

fn carried_out(steps: &[Step]) -> u32 {
    let executed = steps
        .iter()
        .filter(|step| step.outcome == StepOutcome::Executed)
        .count();
    u32::try_from(executed).unwrap_or(u32::MAX)
}

fn task_ending(ending: Ending, live: bool, live_ended: bool) -> Option<TaskEnding> {
    Some(match ending {
        Ending::Done => TaskEnding::Answered,
        Ending::Stuck => TaskEnding::Stuck,
        Ending::Declined => TaskEnding::Declined,
        Ending::Budget => TaskEnding::Budget,
        Ending::Failures => TaskEnding::Failures,
        Ending::NoScreen if live => TaskEnding::LiveEnded,
        Ending::NoScreen => TaskEnding::NeedsLive,
        Ending::Stopped if live_ended => TaskEnding::LiveEnded,
        Ending::Stopped | Ending::Failed => return None,
    })
}

fn error_code(capturing: bool, local: bool, codex: bool) -> AskErrorCode {
    match (capturing, local, codex) {
        (true, ..) => AskErrorCode::CaptureFailed,
        (_, true, _) => AskErrorCode::LocalFailed,
        (_, _, true) => AskErrorCode::CodexFailed,
        _ => AskErrorCode::RequestFailed,
    }
}

async fn present_reply(
    reply: Option<Reply>,
    screen: &mut DesktopScreen,
) -> (Option<String>, Option<String>) {
    match reply {
        Some(Reply::Highlight { frame, point, .. }) => {
            screen.present(Highlight { frame, point }, None, None).await
        }
        _ => (None, None),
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
            Err(AskOutcome::Cancelled { steps: 0 })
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
                code: AskErrorCode::LiveUnavailable,
                steps: 0,
            })
        ));
    }

    #[test]
    fn each_engine_ending_maps_to_one_task_ending() {
        for (live, live_ended) in [(false, false), (true, false), (true, true)] {
            for (ending, expected) in [
                (Ending::Done, TaskEnding::Answered),
                (Ending::Stuck, TaskEnding::Stuck),
                (Ending::Declined, TaskEnding::Declined),
                (Ending::Budget, TaskEnding::Budget),
                (Ending::Failures, TaskEnding::Failures),
            ] {
                assert_eq!(task_ending(ending, live, live_ended), Some(expected));
            }
            assert_eq!(task_ending(Ending::Failed, live, live_ended), None);
        }
        assert_eq!(
            task_ending(Ending::NoScreen, false, false),
            Some(TaskEnding::NeedsLive)
        );
        assert_eq!(
            task_ending(Ending::NoScreen, true, false),
            Some(TaskEnding::LiveEnded)
        );
        assert_eq!(task_ending(Ending::Stopped, true, false), None);
        assert_eq!(task_ending(Ending::Stopped, false, false), None);
        assert_eq!(
            task_ending(Ending::Stopped, true, true),
            Some(TaskEnding::LiveEnded)
        );
    }

    #[test]
    fn the_step_count_includes_only_executed_steps() {
        let step = |outcome| Step {
            kind: lookout::StepKind::Input(lookout::Input::Click),
            text: "Pretty-print".into(),
            outcome,
        };
        assert_eq!(carried_out(&[]), 0);
        assert_eq!(
            carried_out(&[
                step(StepOutcome::Executed),
                step(StepOutcome::Stale),
                step(StepOutcome::Unverified),
                step(StepOutcome::Executed),
                step(StepOutcome::Declined),
            ]),
            2
        );
    }

    #[test]
    fn failed_tasks_keep_the_existing_error_codes() {
        for (local, codex) in [(false, false), (true, false), (false, true)] {
            assert!(matches!(
                error_code(true, local, codex),
                AskErrorCode::CaptureFailed
            ));
        }
        assert!(matches!(
            error_code(false, true, false),
            AskErrorCode::LocalFailed
        ));
        assert!(matches!(
            error_code(false, false, true),
            AskErrorCode::CodexFailed
        ));
        assert!(matches!(
            error_code(false, false, false),
            AskErrorCode::RequestFailed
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
