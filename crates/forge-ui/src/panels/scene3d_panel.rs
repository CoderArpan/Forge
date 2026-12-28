//! Beginner-friendly 3D scene, object list, lighting, and orbit camera panel (`Scene3DPanel`).

use crate::config::UiCommand;
use egui::RichText;
use forge_3d::{InteractionMode3D, MeshPrimitive, Modifier3D, SculptMode};
use forge_color::ColorRgba8;
use forge_document::Document;

pub fn show_scene3d_panel(ui: &mut egui::Ui, doc: &Document, commands: &mut Vec<UiCommand>) {
    let Some(scene) = doc.active_layer().and_then(|l| l.as_scene3d()) else {
        return;
    };

    ui.separator();
    ui.label(RichText::new("3D Studio").strong().size(14.0));
    ui.horizontal(|ui| {
        for mode in [
            InteractionMode3D::Object,
            InteractionMode3D::Edit,
            InteractionMode3D::Sculpt,
        ] {
            if ui
                .selectable_label(scene.mode == mode, mode.label())
                .clicked()
            {
                commands.push(UiCommand::Set3DMode(mode));
            }
        }
    });
    if scene.mode == InteractionMode3D::Sculpt {
        ui.small("Drag directly on the 3D object on canvas to sculpt!");
    } else {
        ui.small("Add shapes or drop .obj files; drag canvas to orbit.");
    }
    ui.horizontal_wrapped(|ui| {
        for prim in MeshPrimitive::STARTERS {
            if ui.button(format!("+ {}", prim.label())).clicked() {
                commands.push(UiCommand::Add3DPrimitive(prim));
            }
        }
    });

    ui.horizontal(|ui| {
        let mut grid = scene.show_grid;
        let mut wire = scene.wireframe;
        let mut flag_changed = false;
        flag_changed |= ui.checkbox(&mut grid, "Grid").changed();
        flag_changed |= ui.checkbox(&mut wire, "Wireframe").changed();
        if flag_changed {
            commands.push(UiCommand::Update3DSceneFlags {
                show_grid: grid,
                wireframe: wire,
            });
        }
        if ui
            .button("Path Trace (Cycles)")
            .on_hover_text("Run WGSL GPU path-traced render into a new raster layer")
            .clicked()
        {
            commands.push(UiCommand::Render3DPathTraced { samples: 16 });
        }
    });
    if ui
        .button("Path Trace (Cycles 16 spp)")
        .on_hover_text("Render photorealistic shadows and bounces with the WGSL GPU path tracer")
        .clicked()
    {
        commands.push(UiCommand::Render3DPathTraced { samples: 16 });
    }

    ui.add_space(4.0);
    ui.label("Camera Orbit");
    let mut yaw = scene.camera.yaw_deg;
    let mut pitch = scene.camera.pitch_deg;
    let mut dist = scene.camera.distance;
    let mut cam_changed = false;
    cam_changed |= ui
        .add(egui::Slider::new(&mut yaw, -180.0..=180.0).prefix("Yaw: "))
        .changed();
    cam_changed |= ui
        .add(egui::Slider::new(&mut pitch, -80.0..=80.0).prefix("Pitch: "))
        .changed();
    cam_changed |= ui
        .add(egui::Slider::new(&mut dist, 1.5..=12.0).prefix("Dist: "))
        .changed();
    if cam_changed {
        commands.push(UiCommand::Update3DCamera {
            yaw_deg: yaw,
            pitch_deg: pitch,
            distance: dist,
        });
    }

    if !scene.objects.is_empty() {
        ui.add_space(4.0);
        ui.label("Scene Objects");
        let sel = scene.selected_index.min(scene.objects.len() - 1);
        for (i, obj) in scene.objects.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.selectable_label(i == sel, &obj.name).clicked() {
                    commands.push(UiCommand::Select3DObject(i));
                }
                if ui.small_button("Dup").clicked() {
                    commands.push(UiCommand::Duplicate3DObject(i));
                }
                if scene.objects.len() > 1 && ui.small_button("Del").clicked() {
                    commands.push(UiCommand::Delete3DObject(i));
                }
            });
        }

        let obj = &scene.objects[sel];
        ui.add_space(4.0);
        ui.label(RichText::new(format!("Edit: {}", obj.name)).strong());

        if scene.mode == InteractionMode3D::Edit {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Subdivide").clicked() {
                    commands.push(UiCommand::Subdivide3DObject(sel));
                }
                if ui.button("Extrude Face").clicked() {
                    commands.push(UiCommand::Extrude3DFace {
                        index: sel,
                        distance: 0.35,
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                let has_mirror = obj.modifiers.contains(&Modifier3D::MirrorX);
                if ui.selectable_label(has_mirror, "Mirror X").clicked() {
                    commands.push(UiCommand::Toggle3DModifier {
                        index: sel,
                        modifier: Modifier3D::MirrorX,
                    });
                }
                let has_subsurf = obj.modifiers.contains(&Modifier3D::Subdivide);
                if ui.selectable_label(has_subsurf, "Subsurf Mod").clicked() {
                    commands.push(UiCommand::Toggle3DModifier {
                        index: sel,
                        modifier: Modifier3D::Subdivide,
                    });
                }
            });
        } else if scene.mode == InteractionMode3D::Sculpt {
            let mut s_mode = scene.sculpt_mode;
            let mut s_rad = scene.sculpt_radius;
            let mut s_str = scene.sculpt_strength;
            let mut s_changed = false;
            ui.horizontal(|ui| {
                for m in SculptMode::ALL {
                    if ui.selectable_label(s_mode == m, m.label()).clicked() {
                        s_mode = m;
                        s_changed = true;
                    }
                }
            });
            s_changed |= ui
                .add(egui::Slider::new(&mut s_rad, 0.1..=1.5).prefix("Radius: "))
                .changed();
            s_changed |= ui
                .add(egui::Slider::new(&mut s_str, 0.01..=0.35).prefix("Strength: "))
                .changed();
            if s_changed {
                commands.push(UiCommand::Update3DSculpt {
                    mode: s_mode,
                    radius: s_rad,
                    strength: s_str,
                });
            }
        }

        if ui
            .button(format!(
                "Key 3D Pose (Frame {})",
                doc.timeline.current_frame + 1
            ))
            .on_hover_text("Save position, rotation, and scale at current timeline frame")
            .clicked()
        {
            commands.push(UiCommand::Keyframe3DObject(sel));
        }
        let mut rot = obj.rotation_deg;
        let mut pos = obj.position;
        let mut uniform_scale = (obj.scale.x + obj.scale.y + obj.scale.z) / 3.0;
        let mut color = obj.color;
        let mut obj_changed = false;
        obj_changed |= ui
            .add(egui::Slider::new(&mut rot.y, -180.0..=180.0).prefix("Spin Y: "))
            .changed();
        obj_changed |= ui
            .add(egui::Slider::new(&mut rot.x, -180.0..=180.0).prefix("Tilt X: "))
            .changed();
        obj_changed |= ui
            .add(egui::Slider::new(&mut pos.x, -3.5..=3.5).prefix("Move X: "))
            .changed();
        obj_changed |= ui
            .add(egui::Slider::new(&mut pos.y, -3.5..=3.5).prefix("Move Y: "))
            .changed();
        obj_changed |= ui
            .add(egui::Slider::new(&mut pos.z, -3.5..=3.5).prefix("Move Z: "))
            .changed();
        obj_changed |= ui
            .add(egui::Slider::new(&mut uniform_scale, 0.2..=3.0).prefix("Scale: "))
            .changed();
        let mut srgb = [color.r, color.g, color.b];
        if ui.color_edit_button_srgb(&mut srgb).changed() {
            color = ColorRgba8::new(srgb[0], srgb[1], srgb[2], 255);
            obj_changed = true;
        }
        if obj_changed {
            commands.push(UiCommand::Update3DObject {
                index: sel,
                pos: [pos.x, pos.y, pos.z],
                rot_deg: [rot.x, rot.y, rot.z],
                scale: [uniform_scale, uniform_scale, uniform_scale],
                color,
            });
        }

        ui.collapsing("PBR Material", |ui| {
            let mut metal = obj.material.metallic;
            let mut rough = obj.material.roughness;
            let mut emit = obj.material.emission;
            let mut toon = obj.material.toon_shading;
            let mut m_changed = false;
            m_changed |= ui
                .checkbox(&mut toon, "Anime Toon Shader + Ink Outline")
                .changed();
            m_changed |= ui
                .add(egui::Slider::new(&mut metal, 0.0..=1.0).prefix("Metallic: "))
                .changed();
            m_changed |= ui
                .add(egui::Slider::new(&mut rough, 0.05..=1.0).prefix("Roughness: "))
                .changed();
            m_changed |= ui
                .add(egui::Slider::new(&mut emit, 0.0..=1.0).prefix("Glow: "))
                .changed();
            if m_changed {
                commands.push(UiCommand::Update3DMaterial {
                    index: sel,
                    metallic: metal,
                    roughness: rough,
                    emission: emit,
                    toon_shading: toon,
                });
            }
        });

        ui.collapsing("Rigging (Bones)", |ui| {
            if obj.bones.is_empty() {
                if ui.button("+ Add Bend Bone").clicked() {
                    commands.push(UiCommand::Add3DBone(sel));
                }
            } else {
                let mut b_rot = obj.bones[0].rotation_deg;
                let mut b_changed = false;
                b_changed |= ui
                    .add(egui::Slider::new(&mut b_rot.z, -90.0..=90.0).prefix("Bend Z: "))
                    .changed();
                b_changed |= ui
                    .add(egui::Slider::new(&mut b_rot.x, -90.0..=90.0).prefix("Bend X: "))
                    .changed();
                if b_changed {
                    commands.push(UiCommand::Bend3DBone {
                        obj_index: sel,
                        rot_deg: [b_rot.x, b_rot.y, b_rot.z],
                    });
                }
            }
        });

        let mut emit_particles = scene.particles.enabled;
        if ui.checkbox(&mut emit_particles, "3D Particles").changed() {
            commands.push(UiCommand::Toggle3DParticles(emit_particles));
        }
    }
}
