//! Independent pure-Rust 3D engine for FORGE.
//!
//! Features beginner-friendly primitives (Cube, Sphere, Cylinder, Cone, Torus, Plane),
//! Wavefront `.obj` import, an orbit camera, ground reference grid, wireframe mode,
//! and a Z-buffered Blinn-Phong rasterizer outputting into FORGE's 256x256 [`TileGrid`].

pub mod gltf;
pub mod mesh;
pub mod rig_sim;

use forge_color::ColorRgba8;
use forge_core::{CanvasSize, EntityId, TileCoord};
use forge_raster::TileGrid;
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

pub use gltf::import_glb_bytes;
pub use mesh::{EditableMesh, Modifier3D, SculptMode};
pub use rig_sim::{Bone3D, Material3D, Particle3D, ParticleSystem3D};

/// 3D viewport interaction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum InteractionMode3D {
    #[default]
    Object,
    Edit,
    Sculpt,
}

impl InteractionMode3D {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Object => "Object",
            Self::Edit => "Edit",
            Self::Sculpt => "Sculpt",
        }
    }
}

/// Keyframe pose for animating a 3D object's transform over timeline frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe3D {
    pub frame: u32,
    pub position: Vec3,
    pub rotation_deg: Vec3,
    pub scale: Vec3,
}

/// Built-in beginner-friendly 3D starter primitives or imported custom meshes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MeshPrimitive {
    Cube,
    Sphere,
    Cylinder,
    Cone,
    Torus,
    Plane,
    Custom { triangles: Vec<[Vec3; 3]> },
}

impl MeshPrimitive {
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Cube => "Cube",
            Self::Sphere => "Sphere",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Cone",
            Self::Torus => "Torus",
            Self::Plane => "Plane",
            Self::Custom { .. } => "Custom Mesh",
        }
    }

    pub const STARTERS: [Self; 6] = [
        Self::Cube,
        Self::Sphere,
        Self::Cylinder,
        Self::Cone,
        Self::Torus,
        Self::Plane,
    ];
}

/// A 3D object inside a [`Scene3D`] layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneObject3D {
    pub id: EntityId,
    pub name: String,
    pub primitive: MeshPrimitive,
    #[serde(default)]
    pub mesh: Option<EditableMesh>,
    #[serde(default)]
    pub modifiers: Vec<Modifier3D>,
    #[serde(default)]
    pub keyframes: Vec<Keyframe3D>,
    #[serde(default)]
    pub material: Material3D,
    #[serde(default)]
    pub bones: Vec<Bone3D>,
    pub position: Vec3,
    pub rotation_deg: Vec3,
    pub scale: Vec3,
    pub color: ColorRgba8,
    pub visible: bool,
}

impl SceneObject3D {
    #[must_use]
    pub fn new(name: impl Into<String>, primitive: MeshPrimitive, color: ColorRgba8) -> Self {
        let tris = primitive_triangles(&primitive);
        let mesh = Some(EditableMesh::from_triangles(&tris));
        Self {
            id: EntityId::new(),
            name: name.into(),
            primitive,
            mesh,
            modifiers: Vec::new(),
            keyframes: Vec::new(),
            material: Material3D::default(),
            bones: Vec::new(),
            position: Vec3::ZERO,
            rotation_deg: Vec3::new(20.0, 35.0, 0.0),
            scale: Vec3::ONE,
            color,
            visible: true,
        }
    }

    /// Ensure an [`EditableMesh`] is materialized for Edit/Sculpt operations.
    pub fn ensure_mesh_mut(&mut self) -> &mut EditableMesh {
        if self.mesh.is_none() {
            let tris = primitive_triangles(&self.primitive);
            self.mesh = Some(EditableMesh::from_triangles(&tris));
        }
        self.mesh.as_mut().expect("mesh initialized")
    }

    /// Record or update a keyframe at `frame`.
    pub fn insert_keyframe(&mut self, frame: u32) {
        let kf = Keyframe3D {
            frame,
            position: self.position,
            rotation_deg: self.rotation_deg,
            scale: self.scale,
        };
        if let Some(existing) = self.keyframes.iter_mut().find(|k| k.frame == frame) {
            *existing = kf;
        } else {
            self.keyframes.push(kf);
            self.keyframes.sort_by_key(|k| k.frame);
        }
    }

    /// Evaluate interpolated transform at `frame` if keyframes exist.
    pub fn apply_keyframes_at(&mut self, frame: u32) {
        if self.keyframes.is_empty() {
            return;
        }
        if frame <= self.keyframes[0].frame {
            let k = self.keyframes[0];
            self.position = k.position;
            self.rotation_deg = k.rotation_deg;
            self.scale = k.scale;
            return;
        }
        for win in self.keyframes.windows(2) {
            let a = win[0];
            let b = win[1];
            if frame <= b.frame && b.frame > a.frame {
                let t = (frame - a.frame) as f32 / (b.frame - a.frame) as f32;
                self.position = a.position.lerp(b.position, t);
                self.rotation_deg = a.rotation_deg.lerp(b.rotation_deg, t);
                self.scale = a.scale.lerp(b.scale, t);
                return;
            }
        }
        if let Some(last) = self.keyframes.last() {
            self.position = last.position;
            self.rotation_deg = last.rotation_deg;
            self.scale = last.scale;
        }
    }

    #[must_use]
    pub fn model_matrix(&self) -> Mat4 {
        let rx = self.rotation_deg.x.to_radians();
        let ry = self.rotation_deg.y.to_radians();
        let rz = self.rotation_deg.z.to_radians();
        Mat4::from_translation(self.position)
            * Mat4::from_euler(glam::EulerRot::YXZ, ry, rx, rz)
            * Mat4::from_scale(self.scale)
    }
}

/// Intuitive orbit camera for 3D scene layers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera3D {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov_deg: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            yaw_deg: 35.0,
            pitch_deg: 22.0,
            distance: 4.5,
            target: Vec3::ZERO,
            fov_deg: 45.0,
        }
    }
}

impl Camera3D {
    #[must_use]
    pub fn eye_position(&self) -> Vec3 {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.clamp(-85.0, 85.0).to_radians();
        let dist = self.distance.max(0.5);
        self.target
            + Vec3::new(
                dist * pitch.cos() * yaw.sin(),
                dist * pitch.sin(),
                dist * pitch.cos() * yaw.cos(),
            )
    }

    #[must_use]
    pub fn view_matrix(&self) -> Mat4 {
        look_at_rh(self.eye_position(), self.target, Vec3::Y)
    }
}

/// Self-contained 3D scene stored inside a `LayerContent::Scene3D`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene3D {
    pub objects: Vec<SceneObject3D>,
    #[serde(default)]
    pub selected_index: usize,
    pub camera: Camera3D,
    pub light_dir: Vec3,
    #[serde(default = "default_true")]
    pub show_grid: bool,
    #[serde(default)]
    pub wireframe: bool,
    #[serde(default)]
    pub mode: InteractionMode3D,
    #[serde(default)]
    pub sculpt_mode: SculptMode,
    #[serde(default = "default_sculpt_radius")]
    pub sculpt_radius: f32,
    #[serde(default = "default_sculpt_strength")]
    pub sculpt_strength: f32,
    #[serde(default)]
    pub particles: ParticleSystem3D,
}

const fn default_true() -> bool {
    true
}

const fn default_sculpt_radius() -> f32 {
    0.45
}

const fn default_sculpt_strength() -> f32 {
    0.08
}

impl Default for Scene3D {
    fn default() -> Self {
        Self {
            objects: vec![SceneObject3D::new(
                "Starter Cube",
                MeshPrimitive::Cube,
                ColorRgba8::new(45, 156, 219, 255),
            )],
            selected_index: 0,
            camera: Camera3D::default(),
            light_dir: Vec3::new(0.5, 0.85, 0.6).normalize(),
            show_grid: true,
            wireframe: false,
            mode: InteractionMode3D::Object,
            sculpt_mode: SculptMode::Inflate,
            sculpt_radius: default_sculpt_radius(),
            sculpt_strength: default_sculpt_strength(),
            particles: ParticleSystem3D::default(),
        }
    }
}

impl Scene3D {
    /// Apply any keyframed 3D object transforms for `frame`.
    pub fn apply_keyframes_at_frame(&mut self, frame: u32) {
        for obj in &mut self.objects {
            obj.apply_keyframes_at(frame);
        }
    }

    /// Raycast from normalized canvas coordinates `(nx, ny)` in `0..1` and sculpt the selected object.
    pub fn sculpt_at_normalized(&mut self, nx: f32, ny: f32, canvas: CanvasSize) -> bool {
        if self.objects.is_empty() {
            return false;
        }
        let sel = self.selected_index.min(self.objects.len() - 1);
        let aspect = (canvas.width as f32) / (canvas.height.max(1) as f32);
        let proj = perspective_rh(self.camera.fov_deg.to_radians(), aspect, 0.1, 100.0);
        let view = self.camera.view_matrix();
        let inv_vp = (proj * view).inverse();

        let ndc_x = nx * 2.0 - 1.0;
        let ndc_y = 1.0 - ny * 2.0;
        let near_w = inv_vp * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
        let far_w = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        let p0 = near_w.truncate() / near_w.w;
        let p1 = far_w.truncate() / far_w.w;
        let ray_dir_w = (p1 - p0).normalize_or(Vec3::Z);

        let sculpt_mode = self.sculpt_mode;
        let sculpt_radius = self.sculpt_radius;
        let sculpt_strength = self.sculpt_strength;

        let obj = &mut self.objects[sel];
        let inv_model = obj.model_matrix().inverse();
        let local_origin = inv_model.transform_point3(p0);
        let local_dir = inv_model.transform_vector3(ray_dir_w).normalize_or(Vec3::Z);

        let mesh = obj.ensure_mesh_mut();
        if let Some((hit_local, _)) = mesh.raycast(local_origin, local_dir) {
            mesh.sculpt(hit_local, sculpt_radius, sculpt_strength, sculpt_mode);
            return true;
        }
        false
    }
}

/// Render a [`Scene3D`] into a sparse 256x256 [`TileGrid`] with Z-buffering and Blinn-Phong shading.
#[must_use]
pub fn render_scene3d_to_grid(scene: &Scene3D, canvas: CanvasSize) -> TileGrid {
    let w = canvas.width as usize;
    let h = canvas.height as usize;
    let mut grid = TileGrid::new();
    let mut depth_buf = vec![f32::INFINITY; w * h];

    let aspect = (w as f32) / (h.max(1) as f32);
    let proj = perspective_rh(scene.camera.fov_deg.to_radians(), aspect, 0.1, 100.0);
    let eye = scene.camera.eye_position();
    let view = look_at_rh(eye, scene.camera.target, Vec3::Y);
    let vp = proj * view;
    let light = scene.light_dir.normalize_or(Vec3::Y);

    if scene.show_grid {
        draw_ground_grid(&mut grid, &mut depth_buf, vp, canvas);
    }

    for obj in &scene.objects {
        if !obj.visible {
            continue;
        }
        let model = obj.model_matrix();
        let mvp = vp * model;
        let tris = match &obj.mesh {
            Some(mesh) => mesh.to_triangles_with_modifiers(&obj.modifiers),
            None => primitive_triangles(&obj.primitive),
        };

        for [mut a, mut b, mut c] in tris {
            for bone in &obj.bones {
                a = bone.deform_vertex(a);
                b = bone.deform_vertex(b);
                c = bone.deform_vertex(c);
            }
            let ca = mvp * Vec4::from((a, 1.0));
            let cb = mvp * Vec4::from((b, 1.0));
            let cc = mvp * Vec4::from((c, 1.0));
            if ca.w <= 0.01 || cb.w <= 0.01 || cc.w <= 0.01 {
                continue;
            }

            let ndc_a = ca.truncate() / ca.w;
            let ndc_b = cb.truncate() / cb.w;
            let ndc_c = cc.truncate() / cc.w;

            let sa = Vec2::new(
                (ndc_a.x + 1.0) * 0.5 * w as f32,
                (1.0 - ndc_a.y) * 0.5 * h as f32,
            );
            let sb = Vec2::new(
                (ndc_b.x + 1.0) * 0.5 * w as f32,
                (1.0 - ndc_b.y) * 0.5 * h as f32,
            );
            let sc = Vec2::new(
                (ndc_c.x + 1.0) * 0.5 * w as f32,
                (1.0 - ndc_c.y) * 0.5 * h as f32,
            );

            if scene.wireframe {
                let wire_color = obj.color;
                draw_line_3d(
                    &mut grid,
                    &mut depth_buf,
                    sa,
                    ndc_a.z,
                    sb,
                    ndc_b.z,
                    canvas,
                    wire_color,
                );
                draw_line_3d(
                    &mut grid,
                    &mut depth_buf,
                    sb,
                    ndc_b.z,
                    sc,
                    ndc_c.z,
                    canvas,
                    wire_color,
                );
                draw_line_3d(
                    &mut grid,
                    &mut depth_buf,
                    sc,
                    ndc_c.z,
                    sa,
                    ndc_a.z,
                    canvas,
                    wire_color,
                );
                continue;
            }

            let area = edge_fn(sa, sb, sc);
            if area >= 0.0 {
                continue;
            }

            // World-space PBR shading (metallic, roughness, Schlick Fresnel, emission)
            let wa = model.transform_point3(a);
            let wb = model.transform_point3(b);
            let wc = model.transform_point3(c);
            let normal = (wb - wa).cross(wc - wa).normalize_or(Vec3::Y);
            let center_w = (wa + wb + wc) / 3.0;
            let view_dir = (eye - center_w).normalize_or(Vec3::Z);
            let half_vec = (light + view_dir).normalize_or(Vec3::Y);

            let n_dot_l = normal.dot(light).max(0.0);
            let n_dot_h = normal.dot(half_vec).max(0.0);
            let n_dot_v = normal.dot(view_dir).max(0.0);
            let rough = obj.material.roughness.clamp(0.05, 1.0);
            let metal = obj.material.metallic.clamp(0.0, 1.0);
            let shininess = ((1.0 - rough) * 96.0).max(4.0);
            let fresnel = 0.04 + (1.0 - 0.04) * (1.0 - n_dot_v).powi(5);
            let spec = n_dot_h.powf(shininess) * (0.2 + 0.8 * fresnel) * (1.0 - rough * 0.65);

            let base_r = f32::from(obj.color.r) / 255.0;
            let base_g = f32::from(obj.color.g) / 255.0;
            let base_b = f32::from(obj.color.b) / 255.0;
            let diffuse_factor = (0.20 + 0.80 * n_dot_l) * (1.0 - metal * 0.6);
            let emit = obj.material.emission.clamp(0.0, 1.0);

            let spec_r = (1.0 - metal) + metal * base_r;
            let spec_g = (1.0 - metal) + metal * base_g;
            let spec_b = (1.0 - metal) + metal * base_b;

            let shaded = if obj.material.toon_shading {
                if n_dot_v < 0.22 {
                    // Crisp anime silhouette ink outline
                    ColorRgba8::new(18, 18, 24, obj.color.a)
                } else {
                    let cel_band = if n_dot_l > 0.65 {
                        1.05
                    } else if n_dot_l > 0.25 {
                        0.72
                    } else {
                        0.40
                    };
                    let cel_spec = if spec > 0.35 { 0.35 } else { 0.0 };
                    ColorRgba8::new(
                        ((base_r * (cel_band + emit) + cel_spec) * 255.0)
                            .clamp(0.0, 255.0)
                            .round() as u8,
                        ((base_g * (cel_band + emit) + cel_spec) * 255.0)
                            .clamp(0.0, 255.0)
                            .round() as u8,
                        ((base_b * (cel_band + emit) + cel_spec) * 255.0)
                            .clamp(0.0, 255.0)
                            .round() as u8,
                        obj.color.a,
                    )
                }
            } else {
                ColorRgba8::new(
                    ((base_r * (diffuse_factor + emit) + spec * spec_r) * 255.0)
                        .clamp(0.0, 255.0)
                        .round() as u8,
                    ((base_g * (diffuse_factor + emit) + spec * spec_g) * 255.0)
                        .clamp(0.0, 255.0)
                        .round() as u8,
                    ((base_b * (diffuse_factor + emit) + spec * spec_b) * 255.0)
                        .clamp(0.0, 255.0)
                        .round() as u8,
                    obj.color.a,
                )
            };

            let min_x = sa.x.min(sb.x).min(sc.x).floor().max(0.0) as u32;
            let min_y = sa.y.min(sb.y).min(sc.y).floor().max(0.0) as u32;
            let max_x = (sa.x.max(sb.x).max(sc.x).ceil() as u32 + 1).min(canvas.width);
            let max_y = (sa.y.max(sb.y).max(sc.y).ceil() as u32 + 1).min(canvas.height);

            let inv_area = 1.0 / area;
            for py in min_y..max_y {
                for px in min_x..max_x {
                    let p = Vec2::new(px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = edge_fn(sb, sc, p);
                    let w1 = edge_fn(sc, sa, p);
                    let w2 = edge_fn(sa, sb, p);
                    if w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0 {
                        let b0 = w0 * inv_area;
                        let b1 = w1 * inv_area;
                        let b2 = w2 * inv_area;
                        let z = b0 * ndc_a.z + b1 * ndc_b.z + b2 * ndc_c.z;
                        let d_idx = (py as usize) * w + (px as usize);
                        if z < depth_buf[d_idx] {
                            depth_buf[d_idx] = z;
                            let coord = TileCoord::from_pixel(px, py);
                            let (ox, oy) = coord.pixel_origin();
                            let tile = grid.get_or_alloc_tile_mut(coord);
                            tile.set_pixel(px - ox, py - oy, shaded);
                        }
                    }
                }
            }
        }
    }

    if scene.particles.enabled {
        draw_particles(&mut grid, &mut depth_buf, vp, &scene.particles, canvas);
    }

    grid
}

fn draw_particles(
    grid: &mut TileGrid,
    depth_buf: &mut [f32],
    vp: Mat4,
    sys: &ParticleSystem3D,
    canvas: CanvasSize,
) {
    let w = canvas.width as usize;
    for p in &sys.particles {
        let cp = vp * Vec4::from((p.pos, 1.0));
        if cp.w <= 0.05 {
            continue;
        }
        let ndc = cp.truncate() / cp.w;
        let sx = ((ndc.x + 1.0) * 0.5 * w as f32).round() as i32;
        let sy = ((1.0 - ndc.y) * 0.5 * canvas.height as f32).round() as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let px = sx + dx;
                let py = sy + dy;
                if px < 0 || py < 0 || px >= canvas.width as i32 || py >= canvas.height as i32 {
                    continue;
                }
                let ux = px as u32;
                let uy = py as u32;
                let d_idx = (uy as usize) * w + (ux as usize);
                if ndc.z < depth_buf[d_idx] {
                    depth_buf[d_idx] = ndc.z;
                    let coord = TileCoord::from_pixel(ux, uy);
                    let (ox, oy) = coord.pixel_origin();
                    grid.get_or_alloc_tile_mut(coord)
                        .set_pixel(ux - ox, uy - oy, sys.color);
                }
            }
        }
    }
}

fn draw_ground_grid(grid: &mut TileGrid, depth_buf: &mut [f32], vp: Mat4, canvas: CanvasSize) {
    let y = -0.85;
    let extent = 4;
    let grid_color = ColorRgba8::new(115, 122, 138, 160);
    let axis_x = ColorRgba8::new(220, 90, 90, 200);
    let axis_z = ColorRgba8::new(90, 140, 230, 200);

    for i in -extent..=extent {
        let f = i as f32;
        let c_z = if i == 0 { axis_z } else { grid_color };
        let c_x = if i == 0 { axis_x } else { grid_color };
        project_and_draw_line(
            grid,
            depth_buf,
            vp,
            Vec3::new(f, y, -extent as f32),
            Vec3::new(f, y, extent as f32),
            canvas,
            c_z,
        );
        project_and_draw_line(
            grid,
            depth_buf,
            vp,
            Vec3::new(-extent as f32, y, f),
            Vec3::new(extent as f32, y, f),
            canvas,
            c_x,
        );
    }
}

fn project_and_draw_line(
    grid: &mut TileGrid,
    depth_buf: &mut [f32],
    vp: Mat4,
    a: Vec3,
    b: Vec3,
    canvas: CanvasSize,
    color: ColorRgba8,
) {
    let ca = vp * Vec4::from((a, 1.0));
    let cb = vp * Vec4::from((b, 1.0));
    if ca.w <= 0.05 || cb.w <= 0.05 {
        return;
    }
    let ndc_a = ca.truncate() / ca.w;
    let ndc_b = cb.truncate() / cb.w;
    let w = canvas.width as f32;
    let h = canvas.height as f32;
    let sa = Vec2::new((ndc_a.x + 1.0) * 0.5 * w, (1.0 - ndc_a.y) * 0.5 * h);
    let sb = Vec2::new((ndc_b.x + 1.0) * 0.5 * w, (1.0 - ndc_b.y) * 0.5 * h);
    draw_line_3d(grid, depth_buf, sa, ndc_a.z, sb, ndc_b.z, canvas, color);
}

#[allow(clippy::too_many_arguments)]
fn draw_line_3d(
    grid: &mut TileGrid,
    depth_buf: &mut [f32],
    a: Vec2,
    za: f32,
    b: Vec2,
    zb: f32,
    canvas: CanvasSize,
    color: ColorRgba8,
) {
    let steps = (b - a).length().ceil().clamp(1.0, 2000.0) as u32;
    let w = canvas.width as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = a + (b - a) * t;
        let px = p.x.round() as i32;
        let py = p.y.round() as i32;
        if px < 0 || py < 0 || px >= canvas.width as i32 || py >= canvas.height as i32 {
            continue;
        }
        let ux = px as u32;
        let uy = py as u32;
        let z = za + (zb - za) * t;
        let d_idx = (uy as usize) * w + (ux as usize);
        if z < depth_buf[d_idx] {
            depth_buf[d_idx] = z;
            let coord = TileCoord::from_pixel(ux, uy);
            let (ox, oy) = coord.pixel_origin();
            let tile = grid.get_or_alloc_tile_mut(coord);
            tile.set_pixel(ux - ox, uy - oy, color);
        }
    }
}

fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let nf = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, (far + near) * nf, -1.0),
        Vec4::new(0.0, 0.0, 2.0 * far * near * nf, 0.0),
    )
}

fn edge_fn(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x)
}

fn primitive_triangles(kind: &MeshPrimitive) -> Vec<[Vec3; 3]> {
    match kind {
        MeshPrimitive::Cube => cube_triangles(),
        MeshPrimitive::Plane => vec![
            [
                Vec3::new(-1.0, 0.0, -1.0),
                Vec3::new(-1.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, 1.0),
            ],
            [
                Vec3::new(-1.0, 0.0, -1.0),
                Vec3::new(1.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, -1.0),
            ],
        ],
        MeshPrimitive::Sphere => uv_sphere_triangles(20, 12),
        MeshPrimitive::Cylinder => cylinder_triangles(20),
        MeshPrimitive::Cone => cone_triangles(20),
        MeshPrimitive::Torus => torus_triangles(20, 12, 0.72, 0.28),
        MeshPrimitive::Custom { triangles } => triangles.clone(),
    }
}

/// Parse a Wavefront `.obj` string into a normalized [`MeshPrimitive::Custom`].
#[must_use]
pub fn import_obj_str(obj_text: &str) -> Option<MeshPrimitive> {
    let mut verts: Vec<Vec3> = Vec::new();
    let mut triangles: Vec<[Vec3; 3]> = Vec::new();

    for line in obj_text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("v ") {
            let nums: Vec<f32> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if nums.len() >= 3 {
                verts.push(Vec3::new(nums[0], nums[1], nums[2]));
            }
        } else if let Some(rest) = line.strip_prefix("f ") {
            let indices: Vec<usize> = rest
                .split_whitespace()
                .filter_map(|tok| tok.split('/').next()?.parse::<usize>().ok())
                .filter(|&idx| idx >= 1 && idx <= verts.len())
                .map(|idx| idx - 1)
                .collect();
            for i in 1..indices.len().saturating_sub(1) {
                triangles.push([verts[indices[0]], verts[indices[i]], verts[indices[i + 1]]]);
            }
        }
    }

    if triangles.is_empty() {
        return None;
    }

    let mut min_v = Vec3::splat(f32::INFINITY);
    let mut max_v = Vec3::splat(f32::NEG_INFINITY);
    for tri in &triangles {
        for v in tri {
            min_v = min_v.min(*v);
            max_v = max_v.max(*v);
        }
    }
    let center = (min_v + max_v) * 0.5;
    let extent = (max_v - min_v).max_element().max(1e-4);
    let scale = 1.6 / extent;
    for tri in &mut triangles {
        for v in tri {
            *v = (*v - center) * scale;
        }
    }

    Some(MeshPrimitive::Custom { triangles })
}

fn cube_triangles() -> Vec<[Vec3; 3]> {
    let h = 0.75;
    let faces = [
        [
            Vec3::new(-h, -h, h),
            Vec3::new(h, -h, h),
            Vec3::new(h, h, h),
            Vec3::new(-h, h, h),
        ],
        [
            Vec3::new(h, -h, -h),
            Vec3::new(-h, -h, -h),
            Vec3::new(-h, h, -h),
            Vec3::new(h, h, -h),
        ],
        [
            Vec3::new(h, -h, h),
            Vec3::new(h, -h, -h),
            Vec3::new(h, h, -h),
            Vec3::new(h, h, h),
        ],
        [
            Vec3::new(-h, -h, -h),
            Vec3::new(-h, -h, h),
            Vec3::new(-h, h, h),
            Vec3::new(-h, h, -h),
        ],
        [
            Vec3::new(-h, h, h),
            Vec3::new(h, h, h),
            Vec3::new(h, h, -h),
            Vec3::new(-h, h, -h),
        ],
        [
            Vec3::new(-h, -h, -h),
            Vec3::new(h, -h, -h),
            Vec3::new(h, -h, h),
            Vec3::new(-h, -h, h),
        ],
    ];
    let mut tris = Vec::with_capacity(12);
    for [v0, v1, v2, v3] in faces {
        tris.push([v0, v1, v2]);
        tris.push([v0, v2, v3]);
    }
    tris
}

fn uv_sphere_triangles(slices: usize, stacks: usize) -> Vec<[Vec3; 3]> {
    let mut tris = Vec::new();
    let r = 0.85;
    let pt = |i: usize, j: usize| -> Vec3 {
        let phi = std::f32::consts::PI * (j as f32 / stacks as f32);
        let theta = 2.0 * std::f32::consts::PI * (i as f32 / slices as f32);
        Vec3::new(
            r * phi.sin() * theta.cos(),
            r * phi.cos(),
            r * phi.sin() * theta.sin(),
        )
    };
    for j in 0..stacks {
        for i in 0..slices {
            let p00 = pt(i, j);
            let p10 = pt(i + 1, j);
            let p01 = pt(i, j + 1);
            let p11 = pt(i + 1, j + 1);
            if j > 0 {
                tris.push([p00, p10, p11]);
            }
            if j + 1 < stacks {
                tris.push([p00, p11, p01]);
            }
        }
    }
    tris
}

fn cylinder_triangles(segs: usize) -> Vec<[Vec3; 3]> {
    let mut tris = Vec::new();
    let r = 0.7;
    let h = 0.8;
    let top_c = Vec3::new(0.0, h, 0.0);
    let bot_c = Vec3::new(0.0, -h, 0.0);
    for i in 0..segs {
        let a0 = 2.0 * std::f32::consts::PI * (i as f32 / segs as f32);
        let a1 = 2.0 * std::f32::consts::PI * ((i + 1) as f32 / segs as f32);
        let t0 = Vec3::new(r * a0.cos(), h, r * a0.sin());
        let t1 = Vec3::new(r * a1.cos(), h, r * a1.sin());
        let b0 = Vec3::new(r * a0.cos(), -h, r * a0.sin());
        let b1 = Vec3::new(r * a1.cos(), -h, r * a1.sin());
        tris.push([b0, b1, t1]);
        tris.push([b0, t1, t0]);
        tris.push([top_c, t1, t0]);
        tris.push([bot_c, b0, b1]);
    }
    tris
}

fn cone_triangles(segs: usize) -> Vec<[Vec3; 3]> {
    let mut tris = Vec::new();
    let r = 0.78;
    let h = 0.85;
    let apex = Vec3::new(0.0, h, 0.0);
    let bot_c = Vec3::new(0.0, -h, 0.0);
    for i in 0..segs {
        let a0 = 2.0 * std::f32::consts::PI * (i as f32 / segs as f32);
        let a1 = 2.0 * std::f32::consts::PI * ((i + 1) as f32 / segs as f32);
        let b0 = Vec3::new(r * a0.cos(), -h, r * a0.sin());
        let b1 = Vec3::new(r * a1.cos(), -h, r * a1.sin());
        tris.push([b0, b1, apex]);
        tris.push([bot_c, b0, b1]);
    }
    tris
}

fn torus_triangles(
    major_segs: usize,
    minor_segs: usize,
    major_r: f32,
    minor_r: f32,
) -> Vec<[Vec3; 3]> {
    let mut tris = Vec::new();
    let pt = |i: usize, j: usize| -> Vec3 {
        let u = 2.0 * std::f32::consts::PI * (i as f32 / major_segs as f32);
        let v = 2.0 * std::f32::consts::PI * (j as f32 / minor_segs as f32);
        let ring = major_r + minor_r * v.cos();
        Vec3::new(ring * u.cos(), minor_r * v.sin(), ring * u.sin())
    };
    for i in 0..major_segs {
        for j in 0..minor_segs {
            let p00 = pt(i, j);
            let p10 = pt(i + 1, j);
            let p01 = pt(i, j + 1);
            let p11 = pt(i + 1, j + 1);
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }
    tris
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene3d_renders_non_empty_tiles() {
        let scene = Scene3D::default();
        let canvas = CanvasSize::new(512, 512).unwrap();
        let grid = render_scene3d_to_grid(&scene, canvas);
        assert!(grid.allocated_tile_count() > 0);
    }

    #[test]
    fn obj_importer_parses_triangle() {
        let obj = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
        let prim = import_obj_str(obj).unwrap();
        assert_eq!(prim.label(), "Custom Mesh");
    }

    #[test]
    fn edit_mode_subdivide_extrude_and_keyframes() {
        let mut obj = SceneObject3D::new("Cube", MeshPrimitive::Cube, ColorRgba8::WHITE);
        let mesh = obj.ensure_mesh_mut();
        let base_faces = mesh.faces.len();
        mesh.extrude_face(0, 0.5);
        assert_eq!(mesh.faces.len(), base_faces + 6);
        mesh.subdivide_once();
        assert_eq!(mesh.faces.len(), (base_faces + 6) * 4);

        obj.position = Vec3::ZERO;
        obj.insert_keyframe(0);
        obj.position = Vec3::new(10.0, 0.0, 0.0);
        obj.insert_keyframe(10);
        obj.apply_keyframes_at(5);
        assert!((obj.position.x - 5.0).abs() < 1e-4);
    }

    #[test]
    fn bone_deforms_and_particles_step() {
        let bone = Bone3D {
            name: "Top".to_owned(),
            pivot: Vec3::ZERO,
            rotation_deg: Vec3::new(0.0, 90.0, 0.0),
            influence_radius: 2.0,
        };
        let moved = bone.deform_vertex(Vec3::new(1.0, 1.0, 0.0));
        assert!((moved - Vec3::new(1.0, 1.0, 0.0)).length() > 0.1);

        let mut sys = ParticleSystem3D::default();
        sys.enabled = true;
        sys.step(0.016);
        assert!(!sys.particles.is_empty());
    }
}
