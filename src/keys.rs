use std::{fmt, str::FromStr};
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

pub const FIELD_LABELS: [&str; 7] = [
    "Open Fileport",
    "Use selection",
    "Copy files",
    "Copy paths",
    "Focus search",
    "Close picker",
    "Cycle file type",
];

const FIELD_NAMES: [&str; 7] = [
    "open",
    "use",
    "copy_files",
    "copy_paths",
    "search",
    "close",
    "filter",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Chord {
    pub modifiers: u32,
    pub key: u16,
}

impl Chord {
    pub const fn new(modifiers: u32, key: u16) -> Self {
        Self { modifiers, key }
    }

    pub fn pressed(key: u16) -> Self {
        let held = |vk| unsafe { GetKeyState(i32::from(vk)) } < 0;
        let mut modifiers = 0;
        for (vk, flag) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_MENU, MOD_ALT),
            (VK_SHIFT, MOD_SHIFT),
        ] {
            if held(vk) {
                modifiers |= flag
            }
        }
        if held(VK_LWIN) || held(VK_RWIN) {
            modifiers |= MOD_WIN
        }
        Self { modifiers, key }
    }

    pub fn register(self, window: HWND, id: i32) -> bool {
        unsafe {
            RegisterHotKey(
                window,
                id,
                self.modifiers | MOD_NOREPEAT,
                u32::from(self.key),
            ) != 0
        }
    }
}

const NAMED_KEYS: &[(&str, u16)] = &[
    ("Enter", VK_RETURN),
    ("Esc", VK_ESCAPE),
    ("Space", VK_SPACE),
    ("Tab", VK_TAB),
    ("Backspace", VK_BACK),
    ("Delete", VK_DELETE),
    ("Insert", VK_INSERT),
    ("Home", VK_HOME),
    ("End", VK_END),
    ("PageUp", VK_PRIOR),
    ("PageDown", VK_NEXT),
    ("Left", VK_LEFT),
    ("Right", VK_RIGHT),
    ("Up", VK_UP),
    ("Down", VK_DOWN),
    ("F1", VK_F1),
    ("F2", VK_F2),
    ("F3", VK_F3),
    ("F4", VK_F4),
    ("F5", VK_F5),
    ("F6", VK_F6),
    ("F7", VK_F7),
    ("F8", VK_F8),
    ("F9", VK_F9),
    ("F10", VK_F10),
    ("F11", VK_F11),
    ("F12", VK_F12),
    ("F13", VK_F13),
    ("F14", VK_F14),
    ("F15", VK_F15),
    ("F16", VK_F16),
    ("F17", VK_F17),
    ("F18", VK_F18),
    ("F19", VK_F19),
    ("F20", VK_F20),
    ("F21", VK_F21),
    ("F22", VK_F22),
    ("F23", VK_F23),
    ("F24", VK_F24),
];

impl FromStr for Chord {
    type Err = &'static str;

    fn from_str(source: &str) -> Result<Self, Self::Err> {
        let mut modifiers = 0;
        let mut key = None;
        for piece in source.split('+') {
            let word = piece.trim().to_ascii_uppercase();
            let modifier = match word.as_str() {
                "CTRL" | "CONTROL" => MOD_CONTROL,
                "ALT" => MOD_ALT,
                "SHIFT" => MOD_SHIFT,
                "WIN" | "WINDOWS" => MOD_WIN,
                _ => {
                    let value = if word.len() == 1 && word.as_bytes()[0].is_ascii_alphanumeric() {
                        Some(u16::from(word.as_bytes()[0]))
                    } else if word == "ESCAPE" {
                        Some(VK_ESCAPE)
                    } else {
                        NAMED_KEYS
                            .iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case(&word))
                            .map(|(_, key)| *key)
                    };
                    if key.is_some() {
                        return Err("use one main key per shortcut");
                    }
                    key =
                        Some(value.ok_or(
                            "use a letter, number, function key, or named key such as Space",
                        )?);
                    continue;
                }
            };
            if modifiers & modifier != 0 {
                return Err("a modifier is listed twice");
            }
            modifiers |= modifier;
        }
        Ok(Self::new(
            modifiers,
            key.ok_or("add a main key, such as F or Space")?,
        ))
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, result: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (flag, name) in [
            (MOD_CONTROL, "Ctrl"),
            (MOD_ALT, "Alt"),
            (MOD_SHIFT, "Shift"),
            (MOD_WIN, "Win"),
        ] {
            if self.modifiers & flag != 0 {
                write!(result, "{name}+")?
            }
        }
        if let Some((name, _)) = NAMED_KEYS.iter().find(|(_, key)| *key == self.key) {
            result.write_str(name)
        } else {
            write!(
                result,
                "{}",
                char::from_u32(u32::from(self.key)).unwrap_or('?')
            )
        }
    }
}
