//! Client contracts exercised through ephemeral HTTP endpoints and a private in-memory vault.
use super::*;
use crate::network::vault::MemoryVault;
use axum::{
    body::{Body, Bytes},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use std::sync::atomic::AtomicUsize;
use tokio::time::timeout;

async fn scenario<F, Fut>(routes: impl FnOnce(String) -> Router, check: F)
where
    F: FnOnce(ApiClient) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let endpoints = Endpoints::new(&format!("{base}/api/v1/"), true).unwrap();
    let client = ApiClient::new(endpoints, Arc::new(MemoryVault::default())).unwrap();
    let app = routes(base);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let outcome = timeout(Duration::from_secs(40), check(client)).await;
    server.abort();
    outcome.expect("loopback transfer did not finish");
}

const CONTENT: &str = "/api/v1/uploads/{id}/content";

#[tokio::test]
async fn rejected_download_refreshes_once_and_reports_only_successful_media_progress() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let routes = move |_| {
        Router::new()
            .route(
                CONTENT,
                get(move |headers: axum::http::HeaderMap| {
                    let first = observed.fetch_add(1, Ordering::SeqCst) == 0;
                    async move {
                        if first {
                            (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"error":{"code":"expired"}})),
                            )
                                .into_response()
                        } else if headers
                            .get("Authorization")
                            .is_some_and(|v| v == "Bearer renewed")
                        {
                            "cat".into_response()
                        } else {
                            StatusCode::FORBIDDEN.into_response()
                        }
                    }
                }),
            )
            .route(
                "/api/v1/auth/refresh",
                post(|| async {
                    Json(json!({"access_token":"renewed","expires_in":900,"session":{}}))
                }),
            )
    };
    scenario(routes, move |client| async move {
        let (sent, mut progress) = tokio::sync::mpsc::unbounded_channel();
        let data = client
            .download_with_progress(
                Uuid::new_v4(),
                3,
                CancellationToken::new(),
                Arc::new(move |bytes, total| {
                    sent.send((bytes, total)).unwrap();
                }),
            )
            .await
            .unwrap();
        assert_eq!(data, b"cat");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(progress.try_recv().unwrap(), (0, Some(3)));
        assert_eq!(progress.try_recv().unwrap(), (3, Some(3)));
        while let Ok(update) = progress.try_recv() {
            assert_eq!(update, (3, Some(3)));
        }
    })
    .await;
}

#[tokio::test]
async fn non_success_responses_do_not_report_file_progress_or_leak_error_bodies() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    scenario(
        move |_| {
            Router::new().route(
                CONTENT,
                get(move || {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async {
                        (
                            StatusCode::TOO_MANY_REQUESTS,
                            Json(
                                json!({"error":{"code":"throttled","message":"echoed private input",
            "details":{"retry_after_seconds":12}}}),
                            ),
                        )
                    }
                }),
            )
        },
        move |api| async move {
            let error = api
                .download_with_progress(
                    Uuid::new_v4(),
                    1,
                    CancellationToken::new(),
                    Arc::new(|_, _| panic!("error envelope must not count as file progress")),
                )
                .await
                .unwrap_err();
            assert_eq!(error.status, 429);
            assert_eq!(error.code, "throttled");
            assert_eq!(error.retry_after_seconds, Some(12));
            assert!(!error.message.contains("private input"));
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        },
    )
    .await;
}

#[tokio::test]
async fn advertised_and_streamed_oversize_responses_are_rejected_before_publication() {
    let requests = Arc::new(AtomicUsize::new(0));
    scenario(
        move |_| {
            Router::new().route(
                CONTENT,
                get(move || {
                    let index = requests.fetch_add(1, Ordering::SeqCst);
                    async move {
                        if index == 0 {
                            return "large".into_response();
                        }
                        let chunks = [
                            Ok::<_, std::io::Error>(Bytes::from_static(b"ab")),
                            Ok(Bytes::from_static(b"cd")),
                        ];
                        Body::from_stream(futures_util::stream::iter(chunks)).into_response()
                    }
                }),
            )
        },
        |api| async move {
            let id = Uuid::new_v4();
            let size = api
                .download_with_progress(
                    id,
                    3,
                    CancellationToken::new(),
                    Arc::new(|_, _| panic!("known oversize must fail immediately")),
                )
                .await
                .unwrap_err();
            assert_eq!(size.code, "size");
            let (sent, mut updates) = tokio::sync::mpsc::unbounded_channel();
            let streamed = api
                .download_with_progress(
                    id,
                    3,
                    CancellationToken::new(),
                    Arc::new(move |n, len| {
                        sent.send((n, len)).unwrap();
                    }),
                )
                .await
                .unwrap_err();
            assert_eq!(streamed.code, "size");
            assert_eq!(updates.try_recv().unwrap(), (0, None));
            while let Ok((reported, _)) = updates.try_recv() {
                assert!(reported <= 3);
            }
        },
    )
    .await;
}

#[tokio::test]
async fn cancelling_at_start_of_a_download_does_not_publish_body_or_prevent_retry() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    scenario(
        move |_| {
            Router::new().route(
                CONTENT,
                get(move || {
                    count.fetch_add(1, Ordering::SeqCst);
                    async { "cat" }
                }),
            )
        },
        move |api| async move {
            let cancelled = CancellationToken::new();
            cancelled.cancel();
            let id = Uuid::new_v4();
            let error = api
                .download_with_progress(
                    id,
                    3,
                    cancelled,
                    Arc::new(|_, _| panic!("cancelled before request")),
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "cancelled");
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            let cancel = CancellationToken::new();
            let stop = cancel.clone();
            let error = api
                .download_with_progress(
                    id,
                    3,
                    cancel,
                    Arc::new(move |n, len| {
                        assert_eq!((n, len), (0, Some(3)));
                        stop.cancel();
                    }),
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "cancelled");
            assert_eq!(api.download(id, 3).await.unwrap(), b"cat");
            assert_eq!(calls.load(Ordering::SeqCst), 2);
        },
    )
    .await;
}

#[tokio::test]
async fn stalled_body_expires_after_thirty_seconds_and_releases_the_single_download_slot() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let routes = move |_| {
        Router::new().route(
            CONTENT,
            get(move || {
                let first = count.fetch_add(1, Ordering::SeqCst) == 0;
                async move {
                    if first {
                        Body::from_stream(futures_util::stream::pending::<
                            Result<Bytes, std::io::Error>,
                        >())
                        .into_response()
                    } else {
                        "ok".into_response()
                    }
                }
            }),
        )
    };
    scenario(routes, move |mut api| async move {
        api.file_requests = Arc::new(Semaphore::new(1));
        let started = Arc::new(tokio::sync::Notify::new());
        let reached = started.clone();
        let id = Uuid::new_v4();
        {
            let download = api.download_with_progress(
                id,
                2,
                CancellationToken::new(),
                Arc::new(move |n, len| {
                    assert_eq!((n, len), (0, None));
                    reached.notify_one();
                }),
            );
            tokio::pin!(download);
            tokio::select! {
                _ = started.notified() => {},
                value = &mut download => panic!("early completion: {:?}", value.err()),
            }
            tokio::time::pause();
            let latest = tokio::time::Instant::now() + Duration::from_secs(31);
            tokio::time::advance(Duration::from_secs(29)).await;
            assert!(futures_util::poll!(&mut download).is_pending());
            // A paused runtime can advance to the next timer whenever all tasks are idle.
            // Bound that advance independently of the client's own body timeout.
            let result = tokio::time::timeout_at(latest, download).await;
            let completed = tokio::time::Instant::now();
            tokio::time::resume();
            let error = result
                .expect("stalled body exceeded 31 seconds")
                .unwrap_err();
            assert!(
                completed <= latest,
                "download finished after its upper bound"
            );
            assert_eq!(error.code, "network");
            assert!(error.message.contains("stopped making progress"));
        }
        assert_eq!(api.download(id, 2).await.unwrap(), b"ok");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    })
    .await;
}

async fn upload(
    api: &ApiClient,
    path: &std::path::Path,
    scope: Uuid,
    attempt: &mut UploadAttempt,
) -> Result<Uuid, ApiError> {
    api.resume_upload(
        UploadFile {
            path,
            content_type: "text/plain",
            purpose: "attachment",
            scope: Some(Scope::Conversation(scope)),
        },
        attempt,
        CancellationToken::new(),
        Arc::new(|_, _| {}),
    )
    .await
    .map(|row| row.id)
}

#[tokio::test]
async fn lost_prepare_is_not_replayed_or_rebound_to_changed_file_chat_or_session() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    scenario(
        move |_| {
            Router::new().route(
                "/api/v1/uploads/prepare",
                post(move || {
                    count.fetch_add(1, Ordering::SeqCst);
                    async { StatusCode::BAD_GATEWAY }
                }),
            )
        },
        move |api| async move {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("report.txt");
            std::fs::write(&path, b"cat").unwrap();
            let scope = Uuid::new_v4();
            let mut attempt = UploadAttempt::default();
            assert_eq!(
                upload(&api, &path, scope, &mut attempt)
                    .await
                    .unwrap_err()
                    .status,
                502
            );
            assert_eq!(
                upload(&api, &path, scope, &mut attempt)
                    .await
                    .unwrap_err()
                    .code,
                "upload_prepare_unconfirmed"
            );
            assert_eq!(
                upload(&api, &path, Uuid::new_v4(), &mut attempt)
                    .await
                    .unwrap_err()
                    .code,
                "upload_changed"
            );
            std::fs::write(&path, b"dog").unwrap();
            assert_eq!(
                upload(&api, &path, scope, &mut attempt)
                    .await
                    .unwrap_err()
                    .code,
                "upload_changed"
            );
            api.invalidate().await;
            assert_eq!(
                upload(&api, &path, scope, &mut attempt)
                    .await
                    .unwrap_err()
                    .code,
                "upload_session"
            );
            assert_eq!(calls.load(Ordering::SeqCst), 1);
        },
    )
    .await;
}

#[tokio::test]
async fn invalid_input_and_precancelled_transfers_never_reach_prepare() {
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    scenario(
        move |_| {
            Router::new().fallback(move || {
                count.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::BAD_REQUEST }
            })
        },
        move |api| async move {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("empty.png");
            std::fs::write(&path, b"").unwrap();
            let cancel = CancellationToken::new();
            cancel.cancel();
            for (file, token, expected) in [
                (dir.path(), CancellationToken::new(), "file"),
                (path.as_path(), CancellationToken::new(), "size"),
                (path.as_path(), cancel, "cancelled"),
            ] {
                let error = api
                    .upload_file(file, "image/png", "avatar", None, token)
                    .await
                    .err()
                    .unwrap();
                assert_eq!(error.code, expected);
            }
            assert_eq!(requests.load(Ordering::SeqCst), 0);
        },
    )
    .await;
}

#[tokio::test]
async fn unsupported_storage_method_cannot_send_the_file_or_mark_it_complete() {
    let uploads = Arc::new(AtomicUsize::new(0));
    let count = uploads.clone();
    let routes = move |base| {
        let prepare = post(move || {
            let url = format!("{base}/storage");
            async move {
                Json(json!({
                    "id": Uuid::new_v4(), "upload_url": url,
                    "upload_method": "PUT", "upload_fields": {}
                }))
            }
        });
        Router::new()
            .route("/api/v1/uploads/prepare", prepare)
            .fallback(move || {
                count.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::NO_CONTENT }
            })
    };
    scenario(routes, move |api| async move {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.txt");
        std::fs::write(&path, b"cat").unwrap();
        let error = upload(&api, &path, Uuid::new_v4(), &mut UploadAttempt::default())
            .await
            .unwrap_err();
        assert_eq!(error.code, "storage_origin");
        assert_eq!(uploads.load(Ordering::SeqCst), 0);
    })
    .await;
}

#[tokio::test]
async fn explicit_retry_after_storage_refusal_reuses_reservation_and_propagates_final_scan_failure()
{
    let id = Uuid::new_v4();
    let (steps, mut seen) = tokio::sync::mpsc::unbounded_channel();
    let (prepared, stored) = (steps.clone(), steps.clone());
    let attempts = Arc::new(AtomicUsize::new(0));
    let routes = move |base| {
        Router::new()
            .route(
                "/api/v1/uploads/prepare",
                post(move || {
                    prepared.send("prepare").unwrap();
                    let url = format!("{base}/storage");
                    async move {
                        Json(json!({"id":id,"upload_url":url,"upload_method":"POST",
                "upload_fields":{"key":"owned/report.txt"}}))
                    }
                }),
            )
            .route(
                "/storage",
                post(move |body: Bytes| {
                    let first = attempts.fetch_add(1, Ordering::SeqCst) == 0;
                    let fields = String::from_utf8(body.to_vec()).unwrap();
                    stored
                        .send(
                            if fields.contains("name=\"key\"")
                                && fields.contains("\r\n\r\nowned/report.txt\r\n")
                                && fields.contains("\r\n\r\ncat\r\n")
                            {
                                "storage"
                            } else {
                                "bad multipart"
                            },
                        )
                        .unwrap();
                    async move {
                        if first {
                            StatusCode::FORBIDDEN
                        } else {
                            StatusCode::NO_CONTENT
                        }
                    }
                }),
            )
            .route(
                &format!("/api/v1/uploads/{id}/complete"),
                post(move || {
                    steps.send("complete").unwrap();
                    async move { Json(json!({"id":id,"state":"rejected","filename":"report.txt"})) }
                }),
            )
    };
    scenario(routes, move |api| async move {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.txt");
        std::fs::write(&path, b"cat").unwrap();
        let mut attempt = UploadAttempt::default();
        let scope = Uuid::new_v4();
        assert_eq!(
            upload(&api, &path, scope, &mut attempt)
                .await
                .unwrap_err()
                .code,
            "upload"
        );
        assert_eq!(seen.try_recv().unwrap(), "prepare");
        assert_eq!(seen.try_recv().unwrap(), "storage");
        assert!(seen.try_recv().is_err());
        assert_eq!(
            upload(&api, &path, scope, &mut attempt)
                .await
                .unwrap_err()
                .code,
            "scan"
        );
        assert_eq!(seen.try_recv().unwrap(), "storage");
        assert_eq!(seen.try_recv().unwrap(), "complete");
        assert!(seen.try_recv().is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"cat");
    })
    .await;
}

fn saved_session(name: &str) -> String {
    let saved = SavedSession {
        cookies: HashMap::from([(
            name.to_owned(),
            format!("{name}=fixture; Path=/api/v1/auth; HttpOnly"),
        )]),
        expires: chrono::Utc::now() + chrono::Duration::hours(2),
    };
    serde_json::to_string(&saved).unwrap()
}

#[tokio::test]
async fn transient_restore_failure_can_recover_but_revocation_never_retries() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let count = attempts.clone();
    let user = Uuid::new_v4();
    scenario(
        move |_| {
            Router::new()
                .route(
                    "/api/v1/auth/refresh",
                    post(move |headers: axum::http::HeaderMap| {
                        let index = count.fetch_add(1, Ordering::SeqCst);
                        async move {
                            if !headers
                                .get("Cookie")
                                .is_some_and(|v| v == "orbitchat_refresh=fixture")
                            {
                                return StatusCode::FORBIDDEN.into_response();
                            }
                            match index {
                                0 => StatusCode::TOO_MANY_REQUESTS.into_response(),
                                1 => Json(json!({"access_token":"restored","session":{}}))
                                    .into_response(),
                                _ => StatusCode::UNAUTHORIZED.into_response(),
                            }
                        }
                    }),
                )
                .route(
                    "/api/v1/users/me",
                    get(move || async move {
                        Json(json!({"id":user,"username":"fixture","display_name":"Fixture"}))
                    }),
                )
        },
        move |api| async move {
            api.vault
                .write(&saved_session("orbitchat_refresh"))
                .unwrap();
            let recovered = api.restore_with_retry().await.unwrap().unwrap();
            assert_eq!(recovered.id, user);
            assert_eq!(attempts.load(Ordering::SeqCst), 2);
            assert!(api.restore_with_retry().await.unwrap().is_none());
            assert_eq!(attempts.load(Ordering::SeqCst), 3);
            assert!(api.vault.read().unwrap().is_none());
            assert_eq!(
                api.access_token().await.unwrap_err().code,
                "unauthenticated"
            );
        },
    )
    .await;
}

#[tokio::test]
async fn invalid_saved_json_is_removed_and_unexpected_cookie_names_are_never_transmitted() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    scenario(
        move |_| {
            Router::new().fallback(move || {
                count.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::FORBIDDEN }
            })
        },
        move |api| async move {
            api.vault.write("invalid json").unwrap();
            assert!(api.restore_with_retry().await.unwrap().is_none());
            assert!(api.vault.read().unwrap().is_none());
            assert!(api
                .persistence_error
                .lock()
                .await
                .as_deref()
                .is_some_and(|e| e.contains("invalid")));
            api.vault.write(&saved_session("unrecognized")).unwrap();
            let error = api.restore_with_retry().await.err().unwrap();
            assert_eq!(error.code, "storage");
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        },
    )
    .await;
}

#[tokio::test]
async fn retrying_protected_storage_persists_the_current_session_without_resubmitting_login() {
    #[derive(Default)]
    struct UnavailableVault {
        available: std::sync::atomic::AtomicBool,
        store: MemoryVault,
    }
    impl SecretStore for UnavailableVault {
        fn read(&self) -> Result<Option<String>, String> {
            self.store.read()
        }
        fn clear(&self) -> Result<(), String> {
            self.store.clear()
        }
        fn write(&self, data: &str) -> Result<(), String> {
            if !self.available.load(Ordering::Acquire) {
                return Err("storage locked".into());
            }
            self.store.write(data)
        }
    }
    let attempts = Arc::new(AtomicUsize::new(0));
    let login = attempts.clone();
    let expires = chrono::Utc::now() + chrono::Duration::hours(2);
    scenario(
        move |_| {
            let login = post(move || {
                login.fetch_add(1, Ordering::SeqCst);
                async move {
                    let cookie = "orbitchat_refresh=fixture; Path=/api/v1/auth; HttpOnly";
                    let grant =
                        json!({"access_token":"in-memory","session":{"expires_at":expires}});
                    ([(header::SET_COOKIE, cookie)], Json(grant))
                }
            });
            Router::new().route("/api/v1/auth/login", login).route(
                "/api/v1/users/me",
                get(|| async {
                    Json(json!({"id":Uuid::nil(),"username":"fixture","display_name":"Fixture"}))
                }),
            )
        },
        move |mut api| async move {
            let vault = Arc::new(UnavailableVault::default());
            api.vault = vault.clone();
            assert_eq!(
                api.retry_protected_storage().await.unwrap_err().code,
                "unauthenticated"
            );
            let user = api.authenticate("fixture", "example", None).await.unwrap();
            assert_eq!(user.display_name, "Fixture");
            assert_eq!(
                api.retry_protected_storage().await.unwrap_err().code,
                "storage"
            );
            assert!(vault.read().unwrap().is_none());
            vault.available.store(true, Ordering::Release);
            api.retry_protected_storage().await.unwrap();
            let saved: SavedSession =
                serde_json::from_str(&vault.read().unwrap().unwrap()).unwrap();
            assert!(saved.cookies.contains_key("orbitchat_refresh"));
            assert_eq!(saved.expires, expires);
            assert!(api.persistence_error.lock().await.is_none());
            assert_eq!(attempts.load(Ordering::SeqCst), 1);
        },
    )
    .await;
}

#[test]
fn registration_field_errors_use_fixed_guidance_without_reflecting_input() {
    for (code, details, expected) in [
        (
            "weak_password",
            json!({"reason":"password_contains_username"}),
            "must not contain your username",
        ),
        ("weak_password", json!({}), "at least 8 characters"),
        (
            "validation_failed",
            json!([{"location":["body","username"]}]),
            "underscores or dots",
        ),
        (
            "validation_failed",
            json!([{"location":["body","display_name"]}]),
            "display name",
        ),
        (
            "validation_failed",
            json!([{"location":["body","unknown"]}]),
            "Check your account details",
        ),
    ] {
        let body =
            json!({"error":{"code":code,"details":details,"message":"echoed private input"}});
        let error = response_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "auth/register",
            &serde_json::to_vec(&body).unwrap(),
        );
        assert!(
            error.message.contains(expected),
            "unexpected guidance for {code}"
        );
        assert!(!error.message.contains("private input"));
    }
}

#[test]
fn friend_request_error_fallbacks_preserve_actionable_status_without_showing_untrusted_server_text()
{
    for (status, code, hint) in [
        (404, "user_not_found", "no longer available"),
        (401, "unknown", "Sign in again"),
        (403, "unknown", "do not have permission"),
        (409, "unknown", "request changed"),
        (422, "unknown", "selected account"),
        (410, "unknown", "Refresh the request list"),
    ] {
        let body = json!({"error":{"code":code,"details":{"retry_after_seconds":21601},"message":"echoed private input"}});
        let error = response_error(
            StatusCode::from_u16(status).unwrap(),
            "friends/requests/contact/accept",
            &serde_json::to_vec(&body).unwrap(),
        );
        assert_eq!(error.status, status);
        assert_eq!(error.retry_after_seconds, None);
        assert!(
            error.message.contains(hint),
            "wrong guidance for status {status}"
        );
        assert!(!error.message.contains("private input"));
    }
}
