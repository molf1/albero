// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod kitty;
mod raster;
mod sixel;
mod sys;

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Vec2};

use raster::Rasterizer;
use sixel::SixelPalette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleKey {
    pub generation: u64,
    pub commits: usize,
    pub revision: u64,
    pub camera_x: u32,
    pub camera_y: u32,
    pub zoom: u32,
    pub viewport: [u32; 4],
    pub selection: u64,
}

pub trait TerminalApp {
    fn frame(&mut self, ui: &mut egui::Ui);
    fn background(&self) -> [u8; 3];
    fn idle_key(&self, viewport: Rect) -> Option<IdleKey> {
        let _ = viewport;
        None
    }
    fn set_static_only(&mut self, _static_only: bool) {}
    fn paint_idle_particles(&mut self, _ui: &mut egui::Ui, _viewport: Rect, _time: f32) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    Kitty,
    Sixel,
}

pub enum Outcome {
    Completed,
    Unsupported(String),
}

const UI_SCALE: f32 = 1.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalCaps {
    pub kitty: bool,
    pub sixel: bool,
}

pub fn choose_backend(
    forced: Option<Backend>,
    force_window: bool,
    probe_kitty: impl FnOnce() -> bool,
) -> Option<Backend> {
    if force_window {
        return None;
    }
    if let Some(backend) = forced {
        return Some(backend);
    }
    probe_kitty().then_some(Backend::Kitty)
}

const PROBE_TIMEOUT: Duration = Duration::from_millis(200);

/// Queries the terminal itself: Kitty graphics (`a=q`) followed by DA1 (`ESC[c`).
/// The terminal is put into raw/no-echo mode only for the probe and restored
/// before returning. A DA1 answer without Kitty OK falls back immediately.
pub fn probe_capabilities() -> TerminalCaps {
    if !sys::is_tty() {
        return TerminalCaps::default();
    }
    let Ok(_guard) = sys::RawGuard::enable() else {
        return TerminalCaps::default();
    };
    let mut caps = TerminalCaps::default();
    {
        let mut out = io::stdout().lock();
        if out
            .write_all(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c")
            .is_err()
            || out.flush().is_err()
        {
            return caps;
        }
    }
    let mut parser = Parser::new();
    let mut buf = [0u8; 1024];
    let deadline = Instant::now() + PROBE_TIMEOUT;
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let wait = remaining.min(Duration::from_millis(25));
        match sys::read_stdin_poll(&mut buf, wait) {
            Ok(Some(0)) | Err(_) => break,
            Ok(None) => continue,
            Ok(Some(n)) => parser.feed(&buf[..n]),
        }
        let mut got_da1 = false;
        parser.events.retain(|event| match event {
            TermEvent::KittyOk => {
                caps.kitty = true;
                false
            }
            TermEvent::Da1(params) => {
                got_da1 = true;
                caps.sixel = da1_has_sixel(params);
                false
            }
            _ => false,
        });
        if caps.kitty || got_da1 {
            break;
        }
    }
    for _ in 0..8 {
        match sys::read_stdin_poll(&mut buf, Duration::ZERO) {
            Ok(Some(0)) | Ok(None) | Err(_) => break,
            Ok(Some(_)) => {}
        }
    }
    caps
}

#[derive(Debug)]
enum TermEvent {
    Key(u8),
    F1,
    MousePress { x: u32, y: u32, button: u8 },
    MouseRelease { x: u32, y: u32 },
    MouseMove { x: u32, y: u32 },
    Wheel { dir: i32, x: u32, y: u32 },
    Da1(String),
    KittyOk,
    TextArea { w: usize, h: usize },
    CellSize { w: usize, h: usize },
    Focus(bool),
}

struct Parser {
    buf: Vec<u8>,
    events: Vec<TermEvent>,
    esc_since: Option<Instant>,
}

impl Parser {
    fn new() -> Self {
        Self {
            buf: Vec::new(),
            events: Vec::new(),
            esc_since: None,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
        self.parse();
    }

    fn tick_esc(&mut self, now: Instant) {
        if self.buf == [0x1b] {
            let since = *self.esc_since.get_or_insert(now);
            if now.duration_since(since) >= Duration::from_millis(35) {
                self.buf.clear();
                self.esc_since = None;
                self.events.push(TermEvent::Key(b'q'));
            }
        } else {
            self.esc_since = None;
        }
    }

    fn parse(&mut self) {
        while !self.buf.is_empty() {
            let b = self.buf[0];
            if b == 0x1b {
                if self.buf.len() == 1 {
                    if self.esc_since.is_none() {
                        self.esc_since = Some(Instant::now());
                    }
                    break;
                }
                self.esc_since = None;
                match self.buf[1] {
                    b'[' => {
                        let mut end = None;
                        for (i, &c) in self.buf.iter().enumerate().skip(2) {
                            if (0x40..=0x7e).contains(&c) {
                                end = Some(i);
                                break;
                            }
                        }
                        if let Some(i) = end {
                            let seq: Vec<u8> = self.buf.drain(..=i).collect();
                            self.handle_csi(&seq);
                        } else {
                            break;
                        }
                    }
                    b'O' => {
                        if self.buf.len() < 3 {
                            break;
                        }
                        let final_b = self.buf[2];
                        self.buf.drain(..3);
                        if final_b == b'P' {
                            self.events.push(TermEvent::F1);
                        }
                    }
                    b']' => {
                        let mut end = None;
                        for i in 2..self.buf.len() {
                            if self.buf[i] == 0x07 {
                                end = Some(i + 1);
                                break;
                            }
                            if self.buf[i] == 0x1b && self.buf.get(i + 1) == Some(&b'\\') {
                                end = Some(i + 2);
                                break;
                            }
                        }
                        if let Some(e) = end {
                            self.buf.drain(..e);
                        } else {
                            break;
                        }
                    }
                    b'_' => {
                        let mut end = None;
                        for i in 2..self.buf.len() {
                            if self.buf[i] == 0x1b && self.buf.get(i + 1) == Some(&b'\\') {
                                end = Some(i + 2);
                                break;
                            }
                        }
                        if let Some(e) = end {
                            let body: Vec<u8> = self.buf[1..e - 2].to_vec();
                            self.buf.drain(..e);
                            if body.starts_with(b"_G") {
                                let rest = &body[2..];
                                if let Some(semi) = rest.iter().position(|&c| c == b';') {
                                    let payload =
                                        std::str::from_utf8(&rest[semi + 1..]).unwrap_or("");
                                    if payload == "OK" || payload.starts_with("OK") {
                                        self.events.push(TermEvent::KittyOk);
                                    }
                                }
                            }
                        } else {
                            break;
                        }
                    }
                    _ => {
                        self.buf.drain(..2);
                    }
                }
            } else if b == 0x03 || b == b'q' || b == b'Q' {
                self.buf.remove(0);
                self.events.push(TermEvent::Key(b'q'));
            } else if (0x20..=0x7e).contains(&b) {
                self.buf.remove(0);
                self.events.push(TermEvent::Key(b));
            } else if b >= 0xc2 {
                let need = if b < 0xe0 {
                    2
                } else if b < 0xf0 {
                    3
                } else {
                    4
                };
                if self.buf.len() < need {
                    break;
                }
                if let Ok(text) = std::str::from_utf8(&self.buf[..need]) {
                    if let Some(ch) = text.chars().next() {
                        match ch {
                            '\u{043a}' | '\u{041a}' => self.events.push(TermEvent::Key(b'R')),
                            '\u{0439}' | '\u{0419}' => self.events.push(TermEvent::Key(b'q')),
                            _ => {}
                        }
                    }
                    self.buf.drain(..need);
                } else {
                    self.buf.remove(0);
                }
            } else {
                self.buf.remove(0);
            }
        }
    }

    fn handle_csi(&mut self, seq: &[u8]) {
        let Some(&final_b) = seq.last() else {
            return;
        };
        let body = &seq[2..seq.len() - 1];
        let text = std::str::from_utf8(body).unwrap_or("");
        match final_b {
            b'I' => self.events.push(TermEvent::Focus(true)),
            b'O' => self.events.push(TermEvent::Focus(false)),
            b'~' if text.split(';').next() == Some("11") => {
                self.events.push(TermEvent::F1);
            }
            b'P' if text.split(';').next() == Some("1") => {
                self.events.push(TermEvent::F1);
            }
            b'u' if text.split(';').next() == Some("57364") => {
                self.events.push(TermEvent::F1);
            }
            b'c' if text.starts_with('?') => {
                self.events.push(TermEvent::Da1(text[1..].to_owned()));
            }
            b't' => {
                let parts: Vec<u32> = text.split(';').filter_map(|p| p.parse().ok()).collect();
                if parts.len() >= 3 {
                    match parts[0] {
                        4 => self.events.push(TermEvent::TextArea {
                            w: parts[2] as usize,
                            h: parts[1] as usize,
                        }),
                        6 => self.events.push(TermEvent::CellSize {
                            w: parts[2] as usize,
                            h: parts[1] as usize,
                        }),
                        _ => {}
                    }
                }
            }
            b'M' | b'm' if text.starts_with('<') => {
                let parts: Vec<u32> = text[1..]
                    .split(';')
                    .filter_map(|p| p.parse().ok())
                    .collect();
                if parts.len() >= 3 {
                    let cb = parts[0];
                    let x = parts[1];
                    let y = parts[2];
                    if cb & 64 != 0 {
                        match cb & 3 {
                            0 => self.events.push(TermEvent::Wheel { dir: 1, x, y }),
                            1 => self.events.push(TermEvent::Wheel { dir: -1, x, y }),
                            _ => {}
                        }
                    } else if final_b == b'M' {
                        if cb & 32 != 0 {
                            self.events.push(TermEvent::MouseMove { x, y });
                        } else {
                            self.events.push(TermEvent::MousePress {
                                x,
                                y,
                                button: (cb & 3) as u8,
                            });
                        }
                    } else {
                        self.events.push(TermEvent::MouseRelease { x, y });
                    }
                }
            }
            _ => {}
        }
    }
}

struct Session {
    guard: Option<sys::RawGuard>,
    backend: Backend,
}

impl Session {
    fn enter(backend: Backend, pixel_mouse: bool) -> io::Result<Self> {
        let guard = sys::RawGuard::enable()?;
        let mut out = io::stdout().lock();
        out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h")?;
        if backend == Backend::Kitty && pixel_mouse {
            out.write_all(b"\x1b[?1016h")?;
        }
        out.write_all(b"\x1b[?1004h")?;
        out.write_all(b"\x1b[2J\x1b[H")?;
        out.flush()?;
        Ok(Self {
            guard: Some(guard),
            backend,
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut out = io::stdout().lock();
        if self.backend == Backend::Kitty {
            let _ = out.write_all(b"\x1b_Ga=d,d=a,q=2\x1b\\");
        }
        let _ = out.write_all(
            b"\x1b[?1004l\x1b[?1006l\x1b[?1016l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?7h\x1b[?25h\x1b[?1049l",
        );
        let _ = out.flush();
        self.guard.take();
    }
}

fn spawn_reader(wake: Sender<()>) -> (Receiver<Vec<u8>>, bool) {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let spawned = std::thread::Builder::new()
        .name("albero-tty-in".to_owned())
        .spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                match sys::read_stdin(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                        let _ = wake.send(());
                    }
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = wake.send(());
        })
        .is_ok();
    (rx, spawned)
}

#[derive(Clone, Copy)]
struct Metrics {
    cols: usize,
    rows: usize,
    cell_w: f32,
    cell_h: f32,
    content_w: usize,
    content_h: usize,
    pixel_mouse: bool,
}

impl Metrics {
    fn new(
        cols: usize,
        rows: usize,
        cell: Option<(usize, usize)>,
        area: Option<(usize, usize)>,
    ) -> Self {
        let (cell_w, cell_h) = match cell {
            Some((w, h)) => (w as f32, h as f32),
            None => (9.0, 18.0),
        };
        let (content_w, content_h) = match area {
            Some((w, h)) => (w, h),
            None => (
                (cols as f32 * cell_w).round() as usize,
                (rows as f32 * cell_h).round() as usize,
            ),
        };
        Self {
            cols,
            rows,
            cell_w,
            cell_h,
            content_w,
            content_h,
            pixel_mouse: false,
        }
    }

    fn set_cells(&mut self, cols: usize, rows: usize) {
        if cols == 0 || rows == 0 {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.content_w = (cols as f32 * self.cell_w).round() as usize;
        self.content_h = (rows as f32 * self.cell_h).round() as usize;
    }

    fn map_mouse(&self, _backend: Backend, x: u32, y: u32) -> Pos2 {
        let (px, py) = if self.pixel_mouse {
            (x as f32 - 1.0, y as f32 - 1.0)
        } else {
            let cw = self.content_w as f32 / self.cols.max(1) as f32;
            let ch = self.content_h as f32 / self.rows.max(1) as f32;
            ((x as f32 - 0.5) * cw, (y as f32 - 0.5) * ch)
        };
        Pos2::new(px / UI_SCALE, py / UI_SCALE)
    }
}

fn drain_rx(rx: &Receiver<Vec<u8>>, parser: &mut Parser) -> (bool, bool) {
    let mut alive = true;
    let mut got_input = false;
    loop {
        match rx.try_recv() {
            Ok(chunk) => {
                got_input = true;
                parser.feed(&chunk);
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                alive = false;
                break;
            }
        }
    }
    (alive, got_input)
}

fn da1_has_sixel(params: &str) -> bool {
    params.split(';').any(|part| {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        digits == "4"
    })
}

fn save_rgb_png(path: &Path, rgb: &[u8], w: usize, h: usize) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|err| io::Error::other(err.to_string()))?;
    writer
        .write_image_data(rgb)
        .map_err(|err| io::Error::other(err.to_string()))?;
    writer
        .finish()
        .map_err(|err| io::Error::other(err.to_string()))
}

/// Renders one window-sized frame through the CPU rasterizer without a
/// terminal or native window and saves it as PNG. Same 1280×800 viewport and
/// 1.0 pixel scale as the native window screenshots.
pub fn render_headless_png(
    path: &Path,
    zoom: Option<crate::app::ScreenshotZoom>,
    focus: Option<String>,
    debug_positions: bool,
) -> io::Result<()> {
    const W: usize = 1280;
    const H: usize = 800;
    const SCALE: f32 = 1.0;
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(SCALE);
    let mut app = crate::app::AlberoApp::new_with_ctx(ctx.clone(), true)
        .with_debug_positions(debug_positions);
    let bg = app.background();
    let mut raster = Rasterizer::new(bg);
    raster.resize(W, H);
    let start = Instant::now();
    let mut zoom_applied = false;
    let mut focus = focus;
    let mut loaded_at: Option<Instant> = None;
    loop {
        if start.elapsed() > Duration::from_secs(20) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "timed out waiting for repository history",
            ));
        }
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(W as f32 / SCALE, H as f32 / SCALE),
            )),
            time: Some(start.elapsed().as_secs_f64()),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.frame(ui));
        raster.apply_textures(&output.textures_delta);
        output.textures_delta.clear();
        let primitives = ctx.tessellate(output.shapes, SCALE);
        raster.render(&primitives, SCALE);
        if app.headless_ready() {
            if !zoom_applied {
                app.headless_apply_view(zoom, focus.take());
                zoom_applied = true;
            }
            let since = *loaded_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(1500) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    save_rgb_png(path, &raster.rgb, W, H)
}

pub fn run<A: TerminalApp, F: FnOnce(egui::Context) -> A>(
    backend: Backend,
    make_app: F,
) -> io::Result<Outcome> {
    if !sys::is_tty() {
        return Ok(Outcome::Unsupported(
            "stdin/stdout is not a terminal".to_owned(),
        ));
    }
    let pixel_mouse = backend == Backend::Kitty;
    let session = match Session::enter(backend, pixel_mouse) {
        Ok(session) => session,
        Err(err) if err.kind() == io::ErrorKind::Unsupported => {
            return Ok(Outcome::Unsupported(err.to_string()));
        }
        Err(err) => return Err(err),
    };
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    let (rx, spawned) = spawn_reader(wake_tx.clone());
    if !spawned {
        return Ok(Outcome::Unsupported(
            "could not start terminal reader".to_owned(),
        ));
    }

    let mut parser = Parser::new();
    let mut out = io::stdout().lock();

    out.write_all(b"\x1b[16t\x1b[14t")?;
    out.flush()?;
    let mut cell_reply: Option<(usize, usize)> = None;
    let mut area_reply: Option<(usize, usize)> = None;
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline && (cell_reply.is_none() || area_reply.is_none()) {
        let _ = drain_rx(&rx, &mut parser);
        let mut i = 0;
        while i < parser.events.len() {
            match parser.events[i] {
                TermEvent::CellSize { w, h } => {
                    cell_reply = Some((w, h));
                    parser.events.remove(i);
                }
                TermEvent::TextArea { w, h } => {
                    area_reply = Some((w, h));
                    parser.events.remove(i);
                }
                _ => i += 1,
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let (cols, rows) = sys::size_cells().unwrap_or((110, 32));
    let mut metrics = Metrics::new(cols, rows, cell_reply, area_reply);
    metrics.pixel_mouse = backend == Backend::Kitty;
    if metrics.content_w < 64 || metrics.content_h < 64 {
        metrics = Metrics::new(cols, rows, Some((9, 18)), None);
    }
    parser.buf.clear();
    parser.events.clear();
    parser.esc_since = None;
    let env_seconds = std::env::var("ALBERO_TEST_SECONDS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok());
    let mut stats = Stats::default();
    let clock_start = Instant::now();
    let result = frame_loop(
        &rx,
        &wake_rx,
        wake_tx,
        &mut parser,
        &mut out,
        backend,
        make_app,
        &mut metrics,
        &clock_start,
        env_seconds,
        &mut stats,
    );

    drop(out);
    let exit_time = clock_start.elapsed();
    let sent_fps = stats.frames as f64 / exit_time.as_secs_f64().max(1e-6);
    let loop_fps = stats.ticks as f64 / exit_time.as_secs_f64().max(1e-6);
    let report = format!(
        "backend={:?} size={}x{} cols={}x{} cell={:.1}x{:.1} ticks={} frames={} seconds={:.2} loop_fps={:.1} fps={:.1} avg_work_ms={:.2} avg_bytes={} colors={} palette_changes={} ms(ui={:.2} tess={:.2} raster={:.2} diff={:.2} zlib={:.2} write={:.2}) tris={} px={} text_px={}\n",
        backend,
        metrics.content_w,
        metrics.content_h,
        metrics.cols,
        metrics.rows,
        metrics.cell_w,
        metrics.cell_h,
        stats.ticks,
        stats.frames,
        exit_time.as_secs_f64(),
        loop_fps,
        sent_fps,
        stats.avg_work_ms(),
        stats.bytes.checked_div(stats.frames).unwrap_or(0),
        stats.palette_colors,
        stats.palette_changes,
        stats.per_tick_ms(stats.t_run),
        stats.per_tick_ms(stats.t_tess),
        stats.per_tick_ms(stats.t_raster),
        stats.per_tick_ms(stats.t_diff),
        stats.per_tick_ms(stats.t_encode),
        stats.per_tick_ms(stats.t_write),
        stats.tris,
        stats.px,
        stats.text_px,
    );
    if env_seconds.is_some() || std::env::var_os("ALBERO_STATS").is_some() {
        eprint!("{report}");
    }
    drop(session);
    result?;
    Ok(Outcome::Completed)
}

#[derive(Default)]
struct Stats {
    ticks: u64,
    frames: u64,
    bytes: u64,
    work: Duration,
    palette_changes: u32,
    palette_colors: usize,
    t_run: Duration,
    t_tess: Duration,
    t_raster: Duration,
    t_diff: Duration,
    t_encode: Duration,
    t_write: Duration,
    tris: u64,
    px: u64,
    text_px: u64,
}

impl Stats {
    fn per_tick_ms(&self, d: Duration) -> f64 {
        if self.ticks == 0 {
            0.0
        } else {
            d.as_secs_f64() * 1000.0 / self.ticks as f64
        }
    }

    fn avg_work_ms(&self) -> f64 {
        if self.ticks == 0 {
            0.0
        } else {
            self.work.as_secs_f64() * 1000.0 / self.ticks as f64
        }
    }
}

const KITTY_IMAGE_ID: u32 = 1;
const SIZE_POLL: Duration = Duration::from_millis(100);
const IDLE_STATIC_DELAY: Duration = Duration::from_millis(1200);

fn send_size_query(out: &mut io::StdoutLock<'_>) {
    let _ = out.write_all(b"\x1b[16t\x1b[14t");
    let _ = out.flush();
}

fn interaction_interval() -> Duration {
    let fps = crate::config::config().scene.interaction_fps.max(1);
    Duration::from_secs_f64(1.0 / f64::from(fps))
}

fn idle_interval() -> Duration {
    let fps = crate::config::config().scene.idle_fps.max(1);
    Duration::from_secs_f64(1.0 / f64::from(fps))
}

fn schedule_next_repaint(delay: Duration, frame_start: Instant, now: Instant) -> Option<Instant> {
    if delay == Duration::MAX {
        None
    } else if delay == Duration::ZERO {
        Some((frame_start + interaction_interval()).max(now))
    } else {
        Some((frame_start + delay).max(now))
    }
}

#[allow(clippy::too_many_arguments)]
fn frame_loop<A: TerminalApp, F: FnOnce(egui::Context) -> A>(
    rx: &Receiver<Vec<u8>>,
    wake_rx: &Receiver<()>,
    wake_tx: Sender<()>,
    parser: &mut Parser,
    out: &mut io::StdoutLock<'_>,
    backend: Backend,
    make_app: F,
    metrics: &mut Metrics,
    start: &Instant,
    env_seconds: Option<f64>,
    stats: &mut Stats,
) -> io::Result<()> {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(UI_SCALE);
    let main_thread = std::thread::current().id();
    let wake = std::sync::Arc::new(std::sync::Mutex::new(wake_tx));
    let wake_cb = wake.clone();
    ctx.set_request_repaint_callback(move |_| {
        if std::thread::current().id() != main_thread
            && let Ok(tx) = wake_cb.lock()
        {
            let _ = tx.send(());
        }
    });
    crate::config::set_reload_waker(move || {
        if let Ok(tx) = wake.lock() {
            let _ = tx.send(());
        }
    });
    let mut app = make_app(ctx.clone());
    let mut bg = app.background();
    let mut raster = Rasterizer::new(bg);
    raster.resize(metrics.content_w, metrics.content_h);
    let mut palette = SixelPalette::from_theme(crate::config::theme());
    let sixel_full = std::env::var("ALBERO_SIXEL_FULL").ok().as_deref() == Some("1");
    let mut clear_needed = true;
    let mut reset_screen = false;
    let mut quit = false;
    let mut button_down = false;
    let mut kitty_image = false;
    let mut out_buf: Vec<u8> = Vec::with_capacity(2_000_000);
    let mut last_size_poll = Instant::now();
    let mut last_cells = (metrics.cols, metrics.rows);
    let mut last_frame_at = Instant::now();
    let mut next_repaint: Option<Instant> = Some(Instant::now());
    let mut avg_work_ms = 16.0f64;
    let env_deadline = env_seconds.map(|secs| *start + Duration::from_secs_f64(secs));
    let idle_ctx = egui::Context::default();
    idle_ctx.set_pixels_per_point(UI_SCALE);
    let mut static_base: Option<Vec<u8>> = None;
    let mut static_key: Option<IdleKey> = None;
    let mut overlay_dirty: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut focused = true;
    let mut activity_at = Instant::now();

    stats.palette_colors = palette.len();
    while wake_rx.try_recv().is_ok() {}

    loop {
        let now = Instant::now();
        if palette.rebuild_for_theme(crate::config::theme()) {
            bg = app.background();
            raster.bg = bg;
            stats.palette_colors = palette.len();
            stats.palette_changes += 1;
            clear_needed = true;
            reset_screen = true;
        }
        let due = next_repaint.is_some_and(|t| t <= now);
        let mut woke = false;
        if !quit && !due {
            let mut timeout = SIZE_POLL;
            if let Some(t) = next_repaint {
                timeout = timeout.min(t.saturating_duration_since(now));
            }
            if let Some(deadline) = env_deadline {
                timeout = timeout.min(deadline.saturating_duration_since(now));
            }
            if let Some(since) = parser.esc_since {
                let esc_deadline = since + Duration::from_millis(35);
                timeout = timeout.min(esc_deadline.saturating_duration_since(now));
            }
            if !timeout.is_zero() {
                match wake_rx.recv_timeout(timeout) {
                    Ok(()) => {
                        woke = true;
                        while wake_rx.try_recv().is_ok() {}
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {}
                }
            }
        }
        let (alive, got_input) = drain_rx(rx, parser);
        if !alive {
            quit = true;
        }
        let now = Instant::now();
        parser.tick_esc(now);
        if quit {
            break;
        }
        if let Some(deadline) = env_deadline
            && now >= deadline
        {
            break;
        }
        let mut size_changed = false;
        if now.duration_since(last_size_poll) >= SIZE_POLL {
            last_size_poll = now;
            if let Some(cells) = sys::size_cells()
                && cells != last_cells
            {
                last_cells = cells;
                let old = (metrics.content_w, metrics.content_h);
                metrics.set_cells(cells.0, cells.1);
                if (metrics.content_w, metrics.content_h) != old {
                    raster.resize(metrics.content_w, metrics.content_h);
                    clear_needed = true;
                    reset_screen = true;
                    size_changed = true;
                }
                send_size_query(out);
            }
        }
        let now = Instant::now();
        let due = next_repaint.is_some_and(|t| t <= now);
        let has_events = !parser.events.is_empty();
        if !(due || woke || got_input || has_events || size_changed) {
            continue;
        }
        let external_activity = got_input || woke || has_events || size_changed;
        if external_activity {
            activity_at = Instant::now();
            static_base = None;
            static_key = None;
            overlay_dirty.clear();
        }
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(
                metrics.content_w as f32 / UI_SCALE,
                metrics.content_h as f32 / UI_SCALE,
            ),
        );
        let current_idle_key = if focused {
            app.idle_key(viewport)
        } else {
            None
        };
        if static_base.is_some() && static_key != current_idle_key {
            static_base = None;
            static_key = None;
            overlay_dirty.clear();
        }
        let idle_age = activity_at.elapsed();
        let cfg_idle = crate::config::config();
        let idle_animating = cfg_idle.scene.motion
            && (cfg_idle.scene.idle_animation == crate::config::IdleAnimation::Always
                || idle_age < Duration::from_secs(2));
        let can_fast = focused && idle_animating && current_idle_key.is_some();
        let mut use_fast = can_fast && static_base.is_some();
        let build_static =
            !use_fast && can_fast && static_base.is_none() && idle_age >= IDLE_STATIC_DELAY;
        stats.ticks += 1;
        let frame_start = Instant::now();

        let mut raw_events: Vec<Event> = Vec::new();
        let mut metric_dirty = false;
        for ev in parser.events.drain(..) {
            match ev {
                TermEvent::Key(b) => {
                    if b == b'R' || b == b'r' {
                        raw_events.push(Event::Key {
                            key: Key::R,
                            physical_key: Some(Key::R),
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::default(),
                        });
                    } else if b == b'q' {
                        quit = true;
                    }
                }
                TermEvent::F1 => {
                    raw_events.push(Event::Key {
                        key: Key::F1,
                        physical_key: Some(Key::F1),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::default(),
                    });
                }
                TermEvent::MousePress { x, y, button } => {
                    let pos = metrics.map_mouse(backend, x, y);
                    raw_events.push(Event::PointerMoved(pos));
                    if button == 0 {
                        button_down = true;
                        raw_events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::default(),
                        });
                    }
                }
                TermEvent::MouseRelease { x, y } => {
                    let pos = metrics.map_mouse(backend, x, y);
                    raw_events.push(Event::PointerMoved(pos));
                    if button_down {
                        button_down = false;
                        raw_events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::default(),
                        });
                    }
                }
                TermEvent::MouseMove { x, y } => {
                    let pos = metrics.map_mouse(backend, x, y);
                    raw_events.push(Event::PointerMoved(pos));
                }
                TermEvent::Wheel { dir, x, y } => {
                    let pos = metrics.map_mouse(backend, x, y);
                    raw_events.push(Event::PointerMoved(pos));
                    raw_events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, dir as f32 * 40.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::default(),
                    });
                }
                TermEvent::TextArea { w, h } => {
                    if w > 0 && h > 0 && (w != metrics.content_w || h != metrics.content_h) {
                        metrics.content_w = w;
                        metrics.content_h = h;
                        metric_dirty = true;
                    }
                }
                TermEvent::CellSize { w, h } => {
                    if w > 0 && h > 0 && (w as f32 != metrics.cell_w || h as f32 != metrics.cell_h)
                    {
                        metrics.cell_w = w as f32;
                        metrics.cell_h = h as f32;
                    }
                }
                TermEvent::Focus(value) => {
                    if focused != value {
                        focused = value;
                        static_base = None;
                        static_key = None;
                        overlay_dirty.clear();
                        activity_at = Instant::now();
                    }
                }
                TermEvent::Da1(_) | TermEvent::KittyOk => {}
            }
        }
        if metric_dirty {
            raster.resize(metrics.content_w, metrics.content_h);
            clear_needed = true;
            reset_screen = true;
        }
        if build_static {
            app.set_static_only(true);
            let pass_now = Instant::now();
            let raw = egui::RawInput {
                screen_rect: Some(viewport),
                time: Some(pass_now.saturating_duration_since(*start).as_secs_f64()),
                predicted_dt: 1.0 / 60.0,
                focused,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| app.frame(ui));
            raster.apply_textures(&output.textures_delta);
            output.textures_delta.clear();
            let primitives = ctx.tessellate(output.shapes, UI_SCALE);
            raster.render(&primitives, UI_SCALE);
            static_base = Some(raster.rgb.clone());
            static_key = current_idle_key;
            overlay_dirty.clear();
            app.set_static_only(false);
            use_fast = true;
        }
        let repaint_delay;
        let t_phase2;
        if use_fast {
            let t_phase0 = Instant::now();
            let pass_now = Instant::now();
            let elapsed = pass_now.saturating_duration_since(*start);
            let raw = egui::RawInput {
                screen_rect: Some(viewport),
                time: Some(elapsed.as_secs_f64()),
                predicted_dt: 1.0 / 60.0,
                focused: true,
                ..Default::default()
            };
            let mut output = idle_ctx.run_ui(raw, |ui| {
                app.paint_idle_particles(ui, viewport, elapsed.as_secs_f32());
            });
            output.textures_delta.clear();
            let t_run_end = Instant::now();
            let primitives = idle_ctx.tessellate(output.shapes, UI_SCALE);
            let t_phase1 = Instant::now();
            stats.t_run += t_run_end - t_phase0;
            stats.t_tess += t_phase1 - t_run_end;
            if let Some(base) = &static_base {
                raster.restore_rects(base, &overlay_dirty);
            }
            raster.render_in_place(&primitives, UI_SCALE);
            stats.tris = raster.stat_tris;
            stats.px = raster.stat_px;
            stats.text_px = raster.stat_text_px;
            t_phase2 = Instant::now();
            stats.t_raster += t_phase2 - t_phase1;
            repaint_delay = idle_interval();
        } else {
            let t_phase0 = Instant::now();
            let pass_now = Instant::now();
            let predicted_dt = pass_now
                .duration_since(last_frame_at)
                .as_secs_f32()
                .clamp(1.0 / 240.0, 1.0 / 20.0);
            last_frame_at = pass_now;
            let raw = egui::RawInput {
                screen_rect: Some(viewport),
                time: Some(pass_now.saturating_duration_since(*start).as_secs_f64()),
                predicted_dt,
                focused,
                events: raw_events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| app.frame(ui));
            repaint_delay = output
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(Duration::MAX);
            raster.apply_textures(&output.textures_delta);
            output.textures_delta.clear();
            let t_run_end = Instant::now();
            let primitives = ctx.tessellate(output.shapes, UI_SCALE);
            let t_phase1 = Instant::now();
            stats.t_run += t_run_end - t_phase0;
            stats.t_tess += t_phase1 - t_run_end;
            raster.render(&primitives, UI_SCALE);
            stats.tris = raster.stat_tris;
            stats.px = raster.stat_px;
            stats.text_px = raster.stat_text_px;
            t_phase2 = Instant::now();
            stats.t_raster += t_phase2 - t_phase1;
        }

        let w = raster.w;
        let h = raster.h;
        out_buf.clear();
        let mut sent_frame = false;
        match backend {
            Backend::Sixel => {
                let dirty = raster.dirty_bbox();
                if use_fast && dirty.is_some() {
                    overlay_dirty = dirty.map(|rect| vec![rect]).unwrap_or_default();
                }
                if let Some((bx0, by0, bx1, by1)) = dirty {
                    let full = sixel_full || reset_screen || clear_needed || !raster.has_prev;
                    let mut partial = None;
                    if !full {
                        let c0 = bx0 * metrics.cols / w.max(1);
                        let c1 = ((bx1 * metrics.cols + w - 1) / w.max(1)).min(metrics.cols);
                        let r0 = by0 * metrics.rows / h.max(1);
                        let r1 = ((by1 * metrics.rows + h - 1) / h.max(1)).min(metrics.rows);
                        let x0 = c0 * w / metrics.cols.max(1);
                        let x1 = c1 * w / metrics.cols.max(1);
                        let y0 = r0 * h / metrics.rows.max(1);
                        let y1 = r1 * h / metrics.rows.max(1);
                        if x1 > x0 && y1 > y0 {
                            let area = (x1 - x0) * (y1 - y0);
                            if area * 100 < w * h * 62 {
                                partial = Some((x0, y0, x1, y1));
                            }
                        }
                    }
                    out_buf.extend_from_slice(b"\x1b[?2026h");
                    if full {
                        if reset_screen {
                            out_buf.extend_from_slice(
                                b"\x1b[?1049l\x1b[?1049h\x1b[?25l\x1b[?7l\x1b[2J\x1b[H",
                            );
                            reset_screen = false;
                            clear_needed = false;
                        } else if clear_needed {
                            out_buf.extend_from_slice(b"\x1b[2J");
                            clear_needed = false;
                        }
                        out_buf.extend_from_slice(b"\x1b[H");
                        sixel::encode(&mut out_buf, &raster.rgb, w, 0, 0, w, h, &palette);
                    } else if let Some((x0, y0, x1, y1)) = partial {
                        out_buf.extend_from_slice(b"\x1b[H");
                        sixel::encode_partial(
                            &mut out_buf,
                            &raster.rgb,
                            w,
                            x0,
                            y0,
                            x1,
                            y1,
                            w,
                            h,
                            &palette,
                        );
                    } else {
                        out_buf.extend_from_slice(b"\x1b[H");
                        sixel::encode(&mut out_buf, &raster.rgb, w, 0, 0, w, h, &palette);
                    }
                    out_buf.extend_from_slice(b"\x1b[?2026l");
                    let t_phase3 = Instant::now();
                    out.write_all(&out_buf)?;
                    out.flush()?;
                    let t_phase4 = Instant::now();
                    stats.t_encode += t_phase3 - t_phase2;
                    stats.t_write += t_phase4 - t_phase3;
                    sent_frame = true;
                }
                raster.mark_clean();
            }
            Backend::Kitty => {
                let t_diff0 = Instant::now();
                let dirty = raster.dirty_rects(24);
                let t_diff_elapsed = t_diff0.elapsed();
                stats.t_diff += t_diff_elapsed;
                if use_fast && let Some(rects) = &dirty {
                    overlay_dirty = rects.clone();
                }
                if reset_screen || dirty.is_some() {
                    out_buf.extend_from_slice(b"\x1b[H\x1b[?2026h");
                    if reset_screen {
                        if kitty_image {
                            kitty::delete_image(&mut out_buf, KITTY_IMAGE_ID);
                        }
                        out_buf.extend_from_slice(b"\x1b[2J\x1b[H");
                        reset_screen = false;
                        clear_needed = false;
                        kitty_image = false;
                    }
                    if let Some(rects) = dirty {
                        out_buf.extend_from_slice(b"\x1b[H");
                        if kitty_image {
                            for (x0, y0, x1, y1) in rects {
                                kitty::encode_rect(
                                    &mut out_buf,
                                    &raster.rgb,
                                    w,
                                    x0,
                                    y0,
                                    x1 - x0,
                                    y1 - y0,
                                    KITTY_IMAGE_ID,
                                )?;
                            }
                        } else {
                            kitty::encode_frame(&mut out_buf, &raster.rgb, w, h, KITTY_IMAGE_ID)?;
                            kitty_image = true;
                        }
                        sent_frame = true;
                        raster.mark_clean();
                    }
                    out_buf.extend_from_slice(b"\x1b[?2026l");
                    let t_phase3 = Instant::now();
                    out.write_all(&out_buf)?;
                    out.flush()?;
                    let t_phase4 = Instant::now();
                    stats.t_encode += t_phase3 - t_phase2 - t_diff_elapsed;
                    stats.t_write += t_phase4 - t_phase3;
                }
            }
        }

        let work = frame_start.elapsed();
        let work_ms = work.as_secs_f64() * 1000.0;
        avg_work_ms = avg_work_ms * 0.88 + work_ms * 0.12;
        stats.work += work;
        if sent_frame {
            stats.frames += 1;
            stats.bytes += out_buf.len() as u64;
        }
        if quit {
            break;
        }
        if !focused {
            next_repaint = None;
        } else if use_fast {
            let now = Instant::now();
            let keep = crate::config::config().scene.idle_animation
                == crate::config::IdleAnimation::Always
                || now.duration_since(activity_at) < Duration::from_secs(2);
            next_repaint = keep.then(|| (frame_start + idle_interval()).max(now));
        } else {
            next_repaint = schedule_next_repaint(repaint_delay, frame_start, Instant::now());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_backend_covers_window_forced_and_probe_branches() {
        let mut probed = false;
        assert_eq!(
            choose_backend(None, true, || {
                probed = true;
                true
            }),
            None
        );
        assert!(!probed);
        assert_eq!(
            choose_backend(Some(Backend::Kitty), false, || panic!(
                "forced backend must not probe"
            )),
            Some(Backend::Kitty)
        );
        assert_eq!(
            choose_backend(Some(Backend::Sixel), false, || panic!(
                "forced backend must not probe"
            )),
            Some(Backend::Sixel)
        );
        assert_eq!(choose_backend(None, false, || true), Some(Backend::Kitty));
        assert_eq!(choose_backend(None, false, || false), None);
    }

    #[test]
    fn parser_detects_terminal_focus_events() {
        let mut parser = Parser::new();
        parser.feed(b"\x1b[O\x1b[I");
        assert!(matches!(
            parser.events.first(),
            Some(TermEvent::Focus(false))
        ));
        assert!(matches!(parser.events.get(1), Some(TermEvent::Focus(true))));
    }

    #[test]
    fn parser_detects_kitty_graphics_probe_reply() {
        let mut parser = Parser::new();
        parser.feed(b"\x1b_Gi=31;OK\x1b\\");
        assert!(
            parser
                .events
                .iter()
                .any(|event| matches!(event, TermEvent::KittyOk))
        );
    }

    #[test]
    fn parser_ignores_unsupported_kitty_reply() {
        let mut parser = Parser::new();
        parser.feed(b"\x1b_Gi=31;ENOENT:unknown\x1b\\");
        assert!(parser.events.is_empty());
    }

    #[test]
    fn parser_maps_f1_in_every_terminal_escape_sequence() {
        for sequence in [
            b"\x1b[11~".as_slice(),
            b"\x1bOP".as_slice(),
            b"\x1b[57364u".as_slice(),
            b"\x1b[1;2P".as_slice(),
        ] {
            let mut parser = Parser::new();
            parser.feed(sequence);
            assert!(
                parser
                    .events
                    .iter()
                    .any(|event| matches!(event, TermEvent::F1)),
                "sequence {sequence:?} did not emit F1"
            );
        }
    }

    #[test]
    fn parser_detects_sixel_da1_reply() {
        let mut parser = Parser::new();
        parser.feed(b"\x1b[?62;4;6c");
        assert!(parser.events.iter().any(|event| matches!(
            event,
            TermEvent::Da1(params) if da1_has_sixel(params)
        )));
    }
}
