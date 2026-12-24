use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, ValueEnum};
use nodex_crypto::default_data_dir;
use nodex_discovery::DiscoveryService;
use nodex_host::{CaptureSourceKind, HostConfig, HostRuntime};
use nodex_protocol::DEFAULT_PORT;
use tracing::info;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SourceArg {
    Virtual,
    Screen,
}

#[derive(Debug, Parser)]
#[command(name = "nodex-hostd", about = "NodeX LAN remote desktop host daemon")]
struct Args {
    /// Port to listen on (QUIC/UDP)
    #[arg(short, long, default_value_t = DEFAULT_PORT)]
    port: u16,

    /// Bind IP address
    #[arg(long, default_value = "0.0.0.0")]
    bind: String,

    /// Capture source: virtual (loopback test canvas) or screen (real display)
    #[arg(short, long, value_enum, default_value_t = SourceArg::Virtual)]
    source: SourceArg,

    /// Optional fixed 6-digit pairing code (random if omitted)
    #[arg(long)]
    pairing_code: Option<String>,

    /// Optional unattended password
    #[arg(long)]
    password: Option<String>,

    /// Allow input injection even on loopback self-connections (real screen mode)
    #[arg(long, default_value_t = false)]
    allow_loopback_input: bool,

    /// Override persistent data directory (identity + trusted peers)
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Disable mDNS broadcast
    #[arg(long, default_value_t = false)]
    no_mdns: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args = Args::parse();
    let bind_addr: SocketAddr = format!("{}:{}", args.bind, args.port).parse()?;
    let capture_source = match args.source {
        SourceArg::Virtual => CaptureSourceKind::VirtualTestCanvas,
        SourceArg::Screen => CaptureSourceKind::RealScreen,
    };

    let discovery = if args.no_mdns {
        None
    } else {
        DiscoveryService::start_browser().ok()
    };

    let config = HostConfig {
        bind_addr,
        data_dir: args.data_dir.unwrap_or_else(default_data_dir),
        capture_source,
        initial_pairing_code: args.pairing_code,
        unattended_password: args.password,
        allow_loopback_input: args.allow_loopback_input,
        download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
        enable_mdns: !args.no_mdns,
    };

    let host = HostRuntime::start(config, discovery)?;
    let status = host.status();
    info!("========================================");
    info!(" NodeX Host Daemon Ready");
    info!(" Device ID   : {}", status.device_id);
    info!(" Fingerprint : {}", status.fingerprint);
    info!(" Listen Addr : {}:{}", args.bind, status.port);
    info!(" Pairing Code: {}", status.pairing_code);
    info!(" Source      : {:?}", status.capture_source);
    info!("========================================");

    tokio::signal::ctrl_c().await?;
    info!("Shutting down NodeX host daemon...");
    host.shutdown();
    Ok(())
}
