use crate::click_confirmation::{ClickConfirmation, ConfirmError, ProposalId};
use crate::x11_click::X11Click;
use std::{
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{ConnectionExt, InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
        xtest::ConnectionExt as _,
    },
};

const RETURN: u32 = 0xff0d;
const POLL: Duration = Duration::from_millis(50);
const FOCUS_WAIT: Duration = Duration::from_secs(2);

pub(crate) enum EnterError {
    Stale,
    Click,
    Key,
}

impl X11Click {
    pub(crate) fn press_enter(
        &mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
        ready: impl Fn() -> bool,
    ) -> Result<(), EnterError> {
        let window = approval
            .pending()
            .filter(|proposal| proposal.id == id)
            .and_then(|proposal| u32::try_from(proposal.control.window_id).ok())
            .ok_or(EnterError::Stale)?;
        let top = self.toplevel(window).ok_or(EnterError::Stale)?;
        self.execute(approval, id).map_err(|error| match error {
            ConfirmError::ExecutionFailed(()) => EnterError::Click,
            _ => EnterError::Stale,
        })?;
        if !self.await_focus(top) || !ready() {
            return Err(EnterError::Key);
        }
        let keycode = self.return_keycode().ok_or(EnterError::Key)?;
        self.connection
            .grab_server()
            .ok()
            .and_then(|cookie| cookie.check().ok())
            .ok_or(EnterError::Key)?;
        let sent = self.send_return(top, keycode);
        let _ = self.connection.ungrab_server();
        let _ = self.connection.flush();
        sent.ok_or(EnterError::Key)
    }

    fn toplevel(&self, window: u32) -> Option<u32> {
        let mut window = window;
        for _ in 0..32 {
            if window == self.root {
                return None;
            }
            let parent = self
                .connection
                .query_tree(window)
                .ok()?
                .reply()
                .ok()?
                .parent;
            if parent == self.root {
                return Some(window);
            }
            window = parent;
        }
        None
    }

    fn focus(&self) -> Option<u32> {
        let focus = self.connection.get_input_focus().ok()?.reply().ok()?.focus;
        if focus == u32::from(InputFocus::NONE) || focus == u32::from(InputFocus::POINTER_ROOT) {
            return None;
        }
        self.toplevel(focus)
    }

    fn await_focus(&self, top: u32) -> bool {
        let deadline = Instant::now() + FOCUS_WAIT;
        let mut held = 0;
        while Instant::now() < deadline {
            held = if self.focus() == Some(top) {
                held + 1
            } else {
                0
            };
            if held == 2 {
                return true;
            }
            thread::sleep(POLL);
        }
        false
    }

    fn return_keycode(&self) -> Option<u8> {
        let setup = self.connection.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let count = max.checked_sub(min)?.checked_add(1)?;
        let mapping = self
            .connection
            .get_keyboard_mapping(min, count)
            .ok()?
            .reply()
            .ok()?;
        return_keycode(min, mapping.keysyms_per_keycode, &mapping.keysyms)
    }

    fn send_return(&self, top: u32, keycode: u8) -> Option<()> {
        if self.focus()? != top {
            return None;
        }
        self.pointer()?;
        let keys = self.connection.query_keymap().ok()?.reply().ok()?.keys;
        let modifiers = self
            .connection
            .get_modifier_mapping()
            .ok()?
            .reply()
            .ok()?
            .keycodes;
        if modifiers_down(&keys, &modifiers) || key_down(&keys, keycode) {
            return None;
        }
        let key = |event| {
            self.connection
                .xtest_fake_input(event, keycode, 0, self.root, 0, 0, 0)
        };
        let press = key(KEY_PRESS_EVENT).ok()?;
        let release = key(KEY_RELEASE_EVENT).ok()?;
        press.check().ok()?;
        release.check().ok()
    }
}

fn return_keycode(min: u8, per: u8, keysyms: &[u32]) -> Option<u8> {
    if per == 0 {
        return None;
    }
    keysyms
        .chunks(usize::from(per))
        .zip(min..=u8::MAX)
        .find(|(row, _)| row.first() == Some(&RETURN))
        .map(|(_, keycode)| keycode)
}

fn modifiers_down(keys: &[u8; 32], modifiers: &[u8]) -> bool {
    const LOCK: usize = 1;
    const MOD2: usize = 4;
    if !modifiers.len().is_multiple_of(8) {
        return true;
    }
    modifiers
        .chunks((modifiers.len() / 8).max(1))
        .enumerate()
        .filter(|(row, _)| *row != LOCK && *row != MOD2)
        .flat_map(|(_, keycodes)| keycodes)
        .any(|&keycode| keycode != 0 && key_down(keys, keycode))
}

fn key_down(keys: &[u8; 32], keycode: u8) -> bool {
    keys[usize::from(keycode / 8)] & (1 << (keycode % 8)) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(keycodes: &[u8]) -> [u8; 32] {
        let mut keys = [0; 32];
        for &keycode in keycodes {
            keys[usize::from(keycode / 8)] |= 1 << (keycode % 8);
        }
        keys
    }

    #[test]
    fn finds_return_only_without_shift() {
        let keysyms = [0x61, 0x41, 0xff09, 0, 0xff0d, 0, 0xff8d, 0xff0d];
        assert_eq!(return_keycode(8, 2, &keysyms), Some(10));
        assert_eq!(return_keycode(8, 2, &[0x61, 0xff0d, 0xff8d, 0xff0d]), None);
        assert_eq!(return_keycode(8, 2, &[]), None);
        assert_eq!(return_keycode(8, 0, &keysyms), None);
        assert_eq!(return_keycode(255, 1, &[0x61, 0xff0d]), None);
        assert_eq!(return_keycode(254, 1, &[0x61, 0xff0d]), Some(255));
    }

    #[test]
    fn modifiers_other_than_lock_and_num_lock_refuse_the_key() {
        let modifiers = [
            50, 62, 66, 0, 37, 105, 64, 108, 77, 0, 0, 0, 133, 134, 92, 0,
        ];
        assert!(!modifiers_down(&pressed(&[]), &modifiers));
        assert!(!modifiers_down(&pressed(&[66, 77, 36]), &modifiers));
        for keycode in [50, 62, 37, 105, 64, 108, 133, 134, 92] {
            assert!(
                modifiers_down(&pressed(&[keycode]), &modifiers),
                "{keycode}"
            );
        }
        assert!(!modifiers_down(&pressed(&[0]), &modifiers));
        assert!(modifiers_down(&pressed(&[]), &modifiers[..15]));
        assert!(!modifiers_down(&pressed(&[50]), &[]));
    }

    #[test]
    fn reads_the_bit_of_each_key() {
        let keys = pressed(&[36, 255, 8]);
        for keycode in [36, 255, 8] {
            assert!(key_down(&keys, keycode));
        }
        for keycode in [0, 35, 37, 9, 254] {
            assert!(!key_down(&keys, keycode));
        }
    }
}
