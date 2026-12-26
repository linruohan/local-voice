mod browse;
mod commands;
mod dict;
mod dict_more;
mod doctor;
mod doctor_text;
mod eval;
mod literal;
mod models;
mod models_download;
mod speech;

use std::process::ExitCode;

use anyhow::Result;

mod args;
mod support;

pub(crate) use args::*;
pub(crate) use support::*;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

mod run;

fn run() -> Result<()> {
    run::run()
}
