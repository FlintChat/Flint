//! Realtime envelopes through the actual hub, UI adapter, and loopback canonical reads.
use super::*;
use axum::{routing::get, Json, Router};
use tokio::sync::{watch, Notify};

struct Events {
    hub: Arc<Hub>,
    adapter: ChatAdapter,
    epoch: u64,
    ack: watch::Receiver<u64>,
}

fn event(kind: &str, sequence: u64, data: Value) -> realtime::Envelope {
    realtime::Envelope {
        version: 1,
        event_id: Uuid::new_v4(),
        kind: kind.into(),
        sequence,
        occurred_at: "2026-10-10T12:00:00Z".into(),
        data,
    }
}

fn scenario<F, Fut>(routes: Router, check: F)
where
    F: FnOnce(Events) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let root = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let hub = tests::fixture_hub(root.path().into(), &format!("http://{addr}/api/v1/"));
    let runtime = hub.runtime.clone();
    let epoch = hub.api.epoch();
    let (progress, ack) = watch::channel(0);
    hub.reconciliation.lock().unwrap().progress = Some(progress);
    let adapter = ChatAdapter::new(hub.clone());
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            check(Events {
                hub,
                adapter,
                epoch,
                ack,
            }),
        )
        .await;
        server.abort();
        result.expect("timed out waiting for realtime state");
    });
}

impl Events {
    async fn receive(&self, kind: &str, sequence: u64, data: Value) -> Result<(), String> {
        self.hub
            .remote_event(self.epoch, &event(kind, sequence, data))
            .await
    }

    async fn acknowledged(&mut self, sequence: u64) {
        self.ack
            .wait_for(|ack| *ack >= sequence)
            .await
            .expect("progress channel closed");
        assert_eq!(*self.ack.borrow(), sequence);
    }

    fn insert(&mut self, scope: Uuid, id: Uuid) -> i32 {
        self.hub
            .upsert_message(self.epoch, tests::fixture_message(scope, id, "original"))
            .unwrap();
        for row in self.adapter.poll_events() {
            self.adapter.apply_event(row).unwrap();
        }
        self.adapter
            .resolve_message_key(&scope.to_string(), &id.to_string())
            .unwrap()
    }
}

#[test]
fn compact_reaction_waits_for_canonical_data_before_acknowledging_the_next_event() {
    let (scope, id, peer) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let reached = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    let (entered, release) = (reached.clone(), resume.clone());
    let routes = Router::new().route(
        &format!("/api/v1/messages/{id}"),
        get(move || {
            let (entered, release) = (entered.clone(), release.clone());
            async move {
                entered.notify_one();
                release.notified().await;
                let mut msg = tests::fixture_message(scope, id, "original");
                msg.reactions = vec![
                    json!({"emoji":"!","user_id":peer}),
                    json!({"emoji":"!","user_id":Uuid::nil()}),
                ];
                msg.reactions_revision = 1;
                Json(msg)
            }
        }),
    );
    scenario(routes, move |mut f| async move {
        let ui = f.insert(scope, id);
        f.receive(
            "reaction.added",
            1,
            json!({"message_id":id,"emoji":"stale"}),
        )
        .await
        .unwrap();
        reached.notified().await;
        f.receive("unknown.extension", 2, json!({})).await.unwrap();
        assert_eq!(*f.ack.borrow(), 0);
        assert!(f.adapter.reactions(&scope.to_string(), ui).is_empty());
        resume.notify_one();
        f.acknowledged(2).await;
        let reactions = f.adapter.reactions(&scope.to_string(), ui);
        assert_eq!(reactions.len(), 1);
        assert_eq!(reactions[0].emoji, "!");
        assert_eq!(reactions[0].count, 2);
        assert!(reactions[0].own);
    });
}

#[test]
fn malformed_message_and_reaction_events_leave_cursor_open_until_valid_replay() {
    scenario(Router::new(), |mut f| async move {
        for (kind, body, expected) in [
            (
                "reaction.added",
                json!({}),
                "Invalid realtime reaction identifier.",
            ),
            (
                "reaction.removed",
                json!({"message_id":"bad"}),
                "Invalid realtime reaction identifier.",
            ),
            (
                "message.updated",
                json!({"message_id":null}),
                "Invalid realtime message identifier.",
            ),
            (
                "message.created",
                json!({"message":{"id":false}}),
                "Invalid realtime message.",
            ),
        ] {
            assert_eq!(f.receive(kind, 1, body).await.unwrap_err(), expected);
            assert_eq!(*f.ack.borrow(), 0);
            assert!(!f.hub.pending_work());
            assert!(f.adapter.poll_events().is_empty());
        }
        let scope = Uuid::new_v4();
        let msg = tests::fixture_message(scope, Uuid::new_v4(), "recovered");
        f.receive("message.created", 1, json!({"message":msg}))
            .await
            .unwrap();
        f.acknowledged(1).await;
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::MessageUpsert(m)] if m.body=="recovered"));
    });
}

#[test]
fn late_events_cannot_cross_the_account_epoch_or_repopulate_a_signed_out_adapter() {
    scenario(Router::new(), |mut f| async move {
        let scope = Uuid::new_v4();
        let id = Uuid::new_v4();
        let ui = f.insert(scope, id);
        f.hub.api.invalidate().await;
        let failure = f
            .receive(
                "message.deleted",
                1,
                json!({"message_id":id,"conversation_id":scope}),
            )
            .await;
        assert_eq!(failure.unwrap_err(), "Account changed.");
        assert_eq!(*f.ack.borrow(), 0);
        assert!(matches!(
            f.adapter.poll_events().as_slice(),
            [ChatEvent::Reset]
        ));
        f.hub.clear_local();
        let next = f.hub.api.epoch();
        let msg = tests::fixture_message(scope, id, "stale");
        let failure = f
            .hub
            .remote_event(next, &event("message.created", 1, json!({"message":msg})))
            .await;
        assert_eq!(failure.unwrap_err(), "Account changed.");
        assert!(f.adapter.message_key(&scope.to_string(), ui).is_none());
        assert!(!f
            .adapter
            .poll_events()
            .iter()
            .any(|e| matches!(e, ChatEvent::MessageUpsert(_))));
    });
}

#[test]
fn inline_tombstone_prevents_compact_and_full_edits_from_resurrecting_private_text() {
    scenario(Router::new(), |mut f| async move {
        let (scope, id) = (Uuid::new_v4(), Uuid::new_v4());
        let ui = f.insert(scope, id);
        let mut removed = tests::fixture_message(scope, id, "discarded");
        removed.is_deleted = true;
        f.receive("message.updated", 1, json!({"message":removed}))
            .await
            .unwrap();
        let events = f.adapter.poll_events();
        assert!(
            matches!(events.as_slice(), [ChatEvent::MessageDeleted{conversation,id}]
            if conversation==&scope.to_string() && *id==ui)
        );
        for change in events {
            f.adapter.apply_event(change).unwrap();
        }
        f.receive("message.updated", 2, json!({"message_id":id}))
            .await
            .unwrap();
        let stale = tests::fixture_message(scope, id, "stale");
        f.receive("message.updated", 3, json!({"message":stale}))
            .await
            .unwrap();
        f.acknowledged(3).await;
        assert!(!f.hub.pending_work());
        assert!(f.adapter.poll_events().is_empty());
        assert!(f.adapter.messages(&scope.to_string()).is_empty());
    });
}

#[test]
fn unscoped_deletion_resolves_the_loaded_message_and_refreshes_only_that_chats_unread() {
    let (scope, id) = (Uuid::new_v4(), Uuid::new_v4());
    let routes = Router::new().route(
        &format!("/api/v1/direct-conversations/{scope}/read-state"),
        get(|| async { Json(json!({"unread_count":7})) }),
    );
    scenario(routes, move |mut f| async move {
        let ui = f.insert(scope, id);
        f.receive("message.deleted", 1, json!({"id":id}))
            .await
            .unwrap();
        f.acknowledged(1).await;
        let updates = f.adapter.poll_events();
        assert_eq!(updates.len(), 2);
        assert!(updates
            .iter()
            .any(|e| matches!(e,ChatEvent::MessageDeleted{conversation,id}
            if conversation==&scope.to_string() && *id==ui)));
        assert!(updates
            .iter()
            .any(|e| matches!(e,ChatEvent::UnreadChanged{contact_id,unread:7}
            if contact_id==&scope.to_string())));
    });
}

#[test]
fn unloaded_read_position_can_advance_visible_messages_but_cannot_regress_or_leak_to_another_chat()
{
    scenario(Router::new(), |mut f| async move {
        let (scope, other, peer) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        f.hub.peers.lock().unwrap().insert(scope, peer);
        let ui = f.insert(scope, Uuid::new_v4());
        let outside = f.insert(other, Uuid::new_v4());
        let receipt = |actor: Uuid, when: &str| {
            json!({
            "scope":format!("d:{scope}"), "user_id":actor,
            "last_read_message_id":Uuid::new_v4(),"created_at":when,
            "last_read_at":"2026-10-10T12:06:00Z"})
        };
        f.receive(
            "read_state.updated",
            1,
            receipt(Uuid::new_v4(), "2026-10-10T12:04:00Z"),
        )
        .await
        .unwrap();
        assert!(!f.adapter.message_read(&scope.to_string(), ui));
        f.receive(
            "read_state.updated",
            2,
            receipt(peer, "2026-10-10T12:04:00Z"),
        )
        .await
        .unwrap();
        f.receive(
            "read_state.updated",
            3,
            receipt(peer, "2026-10-10T11:58:00Z"),
        )
        .await
        .unwrap();
        f.acknowledged(3).await;
        assert!(f.adapter.message_read(&scope.to_string(), ui));
        assert_eq!(
            f.adapter
                .peer_read_at(&scope.to_string())
                .unwrap()
                .to_rfc3339(),
            "2026-10-10T12:06:00+00:00"
        );
        assert!(!f.adapter.message_read(&other.to_string(), outside));
        assert!(f.adapter.peer_read_at(&other.to_string()).is_none());
        assert!(!f.hub.pending_work());
        assert!(matches!(
            f.adapter.poll_events().as_slice(),
            [ChatEvent::DeliveryChanged, ChatEvent::DeliveryChanged]
        ));
    });
}

#[test]
fn legacy_unloaded_receipts_reconcile_over_http_and_reject_cross_chat_targets() {
    let (scope, other, peer) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (wrong, right) = (Uuid::new_v4(), Uuid::new_v4());
    let canonical = |chat, id| {
        let mut row = tests::fixture_message(chat, id, "newer");
        row.created_at = "2026-10-10T12:05:00Z".parse().unwrap();
        row
    };
    let routes = Router::new()
        .route(
            &format!("/api/v1/messages/{wrong}"),
            get(move || async move { Json(canonical(other, wrong)) }),
        )
        .route(
            &format!("/api/v1/messages/{right}"),
            get(move || async move { Json(canonical(scope, right)) }),
        );
    scenario(routes, move |mut f| async move {
        f.hub.peers.lock().unwrap().insert(scope, peer);
        let ui = f.insert(scope, Uuid::new_v4());
        let receipt = |id: Uuid| json!({"scope":format!("d:{scope}"),"user_id":peer,"last_read_message_id":id});
        f.receive("read_state.updated", 1, receipt(wrong))
            .await
            .unwrap();
        f.acknowledged(1).await;
        assert!(!f.adapter.message_read(&scope.to_string(), ui));
        assert!(f.adapter.poll_events().is_empty());
        f.receive("read_state.updated", 2, receipt(right))
            .await
            .unwrap();
        f.acknowledged(2).await;
        assert!(f.adapter.message_read(&scope.to_string(), ui));
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::MessagesRead{conversation,message_ids}]
            if conversation==&scope.to_string() && message_ids.as_slice()==[ui]));
        assert!(f.adapter.peer_read_at(&scope.to_string()).is_none());
    });
}

#[test]
fn compact_reaction_removal_with_a_deleted_canonical_row_removes_the_visible_message() {
    let (scope, id) = (Uuid::new_v4(), Uuid::new_v4());
    let routes = Router::new().route(
        &format!("/api/v1/messages/{id}"),
        get(move || async move {
            let mut row = tests::fixture_message(scope, id, "deleted");
            row.deleted_at = Some("2026-10-10T12:01:00Z".parse().unwrap());
            Json(row)
        }),
    );
    scenario(routes, move |mut f| async move {
        let ui = f.insert(scope, id);
        f.receive("reaction.removed", 1, json!({"message_id":id}))
            .await
            .unwrap();
        f.acknowledged(1).await;
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::MessageDeleted{conversation,id}] if conversation==&scope.to_string() && *id==ui));
        assert!(f.adapter.reactions(&scope.to_string(), ui).is_empty());
    });
}

#[test]
fn invalid_receipt_and_presence_envelopes_do_not_touch_another_peers_state() {
    scenario(Router::new(), |mut f| async move {
        let (scope, peer, id) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        f.hub.peers.lock().unwrap().insert(scope, peer);
        let ui = f.insert(scope, id);
        for (index,(kind,body)) in [
            ("read_state.updated",json!({"user_id":peer,"last_read_message_id":id,"scope":format!("channel:{scope}")})),
            ("read_state.updated",json!({"user_id":Uuid::nil(),"scope":"d:invalid"})),
            ("presence.changed",json!({"user_id":17,"status":"online"})),
            ("conversation.updated",json!({"conversation_id":"unknown","user_id":peer,"last_delivered_message_id":id})),
            ("conversation.updated",json!({"conversation_id":scope,"user_id":Uuid::new_v4(),"last_delivered_message_id":id,"created_at":"2026-10-10T12:03:00Z"})),
            ("typing.started",json!({"conversation_id":scope,"user_id":Uuid::new_v4()})),
            ("typing.started",json!({"conversation_id":"unknown","user_id":peer})),
            ("message.deleted",json!({"message_id":"bad-id"})),
        ].into_iter().enumerate(){
            f.receive(kind,index as u64 + 1,body).await.unwrap();
        }
        f.acknowledged(8).await;
        assert!(f.adapter.poll_events().is_empty());
        assert!(!f.adapter.message_read(&scope.to_string(), ui));
        assert!(!f.adapter.message_delivered(&scope.to_string(), ui));
        assert_eq!(f.adapter.messages(&scope.to_string()).len(), 1);
        assert!(!f.hub.pending_work());
    });
}

#[test]
fn unsupported_peer_presence_falls_back_to_offline_and_a_replayed_online_event_is_ignored() {
    scenario(Router::new(), |mut f| async move {
        let (scope, peer) = (Uuid::new_v4(), Uuid::new_v4());
        f.hub.peers.lock().unwrap().insert(scope, peer);
        f.receive(
            "presence.changed",
            1,
            json!({"user_id":peer,"status":"custom"}),
        )
        .await
        .unwrap();
        f.receive(
            "presence.changed",
            1,
            json!({"user_id":peer,"status":"online"}),
        )
        .await
        .unwrap();
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::PresenceChanged{contact_id,presence:Presence::Offline}] if contact_id==&scope.to_string()));
    });
}

fn blocked_snapshot() -> (Router, Arc<Notify>, Arc<Notify>) {
    let reached = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    let (entered, release) = (reached.clone(), resume.clone());
    let empty = || async { Json(json!({"items":[]})) };
    let router = Router::new()
        .route(
            "/api/v1/direct-conversations",
            get(move || {
                let (entered, release) = (entered.clone(), release.clone());
                async move {
                    entered.notify_one();
                    release.notified().await;
                    Json(json!({"items":[]}))
                }
            }),
        )
        .route("/api/v1/friends/requests", get(empty))
        .route("/api/v1/media/direct-calls", get(empty))
        .route("/api/v1/friends", get(empty));
    (router, reached, resume)
}

#[test]
fn peer_profile_change_targets_only_the_matching_conversation_and_waits_for_the_snapshot() {
    let (routes, reached, resume) = blocked_snapshot();
    scenario(routes, move |mut f| async move {
        let (scope, peer) = (Uuid::new_v4(), Uuid::new_v4());
        f.hub.peers.lock().unwrap().insert(scope, peer);
        f.hub
            .peers
            .lock()
            .unwrap()
            .insert(Uuid::new_v4(), Uuid::new_v4());
        f.receive("user.profile_updated", 1, json!({"user":{"id":peer}}))
            .await
            .unwrap();
        reached.notified().await;
        assert_eq!(*f.ack.borrow(), 0);
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::PeerProfileChanged{contact}] if contact==&scope.to_string()));
        resume.notify_one();
        f.acknowledged(1).await;
        assert!(f
            .adapter
            .poll_events()
            .iter()
            .any(|e| matches!(e,ChatEvent::Snapshot{contacts,..} if contacts.is_empty())));
    });
}

#[test]
fn deletion_outside_the_loaded_window_uses_a_snapshot_without_guessing_a_conversation() {
    let (routes, reached, resume) = blocked_snapshot();
    scenario(routes, move |mut f| async move {
        f.receive("message.deleted", 1, json!({"message_id":Uuid::new_v4()}))
            .await
            .unwrap();
        reached.notified().await;
        assert_eq!(*f.ack.borrow(), 0);
        assert!(f.adapter.poll_events().is_empty());
        resume.notify_one();
        f.acknowledged(1).await;
        let updates = f.adapter.poll_events();
        assert!(updates
            .iter()
            .any(|e| matches!(e, ChatEvent::Snapshot { .. })));
        assert!(!updates.iter().any(|e| matches!(
            e,
            ChatEvent::MessageDeleted { .. } | ChatEvent::UnreadChanged { .. }
        )));
    });
}

#[test]
fn friend_acceptance_repairs_missing_chat_once_and_delivers_the_latest_incoming_edit() {
    let (scope, peer, id) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let contact =
        json!({"id":peer,"username":"sam","display_name":"Sam","avatar_storage_id":Uuid::new_v4()});
    let participant = contact.clone();
    let empty = || async { Json(json!({"items":[]})) };
    let (creates, mut created) = tokio::sync::mpsc::unbounded_channel();
    let (delivery, mut delivered) = tokio::sync::mpsc::unbounded_channel();
    let routes=Router::new()
        .route("/api/v1/direct-conversations", get(||async {
            Json(json!({"items":[{"id":Uuid::new_v4(),"participants":[],"last_activity_at":"2026-10-10T12:00:00Z"}]}))
        }).post(move |Json(body):Json<Value>| {
            creates.send(body).unwrap();
            let peer=participant.clone();
            async move { Json(json!({"id":scope,"participants":[peer],"last_activity_at":"2026-10-10T12:05:00Z"})) }
        }))
        .route("/api/v1/friends/requests",get(empty))
        .route("/api/v1/media/direct-calls",get(empty))
        .route("/api/v1/friends",get(move || {
            let contact=contact.clone();
            async move {Json(json!({"items":[{"user":contact},{"user":contact}]}))}
        }))
        .route(&format!("/api/v1/direct-conversations/{scope}/messages"),get(move ||async move{
            let mut current=tests::fixture_message(scope,id,"edited after reconnect");
            current.author_id=Some(peer);
            current.updated_at=Some("2026-10-10T12:05:00Z".parse().unwrap());
            Json(json!({"items":[current]}))
        }))
        .route(&format!("/api/v1/direct-conversations/{scope}/receipts"),get(||async{Json(json!({}))}))
        .route(&format!("/api/v1/direct-conversations/{scope}/read-state"),get(||async{Json(json!({"unread_count":1}))}))
        .route(&format!("/api/v1/direct-conversations/{scope}/delivery"),
            axum::routing::put(move |Json(body):Json<Value>|{
                delivery.send(body).unwrap();
                async{Json(json!({}))}
            }));
    scenario(routes, move |mut f| async move {
        let mut old = tests::fixture_message(scope, id, "before reconnect");
        old.author_id = Some(peer);
        f.hub.upsert_message(f.epoch, old).unwrap();
        for row in f.adapter.poll_events() {
            f.adapter.apply_event(row).unwrap();
        }
        f.receive("friend.request.accepted", 1, json!({"user_id":peer}))
            .await
            .unwrap();
        f.acknowledged(1).await;
        assert_eq!(created.try_recv().unwrap(), json!({"participant_id":peer}));
        assert!(created.try_recv().is_err());
        assert_eq!(delivered.recv().await.unwrap(), json!({"message_id":id}));
        let updates = f.adapter.poll_events();
        let (contacts, messages) = updates
            .iter()
            .find_map(|e| match e {
                ChatEvent::Snapshot { contacts, messages } => Some((contacts, messages)),
                _ => None,
            })
            .expect("friend acceptance should refresh visible state");
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].id, scope.to_string());
        assert_eq!(contacts[0].name, "Sam");
        assert_eq!(contacts[0].unread, 1);
        assert!(
            contacts[0].avatar_path.is_none(),
            "unavailable avatar should not discard chat"
        );
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].body, "edited after reconnect");
        assert!(!messages[0].outgoing);
    });
}

#[test]
fn malformed_friend_snapshot_does_not_acknowledge_changes_until_a_successful_refresh() {
    let requests = Arc::new(AtomicUsize::new(0));
    let calls = requests.clone();
    let empty = || async { Json(json!({"items":[]})) };
    let routes = Router::new()
        .route("/api/v1/direct-conversations", get(empty))
        .route("/api/v1/friends/requests", get(empty))
        .route("/api/v1/media/direct-calls", get(empty))
        .route(
            "/api/v1/friends",
            get(move || {
                let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
                async move {
                    if first {
                        Json(json!({"items":[{"user":null}]}))
                    } else {
                        Json(json!({"items":[]}))
                    }
                }
            }),
        );
    scenario(routes, move |mut f| async move {
        f.receive("user.profile_updated", 1, json!({"user":{"id":"invalid"}}))
            .await
            .unwrap();
        loop {
            let events = f.adapter.poll_events();
            assert!(!events.iter().any(|e| matches!(
                e,
                ChatEvent::Snapshot { .. } | ChatEvent::PeerProfileChanged { .. }
            )));
            if events.iter().any(|e|matches!(e,ChatEvent::Failure(message) if message.contains("Invalid friend response"))) {break;}
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(*f.ack.borrow(), 0);
        f.receive("friend.removed", 2, json!({})).await.unwrap();
        f.acknowledged(2).await;
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        assert!(f
            .adapter
            .poll_events()
            .iter()
            .any(|e| matches!(e, ChatEvent::Snapshot { .. })));
    });
}

#[test]
fn an_incoming_channel_message_cannot_be_applied_to_the_direct_chat_window() {
    scenario(Router::new(), |mut f| async move {
        let scope = Uuid::new_v4();
        let id = Uuid::new_v4();
        let mut row = tests::fixture_message(scope, id, "not a direct message");
        row.author_id = Some(Uuid::new_v4());
        row.direct_conversation_id = None;
        row.channel_id = Some(scope);
        let result = f
            .receive("message.created", 1, json!({"message":row}))
            .await;
        assert_eq!(result.unwrap_err(), "Unsupported conversation response.");
        assert_eq!(*f.ack.borrow(), 0);
        assert!(f.adapter.poll_events().is_empty());
        assert!(!f.hub.pending_work());
    });
}
