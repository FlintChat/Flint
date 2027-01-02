// Exercise the Linux chooser *protocol*, not a real desktop dialog. The test
// subprocess starts with an empty environment and only our private bin in PATH.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

const CHILD: &str = "FLINT_TEST_PRIVATE_PROFILE_PICKER";

#[test]
fn isolated_picker_distinguishes_cancel_invalid_selection_and_success() {
    let Some(root) = std::env::var_os(CHILD).map(PathBuf::from) else {
        run_isolated();
        return;
    };

    let bin = root.join("bin");
    assert!(root.is_absolute());
    assert_eq!(std::env::current_dir().unwrap(), root);
    assert_eq!(std::env::var_os("HOME").unwrap(), root.as_os_str());
    assert_eq!(
        std::env::split_paths(&std::env::var_os("PATH").unwrap()).collect::<Vec<_>>(),
        [bin.clone()]
    );
    assert!(std::env::var_os("DISPLAY").is_none());
    assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
    fs::create_dir(&bin).unwrap();

    let profile = root.join("profile.json");
    let app = window();
    profile::setup_at(&app, profile.clone());
    let writes = changes(&app);
    let picker = |file: &str, body: &str| {
        let path = bin.join(file);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };

    app.invoke_profile_choose_picture();
    wait(&app);
    assert!(app
        .get_profile_feedback()
        .contains("Install zenity or kdialog"));
    picker("zenity", "exit 2");
    app.invoke_profile_choose_background();
    wait(&app);
    assert!(app.get_profile_feedback().contains("could not open"));
    picker("zenity", "exit 1");
    app.invoke_profile_choose_picture();
    wait(&app);
    assert!(app.get_profile_feedback().is_empty());
    assert!(writes.borrow().is_empty());
    assert!(!profile.exists());

    let source = root.join("image with spaces.png");
    picker("zenity", r#"printf '%s\r\n' "$HOME/image with spaces.png""#);
    app.invoke_profile_choose_picture();
    wait(&app);
    assert!(app.get_profile_feedback().contains("no longer available"));
    fs::File::create(&source)
        .unwrap()
        .set_len(25 * 1024 * 1024 + 1)
        .unwrap();
    app.invoke_profile_choose_picture();
    wait(&app);
    assert!(app.get_profile_feedback().contains("25 MB"));
    fs::write(&source, b"corrupt").unwrap();
    app.invoke_profile_choose_picture();
    wait(&app);
    assert!(!app.get_profile_feedback().is_empty());
    assert!(!profile.exists());
    assert!(writes.borrow().is_empty());

    png(&source, 512, 512, [55, 22, 93, 255]);
    app.invoke_profile_choose_picture();
    app.invoke_profile_choose_background(); // Must be ignored while the first picker owns the request.
    wait(&app);
    let saved = snapshot(&profile);
    let avatar = PathBuf::from(saved["picture"].as_str().unwrap());
    assert_eq!(avatar.parent().unwrap(), root.join("images"));
    assert!(avatar.is_file());
    assert_eq!(
        pixel(&app.get_profile_small_picture(), 64, 64),
        [55, 22, 93, 255]
    );
    assert!(saved["background"].is_null());
    assert!(app.get_profile_feedback().is_empty());

    fs::remove_file(bin.join("zenity")).unwrap();
    picker("kdialog", r#"printf '%s\n' "$HOME/image with spaces.png""#);
    png(&source, 1280, 320, [90, 40, 58, 255]);
    app.invoke_profile_select_style(2);
    wait(&app);
    let saved = snapshot(&profile);
    let banner = PathBuf::from(saved["background"].as_str().unwrap());
    assert_eq!(banner.parent().unwrap(), root.join("images"));
    assert!(banner.is_file());
    assert_ne!(avatar, banner);
    assert_eq!(app.get_profile_style(), 2);
    assert_eq!(
        pixel(&app.get_profile_background_picture(), 640, 160),
        [90, 40, 58, 255]
    );
    let uploads: Vec<_> = writes
        .borrow()
        .iter()
        .filter_map(|c| match c {
            Change::Sync(p, banner) => Some((p.clone(), *banner)),
            _ => None,
        })
        .collect();
    assert_eq!(uploads, [(avatar, false), (banner, true)]);
}

fn wait(app: &AppWindow) {
    assert!(app.get_profile_picker_busy());
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.get_profile_picker_busy() {
        assert!(Instant::now() < deadline, "profile picker did not finish");
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run_isolated() {
    use std::io::{Read, Seek};
    use std::process::{Command, Stdio};
    let home = tempfile::tempdir().unwrap();
    let target = concat!(
        module_path!(),
        "::isolated_picker_distinguishes_cancel_invalid_selection_and_success"
    );
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    let mut output = tempfile::tempfile().unwrap();
    cmd.env_clear()
        .current_dir(home.path())
        .env(CHILD, home.path())
        .env("HOME", home.path())
        .env("TMPDIR", home.path())
        .env("PATH", home.path().join("bin"))
        .env("DISABLE_TELEMETRY", "1")
        .env("QT_QPA_PLATFORM", "offscreen")
        .args([
            "--exact",
            target.split_once("::").unwrap().1,
            "--test-threads=1",
            "--format=pretty",
            "--nocapture",
        ])
        .stdin(Stdio::null())
        .stdout(output.try_clone().unwrap())
        .stderr(output.try_clone().unwrap());
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        cmd.env("LLVM_PROFILE_FILE", profile);
    }
    let mut child = cmd.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(done) = child.try_wait().unwrap() {
            break done;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    output.rewind().unwrap();
    let mut text = String::new();
    output.take(65536).read_to_string(&mut text).unwrap();
    assert!(
        status.success() && text.contains("test result: ok. 1 passed; 0 failed"),
        "{status}: {text}"
    );
}
