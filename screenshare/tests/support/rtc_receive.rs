use super::*;
use libwebrtc::video_frame::{BoxVideoBuffer, BoxVideoFrame, I422Buffer};
use livekit::DisconnectReason;

fn frame(buffer: BoxVideoBuffer) -> BoxVideoFrame {
    VideoFrame::new(VideoRotation::VideoRotation0, buffer)
}

#[derive(Default)]
struct Display {
    track: ReceivedVideo,
    stop: CancellationToken,
    slot: Mutex<Option<Frame>>,
    received: AtomicU64,
}

impl Display {
    fn deliver(&mut self, frame: BoxVideoFrame) -> bool {
        self.track
            .publish(frame, 1, &self.stop, &self.slot, &self.received)
    }

    fn take(&self) -> Frame {
        self.slot
            .lock()
            .unwrap()
            .take()
            .expect("expected a pending frame")
    }
}

#[test]
fn latest_frame_replaces_pending_pixels_instead_of_building_latency() {
    let mut display = Display::default();
    for width in [2, 4, 8] {
        assert!(display.deliver(frame(Box::new(I420Buffer::new_black(width, 2)))));
    }
    let last = display.take();
    assert_eq!((last.width, last.height), (8, 2));
    assert_eq!(last.rgba.as_bytes(), [0, 0, 0, 255].repeat(16));
    assert!(display.slot.lock().unwrap().is_none());
    assert_eq!(display.received.load(Ordering::Relaxed), 3);
}

#[test]
fn oversized_stream_does_not_evict_good_frame_or_prevent_recovery() {
    let mut display = Display::default();
    assert!(display.deliver(frame(Box::new(I420Buffer::new_black(2, 2)))));
    for (width, height) in [(4098, 2), (2, 4098)] {
        assert!(display.deliver(frame(Box::new(I420Buffer::new_black(width, height)))));
    }
    assert_eq!(display.received.load(Ordering::Relaxed), 1);
    assert_eq!(display.take().width, 2);
    assert!(display.deliver(frame(Box::new(I420Buffer::new_black(6, 4)))));
    assert_eq!(display.take().width, 6);
    assert_eq!(display.received.load(Ordering::Relaxed), 2);
}

#[test]
fn cancelled_decoder_cannot_overwrite_the_replacement_tracks_frame() {
    let mut display = Display::default();
    assert!(display.deliver(frame(Box::new(I420Buffer::new_black(4, 4)))));
    let mut stale = ReceivedVideo::default();
    let old_track = CancellationToken::new();
    old_track.cancel();
    assert!(!stale.publish(
        frame(Box::new(I420Buffer::new_black(8, 4))),
        1,
        &old_track,
        &display.slot,
        &display.received
    ));
    assert_eq!(display.take().width, 4);
    assert_eq!(display.received.load(Ordering::Relaxed), 1);
}

#[test]
fn replacing_a_track_while_decoding_prevents_a_late_write() {
    // At the last point before delivery, synchronously run the replacement.
    // No thread scheduling assumptions, sleeps, or host devices are needed.
    let slot = Arc::new(Mutex::new(None));
    let received = Arc::new(AtomicU64::new(0));
    let old_track = CancellationToken::new();
    let mut stale = ReceivedVideo::default();
    stale.after_conversion = Some(Box::new({
        let slot = Arc::clone(&slot);
        let received = Arc::clone(&received);
        let cancel = old_track.clone();
        move || {
            assert!(!cancel.is_cancelled());
            cancel.cancel();
            assert!(ReceivedVideo::default().publish(
                frame(Box::new(I420Buffer::new_black(4, 4))),
                2,
                &CancellationToken::new(),
                &slot,
                &received,
            ));
        }
    }));
    assert!(!stale.publish(
        frame(Box::new(I420Buffer::new_black(8, 4))),
        1,
        &old_track,
        &slot,
        &received,
    ));
    let replacement = slot.lock().unwrap().take().unwrap();
    assert_eq!((replacement.width, replacement.height), (4, 4));
    assert_eq!(received.load(Ordering::Relaxed), 1);
}

#[test]
fn padded_i420_rows_do_not_bleed_into_odd_size_image() {
    let mut pixels = I420Buffer::with_strides(3, 3, 8, 4, 4);
    let (y, u, v) = pixels.data_mut();
    y.fill(235);
    u.fill(128);
    v.fill(128);
    for row in y.chunks_exact_mut(8) {
        row[..3].fill(16);
    }
    let mut display = Display::default();
    assert!(display.deliver(frame(Box::new(pixels))));
    let image = display.take();
    assert_eq!((image.width, image.height), (3, 3));
    assert_eq!(image.rgba.as_bytes(), [0, 0, 0, 255].repeat(9));
}

#[test]
fn non_i420_input_uses_native_conversion_preserving_red_and_blue_halves() {
    let mut pixels = I422Buffer::new(4, 2);
    let (y, u, v) = pixels.data_mut();
    y.copy_from_slice(&[81, 81, 41, 41, 81, 81, 41, 41]);
    u.copy_from_slice(&[90, 240, 90, 240]);
    v.copy_from_slice(&[240, 110, 240, 110]);
    let mut display = Display::default();
    assert!(display.deliver(frame(Box::new(pixels))));
    let image = display.take();
    assert_eq!((image.width, image.height), (4, 2));
    for row in image.rgba.as_bytes().chunks_exact(16) {
        for (index, pixel) in row.chunks_exact(4).enumerate() {
            let [r, g, b, a]: [u8; 4] = pixel.try_into().unwrap();
            assert!(g <= 3);
            assert_eq!(a, 255);
            if index < 2 {
                assert!(r >= 251 && b <= 3);
            } else {
                assert!(b >= 251 && r <= 3);
            }
        }
    }
}

#[tokio::test]
async fn reconnecting_preserves_the_listener_and_recovery_clears_the_error() {
    let connected = AtomicBool::new(true);
    let error = Mutex::new(String::new());
    let cancel = CancellationToken::new();
    let (tx, mut rx) = tokio::sync::mpsc::channel(3);
    tx.send(RoomEvent::Reconnecting).await.unwrap();
    tx.send(RoomEvent::Reconnecting).await.unwrap();
    tx.send(RoomEvent::Reconnected).await.unwrap();
    drop(tx);
    let mut observed = Vec::new();
    while let Some(event) = next_room_event(&cancel, rx.recv()).await {
        assert!(handle_connection_event(&event, 42, &connected, &error));
        observed.push((
            connected.load(Ordering::Acquire),
            error.lock().unwrap().clone(),
        ));
    }
    assert_eq!(
        observed,
        [
            (false, "Reconnecting the media connection.".into()),
            (false, "Reconnecting the media connection.".into()),
            (true, String::new())
        ]
    );
}

#[test]
fn terminal_disconnect_during_recovery_stops_before_a_late_reconnect() {
    let connected = AtomicBool::new(true);
    let error = Mutex::new(String::new());
    let events = [
        RoomEvent::Reconnecting,
        RoomEvent::Disconnected {
            reason: DisconnectReason::ConnectionTimeout,
        },
        RoomEvent::Reconnected,
    ];
    for event in events {
        if !handle_connection_event(&event, 42, &connected, &error) {
            break;
        }
    }
    assert!(!connected.load(Ordering::Acquire));
    assert_eq!(*error.lock().unwrap(), "The media connection closed.");
}

#[test]
fn unrelated_room_event_does_not_clear_a_media_failure() {
    let connected = AtomicBool::new(false);
    let error = Mutex::new("Playback unavailable".to_string());
    let event = RoomEvent::Connected {
        participants_with_tracks: vec![],
    };
    assert!(handle_connection_event(&event, 42, &connected, &error));
    assert!(!connected.load(Ordering::Acquire));
    assert_eq!(*error.lock().unwrap(), "Playback unavailable");
}
