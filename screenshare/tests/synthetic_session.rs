//! Opt-in CPU-only LiveKit session. Only FFmpeg testsrc2 frames, never host capture.
#![cfg(feature = "synthetic-media-tests")]

use screenshare::{
    rtc::{Rtc, SyntheticAudioSnapshot, VideoSettings},
    video_policy::Codec,
};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tokio::time::{sleep, timeout};

fn settings(sender: &Rtc, width: u32, height: u32) -> VideoSettings {
    let (request_cancel, request_id) = sender.capture_request();
    VideoSettings {
        synthetic: true,
        device: String::new(),
        resolution: format!("{width}x{height}"),
        frame_rate: 20,
        bitrate_bps: 500_000,
        codec: Codec::H264,
        camera: false,
        capture_audio: false,
        audio_bitrate_bps: 128_000,
        request_cancel,
        request_id,
    }
}

// Inspect only children of this test's threads, never unrelated FFmpeg processes.
fn capture_children() -> Vec<u32> {
    let mut ids = Vec::new();
    let mut readable = false;
    for task in std::fs::read_dir("/proc/self/task").unwrap() {
        let children = match std::fs::read_to_string(task.unwrap().path().join("children")) {
            Ok(children) => children,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("cannot read capture children: {error}"),
        };
        readable = true;
        for id in children
            .split_whitespace()
            .filter_map(|s| s.parse::<u32>().ok())
        {
            match std::fs::read_to_string(format!("/proc/{id}/comm")) {
                Ok(name) if name.trim() == "ffmpeg" => ids.push(id),
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => panic!("cannot identify capture child: {error}"),
            }
        }
    }
    assert!(readable, "Linux task children are unavailable");
    ids
}

async fn wait_for_stream(
    sender: &Rtc,
    receiver: &Rtc,
    expected: (u32, u32),
) -> Result<(), &'static str> {
    let sent = sender.frames_sent.load(Ordering::Relaxed);
    timeout(Duration::from_secs(20), async {
        let mut decoded = 0;
        loop {
            if let Some(frame) = receiver.take_remote_frame() {
                // Different sizes disambiguate a new publication from buffered old frames.
                if (frame.width, frame.height) == expected
                    && frame
                        .rgba
                        .as_bytes()
                        .chunks_exact(4)
                        .any(|p| p[3] == 255 && p[0].abs_diff(p[2]) > 80)
                {
                    decoded += 1;
                }
            }
            let stats = sender.stats.lock().unwrap().clone();
            if decoded >= 2
                && receiver.remote_sharing.load(Ordering::Acquire)
                && sender.frames_sent.load(Ordering::Relaxed) > sent
                && stats.frames_encoded > 0
                && stats.packets_sent.unwrap_or_default() > 0
                && stats.codec.as_deref() == Some("video/h264")
                && stats.fallback.is_none()
            {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| "missing fresh H.264 RTP evidence or decoded test pattern")
}

async fn wait_for_audio(
    receiver: &Rtc,
    ready: impl Fn(&SyntheticAudioSnapshot, &SyntheticAudioSnapshot) -> bool,
    failure: &'static str,
) -> Result<(), &'static str> {
    timeout(Duration::from_secs(8), async {
        loop {
            let state = receiver.synthetic_observations();
            if let (Some(voice), Some(screen)) =
                (state.get("microphone"), state.get("screen_audio"))
            {
                if ready(voice, screen) {
                    break;
                }
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .map_err(|_| failure)
}

async fn exercise_audio(sender: &Arc<Rtc>, receiver: &Rtc) -> Result<(), &'static str> {
    // Synthetic rooms have no device microphone. Unmute must not manufacture a track.
    if sender.set_muted(false).err().as_deref() != Some("This call has no microphone publication.")
        || !sender.is_muted()
        || sender.microphone_monitor().is_some()
    {
        return Err("unpublished microphone became active");
    }

    // Apply a receiver preference before subscription, then reverse both
    // gates on the existing tracks. Both sources generate PCM in memory.
    receiver.set_receive_volumes(1.0, 0.0);
    sender
        .publish_synthetic_tone(false, 440)
        .await
        .map_err(|_| "voice tone publication failed")?;
    sender
        .publish_synthetic_tone(true, 880)
        .await
        .map_err(|_| "screen tone publication failed")?;
    wait_for_audio(
        receiver,
        |voice, screen| {
            !voice.enabled && !voice.publisher_muted && screen.enabled && screen.nonzero_frames >= 5
        },
        "initial voice gate did not preserve screen audio",
    )
    .await?;
    receiver.set_receive_volumes(0.0, 1.0);
    // A buffered frame from before the gate change cannot prove recovery.
    let before = receiver
        .synthetic_observations()
        .get("microphone")
        .ok_or("lost microphone metrics")?
        .nonzero_frames;
    wait_for_audio(
        receiver,
        |voice, screen| voice.enabled && voice.nonzero_frames >= before + 5 && !screen.enabled,
        "switching local audio preferences did not restore voice",
    )
    .await?;

    receiver.set_receive_volumes(1.0, 1.0);
    sender
        .set_muted(true)
        .map_err(|_| "synthetic mute failed")?;
    if !sender.is_muted() {
        return Err("sender still active after mute");
    }
    sender.set_muted(true).map_err(|_| "repeated mute failed")?;
    if !sender.is_muted() {
        return Err("repeated mute changed the sender state");
    }
    let before = receiver
        .synthetic_observations()
        .get("screen_audio")
        .ok_or("lost screen_audio metrics")?
        .nonzero_frames;
    wait_for_audio(
        receiver,
        |voice, screen| {
            voice.publisher_muted
                && screen.enabled
                && !screen.publisher_muted
                && screen.nonzero_frames >= before + 10
        },
        "voice mute did not propagate independently of the shared audio",
    )
    .await?;
    // Let buffered voice drain after the mute event. Count decoded screen
    // frames instead of sleeping so a stalled transport cannot prove silence.
    let frames = |source: &str| {
        receiver
            .synthetic_observations()
            .get(source)
            .map(|state| state.nonzero_frames)
            .ok_or("lost audio metrics while checking mute")
    };
    let draining = frames("screen_audio")?;
    wait_for_audio(
        receiver,
        |voice, screen| voice.publisher_muted && screen.nonzero_frames >= draining + 35,
        "shared audio stopped during the mute drain",
    )
    .await?;
    let before = frames("microphone")?;
    let screen_start = frames("screen_audio")?;
    wait_for_audio(
        receiver,
        |voice, screen| {
            voice.publisher_muted
                && screen.enabled
                && !screen.publisher_muted
                && screen.nonzero_frames >= screen_start + 25
        },
        "screen audio stalled during voice silence verification",
    )
    .await?;
    if frames("microphone")? != before {
        return Err("audible voice frames arrived while muted");
    }
    sender
        .set_muted(false)
        .map_err(|_| "synthetic unmute failed")?;
    if sender.is_muted() {
        return Err("sender still muted after unmute");
    }
    wait_for_audio(
        receiver,
        |voice, screen| {
            voice.enabled
                && !voice.publisher_muted
                && voice.nonzero_frames >= before + 10
                && screen.enabled
                && !screen.publisher_muted
        },
        "unmute did not resume decoded voice in the same room",
    )
    .await
}

async fn exercise(sender: &Arc<Rtc>, receiver: &Rtc) -> Result<(), &'static str> {
    let old = settings(sender, 320, 192);
    sender
        .start_video(old.clone())
        .await
        .map_err(|_| "first publication failed")?;
    wait_for_stream(sender, receiver, (320, 192)).await?;
    if capture_children().is_empty() {
        return Err("no live capture process");
    }

    let next = settings(sender, 256, 144);
    if !old.request_cancel.is_cancelled() {
        return Err("replacement retained old consent");
    }
    sender
        .start_video(next.clone())
        .await
        .map_err(|_| "replacement publication failed")?;
    // Late cleanup and a stale Start must not disturb the current capture.
    sender.stop_video_before(old.request_id).await;
    if sender.start_video(old).await.err().as_deref() != Some("Capture request was cancelled.") {
        return Err("stale capture request was not rejected");
    }
    wait_for_stream(sender, receiver, (256, 144)).await?;
    if next.request_cancel.is_cancelled() || !sender.capture_requested() {
        return Err("stale stop cancelled the replacement");
    }

    sender.stop_video().await;
    if !next.request_cancel.is_cancelled() || sender.capture_requested() {
        return Err("stop retained capture consent");
    }
    timeout(Duration::from_secs(12), async {
        while receiver.remote_sharing.load(Ordering::Acquire)
            || receiver.remote.lock().unwrap().is_some()
            || sender.local.lock().unwrap().is_some()
            || !capture_children().is_empty()
        {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| "stop did not release remote video, local preview or FFmpeg")?;

    exercise_audio(sender, receiver).await?;

    // Hang up with another start pending. Neither stale UI action may
    // revive publication, even when cancel is delivered twice before close.
    let pending = settings(sender, 320, 192);
    sender.cancel();
    sender.cancel();
    if !pending.request_cancel.is_cancelled()
        || sender.capture_requested()
        || sender.start_video(pending).await.err().as_deref()
            != Some("Capture request was cancelled.")
        || sender.set_muted(false).err().as_deref() != Some("Call was cancelled.")
        || !sender.is_muted()
        || !capture_children().is_empty()
    {
        return Err("late UI action restored media after hangup");
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "Requires owned disposable Linux CPU-only SFU with two fixture grants"]
async fn synthetic_video_replacement_survives_stale_stop_and_releases_receiver() {
    assert_eq!(
        std::env::var("SCREENSHARE_TEST_DISPOSABLE").as_deref(),
        Ok("1")
    );
    assert!(
        cfg!(target_os = "linux"),
        "requires an isolated Linux runner"
    );
    // Encoder::start probes hardware when present. This test is CPU-only.
    let render_device = match std::fs::read_dir("/dev/dri") {
        Ok(mut devices) => devices.any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("renderD")
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => panic!("cannot check the runner for GPU devices"),
    };
    assert!(
        !render_device
            && !Path::new("/dev/dxg").exists()
            && !std::fs::read_dir("/dev")
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with("nvidia")),
        "requires a runner without GPU devices"
    );
    assert!(std::env::var("FLINT_TEST_FAST_CAPTURE").as_deref() != Ok("1"));
    let url = std::env::var("ORBITCHAT_TEST_LIVEKIT_URL").unwrap();
    let addr: SocketAddrV4 = url
        .strip_prefix("ws://")
        .expect("expected ws loopback")
        .parse()
        .expect("expected literal IPv4 and port");
    assert!(addr.ip() == &Ipv4Addr::LOCALHOST && addr.port() != 0);
    let grants: serde_json::Value = serde_json::from_slice(
        &std::fs::read(std::env::var_os("ORBITCHAT_TEST_MEDIA_TOKENS").unwrap()).unwrap(),
    )
    .expect("invalid disposable grants");
    let receiver = Rtc::connect_synthetic(&url, grants["receiver"].as_str().unwrap())
        .await
        .expect("receiver connection failed");
    let sender = match Rtc::connect_synthetic(&url, grants["sender"].as_str().unwrap()).await {
        Ok(sender) => sender,
        Err(_) => {
            timeout(Duration::from_secs(15), receiver.close())
                .await
                .expect("receiver teardown timed out after sender failure");
            panic!("sender connection failed");
        }
    };
    let result = timeout(Duration::from_secs(75), exercise(&sender, &receiver)).await;
    timeout(Duration::from_secs(15), async {
        tokio::join!(sender.close(), receiver.close());
    })
    .await
    .expect("session teardown timed out");
    result.expect("session exercise timed out").unwrap();
    assert!(!sender.connected.load(Ordering::Acquire));
    assert!(!receiver.connected.load(Ordering::Acquire));
}
