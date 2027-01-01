//! Exercise the unprivileged reader with a child whose entire environment we own.
//! Never inspect a developer's session or execute the returned restart command.
use super::{
    capture_context_for_image, capture_restart_context, read_invoking_context, restart_command,
    restart_context_from_values, wait_context_owner_ready,
};
use orbitchat_update_core::pacman::{RestartContext, scoped_profile_directory};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const IMAGE: &str = "/usr/bin/cat";
const API: &str = "https://fixture.invalid/api/v1/";

struct Owner(Child);

impl Owner {
    fn new(root: &Path, configure: impl FnOnce(&mut Command)) -> Self {
        // The owner must have entered userspace before the single-shot
        // /proc read. A successful spawn alone does not establish readiness.
        let ready = root.join("owner-ready");
        let mut command = Command::new(IMAGE);
        command
            .env_clear()
            .env("XDG_DATA_HOME", root)
            .env("ORBITCHAT_API_BASE_URL", API)
            .env("ORBITCHAT_PROFILE", "work")
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&ready).unwrap())
            .stderr(Stdio::null());
        configure(&mut command);
        let mut owner = Self(command.spawn().unwrap());
        owner.0.stdin.as_mut().unwrap().write_all(b"ready").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::read(&ready).unwrap() != b"ready" {
            assert!(owner.0.try_wait().unwrap().is_none(), "owner exited early");
            assert!(Instant::now() < deadline, "owner readiness timeout");
            std::thread::sleep(Duration::from_millis(10));
        }
        owner
    }

    fn capture(&self, directory: &Path) -> orbitchat_update_core::Result<RestartContext> {
        capture_context_for_image(
            self.0.id(),
            uid(),
            "work",
            directory,
            Path::new(IMAGE),
            None,
        )
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn uid() -> u32 {
    fs::metadata("/proc/self").unwrap().uid()
}

fn directory(root: &Path) -> PathBuf {
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
    let dir = scoped_profile_directory(root, "work", &API.parse().unwrap()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

#[test]
fn capture_filters_unrelated_bytes_and_binds_the_actual_child_until_acknowledgement() {
    let root = tempfile::tempdir().unwrap();
    let dir = directory(root.path());
    let owner = Owner::new(root.path(), |cmd| {
        cmd.env("HOME", "not-the-account-home")
            .env("PATH", "not-the-restart-path")
            .env("UNRELATED", OsStr::from_bytes(b"\xff"))
            .env("LANG", "pl_PL.UTF-8");
    });
    let ctx = owner.capture(&dir).unwrap();
    assert_eq!(ctx.owner_pid, owner.0.id());
    assert_eq!(
        ctx.environment,
        BTreeMap::from([
            ("XDG_DATA_HOME".into(), root.path().to_str().unwrap().into()),
            ("ORBITCHAT_API_BASE_URL".into(), API.into()),
            ("ORBITCHAT_PROFILE".into(), "work".into()),
            ("LANG".into(), "pl_PL.UTF-8".into()),
        ])
    );
    let command = restart_command(&ctx).unwrap();
    let env = command.get_envs().collect::<BTreeMap<_, _>>();
    assert_eq!(env[OsStr::new("PATH")], Some(OsStr::new("/usr/bin:/bin")));
    assert_eq!(env[OsStr::new("HOME")], Some(ctx.home.as_os_str()));
    assert!(!env.contains_key(OsStr::new("UNRELATED")));
    let mut acknowledged = false;
    wait_context_owner_ready(&ctx, || {
        acknowledged = true;
        drop(owner);
        Ok(())
    })
    .unwrap();
    assert!(acknowledged);
}

#[test]
fn invalid_utf8_in_an_allowed_value_fails_without_exposing_other_entries() {
    let root = tempfile::tempdir().unwrap();
    let owner = Owner::new(root.path(), |cmd| {
        cmd.env("LANG", OsStr::from_bytes(b"invalid-\xff"))
            .env("OTHER", "local-only");
    });
    let error = owner
        .capture(&directory(root.path()))
        .err()
        .expect("invalid LANG was accepted");
    assert_eq!(error.code, "context");
    assert_eq!(error.message, "Invalid allowed user environment");
}

#[test]
fn capture_rejects_another_account_or_executable_before_reading_session_values() {
    let root = tempfile::tempdir().unwrap();
    let owner = Owner::new(root.path(), |cmd| {
        cmd.env("LANG", OsStr::from_bytes(b"\xff"));
    });
    let pid = owner.0.id();
    let wrong = uid() ^ 1;
    let dir = directory(root.path());
    let err = read_invoking_context(pid, wrong, "work", &dir)
        .err()
        .unwrap();
    assert_eq!(err.message, "Context reader must run as invoking user");
    let err = capture_restart_context(pid, wrong, "work", &dir)
        .err()
        .unwrap();
    assert_eq!(err.message, "Invoking process belongs to another user");
    let err =
        capture_context_for_image(pid, uid(), "work", &dir, Path::new("/usr/bin/sleep"), None)
            .err()
            .unwrap();
    assert_eq!(
        err.message,
        "Restart context does not belong to invoking app"
    );
}

#[test]
fn a_new_api_origin_must_not_reuse_a_previous_profile_directory() {
    let root = tempfile::tempdir().unwrap();
    let dir = directory(root.path());
    let values: BTreeMap<String, String> = BTreeMap::from([
        ("XDG_DATA_HOME".into(), root.path().to_str().unwrap().into()),
        ("ORBITCHAT_PROFILE".into(), "work".into()),
        (
            "ORBITCHAT_API_BASE_URL".into(),
            "https://second.invalid/api/v1/".into(),
        ),
    ]);
    let err = restart_context_from_values(uid(), "work", &dir, values.clone())
        .err()
        .unwrap();
    assert_eq!(
        err.message,
        "Actual user profile directory differs from handoff"
    );
    let err = restart_context_from_values(uid(), "other", &dir, values)
        .err()
        .unwrap();
    assert_eq!(err.message, "Invoking profile does not match handoff");
}

#[test]
fn only_loopback_development_origins_may_restore_plaintext_service_urls() {
    let root = tempfile::tempdir().unwrap();
    let dir = directory(root.path());
    let values: BTreeMap<String, String> = BTreeMap::from([
        ("XDG_DATA_HOME".into(), root.path().to_str().unwrap().into()),
        ("ORBITCHAT_PROFILE".into(), "work".into()),
        ("ORBITCHAT_API_BASE_URL".into(), API.into()),
        ("ORBITCHAT_DEVELOPMENT".into(), "1".into()),
        ("ORBITCHAT_MEDIA_URL".into(), "ws://127.0.0.1:7880/".into()),
        (
            "ORBITCHAT_STORAGE_URL".into(),
            "http://localhost:9000/".into(),
        ),
    ]);
    let ctx = restart_context_from_values(uid(), "work", &dir, values.clone()).unwrap();
    assert_eq!(ctx.environment, values);
    for (key, value) in [
        ("ORBITCHAT_MEDIA_URL", "ws://media.invalid/"),
        ("ORBITCHAT_STORAGE_URL", "http://storage.invalid/"),
        ("ORBITCHAT_STORAGE_URL", "https://storage.invalid/subdir"),
    ] {
        let mut changed = values.clone();
        changed.insert(key.into(), value.into());
        let err = restart_context_from_values(uid(), "work", &dir, changed)
            .err()
            .unwrap();
        assert_eq!(err.message, "Unsafe user service origin");
    }
    let mut production = values;
    production.remove("ORBITCHAT_DEVELOPMENT");
    let err = restart_context_from_values(uid(), "work", &dir, production)
        .err()
        .unwrap();
    assert_eq!(err.message, "Unsafe user service origin");
}
