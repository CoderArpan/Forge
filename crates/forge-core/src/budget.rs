//! Configurable CPU and GPU memory budgets for low-end hardware compatibility.

use serde::{Deserialize, Serialize};

/// Target hardware profile used to size caches and background worker pools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HardwareProfile {
    /// 4 GB RAM, dual-core CPU, integrated graphics.
    LowEnd,
    /// 8+ GB RAM, quad-core+ CPU, integrated or dedicated GPU.
    Standard,
}

/// Bounded memory and thread budgets enforced by FORGE subsystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBudget {
    /// Maximum resident CPU raster tile memory in bytes.
    pub max_cpu_tile_bytes: usize,
    /// Maximum GPU tile texture cache size in bytes.
    pub max_gpu_texture_bytes: usize,
    /// Maximum number of undo/redo deltas retained in memory.
    pub max_history_steps: usize,
    /// Bounded worker thread count for background tasks.
    pub max_worker_threads: usize,
}

impl MemoryBudget {
    /// Conservative defaults targeting 4 GB RAM / dual-core / integrated GPU systems.
    #[must_use]
    pub const fn low_end() -> Self {
        Self {
            // 256 MB for CPU tiles (~1024 uncompressed 256x256 RGBA8 tiles)
            max_cpu_tile_bytes: 256 * 1024 * 1024,
            // 128 MB for GPU tile cache (~512 tiles)
            max_gpu_texture_bytes: 128 * 1024 * 1024,
            max_history_steps: 50,
            max_worker_threads: 2,
        }
    }

    /// Standard defaults for 8+ GB RAM / quad-core systems.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            max_cpu_tile_bytes: 768 * 1024 * 1024,
            max_gpu_texture_bytes: 384 * 1024 * 1024,
            max_history_steps: 100,
            max_worker_threads: 4,
        }
    }

    /// Build a budget from a [`HardwareProfile`].
    #[must_use]
    pub const fn for_profile(profile: HardwareProfile) -> Self {
        match profile {
            HardwareProfile::LowEnd => Self::low_end(),
            HardwareProfile::Standard => Self::standard(),
        }
    }

    /// Maximum number of 256x256 RGBA8 tiles allowed in the GPU texture cache.
    #[must_use]
    pub const fn max_gpu_tiles(&self) -> usize {
        const TILE_RGBA8_BYTES: usize = 256 * 256 * 4;
        self.max_gpu_texture_bytes / TILE_RGBA8_BYTES
    }
}

impl Default for MemoryBudget {
    fn default() -> Self {
        Self::low_end()
    }
}

/// Initialize the bounded global `rayon` thread pool if not already configured.
pub fn init_bounded_thread_pool(budget: MemoryBudget) {
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(budget.max_worker_threads.max(1))
        .thread_name(|idx| format!("forge-worker-{idx}"))
        .build_global();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_end_budget_bounds_gpu_tiles() {
        let budget = MemoryBudget::low_end();
        assert_eq!(budget.max_gpu_tiles(), 512);
    }
}
