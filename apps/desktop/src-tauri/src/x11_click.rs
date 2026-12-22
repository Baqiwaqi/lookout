use crate::atspi_text::{Bounds, Owner};
use crate::click_confirmation::{
    ClickConfirmation, ClickExecutor, ClickProposal, ConfirmError, Control, DesktopPoint,
    ProposalId,
};
use lookout::{Direction, Input};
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

const LEFT: u8 = 1;
const WHEEL_UP: u8 = 4;
const WHEEL_DOWN: u8 = 5;
const WHEEL_NOTCHES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Press {
    button: u8,
    times: usize,
}

impl Press {
    fn for_input(input: Option<&Input>) -> Self {
        let (button, times) = match input {
            Some(Input::Scroll(Direction::Up)) => (WHEEL_UP, WHEEL_NOTCHES),
            Some(Input::Scroll(Direction::Down)) => (WHEEL_DOWN, WHEEL_NOTCHES),
            _ => (LEFT, 1),
        };
        Self { button, times }
    }
}

pub(crate) struct X11Click {
    pub(super) connection: RustConnection,
    index: usize,
    pub(super) root: u32,
    patch: Option<ClickPatch>,
    press: Press,
}

impl X11Click {
    pub(crate) fn open(patch: ClickPatch, input: Option<&Input>) -> Option<Self> {
        let moving = matches!(input, Some(Input::ClickMoving | Input::Scroll(_)));
        let (connection, index) = x11rb::connect(None).ok()?;
        connection.xtest_get_version(2, 2).ok()?.reply().ok()?;
        let root = connection.setup().roots.get(index)?.root;
        Some(Self {
            connection,
            index,
            root,
            patch: (!moving).then_some(patch),
            press: Press::for_input(input),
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
                if window == self.root {
                    return None;
                }
                let title = match self.patch {
                    Some(_) => String::new(),
                    None => self.title(window)?,
                };
                return Some(Control {
                    window_id: window.into(),
                    control_id: format!("{}:{}:{title}", at.dst_x, at.dst_y),
                });
            }
            window = at.child;
        }
        None
    }

    fn title(&self, window: u32) -> Option<String> {
        let mut window = window;
        for _ in 0..32 {
            let name = self
                .connection
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 256)
                .ok()?
                .reply()
                .ok()?;
            if !name.value.is_empty() {
                return Some(String::from_utf8_lossy(&name.value).into_owned());
            }
            if window == self.root {
                return Some(String::new());
            }
            window = self.parent(window)?;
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
        let client = self.bounds(client_window)?;
        let frame = if client_window == frame_window {
            client
        } else {
            self.bounds(frame_window)?
        };
        (scale > 0).then_some(Owner {
            pid,
            client,
            frame,
            scale,
        })
    }

    fn bounds(&self, window: u32) -> Option<Bounds> {
        let origin = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let size = self.connection.get_geometry(window).ok()?.reply().ok()?;
        Some((
            origin.dst_x.into(),
            origin.dst_y.into(),
            size.width.into(),
            size.height.into(),
        ))
    }

    fn send(&self, point: DesktopPoint) -> Option<()> {
        self.pointer()?;
        self.pointer_free()?;
        self.standard_button()?;
        self.warp_pointer(point)?;
        if self.pointer()? != point {
            return None;
        }
        self.press_button()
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

    fn standard_button(&self) -> Option<()> {
        let mapping = self.connection.get_pointer_mapping().ok()?.reply().ok()?;
        let index = usize::from(self.press.button).checked_sub(1)?;
        (mapping.map.get(index) == Some(&self.press.button)).then_some(())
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

    fn press_button(&self) -> Option<()> {
        let button = |event| {
            self.connection
                .xtest_fake_input(event, self.press.button, 0, self.root, 0, 0, 0)
        };
        for _ in 0..self.press.times {
            let press = button(BUTTON_PRESS_EVENT).ok()?;
            let release = button(BUTTON_RELEASE_EVENT).ok()?;
            press.check().ok()?;
            release.check().ok()?;
        }
        Some(())
    }
}

impl ClickExecutor for X11Click {
    type Error = ();

    fn control_at(&self, point: DesktopPoint) -> Option<Control> {
        if let Some(patch) = &self.patch
            && !patch.unchanged(&self.connection, self.index)
        {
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
    fn only_scroll_steps_turn_the_wheel() {
        let press = |input: Option<Input>| {
            let press = Press::for_input(input.as_ref());
            (press.button, press.times)
        };
        assert_eq!(press(None), (1, 1));
        assert_eq!(press(Some(Input::Click)), (1, 1));
        assert_eq!(press(Some(Input::ClickMoving)), (1, 1));
        assert_eq!(
            press(Some(Input::Scroll(Direction::Up))),
            (4, WHEEL_NOTCHES)
        );
        assert_eq!(
            press(Some(Input::Scroll(Direction::Down))),
            (5, WHEEL_NOTCHES)
        );
    }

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
