//! A host selects a source for one turn. Capture happens only when requested.
mod gnome_capture;
mod png;

pub use png::mark;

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
            Source::Desktop => gnome_capture::capture().await,
        }
    }
}
