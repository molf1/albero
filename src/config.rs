// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::color::Color32;
use notify::Watcher;
use serde::Deserialize;

static CONFIG_PTR: AtomicPtr<Config> = AtomicPtr::new(std::ptr::null_mut());
static REVISION: AtomicU64 = AtomicU64::new(0);
static WARNING: Mutex<Option<&'static str>> = Mutex::new(None);
static RELOAD_WAKER: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);
static WATCHER: Mutex<Option<notify::RecommendedWatcher>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Theme {
    pub background: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub error: Color32,
    pub addition: Color32,
    pub deletion: Color32,
    pub wood_dark: Color32,
    pub wood_light: Color32,
    pub leaf_dark: Color32,
    pub leaf_light: Color32,
    pub ground: Color32,
    pub branch_tints: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum IdleAnimation {
    #[default]
    Always,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum MinimapCorner {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SceneConfig {
    pub leaves: bool,
    pub insects: bool,
    pub motion: bool,
    pub stars: bool,
    pub comets: bool,
    pub lake: bool,
    pub rising_sun: bool,
    pub idle_animation: IdleAnimation,
    pub idle_fps: u32,
    pub interaction_fps: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Config {
    pub theme: Theme,
    pub shape_seed: u64,
    pub scene: SceneConfig,
    pub theme_name: String,
    pub window_width: u32,
    pub window_height: u32,
    pub branch_tint_strength: f32,
    pub commit_size: f32,
    pub commit_brightness: f32,
    pub minimap: bool,
    pub minimap_corner: MinimapCorner,
}

fn default_scene() -> SceneConfig {
    SceneConfig {
        leaves: true,
        insects: true,
        motion: true,
        stars: false,
        comets: false,
        lake: false,
        rising_sun: false,
        idle_animation: IdleAnimation::Always,
        idle_fps: 12,
        interaction_fps: 60,
    }
}

fn preset_scene(name: &str) -> SceneConfig {
    let mut scene = default_scene();
    match name {
        "moonlit" => {
            scene.stars = true;
            scene.comets = true;
        }
        "sakura" => {
            scene.lake = true;
        }
        "paper" => {
            scene.rising_sun = true;
        }
        _ => {}
    }
    scene
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            shape_seed: 0,
            scene: default_scene(),
            theme_name: "default".to_owned(),
            window_width: 900,
            window_height: 600,
            branch_tint_strength: 1.0,
            commit_size: 1.0,
            commit_brightness: 1.0,
            minimap: true,
            minimap_corner: MinimapCorner::TopRight,
        }
    }
}

pub(crate) fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn c(value: u32) -> Color32 {
    rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn default_theme() -> Theme {
    Theme {
        background: c(0x000000),
        surface: c(0x000000),
        border: c(0x5a5a5a),
        text: c(0xd0d0d0),
        muted: c(0x7a7a7a),
        accent: c(0xffffff),
        error: c(0xffffff),
        addition: c(0xa8a8a8),
        deletion: c(0x787878),
        wood_dark: c(0x4a4a4a),
        wood_light: c(0xf5f5f5),
        leaf_dark: c(0x353535),
        leaf_light: c(0xffffff),
        ground: c(0x808080),
        branch_tints: false,
    }
}

fn classic_theme() -> Theme {
    Theme {
        background: c(0x0b0f0c),
        surface: c(0x0d110e),
        border: c(0x242b26),
        text: c(0xe8efe9),
        muted: c(0x68736b),
        accent: c(0xffb87a),
        error: c(0xe28676),
        addition: c(0x84be8a),
        deletion: c(0xd48480),
        wood_dark: c(0x707873),
        wood_light: c(0xe8eee7),
        leaf_dark: c(0x4a554f),
        leaf_light: c(0xf6f9f6),
        ground: c(0x8a968e),
        branch_tints: true,
    }
}

#[cfg(test)]
pub(crate) fn theme_by_name(name: &str) -> Option<Theme> {
    preset(name)
}

fn preset(name: &str) -> Option<Theme> {
    let theme = match name {
        "default" => default_theme(),
        "classic" => classic_theme(),
        "moonlit" => Theme {
            background: c(0x081120),
            surface: c(0x0d1729),
            border: c(0x23324d),
            text: c(0xe6edf7),
            muted: c(0x7f90a8),
            accent: c(0xffc978),
            error: c(0xe88a84),
            addition: c(0x8ac7a8),
            deletion: c(0xd98d9a),
            wood_dark: c(0x5c6d8a),
            wood_light: c(0xdbe6f4),
            leaf_dark: c(0x3f5670),
            leaf_light: c(0xcfe2f7),
            ground: c(0x7f93ad),
            branch_tints: true,
        },
        "paper" => Theme {
            background: c(0xf3efe4),
            surface: c(0xebe5d8),
            border: c(0xc7bead),
            text: c(0x1f2822),
            muted: c(0x6f7a70),
            accent: c(0xb5652b),
            error: c(0xb44a3f),
            addition: c(0x3f7d4b),
            deletion: c(0xa23d3d),
            wood_dark: c(0xa39987),
            wood_light: c(0x2e2a23),
            leaf_dark: c(0xa7b3a3),
            leaf_light: c(0x365542),
            ground: c(0x8a8578),
            branch_tints: true,
        },
        "sakura" => Theme {
            background: c(0x140d13),
            surface: c(0x1c121b),
            border: c(0x3c2a38),
            text: c(0xf2e8ed),
            muted: c(0xa58d9c),
            accent: c(0xffb7a0),
            error: c(0xe28686),
            addition: c(0x9bc7a3),
            deletion: c(0xd98999),
            wood_dark: c(0x6f5d68),
            wood_light: c(0xf2dce4),
            leaf_dark: c(0x5c3c4d),
            leaf_light: c(0xffd6e0),
            ground: c(0x9c8592),
            branch_tints: true,
        },
        _ => return None,
    };
    Some(theme)
}

impl Theme {
    pub fn luminance(&self) -> f32 {
        color_luminance(self.background)
    }

    pub fn is_light(&self) -> bool {
        self.luminance() > 0.5
    }

    pub fn is_monochrome(&self) -> bool {
        [
            self.background,
            self.surface,
            self.border,
            self.text,
            self.muted,
            self.accent,
            self.error,
            self.addition,
            self.deletion,
            self.wood_dark,
            self.wood_light,
            self.leaf_dark,
            self.leaf_light,
            self.ground,
        ]
        .iter()
        .all(|color| color.r() == color.g() && color.g() == color.b())
    }

    pub fn secondary(&self) -> Color32 {
        mix(self.muted, self.text, 0.62)
    }

    pub fn notice(&self) -> Color32 {
        mix(self.text, self.secondary(), 0.45)
    }

    pub fn selected_text(&self) -> Color32 {
        if self.is_light() {
            mix(self.text, rgb(0, 0, 0), 0.25)
        } else {
            mix(self.text, rgb(255, 255, 255), 0.45)
        }
    }

    pub fn accent_soft(&self) -> Color32 {
        mix(self.accent, self.text, 0.25)
    }

    pub fn error_bg(&self) -> Color32 {
        mix(self.surface, self.error, 0.14)
    }

    pub fn notice_bg(&self) -> Color32 {
        mix(self.surface, self.text, 0.045)
    }

    pub fn selection_bg(&self) -> Color32 {
        mix(self.surface, self.accent, 0.16)
    }

    pub fn hover_bg(&self) -> Color32 {
        mix(self.surface, self.text, 0.06)
    }

    pub fn active_bg(&self) -> Color32 {
        mix(self.surface, self.text, 0.10)
    }

    pub fn ground_dark(&self) -> Color32 {
        mix(self.background, self.ground, 0.36)
    }
}

const WINDOW_MIN: u32 = 320;
const WINDOW_MAX: u32 = 7680;
const FPS_MIN: u32 = 1;
const FPS_MAX: u32 = 60;
const TINT_STRENGTH_MIN: f32 = 0.0;
const TINT_STRENGTH_MAX: f32 = 2.0;
const COMMIT_SIZE_MIN: f32 = 0.5;
const COMMIT_SIZE_MAX: f32 = 2.0;
const COMMIT_BRIGHTNESS_MIN: f32 = 0.2;
const COMMIT_BRIGHTNESS_MAX: f32 = 2.0;

fn parse_hex_text(text: &str) -> Result<Color32, String> {
    let hex = text
        .strip_prefix('#')
        .ok_or_else(|| format!("colour `{text}` must start with `#` (for example \"#0b0f0c\")"))?;
    let hex = hex.trim();
    let nibble = |ch: char| ch.to_digit(16).map(|v| v as u8);
    let digits: Vec<char> = hex.chars().collect();
    match digits.len() {
        3 => {
            let r = nibble(digits[0]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
            let g = nibble(digits[1]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
            let b = nibble(digits[2]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
            Ok(rgb(r * 17, g * 17, b * 17))
        }
        6 => {
            let byte = |a: char, b: char| -> Result<u8, String> {
                let hi = nibble(a).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                let lo = nibble(b).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                Ok(hi * 16 + lo)
            };
            Ok(rgb(
                byte(digits[0], digits[1])?,
                byte(digits[2], digits[3])?,
                byte(digits[4], digits[5])?,
            ))
        }
        _ => Err(format!("invalid hex colour `{text}`: use #rgb or #rrggbb")),
    }
}

fn color_luminance(color: Color32) -> f32 {
    0.2126 * color.r() as f32 / 255.0
        + 0.7152 * color.g() as f32 / 255.0
        + 0.0722 * color.b() as f32 / 255.0
}

#[derive(Clone, Copy)]
struct Number(f64);

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct NumberVisitor;
        impl serde::de::Visitor<'_> for NumberVisitor {
            type Value = Number;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a number")
            }

            fn visit_i64<E>(self, value: i64) -> Result<Number, E> {
                Ok(Number(value as f64))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Number, E> {
                Ok(Number(value as f64))
            }

            fn visit_f64<E>(self, value: f64) -> Result<Number, E> {
                Ok(Number(value))
            }
        }
        deserializer.deserialize_any(NumberVisitor)
    }
}

fn de_opt_theme<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)?
        .map(|value| {
            let name = value.trim().to_ascii_lowercase();
            if preset(&name).is_none() {
                return Err(serde::de::Error::custom(format!(
                    "unknown theme `{name}` (valid: default, classic, moonlit, paper, sakura)"
                )));
            }
            Ok(name)
        })
        .transpose()
}

fn de_opt_color<'de, D>(deserializer: D) -> Result<Option<Color32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)?
        .map(|value| parse_hex_text(&value).map_err(serde::de::Error::custom))
        .transpose()
}

fn de_opt_dimension<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u32>::deserialize(deserializer)?
        .map(|value| {
            if !(WINDOW_MIN..=WINDOW_MAX).contains(&value) {
                return Err(serde::de::Error::custom(format!(
                    "window size must be between {WINDOW_MIN} and {WINDOW_MAX} pixels, got `{value}`"
                )));
            }
            Ok(value)
        })
        .transpose()
}

fn de_opt_fps<'de, D>(deserializer: D, name: &str) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<u32>::deserialize(deserializer)?
        .map(|value| {
            if !(FPS_MIN..=FPS_MAX).contains(&value) {
                return Err(serde::de::Error::custom(format!(
                    "{name} must be between {FPS_MIN} and {FPS_MAX}, got `{value}`"
                )));
            }
            Ok(value)
        })
        .transpose()
}

fn de_opt_idle_fps<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_fps(deserializer, "idle_fps")
}

fn de_opt_interaction_fps<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_fps(deserializer, "interaction_fps")
}

fn de_opt_number<'de, D>(
    deserializer: D,
    name: &str,
    min: f32,
    max: f32,
) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<Number>::deserialize(deserializer)?
        .map(|value| {
            if !value.0.is_finite() || value.0 < min as f64 || value.0 > max as f64 {
                return Err(serde::de::Error::custom(format!(
                    "{name} must be between {min} and {max}, got `{}`",
                    value.0
                )));
            }
            Ok(value.0 as f32)
        })
        .transpose()
}

fn de_opt_tint_strength<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_number(
        deserializer,
        "branch_tint_strength",
        TINT_STRENGTH_MIN,
        TINT_STRENGTH_MAX,
    )
}

fn de_opt_commit_size<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_number(
        deserializer,
        "commit_size",
        COMMIT_SIZE_MIN,
        COMMIT_SIZE_MAX,
    )
}

fn de_opt_commit_brightness<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    de_opt_number(
        deserializer,
        "commit_brightness",
        COMMIT_BRIGHTNESS_MIN,
        COMMIT_BRIGHTNESS_MAX,
    )
}

fn de_opt_idle_animation<'de, D>(deserializer: D) -> Result<Option<IdleAnimation>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)?
        .map(|value| match value.trim().to_ascii_lowercase().as_str() {
            "always" => Ok(IdleAnimation::Always),
            "stop" => Ok(IdleAnimation::Stop),
            other => Err(serde::de::Error::custom(format!(
                "unknown idle_animation `{other}` (valid: always, stop)"
            ))),
        })
        .transpose()
}

fn de_opt_minimap_corner<'de, D>(deserializer: D) -> Result<Option<MinimapCorner>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)?
        .map(|value| match value.trim().to_ascii_lowercase().as_str() {
            "top-right" => Ok(MinimapCorner::TopRight),
            "top-left" => Ok(MinimapCorner::TopLeft),
            "bottom-right" => Ok(MinimapCorner::BottomRight),
            "bottom-left" => Ok(MinimapCorner::BottomLeft),
            other => Err(serde::de::Error::custom(format!(
                "unknown minimap_corner `{other}` (valid: top-right, top-left, bottom-right, bottom-left)"
            ))),
        })
        .transpose()
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawConfig {
    #[serde(deserialize_with = "de_opt_theme")]
    theme: Option<String>,
    window: Option<RawWindow>,
    tree: Option<RawTree>,
    scene: Option<RawScene>,
    ui: Option<RawUi>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawWindow {
    #[serde(deserialize_with = "de_opt_dimension")]
    width: Option<u32>,
    #[serde(deserialize_with = "de_opt_dimension")]
    height: Option<u32>,
    #[serde(deserialize_with = "de_opt_color")]
    background: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    surface: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    border: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    text: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    muted: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    accent: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    error: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    addition: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    deletion: Option<Color32>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawTree {
    #[serde(deserialize_with = "de_opt_color")]
    wood_dark: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    wood_light: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    leaf_dark: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    leaf_light: Option<Color32>,
    #[serde(deserialize_with = "de_opt_color")]
    ground: Option<Color32>,
    shape_seed: Option<u64>,
    branch_tints: Option<bool>,
    #[serde(deserialize_with = "de_opt_tint_strength")]
    branch_tint_strength: Option<f32>,
    #[serde(deserialize_with = "de_opt_commit_size")]
    commit_size: Option<f32>,
    #[serde(deserialize_with = "de_opt_commit_brightness")]
    commit_brightness: Option<f32>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawScene {
    leaves: Option<bool>,
    insects: Option<bool>,
    motion: Option<bool>,
    stars: Option<bool>,
    comets: Option<bool>,
    lake: Option<bool>,
    rising_sun: Option<bool>,
    #[serde(deserialize_with = "de_opt_idle_animation")]
    idle_animation: Option<IdleAnimation>,
    #[serde(deserialize_with = "de_opt_idle_fps")]
    idle_fps: Option<u32>,
    #[serde(deserialize_with = "de_opt_interaction_fps")]
    interaction_fps: Option<u32>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawUi {
    minimap: Option<bool>,
    #[serde(deserialize_with = "de_opt_minimap_corner")]
    minimap_corner: Option<MinimapCorner>,
}

fn apply_raw(config: &mut Config, raw: &RawConfig) {
    let theme = &mut config.theme;
    if let Some(window) = &raw.window {
        if let Some(v) = window.background {
            theme.background = v;
        }
        if let Some(v) = window.surface {
            theme.surface = v;
        }
        if let Some(v) = window.border {
            theme.border = v;
        }
        if let Some(v) = window.text {
            theme.text = v;
        }
        if let Some(v) = window.muted {
            theme.muted = v;
        }
        if let Some(v) = window.accent {
            theme.accent = v;
        }
        if let Some(v) = window.error {
            theme.error = v;
        }
        if let Some(v) = window.addition {
            theme.addition = v;
        }
        if let Some(v) = window.deletion {
            theme.deletion = v;
        }
        if let Some(v) = window.width {
            config.window_width = v;
        }
        if let Some(v) = window.height {
            config.window_height = v;
        }
    }
    if let Some(tree) = &raw.tree {
        if let Some(v) = tree.wood_dark {
            theme.wood_dark = v;
        }
        if let Some(v) = tree.wood_light {
            theme.wood_light = v;
        }
        if let Some(v) = tree.leaf_dark {
            theme.leaf_dark = v;
        }
        if let Some(v) = tree.leaf_light {
            theme.leaf_light = v;
        }
        if let Some(v) = tree.ground {
            theme.ground = v;
        }
        if let Some(v) = tree.shape_seed {
            config.shape_seed = v;
        }
        if let Some(v) = tree.branch_tints {
            theme.branch_tints = v;
        }
        if let Some(v) = tree.branch_tint_strength {
            config.branch_tint_strength = v;
        }
        if let Some(v) = tree.commit_size {
            config.commit_size = v;
        }
        if let Some(v) = tree.commit_brightness {
            config.commit_brightness = v;
        }
    }
    if let Some(scene) = &raw.scene {
        if let Some(v) = scene.leaves {
            config.scene.leaves = v;
        }
        if let Some(v) = scene.insects {
            config.scene.insects = v;
        }
        if let Some(v) = scene.motion {
            config.scene.motion = v;
        }
        if let Some(v) = scene.stars {
            config.scene.stars = v;
        }
        if let Some(v) = scene.comets {
            config.scene.comets = v;
        }
        if let Some(v) = scene.lake {
            config.scene.lake = v;
        }
        if let Some(v) = scene.rising_sun {
            config.scene.rising_sun = v;
        }
        if let Some(v) = scene.idle_animation {
            config.scene.idle_animation = v;
        }
        if let Some(v) = scene.idle_fps {
            config.scene.idle_fps = v;
        }
        if let Some(v) = scene.interaction_fps {
            config.scene.interaction_fps = v;
        }
    }
    if let Some(ui) = &raw.ui {
        if let Some(v) = ui.minimap {
            config.minimap = v;
        }
        if let Some(v) = ui.minimap_corner {
            config.minimap_corner = v;
        }
    }
}

fn build_config(raw: RawConfig) -> Config {
    let mut config = Config::default();
    if let Some(name) = &raw.theme
        && let Some(theme) = preset(name)
    {
        config.theme = theme;
        config.theme_name = name.clone();
        config.scene = preset_scene(name);
    }
    let base_light = config.theme.is_light();
    apply_raw(&mut config, &raw);
    let bare_background = raw
        .window
        .as_ref()
        .is_some_and(|window| window.background.is_some() && window.text.is_none());
    if bare_background {
        let want_light = color_luminance(config.theme.background) > 0.5;
        if want_light != base_light {
            let name = if want_light { "paper" } else { "default" };
            if let Some(theme) = preset(name) {
                config.theme = theme;
                config.theme_name = name.to_owned();
                config.scene = preset_scene(name);
                apply_raw(&mut config, &raw);
            }
        }
    }
    config
}

fn format_toml_error(text: &str, err: toml::de::Error) -> String {
    let line = err
        .span()
        .map(|span| {
            text.as_bytes()[..span.start.min(text.len())]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        })
        .unwrap_or(1);
    format!("line {line}: {}", err.message())
}

pub(crate) fn parse_config(text: &str) -> Result<Config, String> {
    let clean = text.trim_start_matches('\u{feff}');
    let raw: RawConfig = toml::from_str(clean).map_err(|err| format_toml_error(clean, err))?;
    Ok(build_config(raw))
}

fn store_config(config: Config) {
    let leaked: &'static Config = Box::leak(Box::new(config));
    CONFIG_PTR.store(leaked as *const Config as *mut Config, Ordering::Release);
    REVISION.fetch_add(1, Ordering::AcqRel);
}

pub(crate) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

fn set_warning(warning: Option<String>) {
    let leaked = warning.map(|text| &*Box::leak(text.into_boxed_str()));
    *WARNING.lock().unwrap_or_else(|err| err.into_inner()) = leaked;
}

pub(crate) fn set_reload_waker(waker: impl Fn() + Send + Sync + 'static) {
    *RELOAD_WAKER.lock().unwrap_or_else(|err| err.into_inner()) = Some(Arc::new(waker));
}

fn notify_reload() {
    let waker = RELOAD_WAKER.lock().ok().and_then(|guard| guard.clone());
    if let Some(waker) = waker {
        waker();
    }
}

fn read_config_stable(path: &Path) -> std::io::Result<String> {
    let mut text = std::fs::read_to_string(path)?;
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        match std::fs::read_to_string(path) {
            Ok(next) if next == text => return Ok(text),
            Ok(next) => text = next,
            Err(err) => return Err(err),
        }
    }
    Ok(text)
}

fn reload_config_file(path: &Path) {
    let warning = match read_config_stable(path) {
        Ok(text) => match parse_config(&text) {
            Ok(config) => {
                set_warning(None);
                store_config(config);
                notify_reload();
                return;
            }
            Err(err) => Some(format!("config {}: {err}", path.display())),
        },
        Err(err) => Some(format!("config {}: {err}", path.display())),
    };
    if let Some(warning) = &warning {
        eprintln!("albero: {warning}");
    }
    set_warning(warning);
    notify_reload();
}

fn start_watcher(path: &Path) {
    let target_name = path.file_name().map(ToOwned::to_owned);
    let watch_dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let watched_path = path.to_path_buf();
    let handler = move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else {
            return;
        };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let relevant = event.paths.iter().any(|event_path| {
            event_path == &watched_path
                || event_path
                    .file_name()
                    .is_some_and(|name| Some(name) == target_name.as_deref())
        });
        if relevant {
            reload_config_file(&watched_path);
        }
    };
    let Ok(mut watcher) = notify::recommended_watcher(handler) else {
        return;
    };
    if watcher
        .watch(&watch_dir, notify::RecursiveMode::NonRecursive)
        .is_ok()
    {
        *WATCHER.lock().unwrap_or_else(|err| err.into_inner()) = Some(watcher);
    }
}

pub(crate) fn config() -> &'static Config {
    let ptr = CONFIG_PTR.load(Ordering::Acquire);
    if !ptr.is_null() {
        // SAFETY: every pointer stored in CONFIG_PTR comes from Box::leak and is never freed.
        return unsafe { &*ptr };
    }
    let leaked: &'static Config = Box::leak(Box::new(Config::default()));
    match CONFIG_PTR.compare_exchange(
        std::ptr::null_mut(),
        leaked as *const Config as *mut Config,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => leaked,
        // SAFETY: the winning compare_exchange stored a leaked, never-freed pointer.
        Err(existing) => unsafe { &*existing },
    }
}

pub(crate) fn theme() -> &'static Theme {
    &config().theme
}

pub(crate) fn warning() -> Option<&'static str> {
    *WARNING.lock().unwrap_or_else(|err| err.into_inner())
}

fn global_config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("albero").join("config.toml"))
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(dir).join("albero").join("config.toml"));
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|dir| dir.join(".config").join("albero").join("config.toml"))
    }
}

fn find_config_path(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    if let Some(path) = std::env::var_os("ALBERO_CONFIG").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    if let Ok(dir) = std::env::current_dir() {
        for name in ["albero.toml", ".albero.toml"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    global_config_path().filter(|path| path.is_file())
}

pub(crate) fn init(explicit: Option<&Path>) {
    let path = find_config_path(explicit);
    let (config, warning) = match &path {
        None => (Config::default(), None),
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => match parse_config(&text) {
                Ok(config) => (config, None),
                Err(err) => (
                    Config::default(),
                    Some(format!("config {}: {err}", path.display())),
                ),
            },
            Err(err) => (
                Config::default(),
                Some(format!("config {}: {err}", path.display())),
            ),
        },
    };
    if let Some(warning) = &warning {
        eprintln!("albero: {warning}");
    }
    store_config(config);
    set_warning(warning);
    if let Some(path) = &path {
        start_watcher(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_dark_default_theme() {
        let config = parse_config("").unwrap();
        assert_eq!(config, Config::default());
        assert!(!config.theme.is_light());
        assert!(config.theme.is_monochrome());
        assert_eq!(config.theme.background, rgb(0, 0, 0));
        assert_eq!(config.theme.accent, rgb(255, 255, 255));
        assert_eq!(config.shape_seed, 0);
        assert!(config.scene.leaves && config.scene.insects && config.scene.motion);
        assert_eq!(config.scene.idle_animation, IdleAnimation::Always);
        assert_eq!(config.scene.idle_fps, 12);
        assert_eq!(config.scene.interaction_fps, 60);
        assert_eq!(config.branch_tint_strength, 1.0);
        assert_eq!(config.commit_size, 1.0);
        assert_eq!(config.commit_brightness, 1.0);
        assert!(config.minimap);
        assert_eq!(config.minimap_corner, MinimapCorner::TopRight);
    }

    #[test]
    fn built_in_themes_apply_then_keys_override() {
        let config = parse_config(
            r##"
            # a comment
            theme = "paper"
            [window]
            background = "#f3efe4"
            accent = "#b5652b"
            [tree]
            leaf_light = "#365542"
            shape_seed = 42
            branch_tints = false
            [scene]
            leaves = false
            "##,
        )
        .unwrap();
        assert_eq!(config.theme_name, "paper");
        assert!(config.theme.is_light());
        assert_eq!(config.theme.background, rgb(0xf3, 0xef, 0xe4));
        assert_eq!(config.theme.accent, rgb(0xb5, 0x65, 0x2b));
        assert_eq!(config.theme.leaf_light, rgb(0x36, 0x55, 0x42));
        assert_eq!(config.shape_seed, 42);
        assert!(!config.theme.branch_tints);
        assert!(!config.scene.leaves);

        let moon = parse_config("theme = \"moonlit\"").unwrap();
        assert_ne!(moon.theme, Config::default().theme);
        assert!(!moon.theme.is_monochrome());
        let sakura = parse_config("theme = \"sakura\"").unwrap();
        assert_ne!(sakura.theme, moon.theme);
        assert!(!sakura.theme.is_monochrome());

        let classic = parse_config("theme = \"classic\"").unwrap();
        assert_eq!(classic.theme_name, "classic");
        assert!(!classic.theme.is_monochrome());
        assert_eq!(classic.theme.background, rgb(0x0b, 0x0f, 0x0c));
        assert_eq!(classic.theme.accent, rgb(0xff, 0xb8, 0x7a));
        assert!(classic.theme.branch_tints);
        assert_ne!(classic.theme, Config::default().theme);
    }

    #[test]
    fn hex_accepts_short_and_long_forms() {
        assert_eq!(parse_hex_text("#0b0f0c").unwrap(), rgb(11, 15, 12));
        assert_eq!(parse_hex_text("#abc").unwrap(), rgb(0xaa, 0xbb, 0xcc));
        assert!(parse_hex_text("0b0f0c").is_err());
        assert!(parse_hex_text("#12").is_err());
        assert!(parse_hex_text("#zzzzzz").is_err());
    }

    #[test]
    fn errors_point_at_line_and_valid_keys() {
        let err =
            parse_config("theme = \"moonlit\"\n[window]\nbackgrund = \"#000000\"\n").unwrap_err();
        assert!(err.starts_with("line 3:"), "{err}");
        assert!(err.contains("backgrund"), "{err}");
        assert!(err.contains("background"), "{err}");
        assert!(err.contains("width"), "{err}");

        let err = parse_config("background = \"#000000\"\n").unwrap_err();
        assert!(err.starts_with("line 1:"), "{err}");
        assert!(err.contains("background"), "{err}");
        assert!(err.contains("theme") && err.contains("scene"), "{err}");

        let err = parse_config("[space]\n").unwrap_err();
        assert!(err.starts_with("line 1:"), "{err}");
        assert!(err.contains("space"), "{err}");
        assert!(err.contains("scene") && err.contains("ui"), "{err}");

        let err = parse_config("theme = \"neon\"\n").unwrap_err();
        assert!(err.starts_with("line 1:"), "{err}");
        assert!(err.contains("neon"), "{err}");
        assert!(
            err.contains("default") && err.contains("classic") && err.contains("sakura"),
            "{err}"
        );

        let err = parse_config("[scene]\nleaves = \"yes\"\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("boolean"), "{err}");

        let err = parse_config("[window]\nbackground = \"#fff\" extra\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
    }

    #[test]
    fn repository_example_config_parses_to_defaults() {
        let config = parse_config(include_str!("../albero.toml")).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn bare_background_override_keeps_text_readable() {
        let config = parse_config("[window]\nbackground = \"#ffffff\"\n").unwrap();
        assert!(config.theme.is_light());
        assert!(config.theme.text.r() < 80, "light background gets ink text");
        assert!(config.theme.leaf_light.r() < 120, "foliage stays visible");

        let dark = parse_config("[window]\nbackground = \"#101820\"\n").unwrap();
        assert!(!dark.theme.is_light());
        assert!(dark.theme.text.r() > 180, "dark background gets light text");
    }

    #[test]
    fn window_size_and_scene_effects_parse() {
        let config = parse_config(
            "[window]\nwidth = 1280\nheight = 800\n[scene]\nstars = true\nrising_sun = true\n",
        )
        .unwrap();
        assert_eq!(config.window_width, 1280);
        assert_eq!(config.window_height, 800);
        assert!(config.scene.stars && config.scene.rising_sun);
        assert!(!config.scene.lake);

        let err = parse_config("[window]\nwidth = 20\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("between 320 and 7680"), "{err}");

        let moon = parse_config("theme = \"moonlit\"").unwrap();
        assert!(moon.scene.stars && moon.scene.comets);
        assert!(!moon.scene.lake && !moon.scene.rising_sun);
        let sakura = parse_config("theme = \"sakura\"").unwrap();
        assert!(sakura.scene.lake);
        assert!(!sakura.scene.stars);
        let paper = parse_config("theme = \"paper\"").unwrap();
        assert!(paper.scene.rising_sun);
        assert!(!paper.scene.stars && !paper.scene.lake);
        let overridden = parse_config("theme = \"moonlit\"\n[scene]\nstars = false\n").unwrap();
        assert!(!overridden.scene.stars);
    }

    #[test]
    fn new_style_and_animation_keys_parse() {
        let config = parse_config(
            r#"
            [tree]
            branch_tint_strength = 0.5
            commit_size = 1.4
            commit_brightness = 0.6
            [scene]
            leaves = false
            insects = false
            idle_animation = "stop"
            idle_fps = 8
            interaction_fps = 45
            [ui]
            minimap = false
            minimap_corner = "bottom-left"
            "#,
        )
        .unwrap();
        assert_eq!(config.branch_tint_strength, 0.5);
        assert_eq!(config.commit_size, 1.4);
        assert_eq!(config.commit_brightness, 0.6);
        assert!(!config.scene.leaves && !config.scene.insects);
        assert_eq!(config.scene.idle_animation, IdleAnimation::Stop);
        assert_eq!(config.scene.idle_fps, 8);
        assert_eq!(config.scene.interaction_fps, 45);
        assert!(!config.minimap);
        assert_eq!(config.minimap_corner, MinimapCorner::BottomLeft);
    }

    #[test]
    fn new_keys_validate_with_line_and_valid_values() {
        let err = parse_config("[scene]\nidle_animation = \"sometimes\"\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("always") && err.contains("stop"), "{err}");

        let err = parse_config("[scene]\nidle_fps = 0\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("between 1 and 60"), "{err}");

        let err = parse_config("[scene]\ninteraction_fps = 61\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("interaction_fps"), "{err}");

        let err = parse_config("[ui]\nminimap_corner = \"middle\"\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(
            err.contains("top-right") && err.contains("bottom-left"),
            "{err}"
        );

        let err = parse_config("[tree]\ncommit_brightness = 5.0\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(err.contains("between 0.2 and 2"), "{err}");

        let err = parse_config("[scene]\nframe_rate = 30\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(
            err.contains("idle_fps")
                && err.contains("interaction_fps")
                && err.contains("idle_animation"),
            "{err}"
        );
        assert!(err.contains("leaves") && err.contains("insects"), "{err}");

        let err = parse_config("[ui]\nmini_map = false\n").unwrap_err();
        assert!(err.starts_with("line 2:"), "{err}");
        assert!(
            err.contains("minimap") && err.contains("minimap_corner"),
            "{err}"
        );
    }

    #[test]
    fn new_parser_matches_legacy_for_all_existing_keys() {
        let cases = [
            "",
            "theme = \"default\"",
            "theme = \"classic\"",
            "theme = \"moonlit\"",
            "theme = \"paper\"",
            "theme = \"sakura\"",
            "theme = 'paper'\n",
            "[window]\nwidth = 1280\nheight = 800\nbackground = \"#f3efe4\"\nsurface = \"#ebe5d8\"\nborder = \"#c7bead\"\ntext = \"#1f2822\"\nmuted = \"#6f7a70\"\naccent = \"#b5652b\"\nerror = \"#b44a3f\"\naddition = \"#3f7d4b\"\ndeletion = \"#a23d3d\"\n[tree]\nwood_dark = \"#a39987\"\nwood_light = \"#2e2a23\"\nleaf_dark = \"#a7b3a3\"\nleaf_light = \"#365542\"\nground = \"#8a8578\"\nshape_seed = 99\nbranch_tints = false\n[scene]\nleaves = false\ninsects = false\nmotion = false\nstars = true\ncomets = true\nlake = true\nrising_sun = true\n",
            "[window]\nbackground = \"#ffffff\"\n",
            "[window]\nbackground = \"#101820\"\n",
            "theme = \"moonlit\"\n[scene]\nstars = false\n",
            "theme = \"paper\"\r\n[tree]\r\nbranch_tints = false\r\n",
        ];
        for case in cases {
            let new = parse_config(case).unwrap_or_else(|err| panic!("new parser failed: {err}"));
            let old = legacy::parse_config(case)
                .unwrap_or_else(|err| panic!("legacy parser failed: {err}"));
            assert_eq!(new, old, "parsers differ for config:\n{case}");
        }
        let current_example = include_str!("../albero.toml");
        let legacy_example = current_example
            .split("# ── Interface overlays")
            .next()
            .expect("legacy albero.toml prefix");
        assert_eq!(
            parse_config(current_example).unwrap(),
            legacy::parse_config(legacy_example).unwrap()
        );
        assert!(parse_config("[scene]\nleaves = yes\n").is_err());
        assert!(parse_config("[space]\n").is_err());
        assert!(parse_config("background = \"#000000\"\n").is_err());
        assert!(parse_config("theme = \"neon\"\n").is_err());
    }

    #[test]
    fn theme_helpers_stay_readable_in_both_modes() {
        let dark = preset("default").unwrap();
        let light = preset("paper").unwrap();
        assert!(!dark.is_light() && light.is_light());
        assert!(dark.is_monochrome());
        assert!(!light.is_monochrome());
        assert!(dark.selected_text().r() > dark.background.r());
        assert!(light.selected_text().r() < light.background.r());
        assert_ne!(dark.error_bg(), dark.surface);
        assert_ne!(light.error_bg(), light.surface);
        assert!(dark.selected_text().r() > dark.text.r());
        let classic = preset("classic").unwrap();
        assert!(!classic.is_monochrome());
        assert!(classic.accent.r() > classic.accent.b());
    }

    #[cfg(test)]
    mod legacy {
        use super::*;
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Section {
            Window,
            Tree,
            Scene,
        }

        fn strip_comment(line: &str) -> &str {
            let mut quote: Option<char> = None;
            for (i, ch) in line.char_indices() {
                match ch {
                    '"' | '\'' => {
                        if quote == Some(ch) {
                            quote = None;
                        } else if quote.is_none() {
                            quote = Some(ch);
                        }
                    }
                    '#' if quote.is_none() => return &line[..i],
                    _ => {}
                }
            }
            line
        }

        fn parse_quoted(value: &str) -> Result<&str, String> {
            let v = value.trim();
            if v.len() >= 2
                && ((v.starts_with('"') && v.ends_with('"'))
                    || (v.starts_with('\'') && v.ends_with('\'')))
            {
                Ok(&v[1..v.len() - 1])
            } else {
                Err(format!(
                    "expected a quoted value such as \"#0b0f0c\" or \"moonlit\", got `{v}`"
                ))
            }
        }

        pub(crate) fn parse_hex(value: &str) -> Result<Color32, String> {
            let text = parse_quoted(value)?;
            let hex = text.strip_prefix('#').ok_or_else(|| {
                format!("colour `{text}` must start with `#` (for example \"#0b0f0c\")")
            })?;
            let hex = hex.trim();
            let nibble = |ch: char| ch.to_digit(16).map(|v| v as u8);
            let digits: Vec<char> = hex.chars().collect();
            match digits.len() {
                3 => {
                    let r =
                        nibble(digits[0]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                    let g =
                        nibble(digits[1]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                    let b =
                        nibble(digits[2]).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                    Ok(rgb(r * 17, g * 17, b * 17))
                }
                6 => {
                    let byte = |a: char, b: char| -> Result<u8, String> {
                        let hi = nibble(a).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                        let lo = nibble(b).ok_or_else(|| format!("invalid hex colour `{text}`"))?;
                        Ok(hi * 16 + lo)
                    };
                    Ok(rgb(
                        byte(digits[0], digits[1])?,
                        byte(digits[2], digits[3])?,
                        byte(digits[4], digits[5])?,
                    ))
                }
                _ => Err(format!("invalid hex colour `{text}`: use #rgb or #rrggbb")),
            }
        }

        fn parse_bool(value: &str) -> Result<bool, String> {
            match value.trim().to_ascii_lowercase().as_str() {
                "true" => Ok(true),
                "false" => Ok(false),
                other => Err(format!("expected `true` or `false`, got `{other}`")),
            }
        }

        fn parse_uint(value: &str) -> Result<u64, String> {
            let v = value.trim();
            v.parse::<u64>()
                .map_err(|_| format!("expected a non-negative whole number, got `{v}`"))
        }

        #[derive(Default)]
        struct ThemePatch {
            background: Option<Color32>,
            surface: Option<Color32>,
            border: Option<Color32>,
            text: Option<Color32>,
            muted: Option<Color32>,
            accent: Option<Color32>,
            error: Option<Color32>,
            addition: Option<Color32>,
            deletion: Option<Color32>,
            wood_dark: Option<Color32>,
            wood_light: Option<Color32>,
            leaf_dark: Option<Color32>,
            leaf_light: Option<Color32>,
            ground: Option<Color32>,
            branch_tints: Option<bool>,
        }

        #[derive(Default)]
        struct ScenePatch {
            leaves: Option<bool>,
            insects: Option<bool>,
            motion: Option<bool>,
            stars: Option<bool>,
            comets: Option<bool>,
            lake: Option<bool>,
            rising_sun: Option<bool>,
        }

        #[derive(Default)]
        struct Patch {
            theme: Option<String>,
            window: ThemePatch,
            shape_seed: Option<u64>,
            scene: ScenePatch,
            width: Option<u32>,
            height: Option<u32>,
        }

        fn apply_patch(config: &mut Config, patch: &Patch) {
            let t = &mut config.theme;
            let w = &patch.window;
            if let Some(v) = w.background {
                t.background = v;
            }
            if let Some(v) = w.surface {
                t.surface = v;
            }
            if let Some(v) = w.border {
                t.border = v;
            }
            if let Some(v) = w.text {
                t.text = v;
            }
            if let Some(v) = w.muted {
                t.muted = v;
            }
            if let Some(v) = w.accent {
                t.accent = v;
            }
            if let Some(v) = w.error {
                t.error = v;
            }
            if let Some(v) = w.addition {
                t.addition = v;
            }
            if let Some(v) = w.deletion {
                t.deletion = v;
            }
            if let Some(v) = w.wood_dark {
                t.wood_dark = v;
            }
            if let Some(v) = w.wood_light {
                t.wood_light = v;
            }
            if let Some(v) = w.leaf_dark {
                t.leaf_dark = v;
            }
            if let Some(v) = w.leaf_light {
                t.leaf_light = v;
            }
            if let Some(v) = w.ground {
                t.ground = v;
            }
            if let Some(v) = w.branch_tints {
                t.branch_tints = v;
            }
            if let Some(v) = patch.shape_seed {
                config.shape_seed = v;
            }
            if let Some(v) = patch.scene.leaves {
                config.scene.leaves = v;
            }
            if let Some(v) = patch.scene.insects {
                config.scene.insects = v;
            }
            if let Some(v) = patch.scene.motion {
                config.scene.motion = v;
            }
            if let Some(v) = patch.scene.stars {
                config.scene.stars = v;
            }
            if let Some(v) = patch.scene.comets {
                config.scene.comets = v;
            }
            if let Some(v) = patch.scene.lake {
                config.scene.lake = v;
            }
            if let Some(v) = patch.scene.rising_sun {
                config.scene.rising_sun = v;
            }
            if let Some(v) = patch.width {
                config.window_width = v;
            }
            if let Some(v) = patch.height {
                config.window_height = v;
            }
        }

        fn parse_dimension(value: &str) -> Result<u32, String> {
            let v = parse_uint(value)?;
            if !(320..=7680).contains(&v) {
                return Err(format!(
                    "window size must be between 320 and 7680 pixels, got `{v}`"
                ));
            }
            Ok(v as u32)
        }

        fn color_luminance(color: Color32) -> f32 {
            0.2126 * color.r() as f32 / 255.0
                + 0.7152 * color.g() as f32 / 255.0
                + 0.0722 * color.b() as f32 / 255.0
        }

        fn parse_patch(text: &str) -> Result<Patch, String> {
            let mut patch = Patch::default();
            let mut section: Option<Section> = None;
            for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
                let line_no = index + 1;
                let line = strip_comment(raw).trim();
                if line.is_empty() {
                    continue;
                }
                if line.starts_with('[') {
                    if !line.ends_with(']') {
                        return Err(format!("line {line_no}: section header must end with `]`"));
                    }
                    let name = line[1..line.len() - 1].trim().to_ascii_lowercase();
                    section = Some(match name.as_str() {
                        "window" => Section::Window,
                        "tree" => Section::Tree,
                        "scene" => Section::Scene,
                        _ => {
                            return Err(format!(
                                "line {line_no}: unknown section [{name}] (valid: [window], [tree], [scene])"
                            ));
                        }
                    });
                    continue;
                }
                let Some((key, value)) = line.split_once('=') else {
                    return Err(format!(
                        "line {line_no}: expected `key = value` or a [section] header"
                    ));
                };
                let key = key.trim().to_ascii_lowercase();
                let value = value.trim();
                if value.is_empty() {
                    return Err(format!("line {line_no}: `{key}` has no value"));
                }
                let ctx = |err: String| format!("line {line_no}: {err}");
                match section {
                    None => match key.as_str() {
                        "theme" => {
                            let name = parse_quoted(value)
                                .map_err(ctx)?
                                .trim()
                                .to_ascii_lowercase();
                            if preset(&name).is_none() {
                                return Err(ctx(format!(
                                    "unknown theme `{name}` (valid: default, classic, moonlit, paper, sakura)"
                                )));
                            }
                            patch.theme = Some(name);
                        }
                        _ => {
                            return Err(ctx(format!(
                                "unknown top-level key `{key}` (put colours under [window] or [tree]; valid top-level key: theme)"
                            )));
                        }
                    },
                    Some(Section::Window) => match key.as_str() {
                        "width" => patch.width = Some(parse_dimension(value).map_err(ctx)?),
                        "height" => patch.height = Some(parse_dimension(value).map_err(ctx)?),
                        "background" | "surface" | "border" | "text" | "muted" | "accent"
                        | "error" | "addition" | "deletion" => {
                            let color = parse_hex(value).map_err(ctx)?;
                            let slot = match key.as_str() {
                                "background" => &mut patch.window.background,
                                "surface" => &mut patch.window.surface,
                                "border" => &mut patch.window.border,
                                "text" => &mut patch.window.text,
                                "muted" => &mut patch.window.muted,
                                "accent" => &mut patch.window.accent,
                                "error" => &mut patch.window.error,
                                "addition" => &mut patch.window.addition,
                                _ => &mut patch.window.deletion,
                            };
                            *slot = Some(color);
                        }
                        _ => {
                            return Err(ctx(format!(
                                "unknown key `{key}` in [window] (valid: background, surface, border, text, muted, accent, error, addition, deletion, width, height)"
                            )));
                        }
                    },
                    Some(Section::Tree) => match key.as_str() {
                        "wood_dark" => {
                            patch.window.wood_dark = Some(parse_hex(value).map_err(ctx)?)
                        }
                        "wood_light" => {
                            patch.window.wood_light = Some(parse_hex(value).map_err(ctx)?)
                        }
                        "leaf_dark" => {
                            patch.window.leaf_dark = Some(parse_hex(value).map_err(ctx)?)
                        }
                        "leaf_light" => {
                            patch.window.leaf_light = Some(parse_hex(value).map_err(ctx)?)
                        }
                        "ground" => patch.window.ground = Some(parse_hex(value).map_err(ctx)?),
                        "shape_seed" => patch.shape_seed = Some(parse_uint(value).map_err(ctx)?),
                        "branch_tints" => {
                            patch.window.branch_tints = Some(parse_bool(value).map_err(ctx)?);
                        }
                        _ => {
                            return Err(ctx(format!(
                                "unknown key `{key}` in [tree] (valid: wood_dark, wood_light, leaf_dark, leaf_light, ground, shape_seed, branch_tints)"
                            )));
                        }
                    },
                    Some(Section::Scene) => {
                        let slot = match key.as_str() {
                            "leaves" => &mut patch.scene.leaves,
                            "insects" => &mut patch.scene.insects,
                            "motion" => &mut patch.scene.motion,
                            "stars" => &mut patch.scene.stars,
                            "comets" => &mut patch.scene.comets,
                            "lake" => &mut patch.scene.lake,
                            "rising_sun" => &mut patch.scene.rising_sun,
                            _ => {
                                return Err(ctx(format!(
                                    "unknown key `{key}` in [scene] (valid: leaves, insects, motion, stars, comets, lake, rising_sun)"
                                )));
                            }
                        };
                        *slot = Some(parse_bool(value).map_err(ctx)?);
                    }
                }
            }
            Ok(patch)
        }

        pub(crate) fn parse_config(text: &str) -> Result<Config, String> {
            let patch = parse_patch(text)?;
            let mut config = Config::default();
            if let Some(name) = &patch.theme {
                config.theme = preset(name).expect("validated theme");
                config.theme_name = name.clone();
                config.scene = preset_scene(name);
            }
            let base_light = config.theme.is_light();
            apply_patch(&mut config, &patch);
            // A bare `background = "#ffffff"` should still produce a readable window:
            // switch unspecified colours to a matching light/dark baseline.
            if patch.window.background.is_some() && patch.window.text.is_none() {
                let want_light = color_luminance(config.theme.background) > 0.5;
                if want_light != base_light {
                    let name = if want_light { "paper" } else { "default" };
                    config.theme = preset(name).expect("built-in baseline theme");
                    config.theme_name = name.to_owned();
                    config.scene = preset_scene(name);
                    apply_patch(&mut config, &patch);
                }
            }
            Ok(config)
        }
    }
}
