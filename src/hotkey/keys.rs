use anyhow::{bail, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpec {
    pub code: u32,
    pub(crate) name: String,
}

impl KeySpec {
    pub fn label(&self) -> &str {
        &self.name
    }

    pub fn parse(value: &str) -> Result<Self> {
        let raw = value.trim();
        if raw.is_empty() {
            bail!("empty key name");
        }
        let lower = raw.to_ascii_lowercase().replace(['-', '_', ' '], "");

        if let Some(number) = lower.strip_prefix('f') {
            if let Ok(index) = number.parse::<u32>() {
                if (1..=24).contains(&index) {
                    return Ok(Self {
                        code: 0x70 + index - 1,
                        name: format!("F{index}"),
                    });
                }
            }
        }

        let named: Option<(u32, &'static str)> = match lower.as_str() {
            "rightctrl" | "rctrl" => Some((0xA3, "RightCtrl")),
            "rightalt" | "ralt" | "altgr" => Some((0xA5, "RightAlt")),
            "leftctrl" | "lctrl" | "ctrl" => Some((0xA2, "LeftCtrl")),
            "leftalt" | "lalt" | "alt" => Some((0xA4, "LeftAlt")),
            "rightshift" | "rshift" => Some((0xA1, "RightShift")),
            "leftshift" | "lshift" | "shift" => Some((0xA0, "LeftShift")),
            "capslock" => Some((0x14, "CapsLock")),
            "scrolllock" => Some((0x91, "ScrollLock")),
            "pause" => Some((0x13, "Pause")),
            "space" => Some((0x20, "Space")),
            "tab" => Some((0x09, "Tab")),
            "insert" => Some((0x2D, "Insert")),
            "mouse4" | "xbutton1" | "mb4" => Some((0x05, "Mouse4")),
            "mouse5" | "xbutton2" | "mb5" => Some((0x06, "Mouse5")),
            _ => None,
        };
        if let Some((code, name)) = named {
            return Ok(Self {
                code,
                name: name.to_string(),
            });
        }

        if raw.chars().count() == 1 {
            let ch = raw.chars().next().unwrap_or(' ');
            if ch.is_ascii_alphabetic() {
                return Ok(Self {
                    code: ch.to_ascii_uppercase() as u32,
                    name: ch.to_ascii_uppercase().to_string(),
                });
            }
            if ch.is_ascii_digit() {
                return Ok(Self {
                    code: ch as u32,
                    name: ch.to_string(),
                });
            }
        }

        bail!("unknown key {raw}; use F1-F24, Ctrl, Alt, Shift, Space, CapsLock, Mouse4, Mouse5 or a letter")
    }
}
