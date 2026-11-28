//! SDK handler for Data tools. Each request carries its freshly authenticated workspace context.

use rmcp::{
    ServerHandler,
    model::{Implementation, ProtocolVersion, ServerCapabilities, ServerConfig},
};

pub(super) struct Handler;

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_protocol_version(ProtocolVersion::V_2025_11_25)
            .with_server_info(Implementation::new("loamz-data", env!("CARGO_PKG_VERSION")))
    }
}
