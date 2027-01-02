use orbitchat_update_core::{config, store::Store};
use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Output};
use tempfile::tempdir;

// A concurrent fork in this test binary can briefly retain another test's
// locked file description before exec closes it. Keep each lock lifetime
// and its immediate post-drop CLI check in a process with no sibling tests.
fn reexec_lock_case(name: &str) -> bool {
    const KEY: &str = "FLINT_TEST_ISOLATED_LOCK_CASE";
    if std::env::var(KEY).as_deref() == Ok(name) {
        return false;
    }
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            name,
            "--test-threads=1",
            "--nocapture",
            "--format=pretty",
        ])
        .env_clear()
        .env(KEY, name)
        .env("DISABLE_TELEMETRY", "1");
    for key in ["SystemRoot", "TEMP", "TMP", "TMPDIR", "LLVM_PROFILE_FILE"] {
        if let Some(value) = std::env::var_os(key) {
            child.env(key, value);
        }
    }
    let output = orbitchat_update::process::output(&mut child, std::time::Duration::from_secs(30))
        .unwrap_or_else(|error| panic!("isolated {name}: {}", error.message));
    let report = String::from_utf8(output).unwrap();
    assert!(
        report.contains("test result: ok. 1 passed; 0 failed"),
        "{report}"
    );
    true
}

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
    if reexec_lock_case(
        "recovery_respects_store_lock_then_reports_incomplete_stage_without_deleting_it",
    ) {
        return;
    }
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

// For failures before parsing caller data, the CLI must not echo command-line
// arguments, local paths or manifest contents in either JSON channel.
fn failure(args: &[&str], code: &str, message: &str) -> Vec<u8> {
    let output = invoke(args);
    assert_eq!(output.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(
        value,
        json!({"status":"error","code":code,"message":message})
    );
    output.stdout
}

fn untrusted_manifest() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "keyId": "unregistered-fixture",
        "payload": {"publishedAt":"2026-01-01T12:00:00Z", "note":"local-only content"},
        "signature": "not a signature"
    }))
    .unwrap()
}

#[test]
fn mixed_staging_reports_only_ids_and_reason_codes_without_modifying_evidence() {
    if reexec_lock_case(
        "mixed_staging_reports_only_ids_and_reason_codes_without_modifying_evidence",
    ) {
        return;
    }
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    Store::open(&store)
        .unwrap()
        .raise_floor(&"3.2.1".parse().unwrap())
        .unwrap();
    let cases = [
        (
            "invalid-json",
            br#"{"note":"local-only content","note":"duplicate"}"#.to_vec(),
        ),
        (
            "invalid-envelope",
            br#"{"note":"local-only content"}"#.to_vec(),
        ),
        ("unknown-key", untrusted_manifest()),
        (
            "unsafe-path",
            vec![b' '; orbitchat_update_core::manifest::MAX_MANIFEST + 1],
        ),
    ];
    let mut expected = Vec::new();
    for (index, (reason, bytes)) in cases.iter().enumerate() {
        let id = uuid::Uuid::from_u128(index as u128 + 1).to_string();
        let stage = store.join(&id);
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("manifest.json"), bytes).unwrap();
        fs::write(stage.join("package.part"), b"preserve").unwrap();
        expected.push(json!({"id":id,"ready":false,"reason":reason}));
    }
    fs::create_dir(store.join("operator-backup")).unwrap();
    let args = ["recover-staging", store.to_str().unwrap(), "--progress"];
    for _ in 0..2 {
        let mut report = success(&args);
        let entries = report.as_array_mut().unwrap();
        entries.sort_by_key(|item| item["id"].as_str().unwrap().to_owned());
        assert_eq!(*entries, expected);
    }
    for (record, (_, bytes)) in expected.iter().zip(&cases) {
        let stage = store.join(record["id"].as_str().unwrap());
        assert_eq!(fs::read(stage.join("manifest.json")).unwrap(), *bytes);
        assert_eq!(fs::read(stage.join("package.part")).unwrap(), b"preserve");
    }
    assert_eq!(
        Store::open(&store)
            .unwrap()
            .floor()
            .unwrap()
            .unwrap()
            .to_string(),
        "3.2.1"
    );
}

#[test]
fn recovery_at_scan_limit_keeps_evidence_and_never_returns_a_truncated_report() {
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    fs::create_dir(&store).unwrap();
    // A UUID-named file is an invalid directory. It must still count toward
    // the bound and be preserved just like a damaged staging record.
    for index in 1..=256 {
        fs::write(
            store.join(uuid::Uuid::from_u128(index).to_string()),
            b"retain",
        )
        .unwrap();
    }
    let args = ["recover-staging", store.to_str().unwrap()];
    let report = success(&args);
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), 256);
    assert!(
        entries
            .iter()
            .all(|item| item["reason"] == "unsafe-path" && item["ready"] == false)
    );
    let last = store.join(uuid::Uuid::from_u128(257).to_string());
    fs::write(&last, b"extra").unwrap();
    assert!(
        failure(
            &args,
            "stage",
            "Too many staging records; evidence retained"
        )
        .is_empty()
    );
    assert_eq!(fs::read(last).unwrap(), b"extra");
    assert_eq!(fs::read_dir(store).unwrap().count(), 258); // includes store.lock
}

#[test]
fn untrusted_stage_is_neither_prepared_nor_announced_for_controlled_restart() {
    let root = tempdir().unwrap();
    let runtime = root.path().join("runtime");
    fs::create_dir(&runtime).unwrap();
    fs::write(runtime.join("operator.txt"), b"installed").unwrap();
    let store = root.path().join("store");
    let id = uuid::Uuid::from_u128(7).to_string();
    let stage = store.join(&id);
    fs::create_dir_all(&stage).unwrap();
    let manifest = untrusted_manifest();
    fs::write(stage.join("manifest.json"), &manifest).unwrap();
    let path = store.to_str().unwrap();
    let install = runtime.to_str().unwrap();
    for args in [
        &["prepare-windows", path, &id, install, "--progress"][..],
        &[
            "handoff-staged-windows",
            path,
            &id,
            install,
            "--controlled-handoff",
            "--progress",
        ],
    ] {
        let progress = failure(args, "unknown-key", "Untrusted update signing key");
        assert_eq!(
            serde_json::from_slice::<Value>(&progress).unwrap(),
            json!({"status":"progress","phase":"preparing"})
        );
    }
    assert_eq!(fs::read(stage.join("manifest.json")).unwrap(), manifest);
    assert_eq!(
        fs::read(runtime.join("operator.txt")).unwrap(),
        b"installed"
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

fn interrupted(root: &std::path::Path) -> std::path::PathBuf {
    let tx = root.join(format!(".orbitchat-update-{}", uuid::Uuid::from_u128(9)));
    fs::create_dir(&tx).unwrap();
    fs::write(
        tx.join("journal.json"),
        serde_json::to_vec(&json!({
            "schema":1,"install_name":"runtime","previous_version":"1.0.0",
            "phase":"installing","previous":{"files":[],"bytes":0}
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(tx.join("manifest.json"), untrusted_manifest()).unwrap();
    fs::create_dir(tx.join("old")).unwrap();
    fs::write(tx.join("old/keep.txt"), b"previous").unwrap();
    tx
}

#[test]
fn explicit_and_automatic_recovery_preserve_untrusted_transaction_and_missing_target() {
    let root = tempdir().unwrap();
    let tx = interrupted(root.path());
    let runtime = root.path().join("runtime");
    let journal = fs::read(tx.join("journal.json")).unwrap();
    let store = root.path().join("store");
    let explicit = [
        "recover-windows",
        store.to_str().unwrap(),
        tx.to_str().unwrap(),
    ];
    assert!(failure(&explicit, "unknown-key", "Untrusted update signing key").is_empty());
    assert_eq!(
        success(&[
            "recover-windows-auto",
            store.to_str().unwrap(),
            runtime.to_str().unwrap()
        ]),
        json!({"recovered":[]})
    );
    assert!(!runtime.exists());
    assert!(!store.exists());
    assert_eq!(fs::read(tx.join("old/keep.txt")).unwrap(), b"previous");
    assert_eq!(fs::read(tx.join("journal.json")).unwrap(), journal);
}

#[test]
fn automatic_recovery_reports_live_installation_lock_instead_of_skipping_pending_work() {
    if reexec_lock_case(
        "automatic_recovery_reports_live_installation_lock_instead_of_skipping_pending_work",
    ) {
        return;
    }
    let root = tempdir().unwrap();
    let tx = interrupted(root.path());
    let runtime = root.path().join("runtime");
    let lock = fs::File::create(root.path().join(".orbitchat-install.lock")).unwrap();
    lock.try_lock().unwrap();
    let args = ["recover-windows-auto", "unused", runtime.to_str().unwrap()];
    assert!(
        failure(
            &args,
            "busy",
            "Another native updater owns this installation"
        )
        .is_empty()
    );
    drop(lock);
    assert_eq!(success(&args), json!({"recovered":[]}));
    assert_eq!(fs::read(tx.join("old/keep.txt")).unwrap(), b"previous");
}

#[test]
fn prepared_handoff_refuses_a_journal_that_targets_another_transaction() {
    let root = tempdir().unwrap();
    let tx = interrupted(root.path());
    let runtime = root.path().join("runtime");
    let store = root.path().join("store");
    let journal = tx.join("journal.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    value["install_name"] = json!(tx.file_name().unwrap().to_str().unwrap());
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(&journal, &bytes).unwrap();
    let args = [
        "handoff-prepared-windows",
        store.to_str().unwrap(),
        tx.to_str().unwrap(),
        runtime.to_str().unwrap(),
        "--controlled-handoff",
    ];
    assert!(failure(&args, "journal", "Invalid transaction target").is_empty());
    assert!(
        failure(
            &["recover-windows-auto", "unused", tx.to_str().unwrap()],
            "journal",
            "Invalid transaction target"
        )
        .is_empty()
    );
    assert_eq!(fs::read(journal).unwrap(), bytes);
    assert!(!tx.join("helper-ready.json").exists());
    assert!(!runtime.exists());
}

#[cfg(windows)]
#[test]
fn windows_workers_reject_unknown_transactions_before_waiting_for_an_owner() {
    let root = tempdir().unwrap();
    let path = root.path().join(".orbitchat-update-not-a-uuid");
    let path = path.to_str().unwrap();
    let store = root.path().join("store");
    let private = store.to_str().unwrap();
    for args in [
        &["metadata-windows", path][..],
        &["recover-owner-windows", private, path],
        &["apply-windows", private, path, "--await-commit"],
    ] {
        assert!(failure(args, "journal", "Invalid transaction identifier").is_empty());
    }
    assert!(!store.exists());
}

#[cfg(windows)]
#[test]
fn installer_lifecycle_refuses_an_internal_caller_before_authority_or_cleanup() {
    let root = tempdir().unwrap();
    let runtime = root.path().join("runtime");
    fs::create_dir(&runtime).unwrap();
    let caller = runtime.join("setup.exe");
    fs::write(&caller, b"preserve").unwrap();
    for action in ["installer-preflight", "installer-clean"] {
        assert!(
            failure(
                &[action, runtime.to_str().unwrap(), caller.to_str().unwrap()],
                "unsafe-path",
                "Expected canonical runtime directory and external signed installer"
            )
            .is_empty()
        );
    }
    assert_eq!(fs::read(caller).unwrap(), b"preserve");
}

#[cfg(target_os = "linux")]
#[test]
fn arch_handoff_validates_identity_and_profile_before_opening_a_store() {
    let root = tempdir().unwrap();
    let store = root.path().join("store");
    let path = store.to_str().unwrap();
    for (uid, gid, message) in [
        ("not-uid", "1000", "Invalid invoking user"),
        ("1000", "-1", "Invalid invoking group"),
    ] {
        assert!(
            failure(
                &[
                    "finish-arch",
                    path,
                    "txn",
                    "bad-pid",
                    uid,
                    gid,
                    "--await-commit"
                ],
                "privilege",
                message
            )
            .is_empty()
        );
    }
    assert!(
        failure(
            &["capture-context", "0", "1000", "../invalid", path],
            "profile",
            "Invalid update restart profile"
        )
        .is_empty()
    );
    let progress = failure(
        &[
            "handoff-prepared-arch",
            path,
            "--controlled-handoff",
            "--progress",
        ],
        "privilege",
        "Launch the installed helper through pkexec",
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&progress).unwrap(),
        json!({"status":"progress","phase":"preparing"})
    );
    assert!(!store.exists());
}
