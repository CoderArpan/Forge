//! Public Rust Plugin API foundation for FORGE 0.4+.

use serde::{Deserialize, Serialize};

/// Metadata describing an external or built-in FORGE plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
}

/// Trait implemented by FORGE creative engine plugins.
pub trait ForgePlugin: Send + Sync {
    /// Return static metadata for registration.
    fn metadata(&self) -> PluginMetadata;

    /// Called once when the plugin is loaded into the engine.
    fn on_load(&mut self) {}

    /// Called when the plugin is unloaded.
    fn on_unload(&mut self) {}
}

/// Manages registered built-in and external FORGE plugins.
#[derive(Default)]
pub struct PluginRegistry {
    plugins: Vec<Box<dyn ForgePlugin>>,
}

impl PluginRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register and initialize a plugin.
    pub fn register(&mut self, mut plugin: Box<dyn ForgePlugin>) {
        plugin.on_load();
        self.plugins.push(plugin);
    }

    /// Register a validated sandboxed `.wasm` plugin module into the engine.
    pub fn register_wasm(&mut self, module: WasmPluginModule) {
        self.register(Box::new(WasmPluginHost { module }));
    }

    /// List metadata for all active plugins.
    #[must_use]
    pub fn list_metadata(&self) -> Vec<PluginMetadata> {
        self.plugins.iter().map(|p| p.metadata()).collect()
    }

    /// Unload all plugins cleanly.
    pub fn unload_all(&mut self) {
        for p in &mut self.plugins {
            p.on_unload();
        }
        self.plugins.clear();
    }
}

/// Capabilities that a sandboxed `.wasm` plugin may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginCapability {
    Brush,
    Filter,
    Importer,
    NodeOperator,
}

/// Validated sandboxed WASM plugin package with bounded memory and instruction fuel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmPluginModule {
    pub metadata: PluginMetadata,
    pub capabilities: Vec<PluginCapability>,
    pub max_memory_bytes: usize,
    pub max_fuel: u64,
    pub wasm_bytes: Vec<u8>,
}

impl WasmPluginModule {
    /// Validate a `.wasm` binary header (`\0asm` version 1) and wrap it in a bounded sandbox.
    pub fn validate_and_wrap(
        metadata: PluginMetadata,
        capabilities: Vec<PluginCapability>,
        wasm_bytes: Vec<u8>,
    ) -> crate::ForgeResult<Self> {
        if wasm_bytes.len() < 8 || &wasm_bytes[0..4] != b"\0asm" {
            return Err(crate::ForgeError::Serialization(
                "invalid WASM binary header (expected \\0asm)".to_owned(),
            ));
        }
        let version =
            u32::from_le_bytes([wasm_bytes[4], wasm_bytes[5], wasm_bytes[6], wasm_bytes[7]]);
        if version != 1 {
            return Err(crate::ForgeError::Serialization(format!(
                "unsupported WASM version {version}"
            )));
        }
        Ok(Self {
            metadata,
            capabilities,
            max_memory_bytes: 32 * 1024 * 1024, // 32 MiB sandbox cap for 4 GB RAM laptops
            max_fuel: 1_000_000,
            wasm_bytes,
        })
    }
}

/// Host wrapper bridging a validated [`WasmPluginModule`] into [`PluginRegistry`].
pub struct WasmPluginHost {
    pub module: WasmPluginModule,
}

impl ForgePlugin for WasmPluginHost {
    fn metadata(&self) -> PluginMetadata {
        self.module.metadata.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyPlugin;
    impl ForgePlugin for DummyPlugin {
        fn metadata(&self) -> PluginMetadata {
            PluginMetadata {
                id: "forge.test".to_owned(),
                name: "Test Plugin".to_owned(),
                version: "0.1.0".to_owned(),
                author: "FORGE".to_owned(),
            }
        }
    }

    #[test]
    fn registry_tracks_plugins() {
        let mut reg = PluginRegistry::new();
        reg.register(Box::new(DummyPlugin));
        assert_eq!(reg.list_metadata().len(), 1);
        reg.unload_all();
        assert!(reg.list_metadata().is_empty());
    }

    #[test]
    fn registry_loads_validated_wasm_plugin() {
        let wasm = b"\0asm\x01\x00\x00\x00".to_vec();
        let pkg = WasmPluginModule::validate_and_wrap(
            PluginMetadata {
                id: "community.ink_glow".to_owned(),
                name: "Ink Glow WASM".to_owned(),
                version: "0.1.0".to_owned(),
                author: "Community".to_owned(),
            },
            vec![PluginCapability::Brush, PluginCapability::Filter],
            wasm,
        )
        .expect("valid WASM header should pass");
        let mut reg = PluginRegistry::new();
        reg.register_wasm(pkg);
        assert_eq!(reg.list_metadata()[0].id, "community.ink_glow");
    }
}
