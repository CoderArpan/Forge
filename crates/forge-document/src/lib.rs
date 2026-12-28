//! Serializable document model for FORGE.
//!
//! Strictly independent of `forge-render` and windowing/UI crates.

use forge_3d::Scene3D;
use forge_animation::{AnimationTrack, TimelineConfig};
use forge_assets::AssetRef;
use forge_color::{BlendMode, ColorRgba8, ColorSpace};
use forge_core::{CanvasSize, EntityId, ForgeError, ForgeResult};
use forge_raster::TileGrid;
use forge_vector::VectorContent;
use serde::{Deserialize, Serialize};

/// Current `.forge` document schema version.
pub const DOCUMENT_SCHEMA_VERSION: u32 = 1;

/// Keyframed 2D transform for layer motion tweening across timeline frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LayerKeyframe2D {
    pub frame: u32,
    pub offset: [f32; 2],
    pub scale: f32,
    pub rotation_deg: f32,
}

/// Content payload of a layer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LayerContent {
    Raster(TileGrid),
    Vector(VectorContent),
    Animation(AnimationTrack),
    Scene3D(Scene3D),
}

/// A single layer in the document hierarchy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: EntityId,
    pub name: String,
    pub visible: bool,
    /// Opacity in `0.0..=1.0`.
    pub opacity: f32,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default)]
    pub clipped_to_below: bool,
    #[serde(default)]
    pub keyframes: Vec<LayerKeyframe2D>,
    pub content: LayerContent,
    /// Optional child layers for group hierarchy.
    pub children: Vec<Layer>,
}

impl Layer {
    /// Create a new empty raster layer.
    #[must_use]
    pub fn new_raster(name: impl Into<String>) -> Self {
        Self {
            id: EntityId::new(),
            name: name.into(),
            visible: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            clipped_to_below: false,
            keyframes: Vec::new(),
            content: LayerContent::Raster(TileGrid::new()),
            children: Vec::new(),
        }
    }

    /// Create a new empty vector layer.
    #[must_use]
    pub fn new_vector(name: impl Into<String>) -> Self {
        Self {
            id: EntityId::new(),
            name: name.into(),
            visible: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            clipped_to_below: false,
            keyframes: Vec::new(),
            content: LayerContent::Vector(VectorContent::default()),
            children: Vec::new(),
        }
    }

    /// Create a new empty animation cel layer.
    #[must_use]
    pub fn new_animation(name: impl Into<String>) -> Self {
        Self {
            id: EntityId::new(),
            name: name.into(),
            visible: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            clipped_to_below: false,
            keyframes: Vec::new(),
            content: LayerContent::Animation(AnimationTrack::default()),
            children: Vec::new(),
        }
    }

    /// Create a new 3D scene layer with a beginner starter cube.
    #[must_use]
    pub fn new_scene3d(name: impl Into<String>) -> Self {
        Self {
            id: EntityId::new(),
            name: name.into(),
            visible: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            clipped_to_below: false,
            keyframes: Vec::new(),
            content: LayerContent::Scene3D(Scene3D::default()),
            children: Vec::new(),
        }
    }

    /// Insert or update a 2D motion keyframe at `frame`.
    pub fn insert_keyframe_2d(
        &mut self,
        frame: u32,
        offset: [f32; 2],
        scale: f32,
        rotation_deg: f32,
    ) {
        if let Some(existing) = self.keyframes.iter_mut().find(|k| k.frame == frame) {
            existing.offset = offset;
            existing.scale = scale.max(0.05);
            existing.rotation_deg = rotation_deg;
        } else {
            self.keyframes.push(LayerKeyframe2D {
                frame,
                offset,
                scale: scale.max(0.05),
                rotation_deg,
            });
            self.keyframes.sort_by_key(|k| k.frame);
        }
    }

    /// Evaluate smoothstep-interpolated 2D transform `(offset_x, offset_y, scale, rotation_deg)` at `frame`.
    #[must_use]
    pub fn transform_at_frame(&self, frame: u32) -> ([f32; 2], f32, f32) {
        if self.keyframes.is_empty() {
            return ([0.0, 0.0], 1.0, 0.0);
        }
        if self.keyframes.len() == 1 || frame <= self.keyframes[0].frame {
            let k = self.keyframes[0];
            return (k.offset, k.scale, k.rotation_deg);
        }
        let last = self.keyframes[self.keyframes.len() - 1];
        if frame >= last.frame {
            return (last.offset, last.scale, last.rotation_deg);
        }
        for pair in self.keyframes.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if frame >= a.frame && frame <= b.frame {
                let span = (b.frame - a.frame).max(1) as f32;
                let t = (frame - a.frame) as f32 / span;
                let s = t * t * (3.0 - 2.0 * t);
                return (
                    [
                        a.offset[0] + (b.offset[0] - a.offset[0]) * s,
                        a.offset[1] + (b.offset[1] - a.offset[1]) * s,
                    ],
                    a.scale + (b.scale - a.scale) * s,
                    a.rotation_deg + (b.rotation_deg - a.rotation_deg) * s,
                );
            }
        }
        ([0.0, 0.0], 1.0, 0.0)
    }

    /// Access raster tiles if this is a raster layer.
    #[must_use]
    pub fn as_raster(&self) -> Option<&TileGrid> {
        match &self.content {
            LayerContent::Raster(grid) => Some(grid),
            LayerContent::Vector(_) | LayerContent::Animation(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Mutable access to raster tiles if this is a raster layer.
    pub fn as_raster_mut(&mut self) -> Option<&mut TileGrid> {
        match &mut self.content {
            LayerContent::Raster(grid) => Some(grid),
            LayerContent::Vector(_) | LayerContent::Animation(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Access vector paths if this is a vector layer.
    #[must_use]
    pub fn as_vector(&self) -> Option<&VectorContent> {
        match &self.content {
            LayerContent::Vector(vec) => Some(vec),
            LayerContent::Raster(_) | LayerContent::Animation(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Mutable access to vector paths if this is a vector layer.
    pub fn as_vector_mut(&mut self) -> Option<&mut VectorContent> {
        match &mut self.content {
            LayerContent::Vector(vec) => Some(vec),
            LayerContent::Raster(_) | LayerContent::Animation(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Access animation track if this is an animation layer.
    #[must_use]
    pub fn as_animation(&self) -> Option<&AnimationTrack> {
        match &self.content {
            LayerContent::Animation(track) => Some(track),
            LayerContent::Raster(_) | LayerContent::Vector(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Mutable access to animation track if this is an animation layer.
    pub fn as_animation_mut(&mut self) -> Option<&mut AnimationTrack> {
        match &mut self.content {
            LayerContent::Animation(track) => Some(track),
            LayerContent::Raster(_) | LayerContent::Vector(_) | LayerContent::Scene3D(_) => None,
        }
    }

    /// Access 3D scene if this is a 3D layer.
    #[must_use]
    pub fn as_scene3d(&self) -> Option<&Scene3D> {
        match &self.content {
            LayerContent::Scene3D(scene) => Some(scene),
            LayerContent::Raster(_) | LayerContent::Vector(_) | LayerContent::Animation(_) => None,
        }
    }

    /// Mutable access to 3D scene if this is a 3D layer.
    pub fn as_scene3d_mut(&mut self) -> Option<&mut Scene3D> {
        match &mut self.content {
            LayerContent::Scene3D(scene) => Some(scene),
            LayerContent::Raster(_) | LayerContent::Vector(_) | LayerContent::Animation(_) => None,
        }
    }
}

/// Top-level FORGE document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub schema_version: u32,
    pub id: EntityId,
    pub name: String,
    pub size: CanvasSize,
    #[serde(default)]
    pub infinite_canvas: bool,
    pub color_space: ColorSpace,
    pub background: ColorRgba8,
    pub layers: Vec<Layer>,
    pub active_layer_id: Option<EntityId>,
    pub timeline: TimelineConfig,
    pub assets: Vec<AssetRef>,
    #[serde(skip)]
    pub modified: bool,
}

impl Document {
    /// Create a new document with one default raster layer.
    pub fn new(name: impl Into<String>, width: u32, height: u32) -> ForgeResult<Self> {
        let size = CanvasSize::new(width, height)?;
        let base_layer = Layer::new_raster("Layer 1");
        let active_id = base_layer.id;
        Ok(Self {
            schema_version: DOCUMENT_SCHEMA_VERSION,
            id: EntityId::new(),
            name: name.into(),
            size,
            infinite_canvas: false,
            color_space: ColorSpace::Srgb,
            background: ColorRgba8::WHITE,
            layers: vec![base_layer],
            active_layer_id: Some(active_id),
            timeline: TimelineConfig::default(),
            assets: Vec::new(),
            modified: false,
        })
    }

    /// Create a new unbounded infinite-canvas document.
    pub fn new_infinite(name: impl Into<String>) -> ForgeResult<Self> {
        let mut doc = Self::new(name, 1280, 720)?;
        doc.infinite_canvas = true;
        Ok(doc)
    }

    /// Find the currently active layer immutably.
    #[must_use]
    pub fn active_layer(&self) -> Option<&Layer> {
        let id = self.active_layer_id?;
        self.layers.iter().find(|l| l.id == id)
    }

    /// Find the currently active layer mutably.
    pub fn active_layer_mut(&mut self) -> Option<&mut Layer> {
        let id = self.active_layer_id?;
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// Add a new raster layer on top and select it.
    pub fn add_raster_layer(&mut self, name: impl Into<String>) -> EntityId {
        let layer = Layer::new_raster(name);
        let id = layer.id;
        self.layers.push(layer);
        self.active_layer_id = Some(id);
        self.modified = true;
        id
    }

    /// Add a new vector layer on top and select it.
    pub fn add_vector_layer(&mut self, name: impl Into<String>) -> EntityId {
        let layer = Layer::new_vector(name);
        let id = layer.id;
        self.layers.push(layer);
        self.active_layer_id = Some(id);
        self.modified = true;
        id
    }

    /// Add a new frame-by-frame animation layer on top and select it.
    pub fn add_animation_layer(&mut self, name: impl Into<String>) -> EntityId {
        let layer = Layer::new_animation(name);
        let id = layer.id;
        self.layers.push(layer);
        self.active_layer_id = Some(id);
        self.modified = true;
        id
    }

    /// Add a new 3D scene layer on top and select it.
    pub fn add_3d_layer(&mut self, name: impl Into<String>) -> EntityId {
        let layer = Layer::new_scene3d(name);
        let id = layer.id;
        self.layers.push(layer);
        self.active_layer_id = Some(id);
        self.modified = true;
        id
    }

    /// Delete a layer by ID (keeps at least one layer).
    pub fn remove_layer(&mut self, id: EntityId) -> ForgeResult<()> {
        if self.layers.len() <= 1 {
            return Err(ForgeError::NotFound(
                "cannot delete the last remaining layer".to_owned(),
            ));
        }
        let pos = self
            .layers
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        self.layers.remove(pos);
        if self.active_layer_id == Some(id) {
            self.active_layer_id = self.layers.last().map(|l| l.id);
        }
        self.modified = true;
        Ok(())
    }

    /// Rename a layer.
    pub fn rename_layer(&mut self, id: EntityId, name: impl Into<String>) -> ForgeResult<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        layer.name = name.into();
        self.modified = true;
        Ok(())
    }

    /// Set layer visibility.
    pub fn set_layer_visibility(&mut self, id: EntityId, visible: bool) -> ForgeResult<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        layer.visible = visible;
        self.modified = true;
        Ok(())
    }

    /// Set layer opacity (`0.0..=1.0`).
    pub fn set_layer_opacity(&mut self, id: EntityId, opacity: f32) -> ForgeResult<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        layer.opacity = opacity.clamp(0.0, 1.0);
        self.modified = true;
        Ok(())
    }

    /// Set layer blend mode.
    pub fn set_layer_blend_mode(&mut self, id: EntityId, blend_mode: BlendMode) -> ForgeResult<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        layer.blend_mode = blend_mode;
        self.modified = true;
        Ok(())
    }

    /// Toggle whether a layer is clipped to the alpha of the layer below it.
    pub fn set_layer_clipped(&mut self, id: EntityId, clipped: bool) -> ForgeResult<()> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        layer.clipped_to_below = clipped;
        self.modified = true;
        Ok(())
    }

    /// Move a layer up or down in the stack (`delta = -1` down, `+1` up).
    pub fn move_layer(&mut self, id: EntityId, delta: isize) -> ForgeResult<()> {
        let idx = self
            .layers
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| ForgeError::NotFound(id.to_string()))?;
        let target = (idx as isize + delta).clamp(0, self.layers.len() as isize - 1) as usize;
        if target != idx {
            let layer = self.layers.remove(idx);
            self.layers.insert(target, layer);
            self.modified = true;
        }
        Ok(())
    }

    /// Total resident CPU raster memory across all layers in bytes.
    #[must_use]
    pub fn resident_raster_bytes(&self) -> usize {
        self.layers
            .iter()
            .map(|l| match &l.content {
                LayerContent::Raster(g) => g.resident_bytes(),
                LayerContent::Animation(t) => t.resident_bytes(),
                LayerContent::Vector(_) | LayerContent::Scene3D(_) => 0,
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_layer_lifecycle() {
        let mut doc = Document::new("Test", 1280, 720).unwrap();
        assert_eq!(doc.layers.len(), 1);
        let l2 = doc.add_raster_layer("Ink");
        assert_eq!(doc.layers.len(), 2);
        doc.move_layer(l2, -1).unwrap();
        assert_eq!(doc.layers[0].id, l2);
        doc.remove_layer(l2).unwrap();
        assert_eq!(doc.layers.len(), 1);
    }
}
