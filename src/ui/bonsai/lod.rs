#![allow(dead_code)]
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LodLevel {
    Far,
    Medium,
    Close,
}

impl LodLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Far => "far",
            Self::Medium => "medium",
            Self::Close => "close",
        }
    }
}

/// Continuous zoom-relative LOD channels shared by the glyph renderer and GUI shell.
#[derive(Clone, Copy)]
pub struct Lod {
    pub zoom_rel: f32,
    pub marker_t: f32,
    pub close_t: f32,
    pub decor_t: f32,
    pub twig_t: f32,
    #[allow(dead_code)]
    pub spread: f32,
    pub level: LodLevel,
}

impl Default for Lod {
    fn default() -> Self {
        Self::from_zoom(1.0, 1.0)
    }
}

impl Lod {
    pub fn from_zoom(zoom: f32, fit_zoom: f32) -> Self {
        let zoom_rel = zoom / fit_zoom.max(0.001);
        let marker_t = smoothstep(1.25, 2.60, zoom_rel);
        let close_t = smoothstep(2.40, 4.20, zoom_rel);
        let decor_t = smoothstep(1.15, 2.90, zoom_rel);
        let twig_t = smoothstep(1.18, 1.85, zoom_rel);
        let spread = 1.0;
        let level = if zoom_rel < 1.45 {
            LodLevel::Far
        } else if zoom_rel < 2.80 {
            LodLevel::Medium
        } else {
            LodLevel::Close
        };
        Self {
            zoom_rel,
            marker_t,
            close_t,
            decor_t,
            twig_t,
            spread,
            level,
        }
    }

    pub fn label_size(&self) -> f32 {
        9.1 + 1.1 * self.close_t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_channels_are_bounded_and_continuous() {
        let mut prev = Lod::from_zoom(0.85, 1.0);
        let mut z = 0.85f32;
        while z < 9.0 {
            let lod = Lod::from_zoom(z, 1.0);
            for (new, old) in [
                (lod.marker_t, prev.marker_t),
                (lod.close_t, prev.close_t),
                (lod.decor_t, prev.decor_t),
                (lod.twig_t, prev.twig_t),
                (lod.spread, prev.spread),
                (lod.label_size(), prev.label_size()),
            ] {
                assert!((new - old).abs() < 0.09, "jump at zoom {z}: {old} -> {new}");
            }
            assert!((0.0..=1.0).contains(&lod.marker_t));
            assert!((0.0..=1.0).contains(&lod.close_t));
            assert!((0.0..=1.0).contains(&lod.decor_t));
            assert!((0.0..=1.0).contains(&lod.twig_t));
            assert!(lod.spread >= 1.0 && lod.spread <= 1.15);
            prev = lod;
            z += 0.02;
        }
    }

    #[test]
    fn levels_map_to_expected_zoom_ranges() {
        let far = Lod::from_zoom(1.0, 1.0);
        assert_eq!(far.level, LodLevel::Far);
        assert_eq!(far.marker_t, 0.0);
        assert_eq!(far.decor_t, 0.0);
        assert_eq!(far.twig_t, 0.0);
        assert_eq!(far.spread, 1.0);
        let med = Lod::from_zoom(2.0, 1.0);
        assert_eq!(med.level, LodLevel::Medium);
        assert!(med.marker_t > 0.25 && med.marker_t < 0.9);
        assert!(med.decor_t > 0.0 && med.decor_t < 1.0);
        assert!(med.twig_t > 0.5);
        let close = Lod::from_zoom(5.0, 1.0);
        assert_eq!(close.level, LodLevel::Close);
        assert_eq!(close.marker_t, 1.0);
        assert_eq!(close.close_t, 1.0);
        assert_eq!(close.decor_t, 1.0);
        assert_eq!(close.twig_t, 1.0);
    }
}
