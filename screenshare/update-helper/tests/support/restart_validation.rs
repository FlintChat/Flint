//! Private account records and Unix sockets only. No account lookup, privilege
//! transition, session connection or application launch is needed.
use super::{
    parse_account_identity, parse_delegated_context, validate_session_environment,
    validate_user_receipt,
};
use orbitchat_update_core::pacman::RestartContext;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::Path;
use tempfile::tempdir;

fn private_dir(path: &Path) {
    fs::create_dir_all(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn session(root: &Path) -> RestartContext {
    private_dir(root);
    let owner = fs::metadata(root).unwrap();
    let mut context = RestartContext {
        schema: 1,
        uid: owner.uid(),
        gid: owner.gid(),
        login: "demo".into(),
        home: root.into(),
        profile: "test".into(),
        profile_directory: Default::default(),
        environment: BTreeMap::from([
            ("XDG_DATA_HOME".into(), root.to_str().unwrap().into()),
            (
                "ORBITCHAT_API_BASE_URL".into(),
                "https://unit.invalid/api/v1/".into(),
            ),
        ]),
        owner_pid: 42,
        owner_generation: (11, 22, 33),
    };
    context.profile_directory = context.expected_profile_directory().unwrap();
    private_dir(&context.profile_directory);
    context
}

#[test]
fn account_parser_requires_one_complete_row_for_the_requested_uid_and_gid() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    private_dir(home);
    let uid = fs::metadata(home).unwrap().uid();
    let row = format!("demo:x:{uid}:72:Test:{}:/bin/sh\n", home.display());
    let account = parse_account_identity(row.as_bytes(), uid, Some(72)).unwrap();
    assert_eq!(account.login, "demo");
    assert_eq!(account.home, home);
    assert_eq!((account.uid, account.gid), (uid, 72));
    for malformed in [
        Vec::new(),
        vec![0xff],
        row.repeat(2).into_bytes(),
        b"demo:x:123".to_vec(),
        row.replace(":72:", ":NaN:").into_bytes(),
    ] {
        let err = parse_account_identity(&malformed, uid, None).err().unwrap();
        assert_eq!(err.code, "privilege");
    }
    for (user, group) in [(uid ^ 1, 72), (uid, 73)] {
        assert_eq!(
            parse_account_identity(row.as_bytes(), user, Some(group))
                .err()
                .unwrap()
                .code,
            "privilege"
        );
    }
}

#[test]
fn account_parser_rejects_ambiguous_logins_and_redirected_home() {
    let temp = tempdir().unwrap();
    let uid = fs::metadata(temp.path()).unwrap().uid();
    let row = |name: &str, home: &Path| format!("{name}:x:{uid}:72::{}:/bin/sh", home.display());
    for name in ["", "two words", "bad/name", &"n".repeat(65)] {
        let err = parse_account_identity(row(name, temp.path()).as_bytes(), uid, None)
            .err()
            .unwrap();
        assert_eq!(err.message, "Invalid invoking account login");
    }
    let alias = temp.path().join("redirect");
    symlink(temp.path(), &alias).unwrap();
    let err = parse_account_identity(row("demo", &alias).as_bytes(), uid, None)
        .err()
        .unwrap();
    assert_eq!(err.message, "Redirected user context path rejected");
}

#[test]
fn session_revalidation_rejects_a_replaced_socket_or_world_writable_config_directory() {
    let temp = tempdir().unwrap();
    let mut context = session(temp.path());
    let socket = temp.path().join("wayland-7");
    let config = temp.path().join("config");
    private_dir(&config);
    let listener = UnixListener::bind(&socket).unwrap();
    // Access to this socket is bounded by the mode-700 runtime directory.
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o660)).unwrap();
    context.environment.extend([
        (
            "XDG_RUNTIME_DIR".into(),
            temp.path().to_str().unwrap().into(),
        ),
        ("WAYLAND_DISPLAY".into(), "wayland-7".into()),
        ("XDG_CONFIG_HOME".into(), config.to_str().unwrap().into()),
    ]);
    validate_session_environment(&context).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o702)).unwrap();
    assert_eq!(
        validate_session_environment(&context).unwrap_err().message,
        "User context ownership or permissions are invalid"
    );
    private_dir(&config);
    drop(listener);
    fs::remove_file(&socket).unwrap();
    fs::write(&socket, b"now a file").unwrap();
    assert_eq!(
        validate_session_environment(&context).unwrap_err().message,
        "User context ownership or permissions are invalid"
    );
    assert_eq!(fs::read(&socket).unwrap(), b"now a file");
}

#[test]
fn profile_permission_drift_and_linked_session_bus_ancestors_are_rejected() {
    let temp = tempdir().unwrap();
    let mut context = session(temp.path());
    fs::set_permissions(
        &context.profile_directory,
        fs::Permissions::from_mode(0o750),
    )
    .unwrap();
    assert_eq!(
        validate_session_environment(&context).unwrap_err().message,
        "User context ownership or permissions are invalid"
    );
    private_dir(&context.profile_directory);
    let service = temp.path().join("service");
    private_dir(&service);
    let _bus = UnixListener::bind(service.join("bus")).unwrap();
    let alias = temp.path().join("alias");
    symlink(&service, &alias).unwrap();
    context.environment.insert(
        "XDG_RUNTIME_DIR".into(),
        temp.path().to_str().unwrap().into(),
    );
    context.environment.insert(
        "DBUS_SESSION_BUS_ADDRESS".into(),
        format!("unix:path={}/bus", alias.display()),
    );
    assert_eq!(
        validate_session_environment(&context).unwrap_err().message,
        "Redirected user context path rejected"
    );
    context.environment.insert(
        "DBUS_SESSION_BUS_ADDRESS".into(),
        format!("unix:path={}/bus", service.display()),
    );
    validate_session_environment(&context).unwrap();
}

#[test]
fn delegated_context_is_bounded_even_when_extra_bytes_are_json_whitespace() {
    let temp = tempdir().unwrap();
    let ctx = session(temp.path());
    let mut bytes = serde_json::to_vec(&ctx).unwrap();
    bytes.resize(16384, b' ');
    let parsed = parse_delegated_context(&bytes).unwrap();
    assert_eq!(parsed.owner_generation, ctx.owner_generation);
    assert_eq!(parsed.environment, ctx.environment);
    bytes.push(b' ');
    assert_eq!(
        parse_delegated_context(&bytes).err().unwrap().message,
        "Allowed user context exceeds bound"
    );
    let mut extra = serde_json::to_value(&ctx).unwrap();
    extra["not_an_allowed_field"] = json!(true);
    let bad = serde_json::to_vec(&extra).unwrap();
    assert_eq!(
        parse_delegated_context(&bad).err().unwrap().message,
        "Invalid allowed user context record"
    );
}

#[test]
fn startup_receipt_must_match_each_identity_field_and_fit_the_wire_limit() {
    let temp = tempdir().unwrap();
    let ctx = session(temp.path());
    let version = "2.3.4".parse().unwrap();
    let nonce = uuid::Uuid::from_u128(42);
    let valid = json!({"schema":1,"pid":83,"nonce":nonce,"version":"2.3.4",
        "update_trust_identity":"fixture","user_profile":"test","profile_directory":ctx.profile_directory});
    let verify = |bytes: &[u8]| validate_user_receipt(bytes, 83, nonce, &version, "fixture", &ctx);
    let mut bytes = serde_json::to_vec(&valid).unwrap();
    bytes.resize(4096, b' ');
    verify(&bytes).unwrap();
    bytes.push(b' ');
    assert_eq!(
        verify(&bytes).unwrap_err().message,
        "Oversized startup receipt"
    );
    assert_eq!(
        verify(b"{").unwrap_err().message,
        "Invalid actual startup receipt"
    );
    for (field, wrong) in [
        ("schema", json!(2)),
        ("pid", json!(42)),
        ("nonce", json!(uuid::Uuid::nil())),
        ("version", json!("2.3.3")),
        ("update_trust_identity", json!("other")),
        ("user_profile", json!("default")),
        ("profile_directory", json!(temp.path())),
    ] {
        let mut bad = valid.clone();
        bad[field] = wrong;
        let error = verify(&serde_json::to_vec(&bad).unwrap()).unwrap_err();
        assert_eq!(
            error.message, "Actual startup receipt identity mismatch",
            "{field}"
        );
    }
}
