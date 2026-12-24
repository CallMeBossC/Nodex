use std::path::PathBuf;
use std::time::{Duration, Instant};

use nodex_crypto::{DeviceIdentity, Spake2Session};
use nodex_host::{CaptureSourceKind, HostConfig, HostRuntime};
use nodex_platform::{create_decoder, VideoDecoder};
use nodex_protocol::{
    AuthChallengeMode, AuthMessage, AuthSecretKind, ControlMessage, FileTransferAck,
    FileTransferHeader, FrameReassembler, InputEvent, KeyCode, Modifiers, MouseButton,
    StreamConfig, StreamKind, TerminalMessage, VideoCodec, PROTOCOL_VERSION,
};
use nodex_transport::{open_typed_bi_stream, read_framed, write_framed, QuicClient};
use rand::RngCore;
use sha2::{Digest, Sha256};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nodex_e2e_{label}_{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn run_e2e_for_codec(codec: VideoCodec) {
    nodex_crypto::install_ring_provider();
    let host_dir = temp_dir("host");
    let client_dir = temp_dir("client");
    let pw_client_dir = temp_dir("pwclient");
    let download_dir = temp_dir("downloads");

    let host = HostRuntime::start(
        HostConfig {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            data_dir: host_dir.clone(),
            capture_source: CaptureSourceKind::VirtualTestCanvas,
            initial_pairing_code: Some("482910".to_string()),
            unattended_password: Some("NodeX!2026".to_string()),
            allow_loopback_input: true,
            download_dir: download_dir.clone(),
            enable_mdns: false,
        },
        None,
    )
    .expect("start host runtime");

    let addr = host.local_addr().unwrap();
    let server_fp = host.fingerprint().to_string();
    let client_id = DeviceIdentity::load_or_create(&client_dir).unwrap();
    let client = QuicClient::new(&client_id, Some(server_fp.clone())).unwrap();

    // 1. Verify WRONG pairing code is rejected
    {
        let (conn, peer_fp) = client.connect(addr).await.unwrap();
        let (mut cs, mut cr) = open_typed_bi_stream(&conn, StreamKind::Control).await.unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Hello {
                client_device_id: client_id.device_id().into(),
                client_name: "E2E-Bad".into(),
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        let _ch: AuthMessage = read_framed(&mut cr).await.unwrap();
        let spake = Spake2Session::new_client("000000", client_id.fingerprint(), &peer_fp);
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Msg {
                kind: AuthSecretKind::PairingCode,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await
        .unwrap();
        let smsg = match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            other => panic!("unexpected: {other:?}"),
        };
        let key = spake.finish(&smsg).unwrap();
        let confirm = Spake2Session::compute_confirm(&key, b"nodex-client-confirm");
        write_framed(&mut cs, &AuthMessage::Spake2Confirm(confirm))
            .await
            .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthResult { ok: false, .. } => {}
            other => panic!("expected AuthResult ok=false, got {other:?}"),
        }
        conn.close(0u32.into(), b"done bad test");
    }

    // 1b. Verify UNATTENDED PASSWORD auth (separate client identity)
    {
        let pw_id = DeviceIdentity::load_or_create(&pw_client_dir).unwrap();
        let pw_client = QuicClient::new(&pw_id, Some(server_fp.clone())).unwrap();

        // Wrong password rejected
        let (conn, peer_fp) = pw_client.connect(addr).await.unwrap();
        let (mut cs, mut cr) = open_typed_bi_stream(&conn, StreamKind::Control).await.unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Hello {
                client_device_id: pw_id.device_id().into(),
                client_name: "E2E-PW-Bad".into(),
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthChallenge { has_unattended_password: true, supported_codecs, .. } => {
                assert!(!supported_codecs.is_empty());
            }
            other => panic!("expected has_unattended_password=true, got {other:?}"),
        }
        let spake = Spake2Session::new_client("WrongPass", pw_id.fingerprint(), &peer_fp);
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Msg {
                kind: AuthSecretKind::UnattendedPassword,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await
        .unwrap();
        let smsg = match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            other => panic!("unexpected: {other:?}"),
        };
        let key = spake.finish(&smsg).unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Confirm(Spake2Session::compute_confirm(&key, b"nodex-client-confirm")),
        )
        .await
        .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthResult { ok: false, .. } => {}
            other => panic!("expected AuthResult ok=false for wrong password, got {other:?}"),
        }
        conn.close(0u32.into(), b"bad pw");

        // Correct password accepted
        let (conn, peer_fp) = pw_client.connect(addr).await.unwrap();
        let (mut cs, mut cr) = open_typed_bi_stream(&conn, StreamKind::Control).await.unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Hello {
                client_device_id: pw_id.device_id().into(),
                client_name: "E2E-PW-OK".into(),
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        let _ch: AuthMessage = read_framed(&mut cr).await.unwrap();
        let spake = Spake2Session::new_client("NodeX!2026", pw_id.fingerprint(), &peer_fp);
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Msg {
                kind: AuthSecretKind::UnattendedPassword,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await
        .unwrap();
        let smsg = match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            other => panic!("unexpected: {other:?}"),
        };
        let key = spake.finish(&smsg).unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Confirm(Spake2Session::compute_confirm(&key, b"nodex-client-confirm")),
        )
        .await
        .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Confirm(tag) => {
                Spake2Session::verify_confirm(&key, b"nodex-server-confirm", &tag).unwrap();
            }
            other => panic!("expected server confirm, got {other:?}"),
        }
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthResult { ok: true, trusted: true, .. } => {}
            other => panic!("expected AuthResult ok=true for unattended password, got {other:?}"),
        }
        conn.close(0u32.into(), b"ok pw");
    }

    // 2. Verify CORRECT pairing code succeeds & persists trust
    {
        let (conn, peer_fp) = client.connect(addr).await.unwrap();
        let (mut cs, mut cr) = open_typed_bi_stream(&conn, StreamKind::Control).await.unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Hello {
                client_device_id: client_id.device_id().into(),
                client_name: "E2E-Client".into(),
                protocol_version: PROTOCOL_VERSION,
            },
        )
        .await
        .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthChallenge { mode: AuthChallengeMode::PairingRequired, .. } => {}
            other => panic!("expected PairingRequired, got {other:?}"),
        }
        let spake = Spake2Session::new_client("482910", client_id.fingerprint(), &peer_fp);
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Msg {
                kind: AuthSecretKind::PairingCode,
                payload: spake.outbound_msg().to_vec(),
            },
        )
        .await
        .unwrap();
        let smsg = match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Msg { payload, .. } => payload,
            other => panic!("unexpected: {other:?}"),
        };
        let key = spake.finish(&smsg).unwrap();
        write_framed(
            &mut cs,
            &AuthMessage::Spake2Confirm(Spake2Session::compute_confirm(&key, b"nodex-client-confirm")),
        )
        .await
        .unwrap();
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::Spake2Confirm(tag) => {
                Spake2Session::verify_confirm(&key, b"nodex-server-confirm", &tag).unwrap();
            }
            other => panic!("expected server confirm, got {other:?}"),
        }
        match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
            AuthMessage::AuthResult { ok: true, trusted: true, .. } => {}
            other => panic!("expected AuthResult ok=true, got {other:?}"),
        }
        conn.close(0u32.into(), b"paired");
    }

    // 3. Reconnect via mTLS pinned Ed25519 trust with ZERO pairing prompt!
    let (conn, _) = client.connect(addr).await.unwrap();
    let (mut cs, mut cr) = open_typed_bi_stream(&conn, StreamKind::Control).await.unwrap();
    write_framed(
        &mut cs,
        &AuthMessage::Hello {
            client_device_id: client_id.device_id().into(),
            client_name: "E2E-Client".into(),
            protocol_version: PROTOCOL_VERSION,
        },
    )
    .await
    .unwrap();
    match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
        AuthMessage::AuthChallenge { mode: AuthChallengeMode::Trusted, .. } => {}
        other => panic!("expected Trusted auto-login, got {other:?}"),
    }
    match read_framed::<AuthMessage>(&mut cr).await.unwrap() {
        AuthMessage::AuthResult { ok: true, trusted: true, .. } => {}
        other => panic!("expected AuthResult ok=true, got {other:?}"),
    }

    // Start live hardware-encoded video stream
    write_framed(
        &mut cs,
        &ControlMessage::StartStream(StreamConfig {
            codec,
            fps: 60,
            bitrate_kbps: 15_000,
            chroma_444: false,
            display_id: 9999,
            show_cursor: true,
            max_width: 1280,
            max_height: 720,
        }),
    )
    .await
    .unwrap();

    // 4. Send remote mouse & keyboard events
    let (mut input_send, _) = open_typed_bi_stream(&conn, StreamKind::Input).await.unwrap();
    write_framed(&mut input_send, &InputEvent::MouseMove { norm_x: 0.42, norm_y: 0.68 }).await.unwrap();
    write_framed(&mut input_send, &InputEvent::MouseButton { button: MouseButton::Left, pressed: true }).await.unwrap();
    write_framed(&mut input_send, &InputEvent::MouseButton { button: MouseButton::Left, pressed: false }).await.unwrap();
    write_framed(
        &mut input_send,
        &InputEvent::Key {
            key: KeyCode::N,
            pressed: true,
            modifiers: Modifiers::default(),
        },
    )
    .await
    .unwrap();
    write_framed(
        &mut input_send,
        &InputEvent::Key {
            key: KeyCode::N,
            pressed: false,
            modifiers: Modifiers::default(),
        },
    )
    .await
    .unwrap();

    // 4b. Test interactive remote PTY terminal
    let term_conn = conn.clone();
    let term_task = tokio::spawn(async move {
        let (mut ts, mut tr) = open_typed_bi_stream(&term_conn, StreamKind::Terminal).await.unwrap();
        write_framed(&mut ts, &TerminalMessage::Open { cols: 80, rows: 24 }).await.unwrap();
        write_framed(&mut ts, &TerminalMessage::Input(b"echo NODEX_PTY_OK\nexit\n".to_vec()))
            .await
            .unwrap();
        let mut collected = String::new();
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(4) {
            match tokio::time::timeout(Duration::from_millis(800), read_framed::<TerminalMessage>(&mut tr)).await {
                Ok(Ok(TerminalMessage::Output(bytes))) => {
                    collected.push_str(&String::from_utf8_lossy(&bytes));
                    if collected.contains("NODEX_PTY_OK") {
                        break;
                    }
                }
                Ok(Ok(TerminalMessage::Closed { .. })) | Ok(Err(_)) => break,
                Err(_) => continue,
                _ => {}
            }
        }
        assert!(collected.contains("NODEX_PTY_OK"), "PTY output did not contain marker: {collected:?}");
    });

    // 5. Measure RTT over Ping stream
    let (mut ping_send, mut ping_recv) = open_typed_bi_stream(&conn, StreamKind::Ping).await.unwrap();
    let t_ping = Instant::now();
    write_framed(&mut ping_send, &ControlMessage::Ping { seq: 1, sent_us: 0 }).await.unwrap();
    let _: ControlMessage = read_framed(&mut ping_recv).await.unwrap();
    let rtt_ms = t_ping.elapsed().as_secs_f32() * 1000.0;

    // 6. Concurrently transfer a 4MB random file and verify SHA-256
    let file_size = 4 * 1024 * 1024usize;
    let mut file_bytes = vec![0u8; file_size];
    rand::thread_rng().fill_bytes(&mut file_bytes);
    let expected_sha: [u8; 32] = Sha256::digest(&file_bytes).into();
    let conn_ft = conn.clone();
    let ft_task = tokio::spawn(async move {
        let (mut fs, mut fr) = open_typed_bi_stream(&conn_ft, StreamKind::FileTransfer).await.unwrap();
        let started = Instant::now();
        write_framed(
            &mut fs,
            &FileTransferHeader {
                file_name: "loopback_4mb.bin".into(),
                file_size: file_size as u64,
                sha256: expected_sha,
            },
        )
        .await
        .unwrap();
        for chunk in file_bytes.chunks(64 * 1024) {
            fs.write_all(chunk).await.unwrap();
        }
        let _ = fs.finish();
        let ack: FileTransferAck = read_framed(&mut fr).await.unwrap();
        let mb_s = (file_size as f32 / (1024.0 * 1024.0)) / started.elapsed().as_secs_f32().max(0.001);
        (ack, mb_s)
    });

    // 7. Receive & hardware-decode >= 20 live video frames!
    let mut reassembler = FrameReassembler::default();
    let mut decoder: Box<dyn VideoDecoder> = create_decoder(codec).unwrap();
    let mut decoded_frames = 0usize;
    let mut total_bytes = 0usize;
    let mut total_dec_ms = 0.0f32;
    let stream_start = Instant::now();

    while decoded_frames < 20 && stream_start.elapsed() < Duration::from_secs(6) {
        let dgram = tokio::time::timeout(Duration::from_secs(2), conn.read_datagram())
            .await
            .expect("timed out waiting for video datagram")
            .unwrap();
        total_bytes += dgram.len();
        if let Some(frame) = reassembler.push_datagram(&dgram).unwrap() {
            let td = Instant::now();
            if let Some(decoded) = decoder.decode(&frame.data, frame.pts_us).unwrap() {
                total_dec_ms += td.elapsed().as_secs_f32() * 1000.0;
                assert_eq!(decoded.width, 1280);
                assert_eq!(decoded.height, 720);
                decoded_frames += 1;
            }
        }
    }

    let elapsed_s = stream_start.elapsed().as_secs_f32().max(0.001);
    let fps = decoded_frames as f32 / elapsed_s;
    let mbps = (total_bytes as f32 * 8.0) / (elapsed_s * 1_000_000.0);
    assert!(decoded_frames >= 20, "expected >=20 decoded frames, got {decoded_frames}");

    term_task.await.unwrap();

    // Verify file transfer ACK & SHA-256
    let (ack, ft_mb_s) = ft_task.await.unwrap();
    assert!(ack.ok, "file transfer failed: {:?}", ack.error);
    let received_bytes = std::fs::read(&ack.saved_path).unwrap();
    let actual_sha: [u8; 32] = Sha256::digest(&received_bytes).into();
    assert_eq!(actual_sha, expected_sha);

    // Verify host received input events
    let vi = host.virtual_input_state().lock().unwrap().clone();
    assert!(vi.mouse_move_count >= 1, "mouse move not recorded");
    assert!(vi.click_count >= 1, "mouse click not recorded");
    assert!(vi.key_event_count >= 1, "key event not recorded");
    assert!((vi.cursor_x - 0.42).abs() < 0.01);
    assert!((vi.cursor_y - 0.68).abs() < 0.01);

    println!(
        "[LOOPBACK E2E {:?}] decoded={decoded_frames} frames ({fps:.1} fps), RTT={rtt_ms:.2}ms, avg_dec={:.2}ms, bitrate={mbps:.2} Mbps, FEC_recovered={}, file_4MB={ft_mb_s:.1} MB/s (SHA-256 OK), PTY=OK, dual_auth=OK, input(moves={}, clicks={}, keys={})",
        codec,
        total_dec_ms / decoded_frames as f32,
        reassembler.total_fec_recovered,
        vi.mouse_move_count,
        vi.click_count,
        vi.key_event_count
    );

    let _ = write_framed(&mut cs, &ControlMessage::Disconnect).await;
    conn.close(0u32.into(), b"e2e done");
    host.shutdown();
    let _ = std::fs::remove_dir_all(&host_dir);
    let _ = std::fs::remove_dir_all(&client_dir);
    let _ = std::fs::remove_dir_all(&pw_client_dir);
    let _ = std::fs::remove_dir_all(&download_dir);
}

#[tokio::test]
async fn loopback_e2e_hevc() {
    run_e2e_for_codec(VideoCodec::Hevc).await;
}

#[tokio::test]
async fn loopback_e2e_h264() {
    run_e2e_for_codec(VideoCodec::H264).await;
}
