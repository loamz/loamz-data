//! The TLS provider every runner connection uses: `ring`, chosen once here.

use rustls::crypto::{CryptoProvider, ring};

/// The `ring` provider. rustls marks it deprecated because it has no post-quantum key exchange; the runner's connections
/// are to storage and the data service inside the cell, and `ring` is the one provider built here (no C toolchain).
#[must_use]
#[allow(deprecated)]
pub fn provider() -> CryptoProvider {
    ring::default_provider()
}

/// Install it as the process default if the host has not chosen one.
pub fn install() {
    if CryptoProvider::get_default().is_none() {
        let _ = provider().install_default();
    }
}
