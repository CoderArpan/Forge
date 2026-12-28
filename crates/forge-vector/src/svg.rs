//! Minimal, dependency-free SVG import and export for FORGE vector layers.

use crate::{PathSegment, VectorContent, VectorPath};
use forge_color::ColorRgba8;
use forge_core::{CanvasSize, ForgeError, ForgeResult};
use glam::Vec2;
use std::fmt::Write as _;

/// Export [`VectorContent`] to an SVG 1.1 document string.
#[must_use]
pub fn export_svg(content: &VectorContent, canvas: CanvasSize) -> String {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n",
        canvas.width, canvas.height, canvas.width, canvas.height
    );

    for path in &content.paths {
        let mut d = String::new();
        for seg in &path.segments {
            match seg {
                PathSegment::MoveTo(p) => {
                    let _ = write!(d, "M {:.2} {:.2} ", p.x, p.y);
                }
                PathSegment::LineTo(p) => {
                    let _ = write!(d, "L {:.2} {:.2} ", p.x, p.y);
                }
                PathSegment::CubicTo { ctrl1, ctrl2, to } => {
                    let _ = write!(
                        d,
                        "C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2} ",
                        ctrl1.x, ctrl1.y, ctrl2.x, ctrl2.y, to.x, to.y
                    );
                }
                PathSegment::Close => d.push_str("Z "),
            }
        }
        let fill = path
            .fill_color
            .map_or_else(|| "none".to_owned(), color_to_hex);
        let stroke = path
            .stroke_color
            .map_or_else(|| "none".to_owned(), color_to_hex);
        let _ = writeln!(
            svg,
            "  <path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
            d.trim(),
            fill,
            stroke,
            path.stroke_width
        );
    }

    svg.push_str("</svg>\n");
    svg
}

/// Import `<path d="...">` elements from an SVG string and scale them to fit `canvas`
/// using the `<svg viewBox>` (or `width`/`height`, or path bounding box) so nothing is clipped.
pub fn import_svg_fit(svg: &str, canvas: CanvasSize) -> ForgeResult<VectorContent> {
    let mut content = import_svg(svg)?;
    let (vx, vy, vw, vh) = parse_svg_bounds(svg, &content);
    if vw <= 1e-3 || vh <= 1e-3 {
        return Ok(content);
    }
    let cw = canvas.width as f32;
    let ch = canvas.height as f32;
    let scale = (cw / vw).min(ch / vh);
    let ox = (cw - vw * scale) * 0.5 - vx * scale;
    let oy = (ch - vh * scale) * 0.5 - vy * scale;

    for path in &mut content.paths {
        path.stroke_width = (path.stroke_width * scale).max(0.5);
        for seg in &mut path.segments {
            match seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => {
                    p.x = p.x * scale + ox;
                    p.y = p.y * scale + oy;
                }
                PathSegment::CubicTo { ctrl1, ctrl2, to } => {
                    ctrl1.x = ctrl1.x * scale + ox;
                    ctrl1.y = ctrl1.y * scale + oy;
                    ctrl2.x = ctrl2.x * scale + ox;
                    ctrl2.y = ctrl2.y * scale + oy;
                    to.x = to.x * scale + ox;
                    to.y = to.y * scale + oy;
                }
                PathSegment::Close => {}
            }
        }
    }
    Ok(content)
}

fn parse_svg_bounds(svg: &str, content: &VectorContent) -> (f32, f32, f32, f32) {
    if let Some(svg_start) = svg.find("<svg")
        && let Some(tag_end) = svg[svg_start..].find('>')
    {
        let header = &svg[svg_start..svg_start + tag_end];
        if let Some(vb) = extract_attr(header, "viewBox") {
            let nums: Vec<f32> = vb
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f32>().ok())
                .collect();
            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                return (nums[0], nums[1], nums[2], nums[3]);
            }
        }
        if let (Some(ws), Some(hs)) = (
            extract_attr(header, "width"),
            extract_attr(header, "height"),
        ) && let (Ok(w), Ok(h)) = (
            ws.trim_end_matches("px").parse::<f32>(),
            hs.trim_end_matches("px").parse::<f32>(),
        ) && w > 0.0
            && h > 0.0
        {
            return (0.0, 0.0, w, h);
        }
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for path in &content.paths {
        for seg in &path.segments {
            let pts = match *seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => vec![p],
                PathSegment::CubicTo { ctrl1, ctrl2, to } => vec![ctrl1, ctrl2, to],
                PathSegment::Close => vec![],
            };
            for p in pts {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
        }
    }
    if min_x.is_finite() && max_x > min_x && max_y > min_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0.0, 0.0, 0.0, 0.0)
    }
}

/// Import `<path d="...">` elements from an SVG string into [`VectorContent`].
pub fn import_svg(svg: &str) -> ForgeResult<VectorContent> {
    if !svg.contains("<svg") {
        return Err(ForgeError::Serialization(
            "input does not appear to be an SVG document".to_owned(),
        ));
    }

    let mut content = VectorContent::default();
    let mut rest = svg;
    while let Some(idx) = rest.find("<path") {
        rest = &rest[idx + 5..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let attrs = &rest[..end];
        rest = &rest[end + 1..];

        let Some(d) = extract_attr(attrs, "d") else {
            continue;
        };
        let stroke_color = extract_attr(attrs, "stroke")
            .and_then(parse_hex_color)
            .or(Some(ColorRgba8::BLACK));
        let fill_color = extract_attr(attrs, "fill").and_then(parse_hex_color);
        let stroke_width = extract_attr(attrs, "stroke-width")
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(2.0);

        let mut path = VectorPath::new(stroke_color, stroke_width, fill_color);
        path.segments = parse_svg_path_d(d);
        if !path.segments.is_empty() {
            content.paths.push(path);
        }
    }

    Ok(content)
}

fn color_to_hex(c: ColorRgba8) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn parse_hex_color(s: &str) -> Option<ColorRgba8> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(ColorRgba8::new(r, g, b, 255))
}

fn extract_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let end = attrs[start..].find('"')?;
    Some(&attrs[start..start + end])
}

fn parse_svg_path_d(d: &str) -> Vec<PathSegment> {
    let mut tokens = Vec::new();
    let mut num_buf = String::new();

    for ch in d.chars() {
        if matches!(ch, 'M' | 'L' | 'C' | 'Z' | 'z') {
            if !num_buf.is_empty() {
                tokens.push(std::mem::take(&mut num_buf));
            }
            tokens.push(ch.to_string());
        } else if ch.is_ascii_digit() || ch == '.' || ch == '-' {
            if ch == '-' && !num_buf.is_empty() {
                tokens.push(std::mem::take(&mut num_buf));
            }
            num_buf.push(ch);
        } else if !num_buf.is_empty() {
            tokens.push(std::mem::take(&mut num_buf));
        }
    }
    if !num_buf.is_empty() {
        tokens.push(num_buf);
    }

    let mut segs = Vec::new();
    let mut i = 0;
    let mut cmd = "";
    while i < tokens.len() {
        match tokens[i].as_str() {
            "M" | "L" | "C" => {
                cmd = tokens[i].as_str();
                i += 1;
            }
            "Z" | "z" => {
                segs.push(PathSegment::Close);
                i += 1;
            }
            _ => match cmd {
                "M" if i + 1 < tokens.len() => {
                    if let (Ok(x), Ok(y)) = (tokens[i].parse::<f32>(), tokens[i + 1].parse::<f32>())
                    {
                        segs.push(PathSegment::MoveTo(Vec2::new(x, y)));
                        cmd = "L";
                    }
                    i += 2;
                }
                "L" if i + 1 < tokens.len() => {
                    if let (Ok(x), Ok(y)) = (tokens[i].parse::<f32>(), tokens[i + 1].parse::<f32>())
                    {
                        segs.push(PathSegment::LineTo(Vec2::new(x, y)));
                    }
                    i += 2;
                }
                "C" if i + 5 < tokens.len() => {
                    if let (Ok(x1), Ok(y1), Ok(x2), Ok(y2), Ok(x), Ok(y)) = (
                        tokens[i].parse::<f32>(),
                        tokens[i + 1].parse::<f32>(),
                        tokens[i + 2].parse::<f32>(),
                        tokens[i + 3].parse::<f32>(),
                        tokens[i + 4].parse::<f32>(),
                        tokens[i + 5].parse::<f32>(),
                    ) {
                        segs.push(PathSegment::CubicTo {
                            ctrl1: Vec2::new(x1, y1),
                            ctrl2: Vec2::new(x2, y2),
                            to: Vec2::new(x, y),
                        });
                    }
                    i += 6;
                }
                _ => i += 1,
            },
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_export_and_import_roundtrip() {
        let mut content = VectorContent::default();
        let mut path = VectorPath::new(Some(ColorRgba8::new(235, 87, 87, 255)), 4.0, None);
        path.segments = vec![
            PathSegment::MoveTo(Vec2::new(10.0, 20.0)),
            PathSegment::LineTo(Vec2::new(100.0, 120.0)),
            PathSegment::Close,
        ];
        content.paths.push(path);

        let svg = export_svg(&content, CanvasSize::new(512, 512).unwrap());
        let imported = import_svg(&svg).unwrap();
        assert_eq!(imported.paths.len(), 1);
        assert_eq!(imported.paths[0].segments.len(), 3);
    }
}
