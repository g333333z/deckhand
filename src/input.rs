//! Doing an action on this computer: key presses, media keys, scrolling,
//! opening things.

use crate::config::What;

#[cfg(windows)]
mod win {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };

    fn key_input(vk: u16, up: bool) -> INPUT {
        let extended = matches!(
            vk,
            0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0xA3 | 0xA5 | 0xAD..=0xB3
        );
        let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    /// Presses the keys in order, then lets go of them in reverse order.
    pub fn chord(vks: &[u16]) {
        let mut inputs: Vec<INPUT> = vks.iter().map(|&vk| key_input(vk, false)).collect();
        inputs.extend(vks.iter().rev().map(|&vk| key_input(vk, true)));
        send(&inputs);
    }

    pub fn wheel(horizontal: bool, notches: i32) {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: (notches * 120) as u32,
                    dwFlags: if horizontal { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        send(&[input]);
    }

    fn send(inputs: &[INPUT]) {
        if inputs.is_empty() {
            return;
        }
        unsafe {
            SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn open(target: &str) {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(target));
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// The Windows virtual-key code for a key name used in setups.
pub fn vk(name: &str) -> Option<u16> {
    let n = name.trim();
    let lower = n.to_lowercase();
    let code = match lower.as_str() {
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        "win" | "windows" | "meta" => 0x5B,
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "capslock" => 0x14,
        "printscreen" => 0x2C,
        "=" | "+" => 0xBB,
        "-" => 0xBD,
        "," => 0xBC,
        "." => 0xBE,
        "/" => 0xBF,
        ";" => 0xBA,
        "'" => 0xDE,
        "[" => 0xDB,
        "]" => 0xDD,
        "\\" => 0xDC,
        "`" => 0xC0,
        _ => {
            let chars: Vec<char> = n.chars().collect();
            if chars.len() == 1 && chars[0].is_ascii_alphanumeric() {
                return Some(chars[0].to_ascii_uppercase() as u16);
            }
            if let Some(num) = lower.strip_prefix('f').and_then(|d| d.parse::<u16>().ok()) {
                if (1..=24).contains(&num) {
                    return Some(0x70 + num - 1);
                }
            }
            if let Some(num) = lower.strip_prefix("num").and_then(|d| d.parse::<u16>().ok()) {
                if num <= 9 {
                    return Some(0x60 + num);
                }
            }
            return None;
        }
    };
    Some(code)
}

fn media_vk(key: &str) -> Option<u16> {
    Some(match key {
        "volume_up" => 0xAF,
        "volume_down" => 0xAE,
        "mute" => 0xAD,
        "play_pause" => 0xB3,
        "next" => 0xB0,
        "previous" => 0xB1,
        "stop" => 0xB2,
        _ => return None,
    })
}

/// Does the action. Setup switching is the runtime's job and is skipped here.
pub fn perform(what: &What) {
    #[cfg(windows)]
    match what {
        What::Keys { keys } => {
            let codes: Vec<u16> = keys.iter().filter_map(|k| vk(k)).collect();
            if codes.len() == keys.len() {
                win::chord(&codes);
            }
        }
        What::Media { key } => {
            if let Some(code) = media_vk(key) {
                win::chord(&[code]);
            }
        }
        What::Scroll { direction, amount } => {
            let n = (*amount).clamp(1, 20);
            match direction.as_str() {
                "up" => win::wheel(false, n),
                "down" => win::wheel(false, -n),
                "right" => win::wheel(true, n),
                "left" => win::wheel(true, -n),
                _ => {}
            }
        }
        What::Open { target } => {
            if !target.trim().is_empty() {
                win::open(target.trim());
            }
        }
        What::Press { button } => {
            crate::uia::press(button);
        }
        What::Setup { .. } | What::None => {}
    }
    #[cfg(not(windows))]
    let _ = what;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_map_to_virtual_keys() {
        assert_eq!(vk("Ctrl"), Some(0x11));
        assert_eq!(vk("z"), Some(b'Z' as u16));
        assert_eq!(vk("F5"), Some(0x74));
        assert_eq!(vk("="), Some(0xBB));
        assert_eq!(vk("\\"), Some(0xDC));
        assert_eq!(vk("Right"), Some(0x27));
        assert_eq!(vk("nonsense"), None);
    }
}
