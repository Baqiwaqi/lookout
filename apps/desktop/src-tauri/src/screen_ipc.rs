use crate::{
    agent::Agent,
    click_ipc::{Clicks, InputAction, Target},
    conversation_ipc::AskOutcome,
    desktop_overlay::{self, Layout},
    live_screen::{LiveScreen, SETTLE},
};
use lookout::{Frame, Input, Point, Proposal, Screen, StepOutcome};
use lookout_observation::DesktopCapture;
use std::{
    future::pending,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{Manager, UserAttentionType, Window, ipc::Channel};
use tokio::sync::{oneshot, watch};

const POLL: Duration = Duration::from_millis(250);
const FRAME_WAIT: Duration = Duration::from_secs(3);

pub(crate) struct Highlight {
    pub frame: Frame,
    pub point: Point,
}

impl Highlight {
    pub(crate) fn frame_size(&self) -> (u32, u32) {
        (self.frame.width, self.frame.height)
    }
}

pub(crate) struct DesktopScreen {
    pub window: Window,
    pub outcome: Channel<AskOutcome>,
    pub live: u32,
    pub layout: Option<Layout>,
    pub source: Option<Arc<DesktopCapture>>,
    pub revoked: watch::Receiver<()>,
    pub steps: u32,
    pub exclude: Arc<Mutex<Option<[f64; 4]>>>,
}

impl DesktopScreen {
    pub(crate) async fn present(
        &mut self,
        highlight: Highlight,
        input: Option<Input>,
        report: Option<oneshot::Sender<StepOutcome>>,
    ) -> (Option<String>, Option<String>) {
        let mut target = None;
        if let (Some(layout), Some(capture)) = (self.layout.clone(), self.source.as_deref())
            && let Some(size) = capture.original_size()
            && let Some(position) = layout.locate(size, &highlight.point, highlight.frame_size())
        {
            target = Target::prepare(&layout, capture, &highlight, self.live);
            let check = self.target_check(capture, &highlight.point);
            let parent = self.window.clone();
            let _ = self.window.run_on_main_thread(move || {
                if let Ok(gtk) = parent.gtk_window() {
                    desktop_overlay::show(&gtk, layout, position, check);
                }
            });
        }
        let source = self.source.clone();
        let Highlight { frame, point } = highlight;
        let marker = tokio::task::spawn_blocking(move || match source {
            Some(source) => source.marked_preview(frame, &point).ok(),
            None => lookout_observation::marked_preview(frame, &point).ok(),
        })
        .await
        .ok()
        .flatten();
        let click_id = target.zip(marker.as_deref()).and_then(|(target, preview)| {
            self.window
                .state::<Clicks>()
                .offer(self.outcome.id(), target, preview, input, report)
        });
        (marker, click_id)
    }

    fn target_check(&self, capture: &DesktopCapture, point: &Point) -> impl Fn() -> bool + use<> {
        let target = capture.target_patch(point);
        let host = self.window.clone();
        let live = self.live;
        move || {
            let frame = host.state::<LiveScreen>().latest(live, Instant::now());
            matches!((&target, frame), (Some(patch), Some(frame)) if patch.matches(&frame))
        }
    }

    fn request_attention_if_unfocused(&self) {
        if !self.window.is_focused().unwrap_or(false) {
            let _ = self
                .window
                .request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    async fn await_review(&self, result: oneshot::Receiver<StepOutcome>) -> StepOutcome {
        let mut abandon = Abandon {
            window: self.window.clone(),
            turn: self.outcome.id(),
            armed: true,
        };
        let received = result.await;
        abandon.armed = false;
        match received {
            Ok(outcome) => outcome,
            Err(_) if self.live_ended() => pending().await,
            Err(_) => StepOutcome::Declined,
        }
    }

    fn live_ended(&self) -> bool {
        self.revoked.has_changed().is_err()
    }

    async fn window_bounds(&self) -> Option<[f64; 4]> {
        let layout = self.layout.clone()?;
        let host = self.window.clone();
        let (send, receive) = oneshot::channel();
        self.window
            .run_on_main_thread(move || {
                let bounds = host
                    .gtk_window()
                    .ok()
                    .and_then(|parent| layout.window_bounds(&parent));
                let _ = send.send(bounds);
            })
            .ok()?;
        receive.await.ok().flatten()
    }
}

impl Screen for DesktopScreen {
    type Source = DesktopCapture;

    fn source(&self) -> Option<&DesktopCapture> {
        self.source.as_deref()
    }

    async fn act(&mut self, proposal: Proposal) -> StepOutcome {
        self.steps += 1;
        let Proposal {
            frame,
            point,
            input,
            text,
        } = proposal;
        let action = InputAction::from(&input);
        let (report, result) = oneshot::channel();
        let (marker, click_id) = self
            .present(Highlight { frame, point }, Some(input), Some(report))
            .await;
        let offered = click_id.is_some();
        let _ = self.outcome.send(AskOutcome::Step {
            number: self.steps,
            text,
            marker,
            click_id,
            proposal: action,
        });
        self.request_attention_if_unfocused();
        if !offered {
            return StepOutcome::Stale;
        }
        self.await_review(result).await
    }

    async fn open(&mut self, _: String) -> StepOutcome {
        StepOutcome::Stale
    }

    async fn refresh(&mut self) -> bool {
        self.source = None;
        let deadline = Instant::now() + SETTLE + FRAME_WAIT;
        loop {
            let frame = self
                .window
                .state::<LiveScreen>()
                .next_frame(self.live, Instant::now());
            if let Some(frame) = frame {
                if self.window.state::<Agent>().local() {
                    let bounds = self.window_bounds().await;
                    *self.exclude.lock().unwrap() = bounds;
                }
                self.source = Some(Arc::new(DesktopCapture::live(frame)));
                let _ = self.outcome.send(AskOutcome::Working {
                    step: self.steps + 1,
                });
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

struct Abandon {
    window: Window,
    turn: u32,
    armed: bool,
}

impl Drop for Abandon {
    fn drop(&mut self) {
        if self.armed && self.window.state::<Clicks>().abandon(self.turn) {
            let _ = self.window.run_on_main_thread(desktop_overlay::dismiss);
        }
    }
}
