use crate::{
    conversation_ipc::Agent,
    desktop_overlay,
    live_screen::{DURATION, LiveScreen},
    screen_consent,
};
use gtk::{gdk, prelude::*};
use lookout_observation::X11Frame;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{Manager, Window, ipc::Channel};

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveStatus {
    Ready { seconds: u32 },
    Ended,
    Failed,
}

#[tauri::command]
pub fn start_live(window: Window, status: Channel<LiveStatus>) -> Result<bool, &'static str> {
    let agent = window.state::<Agent>();
    let server = agent.server().ok_or("Choose a model first.")?;
    if !gdk::Display::default().is_some_and(|display| display.backend().is_x11()) {
        return Err("Live screen requires X11.");
    }
    let parent = window
        .gtk_window()
        .map_err(|_| "Cannot open the permission dialog.")?;
    if !window.is_focused().unwrap_or(false) || !screen_consent::confirm_live(&parent, server) {
        return Ok(false);
    }
    if !parent.is_mapped() {
        return Ok(false);
    }
    desktop_overlay::dismiss();
    let id = status.id();
    let start = Instant::now();
    let mut stopped = window
        .state::<LiveScreen>()
        .begin(id, start)
        .ok_or("Live screen is already on.")?;
    tauri::async_runtime::spawn(async move {
        let live = window.state::<LiveScreen>();
        let end = tokio::select! {
            biased;
            _ = stopped.changed() => LiveStatus::Ended,
            _ = tokio::time::sleep_until((start + DURATION).into()) => LiveStatus::Ended,
            result = sample(&live, &status, start) => result,
        };
        live.stop(Some(id));
        let _ = status.send(end);
    });
    Ok(true)
}

async fn sample(live: &LiveScreen, status: &Channel<LiveStatus>, start: Instant) -> LiveStatus {
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let taken = Instant::now();
        let Ok(Ok(frame)) = tokio::time::timeout(Duration::from_secs(3), X11Frame::read()).await
        else {
            return LiveStatus::Failed;
        };
        if !live.update(status.id(), taken, frame) {
            return LiveStatus::Ended;
        }
        let seconds = u32::try_from(DURATION.as_secs().saturating_sub(start.elapsed().as_secs()))
            .unwrap_or(0);
        if status.send(LiveStatus::Ready { seconds }).is_err() {
            return LiveStatus::Ended;
        }
    }
}

#[tauri::command]
pub fn stop_live(live: tauri::State<'_, LiveScreen>, id: u32) {
    live.stop(Some(id));
    desktop_overlay::dismiss();
}
