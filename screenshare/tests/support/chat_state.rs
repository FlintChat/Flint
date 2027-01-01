use super::{tests::headless_chat_window, *};

fn chat() -> (AppWindow, ChatRuntime) {
    let app = headless_chat_window();
    let runtime = setup(&app);
    app.invoke_chat_select_contact("alex".into());
    app.invoke_chat_opened();
    (app, runtime)
}

#[test]
fn filtered_call_picker_rejects_stale_choices_and_offline_friends() {
    let (app, _runtime) = chat();
    app.invoke_call_requested("alex".into());
    assert!(!app.get_call_active());
    app.invoke_start_clicked();
    assert!(app.get_call_open());
    assert_eq!(app.get_call_selected_id(), "alex");
    app.invoke_call_searched("  KAI ".into());
    assert_eq!(app.get_call_contacts().row_count(), 1);
    assert_eq!(app.get_call_selected_id(), "kai");
    assert!(!app.get_call_can_start());
    app.invoke_call_selected("alex".into());
    assert_eq!(app.get_call_selected_id(), "kai");
    app.invoke_call_requested("alex".into());
    app.invoke_call_requested("kai".into());
    assert!(!app.get_call_active());
    assert!(app.get_call_status().contains("offline"));
    app.invoke_call_searched("missing".into());
    assert!(app.get_call_selected_id().is_empty());
    assert!(app.get_call_selected_name().is_empty());
    assert!(!app.get_call_can_start());
    app.invoke_call_searched("".into());
    app.invoke_call_selected("ren".into());
    assert_eq!(app.get_call_selected_name(), "ren");
    assert!(app.get_call_can_start());
    assert!(app.get_call_status().is_empty());
}

#[test]
fn hangup_resets_media_and_allows_redial_without_duplicate_sounds() {
    let (app, _runtime) = chat();
    let sounds = Rc::new(RefCell::new(Vec::new()));
    let recorded = sounds.clone();
    app.on_call_sound(move |sound| recorded.borrow_mut().push(sound));
    app.invoke_call_camera_toggled();
    app.invoke_call_sharing_toggled();
    assert!(!app.get_call_camera() && !app.get_call_sharing());

    app.invoke_start_clicked();
    app.invoke_call_requested("alex".into());
    assert!(app.get_call_active() && !app.get_call_open());
    assert_eq!(app.get_call_peer().id, "alex");
    app.invoke_start_clicked();
    assert!(!app.get_call_open());
    app.invoke_call_camera_toggled();
    app.invoke_call_sharing_toggled();
    assert!(app.get_call_camera() && app.get_call_sharing());
    assert!(app.get_call_share_summary().contains("fps"));
    app.invoke_call_sharing_toggled();
    assert!(!app.get_call_sharing());
    assert!(app.get_call_share_summary().is_empty());
    app.invoke_call_sharing_toggled();
    app.set_call_volumes_open(true);
    app.set_call_screen_volume(145.);
    app.set_call_voice_volume(-10.);
    app.invoke_call_volumes_changed();
    assert_eq!(app.get_call_screen_volume(), 100.);
    assert_eq!(app.get_call_voice_volume(), 0.);
    app.set_call_connected(true);
    app.set_call_duration("01:12".into());
    app.set_call_remote_sharing(true);
    app.invoke_call_fullscreen_toggled();
    assert!(app.get_call_fullscreen());
    app.invoke_call_ended();
    app.invoke_call_ended();
    assert!(!app.get_call_active() && !app.get_call_connected());
    assert!(!app.get_call_camera() && !app.get_call_sharing());
    assert!(!app.get_call_fullscreen() && !app.get_call_remote_sharing());
    assert!(!app.get_call_volumes_open());
    assert_eq!(app.get_call_duration(), "00:00");
    app.invoke_start_clicked();
    app.invoke_call_selected("ren".into());
    app.invoke_call_requested("ren".into());
    assert_eq!(app.get_call_peer().id, "ren");
    assert_eq!(app.get_call_voice_volume(), 100.);
    assert_eq!(*sounds.borrow(), [1, 2, 1]);
}

fn invitation() -> (AppWindow, ChatRuntime) {
    let app = headless_chat_window();
    let mut backend = DemoBackend::new();
    backend.incoming_call = Some(("ren".into(), "invite".into()));
    let runtime = setup_with_backend(&app, Box::new(backend));
    app.set_incoming_contact_id("ren".into());
    app.set_incoming_call_id("invite".into());
    (app, runtime)
}

#[test]
fn stale_invitation_cannot_start_call_or_consume_the_live_invitation() {
    let (app, _runtime) = invitation();
    app.set_incoming_call_id("expired".into());
    app.invoke_incoming_call_accepted();
    assert!(!app.get_call_active());
    assert!(app.get_call_status().contains("no longer available"));
    app.set_incoming_call_id("invite".into());
    app.invoke_incoming_call_accepted();
    assert!(app.get_call_active());
    assert_eq!(app.get_call_peer().id, "ren");
    assert!(app.get_incoming_call_id().is_empty());
    app.invoke_call_ended();
    app.invoke_incoming_call_accepted();
    assert!(!app.get_call_active());
}

#[test]
fn declined_invitation_cannot_be_replayed() {
    let (app, _runtime) = invitation();
    app.invoke_incoming_call_declined();
    assert!(app.get_incoming_call_id().is_empty());
    assert!(!app.get_call_active());
    app.set_incoming_call_id("invite".into());
    app.invoke_incoming_call_accepted();
    assert!(!app.get_call_active());
    assert!(app.get_call_status().contains("no longer available"));
}

#[test]
fn switching_rooms_keeps_private_drafts_and_rejects_unknown_contacts() {
    let (app, _runtime) = chat();
    app.invoke_chat_draft_updated("private".into());
    app.invoke_chat_select_contact("ren".into());
    assert!(app.get_chat_draft().is_empty());
    app.invoke_chat_draft_updated("other".into());
    app.invoke_chat_select_contact("missing".into());
    assert_eq!(app.get_chat_status(), "Conversation not found.");
    assert_eq!(app.get_chat_active_id(), "ren");
    assert_eq!(app.get_chat_draft(), "other");
    app.invoke_chat_select_contact("alex".into());
    assert_eq!(app.get_chat_draft(), "private");
    app.invoke_chat_send_message("  private  ".into());
    assert!(app.get_chat_draft().is_empty());
    assert_eq!(
        app.get_chat_messages().iter().last().unwrap().body,
        "private"
    );
    app.invoke_chat_select_contact("ren".into());
    assert_eq!(app.get_chat_draft(), "other");
    assert!(app.get_chat_messages().iter().all(|m| m.body != "private"));
}

#[test]
fn rejected_empty_edit_can_be_corrected_without_duplicate_or_lost_draft() {
    let (app, _runtime) = chat();
    app.invoke_chat_send_message("original".into());
    let messages = app.get_chat_messages();
    let count = messages.row_count();
    let id = messages.iter().last().unwrap().id;
    app.invoke_chat_draft_updated("next message".into());
    app.invoke_chat_edit_message(id);
    assert!(app.get_chat_editing());
    assert_eq!(app.get_chat_draft(), "original");
    app.invoke_chat_send_message(" ".into());
    assert_eq!(app.get_chat_status(), "A message cannot be empty.");
    assert!(app.get_chat_editing());
    assert_eq!(
        app.get_chat_messages().iter().last().unwrap().body,
        "original"
    );
    app.invoke_chat_send_message(" corrected ".into());
    assert!(!app.get_chat_editing());
    assert_eq!(app.get_chat_draft(), "next message");
    let messages = app.get_chat_messages();
    assert_eq!(messages.row_count(), count);
    let last = messages.iter().last().unwrap();
    assert_eq!(last.id, id);
    assert!(last.edited);
    assert_eq!(last.body, "corrected");
}

#[test]
fn cancellation_and_deletion_restore_draft_and_do_not_edit_incoming_messages() {
    let (app, _runtime) = chat();
    let incoming = app
        .get_chat_messages()
        .iter()
        .find(|m| !m.outgoing)
        .unwrap();
    app.invoke_chat_send_message("remove me".into());
    let id = app.get_chat_messages().iter().last().unwrap().id;
    app.invoke_chat_draft_updated("preserve".into());
    app.invoke_chat_edit_message(incoming.id);
    assert!(!app.get_chat_editing());
    assert!(app.get_chat_status().contains("Only your own"));
    app.invoke_chat_edit_message(id);
    app.invoke_chat_draft_updated("abandoned".into());
    app.invoke_chat_cancel_edit();
    assert_eq!(app.get_chat_draft(), "preserve");
    app.invoke_chat_edit_message(id);
    assert_eq!(app.get_chat_draft(), "remove me");
    app.invoke_chat_delete_message(id);
    assert!(!app.get_chat_editing());
    assert_eq!(app.get_chat_draft(), "preserve");
    assert!(app.get_chat_messages().iter().all(|m| m.id != id));
    app.invoke_chat_delete_message(id);
    assert!(app.get_chat_status().contains("not found"));
    assert!(app
        .get_chat_messages()
        .iter()
        .any(|m| m.id == incoming.id && m.body == incoming.body));
}

#[test]
fn reactions_are_scoped_to_the_conversation_and_reversible() {
    let (app, _runtime) = chat();
    let id = app.get_chat_messages().row_data(0).unwrap().id;
    app.invoke_chat_toggle_reaction(id, "👍".into());
    let reactions = app.get_chat_messages().row_data(0).unwrap().reactions;
    assert_eq!(reactions.row_count(), 1);
    let reaction = reactions.row_data(0).unwrap();
    assert_eq!(reaction.emoji, "👍");
    assert!(reaction.own);
    assert_eq!(reaction.count, 1);
    app.invoke_chat_select_contact("ren".into());
    app.invoke_chat_toggle_reaction(id, "👍".into());
    assert_eq!(app.get_chat_status(), "Message not found.");
    app.invoke_chat_select_contact("alex".into());
    app.invoke_chat_toggle_reaction(id, "👍".into());
    assert_eq!(
        app.get_chat_messages()
            .row_data(0)
            .unwrap()
            .reactions
            .row_count(),
        0
    );
}

#[test]
fn failed_upload_controls_never_erase_a_pending_draft() {
    let (app, _runtime) = chat();
    app.invoke_chat_draft_updated("local draft".into());
    app.invoke_chat_cancel_send();
    assert_eq!(app.get_chat_status(), "No active upload.");
    assert_eq!(app.get_chat_draft(), "local draft");
    app.invoke_chat_discard_send();
    assert_eq!(app.get_chat_status(), "No failed send to discard.");
    assert_eq!(app.get_chat_draft(), "local draft");
}

#[test]
fn invalid_friend_link_keeps_dialog_open_and_valid_retry_reuses_contact() {
    let (app, _runtime) = chat();
    let count = app.get_chat_contacts().row_count();
    app.set_chat_friend_open(true);
    app.invoke_chat_add_friend("https://example.invalid/ren".into(), true);
    assert!(app.get_chat_friend_open());
    assert!(app.get_chat_friend_error().contains("friend link"));
    assert_eq!(app.get_chat_active_id(), "alex");
    app.invoke_chat_add_friend("flint://friend/REN".into(), true);
    assert!(!app.get_chat_friend_open());
    assert!(app.get_chat_friend_error().is_empty());
    assert_eq!(app.get_chat_active_id(), "ren");
    assert_eq!(app.get_chat_contacts().row_count(), count);
    app.invoke_chat_add_contact("  New Contact  ".into());
    assert_eq!(app.get_chat_contacts().row_count(), count + 1);
    assert_eq!(app.get_chat_messages().row_count(), 0);
}

#[test]
fn failed_profile_load_clears_previous_peers_identity() {
    let (app, _runtime) = chat();
    app.set_peer_profile_request(i32::MAX);
    app.set_peer_profile_name("previous peer".into());
    app.set_peer_profile_bio("private".into());
    app.set_peer_profile_has_picture(true);
    app.invoke_chat_view_profile("ren".into());
    assert_eq!(app.get_peer_profile_request(), i32::MIN);
    assert_eq!(app.get_peer_profile_contact(), "ren");
    assert!(app.get_peer_profile_open() && !app.get_peer_profile_loading());
    assert!(app.get_peer_profile_error().contains("connected account"));
    assert!(app.get_peer_profile_name().is_empty());
    assert!(app.get_peer_profile_bio().is_empty());
    assert!(!app.get_peer_profile_has_picture());
}
