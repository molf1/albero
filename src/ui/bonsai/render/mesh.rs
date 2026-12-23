use std::sync::Arc;

use eframe::egui::epaint::Vertex;
use eframe::egui::{Color32, Mesh, Pos2, Stroke, TextureId, Vec2};

use super::super::glyph::GlyphSink;

pub(super) struct MeshBuilder {
    mesh: Mesh,
    opacity: f32,
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            mesh: Mesh::with_texture(TextureId::default()),
            opacity: 1.0,
        }
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    fn vertex(&mut self, pos: Pos2, color: Color32) -> u32 {
        let color = color.gamma_multiply(self.opacity);
        let index = self.mesh.vertices.len() as u32;
        self.mesh.vertices.push(Vertex::untextured(pos, color));
        index
    }

    pub fn add_triangle(&mut self, a: Pos2, b: Pos2, c: Pos2, color: Color32) {
        if self.opacity <= 0.001 {
            return;
        }
        let ia = self.vertex(a, color);
        let ib = self.vertex(b, color);
        let ic = self.vertex(c, color);
        self.mesh.indices.extend_from_slice(&[ia, ib, ic]);
    }

    pub fn add_quad(&mut self, a: Pos2, b: Pos2, c: Pos2, d: Pos2, color: Color32) {
        if self.opacity <= 0.001 {
            return;
        }
        let ia = self.vertex(a, color);
        let ib = self.vertex(b, color);
        let ic = self.vertex(c, color);
        let id = self.vertex(d, color);
        self.mesh
            .indices
            .extend_from_slice(&[ia, ib, ic, ia, ic, id]);
    }

    pub fn line_segment(&mut self, points: [Pos2; 2], stroke: Stroke) {
        if self.opacity <= 0.001 || stroke.width <= 0.0 {
            return;
        }
        let [a, b] = points;
        let delta = b - a;
        let len = delta.length();
        if !len.is_finite() || len < 1e-4 {
            return;
        }
        let normal = Vec2::new(-delta.y, delta.x) / len * (stroke.width * 0.5);
        self.add_quad(a + normal, b + normal, b - normal, a - normal, stroke.color);
    }

    pub fn circle_filled(&mut self, center: Pos2, radius: f32, color: Color32) {
        if self.opacity <= 0.001 || !radius.is_finite() || radius <= 0.0 {
            return;
        }
        if radius <= 0.9 {
            self.add_quad(
                Pos2::new(center.x - radius, center.y - radius),
                Pos2::new(center.x + radius, center.y - radius),
                Pos2::new(center.x + radius, center.y + radius),
                Pos2::new(center.x - radius, center.y + radius),
                color,
            );
            return;
        }
        let sides = if radius < 2.0 {
            6
        } else if radius < 5.0 {
            8
        } else {
            12
        };
        let center_idx = self.vertex(center, color);
        let mut first = None;
        let mut prev = 0u32;
        for i in 0..sides {
            let a = i as f32 / sides as f32 * std::f32::consts::TAU;
            let p = Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius);
            let idx = self.vertex(p, color);
            if first.is_some() {
                self.mesh
                    .indices
                    .extend_from_slice(&[center_idx, prev, idx]);
            } else {
                first = Some(idx);
            }
            prev = idx;
        }
        if let Some(first_idx) = first {
            self.mesh
                .indices
                .extend_from_slice(&[center_idx, prev, first_idx]);
        }
    }

    pub fn convex_polygon(&mut self, points: &[Pos2], color: Color32) {
        if self.opacity <= 0.001 || points.len() < 3 {
            return;
        }
        let first = points[0];
        for i in 1..points.len() - 1 {
            self.add_triangle(first, points[i], points[i + 1], color);
        }
    }

    pub fn diamond(&mut self, center: Pos2, radius: f32, color: Color32) {
        if self.opacity <= 0.001 || radius <= 0.0 {
            return;
        }
        let pts = [
            Pos2::new(center.x, center.y - radius),
            Pos2::new(center.x + radius, center.y),
            Pos2::new(center.x, center.y + radius),
            Pos2::new(center.x - radius, center.y),
        ];
        self.convex_polygon(&pts, color);
    }

    pub fn finish(self) -> Arc<Mesh> {
        Arc::new(self.mesh)
    }
}

impl GlyphSink for MeshBuilder {
    fn line_segment(&mut self, points: [Pos2; 2], stroke: Stroke) {
        MeshBuilder::line_segment(self, points, stroke);
    }

    fn circle_filled(&mut self, center: Pos2, radius: f32, color: Color32) {
        MeshBuilder::circle_filled(self, center, radius, color);
    }
}
