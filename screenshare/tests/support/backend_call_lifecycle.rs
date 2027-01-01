//! Desktop call control and cancellation. The loopback server never grants a media session.
use super::*;
use axum::{extract::Path, http::StatusCode, routing::post, Json, Router};
use tokio::sync::{mpsc, oneshot};

struct Action {
    room: Uuid,
    id: Uuid,
    action: String,
    reply: oneshot::Sender<(StatusCode, Value)>,
}

impl Action {
    fn respond(self, state: &str) {
        let response = json!({
            "conversation_id":self.room, "call_id":self.id, "caller_id":Uuid::nil(),
            "state":state, "expires_at":"2099-01-01T00:00:00Z"
        });
        self.reply.send((StatusCode::OK, response)).unwrap();
    }
}

struct Calls {
    hub: Arc<Hub>,
    adapter: ChatAdapter,
    actions: mpsc::Receiver<Action>,
}

impl Calls {
    async fn action(&mut self, expected: &str, room: Uuid) -> Action {
        let request = self.actions.recv().await.expect("call server stopped");
        assert_eq!(request.room, room);
        assert_eq!(request.action, expected);
        request
    }

    async fn drain(&mut self) -> Vec<ChatEvent> {
        while self.hub.pending_work() {
            tokio::task::yield_now().await;
        }
        assert!(self.actions.try_recv().is_err(), "unexpected call command");
        self.adapter.poll_events()
    }

    fn invite(&self, call: &models::DirectCall) {
        self.hub.accept_call(self.hub.api.epoch(), call.clone());
    }
}

fn scenario<F, Fut>(check: F)
where
    F: FnOnce(Calls) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let root = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let hub = tests::fixture_hub(root.path().into(), &format!("http://{addr}/api/v1/"));
    let runtime = hub.runtime.clone();
    let adapter = ChatAdapter::new(hub.clone());
    let (sender, actions) = mpsc::channel(24);
    let routes = Router::new().route(
        "/api/v1/media/direct-calls/{room}",
        post(move |Path(room): Path<Uuid>, Json(body): Json<Value>| {
            let tx = sender.clone();
            async move {
                let (reply, result) = oneshot::channel();
                let id = serde_json::from_value(body["call_id"].clone()).unwrap();
                let action = body["action"].as_str().unwrap().to_string();
                let _ = tx
                    .send(Action {
                        room,
                        id,
                        action,
                        reply,
                    })
                    .await;
                let (status, response) = result.await.unwrap_or((StatusCode::GONE, json!({})));
                (status, Json(response))
            }
        }),
    );
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            check(Calls {
                hub,
                adapter,
                actions,
            }),
        )
        .await;
        server.abort();
        result.expect("call control did not finish");
    });
}

fn invitation() -> models::DirectCall {
    models::DirectCall {
        conversation_id: Uuid::new_v4(),
        call_id: Uuid::new_v4(),
        caller_id: Uuid::new_v4(),
        state: "ringing".into(),
        expires_at: chrono::Utc::now() + chrono::Duration::minutes(5),
    }
}

#[test]
fn late_start_for_a_superseded_room_is_ended_without_tearing_down_the_replacement() {
    scenario(|mut f| async move {
        let (old, next) = (Uuid::new_v4(), Uuid::new_v4());
        f.adapter.start_call(&old.to_string()).unwrap();
        let stale = f.action("start", old).await;
        let old_id = stale.id;
        f.adapter.start_call(&next.to_string()).unwrap();
        stale.respond("ringing");
        let replacement = f.action("start", next).await;
        let next_id = replacement.id;
        assert_ne!(old_id, next_id);
        replacement.respond("ringing");
        let end = f.action("end", old).await;
        assert_eq!(end.id, old_id);
        end.respond("ended");
        let updates = f.drain().await;
        assert!(!updates.iter().any(|e| matches!(
            e,
            ChatEvent::CallEnded { .. } | ChatEvent::CallFailed { .. }
        )));
        assert!(f.adapter.call_snapshot(&old.to_string()).is_none());
        let current = f.adapter.call_snapshot(&next.to_string()).unwrap();
        assert!(!current.accepted && !current.connected);
        assert_eq!(*f.hub.allowed_call.lock().unwrap(), Some(next_id));
        f.adapter.end_call(&next.to_string()).unwrap();
        let hangup = f.action("end", next).await;
        assert_eq!(hangup.id, next_id);
        hangup.respond("ended");
        let events = f.drain().await;
        assert!(events.iter().any(
            |e| matches!(e,ChatEvent::CallEnded{conversation} if conversation==&next.to_string())
        ));
        assert!(f.adapter.call_snapshot(&next.to_string()).is_none());
    });
}

#[test]
fn replacing_a_failed_start_does_not_close_or_report_failure_for_the_new_request() {
    scenario(|mut f| async move {
        let (old, next) = (Uuid::new_v4(), Uuid::new_v4());
        f.adapter.start_call(&old.to_string()).unwrap();
        let stale = f.action("start", old).await;
        f.adapter.start_call(&next.to_string()).unwrap();
        stale
            .reply
            .send((StatusCode::CONFLICT, json!({"error":{"code":"busy"}})))
            .unwrap();
        let current = f.action("start", next).await;
        let id = current.id;
        current.respond("ringing");
        let updates = f.drain().await;
        assert!(!updates
            .iter()
            .any(|e| matches!(e, ChatEvent::Failure(_) | ChatEvent::CallEnded { .. })));
        assert_eq!(*f.hub.allowed_call.lock().unwrap(), Some(id));
        assert!(f.adapter.call_snapshot(&next.to_string()).is_some());
        assert!(f.adapter.call_snapshot(&old.to_string()).is_none());
    });
}

#[test]
fn outstanding_ringing_invitation_is_answered_instead_of_starting_a_new_call() {
    scenario(|mut f| async move {
        let call = invitation();
        let room = call.conversation_id.to_string();
        f.invite(&call);
        f.adapter.start_call(&room).unwrap();
        let reply = f.action("accept", call.conversation_id).await;
        assert_eq!(reply.id, call.call_id);
        reply.respond("expired");
        let events = f.drain().await;
        assert!(events
            .iter()
            .any(|e| matches!(e,ChatEvent::CallEnded{conversation} if conversation==&room)));
        assert!(events.iter().any(|e| matches!(e,ChatEvent::CallInvitationClosed{call_id} if call_id==&call.call_id.to_string())));
        assert!(f.adapter.call_snapshot(&room).is_none());
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        assert!(f.hub.media_join.lock().unwrap().is_none());
    });
}

#[test]
fn declining_an_offer_never_grants_local_media_and_cannot_be_repeated_after_ack() {
    scenario(|mut f| async move {
        let call = invitation();
        let room = call.conversation_id.to_string();
        let id = call.call_id.to_string();
        f.invite(&call);
        f.adapter.answer_call(&room, &id, false).unwrap();
        let decline = f.action("decline", call.conversation_id).await;
        assert_eq!(decline.id, call.call_id);
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        decline.respond("declined");
        let events = f.drain().await;
        assert!(events
            .iter()
            .any(|e| matches!(e,ChatEvent::CallInvitationClosed{call_id} if call_id==&id)));
        assert_eq!(
            f.adapter.answer_call(&room, &id, true).unwrap_err(),
            "This incoming call is no longer available."
        );
        assert!(!f.hub.pending_work());
    });
}

#[test]
fn a_stale_snapshot_and_an_unrelated_hangup_cannot_remove_the_latest_offer() {
    scenario(|mut f| async move {
        let first = invitation();
        f.invite(&first);
        let before = f.hub.call_revision.load(Ordering::Acquire);
        let current = invitation();
        f.invite(&current);
        f.adapter.poll_events();
        let mut ended = first.clone();
        ended.state = "ended".into();
        f.invite(&ended);
        f.hub
            .accept_call_snapshot(f.hub.api.epoch(), before, vec![first]);
        assert!(f.adapter.poll_events().is_empty());
        assert!(f
            .adapter
            .call_snapshot(&current.conversation_id.to_string())
            .is_some());
        assert!(f
            .adapter
            .call_snapshot(&ended.conversation_id.to_string())
            .is_none());
    });
}

#[test]
fn expired_invitations_close_without_ringing_and_previous_accounts_cannot_reopen_them() {
    scenario(|mut f| async move {
        let mut call = invitation();
        call.expires_at = chrono::Utc::now() - chrono::Duration::minutes(10);
        f.invite(&call);
        assert!(matches!(f.adapter.poll_events().as_slice(),
            [ChatEvent::CallInvitationClosed{call_id}] if call_id==&call.call_id.to_string()));
        let old_epoch = f.hub.api.epoch();
        f.hub.api.invalidate().await;
        f.hub.clear_local();
        let replacement = invitation();
        f.hub.accept_call(old_epoch, replacement.clone());
        assert!(f
            .adapter
            .call_snapshot(&replacement.conversation_id.to_string())
            .is_none());
        assert!(!f
            .adapter
            .poll_events()
            .iter()
            .any(|e| matches!(e, ChatEvent::IncomingCall { .. })));
    });
}

#[test]
fn a_stale_adapter_cannot_leave_permission_behind_when_accepting_a_current_offer() {
    scenario(|mut f| async move {
        let call = invitation();
        f.invite(&call);
        f.hub.generation.fetch_add(1, Ordering::AcqRel);
        let error = f
            .adapter
            .answer_call(
                &call.conversation_id.to_string(),
                &call.call_id.to_string(),
                true,
            )
            .unwrap_err();
        assert_eq!(error, "Account changed.");
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        assert!(f.hub.media_join.lock().unwrap().is_none());
        assert!(!f.hub.pending_work());
    });
}

#[test]
fn remote_expiration_cancels_the_reserved_join_and_releases_the_call_slot() {
    scenario(|mut f| async move {
        let mut call = invitation();
        let room = call.conversation_id.to_string();
        let joining = MediaJoin::new();
        // Keep the join occupied so no native connection or device setup can start.
        *f.hub.media_join.lock().unwrap() = Some(joining.clone());
        *f.hub.allowed_call.lock().unwrap() = Some(call.call_id);
        call.state = "accepted".into();
        f.invite(&call);
        let snapshot = f.adapter.call_snapshot(&room).unwrap();
        assert!(snapshot.accepted && !snapshot.connected);
        assert!(!joining.is_cancelled());
        f.invite(&invitation());
        assert!(f.adapter.call_snapshot(&room).unwrap().accepted);
        call.state = "expired".into();
        f.invite(&call);
        assert!(joining.is_cancelled());
        assert!(f.hub.media_join.lock().unwrap().is_none());
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        assert!(f.adapter.call_snapshot(&room).is_none());
        let next = invitation();
        f.invite(&next);
        assert!(f.adapter.poll_events().iter().any(|e| matches!(e,
            ChatEvent::IncomingCall{call_id,..} if call_id==&next.call_id.to_string())));
    });
}

#[test]
fn local_hangup_revokes_an_inflight_join_even_when_server_rejects_the_end_request() {
    scenario(|mut f| async move {
        let call = invitation();
        let room = call.conversation_id.to_string();
        f.invite(&call);
        let joining = MediaJoin::new();
        *f.hub.media_join.lock().unwrap() = Some(joining.clone());
        *f.hub.allowed_call.lock().unwrap() = Some(call.call_id);
        f.adapter.end_call(&room).unwrap();
        assert!(joining.is_cancelled());
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        let request = f.action("end", call.conversation_id).await;
        assert_eq!(request.id, call.call_id);
        request
            .reply
            .send((StatusCode::SERVICE_UNAVAILABLE, json!({})))
            .unwrap();
        let events = f.drain().await;
        assert!(events
            .iter()
            .any(|e| matches!(e,ChatEvent::Failure(msg) if !msg.is_empty())));
        assert!(f.hub.media_join.lock().unwrap().is_none());
        assert!(f.hub.rtc().is_none());
    });
}

#[test]
fn disconnected_media_cannot_capture_and_does_not_expose_a_stale_preview_or_monitor() {
    use crate::chat::capture_settings::{CameraSettings, CaptureSettings};
    scenario(|mut f| async move {
        let mut call = invitation();
        call.state = "accepted".into();
        f.invite(&call);
        let room = call.conversation_id.to_string();
        let screen = CaptureSettings {
            monitor: "fixture".into(),
            microphone: "none".into(),
            resolution: "source".into(),
            frame_rate: 30,
            capture_audio: false,
            bitrate_bps: 2_000_000,
            codec: "h264".into(),
            audio: Default::default(),
        };
        let camera = CameraSettings {
            device: "fixture".into(),
            resolution: "1280x720".into(),
        };
        let expected = "Wait for the media connection before starting capture.";
        assert_eq!(
            f.adapter.start_screen_share(&room, screen).unwrap_err(),
            expected
        );
        assert_eq!(
            f.adapter.set_camera(&room, Some(camera)).unwrap_err(),
            expected
        );
        f.adapter.set_camera(&room, None).unwrap();
        f.adapter.stop_screen_share(&room).unwrap();
        assert!(f.adapter.local_screen_preview(&room).is_none());
        assert!(f.adapter.stream_diagnostics(&room).native.is_none());
        assert!(f.adapter.microphone_monitor().is_none());
        assert!(!f.adapter.local_screen_audio_active());
        assert!(f.adapter.local_capture_phases().is_none());
        assert!(!f.hub.pending_work());
        assert!(f.hub.media_join.lock().unwrap().is_none());
    });
}

fn capture_request(cancel: CancellationToken) -> Command {
    Command::Video(Some(screenshare::rtc::VideoSettings {
        #[cfg(feature = "synthetic-media-tests")]
        synthetic: true,
        device: "fixture".into(),
        resolution: "1280x720".into(),
        frame_rate: 30,
        bitrate_bps: 2_000_000,
        codec: screenshare::video_policy::Codec::H264,
        camera: false,
        capture_audio: false,
        audio_bitrate_bps: 128_000,
        request_cancel: cancel,
        request_id: 7,
    }))
}

#[test]
fn lost_connection_cancels_the_queued_capture_and_reports_failure_only_for_live_requests() {
    scenario(|mut f| async move {
        let live = CancellationToken::new();
        f.hub.queue(capture_request(live.clone())).unwrap();
        let events = f.drain().await;
        assert!(live.is_cancelled());
        assert!(
            matches!(events.as_slice(),[ChatEvent::CaptureFailed(reason)]
            if reason=="Wait for the media connection before starting capture.")
        );
        let obsolete = CancellationToken::new();
        obsolete.cancel();
        f.hub.queue(capture_request(obsolete)).unwrap();
        assert!(f.drain().await.is_empty());
        assert!(f.hub.rtc().is_none());
    });
}

#[test]
fn disconnected_audio_preferences_are_saved_for_the_next_join_without_opening_a_device() {
    scenario(|mut f| async move {
        let room = Uuid::new_v4().to_string();
        let settings = crate::chat::AudioSettings {
            microphone: "fixture-mic".into(),
            bitrate_bps: 96_000,
            input_volume: 53.0,
            output_volume: 71.0,
            ..Default::default()
        };
        f.adapter.set_audio_settings(&room, settings).unwrap();
        f.adapter.set_call_volumes(&room, 0.25, 0.75).unwrap();
        f.adapter.set_screen_audio(&room, false, 96_000).unwrap();
        assert!(f.drain().await.is_empty());
        let next = f.hub.audio_settings.lock().unwrap();
        assert_eq!(next.microphone, "fixture-mic");
        assert_eq!(next.bitrate_bps, 96_000);
        assert_eq!(next.input_volume, 53.0);
        assert_eq!(next.output_volume, 71.0);
        assert_eq!(*f.hub.receive_gains.lock().unwrap(), (0.25, 0.75));
        assert!(f.hub.rtc().is_none());
    });
}

#[test]
fn a_full_control_queue_cannot_leave_permission_to_join_a_rejected_start_or_answer() {
    scenario(|mut f| async move {
        let call = invitation();
        let room = call.conversation_id.to_string();
        f.invite(&call);
        let other = Uuid::new_v4();
        let decline = || Command::Call {
            conversation: other,
            call_id: Uuid::new_v4(),
            action: "decline",
        };
        f.hub.queue(decline()).unwrap();
        let blocked = f.action("decline", other).await;
        // The first HTTP response stays parked. All call commands share one serialized lane.
        let refusal = (0..128)
            .find_map(|_| f.hub.queue(decline()).err())
            .expect("unbounded call queue");
        assert!(refusal.contains("busy"));
        assert_eq!(
            f.adapter.start_call(&other.to_string()).unwrap_err(),
            refusal
        );
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        assert_eq!(
            f.adapter
                .answer_call(&room, &call.call_id.to_string(), true)
                .unwrap_err(),
            refusal
        );
        assert!(f.hub.allowed_call.lock().unwrap().is_none());
        assert!(f.hub.media_join.lock().unwrap().is_none());
        f.adapter.end_call(&room).unwrap();
        assert!(f
            .adapter
            .poll_events()
            .iter()
            .any(|e| matches!(e,ChatEvent::Failure(msg) if msg==&refusal)));
        f.hub.clear_local();
        drop(blocked);
        while f.hub.pending_work() {
            tokio::task::yield_now().await;
        }
        assert!(f.actions.try_recv().is_err());
    });
}

#[test]
fn account_replacement_invalidates_queued_call_responses_without_closing_a_new_offer() {
    scenario(|mut f| async move {
        let old = Uuid::new_v4();
        f.adapter.start_call(&old.to_string()).unwrap();
        let stale = f.action("start", old).await;
        f.hub.api.invalidate().await;
        f.hub.clear_local();
        *f.hub.user.lock().unwrap() = Some(models::User {
            id: Uuid::new_v4(),
            username: "replacement".into(),
            display_name: "Replacement".into(),
            ..Default::default()
        });
        f.hub
            .authenticated_epoch
            .store(f.hub.api.epoch(), Ordering::Release);
        let next = invitation();
        f.invite(&next);
        // A cancelled HTTP request may already have disconnected from the loopback server.
        let _ = stale
            .reply
            .send((StatusCode::CONFLICT, json!({"error":{"code":"busy"}})));
        let events = f.drain().await;
        assert!(events.iter().any(|e| matches!(e, ChatEvent::Reset)));
        assert!(events.iter().any(|e|matches!(e,ChatEvent::IncomingCall{call_id,..} if call_id==&next.call_id.to_string())));
        assert!(!events
            .iter()
            .any(|e| matches!(e, ChatEvent::Failure(_) | ChatEvent::CallEnded { .. })));
        assert!(f
            .adapter
            .call_snapshot(&next.conversation_id.to_string())
            .is_some());
        assert!(f.adapter.call_snapshot(&old.to_string()).is_none());
    });
}
