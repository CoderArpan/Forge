# Contributing to FORGE

Thank you for your interest in contributing to **FORGE**!

## Engineering Principles

1. **Strict Crate Boundaries:**
   - `forge-document` must never depend on `forge-render`.
   - `forge-render` must never own document state.
   - `forge-ui` communicates with the document engine through explicit commands.
2. **Low-End Hardware First:**
   - Target 4 GB RAM, dual-core CPUs, integrated GPUs, and 720p displays.
   - Use 256×256 tiled storage, lazy allocation, dirty-region updates, and bounded caches.
3. **Zero Silent Errors:**
   - Use `thiserror` for structured error types and propagate or handle every error explicitly.
4. **Tests & Formatting:**
   - Run `cargo fmt --check`, `cargo clippy --workspace --all-targets`, and `cargo test --workspace` before opening a PR.

## Pull Request Checklist

- [ ] Code formatted with `cargo fmt`
- [ ] `cargo clippy --workspace --all-targets` passes without warnings
- [ ] `cargo test --workspace` passes
- [ ] Architectural changes include an ADR in `docs/adr/` if applicable
- [ ] Contributions are dual-licensed under `Apache-2.0 OR MIT`
