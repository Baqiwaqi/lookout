use crate::png;
use anyhow::{Context, Result, ensure};
use lookout::{Capture, Frame};
use std::{sync::OnceLock, time::Duration};
use tokio::{process::Command, time::timeout};

#[derive(Default)]
pub struct DesktopCapture {
    original_size: OnceLock<(u32, u32)>,
}

impl DesktopCapture {
    pub fn original_size(&self) -> Option<(u32, u32)> {
        self.original_size.get().copied()
    }
}

impl Capture for DesktopCapture {
    async fn capture(&self) -> Result<Frame> {
        let dir = tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir()?;
        let path = dir.path().join("frame.png");
        let status = timeout(
            Duration::from_secs(15),
            Command::new("gnome-screenshot")
                .env_remove("LOOKOUT_API_KEY")
                .arg("-f")
                .arg(&path)
                .kill_on_drop(true)
                .status(),
        )
        .await
        .context("Capture timed out")?
        .context("Could not run gnome-screenshot")?;
        ensure!(status.success(), "Desktop capture failed");
        let (frame, size) = png::load_with_size(&path)?;
        self.original_size
            .set(size)
            .map_err(|_| anyhow::anyhow!("Capture already used"))?;
        Ok(frame)
    }
}
