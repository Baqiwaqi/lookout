use crate::{
    agent::Agent,
    click_ipc::{Clicks, InputAction},
    conversation::{Conversation, Outcome, Turn},
    desktop_overlay,
    live_screen::{LiveScreen, Snapshot},
    screen_ipc::{DesktopScreen, Highlight},
    x11_layout::Layout,
};
use lookout::{Ending, Reply, Step, StepOutcome};
use lookout_inference::{CodexTurn, LocalVision};
use lookout_observation::{DesktopCapture, X11Frame};
use serde::{Deserialize, Serialize};
use std::{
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
    LiveEnded,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AgentInfo {
    name: Option<String>,
    local: bool,
}

#[tauri::command]
pub fn agent(agent: tauri::State<'_, Agent>) -> AgentInfo {
    AgentInfo {
        name: agent.name().map(String::from),
        local: agent.local(),
    }
}

#[tauri::command]
pub fn ask_live(window: Window, request: AskRequest, outcome: Channel<AskOutcome>, id: u32) {
    let Some(turn) = claim_turn(&window, &request.question, &outcome) else {
        return;
    };
    desktop_overlay::dismiss();
    window.state::<Clicks>().begin(outcome.id());
    let snapshot = window.state::<LiveScreen>().snapshot(id, Instant::now());
    let Some(snapshot) = snapshot else {
        drop(turn);
        let _ = outcome.send(AskOutcome::Error {
            code: AskErrorCode::LiveUnavailable,
            steps: 0,
        });
        return;
    };
    let (screen, direct) = live_screen(window, outcome, id, snapshot);
    tauri::async_runtime::spawn(run_task(turn, request.question, screen, direct));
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

fn claim_turn(window: &Window, question: &str, outcome: &Channel<AskOutcome>) -> Option<Turn> {
    let fail = |code| {
        let _ = outcome.send(AskOutcome::Error { code, steps: 0 });
        None
    };
    if question.trim().is_empty() {
        return fail(AskErrorCode::EmptyQuestion);
    }
    if matches!(window.state::<Agent>().inner(), Agent::Unconfigured) {
        return fail(AskErrorCode::ModelNotConfigured);
    }
    let Some(turn) = window.state::<Conversation>().start(outcome.id()) else {
        return fail(AskErrorCode::Busy);
    };
    Some(turn)
}

fn live_screen(
    window: Window,
    outcome: Channel<AskOutcome>,
    live: u32,
    snapshot: Snapshot<X11Frame>,
) -> (DesktopScreen, Option<CodexTurn>) {
    let layout = Layout::current();
    let exclude = excluded_window(&window, layout.as_ref());
    let screen = DesktopScreen {
        window,
        outcome,
        live,
        layout,
        source: Some(Arc::new(DesktopCapture::live(snapshot.frame))),
        revoked: snapshot.revoked,
        steps: 0,
        exclude,
    };
    (screen, snapshot.direct)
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
    let live_ended = AtomicBool::new(false);
    let finished = tokio::select! {
        biased;
        finished = ask_model(turn, &question, &mut screen, direct) => finished,
        never = cancel_when_live_ends(&window, ended, outcome.id(), &live_ended) => never,
    };
    let live_ended = live_ended.load(Ordering::Relaxed);
    let result = final_outcome(finished, &mut screen, live_ended).await;
    let _ = outcome.send(result);
}

async fn ask_model(
    turn: Turn,
    question: &str,
    screen: &mut DesktopScreen,
    direct: Option<CodexTurn>,
) -> Outcome {
    let window = screen.window.clone();
    match window.state::<Agent>().inner() {
        Agent::Codex => {
            let codex = direct.unwrap_or_else(CodexTurn::direct);
            turn.run(&codex, screen, question).await
        }
        Agent::Chat { model, .. } => turn.run(model, screen, question).await,
        Agent::Local { fallback } => {
            let exclude = screen.exclude.clone();
            let vision = LocalVision {
                fallback: fallback.as_ref(),
                exclude: &exclude,
            };
            turn.run(&vision, screen, question).await
        }
        Agent::Unconfigured => unreachable!(),
    }
}

async fn cancel_when_live_ends(
    window: &Window,
    mut ended: watch::Receiver<()>,
    id: u32,
    live_ended: &AtomicBool,
) -> Outcome {
    let _ = ended.changed().await;
    live_ended.store(true, Ordering::Relaxed);
    window.state::<Conversation>().cancel(Some(id));
    pending::<Outcome>().await
}

async fn final_outcome(
    finished: Outcome,
    screen: &mut DesktopScreen,
    live_ended: bool,
) -> AskOutcome {
    let Outcome {
        task,
        used_screen,
        capturing,
    } = finished;
    let steps = carried_out(&task.steps);
    let ending = task_ending(task.ending, !task.steps.is_empty() && live_ended);
    match (task.ending, ending) {
        (Ending::Failed, _) => AskOutcome::Error {
            code: error_code(capturing, screen.window.state::<Agent>().inner()),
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

fn task_ending(ending: Ending, live_ended: bool) -> Option<TaskEnding> {
    Some(match ending {
        Ending::Done => TaskEnding::Answered,
        Ending::Stuck => TaskEnding::Stuck,
        Ending::Declined => TaskEnding::Declined,
        Ending::Budget => TaskEnding::Budget,
        Ending::Failures => TaskEnding::Failures,
        Ending::NoScreen => TaskEnding::LiveEnded,
        Ending::Stopped if live_ended => TaskEnding::LiveEnded,
        Ending::Stopped | Ending::Failed => return None,
    })
}

fn error_code(capturing: bool, agent: &Agent) -> AskErrorCode {
    match (capturing, agent) {
        (true, _) => AskErrorCode::CaptureFailed,
        (_, Agent::Local { .. }) => AskErrorCode::LocalFailed,
        (_, Agent::Codex) => AskErrorCode::CodexFailed,
        _ => AskErrorCode::RequestFailed,
    }
}

async fn present_reply(
    reply: Option<Reply>,
    screen: &mut DesktopScreen,
) -> (Option<String>, Option<String>) {
    match reply {
        Some(Reply::Highlight {
            frame,
            point,
            exact,
            ..
        }) => {
            screen
                .present(
                    Highlight {
                        frame,
                        point,
                        exact,
                    },
                    None,
                    None,
                )
                .await
        }
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lookout_inference::Chat;
    use serde_json::{from_value, json};

    #[test]
    fn each_engine_ending_maps_to_one_task_ending() {
        for live_ended in [false, true] {
            for (ending, expected) in [
                (Ending::Done, TaskEnding::Answered),
                (Ending::Stuck, TaskEnding::Stuck),
                (Ending::Declined, TaskEnding::Declined),
                (Ending::Budget, TaskEnding::Budget),
                (Ending::Failures, TaskEnding::Failures),
                (Ending::NoScreen, TaskEnding::LiveEnded),
            ] {
                assert_eq!(task_ending(ending, live_ended), Some(expected));
            }
            assert_eq!(task_ending(Ending::Failed, live_ended), None);
        }
        assert_eq!(task_ending(Ending::Stopped, false), None);
        assert_eq!(
            task_ending(Ending::Stopped, true),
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
        let chat = Agent::Chat {
            server: "http://127.0.0.1:9/v1".into(),
            model: Chat::new("http://127.0.0.1:9/v1", "fixture".into(), None).unwrap(),
        };
        let local = Agent::Local { fallback: None };
        for agent in [&Agent::Codex, &chat, &local] {
            assert!(matches!(
                error_code(true, agent),
                AskErrorCode::CaptureFailed
            ));
        }
        assert!(matches!(
            error_code(false, &local),
            AskErrorCode::LocalFailed
        ));
        assert!(matches!(
            error_code(false, &Agent::Codex),
            AskErrorCode::CodexFailed
        ));
        assert!(matches!(
            error_code(false, &chat),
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
