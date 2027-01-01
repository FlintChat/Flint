use super::*;
use crate::video_policy::Codec::{self, Av1, Hevc, H264};
use std::collections::HashMap;

#[tokio::test(start_paused = true)]
async fn stalled_connection_hits_deadline_and_drops_transport() {
    let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
    let start = tokio::time::Instant::now();
    let result = await_connection(&CancellationToken::new(), receiver).await;
    assert_eq!(result, Err(("timeout", "Media connection timed out.")));
    assert_eq!(start.elapsed(), Duration::from_secs(20));
    assert!(sender.is_closed());
}

#[tokio::test(start_paused = true)]
async fn cancelling_in_flight_connection_releases_transport_before_deadline() {
    let cancel = CancellationToken::new();
    let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
    let start = tokio::time::Instant::now();
    let (result, ()) = tokio::join!(await_connection(&cancel, receiver), async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        cancel.cancel();
    });
    assert_eq!(result, Err(("cancelled", "Call was cancelled.")));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert!(sender.is_closed());
}

#[tokio::test]
async fn transport_failure_never_exposes_underlying_error_details() {
    let cancel = CancellationToken::new();
    let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
    drop(sender);
    let result = await_connection(&cancel, receiver).await;
    assert_eq!(
        result,
        Err(("transport", "Media transport could not connect."))
    );
    assert!(!cancel.is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn fragmented_capture_consumes_only_one_frame_before_deadline() {
    use tokio::io::AsyncWriteExt;
    let (mut reader, mut writer) = tokio::io::duplex(16);
    writer.write_all(&[1, 2, 3]).await.unwrap();
    let mut frame = [0; 6];
    let cancel = CancellationToken::new();
    let (result, ()) = tokio::join!(
        initial_capture_frame(&mut reader, &mut frame, &cancel),
        async {
            tokio::time::sleep(Duration::from_secs(7)).await;
            writer.write_all(&[4, 5, 6, 7]).await.unwrap();
        }
    );
    result.unwrap();
    assert_eq!(frame, [1, 2, 3, 4, 5, 6]);
    drop(writer);
    assert_eq!(reader.read_u8().await.unwrap(), 7);
}

#[tokio::test(start_paused = true)]
async fn timely_connection_returns_the_original_channel_without_closing_it() {
    let (send, receive) = tokio::sync::oneshot::channel();
    let (reader, mut writer) = tokio::io::duplex(8);
    let cancel = CancellationToken::new();
    let (result, ()) = tokio::join!(await_connection(&cancel, receive), async {
        tokio::time::sleep(Duration::from_secs(19)).await;
        send.send(reader).unwrap();
    });
    use tokio::io::AsyncWriteExt;
    writer.write_all(b"ok").await.unwrap();
    let mut received = [0; 2];
    result.unwrap().read_exact(&mut received).await.unwrap();
    assert_eq!(&received, b"ok");
}

#[test]
fn replacement_revokes_only_the_previous_capture_and_its_children() {
    let requests = CaptureRequests::default();
    let call = CancellationToken::new();
    assert!(!requests.requested());
    let (old, first) = requests.request(&call);
    let audio = old.child_token();
    let (active, second) = requests.request(&call);
    assert!(second > first && requests.current(second));
    assert!(!requests.current(first));
    assert!(old.is_cancelled() && audio.is_cancelled());
    assert!(requests.requested());
    assert!(!active.is_cancelled());
    assert!(!call.is_cancelled());
}

#[test]
fn stop_returns_previous_generation_clears_preview_and_preserves_later_consent() {
    let requests = CaptureRequests::default();
    let call = CancellationToken::new();
    let (old, first) = requests.request(&call);
    let preview = Mutex::new(Some(Frame {
        width: 2,
        height: 2,
        rgba: slint::SharedPixelBuffer::new(2, 2),
    }));
    let cutoff = requests.cancel(&preview);
    assert_eq!(cutoff, first);
    assert!(old.is_cancelled());
    assert!(!requests.current(first));
    assert!(!requests.requested());
    assert!(preview.lock().unwrap().is_none());
    let (new, second) = requests.request(&call);
    assert!(second > cutoff);
    assert!(!new.is_cancelled());
    assert!(requests.requested());
}

#[test]
fn simultaneous_capture_requests_leave_only_newest_permit_live() {
    let requests = CaptureRequests::default();
    let call = CancellationToken::new();
    let start = std::sync::Barrier::new(2);
    let issue = || {
        start.wait();
        requests.request(&call)
    };
    let mut results = std::thread::scope(|scope| {
        let other = scope.spawn(issue);
        [issue(), other.join().unwrap()]
    });
    results.sort_by_key(|(_, id)| *id);
    let [(old, first), (active, second)] = results;
    assert!(first < second);
    assert!(old.is_cancelled());
    assert!(!active.is_cancelled());
    assert!(requests.current(second));
}

#[tokio::test]
async fn hangup_prevents_late_capture_even_if_publication_is_ready() {
    let call = CancellationToken::new();
    let requests = CaptureRequests::default();
    let (permit, _) = requests.request(&call);
    call.cancel();
    assert!(permit.is_cancelled());
    assert!(!requests.requested());
    let (late, _) = requests.request(&call);
    assert!(!requests.requested());
    let publication = async { panic!("publication ran after hangup") };
    let result: Result<(), String> = publication_while_consented(&late, publication).await;
    assert_eq!(result.unwrap_err(), "Capture request was cancelled.");
}

fn advertised(value: &str) -> HashMap<String, String> {
    HashMap::from([("orbitchat_video_receive_codecs".into(), value.into())])
}

#[test]
fn legacy_peer_only_permits_explicit_supported_h264() {
    let legacy = HashMap::from([("unrelated".into(), "av1,h264".into())]);
    assert_eq!(
        negotiate_video_codec(H264, &Codec::ALL, [legacy.clone()]),
        Ok((H264, None))
    );
    for (codec, send) in [
        (Hevc, &Codec::ALL[..]),
        (Av1, &Codec::ALL[..]),
        (H264, &[Hevc][..]),
    ] {
        let error =
            negotiate_video_codec(codec, send, [advertised("h264,h265,av1"), legacy.clone()])
                .unwrap_err();
        assert!(error.contains("not advertised"));
    }
}

#[test]
fn codec_negotiation_requires_every_receiver_and_sender_to_support_the_choice() {
    for (codec, advertised_codecs) in [(Av1, "h264,av1"), (Hevc, "h265,h264")] {
        let receiver = advertised(advertised_codecs);
        assert_eq!(
            negotiate_video_codec(
                codec,
                &Codec::ALL,
                [receiver.clone(), advertised("av1,h265")]
            ),
            Ok((codec, None))
        );
        let (actual, reason) =
            negotiate_video_codec(codec, &Codec::ALL, [receiver.clone(), advertised("h264")])
                .unwrap();
        assert_eq!(actual, H264);
        assert!(reason.unwrap().contains("using H.264"));
        assert!(negotiate_video_codec(codec, &[H264], [receiver, advertised("h265,av1")]).is_err());
    }
}

#[test]
fn empty_or_unknown_capabilities_do_not_count_as_legacy_h264() {
    for capabilities in ["", "vp9", "h264x,not-av1"] {
        let error =
            negotiate_video_codec(H264, &Codec::ALL, [advertised(capabilities)]).unwrap_err();
        assert!(error.contains("No common video codec"));
    }
    let missing = negotiate_video_codec(H264, &Codec::ALL, []).unwrap_err();
    assert!(missing.contains("Wait for a receiver"));
}

// The SDK opt-in and diagnostic destination are process-wide. Use a disposable
// child so parallel tests never inherit a different session policy or log path.
#[cfg(feature = "synthetic-media-tests")]
#[tokio::test]
async fn signaling_rejection_is_redacted_before_any_room_or_media_start() {
    const CHILD: &str = "FLINT_RTC_REJECTION_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let mut child = tokio::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "rtc::state_tests::signaling_rejection_is_redacted_before_any_room_or_media_start",
            ])
            .env(CHILD, "1")
            .env("SCREENSHARE_TEST_DISPOSABLE", "1")
            .kill_on_drop(true);
        let output = tokio::time::timeout(std::time::Duration::from_secs(45), child.output())
            .await
            .expect("isolated signaling test exceeded its deadline")
            .unwrap();
        assert!(
            output.status.success(),
            "isolated rejection test failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }

    use axum::{http::StatusCode, Router};
    let temp = tempfile::tempdir().unwrap();
    crate::diagnostics::initialize(temp.path()).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (observed, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let router = Router::new().fallback(move || async move {
            observed.send(()).unwrap();
            (StatusCode::FORBIDDEN, "untrusted diagnostic from server")
        });
        axum::serve(listener, router).await.unwrap();
    });
    let error = Rtc::connect_synthetic(&url, "disposable-invalid-grant")
        .await
        .err()
        .expect("rejected handshake cannot join a room");
    server.abort();
    assert!(
        requests.try_recv().is_ok(),
        "signaling endpoint was not contacted"
    );
    assert_eq!(error, "Media transport could not connect.");
    let log = std::fs::read_to_string(temp.path().join("diagnostics/events.jsonl")).unwrap();
    for sensitive in [
        &url[..],
        "disposable-invalid-grant",
        "untrusted diagnostic from server",
    ] {
        assert!(
            !log.contains(sensitive),
            "diagnostics leaked signaling details"
        );
    }
    let events: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["event"], "media_connect_started");
    assert_eq!(events[0]["fields"]["microphone"], false);
    assert_eq!(events[1]["event"], "media_connect_failed");
    assert_eq!(events[1]["fields"]["stage"], "transport");
    assert_eq!(
        events[0]["fields"]["connection"],
        events[1]["fields"]["connection"]
    );
}
