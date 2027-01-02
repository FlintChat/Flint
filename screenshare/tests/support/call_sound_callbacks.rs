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
fn overlapping_workers_keep_independent_bundled_sounds_until_drop() {
    fn start(app: &crate::AppWindow) -> (Runtime, mpsc::Receiver<PathBuf>) {
        let (send, events) = mpsc::channel();
        let runtime = setup_with_player(app, settings::defaults(), move |path, _| {
            send.send(path.to_owned()).unwrap();
            silent_child(false)
        });
        (runtime, events)
    }

    let first = window();
    let second = crate::AppWindow::new().unwrap();
    let (a, a_files) = start(&first);
    let (b, b_files) = start(&second);
    first.invoke_call_sound(2);
    second.invoke_call_sound(2);
    let a_end = a_files.recv_timeout(WAIT).unwrap();
    let b_end = b_files.recv_timeout(WAIT).unwrap();
    let a_dir = a_end.parent().unwrap();
    let b_dir = b_end.parent().unwrap();
    assert_ne!(a_dir, b_dir);
    for path in [&a_end, &b_end] {
        assert!(path.ends_with("callend.mp3"));
        assert!(std::fs::read(path).unwrap() == END);
    }

    drop(a);
    assert!(!a_dir.exists());
    second.invoke_call_sound(3);
    let busy = b_files.recv_timeout(WAIT).unwrap();
    assert_eq!(busy, b_dir.join("busy.mp3"));
    assert!(std::fs::read(&busy).unwrap() == BUSY);
    drop(b);
    assert!(!b_dir.exists());
}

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
    const CHILD: &str = "FLINT_TEST_WAIT_FOR_RING_STOP";
    if std::env::var_os(CHILD).is_some() {
        // Keep a pipe open until this disposable process is stopped by the worker.
        use std::io::Write;
        println!("ring-child-ready");
        std::io::stdout().flush().unwrap();
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let app = window();
    let (send, events) = mpsc::channel();
    let (ready, started) = mpsc::channel();
    let (done, ended) = mpsc::channel();
    let mut launches = 0;
    let runtime = setup_with_player(&app, settings::defaults(), move |path, _| {
        launches += 1;
        send.send(path.to_owned()).unwrap();
        if launches != 2 {
            return silent_child(false);
        }
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "call_sounds::callback_tests::completed_ring_repeats_until_stopped_then_end_sound_starts", "--nocapture"])
            .env(CHILD,"1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().unwrap();
        let ready = ready.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(stdout).lines() {
                if line.unwrap().contains("ring-child-ready") {
                    let _ = ready.send(());
                }
            }
            let _ = done.send(());
        });
        Ok(child)
    });
    app.invoke_call_sound(1);
    let original = events.recv_timeout(WAIT).unwrap();
    assert!(original.ends_with("ring.mp3"));
    assert_eq!(events.recv_timeout(WAIT).unwrap(), original);
    started
        .recv_timeout(WAIT)
        .expect("second ring must be running");
    assert!(matches!(ended.try_recv(), Err(mpsc::TryRecvError::Empty)));
    app.invoke_call_sound(0);
    ended
        .recv_timeout(WAIT)
        .expect("stop must terminate the second ring before the next sound");
    app.invoke_call_sound(2);
    assert!(events.recv_timeout(WAIT).unwrap().ends_with("callend.mp3"));
    drop(runtime);
    assert!(events.try_recv().is_err());
}
