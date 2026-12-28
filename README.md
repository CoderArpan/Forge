# FORGE

**FORGE** is an independent, native, Rust-first creative engine and desktop application for 2D illustration, digital painting, vector graphics, and frame-by-frame animation.

> **Status:** Early active development (`0.1.0` — Stage 1 & 2 Foundation + Native GPU Canvas).

## Vision

- **Independent & Open Source:** Pure Rust engine (`Apache-2.0 OR MIT`), no mandatory cloud services, no proprietary runtime dependencies.
- **Low-End Hardware First:** Designed to run smoothly on 4 GB RAM, dual-core CPUs, integrated graphics, and 720p displays using `256×256` lazy-allocated tiles, dirty-region updates, bounded GPU caches, and graceful CPU fallback.
- **Beginner-Friendly UI:** Clean, uncluttered interface with clear tools, readable controls, and zero-friction canvas navigation.
- **Modular Architecture:** Strict crate boundaries separating core types, document state, raster/vector engines, rendering, and UI.

## Workspace Crates

| Crate | Responsibility |
| --- | --- |
| `forge-core` | Shared primitives, UUIDs, geometry, memory budgets, error types, logging setup |
| `forge-color` | Color models, sRGB/linear conversions, palettes |
| `forge-document` | Document model, layers, hierarchy, versioned schema (no renderer dependency) |
| `forge-raster` | `256×256` tiled raster storage, lazy allocation, CPU brush/compositing reference |
| `forge-vector` | Vector paths, Bezier primitives, SVG model foundations (0.2) |
| `forge-animation` | Timeline, frames, FPS, onion-skin foundations (0.3) |
| `forge-compositor` | Layer blending, dirty-region compositing |
| `forge-input` | Mouse/keyboard/tablet input abstraction |
| `forge-tools` | Brush, eraser, pan/zoom, selection tools |
| `forge-history` | Delta-based undo/redo command stack |
| `forge-assets` | Asset registry and thumbnails |
| `forge-io` | `.forge` ZIP container (`manifest.json`, `document.json`, `assets/`, `thumbnails/`), PNG export |
| `forge-render` | `wgpu` GPU renderer, WGSL shaders, bounded tile texture cache, CPU fallback |
| `forge-ui` | Beginner-friendly `egui` editor UI communicating via explicit commands |
| `forge-desktop` | Native `winit` + `wgpu` + `egui` desktop application |
| `forge-cli` | Headless CLI for inspection, export, and diagnostics |

## Building & Running

Requires Rust `1.95+` (Edition 2024).

```bash
# Run the desktop application
cargo run -p forge-desktop

# Run tests across all crates
cargo test --workspace

# Format & lint
cargo fmt --check
cargo clippy --workspace --all-targets
```

## License

Dual-licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
See [docs/third-party-licenses.md](docs/third-party-licenses.md) for third-party dependency licenses.
