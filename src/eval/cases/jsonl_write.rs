use super::jsonl::{eval_cases_path, eval_pair_ok};

pub fn append_eval_case(
    home: &std::path::Path,
    from: &str,
    to: &str,
    undone: bool,
) -> std::io::Result<()> {
    if !eval_pair_ok(from, to) {
        return Ok(());
    }
    use std::io::Write;
    let path = eval_cases_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let line = serde_json::json!({
        "from": from,
        "to": to,
        "undone": undone,
    });
    writeln!(file, "{line}")
}
