const CODE_PROCESSES: &[&str] = &[
    "code.exe",
    "cursor.exe",
    "devenv.exe",
    "idea64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "goland64.exe",
    "clion64.exe",
    "rider64.exe",
    "sublime_text.exe",
    "notepad++.exe",
    "windowsterminal.exe",
    "wt.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "windsurf.exe",
    "mintty.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
];

pub fn is_code_process(name: &str) -> bool {
    let file = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    CODE_PROCESSES.iter().any(|item| *item == file)
}
