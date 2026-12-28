//! Disk-backed swap cache for cold 256x256 tiles on 4 GB RAM / low-end hardware.

use crate::{RasterTile, TILE_BYTE_LEN, TileGrid};
use forge_core::{ForgeResult, TileCoord};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;

/// Spills cold raster tiles to a temporary swap directory to enforce strict RAM budgets.
#[derive(Debug)]
pub struct TileSwapCache {
    swap_dir: PathBuf,
    max_resident_tiles: usize,
    access_order: VecDeque<TileCoord>,
    swapped_coords: HashSet<TileCoord>,
}

impl TileSwapCache {
    /// Create a new swap cache bounded to `max_resident_tiles` in RAM.
    pub fn new(max_resident_tiles: usize) -> ForgeResult<Self> {
        let pid = std::process::id();
        let swap_dir = std::env::temp_dir().join(format!("forge_tile_swap_{pid}"));
        std::fs::create_dir_all(&swap_dir)?;
        Ok(Self {
            swap_dir,
            max_resident_tiles: max_resident_tiles.max(1),
            access_order: VecDeque::new(),
            swapped_coords: HashSet::new(),
        })
    }

    /// Record tile access and spill the oldest tiles to disk if over budget.
    pub fn touch_and_spill(&mut self, grid: &mut TileGrid, coord: TileCoord) -> ForgeResult<usize> {
        self.access_order.retain(|&c| c != coord);
        self.access_order.push_back(coord);

        let mut spilled = 0usize;
        while grid.allocated_tile_count() > self.max_resident_tiles {
            let Some(oldest) = self.access_order.pop_front() else {
                break;
            };
            if oldest == coord {
                self.access_order.push_back(oldest);
                break;
            }
            if let Some(tile) = grid.remove_tile(oldest) {
                let path = self.tile_path(oldest);
                std::fs::write(path, &tile.pixels)?;
                self.swapped_coords.insert(oldest);
                spilled += 1;
            }
        }
        Ok(spilled)
    }

    /// Restore a swapped tile from disk back into `grid` if it was spilled.
    pub fn restore_if_swapped(
        &mut self,
        grid: &mut TileGrid,
        coord: TileCoord,
    ) -> ForgeResult<bool> {
        if !self.swapped_coords.remove(&coord) {
            return Ok(false);
        }
        let path = self.tile_path(coord);
        let bytes = std::fs::read(&path)?;
        let _ = std::fs::remove_file(&path);
        if bytes.len() == TILE_BYTE_LEN {
            let tile = grid.get_or_alloc_tile_mut(coord);
            tile.pixels = bytes;
            self.access_order.retain(|&c| c != coord);
            self.access_order.push_back(coord);
            return Ok(true);
        }
        Ok(false)
    }

    /// Number of tiles currently spilled on disk.
    #[must_use]
    pub fn swapped_count(&self) -> usize {
        self.swapped_coords.len()
    }

    fn tile_path(&self, coord: TileCoord) -> PathBuf {
        self.swap_dir
            .join(format!("t_{}_{}.rgba", coord.x, coord.y))
    }
}

impl Drop for TileSwapCache {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.swap_dir);
    }
}

/// Ensure `RasterTile` stays referenced cleanly.
#[allow(dead_code)]
fn _assert_tile_size(_t: &RasterTile) {}

#[cfg(test)]
mod tests {
    use super::*;
    use forge_color::ColorRgba8;

    #[test]
    fn swap_spills_cold_tiles_and_restores_exact_pixels() {
        let mut grid = TileGrid::new();
        let mut swap = TileSwapCache::new(2).unwrap();

        for i in 0..4 {
            let coord = TileCoord { x: i, y: 0 };
            grid.get_or_alloc_tile_mut(coord).set_pixel(
                10,
                10,
                ColorRgba8::new(i as u8 * 40, 100, 200, 255),
            );
            swap.touch_and_spill(&mut grid, coord).unwrap();
        }

        assert_eq!(grid.allocated_tile_count(), 2);
        assert_eq!(swap.swapped_count(), 2);

        let restored = swap
            .restore_if_swapped(&mut grid, TileCoord { x: 0, y: 0 })
            .unwrap();
        assert!(restored);
        assert_eq!(
            grid.get_tile(TileCoord { x: 0, y: 0 })
                .unwrap()
                .get_pixel(10, 10),
            ColorRgba8::new(0, 100, 200, 255)
        );
    }
}
