use nodex_protocol::{KeyCode, Modifiers};
use winit::keyboard::{KeyCode as WKey, ModifiersState};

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
