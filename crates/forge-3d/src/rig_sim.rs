//! PBR materials, simple bone rigging/skinning, and 3D particle simulation for FORGE.

use forge_color::ColorRgba8;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

/// Physically-based surface material parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Material3D {
    pub metallic: f32,
    pub roughness: f32,
    pub emission: f32,
    #[serde(default)]
    pub toon_shading: bool,
}

impl Default for Material3D {
    fn default() -> Self {
        Self {
            metallic: 0.1,
            roughness: 0.45,
            emission: 0.0,
            toon_shading: false,
        }
    }
}

/// A deformer bone with a pivot point and Euler bend rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone3D {
    pub name: String,
    pub pivot: Vec3,
    pub rotation_deg: Vec3,
    pub influence_radius: f32,
}

impl Default for Bone3D {
    fn default() -> Self {
        Self {
            name: "Spine Bone".to_owned(),
            pivot: Vec3::new(0.0, -0.3, 0.0),
            rotation_deg: Vec3::ZERO,
            influence_radius: 1.4,
        }
    }
}

impl Bone3D {
    /// Deform a local-space vertex using smooth distance-weighted bone rotation.
    #[must_use]
    pub fn deform_vertex(&self, v: Vec3) -> Vec3 {
        if self.rotation_deg.length_squared() < 1e-4 {
            return v;
        }
        let dist = (v - self.pivot).length();
        let r = self.influence_radius.max(0.1);
        // Affect vertices above/near the pivot smoothly
        let height_factor = ((v.y - self.pivot.y) / r).clamp(0.0, 1.0);
        let weight = (1.0 - (dist / (r * 1.6)).clamp(0.0, 1.0)) * height_factor;
        if weight <= 0.0 {
            return v;
        }
        let rot = Mat4::from_euler(
            glam::EulerRot::YXZ,
            (self.rotation_deg.y * weight).to_radians(),
            (self.rotation_deg.x * weight).to_radians(),
            (self.rotation_deg.z * weight).to_radians(),
        );
        self.pivot + rot.transform_point3(v - self.pivot)
    }
}

/// A single simulated 3D particle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Particle3D {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    pub max_age: f32,
}

/// Lightweight CPU-friendly 3D particle emitter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleSystem3D {
    pub enabled: bool,
    pub origin: Vec3,
    pub gravity: f32,
    pub color: ColorRgba8,
    pub particles: Vec<Particle3D>,
    #[serde(skip)]
    seed: u32,
}

impl Default for ParticleSystem3D {
    fn default() -> Self {
        Self {
            enabled: false,
            origin: Vec3::new(0.0, 0.9, 0.0),
            gravity: -2.4,
            color: ColorRgba8::new(242, 201, 76, 255),
            particles: Vec::new(),
            seed: 1337,
        }
    }
}

impl ParticleSystem3D {
    fn next_rand(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        ((self.seed >> 8) as f32) / ((u32::MAX >> 8) as f32)
    }

    /// Advance particle simulation by `dt` seconds (bounded to 120 particles for low-end CPUs).
    pub fn step(&mut self, dt: f32) {
        if !self.enabled {
            return;
        }
        let dt = dt.clamp(0.001, 0.05);
        for p in &mut self.particles {
            p.vel.y += self.gravity * dt;
            p.pos += p.vel * dt;
            p.age += dt;
        }
        self.particles.retain(|p| p.age < p.max_age);

        if self.particles.len() < 120 {
            for _ in 0..3 {
                let vx = (self.next_rand() - 0.5) * 1.8;
                let vy = 1.2 + self.next_rand() * 1.6;
                let vz = (self.next_rand() - 0.5) * 1.8;
                let max_age = 1.5 + self.next_rand() * 1.0;
                self.particles.push(Particle3D {
                    pos: self.origin,
                    vel: Vec3::new(vx, vy, vz),
                    age: 0.0,
                    max_age,
                });
            }
        }
    }
}
