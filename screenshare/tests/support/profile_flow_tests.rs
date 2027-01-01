use super::*;
use axum::{
    routing::{get, patch, post},
    Json, Router,
};
use tokio::time::timeout;

struct Fixture {
    hub: Arc<Hub>,
    listener: std::net::TcpListener,
    _root: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let hub = tests::fixture_hub(root.path().into(), &format!("http://{address}/api/v1/"));
        Self {
            hub,
            listener,
            _root: root,
        }
    }

    fn run<F, Fut>(self, router: Router, check: F)
    where
        F: FnOnce(Arc<Hub>) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let runtime = self.hub.runtime.clone();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(self.listener).unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            timeout(Duration::from_secs(8), check(self.hub))
                .await
                .expect("profile operation stalled");
            server.abort();
        });
    }
}

async fn event(hub: &Hub) -> ChatEvent {
    loop {
        if let Some((_, event)) = hub.events.lock().unwrap().pop_front() {
            return event;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[test]
fn public_profile_uses_peer_identity_and_reports_the_original_contact_and_request() {
    let f = Fixture::new();
    let contact = Uuid::new_v4();
    let peer = Uuid::new_v4();
    f.hub.peers.lock().unwrap().insert(contact, peer);
    let route = format!("/api/v1/users/{peer}/profile");
    let app = Router::new().route(&route, get(move || async move {
        Json(json!({"id":peer, "username":"sam", "display_name":"Sam", "bio":null, "status_text":null}))
    }));
    f.run(app, move |hub| async move {
        hub.view_profile(&contact.to_string(), 71).unwrap();
        let ChatEvent::PublicProfile {
            contact: displayed,
            request,
            user,
            name,
            bio,
            status,
            style,
            primary,
            secondary,
            avatar,
            banner,
        } = event(&hub).await
        else {
            panic!("missing profile")
        };
        assert_eq!(displayed, contact.to_string());
        assert_eq!(request, 71);
        assert_eq!(user, "sam");
        assert_eq!(name, "Sam");
        assert!(bio.is_empty() && status.is_empty());
        assert_eq!(style, 0);
        assert_eq!(primary, "#3066b8");
        assert_eq!(secondary, "#532bd4");
        assert!(avatar.is_none() && banner.is_none());
    });
}

fn image_bytes(color: [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(8, 8, image::Rgb(color));
    let mut buffer = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

fn serve_image(app: Router, id: Uuid, bytes: Vec<u8>, corrupt: bool) -> Router {
    use sha2::{Digest, Sha256};
    let checksum = if corrupt {
        "0".repeat(64)
    } else {
        format!("{:x}", Sha256::digest(&bytes))
    };
    let metadata = json!({"id":id, "state":"ready", "filename":"profile.png",
        "actual_size": bytes.len(), "checksum_sha256":checksum});
    app.route(
        &format!("/api/v1/uploads/{id}"),
        get(move || {
            let metadata = metadata.clone();
            async move { Json(metadata) }
        }),
    )
    .route(
        &format!("/api/v1/uploads/{id}/content"),
        get(move || {
            let bytes = bytes.clone();
            async move { bytes }
        }),
    )
}

fn profile_route(peer: Uuid, avatar: Uuid, banner: Option<Uuid>) -> Router {
    Router::new().route(&format!("/api/v1/users/{peer}/profile"), get(move || async move {
        Json(json!({"id":peer, "username":"sam", "display_name":"Sam", "bio":"Hello",
            "status_text":"online", "pill_style":2, "accent_color":"#001122",
            "pill_secondary_color":"#abcdef", "avatar_storage_id":avatar, "banner_storage_id":banner}))
    }))
}

#[test]
fn public_images_are_verified_scoped_to_the_owner_and_released_at_logout() {
    let f = Fixture::new();
    let (contact, peer) = (Uuid::new_v4(), Uuid::new_v4());
    let (avatar, banner) = (Uuid::new_v4(), Uuid::new_v4());
    f.hub.peers.lock().unwrap().insert(contact, peer);
    let app = profile_route(peer, avatar, Some(banner));
    let app = serve_image(app, avatar, image_bytes([123, 94, 60]), false);
    let app = serve_image(app, banner, image_bytes([22, 18, 211]), false);
    f.run(app, move |hub| async move {
        hub.view_profile(&contact.to_string(), 5).unwrap();
        let ChatEvent::PublicProfile {
            avatar: Some(photo),
            banner: Some(cover),
            bio,
            status,
            style,
            primary,
            secondary,
            ..
        } = event(&hub).await
        else {
            panic!("missing profile images")
        };
        assert_eq!(bio, "Hello");
        assert_eq!(status, "online");
        assert_eq!(style, 2);
        assert_eq!(primary, "#001122");
        assert_eq!(secondary, "#abcdef");
        let account = hub
            .profile
            .join("cache")
            .join(Uuid::nil().to_string())
            .join("profiles");
        assert!(photo.starts_with(&account) && cover.starts_with(&account));
        assert_eq!(std::fs::read(&photo).unwrap(), image_bytes([123, 94, 60]));
        assert_eq!(std::fs::read(&cover).unwrap(), image_bytes([22, 18, 211]));
        hub.clear_local();
        assert!(!photo.exists() && !cover.exists());
    });
}

#[test]
fn corrupted_profile_download_reports_the_original_request_and_leaves_no_partial_file() {
    let f = Fixture::new();
    let (contact, peer, avatar) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    f.hub.peers.lock().unwrap().insert(contact, peer);
    let app = serve_image(
        profile_route(peer, avatar, None),
        avatar,
        image_bytes([1, 2, 3]),
        true,
    );
    f.run(app, move |hub| async move {
        hub.view_profile(&contact.to_string(), 41).unwrap();
        let ChatEvent::PublicProfileFailed {
            contact: displayed,
            request,
            error,
        } = event(&hub).await
        else {
            panic!("corrupt avatar must not become visible")
        };
        assert_eq!(displayed, contact.to_string());
        assert_eq!(request, 41);
        assert!(error.contains("checksum"), "{error}");
        let cache = hub
            .profile
            .join("cache")
            .join(Uuid::nil().to_string())
            .join("profiles");
        // A pending Tokio write may hold the temporary file open briefly on Windows.
        timeout(Duration::from_secs(2), async {
            while std::fs::read_dir(&cache).unwrap().next().is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("failed download left a partial file in the profile cache");
    });
}

#[test]
fn blocked_cache_directory_reports_error_and_allows_a_second_profile_read() {
    let f = Fixture::new();
    let (contact, peer) = (Uuid::new_v4(), Uuid::new_v4());
    f.hub.peers.lock().unwrap().insert(contact, peer);
    let app = Router::new().route(
        &format!("/api/v1/users/{peer}/profile"),
        get(
            move || async move { Json(json!({"id":peer, "username":"sam", "display_name":"Sam"})) },
        ),
    );
    f.run(app, move |hub| async move {
        let cache = hub.profile.join("cache");
        std::fs::write(&cache, b"preserve").unwrap();
        hub.view_profile(&contact.to_string(), 1).unwrap();
        let ChatEvent::PublicProfileFailed {
            request: 1, error, ..
        } = event(&hub).await
        else {
            panic!("expected cache failure")
        };
        assert_eq!(error, "Could not prepare private profile cache.");
        assert_eq!(std::fs::read(&cache).unwrap(), b"preserve");
        std::fs::remove_file(cache).unwrap();
        hub.view_profile(&contact.to_string(), 2).unwrap();
        assert!(matches!(
            event(&hub).await,
            ChatEvent::PublicProfile { request: 2, .. }
        ));
    });
}

#[test]
fn malformed_contact_and_signed_out_requests_do_not_start_file_work() {
    let f = Fixture::new();
    let contact = Uuid::new_v4();
    assert_eq!(
        f.hub.view_profile("not-a-contact", 1).unwrap_err(),
        "Choose a connected contact."
    );
    assert_eq!(
        f.hub.view_profile(&contact.to_string(), 1).unwrap_err(),
        "Contact is no longer available."
    );
    f.hub.clear_local();
    f.hub.peers.lock().unwrap().insert(contact, Uuid::new_v4());
    assert_eq!(
        f.hub.view_profile(&contact.to_string(), 1).unwrap_err(),
        "Sign in to view profiles."
    );
    assert_eq!(
        f.hub
            .share_profile_image(f.hub.profile.join("profile.png"), false)
            .unwrap_err(),
        "Sign in before sharing a profile image."
    );
    assert!(!f.hub.pending_work());
    assert!(!f.hub.profile.join("cache").exists());
}

#[test]
fn malformed_image_reports_failure_and_followup_removal_clears_the_remote_avatar() {
    let f = Fixture::new();
    let patch_seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = patch_seen.clone();
    let app = Router::new().route(
        "/api/v1/users/me",
        patch(move |Json(body): Json<Value>| {
            recorded.lock().unwrap().push(body);
            async move {
                Json(json!({"id":Uuid::nil(),"username":"sam","display_name":"Sam","pill_style":1}))
            }
        }),
    );
    f.run(app, move |hub| async move {
        let photo = hub.profile.join("damaged.png");
        std::fs::write(&photo, b"not a PNG").unwrap();
        hub.share_profile_image(photo.clone(), false).unwrap();
        let ChatEvent::ProfileImageShared(Err(error)) = event(&hub).await else {
            panic!("expected invalid image error")
        };
        assert!(error.contains("profile image"), "{error}");
        assert_eq!(std::fs::read(&photo).unwrap(), b"not a PNG");
        assert!(patch_seen.lock().unwrap().is_empty());
        hub.change_profile_image(None, false).unwrap();
        assert!(matches!(
            event(&hub).await,
            ChatEvent::ProfileImageShared(Ok(()))
        ));
        assert_eq!(
            *patch_seen.lock().unwrap(),
            vec![json!({"avatar_upload_id":null})]
        );
        assert_eq!(hub.current_user().unwrap().display_name, "Sam");
        assert!(matches!(
            event(&hub).await,
            ChatEvent::OwnProfileImages {
                avatar: None,
                banner: None,
                clear_missing: true,
                image_intents: [2, 0]
            }
        ));
    });
}

#[test]
fn replacing_a_queued_removal_writes_only_the_most_recent_image_intent() {
    let f = Fixture::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = seen.clone();
    let app = Router::new().route(
        "/api/v1/users/me",
        patch(move |Json(body): Json<Value>| {
            recorded.lock().unwrap().push(body);
            async move { Json(json!({"id":Uuid::nil(),"username":"sam","display_name":"Sam"})) }
        }),
    );
    f.run(app, move |hub| async move {
        // Each task must pass its early cancellation check while the write gate is held.
        let writing = hub.profile_image_write.lock().await;
        hub.change_profile_image(None, true).unwrap();
        hub.profile_write_ready.notified().await;
        hub.change_profile_image(None, true).unwrap();
        hub.profile_write_ready.notified().await;
        assert!(hub.pending_work());
        drop(writing);
        while hub.pending_work() {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            *seen.lock().unwrap(),
            vec![json!({"banner_upload_id":null})]
        );
        let mut adapter = ChatAdapter::new(hub);
        assert!(matches!(
            adapter.poll_events().as_slice(),
            [ChatEvent::ProfileImageShared(Ok(()))]
        ));
    });
}

#[test]
fn session_invalidation_prevents_a_waiting_patch_from_reaching_the_server() {
    let f = Fixture::new();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let app = Router::new().route(
        "/api/v1/users/me",
        patch(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Json(json!({"id":Uuid::nil(),"username":"old","display_name":"Old"})) }
        }),
    );
    f.run(app, move |hub| async move {
        let writing = hub.profile_image_write.lock().await;
        hub.change_profile_image(None, false).unwrap();
        hub.api.invalidate().await;
        drop(writing);
        while hub.pending_work() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(count.load(Ordering::SeqCst), 0);
        assert!(!hub.session_alive());
        assert!(hub.events.lock().unwrap().is_empty());
    });
}

#[test]
fn banner_upload_is_resized_verified_then_published_and_reloaded_into_private_cache() {
    use axum::body::Bytes;
    use sha2::{Digest, Sha256};

    let f = Fixture::new();
    let id = Uuid::new_v4();
    let address = f.listener.local_addr().unwrap();
    let (prepare_tx, mut prepare_rx) = tokio::sync::mpsc::unbounded_channel();
    let (storage_tx, mut storage_rx) = tokio::sync::mpsc::unbounded_channel();
    let (patch_tx, mut patch_rx) = tokio::sync::mpsc::unbounded_channel();
    let app =
        Router::new()
            .route(
                "/api/v1/uploads/prepare",
                post(move |Json(body): Json<Value>| {
                    prepare_tx.send(body).unwrap();
                    async move {
                        Json(json!({"id":id, "upload_method":"POST",
                "upload_url":format!("http://{address}/storage"),"upload_fields":{}}))
                    }
                }),
            )
            .route(
                "/storage",
                post(move |body: Bytes| {
                    storage_tx.send(body).unwrap();
                    async { "stored" }
                }),
            )
            .route(
                &format!("/api/v1/uploads/{id}/complete"),
                post(move || async move {
                    Json(json!({"id":id,"state":"ready","filename":"banner.png"}))
                }),
            )
            .route(
                "/api/v1/users/me",
                patch(move |Json(body): Json<Value>| {
                    patch_tx.send(body).unwrap();
                    async move {
                        Json(
                            json!({"id":Uuid::nil(), "username":"sam", "display_name":"Sam",
                "banner_storage_id":id, "pill_style":2}),
                        )
                    }
                }),
            );
    let app = serve_image(app, id, image_bytes([32, 23, 54]), false);
    f.run(app, move |hub| async move {
        let photo = hub.profile.join("selected.png");
        let original = image_bytes([32, 23, 54]);
        std::fs::write(&photo, &original).unwrap();
        hub.share_profile_image(photo.clone(), true).unwrap();
        let ChatEvent::ProfileImageShared(result) = event(&hub).await else {
            panic!("missing upload result")
        };
        result.unwrap();
        let prepared = prepare_rx.try_recv().unwrap();
        assert_eq!(prepared["purpose"], "avatar");
        assert_eq!(prepared["content_type"], "image/png");
        assert!(prepared.get("conversation_id").is_none());
        let body = storage_rx.try_recv().unwrap();
        let start = body
            .windows(8)
            .position(|bytes| bytes == b"\x89PNG\r\n\x1a\n")
            .unwrap();
        let size = prepared["size"].as_u64().unwrap() as usize;
        let png = &body[start..start + size];
        assert_eq!(
            prepared["checksum_sha256"],
            format!("{:x}", Sha256::digest(png))
        );
        let image = image::load_from_memory(png).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (1280, 320));
        assert_eq!(image.get_pixel(640, 160).0, [32, 23, 54]);
        assert_eq!(patch_rx.try_recv().unwrap(), json!({"banner_upload_id":id}));
        assert_eq!(hub.current_user().unwrap().banner_storage_id, Some(id));
        let ChatEvent::OwnProfileImages {
            avatar: None,
            banner: Some(cached),
            clear_missing: true,
            image_intents: [0, 1],
        } = event(&hub).await
        else {
            panic!("missing refreshed banner")
        };
        assert_eq!(std::fs::read(&cached).unwrap(), original);
        hub.clear_local();
        assert!(!cached.exists());
        assert_eq!(std::fs::read(&photo).unwrap(), original);
    });
}

#[test]
fn login_denial_clears_the_previous_accounts_profile_without_echoing_server_details() {
    let f = Fixture::new();
    let app = Router::new().route(
        "/api/v1/auth/login",
        post(|| async {
            (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({"error":{"code":"invalid_credentials","message":"internal detail"}})),
            )
        }),
    );
    f.run(app, |hub| async move {
        let adapter = AuthAdapter(hub.clone());
        assert_eq!(adapter.current_name().as_deref(), Some("Fixture"));
        let error = tokio::task::spawn_blocking(move || adapter.login("example.user", "test only"))
            .await
            .unwrap()
            .unwrap_err();
        assert!(
            error.contains("username or password is incorrect"),
            "{error}"
        );
        assert!(!error.contains("internal detail"));
        assert!(!hub.session_alive());
        assert!(hub.current_user().is_none());
    });
}

#[test]
fn registration_uses_a_temporary_session_then_revokes_it_and_returns_to_login() {
    let f = Fixture::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (user_tx, logout_tx) = (tx.clone(), tx.clone());
    let app = Router::new()
        .route(
            "/api/v1/auth/register",
            post(move |Json(body): Json<Value>| {
                tx.send(("register", body["display_name"].clone())).unwrap();
                async {
                    Json(json!({"access_token":"local-fixture","expires_in":900,"session":{}}))
                }
            }),
        )
        .route(
            "/api/v1/users/me",
            get(move || {
                user_tx.send(("profile", Value::Null)).unwrap();
                async { Json(json!({"id":Uuid::nil(),"username":"sam","display_name":"Sam"})) }
            }),
        )
        .route(
            "/api/v1/auth/logout",
            post(move || {
                logout_tx.send(("logout", Value::Null)).unwrap();
                async { axum::http::StatusCode::NO_CONTENT }
            }),
        );
    f.run(app, move |hub| async move {
        let adapter = AuthAdapter(hub.clone());
        tokio::task::spawn_blocking(move || adapter.register("sam", "example-123!"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx.try_recv().unwrap(), ("register", json!("sam")));
        assert_eq!(rx.try_recv().unwrap().0, "profile");
        assert_eq!(rx.try_recv().unwrap().0, "logout");
        assert!(hub.current_user().is_none());
        assert!(!hub.session_alive());
    });
}

#[test]
fn empty_vault_and_disabled_remember_setting_do_not_restore_a_stale_account() {
    let f = Fixture::new();
    let adapter = AuthAdapter(f.hub.clone());
    assert!(adapter.restore_without_marker());
    adapter.set_remember(false);
    assert_eq!(adapter.remembered_session("old").unwrap(), None);
    assert!(!adapter
        .restore_on_startup("old", Some("flint-session-v1"))
        .unwrap());
    assert!(adapter.current_name().is_none());
    adapter.set_remember(true);
    assert_eq!(
        adapter.remembered_session("new").unwrap().as_deref(),
        Some("flint-session-v1")
    );
}

#[test]
fn unavailable_vault_surfaces_the_restore_error_without_clearing_session_data() {
    struct LockedVault;
    impl SecretStore for LockedVault {
        fn read(&self) -> Result<Option<String>, String> {
            Err("vault unavailable".to_string())
        }
        fn write(&self, _: &str) -> Result<(), String> {
            panic!("must not overwrite protected data")
        }
        fn clear(&self) -> Result<(), String> {
            panic!("must not discard unreadable data")
        }
    }
    let root = tempfile::tempdir().unwrap();
    let hub = Hub::with_vault(
        root.path().to_path_buf(),
        Endpoints::new("http://127.0.0.1:1/api/v1/", true).unwrap(),
        Some(Arc::new(LockedVault)),
    )
    .unwrap();
    let adapter = AuthAdapter(hub);
    assert_eq!(
        adapter.restore_on_startup("sam", None).unwrap_err(),
        "vault unavailable"
    );
    assert_eq!(
        adapter.remembered_session("sam").unwrap_err(),
        "vault unavailable"
    );
    assert!(adapter.current_name().is_none());
}

#[test]
fn profile_edit_keeps_the_previous_user_on_denial_then_commits_the_server_snapshot_on_retry() {
    use axum::http::StatusCode;
    let f = Fixture::new();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let app = Router::new().route("/api/v1/users/me",patch(move |Json(body):Json<Value>| {
        let n=calls.fetch_add(1,Ordering::SeqCst);
        async move {
            if n==0 {
                (StatusCode::FORBIDDEN,Json(json!({"error":{"code":"denied","message":"restricted"}})))
            } else {
                (StatusCode::OK, Json(json!({"id":Uuid::nil(),"username":"sam","display_name":"Sam Smith","status_text":body["status_text"]})))
            }
        }
    }));
    f.run(app, move |hub| async move {
        let change =
            || Command::Profile(json!({"status_text":"online","display_name":"sam smith"}));
        let epoch = hub.api.epoch();
        assert!(hub.execute(epoch, change()).await.is_err());
        assert_eq!(hub.current_user().unwrap().display_name, "Fixture");
        hub.execute(epoch, change()).await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        let user = hub.current_user().unwrap();
        assert_eq!(user.display_name, "Sam Smith");
        assert_eq!(user.status_text.as_deref(), Some("online"));
    });
}
