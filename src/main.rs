mod app;
mod config;
mod git;
mod history_state;
mod install;
mod loader;
mod term;
mod ui;

use std::io;

use app::AlberoApp;
use eframe::egui;
use term::{Backend, Outcome};

fn main() {
    if let Some(exit_code) = install::run_cli() {
        std::process::exit(exit_code);
    }
    if let Err(err) = run() {
        eprintln!("albero: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut force_window = false;
    let mut force_backend: Option<Backend> = None;
    let mut config_path: Option<std::path::PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--window" => force_window = true,
            "--sixel" => force_backend = Some(Backend::Sixel),
            "--kitty" => force_backend = Some(Backend::Kitty),
            "--config" => {
                if let Some(path) = args.next() {
                    config_path = Some(path.into());
                }
            }
            _ => {
                if let Some(path) = arg.strip_prefix("--config=") {
                    config_path = Some(path.into());
                }
            }
        }
    }
    config::init(config_path.as_deref());
    install::auto_register_if_installed();

    if !force_window {
        let forced_backend = force_backend.is_some();
        let mut next_backend = force_backend.or_else(term::detect_from_env);
        while let Some(backend) = next_backend.take() {
            match term::run(backend, !forced_backend, |ctx| {
                AlberoApp::new_with_ctx(ctx, false)
            }) {
                Ok(Outcome::Completed) => return Ok(()),
                Ok(Outcome::Unsupported(message)) => {
                    if term::is_windows_terminal() {
                        if backend == Backend::Kitty {
                            // Windows Terminal does not support Kitty graphics yet:
                            // fall back to Sixel, then to the native window.
                            next_backend = Some(Backend::Sixel);
                        }
                    } else if forced_backend {
                        return Err(message.into());
                    }
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    run_window().map_err(|err| io::Error::other(err.to_string()).into())
}

const ICON_SIZE: u32 = 256;
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_256.rgba");

fn run_window() -> eframe::Result {
    let cfg = config::config();
    let width = cfg.window_width as f32;
    let height = cfg.window_height as f32;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([width, height])
            .with_min_inner_size([width.min(520.0), height.min(360.0)])
            .with_icon(egui::IconData {
                rgba: ICON_RGBA.to_vec(),
                width: ICON_SIZE,
                height: ICON_SIZE,
            }),
        ..Default::default()
    };

    eframe::run_native(
        "Albero",
        options,
        Box::new(|cc| Ok(Box::new(AlberoApp::new(cc)))),
    )
}
