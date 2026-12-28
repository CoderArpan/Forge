//! Indexed editable 3D mesh, Edit Mode operations, modifiers, raycasting, and digital sculpting.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Non-destructive modifiers applied during rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modifier3D {
    MirrorX,
    Subdivide,
}

/// Digital sculpting brush mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SculptMode {
    #[default]
    Inflate,
    Smooth,
    Pinch,
}

impl SculptMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inflate => "Inflate",
            Self::Smooth => "Smooth",
            Self::Pinch => "Pinch",
        }
    }

    pub const ALL: [Self; 3] = [Self::Inflate, Self::Smooth, Self::Pinch];
}

/// Indexed triangle mesh supporting Edit Mode, Modifiers, and Digital Sculpting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditableMesh {
    pub vertices: Vec<Vec3>,
    pub faces: Vec<[usize; 3]>,
}

impl EditableMesh {
    /// Convert a flat list of triangles into an indexed [`EditableMesh`] by welding shared vertices.
    #[must_use]
    pub fn from_triangles(tris: &[[Vec3; 3]]) -> Self {
        let mut vertices: Vec<Vec3> = Vec::new();
        let mut faces: Vec<[usize; 3]> = Vec::with_capacity(tris.len());

        for tri in tris {
            let mut idx = [0usize; 3];
            for (k, &v) in tri.iter().enumerate() {
                if let Some(existing) = vertices
                    .iter()
                    .position(|ev| (*ev - v).length_squared() < 1e-6)
                {
                    idx[k] = existing;
                } else {
                    idx[k] = vertices.len();
                    vertices.push(v);
                }
            }
            faces.push(idx);
        }
        Self { vertices, faces }
    }

    /// Expand this indexed mesh into triangles, applying any active [`Modifier3D`]s.
    #[must_use]
    pub fn to_triangles_with_modifiers(&self, modifiers: &[Modifier3D]) -> Vec<[Vec3; 3]> {
        let mut mesh = self.clone();
        for &m in modifiers {
            match m {
                Modifier3D::Subdivide => mesh.subdivide_once(),
                Modifier3D::MirrorX => mesh.apply_mirror_x(),
            }
        }
        mesh.faces
            .iter()
            .filter_map(|&[a, b, c]| {
                Some([
                    *mesh.vertices.get(a)?,
                    *mesh.vertices.get(b)?,
                    *mesh.vertices.get(c)?,
                ])
            })
            .collect()
    }

    /// Subdivide every triangle into 4 smaller triangles (1->4 midpoint split).
    pub fn subdivide_once(&mut self) {
        let old_faces = std::mem::take(&mut self.faces);
        for [i0, i1, i2] in old_faces {
            let v0 = self.vertices[i0];
            let v1 = self.vertices[i1];
            let v2 = self.vertices[i2];
            let m01 = self.get_or_add_vertex((v0 + v1) * 0.5);
            let m12 = self.get_or_add_vertex((v1 + v2) * 0.5);
            let m20 = self.get_or_add_vertex((v2 + v0) * 0.5);
            self.faces.push([i0, m01, m20]);
            self.faces.push([m01, i1, m12]);
            self.faces.push([m20, m12, i2]);
            self.faces.push([m01, m12, m20]);
        }
    }

    /// Extrude face `face_idx` outward along its normal by `distance`.
    pub fn extrude_face(&mut self, face_idx: usize, distance: f32) {
        let Some(&[i0, i1, i2]) = self.faces.get(face_idx) else {
            return;
        };
        let v0 = self.vertices[i0];
        let v1 = self.vertices[i1];
        let v2 = self.vertices[i2];
        let normal = (v1 - v0).cross(v2 - v0).normalize_or(Vec3::Y);
        let offset = normal * distance;

        let n0 = self.vertices.len();
        self.vertices.push(v0 + offset);
        let n1 = self.vertices.len();
        self.vertices.push(v1 + offset);
        let n2 = self.vertices.len();
        self.vertices.push(v2 + offset);

        // Replace original face with extruded cap
        self.faces[face_idx] = [n0, n1, n2];
        // Add 3 side quads (6 triangles)
        for &(a, b, na, nb) in &[(i0, i1, n0, n1), (i1, i2, n1, n2), (i2, i0, n2, n0)] {
            self.faces.push([a, b, nb]);
            self.faces.push([a, nb, na]);
        }
    }

    fn apply_mirror_x(&mut self) {
        let base_v = self.vertices.len();
        for i in 0..base_v {
            let v = self.vertices[i];
            self.vertices.push(Vec3::new(-v.x, v.y, v.z));
        }
        let base_f = self.faces.len();
        for i in 0..base_f {
            let [a, b, c] = self.faces[i];
            // Reverse winding order for mirrored triangles
            self.faces.push([base_v + a, base_v + c, base_v + b]);
        }
    }

    fn get_or_add_vertex(&mut self, v: Vec3) -> usize {
        if let Some(idx) = self
            .vertices
            .iter()
            .position(|ev| (*ev - v).length_squared() < 1e-6)
        {
            idx
        } else {
            let idx = self.vertices.len();
            self.vertices.push(v);
            idx
        }
    }

    /// Compute smooth per-vertex normals by averaging adjacent face normals.
    #[must_use]
    pub fn compute_vertex_normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.vertices.len()];
        for &[a, b, c] in &self.faces {
            let va = self.vertices[a];
            let vb = self.vertices[b];
            let vc = self.vertices[c];
            let fn_vec = (vb - va).cross(vc - va);
            normals[a] += fn_vec;
            normals[b] += fn_vec;
            normals[c] += fn_vec;
        }
        for n in &mut normals {
            *n = n.normalize_or(Vec3::Y);
        }
        normals
    }

    /// Apply a digital sculpting brush in local object space around `hit_local`.
    pub fn sculpt(&mut self, hit_local: Vec3, radius: f32, strength: f32, mode: SculptMode) {
        let r = radius.max(0.05);
        let r2 = r * r;
        let normals = self.compute_vertex_normals();
        let snapshot = self.vertices.clone();

        for (i, v) in self.vertices.iter_mut().enumerate() {
            let d2 = (*v - hit_local).length_squared();
            if d2 > r2 {
                continue;
            }
            let falloff = 1.0 - (d2.sqrt() / r);
            let w = falloff * falloff * strength;
            match mode {
                SculptMode::Inflate => {
                    *v += normals[i] * w;
                }
                SculptMode::Pinch => {
                    *v += (hit_local - *v) * (w * 0.5).clamp(0.0, 0.9);
                }
                SculptMode::Smooth => {
                    // Average with nearby vertices within brush radius
                    let mut avg = Vec3::ZERO;
                    let mut count = 0.0f32;
                    for &other in &snapshot {
                        if (other - snapshot[i]).length_squared() < r2 * 0.6 {
                            avg += other;
                            count += 1.0;
                        }
                    }
                    if count > 0.0 {
                        *v += ((avg / count) - *v) * w.clamp(0.0, 0.8);
                    }
                }
            }
        }
    }

    /// Möller–Trumbore ray-mesh intersection in local object space.
    #[must_use]
    pub fn raycast(&self, origin: Vec3, dir: Vec3) -> Option<(Vec3, usize)> {
        let mut best_t = f32::INFINITY;
        let mut best_face = 0usize;
        for (idx, &[i0, i1, i2]) in self.faces.iter().enumerate() {
            let v0 = self.vertices[i0];
            let v1 = self.vertices[i1];
            let v2 = self.vertices[i2];
            if let Some(t) = ray_triangle(origin, dir, v0, v1, v2)
                && t < best_t
            {
                best_t = t;
                best_face = idx;
            }
        }
        if best_t.is_finite() {
            Some((origin + dir * best_t, best_face))
        } else {
            None
        }
    }
}

fn ray_triangle(origin: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<f32> {
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-6 {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = origin - v0;
    let u = s.dot(p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv_det;
    (t > 0.01).then_some(t)
}
