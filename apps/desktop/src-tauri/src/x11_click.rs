use crate::atspi_text::{Bounds, Owner};
use crate::click_confirmation::{
    ClickConfirmation, ClickExecutor, ClickProposal, ConfirmError, Control, DesktopPoint,
    ProposalId,
};
use lookout_observation::ClickPatch;
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{
            AtomEnum, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, EventMask, GrabMode,
            GrabStatus, KeyButMask,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

pub(crate) struct X11Click {
    pub(super) connection: RustConnection,
    index: usize,
    pub(super) root: u32,
    patch: ClickPatch,
}

impl X11Click {
    pub(crate) fn open(patch: ClickPatch) -> Option<Self> {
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

    pub(crate) fn identify(&self, point: DesktopPoint) -> Option<Control> {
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

    pub(crate) fn owner(&self, control: &Control, scale: i32) -> Option<Owner> {
        let atom = self
            .connection
            .intern_atom(true, b"_NET_WM_PID")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let mut window = u32::try_from(control.window_id).ok()?;
        let mut client = None;
        for _ in 0..32 {
            if client.is_none() {
                client = self.window_pid(window, atom)?.map(|pid| (pid, window));
            }
            let parent = self.parent(window)?;
            if parent == self.root {
                return self.owner_bounds(client?, window, scale);
            }
            window = parent;
        }
        None
    }

    pub(crate) fn execute(
        &mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
    ) -> Result<(), ConfirmError<()>> {
        self.while_server_grabbed(|click| approval.confirm(id, click))
            .ok_or(ConfirmError::ExecutionFailed(()))?
    }

    pub(super) fn pointer(&self) -> Option<DesktopPoint> {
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

    pub(super) fn parent(&self, window: u32) -> Option<u32> {
        Some(
            self.connection
                .query_tree(window)
                .ok()?
                .reply()
                .ok()?
                .parent,
        )
    }

    pub(super) fn while_server_grabbed<T>(
        &mut self,
        action: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        self.connection
            .grab_server()
            .ok()
            .and_then(|cookie| cookie.check().ok())?;
        let result = action(self);
        let _ = self.connection.ungrab_server();
        let _ = self.connection.flush();
        Some(result)
    }

    fn window_pid(&self, window: u32, atom: u32) -> Option<Option<u32>> {
        let property = self
            .connection
            .get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        match property.value32().and_then(|mut values| values.next()) {
            Some(pid) if pid == 0 || pid == std::process::id() => None,
            pid => Some(pid),
        }
    }

    fn owner_bounds(
        &self,
        (pid, client_window): (u32, u32),
        frame_window: u32,
        scale: i32,
    ) -> Option<Owner> {
        let client = self.bounds(client_window, scale)?;
        let frame = if client_window == frame_window {
            client
        } else {
            self.bounds(frame_window, scale)?
        };
        Some(Owner { pid, client, frame })
    }

    fn bounds(&self, window: u32, scale: i32) -> Option<Bounds> {
        let origin = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let size = self.connection.get_geometry(window).ok()?.reply().ok()?;
        let logical = |n: i32| (scale > 0 && n % scale == 0).then(|| n / scale);
        Some((
            logical(origin.dst_x.into())?,
            logical(origin.dst_y.into())?,
            logical(size.width.into())?,
            logical(size.height.into())?,
        ))
    }

    fn send(&self, point: DesktopPoint) -> Option<()> {
        self.pointer()?;
        self.pointer_free()?;
        self.left_button_first()?;
        self.warp_pointer(point)?;
        if self.pointer()? != point {
            return None;
        }
        self.press_and_release_left()
    }

    fn pointer_free(&self) -> Option<()> {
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
        self.connection.ungrab_pointer(0u32).ok()?.check().ok()
    }

    fn left_button_first(&self) -> Option<()> {
        let mapping = self.connection.get_pointer_mapping().ok()?.reply().ok()?;
        (mapping.map.first() == Some(&1)).then_some(())
    }

    fn warp_pointer(&self, point: DesktopPoint) -> Option<()> {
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
            .ok()
    }

    fn press_and_release_left(&self) -> Option<()> {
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

fn plain_click(mask: KeyButMask) -> bool {
    u16::from(mask) & !u16::from(KeyButMask::LOCK | KeyButMask::MOD2) == 0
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
