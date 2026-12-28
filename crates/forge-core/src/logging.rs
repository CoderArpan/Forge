//! Structured diagnostics and logging setup using `tracing`.

use tracing_subscriber::{EnvFilter, fmt};

/// Initialize application-wide structured logging.
///
/// Respects `RUST_LOG` if set, otherwise defaults to `info,wgpu=warn,naga=warn`.
pub fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu=warn,naga=warn"));

    let _ = fmt().with_env_filter(filter).with_target(true).try_init();
}
