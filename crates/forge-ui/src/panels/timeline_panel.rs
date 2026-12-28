//! Toon Boom Harmony-style Multi-Layer X-Sheet & Animation Timeline (`TimelinePanel`) for Studio mode.

use crate::config::{UiCommand, UiState};
use crate::theme::{ACCENT_BLUE, KEYFRAME_GOLD};
use egui::{Color32, RichText, Stroke, StrokeKind};
use forge_document::Document;

pub fn show_timeline_panel(
    ui: &mut egui::Ui,
    doc: &Document,
    ui_state: &mut UiState,
    commands: &mut Vec<UiCommand>,
) {
    egui::Panel::bottom("forge_timeline_panel")
        .default_size(155.0)
        .resizable(true)
        .show(ui, |ui| {
            // Transport & export bar
            ui.horizontal_wrapped(|ui| {
                let play_label = if doc.timeline.is_playing {
                    "Pause"
                } else {
                    "Play"
                };
                if ui.button(play_label).clicked() {
                    commands.push(UiCommand::TogglePlayback);
                }

                if ui.button("<").on_hover_text("Previous frame").clicked() {
                    let prev = if doc.timeline.current_frame == 0 {
                        doc.timeline.frame_count.saturating_sub(1)
                    } else {
                        doc.timeline.current_frame - 1
                    };
                    commands.push(UiCommand::SetCurrentFrame(prev));
                }

                ui.label(
                    RichText::new(format!(
                        "Frame {}/{}",
                        doc.timeline.current_frame + 1,
                        doc.timeline.frame_count
                    ))
                    .strong(),
                );

                if ui.button(">").on_hover_text("Next frame").clicked() {
                    let next = (doc.timeline.current_frame + 1) % doc.timeline.frame_count.max(1);
                    commands.push(UiCommand::SetCurrentFrame(next));
                }

                let mut fc = doc.timeline.frame_count as i32;
                if ui
                    .add(egui::Slider::new(&mut fc, 1..=120).show_value(false))
                    .changed()
                {
                    commands.push(UiCommand::SetFrameCount(fc.max(1) as u32));
                }

                ui.separator();
                let mut fps = doc.timeline.fps;
                if ui
                    .add(
                        egui::DragValue::new(&mut fps)
                            .range(1.0..=60.0)
                            .prefix("FPS: "),
                    )
                    .changed()
                {
                    commands.push(UiCommand::SetFps(fps));
                }

                if ui.button("-F").on_hover_text("Remove last frame").clicked() {
                    commands.push(UiCommand::SetFrameCount(
                        doc.timeline.frame_count.saturating_sub(1).max(1),
                    ));
                }
                if ui.button("+F").on_hover_text("Add frame").clicked() {
                    commands.push(UiCommand::SetFrameCount(doc.timeline.frame_count + 1));
                }

                let mut onion = doc.timeline.onion_skin_enabled;
                if ui
                    .checkbox(&mut onion, "Onion Skin")
                    .on_hover_text(
                        "Show previous frame (blue) & next frame (green) as ghost reference",
                    )
                    .changed()
                {
                    commands.push(UiCommand::ToggleOnionSkin);
                }

                let pin_label = match doc.timeline.pinned_ref_frame {
                    Some(pin) => format!("Ref: F{}", pin + 1),
                    None => format!("Pin F{}", doc.timeline.current_frame + 1),
                };
                if ui
                    .selectable_label(doc.timeline.pinned_ref_frame.is_some(), pin_label)
                    .on_hover_text(
                        "Pin/unpin a reference frame (amber ghost) visible across all frames",
                    )
                    .clicked()
                {
                    commands.push(UiCommand::TogglePinRefFrame);
                }

                if ui.button("Export GIF").clicked() {
                    commands.push(UiCommand::ExportGif);
                }
                if ui.button("Export PNG Seq").clicked() {
                    commands.push(UiCommand::ExportPngSequence);
                }
            });

            // 2D Layer Motion Tween bar
            ui.horizontal_wrapped(|ui| {
                if ui_state.tween_scale <= 0.0 {
                    ui_state.tween_scale = 1.0;
                }
                ui.small("Motion Tween:");
                ui.add(
                    egui::DragValue::new(&mut ui_state.tween_offset_x)
                        .speed(2.0)
                        .prefix("X: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.tween_offset_y)
                        .speed(2.0)
                        .prefix("Y: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.tween_scale)
                        .speed(0.02)
                        .range(0.1..=4.0)
                        .prefix("Scale: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.tween_rot_deg)
                        .speed(1.0)
                        .prefix("Rot: "),
                );
                if ui
                    .button("+ Keyframe")
                    .on_hover_text("Keyframe active layer position/scale/rotation at current frame")
                    .clicked()
                {
                    commands.push(UiCommand::SetLayerKeyframe {
                        offset_x: ui_state.tween_offset_x,
                        offset_y: ui_state.tween_offset_y,
                        scale: ui_state.tween_scale,
                        rotation_deg: ui_state.tween_rot_deg,
                    });
                }

                ui.separator();
                if ui_state.cam_zoom <= 0.0 {
                    ui_state.cam_zoom = 1.0;
                }
                ui.small("Cam:");
                ui.add(
                    egui::DragValue::new(&mut ui_state.cam_pan_x)
                        .speed(2.0)
                        .prefix("PX: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.cam_pan_y)
                        .speed(2.0)
                        .prefix("PY: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.cam_zoom)
                        .speed(0.02)
                        .range(0.2..=4.0)
                        .prefix("Z: "),
                );
                ui.add(
                    egui::DragValue::new(&mut ui_state.cam_shake)
                        .speed(0.5)
                        .range(0.0..=32.0)
                        .prefix("Shake: "),
                );
                if ui
                    .button("+ Cam KF")
                    .on_hover_text("Keyframe 2D camera pan/zoom/shake at current frame")
                    .clicked()
                {
                    commands.push(UiCommand::SetCamera2DKeyframe {
                        pan_x: ui_state.cam_pan_x,
                        pan_y: ui_state.cam_pan_y,
                        zoom: ui_state.cam_zoom,
                        shake: ui_state.cam_shake,
                    });
                }
                let has_beat = doc
                    .timeline
                    .beat_markers
                    .contains(&doc.timeline.current_frame);
                if ui
                    .selectable_label(has_beat, "Beat")
                    .on_hover_text("Toggle audio/beat marker on current frame")
                    .clicked()
                {
                    commands.push(UiCommand::ToggleBeatMarker);
                }
            });

            ui.separator();

            // Multi-layer X-Sheet grid (Toon Boom Harmony style)
            egui::ScrollArea::both().show(ui, |ui| {
                for layer in doc.layers.iter().rev() {
                    let is_active_layer = doc.active_layer_id == Some(layer.id);
                    ui.horizontal(|ui| {
                        ui.allocate_ui(egui::vec2(115.0, 20.0), |ui| {
                            if ui.selectable_label(is_active_layer, &layer.name).clicked() {
                                commands.push(UiCommand::SelectLayer(layer.id));
                            }
                        });

                        for f in 0..doc.timeline.frame_count {
                            let is_curr = doc.timeline.current_frame == f;
                            let has_cel = layer.as_animation().is_some_and(|t| t.has_content_at(f));
                            let has_kf = layer.keyframes.iter().any(|k| k.frame == f);
                            let has_beat = doc.timeline.beat_markers.contains(&f);

                            let (cell_rect, resp) = ui
                                .allocate_exact_size(egui::vec2(22.0, 18.0), egui::Sense::click());
                            let bg = if is_curr {
                                Color32::from_rgb(50, 72, 112)
                            } else if has_cel {
                                ACCENT_BLUE
                            } else if has_beat {
                                Color32::from_rgb(34, 84, 72)
                            } else {
                                Color32::from_rgb(32, 35, 44)
                            };
                            ui.painter().rect_filled(cell_rect, 2.0, bg);
                            ui.painter().rect_stroke(
                                cell_rect,
                                2.0,
                                Stroke::new(
                                    if is_curr { 1.5 } else { 0.8 },
                                    if is_curr {
                                        Color32::WHITE
                                    } else {
                                        Color32::from_rgb(54, 58, 70)
                                    },
                                ),
                                StrokeKind::Inside,
                            );

                            if has_kf {
                                ui.painter()
                                    .circle_filled(cell_rect.center(), 3.5, KEYFRAME_GOLD);
                            } else if !has_cel {
                                ui.painter().text(
                                    cell_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    format!("{}", f + 1),
                                    egui::FontId::proportional(9.5),
                                    Color32::from_gray(145),
                                );
                            }

                            if resp.clicked() {
                                commands.push(UiCommand::SelectLayer(layer.id));
                                commands.push(UiCommand::SetCurrentFrame(f));
                            }
                        }
                    });
                }
            });
        });
}
