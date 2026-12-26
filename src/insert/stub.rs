use anyhow::{bail, Result};

pub fn modifiers_held() -> bool {
    false
}

pub fn type_text(_text: &str) -> Result<usize> {
    bail!("typing at the cursor needs Windows in this build")
}

pub fn backspace(_count: usize) -> Result<()> {
    bail!("typing at the cursor needs Windows in this build")
}

pub fn foreground_id() -> isize {
    0
}

pub fn focused_control() -> isize {
    0
}

pub fn is_elevated() -> bool {
    false
}

pub fn foreground_blocks_typing() -> bool {
    false
}

pub fn restart_elevated() -> Result<()> {
    bail!("restart as administrator needs Windows in this build")
}
