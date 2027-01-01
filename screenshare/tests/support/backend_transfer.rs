use super::tests::{fixture_hub, fixture_message};
use super::*;
use axum::{
    body::Bytes,
    http::{StatusCode, Uri},
    Json, Router,
};
use std::sync::mpsc;
use tokio::sync::oneshot;

const WAIT: Duration = Duration::from_secs(8);

// Delay replies until the test has inspected the pending UI operation.
struct Request {
    method: Method,
    uri: Uri,
    body: Value,
    reply: oneshot::Sender<(StatusCode, Value)>,
}

struct Client {
    adapter: ChatAdapter,
    requests: mpsc::Receiver<Request>,
    server: tokio::task::JoinHandle<()>,
    profile: tempfile::TempDir,
}

impl Client {
    fn new() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/api/v1/", listener.local_addr().unwrap());
        let profile = tempfile::tempdir().unwrap();
        let hub = fixture_hub(profile.path().into(), &url);
        let (send, requests) = mpsc::channel();
        let router =
            Router::new().fallback(move |method: Method, uri: Uri, bytes: Bytes| async move {
                let (reply, response) = oneshot::channel();
                let body = if bytes.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes).unwrap()
                };
                send.send(Request {
                    method,
                    uri,
                    body,
                    reply,
                })
                .unwrap();
                let (status, value) = response
                    .await
                    .unwrap_or((StatusCode::REQUEST_TIMEOUT, Value::Null));
                (status, Json(value))
            });
        let server = hub.runtime.spawn(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, router).await.unwrap();
        });
        Self {
            adapter: ChatAdapter::new(hub),
            requests,
            server,
            profile,
        }
    }

    fn request(&self, method: Method, path: &str) -> Request {
        let request = self.requests.recv_timeout(WAIT).unwrap();
        assert_eq!(request.method, method);
        assert_eq!(request.uri.path(), format!("/api/v1/{path}"));
        request
    }

    fn event(&self) -> ChatEvent {
        let hub = &self.adapter.hub;
        hub.runtime.block_on(async {
            tokio::time::timeout(WAIT, async {
                loop {
                    if let Some((epoch, event)) = hub.events.lock().unwrap().pop_front() {
                        assert_eq!(epoch, self.adapter.epoch);
                        if !matches!(event, ChatEvent::TransferProgress(_)) {
                            return event;
                        }
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("missing command outcome")
        })
    }

    fn seed(&mut self, message: models::Message) -> i32 {
        self.adapter
            .hub
            .upsert_message(self.adapter.epoch, message)
            .unwrap();
        let event = self.event();
        let ChatEvent::MessageUpsert(ref row) = event else {
            panic!("expected a new message")
        };
        let id = row.id;
        self.adapter.apply_event(event).unwrap();
        id
    }

    fn attachment(&self, name: &str) -> Attachment {
        let path = self.profile.path().join(name);
        std::fs::write(&path, b"local payload").unwrap();
        Attachment::from_path(path).unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[test]
fn missing_file_preserves_order_and_reply_until_explicit_discard() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let room = scope.to_string();
    let id = c.seed(fixture_message(scope, Uuid::new_v4(), "reply target"));
    let files = vec![
        c.attachment("one.txt"),
        c.attachment("two.txt"),
        c.attachment("three.txt"),
    ];
    std::fs::remove_file(&files[0].path).unwrap();
    c.adapter
        .send_many_reply(&room, "recover", files.clone(), Some(id))
        .unwrap();
    let ChatEvent::SendFailed {
        conversation,
        body,
        attachment,
        ..
    } = c.event()
    else {
        panic!("missing failed draft")
    };
    assert_eq!(conversation, room);
    assert_eq!(body, "recover");
    assert_eq!(attachment.as_ref(), Some(&files[0]));
    assert_eq!(c.adapter.pending_attachments(&room), files);
    assert_eq!(c.adapter.pending_extras(&room), files[1..]);
    assert_eq!(c.adapter.pending_reply(&room), Some(id));
    assert!(c.adapter.can_discard_send(&room));
    let mut swapped = files.clone();
    swapped.swap(1, 2);
    assert!(c
        .adapter
        .send_many_reply(&room, "recover", swapped, Some(id))
        .is_err());
    assert!(c
        .adapter
        .send_many(&room, "recover", files.clone())
        .is_err());
    assert_eq!(c.adapter.pending_attachments(&room), files);
    c.adapter.discard_send(&room).unwrap();
    assert!(c.adapter.pending_attachments(&room).is_empty());
    assert_eq!(c.adapter.pending_reply(&room), None);
    assert!(!c.adapter.can_discard_send(&room));
    assert_eq!(std::fs::read(&files[1].path).unwrap(), b"local payload");
}

#[test]
fn attachment_limit_rejects_overflow_before_reserving_the_draft() {
    let mut c = Client::new();
    let room = Uuid::new_v4().to_string();
    let mut files: Vec<_> = (0..11).map(|i| c.attachment(&format!("{i}.txt"))).collect();
    assert!(c
        .adapter
        .send_many(&room, "", files.clone())
        .unwrap_err()
        .contains("at most 10"));
    assert!(!c.adapter.transfers_active(&room));
    assert!(c.adapter.pending_attachments(&room).is_empty());
    files.pop();
    std::fs::remove_file(&files[0].path).unwrap();
    c.adapter.send_many(&room, "", files.clone()).unwrap();
    assert!(matches!(c.event(), ChatEvent::SendFailed { .. }));
    assert_eq!(c.adapter.pending_attachments(&room), files);
}

#[test]
fn pending_reply_blocks_discard_until_rejected_then_accepts_a_new_draft() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let room = scope.to_string();
    let target = Uuid::new_v4();
    let id = c.seed(fixture_message(scope, target, "target"));
    c.adapter
        .send_many_reply(&room, "first", vec![], Some(id))
        .unwrap();
    let path = format!("direct-conversations/{scope}/messages");
    let request = c.request(Method::POST, &path);
    assert_eq!(request.body["reply_to_id"], json!(target));
    assert_eq!(request.body["content"], "first");
    assert!(c.adapter.transfers_active(&room));
    assert!(c
        .adapter
        .discard_send(&room)
        .unwrap_err()
        .contains("active send"));
    assert!(!c.adapter.can_discard_send(&room));
    request
        .reply
        .send((
            StatusCode::CONFLICT,
            json!({"error":{"message":"untrusted echo"}}),
        ))
        .unwrap();
    let ChatEvent::SendFailed { error, body, .. } = c.event() else {
        panic!("missing rejection")
    };
    assert!(!error.contains("untrusted echo"));
    assert_eq!(body, "first");
    assert!(c.adapter.can_discard_send(&room));
    c.adapter.discard_send(&room).unwrap();
    c.adapter.send_many(&room, "second", vec![]).unwrap();
    let next = c.request(Method::POST, &path);
    assert_eq!(next.body["content"], "second");
    assert_eq!(next.body["attachment_ids"], json!([]));
    assert!(next.body["reply_to_id"].is_null());
    assert_ne!(request.body["client_nonce"], next.body["client_nonce"]);
    let mut message = fixture_message(scope, Uuid::new_v4(), "second");
    message.client_nonce = Some(serde_json::from_value(next.body["client_nonce"].clone()).unwrap());
    next.reply.send((StatusCode::OK, json!(message))).unwrap();
    let ChatEvent::MessageUpsert(row) = c.event() else {
        panic!("missing sent message")
    };
    assert_eq!(row.body, "second");
    assert!(row.outgoing);
}

#[test]
fn denied_delete_keeps_the_message_and_explains_the_permission_problem() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let server = Uuid::new_v4();
    let mut peer = fixture_message(scope, server, "received");
    peer.author_id = Some(Uuid::new_v4());
    let id = c.seed(peer);
    let room = scope.to_string();
    assert!(c.adapter.edit(&room, id, "forged").is_err());
    c.adapter.delete(&room, id).unwrap();
    c.request(Method::DELETE, &format!("messages/{server}"))
        .reply
        .send((
            StatusCode::FORBIDDEN,
            json!({"error":{"code":"message_delete_denied"}}),
        ))
        .unwrap();
    let ChatEvent::Failure(error) = c.event() else {
        panic!("missing denial")
    };
    assert!(error.contains("deletion for both people"));
    assert_eq!(c.adapter.messages(&room)[0].body, "received");
    assert!(c
        .adapter
        .hub
        .remote_messages
        .lock()
        .unwrap()
        .contains_key(&server));
}

#[test]
fn edit_response_from_wrong_room_never_replaces_original_or_loses_unsaved_text() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let server = Uuid::new_v4();
    let id = c.seed(fixture_message(scope, server, "original"));
    let room = scope.to_string();
    c.adapter.edit(&room, id, "corrected").unwrap();
    let req = c.request(Method::PATCH, &format!("messages/{server}"));
    assert_eq!(req.body, json!({"content":"corrected"}));
    req.reply
        .send((
            StatusCode::OK,
            json!(fixture_message(Uuid::new_v4(), server, "other")),
        ))
        .unwrap();
    let ChatEvent::EditFailed {
        conversation,
        id: failed,
        body,
        error,
    } = c.event()
    else {
        panic!("expected failed edit")
    };
    assert_eq!(
        (conversation, failed, body),
        (room.clone(), id, "corrected".to_owned())
    );
    assert_eq!(error, "Message scope changed.");
    assert_eq!(c.adapter.messages(&room)[0].body, "original");
    let cached = c.adapter.hub.remote_messages.lock().unwrap();
    assert_eq!(cached[&server].direct_conversation_id, Some(scope));
    assert_eq!(cached[&server].content.as_deref(), Some("original"));
}

#[test]
fn canonical_edit_reuses_row_and_deletion_invalidates_reply_target() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let server = Uuid::new_v4();
    let room = scope.to_string();
    let id = c.seed(fixture_message(scope, server, "before"));
    c.adapter.edit(&room, id, "requested").unwrap();
    let mut updated = fixture_message(scope, server, "canonical");
    updated.updated_at = Some(updated.created_at + chrono::Duration::seconds(1));
    c.request(Method::PATCH, &format!("messages/{server}"))
        .reply
        .send((StatusCode::OK, json!(updated)))
        .unwrap();
    c.adapter.apply_event(c.event()).unwrap();
    let messages = c.adapter.messages(&room);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].id, id);
    assert_eq!(messages[0].body, "canonical");
    assert!(messages[0].edited);
    c.adapter.delete(&room, id).unwrap();
    c.request(Method::DELETE, &format!("messages/{server}"))
        .reply
        .send((StatusCode::OK, json!({})))
        .unwrap();
    c.adapter.apply_event(c.event()).unwrap();
    assert!(c.adapter.messages(&room).is_empty());
    assert!(c
        .adapter
        .send_many_reply(&room, "late", vec![], Some(id))
        .is_err());
    assert!(!c.adapter.is_sending(&room));
}

#[test]
fn old_adapter_cannot_queue_edits_or_new_attachments_after_account_change() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let room = scope.to_string();
    let id = c.seed(fixture_message(scope, Uuid::new_v4(), "old account"));
    c.adapter.hub.generation.fetch_add(1, Ordering::AcqRel);
    assert_eq!(
        c.adapter.edit(&room, id, "changed").unwrap_err(),
        "Account changed."
    );
    assert_eq!(
        c.adapter
            .send_many(&room, "", vec![c.attachment("private.txt")])
            .unwrap_err(),
        "Account changed."
    );
    assert!(c.adapter.pending_attachments(&room).is_empty());
    assert!(matches!(
        c.adapter.poll_events().as_slice(),
        [ChatEvent::Reset]
    ));
    c.adapter.apply_event(ChatEvent::Reset).unwrap();
    assert!(c.adapter.messages(&room).is_empty());
}

#[test]
fn cancelling_a_room_stops_all_its_downloads_but_no_other_room() {
    let mut c = Client::new();
    let mut transfers = Vec::new();
    for _ in 0..2 {
        let scope = Uuid::new_v4();
        let mut message = fixture_message(scope, Uuid::new_v4(), "files");
        let mut stops = Vec::new();
        for filename in ["a.txt", "b.txt"] {
            let upload_id = Uuid::new_v4();
            let stop = CancellationToken::new();
            c.adapter
                .hub
                .downloads
                .lock()
                .unwrap()
                .insert(upload_id, stop.clone());
            stops.push(stop);
            message.attachments.push(models::Attachment {
                id: Uuid::new_v4(),
                upload_id,
                filename: filename.into(),
                content_type: "text/plain".into(),
                size: 3,
                scan_status: "ready".into(),
                voice: None,
            });
        }
        let id = c.seed(message);
        let room = scope.to_string();
        assert_eq!(c.adapter.attachments(&room, id).len(), 2);
        assert!(c.adapter.transfers_active(&room));
        transfers.push((room, stops));
    }
    assert!(c.adapter.cancel_send("invalid").is_err());
    c.adapter.cancel_send(&transfers[0].0).unwrap();
    assert!(transfers[0].1.iter().all(CancellationToken::is_cancelled));
    assert!(transfers[1].1.iter().all(|stop| !stop.is_cancelled()));
}

#[test]
fn rejected_outgoing_call_restores_idle_state_without_starting_media() {
    let mut c = Client::new();
    let room = Uuid::new_v4().to_string();
    c.adapter.start_call(&room).unwrap();
    let req = c.request(Method::POST, &format!("media/direct-calls/{room}"));
    assert_eq!(req.body["action"], "start");
    assert!(Uuid::parse_str(req.body["call_id"].as_str().unwrap()).is_ok());
    req.reply
        .send((StatusCode::CONFLICT, json!({"error":{"code":"busy"}})))
        .unwrap();
    assert!(matches!(c.event(),ChatEvent::CallEnded{conversation} if conversation==room));
    assert!(matches!(c.event(), ChatEvent::Failure(_)));
    assert!(c.adapter.hub.allowed_call.lock().unwrap().is_none());
    assert!(c.adapter.hub.rtc().is_none());
}

#[test]
fn stale_invite_cannot_answer_a_different_room_and_denial_revokes_consent() {
    let mut c = Client::new();
    let scope = Uuid::new_v4();
    let room = scope.to_string();
    let id = Uuid::new_v4();
    *c.adapter.hub.call.lock().unwrap() = Some(CallState {
        conversation: scope,
        id,
        state: "ringing".into(),
        started: Instant::now(),
    });
    assert!(c
        .adapter
        .answer_call(&Uuid::new_v4().to_string(), &id.to_string(), true)
        .is_err());
    assert!(c
        .adapter
        .answer_call(&room, &Uuid::new_v4().to_string(), true)
        .is_err());
    assert!(c.adapter.hub.allowed_call.lock().unwrap().is_none());
    c.adapter.answer_call(&room, &id.to_string(), true).unwrap();
    let req = c.request(Method::POST, &format!("media/direct-calls/{room}"));
    assert_eq!(req.body, json!({"action":"accept","call_id":id}));
    req.reply.send((StatusCode::FORBIDDEN, json!({}))).unwrap();
    assert!(matches!(c.event(),ChatEvent::CallEnded{conversation} if conversation==room));
    assert!(matches!(c.event(), ChatEvent::Failure(_)));
    assert!(c.adapter.hub.allowed_call.lock().unwrap().is_none());
    assert!(c.adapter.hub.rtc().is_none());
}
