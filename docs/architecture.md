# FORGE Architecture

## Design Goals

1. **Strict Dependency Boundaries**
   - `forge-document` owns the document model and **never** depends on `forge-render`, `wgpu`, or `egui`.
   - `forge-render` is a stateless/cache-backed view over document tiles and **never** owns document state.
   - `forge-ui` emits explicit commands (`AppCommand`) rather than mutating internal engine structures directly.
2. **Low-End Hardware First (4 GB RAM / Dual-Core / Integrated GPU / 720p)**
   - **Tiled Raster Storage:** All raster layers use `256×256` pixel tiles allocated lazily on first write. Blank tiles consume zero heap memory and zero VRAM.
   - **Dirty-Region Tracking:** Only tiles touched by a stroke or layer edit are re-uploaded to the GPU.
   - **Bounded Caches & Memory Budgets:** `MemoryBudget` in `forge-core` enforces configurable CPU tile and GPU texture cache limits with LRU eviction.
   - **Graceful CPU Fallback:** If `wgpu` adapter or device creation fails, FORGE falls back to CPU compositing and software presentation without crashing.

## Crate Dependency Graph

```text
forge-desktop ──▶ forge-ui ──▶ forge-tools / forge-input / forge-history
      │                                  │
      ▼                                  ▼
forge-render ◀── forge-compositor ◀── forge-document ◀── forge-raster / forge-vector / forge-animation
      │                                  │
      └──────────────▶ forge-core ◀──────┴── forge-color / forge-assets / forge-io
```

## Container Format (`.forge`)

`.forge` files are standard ZIP archives containing:
- `manifest.json`: Schema version, app version, document UUID, created/modified timestamps.
- `document.json`: Layer hierarchy, metadata, color-space info, asset references.
- `assets/`: Raw or compressed binary tile/image payloads separated from metadata.
- `thumbnails/`: Optional preview PNGs.
