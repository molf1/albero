// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod color;
// remove in T10
#[allow(dead_code)]
mod config;
mod install;
mod tui;

pub use albero_core::layout::{Kind, build_bonsai};

use std::io;
use std::path::PathBuf;

pub fn run() {
    if let Some(exit_code) = install::run_cli() {
        std::process::exit(exit_code);
    }
    if let Err(err) = run_app() {
        eprintln!("albero: {err}");
        std::process::exit(1);
    }
}

fn run_app() -> io::Result<()> {
    let config_path = parse_config_arg()?;
    config::init(config_path.as_deref());
    install::auto_register_if_installed();
    tui::run()
}

fn parse_config_arg() -> io::Result<Option<PathBuf>> {
    let mut config_path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--config" {
            let value = args
                .next()
                .ok_or_else(|| invalid_arg("--config requires a path"))?;
            config_path = Some(value.into());
        } else if let Some(path) = arg.strip_prefix("--config=") {
            config_path = Some(path.into());
        } else {
            return Err(invalid_arg(format!("unknown argument `{arg}`")));
        }
    }
    Ok(config_path)
}

fn invalid_arg(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}
