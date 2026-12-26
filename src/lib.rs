// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod color;
// remove in T10
#[allow(dead_code)]
mod config;
// remove in T5
#[allow(dead_code)]
mod geom2d;
mod install;
mod tui;

pub use albero_core::layout::{Kind, build_bonsai};

use std::io::{self, Write};
use std::path::PathBuf;

const MAX_DUMP_SIDE: u64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Zoom {
    Factor(f32),
    Max,
}

#[derive(Debug, Default, PartialEq)]
struct Cli {
    config_path: Option<PathBuf>,
    dump: Option<(u16, u16)>,
    zoom: Option<Zoom>,
    focus: Option<String>,
}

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
    let cli = parse_args(std::env::args().skip(1)).map_err(invalid_arg)?;
    config::init(cli.config_path.as_deref());
    install::auto_register_if_installed();
    if let Some((cols, rows)) = cli.dump {
        let text = tui::dump(cols, rows, cli.zoom, cli.focus)?;
        print!("{text}");
        io::stdout().flush()?;
        Ok(())
    } else {
        tui::run(cli.zoom, cli.focus)
    }
}

fn parse_args<I>(raw: I) -> Result<Cli, String>
where
    I: IntoIterator<Item = String>,
{
    let mut args = raw.into_iter();
    let mut cli = Cli::default();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag.to_owned(), Some(value.to_owned())),
            None => (arg, None),
        };
        let mut take = |name: &str| -> Result<String, String> {
            inline
                .clone()
                .or_else(|| args.next())
                .ok_or_else(|| format!("{name} requires a value"))
        };
        match flag.as_str() {
            "--config" => cli.config_path = Some(take("--config")?.into()),
            "--dump" => cli.dump = Some(parse_dump_size(&take("--dump")?)?),
            "--zoom" => cli.zoom = Some(parse_zoom(&take("--zoom")?)?),
            "--focus" => {
                let value = take("--focus")?;
                if value.trim().is_empty() {
                    return Err("--focus requires a branch name".to_owned());
                }
                cli.focus = Some(value);
            }
            _ => return Err(format!("unknown argument `{flag}`")),
        }
    }
    Ok(cli)
}

fn parse_dump_size(value: &str) -> Result<(u16, u16), String> {
    let Some((cols, rows)) = value.split_once('x') else {
        return Err(format!(
            "invalid --dump size `{value}`: expected <COLS>x<ROWS>"
        ));
    };
    let cols = parse_dump_dimension("columns", cols, value)?;
    let rows = parse_dump_dimension("rows", rows, value)?;
    Ok((cols, rows))
}

fn parse_dump_dimension(label: &str, text: &str, value: &str) -> Result<u16, String> {
    let number: u64 = text
        .parse()
        .map_err(|_| format!("invalid --dump size `{value}`: expected <COLS>x<ROWS>"))?;
    if number == 0 {
        return Err(format!(
            "invalid --dump size `{value}`: {label} must be greater than zero"
        ));
    }
    if number > MAX_DUMP_SIDE {
        return Err(format!(
            "invalid --dump size `{value}`: {label} must be at most {MAX_DUMP_SIDE}"
        ));
    }
    Ok(number as u16)
}

fn parse_zoom(value: &str) -> Result<Zoom, String> {
    if value == "max" {
        return Ok(Zoom::Max);
    }
    let Ok(factor) = value.parse::<f32>() else {
        return Err(format!(
            "invalid --zoom `{value}`: expected a positive number or `max`"
        ));
    };
    if !factor.is_finite() || factor <= 0.0 {
        return Err(format!(
            "invalid --zoom `{value}`: expected a positive finite number or `max`"
        ));
    }
    Ok(Zoom::Factor(factor))
}

fn invalid_arg(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dump_sizes() {
        assert_eq!(parse_dump_size("120x40").unwrap(), (120, 40));
        assert_eq!(parse_dump_size("1x1").unwrap(), (1, 1));
        assert!(parse_dump_size("0x40").is_err());
        assert!(parse_dump_size("120x0").is_err());
        assert!(parse_dump_size("garbage").is_err());
        assert!(parse_dump_size("120xabc").is_err());
        assert!(parse_dump_size("1001x40").is_err());
        assert!(parse_dump_size("999999x999999").is_err());
    }

    #[test]
    fn parses_cli_options() {
        let cli = parse_args(
            [
                "--dump=80x24",
                "--zoom=3",
                "--focus",
                "feature/01",
                "--config",
                "settings.toml",
            ]
            .map(str::to_owned),
        )
        .unwrap();
        assert_eq!(cli.config_path, Some(PathBuf::from("settings.toml")));
        assert_eq!(cli.dump, Some((80, 24)));
        assert_eq!(cli.zoom, Some(Zoom::Factor(3.0)));
        assert_eq!(cli.focus.as_deref(), Some("feature/01"));
        assert_eq!(
            parse_args(["--zoom", "max"].map(str::to_owned))
                .unwrap()
                .zoom,
            Some(Zoom::Max)
        );
        assert!(parse_args(["--zoom", "0"].map(str::to_owned)).is_err());
        assert!(parse_args(["--zoom", "nope"].map(str::to_owned)).is_err());
        assert!(parse_args(["--dump"].map(str::to_owned)).is_err());
        assert!(parse_args(["--focus", " "].map(str::to_owned)).is_err());
    }
}
