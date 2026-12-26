use anyhow::{bail, Result};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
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

pub fn modifiers_held() -> bool {
    unsafe {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            .any(|key| GetAsyncKeyState(key as i32) as u16 & 0x8000 != 0)
    }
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
    for batch in events.chunks(128) {
        let sent = unsafe {
            SendInput(
                batch.len() as u32,
                batch.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != batch.len() as u32 {
            bail!("SendInput was blocked (the focused window may need higher privileges)");
        }
        sent_total += sent as usize;
    }

    Ok(sent_total / 2)
}

pub fn backspace(count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mut events: Vec<INPUT> = Vec::with_capacity(count * 2);
    for _ in 0..count {
        events.push(key_event(VK_BACK, 0, 0));
        events.push(key_event(VK_BACK, 0, KEYEVENTF_KEYUP));
    }
    for batch in events.chunks(128) {
        let sent = unsafe {
            SendInput(
                batch.len() as u32,
                batch.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != batch.len() as u32 {
            bail!("SendInput was blocked (the focused window may need higher privileges)");
        }
    }
    Ok(())
}
