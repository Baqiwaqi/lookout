mod click_patch;
mod gnome_capture;
mod png;
mod x11_capture;

pub use click_patch::ClickPatch;
pub use png::{mark, marked_preview};
pub use x11_capture::{TargetPatch, X11Capture, X11Frame};

use anyhow::Result;
use lookout::{Capture, Frame, Point};
use std::{path::PathBuf, sync::OnceLock};

#[derive(Default)]
pub struct DesktopCapture {
    original: OnceLock<image::DynamicImage>,
    live: Option<X11Frame>,
}

impl DesktopCapture {
    pub fn live(frame: X11Frame) -> Self {
        Self {
            original: OnceLock::new(),
            live: Some(frame),
        }
    }

    pub fn original_size(&self) -> Option<(u32, u32)> {
        self.live.as_ref().map(X11Frame::original_size).or_else(|| {
            self.original
                .get()
                .map(|image| (image.width(), image.height()))
        })
    }

    pub fn target_patch(&self, point: &Point) -> Option<TargetPatch> {
        self.live.as_ref()?.target_patch(point)
    }

    pub fn marked_preview(&self, frame: Frame, point: &Point) -> Result<String> {
        if let Some(live) = &self.live {
            return live.marked_preview(point);
        }
        png::marked_preview(frame, point)
    }
}

impl Capture for DesktopCapture {
    async fn capture(&self) -> Result<Frame> {
        if let Some(frame) = &self.live {
            return Ok(frame.frame());
        }
        let (frame, original) = gnome_capture::capture().await?;
        self.original
            .set(original)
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
