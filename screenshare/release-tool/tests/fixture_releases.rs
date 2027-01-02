//! Only temporary files, ephemeral fixture metadata and non-executable archive contents.
//! No updater, signing service, network or real release location.
use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{SigningKey, pkcs8::EncodePublicKey};
use orbitchat_release::{
    ReleaseSpec, create_platforms, publish_current, publish_platforms, publish_rollback,
    refresh_manifest, sha256,
};
use orbitchat_update_core::{Result, config};
use semver::Version;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};
use std::{
    fs,
    path::{Path, PathBuf},
};

const ID: &str = "usr/share/flint-chat/build-identity.json";
const LEGACY_ID: &str = "usr/share/orbitchat-rust/build-identity.json";
const PACKAGE: &str = "flint-fixture.pkg.tar.zst";
const INFO: &[u8] = b"pkgname = flint-chat\npkgver = 1.2.3-1\narch = x86_64\n";

struct Fixture {
    temp: tempfile::TempDir,
    config: config::Configuration,
    key: SigningKey,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).unwrap();
        let key = SigningKey::from_bytes(&seed);
        let public = key.verifying_key().to_public_key_der().unwrap();
        let config = config::parse_public(
            &serde_json::to_vec(&json!({
                "profile": "fixture",
                "source": "https://localhost/native/",
                "keys": {"fixture": STANDARD.encode(public.as_bytes())}
            }))
            .unwrap(),
        )
        .unwrap();
        Self { temp, config, key }
    }

    fn identity(&self, version: &str) -> Vec<u8> {
        let role = |name| {
            json!({"name":name, "runtime":"Rust","version":version,
            "update_profile":"fixture", "update_trust_identity":self.config.identity().unwrap()})
        };
        serde_json::to_vec(&json!({
            "application":role("OrbitChat"),
            "helper":role("OrbitChat native updater")
        }))
        .unwrap()
    }

    fn arch(&self, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = self.temp.path().join(PACKAGE);
        let output = zstd::Encoder::new(fs::File::create(&path).unwrap(), 1).unwrap();
        let mut archive = tar::Builder::new(output);
        for &(name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            archive.append_data(&mut header, name, data).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap();
        path
    }

    fn stable(&self) -> (PathBuf, Vec<u8>) {
        let path = self.arch(&[(".PKGINFO", INFO), (ID, &self.identity("1.2.3"))]);
        let release = self.metadata("1.2.3", &path).unwrap();
        (path, release)
    }

    fn scratch(&self) -> PathBuf {
        self.temp.path().join("scratch")
    }

    fn metadata(&self, version: &str, path: &Path) -> Result<Vec<u8>> {
        create_platforms(
            &self.config,
            &self.key,
            "fixture",
            ReleaseSpec {
                version: &version.parse().unwrap(),
                minimum: &Version::new(1, 0, 0),
                hours: 24,
            },
            None,
            Some(path),
        )
    }
}

#[test]
fn arch_fixture_binds_the_package_bytes_url_and_prerelease_channel() {
    let f = Fixture::new();
    let version = "1.2.3-rc.2";
    let path = f.arch(&[
        (".PKGINFO", b"pkgname = flint-chat\npkgver = 1.2.3-rc.2-4\n"),
        (ID, &f.identity(version)),
        ("usr/bin/flint", b"placeholder bytes, never executed"),
    ]);
    let bytes = fs::read(&path).unwrap();
    let signed = f.metadata(version, &path).unwrap();
    let manifest: Value = serde_json::from_slice(&signed).unwrap();
    let payload = &manifest["payload"];
    assert_eq!(manifest["keyId"], "fixture");
    assert_eq!(payload["channel"], "prerelease");
    assert_eq!(payload["releaseVersion"], version);
    assert_eq!(payload["artifacts"].as_object().unwrap().len(), 1);
    let artifact = &payload["artifacts"]["linux-pacman"];
    assert_eq!(
        artifact["url"],
        format!("https://localhost/native/releases/{version}/{PACKAGE}")
    );
    assert_eq!(artifact["size"], bytes.len());
    assert_eq!(artifact["sha256"], format!("{:x}", Sha256::digest(&bytes)));
    assert_eq!(artifact["sha512"], STANDARD.encode(Sha512::digest(&bytes)));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

fn rejected<T: std::fmt::Debug>(result: Result<T>, reason: &str) {
    let failure = result.unwrap_err();
    assert_eq!(failure.code, "publication");
    assert_eq!(failure.message, reason);
}

#[test]
fn legacy_and_current_identity_records_must_agree_in_either_order() {
    let f = Fixture::new();
    let identity = f.identity("1.2.3");
    let other = f.identity("1.2.4");
    let legacy = b"pkgname = orbitchat-rust\npkgver = 1.2.3-2\n";
    for entries in [
        vec![
            (LEGACY_ID, identity.as_slice()),
            (".PKGINFO", legacy.as_slice()),
        ],
        vec![(ID, &identity), (LEGACY_ID, &identity), (".PKGINFO", INFO)],
    ] {
        let path = f.arch(&entries);
        let release: Value = serde_json::from_slice(&f.metadata("1.2.3", &path).unwrap()).unwrap();
        assert_eq!(release["payload"]["channel"], "stable");
        assert_eq!(release["payload"]["releaseVersion"], "1.2.3");
    }
    for (first, second) in [(ID, LEGACY_ID), (LEGACY_ID, ID)] {
        let path = f.arch(&[(first, &identity), (".PKGINFO", INFO), (second, &other)]);
        rejected(
            f.metadata("1.2.3", &path),
            "Conflicting Arch build identities",
        );
    }
}

#[test]
fn arch_requires_one_unambiguous_name_and_version_in_valid_utf8() {
    let f = Fixture::new();
    let identity = f.identity("1.2.3");
    for invalid in [
        "pkgname = other\npkgver = 1.2.3-1",
        "pkgname = flint-chat\npkgname = flint-chat\npkgver = 1.2.3-1",
        "pkgname = flint-chat\npkgver = 1.2.3-1\npkgver = 1.2.3-2",
        "pkgname = flint-chat\npkgver = 1.2.3",
        "pkgname = flint-chat\npkgver = 1.2.4-1",
        "pkgname = flint-chat",
        "pkgver = 1.2.3-1",
    ] {
        let path = f.arch(&[(ID, &identity), (".PKGINFO", invalid.as_bytes())]);
        rejected(
            f.metadata("1.2.3", &path),
            "Arch package name/version mismatch",
        );
    }
    let path = f.arch(&[(ID, &identity), (".PKGINFO", b"\xff")]);
    rejected(f.metadata("1.2.3", &path), "Invalid Arch metadata");
}

#[test]
fn missing_package_records_cannot_substitute_for_each_other() {
    let f = Fixture::new();
    let path = f.arch(&[(".PKGINFO", INFO)]);
    rejected(
        f.metadata("1.2.3", &path),
        "Actual Arch build identity missing",
    );
    let path = f.arch(&[(ID, &f.identity("1.2.3"))]);
    rejected(f.metadata("1.2.3", &path), "Arch package metadata missing");
    let path = f.arch(&[(".PKGINFO", INFO), (ID, b"not JSON")]);
    rejected(f.metadata("1.2.3", &path), "Invalid build identity");
}

#[test]
fn each_arch_metadata_member_has_an_inclusive_64_kib_limit() {
    let f = Fixture::new();
    let mut identity = f.identity("1.2.3");
    let mut info = INFO.to_vec();
    identity.resize(65536, b' ');
    info.resize(65536, b' ');
    let path = f.arch(&[(ID, &identity), (".PKGINFO", &info)]);
    let release: Value = serde_json::from_slice(&f.metadata("1.2.3", &path).unwrap()).unwrap();
    assert_eq!(release["payload"]["releaseVersion"], "1.2.3");
    for member in [ID, ".PKGINFO"] {
        let (mut build, mut metadata) = (identity.clone(), info.clone());
        if member == ID {
            build.push(b' ');
        } else {
            metadata.push(b' ');
        }
        let path = f.arch(&[(ID, &build), (".PKGINFO", &metadata)]);
        rejected(f.metadata("1.2.3", &path), "Arch identity exceeds bound");
    }
}

#[test]
fn authority_and_minimum_version_checks_precede_source_access() {
    let f = Fixture::new();
    let path = f.temp.path().join("not-created.pkg.tar.zst");
    let version = Version::new(1, 2, 3);
    for (minimum, hours) in [
        (Version::new(1, 2, 4), 24),
        (version.clone(), 0),
        (version.clone(), 721),
    ] {
        rejected(
            create_platforms(
                &f.config,
                &f.key,
                "fixture",
                ReleaseSpec {
                    version: &version,
                    minimum: &minimum,
                    hours,
                },
                None,
                Some(&path),
            ),
            "Invalid release authority/version/validity",
        );
    }
    let wrong = Fixture::new();
    rejected(
        create_platforms(
            &f.config,
            &wrong.key,
            "fixture",
            ReleaseSpec {
                version: &version,
                minimum: &version,
                hours: 1,
            },
            None,
            Some(&path),
        ),
        "Signing material does not match reviewed public key",
    );
    assert!(!path.exists());
}

#[test]
fn refresh_rejects_untrusted_keys_and_oversized_or_invalid_history() {
    let f = Fixture::new();
    let other = Fixture::new();
    rejected(
        refresh_manifest(&f.config, &other.key, "fixture", b"{}", 24),
        "Signing material does not match public trust",
    );
    let oversized = vec![b' '; orbitchat_update_core::manifest::MAX_MANIFEST + 1];
    for (previous, reason) in [
        (oversized.as_slice(), "Historical manifest exceeds bound"),
        (b"{", "Historical manifest corrupt"),
        (b"{}", "Historical time missing"),
        (
            br#"{"payload":{"publishedAt":"yesterday"}}"#,
            "Historical time invalid",
        ),
    ] {
        rejected(
            refresh_manifest(&f.config, &f.key, "fixture", previous, 24),
            reason,
        );
    }
}

const MANIFEST: &str = "native-update-manifest.json";

#[test]
fn distribution_substitution_is_rejected_before_creating_a_feed() {
    let f = Fixture::new();
    let (path, release) = f.stable();
    let root = f.scratch();
    rejected(
        publish_platforms(&f.config, &release, Some(&path), None, &root, None),
        "Signed/native distribution set mismatch",
    );
    assert!(!root.exists());
}

#[test]
fn a_new_filename_cannot_rebind_the_signed_artifact_url() {
    let f = Fixture::new();
    let (source, release) = f.stable();
    let renamed = source.with_file_name("other.pkg.tar.zst");
    fs::copy(&source, &renamed).unwrap();
    let root = f.scratch();
    rejected(
        publish_platforms(&f.config, &release, None, Some(&renamed), &root, None),
        "Signed artifact URL substitution rejected",
    );
    assert!(!root.join(MANIFEST).exists());
    assert!(!root.join("releases/1.2.3").exists());
    assert_eq!(fs::read(renamed).unwrap(), fs::read(source).unwrap());
}

#[test]
fn current_and_rollback_renewals_cannot_change_valid_packages_under_the_same_version() {
    let f = Fixture::new();
    let (_, original) = f.stable();
    let root = f.scratch();
    let retained = root.join("releases/1.2.3");
    fs::create_dir_all(&retained).unwrap();
    fs::write(root.join(MANIFEST), &original).unwrap();
    fs::write(retained.join(MANIFEST), &original).unwrap();
    let alternate = f.arch(&[
        (".PKGINFO", INFO),
        (ID, &f.identity("1.2.3")),
        ("usr/bin/flint", b"new contents"),
    ]);
    let replacement = f.metadata("1.2.3", &alternate).unwrap();
    rejected(
        publish_current(&f.config, &replacement, &root, &sha256(&original)),
        "Current renewal may only refresh signed times under the retained key",
    );
    rejected(
        publish_rollback(&f.config, &replacement, &root, &sha256(&original)),
        "Rollback renewal may only refresh signed times",
    );
    assert_eq!(fs::read(root.join(MANIFEST)).unwrap(), original);
    assert_eq!(fs::read(retained.join(MANIFEST)).unwrap(), original);
}

#[test]
fn retained_metadata_must_match_the_active_release_before_advancing() {
    let f = Fixture::new();
    let (_, original) = f.stable();
    let root = f.scratch();
    let retained = root.join("releases/1.2.3");
    fs::create_dir_all(&retained).unwrap();
    fs::write(root.join(MANIFEST), &original).unwrap();
    let path = f.arch(&[
        (".PKGINFO", b"pkgname = flint-chat\npkgver = 1.2.4-1\n"),
        (ID, &f.identity("1.2.4")),
    ]);
    let next = f.metadata("1.2.4", &path).unwrap();
    for (rollback, reason) in [
        (None, "Retained rollback metadata missing"),
        (
            Some(b"broken".as_slice()),
            "Refresh signed rollback metadata before advancing the feed",
        ),
        (
            Some(next.as_slice()),
            "Retained rollback artifacts differ from previous release",
        ),
    ] {
        if let Some(data) = rollback {
            fs::write(retained.join(MANIFEST), data).unwrap();
        }
        rejected(
            publish_platforms(
                &f.config,
                &next,
                None,
                Some(&path),
                &root,
                Some(&sha256(&original)),
            ),
            reason,
        );
        assert_eq!(fs::read(root.join(MANIFEST)).unwrap(), original);
        assert!(!root.join("releases/1.2.4").exists());
        let manifest = retained.join(MANIFEST);
        match rollback {
            Some(data) => assert_eq!(fs::read(manifest).unwrap(), data),
            None => assert!(!manifest.try_exists().unwrap()),
        }
    }
}

#[test]
fn replay_with_the_right_pointer_digest_cannot_republish_a_release() {
    let f = Fixture::new();
    let (path, original) = f.stable();
    let root = f.scratch();
    let retained = root.join("releases/1.2.3");
    fs::create_dir_all(&retained).unwrap();
    fs::write(root.join(MANIFEST), &original).unwrap();
    fs::write(retained.join(MANIFEST), &original).unwrap();
    rejected(
        publish_platforms(
            &f.config,
            &original,
            None,
            Some(&path),
            &root,
            Some(&sha256(&original)),
        ),
        "Publication downgrade/replay rejected",
    );
    assert_eq!(fs::read(root.join(MANIFEST)).unwrap(), original);
    assert_eq!(fs::read(retained.join(MANIFEST)).unwrap(), original);
}

#[test]
fn immutable_resume_refuses_foreign_files_or_changed_artifacts() {
    let f = Fixture::new();
    let (path, signed) = f.stable();
    let root = f.scratch();
    let stage = root.join("releases/1.2.3");
    fs::create_dir_all(&stage).unwrap();
    let original = fs::read(&path).unwrap();
    let resume = || publish_platforms(&f.config, &signed, None, Some(&path), &root, None);
    fs::write(stage.join(MANIFEST), b"unexpected").unwrap();
    rejected(resume(), "Immutable release manifest differs");
    fs::write(stage.join(MANIFEST), &signed).unwrap();
    let mut longer = original.clone();
    longer.push(0);
    fs::write(stage.join(PACKAGE), &longer).unwrap();
    rejected(resume(), "Existing immutable artifact exceeds bound");
    assert_eq!(fs::read(stage.join(PACKAGE)).unwrap(), longer);
    let mut altered = original.clone();
    altered[0] ^= 1;
    fs::write(stage.join(PACKAGE), &altered).unwrap();
    rejected(resume(), "Existing immutable artifact differs");
    assert_eq!(fs::read(stage.join(PACKAGE)).unwrap(), altered);
    fs::write(stage.join(PACKAGE), &original).unwrap();
    fs::write(stage.join("unexpected.txt"), b"keep").unwrap();
    rejected(resume(), "Unexpected immutable release file set");
    assert_eq!(fs::read(stage.join("unexpected.txt")).unwrap(), b"keep");
    assert_eq!(fs::read(stage.join(PACKAGE)).unwrap(), original);
    assert_eq!(fs::read(stage.join(MANIFEST)).unwrap(), signed);
    assert!(!root.join(MANIFEST).exists());
}

#[test]
fn a_locked_or_non_regular_pointer_cannot_be_renewed() {
    let f = Fixture::new();
    let (_, signed) = f.stable();
    let root = f.scratch();
    fs::create_dir_all(&root).unwrap();
    let lock = fs::File::create(root.join(".publication.lock")).unwrap();
    lock.try_lock().unwrap();
    let expected = sha256(&signed);
    rejected(
        publish_current(&f.config, &signed, &root, &expected),
        "Another publisher owns the feed",
    );
    rejected(
        publish_rollback(&f.config, &signed, &root, &expected),
        "Another publisher owns the feed",
    );
    drop(lock);
    let pointer = root.join(MANIFEST);
    fs::create_dir(&pointer).unwrap();
    rejected(
        publish_current(&f.config, &signed, &root, &expected),
        "Publication object is not a regular file",
    );
    assert!(pointer.is_dir());
    fs::remove_dir(&pointer).unwrap();
    let oversized = vec![b' '; orbitchat_update_core::manifest::MAX_MANIFEST + 1];
    fs::write(&pointer, &oversized).unwrap();
    rejected(
        publish_current(&f.config, &signed, &root, &expected),
        "Publication metadata exceeds bound",
    );
    assert_eq!(fs::read(pointer).unwrap(), oversized);
}

fn windows(f: &Fixture, edit: impl FnOnce(&mut Value)) -> PathBuf {
    use std::io::Write;
    let path = f.temp.path().join("flint-fixture.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let identity = f.identity("1.2.3");
    let mut entries = Vec::new();
    for (name, data) in [
        ("Flint.exe", b"fixture application".as_slice()),
        ("Flint-update.exe", b"fixture helper"),
        ("build-identity.json", &identity),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
        entries
            .push(json!({"path":name,"size":data.len(),"sha256":sha256(data),"executable":false}));
    }
    let mut marker =
        json!({"name":"OrbitChat","runtime":"Rust","schema":1,"version":"1.2.3","files":entries});
    edit(&mut marker);
    zip.start_file(
        "native-install.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(&serde_json::to_vec(&marker).unwrap())
        .unwrap();
    zip.finish().unwrap();
    path
}

fn dual(f: &Fixture, win: &Path, arch: &Path) -> Result<Vec<u8>> {
    let v = Version::new(1, 2, 3);
    create_platforms(
        &f.config,
        &f.key,
        "fixture",
        ReleaseSpec {
            version: &v,
            minimum: &v,
            hours: 1,
        },
        Some(win),
        Some(arch),
    )
}

#[test]
fn paired_manifest_binds_each_distribution_to_its_own_snapshot() {
    let f = Fixture::new();
    let (arch, _) = f.stable();
    let win = windows(&f, |_| {});
    let release: Value = serde_json::from_slice(&dual(&f, &win, &arch).unwrap()).unwrap();
    let artifacts = &release["payload"]["artifacts"];
    assert_eq!(artifacts.as_object().unwrap().len(), 2);
    for (platform, path) in [("windows-zip", win), ("linux-pacman", arch)] {
        let bytes = fs::read(path).unwrap();
        assert_eq!(artifacts[platform]["size"], bytes.len());
        assert_eq!(
            artifacts[platform]["sha512"],
            STANDARD.encode(Sha512::digest(bytes))
        );
    }
}

#[test]
fn mismatched_windows_inventory_rejects_the_entire_dual_platform_plan() {
    let f = Fixture::new();
    let (arch, _) = f.stable();
    let win = windows(&f, |marker| marker["version"] = json!("1.2.4"));
    rejected(
        dual(&f, &win, &arch),
        "Native package version/identity mismatch",
    );
    let win = windows(&f, |marker| marker["schema"] = json!(2));
    rejected(dual(&f, &win, &arch), "Native inventory identity mismatch");
    let win = windows(&f, |marker| {
        marker["files"][0]["sha256"] = json!("0".repeat(64))
    });
    rejected(
        dual(&f, &win, &arch),
        "Native owned-file integrity mismatch",
    );
    let win = windows(&f, |marker| {
        let files = marker["files"].as_array_mut().unwrap();
        files.push(files[1].clone());
    });
    rejected(dual(&f, &win, &arch), "Duplicate owned inventory file");
    assert!(!f.scratch().exists());
}

#[test]
fn oversized_inventory_is_rejected_before_marker_parsing() {
    let f = Fixture::new();
    let (arch, _) = f.stable();
    let win = windows(&f, |marker| {
        marker["padding"] = json!(" ".repeat(4 * 1024 * 1024))
    });
    rejected(dual(&f, &win, &arch), "Native inventory exceeds bound");
}
