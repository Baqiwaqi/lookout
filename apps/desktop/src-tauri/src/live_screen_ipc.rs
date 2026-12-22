use crate::{
    agent::Agent,
    click_ipc::Clicks,
    desktop_overlay,
    live_screen::{DURATION, Delivery, LiveScreen, StepConsent},
    screen_consent::{self, Recipient},
    window_dock,
};
use gtk::{gdk, prelude::*};
use lookout_inference::CodexTurn;
use lookout_observation::X11Capture;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{Manager, Window, ipc::Channel};
use tokio::sync::mpsc;

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveStatus {
    Ready { seconds: u32, asks: bool },
    Ended,
    Failed,
}

#[tauri::command]
pub fn start_live(window: Window, status: Channel<LiveStatus>) -> Result<bool, &'static str> {
    if !gdk::Display::default().is_some_and(|display| display.backend().is_x11()) {
        return Err("A session requires X11.");
    }
    let parent = window
        .gtk_window()
        .map_err(|_| "Cannot open the permission dialog.")?;
    if !window.is_focused().unwrap_or(false) {
        return Ok(false);
    }
    let agent = window.state::<Agent>();
    let recipient = recipient(agent.inner()).ok_or("No model is configured.")?;
    let Some(steps) = screen_consent::start_session(&parent, &recipient) else {
        return Ok(false);
    };
    if !parent.is_mapped() {
        return Ok(false);
    }
    let delivery = delivery(&recipient);
    window.state::<Clicks>().clear();
    desktop_overlay::dismiss();
    begin_sharing(window, status, delivery, steps)?;
    window_dock::dock(&parent);
    Ok(true)
}

#[tauri::command]
pub fn stop_live(live: tauri::State<'_, LiveScreen>, clicks: tauri::State<'_, Clicks>, id: u32) {
    live.stop(Some(id));
    clicks.clear();
    desktop_overlay::dismiss();
}

fn recipient(agent: &Agent) -> Option<Recipient<'_>> {
    match agent {
        Agent::Codex => Some(Recipient::Codex),
        Agent::Chat { server, .. } => Some(Recipient::Chat { server }),
        Agent::Local { .. } => Some(Recipient::Local),
        Agent::Unconfigured => None,
    }
}

fn delivery(recipient: &Recipient) -> Delivery {
    match recipient {
        Recipient::Codex => Delivery::WithQuestion,
        Recipient::Chat { .. } | Recipient::Local => Delivery::OnRequest,
    }
}

fn begin_sharing(
    window: Window,
    status: Channel<LiveStatus>,
    delivery: Delivery,
    steps: StepConsent,
) -> Result<(), &'static str> {
    let id = status.id();
    let start = Instant::now();
    let (sender, queue) = mpsc::channel(1);
    let direct = delivery == Delivery::WithQuestion;
    let mut stopped = window
        .state::<LiveScreen>()
        .begin(id, start, direct.then_some(queue), steps)
        .ok_or("A session is already running.")?;
    tauri::async_runtime::spawn(async move {
        let live = window.state::<LiveScreen>();
        let end = tokio::select! {
            biased;
            _ = stopped.changed() => LiveStatus::Ended,
            _ = tokio::time::sleep_until((start + DURATION).into()) => LiveStatus::Ended,
            result = sample_frames(&live, &status, start, steps) => result,
            _ = prepare_direct_turns(sender), if direct => LiveStatus::Ended,
        };
        live.stop(Some(id));
        let host = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(parent) = host.gtk_window() {
                window_dock::release(&parent);
            }
        });
        let _ = status.send(end);
    });
    Ok(())
}

async fn sample_frames(
    live: &LiveScreen,
    status: &Channel<LiveStatus>,
    start: Instant,
    steps: StepConsent,
) -> LiveStatus {
    let capture = X11Capture::default();
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let taken = Instant::now();
        let Ok(Ok(frame)) = tokio::time::timeout(Duration::from_secs(3), capture.read()).await
        else {
            return LiveStatus::Failed;
        };
        if !live.update(status.id(), taken, frame) {
            return LiveStatus::Ended;
        }
        let seconds = u32::try_from(DURATION.as_secs().saturating_sub(start.elapsed().as_secs()))
            .unwrap_or(0);
        let asks = steps == StepConsent::AskEach;
        if status.send(LiveStatus::Ready { seconds, asks }).is_err() {
            return LiveStatus::Ended;
        }
    }
}

async fn prepare_direct_turns(sender: mpsc::Sender<CodexTurn>) {
    let mut first = true;
    while let Ok(slot) = sender.reserve().await {
        if !first {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        first = false;
        let warm = tokio::time::timeout(Duration::from_secs(5), CodexTurn::prepare_direct()).await;
        slot.send(match warm {
            Ok(Ok(turn)) => turn,
            _ => CodexTurn::direct(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codex_receives_an_image_with_every_request() {
        assert!(delivery(&Recipient::Codex) == Delivery::WithQuestion);
        assert!(delivery(&Recipient::Chat { server: "fixture" }) == Delivery::OnRequest);
        assert!(delivery(&Recipient::Local) == Delivery::OnRequest);
    }
}
