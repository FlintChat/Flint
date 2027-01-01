use super::{Phase, PortableTransaction, common, installation, package};
use orbitchat_update_core::{manifest::Trust, store::Store};
use serde_json::json;
use std::{fs, path::Path};

async fn prepared(root: &Path) -> (PortableTransaction, Store, Trust) {
    let old = installation(root, "app", "0.1.0");
    let new = installation(root, "release", "0.2.0");
    let (store, stage, trust) = common::staged(root, package(&new)).await;
    let transaction = PortableTransaction::prepare(&stage, &old, &trust).unwrap();
    (transaction, store, trust)
}

#[tokio::test]
async fn changed_tree_blocks_rollback_until_repaired_then_retry_preserves_failed_candidate() {
    for changed in ["app", "old"] {
        let temp = tempfile::tempdir().unwrap();
        let (tx, store, trust) = prepared(temp.path()).await;
        let path = tx.path().to_owned();
        let app = tx.install_path();
        let backup = path.join("old");
        drop(tx);
        fs::rename(&app, &backup).unwrap();
        fs::rename(path.join("new"), &app).unwrap();
        let tree = if changed == "app" { &app } else { &backup };
        let extra = tree.join("operator.txt");
        fs::write(&extra, b"preserve").unwrap();

        let mut tx = PortableTransaction::open(&path, &trust).unwrap();
        assert_eq!(tx.recover().unwrap_err().code, "rollback");
        assert_eq!(fs::read(&extra).unwrap(), b"preserve");
        assert_eq!(
            fs::read(app.join("orbitchat.exe")).unwrap(),
            b"native fixture 0.2.0"
        );
        assert_eq!(
            fs::read(backup.join("orbitchat.exe")).unwrap(),
            b"native fixture 0.1.0"
        );
        assert!(!path.join("failed").exists());
        drop(tx);

        fs::remove_file(extra).unwrap();
        let mut tx = PortableTransaction::open(&path, &trust).unwrap();
        assert_eq!(tx.state(), Phase::RollingBack);
        assert_eq!(
            tx.apply(&trust, &store, |_| panic!("unexpected launch"))
                .unwrap_err()
                .code,
            "journal"
        );
        assert_eq!(tx.recover().unwrap(), Phase::RolledBack);
        assert_eq!(
            fs::read(app.join("orbitchat.exe")).unwrap(),
            b"native fixture 0.1.0"
        );
        assert_eq!(
            fs::read(path.join("failed/orbitchat.exe")).unwrap(),
            b"native fixture 0.2.0"
        );
    }
}

#[tokio::test]
async fn absent_backup_cannot_turn_a_missing_or_replaced_install_into_a_successful_rollback() {
    for replaced in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let (mut tx, _, _) = prepared(temp.path()).await;
        let app = tx.install_path();
        fs::rename(&app, temp.path().join("elsewhere")).unwrap();
        if replaced {
            installation(temp.path(), "app", "0.3.0");
        }
        assert_eq!(tx.recover().unwrap_err().code, "rollback");
        assert_eq!(tx.state(), Phase::RollingBack);
        assert_eq!(
            fs::read(tx.path().join("new/orbitchat.exe")).unwrap(),
            b"native fixture 0.2.0"
        );
        if replaced {
            assert_eq!(
                fs::read(app.join("orbitchat.exe")).unwrap(),
                b"native fixture 0.3.0"
            );
        } else {
            assert!(!app.exists());
        }
    }
}

#[tokio::test]
async fn discovery_refuses_to_pick_between_two_armed_transactions() {
    let temp = tempfile::tempdir().unwrap();
    let app = installation(temp.path(), "app", "0.1.0");
    let new = installation(temp.path(), "release", "0.2.0");
    let (_store, stage, trust) = common::staged(temp.path(), package(&new)).await;
    let mut paths = Vec::new();
    for pid in [41, 42] {
        let tx = PortableTransaction::prepare(&stage, &app, &trust).unwrap();
        tx.acknowledge_helper(pid).unwrap();
        paths.push((tx.path().to_owned(), pid));
    }
    assert_eq!(
        PortableTransaction::interrupted_for_install(&app, &trust)
            .unwrap_err()
            .code,
        "journal"
    );
    for (path, pid) in paths {
        let tx = PortableTransaction::open(&path, &trust).unwrap();
        assert_eq!(tx.state(), Phase::Prepared);
        assert!(tx.helper_ready(pid).unwrap());
    }
}

#[tokio::test]
async fn recovery_rejects_an_unrelated_install_even_with_a_valid_local_marker() {
    let temp = tempfile::tempdir().unwrap();
    let (tx, _, _) = prepared(temp.path()).await;
    fs::rename(tx.install_path(), temp.path().join("elsewhere")).unwrap();
    let replacement = installation(temp.path(), "app", "0.3.0");
    assert_eq!(tx.stage_recovery_helper().unwrap_err().code, "recovery");
    assert_eq!(
        fs::read(replacement.join("orbitchat.exe")).unwrap(),
        b"native fixture 0.3.0"
    );
    assert!(!fs::read_dir(tx.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".recovery-")
    }));
}

#[tokio::test]
async fn helper_and_runtime_must_match_the_prepared_inventory_even_for_same_size_edits() {
    for name in ["orbitchat-update.exe", "vcruntime140.dll"] {
        let temp = tempfile::tempdir().unwrap();
        let app = installation(temp.path(), "app", "0.1.0");
        fs::remove_file(app.join("native-install.json")).unwrap();
        fs::write(app.join("vcruntime140.dll"), b"runtime fixture").unwrap();
        super::install::write_marker(&app, "0.1.0".parse().unwrap()).unwrap();
        let release = installation(temp.path(), "release", "0.2.0");
        let (_store, stage, trust) = common::staged(temp.path(), package(&release)).await;
        let tx = PortableTransaction::prepare(&stage, &app, &trust).unwrap();
        let file = app.join(name);
        let mut bytes = fs::read(&file).unwrap();
        bytes[0] ^= 1;
        fs::write(file, &bytes).unwrap();
        assert_eq!(tx.stage_helper().unwrap_err().code, "handoff");
        assert!(!tx.path().join(name).exists());
        assert_eq!(tx.state(), Phase::Prepared);
    }
}

#[tokio::test]
async fn malformed_ready_receipt_is_not_disarmed_and_rollback_cannot_be_cancelled() {
    let temp = tempfile::tempdir().unwrap();
    let (mut tx, _, _) = prepared(temp.path()).await;
    let receipt = tx.path().join("helper-ready.json");
    fs::write(&receipt, b"{").unwrap();
    assert_eq!(tx.clear_helper_ready(42).unwrap_err().code, "handoff");
    assert_eq!(fs::read(&receipt).unwrap(), b"{");
    tx.acknowledge_helper(42).unwrap();
    assert_eq!(tx.recover().unwrap(), Phase::RolledBack);
    assert_eq!(tx.clear_helper_ready(42).unwrap_err().code, "handoff");
    assert!(tx.helper_ready(42).unwrap());
}

#[tokio::test]
async fn metadata_reconciliation_defers_pending_transaction_and_respects_installer_lock() {
    let temp = tempfile::tempdir().unwrap();
    let (tx, _, trust) = prepared(temp.path()).await;
    let path = tx.path().to_owned();
    let journal = fs::read(path.join("journal.json")).unwrap();
    assert_eq!(
        PortableTransaction::reconcile_terminal_metadata(&path, &trust)
            .unwrap_err()
            .code,
        "busy"
    );
    drop(tx);
    assert!(!PortableTransaction::reconcile_terminal_metadata(&path, &trust).unwrap());
    assert_eq!(fs::read(path.join("journal.json")).unwrap(), journal);
    assert!(!path.join("metadata-sync.json").exists());
}

#[tokio::test]
async fn startup_receipt_must_match_installed_marker_and_only_installed_process_can_acknowledge() {
    let temp = tempfile::tempdir().unwrap();
    let (mut tx, store, trust) = prepared(temp.path()).await;
    let path = tx.path().to_owned();
    let receipt = path.join("startup-ready.json");
    let version = tx.release_version(&trust).unwrap();
    assert_eq!(version.to_string(), "0.2.0");
    assert_eq!(tx.startup_nonce().unwrap_err().code, "startup");
    assert!(!tx.startup_ready(42, "fixture").unwrap());
    assert_eq!(
        tx.apply(&trust, &store, |_| {
            let nonce = PortableTransaction::startup_nonce_at(&path)?;
            assert_eq!(
                PortableTransaction::acknowledge_startup(&path, nonce, "0.2.0", "fixture")
                    .unwrap_err()
                    .code,
                "startup"
            );
            assert!(!receipt.exists());
            Ok(())
        })
        .unwrap(),
        Phase::Complete
    );
    fs::write(&receipt, b"{").unwrap();
    assert_eq!(tx.startup_ready(42, "fixture").unwrap_err().code, "startup");
    let nonce = tx.startup_nonce().unwrap();
    for (schema, submitted, claimed, valid) in [
        (2, nonce.to_string(), "0.2.0", false),
        (1, "stale".to_owned(), "0.2.0", false),
        (1, nonce.to_string(), "0.1.0", false),
        (1, nonce.to_string(), "0.2.0", true),
    ] {
        let value = json!({"schema":schema,"pid":42,"nonce":submitted,
            "version":claimed,"update_trust_identity":"fixture"});
        fs::write(&receipt, serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(tx.startup_ready(42, "fixture").unwrap(), valid);
        assert!(!tx.startup_ready(43, "fixture").unwrap());
        assert!(!tx.startup_ready(42, "other").unwrap());
    }
}
