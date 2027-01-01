use super::*;
use crate::{media_stats::MediaStats, video_policy::Codec};
use std::time::Instant;

fn sample(frames: u32, codec: Option<&str>) -> MediaStats {
    MediaStats {
        frames_encoded: frames,
        codec: codec.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn active_capture_and_remote_decoding_do_not_mask_stalled_encoder() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    let mut waiting = MediaStats::default();
    let boundary = start + Duration::from_secs(10);
    watch.observe(start, &mut waiting, 0, 0, true, Codec::H264);
    let mismatch = watch.observe(boundary, &mut waiting, 600, 300, true, Codec::H264);
    assert_eq!(waiting.status, "Waiting for encoded RTP frames");
    assert_eq!(waiting.capture_fps, Some(60.));
    assert_eq!(waiting.receive_fps, Some(30.));
    assert_eq!(watch.failure(boundary, mismatch, true), None);
    let late = boundary + Duration::from_nanos(1);
    let mismatch = watch.observe(late, &mut waiting, 601, 301, true, Codec::H264);
    assert!(watch
        .failure(late, mismatch, true)
        .unwrap()
        .starts_with("No encoded video progress"));
}

#[test]
fn first_encoded_frame_after_gap_rearms_the_deadline() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    let resumed = start + Duration::from_secs(10);
    let mut first = sample(1, Some("video/av1"));
    let mismatch = watch.observe(resumed, &mut first, 3, 0, true, Codec::Av1);
    assert_eq!(first.status, "Sending encoded video");
    assert_eq!(watch.failure(resumed, mismatch, true), None);
    assert_eq!(
        watch.missing_report(resumed + Duration::from_secs(10)),
        None
    );
    let late = resumed + Duration::from_millis(10001);
    assert_eq!(
        watch.missing_report(late),
        Some("Could not verify encoded video for 10 seconds; sharing stopped.")
    );
}

#[test]
fn repeated_or_regressing_rtp_counters_do_not_extend_the_watchdog() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    for (seconds, frames) in [(0, 80), (4, 80), (9, 2), (11, 79)] {
        let now = start + Duration::from_secs(seconds);
        let mut current = sample(frames, None);
        let mismatch = watch.observe(now, &mut current, 0, 0, true, Codec::H264);
        assert_eq!(watch.failure(now, mismatch, true).is_some(), seconds == 11);
        assert_eq!(current.status, "Sending encoded video");
    }
}

#[test]
fn reconnecting_defers_stall_and_restores_a_full_progress_window() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    let mut current = sample(3, None);
    watch.observe(start, &mut current, 3, 0, true, Codec::H264);
    let interrupted = start + Duration::from_secs(15);
    let mismatch = watch.observe(interrupted, &mut current, 3, 0, false, Codec::H264);
    assert_eq!(watch.failure(interrupted, mismatch, false), None);
    let retry = interrupted + Duration::from_secs(10);
    let mismatch = watch.observe(retry, &mut current, 3, 0, true, Codec::H264);
    assert_eq!(watch.failure(retry, mismatch, true), None);
    let late = retry + Duration::from_secs(1);
    assert_eq!(watch.failure(late, mismatch, false), None);
    assert!(watch.failure(late, mismatch, true).is_some());
}

#[test]
fn codec_is_verified_only_with_encoded_frames_and_a_known_mime() {
    let now = Instant::now();
    for (frames, mime) in [(0, Some("video/av1")), (1, None), (3, Some("ViDeO/H265"))] {
        let mut watch = VideoWatchdog::new(now, None);
        let mut current = sample(frames, mime);
        let mismatch = watch.observe(now, &mut current, 0, 0, true, Codec::Hevc);
        assert_eq!(watch.failure(now, mismatch, true), None);
    }
}

#[test]
fn negotiated_codec_mismatch_takes_priority_over_a_stall_or_reconnect() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    watch.observe(
        start,
        &mut sample(5, Some("video/h264")),
        5,
        0,
        true,
        Codec::H264,
    );
    let now = start + Duration::from_secs(11);
    let mismatch = watch.observe(
        now,
        &mut sample(5, Some("video/av1")),
        5,
        0,
        true,
        Codec::H264,
    );
    for online in [false, true] {
        assert_eq!(
            watch.failure(now, mismatch, online),
            Some("Negotiated codec differs from the requested publication; sharing stopped.")
        );
    }
}

#[test]
fn counter_resets_and_equal_timestamps_do_not_create_spurious_fps() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    for captured in [900, 950] {
        let mut current = sample(1, None);
        watch.observe(start, &mut current, captured, 100, true, Codec::H264);
        assert_eq!((current.capture_fps, current.receive_fps), (None, None));
    }
    let mut reset = sample(2, None);
    watch.observe(
        start + Duration::from_millis(250),
        &mut reset,
        0,
        0,
        true,
        Codec::H264,
    );
    assert_eq!((reset.capture_fps, reset.receive_fps), (Some(0.), Some(0.)));
    let mut recovered = sample(3, None);
    watch.observe(
        start + Duration::from_millis(750),
        &mut recovered,
        15,
        12,
        true,
        Codec::H264,
    );
    assert_eq!(
        (recovered.capture_fps, recovered.receive_fps),
        (Some(30.), Some(24.))
    );
}

fn outbound(timestamp: u64, bytes: u64, frames: u32) -> libwebrtc::stats::RtcStats {
    let report = serde_json::json!({
        "id": "sender",
        "kind": "video",
        "timestamp": timestamp,
        "bytesSent": bytes,
        "framesEncoded": frames,
        "encoderImplementation": "native encoder",
        "frameWidth": 1280,
        "frameHeight": 720,
    });
    libwebrtc::stats::RtcStats::OutboundRtp(serde_json::from_value(report).unwrap())
}

#[test]
fn unavailable_reports_clear_encoder_evidence_until_encoding_resumes() {
    let mut watch = VideoWatchdog::new(Instant::now(), Some("fixture GPU".into()));
    let initial = watch.sample(Some(&[outbound(0, 0, 0)]));
    assert_eq!(initial.encoder, None);
    let active = watch.sample(Some(&[outbound(1_000_000, 100_000, 30)]));
    assert_eq!(active.encoder.as_deref(), Some("fixture GPU"));
    assert_eq!(active.resolution, Some((1280, 720)));
    let unavailable = watch.sample(None);
    assert_eq!(unavailable.encoder, None);
    assert_eq!(unavailable.resolution, None);
    assert_eq!(unavailable.encoded_fps, None);
    assert!(unavailable.status.contains("cannot be verified"));
    let recovered = watch.sample(Some(&[outbound(3_000_000, 200_000, 60)]));
    assert_eq!(recovered.encoder.as_deref(), Some("fixture GPU"));
    assert_eq!(recovered.encoded_fps, Some(15.));
    assert_eq!(recovered.bitrate_bps, Some(400_000));
}

#[test]
fn real_sampler_retains_transport_metrics_while_watchdog_measures_local_rates() {
    let start = Instant::now();
    let mut watch = VideoWatchdog::new(start, None);
    let mut first = watch.sample(Some(&[outbound(1_000_000, 0, 1)]));
    watch.observe(start, &mut first, 50, 15, true, Codec::H264);
    let mut second = watch.sample(Some(&[outbound(2_000_000, 100_000, 31)]));
    assert_eq!(second.encoder.as_deref(), Some("native encoder"));
    watch.observe(
        start + Duration::from_secs(2),
        &mut second,
        170,
        75,
        true,
        Codec::H264,
    );
    assert_eq!(second.encoded_fps, Some(30.));
    assert_eq!(second.bitrate_bps, Some(800_000));
    assert_eq!(second.capture_fps, Some(60.));
    assert_eq!(second.receive_fps, Some(30.));
}

#[test]
fn missing_stats_cancel_only_the_affected_publication_and_its_audio() {
    let start = Instant::now();
    let watch = VideoWatchdog::new(start, None);
    let room = CancellationToken::new();
    let screen = room.child_token();
    let audio = screen.child_token();
    let camera = room.child_token();
    let error = Mutex::new("Playback unavailable".to_string());
    let temporary = watch.missing_report(start + Duration::from_secs(8));
    assert!(!VideoWatchdog::stop_on_failure(temporary, &error, &screen));
    assert!(!screen.is_cancelled() && !audio.is_cancelled());
    assert_eq!(*error.lock().unwrap(), "Playback unavailable");

    let failure = watch.missing_report(start + Duration::from_secs(11));
    assert!(VideoWatchdog::stop_on_failure(failure, &error, &screen));
    assert!(screen.is_cancelled() && audio.is_cancelled());
    assert!(!room.is_cancelled() && !camera.is_cancelled());
    assert_eq!(
        *error.lock().unwrap(),
        "Could not verify encoded video for 10 seconds; sharing stopped."
    );
}
