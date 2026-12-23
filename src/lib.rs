mod app;
mod config;
mod git;
mod history_state;
mod install;
mod loader;
mod term;
mod ui;

pub use ui::{Kind, build_bonsai};

use std::io;

use app::{AlberoApp, ScreenshotZoom};
use eframe::egui;
use term::{Backend, Outcome};

pub fn run() {
    if let Some(exit_code) = install::run_cli() {
        std::process::exit(exit_code);
    }
    if let Err(err) = run_app() {
        eprintln!("albero: {err}");
        std::process::exit(1);
    }
}

fn run_app() -> Result<(), Box<dyn std::error::Error>> {
    let mut force_window = false;
    let mut force_backend: Option<Backend> = None;
    let mut config_path: Option<std::path::PathBuf> = None;
    let mut screenshot: Option<std::path::PathBuf> = None;
    let mut zoom: Option<ScreenshotZoom> = None;
    let mut focus: Option<String> = None;
    let mut debug_positions = false;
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
            "--screenshot" => {
                if let Some(path) = args.next() {
                    screenshot = Some(path.into());
                }
            }
            "--zoom" => {
                if let Some(value) = args.next() {
                    zoom = parse_screenshot_zoom(&value);
                }
            }
            "--focus" => {
                if let Some(value) = args.next() {
                    focus = Some(value);
                }
            }
            "--debug-positions" => debug_positions = true,
            _ => {
                if let Some(path) = arg.strip_prefix("--config=") {
                    config_path = Some(path.into());
                } else if let Some(path) = arg.strip_prefix("--screenshot=") {
                    screenshot = Some(path.into());
                } else if let Some(value) = arg.strip_prefix("--zoom=") {
                    zoom = parse_screenshot_zoom(value);
                } else if let Some(value) = arg.strip_prefix("--focus=") {
                    focus = Some(value.to_owned());
                }
            }
        }
    }
    if screenshot.is_some() {
        force_window = true;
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
                    if !term::is_windows_terminal() && forced_backend {
                        return Err(message.into());
                    }
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    run_window(screenshot, debug_positions, zoom, focus)
        .map_err(|err| io::Error::other(err.to_string()).into())
}

const ICON_SIZE: u32 = 256;
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_256.rgba");

fn parse_screenshot_zoom(value: &str) -> Option<ScreenshotZoom> {
    if value == "max" {
        return Some(ScreenshotZoom::Max);
    }
    value
        .parse::<f32>()
        .ok()
        .filter(|factor| factor.is_finite() && *factor > 0.0)
        .map(ScreenshotZoom::Factor)
}

fn run_window(
    screenshot: Option<std::path::PathBuf>,
    debug_positions: bool,
    zoom: Option<ScreenshotZoom>,
    focus: Option<String>,
) -> eframe::Result {
    let cfg = config::config();
    let (width, height) = if screenshot.is_some() {
        (1280.0, 800.0)
    } else {
        (cfg.window_width as f32, cfg.window_height as f32)
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_inner_size([width, height])
        .with_min_inner_size([width.min(520.0), height.min(360.0)])
        .with_icon(egui::IconData {
            rgba: ICON_RGBA.to_vec(),
            width: ICON_SIZE,
            height: ICON_SIZE,
        });
    if screenshot.is_some() {
        viewport = viewport.with_resizable(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Albero",
        options,
        Box::new(move |cc| {
            let app = AlberoApp::new(cc);
            let app = match screenshot {
                Some(path) => app.with_screenshot(path, zoom, focus),
                None => app,
            };
            Ok(Box::new(app.with_debug_positions(debug_positions)))
        }),
    )
}
