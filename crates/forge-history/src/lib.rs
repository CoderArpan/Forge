//! Universal delta + snapshot undo/redo history for FORGE.
//!
//! Raster strokes store only modified 256x256 tile deltas; structural, vector,
//! and 3D operations store reversible layer snapshots.

use forge_core::{EntityId, TileCoord};
use forge_document::{Document, Layer};
use forge_raster::RasterTile;
use std::collections::VecDeque;

/// Before/after state of a single modified tile.
#[derive(Debug, Clone)]
pub struct TileDelta {
    pub coord: TileCoord,
    pub before: Option<RasterTile>,
    pub after: Option<RasterTile>,
}

/// A reversible stroke command targeting a single raster layer.
#[derive(Debug, Clone)]
pub struct StrokeDeltaCommand {
    pub layer_id: EntityId,
    pub tiles: Vec<TileDelta>,
}

/// Any undoable operation in FORGE.
#[derive(Debug, Clone)]
pub enum HistoryEntry {
    RasterStroke(StrokeDeltaCommand),
    DocumentLayers {
        before_layers: Vec<Layer>,
        before_active: Option<EntityId>,
        after_layers: Vec<Layer>,
        after_active: Option<EntityId>,
    },
}

/// Bounded universal undo/redo stack.
#[derive(Debug)]
pub struct HistoryStack {
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    max_steps: usize,
}

impl HistoryStack {
    /// Create a history stack bounded by `max_steps`.
    #[must_use]
    pub fn new(max_steps: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_steps: max_steps.max(1),
        }
    }

    /// Record a completed raster stroke delta, clearing any redo branch.
    pub fn push(&mut self, cmd: StrokeDeltaCommand) {
        if cmd.tiles.is_empty() {
            return;
        }
        self.push_entry(HistoryEntry::RasterStroke(cmd));
    }

    /// Record a structural, vector, or 3D document change.
    pub fn push_layers_change(
        &mut self,
        before_layers: Vec<Layer>,
        before_active: Option<EntityId>,
        after_layers: Vec<Layer>,
        after_active: Option<EntityId>,
    ) {
        self.push_entry(HistoryEntry::DocumentLayers {
            before_layers,
            before_active,
            after_layers,
            after_active,
        });
    }

    fn push_entry(&mut self, entry: HistoryEntry) {
        if self.undo_stack.len() >= self.max_steps {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(entry);
        self.redo_stack.clear();
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Undo the most recent entry, returning `(touched_tiles, needs_full_resync)`.
    pub fn undo_universal(&mut self, doc: &mut Document) -> (Vec<TileCoord>, bool) {
        let Some(entry) = self.undo_stack.pop_back() else {
            return (Vec::new(), false);
        };
        let res = match &entry {
            HistoryEntry::RasterStroke(cmd) => (
                apply_tile_deltas(doc, cmd.layer_id, &cmd.tiles, true),
                false,
            ),
            HistoryEntry::DocumentLayers {
                before_layers,
                before_active,
                ..
            } => {
                doc.layers = before_layers.clone();
                doc.active_layer_id = *before_active;
                doc.modified = true;
                (Vec::new(), true)
            }
        };
        self.redo_stack.push(entry);
        res
    }

    /// Redo the most recently undone entry, returning `(touched_tiles, needs_full_resync)`.
    pub fn redo_universal(&mut self, doc: &mut Document) -> (Vec<TileCoord>, bool) {
        let Some(entry) = self.redo_stack.pop() else {
            return (Vec::new(), false);
        };
        let res = match &entry {
            HistoryEntry::RasterStroke(cmd) => (
                apply_tile_deltas(doc, cmd.layer_id, &cmd.tiles, false),
                false,
            ),
            HistoryEntry::DocumentLayers {
                after_layers,
                after_active,
                ..
            } => {
                doc.layers = after_layers.clone();
                doc.active_layer_id = *after_active;
                doc.modified = true;
                (Vec::new(), true)
            }
        };
        self.undo_stack.push_back(entry);
        res
    }

    /// Undo the most recent stroke, returning touched tile coordinates.
    pub fn undo(&mut self, doc: &mut Document) -> Vec<TileCoord> {
        self.undo_universal(doc).0
    }

    /// Redo the most recently undone stroke, returning touched tile coordinates.
    pub fn redo(&mut self, doc: &mut Document) -> Vec<TileCoord> {
        self.redo_universal(doc).0
    }
}

fn apply_tile_deltas(
    doc: &mut Document,
    layer_id: EntityId,
    deltas: &[TileDelta],
    use_before: bool,
) -> Vec<TileCoord> {
    let mut touched = Vec::with_capacity(deltas.len());
    let Some(layer) = doc.layers.iter_mut().find(|l| l.id == layer_id) else {
        return touched;
    };
    let Some(grid) = layer.as_raster_mut() else {
        return touched;
    };

    for delta in deltas {
        let target = if use_before {
            &delta.before
        } else {
            &delta.after
        };
        match target {
            Some(tile_data) => {
                let tile = grid.get_or_alloc_tile_mut(delta.coord);
                tile.pixels.copy_from_slice(&tile_data.pixels);
            }
            None => {
                if let Some(tile) = grid.get_tile(delta.coord)
                    && !tile.is_empty()
                {
                    let tile_mut = grid.get_or_alloc_tile_mut(delta.coord);
                    tile_mut.pixels.fill(0);
                }
            }
        }
        touched.push(delta.coord);
    }
    grid.prune_empty_tiles();
    doc.modified = true;
    touched
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_color::ColorRgba8;

    #[test]
    fn undo_redo_restores_tile_delta() {
        let mut doc = Document::new("HistoryTest", 512, 512).unwrap();
        let layer_id = doc.active_layer_id.unwrap();
        let coord = TileCoord { x: 0, y: 0 };

        let before = doc
            .active_layer()
            .unwrap()
            .as_raster()
            .unwrap()
            .get_tile(coord)
            .cloned();
        assert!(before.is_none());

        let size = doc.size;
        doc.active_layer_mut()
            .unwrap()
            .as_raster_mut()
            .unwrap()
            .stamp_brush_dab(
                size,
                64.0,
                64.0,
                8.0,
                ColorRgba8::new(255, 0, 0, 255),
                1.0,
                false,
            );
        let after = doc
            .active_layer()
            .unwrap()
            .as_raster()
            .unwrap()
            .get_tile(coord)
            .cloned();
        assert!(after.is_some());

        let mut history = HistoryStack::new(10);
        history.push(StrokeDeltaCommand {
            layer_id,
            tiles: vec![TileDelta {
                coord,
                before,
                after,
            }],
        });

        let undone = history.undo(&mut doc);
        assert_eq!(undone, vec![coord]);
        assert_eq!(
            doc.active_layer()
                .unwrap()
                .as_raster()
                .unwrap()
                .allocated_tile_count(),
            0
        );

        let redone = history.redo(&mut doc);
        assert_eq!(redone, vec![coord]);
        assert_eq!(
            doc.active_layer()
                .unwrap()
                .as_raster()
                .unwrap()
                .allocated_tile_count(),
            1
        );
    }

    #[test]
    fn universal_undo_restores_layer_add_and_delete() {
        let mut doc = Document::new("Universal", 512, 512).unwrap();
        let mut history = HistoryStack::new(10);

        let before_l = doc.layers.clone();
        let before_a = doc.active_layer_id;
        doc.add_3d_layer("3D Layer");
        history.push_layers_change(before_l, before_a, doc.layers.clone(), doc.active_layer_id);
        assert_eq!(doc.layers.len(), 2);

        let (_, full_resync) = history.undo_universal(&mut doc);
        assert!(full_resync);
        assert_eq!(doc.layers.len(), 1);

        let (_, full_resync_redo) = history.redo_universal(&mut doc);
        assert!(full_resync_redo);
        assert_eq!(doc.layers.len(), 2);
    }
}
