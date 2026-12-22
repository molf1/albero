use super::super::geom::GP;
use super::chains::Chain;
use super::{WoodRibbon, WoodRole};

fn catmull(p0: GP, p1: GP, p2: GP, p3: GP, t: f32) -> GP {
    let t2 = t * t;
    let t3 = t2 * t;
    (p1 * 2.0
        + (p2 - p0) * t
        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
        + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
        * 0.5
}

fn smooth_path(points: &[GP], sub: usize) -> Vec<GP> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity((n - 1) * sub + 1);
    for i in 0..n - 1 {
        let p0 = if i == 0 {
            points[0] * 2.0 - points[1]
        } else {
            points[i - 1]
        };
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = if i + 2 < n {
            points[i + 2]
        } else {
            points[n - 1] * 2.0 - points[n - 2]
        };
        for s in 0..sub {
            out.push(catmull(p0, p1, p2, p3, s as f32 / sub as f32));
        }
    }
    out.push(points[n - 1]);
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn ribbon(
    pts: Vec<GP>,
    w0: f32,
    w1: f32,
    taper: f32,
    shade: f32,
    role: WoodRole,
    level: u8,
    lod_min: f32,
) -> WoodRibbon {
    let mut min = GP::new(f32::INFINITY, f32::INFINITY);
    let mut max = GP::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let pad = (w0.max(w1) * 0.5 + 2.0).max(3.0);
    for p in &pts {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    min.x -= pad;
    min.y -= pad;
    max.x += pad;
    max.y += pad;
    WoodRibbon {
        pts,
        w0,
        w1,
        taper,
        shade,
        role,
        level,
        lod_min,
        min,
        max,
    }
}

#[allow(dead_code)]
pub fn closest_pair(pos: &[GP]) -> (f32, usize, usize) {
    let n = pos.len();
    let mut min = f32::INFINITY;
    let mut pair = (0usize, 0usize);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| pos[a].x.total_cmp(&pos[b].x));
    for a in 0..n {
        let i = order[a];
        for &j in &order[a + 1..] {
            if pos[j].x - pos[i].x >= min {
                break;
            }
            let d = pos[i].dist(pos[j]);
            if d < min {
                min = d;
                pair = (i, j);
            }
        }
    }
    (min, pair.0, pair.1)
}

#[allow(dead_code)]
pub fn min_commit_separation(pos: &[GP]) -> f32 {
    closest_pair(pos).0
}

pub(super) fn build_paths(chains: &[Chain], commit_pos: &[GP], main_path: &[GP]) -> Vec<Vec<GP>> {
    let mut paths: Vec<Vec<GP>> = Vec::with_capacity(chains.len());
    for (cid, ch) in chains.iter().enumerate() {
        if cid == 0 {
            paths.push(main_path.to_vec());
            continue;
        }
        let mut pts = Vec::with_capacity(ch.nodes.len() + 2);
        if let Some(fc) = ch.fork_commit {
            pts.push(commit_pos[fc]);
        }
        for &nd in &ch.nodes {
            pts.push(commit_pos[nd]);
        }
        if let Some(&last) = pts.last() {
            pts.push(last + ch.tip_dir * (super::COMMIT_SEP * 0.55));
        }
        paths.push(smooth_path(&pts, 4));
    }
    paths
}

pub(super) fn build_wood_ribbons(
    chains: &[Chain],
    paths: &[Vec<GP>],
    height: f32,
    trunk_w0: f32,
    old_t: f32,
    ground_ry: f32,
) -> Vec<WoodRibbon> {
    let mut ribbons: Vec<WoodRibbon> = Vec::with_capacity(chains.len() + 4);
    let mut trunk_draw = Vec::with_capacity(paths[0].len() + 2);
    trunk_draw.push(GP::new(0.0, ground_ry * 0.55));
    trunk_draw.extend_from_slice(&paths[0]);
    ribbons.push(ribbon(
        trunk_draw,
        trunk_w0,
        (trunk_w0 * (0.16 + 0.14 * old_t)).max(1.6),
        1.6 - 0.40 * old_t,
        0.92,
        WoodRole::Trunk,
        0,
        0.0,
    ));
    for (cid, ch) in chains.iter().enumerate().skip(1) {
        let depth = ch.depth;
        let subtree = ch.subtree.max(ch.nodes.len());
        let base = (trunk_w0
            * match depth {
                1 => 0.42 + 0.10 * old_t,
                2 => 0.27 + 0.07 * old_t,
                3 => 0.18 + 0.05 * old_t,
                _ => 0.12 + 0.03 * old_t,
            })
        .min(
            height
                * match depth {
                    1 => 0.085,
                    2 => 0.058,
                    3 => 0.040,
                    _ => 0.026,
                },
        );
        let weight = 0.62 + 0.38 * (subtree as f32 / 12.0).min(1.0);
        let w0 = (base * weight).max(1.5);
        let w1 = (w0 * (0.16 + 0.24 * old_t)).max(0.9);
        let role = match depth {
            1 => WoodRole::Limb,
            2 => WoodRole::Bough,
            _ => WoodRole::Twig,
        };
        let lod_min = match depth {
            0..=2 => 0.0,
            3 => 0.20,
            _ => 0.55,
        };
        let shade = match depth {
            1 => 0.98,
            2 => 0.92,
            _ => 0.86,
        };
        ribbons.push(ribbon(
            paths[cid].clone(),
            w0,
            w1,
            0.95,
            shade,
            role,
            depth.min(255) as u8,
            lod_min,
        ));
    }
    ribbons
}
