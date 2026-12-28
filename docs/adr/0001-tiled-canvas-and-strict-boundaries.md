# ADR 0001: 256×256 Tiled Canvas & Strict Crate Boundaries

- **Status:** Accepted
- **Date:** 2026-12-27

## Context

FORGE must run reliably on low-end hardware (4 GB RAM, dual-core CPU, integrated graphics, 720p) while scaling to large canvases, layered illustration, and future animation/3D workflows.

## Decision

1. **256×256 Lazy Tile Grid:** Raster layers store pixels in a sparse map of `TileCoord { x, y }` to `256×256` RGBA8 tiles. Unwritten tiles are never allocated.
2. **Strict Separation of Document & Renderer:** `forge-document` has zero dependency on `wgpu` or `forge-render`. `forge-render` consumes read-only snapshots/dirty tile lists and manages a bounded GPU texture cache.
3. **Graceful CPU Fallback:** `forge-render` supports both `wgpu` hardware rendering and a CPU software raster fallback when no compatible GPU adapter is available.

## Consequences

- Large canvases (e.g., `4096×4096` or `8192×8192`) with sparse artwork consume only a few megabytes of RAM.
- Document operations, undo/redo, and CLI exports can run completely headless without a GPU or windowing system.
- Tile boundaries require careful coordinate mapping during brush rasterization and GPU sampling, which is encapsulated in `forge-raster` and `forge-render`.
