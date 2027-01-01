use crate::{profile, AppWindow};
use serde_json::{json, Value};
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::rc::Rc;

struct Headless;
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn window() -> AppWindow {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    AppWindow::new().unwrap()
}

fn saved(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn rejected_names_do_not_replace_the_last_save_or_reach_account_sync() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account/profile.json");
    let app = window();
    profile::setup_at(&app, path.clone());
    let names = Rc::new(RefCell::new(Vec::new()));
    let record = names.clone();
    app.on_profile_sync_name(move |name| record.borrow_mut().push(name.to_string()));
    let valid = "\u{141}".repeat(64);
    app.invoke_profile_name_edited(valid.clone().into());
    assert_eq!(app.get_profile_name_count(), 64);
    assert_eq!(app.get_profile_initial(), "\u{141}");
    assert!(app.get_profile_name_valid());
    for name in ["  ".to_owned(), "x\ny".into(), "a".repeat(65)] {
        app.invoke_profile_name_edited(name.into());
        assert!(!app.get_profile_name_valid());
        assert!(!app.get_profile_feedback().is_empty());
        assert_eq!(saved(&path)["username"], valid);
        assert_eq!(app.get_profile_preview_name().as_str(), valid);
    }
    assert_eq!(*names.borrow(), vec![valid]);
    assert!(!path.with_extension("json.tmp").exists());
}

#[test]
fn invalid_email_keeps_editor_open_and_valid_email_is_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let app = window();
    profile::setup_at(&app, path.clone());
    app.set_profile_account_dialog("email".into());
    for invalid in ["a@.test", "abc@bad.", "a @b.test", "@b.test", "a@b@c.test"] {
        app.invoke_profile_email_edited(invalid.into());
        assert_eq!(app.get_profile_account_dialog(), "email");
        assert!(!app.get_profile_account_error().is_empty());
        assert!(!path.exists());
    }
    app.invoke_profile_email_edited("  a@b.test  ".into());
    assert!(app.get_profile_account_dialog().is_empty());
    assert_eq!(app.get_profile_email(), "a@b.test");
    assert_eq!(saved(&path)["email"], "a@b.test");
}

#[test]
fn invalid_gradient_draft_preserves_previous_palette_until_corrected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let app = window();
    profile::setup_at(&app, path.clone());
    app.invoke_profile_select_palette(4);
    let initial = saved(&path);
    assert_eq!(initial["primary"], "#06d6a0");
    assert_eq!(initial["secondary"], "#a2ef92");
    app.invoke_profile_choose_color();
    app.invoke_profile_color_edited(0, "#FFaa00".into());
    app.invoke_profile_color_edited(1, "#zz0000".into());
    app.invoke_profile_colors_applied();
    assert!(app.get_profile_color_dialog());
    assert!(!app.get_profile_color_error().is_empty());
    assert_eq!(saved(&path), initial);
    app.invoke_profile_color_edited(1, "#123456".into());
    assert!(app.get_profile_color_error().is_empty());
    app.invoke_profile_colors_applied();
    assert!(!app.get_profile_color_dialog());
    let committed = saved(&path);
    assert_eq!(committed["palette"], -1);
    assert_eq!(committed["primary"], "#ffaa00");
    assert_eq!(committed["secondary"], "#123456");
    app.invoke_profile_color_edited(0, "#654321".into());
    app.invoke_profile_colors_applied();
    assert_eq!(saved(&path), committed);
}

#[test]
fn channel_edits_reject_nonfinite_and_invalid_addresses_then_round_and_clamp() {
    let dir = tempfile::tempdir().unwrap();
    let app = window();
    let path = dir.path().join("profile.json");
    profile::setup_at(&app, path.clone());
    app.invoke_profile_choose_color();
    app.invoke_profile_color_edited(0, "#123456".into());
    app.invoke_profile_color_edited(1, "#abcdef".into());
    for (index, channel, value) in [
        (-1, 0, 0.),
        (2, 1, 1.),
        (1, 3, 10.),
        (0, 0, f32::NAN),
        (1, 2, f32::INFINITY),
    ] {
        app.invoke_profile_channel_edited(index, channel, value);
        assert_eq!(app.get_profile_draft_primary_hex(), "#123456");
        assert_eq!(app.get_profile_draft_secondary_hex(), "#abcdef");
    }
    app.invoke_profile_channel_edited(0, 0, 256.);
    app.invoke_profile_channel_edited(0, 1, 2.6);
    app.invoke_profile_channel_edited(1, 2, -10.);
    assert_eq!(app.get_profile_draft_primary_hex(), "#ff0356");
    assert_eq!(app.get_profile_draft_secondary_hex(), "#abcd00");
    assert!(!path.exists());
    app.invoke_profile_colors_applied();
    assert_eq!(saved(&path)["primary"], "#ff0356");
    assert_eq!(saved(&path)["secondary"], "#abcd00");
}

#[test]
fn presence_commits_do_not_republish_unchanged_appearance() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let app = window();
    profile::setup_at(&app, path.clone());
    let appearances = Rc::new(Cell::new(0));
    let calls = appearances.clone();
    app.on_profile_sync_appearance(move |_, _, _| calls.set(calls.get() + 1));
    let statuses = Rc::new(RefCell::new(Vec::new()));
    let record = statuses.clone();
    app.on_profile_sync_presence(move |status| record.borrow_mut().push(status));
    for status in [-1, 4] {
        app.invoke_profile_select_status(status);
    }
    app.invoke_profile_select_palette(-1);
    app.invoke_profile_select_palette(7);
    app.invoke_profile_select_style(3);
    assert!(!path.exists());
    app.invoke_profile_select_style(0);
    app.invoke_profile_select_status(3);
    app.invoke_profile_select_status(0);
    assert_eq!(appearances.get(), 1);
    assert_eq!(*statuses.borrow(), vec![3, 0]);
    assert_eq!(saved(&path)["status"], 0);
    app.invoke_profile_select_style(1);
    assert_eq!(appearances.get(), 2);
}

#[test]
fn saved_missing_images_fall_back_without_overwriting_local_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let input = json!({"username":"prior","picture":dir.path().join("absent.png"),
        "background":dir.path().join("missing.png"),"style":2,"palette":999,"status":-1});
    fs::write(&path, input.to_string()).unwrap();
    let app = window();
    profile::setup_at(&app, path.clone());
    assert_eq!(app.get_profile_style(), 1);
    assert_eq!(app.get_profile_palette(), 0);
    assert_eq!(app.get_profile_status(), 0);
    assert!(app.get_profile_feedback().contains("gradient"));
    assert_eq!(saved(&path), input);
}

#[test]
fn account_fields_supersede_cached_identity_and_never_resync_existing_server_style() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    fs::write(
        &path,
        json!({"username":"prior","email":"a@b.test","secondary":"#abc123"}).to_string(),
    )
    .unwrap();
    let user = serde_json::from_value(json!({
        "id":"00000000-0000-4000-8000-000000000001", "username":"peer","display_name":"Sam Miller",
        "pill_style":5,"accent_color":"#132435","pill_secondary_color":"bad",
        "banner_storage_id":"00000000-0000-4000-8000-000000000002"
    }))
    .unwrap();
    let app = window();
    let syncs = Rc::new(Cell::new(0));
    let calls = syncs.clone();
    app.on_profile_sync_appearance(move |_, _, _| calls.set(calls.get() + 1));
    profile::setup_account(&app, path, Some(&user));
    assert_eq!(app.get_profile_preview_name(), "Sam Miller");
    assert!(app.get_profile_email().is_empty());
    assert_eq!(app.get_profile_style(), 2);
    assert_eq!(app.get_profile_palette(), -1);
    assert_eq!(
        app.get_profile_custom_primary(),
        slint::Color::from_rgb_u8(0x13, 0x24, 0x35)
    );
    assert_eq!(
        app.get_profile_custom_secondary(),
        slint::Color::from_rgb_u8(0xab, 0xc1, 0x23)
    );
    assert_eq!(syncs.get(), 0);
}

#[test]
fn unavailable_profile_directory_shows_transient_state_and_recovers_on_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("account");
    fs::write(&parent, b"blocked").unwrap();
    let path = parent.join("profile.json");
    let app = window();
    profile::setup_at(&app, path.clone());
    app.invoke_profile_select_status(2);
    assert_eq!(app.get_profile_status(), 2);
    assert!(app.get_profile_feedback().contains("could not be saved"));
    assert_eq!(fs::read(&parent).unwrap(), b"blocked");
    fs::remove_file(&parent).unwrap();
    app.invoke_profile_name_edited("Recovery".into());
    assert!(app.get_profile_feedback().is_empty());
    assert_eq!(saved(&path)["status"], 2);
    assert_eq!(saved(&path)["username"], "Recovery");
}
