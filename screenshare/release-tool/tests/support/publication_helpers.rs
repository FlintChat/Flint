use super::*;
use serde_json::json;
use std::io::Cursor;

fn fixture_config() -> Configuration {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    let key = SigningKey::from_bytes(&seed);
    let public = key.verifying_key().to_public_key_der().unwrap();
    config::parse_public(
        &serde_json::to_vec(&json!({
            "profile": "fixture",
            "source": "https://localhost/native/",
            "keys": {"fixture": STANDARD.encode(public.as_bytes())}
        }))
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn filename_policy_accepts_normal_names_and_rejects_traversal_shapes() {
    assert_eq!(
        filename(Path::new("Flint-0.2.55.zip")).unwrap(),
        "Flint-0.2.55.zip"
    );
    for name in [".hidden.zip", "unsafe name.zip", ""] {
        assert!(
            filename(Path::new(name)).is_err(),
            "accepted unsafe name {name:?}"
        );
    }
}

#[test]
fn freeze_reader_creates_an_independent_bounded_snapshot() {
    let (temporary, snapshot) =
        freeze_reader(&mut Cursor::new(b"release bytes"), "package.zip").unwrap();
    assert_eq!(fs::read(&snapshot).unwrap(), b"release bytes");
    assert!(snapshot.starts_with(temporary.path()));
    assert!(freeze_reader(&mut Cursor::new(Vec::<u8>::new()), "empty.zip").is_err());
}

#[test]
fn hashes_reports_size_sha256_and_sha512_for_a_regular_file() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("package.zip");
    fs::write(&path, b"release bytes").unwrap();
    let (size, sha, sha512) = hashes(&path).unwrap();
    assert_eq!(size, 13);
    assert_eq!(
        sha,
        "ff7a5e6429d2c8511521e4abf41cd54a3e525ef4a1f24f8d1c67ede9d17874dd"
    );
    assert_eq!(
        sha512,
        "ggsy5qq9odeazzA9ix5KEN6F+olI8/ywVTmo6EpEVg8fS4Lq+88BHk2JvMsVrdNAZ9kF6SnCPCt2PjBtl3/ZCg=="
    );
}

#[test]
fn build_identity_rejects_a_mismatched_packaged_version() {
    let config = fixture_config();
    let version = semver::Version::new(0, 2, 55);
    let mut identity = json!({
        "application": {
            "name": "OrbitChat", "runtime": "Rust", "version": "0.2.55",
            "update_profile": config.profile.as_str(),
            "update_trust_identity": config.identity().unwrap()
        },
        "helper": {
            "name": "OrbitChat native updater", "runtime": "Rust", "version": "0.2.55",
            "update_profile": config.profile.as_str(),
            "update_trust_identity": config.identity().unwrap()
        }
    });
    build_identity(&serde_json::to_vec(&identity).unwrap(), &config, &version).unwrap();
    identity["helper"]["version"] = json!("0.2.54");
    assert!(
        build_identity(&serde_json::to_vec(&identity).unwrap(), &config, &version).is_err()
    );
}
