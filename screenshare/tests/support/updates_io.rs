//! Exercise controller I/O with private profiles and a protocol-only writer.
use super::*;
use serde_json::json;
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use std::{cell::Cell, fs, path::Path, rc::Rc, time::Instant};

struct Clock(Rc<Cell<Duration>>);
impl Platform for Clock {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

fn window() -> (AppWindow, Rc<Cell<Duration>>) {
    let time = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Clock(time.clone()))).unwrap();
    (AppWindow::new().unwrap(), time)
}

fn tick(time: &Cell<Duration>, elapsed: Duration) {
    time.set(time.get() + elapsed);
    slint::platform::update_timers_and_animations();
}

fn hidden(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null());
    cmd
}

fn fixture_output(cmd: &mut Command) -> std::process::Output {
    let deadline = Instant::now() + Duration::from_secs(60);
    fixture_output_until(cmd, || Instant::now() >= deadline)
        .unwrap_or_else(|error| panic!("{error}"))
}

fn fixture_output_until(
    cmd: &mut Command,
    expired: impl Fn() -> bool,
) -> Result<std::process::Output, String> {
    use std::io::Seek;

    // File-backed output cannot deadlock the deadline on a full pipe.
    let mut stdout = tempfile::tempfile().unwrap();
    let mut stderr = tempfile::tempfile().unwrap();
    let mut child = cmd
        .stdout(stdout.try_clone().unwrap())
        .stderr(stderr.try_clone().unwrap())
        .spawn()
        .unwrap();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if expired() {
            let _ = child.kill();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let read = |file: &mut fs::File| {
        file.rewind().unwrap();
        let mut bytes = vec![];
        file.take(64 * 1024).read_to_end(&mut bytes).unwrap();
        bytes
    };
    let stdout = read(&mut stdout);
    let stderr = read(&mut stderr);
    let Some(status) = status else {
        return Err(format!(
            "owned updater fixture timed out\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr),
        ));
    };
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

#[test]
fn automatic_checks_wait_for_paint_respect_pending_work_and_stop_on_drop() {
    // Re-enter just this test with a private environment. Never change process-wide
    // profile variables while other tests are running.
    let key = "FLINT_TEST_AUTO_CHECK_ROOT";
    let Some(root) = std::env::var_os(key).map(PathBuf::from) else {
        let temp = tempfile::tempdir().unwrap();
        let mut cmd = hidden(&std::env::current_exe().unwrap());
        cmd.env_clear()
            // The Linux Qt style initializes before the software window.
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("DISABLE_TELEMETRY", "1")
            .env(key, temp.path())
            .env("HOME", temp.path())
            .env("LOCALAPPDATA", temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .env("ORBITCHAT_PROFILE", "Work")
            .env("ORBITCHAT_API_BASE_URL", "https://fixture.invalid/api/v1/");
        for name in ["SystemRoot", "LLVM_PROFILE_FILE"] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        let name = concat!(
            module_path!(),
            "::automatic_checks_wait_for_paint_respect_pending_work_and_stop_on_drop"
        );
        let out =
            fixture_output(cmd.args(["--exact", name.split_once("::").unwrap().1, "--nocapture"]));
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(stdout.contains("1 passed; 0 failed"), "{stdout}");
        #[cfg(target_os = "linux")]
        {
            let receipt: serde_json::Value = stdout
                .lines()
                .find_map(|line| {
                    let start = line.find('{')?;
                    serde_json::from_str(&line[start..]).ok()
                })
                .expect("missing readiness receipt");
            assert_eq!(receipt["nonce"], "aba94f90-fdf3-4843-9c44-5684f69265ed");
            assert_eq!(receipt["user_profile"], "Work");
            assert_eq!(receipt["version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(
                receipt["update_trust_identity"],
                orbitchat_update_core::config::identity().unwrap()
            );
            assert!(Path::new(receipt["profile_directory"].as_str().unwrap())
                .starts_with(temp.path().join("orbitchat-native/profiles/work")));
        }
        return;
    };

    assert_eq!(
        std::env::var_os("LOCALAPPDATA").as_deref(),
        Some(root.as_os_str())
    );
    assert_eq!(
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        Some(root.as_os_str())
    );
    assert_eq!(std::env::var("DISABLE_TELEMETRY").as_deref(), Ok("1"));
    let checker = NativeChecker::new().unwrap();
    let profile = checker.store.parent().unwrap();
    assert!(profile.is_dir());
    assert_eq!(checker.store.file_name().unwrap(), "updates");
    #[cfg(target_os = "linux")]
    {
        assert_eq!(checker.profile_name, "Work");
        assert_eq!(
            profile.parent().unwrap(),
            root.join("orbitchat-native/profiles/work")
        );
        acknowledge_startup(&[
            "--update-ready".into(),
            "aba94f90-fdf3-4843-9c44-5684f69265ed".into(),
        ])
        .unwrap();
    }
    #[cfg(not(target_os = "linux"))]
    assert_eq!(profile, root.join("orbitchat-native/profiles/default"));

    let (app, time) = window();
    let runtime = setup(&app);
    // Replace the scan callback before advancing the clock. Only timer dispatch
    // is under test; the real helper must never be launched.
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    app.on_updates_scan(move || observed.set(observed.get() + 1));
    tick(&time, Duration::from_millis(1999));
    assert_eq!(calls.get(), 0);
    tick(&time, Duration::from_millis(2));
    assert_eq!(calls.get(), 1);

    let interval = Duration::from_secs(6 * 3600);
    tick(&time, interval - Duration::from_secs(3));
    assert_eq!(calls.get(), 1);
    app.set_updates_ready(true);
    tick(&time, Duration::from_secs(3));
    assert_eq!(calls.get(), 1);
    app.set_updates_ready(false);
    app.set_updates_scanning(true);
    tick(&time, interval);
    assert_eq!(calls.get(), 1);
    app.set_updates_scanning(false);
    app.set_updates_restarting(true);
    tick(&time, interval);
    assert_eq!(calls.get(), 1);
    app.set_updates_restarting(false);
    tick(&time, interval);
    assert_eq!(calls.get(), 2);
    drop(runtime);
    tick(&time, interval);
    assert_eq!(calls.get(), 2);
    assert!(!checker.store.exists());
}

#[test]
fn check_only_provider_refuses_install_and_restores_manual_scan() {
    struct CheckOnly;
    impl UpdateChecker for CheckOnly {
        fn check(&self, _: &str) -> Result<CheckResult, String> {
            Ok(CheckResult::Available("3.4.5".into()))
        }
    }
    let (app, time) = window();
    let runtime = setup_with_checker(&app, Arc::new(CheckOnly));
    let finish = || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.get_updates_scanning() {
            assert!(Instant::now() < deadline, "controller failed to finish");
            tick(&time, Duration::from_millis(51));
            std::thread::yield_now();
        }
        assert!(!app.get_updates_installing());
        assert!(!runtime.restart_requested());
    };
    app.invoke_updates_install();
    finish();
    assert_eq!(
        app.get_updates_status(),
        "This update checker does not support installation."
    );
    assert!(!app.get_updates_ready());
    app.invoke_updates_scan();
    finish();
    assert!(app.get_updates_ready());
    assert!(app.get_updates_status().contains("3.4.5"));
}

#[test]
fn invalid_or_foreign_startup_challenge_never_publishes_a_receipt() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let launch = |nonce: &str| {
        acknowledge_startup(&[
            "flint".into(),
            "--update-startup".into(),
            path.into(),
            nonce.into(),
        ])
    };
    assert_eq!(
        acknowledge_startup(&["--update-startup".into()]).unwrap_err(),
        "Missing startup transaction"
    );
    assert_eq!(launch("broken").unwrap_err(), "Invalid startup challenge");
    let nonce = uuid::Uuid::new_v4().to_string();
    let journal = root.path().join("journal.json");
    fs::write(&journal, b"{").unwrap();
    assert_eq!(launch(&nonce).unwrap_err(), "Invalid startup transaction");
    let record = json!({"schema":1,"install_name":"other-app","previous_version":"1.0.0",
        "phase":"starting","previous":{"files":[],"bytes":0},"startup_nonce":nonce});
    fs::write(&journal, serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(
        launch(&nonce).unwrap_err(),
        "Startup acknowledgment does not belong to this installed process"
    );
    assert!(!root.path().join("startup-ready.json").exists());
    #[cfg(target_os = "linux")]
    {
        assert_eq!(
            acknowledge_startup(&["--update-ready".into()]).unwrap_err(),
            "Missing Linux startup challenge"
        );
        assert_eq!(
            acknowledge_startup(&["--update-ready".into(), "invalid".into()]).unwrap_err(),
            "Invalid Linux startup challenge"
        );
    }
}

fn protocol_writer(root: &Path) -> NativeChecker {
    // The test writer only replays bytes from its own directory. No launcher,
    // installer, package manager or external update service is used.
    let helper = root.join(format!("reporter{}", std::env::consts::EXE_SUFFIX));
    let src = root.join("reporter.rs");
    fs::write(
        &src,
        r#"
use std::{env,fs,io::{Read,Write}};
fn main() {
    let args:Vec<_>=env::args_os().skip(1).collect();
    let exe=env::current_exe().unwrap();
    let root=exe.parent().unwrap();
    let mut actions = fs::OpenOptions::new().create(true).append(true)
        .open(root.join("actions.log")).unwrap();
    writeln!(actions, "{}", args.first().and_then(|a| a.to_str()).unwrap_or("invalid")).unwrap();
    drop(actions);
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(),0);
    if args[0]=="download" || args[0]=="check" {
        assert_eq!(args[1],root.join("store").as_os_str());
        assert_eq!(args[2],"1.0.0");
    }
    std::io::stdout().write_all(&fs::read(root.join("out")).unwrap()).unwrap();
    std::io::stderr().write_all(&fs::read(root.join("err")).unwrap()).unwrap();
    if args[0]=="stall" {
        std::io::stdout().flush().unwrap();
        std::io::stderr().flush().unwrap();
        let lock=fs::File::create(root.join("child-lock")).unwrap();
        lock.lock().unwrap();
        fs::write(root.join("ready"), b"").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
    if root.join("failure").exists() { std::process::exit(12); }
}
"#,
    )
    .unwrap();
    let build = fixture_output(hidden(Path::new("rustc")).arg(&src).arg("-o").arg(&helper));
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    NativeChecker {
        helper,
        install: root.join("app"),
        store: root.join("store"),
        #[cfg(target_os = "linux")]
        profile_name: "test".into(),
        stage: Mutex::new(None),
    }
}

#[test]
fn timeout_retains_bounded_diagnostics_from_both_streams() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let checker = protocol_writer(root);
    for stream in ["out", "err"] {
        let mut bytes = format!("{stream}-marker").into_bytes();
        bytes.resize(64 * 1024, b'.');
        bytes.extend_from_slice(b"outside-bound");
        fs::write(root.join(stream), bytes).unwrap();
    }
    // Force expiration only once both streams have been flushed. Keep a
    // separate watchdog in case the disposable child fails to signal.
    let ready = root.join("ready");
    let watchdog = Instant::now() + Duration::from_secs(10);
    let error = fixture_output_until(hidden(&checker.helper).arg("stall"), || {
        ready.is_file() || Instant::now() >= watchdog
    })
    .unwrap_err();
    assert!(
        ready.is_file(),
        "fixture did not finish writing its diagnostics"
    );
    let lock = fs::File::open(root.join("child-lock")).unwrap();
    lock.try_lock().expect("timed-out fixture still running");
    assert!(error.contains("owned updater fixture timed out"));
    assert!(error.contains("stdout: out-marker"));
    assert!(error.contains("stderr: err-marker"));
    assert!(!error.contains("outside-bound"));
}

#[test]
fn helper_stream_limits_apply_to_both_channels_before_decoding_or_reporting_errors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let checker = protocol_writer(root);
    let reply = |out: &[u8], err: &[u8]| {
        fs::write(root.join("out"), out).unwrap();
        fs::write(root.join("err"), err).unwrap();
        checker.reply(hidden(&checker.helper).arg("emit"))
    };
    let mut exact = br#"{"status":"up-to-date"}"#.to_vec();
    exact.resize(65536, b' ');
    assert_eq!(
        reply(&exact, &vec![b'e'; 65536]).unwrap(),
        json!({"status":"up-to-date"})
    );
    assert_eq!(
        reply(b"{", b"").unwrap_err(),
        "Invalid update helper response."
    );
    exact.push(b' ');
    assert_eq!(
        reply(&exact, b"").unwrap_err(),
        "Unexpected update helper output."
    );
    fs::write(root.join("failure"), b"").unwrap();
    let success = br#"{"status":"up-to-date"}"#;
    assert_eq!(
        reply(success, br#"{"message":"release revoked"}"#).unwrap_err(),
        "release revoked"
    );
    assert_eq!(
        reply(success, b"private diagnostic").unwrap_err(),
        "The signed update could not be verified or installed."
    );
    assert_eq!(
        reply(success, &vec![b'e'; 65537]).unwrap_err(),
        "Unexpected update helper output."
    );
    assert_eq!(
        checker
            .reply(&mut hidden(&root.join("missing")))
            .unwrap_err(),
        "The independent update helper could not start."
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_recheck_reuses_stage_then_clears_it_on_revocation_or_unmanaged_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let checker = protocol_writer(root);
    let id = uuid::Uuid::from_u128(11);
    let rollback = uuid::Uuid::from_u128(12);
    let actions = || fs::read_to_string(root.join("actions.log")).unwrap();
    let mut expected = String::new();
    let mut check = |reply: serde_json::Value, action: &str| {
        fs::write(root.join("out"), serde_json::to_vec(&reply).unwrap()).unwrap();
        fs::write(root.join("err"), b"").unwrap();
        let result = checker.check("1.0.0").unwrap();
        expected.push_str(action);
        expected.push('\n');
        assert_eq!(actions(), expected);
        result
    };
    let downloaded =
        json!({"status":"downloaded","version":"2.0.0","stage":id,"rollback":rollback});
    assert_eq!(
        check(downloaded.clone(), "download"),
        CheckResult::Available("2.0.0".into())
    );
    assert_eq!(
        check(json!({"status":"available","version":"2.0.0"}), "check"),
        CheckResult::Available("2.0.0".into())
    );
    let stage = checker.stage.lock().unwrap().clone().unwrap();
    assert_eq!((stage.id, stage.rollback), (id, Some(rollback)));
    assert_eq!(
        check(json!({"status":"up-to-date"}), "check"),
        CheckResult::Current
    );
    assert!(checker.stage.lock().unwrap().is_none());
    assert_eq!(
        check(downloaded, "download"),
        CheckResult::Available("2.0.0".into())
    );
    // A scratch path cannot be elevated; the stage is consumed even on error.
    let before_install = actions();
    let denied = checker
        .install(&|| panic!("must not ask for restart"))
        .unwrap_err();
    assert_eq!(
        denied,
        "Install the managed Linux package before applying updates."
    );
    assert!(checker.stage.lock().unwrap().is_none());
    assert_eq!(
        actions(),
        before_install,
        "denial must not invoke the helper"
    );
}
