use crate::click_confirmation::{
    ClickConfirmation, ClickExecutor, ClickProposal, ConfirmError, Control, DesktopPoint,
    ProposalId,
};
use lookout_observation::ClickPatch;
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{
            BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, EventMask, GrabMode,
            GrabStatus, KeyButMask,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

pub(crate) struct X11Click {
    connection: RustConnection,
    index: usize,
    root: u32,
    patch: ClickPatch,
}

impl X11Click {
    pub fn open(patch: ClickPatch) -> Option<Self> {
        let (connection, index) = x11rb::connect(None).ok()?;
        connection.xtest_get_version(2, 2).ok()?.reply().ok()?;
        let root = connection.setup().roots.get(index)?.root;
        Some(Self {
            connection,
            index,
            root,
            patch,
        })
    }

    pub fn identify(&self, point: DesktopPoint) -> Option<Control> {
        let x = point.x.try_into().ok()?;
        let y = point.y.try_into().ok()?;
        let mut window = self.root;
        for _ in 0..32 {
            let at = self
                .connection
                .translate_coordinates(self.root, window, x, y)
                .ok()?
                .reply()
                .ok()?;
            if !at.same_screen {
                return None;
            }
            if at.child == 0 {
                return (window != self.root).then(|| Control {
                    window_id: window.into(),
                    control_id: format!("{}:{}", at.dst_x, at.dst_y),
                });
            }
            window = at.child;
        }
        None
    }

    pub fn execute(
        mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
    ) -> Result<(), ConfirmError<()>> {
        self.connection
            .grab_server()
            .ok()
            .and_then(|cookie| cookie.check().ok())
            .ok_or(ConfirmError::ExecutionFailed(()))?;
        let result = approval.confirm(id, &mut self);
        let _ = self.connection.ungrab_server();
        let _ = self.connection.flush();
        result
    }

    fn pointer(&self) -> Option<DesktopPoint> {
        let state = self
            .connection
            .query_pointer(self.root)
            .ok()?
            .reply()
            .ok()?;
        if !state.same_screen || !plain_click(state.mask) {
            return None;
        }
        Some(DesktopPoint {
            x: state.root_x.into(),
            y: state.root_y.into(),
        })
    }

    fn send(&self, point: DesktopPoint) -> Option<()> {
        self.pointer()?;
        let grab = self
            .connection
            .grab_pointer(
                false,
                self.root,
                EventMask::NO_EVENT,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
                0u32,
                0u32,
                0u32,
            )
            .ok()?
            .reply()
            .ok()?;
        if grab.status != GrabStatus::SUCCESS {
            return None;
        }
        self.connection.ungrab_pointer(0u32).ok()?.check().ok()?;
        if self
            .connection
            .get_pointer_mapping()
            .ok()?
            .reply()
            .ok()?
            .map
            .first()
            != Some(&1)
        {
            return None;
        }
        self.connection
            .warp_pointer(
                0u32,
                self.root,
                0,
                0,
                0,
                0,
                point.x.try_into().ok()?,
                point.y.try_into().ok()?,
            )
            .ok()?
            .check()
            .ok()?;
        if self.pointer()? != point {
            return None;
        }
        let button = |event| {
            self.connection
                .xtest_fake_input(event, 1, 0, self.root, 0, 0, 0)
        };
        let press = button(BUTTON_PRESS_EVENT).ok()?;
        let release = button(BUTTON_RELEASE_EVENT).ok()?;
        press.check().ok()?;
        release.check().ok()
    }
}

fn plain_click(mask: KeyButMask) -> bool {
    u16::from(mask) & !u16::from(KeyButMask::LOCK | KeyButMask::MOD2) == 0
}

impl ClickExecutor for X11Click {
    type Error = ();

    fn control_at(&self, point: DesktopPoint) -> Option<Control> {
        if !self.patch.unchanged(&self.connection, self.index) {
            return None;
        }
        self.identify(point)
    }

    fn click(&mut self, approved: ClickProposal) -> Result<(), Self::Error> {
        self.send(approved.point).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_modified_clicks_and_drags() {
        assert!(plain_click(KeyButMask::default()));
        assert!(plain_click(KeyButMask::LOCK | KeyButMask::MOD2));
        for mask in [
            KeyButMask::CONTROL,
            KeyButMask::SHIFT,
            KeyButMask::MOD1,
            KeyButMask::MOD4,
            KeyButMask::BUTTON1,
            KeyButMask::BUTTON3,
        ] {
            assert!(!plain_click(mask));
        }
    }
}
