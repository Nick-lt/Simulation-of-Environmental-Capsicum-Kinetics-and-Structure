use capsicum_fspm::server::{start, ServerConfig};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "capsicum-serve", about = "Web UI of the Capsicum FSPM", version)]
struct Cli {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(short, long, default_value_t = 8080)]
    port: u16,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let static_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("static");
    start(ServerConfig { host: cli.host, port: cli.port, static_dir: static_dir.to_string_lossy().into_owned() }).await;
}
