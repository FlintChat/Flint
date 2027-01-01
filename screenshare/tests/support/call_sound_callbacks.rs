use super::*;
use std::path::PathBuf;

use crate::artwork_window::window;

const WAIT: Duration = Duration::from_secs(8);

// Only synthetic silence is sent to FFmpeg's null muxer. No asset is played.
fn silent_child(realtime: bool) -> std::io::Result<Child> {
    let mut cmd = crate::process::command("ffmpeg");
    if realtime {
        cmd.arg("-re");
    }
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=48000:cl=stereo",
        "-t",
        if realtime { "15" } else { "0.01" },
        "-f",
        "null",
        "-",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
}

type Started = (PathBuf, f32);

#[test]
fn dropping_runtime_disconnects_the_worker_even_with_live_ui_senders() {
    let app = window();
    let runtime = setup_with_preferences(&app, settings::defaults());
    let sender = runtime.sender.clone();
    assert!(sender.send(Event::Volume(0.)).is_ok());
    drop(runtime);
    // Drop must join the worker even though the window and sender still exist.
    assert!(sender.send(Event::Volume(50.)).is_err());
}

#[test]
fn muted_events_do_not_play_and_restoring_volume_resumes_only_the_ring() {
    let app = window();
    let (send, events) = mpsc::channel::<Started>();
    let runtime = setup_with_player(&app, settings::defaults(), move |path, volume| {
        send.send((path.to_owned(), volume)).unwrap();
        silent_child(true)
    });
    app.set_app_volume(0.);
    app.invoke_call_sound(2);
    app.invoke_call_sound(1);
    app.set_app_volume(155.);
    app.invoke_app_sound_volume_changed();
    let (file, gain) = events.recv_timeout(WAIT).unwrap();
    assert!(file.ends_with("ring.mp3"));
    assert_eq!(gain, 100.);
    assert!(file.is_file());
    app.set_app_volume(-1.);
    app.invoke_app_sound_volume_changed();
    app.invoke_call_sound(0);
    app.set_app_volume(47.);
    app.invoke_app_sound_volume_changed();
    app.invoke_call_sound(2);
    let (end, gain) = events.recv_timeout(WAIT).unwrap();
    assert!(end.ends_with("callend.mp3"));
    assert_eq!(gain, 47.);
    drop(runtime);
    assert!(!file.parent().unwrap().exists());
    assert!(events.try_recv().is_err());
}

#[test]
fn custom_ringtone_and_busy_preferences_are_independent_and_missing_file_falls_back() {
    let app = window();
    let dir = tempfile::tempdir().unwrap();
    let ring = dir.path().join("custom-ring.wav");
    let busy = dir.path().join("custom-busy.wav");
    std::fs::write(&ring, [0; 16]).unwrap();
    std::fs::write(&busy, [0; 16]).unwrap();
    let preferences = settings::defaults();
    *preferences.lock().unwrap() = [None, Some(ring.clone()), Some(busy.clone())];
    let (send, events) = mpsc::channel();
    let runtime = setup_with_player(&app, preferences, move |path, _| {
        send.send(path.to_owned()).unwrap();
        silent_child(true)
    });
    app.invoke_call_sound(1);
    assert_eq!(events.recv_timeout(WAIT).unwrap(), ring);
    app.invoke_call_sound(3);
    assert_eq!(events.recv_timeout(WAIT).unwrap(), busy);
    std::fs::remove_file(&ring).unwrap();
    app.invoke_call_sound(1);
    let fallback = events.recv_timeout(WAIT).unwrap();
    assert!(fallback.ends_with("ring.mp3"));
    drop(runtime);
    assert!(busy.is_file());
    assert!(!fallback.exists());
}

#[test]
fn failed_ring_launch_prevents_volume_retries_but_later_calls_still_play() {
    let app = window();
    let (send, events) = mpsc::channel();
    let mut attempts = 0;
    let runtime = setup_with_player(&app, settings::defaults(), move |path, _| {
        attempts += 1;
        send.send(path.to_owned()).unwrap();
        if attempts == 1 {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        silent_child(true)
    });
    app.invoke_call_sound(1);
    assert!(events.recv_timeout(WAIT).unwrap().ends_with("ring.mp3"));
    app.set_app_volume(25.);
    app.invoke_app_sound_volume_changed();
    app.invoke_call_sound(3);
    assert!(events.recv_timeout(WAIT).unwrap().ends_with("busy.mp3"));
    drop(runtime);
    assert!(events.try_recv().is_err());
}

#[test]
fn completed_ring_repeats_until_stopped_then_end_sound_starts() {
    let app = window();
    let (send, events) = mpsc::channel();
    let mut first = true;
    let runtime = setup_with_player(&app, settings::defaults(), move |path, _| {
        send.send(path.to_owned()).unwrap();
        let launch = silent_child(!first);
        first = false;
        launch
    });
    app.invoke_call_sound(1);
    let original = events.recv_timeout(WAIT).unwrap();
    assert!(original.ends_with("ring.mp3"));
    assert_eq!(events.recv_timeout(WAIT).unwrap(), original);
    app.invoke_call_sound(0);
    app.invoke_call_sound(2);
    assert!(events.recv_timeout(WAIT).unwrap().ends_with("callend.mp3"));
    drop(runtime);
    assert!(events.try_recv().is_err());
}
