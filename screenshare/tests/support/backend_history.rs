//! Real ChatAdapter requests, with an in-process server controlling when each response arrives.
use super::tests::{fixture_hub, fixture_message};
use super::*;
use crate::chat::browse::{Kind, Query, SearchPage, MAX_PREVIEW_BYTES};
use axum::{http::Uri, routing::get, Json, Router};
use std::sync::mpsc::{self, RecvTimeoutError};
use tokio::sync::oneshot;

const WAIT: Duration = Duration::from_secs(5);

struct Loopback {
    adapter: ChatAdapter,
    requests: mpsc::Receiver<(Uri, oneshot::Sender<Value>)>,
    server: tokio::task::JoinHandle<()>,
    _profile: tempfile::TempDir,
}

impl Loopback {
    fn new() -> Self {
        let profile = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/api/v1/", listener.local_addr().unwrap());
        let hub = fixture_hub(profile.path().into(), &url);
        let (send, requests) = mpsc::channel();
        let router = Router::new().fallback(get(move |uri: Uri| async move {
            let (response, receive) = oneshot::channel();
            send.send((uri, response)).unwrap();
            Json(receive.await.unwrap_or(Value::Null))
        }));
        let server = hub.runtime.spawn(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, router).await.unwrap();
        });
        Self {
            adapter: ChatAdapter::new(hub),
            requests,
            server,
            _profile: profile,
        }
    }

    fn request(&self, path: &str) -> (Uri, oneshot::Sender<Value>) {
        let (uri, send) = self.requests.recv_timeout(WAIT).unwrap();
        assert_eq!(uri.path(), format!("/api/v1/{path}"));
        (uri, send)
    }

    fn search(&self, query: Query, response: Value) -> (Uri, SearchPage) {
        let page = self.adapter.search_chat(query).unwrap();
        let (uri, send) = self.request("messages/search");
        send.send(response).unwrap();
        (uri, page.recv_timeout(WAIT).unwrap())
    }

    fn cursor(&self, scope: Uuid, value: &str) {
        self.adapter.hub.history.lock().unwrap().insert(
            scope,
            HistoryCursor {
                next: Some(value.to_owned()),
                inflight: false,
            },
        );
    }

    fn history_response(&self, scope: Uuid, page: Value) -> Uri {
        let (uri, send) = self.request(&format!("direct-conversations/{scope}/messages"));
        send.send(page).unwrap();
        let hub = &self.adapter.hub;
        hub.runtime.block_on(async {
            tokio::time::timeout(WAIT, async {
                while hub.history.lock().unwrap()[&scope].inflight
                    || hub.events.lock().unwrap().is_empty()
                {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("history response did not settle");
        });
        uri
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn query(scope: Uuid, kind: Kind) -> Query {
    Query {
        conversation: scope.to_string(),
        text: String::new(),
        cursor: None,
        kind,
    }
}

fn hit(scope: Uuid, id: Uuid, excerpt: &str) -> Value {
    json!({"message_id":id, "direct_conversation_id":scope, "created_at":"2026-10-10T12:00:00Z", "excerpt":excerpt})
}

#[test]
fn search_encodes_filters_and_drops_other_conversations_and_repeated_cursor() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let id = Uuid::new_v4();
    let mut search = query(scope, Kind::Search);
    search.text = "café + &cursor=bad".into();
    search.cursor = Some("a+/= &b".into());
    let mut result = hit(scope, id, "found");
    result["author"] = json!({"id":Uuid::nil(),"username":"sam","display_name":"Sam"});
    let (uri, page) = fixture.search(
        search,
        json!({
            "items":[hit(Uuid::new_v4(), Uuid::new_v4(), "foreign"), result],
            "next_cursor":"a+/= &b"
        }),
    );
    let params: Vec<_> = url::form_urlencoded::parse(uri.query().unwrap().as_bytes())
        .into_owned()
        .collect();
    assert_eq!(
        params,
        vec![
            ("conversation_id".to_string(), scope.to_string()),
            ("q".into(), "café + &cursor=bad".into()),
            ("cursor".into(), "a+/= &b".into()),
        ]
    );
    let (hits, next) = page.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, id.to_string());
    assert_eq!(hits[0].conversation, scope.to_string());
    assert_eq!(hits[0].title, "found");
    assert!(hits[0].detail.starts_with("Sam · "));
    assert_eq!(next, None);
}

#[test]
fn media_results_preserve_attachment_positions_and_use_detected_type_before_extension() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let mut result = hit(scope, Uuid::new_v4(), "caption");
    result["attachment_summaries"] = json!([
        {"filename":"intro.pdf","kind":"file"}, {"filename":"poster.PNG","kind":"file"},
        {"filename":"movie.bin","kind":"video"}, {"filename":"song.opus"},
    ]);
    let (uri, page) = fixture.search(
        query(scope, Kind::Media),
        json!({"items":[result],"next_cursor":"more"}),
    );
    assert_eq!(
        uri.query().unwrap(),
        format!("conversation_id={scope}&has_attachments=true")
    );
    let (hits, next) = page.unwrap();
    assert_eq!(next.as_deref(), Some("more"));
    let media: Vec<_> = hits
        .into_iter()
        .map(|h| (h.title, h.media.unwrap()))
        .collect();
    assert_eq!(
        media,
        vec![
            ("poster.PNG".into(), (1, "image".into())),
            ("movie.bin".into(), (2, "video".into())),
            ("song.opus".into(), (3, "audio".into())),
        ]
    );
}

#[test]
fn files_show_names_or_count_and_links_reject_deceptive_destinations() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let mut named = hit(scope, Uuid::new_v4(), "caption");
    named["attachment_summaries"] = json!([{"filename":"a.txt"},{"filename":"b.zip"}]);
    let mut unnamed = hit(scope, Uuid::new_v4(), "");
    unnamed["attachment_count"] = json!(3);
    let (_, page) = fixture.search(query(scope, Kind::Files), json!({"items":[named, unnamed]}));
    let (hits, _) = page.unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "a.txt, b.zip");
    assert_eq!(hits[1].title, "3 attachments");
    assert!(hits[1].detail.starts_with("Unknown sender · "));

    let (_, page) = fixture.search(
        query(scope, Kind::Links),
        json!({"items":[
            hit(scope, Uuid::new_v4(), "file:///local https://alias@example.test"),
            hit(scope, Uuid::new_v4(), "See (https://a.test/p). http://b.test!")
        ]}),
    );
    let (hits, _) = page.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "https://a.test/p, http://b.test");
    assert!(hits[0].media.is_none());
}

#[test]
fn malformed_search_results_do_not_leak_query_or_server_echo() {
    let fixture = Loopback::new();
    let mut search = query(Uuid::new_v4(), Kind::Search);
    search.conversation = "not-a-conversation".into();
    assert!(fixture.adapter.search_chat(search.clone()).is_err());
    search.conversation = Uuid::new_v4().to_string();
    search.text = "private-query".into();
    let (_, page) = fixture.search(search, json!({"items":[{"message_id":"server-echo"}]}));
    let error = page.unwrap_err();
    assert!(!error.is_empty());
    assert!(!error.contains("private-query") && !error.contains("server-echo"));
}

#[test]
fn signout_drops_pending_search_without_delivering_previous_account_hits() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let page = fixture
        .adapter
        .search_chat(query(scope, Kind::Search))
        .unwrap();
    let (_, response) = fixture.request("messages/search");
    let hub = &fixture.adapter.hub;
    hub.runtime.block_on(hub.api.invalidate());
    let _ = response.send(json!({"items":[hit(scope, Uuid::new_v4(), "previous")]}));
    assert!(matches!(
        page.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn older_history_preserves_edits_and_tombstones_and_stops_at_repeated_cursor() {
    let mut fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let chat = scope.to_string();
    let edited = Uuid::new_v4();
    let removed = Uuid::new_v4();
    let original = fixture_message(scope, Uuid::new_v4(), "first");
    fixture.cursor(scope, "a+/= &b");
    let adapter = &mut fixture.adapter;
    assert!(adapter.has_older(&chat));
    adapter.load_older(&chat).unwrap();
    // An overlapping page request must not race the outstanding fetch.
    adapter.load_older(&chat).unwrap();
    adapter
        .hub
        .upsert_message(0, fixture_message(scope, edited, "latest edit"))
        .unwrap();
    adapter.hub.delete_message(0, removed, Some(scope)).unwrap();
    let uri = fixture.history_response(
        scope,
        json!({"items":[
        fixture_message(scope, removed, "deleted"),
        fixture_message(scope, edited, "old edit"),
        original
    ], "next_cursor":"a+/= &b"}),
    );
    assert_eq!(uri.query().unwrap(), "limit=100&cursor=a%2B%2F%3D%20%26b");
    let adapter = &mut fixture.adapter;
    for event in adapter.poll_events() {
        assert!(!matches!(event, ChatEvent::Failure(_)));
        adapter.apply_event(event).unwrap();
    }
    let rows = adapter.messages(&chat);
    assert_eq!(
        rows.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
        ["first", "latest edit"]
    );
    assert!(!adapter.has_older(&chat));
    assert!(fixture.requests.try_recv().is_err());
}

#[test]
fn wrong_scope_fails_history_and_next_request_reuses_original_cursor() {
    let mut fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let chat = scope.to_string();
    let other = Uuid::new_v4();
    fixture.cursor(scope, "initial");
    assert!(fixture.adapter.load_older("invalid").is_err());
    fixture.adapter.load_older(&chat).unwrap();
    let invalid = fixture.history_response(
        scope,
        json!({"items":[
        fixture_message(other, Uuid::new_v4(), "other chat")
    ],"next_cursor":"unexpected"}),
    );
    let events = fixture.adapter.poll_events();
    assert!(
        matches!(events.as_slice(), [ChatEvent::Failure(reason)] if reason == "History scope changed.")
    );
    assert!(fixture.adapter.messages(&chat).is_empty());
    assert!(fixture.adapter.messages(&other.to_string()).is_empty());
    assert!(fixture.adapter.has_older(&chat));

    fixture.adapter.load_older(&chat).unwrap();
    let valid = fixture.history_response(
        scope,
        json!({"items":[
            fixture_message(scope, Uuid::new_v4(), "correct")
        ]}),
    );
    assert_eq!(valid, invalid);
    for event in fixture.adapter.poll_events() {
        fixture.adapter.apply_event(event).unwrap();
    }
    assert_eq!(fixture.adapter.messages(&chat)[0].body, "correct");
    assert!(!fixture.adapter.has_older(&chat));
}

#[test]
fn history_keys_and_reaction_ownership_are_scoped_to_the_loaded_chat() {
    let mut fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let chat = scope.to_string();
    let other = Uuid::new_v4().to_string();
    let remote = Uuid::new_v4();
    let reply = Uuid::new_v4();
    let mut item = fixture_message(scope, remote, "reply");
    item.reply_to_id = Some(reply);
    item.reactions = vec![
        json!({"emoji":"👍","user_id":Uuid::new_v4()}),
        json!({"emoji":"👍","user_id":Uuid::nil()}),
        json!({"emoji":"✨","user_id":Uuid::new_v4()}),
        json!({"user_id":Uuid::nil()}),
    ];
    let adapter = &mut fixture.adapter;
    adapter.hub.upsert_message(0, item).unwrap();
    for event in adapter.poll_events() {
        adapter.apply_event(event).unwrap();
    }
    let ui = adapter.messages(&chat)[0].id;
    let key = remote.to_string();
    assert_eq!(adapter.message_key(&chat, ui), Some(key.clone()));
    assert_eq!(adapter.resolve_message_key(&chat, &key), Some(ui));
    assert_eq!(adapter.reply_key(&chat, ui), Some(reply.to_string()));
    let groups = adapter.reactions(&chat, ui);
    assert_eq!(groups.len(), 2);
    assert!(groups
        .iter()
        .any(|g| g.emoji == "👍" && g.count == 2 && g.own));
    assert!(groups
        .iter()
        .any(|g| g.emoji == "✨" && g.count == 1 && !g.own));
    for invalid in [other.as_str(), "invalid"] {
        assert!(adapter.reactions(invalid, ui).is_empty());
        assert_eq!(adapter.message_key(invalid, ui), None);
        assert_eq!(adapter.resolve_message_key(invalid, &key), None);
        assert_eq!(adapter.reply_key(invalid, ui), None);
        assert!(adapter.toggle_reaction(invalid, ui, "👍").is_err());
        assert!(adapter
            .send_many_reply(invalid, "quote", vec![], Some(ui))
            .is_err());
    }
    assert_eq!(
        adapter.toggle_reaction(&chat, ui, "unknown").unwrap_err(),
        "Unsupported reaction emoji."
    );
    adapter.hub.delete_message(0, remote, Some(scope)).unwrap();
    assert!(adapter.reactions(&chat, ui).is_empty());
    assert!(adapter
        .send_many_reply(&chat, "quote", vec![], Some(ui))
        .unwrap_err()
        .contains("no longer available"));
}

#[test]
fn cached_preview_decodes_only_the_requested_valid_attachment() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let chat = scope.to_string();
    let remote = Uuid::new_v4();
    let key = remote.to_string();
    let upload = Uuid::new_v4();
    let mut message = fixture_message(scope, remote, "");
    let image = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    let pixels = image::RgbaImage::from_pixel(32, 32, image::Rgba([4, 17, 222, 255]));
    pixels.save(image.path()).unwrap();
    let attachment = models::Attachment {
        id: Uuid::new_v4(),
        upload_id: upload,
        filename: "local.png".into(),
        content_type: "image/png".into(),
        size: image.path().metadata().unwrap().len(),
        scan_status: "clean".into(),
        voice: None,
    };
    message.attachments.push(attachment.clone());
    message.attachments.push(models::Attachment {
        size: MAX_PREVIEW_BYTES + 1,
        ..attachment
    });
    let adapter = &fixture.adapter;
    adapter.hub.files.lock().unwrap().insert(upload, image);
    adapter.hub.upsert_message(0, message).unwrap();
    let preview = |conversation: &str, index| {
        adapter
            .browse_preview(conversation, &key, index, "image", CancellationToken::new())
            .unwrap()
            .recv_timeout(WAIT)
            .unwrap()
    };
    let frame = preview(&chat, 0).expect("decoded PNG");
    assert_eq!(&frame.as_bytes()[..4], &[4, 17, 222, 255]);
    assert!(preview(&chat, 1).is_none());
    assert!(preview(&chat, 2).is_none());
    assert!(preview(&Uuid::new_v4().to_string(), 0).is_none());
    assert!(fixture.requests.try_recv().is_err());
}

#[test]
fn preview_rejects_mismatched_response_and_drops_cancelled_download() {
    let fixture = Loopback::new();
    let scope = Uuid::new_v4();
    let id = Uuid::new_v4();
    let path = format!("messages/{id}");
    let preview = |cancel| {
        fixture
            .adapter
            .browse_preview(&scope.to_string(), &id.to_string(), 0, "image", cancel)
            .unwrap()
    };
    let received = preview(CancellationToken::new());
    let (_, reply) = fixture.request(&path);
    let mut wrong = fixture_message(scope, Uuid::new_v4(), "wrong id");
    wrong.attachments.push(models::Attachment {
        id: Uuid::new_v4(),
        upload_id: Uuid::new_v4(),
        filename: "photo.png".into(),
        content_type: "image/png".into(),
        size: 128,
        scan_status: "clean".into(),
        voice: None,
    });
    reply.send(json!(wrong)).unwrap();
    assert!(received.recv_timeout(WAIT).unwrap().is_none());

    let cancel = CancellationToken::new();
    let cancelled = preview(cancel.clone());
    let (_, _pending) = fixture.request(&path);
    cancel.cancel();
    assert!(matches!(
        cancelled.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    ));
    assert!(fixture.requests.try_recv().is_err());
}
