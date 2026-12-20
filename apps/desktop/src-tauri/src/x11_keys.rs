use crate::click_confirmation::{ClickConfirmation, ConfirmError, ProposalId};
use crate::x11_click::X11Click;
use lookout::plain_line;
use std::{
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{AtomEnum, ConnectionExt, InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
        xtest::ConnectionExt as _,
    },
};

const RETURN: u32 = 0xff0d;
const POLL: Duration = Duration::from_millis(50);
const FOCUS_WAIT: Duration = Duration::from_secs(2);
const BROWSERS: [&str; 9] = [
    "google-chrome",
    "chromium",
    "chromium-browser",
    "firefox",
    "firefox-esr",
    "brave-browser",
    "microsoft-edge",
    "vivaldi-stable",
    "librewolf",
];
const LOCK: u16 = 1 << 1;
const MOD2: u16 = 1 << 4;
const GROUP: u16 = 0b11 << 13;

pub(crate) enum KeyError {
    Stale,
    Click,
    Key,
    Layout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stroke {
    keycode: u8,
    shift: bool,
}

struct Mapping {
    min_keycode: u8,
    per_keycode: u8,
    keysyms: Vec<u32>,
}

impl X11Click {
    pub(crate) fn press_enter(
        &mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
        ready: impl Fn() -> bool,
    ) -> Result<(), KeyError> {
        self.click_and_send(approval, id, ready, true, |mapping| {
            return_keycode(mapping).map(|keycode| {
                vec![Stroke {
                    keycode,
                    shift: false,
                }]
            })
        })
    }

    pub(crate) fn type_text(
        &mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
        text: &str,
    ) -> Result<(), KeyError> {
        if !plain_line(text) {
            return Err(KeyError::Stale);
        }
        self.click_and_send(
            approval,
            id,
            || true,
            false,
            |mapping| strokes(mapping, text),
        )
    }

    pub(crate) fn browser(&self, window: u32) -> bool {
        let mut window = window;
        for _ in 0..32 {
            if window == self.root {
                return false;
            }
            let Some(class) = self
                .connection
                .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
            else {
                return false;
            };
            if !class.value.is_empty() {
                return known_browser(&class.value);
            }
            let Some(parent) = self.parent(window) else {
                return false;
            };
            window = parent;
        }
        false
    }

    fn click_and_send(
        &mut self,
        approval: &mut ClickConfirmation,
        id: ProposalId,
        ready: impl Fn() -> bool,
        lock_allowed: bool,
        plan: impl Fn(&Mapping) -> Option<Vec<Stroke>>,
    ) -> Result<(), KeyError> {
        let window = proposed_window(approval, id).ok_or(KeyError::Stale)?;
        let top = self.toplevel(window).ok_or(KeyError::Stale)?;
        let strokes = self
            .mapping()
            .as_ref()
            .and_then(&plan)
            .ok_or(KeyError::Layout)?;
        self.check_layout(lock_allowed)?;
        self.execute(approval, id).map_err(|error| match error {
            ConfirmError::ExecutionFailed(()) => KeyError::Click,
            _ => KeyError::Stale,
        })?;
        if !self.await_focus(top) || !ready() {
            return Err(KeyError::Key);
        }
        self.while_server_grabbed(|keys| keys.send_keys(top, &strokes, lock_allowed, &plan))
            .flatten()
            .ok_or(KeyError::Key)
    }

    fn toplevel(&self, window: u32) -> Option<u32> {
        let mut window = window;
        for _ in 0..32 {
            if window == self.root {
                return None;
            }
            let parent = self.parent(window)?;
            if parent == self.root {
                return Some(window);
            }
            window = parent;
        }
        None
    }

    fn mapping(&self) -> Option<Mapping> {
        let setup = self.connection.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let count = max.checked_sub(min)?.checked_add(1)?;
        let mapping = self
            .connection
            .get_keyboard_mapping(min, count)
            .ok()?
            .reply()
            .ok()?;
        Some(Mapping {
            min_keycode: min,
            per_keycode: mapping.keysyms_per_keycode,
            keysyms: mapping.keysyms,
        })
    }

    fn check_layout(&self, lock_allowed: bool) -> Result<(), KeyError> {
        if self
            .modifier_mask()
            .is_some_and(|mask| layout_ready(mask, lock_allowed))
        {
            Ok(())
        } else {
            Err(KeyError::Layout)
        }
    }

    fn modifier_mask(&self) -> Option<u16> {
        let state = self
            .connection
            .query_pointer(self.root)
            .ok()?
            .reply()
            .ok()?;
        state.same_screen.then(|| u16::from(state.mask))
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

    fn focus(&self) -> Option<u32> {
        let focus = self.connection.get_input_focus().ok()?.reply().ok()?.focus;
        if focus == u32::from(InputFocus::NONE) || focus == u32::from(InputFocus::POINTER_ROOT) {
            return None;
        }
        self.toplevel(focus)
    }

    fn send_keys(
        &self,
        top: u32,
        strokes: &[Stroke],
        lock_allowed: bool,
        plan: impl Fn(&Mapping) -> Option<Vec<Stroke>>,
    ) -> Option<()> {
        if self.focus()? != top {
            return None;
        }
        self.pointer()?;
        if !plain_keys(self.modifier_mask()?, lock_allowed) {
            return None;
        }
        if plan(&self.mapping()?)?.as_slice() != strokes {
            return None;
        }
        let keys = self.connection.query_keymap().ok()?.reply().ok()?.keys;
        let modifiers = self
            .connection
            .get_modifier_mapping()
            .ok()?
            .reply()
            .ok()?
            .keycodes;
        let shift = shift_keycode(&modifiers);
        if keys_held(&keys, &modifiers, strokes, shift) {
            return None;
        }
        self.send_events(strokes, shift)
    }

    fn send_events(&self, strokes: &[Stroke], shift: Option<u8>) -> Option<()> {
        for (keycode, press) in events(strokes, shift) {
            let event = if press {
                KEY_PRESS_EVENT
            } else {
                KEY_RELEASE_EVENT
            };
            if self.fake_key(event, keycode).is_none() {
                for (keycode, _) in events(strokes, shift).filter(|(_, press)| !press) {
                    let _ = self.fake_key(KEY_RELEASE_EVENT, keycode);
                }
                return None;
            }
        }
        Some(())
    }

    fn fake_key(&self, event: u8, keycode: u8) -> Option<()> {
        self.connection
            .xtest_fake_input(event, keycode, 0, self.root, 0, 0, 0)
            .ok()?
            .check()
            .ok()
    }
}

fn return_keycode(mapping: &Mapping) -> Option<u8> {
    level(mapping, 0, RETURN)
}

fn strokes(mapping: &Mapping, text: &str) -> Option<Vec<Stroke>> {
    text.chars()
        .map(|character| {
            let keysym = keysym(character)?;
            level(mapping, 0, keysym)
                .map(|keycode| Stroke {
                    keycode,
                    shift: false,
                })
                .or_else(|| {
                    level(mapping, 1, keysym).map(|keycode| Stroke {
                        keycode,
                        shift: true,
                    })
                })
        })
        .collect()
}

fn keysym(character: char) -> Option<u32> {
    let point = u32::from(character);
    match point {
        0x20..=0x7e | 0xa0..=0xff => Some(point),
        0..=0x9f => None,
        _ => point.checked_add(0x0100_0000),
    }
}

fn level(mapping: &Mapping, level: usize, keysym: u32) -> Option<u8> {
    if usize::from(mapping.per_keycode) <= level {
        return None;
    }
    mapping
        .keysyms
        .chunks(usize::from(mapping.per_keycode))
        .zip(mapping.min_keycode..=u8::MAX)
        .find(|(row, _)| row.get(level) == Some(&keysym))
        .map(|(_, keycode)| keycode)
}

fn known_browser(class: &[u8]) -> bool {
    class
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
        .any(|name| {
            BROWSERS
                .iter()
                .any(|browser| name.eq_ignore_ascii_case(browser.as_bytes()))
        })
}

fn proposed_window(approval: &ClickConfirmation, id: ProposalId) -> Option<u32> {
    approval
        .pending()
        .filter(|proposal| proposal.id == id)
        .and_then(|proposal| u32::try_from(proposal.control.window_id).ok())
}

fn layout_ready(mask: u16, lock_allowed: bool) -> bool {
    mask & GROUP == 0 && (lock_allowed || mask & LOCK == 0)
}

fn plain_keys(mask: u16, lock_allowed: bool) -> bool {
    let allowed = if lock_allowed { LOCK | MOD2 } else { MOD2 };
    mask & !allowed == 0
}

fn shift_keycode(modifiers: &[u8]) -> Option<u8> {
    if !modifiers.len().is_multiple_of(8) {
        return None;
    }
    modifiers
        .iter()
        .take(modifiers.len() / 8)
        .copied()
        .find(|&keycode| keycode != 0)
}

fn keys_held(keys: &[u8; 32], modifiers: &[u8], strokes: &[Stroke], shift: Option<u8>) -> bool {
    let needs_shift = strokes.iter().any(|stroke| stroke.shift);
    modifiers_down(keys, modifiers)
        || strokes.iter().any(|stroke| key_down(keys, stroke.keycode))
        || (needs_shift && shift.is_none_or(|shift| key_down(keys, shift)))
}

fn modifiers_down(keys: &[u8; 32], modifiers: &[u8]) -> bool {
    const LOCK_ROW: usize = 1;
    const MOD2_ROW: usize = 4;
    if !modifiers.len().is_multiple_of(8) {
        return true;
    }
    modifiers
        .chunks((modifiers.len() / 8).max(1))
        .enumerate()
        .filter(|(row, _)| *row != LOCK_ROW && *row != MOD2_ROW)
        .flat_map(|(_, keycodes)| keycodes)
        .any(|&keycode| keycode != 0 && key_down(keys, keycode))
}

fn key_down(keys: &[u8; 32], keycode: u8) -> bool {
    keys[usize::from(keycode / 8)] & (1 << (keycode % 8)) != 0
}

fn events(strokes: &[Stroke], shift: Option<u8>) -> impl Iterator<Item = (u8, bool)> + '_ {
    strokes.iter().flat_map(move |stroke| {
        let shift = shift.filter(|_| stroke.shift);
        [
            shift.map(|shift| (shift, true)),
            Some((stroke.keycode, true)),
            Some((stroke.keycode, false)),
            shift.map(|shift| (shift, false)),
        ]
        .into_iter()
        .flatten()
    })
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

    fn us() -> Mapping {
        let rows: [[u32; 4]; 9] = [
            [0x61, 0x41, 0x61, 0x41],
            [0x32, 0x40, 0x32, 0x40],
            [0x20, 0x20, 0x20, 0x20],
            [0x2e, 0x3e, 0x2e, 0x3e],
            [0xff0d, 0, 0xff0d, 0],
            [0xffe1, 0, 0xffe1, 0],
            [0x3c, 0x3e, 0x7c, 0xa6],
            [0x65, 0x45, 0xe9, 0xc9],
            [0x0100_20ac, 0, 0, 0],
        ];
        Mapping {
            min_keycode: 8,
            per_keycode: 4,
            keysyms: rows.concat(),
        }
    }

    fn stroke(keycode: u8, shift: bool) -> Stroke {
        Stroke { keycode, shift }
    }

    #[test]
    fn finds_return_only_without_shift() {
        let mapping = |min_keycode, per_keycode, keysyms: &[u32]| Mapping {
            min_keycode,
            per_keycode,
            keysyms: keysyms.to_vec(),
        };
        let keysyms = [0x61, 0x41, 0xff09, 0, 0xff0d, 0, 0xff8d, 0xff0d];
        assert_eq!(return_keycode(&mapping(8, 2, &keysyms)), Some(10));
        assert_eq!(
            return_keycode(&mapping(8, 2, &[0x61, 0xff0d, 0xff8d, 0xff0d])),
            None
        );
        assert_eq!(return_keycode(&mapping(8, 2, &[])), None);
        assert_eq!(return_keycode(&mapping(8, 0, &keysyms)), None);
        assert_eq!(return_keycode(&mapping(255, 1, &[0x61, 0xff0d])), None);
        assert_eq!(return_keycode(&mapping(254, 1, &[0x61, 0xff0d])), Some(255));
    }

    #[test]
    fn translates_each_character_to_a_plain_or_shifted_key() {
        assert_eq!(
            strokes(&us(), "Aa @2. e"),
            Some(vec![
                stroke(8, true),
                stroke(8, false),
                stroke(10, false),
                stroke(9, true),
                stroke(9, false),
                stroke(11, false),
                stroke(10, false),
                stroke(15, false),
            ])
        );
        assert_eq!(strokes(&us(), ">"), Some(vec![stroke(11, true)]));
        assert_eq!(strokes(&us(), "<"), Some(vec![stroke(14, false)]));
        assert_eq!(strokes(&us(), "€"), Some(vec![stroke(16, false)]));
    }

    #[test]
    fn refuses_the_whole_text_when_one_character_has_no_plain_or_shifted_key() {
        for text in [
            "café", "aé", "É", "|", "¦", "hi 👋", "a\tb", "\u{7f}", "\u{85}",
        ] {
            assert_eq!(strokes(&us(), text), None, "{text}");
        }
        let one_level = Mapping {
            min_keycode: 8,
            per_keycode: 1,
            keysyms: vec![0x61, 0x41],
        };
        assert_eq!(strokes(&one_level, "A"), Some(vec![stroke(9, false)]));
        assert_eq!(
            strokes(
                &Mapping {
                    keysyms: vec![0x61],
                    ..one_level
                },
                "A"
            ),
            None
        );
    }

    #[test]
    fn keysyms_follow_latin_1_and_the_unicode_offset() {
        assert_eq!(keysym('a'), Some(0x61));
        assert_eq!(keysym(' '), Some(0x20));
        assert_eq!(keysym('é'), Some(0xe9));
        assert_eq!(keysym('\u{a0}'), Some(0xa0));
        assert_eq!(keysym('€'), Some(0x0100_20ac));
        assert_eq!(keysym('👋'), Some(0x0101_f44b));
        for control in ['\0', '\n', '\u{1f}', '\u{7f}', '\u{9f}'] {
            assert_eq!(keysym(control), None);
        }
    }

    #[test]
    fn shift_wraps_only_the_characters_that_need_it() {
        let typed: Vec<_> = events(&[stroke(8, true), stroke(9, false)], Some(50)).collect();
        assert_eq!(
            typed,
            [
                (50, true),
                (8, true),
                (8, false),
                (50, false),
                (9, true),
                (9, false)
            ]
        );
    }

    #[test]
    fn the_shift_key_is_the_first_keycode_of_the_shift_row() {
        assert_eq!(
            shift_keycode(&[0, 50, 0, 0, 66, 0, 37, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            Some(50)
        );
        assert_eq!(shift_keycode(&[0; 16]), None);
        assert_eq!(shift_keycode(&[50; 15]), None);
        assert_eq!(shift_keycode(&[]), None);
    }

    #[test]
    fn the_layout_is_ready_only_in_the_first_group_and_without_caps_lock_for_text() {
        assert!(layout_ready(0, false));
        assert!(layout_ready(1 << 4 | 1 << 2 | 1 << 8, false));
        assert!(!layout_ready(1 << 1, false));
        assert!(layout_ready(1 << 1, true));
        for group in [1 << 13, 1 << 14, 0b11 << 13] {
            assert!(!layout_ready(group, true));
        }
    }

    #[test]
    fn only_the_first_group_without_held_modifiers_may_type() {
        assert!(plain_keys(0, false));
        assert!(plain_keys(1 << 4, false));
        assert!(!plain_keys(1 << 1, false));
        assert!(plain_keys(1 << 1, true));
        for bit in [0, 2, 3, 5, 6, 7, 8, 9, 13, 14] {
            assert!(!plain_keys(1 << bit, true), "{bit}");
        }
    }

    #[test]
    fn only_known_browsers_get_keyboard_input_by_either_class_name() {
        for class in [
            &b"google-chrome\0Google-chrome\0"[..],
            b"google-chrome (/tmp/profile)\0Google-chrome\0",
            b"Navigator\0firefox\0",
            b"chromium\0Chromium\0",
            b"BRAVE-BROWSER",
        ] {
            assert!(known_browser(class), "{class:?}");
        }
        for class in [
            &b"xterm\0XTerm\0"[..],
            b"gnome-terminal-server\0Gnome-terminal\0",
            b"code\0Code\0",
            b"gedit\0Gedit\0",
            b"firefoxy\0",
            b"\0\0",
            b"",
        ] {
            assert!(!known_browser(class), "{class:?}");
        }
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
