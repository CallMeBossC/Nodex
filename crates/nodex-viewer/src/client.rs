use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use chrono::Utc;
use nodex_crypto::{decrypt_peer_secret, DeviceIdentity, Spake2Session, TrustStore, TrustedPeer};
use nodex_discovery::local_hostname;
use nodex_platform::clipboard::{new_system_seeded, recommended_poll_interval};
use nodex_platform::{create_decoder, DecodedFrame, VideoDecoder};
use nodex_protocol::{
    AuthChallengeMode, AuthMessage, AuthSecretKind, ClipboardMessage, ControlMessage,
    DisplayDescriptor, FileTransferAck, FileTransferHeader, FrameReassembler, InputEvent,
    StreamConfig, StreamKind, UnlockRequest, UnlockResponse, VideoCodec, PROTOCOL_VERSION,
};
use nodex_transport::{open_typed_bi_stream, read_framed, write_framed, QuicClient};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub struct ViewerConnectOptions {
    pub addr: SocketAddr,
    pub device_name: String,
    pub expected_fingerprint: Option<String>,
    pub pairing_secret: Option<String>,
    pub auth_kind: AuthSecretKind,
    pub data_dir: PathBuf,
    pub initial_stream: StreamConfig,
    pub is_loopback: bool,
}

#[derive(Debug, Clone)]
pub struct SessionTelemetry {
    pub connected: bool,
    pub reconnecting: bool,
    pub status_text: String,
    pub server_name: String,
    pub server_device_id: String,
    pub server_os: String,
    pub capture_source: String,
    pub supported_codecs: Vec<VideoCodec>,
    pub rtt_ms: f32,
    pub rx_fps: f32,
    pub host_encode_ms: f32,
    pub decode_ms: f32,
    pub bitrate_mbps: f32,
    pub packet_loss_pct: f32,
    pub fec_recovered: u64,
    pub dropped_frames: u64,
    pub width: u32,
    pub height: u32,
    pub codec: VideoCodec,
    pub displays: Vec<DisplayDescriptor>,
    pub has_saved_unlock_password: bool,
    pub transfer_banner: Option<String>,
    pub error: Option<String>,
}

impl Default for SessionTelemetry {
    fn default() -> Self {
        Self {
            connected: false,
            reconnecting: false,
            status_text: "正在连接被控端…".to_string(),
            server_name: String::new(),
            server_device_id: String::new(),
            server_os: String::new(),
            capture_source: "virtual".to_string(),
            supported_codecs: vec![VideoCodec::H264],
            rtt_ms: 0.0,
            rx_fps: 0.0,
            host_encode_ms: 0.0,
            decode_ms: 0.0,
            bitrate_mbps: 0.0,
            packet_loss_pct: 0.0,
            fec_recovered: 0,
            dropped_frames: 0,
            width: 0,
            height: 0,
            codec: VideoCodec::Hevc,
            displays: Vec::new(),
            has_saved_unlock_password: false,
            transfer_banner: None,
            error: None,
        }
    }
}

pub enum ClientCommand {
    Input(InputEvent),
    UpdateStream(StreamConfig),
    SelectDisplay(u32),
    RequestKeyFrame,
    LockRemoteScreen,
    UnlockRemoteScreen,
    SetClipboardSync(bool),
    SyncClipboardNow,
    SendFile(PathBuf),
    Disconnect,
}

#[derive(Clone)]
pub struct SharedViewerState {
    /// Drop-oldest 1-slot buffer ensures rendering never lags behind decode.
    pub latest_frame: Arc<Mutex<Option<DecodedFrame>>>,
    pub telemetry: Arc<Mutex<SessionTelemetry>>,
}

impl Default for SharedViewerState {
    fn default() -> Self {
        Self {
            latest_frame: Arc::new(Mutex::new(None)),
            telemetry: Arc::new(Mutex::new(SessionTelemetry::default())),
        }
    }
}

pub fn compute_loss_pct(expected: u64, lost: u64) -> f32 {
    if expected == 0 {
        0.0
    } else {
        ((lost as f32 / expected as f32) * 100.0).clamp(0.0, 100.0)
    }
}

pub fn negotiate_codecs(host_codecs: &[VideoCodec], local_codecs: &[VideoCodec]) -> Vec<VideoCodec> {
    let mut common = Vec::new();
    for c in local_codecs {
        if host_codecs.contains(c) && !common.contains(c) {
            common.push(*c);
        }
    }
    if common.is_empty() {
        vec![VideoCodec::H264]
    } else {
        common
    }
}

pub fn spawn_client_thread(
    opts: ViewerConnectOptions,
    shared: SharedViewerState,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> mpsc::UnboundedSender<ClientCommand> {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("nodex-viewer-net".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build tokio runtime");
            rt.block_on(async move {
                let backoffs = [1u64, 2, 4, 8, 8];
                let mut attempt = 0usize;
                loop {
                    let result = run_client_session(
                        &opts,
                        shared.clone(),
                        &mut cmd_rx,
                        on_wake.clone(),
                    )
                    .await;
                    match result {
                        Ok(true) => {
                            // Clean user-initiated disconnect
                            break;
                        }
                        Ok(false) => {
                            // Unexpected drop -> auto reconnect
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            // Do not retry hard auth failures
                            if msg.contains("配对码")
                                || msg.contains("密码")
                                || msg.contains("尚未信任")
                                || msg.contains("拒绝")
                            {
                                let mut t = shared.telemetry.lock().unwrap();
                                t.connected = false;
                                t.reconnecting = false;
                                t.error = Some(msg.clone());
                                t.status_text = format!("连接失败: {msg}");
                                drop(t);
                                on_wake();
                                break;
                            }
                            warn!("viewer session error: {e:#}");
                            let mut t = shared.telemetry.lock().unwrap();
                            t.error = Some(msg);
                            drop(t);
                        }
                    }

                    if attempt >= backoffs.len() {
                        let mut t = shared.telemetry.lock().unwrap();
                        t.connected = false;
                        t.reconnecting = false;
                        t.status_text = "连接已断开，重连次数已用尽".to_string();
                        drop(t);
                        on_wake();
                        break;
                    }
                    let wait_s = backoffs[attempt];
                    attempt += 1;
                    {
                        let mut t = shared.telemetry.lock().unwrap();
                        t.connected = false;
                        t.reconnecting = true;
                        t.status_text = format!("连接中断，{wait_s}s 后自动重连 ({attempt}/5)…");
                    }
                    on_wake();
                    tokio::time::sleep(Duration::from_secs(wait_s)).await;
                }
            });
        })
        .expect("spawn viewer net thread");
    cmd_tx
}

/// Returns `Ok(true)` if disconnected cleanly by user, `Ok(false)` if dropped unexpectedly.
async fn run_client_session(
    opts: &ViewerConnectOptions,
    shared: SharedViewerState,
    cmd_rx: &mut mpsc::UnboundedReceiver<ClientCommand>,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<bool> {
    nodex_crypto::install_ring_provider();
    let identity = DeviceIdentity::load_or_create(&opts.data_dir)?;
    let trust_store = TrustStore::load_or_create(&opts.data_dir)?;
    let client = QuicClient::new(&identity, opts.expected_fingerprint.clone())?;

    {
        let mut t = shared.telemetry.lock().unwrap();
        t.status_text = format!("正在建立 QUIC mTLS 加密隧道 ({})…", opts.addr);
        t.codec = opts.initial_stream.codec;
    }
    on_wake();

    let (conn, server_fp) = client.connect(opts.addr).await?;
    let (mut ctrl_send, mut ctrl_recv) = open_typed_bi_stream(&conn, StreamKind::Control).await?;

    write_framed(
        &mut ctrl_send,
        &AuthMessage::Hello {
            client_device_id: identity.device_id().to_string(),
            client_name: local_hostname(),
            protocol_version: PROTOCOL_VERSION,
        },
    )
    .await?;

    let challenge: AuthMessage = read_framed(&mut ctrl_recv).await?;
    let (mode, server_device_id, server_name, server_os, capture_source, host_codecs, displays) =
        match challenge {
            AuthMessage::AuthChallenge {
                mode,
                server_device_id,
                server_name,
                server_os,
                capture_source,
                supported_codecs,
                displays,
                ..
            } => (
                mode,
                server_device_id,
                server_name,
                server_os,
                capture_source,
                supported_codecs,
                displays,
            ),
            other => return Err(anyhow!("unexpected auth message: {:?}", other)),
        };

    if mode == AuthChallengeMode::PairingRequired {
        let secret = opts
            .pairing_secret
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow!("此设备尚未信任，请输入 6 位配对码或无人值守密码"))?;
        let client_fp = identity.fingerprint().to_string();
        let spake = Spake2Session::new_client(secret.trim(), &client_fp, &server_fp);
        write_framed(
            &mut ctrl_send,
            &AuthMessage::Spake2Msg {
                kind: opts.auth_kind,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await?;
        let server_msg = match read_framed::<AuthMessage>(&mut ctrl_recv).await? {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            other => return Err(anyhow!("expected Spake2Msg, got {:?}", other)),
        };
        let shared_key = spake
            .finish(&server_msg)
            .map_err(|_| anyhow!("SPAKE2 密钥协商失败"))?;
        let client_confirm = Spake2Session::compute_confirm(&shared_key, b"nodex-client-confirm");
        write_framed(&mut ctrl_send, &AuthMessage::Spake2Confirm(client_confirm)).await?;
        match read_framed::<AuthMessage>(&mut ctrl_recv).await? {
            AuthMessage::Spake2Confirm(tag) => {
                if Spake2Session::verify_confirm(&shared_key, b"nodex-server-confirm", &tag)
                    .is_err()
                {
                    return Err(anyhow!("配对码或密码错误"));
                }
            }
            AuthMessage::AuthResult { ok: false, reason, .. } => {
                return Err(anyhow!("{}", reason.unwrap_or_else(|| "配对被拒绝".into())));
            }
            other => return Err(anyhow!("unexpected pairing response: {:?}", other)),
        }
    }

    match read_framed::<AuthMessage>(&mut ctrl_recv).await? {
        AuthMessage::AuthResult { ok: true, .. } => {
            let _ = trust_store.add_or_update(TrustedPeer {
                device_id: server_device_id.clone(),
                fingerprint: server_fp.clone(),
                name: server_name.clone(),
                last_addr: opts.addr.to_string(),
                mac_addr: None,
                os: server_os.clone(),
                trusted_at: Utc::now(),
                unlock_password_enc: None,
            });
        }
        AuthMessage::AuthResult { ok: false, reason, .. } => {
            return Err(anyhow!("{}", reason.unwrap_or_else(|| "认证失败".into())));
        }
        other => return Err(anyhow!("expected AuthResult, got {:?}", other)),
    }

    let saved_unlock_password = trust_store
        .get(&server_fp)
        .and_then(|peer| peer.unlock_password_enc)
        .and_then(|enc| match decrypt_peer_secret(&identity, &server_fp, &enc) {
            Ok(pw) if !pw.is_empty() => Some(pw),
            Ok(_) => None,
            Err(e) => {
                warn!("failed to decrypt saved unlock password: {e}");
                None
            }
        });

    let mut start_cfg = opts.initial_stream.clone();
    // Auto-negotiate codec against BOTH host's and local client's supported codecs
    let common_codecs = negotiate_codecs(&host_codecs, &nodex_platform::supported_codecs());
    if !common_codecs.contains(&start_cfg.codec) {
        start_cfg.codec = common_codecs[0];
    }
    let active_common_codecs = common_codecs.clone();
    if start_cfg.display_id == 0 {
        let candidates = displays
            .iter()
            .filter(|d| !(capture_source == "screen" && d.id == 9999));
        if let Some(primary) = candidates
            .clone()
            .find(|d| d.is_primary)
            .or_else(|| candidates.clone().next())
        {
            start_cfg.display_id = primary.id;
        }
    }
    let mut active_display_id = start_cfg.display_id;

    {
        let mut t = shared.telemetry.lock().unwrap();
        t.connected = true;
        t.reconnecting = false;
        t.status_text = "已连接".to_string();
        t.server_name = server_name.clone();
        t.server_device_id = server_device_id.clone();
        t.server_os = server_os.clone();
        t.capture_source = capture_source.clone();
        t.supported_codecs = common_codecs;
        t.codec = start_cfg.codec;
        t.displays = displays.clone();
        t.has_saved_unlock_password = saved_unlock_password.is_some();
        t.error = None;
    }
    on_wake();
    info!(
        "Connected to {} ({}) [os={}, source={}, codec={:?}]",
        server_name, server_device_id, server_os, capture_source, start_cfg.codec
    );

    write_framed(&mut ctrl_send, &ControlMessage::StartStream(start_cfg.clone())).await?;

    if !opts.is_loopback {
        if let Some(pw) = saved_unlock_password.clone() {
            spawn_remote_unlock(
                conn.clone(),
                pw,
                shared.clone(),
                on_wake.clone(),
                false,
            );
        }
    }

    let (mut input_send, _input_recv) = open_typed_bi_stream(&conn, StreamKind::Input).await?;
    let (mut cb_send, mut cb_recv) = open_typed_bi_stream(&conn, StreamKind::Clipboard).await?;
    let (mut ping_send, mut ping_recv) = open_typed_bi_stream(&conn, StreamKind::Ping).await?;

    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<ControlMessage>();
    let ctrl_writer = tokio::spawn(async move {
        while let Some(msg) = ctrl_rx.recv().await {
            if write_framed(&mut ctrl_send, &msg).await.is_err() {
                break;
            }
        }
    });

    let shared_ctrl = shared.clone();
    let wake_ctrl = on_wake.clone();
    let ctrl_reader = tokio::spawn(async move {
        while let Ok(msg) = read_framed::<ControlMessage>(&mut ctrl_recv).await {
            match msg {
                ControlMessage::HostTelemetry {
                    encode_us,
                    active_codec,
                    width,
                    height,
                    capture_source,
                    ..
                } => {
                    let mut t = shared_ctrl.telemetry.lock().unwrap();
                    t.host_encode_ms = encode_us as f32 / 1000.0;
                    t.codec = active_codec;
                    t.width = width;
                    t.height = height;
                    t.capture_source = capture_source.clone();
                    if capture_source == "screen" && width > 0 && t.status_text == "远端屏幕采集失败" {
                        t.error = None;
                        t.status_text = "已连接".to_string();
                    }
                }
                ControlMessage::CaptureError { message } => {
                    let mut t = shared_ctrl.telemetry.lock().unwrap();
                    t.error = Some(message);
                    t.status_text = "远端屏幕采集失败".to_string();
                    drop(t);
                    wake_ctrl();
                }
                _ => {}
            }
        }
    });

    let shared_ping = shared.clone();
    let start_instant = Instant::now();
    let ping_task = tokio::spawn(async move {
        let mut seq = 1u64;
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            let sent_us = start_instant.elapsed().as_micros() as u64;
            if write_framed(&mut ping_send, &ControlMessage::Ping { seq, sent_us })
                .await
                .is_err()
            {
                break;
            }
            if let Ok(ControlMessage::Pong { sent_us: echo, .. }) =
                read_framed::<ControlMessage>(&mut ping_recv).await
            {
                let now_us = start_instant.elapsed().as_micros() as u64;
                let rtt_ms = (now_us.saturating_sub(echo)) as f32 / 1000.0;
                let mut t = shared_ping.telemetry.lock().unwrap();
                t.rtt_ms = if t.rtt_ms <= 0.01 {
                    rtt_ms
                } else {
                    t.rtt_ms * 0.7 + rtt_ms * 0.3
                };
            } else {
                break;
            }
            seq += 1;
        }
    });

    let clipboard_enabled = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let cb_notify = Arc::new(tokio::sync::Notify::new());
    let cb_sync = tokio::task::spawn_blocking(new_system_seeded)
        .await
        .ok()
        .map(|engine| Arc::new(Mutex::new(engine)));

    let cb_flag_r = clipboard_enabled.clone();
    let cb_sync_r = cb_sync.clone();
    let cb_reader = tokio::spawn(async move {
        while let Ok(ClipboardMessage::Text(text)) =
            read_framed::<ClipboardMessage>(&mut cb_recv).await
        {
            if !cb_flag_r.load(std::sync::atomic::Ordering::Relaxed) {
                continue;
            }
            if let Some(sync) = cb_sync_r.clone() {
                match tokio::task::spawn_blocking(move || {
                    sync.lock().unwrap().apply_remote_text(&text)
                })
                .await
                {
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => debug!("viewer clipboard apply failed: {e}"),
                    Err(e) => debug!("viewer clipboard apply task failed: {e}"),
                }
            }
        }
    });

    let cb_flag_w = clipboard_enabled.clone();
    let cb_sync_w = cb_sync.clone();
    let cb_notify_w = cb_notify.clone();
    let cb_writer = tokio::spawn(async move {
        let mut tick = tokio::time::interval(recommended_poll_interval());
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = cb_notify_w.notified() => {}
            }
            if !cb_flag_w.load(std::sync::atomic::Ordering::Relaxed) {
                continue;
            }
            let Some(sync) = cb_sync_w.clone() else {
                continue;
            };
            let changed =
                tokio::task::spawn_blocking(move || sync.lock().unwrap().poll_local_change())
                    .await
                    .ok()
                    .flatten();
            if let Some(text) = changed {
                if write_framed(&mut cb_send, &ClipboardMessage::Text(text))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    });

    let conn_video = conn.clone();
    let shared_video = shared.clone();
    let ctrl_video = ctrl_tx.clone();
    let wake_video = on_wake.clone();
    let initial_codec = start_cfg.codec;
    let video_closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let vc_flag = video_closed.clone();
    let video_task = tokio::spawn(async move {
        let mut reassembler = FrameReassembler::default();
        let (dec_tx, dec_rx) =
            std::sync::mpsc::sync_channel::<nodex_protocol::ReassembledFrame>(6);
        let shared_dec = shared_video.clone();
        let ctrl_dec = ctrl_video.clone();
        let wake_dec = wake_video.clone();
        let fec_recovered_shared = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let dropped_frames_shared = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let fec_dec = fec_recovered_shared.clone();
        let drop_dec = dropped_frames_shared.clone();

        let dec_thread = std::thread::Builder::new()
            .name("nodex-viewer-dec".into())
            .spawn(move || {
                let mut decoder: Option<Box<dyn VideoDecoder>> = match create_decoder(initial_codec)
                {
                    Ok(d) => Some(d),
                    Err(e) => {
                        warn!("create_decoder({:?}) failed: {e}", initial_codec);
                        shared_dec.telemetry.lock().unwrap().error =
                            Some(format!("解码器初始化失败 ({:?}): {e}", initial_codec));
                        wake_dec();
                        None
                    }
                };
                let mut active_codec = initial_codec;
                let mut last_kf_req = Instant::now() - Duration::from_secs(1);
                let mut recent_frames = std::collections::VecDeque::<Instant>::new();
                let mut last_fps_update = Instant::now();

                loop {
                    let frame_opt = match dec_rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(f) => Some(f),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    };

                    if let Some(frame) = frame_opt {
                        if frame.codec != active_codec || decoder.is_none() {
                            decoder = match create_decoder(frame.codec) {
                                Ok(d) => {
                                    shared_dec.telemetry.lock().unwrap().error = None;
                                    Some(d)
                                }
                                Err(e) => {
                                    warn!("create_decoder({:?}) failed: {e}", frame.codec);
                                    shared_dec.telemetry.lock().unwrap().error =
                                        Some(format!("解码器初始化失败 ({:?}): {e}", frame.codec));
                                    wake_dec();
                                    None
                                }
                            };
                            active_codec = frame.codec;
                        }
                        if let Some(dec) = decoder.as_mut() {
                            let t0 = Instant::now();
                            match dec.decode(&frame.data, frame.pts_us) {
                                Ok(Some(decoded)) => {
                                    let last_decode_ms = t0.elapsed().as_micros() as f32 / 1000.0;
                                    let now = Instant::now();
                                    recent_frames.push_back(now);
                                    let w = decoded.width;
                                    let h = decoded.height;
                                    *shared_dec.latest_frame.lock().unwrap() = Some(decoded);
                                    {
                                        let mut t = shared_dec.telemetry.lock().unwrap();
                                        t.width = w;
                                        t.height = h;
                                        t.decode_ms = last_decode_ms;
                                        t.fec_recovered =
                                            fec_dec.load(std::sync::atomic::Ordering::Relaxed);
                                        t.dropped_frames =
                                            drop_dec.load(std::sync::atomic::Ordering::Relaxed);
                                        t.error = None;
                                        t.status_text = "已连接".to_string();
                                    }
                                    wake_dec();
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    debug!("decode error: {e}");
                                    if last_kf_req.elapsed() > Duration::from_millis(250) {
                                        last_kf_req = Instant::now();
                                        let _ = ctrl_dec.send(ControlMessage::RequestKeyFrame {
                                            reason: "decode_error".into(),
                                        });
                                    }
                                }
                            }
                        }
                    }

                    if last_fps_update.elapsed() >= Duration::from_millis(500) {
                        let now = Instant::now();
                        while let Some(&ts) = recent_frames.front() {
                            if now.duration_since(ts) > Duration::from_secs(1) {
                                recent_frames.pop_front();
                            } else {
                                break;
                            }
                        }
                        let rolling = recent_frames.len() as f32;
                        let mut t = shared_dec.telemetry.lock().unwrap();
                        t.rx_fps = if rolling == 0.0 {
                            0.0
                        } else if t.rx_fps <= 0.01 {
                            rolling
                        } else {
                            t.rx_fps * 0.6 + rolling * 0.4
                        };
                        last_fps_update = now;
                        drop(t);
                        wake_dec();
                    }
                }
            })
            .expect("spawn viewer decode thread");

        let mut stats_start = Instant::now();
        let mut stats_tick = tokio::time::interval(Duration::from_millis(500));
        stats_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Consume the immediate first tick so the first stats window spans ~500ms.
        stats_tick.tick().await;
        let mut bytes_rx = 0usize;
        let mut last_kf_req = Instant::now() - Duration::from_secs(1);
        let mut prev_expected_pkts = 0u64;
        let mut prev_lost_pkts = 0u64;
        let mut loss_window = std::collections::VecDeque::<(u64, u64)>::new();

        loop {
            tokio::select! {
                dgram_res = conn_video.read_datagram() => {
                    let dgram = match dgram_res {
                        Ok(d) => d,
                        Err(_) => break,
                    };
                    bytes_rx += dgram.len();

                    match reassembler.push_datagram(&dgram) {
                        Ok(Some(frame)) => {
                            fec_recovered_shared.store(
                                reassembler.total_fec_recovered,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            if let Err(std::sync::mpsc::TrySendError::Full(_)) = dec_tx.try_send(frame) {
                                reassembler.total_dropped_frames =
                                    reassembler.total_dropped_frames.saturating_add(1);
                                if last_kf_req.elapsed() > Duration::from_millis(250) {
                                    last_kf_req = Instant::now();
                                    let _ = ctrl_video.send(ControlMessage::RequestKeyFrame {
                                        reason: "decode_backpressure".into(),
                                    });
                                }
                            }
                            dropped_frames_shared.store(
                                reassembler.total_dropped_frames,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                        }
                        Ok(None) => {}
                        Err(e) => debug!("bad video datagram: {e}"),
                    }

                    if reassembler.take_needs_keyframe()
                        && last_kf_req.elapsed() > Duration::from_millis(250)
                    {
                        last_kf_req = Instant::now();
                        let _ = ctrl_video.send(ControlMessage::RequestKeyFrame {
                            reason: "packet_loss".into(),
                        });
                    }
                }
                _ = stats_tick.tick() => {
                    reassembler.evict_expired();
                    if reassembler.take_needs_keyframe()
                        && last_kf_req.elapsed() > Duration::from_millis(250)
                    {
                        last_kf_req = Instant::now();
                        let _ = ctrl_video.send(ControlMessage::RequestKeyFrame {
                            reason: "packet_loss".into(),
                        });
                    }
                    dropped_frames_shared.store(
                        reassembler.total_dropped_frames,
                        std::sync::atomic::Ordering::Relaxed,
                    );

                    let elapsed = stats_start.elapsed().as_secs_f32().max(0.001);
                    let cur_expected = reassembler.total_expected_packets;
                    let cur_lost = reassembler.total_lost_packets;
                    let d_exp = cur_expected.saturating_sub(prev_expected_pkts);
                    let d_lost = cur_lost.saturating_sub(prev_lost_pkts);
                    prev_expected_pkts = cur_expected;
                    prev_lost_pkts = cur_lost;

                    loss_window.push_back((d_exp, d_lost));
                    while loss_window.len() > 4 {
                        loss_window.pop_front();
                    }
                    let (win_exp, win_lost) = loss_window
                        .iter()
                        .fold((0u64, 0u64), |(ae, al), &(e, l)| {
                            (ae.saturating_add(e), al.saturating_add(l))
                        });
                    let loss_pct = compute_loss_pct(win_exp, win_lost);

                    let mut t = shared_video.telemetry.lock().unwrap();
                    t.bitrate_mbps = (bytes_rx as f32 * 8.0) / (elapsed * 1_000_000.0);
                    t.packet_loss_pct = loss_pct;
                    t.fec_recovered = reassembler.total_fec_recovered;
                    t.dropped_frames = reassembler.total_dropped_frames;
                    stats_start = Instant::now();
                    bytes_rx = 0;
                    drop(t);
                    wake_video();
                }
            }
        }
        drop(dec_tx);
        let _ = dec_thread.join();
        vc_flag.store(true, std::sync::atomic::Ordering::Relaxed);
    });

    let mut clean_exit = false;
    loop {
        if video_closed.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if conn.close_reason().is_some() {
                    break;
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    clean_exit = true;
                    break;
                };
                match cmd {
                    ClientCommand::Input(ev) => {
                        if write_framed(&mut input_send, &ev).await.is_err() {
                            break;
                        }
                    }
                    ClientCommand::UpdateStream(mut cfg) => {
                        if !active_common_codecs.contains(&cfg.codec) {
                            cfg.codec = active_common_codecs[0];
                        }
                        if cfg.display_id == 0 && active_display_id != 0 {
                            cfg.display_id = active_display_id;
                        } else if cfg.display_id != 0 {
                            active_display_id = cfg.display_id;
                        }
                        let _ = ctrl_tx.send(ControlMessage::UpdateStream(cfg));
                    }
                    ClientCommand::SelectDisplay(did) => {
                        active_display_id = did;
                        let _ = ctrl_tx.send(ControlMessage::SelectDisplay { display_id: did });
                    }
                    ClientCommand::RequestKeyFrame => {
                        let _ = ctrl_tx.send(ControlMessage::RequestKeyFrame {
                            reason: "manual_refresh".into(),
                        });
                    }
                    ClientCommand::LockRemoteScreen => {
                        let _ = ctrl_tx.send(ControlMessage::LockRemoteScreen);
                    }
                    ClientCommand::UnlockRemoteScreen => {
                        if let Some(pw) = saved_unlock_password.clone() {
                            spawn_remote_unlock(
                                conn.clone(),
                                pw,
                                shared.clone(),
                                on_wake.clone(),
                                true,
                            );
                        }
                    }
                    ClientCommand::SetClipboardSync(enabled) => {
                        let was_enabled = clipboard_enabled
                            .swap(enabled, std::sync::atomic::Ordering::Relaxed);
                        if enabled && !was_enabled {
                            if let Some(sync) = cb_sync.clone() {
                                let _ = tokio::task::spawn_blocking(move || {
                                    sync.lock().unwrap().resync_baseline();
                                })
                                .await;
                            }
                        }
                    }
                    ClientCommand::SyncClipboardNow => {
                        if clipboard_enabled.load(std::sync::atomic::Ordering::Relaxed) {
                            cb_notify.notify_one();
                        }
                    }
                    ClientCommand::SendFile(path) => {
                        let conn_ft = conn.clone();
                        let shared_ft = shared.clone();
                        let wake_ft = on_wake.clone();
                        tokio::spawn(async move {
                            if let Err(e) = send_dropped_file(conn_ft, path, shared_ft.clone(), wake_ft.clone()).await {
                                shared_ft.telemetry.lock().unwrap().transfer_banner =
                                    Some(format!("文件发送失败: {e}"));
                                wake_ft();
                            }
                        });
                    }
                    ClientCommand::Disconnect => {
                        let _ = ctrl_tx.send(ControlMessage::Disconnect);
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        clean_exit = true;
                        break;
                    }
                }
            }
        }
    }

    conn.close(0u32.into(), b"viewer closed");
    video_task.abort();
    ctrl_writer.abort();
    ctrl_reader.abort();
    ping_task.abort();
    cb_reader.abort();
    cb_writer.abort();

    if clean_exit {
        let mut t = shared.telemetry.lock().unwrap();
        t.connected = false;
        t.reconnecting = false;
        t.bitrate_mbps = 0.0;
        t.packet_loss_pct = 0.0;
        t.status_text = "会话已断开".to_string();
        drop(t);
        on_wake();
    }
    Ok(clean_exit)
}

async fn send_dropped_file(
    conn: quinn::Connection,
    path: PathBuf,
    shared: SharedViewerState,
    on_wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<()> {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let meta = tokio::fs::metadata(&path).await?;
    let total = meta.len();

    shared.telemetry.lock().unwrap().transfer_banner =
        Some(format!("正在校验并发送 {}…", file_name));
    on_wake();

    let sha_path = path.clone();
    let digest: [u8; 32] = tokio::task::spawn_blocking(move || -> std::io::Result<[u8; 32]> {
        let mut f = std::fs::File::open(&sha_path)?;
        let mut h = Sha256::new();
        std::io::copy(&mut f, &mut h)?;
        Ok(h.finalize().into())
    })
    .await??;

    let (mut ft_send, mut ft_recv) = open_typed_bi_stream(&conn, StreamKind::FileTransfer).await?;
    write_framed(
        &mut ft_send,
        &FileTransferHeader {
            file_name: file_name.clone(),
            file_size: total,
            sha256: digest,
        },
    )
    .await?;

    let mut file = tokio::fs::File::open(&path).await?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut sent = 0u64;
    let started = Instant::now();
    let mut last_update = Instant::now();

    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        ft_send.write_all(&buf[..n]).await?;
        sent += n as u64;
        if last_update.elapsed().as_millis() >= 100 {
            let pct = if total == 0 {
                100.0
            } else {
                (sent as f32 / total as f32) * 100.0
            };
            let mb_s = (sent as f32 / (1024.0 * 1024.0)) / started.elapsed().as_secs_f32().max(0.001);
            shared.telemetry.lock().unwrap().transfer_banner =
                Some(format!("发送 {}  {:.0}% ({:.1} MB/s)", file_name, pct, mb_s));
            on_wake();
            last_update = Instant::now();
        }
    }
    let _ = ft_send.finish();

    let ack: FileTransferAck = read_framed(&mut ft_recv).await?;
    let msg = if ack.ok {
        format!("✓ {} 已送达被控端并校验通过", file_name)
    } else {
        format!("发送失败: {}", ack.error.unwrap_or_default())
    };
    shared.telemetry.lock().unwrap().transfer_banner = Some(msg);
    on_wake();

    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        shared.telemetry.lock().unwrap().transfer_banner = None;
        on_wake();
    });
    Ok(())
}

fn spawn_remote_unlock(
    conn: quinn::Connection,
    password: String,
    shared: SharedViewerState,
    on_wake: Arc<dyn Fn() + Send + Sync>,
    notify_when_unlocked_already: bool,
) {
    tokio::spawn(async move {
        let show_banner = |msg: String| {
            let shared_clear = shared.clone();
            let wake_clear = on_wake.clone();
            let expected = msg.clone();
            shared.telemetry.lock().unwrap().transfer_banner = Some(msg);
            on_wake();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(4)).await;
                let mut t = shared_clear.telemetry.lock().unwrap();
                if t.transfer_banner.as_deref() == Some(expected.as_str()) {
                    t.transfer_banner = None;
                    drop(t);
                    wake_clear();
                }
            });
        };

        let result = async {
            let (mut send, mut recv) = open_typed_bi_stream(&conn, StreamKind::Unlock).await?;
            write_framed(&mut send, &UnlockRequest { password }).await?;
            let _ = send.finish();
            let resp: UnlockResponse = read_framed(&mut recv).await?;
            Ok::<UnlockResponse, anyhow::Error>(resp)
        }
        .await;

        match result {
            Ok(resp) => {
                if resp.ok {
                    if resp.was_locked || notify_when_unlocked_already {
                        show_banner(resp.message);
                    }
                } else {
                    show_banner(resp.message);
                }
            }
            Err(e) => {
                debug!("unlock stream error: {e}");
                if notify_when_unlocked_already {
                    show_banner("被控端版本较旧，不支持远程自动开锁".to_string());
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiate_codecs_intersects_host_and_local() {
        assert_eq!(
            negotiate_codecs(&[VideoCodec::Hevc, VideoCodec::H264], &[VideoCodec::H264]),
            vec![VideoCodec::H264]
        );
        assert_eq!(
            negotiate_codecs(
                &[VideoCodec::Hevc, VideoCodec::H264],
                &[VideoCodec::Hevc, VideoCodec::H264]
            ),
            vec![VideoCodec::Hevc, VideoCodec::H264]
        );
        assert_eq!(
            negotiate_codecs(&[VideoCodec::Hevc], &[VideoCodec::H264]),
            vec![VideoCodec::H264]
        );
    }

    #[test]
    fn compute_loss_pct_handles_edge_cases() {
        assert_eq!(compute_loss_pct(0, 0), 0.0);
        assert_eq!(compute_loss_pct(0, 5), 0.0);
        assert_eq!(compute_loss_pct(100, 0), 0.0);
        assert!((compute_loss_pct(200, 5) - 2.5).abs() < 0.001);
        assert_eq!(compute_loss_pct(10, 25), 100.0);
    }
}
