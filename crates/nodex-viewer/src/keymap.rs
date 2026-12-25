use std::collections::HashSet;

use nodex_protocol::{KeyCode, Modifiers};
use winit::keyboard::{KeyCode as WKey, ModifiersState};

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
        _ => KeyCode::Unknown(0),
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
}
