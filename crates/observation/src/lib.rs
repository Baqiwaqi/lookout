mod gnome_capture;
mod png;
mod x11_capture;

pub use png::{mark, marked_preview};
pub use x11_capture::X11Frame;

use anyhow::Result;
use lookout::{Capture, Frame};
use std::{path::PathBuf, sync::OnceLock};

#[derive(Default)]
pub struct DesktopCapture {
    original_size: OnceLock<(u32, u32)>,
    live: Option<X11Frame>,
}

impl DesktopCapture {
    pub fn live(frame: X11Frame) -> Self {
        Self {
            original_size: OnceLock::from(frame.size),
            live: Some(frame),
        }
    }

    pub fn original_size(&self) -> Option<(u32, u32)> {
        self.original_size.get().copied()
    }
}

impl Capture for DesktopCapture {
    async fn capture(&self) -> Result<Frame> {
        if let Some(frame) = self.live.clone() {
            return tokio::task::spawn_blocking(move || frame.encode()).await?;
        }
        let (frame, size) = gnome_capture::capture().await?;
        self.original_size
            .set(size)
            .map_err(|_| anyhow::anyhow!("Capture already used"))?;
        Ok(frame)
    }
}

pub enum Source {
    File(PathBuf),
    Desktop,
}

impl Capture for Source {
    async fn capture(&self) -> Result<Frame> {
        match self {
            Source::File(path) => png::load(path),
            Source::Desktop => DesktopCapture::default().capture().await,
        }
    }
}
