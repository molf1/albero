// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Continuous zoom-relative LOD channels shared by the glyph renderer and GUI shell.
#[derive(Clone, Copy)]
pub struct Lod {
    pub zoom_rel: f32,
    pub marker_t: f32,
    pub close_t: f32,
    pub decor_t: f32,
    pub twig_t: f32,
}

/// Opacity of the legacy wood/canopy glyph layer relative to the initial camera zoom.
/// It is fully intact through 3x, fades out by 8x and is replaced by the faint silhouette.
pub fn static_layer_alpha(zoom_vs_initial: f32) -> f32 {
    if !zoom_vs_initial.is_finite() || zoom_vs_initial <= 3.0 {
        return 1.0;
    }
    if zoom_vs_initial >= 8.0 {
        return 0.0;
    }
    let fade = ((zoom_vs_initial - 3.0) / 5.0).clamp(0.0, 1.0).powf(0.65);
    (1.0 - fade).clamp(0.0, 1.0)
}

const SILHOUETTE_ALPHA: f32 = 0.10;

/// Opacity of the low-detail wood/branch silhouette kept behind zoomed-in commits.
pub fn silhouette_alpha(zoom_vs_initial: f32) -> f32 {
    if !zoom_vs_initial.is_finite() || zoom_vs_initial <= 4.0 {
        return 0.0;
    }
    smoothstep(4.0, 8.0, zoom_vs_initial) * SILHOUETTE_ALPHA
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
        Self {
            zoom_rel,
            marker_t,
            close_t,
            decor_t,
            twig_t,
        }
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
                (lod.close_t, prev.close_t),
                (lod.decor_t, prev.decor_t),
                (lod.twig_t, prev.twig_t),
            ] {
                assert!((new - old).abs() < 0.09, "jump at zoom {z}: {old} -> {new}");
            }
            assert!((0.0..=1.0).contains(&lod.marker_t));
            assert!((0.0..=1.0).contains(&lod.close_t));
            assert!((0.0..=1.0).contains(&lod.decor_t));
            assert!((0.0..=1.0).contains(&lod.twig_t));
            prev = lod;
            z += 0.02;
        }
    }

    #[test]
    fn static_layer_stays_solid_at_start_and_vanishes_when_zoomed_in() {
        assert_eq!(static_layer_alpha(1.0), 1.0);
        assert_eq!(static_layer_alpha(2.99), 1.0);
        let at4 = static_layer_alpha(4.0);
        assert!(at4 < 0.75 && at4 > 0.5);
        assert_eq!(static_layer_alpha(8.0), 0.0);
        assert_eq!(static_layer_alpha(12.0), 0.0);
        assert_eq!(static_layer_alpha(f32::INFINITY), 1.0);
        assert_eq!(silhouette_alpha(4.0), 0.0);
        assert!(silhouette_alpha(6.0) > 0.02 && silhouette_alpha(6.0) < 0.08);
        assert!(silhouette_alpha(8.0) > 0.09);
        assert_eq!(silhouette_alpha(20.0), silhouette_alpha(8.0));
    }
}
