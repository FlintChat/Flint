use super::*;
use base64::Engine;
use serde_json::json;
use tokio::io::AsyncWriteExt;

const DEVICE_URL: &str = "wss://ghostdrive.zapto.org:9447";

fn grant(payload: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload);
    format!("fixture.{encoded}.unsigned")
}

#[test]
fn loopback_signaling_requires_disposable_mode_and_a_local_ws_origin() {
    for url in ["ws://localhost:7880", "ws://127.0.0.1", "ws://[::1]:7880"] {
        assert!(validate_loopback(url, false).is_err());
        assert_eq!(validate_loopback(url, true), Ok(()));
    }
    for url in [
        "not a URL",
        "http://localhost",
        "wss://127.0.0.1",
        "ws://localhost.example.test",
        "ws://localhost@example.test",
        "ws://192.0.2.1",
    ] {
        assert!(validate_loopback(url, true).is_err(), "{url}");
    }
}

#[test]
fn device_grants_require_both_disposable_room_and_participant() {
    for (room, subject, expected) in [
        ("flint-device-room", "flint-device-alice", true),
        ("public", "flint-device-alice", false),
        ("flint-device-room", "alice", false),
        ("public", "alice", false),
    ] {
        let claims = json!({"video": {"room": room}, "sub": subject});
        let token = grant(claims.to_string().as_bytes());
        assert_eq!(
            validate_device_fixture(DEVICE_URL, &token, true).is_ok(),
            expected
        );
        assert!(validate_device_fixture(DEVICE_URL, &token, false).is_err());
    }
}

#[test]
fn fixture_origin_rejects_wrong_protocol_host_port_credentials_and_query() {
    let token = grant(br#"{"video":{"room":"flint-device-room"},"sub":"flint-device-test"}"#);
    for url in [
        "garbage",
        "ws://ghostdrive.zapto.org:9447",
        "wss://ghostdrive.zapto.org:9448",
        "wss://ghostdrive.zapto.org",
        "wss://ghostdrive.zapto.org.example.test:9447",
        "wss://alias@ghostdrive.zapto.org:9447",
        "wss://:value@ghostdrive.zapto.org:9447",
        "wss://ghostdrive.zapto.org:9447?room=test",
    ] {
        assert!(validate_device_fixture(url, &token, true).is_err(), "{url}");
    }
}

#[test]
fn malformed_or_oversized_grants_never_reach_the_transport() {
    for token in [
        "missing".to_owned(),
        "x.!!!.invalid".to_owned(),
        grant(b"{"),
        grant(br#"{"sub":"flint-device-alice","video":{"room":42}}"#),
        grant(br#"{"video":{"room":"flint-device-room"}}"#),
    ] {
        assert!(validate_device_fixture(DEVICE_URL, &token, true).is_err());
    }
    let mut valid = grant(br#"{"video":{"room":"flint-device-room"},"sub":"flint-device-alice"}"#);
    valid.push_str(&"x".repeat(4096 - valid.len()));
    assert_eq!(validate_device_fixture(DEVICE_URL, &valid, true), Ok(()));
    valid.push('x');
    assert!(validate_device_fixture(DEVICE_URL, &valid, true).is_err());
}

#[test]
fn ten_millisecond_audio_buffers_preserve_phase_between_chunks() {
    // At 250 Hz each buffer holds 2.5 periods. The second buffer starts
    // on the opposite half-cycle, and the third repeats the first.
    for (position, peak) in [(0, 5000i16), (480, -5000), (960, 5000)] {
        let frame = tone_frame(position, 250);
        assert_eq!(
            (
                frame.sample_rate,
                frame.num_channels,
                frame.samples_per_channel
            ),
            (48000, 1, 480)
        );
        assert_eq!(frame.data.len(), 480);
        assert_eq!(frame.data[0], 0);
        assert_eq!(frame.data[48], peak);
        assert_eq!(frame.data[144], -peak);
        assert!(frame.data.iter().all(|v| v.unsigned_abs() <= 5000));
    }
}

#[test]
fn synthetic_i420_bars_reach_the_renderer_with_correct_chroma_boundaries() {
    let (width, height) = VIDEO_SIZE;
    assert_eq!((width, height), (1280, 720));
    let (y, u, v) = color_bars();
    let mut buffer = I420Buffer::new(width, height);
    let (luma, blue, red) = buffer.data_mut();
    luma.copy_from_slice(&y);
    blue.copy_from_slice(&u);
    red.copy_from_slice(&v);
    let frame = rgba_frame(&buffer, width, height);
    for row in [0, 1, 359, 360, 718, 719] {
        for (start, rgb) in [
            (0, [254, 0, 0]),
            (320, [0, 255, 2]),
            (640, [0, 0, 253]),
            (960, [128, 128, 128]),
        ] {
            for x in [start, start + 319] {
                let offset = (row * 1280 + x) * 4;
                let pixel = &frame.rgba.as_bytes()[offset..offset + 4];
                assert_eq!(pixel[3], 255);
                for i in 0..3 {
                    assert!(
                        (i32::from(pixel[i]) - rgb[i]).abs() <= 2,
                        "{row}, {x} {pixel:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn incomplete_frame_on_open_pipe_times_out_without_cancelling_the_session() {
    let (mut writer, mut reader) = tokio::io::duplex(8);
    writer.write_all(&[1, 2]).await.unwrap();
    let session = CancellationToken::new();
    let started = tokio::time::Instant::now();
    let result = initial_capture_frame(&mut reader, &mut [0; 4], &session).await;
    assert!(result.unwrap_err().contains("8 seconds"));
    assert_eq!(started.elapsed(), Duration::from_secs(8));
    assert!(!session.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn revoked_consent_interrupts_partial_read_and_suppresses_ready_publication() {
    let (mut writer, mut reader) = tokio::io::duplex(8);
    writer.write_all(&[1, 2]).await.unwrap();
    let session = CancellationToken::new();
    let request = session.child_token();
    let mut frame = [0; 4];
    let read = initial_capture_frame(&mut reader, &mut frame, &request);
    tokio::pin!(read);
    assert!(futures_util::poll!(&mut read).is_pending());
    request.cancel();
    assert!(read.await.unwrap_err().contains("cancelled"));
    let published = std::cell::Cell::new(false);
    let result = publication_while_consented(&request, async { published.set(true) }).await;
    assert!(result.is_err());
    assert!(!published.get());
    let replacement = publication_while_consented(&session.child_token(), async { 7 }).await;
    assert_eq!(replacement, Ok(7));
}
