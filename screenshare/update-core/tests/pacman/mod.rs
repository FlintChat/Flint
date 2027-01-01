use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey, pkcs8::EncodePublicKey};
use semver::Version;
use serde_json::json;
use sha2::{Digest, Sha256, Sha512};
use tempfile::tempdir;

fn context(home: &Path) -> RestartContext {
    RestartContext {
        schema: 1,
        uid: 1000,
        gid: 1000,
        login: "tester".into(),
        home: home.into(),
        profile: "Work_1".into(),
        profile_directory: home.join("untrusted"),
        environment: BTreeMap::new(),
        owner_pid: 42,
        owner_generation: (1, 2, 3),
    }
}

#[test]
fn restart_profile_is_reconstructed_from_trusted_inputs() {
    let home = tempdir().unwrap();
    let mut ctx = context(home.path());
    let production = ctx.expected_profile_directory().unwrap();
    assert_eq!(
        production.parent().unwrap(),
        home.path()
            .join(".local/share/orbitchat-native/profiles/work_1")
    );
    ctx.environment
        .insert("XDG_DATA_HOME".into(), "relative".into());
    assert_eq!(ctx.expected_profile_directory().unwrap(), production);
    ctx.environment
        .insert("ORBITCHAT_DEVELOPMENT".into(), "1".into());
    let development = ctx.expected_profile_directory().unwrap();
    assert_ne!(development, production);
    ctx.environment.insert(
        "ORBITCHAT_API_BASE_URL".into(),
        "http://127.0.0.1:8000/api/v1/".into(),
    );
    assert_eq!(ctx.expected_profile_directory().unwrap(), development);
    ctx.environment
        .insert("XDG_DATA_HOME".into(), home.path().to_str().unwrap().into());
    assert_eq!(
        ctx.expected_profile_directory().unwrap(),
        home.path()
            .join("orbitchat-native/profiles/work_1")
            .join(development.file_name().unwrap())
    );
}

#[test]
fn restart_origins_require_an_explicit_development_mode_for_loopback() {
    let home = tempdir().unwrap();
    for (name, local, remote) in [
        (
            "ORBITCHAT_API_BASE_URL",
            "http://localhost/api/v1/",
            "http://example.test/api/v1/",
        ),
        (
            "ORBITCHAT_MEDIA_URL",
            "ws://[::1]:8000/",
            "ws://example.test/",
        ),
        (
            "ORBITCHAT_STORAGE_URL",
            "http://127.0.0.1/",
            "http://example.test/",
        ),
    ] {
        let mut ctx = context(home.path());
        ctx.environment.insert(name.into(), local.into());
        assert_eq!(
            ctx.expected_profile_directory().unwrap_err().code,
            "context"
        );
        ctx.environment
            .insert("ORBITCHAT_DEVELOPMENT".into(), "1".into());
        assert!(
            ctx.expected_profile_directory()
                .unwrap()
                .starts_with(home.path())
        );
        ctx.environment.insert(name.into(), remote.into());
        assert_eq!(
            ctx.expected_profile_directory().unwrap_err().code,
            "context"
        );
    }
}

#[test]
fn restart_rejects_bad_origins_and_ambiguous_profiles() {
    let home = tempdir().unwrap();
    for (name, scheme, path) in [
        ("ORBITCHAT_API_BASE_URL", "https", "/api/v1/"),
        ("ORBITCHAT_MEDIA_URL", "wss", "/"),
        ("ORBITCHAT_STORAGE_URL", "https", "/"),
    ] {
        let mut ctx = context(home.path());
        for value in [
            "invalid".into(),
            format!("{scheme}://user@example.test{path}"),
            format!("{scheme}://example.test{path}?query"),
            format!("{scheme}://example.test{path}#fragment"),
            format!("{scheme}://example.test{path}nested"),
        ] {
            ctx.environment.insert(name.into(), value);
            assert_eq!(
                ctx.expected_profile_directory().unwrap_err().code,
                "context"
            );
        }
    }
    let mut ctx = context(home.path());
    for name in ["", "a/b", "a.b", "..", "ł", &"a".repeat(41)] {
        ctx.profile = name.into();
        assert_eq!(
            ctx.expected_profile_directory().unwrap_err().code,
            "context"
        );
    }
    ctx.profile = "X".repeat(40);
    assert!(
        ctx.expected_profile_directory()
            .unwrap()
            .parent()
            .unwrap()
            .ends_with("x".repeat(40))
    );
    ctx.home = "relative".into();
    assert_eq!(
        ctx.expected_profile_directory().unwrap_err().code,
        "context"
    );
}

// The filesystem and signatures are real. Only package-manager operations
// are replaced, so no test can install files or invoke pacman.
fn package(metadata: &str, binaries: &[&str]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    let mut add = |name: &str, bytes: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(bytes.len() as u64);
        header.set_cksum();
        tar.append_data(&mut header, name, bytes).unwrap();
    };
    add(".PKGINFO", metadata.as_bytes());
    for name in binaries {
        add(&format!("usr/bin/{name}"), b"fixture");
    }
    zstd::stream::encode_all(tar.into_inner().unwrap().as_slice(), 1).unwrap()
}

fn store_package(root: &Path, stem: &str, version: &str, data: Vec<u8>) -> Trust {
    let key = SigningKey::from_bytes(&[42; 32]);
    let source = "https://updates.example.invalid/native/";
    let now = chrono::Utc::now();
    let payload = json!({
        "schemaVersion":2, "channel":"stable", "minimumSupportedVersion":"0.1.0", "releaseVersion":version,
        "publishedAt":now-chrono::Duration::minutes(1), "expiresAt":now+chrono::Duration::days(1),
        "artifacts":{"linux-pacman":{
            "url":format!("{source}{stem}.pkg.tar.zst"), "size":data.len(),
            "sha256":format!("{:x}",Sha256::digest(&data)), "sha512":STANDARD.encode(Sha512::digest(&data))
        }}
    });
    let signature = key.sign(&manifest::canonical_json(&payload).unwrap());
    let envelope = json!({"payload":payload,"keyId":"fixture","signature":STANDARD.encode(signature.to_bytes())});
    std::fs::write(root.join(format!("{stem}.json")), envelope.to_string()).unwrap();
    std::fs::write(root.join(format!("{stem}.pkg.tar.zst")), data).unwrap();
    Trust {
        source: source.parse().unwrap(),
        allow_loopback_http: false,
        keys: BTreeMap::from([(
            "fixture".into(),
            key.verifying_key()
                .to_public_key_der()
                .unwrap()
                .as_bytes()
                .to_vec(),
        )]),
    }
}

const NEXT: &str = "pkgname = flint-chat\npkgver = 0.2.0-1\narch = x86_64\n";

#[test]
fn valid_signature_does_not_override_invalid_package_metadata_or_missing_binaries() {
    let root = tempdir().unwrap();
    let dir = fs::open_root(root.path(), false).unwrap();
    for metadata in [
        NEXT.replace("0.2.0", "0.3.0"),
        NEXT.replace("-1", ""),
        NEXT.replace("-1", "-rc"),
        NEXT.replace("x86_64", "aarch64"),
        NEXT.replace("flint-chat", "foreign"),
        format!("{NEXT}arch = x86_64\n"),
        format!("{NEXT}{}", "x".repeat(65536)),
    ] {
        let trust = store_package(
            root.path(),
            "next",
            "0.2.0",
            package(&metadata, &crate::layout::LINUX),
        );
        assert_eq!(
            verify_stored(&dir, "next", &trust, true)
                .err()
                .unwrap()
                .code,
            "package"
        );
    }
    let trust = store_package(
        root.path(),
        "next",
        "0.2.0",
        package(NEXT, &["flint", "orbitchat-update"]),
    );
    assert_eq!(
        verify_stored(&dir, "next", &trust, true)
            .err()
            .unwrap()
            .code,
        "package"
    );
}

// Start at the post-prepare boundary. The root-only directory admission
// check is exercised separately, never relaxed for an unprivileged user.
fn prepared(root: &Path) -> (Transaction, Trust, Packages) {
    let previous = NEXT
        .replace("flint-chat", "orbitchat-rust")
        .replace("0.2.0", "0.1.0");
    store_package(
        root,
        "previous",
        "0.1.0",
        package(&previous, &crate::layout::LINUX_LEGACY),
    );
    let trust = store_package(root, "next", "0.2.0", package(NEXT, &crate::layout::LINUX));
    let dir = fs::open_root(root, false).unwrap();
    let transaction = Transaction {
        _lock: manager_lock(&dir).unwrap(),
        dir,
        path: root.into(),
        journal: Journal {
            schema: 1,
            previous: Version::new(0, 1, 0),
            next: Version::new(0, 2, 0),
            phase: Phase::Prepared,
        },
    };
    transaction.save().unwrap();
    let packages = Packages {
        current: Version::new(0, 1, 0),
        installs: Vec::new(),
        checks: Vec::new(),
        unhealthy: None,
    };
    (transaction, trust, packages)
}

struct Packages {
    current: Version,
    installs: Vec<String>,
    checks: Vec<Version>,
    unhealthy: Option<Version>,
}

impl Manager for Packages {
    fn installed(&mut self) -> Result<Version> {
        Ok(self.current.clone())
    }
    fn install(&mut self, package: &Path) -> Result<()> {
        assert!(package.is_file());
        let name = package.file_name().unwrap().to_str().unwrap();
        self.installs.push(name.to_owned());
        self.current = match name {
            "next.pkg.tar.zst" => Version::new(0, 2, 0),
            "previous.pkg.tar.zst" => Version::new(0, 1, 0),
            _ => panic!("Unexpected package path"),
        };
        Ok(())
    }
    fn health(&mut self, version: &Version) -> Result<()> {
        assert_eq!(&self.current, version);
        self.checks.push(version.clone());
        if self.unhealthy.as_ref() == Some(version) {
            return Err(Error::new("startup", "fixture failed startup"));
        }
        Ok(())
    }
}

fn saved_phase(root: &Path) -> Phase {
    serde_json::from_slice::<Journal>(&std::fs::read(root.join("journal.json")).unwrap())
        .unwrap()
        .phase
}

#[test]
fn successful_update_is_durable_and_terminal_recovery_is_a_noop() {
    let root = tempdir().unwrap();
    let (mut tx, trust, mut manager) = prepared(root.path());
    assert_eq!(manager_lock(&tx.dir).unwrap_err().code, "busy");
    assert_eq!(tx.apply(&trust, &mut manager).unwrap(), Phase::Complete);
    assert_eq!(saved_phase(root.path()), Phase::Complete);
    assert_eq!(tx.recover(&trust, &mut manager).unwrap(), Phase::Complete);
    assert_eq!(tx.apply(&trust, &mut manager).unwrap_err().code, "journal");
    assert_eq!(manager.installs, ["next.pkg.tar.zst"]);
    assert_eq!(manager.checks, [Version::new(0, 2, 0)]);
}

#[test]
fn failed_startup_reinstalls_the_signed_legacy_pair_and_checks_it_once() {
    let root = tempdir().unwrap();
    let (mut tx, trust, mut manager) = prepared(root.path());
    manager.unhealthy = Some(Version::new(0, 2, 0));
    assert_eq!(tx.apply(&trust, &mut manager).unwrap(), Phase::RolledBack);
    assert_eq!(saved_phase(root.path()), Phase::RolledBack);
    assert_eq!(tx.recover(&trust, &mut manager).unwrap(), Phase::RolledBack);
    assert_eq!(
        manager.installs,
        ["next.pkg.tar.zst", "previous.pkg.tar.zst"]
    );
    assert_eq!(
        manager.checks,
        [Version::new(0, 2, 0), Version::new(0, 1, 0)]
    );
}

#[test]
fn failed_rollback_health_is_recoverable_instead_of_terminal() {
    let root = tempdir().unwrap();
    let (mut tx, trust, mut manager) = prepared(root.path());
    manager.current = Version::new(0, 2, 0);
    tx.phase(Phase::Checking).unwrap();
    manager.unhealthy = Some(Version::new(0, 1, 0));
    assert_eq!(
        tx.recover(&trust, &mut manager).unwrap_err().code,
        "startup"
    );
    assert_eq!(saved_phase(root.path()), Phase::RollingBack);
    manager.unhealthy = None;
    assert_eq!(tx.recover(&trust, &mut manager).unwrap(), Phase::RolledBack);
    assert_eq!(saved_phase(root.path()), Phase::RolledBack);
    assert_eq!(
        manager.installs,
        ["previous.pkg.tar.zst", "previous.pkg.tar.zst"]
    );
}

#[test]
fn unrelated_installed_version_prevents_both_update_and_rollback() {
    let root = tempdir().unwrap();
    let (mut tx, trust, mut manager) = prepared(root.path());
    manager.current = Version::new(0, 3, 0);
    assert_eq!(tx.apply(&trust, &mut manager).unwrap_err().code, "journal");
    assert_eq!(
        tx.recover(&trust, &mut manager).unwrap_err().code,
        "rollback"
    );
    assert_eq!(saved_phase(root.path()), Phase::Prepared);
    assert!(manager.installs.is_empty());
    assert!(manager.checks.is_empty());
}

#[test]
fn changing_either_package_after_preparation_blocks_installation() {
    for stem in ["next", "previous"] {
        let root = tempdir().unwrap();
        let (mut tx, trust, mut manager) = prepared(root.path());
        tx.validate_prepared(&trust, &mut manager).unwrap();
        let package = root.path().join(format!("{stem}.pkg.tar.zst"));
        let mut bytes = std::fs::read(&package).unwrap();
        bytes[0] ^= 1;
        std::fs::write(package, bytes).unwrap();
        assert!(tx.apply(&trust, &mut manager).is_err());
        if stem == "previous" {
            assert!(tx.recover(&trust, &mut manager).is_err());
        }
        assert!(manager.installs.is_empty());
        assert_eq!(saved_phase(root.path()), Phase::Prepared);
    }
}

#[test]
fn unprotected_receipts_and_invalid_transaction_names_fail_before_use() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempdir().unwrap();
    let path = root.path().join("unmanaged");
    std::fs::create_dir(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o770)).unwrap();
    let (tx, trust, _) = prepared(&path);
    tx.acknowledge_helper(42).unwrap();
    assert_eq!(
        Transaction::helper_ready_at(&path, 42).unwrap_err().code,
        "privilege"
    );
    assert_eq!(
        Transaction::open(&path, &trust).err().unwrap().code,
        "journal"
    );
}

#[test]
fn oversized_restart_context_cannot_replace_the_previous_record() {
    let root = tempdir().unwrap();
    let (tx, _, _) = prepared(root.path());
    let mut ctx = context(root.path());
    tx.save_restart_context(&ctx).unwrap();
    let path = root.path().join("restart-context.json");
    let before = std::fs::read(&path).unwrap();
    ctx.environment
        .insert("XDG_DATA_HOME".into(), "a".repeat(16384));
    assert_eq!(tx.save_restart_context(&ctx).unwrap_err().code, "context");
    assert_eq!(std::fs::read(path).unwrap(), before);
}
