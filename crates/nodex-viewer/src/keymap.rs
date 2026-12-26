use std::collections::HashSet;

use nodex_protocol::{KeyCode, Modifiers};
use winit::keyboard::{Key, KeyCode as WKey, ModifiersState, NamedKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslatedKey {
    Key(KeyCode),
    ShiftedTap(KeyCode),
    Ignore,
}

pub fn should_auto_swap_cmd_ctrl(local_os: &str, remote_os: &str) -> bool {
    let local = local_os.trim().to_ascii_lowercase();
    let remote = remote_os.trim().to_ascii_lowercase();
    if local.is_empty() || remote.is_empty() || local == "unknown" || remote == "unknown" {
        return false;
    }
    let local_mac = local == "macos";
    let remote_mac = remote == "macos";
    local_mac != remote_mac
}

pub fn translate_modifiers(state: ModifiersState, swap_cmd_ctrl: bool) -> Modifiers {
    if swap_cmd_ctrl {
        Modifiers {
            shift: state.shift_key(),
            ctrl: state.super_key(),
            alt: state.alt_key(),
            meta: state.control_key(),
        }
    } else {
        Modifiers {
            shift: state.shift_key(),
            ctrl: state.control_key(),
            alt: state.alt_key(),
            meta: state.super_key(),
        }
    }
}

pub fn effective_modifiers(
    state: ModifiersState,
    translated_key: KeyCode,
    pressed: bool,
    pressed_remote_keys: &HashSet<KeyCode>,
    swap_cmd_ctrl: bool,
) -> Modifiers {
    let mut mods = translate_modifiers(state, swap_cmd_ctrl);

    let shift_held = pressed_remote_keys.contains(&KeyCode::ShiftLeft)
        || pressed_remote_keys.contains(&KeyCode::ShiftRight);
    let ctrl_held = pressed_remote_keys.contains(&KeyCode::ControlLeft)
        || pressed_remote_keys.contains(&KeyCode::ControlRight);
    let alt_held = pressed_remote_keys.contains(&KeyCode::AltLeft)
        || pressed_remote_keys.contains(&KeyCode::AltRight);
    let meta_held = pressed_remote_keys.contains(&KeyCode::MetaLeft)
        || pressed_remote_keys.contains(&KeyCode::MetaRight);

    mods.shift |= shift_held;
    mods.ctrl |= ctrl_held;
    mods.alt |= alt_held;
    mods.meta |= meta_held;

    match translated_key {
        KeyCode::ShiftLeft => {
            mods.shift = pressed || pressed_remote_keys.contains(&KeyCode::ShiftRight);
        }
        KeyCode::ShiftRight => {
            mods.shift = pressed || pressed_remote_keys.contains(&KeyCode::ShiftLeft);
        }
        KeyCode::ControlLeft => {
            mods.ctrl = pressed || pressed_remote_keys.contains(&KeyCode::ControlRight);
        }
        KeyCode::ControlRight => {
            mods.ctrl = pressed || pressed_remote_keys.contains(&KeyCode::ControlLeft);
        }
        KeyCode::AltLeft => {
            mods.alt = pressed || pressed_remote_keys.contains(&KeyCode::AltRight);
        }
        KeyCode::AltRight => {
            mods.alt = pressed || pressed_remote_keys.contains(&KeyCode::AltLeft);
        }
        KeyCode::MetaLeft => {
            mods.meta = pressed || pressed_remote_keys.contains(&KeyCode::MetaRight);
        }
        KeyCode::MetaRight => {
            mods.meta = pressed || pressed_remote_keys.contains(&KeyCode::MetaLeft);
        }
        _ => {}
    }

    mods
}

pub fn translate_keycode(code: WKey, swap_cmd_ctrl: bool) -> KeyCode {
    match code {
        WKey::KeyA => KeyCode::A,
        WKey::KeyB => KeyCode::B,
        WKey::KeyC => KeyCode::C,
        WKey::KeyD => KeyCode::D,
        WKey::KeyE => KeyCode::E,
        WKey::KeyF => KeyCode::F,
        WKey::KeyG => KeyCode::G,
        WKey::KeyH => KeyCode::H,
        WKey::KeyI => KeyCode::I,
        WKey::KeyJ => KeyCode::J,
        WKey::KeyK => KeyCode::K,
        WKey::KeyL => KeyCode::L,
        WKey::KeyM => KeyCode::M,
        WKey::KeyN => KeyCode::N,
        WKey::KeyO => KeyCode::O,
        WKey::KeyP => KeyCode::P,
        WKey::KeyQ => KeyCode::Q,
        WKey::KeyR => KeyCode::R,
        WKey::KeyS => KeyCode::S,
        WKey::KeyT => KeyCode::T,
        WKey::KeyU => KeyCode::U,
        WKey::KeyV => KeyCode::V,
        WKey::KeyW => KeyCode::W,
        WKey::KeyX => KeyCode::X,
        WKey::KeyY => KeyCode::Y,
        WKey::KeyZ => KeyCode::Z,
        WKey::Digit0 => KeyCode::Digit0,
        WKey::Digit1 => KeyCode::Digit1,
        WKey::Digit2 => KeyCode::Digit2,
        WKey::Digit3 => KeyCode::Digit3,
        WKey::Digit4 => KeyCode::Digit4,
        WKey::Digit5 => KeyCode::Digit5,
        WKey::Digit6 => KeyCode::Digit6,
        WKey::Digit7 => KeyCode::Digit7,
        WKey::Digit8 => KeyCode::Digit8,
        WKey::Digit9 => KeyCode::Digit9,
        WKey::Minus => KeyCode::Minus,
        WKey::Equal => KeyCode::Equal,
        WKey::BracketLeft => KeyCode::BracketLeft,
        WKey::BracketRight => KeyCode::BracketRight,
        WKey::Backslash => KeyCode::Backslash,
        WKey::Semicolon => KeyCode::Semicolon,
        WKey::Quote => KeyCode::Quote,
        WKey::Backquote => KeyCode::Backquote,
        WKey::Comma => KeyCode::Comma,
        WKey::Period => KeyCode::Period,
        WKey::Slash => KeyCode::Slash,
        WKey::Space => KeyCode::Space,
        WKey::Enter => KeyCode::Enter,
        WKey::Tab => KeyCode::Tab,
        WKey::Backspace => KeyCode::Backspace,
        WKey::Escape => KeyCode::Escape,
        WKey::Delete => KeyCode::Delete,
        WKey::Insert => KeyCode::Insert,
        WKey::Home => KeyCode::Home,
        WKey::End => KeyCode::End,
        WKey::PageUp => KeyCode::PageUp,
        WKey::PageDown => KeyCode::PageDown,
        WKey::CapsLock => KeyCode::CapsLock,
        WKey::ArrowLeft => KeyCode::ArrowLeft,
        WKey::ArrowRight => KeyCode::ArrowRight,
        WKey::ArrowUp => KeyCode::ArrowUp,
        WKey::ArrowDown => KeyCode::ArrowDown,
        WKey::F1 => KeyCode::F1,
        WKey::F2 => KeyCode::F2,
        WKey::F3 => KeyCode::F3,
        WKey::F4 => KeyCode::F4,
        WKey::F5 => KeyCode::F5,
        WKey::F6 => KeyCode::F6,
        WKey::F7 => KeyCode::F7,
        WKey::F8 => KeyCode::F8,
        WKey::F9 => KeyCode::F9,
        WKey::F10 => KeyCode::F10,
        WKey::F11 => KeyCode::F11,
        WKey::F12 => KeyCode::F12,
        WKey::ShiftLeft => KeyCode::ShiftLeft,
        WKey::ShiftRight => KeyCode::ShiftRight,
        WKey::ControlLeft => {
            if swap_cmd_ctrl {
                KeyCode::MetaLeft
            } else {
                KeyCode::ControlLeft
            }
        }
        WKey::ControlRight => {
            if swap_cmd_ctrl {
                KeyCode::MetaRight
            } else {
                KeyCode::ControlRight
            }
        }
        WKey::AltLeft => KeyCode::AltLeft,
        WKey::AltRight => KeyCode::AltRight,
        WKey::SuperLeft => {
            if swap_cmd_ctrl {
                KeyCode::ControlLeft
            } else {
                KeyCode::MetaLeft
            }
        }
        WKey::SuperRight => {
            if swap_cmd_ctrl {
                KeyCode::ControlRight
            } else {
                KeyCode::MetaRight
            }
        }
        WKey::Numpad0 => KeyCode::Digit0,
        WKey::Numpad1 => KeyCode::Digit1,
        WKey::Numpad2 => KeyCode::Digit2,
        WKey::Numpad3 => KeyCode::Digit3,
        WKey::Numpad4 => KeyCode::Digit4,
        WKey::Numpad5 => KeyCode::Digit5,
        WKey::Numpad6 => KeyCode::Digit6,
        WKey::Numpad7 => KeyCode::Digit7,
        WKey::Numpad8 => KeyCode::Digit8,
        WKey::Numpad9 => KeyCode::Digit9,
        WKey::NumpadDecimal => KeyCode::Period,
        WKey::NumpadComma => KeyCode::Comma,
        WKey::NumpadEnter => KeyCode::Enter,
        WKey::NumpadSubtract => KeyCode::Minus,
        WKey::NumpadDivide => KeyCode::Slash,
        WKey::NumpadEqual => KeyCode::Equal,
        _ => KeyCode::Unknown(0),
    }
}

pub fn translate_key_event(
    code: WKey,
    logical_key: &Key,
    swap_cmd_ctrl: bool,
) -> TranslatedKey {
    match code {
        WKey::NumLock | WKey::NumpadClear => TranslatedKey::Ignore,
        WKey::NumpadAdd => TranslatedKey::ShiftedTap(KeyCode::Equal),
        WKey::NumpadMultiply => TranslatedKey::ShiftedTap(KeyCode::Digit8),
        WKey::NumpadEnter => TranslatedKey::Key(KeyCode::Enter),
        WKey::NumpadSubtract => TranslatedKey::Key(KeyCode::Minus),
        WKey::NumpadDivide => TranslatedKey::Key(KeyCode::Slash),
        WKey::NumpadEqual => TranslatedKey::Key(KeyCode::Equal),
        WKey::NumpadComma => TranslatedKey::Key(KeyCode::Comma),
        WKey::Numpad0 => {
            if matches!(logical_key, Key::Named(NamedKey::Insert)) {
                TranslatedKey::Key(KeyCode::Insert)
            } else {
                TranslatedKey::Key(KeyCode::Digit0)
            }
        }
        WKey::Numpad1 => {
            if matches!(logical_key, Key::Named(NamedKey::End)) {
                TranslatedKey::Key(KeyCode::End)
            } else {
                TranslatedKey::Key(KeyCode::Digit1)
            }
        }
        WKey::Numpad2 => {
            if matches!(logical_key, Key::Named(NamedKey::ArrowDown)) {
                TranslatedKey::Key(KeyCode::ArrowDown)
            } else {
                TranslatedKey::Key(KeyCode::Digit2)
            }
        }
        WKey::Numpad3 => {
            if matches!(logical_key, Key::Named(NamedKey::PageDown)) {
                TranslatedKey::Key(KeyCode::PageDown)
            } else {
                TranslatedKey::Key(KeyCode::Digit3)
            }
        }
        WKey::Numpad4 => {
            if matches!(logical_key, Key::Named(NamedKey::ArrowLeft)) {
                TranslatedKey::Key(KeyCode::ArrowLeft)
            } else {
                TranslatedKey::Key(KeyCode::Digit4)
            }
        }
        WKey::Numpad5 => {
            if matches!(logical_key, Key::Named(NamedKey::Clear)) {
                TranslatedKey::Ignore
            } else {
                TranslatedKey::Key(KeyCode::Digit5)
            }
        }
        WKey::Numpad6 => {
            if matches!(logical_key, Key::Named(NamedKey::ArrowRight)) {
                TranslatedKey::Key(KeyCode::ArrowRight)
            } else {
                TranslatedKey::Key(KeyCode::Digit6)
            }
        }
        WKey::Numpad7 => {
            if matches!(logical_key, Key::Named(NamedKey::Home)) {
                TranslatedKey::Key(KeyCode::Home)
            } else {
                TranslatedKey::Key(KeyCode::Digit7)
            }
        }
        WKey::Numpad8 => {
            if matches!(logical_key, Key::Named(NamedKey::ArrowUp)) {
                TranslatedKey::Key(KeyCode::ArrowUp)
            } else {
                TranslatedKey::Key(KeyCode::Digit8)
            }
        }
        WKey::Numpad9 => {
            if matches!(logical_key, Key::Named(NamedKey::PageUp)) {
                TranslatedKey::Key(KeyCode::PageUp)
            } else {
                TranslatedKey::Key(KeyCode::Digit9)
            }
        }
        WKey::NumpadDecimal => match logical_key {
            Key::Named(NamedKey::Delete) => TranslatedKey::Key(KeyCode::Delete),
            Key::Character(s) if s.as_str() == "," => TranslatedKey::Key(KeyCode::Comma),
            _ => TranslatedKey::Key(KeyCode::Period),
        },
        _ => match translate_keycode(code, swap_cmd_ctrl) {
            KeyCode::Unknown(_) => TranslatedKey::Ignore,
            key => TranslatedKey::Key(key),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_swap_detection_matrix() {
        assert!(should_auto_swap_cmd_ctrl("windows", "macos"));
        assert!(should_auto_swap_cmd_ctrl("linux", "macos"));
        assert!(should_auto_swap_cmd_ctrl("macos", "windows"));
        assert!(should_auto_swap_cmd_ctrl("macos", "linux"));

        assert!(!should_auto_swap_cmd_ctrl("macos", "macos"));
        assert!(!should_auto_swap_cmd_ctrl("windows", "windows"));
        assert!(!should_auto_swap_cmd_ctrl("windows", "linux"));
        assert!(!should_auto_swap_cmd_ctrl("linux", "windows"));
        assert!(!should_auto_swap_cmd_ctrl("linux", "linux"));
        assert!(!should_auto_swap_cmd_ctrl("macos", "unknown"));
        assert!(!should_auto_swap_cmd_ctrl("unknown", "macos"));
        assert!(!should_auto_swap_cmd_ctrl("macos", ""));
    }

    #[test]
    fn keycode_and_modifier_swap() {
        assert_eq!(translate_keycode(WKey::ControlLeft, true), KeyCode::MetaLeft);
        assert_eq!(translate_keycode(WKey::ControlRight, true), KeyCode::MetaRight);
        assert_eq!(translate_keycode(WKey::SuperLeft, true), KeyCode::ControlLeft);
        assert_eq!(translate_keycode(WKey::SuperRight, true), KeyCode::ControlRight);

        assert_eq!(translate_keycode(WKey::ControlLeft, false), KeyCode::ControlLeft);
        assert_eq!(translate_keycode(WKey::SuperLeft, false), KeyCode::MetaLeft);

        let ctrl_only = ModifiersState::CONTROL;
        let swapped = translate_modifiers(ctrl_only, true);
        assert!(swapped.meta);
        assert!(!swapped.ctrl);

        let plain = translate_modifiers(ctrl_only, false);
        assert!(plain.ctrl);
        assert!(!plain.meta);
    }

    #[test]
    fn effective_modifiers_handles_press_before_modifiers_changed() {
        let mut pressed = HashSet::new();
        // Modifier press arrives while ModifiersState is still empty
        let m = effective_modifiers(
            ModifiersState::empty(),
            KeyCode::MetaLeft,
            true,
            &pressed,
            true,
        );
        assert!(m.meta);
        assert!(!m.ctrl);

        pressed.insert(KeyCode::MetaLeft);
        // Following key 'C' inherits meta even if ModifiersChanged lagged behind
        let mc = effective_modifiers(ModifiersState::empty(), KeyCode::C, true, &pressed, true);
        assert!(mc.meta);

        // Release modifier clears meta even if ModifiersState still has CONTROL
        let mr = effective_modifiers(
            ModifiersState::CONTROL,
            KeyCode::MetaLeft,
            false,
            &pressed,
            true,
        );
        assert!(!mr.meta);

        // Releasing left when right is still held keeps meta true
        pressed.insert(KeyCode::MetaRight);
        let m_both = effective_modifiers(
            ModifiersState::empty(),
            KeyCode::MetaLeft,
            false,
            &pressed,
            true,
        );
        assert!(m_both.meta);
    }

    #[test]
    fn numpad_digits_and_operators_map_properly() {
        let digit_cases = [
            (WKey::Numpad0, "0", KeyCode::Digit0),
            (WKey::Numpad1, "1", KeyCode::Digit1),
            (WKey::Numpad2, "2", KeyCode::Digit2),
            (WKey::Numpad3, "3", KeyCode::Digit3),
            (WKey::Numpad4, "4", KeyCode::Digit4),
            (WKey::Numpad5, "5", KeyCode::Digit5),
            (WKey::Numpad6, "6", KeyCode::Digit6),
            (WKey::Numpad7, "7", KeyCode::Digit7),
            (WKey::Numpad8, "8", KeyCode::Digit8),
            (WKey::Numpad9, "9", KeyCode::Digit9),
            (WKey::NumpadDecimal, ".", KeyCode::Period),
            (WKey::NumpadDecimal, ",", KeyCode::Comma),
        ];
        for (wkey, ch, expected) in digit_cases {
            assert_eq!(
                translate_key_event(wkey, &Key::Character(ch.into()), false),
                TranslatedKey::Key(expected)
            );
        }

        assert_eq!(
            translate_key_event(WKey::NumpadEnter, &Key::Named(NamedKey::Enter), false),
            TranslatedKey::Key(KeyCode::Enter)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadSubtract, &Key::Character("-".into()), false),
            TranslatedKey::Key(KeyCode::Minus)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadDivide, &Key::Character("/".into()), false),
            TranslatedKey::Key(KeyCode::Slash)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadEqual, &Key::Character("=".into()), false),
            TranslatedKey::Key(KeyCode::Equal)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadComma, &Key::Character(",".into()), false),
            TranslatedKey::Key(KeyCode::Comma)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadAdd, &Key::Character("+".into()), false),
            TranslatedKey::ShiftedTap(KeyCode::Equal)
        );
        assert_eq!(
            translate_key_event(WKey::NumpadMultiply, &Key::Character("*".into()), false),
            TranslatedKey::ShiftedTap(KeyCode::Digit8)
        );
        assert_eq!(
            translate_key_event(WKey::NumLock, &Key::Named(NamedKey::NumLock), false),
            TranslatedKey::Ignore
        );
        assert_eq!(
            translate_key_event(WKey::NumpadClear, &Key::Named(NamedKey::Clear), false),
            TranslatedKey::Ignore
        );
    }

    #[test]
    fn numpad_numlock_off_navigation_keys() {
        let nav_cases = [
            (WKey::Numpad0, NamedKey::Insert, TranslatedKey::Key(KeyCode::Insert)),
            (WKey::Numpad1, NamedKey::End, TranslatedKey::Key(KeyCode::End)),
            (WKey::Numpad2, NamedKey::ArrowDown, TranslatedKey::Key(KeyCode::ArrowDown)),
            (WKey::Numpad3, NamedKey::PageDown, TranslatedKey::Key(KeyCode::PageDown)),
            (WKey::Numpad4, NamedKey::ArrowLeft, TranslatedKey::Key(KeyCode::ArrowLeft)),
            (WKey::Numpad5, NamedKey::Clear, TranslatedKey::Ignore),
            (WKey::Numpad6, NamedKey::ArrowRight, TranslatedKey::Key(KeyCode::ArrowRight)),
            (WKey::Numpad7, NamedKey::Home, TranslatedKey::Key(KeyCode::Home)),
            (WKey::Numpad8, NamedKey::ArrowUp, TranslatedKey::Key(KeyCode::ArrowUp)),
            (WKey::Numpad9, NamedKey::PageUp, TranslatedKey::Key(KeyCode::PageUp)),
            (WKey::NumpadDecimal, NamedKey::Delete, TranslatedKey::Key(KeyCode::Delete)),
        ];
        for (wkey, named, expected) in nav_cases {
            assert_eq!(
                translate_key_event(wkey, &Key::Named(named), false),
                expected
            );
        }
    }
}
