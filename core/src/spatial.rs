// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use crate::geom::GP;
use crate::tree_layout::TreeBounds;

const MAX_DEPTH: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellAgg {
    pub center: GP,
    pub count: u32,
    pub newest: i64,
    pub branch: u32,
}

#[derive(Clone, Debug)]
struct Node {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    left: u32,
    right: u32,
    start: u32,
    len: u32,
    count: u32,
    sum_x: f64,
    sum_y: f64,
    newest: i64,
    newest_idx: u32,
    branch: u32,
    leaf: bool,
}

#[derive(Default)]
pub struct SpatialGrid {
    points: Vec<GP>,
    times: Vec<i64>,
    branches: Vec<u32>,
    order: Vec<u32>,
    nodes: Vec<Node>,
    root: Option<u32>,
}

#[derive(Clone, Copy)]
struct RawCell {
    row: i32,
    col: i32,
    count: u32,
    sum_x: f64,
    sum_y: f64,
    newest: i64,
    newest_idx: u32,
    branch: u32,
}

impl RawCell {
    fn from_node(row: i32, col: i32, node: &Node) -> Self {
        Self {
            row,
            col,
            count: node.count,
            sum_x: node.sum_x,
            sum_y: node.sum_y,
            newest: node.newest,
            newest_idx: node.newest_idx,
            branch: node.branch,
        }
    }

    fn merge(&mut self, other: &Self) {
        self.count += other.count;
        self.sum_x += other.sum_x;
        self.sum_y += other.sum_y;
        if other.newest > self.newest
            || (other.newest == self.newest && other.newest_idx < self.newest_idx)
        {
            self.newest = other.newest;
            self.newest_idx = other.newest_idx;
            self.branch = other.branch;
        }
    }

    fn into_agg(self) -> (CellAgg, usize) {
        let inv = 1.0 / self.count.max(1) as f64;
        (
            CellAgg {
                center: GP::new((self.sum_x * inv) as f32, (self.sum_y * inv) as f32),
                count: self.count,
                newest: self.newest,
                branch: self.branch,
            },
            self.newest_idx as usize,
        )
    }
}

fn bounds_of(
    points: &[GP],
    order: &[u32],
    start: usize,
    len: usize,
    times: &[i64],
    branches: &[u32],
) -> (f32, f32, f32, f32, f64, f64, i64, u32, u32) {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut newest = i64::MIN;
    let mut newest_idx = u32::MAX;
    let mut branch = 0u32;
    for &oi in &order[start..start + len] {
        let idx = oi as usize;
        let p = points[idx];
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
        sum_x += p.x as f64;
        sum_y += p.y as f64;
        let t = times.get(idx).copied().unwrap_or(0);
        if t > newest || (t == newest && oi < newest_idx) {
            newest = t;
            newest_idx = oi;
            branch = branches.get(idx).copied().unwrap_or(0);
        }
    }
    (
        min_x, min_y, max_x, max_y, sum_x, sum_y, newest, newest_idx, branch,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_node(
    points: &[GP],
    times: &[i64],
    branches: &[u32],
    order: &mut [u32],
    start: usize,
    len: usize,
    nodes: &mut Vec<Node>,
    depth: u32,
) -> u32 {
    let (min_x, min_y, max_x, max_y, sum_x, sum_y, newest, newest_idx, branch) =
        bounds_of(points, order, start, len, times, branches);
    let idx = nodes.len() as u32;
    nodes.push(Node {
        min_x,
        min_y,
        max_x,
        max_y,
        left: u32::MAX,
        right: u32::MAX,
        start: start as u32,
        len: len as u32,
        count: len as u32,
        sum_x,
        sum_y,
        newest,
        newest_idx,
        branch,
        leaf: true,
    });
    if len <= 1 || depth >= MAX_DEPTH {
        return idx;
    }
    let split_x = (max_x - min_x) >= (max_y - min_y);
    let slice = &mut order[start..start + len];
    let mid = len / 2;
    slice.select_nth_unstable_by(mid, |&a, &b| {
        let pa = points[a as usize];
        let pb = points[b as usize];
        if split_x {
            pa.x.total_cmp(&pb.x).then_with(|| a.cmp(&b))
        } else {
            pa.y.total_cmp(&pb.y).then_with(|| a.cmp(&b))
        }
    });
    let left = build_node(points, times, branches, order, start, mid, nodes, depth + 1);
    let right = build_node(
        points,
        times,
        branches,
        order,
        start + mid,
        len - mid,
        nodes,
        depth + 1,
    );
    nodes[idx as usize].left = left;
    nodes[idx as usize].right = right;
    nodes[idx as usize].leaf = false;
    nodes[idx as usize].start = 0;
    nodes[idx as usize].len = 0;
    idx
}

impl SpatialGrid {
    #[allow(dead_code)]
    pub fn build(points: &[GP]) -> Self {
        Self::build_with_meta(points, &[], &[])
    }

    pub fn build_with_meta(points: &[GP], times: &[i64], branches: &[u32]) -> Self {
        let n = points.len();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::with_capacity(n.saturating_mul(2));
        let root = if n == 0 {
            None
        } else {
            Some(build_node(
                points, times, branches, &mut order, 0, n, &mut nodes, 0,
            ))
        };
        Self {
            points: points.to_vec(),
            times: times.to_vec(),
            branches: branches.to_vec(),
            order,
            nodes,
            root,
        }
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    #[allow(dead_code)]
    pub fn visible_cells(
        &self,
        view: TreeBounds,
        cell_px: f32,
        zoom: f32,
    ) -> impl Iterator<Item = CellAgg> {
        self.visible_cells_indexed(view, cell_px, zoom)
            .into_iter()
            .map(|(agg, _)| agg)
    }

    pub fn visible_cells_indexed(
        &self,
        view: TreeBounds,
        cell_px: f32,
        zoom: f32,
    ) -> Vec<(CellAgg, usize)> {
        let mut raw = Vec::new();
        if let Some(root) = self.root {
            let cell_px = cell_px.max(0.5);
            let zoom = zoom.max(1e-6);
            self.gather(root, view, cell_px, zoom, &mut raw);
        }
        if raw.is_empty() {
            return Vec::new();
        }
        raw.sort_unstable_by_key(|c| (c.row, c.col));
        let mut merged: Vec<RawCell> = Vec::with_capacity(raw.len());
        for cell in raw {
            if let Some(last) = merged.last_mut()
                && last.row == cell.row
                && last.col == cell.col
            {
                last.merge(&cell);
            } else {
                merged.push(cell);
            }
        }
        merged.into_iter().map(RawCell::into_agg).collect()
    }

    fn gather(
        &self,
        node_idx: u32,
        view: TreeBounds,
        cell_px: f32,
        zoom: f32,
        out: &mut Vec<RawCell>,
    ) {
        let node = &self.nodes[node_idx as usize];
        if node.max_x < view.min_x
            || node.min_x > view.max_x
            || node.max_y < view.min_y
            || node.min_y > view.max_y
        {
            return;
        }
        let sx0 = (node.min_x - view.min_x) * zoom;
        let sy0 = (node.min_y - view.min_y) * zoom;
        let sx1 = (node.max_x - view.min_x) * zoom;
        let sy1 = (node.max_y - view.min_y) * zoom;
        let col0 = (sx0 / cell_px).floor() as i32;
        let col1 = (sx1 / cell_px).floor() as i32;
        let row0 = (sy0 / cell_px).floor() as i32;
        let row1 = (sy1 / cell_px).floor() as i32;
        let inside = node.min_x >= view.min_x
            && node.max_x <= view.max_x
            && node.min_y >= view.min_y
            && node.max_y <= view.max_y;
        if inside && col0 == col1 && row0 == row1 {
            out.push(RawCell::from_node(row0, col0, node));
            return;
        }
        if node.leaf {
            for &oi in &self.order[node.start as usize..(node.start + node.len) as usize] {
                let idx = oi as usize;
                let p = self.points[idx];
                if p.x < view.min_x || p.x > view.max_x || p.y < view.min_y || p.y > view.max_y {
                    continue;
                }
                let col = (((p.x - view.min_x) * zoom) / cell_px).floor() as i32;
                let row = (((p.y - view.min_y) * zoom) / cell_px).floor() as i32;
                out.push(RawCell {
                    row,
                    col,
                    count: 1,
                    sum_x: p.x as f64,
                    sum_y: p.y as f64,
                    newest: self.times.get(idx).copied().unwrap_or(0),
                    newest_idx: oi,
                    branch: self.branches.get(idx).copied().unwrap_or(0),
                });
            }
            return;
        }
        if node.left != u32::MAX {
            self.gather(node.left, view, cell_px, zoom, out);
        }
        if node.right != u32::MAX {
            self.gather(node.right, view, cell_px, zoom, out);
        }
    }

    #[cfg(test)]
    pub fn nearest(&self, p: GP, radius: f32) -> Option<usize> {
        if !radius.is_finite() || radius < 0.0 {
            return None;
        }
        let root = self.root?;
        let max_d2 = radius * radius;
        let mut best: Option<(f32, usize)> = None;
        self.nearest_node(root, p, max_d2, &mut best);
        best.map(|(_, idx)| idx)
    }

    #[cfg(test)]
    fn nearest_node(&self, node_idx: u32, p: GP, max_d2: f32, best: &mut Option<(f32, usize)>) {
        let node = &self.nodes[node_idx as usize];
        let dx = if p.x < node.min_x {
            node.min_x - p.x
        } else if p.x > node.max_x {
            p.x - node.max_x
        } else {
            0.0
        };
        let dy = if p.y < node.min_y {
            node.min_y - p.y
        } else if p.y > node.max_y {
            p.y - node.max_y
        } else {
            0.0
        };
        let box_d2 = dx * dx + dy * dy;
        let limit = best.map_or(max_d2, |(d, _)| d.min(max_d2));
        if box_d2 > limit {
            return;
        }
        if node.leaf {
            for &oi in &self.order[node.start as usize..(node.start + node.len) as usize] {
                let idx = oi as usize;
                let q = self.points[idx];
                let ddx = q.x - p.x;
                let ddy = q.y - p.y;
                let d2 = ddx * ddx + ddy * ddy;
                if d2 <= max_d2 && best.is_none_or(|(bd, bi)| d2 < bd || (d2 == bd && idx < bi)) {
                    *best = Some((d2, idx));
                }
            }
            return;
        }
        let left = node.left;
        let right = node.right;
        if left != u32::MAX && right != u32::MAX {
            let dl = box_distance_sq(&self.nodes[left as usize], p);
            let dr = box_distance_sq(&self.nodes[right as usize], p);
            if dl <= dr {
                self.nearest_node(left, p, max_d2, best);
                self.nearest_node(right, p, max_d2, best);
            } else {
                self.nearest_node(right, p, max_d2, best);
                self.nearest_node(left, p, max_d2, best);
            }
        }
    }
}

#[cfg(test)]
fn box_distance_sq(node: &Node, p: GP) -> f32 {
    let dx = if p.x < node.min_x {
        node.min_x - p.x
    } else if p.x > node.max_x {
        p.x - node.max_x
    } else {
        0.0
    };
    let dy = if p.y < node.min_y {
        node.min_y - p.y
    } else if p.y > node.max_y {
        p.y - node.max_y
    } else {
        0.0
    };
    dx * dx + dy * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> TreeBounds {
        TreeBounds {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    #[test]
    fn empty_grid_is_safe() {
        let grid = SpatialGrid::build(&[]);
        assert!(grid.is_empty());
        assert!(grid.nearest(GP::new(0.0, 0.0), 10.0).is_none());
        assert_eq!(
            grid.visible_cells(view(-10.0, -10.0, 10.0, 10.0), 3.0, 1.0)
                .count(),
            0
        );
    }

    #[test]
    fn visible_cells_aggregate_points_in_three_pixel_cells() {
        let points = [
            GP::new(0.1, 0.1),
            GP::new(0.2, 0.2),
            GP::new(10.0, 10.0),
            GP::new(100.0, 100.0),
        ];
        let times = [100, 250, 50, 999];
        let branches = [1, 2, 3, 4];
        let grid = SpatialGrid::build_with_meta(&points, &times, &branches);
        let visible: Vec<_> = grid
            .visible_cells(view(0.0, 0.0, 20.0, 20.0), 3.0, 1.0)
            .collect();
        let total: u32 = visible.iter().map(|c| c.count).sum();
        assert_eq!(total, 3);
        let clustered = visible.iter().find(|c| c.count == 2).unwrap();
        assert_eq!(clustered.newest, 250);
        assert_eq!(clustered.branch, 2);
        assert!((clustered.center.x - 0.15).abs() < 1e-5);
        assert!((clustered.center.y - 0.15).abs() < 1e-5);
        let single = visible.iter().find(|c| c.count == 1).unwrap();
        assert_eq!(single.newest, 50);
        assert_eq!(single.branch, 3);
    }

    #[test]
    fn visible_cells_cull_outside_view_and_scale_with_zoom() {
        let points = [
            GP::new(0.0, 0.0),
            GP::new(1.0, 0.0),
            GP::new(4.9, 0.0),
            GP::new(5.1, 0.0),
            GP::new(50.0, 50.0),
        ];
        let grid = SpatialGrid::build(&points);
        let visible: Vec<_> = grid
            .visible_cells(view(0.0, -1.0, 5.2, 1.0), 3.0, 1.0)
            .collect();
        let total: u32 = visible.iter().map(|c| c.count).sum();
        assert_eq!(total, 4);
        let coarse: Vec<_> = grid
            .visible_cells(view(0.0, -1.0, 5.2, 1.0), 3.0, 0.25)
            .collect();
        let coarse_total: u32 = coarse.iter().map(|c| c.count).sum();
        assert_eq!(coarse_total, 4);
        assert!(coarse.len() <= visible.len());
    }

    #[test]
    fn nearest_respects_radius_and_tie_break() {
        let points = [GP::new(0.0, 0.0), GP::new(1.0, 0.0), GP::new(10.0, 0.0)];
        let grid = SpatialGrid::build(&points);
        assert_eq!(grid.nearest(GP::new(0.4, 0.0), 2.0), Some(0));
        assert_eq!(grid.nearest(GP::new(0.6, 0.0), 2.0), Some(1));
        assert_eq!(grid.nearest(GP::new(0.5, 0.0), 2.0), Some(0));
        assert_eq!(grid.nearest(GP::new(4.0, 0.0), 1.0), None);
        assert_eq!(grid.nearest(GP::new(10.2, 0.0), 0.5), Some(2));
    }

    #[test]
    fn duplicate_points_are_counted_and_deterministic() {
        let points = vec![GP::new(2.0, 3.0); 8];
        let grid = SpatialGrid::build(&points);
        let cells: Vec<_> = grid
            .visible_cells(view(0.0, 0.0, 5.0, 5.0), 3.0, 1.0)
            .collect();
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].count, 8);
        assert_eq!(grid.nearest(GP::new(2.0, 3.0), 1.0), Some(0));
    }
}
