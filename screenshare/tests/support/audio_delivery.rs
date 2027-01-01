use super::*;
use std::io::ErrorKind;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::watch;

fn route(device: &str) -> Route {
    Route {
        requested: device.into(),
        resolved: device.into(),
    }
}

fn isolated() -> (watch::Sender<Route>, Player) {
    let (tx, route) = watch::channel(route("headset"));
    (
        tx,
        Player {
            route,
            ..Player::new()
        },
    )
}

// A PCM pipe with no audio device. FFmpeg copies input bytes to stdout.
fn copy_pcm(_: &str) -> Command {
    let mut command = Command::from(crate::process::command("ffmpeg"));
    command
        .args([
            "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "pipe:0",
            "-c:a", "copy", "-f", "s16le", "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

// FFmpeg consumes its own silent source instead of draining the input pipe.
fn blocked(_: &str) -> Command {
    let mut command = Command::from(crate::process::command("ffmpeg"));
    command
        .args([
            "-nostdin",
            "-v",
            "error",
            "-re",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "12",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

async fn delivered(player: &mut Player) -> Vec<u8> {
    let child = player.child.take().unwrap();
    let output = tokio::time::timeout(Duration::from_secs(8), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}

#[tokio::test]
async fn consecutive_writes_preserve_stereo_order_without_respawning() {
    let (_tx, mut player) = isolated();
    let mut pcm = Vec::new();
    scale_pcm(&[1000, -1000, 3, -3], 0.5, &mut pcm);
    player
        .write_with(&pcm, |device| {
            assert_eq!(device, "headset");
            copy_pcm(device)
        })
        .await
        .unwrap();
    scale_pcm(&[i16::MIN, i16::MAX], 1.0, &mut pcm);
    player
        .write_with(&pcm, |_| panic!("restarted an active stream"))
        .await
        .unwrap();
    assert_eq!(
        delivered(&mut player).await,
        [244, 1, 12, 254, 2, 0, 254, 255, 0, 128, 255, 127]
    );
}

#[tokio::test]
async fn public_write_reuses_the_existing_pipe_and_delivers_each_buffer_once() {
    let (_tx, mut player) = isolated();
    let child = copy_pcm("headset").spawn().unwrap();
    let id = child.id().unwrap();
    player.child = Some(child);
    for block in [[0, 1, 0, 2], [0, 3, 0, 4]] {
        player.write(&block).await.unwrap();
        assert_eq!(player.child.as_ref().unwrap().id(), Some(id));
    }
    assert_eq!(delivered(&mut player).await, [0, 1, 0, 2, 0, 3, 0, 4]);
}

#[tokio::test]
async fn failed_spawn_is_rate_limited_until_user_switches_output() {
    let (tx, mut player) = isolated();
    let dir = tempfile::tempdir().unwrap();
    let error = player
        .write_with(&[0; 4], |_| Command::new(dir.path().join("absent-player")))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    let error = player
        .write_with(&[0; 4], |_| panic!("retry before deadline"))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotConnected);
    tx.send(route("speaker")).unwrap();
    player
        .write_with(&[1, 2, 3, 4], |device| {
            assert_eq!(device, "speaker");
            copy_pcm(device)
        })
        .await
        .unwrap();
    assert_eq!(delivered(&mut player).await, [1, 2, 3, 4]);
}

#[tokio::test]
async fn route_change_interrupts_blocked_write_and_drops_stale_pcm() {
    let (tx, mut player) = isolated();
    let pcm = vec![42; 4 * 1024 * 1024];
    {
        let pending = player.write_with(&pcm, blocked);
        tokio::pin!(pending);
        assert!(futures_util::poll!(&mut pending).is_pending());
        tx.send(route("replacement")).unwrap();
        pending.await.unwrap();
    }
    assert!(player.child.is_none());
    player
        .write_with(&[4, 3, 2, 1], |device| {
            assert_eq!(device, "replacement");
            copy_pcm(device)
        })
        .await
        .unwrap();
    assert_eq!(delivered(&mut player).await, [4, 3, 2, 1]);
}

#[tokio::test(start_paused = true)]
async fn stalled_output_times_out_and_next_attempt_falls_back_to_default() {
    let (_tx, mut player) = isolated();
    let pcm = vec![42; 4 * 1024 * 1024];
    {
        // Windows pipes may use a blocking write, preventing Tokio from
        // advancing paused time automatically. Drive both sides of the deadline.
        let write = player.write_with(&pcm, blocked);
        tokio::pin!(write);
        assert!(futures_util::poll!(&mut write).is_pending());
        tokio::time::advance(Duration::from_millis(1999)).await;
        assert!(futures_util::poll!(&mut write).is_pending());
        tokio::time::advance(Duration::from_millis(3)).await;
        assert_eq!(write.await.unwrap_err().kind(), ErrorKind::TimedOut);
    }
    assert!(player.child.is_none());
    assert_eq!(
        player
            .write_with(&[0; 4], |_| panic!("premature retry"))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::NotConnected
    );
    // Retry throttling uses the wall clock, independent of Tokio's write timeout.
    tokio::time::resume();
    let retry = player
        .retry
        .expect("a timed out write must schedule recovery");
    tokio::time::sleep(retry.saturating_duration_since(std::time::Instant::now())).await;
    player
        .write_with(&[5, 6, 7, 8], |device| {
            assert_eq!(device, "");
            copy_pcm(device)
        })
        .await
        .unwrap();
    assert_eq!(delivered(&mut player).await, [5, 6, 7, 8]);
}

#[test]
fn invalid_gains_clear_previous_pcm_and_cannot_replay_stale_samples() {
    let mut bytes = vec![255; 16];
    for gain in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.] {
        scale_pcm(&[i16::MAX, i16::MIN], gain, &mut bytes);
        assert_eq!(bytes, [0; 4]);
    }
    scale_pcm(&[], 1., &mut bytes);
    assert!(bytes.is_empty());
}
