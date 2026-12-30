use std::path::Path;

use anyhow::{bail, Context, Result};

use super::{load_dictionary, load_settings};

mod chunk;
mod hotwords;
pub(crate) use chunk::chunk_report;
pub(crate) use hotwords::eval_hotwords;

pub(super) fn eval_polish(home: &Path, file: Option<&Path>, json: bool) -> Result<()> {
    let settings = load_settings(home);
    let dictionary = load_dictionary(home);
    let mut cases = if let Some(path) = file {
        if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            local_voice::eval::load_eval_cases(path)
                .with_context(|| format!("无法读取对照文件 {}", path.display()))?
        } else {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("无法读取对照文件 {}", path.display()))?;
            serde_json::from_str(&text).context("对照文件需要是原文/期望句数组")?
        }
    } else {
        local_voice::eval::builtin_cases()
    };
    if file.is_none() {
        cases.extend(local_voice::eval::retain_live_eval_cases(
            local_voice::eval::load_eval_cases(&local_voice::eval::eval_cases_path(home))
                .context("无法读取 eval_cases.jsonl")?,
            &dictionary,
        ));
    }
    let options = if file.is_some() {
        local_voice::rewrite::PolishOptions::load(home, &settings)
    } else {
        local_voice::rewrite::PolishOptions {
            literals: local_voice::literal::LiteralBook::load(
                &local_voice::literal::LiteralBook::path_in(home),
            )
            .pairs(),
            ..local_voice::rewrite::PolishOptions::default()
        }
    };
    let report = local_voice::eval::run(&cases, &dictionary, &options);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{} 句，通过 {}，失败 {}；负例 {}，误改 {}",
            report.total, report.passed, report.failed, report.negatives, report.false_rewrites
        );
        for case in &report.cases {
            if !case.ok {
                println!("  {} => {}（期望 {}）", case.raw, case.got, case.expected);
            }
        }
    }
    if report.failed > 0 {
        bail!("定稿对照有 {} 句不一致", report.failed);
    }
    Ok(())
}
