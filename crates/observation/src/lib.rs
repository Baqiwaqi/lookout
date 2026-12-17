mod gnome_capture;
mod png;

pub use gnome_capture::DesktopCapture;
pub use png::{mark, marked_preview};

use anyhow::Result;
use lookout::{Capture, Frame};
use std::path::PathBuf;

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
