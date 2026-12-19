use anyhow::Result;

pub fn type_text(text: &str) -> Result<usize> {
    if text.is_empty() {
        return Ok(0);
    }
    platform::type_text(text)
}

#[cfg(windows)]
mod platform {
    use anyhow::{bail, Result};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VK_RETURN,
    };

    fn key_event(vk: u16, scan: u16, flags: u32) -> INPUT {
        let mut input: INPUT = unsafe { std::mem::zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous = INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        };
        input
    }

    pub fn type_text(text: &str) -> Result<usize> {
        let mut events: Vec<INPUT> = Vec::with_capacity(text.len() * 2 + 4);

        for unit in text.encode_utf16() {
            match unit {
                0x0A => {
                    events.push(key_event(VK_RETURN, 0, 0));
                    events.push(key_event(VK_RETURN, 0, KEYEVENTF_KEYUP));
                }
                0x0D => {}
                other => {
                    events.push(key_event(0, other, KEYEVENTF_UNICODE));
                    events.push(key_event(0, other, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }

        if events.is_empty() {
            return Ok(0);
        }

        let mut sent_total = 0usize;
        for batch in events.chunks(64) {
            let sent = unsafe {
                SendInput(
                    batch.len() as u32,
                    batch.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            if sent == 0 {
                bail!("SendInput was blocked (the focused window may need higher privileges)");
            }
            sent_total += sent as usize;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        Ok(sent_total / 2)
    }
}

#[cfg(not(windows))]
mod platform {
    use anyhow::{bail, Result};

    pub fn type_text(_text: &str) -> Result<usize> {
        bail!("typing at the cursor needs Windows in this build")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_a_no_op() {
        assert_eq!(type_text("").unwrap_or(0), 0);
    }
}
