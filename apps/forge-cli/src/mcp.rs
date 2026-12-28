//! Built-in stdio Model Context Protocol (MCP) server for FORGE.
//!
//! Exposes tools for:
//! - `search_polyhaven`: Search free CC0 3D models, HDRIs, and textures on PolyHaven.
//! - `search_sketchfab`: Search downloadable 3D models on Sketchfab.
//! - `trace_image_to_anime`: Trace a PNG/JPEG image into clean anime SVG vector ink outlines.
//! - `inspect_forge_project`: Inspect `.forge` project dimensions, layers, and tile memory.

use forge_color::{BlendMode, ColorRgba8};
use forge_core::{AiDrawAction, CanvasSize, ForgeResult};
use forge_document::{Document, LayerContent};
use forge_input::PointerSample;
use forge_io::{export_gif, export_mp4, export_png, load_forge_project, save_forge_project};
use forge_raster::TileGrid;
use forge_tools::{BrushSettings, StrokeState};
use forge_vector::{TraceOptions, export_svg, trace_rgba8_to_anime_vectors};
use glam::{Vec2, Vec3};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

/// Run the JSON-RPC 2.0 MCP server over stdin/stdout until EOF.
pub fn run_stdio_mcp_server() -> ForgeResult<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if let Some(resp) = handle_mcp_request(&req) {
            serde_json::to_writer(&mut out, &resp)
                .map_err(|e| forge_core::ForgeError::Serialization(e.to_string()))?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle a single JSON-RPC 2.0 MCP request; returns `None` for notifications.
#[must_use]
pub fn handle_mcp_request(req: &Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");

    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "forge-asset-mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        }),
        "tools/list" => json!({
            "tools": [
                {
                    "name": "search_polyhaven",
                    "description": "Search free CC0 3D models, HDRIs, and textures on PolyHaven.com",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "asset_type": { "type": "string", "enum": ["models", "hdris", "textures"] }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "search_sketchfab",
                    "description": "Search downloadable 3D models on Sketchfab.com",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" }
                        },
                        "required": ["query"]
                    }
                },
                {
                    "name": "trace_image_to_anime",
                    "description": "Trace a PNG/JPEG character image into clean anime-style SVG vector ink outlines",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "image_path": { "type": "string" },
                            "output_svg_path": { "type": "string" }
                        },
                        "required": ["image_path", "output_svg_path"]
                    }
                },
                {
                    "name": "inspect_forge_project",
                    "description": "Inspect a local .forge project file's dimensions, layers, and RAM usage",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" }
                        },
                        "required": ["path"]
                    }
                },
                {
                    "name": "ai_draw_to_forge",
                    "description": "Create or update a .forge project with AI drawing actions (gradients, polygons, rects, image imports, multi-frame animation, strokes, 3D) and optionally export PNG/GIF/MP4",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "project_path": { "type": "string" },
                            "width": { "type": "integer" },
                            "height": { "type": "integer" },
                            "export_png_path": { "type": "string" },
                            "export_gif_path": { "type": "string" },
                            "export_mp4_path": { "type": "string" },
                            "actions": { "type": "array" }
                        },
                        "required": ["project_path", "actions"]
                    }
                }
            ]
        }),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let text = dispatch_tool(name, &args);
            json!({
                "content": [{ "type": "text", "text": text }]
            })
        }
        _ => json!({ "error": format!("Unsupported method: {method}") }),
    };

    Some(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    }))
}

fn dispatch_tool(name: &str, args: &Value) -> String {
    match name {
        "search_polyhaven" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let asset_type = args
                .get("asset_type")
                .and_then(Value::as_str)
                .unwrap_or("models");
            let url = format!(
                "https://api.polyhaven.com/assets?t={}&c={}",
                url_encode(asset_type),
                url_encode(query)
            );
            fetch_url_or_describe(&url, "PolyHaven")
        }
        "search_sketchfab" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let url = format!(
                "https://api.sketchfab.com/v3/search?type=models&downloadable=true&q={}",
                url_encode(query)
            );
            fetch_url_or_describe(&url, "Sketchfab")
        }
        "trace_image_to_anime" => {
            let image_path = args.get("image_path").and_then(Value::as_str).unwrap_or("");
            let out_path = args
                .get("output_svg_path")
                .and_then(Value::as_str)
                .unwrap_or("");
            match image::open(image_path) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let vec_content =
                        trace_rgba8_to_anime_vectors(rgba.as_raw(), w, h, TraceOptions::default());
                    let path_count = vec_content.paths.len();
                    let Ok(canvas) = CanvasSize::new(w, h) else {
                        return "Invalid image dimensions".to_owned();
                    };
                    let svg = export_svg(&vec_content, canvas);
                    match std::fs::write(out_path, svg) {
                        Ok(()) => format!(
                            "Traced {w}x{h} image into {path_count} anime vector ink paths -> {out_path}"
                        ),
                        Err(e) => format!("Failed to write SVG: {e}"),
                    }
                }
                Err(e) => format!("Failed to open image '{image_path}': {e}"),
            }
        }
        "inspect_forge_project" => {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            match load_forge_project(Path::new(path)) {
                Ok(doc) => format!(
                    "{}: {}x{}, {} layers, {:.2} MB resident tiles",
                    doc.name,
                    doc.size.width,
                    doc.size.height,
                    doc.layers.len(),
                    doc.resident_raster_bytes() as f64 / (1024.0 * 1024.0)
                ),
                Err(e) => format!("Failed to load '{path}': {e}"),
            }
        }
        "ai_draw_to_forge" => draw_to_forge_project(args),
        _ => format!("Unknown tool: {name}"),
    }
}

fn fetch_url_or_describe(url: &str, provider: &str) -> String {
    match Command::new("curl")
        .args(["-sSL", "--max-time", "8", url])
        .output()
    {
        Ok(out) if out.status.success() => {
            let body = String::from_utf8_lossy(&out.stdout);
            let truncated: String = body.chars().take(4000).collect();
            format!("{provider} API response ({url}):\n{truncated}")
        }
        Ok(out) => format!(
            "{provider} endpoint {url} returned status {}; offline/blocked environment.",
            out.status
        ),
        Err(e) => format!("{provider} endpoint {url} (curl unavailable: {e})"),
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn parse_blend_mode(mode: Option<&str>) -> BlendMode {
    match mode.unwrap_or("normal").to_lowercase().as_str() {
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "add" => BlendMode::Add,
        _ => BlendMode::Normal,
    }
}

fn active_paint_grid_mut(doc: &mut Document) -> Option<&mut TileGrid> {
    let frame = doc.timeline.current_frame;
    let is_paintable = doc.active_layer().is_some_and(|l| {
        matches!(
            l.content,
            LayerContent::Raster(_) | LayerContent::Animation(_)
        )
    });
    if !is_paintable {
        doc.add_raster_layer("Antigravity Art");
    }
    let layer = doc.active_layer_mut()?;
    match &mut layer.content {
        LayerContent::Raster(grid) => Some(grid),
        LayerContent::Animation(track) => Some(track.get_or_alloc_frame_mut(frame)),
        _ => None,
    }
}

fn draw_to_forge_project(args: &Value) -> String {
    let project_path_str = args
        .get("project_path")
        .and_then(Value::as_str)
        .unwrap_or("");
    if project_path_str.is_empty() {
        return "Missing required 'project_path'".to_owned();
    }
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(1280) as u32;
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(720) as u32;
    let project_path = Path::new(project_path_str);
    let mut doc = if project_path.exists() {
        match load_forge_project(project_path) {
            Ok(d) => d,
            Err(e) => return format!("Failed to load '{project_path_str}': {e}"),
        }
    } else {
        match Document::new("AntigravityArt", width.max(16), height.max(16)) {
            Ok(d) => d,
            Err(e) => return format!("Failed to create document: {e}"),
        }
    };

    let actions_val = args.get("actions").cloned().unwrap_or_else(|| json!([]));
    let actions: Vec<AiDrawAction> = match serde_json::from_value(actions_val) {
        Ok(a) => a,
        Err(e) => return format!("Invalid 'actions' array: {e}"),
    };

    let size = doc.size;
    let action_count = actions.len();
    for action in actions {
        match action {
            AiDrawAction::AddLayer { name, blend_mode } => {
                let id = doc.add_raster_layer(name);
                let _ = doc.set_layer_blend_mode(id, parse_blend_mode(blend_mode.as_deref()));
            }
            AiDrawAction::AddAnimationLayer {
                name,
                fps,
                frame_count,
                onion_skin,
                blend_mode,
            } => {
                if let Some(f) = fps {
                    doc.timeline.fps = f.clamp(1.0, 120.0);
                }
                if let Some(fc) = frame_count {
                    doc.timeline.frame_count = fc.max(1);
                }
                if let Some(os) = onion_skin {
                    doc.timeline.onion_skin_enabled = os;
                }
                let id = doc.add_animation_layer(name);
                let _ = doc.set_layer_blend_mode(id, parse_blend_mode(blend_mode.as_deref()));
            }
            AiDrawAction::SetFrame { frame } => {
                if frame >= doc.timeline.frame_count {
                    doc.timeline.frame_count = frame + 1;
                }
                doc.timeline.current_frame = frame;
            }
            AiDrawAction::ImportImage {
                path,
                layer_name,
                blend_mode,
            } => {
                if let Ok(img) = image::open(&path) {
                    let rgba = img.to_rgba8();
                    let (iw, ih) = rgba.dimensions();
                    let name = layer_name.unwrap_or_else(|| "Imported BG".to_owned());
                    let id = doc.add_raster_layer(name);
                    let _ = doc.set_layer_blend_mode(id, parse_blend_mode(blend_mode.as_deref()));
                    if let Some(grid) = doc.active_layer_mut().and_then(|l| l.as_raster_mut()) {
                        grid.blit_rgba8(size, rgba.as_raw(), iw, ih);
                    }
                }
            }
            AiDrawAction::LinearGradient {
                from,
                to,
                color_start,
                color_end,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    grid.fill_linear_gradient(
                        size,
                        from,
                        to,
                        ColorRgba8::new(
                            color_start[0],
                            color_start[1],
                            color_start[2],
                            color_start[3],
                        ),
                        ColorRgba8::new(color_end[0], color_end[1], color_end[2], color_end[3]),
                    );
                }
            }
            AiDrawAction::RadialGradient {
                cx,
                cy,
                radius,
                inner_color,
                outer_color,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    grid.fill_radial_gradient(
                        size,
                        cx,
                        cy,
                        radius,
                        ColorRgba8::new(
                            inner_color[0],
                            inner_color[1],
                            inner_color[2],
                            inner_color[3],
                        ),
                        ColorRgba8::new(
                            outer_color[0],
                            outer_color[1],
                            outer_color[2],
                            outer_color[3],
                        ),
                    );
                }
            }
            AiDrawAction::Rect {
                x,
                y,
                width,
                height,
                color,
                filled,
                stroke_width,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    grid.draw_rect(
                        size,
                        x,
                        y,
                        width,
                        height,
                        ColorRgba8::new(color[0], color[1], color[2], color[3]),
                        filled,
                        stroke_width,
                    );
                }
            }
            AiDrawAction::Polygon {
                points,
                color,
                filled,
                stroke_width,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    grid.draw_polygon(
                        size,
                        &points,
                        ColorRgba8::new(color[0], color[1], color[2], color[3]),
                        filled,
                        stroke_width,
                    );
                }
            }
            AiDrawAction::Stroke {
                points,
                color,
                size: brush_size,
                opacity,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    let mut stroke = StrokeState::default();
                    let settings = BrushSettings {
                        size: brush_size.max(1.0),
                        opacity: opacity.clamp(0.05, 1.0),
                        hardness: 0.85,
                        spacing: 0.25,
                        color: ColorRgba8::new(color[0], color[1], color[2], color[3]),
                        ..BrushSettings::default()
                    };
                    for pt in points {
                        stroke.apply_sample(
                            grid,
                            size,
                            PointerSample::from_mouse(Vec2::new(pt[0], pt[1])),
                            settings,
                            false,
                        );
                    }
                }
            }
            AiDrawAction::Circle {
                cx,
                cy,
                radius,
                color,
                filled: _,
            } => {
                if let Some(grid) = active_paint_grid_mut(&mut doc) {
                    grid.stamp_brush_dab(
                        size,
                        cx,
                        cy,
                        radius.max(1.0),
                        ColorRgba8::new(color[0], color[1], color[2], color[3]),
                        1.0,
                        false,
                    );
                }
            }
            AiDrawAction::Add3DPrimitive {
                primitive,
                name,
                color,
                position,
            } => {
                if doc.active_layer().and_then(|l| l.as_scene3d()).is_none() {
                    doc.add_3d_layer("Antigravity 3D");
                }
                let prim = match primitive.to_lowercase().as_str() {
                    "sphere" => forge_3d::MeshPrimitive::Sphere,
                    "cylinder" => forge_3d::MeshPrimitive::Cylinder,
                    "cone" => forge_3d::MeshPrimitive::Cone,
                    "torus" => forge_3d::MeshPrimitive::Torus,
                    "plane" => forge_3d::MeshPrimitive::Plane,
                    _ => forge_3d::MeshPrimitive::Cube,
                };
                if let Some(scene) = doc.active_layer_mut().and_then(|l| l.as_scene3d_mut()) {
                    let mut obj = forge_3d::SceneObject3D::new(
                        name,
                        prim,
                        ColorRgba8::new(color[0], color[1], color[2], color[3]),
                    );
                    obj.position = Vec3::from_array(position);
                    scene.objects.push(obj);
                    scene.selected_index = scene.objects.len().saturating_sub(1);
                }
            }
        }
    }

    if let Err(e) = save_forge_project(&doc, project_path) {
        return format!("Failed to save '{project_path_str}': {e}");
    }
    if let Some(png_path) = args.get("export_png_path").and_then(Value::as_str)
        && !png_path.is_empty()
        && let Err(e) = export_png(&doc, Path::new(png_path))
    {
        return format!("Saved .forge, but PNG export failed: {e}");
    }
    if let Some(gif_path) = args.get("export_gif_path").and_then(Value::as_str)
        && !gif_path.is_empty()
        && let Err(e) = export_gif(&doc, Path::new(gif_path))
    {
        return format!("Saved .forge, but GIF export failed: {e}");
    }
    if let Some(mp4_path) = args.get("export_mp4_path").and_then(Value::as_str)
        && !mp4_path.is_empty()
        && let Err(e) = export_mp4(&doc, Path::new(mp4_path))
    {
        return format!("Saved .forge, but MP4 export failed: {e}");
    }

    format!(
        "Applied {action_count} AI draw actions to '{}' ({} layers, {} frames @ {} fps)",
        project_path_str,
        doc.layers.len(),
        doc.timeline.frame_count,
        doc.timeline.fps
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_lists_polyhaven_sketchfab_and_anime_trace_tools() {
        let req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        let resp = handle_mcp_request(&req).unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"search_polyhaven"));
        assert!(names.contains(&"search_sketchfab"));
        assert!(names.contains(&"trace_image_to_anime"));
        assert!(names.contains(&"inspect_forge_project"));
        assert!(names.contains(&"ai_draw_to_forge"));
    }
}
