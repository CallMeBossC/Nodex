use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use nodex_crypto::{Spake2Session, TrustedPeer};
use nodex_platform::clipboard::{new_system_seeded, recommended_poll_interval};
use nodex_platform::test_source::{VirtualInputInjector, VirtualTestSource, VIRTUAL_DISPLAY_ID};
use nodex_platform::{
    create_encoder, create_input_injector, create_screen_capturer, ensure_virtual_display,
    has_physical_display, list_displays, lock_screen, supported_codecs, unlock_screen, wake_display,
    CapturedFrame, DisplayRect, InputInjector, ScreenCapturer, UnlockOutcome,
};
use nodex_protocol::{
    AuthChallengeMode, AuthMessage, AuthSecretKind, ClipboardMessage, ControlMessage,
    FileTransferAck, FileTransferHeader, InputEvent, KeyCode, StreamConfig, StreamKind,
    TerminalMessage, UnlockRequest, UnlockResponse,
};
use nodex_transport::{
    extract_peer_fingerprint, read_framed, read_stream_kind, send_video_frame, write_framed,
};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use quinn::{Connection, RecvStream, SendStream};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::{CaptureSourceKind, HostEvent, HostSharedState};

fn fast_frame_hash(bgra: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    // Sample every 1024th byte for negligible CPU overhead (<10us on 1080p)
    let step = 1024usize;
    let mut i = 0;
    while i < bgra.len() {
        bgra[i].hash(&mut hasher);
        i += step;
    }
    bgra.len().hash(&mut hasher);
    hasher.finish()
}

fn is_black_frame(bgra: &[u8]) -> bool {
    let pixels = bgra.len() / 4;
    if pixels == 0 {
        return true;
    }
    let step = (pixels / 256).max(1);
    let mut idx = 0usize;
    while idx < pixels {
        let base = idx * 4;
        if bgra[base] > 3 || bgra[base + 1] > 3 || bgra[base + 2] > 3 {
            return false;
        }
        idx += step;
    }
    true
}

fn sanitize_filename(raw: &str) -> String {
    let candidate = Path::new(raw)
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .next_back()
        .unwrap_or("received_file");
    let cleaned: String = candidate
        .chars()
        .map(|c| match c {
            '/' | '\\' | '\0' => '_',
            other => other,
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "received_file".to_string()
    } else {
        cleaned
    }
}

fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let base = dir.join(filename);
    if !base.exists() {
        return base;
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for i in 1..10_000 {
        let candidate = dir.join(format!("{stem} ({i}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}{ext}", rand::random::<u32>()))
}

struct SessionDropGuard {
    state: Arc<HostSharedState>,
    device_id: String,
    authenticated: bool,
}

impl Drop for SessionDropGuard {
    fn drop(&mut self) {
        if self.authenticated {
            self.state.active_sessions.fetch_sub(1, Ordering::Relaxed);
            let _ = self.state.events.send(HostEvent::ClientDisconnected {
                device_id: self.device_id.clone(),
            });
        }
    }
}

pub(crate) async fn handle_connection(conn: Connection, state: Arc<HostSharedState>) -> Result<()> {
    let peer_addr = conn.remote_address();
    let client_fp = extract_peer_fingerprint(&conn)?;
    let is_loopback_peer = peer_addr.ip().is_loopback()
        || client_fp.eq_ignore_ascii_case(state.identity.fingerprint());
    let server_fp = state.identity.fingerprint().to_string();

    // First bidirectional stream MUST be the Control/Auth stream.
    let (mut ctrl_send, mut ctrl_recv) = conn
        .accept_bi()
        .await
        .context("accept initial control stream")?;
    let kind = read_stream_kind(&mut ctrl_recv).await?;
    if kind != StreamKind::Control {
        return Err(anyhow!("expected Control stream first, got {:?}", kind));
    }

    let hello: AuthMessage = read_framed(&mut ctrl_recv).await?;
    let (client_device_id, client_name) = match hello {
        AuthMessage::Hello {
            client_device_id,
            client_name,
            protocol_version,
        } => {
            if protocol_version != nodex_protocol::PROTOCOL_VERSION {
                write_framed(
                    &mut ctrl_send,
                    &AuthMessage::AuthResult {
                        ok: false,
                        reason: Some(format!("protocol version mismatch: {protocol_version}")),
                        trusted: false,
                    },
                )
                .await?;
                return Err(anyhow!("protocol version mismatch: {protocol_version}"));
            }
            (client_device_id, client_name)
        }
        other => return Err(anyhow!("expected Hello, got {:?}", other)),
    };

    let capture_source = *state.capture_source.read().unwrap();
    let displays = state.available_displays();
    let already_trusted = state.trust_store.is_trusted(&client_fp);
    let challenge_mode = if already_trusted {
        AuthChallengeMode::Trusted
    } else {
        AuthChallengeMode::PairingRequired
    };
    let has_unattended_password = state.unattended_password.read().unwrap().is_some();

    write_framed(
        &mut ctrl_send,
        &AuthMessage::AuthChallenge {
            mode: challenge_mode,
            server_device_id: state.identity.device_id().to_string(),
            server_name: state.host_name.clone(),
            server_os: nodex_discovery::local_os_name().to_string(),
            capture_source: capture_source.as_str().to_string(),
            supported_codecs: supported_codecs(),
            has_unattended_password,
            displays: displays.clone(),
        },
    )
    .await?;

    if !already_trusted {
        let pake_ok = run_spake2_server_auth(
            &mut ctrl_send,
            &mut ctrl_recv,
            &state,
            &client_fp,
            &server_fp,
        )
        .await?;
        if !pake_ok {
            write_framed(
                &mut ctrl_send,
                &AuthMessage::AuthResult {
                    ok: false,
                    reason: Some("配对码或无人值守密码不正确".to_string()),
                    trusted: false,
                },
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(80)).await;
            conn.close(1u32.into(), b"auth failed");
            return Err(anyhow!("SPAKE2 authentication failed for {client_device_id}"));
        }

        state.trust_store.add_or_update(TrustedPeer {
            device_id: client_device_id.clone(),
            fingerprint: client_fp.clone(),
            name: client_name.clone(),
            last_addr: peer_addr.to_string(),
            mac_addr: None,
            os: "unknown".to_string(),
            trusted_at: Utc::now(),
            unlock_password_enc: None,
        })?;
    } else {
        let _ = state
            .trust_store
            .update_last_addr(&client_fp, &peer_addr.to_string());
    }

    write_framed(
        &mut ctrl_send,
        &AuthMessage::AuthResult {
            ok: true,
            reason: None,
            trusted: true,
        },
    )
    .await?;

    state.active_sessions.fetch_add(1, Ordering::Relaxed);
    let _drop_guard = SessionDropGuard {
        state: state.clone(),
        device_id: client_device_id.clone(),
        authenticated: true,
    };
    let _ = state.events.send(HostEvent::ClientConnected {
        device_id: client_device_id.clone(),
        name: client_name.clone(),
        trusted: true,
    });
    info!(
        "Authenticated session from {} ({}) [trusted={}, loopback={}]",
        client_name, client_device_id, already_trusted, is_loopback_peer
    );

    let _ = ctrl_send.set_priority(10);
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<ControlMessage>();
    let writer_task = tokio::spawn(async move {
        while let Some(msg) = ctrl_rx.recv().await {
            if write_framed(&mut ctrl_send, &msg).await.is_err() {
                break;
            }
        }
    });

    let stop_flag = Arc::new(AtomicBool::new(false));
    let force_keyframe = Arc::new(AtomicBool::new(true));
    let capture_ready = Arc::new(AtomicBool::new(
        capture_source == CaptureSourceKind::VirtualTestCanvas,
    ));
    let stream_cfg_slot: Arc<Mutex<Option<StreamConfig>>> = Arc::new(Mutex::new(None));
    let active_display_rect = Arc::new(Mutex::new(DisplayRect::new(0, 0, 1280, 720)));
    let mut video_task_started = false;

    // Accept secondary multiplexed streams in background
    let conn_streams = conn.clone();
    let state_streams = state.clone();
    let stop_streams = stop_flag.clone();
    let display_rect_streams = active_display_rect.clone();
    let capture_ready_streams = capture_ready.clone();
    let clipboard_notify = Arc::new(tokio::sync::Notify::new());
    let stream_acceptor = tokio::spawn(async move {
        while !stop_streams.load(Ordering::Relaxed) {
            let Ok((send, mut recv)) = conn_streams.accept_bi().await else {
                break;
            };
            let Ok(kind) = read_stream_kind(&mut recv).await else {
                continue;
            };
            match kind {
                StreamKind::Input => {
                    let st = state_streams.clone();
                    let dr = display_rect_streams.clone();
                    let cr = capture_ready_streams.clone();
                    let cb_n = clipboard_notify.clone();
                    tokio::spawn(async move {
                        handle_input_stream(
                            recv,
                            st,
                            dr,
                            is_loopback_peer,
                            capture_source,
                            cr,
                            cb_n,
                        )
                        .await;
                    });
                }
                StreamKind::Clipboard => {
                    let _ = send.set_priority(5);
                    let cb_n = clipboard_notify.clone();
                    tokio::spawn(async move {
                        handle_clipboard_stream(send, recv, cb_n).await;
                    });
                }
                StreamKind::FileTransfer => {
                    let _ = send.set_priority(-5);
                    let st = state_streams.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_file_transfer_stream(send, recv, st).await {
                            warn!("file transfer failed: {e}");
                        }
                    });
                }
                StreamKind::Ping => {
                    let _ = send.set_priority(10);
                    tokio::spawn(async move {
                        handle_ping_stream(send, recv).await;
                    });
                }
                StreamKind::Terminal => {
                    tokio::spawn(async move {
                        if let Err(e) = handle_terminal_stream(send, recv).await {
                            debug!("terminal stream ended: {e}");
                        }
                    });
                }
                StreamKind::Unlock => {
                    let _ = send.set_priority(10);
                    let st = state_streams.clone();
                    tokio::spawn(async move {
                        if let Err(e) =
                            handle_unlock_stream(send, recv, st, is_loopback_peer, capture_source)
                                .await
                        {
                            debug!("unlock stream ended: {e}");
                        }
                    });
                }
                StreamKind::Control => {
                    debug!("ignoring extra Control stream");
                }
            }
        }
    });

    // Main Control stream read loop
    let mut video_handle: Option<std::thread::JoinHandle<()>> = None;
    while let Ok(msg) = read_framed::<ControlMessage>(&mut ctrl_recv).await {
        match msg {
            ControlMessage::StartStream(cfg) => {
                *stream_cfg_slot.lock().unwrap() = Some(cfg.clone());
                force_keyframe.store(true, Ordering::Relaxed);
                if !video_task_started {
                    video_task_started = true;
                    let conn_v = conn.clone();
                    let stop_v = stop_flag.clone();
                    let fk_v = force_keyframe.clone();
                    let cfg_v = stream_cfg_slot.clone();
                    let ctrl_v = ctrl_tx.clone();
                    let vi_v = state.virtual_input.clone();
                    let dr_v = active_display_rect.clone();
                    let cr_v = capture_ready.clone();
                    let displays_v = displays.clone();
                    video_handle = Some(
                        std::thread::Builder::new()
                            .name("nodex-host-video".into())
                            .spawn(move || {
                                run_video_pipeline(
                                    conn_v,
                                    capture_source,
                                    vi_v,
                                    displays_v,
                                    cfg_v,
                                    fk_v,
                                    stop_v,
                                    ctrl_v,
                                    dr_v,
                                    cr_v,
                                );
                            })?,
                    );
                }
            }
            ControlMessage::UpdateStream(cfg) => {
                *stream_cfg_slot.lock().unwrap() = Some(cfg);
                force_keyframe.store(true, Ordering::Relaxed);
            }
            ControlMessage::RequestKeyFrame { reason } => {
                debug!("client requested keyframe: {reason}");
                force_keyframe.store(true, Ordering::Relaxed);
            }
            ControlMessage::SelectDisplay { display_id } => {
                if let Some(cfg) = stream_cfg_slot.lock().unwrap().as_mut() {
                    cfg.display_id = display_id;
                    force_keyframe.store(true, Ordering::Relaxed);
                }
            }
            ControlMessage::LockRemoteScreen => {
                if capture_source == CaptureSourceKind::RealScreen {
                    info!("locking host screen per client request");
                    let _ = lock_screen();
                } else {
                    debug!("ignoring LockRemoteScreen on virtual test canvas");
                }
            }
            ControlMessage::Ping { seq, sent_us } => {
                let _ = ctrl_tx.send(ControlMessage::Pong { seq, sent_us });
            }
            ControlMessage::Disconnect => {
                info!("client {} requested disconnect", client_device_id);
                break;
            }
            _ => {}
        }
    }

    stop_flag.store(true, Ordering::Relaxed);
    drop(ctrl_tx);
    conn.close(0u32.into(), b"session ended");
    stream_acceptor.abort();
    writer_task.abort();
    if let Some(h) = video_handle {
        let _ = tokio::task::spawn_blocking(move || h.join()).await;
    }
    Ok(())
}

async fn run_spake2_server_auth(
    ctrl_send: &mut SendStream,
    ctrl_recv: &mut RecvStream,
    state: &HostSharedState,
    client_fp: &str,
    server_fp: &str,
) -> Result<bool> {
    let (kind, client_msg) = match read_framed::<AuthMessage>(ctrl_recv).await? {
        AuthMessage::Spake2Msg { kind, payload } => (kind, payload),
        other => return Err(anyhow!("expected Spake2Msg, got {:?}", other)),
    };

    let secret = match kind {
        AuthSecretKind::PairingCode => state.pairing_code.read().unwrap().clone(),
        AuthSecretKind::UnattendedPassword => match state.unattended_password.read().unwrap().clone() {
            Some(pw) => pw,
            None => return Ok(false),
        },
    };

    let session = Spake2Session::new_server(&secret, client_fp, server_fp);
    let server_msg = session.outbound_msg().to_vec();
    write_framed(
        ctrl_send,
        &AuthMessage::Spake2Msg {
            kind,
            payload: server_msg,
        },
    )
    .await?;

    let shared_key = match session.finish(&client_msg) {
        Ok(k) => k,
        Err(_) => return Ok(false),
    };

    let client_confirm = match read_framed::<AuthMessage>(ctrl_recv).await? {
        AuthMessage::Spake2Confirm(tag) => tag,
        other => return Err(anyhow!("expected Spake2Confirm, got {:?}", other)),
    };

    if Spake2Session::verify_confirm(&shared_key, b"nodex-client-confirm", &client_confirm).is_ok() {
        let server_confirm = Spake2Session::compute_confirm(&shared_key, b"nodex-server-confirm");
        write_framed(ctrl_send, &AuthMessage::Spake2Confirm(server_confirm)).await?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[allow(clippy::too_many_arguments)]
fn run_video_pipeline(
    conn: Connection,
    capture_source: CaptureSourceKind,
    virtual_input: Arc<Mutex<nodex_platform::test_source::VirtualInputState>>,
    displays: Vec<nodex_protocol::DisplayDescriptor>,
    cfg_slot: Arc<Mutex<Option<StreamConfig>>>,
    force_keyframe: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    ctrl_tx: mpsc::UnboundedSender<ControlMessage>,
    active_display_rect: Arc<Mutex<DisplayRect>>,
    capture_ready: Arc<AtomicBool>,
) {
    let mut current_cfg = match cfg_slot.lock().unwrap().clone() {
        Some(c) => c,
        None => StreamConfig::default(),
    };

    // Negotiate fallback codec if client requested one this host does not support
    let host_codecs = supported_codecs();
    if !host_codecs.contains(&current_cfg.codec) {
        if let Some(&fallback) = host_codecs.first() {
            current_cfg.codec = fallback;
        }
    }

    let mut live_displays = displays;
    let update_rect = |cur_displays: &[nodex_protocol::DisplayDescriptor],
                       cfg: &StreamConfig,
                       src_name: &str,
                       frame_w: u32,
                       frame_h: u32| {
        if src_name == "screen" {
            if let Some(d) = cur_displays
                .iter()
                .find(|d| d.id == cfg.display_id)
                .or_else(|| cur_displays.iter().find(|d| d.is_primary))
                .or_else(|| cur_displays.first())
            {
                *active_display_rect.lock().unwrap() =
                    DisplayRect::new(d.origin_x, d.origin_y, d.logical_width, d.logical_height);
                return;
            }
        }
        *active_display_rect.lock().unwrap() = DisplayRect::new(0, 0, frame_w, frame_h);
    };

    let build_capturer =
        |cfg: &StreamConfig,
         cur_displays: &mut Vec<nodex_protocol::DisplayDescriptor>|
         -> Result<(Box<dyn ScreenCapturer>, String)> {
            if capture_source == CaptureSourceKind::RealScreen {
                let req_display_id = if cfg.display_id == VIRTUAL_DISPLAY_ID {
                    0
                } else {
                    cfg.display_id
                };
                wake_display();
                let target_w = cfg.max_width.min(1920);
                let target_h = cfg.max_height.min(1080);
                let cap = create_screen_capturer(
                    req_display_id,
                    target_w,
                    target_h,
                    cfg.fps,
                    cfg.show_cursor,
                )?;
                let refreshed = list_displays();
                if !refreshed.is_empty() {
                    *cur_displays = refreshed;
                }
                return Ok((cap, "screen".to_string()));
            }
            let w = cfg.max_width.clamp(640, 1920);
            let h = cfg.max_height.clamp(360, 1080);
            Ok((
                Box::new(
                    VirtualTestSource::new(w, h, cfg.fps, virtual_input.clone())
                        .with_show_cursor(cfg.show_cursor),
                ),
                "virtual".to_string(),
            ))
        };

    let mut capturer: Option<Box<dyn ScreenCapturer>> = None;
    let mut active_source_name = capture_source.as_str().to_string();
    let mut last_capture_retry = Instant::now() - Duration::from_secs(10);
    let mut last_reported_err: Option<String> = None;

    let mut encoder = match create_encoder(
        current_cfg.max_width.clamp(640, 1920),
        current_cfg.max_height.clamp(360, 1080),
        current_cfg.codec,
        current_cfg.fps,
        current_cfg.bitrate_kbps,
        current_cfg.chroma_444,
    ) {
        Ok(e) => e,
        Err(e) => {
            let msg = format!("视频编码器初始化失败：{e}");
            warn!("{msg}");
            let _ = ctrl_tx.send(ControlMessage::CaptureError { message: msg });
            return;
        }
    };

    let mut frame_id: u32 = 1;
    let mut telemetry_window_start = Instant::now();
    let mut frames_in_window: u32 = 0;
    let mut last_encode_us: u32;
    let mut last_frame_hash: u64 = 0;
    let mut unchanged_streak: u32 = 0;
    let mut last_sent_at = Instant::now() - Duration::from_secs(1);
    let mut last_frame: Option<CapturedFrame> = None;
    let mut capture_started_at = Instant::now();
    let mut got_non_black = false;
    let mut headless_fallback_tried = false;
    let mut effective_bitrate = current_cfg.bitrate_kbps;
    let mut last_lost_packets = conn.stats().path.lost_packets;
    let mut clean_windows: u32 = 0;
    let mut last_abr_adjust = Instant::now();

    while !stop_flag.load(Ordering::Relaxed) {
        // Hot-reconfigure if client changed quality/codec/display settings.
        if let Some(mut next_cfg) = cfg_slot.lock().unwrap().clone() {
            if !host_codecs.contains(&next_cfg.codec) {
                next_cfg.codec = host_codecs[0];
            }
            if next_cfg != current_cfg {
                let need_new_capture = next_cfg.display_id != current_cfg.display_id
                    || next_cfg.fps != current_cfg.fps
                    || next_cfg.show_cursor != current_cfg.show_cursor
                    || next_cfg.max_width != current_cfg.max_width
                    || next_cfg.max_height != current_cfg.max_height;
                let need_new_encoder = next_cfg.codec != current_cfg.codec
                    || next_cfg.fps != current_cfg.fps
                    || next_cfg.chroma_444 != current_cfg.chroma_444;
                if need_new_capture {
                    capturer = None;
                    capture_ready.store(false, Ordering::Relaxed);
                    last_capture_retry = Instant::now() - Duration::from_secs(10);
                    last_reported_err = None;
                    last_frame = None;
                    capture_started_at = Instant::now();
                    got_non_black = false;
                }
                if need_new_encoder {
                    if let Ok(enc) = create_encoder(
                        next_cfg.max_width.clamp(640, 1920),
                        next_cfg.max_height.clamp(360, 1080),
                        next_cfg.codec,
                        next_cfg.fps,
                        next_cfg.bitrate_kbps,
                        next_cfg.chroma_444,
                    ) {
                        encoder = enc;
                    }
                } else if next_cfg.bitrate_kbps != current_cfg.bitrate_kbps {
                    let _ = encoder.set_bitrate(next_cfg.bitrate_kbps);
                }
                if next_cfg.bitrate_kbps != current_cfg.bitrate_kbps || need_new_encoder {
                    effective_bitrate = next_cfg.bitrate_kbps;
                    clean_windows = 0;
                    last_abr_adjust = Instant::now();
                }
                current_cfg = next_cfg;
                unchanged_streak = 0;
                force_keyframe.store(true, Ordering::Relaxed);
            }
        }

        if capturer.is_none() {
            let manual_retry = force_keyframe.swap(false, Ordering::Relaxed);
            if manual_retry || last_capture_retry.elapsed() >= Duration::from_secs(2) {
                last_capture_retry = Instant::now();
                match build_capturer(&current_cfg, &mut live_displays) {
                    Ok((cap, src_name)) => {
                        capturer = Some(cap);
                        active_source_name = src_name;
                        capture_ready.store(true, Ordering::Relaxed);
                        last_reported_err = None;
                        last_frame = None;
                        capture_started_at = Instant::now();
                        got_non_black = false;
                        force_keyframe.store(true, Ordering::Relaxed);
                    }
                    Err(e) => {
                        capture_ready.store(false, Ordering::Relaxed);
                        let msg = e.to_string();
                        warn!("Real screen capture unavailable: {msg}");
                        if manual_retry || last_reported_err.as_deref() != Some(msg.as_str()) {
                            let _ = ctrl_tx.send(ControlMessage::CaptureError {
                                message: msg.clone(),
                            });
                            last_reported_err = Some(msg);
                        }
                    }
                }
            }
            if capturer.is_none() {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        }

        let mut from_cache = false;
        let frame = match capturer.as_mut().unwrap().next_frame(100) {
            Ok(Some(f)) => {
                if !is_black_frame(&f.bgra) {
                    got_non_black = true;
                }
                if active_source_name == "screen"
                    && !got_non_black
                    && !headless_fallback_tried
                    && capture_started_at.elapsed() >= Duration::from_secs(2)
                {
                    if has_physical_display() {
                        wake_display();
                    } else {
                        headless_fallback_tried = true;
                        match ensure_virtual_display(1920, 1080, 60) {
                            Ok(vd_id) => {
                                info!(
                                    "Detected black/headless screen after 2s; switched to virtual display {vd_id}"
                                );
                                current_cfg.display_id = vd_id;
                                match build_capturer(&current_cfg, &mut live_displays) {
                                    Ok((cap, src_name)) => {
                                        capturer = Some(cap);
                                        active_source_name = src_name;
                                        capture_ready.store(true, Ordering::Relaxed);
                                        last_reported_err = None;
                                        last_frame = None;
                                        capture_started_at = Instant::now();
                                        force_keyframe.store(true, Ordering::Relaxed);
                                    }
                                    Err(e) => {
                                        capturer = None;
                                        capture_ready.store(false, Ordering::Relaxed);
                                        let msg = e.to_string();
                                        warn!("Real screen capture after virtual display failed: {msg}");
                                        let _ = ctrl_tx.send(ControlMessage::CaptureError {
                                            message: msg.clone(),
                                        });
                                        last_reported_err = Some(msg);
                                        last_capture_retry = Instant::now();
                                    }
                                }
                                continue;
                            }
                            Err(e) => warn!("headless virtual display auto-recovery failed: {e}"),
                        }
                    }
                }
                f
            }
            Ok(None) => {
                if active_source_name == "screen"
                    && !got_non_black
                    && !headless_fallback_tried
                    && capture_started_at.elapsed() >= Duration::from_secs(2)
                {
                    if has_physical_display() {
                        wake_display();
                    } else {
                        headless_fallback_tried = true;
                        match ensure_virtual_display(1920, 1080, 60) {
                            Ok(vd_id) => {
                                info!(
                                    "No screen frames received after 2s; switched to virtual display {vd_id}"
                                );
                                current_cfg.display_id = vd_id;
                                match build_capturer(&current_cfg, &mut live_displays) {
                                    Ok((cap, src_name)) => {
                                        capturer = Some(cap);
                                        active_source_name = src_name;
                                        capture_ready.store(true, Ordering::Relaxed);
                                        last_reported_err = None;
                                        last_frame = None;
                                        capture_started_at = Instant::now();
                                        force_keyframe.store(true, Ordering::Relaxed);
                                    }
                                    Err(e) => {
                                        capturer = None;
                                        capture_ready.store(false, Ordering::Relaxed);
                                        let msg = e.to_string();
                                        warn!("Real screen capture after virtual display failed: {msg}");
                                        let _ = ctrl_tx.send(ControlMessage::CaptureError {
                                            message: msg.clone(),
                                        });
                                        last_reported_err = Some(msg);
                                        last_capture_retry = Instant::now();
                                    }
                                }
                                continue;
                            }
                            Err(e) => warn!("headless virtual display auto-recovery failed: {e}"),
                        }
                    }
                }
                let needs_refresh = force_keyframe.load(Ordering::Relaxed)
                    || last_sent_at.elapsed() >= Duration::from_secs(1);
                if needs_refresh {
                    if let Some(mut cached) = last_frame.clone() {
                        cached.pts_us = cached.pts_us.saturating_add(16_666);
                        from_cache = true;
                        cached
                    } else {
                        continue;
                    }
                } else {
                    continue;
                }
            }
            Err(e) => {
                warn!("capture stream error: {e}");
                capturer = None;
                capture_ready.store(false, Ordering::Relaxed);
                let msg = format!("远端屏幕采集已中断：{e}");
                let _ = ctrl_tx.send(ControlMessage::CaptureError {
                    message: msg.clone(),
                });
                last_reported_err = Some(msg);
                last_capture_retry = Instant::now();
                continue;
            }
        };

        update_rect(
            &live_displays,
            &current_cfg,
            &active_source_name,
            frame.width,
            frame.height,
        );

        let kf = force_keyframe.swap(false, Ordering::Relaxed);
        let h = fast_frame_hash(&frame.bgra);
        if !kf && !from_cache && h == last_frame_hash {
            unchanged_streak = unchanged_streak.saturating_add(1);
            // Smart VFR: after ~1.5s (90 identical frames), gently throttle to ~12.5fps keepalive.
            if unchanged_streak > 90 && last_sent_at.elapsed() < Duration::from_millis(80) {
                continue;
            }
        } else {
            unchanged_streak = 0;
            last_frame_hash = h;
        }

        let enc_start = Instant::now();
        let enc_res = encoder.encode(&frame, kf);
        if !from_cache {
            last_frame = Some(frame);
        }
        let pkt = match enc_res {
            Ok(Some(p)) => p,
            Ok(None) => continue,
            Err(e) => {
                warn!("encode error: {e}");
                continue;
            }
        };
        last_encode_us = enc_start.elapsed().as_micros() as u32;
        last_sent_at = Instant::now();

        let (fw, fh) = last_frame
            .as_ref()
            .map(|f| (f.width, f.height))
            .unwrap_or((current_cfg.max_width, current_cfg.max_height));

        if let Err(e) = send_video_frame(
            &conn,
            frame_id,
            pkt.pts_us,
            pkt.codec,
            pkt.is_keyframe,
            current_cfg.chroma_444,
            &pkt.data,
        ) {
            debug!("send_video_frame ended: {e}");
            if conn.close_reason().is_some() {
                break;
            }
        }
        frame_id = frame_id.wrapping_add(1).max(1);
        frames_in_window += 1;

        if telemetry_window_start.elapsed() >= Duration::from_millis(500) {
            let elapsed = telemetry_window_start.elapsed().as_secs_f32().max(0.001);
            let _ = ctrl_tx.send(ControlMessage::HostTelemetry {
                encode_us: last_encode_us,
                capture_fps: frames_in_window as f32 / elapsed,
                active_codec: current_cfg.codec,
                width: fw,
                height: fh,
                capture_source: active_source_name.clone(),
            });
            telemetry_window_start = Instant::now();
            frames_in_window = 0;

            // Lightweight adaptive bitrate: prevent Wi-Fi bufferbloat spikes under congestion.
            let path_stats = conn.stats().path;
            let rtt_ms = conn.rtt().as_secs_f32() * 1000.0;
            let delta_lost = path_stats.lost_packets.saturating_sub(last_lost_packets);
            last_lost_packets = path_stats.lost_packets;

            if (rtt_ms > 45.0 || delta_lost >= 3)
                && last_abr_adjust.elapsed() >= Duration::from_secs(3)
            {
                let next_br = ((effective_bitrate as f32 * 0.8) as u32).max(3_000);
                if next_br != effective_bitrate {
                    effective_bitrate = next_br;
                    let _ = encoder.set_bitrate(effective_bitrate);
                    debug!("ABR step down -> {effective_bitrate} kbps (rtt={rtt_ms:.1}ms, lost={delta_lost})");
                }
                clean_windows = 0;
                last_abr_adjust = Instant::now();
            } else if rtt_ms < 25.0 && delta_lost == 0 {
                clean_windows = clean_windows.saturating_add(1);
                if clean_windows >= 4
                    && effective_bitrate < current_cfg.bitrate_kbps
                    && last_abr_adjust.elapsed() >= Duration::from_secs(3)
                {
                    let next_br = ((effective_bitrate as f32 * 1.1) as u32)
                        .min(current_cfg.bitrate_kbps);
                    if next_br != effective_bitrate {
                        effective_bitrate = next_br;
                        let _ = encoder.set_bitrate(effective_bitrate);
                        debug!("ABR step up -> {effective_bitrate} kbps (rtt={rtt_ms:.1}ms)");
                    }
                    clean_windows = 0;
                    last_abr_adjust = Instant::now();
                }
            } else {
                clean_windows = 0;
            }
        }
    }
}

async fn handle_input_stream(
    mut recv: RecvStream,
    state: Arc<HostSharedState>,
    display_rect: Arc<Mutex<DisplayRect>>,
    is_loopback_peer: bool,
    capture_source: CaptureSourceKind,
    capture_ready: Arc<AtomicBool>,
    clipboard_notify: Arc<tokio::sync::Notify>,
) {
    let mut injector: Box<dyn InputInjector> =
        if capture_source == CaptureSourceKind::VirtualTestCanvas {
            Box::new(VirtualInputInjector::new(state.virtual_input.clone()))
        } else {
            create_input_injector()
        };

    let mut last_wake_at: Option<Instant> = None;
    while let Ok(event) = read_framed::<InputEvent>(&mut recv).await {
        if capture_source == CaptureSourceKind::RealScreen
            && !capture_ready.load(Ordering::Relaxed)
        {
            continue;
        }
        // Loopback safety guard: never hijack real macOS/Win/Linux mouse unless explicitly allowed.
        if capture_source == CaptureSourceKind::RealScreen
            && is_loopback_peer
            && !state.allow_loopback_input.load(Ordering::Relaxed)
        {
            continue;
        }
        if capture_source == CaptureSourceKind::RealScreen
            && last_wake_at
                .map(|t| t.elapsed() >= Duration::from_secs(10))
                .unwrap_or(true)
        {
            wake_display();
            last_wake_at = Some(Instant::now());
        }
        let rect = *display_rect.lock().unwrap();
        let _ = injector.inject(&event, rect);
        if let InputEvent::Key {
            key: KeyCode::C | KeyCode::X,
            pressed: true,
            modifiers,
        } = event
        {
            if modifiers.ctrl || modifiers.meta {
                let notify = clipboard_notify.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    notify.notify_one();
                });
            }
        }
    }
}

async fn handle_clipboard_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    notify: Arc<tokio::sync::Notify>,
) {
    let sync = match tokio::task::spawn_blocking(new_system_seeded).await {
        Ok(engine) => Arc::new(Mutex::new(engine)),
        Err(e) => {
            warn!("failed to initialize host clipboard sync: {e}");
            return;
        }
    };

    let sync_r = sync.clone();
    let reader = tokio::spawn(async move {
        while let Ok(msg) = read_framed::<ClipboardMessage>(&mut recv).await {
            let ClipboardMessage::Text(text) = msg;
            let s = sync_r.clone();
            match tokio::task::spawn_blocking(move || s.lock().unwrap().apply_remote_text(&text))
                .await
            {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => debug!("host clipboard apply failed: {e}"),
                Err(e) => debug!("host clipboard apply task failed: {e}"),
            }
        }
    });

    let mut tick = tokio::time::interval(recommended_poll_interval());
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = notify.notified() => {}
        }
        let s = sync.clone();
        let changed = tokio::task::spawn_blocking(move || s.lock().unwrap().poll_local_change())
            .await
            .ok()
            .flatten();
        if let Some(text) = changed {
            if write_framed(&mut send, &ClipboardMessage::Text(text))
                .await
                .is_err()
            {
                break;
            }
        }
    }
    reader.abort();
}

async fn handle_file_transfer_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    state: Arc<HostSharedState>,
) -> Result<()> {
    let header: FileTransferHeader = read_framed(&mut recv).await?;
    let safe_name = sanitize_filename(&header.file_name);
    tokio::fs::create_dir_all(&state.download_dir)
        .await
        .with_context(|| format!("create download dir {}", state.download_dir.display()))?;
    let dest_path = unique_dest_path(&state.download_dir, &safe_name);
    let mut file = tokio::fs::File::create(&dest_path)
        .await
        .with_context(|| format!("create file {}", dest_path.display()))?;

    let mut hasher = Sha256::new();
    let mut remaining = header.file_size;
    let mut buf = vec![0u8; 64 * 1024];

    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        match recv.read(&mut buf[..to_read]).await? {
            Some(n) if n > 0 => {
                file.write_all(&buf[..n]).await?;
                hasher.update(&buf[..n]);
                remaining -= n as u64;
            }
            _ => {
                let _ = tokio::fs::remove_file(&dest_path).await;
                write_framed(
                    &mut send,
                    &FileTransferAck {
                        ok: false,
                        saved_path: String::new(),
                        error: Some("unexpected EOF during file transfer".into()),
                    },
                )
                .await?;
                return Err(anyhow!("unexpected EOF receiving {safe_name}"));
            }
        }
    }
    file.flush().await?;

    let actual_digest: [u8; 32] = hasher.finalize().into();
    if actual_digest != header.sha256 {
        let _ = tokio::fs::remove_file(&dest_path).await;
        write_framed(
            &mut send,
            &FileTransferAck {
                ok: false,
                saved_path: String::new(),
                error: Some("SHA-256 校验失败".into()),
            },
        )
        .await?;
        return Err(anyhow!("SHA-256 mismatch for {safe_name}"));
    }

    let saved_str = dest_path.to_string_lossy().to_string();
    let _ = state.events.send(HostEvent::FileReceived {
        file_name: safe_name,
        saved_path: saved_str.clone(),
        bytes: header.file_size,
    });
    write_framed(
        &mut send,
        &FileTransferAck {
            ok: true,
            saved_path: saved_str,
            error: None,
        },
    )
    .await?;
    let _ = send.finish();
    Ok(())
}

async fn handle_ping_stream(mut send: SendStream, mut recv: RecvStream) {
    while let Ok(msg) = read_framed::<ControlMessage>(&mut recv).await {
        if let ControlMessage::Ping { seq, sent_us } = msg {
            if write_framed(&mut send, &ControlMessage::Pong { seq, sent_us })
                .await
                .is_err()
            {
                break;
            }
        }
    }
}

async fn handle_terminal_stream(mut send: SendStream, mut recv: RecvStream) -> Result<()> {
    let (cols, rows) = match read_framed::<TerminalMessage>(&mut recv).await? {
        TerminalMessage::Open { cols, rows } => (cols.max(20), rows.max(5)),
        other => return Err(anyhow!("expected TerminalMessage::Open, got {other:?}")),
    };

    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .context("open PTY")?;

    let mut cmd = if cfg!(windows) {
        CommandBuilder::new("powershell.exe")
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| {
            if cfg!(target_os = "macos") {
                "/bin/zsh".to_string()
            } else {
                "/bin/bash".to_string()
            }
        });
        let mut c = CommandBuilder::new(shell);
        c.env("TERM", "xterm-256color");
        c
    };
    if let Some(home) = dirs::home_dir() {
        cmd.cwd(home);
    }

    let mut child = pair.slave.spawn_command(cmd).context("spawn shell in PTY")?;
    drop(pair.slave);

    let mut pty_reader = pair.master.try_clone_reader().context("clone PTY reader")?;
    let pty_writer = Arc::new(Mutex::new(pair.master.take_writer().context("take PTY writer")?));
    let pty_master = Arc::new(Mutex::new(pair.master));

    let (out_tx, mut out_rx) = mpsc::channel::<TerminalMessage>(64);
    let out_tx_reader = out_tx.clone();
    std::thread::Builder::new()
        .name("nodex-pty-reader".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match pty_reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out_tx_reader
                            .blocking_send(TerminalMessage::Output(buf[..n].to_vec()))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = out_tx_reader.blocking_send(TerminalMessage::Closed { exit_code: None });
        })?;

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if write_framed(&mut send, &msg).await.is_err() {
                break;
            }
            if matches!(msg, TerminalMessage::Closed { .. }) {
                break;
            }
        }
        let _ = send.finish();
    });

    while let Ok(msg) = read_framed::<TerminalMessage>(&mut recv).await {
        match msg {
            TerminalMessage::Input(bytes) => {
                if let Ok(mut w) = pty_writer.lock() {
                    let _ = w.write_all(&bytes);
                    let _ = w.flush();
                }
            }
            TerminalMessage::Resize { cols, rows } => {
                if let Ok(m) = pty_master.lock() {
                    let _ = m.resize(PtySize {
                        rows: rows.max(5),
                        cols: cols.max(20),
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
            }
            TerminalMessage::Closed { .. } => break,
            _ => {}
        }
    }

    let _ = child.kill();
    writer_task.abort();
    Ok(())
}

async fn handle_unlock_stream(
    mut send: SendStream,
    mut recv: RecvStream,
    state: Arc<HostSharedState>,
    is_loopback_peer: bool,
    capture_source: CaptureSourceKind,
) -> Result<()> {
    let req: UnlockRequest = read_framed(&mut recv).await?;

    let resp = if capture_source == CaptureSourceKind::VirtualTestCanvas {
        UnlockResponse {
            ok: false,
            was_locked: false,
            message: "虚拟测试画布不支持远程开锁".to_string(),
        }
    } else if is_loopback_peer && !state.allow_loopback_input.load(Ordering::Relaxed) {
        UnlockResponse {
            ok: false,
            was_locked: false,
            message: "回环安全模式已阻止自动开锁输入".to_string(),
        }
    } else if req.password.is_empty() || req.password.len() > 256 {
        UnlockResponse {
            ok: false,
            was_locked: false,
            message: "开锁密码长度无效".to_string(),
        }
    } else {
        let password = req.password;
        match tokio::task::spawn_blocking(move || unlock_screen(&password)).await {
            Ok(UnlockOutcome::AlreadyUnlocked) => UnlockResponse {
                ok: true,
                was_locked: false,
                message: "远端屏幕当前未锁定".to_string(),
            },
            Ok(UnlockOutcome::Unlocked) => {
                info!("unlocked host screen per authenticated client request");
                UnlockResponse {
                    ok: true,
                    was_locked: true,
                    message: "已自动解锁远端屏幕".to_string(),
                }
            }
            Ok(UnlockOutcome::Unsupported(message)) => UnlockResponse {
                ok: false,
                was_locked: true,
                message,
            },
            Ok(UnlockOutcome::Failed(message)) => UnlockResponse {
                ok: false,
                was_locked: true,
                message,
            },
            Err(e) => UnlockResponse {
                ok: false,
                was_locked: false,
                message: format!("开锁任务执行异常：{e}"),
            },
        }
    };

    write_framed(&mut send, &resp).await?;
    let _ = send.finish();
    Ok(())
}
