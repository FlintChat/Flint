use orbitchat_update::process::{
    health, hidden, output, output_wait, package_health, package_identity, start_and_confirm,
    wait_owner_ready,
};
use orbitchat_update_core::{Error, config, install::PortableTransaction};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};

use tempfile::tempdir;

// libtest writes a banner to stdout. Compile a standalone writer so the
// exact 64 KiB contract can be tested without shell or harness output.
#[test]
fn bounded_capture_keeps_exact_limits_and_drains_both_streams() {
    let root = tempdir().unwrap();
    let source = root.path().join("writer.rs");
    let writer = root
        .path()
        .join(format!("writer{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(
        &source,
        r#"
use std::io::{Read, Write};
fn main() {
    assert_eq!(std::io::stdin().read(&mut [0]).unwrap(), 0);
    let mut args = std::env::args().skip(1);
    let out: usize = args.next().unwrap().parse().unwrap();
    let err: usize = args.next().unwrap().parse().unwrap();
    std::io::stderr().write_all(&vec![b'e';err]).unwrap();
    std::io::stdout().write_all(&vec![b'o';out]).unwrap();
    if args.next().is_some() {
        eprint!("fixture error");
        std::process::exit(13);
    }
}
"#,
    )
    .unwrap();
    let deadline = Duration::from_secs(60);
    output(
        Command::new("rustc").arg(&source).arg("-o").arg(&writer),
        deadline,
    )
    .unwrap();
    let bytes = output(Command::new(&writer).args(["65536", "65536"]), deadline).unwrap();
    assert_eq!(bytes, vec![b'o'; 65536]);
    for sizes in [["65537", "0"], ["0", "65537"], ["262144", "262144"]] {
        assert_eq!(
            output(Command::new(&writer).args(sizes), deadline)
                .unwrap_err()
                .code,
            "process"
        );
    }
    let failure = output_wait(Command::new(&writer).args(["128", "0", "fail"])).unwrap_err();
    assert_eq!(failure.code, "startup");
    assert!(failure.message.contains("fixture error"));
    assert!(!failure.message.contains("oooo"));
}

#[test]
fn failed_spawn_does_not_create_the_requested_executable() {
    let temp = tempdir().unwrap();
    let missing = temp.path().join("missing-updater");
    let err = output_wait(&mut Command::new(&missing)).unwrap_err();
    assert_eq!(err.code, "io");
    assert!(!missing.exists());
}

// Compile once, then give each test an owned application/helper pair. Names
// and expected identities here are independent of the production selector.
fn candidate(root: &Path) -> (PathBuf, PathBuf) {
    static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = IMAGE.get_or_init(|| {
        let dir = tempdir().unwrap();
        let image = dir
            .path()
            .join(format!("child{}", std::env::consts::EXE_SUFFIX));
        output(
            Command::new("rustc")
                .arg("--edition=2024")
                .arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/support/update_child.rs"
                ))
                .arg("-o")
                .arg(&image),
            Duration::from_secs(60),
        )
        .unwrap();
        fs::read(image).unwrap()
    });
    let (app, helper) = if cfg!(windows) {
        ("Flint.exe", "Flint-update.exe")
    } else {
        ("flint", "flint-update")
    };
    let app = root.join(app);
    let helper = root.join(helper);
    let profile = match config::profile().unwrap() {
        config::Profile::Development => "fixture",
        profile => profile.as_str(),
    };
    for (binary, name) in [(&app, "OrbitChat"), (&helper, "OrbitChat native updater")] {
        fs::write(binary, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(binary, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let info = json!({"name":name,"runtime":"Rust","version":"2.0.0","javascript_runtime":false,
                        "update_profile":profile,"update_trust_identity":"a".repeat(64)});
        fs::write(
            binary.with_extension("json"),
            serde_json::to_vec(&info).unwrap(),
        )
        .unwrap();
    }
    (app, helper)
}

#[test]
fn invalid_application_identity_never_runs_ui_or_media_checks() {
    let root = tempdir().unwrap();
    let (app, _) = candidate(root.path());
    let info = app.with_extension("json");
    let version = "2.0.0".parse().unwrap();
    let original: Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
    fs::write(&info, b"truncated {").unwrap();
    assert_eq!(
        health(&app, &version).unwrap_err().message,
        "New native binary returned invalid build identity"
    );
    for (field, wrong) in [
        ("runtime", json!("JavaScript")),
        ("name", json!("other")),
        ("javascript_runtime", json!(true)),
        ("javascript_runtime", json!("false")),
    ] {
        let mut bad = original.clone();
        bad[field] = wrong;
        fs::write(&info, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert_eq!(
            health(&app, &version).unwrap_err().message,
            "Native package build identity mismatch",
            "{field}"
        );
    }
    assert!(!root.path().join("ui").exists());
    assert!(!root.path().join("media").exists());
}

#[test]
fn invalid_helper_stops_package_health_before_running_application_probes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let (_, helper) = candidate(root);
    let info = helper.with_extension("json");
    let version = "2.0.0".parse().unwrap();
    let original: Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
    fs::write(&info, b"{").unwrap();
    assert_eq!(
        package_identity(root, &version).unwrap_err().message,
        "Invalid native package build identity"
    );
    for (field, wrong) in [
        ("name", json!("OrbitChat")),
        ("runtime", json!("foreign")),
        ("javascript_runtime", json!(true)),
        ("update_profile", json!("development")),
        ("update_trust_identity", Value::Null),
        ("update_trust_identity", json!("a".repeat(63))),
        ("update_trust_identity", json!("z".repeat(64))),
    ] {
        let mut bad = original.clone();
        bad[field] = wrong;
        fs::write(&info, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert_eq!(
            package_health(root, &version).unwrap_err().message,
            "Native package/helper version or trust identity mismatch",
            "{field}"
        );
    }
    assert!(!root.join("ui").exists());
    assert!(!root.join("media").exists());
    fs::write(info, serde_json::to_vec(&original).unwrap()).unwrap();
    fs::write(root.join("fail-ui"), b"").unwrap();
    let err = package_health(root, &version).unwrap_err();
    assert_eq!(err.code, "startup");
    assert!(err.message.contains("ui unavailable"));
    assert!(!root.join("media").exists());
    fs::remove_file(root.join("fail-ui")).unwrap();
    assert_eq!(package_health(root, &version).unwrap(), "a".repeat(64));
    assert_eq!(fs::read(root.join("media")).unwrap(), b"checked");
}

fn startup(root: &Path, mode: &str) -> PathBuf {
    let tx = root.join("transaction");
    fs::create_dir(&tx).unwrap();
    let journal = json!({"schema":1,"install_name":"runtime","previous_version":"1.0.0",
                       "phase":"starting","previous":{"files":[],"bytes":0},
                       "startup_nonce":"12345678-1234-1234-1234-123456789abc"});
    fs::write(
        tx.join("journal.json"),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    fs::write(tx.join("mode"), mode).unwrap();
    tx
}

fn start(tx: &Path, root: &Path) -> orbitchat_update_core::Result<()> {
    start_and_confirm(
        tx,
        root,
        &["--renderer".into(), "software".into()],
        &"2.0.0".parse().unwrap(),
        "fixture",
    )
}

#[test]
fn rejected_restart_arguments_and_invalid_journal_never_spawn_the_application() {
    let dir = tempdir().unwrap();
    candidate(dir.path());
    let tx = startup(dir.path(), "exit");
    let version = "2.0.0".parse().unwrap();
    let err = start_and_confirm(
        &tx,
        dir.path(),
        &["--verify-ui".into()],
        &version,
        "fixture",
    )
    .unwrap_err();
    assert_eq!(err.code, "arguments");
    fs::write(tx.join("journal.json"), b"bad").unwrap();
    assert_eq!(
        start(&tx, dir.path()).unwrap_err().message,
        "Invalid startup transaction"
    );
    assert!(!tx.join("child-lock").exists());
}

#[test]
fn early_exit_and_malformed_startup_receipts_release_the_candidate_before_rollback() {
    for (mode, reason) in [
        ("exit", "New application exited before usable startup"),
        ("malformed", "Invalid startup acknowledgment"),
    ] {
        let dir = tempdir().unwrap();
        candidate(dir.path());
        let tx = startup(dir.path(), mode);
        let err = start(&tx, dir.path()).unwrap_err();
        assert_eq!(err.code, "startup");
        assert_eq!(err.message, reason);
        let lock = fs::File::open(tx.join("child-lock")).unwrap();
        lock.try_lock()
            .expect("failed child still holds the runtime");
        assert!(!tx.join("startup-exit.json").exists());
    }
}

#[test]
fn startup_requires_live_candidate_with_matching_challenge_version_and_identity() {
    let dir = tempdir().unwrap();
    candidate(dir.path());
    let tx = startup(dir.path(), "ready");
    start(&tx, dir.path()).unwrap();
    let lock = fs::File::open(tx.join("child-lock")).unwrap();
    let held = lock.try_lock();
    fs::write(tx.join("release"), b"").unwrap();
    assert!(matches!(held, Err(fs::TryLockError::WouldBlock)));
    let receipt: Value =
        serde_json::from_slice(&fs::read(tx.join("startup-ready.json")).unwrap()).unwrap();
    assert_eq!(receipt["nonce"], "12345678-1234-1234-1234-123456789abc");
    assert_eq!(receipt["version"], "2.0.0");
    assert_eq!(receipt["update_trust_identity"], "fixture");
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock.try_lock().is_err() {
        assert!(
            Instant::now() < deadline,
            "fixture did not release its resources"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn owner_callback_failure_is_propagated_without_terminating_the_owner() {
    let dir = tempdir().unwrap();
    let (app, helper) = candidate(dir.path());
    let mut command = Command::new(&app);
    hidden(&mut command);
    let mut child = command
        .arg("--hold")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !dir.path().join("owner-ready").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "owner exited before ready"
        );
        assert!(
            Instant::now() < deadline,
            "owner failed to signal readiness"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let err = wait_owner_ready(child.id(), &helper, || {
        panic!("wrong owner was acknowledged")
    })
    .unwrap_err();
    assert_eq!(err.code, "process");
    let err = wait_owner_ready(child.id(), &app, || {
        Err(Error::new("cancelled", "caller declined"))
    })
    .unwrap_err();
    assert_eq!(err.code, "cancelled");
    assert!(child.try_wait().unwrap().is_none());
    wait_owner_ready(child.id(), &app, || {
        fs::write(dir.path().join("release"), b"")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait()? {
                assert!(status.success());
                break;
            }
            assert!(
                Instant::now() < deadline,
                "owner did not exit after release"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn timeout_reaps_the_child_with_open_pipes_before_the_next_command() {
    let dir = tempdir().unwrap();
    let (app, _) = candidate(dir.path());
    let err = output(Command::new(&app).arg("--timeout"), Duration::from_secs(2)).unwrap_err();
    assert_eq!(err.code, "timeout");
    assert!(
        dir.path().join("lock-acquired").is_file(),
        "fixture did not acquire its lock before timeout"
    );
    let pid: u32 = fs::read_to_string(dir.path().join("lock-acquired"))
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(pid, std::process::id());
    #[cfg(target_os = "linux")]
    {
        // A zombie has released its file lock but still has a proc entry.
        // Fail on inaccessible procfs rather than mistaking it for reaping.
        assert!(Path::new("/proc/self/stat").is_file());
        assert_eq!(
            fs::metadata(format!("/proc/{pid}")).unwrap_err().kind(),
            std::io::ErrorKind::NotFound,
            "timed-out fixture was not reaped"
        );
    }
    let lock = fs::File::open(dir.path().join("timeout-lock")).unwrap();
    lock.try_lock()
        .expect("timed-out child still holds the lock");
    assert!(!dir.path().join("unexpected-completion").exists());
    let info = output(
        Command::new(&app).arg("--build-info"),
        Duration::from_secs(10),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&info).unwrap()["name"],
        "OrbitChat"
    );
}

#[test]
fn matching_non_hex_trust_values_are_not_an_authenticated_identity() {
    let dir = tempdir().unwrap();
    let (app, helper) = candidate(dir.path());
    for binary in [app, helper] {
        let path = binary.with_extension("json");
        let mut info: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        info["update_trust_identity"] = json!("z".repeat(64));
        fs::write(path, serde_json::to_vec(&info).unwrap()).unwrap();
    }
    let error = package_health(dir.path(), &"2.0.0".parse().unwrap()).unwrap_err();
    assert_eq!(error.code, "startup");
    assert!(!dir.path().join("ui").exists());
    assert!(!dir.path().join("media").exists());
}

#[test]
fn stale_receipt_from_another_process_does_not_authorize_an_early_exit() {
    let dir = tempdir().unwrap();
    candidate(dir.path());
    let tx = startup(dir.path(), "exit");
    let stale = json!({"schema":1,"pid":std::process::id(),
        "nonce":"12345678-1234-1234-1234-123456789abc","version":"2.0.0",
        "update_trust_identity":"fixture"});
    let bytes = serde_json::to_vec(&stale).unwrap();
    fs::write(tx.join("startup-ready.json"), &bytes).unwrap();
    // Check PID binding independently of the race between the first poll
    // and the candidate exiting. All other receipt fields remain identical.
    let version = "2.0.0".parse().unwrap();
    let pid = std::process::id();
    assert!(PortableTransaction::startup_ready_at(&tx, pid, &version, "fixture").unwrap());
    assert!(!PortableTransaction::startup_ready_at(&tx, pid ^ 1, &version, "fixture").unwrap());
    assert_eq!(
        start(&tx, dir.path()).unwrap_err().message,
        "New application exited before usable startup"
    );
    assert_eq!(fs::read(tx.join("startup-ready.json")).unwrap(), bytes);
}
