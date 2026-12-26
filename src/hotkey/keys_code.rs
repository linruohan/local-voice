use super::KeySpec;

impl KeySpec {
    pub fn from_code(code: u32) -> Option<Self> {
        let named: Option<&'static str> = match code {
            0xA3 => Some("RightCtrl"),
            0xA5 => Some("RightAlt"),
            0xA2 => Some("LeftCtrl"),
            0xA4 => Some("LeftAlt"),
            0xA1 => Some("RightShift"),
            0xA0 => Some("LeftShift"),
            0x14 => Some("CapsLock"),
            0x91 => Some("ScrollLock"),
            0x13 => Some("Pause"),
            0x20 => Some("Space"),
            0x09 => Some("Tab"),
            0x2D => Some("Insert"),
            0x05 => Some("Mouse4"),
            0x06 => Some("Mouse5"),
            _ => None,
        };
        if let Some(name) = named {
            return Some(Self {
                code,
                name: name.to_string(),
            });
        }
        if (0x70..=0x87).contains(&code) {
            return Some(Self {
                code,
                name: format!("F{}", code - 0x70 + 1),
            });
        }
        if (b'A' as u32..=b'Z' as u32).contains(&code) {
            return Some(Self {
                code,
                name: ((code as u8) as char).to_string(),
            });
        }
        if (b'0' as u32..=b'9' as u32).contains(&code) {
            return Some(Self {
                code,
                name: ((code as u8) as char).to_string(),
            });
        }
        None
    }
}

impl Default for KeySpec {
    fn default() -> Self {
        Self {
            code: 0x77,
            name: "F8".to_string(),
        }
    }
}
