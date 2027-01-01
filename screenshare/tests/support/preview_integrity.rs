use super::*;
use crate::network::vault::MemoryVault;
use std::fs;

fn offline() -> ApiClient {
    ApiClient::new(
        Endpoints::new("http://127.0.0.1:1/api/v1/", true).unwrap(),
        Arc::new(MemoryVault::default()),
    )
    .unwrap()
}

fn upload() -> Upload {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(),
        "state": "ready",
        "filename": "image.WeBP",
        "actual_size": 3,
        "checksum_sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    }))
    .unwrap()
}

#[tokio::test]
async fn cached_preview_is_an_independent_verified_snapshot_with_bounded_lifetime() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("input");
    let cache = dir.path().join("private");
    fs::write(&source, b"abc").unwrap();
    let file = offline()
        .cache_uploaded_preview(&source, &upload(), &cache, CancellationToken::new())
        .await
        .unwrap();
    let path = file.path().to_owned();
    assert_eq!(path.parent(), Some(cache.as_path()));
    assert_eq!(path.extension().unwrap(), "webp");
    fs::write(&source, b"changed").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"abc");
    drop(file);
    assert!(!path.exists());
    assert_eq!(fs::read(&source).unwrap(), b"changed");
}

#[tokio::test]
async fn incomplete_or_oversized_metadata_fails_before_allocating_a_cache_entry() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("absent");
    let cache = dir.path().join("private");
    let api = offline();
    for (size, checksum, code) in [
        (None, true, "media_integrity"),
        (Some(3), false, "media_integrity"),
        (Some(64 * 1024 * 1024 + 1), true, "preview_size"),
    ] {
        let mut item = upload();
        item.actual_size = size;
        if !checksum {
            item.checksum_sha256 = None;
        }
        let error = api
            .cache_uploaded_preview(&source, &item, &cache, CancellationToken::new())
            .await
            .unwrap_err();
        assert_eq!(error.code, code);
        assert!(!cache.exists());
    }
}

#[tokio::test]
async fn changed_short_and_long_sources_never_leave_a_partially_verified_copy() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let cache = dir.path().join("private");
    fs::create_dir(&cache).unwrap();
    let prior = cache.join("retained");
    fs::write(&prior, b"untouched").unwrap();
    let api = offline();
    for bytes in [&b"ab"[..], &b"abd"[..], &b"abcd"[..]] {
        fs::write(&source, bytes).unwrap();
        let err = api
            .cache_uploaded_preview(&source, &upload(), &cache, CancellationToken::new())
            .await
            .unwrap_err();
        assert_eq!(err.code, "media_integrity");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
        assert_eq!(fs::read(&prior).unwrap(), b"untouched");
    }
}

#[tokio::test]
async fn cancelled_preview_or_obsolete_account_cannot_publish_a_valid_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let cache = dir.path().join("private");
    fs::write(&source, b"abc").unwrap();
    let api = offline();
    let stale = api.scoped(api.epoch() + 1);
    let cancel = CancellationToken::new();
    cancel.cancel();
    for (client, token) in [(&stale, CancellationToken::new()), (&api, cancel)] {
        let err = client
            .cache_uploaded_preview(&source, &upload(), &cache, token)
            .await
            .unwrap_err();
        assert_eq!(err.code, "cancelled");
        assert!(!cache.exists() || fs::read_dir(&cache).unwrap().next().is_none());
    }
}

#[tokio::test]
async fn source_disappearance_and_unwritable_cache_preserve_the_existing_path() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let source = dir.path().join("missing");
    let api = offline();
    let err = api
        .cache_uploaded_preview(&source, &upload(), &cache, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, "file");
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    let file = cache.join("not-a-directory");
    fs::write(&file, b"retained").unwrap();
    let err = api
        .cache_uploaded_preview(&source, &upload(), &file, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code, "file");
    assert_eq!(fs::read(file).unwrap(), b"retained");
}

#[test]
fn validator_requires_a_strong_sha256_etag_with_no_trailing_data() {
    let digest = upload().checksum_sha256.unwrap();
    let strong = format!("\"sha256:{digest}\"");
    let parse = |value: &str| {
        sha256_etag(&header::HeaderValue::from_str(value).unwrap()).map(str::to_owned)
    };
    assert_eq!(parse(&strong), Some(digest.clone()));
    for candidate in [
        format!("W/{strong}"),
        format!("{strong} junk"),
        format!("\"sha256:{digest}0\""),
        format!("\"sha256:{}x\"", &digest[..63]),
        digest,
    ] {
        assert_eq!(parse(&candidate), None);
    }
}

#[test]
fn upload_failures_have_scoped_messages_and_bounded_retry_delays() {
    for (code, phrase) in [
        ("scanner_unavailable", "retried"),
        ("storage_unavailable", "temporarily unavailable"),
        ("upload_too_large", "size limit"),
        ("quota_exceeded", "storage quota"),
        ("scanner_limit_exceeded", "cannot inspect"),
    ] {
        let response=serde_json::to_vec(&serde_json::json!({"error":{"code":code,"message":"internal fixture","details":{"retry_after_seconds":21600}}})).unwrap();
        let error = response_error(StatusCode::BAD_REQUEST, "uploads/test/complete", &response);
        assert_eq!(error.retry_after_seconds, Some(21600));
        assert!(error.message.contains(phrase), "{code}");
        assert!(!error.message.contains("internal fixture"));
        assert_eq!(transfer_error("messages/test", code), None);
    }
    let invalid = response_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "uploads/test",
        br#"{"error":{"code":"invalid code","details":{"retry_after_seconds":21601}}}"#,
    );
    assert_eq!(invalid.retry_after_seconds, None);
    assert_eq!(invalid.code, "request_failed");
}

struct DownloadServer {
    api: ApiClient,
    calls: Arc<std::sync::atomic::AtomicUsize>,
    job: tokio::task::JoinHandle<()>,
}

impl Drop for DownloadServer {
    fn drop(&mut self) {
        self.job.abort();
    }
}

impl DownloadServer {
    async fn start(metadata: Value, status: StatusCode, body: &'static str, range: bool) -> Self {
        use axum::{routing::get, Json, Router};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = calls.clone();
        let app = Router::new()
            .route(
                "/api/v1/uploads/{id}",
                get(move || async move { Json(metadata) }),
            )
            .route(
                "/api/v1/uploads/{id}/content",
                get(move || async move {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let mut headers = axum::http::HeaderMap::new();
                    if range {
                        headers.insert(header::CONTENT_RANGE, "bytes 0-2/3".parse().unwrap());
                    }
                    (status, headers, body)
                }),
            );
        let job = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let api = ApiClient::new(
            Endpoints::new(&format!("http://{addr}/api/v1/"), true).unwrap(),
            Arc::new(MemoryVault::default()),
        )
        .unwrap();
        api.state.lock().await.token = Some("test-session".into());
        Self { api, calls, job }
    }

    fn count(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

fn metadata(id: Uuid) -> Value {
    serde_json::json!({"id":id,"state":"ready","actual_size":3,"filename":"clip.OGG",
        "checksum_sha256":upload().checksum_sha256.unwrap().to_uppercase()})
}

#[tokio::test]
async fn metadata_identity_state_size_and_checksum_are_verified_before_requesting_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    for (field, invalid, expected) in [
        ("id", serde_json::json!(Uuid::new_v4()), "media_identity"),
        ("state", serde_json::json!("scanning"), "media_identity"),
        ("actual_size", Value::Null, "media_size"),
        ("checksum_sha256", Value::Null, "media_checksum"),
        (
            "checksum_sha256",
            serde_json::json!("z".repeat(64)),
            "media_checksum",
        ),
    ] {
        let mut meta = metadata(id);
        meta[field] = invalid;
        let server = DownloadServer::start(meta, StatusCode::OK, "abc", false).await;
        let err = server
            .api
            .download_verified_file(
                id,
                Some(dir.path()),
                CancellationToken::new(),
                Arc::new(|_, _| panic!("unverified download progress")),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(err.code, expected, "invalid {field}");
        assert_eq!(server.count(), 0);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}

#[tokio::test]
async fn verified_save_uses_the_requested_directory_and_confirms_exact_progress() {
    let dir = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4();
    let server = DownloadServer::start(metadata(id), StatusCode::OK, "abc", false).await;
    let progress = Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = progress.clone();
    let output = server
        .api
        .download_verified_file(
            id,
            Some(dir.path()),
            CancellationToken::new(),
            Arc::new(move |n, total| record.lock().unwrap().push((n, total))),
        )
        .await
        .unwrap();
    let events = progress.lock().unwrap();
    assert_eq!(events.first(), Some(&(0, Some(3))));
    assert_eq!(events.last(), Some(&(3, Some(3))));
    assert_eq!(server.count(), 1);
    assert_eq!(output.bytes, 3);
    assert_eq!(output.file.path().parent(), Some(dir.path()));
    assert_eq!(output.file.path().extension().unwrap(), "ogg");
    assert_eq!(fs::read(output.file.path()).unwrap(), b"abc");
}

#[tokio::test]
async fn verified_save_rejects_partial_responses_and_cleans_up_changed_bytes() {
    let id = Uuid::new_v4();
    for (status, body, range, code) in [
        (StatusCode::PARTIAL_CONTENT, "abc", false, "media_size"),
        (StatusCode::OK, "abc", true, "media_size"),
        (StatusCode::OK, "a", false, "media_size"),
        (StatusCode::OK, "abd", false, "media_integrity"),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            r#"{"error":{"code":"storage_unavailable"}}"#,
            false,
            "storage_unavailable",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let server = DownloadServer::start(metadata(id), status, body, range).await;
        let err = server
            .api
            .download_verified_file(
                id,
                Some(dir.path()),
                CancellationToken::new(),
                Arc::new(|_, _| {}),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(err.code, code);
        assert_eq!(server.count(), 1);
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }
}

#[tokio::test]
async fn cancellation_at_first_progress_prevents_handoff_and_releases_the_request_slot() {
    let id = Uuid::new_v4();
    let dir = tempfile::tempdir().unwrap();
    let server = DownloadServer::start(metadata(id), StatusCode::OK, "abc", false).await;
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let before = server.api.file_requests.available_permits();
    let err = server
        .api
        .download_verified_file(
            id,
            Some(dir.path()),
            cancel,
            Arc::new(move |n, total| {
                assert_eq!((n, total), (0, Some(3)));
                trigger.cancel();
            }),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(err.code, "cancelled");
    assert_eq!(server.count(), 1);
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    assert_eq!(server.api.file_requests.available_permits(), before);
}
