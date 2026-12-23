fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Continuous zoom-relative LOD channels shared by the glyph renderer and GUI shell.
#[derive(Clone, Copy)]
pub struct Lod {
    pub zoom_rel: f32,
    pub close_t: f32,
    pub decor_t: f32,
    pub twig_t: f32,
}

/// Opacity of the static wood/canopy glyph layer relative to the initial camera zoom.
pub fn static_layer_alpha(zoom_vs_initial: f32) -> f32 {
    if !zoom_vs_initial.is_finite() || zoom_vs_initial <= 3.0 {
        return 1.0;
    }
    let fade = ((zoom_vs_initial - 3.0) / 4.0).clamp(0.0, 1.0).powf(0.65);
    let faint = 1.0 - 0.94 * fade;
    let vanish = 1.0 - smoothstep(8.0, 12.0, zoom_vs_initial);
    (faint * vanish).clamp(0.0, 1.0)
}

impl Default for Lod {
    fn default() -> Self {
        Self::from_zoom(1.0, 1.0)
    }
}

impl Lod {
    pub fn from_zoom(zoom: f32, fit_zoom: f32) -> Self {
        let zoom_rel = zoom / fit_zoom.max(0.001);
        let close_t = smoothstep(2.40, 4.20, zoom_rel);
        let decor_t = smoothstep(1.15, 2.90, zoom_rel);
        let twig_t = smoothstep(1.18, 1.85, zoom_rel);
        Self {
            zoom_rel,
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
        let at8 = static_layer_alpha(8.0);
        assert!(at8 <= 0.061 && at8 > 0.0);
        assert_eq!(static_layer_alpha(12.0), 0.0);
        assert_eq!(static_layer_alpha(20.0), 0.0);
        assert_eq!(static_layer_alpha(f32::INFINITY), 1.0);
    }
}
