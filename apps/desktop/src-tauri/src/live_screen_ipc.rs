use crate::{
    click_ipc::Clicks,
    conversation_ipc::Agent,
    desktop_overlay,
    live_screen::{DURATION, Delivery, LiveScreen},
    screen_consent,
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
    Ready { seconds: u32, direct: bool },
    Ended,
    Failed,
}

#[tauri::command]
pub fn start_live(
    window: Window,
    local: bool,
    status: Channel<LiveStatus>,
) -> Result<bool, &'static str> {
    if !gdk::Display::default().is_some_and(|display| display.backend().is_x11()) {
        return Err("Live screen requires X11.");
    }
    let parent = window
        .gtk_window()
        .map_err(|_| "Cannot open the permission dialog.")?;
    if !window.is_focused().unwrap_or(false) {
        return Ok(false);
    }
    let Some(delivery) = ask_consent(&window, &parent, local)? else {
        return Ok(false);
    };
    if !parent.is_mapped() {
        return Ok(false);
    }
    window.state::<Clicks>().clear();
    desktop_overlay::dismiss();
    begin_sharing(window, status, local, delivery)?;
    Ok(true)
}

#[tauri::command]
pub fn stop_live(live: tauri::State<'_, LiveScreen>, clicks: tauri::State<'_, Clicks>, id: u32) {
    live.stop(Some(id));
    clicks.clear();
    desktop_overlay::dismiss();
}

fn ask_consent(
    window: &Window,
    parent: &gtk::ApplicationWindow,
    local: bool,
) -> Result<Option<Delivery>, &'static str> {
    if local {
        return Ok(screen_consent::local(parent, true).then_some(Delivery::OnRequest));
    }
    let agent = window.state::<Agent>();
    let server = agent.server().ok_or("Choose a model first.")?;
    Ok(screen_consent::confirm_live(
        parent,
        server,
        matches!(agent.inner(), Agent::Codex),
    ))
}

fn begin_sharing(
    window: Window,
    status: Channel<LiveStatus>,
    local: bool,
    delivery: Delivery,
) -> Result<(), &'static str> {
    let id = status.id();
    let start = Instant::now();
    let (sender, queue) = mpsc::channel(1);
    let direct = delivery == Delivery::WithQuestion;
    let mut stopped = window
        .state::<LiveScreen>()
        .begin(id, start, local, direct.then_some(queue))
        .ok_or("Live screen is already on.")?;
    tauri::async_runtime::spawn(async move {
        let live = window.state::<LiveScreen>();
        let end = tokio::select! {
            biased;
            _ = stopped.changed() => LiveStatus::Ended,
            _ = tokio::time::sleep_until((start + DURATION).into()) => LiveStatus::Ended,
            result = sample_frames(&live, &status, start, direct) => result,
            _ = prepare_direct_turns(sender), if direct => LiveStatus::Ended,
        };
        live.stop(Some(id));
        let _ = status.send(end);
    });
    Ok(())
}

async fn sample_frames(
    live: &LiveScreen,
    status: &Channel<LiveStatus>,
    start: Instant,
    direct: bool,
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
        if status.send(LiveStatus::Ready { seconds, direct }).is_err() {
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
