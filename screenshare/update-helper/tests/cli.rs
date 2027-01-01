use orbitchat_update_core::{config, store::Store};
use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Output};
use tempfile::tempdir;

// Run the shipped CLI so argument parsing, exit status, progress and stderr
// are checked together. Never pass a usable version to a network operation.
fn invoke(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_orbitchat-update"));
    orbitchat_update::process::hidden(&mut command);
    command
        .env_remove("PKEXEC_UID")
        .args(args)
        .output()
        .unwrap()
}

fn success(args: &[&str]) -> Value {
    let out = invoke(args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn rejected(args: &[&str], code: &str) -> Vec<u8> {
    let out = invoke(args);
    assert_eq!(out.status.code(), Some(1), "{args:?}");
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["status"], "error");
    assert_eq!(error["code"], code, "{args:?}: {error}");
    assert!(!error["message"].as_str().unwrap().is_empty());
    out.stdout
}

#[test]
fn build_identity_matches_the_compiled_trust_and_runtime() {
    let info = success(&["--build-info"]);
    assert_eq!(info["name"], "OrbitChat native updater");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["runtime"], "Rust");
    assert_eq!(info["javascript_runtime"], false);
    assert_eq!(info["installer_lifecycle"], cfg!(windows));
    assert_eq!(info["update_profile"], config::profile().unwrap().as_str());
    assert_eq!(info["update_trust_identity"], config::identity().unwrap());
    assert_eq!(
        info["source_configured"],
        config::embedded().unwrap().is_some()
    );
}

#[test]
fn invalid_version_does_not_open_the_store_and_progress_is_opt_in() {
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    for action in ["check", "download"] {
        let path = store.to_str().unwrap();
        assert!(rejected(&[action, path, "broken"], "version").is_empty());
        let progress = rejected(&[action, path, "broken", "--progress"], "version");
        assert_eq!(
            serde_json::from_slice::<Value>(&progress).unwrap(),
            json!({"status":"progress","phase":"checking"})
        );
        assert!(!store.exists());
    }
}

#[test]
fn duplicate_control_flags_are_rejected_even_when_separated() {
    for flag in ["--progress", "--controlled-handoff", "--await-commit"] {
        let other = if flag == "--progress" {
            "--await-commit"
        } else {
            "--progress"
        };
        assert!(rejected(&["--build-info", flag, other, flag], "arguments").is_empty());
    }
}

#[test]
fn diagnostic_and_handoff_controls_cannot_be_applied_to_recovery() {
    for (flag, code) in [
        ("--controlled-handoff", "handoff"),
        ("--await-commit", "handoff"),
        ("--isolated-installer-feed", "fixture"),
    ] {
        assert!(rejected(&["recover-staging", "invalid", flag, "--progress"], code).is_empty());
    }
    for action in ["handoff-prepared-windows", "handoff-prepared-arch"] {
        assert!(rejected(&[action], "handoff").is_empty());
    }
}

#[test]
fn missing_unknown_and_relative_store_arguments_fail_closed() {
    for args in [
        &[][..],
        &["--progress"],
        &["recover-staging"],
        &["unknown", "unused"],
    ] {
        assert!(rejected(args, "arguments").is_empty());
    }
    assert!(rejected(&["recover-staging", "relative-store"], "unsafe-path").is_empty());
}

#[test]
fn recovery_respects_store_lock_then_reports_incomplete_stage_without_deleting_it() {
    let root = tempdir().unwrap();
    let path = root.path().join("store");
    let store = Store::open(&path).unwrap();
    let args = ["recover-staging", path.to_str().unwrap()];
    assert!(rejected(&args, "busy").is_empty());
    drop(store);
    assert_eq!(success(&args), json!([]));
    let stage = path.join("10c21d44-1180-4b6a-963c-32dfc52bd34f");
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("package.part"), b"interrupted").unwrap();
    fs::write(path.join("operator.txt"), b"retain").unwrap();
    let report = success(&args);
    assert_eq!(report.as_array().unwrap().len(), 1);
    assert_eq!(report[0]["id"], "10c21d44-1180-4b6a-963c-32dfc52bd34f");
    assert_eq!(report[0]["ready"], false);
    assert_ne!(report[0]["reason"].as_str().unwrap(), "verified");
    assert_eq!(
        fs::read(stage.join("package.part")).unwrap(),
        b"interrupted"
    );
    assert_eq!(fs::read(path.join("operator.txt")).unwrap(), b"retain");
}

#[test]
fn invalid_candidate_cannot_prepare_or_replace_an_installation() {
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    let runtime = root.path().join("runtime");
    fs::create_dir(&runtime).unwrap();
    fs::write(runtime.join("marker"), b"installed").unwrap();
    for action in ["prepare-windows", "handoff-windows"] {
        let progress = rejected(
            &[
                action,
                store.to_str().unwrap(),
                "bad-id",
                runtime.to_str().unwrap(),
                "--progress",
            ],
            "stage",
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&progress).unwrap(),
            json!({"status":"progress","phase":"preparing"})
        );
        assert_eq!(fs::read(runtime.join("marker")).unwrap(), b"installed");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_rejects_unauthenticated_package_operations_before_store_creation() {
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    let path = store.to_str().unwrap();
    for action in ["prepare-arch", "handoff-arch", "recover-arch"] {
        assert!(rejected(&[action, path], "privilege").is_empty());
    }
    assert!(
        rejected(
            &[
                "finish-arch",
                path,
                "txn",
                "1",
                "1000",
                "1000",
                "--await-commit"
            ],
            "privilege"
        )
        .is_empty()
    );
    assert!(rejected(&["apply-arch", path], "startup").is_empty());
    assert!(rejected(&["apply-windows", path], "platform").is_empty());
    assert!(rejected(&["installer-check", path], "platform").is_empty());
    assert!(!store.exists());
}

#[test]
fn automatic_recovery_preserves_unrelated_siblings_and_the_current_runtime() {
    let root = tempdir().unwrap();
    let runtime = root.path().join("runtime");
    let sibling = root.path().join(".orbitchat-update-not-a-transaction");
    fs::create_dir(&runtime).unwrap();
    fs::write(runtime.join("marker"), b"working").unwrap();
    fs::create_dir(&sibling).unwrap();
    fs::write(sibling.join("journal.json"), b"retain").unwrap();
    let install = runtime.to_str().unwrap();
    assert_eq!(
        success(&["recover-windows-auto", "unused", install]),
        json!({"recovered":[]})
    );
    #[cfg(windows)]
    assert_eq!(
        success(&["handoff-recovery-windows", "unused", install]),
        json!({"status":"no-recovery"})
    );
    assert_eq!(fs::read(runtime.join("marker")).unwrap(), b"working");
    assert_eq!(fs::read(sibling.join("journal.json")).unwrap(), b"retain");
}

#[cfg(target_os = "linux")]
#[test]
fn context_reader_rejects_malformed_owner_and_user_before_inspecting_processes() {
    for args in [
        &["capture-context"][..],
        &["capture-context", "not-pid", "1000", "test", "/tmp"],
        &["capture-context", "1", "not-uid", "test", "/tmp"],
    ] {
        assert!(rejected(args, "context").is_empty());
    }
}
