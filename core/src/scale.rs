// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeScale {
    pub height: f32,
    pub crown_width: f32,
    pub trunk_width: f32,
    pub limbs_total: usize,
    pub limbs_decor: usize,
    pub root_depth: f32,
    pub pad_radius: f32,
}

pub fn tree_maturity(commits: usize) -> f32 {
    let n = commits.max(1) as f64;
    quantize((n.ln() / 300.0f64.ln()).clamp(0.0, 1.0), 1.0 / 4096.0)
}

pub fn tree_scale(commits: usize, real_branches: usize) -> TreeScale {
    let n = commits.max(1);
    let nf = n as f64;
    let m = tree_maturity(n) as f64;
    let capped_n = n.min(300) as f64;
    let height = quantize(519.4 * (1.0 + 0.35 * (1.0 + capped_n / 10.0).ln()), 0.001);
    let h = height as f64;

    let branch_t = ((1.0 + real_branches as f64).ln() / 25.0f64.ln()).clamp(0.0, 1.0);
    let crown_ratio = 0.9 + 0.4 * branch_t * (0.45 + 0.55 * m);
    let crown_width = quantize(h * crown_ratio, 0.001);

    let m3 = m * m * m;
    let trunk_ratio = 0.05 * (0.185 / 0.05f64).powf(m3);
    let trunk_width = quantize(h * trunk_ratio, 0.001);

    let target = (3.0 + 2.2 * (1.0 + nf / 10.0).ln())
        .round()
        .clamp(3.0, 20.0) as usize;
    let real = real_branches.min(20);
    let decor_allowed = smoothstep(0.62, 0.92, m as f32);
    let decor_cap = target.saturating_sub(real);
    let limbs_decor = (decor_cap as f32 * decor_allowed).round() as usize;
    let limbs_total = real + limbs_decor;

    let root_depth = quantize(h * (0.06 + 0.275 * m3), 0.001);
    let pad_radius = quantize(h * (0.045 + 0.085 * m3), 0.001);

    TreeScale {
        height,
        crown_width,
        trunk_width,
        limbs_total,
        limbs_decor,
        root_depth,
        pad_radius,
    }
}

fn quantize(x: f64, step: f64) -> f32 {
    ((x / step).round() * step) as f32
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: [usize; 8] = [0, 1, 5, 45, 320, 2400, 20_000, 200_000];
    const BS: [usize; 5] = [1, 5, 23, 56, 500];

    #[test]
    fn scale_stays_within_proportion_bounds() {
        for n in NS {
            for b in BS {
                let s = tree_scale(n, b);
                assert!(s.height > 0.0);
                assert!(s.crown_width / s.height >= 0.9);
                assert!(s.crown_width / s.height <= 1.4);
                assert!(s.trunk_width / s.height >= 0.05 - 1e-4);
                assert!(s.trunk_width / s.height <= 0.185 + 1e-4);
                assert!(s.root_depth > 0.0 && s.root_depth < s.height);
                assert!(s.pad_radius > 0.0 && s.pad_radius < s.height);
                assert!(s.limbs_total <= 20);
                assert!(s.limbs_total >= b.min(20));
                assert!(s.limbs_decor <= s.limbs_total);
            }
        }
    }

    #[test]
    fn scale_is_monotonic_and_adult_is_stable() {
        for b in BS {
            let mut prev = tree_scale(0, b);
            for n in 1..=400 {
                let cur = tree_scale(n, b);
                assert!(cur.height >= prev.height);
                assert!(cur.crown_width >= prev.crown_width);
                assert!(cur.trunk_width >= prev.trunk_width);
                assert!(cur.root_depth >= prev.root_depth);
                assert!(cur.pad_radius >= prev.pad_radius);
                assert!(cur.limbs_total >= prev.limbs_total);
                prev = cur;
            }
        }
        assert_eq!(tree_scale(300, 24), tree_scale(20_000, 24));
    }

    #[test]
    fn small_repositories_have_no_decorative_limbs() {
        for n in [1, 5, 30] {
            let s = tree_scale(n, 5);
            assert_eq!(s.limbs_decor, 0);
            assert_eq!(s.limbs_total, 5);
        }
        assert_eq!(tree_scale(1, 1).limbs_total, 1);
    }

    #[test]
    fn adjacent_commit_counts_do_not_jump() {
        for b in BS {
            let mut prev = tree_scale(0, b);
            for n in 1..=400 {
                let cur = tree_scale(n, b);
                let limit = if n - 1 < 30 { 0.15 } else { 0.05 };
                for (old, new, name) in [
                    (prev.height, cur.height, "height"),
                    (prev.crown_width, cur.crown_width, "crown_width"),
                    (prev.trunk_width, cur.trunk_width, "trunk_width"),
                    (prev.root_depth, cur.root_depth, "root_depth"),
                    (prev.pad_radius, cur.pad_radius, "pad_radius"),
                ] {
                    let change = (new - old).abs() / old.max(1e-6);
                    assert!(
                        change <= limit + 1e-6,
                        "{name} jumped by {change:.4} at {n} for B={b}: {old} -> {new}"
                    );
                }
                prev = cur;
            }
        }
    }

    #[test]
    fn single_commit_layout_is_sprout_with_two_leaves() {
        let scene = super::super::layout::build_bonsai(
            1,
            0,
            &[vec![]],
            &[super::super::layout::Kind::Root],
            vec!["main".to_owned()],
            vec![0],
        );
        assert_eq!(scene.leaves.len(), 2);
        assert_eq!(scene.pads.len(), 0);
        assert_eq!(scene.ribbons.len(), 1);
        assert_eq!(scene.roots.len(), 3);
        let trunk_top = scene.ribbons[0]
            .pts
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min);
        assert!((trunk_top - scene.commit_pos[0].y).abs() < 0.01);
    }

    #[test]
    fn single_commit_is_safe() {
        let s = tree_scale(1, 1);
        assert!(s.height.is_finite());
        assert!(s.crown_width.is_finite());
        assert!(s.trunk_width.is_finite());
        assert_eq!(s.limbs_total, 1);
        assert_eq!(s.limbs_decor, 0);
        assert!(s.root_depth.is_finite());
        assert!(s.pad_radius.is_finite());
    }
}
