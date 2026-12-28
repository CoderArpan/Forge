//! Asset references and metadata for separating large binary payloads from `document.json`.

pub mod hub;

pub use hub::{AssetHubClient, AssetKind, AssetProvider, HubAssetEntry};

use forge_core::EntityId;
use serde::{Deserialize, Serialize};

/// Reference to a binary asset stored in `assets/` inside a `.forge` container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetRef {
    pub id: EntityId,
    pub archive_path: String,
    pub mime_type: String,
    pub byte_len: u64,
}
