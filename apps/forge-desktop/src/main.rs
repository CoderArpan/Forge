//! Native desktop application entry point for FORGE.

use egui_wgpu::Renderer as EguiRenderer;
use egui_winit::State as EguiWinitState;
use forge_3d::{
    Bone3D, InteractionMode3D, SceneObject3D, import_glb_bytes, import_obj_str,
    render_scene3d_to_grid,
};
use forge_animation::PlaybackClock;
use forge_core::{
    HardwareProfile, MemoryBudget, TileCoord, ViewportTransform, budget::init_bounded_thread_pool,
    init_logging,
};
use forge_document::{Document, LayerContent};
use forge_history::{HistoryStack, StrokeDeltaCommand, TileDelta};
use forge_input::PointerSample;
use forge_io::{
    clear_autosave, default_autosave_path, export_gif, export_ora, export_png, export_png_sequence,
    import_ora, load_forge_project, save_forge_project, write_autosave,
};
use forge_raster::RasterTile;
use forge_render::{CanvasRenderer, PathTracerEngine};
use forge_tools::{BrushSettings, StrokeState, ToolKind};
use forge_ui::{UiCommand, UiPreferences, UiState, UiStatus, draw_editor_ui};
use forge_vector::{PathSegment, VectorPath, export_svg, import_svg_fit};
use glam::Vec2;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

fn main() {
    init_logging();
    let budget = MemoryBudget::for_profile(HardwareProfile::LowEnd);
    init_bounded_thread_pool(budget);
    info!("Starting FORGE Desktop 0.1.0");

    let event_loop = EventLoop::new().expect("failed to create winit EventLoop");
    let mut app = ForgeDesktopApp::new(budget);
    if let Err(err) = event_loop.run_app(&mut app) {
        error!("Event loop error: {err}");
    }
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    canvas_renderer: CanvasRenderer,
    pathtracer: Option<PathTracerEngine>,
    egui_renderer: EguiRenderer,
}

struct ForgeDesktopApp {
    budget: MemoryBudget,
    gpu: Option<GpuState>,
    egui_state: Option<EguiWinitState>,
    window: Option<Arc<Window>>,
    egui_ctx: egui::Context,

    // Document & Editor State
    doc: Document,
    viewport: ViewportTransform,
    active_tool: ToolKind,
    brush: BrushSettings,
    stroke_state: StrokeState,
    history: HistoryStack,
    active_stroke_before: HashMap<TileCoord, Option<RasterTile>>,
    pending_dirty_tiles: HashSet<TileCoord>,

    // Pointer / Keyboard state
    cursor_screen: Vec2,
    left_mouse_down: bool,
    middle_mouse_down: bool,
    space_held: bool,
    modifiers: ModifiersState,
    last_pan_pos: Option<Vec2>,
    last_move_canvas_pos: Option<Vec2>,
    selection_start_canvas: Option<Vec2>,
    selection_canvas_rect: Option<[f32; 4]>,
    ai_rx: Option<std::sync::mpsc::Receiver<forge_core::ForgeResult<forge_core::AiPlanResponse>>>,
    project_path: Option<PathBuf>,
    autosave_path: PathBuf,
    has_pending_autosave: bool,
    last_autosave: Instant,
    last_frame_time: Instant,
    playback_clock: PlaybackClock,
    prefs: UiPreferences,
    ui_state: UiState,
    splash: SplashState,
}

struct SplashState {
    frames: Vec<egui::ColorImage>,
    started_at: Instant,
    tex: Option<egui::TextureHandle>,
    done: bool,
}

impl SplashState {
    fn load() -> Self {
        let candidates = [
            "public/startup_splash.gif",
            "../../public/startup_splash.gif",
        ];
        let mut frames = Vec::new();
        for p in candidates {
            if let Ok(file) = std::fs::File::open(p) {
                let reader = std::io::BufReader::new(file);
                if let Ok(dec) = image::codecs::gif::GifDecoder::new(reader) {
                    use image::AnimationDecoder;
                    for frame in dec.into_frames().flatten() {
                        let buf = frame.into_buffer();
                        let size = [buf.width() as usize, buf.height() as usize];
                        frames.push(egui::ColorImage::from_rgba_unmultiplied(size, buf.as_raw()));
                    }
                    break;
                }
            }
        }
        let done = frames.is_empty();
        Self {
            frames,
            started_at: Instant::now(),
            tex: None,
            done,
        }
    }
}

fn load_app_icon() -> Option<winit::window::Icon> {
    let bytes = include_bytes!("../../../public/forge_logo.png");
    let img = image::load_from_memory(bytes).ok()?;
    let resized = img.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    winit::window::Icon::from_rgba(rgba.into_raw(), 64, 64).ok()
}

impl ForgeDesktopApp {
    fn new(budget: MemoryBudget) -> Self {
        let doc = Document::new("Untitled", 1280, 720).expect("default 1280x720 document");
        let autosave_path = default_autosave_path();
        let has_pending_autosave = autosave_path.exists();
        Self {
            budget,
            window: None,
            gpu: None,
            egui_state: None,
            egui_ctx: egui::Context::default(),
            doc,
            viewport: ViewportTransform {
                pan: Vec2::ZERO,
                zoom: 0.75,
            },
            active_tool: ToolKind::Brush,
            brush: BrushSettings::default(),
            stroke_state: StrokeState::default(),
            history: HistoryStack::new(budget.max_history_steps),
            active_stroke_before: HashMap::new(),
            pending_dirty_tiles: HashSet::new(),
            cursor_screen: Vec2::ZERO,
            left_mouse_down: false,
            middle_mouse_down: false,
            space_held: false,
            modifiers: ModifiersState::empty(),
            last_pan_pos: None,
            last_move_canvas_pos: None,
            selection_start_canvas: None,
            selection_canvas_rect: None,
            ai_rx: None,
            project_path: None,
            autosave_path,
            has_pending_autosave,
            last_autosave: Instant::now(),
            last_frame_time: Instant::now(),
            playback_clock: PlaybackClock::default(),
            prefs: UiPreferences::load_or_default(),
            ui_state: UiState::default(),
            splash: SplashState::load(),
        }
    }

    fn update_selection_screen_rect(&mut self) {
        let Some([cx, cy, cw, ch]) = self.selection_canvas_rect else {
            self.ui_state.selection_screen_rect = None;
            return;
        };
        let Some(window) = &self.window else {
            return;
        };
        let win = window.inner_size();
        let win_size = forge_core::CanvasSize::new(win.width.max(1), win.height.max(1)).unwrap();
        let scale = self.egui_ctx.pixels_per_point();
        let p0 = self.viewport.canvas_to_screen(Vec2::new(cx, cy), win_size) / scale;
        let p1 = self
            .viewport
            .canvas_to_screen(Vec2::new(cx + cw, cy + ch), win_size)
            / scale;
        self.ui_state.selection_screen_rect = Some([
            p0.x.min(p1.x),
            p0.y.min(p1.y),
            (p1.x - p0.x).abs(),
            (p1.y - p0.y).abs(),
        ]);
    }

    fn clear_selection_pixels(&mut self) {
        let Some([rx, ry, rw, rh]) = self.selection_canvas_rect else {
            return;
        };
        let x0 = (rx.floor() as i32).max(0);
        let y0 = (ry.floor() as i32).max(0);
        let x1 = ((rx + rw).ceil() as i32).min(self.doc.size.width as i32);
        let y1 = ((ry + rh).ceil() as i32).min(self.doc.size.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let frame = self.doc.timeline.current_frame;
        if let Some(layer) = self.doc.active_layer_mut() {
            let grid = match &mut layer.content {
                LayerContent::Raster(g) => Some(g),
                LayerContent::Animation(t) => Some(t.get_or_alloc_frame_mut(frame)),
                _ => None,
            };
            if let Some(grid) = grid {
                for py in y0..y1 {
                    for px in x0..x1 {
                        let coord = TileCoord::from_pixel(px as u32, py as u32);
                        let (ox, oy) = coord.pixel_origin();
                        if grid.get_tile(coord).is_some() {
                            grid.get_or_alloc_tile_mut(coord).set_pixel(
                                px as u32 - ox,
                                py as u32 - oy,
                                forge_color::ColorRgba8::TRANSPARENT,
                            );
                        }
                    }
                }
                self.doc.modified = true;
                self.sync_all_allocated_tiles();
            }
        }
    }

    fn save_project_dialog(&mut self) {
        let target = self.project_path.clone().or_else(|| {
            rfd::FileDialog::new()
                .add_filter("FORGE Project", &["forge"])
                .set_file_name("untitled.forge")
                .save_file()
        });
        let Some(path) = target else {
            return;
        };
        if let Err(err) = save_forge_project(&self.doc, &path) {
            error!("Failed to save project: {err}");
        } else {
            self.doc.modified = false;
            self.project_path = Some(path.clone());
            clear_autosave(&self.autosave_path);
            self.has_pending_autosave = false;
            info!("Saved project to {}", path.display());
        }
    }

    fn load_project_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("FORGE Project", &["forge"])
            .pick_file()
        else {
            return;
        };
        match load_forge_project(&path) {
            Ok(doc) => {
                self.doc = doc;
                self.project_path = Some(path.clone());
                self.history = HistoryStack::new(self.budget.max_history_steps);
                self.sync_all_allocated_tiles();
                info!("Loaded project from {}", path.display());
            }
            Err(err) => error!("Failed to load project: {err}"),
        }
    }

    fn export_png_dialog(&self) {
        let default_name = format!("{}.png", self.doc.name.to_lowercase().replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG Image", &["png"])
            .set_file_name(&default_name)
            .save_file()
        else {
            return;
        };
        if let Err(err) = export_png(&self.doc, &path) {
            error!("Failed to export PNG: {err}");
        } else {
            info!("Exported PNG to {}", path.display());
        }
    }

    fn export_svg_dialog(&self) {
        let Some(vec_content) = self.doc.active_layer().and_then(|l| l.as_vector()) else {
            warn!("Select a Vector layer to export SVG");
            return;
        };
        let default_name = format!("{}.svg", self.doc.name.to_lowercase().replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SVG Vector", &["svg"])
            .set_file_name(&default_name)
            .save_file()
        else {
            return;
        };
        let svg = export_svg(vec_content, self.doc.size);
        if let Err(err) = std::fs::write(&path, svg) {
            error!("Failed to export SVG: {err}");
        } else {
            info!("Exported SVG to {}", path.display());
        }
    }

    fn import_image_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Image (PNG/JPG/WebP)", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        else {
            return;
        };
        self.import_image_file(&path);
    }

    fn import_image_file(&mut self, path: &std::path::Path) {
        let reader = match image::ImageReader::open(path) {
            Ok(r) => r,
            Err(err) => {
                error!("Failed to open image {}: {err}", path.display());
                return;
            }
        };
        let reader = match reader.with_guessed_format() {
            Ok(r) => r,
            Err(err) => {
                error!("Failed to guess image format {}: {err}", path.display());
                return;
            }
        };
        let img = match reader.decode() {
            Ok(img) => img,
            Err(err) => {
                error!("Failed to decode image {}: {err}", path.display());
                return;
            }
        };
        let rgba_orig = img.to_rgba8();
        let (iw, ih) = rgba_orig.dimensions();
        let size = self.doc.size;
        let (fit_w, fit_h, rgba_buf) = if iw > size.width || ih > size.height {
            let scale = (size.width as f32 / iw as f32).min(size.height as f32 / ih as f32);
            let nw = ((iw as f32 * scale).round() as u32).max(1);
            let nh = ((ih as f32 * scale).round() as u32).max(1);
            let resized =
                image::imageops::resize(&rgba_orig, nw, nh, image::imageops::FilterType::Triangle);
            (nw, nh, resized.into_raw())
        } else {
            (iw, ih, rgba_orig.into_raw())
        };
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Background")
            .to_owned();
        let id = self.doc.add_raster_layer(name);
        if let Some(layer) = self.doc.layers.iter_mut().find(|l| l.id == id)
            && let Some(grid) = layer.as_raster_mut()
        {
            grid.blit_rgba8(size, &rgba_buf, fit_w, fit_h);
        }
        self.doc.modified = true;
        self.sync_all_allocated_tiles();
        info!("Imported image {}", path.display());
    }

    fn import_svg_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SVG Vector", &["svg"])
            .pick_file()
        else {
            return;
        };
        self.import_svg_file(&path);
    }

    fn import_svg_file(&mut self, path: &std::path::Path) {
        let Ok(svg_str) = std::fs::read_to_string(path) else {
            error!("Failed to read SVG file {}", path.display());
            return;
        };
        match import_svg_fit(&svg_str, self.doc.size) {
            Ok(vec_content) => {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("SVG Layer")
                    .to_owned();
                let id = self.doc.add_vector_layer(name);
                if let Some(layer) = self.doc.layers.iter_mut().find(|l| l.id == id)
                    && let Some(dst) = layer.as_vector_mut()
                {
                    *dst = vec_content;
                }
                self.sync_all_allocated_tiles();
                info!("Imported SVG {}", path.display());
            }
            Err(err) => error!("Failed to parse SVG: {err}"),
        }
    }

    fn import_svg_sequence_dialog(&mut self) {
        let Some(mut paths) = rfd::FileDialog::new()
            .add_filter("SVG Animation Frames", &["svg"])
            .pick_files()
        else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

        let size = self.doc.size;
        let frame_count = paths.len() as u32;
        let layer_id = self.doc.add_animation_layer("SVG Animation");
        if self.doc.timeline.frame_count < frame_count {
            self.doc.timeline.frame_count = frame_count;
        }
        self.doc.timeline.current_frame = 0;

        for (idx, path) in paths.iter().enumerate() {
            let Ok(svg_str) = std::fs::read_to_string(path) else {
                error!("Failed to read SVG frame {}", path.display());
                continue;
            };
            match import_svg_fit(&svg_str, size) {
                Ok(vec_content) => {
                    let grid = forge_vector::rasterize_vector_to_grid(&vec_content, size);
                    if let Some(layer) = self.doc.layers.iter_mut().find(|l| l.id == layer_id)
                        && let Some(track) = layer.as_animation_mut()
                    {
                        *track.get_or_alloc_frame_mut(idx as u32) = grid;
                    }
                }
                Err(err) => error!("Failed to parse SVG {}: {err}", path.display()),
            }
        }

        self.doc.timeline.is_playing = true;
        self.last_frame_time = Instant::now();
        self.doc.modified = true;
        self.sync_all_allocated_tiles();
        info!(
            "Imported {} SVG frames into animation timeline",
            paths.len()
        );
    }

    fn export_gif_dialog(&self) {
        let default_name = format!("{}.gif", self.doc.name.to_lowercase().replace(' ', "_"));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Animated GIF", &["gif"])
            .set_file_name(&default_name)
            .save_file()
        else {
            return;
        };
        if let Err(err) = export_gif(&self.doc, &path) {
            error!("Failed to export GIF: {err}");
        } else {
            info!("Exported GIF to {}", path.display());
        }
    }

    fn export_png_seq_dialog(&self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        match export_png_sequence(&self.doc, &dir) {
            Ok(count) => info!("Exported {count} PNG frames to {}", dir.display()),
            Err(err) => error!("Failed to export PNG sequence: {err}"),
        }
    }

    fn handle_dropped_file(&mut self, path: &std::path::Path) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        if ext == "forge" {
            match load_forge_project(path) {
                Ok(doc) => {
                    self.doc = doc;
                    self.project_path = Some(path.to_path_buf());
                    self.history = HistoryStack::new(self.budget.max_history_steps);
                    self.sync_all_allocated_tiles();
                    info!("Loaded dropped project {}", path.display());
                }
                Err(err) => error!("Failed to load dropped .forge file: {err}"),
            }
            return;
        }

        if ext == "ora" {
            match import_ora(path) {
                Ok(doc) => {
                    self.doc = doc;
                    self.project_path = None;
                    self.history = HistoryStack::new(self.budget.max_history_steps);
                    self.sync_all_allocated_tiles();
                    info!("Imported dropped OpenRaster {}", path.display());
                }
                Err(err) => error!("Failed to import .ora: {err}"),
            }
            return;
        }

        if ext == "glb" {
            if let Ok(bytes) = std::fs::read(path)
                && let Some(prim) = import_glb_bytes(&bytes)
            {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("GLB Model")
                    .to_owned();
                let id = self.doc.add_3d_layer(name.clone());
                if let Some(layer) = self.doc.layers.iter_mut().find(|l| l.id == id)
                    && let Some(scene) = layer.as_scene3d_mut()
                {
                    scene.objects = vec![SceneObject3D::new(name, prim, self.brush.color)];
                }
                self.sync_all_allocated_tiles();
                info!("Imported dropped GLB {}", path.display());
            }
            return;
        }

        if ext == "svg" {
            self.import_svg_file(path);
            return;
        }

        if ext == "obj" {
            if let Ok(text) = std::fs::read_to_string(path)
                && let Some(prim) = import_obj_str(&text)
            {
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("OBJ Model")
                    .to_owned();
                let id = self.doc.add_3d_layer(name.clone());
                if let Some(layer) = self.doc.layers.iter_mut().find(|l| l.id == id)
                    && let Some(scene) = layer.as_scene3d_mut()
                {
                    scene.objects = vec![SceneObject3D::new(name, prim, self.brush.color)];
                }
                self.sync_all_allocated_tiles();
                info!("Imported 3D OBJ {}", path.display());
            }
            return;
        }

        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            self.import_image_file(path);
        }
    }

    fn init_gpu(&mut self, window: Arc<Window>) {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(window.clone())),
        );
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(err) => {
                warn!("Failed to create wgpu surface ({err}); running in CPU fallback mode");
                return;
            }
        };

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }));

        let Ok(adapter) = adapter else {
            warn!("No compatible GPU adapter found; running in CPU fallback mode");
            return;
        };

        let device_res = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("forge-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .or_else(|_| {
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("forge-device-fallback"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                ..Default::default()
            }))
        });

        let Ok((device, queue)) = device_res else {
            warn!("Failed to open wgpu device; running in CPU fallback mode");
            return;
        };

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: Default::default(),
        };
        surface.configure(&device, &config);

        let canvas_renderer = CanvasRenderer::new(&device, &queue, format, self.budget);
        let pathtracer = (device.limits().max_storage_buffers_per_shader_stage >= 1)
            .then(|| PathTracerEngine::new(&device));
        let egui_renderer =
            EguiRenderer::new(&device, format, egui_wgpu::RendererOptions::default());

        self.gpu = Some(GpuState {
            surface,
            device,
            queue,
            config,
            canvas_renderer,
            pathtracer,
            egui_renderer,
        });
    }

    fn screen_to_canvas(&self, screen_pos: Vec2) -> Option<Vec2> {
        let window = self.window.as_ref()?;
        let win_size = window.inner_size();
        let center = Vec2::new(win_size.width as f32 * 0.5, win_size.height as f32 * 0.5);
        Some(
            self.viewport
                .screen_to_canvas(screen_pos - center, self.doc.size),
        )
    }

    fn apply_stroke_sample(&mut self, screen_pos: Vec2, is_start: bool) {
        let Some(canvas_pos) = self.screen_to_canvas(screen_pos) else {
            return;
        };

        if self.active_tool == ToolKind::VectorPen {
            if self
                .doc
                .active_layer()
                .and_then(|l| l.as_vector())
                .is_none()
            {
                let idx = self.doc.layers.len() + 1;
                self.doc.add_vector_layer(format!("Vector {idx}"));
            }
            if let Some(layer) = self.doc.active_layer_mut()
                && let Some(vec_content) = layer.as_vector_mut()
            {
                if is_start || vec_content.paths.is_empty() {
                    let mut path = VectorPath::new(Some(self.brush.color), self.brush.size, None);
                    path.segments.push(PathSegment::MoveTo(canvas_pos));
                    vec_content.paths.push(path);
                } else if let Some(path) = vec_content.paths.last_mut() {
                    path.segments.push(PathSegment::LineTo(canvas_pos));
                }
                self.doc.modified = true;
                self.sync_all_allocated_tiles();
            }
            return;
        }

        if self.active_tool == ToolKind::Move {
            if let Some(prev) = self.last_move_canvas_pos {
                let delta = canvas_pos - prev;
                if let Some(layer) = self.doc.active_layer_mut()
                    && let Some(vec_content) = layer.as_vector_mut()
                {
                    vec_content.translate_all(delta);
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
            }
            self.last_move_canvas_pos = Some(canvas_pos);
            return;
        }

        let tool = self.active_tool;
        if tool == ToolKind::SelectRect {
            if is_start {
                self.selection_start_canvas = Some(canvas_pos);
                self.selection_canvas_rect = Some([canvas_pos.x, canvas_pos.y, 0.0, 0.0]);
            } else if let Some(start) = self.selection_start_canvas {
                let min_x = start.x.min(canvas_pos.x);
                let min_y = start.y.min(canvas_pos.y);
                let max_x = start.x.max(canvas_pos.x);
                let max_y = start.y.max(canvas_pos.y);
                self.selection_canvas_rect = Some([min_x, min_y, max_x - min_x, max_y - min_y]);
            }
            self.update_selection_screen_rect();
            return;
        }
        if tool == ToolKind::Fill {
            if is_start {
                let doc_size = self.doc.size;
                let current_frame = self.doc.timeline.current_frame;
                let fill_color = self.brush.color;
                let ref_rgba = forge_compositor::composite_document_rgba8(&self.doc);
                let needs_raster = self.doc.active_layer().is_some_and(|l| {
                    !matches!(
                        l.content,
                        LayerContent::Raster(_) | LayerContent::Animation(_)
                    )
                });
                if needs_raster {
                    self.doc.add_raster_layer("Fill Color");
                }
                if let Some(layer) = self.doc.active_layer_mut() {
                    let grid = match &mut layer.content {
                        LayerContent::Raster(g) => Some(g),
                        LayerContent::Animation(t) => Some(t.get_or_alloc_frame_mut(current_frame)),
                        _ => None,
                    };
                    if let Some(grid) = grid {
                        grid.flood_fill_with_reference(
                            doc_size,
                            &ref_rgba,
                            canvas_pos.x.floor() as i32,
                            canvas_pos.y.floor() as i32,
                            fill_color,
                            32,
                        );
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
            }
            return;
        }
        let doc_size = self.doc.size;
        let is_infinite = self.doc.infinite_canvas;
        let current_frame = self.doc.timeline.current_frame;
        if self
            .doc
            .active_layer()
            .is_some_and(|l| matches!(l.content, LayerContent::Vector(_)))
        {
            let idx = self.doc.layers.len() + 1;
            self.doc.add_raster_layer(format!("Paint {idx}"));
        }
        let Some(layer) = self.doc.active_layer_mut() else {
            return;
        };
        let grid = match &mut layer.content {
            LayerContent::Raster(g) => g,
            LayerContent::Animation(track) => track.get_or_alloc_frame_mut(current_frame),
            LayerContent::Vector(_) => return,
            LayerContent::Scene3D(scene) => {
                if scene.mode == InteractionMode3D::Sculpt {
                    if scene.sculpt_at_normalized(
                        canvas_pos.x / doc_size.width as f32,
                        canvas_pos.y / doc_size.height as f32,
                        doc_size,
                    ) {
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                } else if let Some(prev) = self.last_move_canvas_pos {
                    let delta = canvas_pos - prev;
                    scene.camera.yaw_deg =
                        (scene.camera.yaw_deg - delta.x * 0.4).clamp(-180.0, 180.0);
                    scene.camera.pitch_deg =
                        (scene.camera.pitch_deg + delta.y * 0.4).clamp(-80.0, 80.0);
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                self.last_move_canvas_pos = Some(canvas_pos);
                return;
            }
        };

        // Snapshot tiles before first modification in this stroke
        let est_radius = (self.brush.size * 0.5).ceil() as i32 + 2;
        let bound_opt = (!is_infinite).then_some(doc_size);
        let est_rect = match bound_opt {
            Some(c) => forge_core::DirtyRect::clamped(
                canvas_pos.x as i32 - est_radius,
                canvas_pos.y as i32 - est_radius,
                canvas_pos.x as i32 + est_radius,
                canvas_pos.y as i32 + est_radius,
                c,
            ),
            None => forge_core::DirtyRect::unbounded(
                canvas_pos.x as i32 - est_radius,
                canvas_pos.y as i32 - est_radius,
                canvas_pos.x as i32 + est_radius,
                canvas_pos.y as i32 + est_radius,
            ),
        };
        if let Some(rect) = est_rect {
            for coord in rect.touched_tiles() {
                self.active_stroke_before
                    .entry(coord)
                    .or_insert_with(|| grid.get_tile(coord).cloned());
            }
        }

        let touched = self.stroke_state.apply_tool_sample_bounded(
            grid,
            bound_opt,
            PointerSample::from_mouse(canvas_pos),
            self.brush,
            tool,
        );

        if !touched.is_empty() {
            self.doc.modified = true;
            let coords: Vec<_> = touched.into_iter().collect();
            self.sync_gpu_tiles(&coords);
        }
    }

    fn finish_stroke(&mut self) {
        self.stroke_state.end_stroke();
        if self.active_stroke_before.is_empty() {
            return;
        }
        let Some(layer_id) = self.doc.active_layer_id else {
            self.active_stroke_before.clear();
            return;
        };
        let Some(grid) = self.doc.active_layer().and_then(|l| l.as_raster()) else {
            self.active_stroke_before.clear();
            return;
        };

        let tiles: Vec<TileDelta> = self
            .active_stroke_before
            .drain()
            .map(|(coord, before)| TileDelta {
                coord,
                before,
                after: grid.get_tile(coord).cloned(),
            })
            .collect();

        self.history.push(StrokeDeltaCommand { layer_id, tiles });
    }

    fn sync_gpu_tiles(&mut self, coords: &[TileCoord]) {
        self.pending_dirty_tiles.extend(coords.iter().copied());
    }

    fn perform_undo(&mut self) {
        let (touched, full_resync) = self.history.undo_universal(&mut self.doc);
        if full_resync {
            self.sync_all_allocated_tiles();
        } else {
            self.sync_gpu_tiles(&touched);
        }
    }

    fn perform_redo(&mut self) {
        let (touched, full_resync) = self.history.redo_universal(&mut self.doc);
        if full_resync {
            self.sync_all_allocated_tiles();
        } else {
            self.sync_gpu_tiles(&touched);
        }
    }

    fn sync_all_allocated_tiles(&mut self) {
        let mut coords = HashSet::new();
        let current_frame = self.doc.timeline.current_frame;
        for layer in &self.doc.layers {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            match &layer.content {
                LayerContent::Raster(grid) => {
                    coords.extend(grid.iter_tiles().map(|(c, _)| *c));
                }
                LayerContent::Vector(vec) => {
                    let temp = forge_vector::rasterize_vector_to_grid(vec, self.doc.size);
                    coords.extend(temp.iter_tiles().map(|(c, _)| *c));
                }
                LayerContent::Scene3D(scene) => {
                    let temp = render_scene3d_to_grid(scene, self.doc.size);
                    coords.extend(temp.iter_tiles().map(|(c, _)| *c));
                }
                LayerContent::Animation(track) => {
                    if let Some(grid) = track.get_frame(current_frame) {
                        coords.extend(grid.iter_tiles().map(|(c, _)| *c));
                    }
                    if !self.doc.timeline.is_playing {
                        if let Some(pin) = self.doc.timeline.pinned_ref_frame
                            && let Some(ref_grid) = track.get_frame(pin)
                        {
                            coords.extend(ref_grid.iter_tiles().map(|(c, _)| *c));
                        }
                        if self.doc.timeline.onion_skin_enabled {
                            if current_frame > 0
                                && let Some(prev) = track.get_frame(current_frame - 1)
                            {
                                coords.extend(prev.iter_tiles().map(|(c, _)| *c));
                            }
                            if let Some(next) = track.get_frame(current_frame + 1) {
                                coords.extend(next.iter_tiles().map(|(c, _)| *c));
                            }
                        }
                    }
                }
            }
        }
        if let Some(gpu) = &mut self.gpu {
            gpu.canvas_renderer.retain_tiles(&coords);
        }
        self.pending_dirty_tiles.extend(coords);
    }

    fn handle_commands(&mut self, commands: Vec<UiCommand>) {
        for cmd in commands {
            match cmd {
                UiCommand::NewDocument { width, height } => {
                    if let Ok(doc) = Document::new("Untitled", width, height) {
                        self.doc = doc;
                        self.project_path = None;
                        self.history = HistoryStack::new(self.budget.max_history_steps);
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::NewInfiniteDocument => {
                    if let Ok(doc) = Document::new_infinite("Infinite Canvas") {
                        self.doc = doc;
                        self.project_path = None;
                        self.history = HistoryStack::new(self.budget.max_history_steps);
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::ToggleInfiniteCanvas => {
                    self.doc.infinite_canvas = !self.doc.infinite_canvas;
                    self.doc.modified = true;
                }
                UiCommand::SaveProject => self.save_project_dialog(),
                UiCommand::LoadProject => self.load_project_dialog(),
                UiCommand::ExportPng => self.export_png_dialog(),
                UiCommand::ExportOra => {
                    let default_name =
                        format!("{}.ora", self.doc.name.to_lowercase().replace(' ', "_"));
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("OpenRaster", &["ora"])
                        .set_file_name(&default_name)
                        .save_file()
                    {
                        if let Err(err) = export_ora(&self.doc, &path) {
                            error!("Failed to export ORA: {err}");
                        } else {
                            info!("Exported OpenRaster to {}", path.display());
                        }
                    }
                }
                UiCommand::ImportOra => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("OpenRaster", &["ora"])
                        .pick_file()
                    {
                        match import_ora(&path) {
                            Ok(doc) => {
                                self.doc = doc;
                                self.project_path = None;
                                self.history = HistoryStack::new(self.budget.max_history_steps);
                                self.sync_all_allocated_tiles();
                            }
                            Err(err) => error!("Failed to import ORA: {err}"),
                        }
                    }
                }
                UiCommand::RecoverAutosave => match load_forge_project(&self.autosave_path) {
                    Ok(mut doc) => {
                        doc.modified = true;
                        self.doc = doc;
                        self.history = HistoryStack::new(self.budget.max_history_steps);
                        self.sync_all_allocated_tiles();
                        self.has_pending_autosave = false;
                        info!("Recovered autosave backup");
                    }
                    Err(err) => error!("Failed to recover autosave: {err}"),
                },
                UiCommand::DismissAutosave => {
                    clear_autosave(&self.autosave_path);
                    self.has_pending_autosave = false;
                }
                UiCommand::Undo => {
                    self.perform_undo();
                }
                UiCommand::Redo => {
                    self.perform_redo();
                }
                UiCommand::ResetView => {
                    self.viewport = ViewportTransform {
                        pan: Vec2::ZERO,
                        zoom: 0.75,
                    };
                }
                UiCommand::ZoomIn => {
                    self.viewport.set_zoom(self.viewport.zoom * 1.2);
                }
                UiCommand::ZoomOut => {
                    self.viewport.set_zoom(self.viewport.zoom / 1.2);
                }
                UiCommand::SelectTool(tool) => self.active_tool = tool,
                UiCommand::UpdateBrush(settings) => self.brush = settings,
                UiCommand::AddLayer => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    let idx = self.doc.layers.len() + 1;
                    self.doc.add_raster_layer(format!("Layer {idx}"));
                    self.history.push_layers_change(
                        bl,
                        ba,
                        self.doc.layers.clone(),
                        self.doc.active_layer_id,
                    );
                }
                UiCommand::AddVectorLayer => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    let idx = self.doc.layers.len() + 1;
                    self.doc.add_vector_layer(format!("Vector {idx}"));
                    self.history.push_layers_change(
                        bl,
                        ba,
                        self.doc.layers.clone(),
                        self.doc.active_layer_id,
                    );
                }
                UiCommand::AddAnimationLayer => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    let idx = self.doc.layers.len() + 1;
                    self.doc.add_animation_layer(format!("Anim {idx}"));
                    self.doc.timeline.onion_skin_enabled = true;
                    self.history.push_layers_change(
                        bl,
                        ba,
                        self.doc.layers.clone(),
                        self.doc.active_layer_id,
                    );
                    self.sync_all_allocated_tiles();
                }
                UiCommand::Add3DLayer => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    let idx = self.doc.layers.len() + 1;
                    self.doc.add_3d_layer(format!("3D Scene {idx}"));
                    self.history.push_layers_change(
                        bl,
                        ba,
                        self.doc.layers.clone(),
                        self.doc.active_layer_id,
                    );
                    self.sync_all_allocated_tiles();
                }
                UiCommand::Add3DPrimitive(prim) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        let n = scene.objects.len() + 1;
                        let mut obj = SceneObject3D::new(
                            format!("{} {n}", prim.label()),
                            prim,
                            self.brush.color,
                        );
                        obj.position.x = (n as f32 - 1.0) * 0.8;
                        scene.objects.push(obj);
                        scene.selected_index = scene.objects.len() - 1;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Update3DCamera {
                    yaw_deg,
                    pitch_deg,
                    distance,
                } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        scene.camera.yaw_deg = yaw_deg;
                        scene.camera.pitch_deg = pitch_deg;
                        scene.camera.distance = distance;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Update3DObject {
                    index,
                    pos,
                    rot_deg,
                    scale,
                    color,
                } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(index)
                    {
                        obj.position = glam::Vec3::from_array(pos);
                        obj.rotation_deg = glam::Vec3::from_array(rot_deg);
                        obj.scale = glam::Vec3::from_array(scale);
                        obj.color = color;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Select3DObject(idx) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && idx < scene.objects.len()
                    {
                        scene.selected_index = idx;
                    }
                }
                UiCommand::Duplicate3DObject(idx) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(src) = scene.objects.get(idx).cloned()
                    {
                        let mut copy = src;
                        copy.id = forge_core::EntityId::new();
                        copy.name = format!("{} Copy", copy.name);
                        copy.position.x += 0.9;
                        scene.objects.push(copy);
                        scene.selected_index = scene.objects.len() - 1;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Delete3DObject(idx) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && scene.objects.len() > 1
                        && idx < scene.objects.len()
                    {
                        scene.objects.remove(idx);
                        scene.selected_index = scene.selected_index.min(scene.objects.len() - 1);
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Update3DSceneFlags {
                    show_grid,
                    wireframe,
                } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        scene.show_grid = show_grid;
                        scene.wireframe = wireframe;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Render3DPathTraced { samples } => {
                    if let Some(scene) = self
                        .doc
                        .active_layer()
                        .and_then(|l| l.as_scene3d())
                        .cloned()
                        && let Some(gpu) = &self.gpu
                        && let Some(pathtracer) = &gpu.pathtracer
                    {
                        let w = self.doc.size.width.min(1280);
                        let h = self.doc.size.height.min(720);
                        if let Some(rgba) = pathtracer.render_scene_to_rgba8(
                            &gpu.device,
                            &gpu.queue,
                            &scene,
                            w,
                            h,
                            samples,
                            3,
                            42,
                        ) {
                            let _ = self.doc.add_raster_layer("Cycles Path Trace");
                            if let Some(grid) =
                                self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                            {
                                for ty in 0..h.div_ceil(256) {
                                    for tx in 0..w.div_ceil(256) {
                                        let tile = grid.get_or_alloc_tile_mut(TileCoord {
                                            x: tx as i32,
                                            y: ty as i32,
                                        });
                                        let y_end = ((ty + 1) * 256).min(h);
                                        let x_end = ((tx + 1) * 256).min(w);
                                        for y in (ty * 256)..y_end {
                                            for x in (tx * 256)..x_end {
                                                let idx = ((y * w + x) * 4) as usize;
                                                tile.set_pixel(
                                                    x % 256,
                                                    y % 256,
                                                    forge_color::ColorRgba8::new(
                                                        rgba[idx],
                                                        rgba[idx + 1],
                                                        rgba[idx + 2],
                                                        rgba[idx + 3],
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            self.doc.modified = true;
                            self.sync_all_allocated_tiles();
                            tracing::info!("Path traced {w}x{h} at {samples} spp");
                        }
                    }
                }
                UiCommand::ApplyNodeGraphToRaster => {
                    let w = self.doc.size.width.min(1280);
                    let h = self.doc.size.height.min(720);
                    let _ = self.doc.add_raster_layer("Node Texture");
                    if let Some(grid) = self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                    {
                        for ty in 0..h.div_ceil(256) {
                            for tx in 0..w.div_ceil(256) {
                                let tile = grid.get_or_alloc_tile_mut(TileCoord {
                                    x: tx as i32,
                                    y: ty as i32,
                                });
                                let y_end = ((ty + 1) * 256).min(h);
                                let x_end = ((tx + 1) * 256).min(w);
                                for y in (ty * 256)..y_end {
                                    for x in (tx * 256)..x_end {
                                        let rgba = self.ui_state.node_graph.evaluate_output(
                                            x as f32 / w as f32,
                                            y as f32 / h as f32,
                                        );
                                        tile.set_pixel(
                                            x % 256,
                                            y % 256,
                                            forge_color::ColorRgba8::new(
                                                (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                                                (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                                                (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                                                (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::ApplyNodeGraphTo3DMaterial => {
                    let sample = self.ui_state.node_graph.evaluate_output(0.5, 0.5);
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        let idx = scene.selected_index;
                        if let Some(obj) = scene.objects.get_mut(idx) {
                            obj.color = forge_color::ColorRgba8::new(
                                (sample[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                                (sample[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                                (sample[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                                255,
                            );
                            self.doc.modified = true;
                            self.sync_all_allocated_tiles();
                        }
                    }
                }
                UiCommand::TraceActiveLayerToAnime => {
                    let w = self.doc.size.width;
                    let h = self.doc.size.height;
                    let size = self.doc.size;
                    let flat = forge_compositor::composite_document_rgba8(&self.doc);
                    let cel_rgba = forge_vector::posterize_rgba8_cel_shade(&flat, 4);
                    self.doc.add_raster_layer("Anime Cel Color");
                    if let Some(grid) = self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                    {
                        grid.blit_rgba8(size, &cel_rgba, w, h);
                    }
                    let traced = forge_vector::trace_rgba8_to_anime_vectors(
                        &flat,
                        w,
                        h,
                        forge_vector::TraceOptions::default(),
                    );
                    self.doc.add_vector_layer("Anime Ink Trace");
                    if let Some(vec_layer) =
                        self.doc.active_layer_mut().and_then(|l| l.as_vector_mut())
                    {
                        *vec_layer = traced;
                    }
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::ImportHubAsset { title, obj_data } => {
                    if let Some(prim) = import_obj_str(&obj_data) {
                        if self
                            .doc
                            .active_layer()
                            .and_then(|l| l.as_scene3d())
                            .is_none()
                        {
                            self.doc.add_3d_layer("3D Studio");
                        }
                        if let Some(layer) = self.doc.active_layer_mut()
                            && let Some(scene) = layer.as_scene3d_mut()
                        {
                            scene.objects.push(SceneObject3D::new(
                                title,
                                prim,
                                forge_color::ColorRgba8::new(200, 200, 210, 255),
                            ));
                            scene.selected_index = scene.objects.len().saturating_sub(1);
                            self.doc.modified = true;
                            self.sync_all_allocated_tiles();
                        }
                    }
                }
                UiCommand::RunAiDraw { config, prompt } => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let w = self.doc.size.width;
                    let h = self.doc.size.height;
                    self.ui_state.ai_status = "AI thinking in background...".to_owned();
                    self.ai_rx = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(forge_core::execute_ai_prompt(&config, &prompt, w, h));
                    });
                }
                UiCommand::ApplyAiPlan(plan) => {
                    let size = self.doc.size;
                    for action in plan.actions {
                        match action {
                            forge_core::AiDrawAction::AddLayer { name, blend_mode } => {
                                let id = self.doc.add_raster_layer(name);
                                let bm = match blend_mode
                                    .as_deref()
                                    .unwrap_or("normal")
                                    .to_lowercase()
                                    .as_str()
                                {
                                    "multiply" => forge_color::BlendMode::Multiply,
                                    "screen" => forge_color::BlendMode::Screen,
                                    "overlay" => forge_color::BlendMode::Overlay,
                                    "add" => forge_color::BlendMode::Add,
                                    _ => forge_color::BlendMode::Normal,
                                };
                                let _ = self.doc.set_layer_blend_mode(id, bm);
                            }
                            forge_core::AiDrawAction::AddAnimationLayer {
                                name,
                                fps,
                                frame_count,
                                onion_skin,
                                blend_mode: _,
                            } => {
                                if let Some(f) = fps {
                                    self.doc.timeline.fps = f.clamp(1.0, 120.0);
                                }
                                if let Some(fc) = frame_count {
                                    self.doc.timeline.frame_count = fc.max(1);
                                }
                                if let Some(os) = onion_skin {
                                    self.doc.timeline.onion_skin_enabled = os;
                                }
                                self.doc.add_animation_layer(name);
                            }
                            forge_core::AiDrawAction::SetFrame { frame } => {
                                if frame >= self.doc.timeline.frame_count {
                                    self.doc.timeline.frame_count = frame + 1;
                                }
                                self.doc.timeline.current_frame = frame;
                            }
                            forge_core::AiDrawAction::ImportImage {
                                path,
                                layer_name,
                                blend_mode: _,
                            } => {
                                if let Ok(img) = image::open(&path) {
                                    let rgba = img.to_rgba8();
                                    let (iw, ih) = rgba.dimensions();
                                    let name =
                                        layer_name.unwrap_or_else(|| "Imported BG".to_owned());
                                    self.doc.add_raster_layer(name);
                                    if let Some(grid) =
                                        self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                    {
                                        grid.blit_rgba8(size, rgba.as_raw(), iw, ih);
                                    }
                                }
                            }
                            forge_core::AiDrawAction::LinearGradient {
                                from,
                                to,
                                color_start,
                                color_end,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    grid.fill_linear_gradient(
                                        size,
                                        from,
                                        to,
                                        forge_color::ColorRgba8::new(
                                            color_start[0],
                                            color_start[1],
                                            color_start[2],
                                            color_start[3],
                                        ),
                                        forge_color::ColorRgba8::new(
                                            color_end[0],
                                            color_end[1],
                                            color_end[2],
                                            color_end[3],
                                        ),
                                    );
                                }
                            }
                            forge_core::AiDrawAction::RadialGradient {
                                cx,
                                cy,
                                radius,
                                inner_color,
                                outer_color,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    grid.fill_radial_gradient(
                                        size,
                                        cx,
                                        cy,
                                        radius,
                                        forge_color::ColorRgba8::new(
                                            inner_color[0],
                                            inner_color[1],
                                            inner_color[2],
                                            inner_color[3],
                                        ),
                                        forge_color::ColorRgba8::new(
                                            outer_color[0],
                                            outer_color[1],
                                            outer_color[2],
                                            outer_color[3],
                                        ),
                                    );
                                }
                            }
                            forge_core::AiDrawAction::Rect {
                                x,
                                y,
                                width,
                                height,
                                color,
                                filled,
                                stroke_width,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    grid.draw_rect(
                                        size,
                                        x,
                                        y,
                                        width,
                                        height,
                                        forge_color::ColorRgba8::new(
                                            color[0], color[1], color[2], color[3],
                                        ),
                                        filled,
                                        stroke_width,
                                    );
                                }
                            }
                            forge_core::AiDrawAction::Polygon {
                                points,
                                color,
                                filled,
                                stroke_width,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    grid.draw_polygon(
                                        size,
                                        &points,
                                        forge_color::ColorRgba8::new(
                                            color[0], color[1], color[2], color[3],
                                        ),
                                        filled,
                                        stroke_width,
                                    );
                                }
                            }
                            forge_core::AiDrawAction::Stroke {
                                points,
                                color,
                                size: brush_size,
                                opacity,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    let mut stroke = StrokeState::default();
                                    let settings = BrushSettings {
                                        size: brush_size.max(1.0),
                                        opacity: opacity.clamp(0.05, 1.0),
                                        hardness: 0.85,
                                        spacing: 0.25,
                                        color: forge_color::ColorRgba8::new(
                                            color[0], color[1], color[2], color[3],
                                        ),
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
                            forge_core::AiDrawAction::Circle {
                                cx,
                                cy,
                                radius,
                                color,
                                filled: _,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_raster())
                                    .is_none()
                                {
                                    self.doc.add_raster_layer("AI Art");
                                }
                                if let Some(grid) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_raster_mut())
                                {
                                    grid.stamp_brush_dab(
                                        size,
                                        cx,
                                        cy,
                                        radius.max(1.0),
                                        forge_color::ColorRgba8::new(
                                            color[0], color[1], color[2], color[3],
                                        ),
                                        1.0,
                                        false,
                                    );
                                }
                            }
                            forge_core::AiDrawAction::Add3DPrimitive {
                                primitive,
                                name,
                                color,
                                position,
                            } => {
                                if self
                                    .doc
                                    .active_layer()
                                    .and_then(|l| l.as_scene3d())
                                    .is_none()
                                {
                                    self.doc.add_3d_layer("AI 3D Scene");
                                }
                                let prim = match primitive.to_lowercase().as_str() {
                                    "sphere" => forge_3d::MeshPrimitive::Sphere,
                                    "cylinder" => forge_3d::MeshPrimitive::Cylinder,
                                    "cone" => forge_3d::MeshPrimitive::Cone,
                                    "torus" => forge_3d::MeshPrimitive::Torus,
                                    "plane" => forge_3d::MeshPrimitive::Plane,
                                    _ => forge_3d::MeshPrimitive::Cube,
                                };
                                if let Some(scene) =
                                    self.doc.active_layer_mut().and_then(|l| l.as_scene3d_mut())
                                {
                                    let mut obj = SceneObject3D::new(
                                        name,
                                        prim,
                                        forge_color::ColorRgba8::new(
                                            color[0], color[1], color[2], color[3],
                                        ),
                                    );
                                    obj.position = glam::Vec3::from_array(position);
                                    scene.objects.push(obj);
                                    scene.selected_index = scene.objects.len().saturating_sub(1);
                                }
                            }
                        }
                    }
                    self.ui_state.ai_status = if plan.summary.is_empty() {
                        "AI drawing applied to canvas.".to_owned()
                    } else {
                        plan.summary
                    };
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::Set3DMode(mode) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        scene.mode = mode;
                    }
                }
                UiCommand::Subdivide3DObject(idx) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(idx)
                    {
                        obj.ensure_mesh_mut().subdivide_once();
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Extrude3DFace { index, distance } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(index)
                    {
                        obj.ensure_mesh_mut().extrude_face(0, distance);
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Toggle3DModifier { index, modifier } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(index)
                    {
                        if let Some(pos) = obj.modifiers.iter().position(|m| *m == modifier) {
                            obj.modifiers.remove(pos);
                        } else {
                            obj.modifiers.push(modifier);
                        }
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Update3DSculpt {
                    mode,
                    radius,
                    strength,
                } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        scene.sculpt_mode = mode;
                        scene.sculpt_radius = radius;
                        scene.sculpt_strength = strength;
                    }
                }
                UiCommand::Keyframe3DObject(idx) => {
                    let frame = self.doc.timeline.current_frame;
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(idx)
                    {
                        obj.insert_keyframe(frame);
                        self.doc.modified = true;
                    }
                }
                UiCommand::Update3DMaterial {
                    index,
                    metallic,
                    roughness,
                    emission,
                    toon_shading,
                } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(index)
                    {
                        obj.material.metallic = metallic;
                        obj.material.roughness = roughness;
                        obj.material.emission = emission;
                        obj.material.toon_shading = toon_shading;
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::SetCamera2DKeyframe {
                    pan_x,
                    pan_y,
                    zoom,
                    shake,
                } => {
                    let f = self.doc.timeline.current_frame;
                    self.doc
                        .timeline
                        .insert_camera_keyframe(f, [pan_x, pan_y], zoom, shake);
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::ToggleBeatMarker => {
                    let f = self.doc.timeline.current_frame;
                    self.doc.timeline.toggle_beat_marker(f);
                    self.doc.modified = true;
                }
                UiCommand::Add3DBone(idx) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(idx)
                    {
                        obj.bones.push(Bone3D::default());
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Bend3DBone { obj_index, rot_deg } => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                        && let Some(obj) = scene.objects.get_mut(obj_index)
                        && let Some(bone) = obj.bones.first_mut()
                    {
                        bone.rotation_deg = glam::Vec3::from_array(rot_deg);
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::Toggle3DParticles(enabled) => {
                    if let Some(layer) = self.doc.active_layer_mut()
                        && let Some(scene) = layer.as_scene3d_mut()
                    {
                        scene.particles.enabled = enabled;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::ExportSvg => self.export_svg_dialog(),
                UiCommand::ImportSvg => self.import_svg_dialog(),
                UiCommand::ImportSvgSequence => self.import_svg_sequence_dialog(),
                UiCommand::ImportImage => self.import_image_dialog(),
                UiCommand::FillLinearGradient => {
                    let size = self.doc.size;
                    let top = self.brush.color;
                    let bottom = forge_color::ColorRgba8::new(242, 128, 92, 255);
                    let frame = self.doc.timeline.current_frame;
                    let is_paintable = self.doc.active_layer().is_some_and(|l| {
                        matches!(
                            l.content,
                            LayerContent::Raster(_) | LayerContent::Animation(_)
                        )
                    });
                    if !is_paintable {
                        self.doc.add_raster_layer("Gradient Sky");
                    }
                    if let Some(layer) = self.doc.active_layer_mut() {
                        match &mut layer.content {
                            LayerContent::Raster(grid) => {
                                grid.fill_linear_gradient(
                                    size,
                                    [0.0, 0.0],
                                    [0.0, size.height as f32],
                                    top,
                                    bottom,
                                );
                            }
                            LayerContent::Animation(track) => {
                                track.get_or_alloc_frame_mut(frame).fill_linear_gradient(
                                    size,
                                    [0.0, 0.0],
                                    [0.0, size.height as f32],
                                    top,
                                    bottom,
                                );
                            }
                            _ => {}
                        }
                    }
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::ExportGif => self.export_gif_dialog(),
                UiCommand::ExportPngSequence => self.export_png_seq_dialog(),
                UiCommand::TogglePlayback => {
                    self.doc.timeline.is_playing = !self.doc.timeline.is_playing;
                    self.last_frame_time = Instant::now();
                    self.sync_all_allocated_tiles();
                }
                UiCommand::SetCurrentFrame(f) => {
                    let max_f = self.doc.timeline.frame_count.saturating_sub(1);
                    let next_f = f.min(max_f);
                    self.doc.timeline.current_frame = next_f;
                    for layer in &mut self.doc.layers {
                        if let Some(scene) = layer.as_scene3d_mut() {
                            scene.apply_keyframes_at_frame(next_f);
                        }
                    }
                    self.sync_all_allocated_tiles();
                }
                UiCommand::SetFps(fps) => {
                    self.doc.timeline.fps = fps.clamp(1.0, 60.0);
                    self.doc.modified = true;
                }
                UiCommand::SetFrameCount(count) => {
                    self.doc.timeline.frame_count = count.max(1);
                    if self.doc.timeline.current_frame >= self.doc.timeline.frame_count {
                        self.doc.timeline.current_frame = self.doc.timeline.frame_count - 1;
                    }
                    self.doc.modified = true;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::ToggleOnionSkin => {
                    self.doc.timeline.onion_skin_enabled = !self.doc.timeline.onion_skin_enabled;
                    self.sync_all_allocated_tiles();
                }
                UiCommand::TogglePinRefFrame => {
                    if self.doc.timeline.pinned_ref_frame.is_some() {
                        self.doc.timeline.pinned_ref_frame = None;
                    } else {
                        self.doc.timeline.pinned_ref_frame = Some(self.doc.timeline.current_frame);
                    }
                    self.sync_all_allocated_tiles();
                }
                UiCommand::SetLayerKeyframe {
                    offset_x,
                    offset_y,
                    scale,
                    rotation_deg,
                } => {
                    let f = self.doc.timeline.current_frame;
                    if let Some(layer) = self.doc.active_layer_mut() {
                        layer.insert_keyframe_2d(f, [offset_x, offset_y], scale, rotation_deg);
                        self.doc.modified = true;
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::DeleteLayer(id) => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    if self.doc.remove_layer(id).is_ok() {
                        self.history.push_layers_change(
                            bl,
                            ba,
                            self.doc.layers.clone(),
                            self.doc.active_layer_id,
                        );
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::SelectLayer(id) => {
                    self.doc.active_layer_id = Some(id);
                }
                UiCommand::RenameLayer { id, name } => {
                    let _ = self.doc.rename_layer(id, name);
                }
                UiCommand::ToggleLayerVisibility(id) => {
                    if let Some(layer) = self.doc.layers.iter().find(|l| l.id == id) {
                        let next = !layer.visible;
                        let _ = self.doc.set_layer_visibility(id, next);
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::SetLayerOpacity { id, opacity } => {
                    let _ = self.doc.set_layer_opacity(id, opacity);
                    self.sync_all_allocated_tiles();
                }
                UiCommand::SetLayerBlendMode { id, blend_mode } => {
                    let _ = self.doc.set_layer_blend_mode(id, blend_mode);
                    self.sync_all_allocated_tiles();
                }
                UiCommand::SetLayerClipped { id, clipped } => {
                    let _ = self.doc.set_layer_clipped(id, clipped);
                    self.sync_all_allocated_tiles();
                }
                UiCommand::MoveLayer { id, delta } => {
                    let bl = self.doc.layers.clone();
                    let ba = self.doc.active_layer_id;
                    if self.doc.move_layer(id, delta).is_ok() {
                        self.history.push_layers_change(
                            bl,
                            ba,
                            self.doc.layers.clone(),
                            self.doc.active_layer_id,
                        );
                        self.sync_all_allocated_tiles();
                    }
                }
                UiCommand::PreferencesChanged => {
                    self.prefs.save();
                }
            }
        }
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let Some(egui_state) = self.egui_state.as_mut() else {
            return;
        };

        let raw_input = egui_state.take_egui_input(&window);
        let scale = self.egui_ctx.pixels_per_point();
        let status = UiStatus {
            zoom: self.viewport.zoom,
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            cached_gpu_tiles: self
                .gpu
                .as_ref()
                .map_or(0, |g| g.canvas_renderer.cached_tile_count()),
            cpu_tile_bytes: self.doc.resident_raster_bytes(),
            is_cpu_fallback: self.gpu.is_none(),
            has_autosave: self.has_pending_autosave,
            cursor_pos: Some([self.cursor_screen.x / scale, self.cursor_screen.y / scale]),
        };

        let mut emitted_commands = Vec::new();
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            if !self.splash.done && !self.splash.frames.is_empty() {
                let elapsed = self.splash.started_at.elapsed().as_secs_f32();
                let frame_idx = (elapsed * 15.0) as usize;
                let skip_key = ui.input(|i| {
                    i.key_pressed(egui::Key::Escape)
                        || i.key_pressed(egui::Key::Space)
                        || i.key_pressed(egui::Key::Enter)
                });
                if frame_idx >= self.splash.frames.len() || skip_key {
                    self.splash.done = true;
                    self.splash.frames.clear();
                    self.splash.tex = None;
                } else {
                    let img = &self.splash.frames[frame_idx];
                    let tex = self.splash.tex.get_or_insert_with(|| {
                        ui.ctx().load_texture(
                            "forge_splash_tex",
                            img.clone(),
                            egui::TextureOptions::LINEAR,
                        )
                    });
                    tex.set(img.clone(), egui::TextureOptions::LINEAR);
                    let tex_id = tex.id();
                    let mut skip = false;

                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
                        .show(ui, |ui| {
                            let avail = ui.available_size();
                            let target_w = avail.x.min(avail.y * (16.0 / 9.0)) * 0.84;
                            let target_h = target_w * (9.0 / 16.0);
                            let pad_y = ((avail.y - target_h - 36.0) * 0.5).max(0.0);
                            ui.add_space(pad_y);
                            ui.vertical_centered(|ui| {
                                ui.image((tex_id, egui::vec2(target_w, target_h)));
                                ui.add_space(8.0);
                                if ui.button("Skip Intro (Space / Esc)").clicked() {
                                    skip = true;
                                }
                            });
                        });

                    if skip {
                        self.splash.done = true;
                        self.splash.frames.clear();
                        self.splash.tex = None;
                    }
                    return;
                }
            }

            emitted_commands = draw_editor_ui(
                ui,
                &self.doc,
                self.active_tool,
                &mut self.brush,
                status,
                &mut self.prefs,
                &mut self.ui_state,
            );
        });
        egui_state.handle_platform_output(&window, full_output.platform_output);
        self.handle_commands(emitted_commands);

        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        if !self.pending_dirty_tiles.is_empty() {
            let coords: Vec<TileCoord> = self.pending_dirty_tiles.drain().collect();
            gpu.canvas_renderer
                .sync_dirty_tiles(&gpu.device, &gpu.queue, &self.doc, &coords);
        }

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return;
            }
            other => {
                warn!("Surface acquire status: {other:?}");
                return;
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forge-frame-encoder"),
            });

        // 1. Render FORGE canvas tiles
        gpu.canvas_renderer.render_canvas(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &view,
            (gpu.config.width, gpu.config.height),
            &self.doc,
            self.viewport,
        );

        // 2. Render egui overlay
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };
        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let mut textures_delta = full_output.textures_delta;
        for (id, deltas) in &textures_delta.set {
            for delta in deltas {
                gpu.egui_renderer
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        gpu.egui_renderer.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &tris,
            &screen_desc,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge-egui-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass_static = pass.forget_lifetime();
            gpu.egui_renderer
                .render(&mut pass_static, &tris, &screen_desc);
        }

        for id in &textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }
        textures_delta.clear();

        gpu.queue.submit(std::iter::once(encoder.finish()));
        gpu.queue.present(frame);

        let any_particles_active = self
            .doc
            .layers
            .iter()
            .any(|l| l.as_scene3d().is_some_and(|s| s.particles.enabled));
        let needs_continuous_repaint = self.doc.timeline.is_playing
            || !self.splash.done
            || self.ai_rx.is_some()
            || any_particles_active
            || !self.pending_dirty_tiles.is_empty()
            || full_output
                .viewport_output
                .values()
                .any(|v| v.repaint_delay == Duration::ZERO);
        if needs_continuous_repaint {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for ForgeDesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title("FORGE 0.1 — Independent Creative Engine")
            .with_inner_size(LogicalSize::new(1280.0, 720.0))
            .with_maximized(true);
        if let Some(icon) = load_app_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create native window"),
        );

        let egui_state = EguiWinitState::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        self.egui_state = Some(egui_state);
        self.window = Some(window.clone());
        self.init_gpu(window);
        self.splash.started_at = Instant::now();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let (consumed_by_ui, egui_wants_repaint) = if let (Some(window), Some(egui_state)) =
            (self.window.as_ref(), self.egui_state.as_mut())
        {
            let resp = egui_state.on_window_event(window, &event);
            (resp.consumed, resp.repaint)
        } else {
            (false, false)
        };

        let mut request_redraw = egui_wants_repaint;

        match event {
            WindowEvent::CloseRequested => {
                self.prefs.save();
                clear_autosave(&self.autosave_path);
                event_loop.exit();
            }
            WindowEvent::DroppedFile(path) => {
                self.handle_dropped_file(&path);
            }
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.config.width = new_size.width.max(1);
                    gpu.config.height = new_size.height.max(1);
                    gpu.surface.configure(&gpu.device, &gpu.config);
                }
                request_redraw = true;
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                request_redraw = true;
                if let PhysicalKey::Code(code) = event.physical_key {
                    match code {
                        KeyCode::Space => self.space_held = true,
                        KeyCode::KeyB if !consumed_by_ui => self.active_tool = ToolKind::Brush,
                        KeyCode::KeyE if !consumed_by_ui => self.active_tool = ToolKind::Eraser,
                        KeyCode::KeyG if !consumed_by_ui => self.active_tool = ToolKind::Fill,
                        KeyCode::KeyM if !consumed_by_ui => self.active_tool = ToolKind::SelectRect,
                        KeyCode::KeyH if !consumed_by_ui => self.active_tool = ToolKind::Pan,
                        KeyCode::Delete | KeyCode::Backspace if !consumed_by_ui => {
                            self.clear_selection_pixels();
                        }
                        KeyCode::Escape if !consumed_by_ui => {
                            self.selection_canvas_rect = None;
                            self.ui_state.selection_screen_rect = None;
                        }
                        KeyCode::KeyZ
                            if self.modifiers.control_key() && self.modifiers.shift_key() =>
                        {
                            self.perform_redo();
                        }
                        KeyCode::KeyZ if self.modifiers.control_key() => {
                            self.perform_undo();
                        }
                        KeyCode::KeyY if self.modifiers.control_key() => {
                            self.perform_redo();
                        }
                        KeyCode::KeyK if self.modifiers.control_key() => {
                            self.ui_state.command_palette_open =
                                !self.ui_state.command_palette_open;
                        }
                        KeyCode::KeyS if self.modifiers.control_key() => {
                            self.save_project_dialog();
                        }
                        KeyCode::KeyO if self.modifiers.control_key() => {
                            self.load_project_dialog();
                        }
                        KeyCode::KeyE if self.modifiers.control_key() => {
                            self.export_png_dialog();
                        }
                        KeyCode::BracketLeft if !consumed_by_ui => {
                            self.brush.size = (self.brush.size - 4.0).max(2.0);
                        }
                        KeyCode::BracketRight if !consumed_by_ui => {
                            self.brush.size = (self.brush.size + 4.0).min(128.0);
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Released => {
                if let PhysicalKey::Code(KeyCode::Space) = event.physical_key {
                    self.space_held = false;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let pos = Vec2::new(position.x as f32, position.y as f32);
                self.cursor_screen = pos;
                let over_ui = consumed_by_ui || self.egui_ctx.is_pointer_over_egui();
                let is_panning = self.middle_mouse_down
                    || (self.left_mouse_down
                        && (self.space_held || self.active_tool == ToolKind::Pan));

                if is_panning {
                    if let Some(prev) = self.last_pan_pos {
                        self.viewport.pan += pos - prev;
                    }
                    self.last_pan_pos = Some(pos);
                    request_redraw = true;
                } else if self.left_mouse_down && !over_ui {
                    self.apply_stroke_sample(pos, false);
                    request_redraw = true;
                } else if !over_ui && self.active_tool != ToolKind::Pan {
                    request_redraw = true;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                request_redraw = true;
                let pressed = state == ElementState::Pressed;
                let over_ui = consumed_by_ui || self.egui_ctx.is_pointer_over_egui();
                match button {
                    MouseButton::Left => {
                        if pressed {
                            if !over_ui {
                                self.left_mouse_down = true;
                                if self.space_held || self.active_tool == ToolKind::Pan {
                                    self.last_pan_pos = Some(self.cursor_screen);
                                } else {
                                    self.apply_stroke_sample(self.cursor_screen, true);
                                }
                            }
                        } else {
                            self.left_mouse_down = false;
                            self.last_pan_pos = None;
                            self.last_move_canvas_pos = None;
                            self.finish_stroke();
                        }
                    }
                    MouseButton::Middle => {
                        self.middle_mouse_down = pressed;
                        self.last_pan_pos = pressed.then_some(self.cursor_screen);
                    }
                    MouseButton::Right if pressed && !over_ui => {
                        let scale = self.egui_ctx.pixels_per_point();
                        self.ui_state.context_menu_pos =
                            Some([self.cursor_screen.x / scale, self.cursor_screen.y / scale]);
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed_by_ui => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 24.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                let factor = if dy > 0.0 { 1.1 } else { 0.9 };
                self.viewport.set_zoom(self.viewport.zoom * factor);
                request_redraw = true;
            }
            WindowEvent::RedrawRequested => {
                if let Some(rx) = &self.ai_rx
                    && let Ok(res) = rx.try_recv()
                {
                    self.ai_rx = None;
                    match res {
                        Ok(plan) => self.handle_commands(vec![UiCommand::ApplyAiPlan(plan)]),
                        Err(e) => self.ui_state.ai_status = format!("AI Error: {e}"),
                    }
                }
                let dt = self.last_frame_time.elapsed().as_secs_f32();
                self.last_frame_time = Instant::now();
                if self.playback_clock.advance(dt, &mut self.doc.timeline) {
                    let f = self.doc.timeline.current_frame;
                    for layer in &mut self.doc.layers {
                        if let Some(scene) = layer.as_scene3d_mut() {
                            scene.apply_keyframes_at_frame(f);
                        }
                    }
                    self.sync_all_allocated_tiles();
                }
                let mut sim_stepped = false;
                for layer in &mut self.doc.layers {
                    if let Some(scene) = layer.as_scene3d_mut()
                        && scene.particles.enabled
                    {
                        scene.particles.step(dt);
                        sim_stepped = true;
                    }
                }
                if sim_stepped {
                    self.sync_all_allocated_tiles();
                }
                if self.doc.modified && self.last_autosave.elapsed() >= Duration::from_secs(15) {
                    if let Err(err) = write_autosave(&self.doc, &self.autosave_path) {
                        warn!("Autosave failed: {err}");
                    }
                    self.last_autosave = Instant::now();
                }
                self.render_frame();
            }
            _ => {}
        }

        if request_redraw && let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
