use capsicum_fspm::server::{start, ServerConfig};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let mut config = ServerConfig::default();
    config.static_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("static")
        .to_string_lossy()
        .to_string();
    start(config).await;
}
