use super::*;
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use std::{cell::Cell, time::Duration};

struct Clock(Rc<Cell<Duration>>);
impl Platform for Clock {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

struct Chat {
    app: AppWindow,
    runtime: ChatRuntime,
    clock: Rc<Cell<Duration>>,
    sounds: Rc<RefCell<Vec<i32>>>,
}

impl Chat {
    fn new() -> Self {
        let clock = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(Clock(clock.clone()))).unwrap();
        let app = AppWindow::new().unwrap();
        let runtime = setup(&app);
        let sounds = Rc::new(RefCell::new(Vec::new()));
        let played = sounds.clone();
        app.on_call_sound(move |sound| played.borrow_mut().push(sound));
        app.set_login_visible(false);
        app.invoke_chat_select_contact("alex".into());
        app.invoke_chat_opened();
        Self {
            app,
            runtime,
            clock,
            sounds,
        }
    }

    // Advance Slint's polling timer without sleeping or depending on scheduler timing.
    fn tick(&self) {
        self.clock.set(self.clock.get() + Duration::from_millis(55));
        slint::platform::update_timers_and_animations();
    }

    fn deliver(&self, event: ChatEvent) {
        self.runtime.events.send(event).unwrap();
        self.tick();
    }

    fn dial(&self) {
        self.app.invoke_start_clicked();
        self.app.invoke_call_requested("alex".into());
        assert!(self.app.get_call_active());
    }
}

fn invitation(contact: &str, id: &str) -> ChatEvent {
    ChatEvent::IncomingCall {
        conversation: contact.into(),
        call_id: id.into(),
        caller: "Caller".into(),
        expires_at: chrono::DateTime::<chrono::Utc>::MAX_UTC,
    }
}

#[test]
fn duplicate_invites_and_stale_closures_do_not_interrupt_ringing() {
    let chat = Chat::new();
    let notices = Rc::new(RefCell::new(Vec::new()));
    let recorded = notices.clone();
    chat.app.on_incoming_call_notification(move |caller| {
        recorded.borrow_mut().push(caller.to_string())
    });
    chat.deliver(invitation("alex", "current"));
    chat.deliver(invitation("alex", "current"));
    chat.deliver(ChatEvent::CallInvitationClosed {
        call_id: "old".into(),
    });
    assert_eq!(chat.app.get_incoming_call_id(), "current");
    assert_eq!(*notices.borrow(), ["Caller"]);
    assert_eq!(*chat.sounds.borrow(), [1]);
    chat.deliver(ChatEvent::CallInvitationClosed {
        call_id: "current".into(),
    });
    assert!(chat.app.get_incoming_call_id().is_empty());
    assert_eq!(*chat.sounds.borrow(), [1, 0]);
    chat.app.invoke_incoming_call_accepted();
    assert!(!chat.app.get_call_active());
}

#[test]
fn unknown_caller_can_be_displayed_but_not_dialed_and_deadline_clears_prompt() {
    let chat = Chat::new();
    let mut incoming = invitation("absent", "expired");
    if let ChatEvent::IncomingCall { expires_at, .. } = &mut incoming {
        *expires_at = chrono::DateTime::<chrono::Utc>::MIN_UTC;
    }
    chat.deliver(incoming);
    assert_eq!(chat.app.get_incoming_contact().name, "Caller");
    chat.app.invoke_incoming_call_accepted();
    assert!(!chat.app.get_call_active());
    assert_eq!(
        chat.app.get_call_status(),
        "This friend is no longer available."
    );
    chat.tick();
    assert!(chat.app.get_incoming_call_id().is_empty());
    assert_eq!(*chat.sounds.borrow(), [1, 0]);
}

#[test]
fn only_matching_call_failure_resets_live_session_and_returns_home() {
    let chat = Chat::new();
    chat.dial();
    let app = &chat.app;
    app.invoke_call_camera_toggled();
    app.invoke_call_sharing_toggled();
    app.set_page(1);
    chat.deliver(ChatEvent::CallFailed {
        conversation: "ren".into(),
        error: "stale".into(),
    });
    assert!(app.get_call_active() && app.get_call_camera() && app.get_call_sharing());
    assert_eq!(app.get_page(), 1);
    assert!(app.get_call_result().is_empty());
    assert!(app.get_call_local_preview_status().contains("unavailable"));
    assert!(app.get_call_stream_diagnostics().contains("Ping: — ms"));
    chat.deliver(ChatEvent::CallFailed {
        conversation: "alex".into(),
        error: "transport closed".into(),
    });
    assert!(!app.get_call_active() && !app.get_call_camera() && !app.get_call_sharing());
    assert_eq!(app.get_page(), 0);
    assert_eq!(app.get_call_result(), "transport closed");
    assert!(app.get_call_local_preview_status().is_empty());
    assert!(app.get_call_stream_diagnostics().is_empty());
    assert_eq!(*chat.sounds.borrow(), [1, 0]);
}

#[test]
fn capture_failure_stops_local_video_but_keeps_call_and_reports_error() {
    let chat = Chat::new();
    chat.dial();
    let app = &chat.app;
    app.invoke_call_camera_toggled();
    app.invoke_call_sharing_toggled();
    assert!(app.get_call_camera() && app.get_call_sharing());
    chat.deliver(ChatEvent::CaptureFailed("device unavailable".into()));
    assert!(app.get_call_active());
    assert!(!app.get_call_camera() && !app.get_call_sharing());
    assert_eq!(app.get_calling_feedback(), "device unavailable");
    assert_eq!(app.get_chat_status(), "device unavailable");
    app.set_page(3);
    chat.deliver(ChatEvent::Failure("connection lost".into()));
    assert_eq!(app.get_profile_feedback(), "connection lost");
    assert_eq!(app.get_calling_feedback(), "connection lost");
    assert_eq!(app.get_chat_status(), "connection lost");
}

#[test]
fn remote_hangup_is_scoped_to_the_ringing_or_active_peer() {
    let chat = Chat::new();
    chat.deliver(invitation("ren", "ring"));
    chat.deliver(ChatEvent::CallEnded {
        conversation: "kai".into(),
    });
    assert_eq!(chat.app.get_incoming_call_id(), "ring");
    chat.deliver(ChatEvent::CallEnded {
        conversation: "ren".into(),
    });
    assert!(chat.app.get_incoming_call_id().is_empty());
    chat.dial();
    chat.deliver(ChatEvent::CallEnded {
        conversation: "kai".into(),
    });
    assert!(chat.app.get_call_active());
    chat.deliver(ChatEvent::CallEnded {
        conversation: "alex".into(),
    });
    assert!(!chat.app.get_call_active());
    assert_eq!(*chat.sounds.borrow(), [1, 0, 1, 0]);
}

#[test]
fn audio_settings_update_clamps_only_active_call_and_refreshes_capture_preferences() {
    let chat = Chat::new();
    let app = &chat.app;
    let changes = Rc::new(Cell::new(0));
    let observed = changes.clone();
    app.on_capture_settings_changed(move || observed.set(observed.get() + 1));
    app.set_call_screen_volume(160.);
    app.invoke_audio_settings_changed();
    app.invoke_call_volumes_changed();
    assert_eq!(app.get_call_screen_volume(), 160.);
    assert_eq!(changes.get(), 1);
    chat.dial();
    app.set_call_screen_volume(160.);
    app.set_call_voice_volume(-5.);
    app.invoke_audio_settings_changed();
    assert_eq!(changes.get(), 2);
    assert_eq!(app.get_call_screen_volume(), 100.);
    assert_eq!(app.get_call_voice_volume(), 0.);
    app.invoke_call_fullscreen_toggled();
    assert!(!app.get_call_fullscreen());
}

#[test]
fn stale_profile_failures_are_fenced_by_peer_and_request_generation() {
    let chat = Chat::new();
    let app = &chat.app;
    app.invoke_chat_view_profile("alex".into());
    let first = app.get_peer_profile_request();
    chat.deliver(ChatEvent::PeerProfileChanged {
        contact: "alex".into(),
    });
    let next = app.get_peer_profile_request();
    assert_ne!(first, next);
    app.set_peer_profile_loading(true);
    app.set_peer_profile_error("".into());
    for (peer, request) in [("alex", first), ("ren", next)] {
        chat.deliver(ChatEvent::PublicProfileFailed {
            contact: peer.into(),
            request,
            error: "old".into(),
        });
        assert!(app.get_peer_profile_loading());
        assert!(app.get_peer_profile_error().is_empty());
    }
    chat.deliver(ChatEvent::PublicProfileFailed {
        contact: "alex".into(),
        request: next,
        error: "denied".into(),
    });
    assert!(!app.get_peer_profile_loading());
    assert_eq!(app.get_peer_profile_error(), "denied");
}

#[test]
fn profile_images_distinguish_partial_update_from_explicit_removal_and_signout() {
    let chat = Chat::new();
    let images = Rc::new(RefCell::new(Vec::new()));
    let seen = images.clone();
    chat.app.on_profile_image_loaded(move |path, banner| {
        seen.borrow_mut().push((path.to_string(), banner))
    });
    let update = ChatEvent::OwnProfileImages {
        avatar: Some("avatar.png".into()),
        banner: None,
        clear_missing: false,
        image_intents: [0, 0],
    };
    chat.deliver(update.clone());
    assert_eq!(*images.borrow(), [("avatar.png".to_owned(), false)]);
    chat.deliver(ChatEvent::OwnProfileImages {
        avatar: None,
        banner: Some("banner.png".into()),
        clear_missing: true,
        image_intents: [1, 1],
    });
    chat.app.set_login_visible(true);
    chat.deliver(update);
    assert_eq!(
        *images.borrow(),
        [
            ("avatar.png".to_owned(), false),
            (String::new(), false),
            ("banner.png".to_owned(), true)
        ]
    );
}

#[test]
fn reset_clears_requests_invitations_typing_drafts_and_profile_card() {
    let chat = Chat::new();
    let app = &chat.app;
    let requests = DemoBackend::new().contacts();
    chat.deliver(ChatEvent::FriendRequests(requests.clone()));
    let row = app.get_chat_requests().row_data(0).unwrap();
    assert_eq!(row.id.as_str(), requests[0].id);
    assert_eq!(row.name.as_str(), requests[0].name);
    app.invoke_chat_respond_friend(row.id, true);
    assert_eq!(app.get_chat_status(), "Friend requests unavailable.");
    app.set_chat_requests_open(true);
    app.invoke_chat_view_profile("alex".into());
    app.invoke_chat_draft_updated("private draft".into());
    chat.deliver(invitation("ren", "ring"));
    chat.deliver(ChatEvent::TypingChanged {
        contact_id: "alex".into(),
        typing: true,
    });
    assert!(!app.get_chat_typing_name().is_empty());
    assert_eq!(app.get_chat_draft(), "private draft");
    chat.deliver(ChatEvent::Reset);
    assert_eq!(app.get_chat_requests().row_count(), 0);
    assert!(!app.get_chat_requests_open() && !app.get_peer_profile_open());
    assert!(app.get_incoming_call_id().is_empty());
    assert!(app.get_chat_typing_name().is_empty());
    assert!(app.get_chat_draft().is_empty());
    assert!(app.get_chat_active_id().is_empty());
    chat.deliver(ChatEvent::Snapshot {
        contacts: requests,
        messages: vec![],
    });
    app.invoke_chat_select_contact("alex".into());
    assert!(app.get_chat_draft().is_empty());
}

fn file(name: &str, bytes: u64) -> Attachment {
    Attachment {
        path: PathBuf::new(),
        name: name.into(),
        mime: "image/png".into(),
        bytes,
    }
}

#[test]
fn failed_send_restores_attachment_in_original_room_without_overwriting_newer_text() {
    let chat = Chat::new();
    let app = &chat.app;
    let failed = ChatEvent::SendFailed {
        conversation: "alex".into(),
        body: "unsent".into(),
        attachment: Some(file("owned.png", 1024)),
        error: "upload interrupted".into(),
    };
    app.invoke_chat_select_contact("ren".into());
    app.invoke_chat_draft_updated("private".into());
    chat.deliver(failed.clone());
    assert_eq!(app.get_chat_draft(), "private");
    assert!(app.get_chat_attachment().is_empty());
    app.invoke_chat_select_contact("alex".into());
    assert_eq!(app.get_chat_draft(), "unsent");
    assert!(app.get_chat_attachment().contains("owned.png"));
    app.invoke_chat_remove_attachment();
    app.invoke_chat_draft_updated("replacement".into());
    chat.deliver(failed);
    assert_eq!(app.get_chat_draft(), "replacement");
    assert!(app.get_chat_attachment().is_empty());
    assert_eq!(app.get_chat_status(), "upload interrupted");
}

#[test]
fn edit_failure_stashes_prior_draft_and_replay_cannot_overwrite_corrections() {
    let chat = Chat::new();
    let app = &chat.app;
    let id = app
        .get_chat_messages()
        .iter()
        .find(|row| row.outgoing)
        .unwrap()
        .id;
    app.invoke_chat_draft_updated("unsent draft".into());
    let failure = ChatEvent::EditFailed {
        conversation: "alex".into(),
        id,
        body: "edit rejected".into(),
        error: "edit conflict".into(),
    };
    chat.deliver(failure.clone());
    assert!(app.get_chat_editing());
    assert_eq!(app.get_chat_draft(), "edit rejected");
    assert_eq!(app.get_chat_status(), "edit conflict");
    app.invoke_chat_draft_updated("corrected".into());
    chat.deliver(failure);
    assert_eq!(app.get_chat_draft(), "corrected");
    app.invoke_chat_cancel_edit();
    assert!(!app.get_chat_editing());
    assert_eq!(app.get_chat_draft(), "unsent draft");
}

#[test]
fn earlier_pages_preserve_existing_messages_and_advance_only_current_room_anchor() {
    let chat = Chat::new();
    let app = &chat.app;
    let original = app.get_chat_messages().row_count();
    let revision = app.get_chat_prepend_revision();
    let mut old = DemoBackend::new().messages("alex")[0].clone();
    old.id = 801;
    old.body = "earlier".into();
    let mut duplicate = old.clone();
    duplicate.body = "older snapshot".into();
    chat.deliver(ChatEvent::OlderPage {
        conversation: "alex".into(),
        messages: vec![old, duplicate],
    });
    assert_eq!(app.get_chat_messages().row_count(), original + 1);
    assert_eq!(app.get_chat_messages().row_data(0).unwrap().body, "earlier");
    assert_eq!(app.get_chat_prepend_revision(), revision + 1);
    chat.deliver(ChatEvent::OlderPage {
        conversation: "ren".into(),
        messages: vec![],
    });
    assert_eq!(app.get_chat_prepend_revision(), revision + 1);
    let scroll = app.get_chat_scroll_revision();
    app.invoke_chat_load_latest();
    assert_eq!(app.get_chat_scroll_revision(), scroll + 1);
}

#[test]
fn receipt_marks_only_latest_read_outgoing_and_not_an_incoming_message() {
    let chat = Chat::new();
    let rows = chat.app.get_chat_messages();
    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.outgoing)
        .map(|row| row.id)
        .collect();
    let incoming = rows.iter().find(|row| !row.outgoing).unwrap().id;
    let receipt = |id| {
        chat.app
            .get_chat_messages()
            .iter()
            .find(|row| row.id == id)
            .unwrap()
            .receipt
    };
    assert_eq!(receipt(ids[1]), "Sent");
    chat.deliver(ChatEvent::MessagesRead {
        conversation: "alex".into(),
        message_ids: vec![incoming, ids[0]],
    });
    assert!(receipt(incoming).is_empty());
    assert_eq!(receipt(ids[0]), "Read");
    assert_eq!(receipt(ids[1]), "Sent");
    chat.deliver(ChatEvent::MessagesRead {
        conversation: "alex".into(),
        message_ids: vec![ids[1]],
    });
    assert_eq!(receipt(ids[1]), "Read");
    assert!(receipt(ids[0]).is_empty());
}

#[test]
fn failed_attachment_preview_and_background_download_do_not_cross_rooms() {
    let chat = Chat::new();
    let app = &chat.app;
    let fetches = Rc::new(RefCell::new(Vec::new()));
    let recorded = fetches.clone();
    app.on_chat_fetch_attachment_at(move |id, index| recorded.borrow_mut().push((id, index)));
    let saves = Rc::new(RefCell::new(Vec::new()));
    let recorded = saves.clone();
    app.on_chat_download_attachment_at(move |id, index| recorded.borrow_mut().push((id, index)));
    app.invoke_chat_preview_attachment(55);
    assert_eq!(*fetches.borrow(), [(55, 0)]);
    let failure = ChatEvent::AttachmentFailed {
        conversation: "alex".into(),
        id: 55,
        index: 0,
        error: "fetch failed".into(),
    };
    chat.deliver(failure.clone());
    assert_eq!(app.get_chat_status(), "fetch failed");
    app.invoke_chat_save_remote_at(55, 2);
    assert_eq!(*fetches.borrow(), [(55, 0), (55, 2)]);
    app.invoke_chat_select_contact("ren".into());
    chat.deliver(failure);
    assert!(app.get_chat_status().is_empty());
    chat.deliver(ChatEvent::AttachmentReady {
        conversation: "alex".into(),
        id: 55,
        index: 2,
    });
    assert!(saves.borrow().is_empty());
    assert!(app.get_chat_status().contains("Return to its conversation"));
}

#[test]
fn failed_contact_changes_preserve_active_draft_and_success_reuses_existing_contact() {
    let chat = Chat::new();
    let app = &chat.app;
    let count = app.get_chat_contacts().row_count();
    app.invoke_chat_draft_updated("stay".into());
    app.invoke_chat_add_contact(" ".into());
    assert!(app.get_chat_status().contains("Enter a name"));
    app.set_chat_friend_open(true);
    app.invoke_chat_add_friend("bad username".into(), false);
    assert!(!app.get_chat_friend_error().is_empty());
    assert_eq!(app.get_chat_active_id(), "alex");
    assert_eq!(app.get_chat_draft(), "stay");
    app.invoke_chat_add_friend(" REN ".into(), false);
    assert!(!app.get_chat_friend_open());
    assert_eq!(app.get_chat_active_id(), "ren");
    assert_eq!(app.get_chat_contacts().row_count(), count);
    assert!(app.get_chat_draft().is_empty());
}

#[test]
fn typing_and_unread_indicators_follow_their_own_contact() {
    let chat = Chat::new();
    let app = &chat.app;
    for (typing, expected) in [(true, "alex"), (false, "")] {
        chat.deliver(ChatEvent::TypingChanged {
            contact_id: "alex".into(),
            typing,
        });
        assert_eq!(app.get_chat_typing_name(), expected);
    }
    chat.deliver(ChatEvent::UnreadChanged {
        contact_id: "ren".into(),
        unread: 3,
    });
    let unread = |id: &str| {
        app.get_chat_contacts()
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .unread
    };
    assert_eq!(unread("alex"), 0);
    assert_eq!(unread("ren"), 3);
    app.invoke_chat_select_contact("ren".into());
    assert_eq!(unread("ren"), 0);
}

#[test]
fn profile_share_outcome_replaces_only_profile_feedback() {
    let chat = Chat::new();
    chat.deliver(ChatEvent::TransferProgress("uploading".into()));
    chat.deliver(ChatEvent::ProfileImageShared(Err("forbidden".into())));
    assert_eq!(chat.app.get_profile_feedback(), "forbidden");
    chat.deliver(ChatEvent::ProfileImageShared(Ok(())));
    assert_eq!(chat.app.get_profile_feedback(), "Profile image shared.");
    assert_eq!(chat.app.get_chat_status(), "uploading");
}

#[test]
fn automatic_previews_respect_size_visibility_and_never_trigger_save_dialogs() {
    let chat = Chat::new();
    let app = &chat.app;
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    app.on_chat_fetch_attachment_at(move |id, index| recorded.borrow_mut().push((id, index)));
    let saved = Rc::new(Cell::new(false));
    let observed = saved.clone();
    app.on_chat_download_attachment_at(move |_, _| observed.set(true));
    app.on_chat_media_priority(|id| if id == 903 { 2 } else { 0 });
    app.on_chat_media_attachment_priority(|_, _| 0);
    app.set_chat_history_virtual(false);
    app.set_page(1);
    let mut message = DemoBackend::new().messages("alex")[0].clone();
    let limit = 32 * 1024 * 1024;
    for (id, size) in [(901, limit), (902, limit + 1), (903, 1024)] {
        message.id = id;
        message.attachment = Some(file("photo.png", size));
        chat.runtime
            .events
            .send(ChatEvent::MessageUpsert(message.clone()))
            .unwrap();
    }
    chat.tick();
    assert_eq!(*requests.borrow(), [(901, 0)]);
    chat.deliver(ChatEvent::AttachmentReady {
        conversation: "alex".into(),
        id: 901,
        index: 0,
    });
    assert!(!saved.get());
    assert_eq!(*requests.borrow(), [(901, 0)]);
}

#[test]
fn delayed_edit_focus_does_not_target_the_next_room() {
    let chat = Chat::new();
    let app = &chat.app;
    let id = app
        .get_chat_messages()
        .iter()
        .find(|row| row.outgoing)
        .unwrap()
        .id;
    app.invoke_chat_edit_message(id);
    app.invoke_chat_select_contact("ren".into());
    let revision = app.get_chat_focus_revision();
    chat.tick();
    assert_eq!(app.get_chat_focus_revision(), revision);
    assert!(!app.get_chat_editing());
    app.invoke_chat_select_contact("alex".into());
    app.invoke_chat_cancel_edit();
    app.invoke_chat_edit_message(id);
    let revision = app.get_chat_focus_revision();
    chat.tick();
    assert_eq!(app.get_chat_focus_revision(), revision + 1);
    assert!(app.get_chat_select_edit_text());
}

#[test]
fn stale_call_controls_report_backend_rejection_without_claiming_success() {
    let chat = Chat::new();
    let app = &chat.app;
    chat.dial();
    let mut stale = app.get_call_peer();
    stale.id = "ren".into();
    app.set_call_peer(stale);
    app.invoke_call_camera_toggled();
    assert!(!app.get_call_camera());
    assert_eq!(
        app.get_calling_feedback(),
        "No active call with this friend."
    );
    app.set_calling_feedback("".into());
    app.invoke_audio_settings_changed();
    assert_eq!(
        app.get_calling_feedback(),
        "No active call with this friend."
    );
    app.set_calling_feedback("".into());
    app.invoke_call_sharing_toggled();
    assert!(!app.get_call_sharing());
    assert_eq!(
        app.get_calling_feedback(),
        "No active call with this friend."
    );
    app.invoke_call_ended();
    assert_eq!(app.get_calling_feedback(), "That is not the active call.");
    assert!(app.get_call_active());
    assert_eq!(*chat.sounds.borrow(), [1]);
}

#[test]
fn stale_decline_reports_the_error_but_clears_the_prompt() {
    let chat = Chat::new();
    chat.deliver(invitation("ren", "live"));
    chat.app.set_incoming_call_id("obsolete".into());
    chat.app.invoke_incoming_call_declined();
    assert!(chat.app.get_incoming_call_id().is_empty());
    assert!(chat.app.get_chat_status().contains("no longer available"));
    assert_eq!(*chat.sounds.borrow(), [1, 0]);
    chat.deliver(invitation("ren", "live"));
    chat.app.invoke_incoming_call_accepted();
    assert!(chat.app.get_call_active());
    assert_eq!(chat.app.get_call_peer().id, "ren");
}
