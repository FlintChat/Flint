use super::*;
use livekit::id::TrackSid;
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn written_pcm_and_echo_reference_use_the_same_source_gain() {
    for (source, expected) in [
        (TrackSource::Microphone, [500, -500, 2, -2]),
        (TrackSource::ScreenshareAudio, [250, -250, 1, -1]),
        (TrackSource::Unknown, [500, -500, 2, -2]),
    ] {
        let mut playback = Playback::new(source);
        let (mut output, mut sink) = tokio::io::duplex(16);
        let error = Mutex::new(String::new());
        let stop = CancellationToken::new();
        let result = playback
            .deliver(
                &[1000, -1000, 3, -3],
                (0.25, 0.5),
                &stop,
                &error,
                async |bytes| output.write_all(bytes).await,
            )
            .await;
        let Delivery::Played(reference) = result else {
            panic!("expected a completed write")
        };
        assert_eq!(reference, expected);
        drop(output);
        let mut actual = Vec::new();
        sink.read_to_end(&mut actual).await.unwrap();
        assert_eq!(actual, expected.map(i16::to_le_bytes).concat());
        assert!(error.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn recovery_after_a_broken_pipe_clears_the_warning_and_discards_old_samples() {
    let mut playback = Playback::new(TrackSource::Microphone);
    let error = Mutex::new(String::new());
    let stop = CancellationToken::new();
    let (mut output, sink) = tokio::io::duplex(8);
    drop(sink);
    let result = playback
        .deliver(&[900; 4], (1., 1.), &stop, &error, async |bytes| {
            output.write_all(bytes).await
        })
        .await;
    assert!(matches!(result, Delivery::Failed));
    assert!(error.lock().unwrap().contains("playback stopped"));

    let (mut output, mut sink) = tokio::io::duplex(8);
    let result = playback
        .deliver(&[235, -235], (1., 0.), &stop, &error, async |bytes| {
            output.write_all(bytes).await
        })
        .await;
    assert!(matches!(result, Delivery::Played(v) if v == [0, 0]));
    drop(output);
    let mut actual = Vec::new();
    sink.read_to_end(&mut actual).await.unwrap();
    assert_eq!(actual, [0; 4]);
    assert!(error.lock().unwrap().is_empty());
}

#[tokio::test]
async fn repeated_failures_and_recovery_preserve_a_newer_connection_error() {
    let mut playback = Playback::new(TrackSource::ScreenshareAudio);
    let error = Mutex::new(String::new());
    let stop = CancellationToken::new();
    let (mut output, sink) = tokio::io::duplex(4);
    drop(sink);
    let mut failed = async |state: &mut Playback| {
        state
            .deliver(&[42], (1., 1.), &stop, &error, async |bytes| {
                output.write_all(bytes).await
            })
            .await
    };
    assert!(matches!(failed(&mut playback).await, Delivery::Failed));
    *error.lock().unwrap() = "Media disconnected".into();
    assert!(matches!(failed(&mut playback).await, Delivery::Failed));
    assert_eq!(*error.lock().unwrap(), "Media disconnected");
    let (mut replacement, _sink) = tokio::io::duplex(4);
    let result = playback
        .deliver(&[10], (1., 1.), &stop, &error, async |bytes| {
            replacement.write_all(bytes).await
        })
        .await;
    assert!(matches!(result, Delivery::Played(v) if v == [10]));
    assert_eq!(*error.lock().unwrap(), "Media disconnected");
    assert!(matches!(failed(&mut playback).await, Delivery::Failed));
    assert!(error.lock().unwrap().contains("playback stopped"));
}

fn sid(id: &str) -> TrackSid {
    format!("TR_{id}").try_into().unwrap()
}

#[tokio::test]
async fn resubscription_interrupts_only_the_old_blocked_output() {
    let active = Mutex::new(HashMap::new());
    let call = CancellationToken::new();
    let old = subscribe_playback(&active, sid("voice"), &call);
    let screen = subscribe_playback(&active, sid("screen"), &call);
    let error = Mutex::new("other error".to_string());
    let (mut output, mut sink) = tokio::io::duplex(2);
    output.write_all(&[1, 2]).await.unwrap();
    let mut playback = Playback::new(TrackSource::Microphone);
    let replacement;
    {
        let pending = playback.deliver(&[10], (1., 1.), &old, &error, async |bytes| {
            output.write_all(bytes).await
        });
        tokio::pin!(pending);
        assert!(futures_util::poll!(&mut pending).is_pending());
        replacement = subscribe_playback(&active, sid("voice"), &call);
        assert!(matches!(
            futures_util::poll!(&mut pending),
            std::task::Poll::Ready(Delivery::Cancelled)
        ));
    }
    drop(output);
    let mut actual = Vec::new();
    sink.read_to_end(&mut actual).await.unwrap();
    assert_eq!(actual, [1, 2]);
    assert_eq!(*error.lock().unwrap(), "other error");
    assert!(!screen.is_cancelled() && !replacement.is_cancelled());
    call.cancel();
    assert!(screen.is_cancelled() && replacement.is_cancelled());
}

#[tokio::test]
async fn stopped_session_does_not_dispatch_even_when_writer_is_ready() {
    let call = CancellationToken::new();
    call.cancel();
    let active = Mutex::new(HashMap::new());
    let late = subscribe_playback(&active, sid("late"), &call);
    let mut playback = Playback::new(TrackSource::Microphone);
    let error = Mutex::new(String::new());
    let result = playback
        .deliver(&[42], (1., 1.), &late, &error, async |_| {
            panic!("cancelled frame reached output")
        })
        .await;
    assert!(matches!(result, Delivery::Cancelled));
    assert!(error.lock().unwrap().is_empty());
}

fn fields(
    previous: &Snapshot,
    current: &Snapshot,
    source: TrackSource,
) -> HashMap<&'static str, Diagnostic> {
    current
        .diagnostic_fields(previous, 37, source)
        .into_iter()
        .collect()
}

#[test]
fn interval_rms_uses_only_new_interleaved_samples_and_latest_mute_state() {
    let mut current = Snapshot::default();
    current.observe(&[i16::MIN, i16::MAX], 2, true, false);
    let previous = current.clone();
    current.observe(&[300, -300, 300, -300], 2, true, false);
    current.observe(&[0, 0, 0, 0], 2, false, true);
    let event = fields(&previous, &current, TrackSource::ScreenshareAudio);
    assert_eq!(event.len(), 7);
    assert!(matches!(event["connection"], Diagnostic::Count(37)));
    assert!(matches!(event["source"], Diagnostic::Code("screen_audio")));
    assert!(matches!(event["frames"], Diagnostic::Count(2)));
    assert!(matches!(event["nonzero_frames"], Diagnostic::Count(1)));
    assert!(matches!(event["rms_s16"], Diagnostic::Count(212)));
    assert!(matches!(event["enabled"], Diagnostic::Bool(false)));
    assert!(matches!(event["publisher_muted"], Diagnostic::Bool(true)));
}

#[test]
fn reset_or_empty_metrics_do_not_wrap_interval_counters() {
    let mut previous = Snapshot::default();
    previous.observe(&[3000, -3000], 1, true, false);
    for current in [&previous, &Snapshot::default()] {
        let event = fields(&previous, current, TrackSource::Microphone);
        assert!(matches!(event["source"], Diagnostic::Code("microphone")));
        for key in ["frames", "nonzero_frames", "rms_s16"] {
            assert!(matches!(event[key], Diagnostic::Count(0)));
        }
    }
}

#[test]
fn signed_minimum_is_audible_and_unknown_channel_count_is_treated_as_mono() {
    let mut current = Snapshot::default();
    current.observe(&[-128, 128], 0, true, false);
    assert_eq!(current.channels, 1);
    assert_eq!(current.nonzero_frames, 0);
    let previous = current.clone();
    current.observe(&[i16::MIN], 0, true, false);
    let event = fields(&previous, &current, TrackSource::Unknown);
    assert!(matches!(event["source"], Diagnostic::Code("other_audio")));
    assert!(matches!(event["nonzero_frames"], Diagnostic::Count(1)));
    assert!(matches!(event["rms_s16"], Diagnostic::Count(32768)));
}

#[cfg(feature = "synthetic-media-tests")]
#[test]
fn only_left_channel_crossings_outside_dead_band_count_across_packets() {
    let mut snapshot = Snapshot::default();
    snapshot.observe(&[-129, 300, 0, -300], 2, true, false);
    snapshot.observe(&[128, 300, -128, -300], 2, true, false);
    assert_eq!(snapshot.crossings, 0);
    snapshot.observe(&[129, 300, 129, -300], 2, true, false);
    assert_eq!(snapshot.crossings, 1);
    let json = serde_json::to_value(snapshot).unwrap();
    assert!(json.get("negative").is_none());
}

#[test]
fn report_waits_five_seconds_after_each_emission_and_includes_intermediate_packets() {
    use std::cell::Cell;
    let start = Instant::now();
    let clock = Cell::new(start);
    let mut log = AudioLog::new(start);
    let mut reports = Vec::new();
    let mut sample = Snapshot::default();
    for (ms, amplitude) in [(4999, 300), (5000, 300), (10000, 50), (10010, 50)] {
        clock.set(start + Duration::from_millis(ms));
        sample.observe(&[amplitude, -amplitude], 2, true, false);
        log.report_if_due(
            sample.clone(),
            9,
            TrackSource::Microphone,
            || clock.get(),
            |name, values| {
                assert_eq!(name, "media_audio_received");
                let fields: HashMap<_, _> = values.iter().copied().collect();
                let Diagnostic::Count(rms) = fields["rms_s16"] else {
                    panic!("expected numeric RMS")
                };
                let Diagnostic::Count(frames) = fields["frames"] else {
                    panic!("expected frame count")
                };
                reports.push((ms, frames, rms));
                // Diagnostic I/O is outside the following five-second interval.
                clock.set(clock.get() + Duration::from_millis(10));
            },
        );
    }
    assert_eq!(reports, [(5000, 2, 300), (10010, 2, 50)]);
}
