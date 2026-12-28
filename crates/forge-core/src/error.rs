//! Structured error types for the FORGE engine.

use thiserror::Error;

/// Unified error type across FORGE core subsystems.
#[derive(Debug, Error)]
pub enum ForgeError {
    /// Invalid canvas or tile dimensions.
    #[error("invalid dimensions: {width}x{height} ({reason})")]
    InvalidDimensions {
        width: u32,
        height: u32,
        reason: &'static str,
    },

    /// Requested entity or layer was not found.
    #[error("entity not found: {0}")]
    NotFound(String),

    /// Unsupported or incompatible project schema version.
    #[error("unsupported schema version {found} (expected <= {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },

    /// I/O failure during project load/save or export.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Serialization or deserialization error.
    #[error("serialization error: {0}")]
    Serialization(String),

    /// GPU initialization or rendering failure.
    #[error("renderer error: {0}")]
    Render(String),

    /// Resource budget exceeded.
    #[error("memory budget exceeded: {0}")]
    BudgetExceeded(String),
}

/// Convenience result alias using [`ForgeError`].
pub type ForgeResult<T> = Result<T, ForgeError>;
