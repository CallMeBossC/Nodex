mod updater;

use std::collections::HashMap;
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use nodex_crypto::{default_data_dir, DeviceIdentity, Spake2Session, TrustStore, TrustedPeer};
use nodex_discovery::{local_hostname, send_wol, DiscoveryService};
use nodex_host::{CaptureSourceKind, HostConfig, HostHandle, HostRuntime, HostStatusSnapshot};
use nodex_platform::open_permission_settings;
use nodex_protocol::{
    AuthChallengeMode, AuthMessage, AuthSecretKind, FileTransferAck, FileTransferHeader,
    StreamKind, TerminalMessage, DEFAULT_PORT, PROTOCOL_VERSION,
};
use nodex_transport::{open_typed_bi_stream, read_framed, write_framed, QuicClient};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, State};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

pub struct AppState {
    host: HostHandle,
    discovery: Option<DiscoveryService>,
    data_dir: PathBuf,
    terminals: Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<TerminalMessage>>>>,
    next_term_id: AtomicU64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCardInfo {
    pub id: String,
    pub device_id: String,
    pub fingerprint: String,
    pub name: String,
    pub os: String,
    pub addr: String,
    pub port: u16,
    pub mac_addr: Option<String>,
    pub online: bool,
    pub trusted: bool,
    pub is_loopback: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConnectRequest {
    pub addr: String,
    pub name: String,
    pub fingerprint: Option<String>,
    pub pairing_secret: Option<String>,
    pub auth_kind: Option<String>,
    pub codec: String,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub chroma_444: bool,
    pub is_loopback: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileTransferProgress {
    pub file_name: String,
    pub bytes_sent: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub speed_mb_s: f32,
    pub status: String,
    pub saved_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalOutputEvent {
    pub session_id: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalClosedEvent {
    pub session_id: u64,
    pub reason: String,
}

fn parse_auth_kind(raw: Option<&str>) -> AuthSecretKind {
    match raw.unwrap_or("pairing").to_lowercase().as_str() {
        "password" | "unattended" => AuthSecretKind::UnattendedPassword,
        _ => AuthSecretKind::PairingCode,
    }
}

#[tauri::command]
fn get_host_status(state: State<'_, AppState>) -> HostStatusSnapshot {
    state.host.status()
}

#[tauri::command]
fn toggle_host(state: State<'_, AppState>, enabled: bool) -> HostStatusSnapshot {
    state.host.set_accepting(enabled);
    state.host.status()
}

#[tauri::command]
fn rotate_pairing_code(state: State<'_, AppState>) -> String {
    state.host.rotate_pairing_code()
}

#[tauri::command]
fn set_capture_source(
    state: State<'_, AppState>,
    source: String,
) -> Result<HostStatusSnapshot, String> {
    let kind = match source.as_str() {
        "virtual" => CaptureSourceKind::VirtualTestCanvas,
        "screen" => CaptureSourceKind::RealScreen,
        other => return Err(format!("unknown capture source: {other}")),
    };
    state.host.set_capture_source(kind);
    Ok(state.host.status())
}

#[tauri::command]
fn set_unattended_password(
    state: State<'_, AppState>,
    password: Option<String>,
) -> HostStatusSnapshot {
    state.host.set_unattended_password(password);
    state.host.status()
}

#[tauri::command]
fn set_loopback_input(state: State<'_, AppState>, enabled: bool) -> HostStatusSnapshot {
    state.host.set_loopback_input(enabled);
    state.host.status()
}

#[tauri::command]
fn set_virtual_display(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<HostStatusSnapshot, String> {
    state
        .host
        .set_virtual_display(enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn revoke_trusted_peer(
    state: State<'_, AppState>,
    fingerprint: String,
) -> Result<HostStatusSnapshot, String> {
    state
        .host
        .revoke_trusted_peer(&fingerprint)
        .map_err(|e| e.to_string())?;
    Ok(state.host.status())
}

#[tauri::command]
fn open_macos_permission(kind: String) -> Result<(), String> {
    open_permission_settings(&kind).map_err(|e| e.to_string())
}

#[tauri::command]
fn pick_file_dialog() -> Option<String> {
    rfd::FileDialog::new()
        .pick_file()
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn list_devices(state: State<'_, AppState>) -> Vec<DeviceCardInfo> {
    let status = state.host.status();
    let trust_store = state.host.trust_store();
    let mut cards = Vec::new();

    cards.push(DeviceCardInfo {
        id: "loopback-local".to_string(),
        device_id: status.device_id.clone(),
        fingerprint: status.fingerprint.clone(),
        name: format!("本机回环测试 ({})", status.host_name),
        os: nodex_discovery::local_os_name().to_string(),
        addr: format!("127.0.0.1:{}", status.port),
        port: status.port,
        mac_addr: nodex_discovery::primary_mac_address(),
        online: status.running,
        trusted: trust_store.is_trusted(&status.fingerprint),
        is_loopback: true,
    });

    let mut seen_fps = std::collections::HashSet::new();
    seen_fps.insert(status.fingerprint.to_lowercase());

    if let Some(disc) = &state.discovery {
        for peer in disc.list_peers() {
            let fp_low = peer.fingerprint.to_lowercase();
            if !seen_fps.insert(fp_low) {
                continue;
            }
            let ip = peer.addresses.first().cloned().unwrap_or_default();
            cards.push(DeviceCardInfo {
                id: peer.fingerprint.clone(),
                device_id: peer.device_id,
                fingerprint: peer.fingerprint.clone(),
                name: peer.name,
                os: peer.os,
                addr: format!("{ip}:{}", peer.port),
                port: peer.port,
                mac_addr: peer.mac_addr,
                online: true,
                trusted: trust_store.is_trusted(&peer.fingerprint),
                is_loopback: false,
            });
        }
    }

    for peer in trust_store.list() {
        let fp_low = peer.fingerprint.to_lowercase();
        if !seen_fps.insert(fp_low) {
            continue;
        }
        let port = peer
            .last_addr
            .parse::<SocketAddr>()
            .map(|a| a.port())
            .unwrap_or(DEFAULT_PORT);
        cards.push(DeviceCardInfo {
            id: peer.fingerprint.clone(),
            device_id: peer.device_id,
            fingerprint: peer.fingerprint,
            name: peer.name,
            os: peer.os,
            addr: peer.last_addr,
            port,
            mac_addr: peer.mac_addr,
            online: false,
            trusted: true,
            is_loopback: false,
        });
    }

    cards
}

fn find_viewer_binary() -> Result<PathBuf, String> {
    let exe_name = if cfg!(windows) {
        "nodex-viewer.exe"
    } else {
        "nodex-viewer"
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = exe.parent() {
        let sibling = dir.join(exe_name);
        if sibling.exists() {
            return Ok(sibling);
        }
        // Fallback: sidecar with target triple suffix
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("nodex-viewer-") {
                    let p = entry.path();
                    if p.is_file() {
                        return Ok(p);
                    }
                }
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for profile in ["release", "debug"] {
        let candidate = manifest_dir
            .join(format!("../../../target/{profile}"))
            .join(exe_name);
        if candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("未找到 nodex-viewer 二进制文件，请先编译或安装完整安装包".to_string())
}

#[tauri::command]
fn launch_remote_session(req: ConnectRequest) -> Result<(), String> {
    let viewer_path = find_viewer_binary()?;
    let mut cmd = Command::new(&viewer_path);
    cmd.arg("--addr")
        .arg(&req.addr)
        .arg("--name")
        .arg(&req.name)
        .arg("--codec")
        .arg(if req.codec.eq_ignore_ascii_case("h264") {
            "h264"
        } else {
            "hevc"
        })
        .arg("--fps")
        .arg(req.fps.to_string())
        .arg("--bitrate-kbps")
        .arg(req.bitrate_kbps.to_string())
        .arg("--auth-kind")
        .arg(match parse_auth_kind(req.auth_kind.as_deref()) {
            AuthSecretKind::UnattendedPassword => "password",
            AuthSecretKind::PairingCode => "pairing",
        });

    if let Some(fp) = &req.fingerprint {
        if !fp.trim().is_empty() {
            cmd.arg("--fingerprint").arg(fp.trim());
        }
    }
    if req.chroma_444 {
        cmd.arg("--chroma-444");
    }
    if req.is_loopback {
        cmd.arg("--loopback");
    }
    let has_secret = req
        .pairing_secret
        .as_ref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if has_secret {
        cmd.arg("--secret-stdin").stdin(Stdio::piped());
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 nodex-viewer 失败 ({}): {e}", viewer_path.display()))?;

    if let (true, Some(mut stdin)) = (has_secret, child.stdin.take()) {
        let secret = req.pairing_secret.unwrap_or_default();
        let _ = stdin.write_all(secret.trim().as_bytes());
        let _ = stdin.flush();
        drop(stdin);
    }
    Ok(())
}

#[tauri::command]
fn send_wol_packet(mac_addr: String) -> Result<(), String> {
    send_wol(&mac_addr, None).map_err(|e| e.to_string())
}

async fn connect_and_auth(
    data_dir: &PathBuf,
    addr: &str,
    expected_fingerprint: Option<String>,
    pairing_secret: Option<String>,
    auth_kind: AuthSecretKind,
) -> Result<(quinn::Connection, String), String> {
    let target_addr: SocketAddr = addr.parse().map_err(|e| format!("无效地址 {addr}: {e}"))?;
    nodex_crypto::install_ring_provider();
    let identity = DeviceIdentity::load_or_create(data_dir).map_err(|e| e.to_string())?;
    let trust_store = TrustStore::load_or_create(data_dir).map_err(|e| e.to_string())?;
    let client = QuicClient::new(&identity, expected_fingerprint).map_err(|e| e.to_string())?;
    let (conn, server_fp) = client.connect(target_addr).await.map_err(|e| e.to_string())?;

    let (mut ctrl_send, mut ctrl_recv) = open_typed_bi_stream(&conn, StreamKind::Control)
        .await
        .map_err(|e| e.to_string())?;
    write_framed(
        &mut ctrl_send,
        &AuthMessage::Hello {
            client_device_id: identity.device_id().to_string(),
            client_name: local_hostname(),
            protocol_version: PROTOCOL_VERSION,
        },
    )
    .await
    .map_err(|e| e.to_string())?;

    let challenge: AuthMessage = read_framed(&mut ctrl_recv).await.map_err(|e| e.to_string())?;
    let (mode, server_device_id, server_name, server_os) = match challenge {
        AuthMessage::AuthChallenge {
            mode,
            server_device_id,
            server_name,
            server_os,
            ..
        } => (mode, server_device_id, server_name, server_os),
        _ => return Err("无效的握手响应".into()),
    };

    if mode == AuthChallengeMode::PairingRequired {
        let secret = pairing_secret
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "需要输入 6 位配对码或无人值守密码".to_string())?;
        let spake = Spake2Session::new_client(secret.trim(), identity.fingerprint(), &server_fp);
        write_framed(
            &mut ctrl_send,
            &AuthMessage::Spake2Msg {
                kind: auth_kind,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await
        .map_err(|e| e.to_string())?;
        let s_msg = match read_framed::<AuthMessage>(&mut ctrl_recv)
            .await
            .map_err(|e| e.to_string())?
        {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            _ => return Err("无效的 SPAKE2 响应".into()),
        };
        let key = spake.finish(&s_msg).map_err(|e| e.to_string())?;
        let c_tag = Spake2Session::compute_confirm(&key, b"nodex-client-confirm");
        write_framed(&mut ctrl_send, &AuthMessage::Spake2Confirm(c_tag))
            .await
            .map_err(|e| e.to_string())?;
        match read_framed::<AuthMessage>(&mut ctrl_recv)
            .await
            .map_err(|e| e.to_string())?
        {
            AuthMessage::Spake2Confirm(s_tag) => {
                Spake2Session::verify_confirm(&key, b"nodex-server-confirm", &s_tag)
                    .map_err(|_| "配对码或无人值守密码错误".to_string())?;
            }
            _ => return Err("配对被拒绝".into()),
        }
    }

    match read_framed::<AuthMessage>(&mut ctrl_recv)
        .await
        .map_err(|e| e.to_string())?
    {
        AuthMessage::AuthResult { ok: true, .. } => {
            let _ = trust_store.add_or_update(TrustedPeer {
                device_id: server_device_id,
                fingerprint: server_fp.clone(),
                name: server_name,
                last_addr: target_addr.to_string(),
                mac_addr: None,
                os: server_os,
                trusted_at: chrono::Utc::now(),
            });
        }
        AuthMessage::AuthResult { ok: false, reason, .. } => {
            return Err(reason.unwrap_or_else(|| "认证失败".into()));
        }
        _ => return Err("无效的认证结果".into()),
    }

    Ok((conn, server_fp))
}

#[tauri::command]
async fn send_file_to_peer(
    app: AppHandle,
    state: State<'_, AppState>,
    addr: String,
    expected_fingerprint: Option<String>,
    pairing_secret: Option<String>,
    auth_kind: Option<String>,
    file_path: String,
) -> Result<FileTransferAck, String> {
    let path = PathBuf::from(&file_path);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| format!("读取文件失败: {e}"))?;
    let total_bytes = meta.len();

    let _ = app.emit(
        "file-transfer-progress",
        FileTransferProgress {
            file_name: file_name.clone(),
            bytes_sent: 0,
            total_bytes,
            percent: 0.0,
            speed_mb_s: 0.0,
            status: "hashing".into(),
            saved_path: None,
            error: None,
        },
    );

    let sha_path = path.clone();
    let digest: [u8; 32] =
        tokio::task::spawn_blocking(move || -> Result<[u8; 32], std::io::Error> {
            let mut f = std::fs::File::open(&sha_path)?;
            let mut hasher = Sha256::new();
            std::io::copy(&mut f, &mut hasher)?;
            Ok(hasher.finalize().into())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;

    let (conn, _fp) = connect_and_auth(
        &state.data_dir,
        &addr,
        expected_fingerprint,
        pairing_secret,
        parse_auth_kind(auth_kind.as_deref()),
    )
    .await?;

    let (mut ft_send, mut ft_recv) = open_typed_bi_stream(&conn, StreamKind::FileTransfer)
        .await
        .map_err(|e| e.to_string())?;
    write_framed(
        &mut ft_send,
        &FileTransferHeader {
            file_name: file_name.clone(),
            file_size: total_bytes,
            sha256: digest,
        },
    )
    .await
    .map_err(|e| e.to_string())?;

    let mut file = tokio::fs::File::open(&path)
        .await
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut sent = 0u64;
    let started = Instant::now();
    let mut last_emit = Instant::now();

    loop {
        let n = file.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        ft_send
            .write_all(&buf[..n])
            .await
            .map_err(|e| e.to_string())?;
        sent += n as u64;
        if last_emit.elapsed().as_millis() >= 60 || sent == total_bytes {
            let elapsed = started.elapsed().as_secs_f32().max(0.001);
            let speed = (sent as f32 / (1024.0 * 1024.0)) / elapsed;
            let pct = if total_bytes == 0 {
                100.0
            } else {
                (sent as f32 / total_bytes as f32) * 100.0
            };
            let _ = app.emit(
                "file-transfer-progress",
                FileTransferProgress {
                    file_name: file_name.clone(),
                    bytes_sent: sent,
                    total_bytes,
                    percent: pct,
                    speed_mb_s: speed,
                    status: "sending".into(),
                    saved_path: None,
                    error: None,
                },
            );
            last_emit = Instant::now();
        }
    }
    let _ = ft_send.finish();

    let ack: FileTransferAck = read_framed(&mut ft_recv).await.map_err(|e| e.to_string())?;
    let elapsed = started.elapsed().as_secs_f32().max(0.001);
    let _ = app.emit(
        "file-transfer-progress",
        FileTransferProgress {
            file_name,
            bytes_sent: sent,
            total_bytes,
            percent: if ack.ok { 100.0 } else { 0.0 },
            speed_mb_s: (sent as f32 / (1024.0 * 1024.0)) / elapsed,
            status: if ack.ok { "done" } else { "error" }.into(),
            saved_path: if ack.ok {
                Some(ack.saved_path.clone())
            } else {
                None
            },
            error: ack.error.clone(),
        },
    );
    conn.close(0u32.into(), b"file sent");
    Ok(ack)
}

#[tauri::command]
async fn open_remote_terminal(
    app: AppHandle,
    state: State<'_, AppState>,
    addr: String,
    expected_fingerprint: Option<String>,
    pairing_secret: Option<String>,
    auth_kind: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<u64, String> {
    let (conn, _fp) = connect_and_auth(
        &state.data_dir,
        &addr,
        expected_fingerprint,
        pairing_secret,
        parse_auth_kind(auth_kind.as_deref()),
    )
    .await?;

    let (mut term_send, mut term_recv) = open_typed_bi_stream(&conn, StreamKind::Terminal)
        .await
        .map_err(|e| e.to_string())?;
    write_framed(&mut term_send, &TerminalMessage::Open { cols, rows })
        .await
        .map_err(|e| e.to_string())?;

    let session_id = state.next_term_id.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::unbounded_channel::<TerminalMessage>();
    state.terminals.lock().unwrap().insert(session_id, tx);

    let terminals_map = state.terminals.clone();
    let app_reader = app.clone();
    tokio::spawn(async move {
        let writer = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if matches!(msg, TerminalMessage::Closed { .. }) {
                    let _ = write_framed(&mut term_send, &msg).await;
                    break;
                }
                if write_framed(&mut term_send, &msg).await.is_err() {
                    break;
                }
            }
            let _ = term_send.finish();
        });

        let mut reason = "终端会话已结束".to_string();
        while let Ok(msg) = read_framed::<TerminalMessage>(&mut term_recv).await {
            match msg {
                TerminalMessage::Output(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let _ = app_reader.emit(
                        "terminal-output",
                        TerminalOutputEvent { session_id, text },
                    );
                }
                TerminalMessage::Closed { exit_code } => {
                    reason = format!("Shell 已退出 (code: {:?})", exit_code);
                    break;
                }
                _ => {}
            }
        }
        writer.abort();
        conn.close(0u32.into(), b"terminal closed");
        terminals_map.lock().unwrap().remove(&session_id);
        let _ = app_reader.emit(
            "terminal-closed",
            TerminalClosedEvent { session_id, reason },
        );
    });

    Ok(session_id)
}

#[tauri::command]
fn write_remote_terminal(
    state: State<'_, AppState>,
    session_id: u64,
    data: String,
) -> Result<(), String> {
    let tx = state
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| "终端会话不存在或已关闭".to_string())?;
    tx.send(TerminalMessage::Input(data.into_bytes()))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn resize_remote_terminal(
    state: State<'_, AppState>,
    session_id: u64,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    if let Some(tx) = state.terminals.lock().unwrap().get(&session_id).cloned() {
        let _ = tx.send(TerminalMessage::Resize { cols, rows });
    }
    Ok(())
}

#[tauri::command]
fn close_remote_terminal(state: State<'_, AppState>, session_id: u64) {
    if let Some(tx) = state.terminals.lock().unwrap().remove(&session_id) {
        let _ = tx.send(TerminalMessage::Closed { exit_code: None });
    }
}

#[tauri::command]
fn get_updater_settings(state: State<'_, AppState>) -> updater::UpdaterSettings {
    updater::get_settings(&state.data_dir)
}

#[tauri::command]
fn set_updater_token(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<updater::UpdaterSettings, String> {
    updater::set_token(&state.data_dir, token)
}

#[tauri::command]
async fn check_for_update(state: State<'_, AppState>) -> Result<updater::UpdateCheckResult, String> {
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || updater::check_for_update_blocking(&data_dir))
        .await
        .map_err(|e| format!("检查更新任务异常：{e}"))?
}

#[tauri::command]
async fn download_and_install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    req: updater::UpdateDownloadRequest,
) -> Result<String, String> {
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || updater::download_and_install_blocking(app, data_dir, req))
        .await
        .map_err(|e| format!("下载更新任务异常：{e}"))?
}

#[tauri::command]
fn open_release_url(url: String) -> Result<(), String> {
    updater::open_release_url(&url)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();
    nodex_crypto::install_ring_provider();

    let data_dir = default_data_dir();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("create tokio runtime");
    let _guard = rt.enter();

    let discovery = DiscoveryService::start_browser().ok();
    let host = HostRuntime::start(
        HostConfig {
            bind_addr: format!("0.0.0.0:{DEFAULT_PORT}").parse().unwrap(),
            data_dir: data_dir.clone(),
            capture_source: CaptureSourceKind::RealScreen,
            initial_pairing_code: None,
            unattended_password: None,
            allow_loopback_input: false,
            download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
            enable_mdns: true,
        },
        discovery.clone(),
    )
    .or_else(|_| {
        HostRuntime::start(
            HostConfig {
                bind_addr: "0.0.0.0:0".parse().unwrap(),
                data_dir: data_dir.clone(),
                capture_source: CaptureSourceKind::RealScreen,
                initial_pairing_code: None,
                unattended_password: None,
                allow_loopback_input: false,
                download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from(".")),
                enable_mdns: true,
            },
            discovery.clone(),
        )
    })
    .expect("start embedded NodeX HostRuntime");

    let app_state = AppState {
        host: host.clone(),
        discovery,
        data_dir,
        terminals: Arc::new(Mutex::new(HashMap::new())),
        next_term_id: AtomicU64::new(1),
    };

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            get_host_status,
            toggle_host,
            rotate_pairing_code,
            set_capture_source,
            set_unattended_password,
            set_loopback_input,
            set_virtual_display,
            revoke_trusted_peer,
            open_macos_permission,
            pick_file_dialog,
            list_devices,
            launch_remote_session,
            send_wol_packet,
            send_file_to_peer,
            open_remote_terminal,
            write_remote_terminal,
            resize_remote_terminal,
            close_remote_terminal,
            get_updater_settings,
            set_updater_token,
            check_for_update,
            download_and_install_update,
            open_release_url,
        ])
        .build(tauri::generate_context!())
        .expect("error building NodeX Tauri app")
        .run(move |_app, event| {
            if let tauri::RunEvent::Exit = event {
                host.shutdown();
            }
        });
}
