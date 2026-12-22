mod click_patch;
mod gnome_capture;
mod png;
mod x11_capture;
mod zoom;

pub use click_patch::ClickPatch;
pub use png::{mark, marked_preview};
pub use x11_capture::{TargetPatch, X11Capture, X11Frame};

use anyhow::Result;
use lookout::{Capture, ExactPoint, Frame, Point, Zoom};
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

    pub fn marked_preview(
        &self,
        frame: Frame,
        point: &Point,
        exact: Option<&ExactPoint>,
    ) -> Result<String> {
        if let Some(live) = &self.live {
            if let Some(exact) = exact
                && live.original_size() == (exact.width, exact.height)
            {
                return live.marked_preview_native(&exact.point);
            }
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

    async fn zoom(&self, frame: &Frame, point: &Point) -> Option<Zoom> {
        let overview = (frame.width, frame.height);
        let point = *point;
        if let Some(live) = self.live.clone() {
            return tokio::task::spawn_blocking(move || live.zoom(overview, point))
                .await
                .ok()
                .flatten();
        }
        let original = self.original.get()?;
        zoom::from_dynamic(original, overview, point).ok().flatten()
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

    async fn zoom(&self, frame: &Frame, point: &Point) -> Option<Zoom> {
        let Source::File(path) = self else {
            return None;
        };
        let path = path.clone();
        let overview = (frame.width, frame.height);
        let point = *point;
        tokio::task::spawn_blocking(move || {
            let (_, original) = png::load_original(&path).ok()?;
            zoom::from_dynamic(&original, overview, point)
                .ok()
                .flatten()
        })
        .await
        .ok()
        .flatten()
    }
}
