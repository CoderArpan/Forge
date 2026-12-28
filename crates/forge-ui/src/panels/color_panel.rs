//! Interactive HSV Color Wheel, SV picker, RGB readout, and starter swatches (`ColorPanel`).

use crate::config::UiCommand;
use egui::{Color32, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2 as EguiVec2};
use forge_color::{ColorRgba8, starter_palette};
use forge_tools::BrushSettings;

pub fn show_color_panel(
    ui: &mut egui::Ui,
    brush: &mut BrushSettings,
    commands: &mut Vec<UiCommand>,
) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Color").strong().size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut srgb = [brush.color.r, brush.color.g, brush.color.b];
            if ui.color_edit_button_srgb(&mut srgb).changed() {
                brush.color = ColorRgba8::new(srgb[0], srgb[1], srgb[2], 255);
                commands.push(UiCommand::UpdateBrush(*brush));
            }
            ui.small(format!(
                "#{:02X}{:02X}{:02X}",
                brush.color.r, brush.color.g, brush.color.b
            ));
        });
    });

    // Interactive Hue Wheel + SV Square (Krita / SpeedyPainter style)
    let mut changed = false;
    let (mut h, mut s, mut v) = rgb_to_hsv(brush.color.r, brush.color.g, brush.color.b);

    let wheel_size = 136.0;
    let (wheel_rect, wheel_resp) =
        ui.allocate_exact_size(EguiVec2::splat(wheel_size), egui::Sense::click_and_drag());
    let center = wheel_rect.center();
    let outer_r = wheel_size * 0.48;
    let inner_r = wheel_size * 0.35;
    let painter = ui.painter();

    // Draw hue ring using 36 smooth segments
    let segs = 36;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let mid_r = (outer_r + inner_r) * 0.5;
        let p0 = Pos2::new(center.x + a0.cos() * mid_r, center.y + a0.sin() * mid_r);
        let p1 = Pos2::new(center.x + a1.cos() * mid_r, center.y + a1.sin() * mid_r);
        let (rr, gg, bb) = hsv_to_rgb(i as f32 / segs as f32, 1.0, 1.0);
        painter.line_segment(
            [p0, p1],
            Stroke::new(outer_r - inner_r, Color32::from_rgb(rr, gg, bb)),
        );
    }

    // Inner SV square
    let sq_half = inner_r * 0.66;
    let sv_rect = Rect::from_center_size(center, EguiVec2::splat(sq_half * 2.0));
    let steps = 10;
    let cell = sv_rect.width() / steps as f32;
    for iy in 0..steps {
        let vv = 1.0 - (iy as f32 + 0.5) / steps as f32;
        for ix in 0..steps {
            let ss = (ix as f32 + 0.5) / steps as f32;
            let (rr, gg, bb) = hsv_to_rgb(h, ss, vv);
            let min = Pos2::new(
                sv_rect.min.x + ix as f32 * cell,
                sv_rect.min.y + iy as f32 * cell,
            );
            painter.rect_filled(
                Rect::from_min_size(min, EguiVec2::splat(cell + 0.5)),
                0.0,
                Color32::from_rgb(rr, gg, bb),
            );
        }
    }
    painter.rect_stroke(
        sv_rect,
        1.0,
        Stroke::new(1.0, Color32::from_gray(90)),
        StrokeKind::Outside,
    );

    // Handle drag/click on wheel or SV square
    if (wheel_resp.clicked() || wheel_resp.dragged())
        && let Some(pos) = wheel_resp.interact_pointer_pos()
    {
        let dx = pos.x - center.x;
        let dy = pos.y - center.y;
        let dist = dx.hypot(dy);
        if dist >= inner_r * 0.92 {
            let mut angle = dy.atan2(dx) / std::f32::consts::TAU;
            if angle < 0.0 {
                angle += 1.0;
            }
            h = angle;
            changed = true;
        } else {
            s = ((pos.x - sv_rect.min.x) / sv_rect.width()).clamp(0.0, 1.0);
            v = (1.0 - (pos.y - sv_rect.min.y) / sv_rect.height()).clamp(0.0, 1.0);
            changed = true;
        }
    }

    // Hue & SV indicators
    let hue_ang = h * std::f32::consts::TAU;
    let hue_mid = (outer_r + inner_r) * 0.5;
    let hue_pos = Pos2::new(
        center.x + hue_ang.cos() * hue_mid,
        center.y + hue_ang.sin() * hue_mid,
    );
    painter.circle_stroke(hue_pos, 4.5, Stroke::new(2.0, Color32::WHITE));

    let sv_pos = Pos2::new(
        sv_rect.min.x + s * sv_rect.width(),
        sv_rect.min.y + (1.0 - v) * sv_rect.height(),
    );
    painter.circle_stroke(sv_pos, 4.5, Stroke::new(1.5, Color32::WHITE));
    painter.circle_stroke(sv_pos, 3.0, Stroke::new(1.0, Color32::BLACK));

    if changed {
        let (rr, gg, bb) = hsv_to_rgb(h, s, v);
        brush.color = ColorRgba8::new(rr, gg, bb, 255);
    }

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for swatch in starter_palette() {
            let c = Color32::from_rgb(swatch.r, swatch.g, swatch.b);
            let is_selected =
                brush.color.r == swatch.r && brush.color.g == swatch.g && brush.color.b == swatch.b;
            let (rect, resp) = ui.allocate_exact_size(EguiVec2::splat(20.0), egui::Sense::click());
            ui.painter().rect_filled(rect, 4.0, c);
            if is_selected {
                ui.painter().rect_stroke(
                    rect,
                    4.0,
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Outside,
                );
            }
            if resp
                .on_hover_text(format!("RGB({}, {}, {})", swatch.r, swatch.g, swatch.b))
                .clicked()
            {
                brush.color = swatch;
                changed = true;
            }
        }
    });

    if changed {
        commands.push(UiCommand::UpdateBrush(*brush));
    }
}

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let v = max;
    let s = if max <= 1e-5 { 0.0 } else { delta / max };
    let h = if delta <= 1e-5 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        ((gf - bf) / delta).rem_euclid(6.0) / 6.0
    } else if (max - gf).abs() < 1e-5 {
        ((bf - rf) / delta + 2.0) / 6.0
    } else {
        ((rf - gf) / delta + 4.0) / 6.0
    };
    (h, s, v)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let i = h6.floor() as i32;
    let f = h6 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    (
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}
