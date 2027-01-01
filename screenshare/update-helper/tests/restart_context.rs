#![cfg(target_os = "linux")]
// Inspect the validated command without ever executing setpriv or opening a display.
use orbitchat_update::process::{restart_command, wait_context_owner_ready};
use orbitchat_update_core::{Error, pacman::RestartContext};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn private(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn context(root: &Path) -> RestartContext {
    private(root);
    let this = fs::metadata("/proc/self").unwrap();
    let uid = this.uid();
    let lookup = Command::new("/usr/bin/getent")
        .args(["passwd", &uid.to_string()])
        .output()
        .unwrap();
    assert!(lookup.status.success());
    let account = String::from_utf8(lookup.stdout).unwrap();
    let fields: Vec<_> = account.trim_end().split(':').collect();
    let mut ctx = RestartContext {
        schema: 1,
        uid,
        gid: fields[3].parse().unwrap(),
        login: fields[0].into(),
        home: fields[5].into(),
        profile: "work".into(),
        profile_directory: Default::default(),
        environment: BTreeMap::from([
            ("ORBITCHAT_PROFILE".into(), "work".into()),
            ("XDG_DATA_HOME".into(), root.to_str().unwrap().into()),
        ]),
        owner_pid: std::process::id(),
        owner_generation: (this.ino(), this.ctime(), this.ctime_nsec()),
    };
    ctx.profile_directory = ctx.expected_profile_directory().unwrap();
    fs::create_dir_all(&ctx.profile_directory).unwrap();
    private(&ctx.profile_directory);
    ctx
}

fn reject(ctx: &RestartContext, code: &str) {
    assert_eq!(restart_command(ctx).unwrap_err().code, code);
}

#[test]
fn command_binds_account_profile_and_owned_local_session() {
    let root = tempdir().unwrap();
    let mut ctx = context(root.path());
    let runtime = root.path().join("rt");
    fs::create_dir(&runtime).unwrap();
    private(&runtime);
    let bus = runtime.join("bus");
    let _bus = UnixListener::bind(&bus).unwrap();
    let _wayland = UnixListener::bind(runtime.join("wayland-0")).unwrap();
    let auth = runtime.join(".Xauthority");
    fs::write(&auth, b"fixture").unwrap();
    fs::set_permissions(&auth, fs::Permissions::from_mode(0o600)).unwrap();
    ctx.environment.extend([
        (
            "DBUS_SESSION_BUS_ADDRESS".into(),
            format!(
                "unix:path={},guid=0123456789abcdef0123456789abcdef",
                bus.display()
            ),
        ),
        ("WAYLAND_DISPLAY".into(), "wayland-0".into()),
        ("XDG_RUNTIME_DIR".into(), runtime.to_str().unwrap().into()),
        ("XAUTHORITY".into(), auth.to_str().unwrap().into()),
        ("LANG".into(), "pl_PL.UTF-8".into()),
        ("DISPLAY".into(), ":1.0".into()),
    ]);
    let cmd = restart_command(&ctx).unwrap();
    assert_eq!(cmd.get_program(), "/usr/bin/setpriv");
    assert_eq!(cmd.get_current_dir(), Some(ctx.home.as_path()));
    let args: Vec<_> = cmd.get_args().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(
        args,
        [
            "--reuid",
            &ctx.uid.to_string(),
            "--regid",
            &ctx.gid.to_string(),
            "--init-groups",
            "--"
        ]
    );
    let env: BTreeMap<_, _> = cmd
        .get_envs()
        .map(|(k, v)| (k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
        .collect();
    assert_eq!(env["HOME"], ctx.home.to_str().unwrap());
    assert_eq!(env["USER"], ctx.login);
    assert_eq!(env["LOGNAME"], ctx.login);
    assert_eq!(env["PATH"], "/usr/bin:/bin");
    for (key, value) in &ctx.environment {
        assert_eq!(env[key.as_str()], value);
    }
    fs::set_permissions(&auth, fs::Permissions::from_mode(0o644)).unwrap();
    reject(&ctx, "context");
    ctx.environment.remove("XAUTHORITY");
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o750)).unwrap();
    reject(&ctx, "context");
}

#[test]
fn account_drift_or_another_profile_prevents_restart() {
    let root = tempdir().unwrap();
    let ctx = context(root.path());
    restart_command(&ctx).unwrap();
    let mut changed = ctx.clone();
    changed.gid ^= 1;
    reject(&changed, "privilege");
    let mut changed = ctx.clone();
    changed.schema = 2;
    reject(&changed, "context");
    let mut changed = ctx.clone();
    changed.home = root.path().into();
    reject(&changed, "context");
    let mut changed = ctx.clone();
    changed.login.push('x');
    reject(&changed, "context");
    let mut changed = ctx.clone();
    changed.profile_directory = root.path().into();
    reject(&changed, "context");
    let mut changed = ctx;
    changed.profile = "../work".into();
    reject(&changed, "profile");
}

#[test]
fn user_environment_cannot_redirect_programs_or_inject_control_characters() {
    let root = tempdir().unwrap();
    let ctx = context(root.path());
    for (key, value) in [
        ("PATH", "/tmp"),
        ("LD_PRELOAD", "fixture.so"),
        ("LANG", "en_US\n"),
        ("LC_ALL", "en/US"),
        ("LANG", ""),
        ("LANG", &"x".repeat(65)),
        ("ORBITCHAT_PROFILE", "other"),
        ("ORBITCHAT_DEVELOPMENT", "true"),
        ("DISPLAY", "host:1"),
        ("DISPLAY", ":1.0.0"),
        ("DISPLAY", ":"),
        ("DISPLAY", ":1.x"),
        ("DISPLAY", ":123456"),
        ("DISPLAY", ":1\0"),
        ("WAYLAND_DISPLAY", "wayland-0"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/tmp/bus"),
        ("XDG_CACHE_HOME", &"a".repeat(2049)),
    ] {
        let mut bad = ctx.clone();
        bad.environment.insert(key.into(), value.into());
        reject(&bad, "context");
    }
}

#[test]
fn session_endpoints_must_be_sockets_inside_the_private_runtime() {
    let root = tempdir().unwrap();
    let mut ctx = context(root.path());
    let runtime = root.path().join("rt");
    fs::create_dir(&runtime).unwrap();
    private(&runtime);
    ctx.environment
        .insert("XDG_RUNTIME_DIR".into(), runtime.to_str().unwrap().into());
    let _outside = UnixListener::bind(root.path().join("bus")).unwrap();
    let _socket = UnixListener::bind(runtime.join("bus")).unwrap();
    fs::write(runtime.join("file"), b"not a socket").unwrap();
    symlink(runtime.join("bus"), runtime.join("alias")).unwrap();
    for name in [
        "file", "alias", "missing", ".", "..", "../bus", "sub/bus", "",
    ] {
        let mut bad = ctx.clone();
        bad.environment
            .insert("WAYLAND_DISPLAY".into(), name.into());
        reject(&bad, "context");
    }
    let bus = format!("unix:path={}/bus", runtime.display());
    for address in [
        "tcp:host=localhost".into(),
        format!("unix:path={}/bus", root.path().display()),
        format!("{bus},guid=bad"),
        format!("{bus},guid={},extra=1", "f".repeat(32)),
        format!("{bus},guid={}", "z".repeat(32)),
        format!("{bus}%00"),
        format!("unix:path={}/file", runtime.display()),
    ] {
        let mut bad = ctx.clone();
        bad.environment
            .insert("DBUS_SESSION_BUS_ADDRESS".into(), address);
        reject(&bad, "context");
    }
}

#[test]
fn optional_xdg_directories_can_be_created_later_but_must_not_follow_links() {
    let root = tempdir().unwrap();
    let mut ctx = context(root.path());
    let path = root.path().join("cache");
    ctx.environment
        .insert("XDG_CACHE_HOME".into(), path.to_str().unwrap().into());
    restart_command(&ctx).unwrap();
    assert!(!path.exists());
    symlink(root.path(), &path).unwrap();
    reject(&ctx, "context");
    let file = root.path().join("file");
    fs::write(&file, b"fixture").unwrap();
    for path in [
        file.clone(),
        file.join("child"),
        root.path().join(".."),
        "/".into(),
        "relative".into(),
    ] {
        ctx.environment
            .insert("XDG_CACHE_HOME".into(), path.to_str().unwrap().into());
        reject(&ctx, "context");
    }
}

#[test]
fn owner_generation_is_verified_before_acknowledgement_and_callback_errors_propagate() {
    let root = tempdir().unwrap();
    let mut ctx = context(root.path());
    let error = wait_context_owner_ready(&ctx, || Err(Error::new("probe", "stop before wait")))
        .unwrap_err();
    assert_eq!(error.code, "probe");
    ctx.owner_generation.0 ^= 1;
    let error =
        wait_context_owner_ready(&ctx, || panic!("stale owner was acknowledged")).unwrap_err();
    assert_eq!(error.code, "context");
}
