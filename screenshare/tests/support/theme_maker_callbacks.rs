use super::*;
use serde_json::{json, Value};

#[path = "artwork_window.rs"]
mod artwork_window;
use artwork_window::window;

fn saved(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn invalid_edit_cannot_overwrite_saved_palette_and_dismiss_abandons_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.json");
    let app = window();
    setup(&app, path.clone());
    let editor = app.global::<CustomTheme>();
    editor.invoke_show(0);
    editor.invoke_hex_edited("#112233".into());
    editor.invoke_applied();
    let original = saved(&path);
    editor.invoke_show(0);
    editor.invoke_hex_edited("#334455".into());
    editor.invoke_hex_edited("#broken".into());
    editor.invoke_applied();
    assert!(editor.get_opened() && !editor.get_error().is_empty());
    assert_eq!(
        editor.get_draft().row_data(0),
        Some(Color::from_rgb_u8(51, 68, 85))
    );
    assert_eq!(
        editor.get_palette().row_data(0),
        Some(Color::from_rgb_u8(17, 34, 51))
    );
    assert_eq!(saved(&path), original);
    editor.invoke_dismissed();
    assert!(!editor.get_opened());
    editor.invoke_show(0);
    assert_eq!(editor.get_hex(), "#112233");
    assert!(editor.get_error().is_empty());
}

#[test]
fn channel_edits_clamp_round_and_isolate_the_selected_role() {
    let dir = tempfile::tempdir().unwrap();
    let app = window();
    setup(&app, dir.path().join("theme.json"));
    let editor = app.global::<CustomTheme>();
    editor.invoke_show(-23);
    assert_eq!(editor.get_role(), 0);
    editor.invoke_hex_edited("#AABBCC".into());
    editor.invoke_pick(i32::MAX);
    assert_eq!(editor.get_role(), 4);
    editor.invoke_hex_edited("#102030".into());
    for (channel, value) in [
        (-1, 20.),
        (3, 30.),
        (1, f32::NAN),
        (0, f32::INFINITY),
        (2, f32::NEG_INFINITY),
    ] {
        editor.invoke_channel_edited(channel, value);
        assert_eq!(editor.get_hex(), "#102030");
    }
    editor.invoke_channel_edited(0, -0.6);
    editor.invoke_channel_edited(1, 127.5);
    editor.invoke_channel_edited(2, 450.);
    assert_eq!(editor.get_hex(), "#0080FF");
    editor.invoke_pick(0);
    assert_eq!(editor.get_hex(), "#AABBCC");
    editor.invoke_pick(4);
    assert_eq!(editor.get_hex(), "#0080FF");
}

#[test]
fn switching_builtins_retains_custom_palette_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/theme.json");
    let app = window();
    setup(&app, path.clone());
    let editor = app.global::<CustomTheme>();
    editor.invoke_show(0);
    editor.invoke_preset(42);
    assert_eq!(editor.get_hex(), "#78C7AC");
    editor.invoke_hex_edited(" #0a0b0c ".into());
    editor.invoke_applied();
    assert!(editor.get_active() && !editor.get_opened());
    assert_eq!(editor.get_on_accent(), Color::from_rgb_u8(255, 255, 255));
    let expected = json!(["#0A0B0C", "#111C1A", "#1D2C27", "#E1EEE7", "#A3D9BA"]);
    assert_eq!(
        saved(&path),
        json!({"version":1,"mode":"custom","colors":expected})
    );
    for (index, mode) in [(1, "light"), (0, "dark"), (2, "matugen")] {
        editor.invoke_builtin_selected(index);
        assert!(!editor.get_active());
        let theme = app.global::<Theme>();
        assert_eq!(theme.get_light(), mode == "light");
        assert_eq!(theme.get_matugen(), mode == "matugen");
        assert_eq!(saved(&path)["colors"], expected);
        assert_eq!(saved(&path)["mode"], mode);
    }
    let restored = AppWindow::new().unwrap();
    setup(&restored, path.clone());
    assert!(restored.global::<Theme>().get_matugen());
    let restored_editor = restored.global::<CustomTheme>();
    restored_editor.invoke_selected();
    assert!(restored_editor.get_active());
    assert!(!restored.global::<Theme>().get_matugen());
    assert_eq!(saved(&path)["mode"], "custom");
    restored_editor.invoke_show(0);
    assert_eq!(restored_editor.get_hex(), "#0A0B0C");
    assert!(!path.with_extension("json.tmp").exists());
}

#[test]
fn failed_write_preserves_applied_palette_and_does_not_change_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.json");
    let app = window();
    setup(&app, path.clone());
    let editor = app.global::<CustomTheme>();
    editor.invoke_builtin_selected(1);
    let original = saved(&path);
    std::fs::create_dir(path.with_extension("json.tmp")).unwrap();
    editor.invoke_show(0);
    editor.invoke_hex_edited("#000000".into());
    editor.invoke_applied();
    assert!(editor.get_error().contains("Could not save"));
    assert!(editor.get_opened());
    editor.invoke_dismissed();
    editor.invoke_selected();
    assert!(!editor.get_active());
    assert!(app.get_theme_status().contains("Could not save"));
    app.set_theme_status("".into());
    editor.invoke_builtin_selected(2);
    assert!(app.get_theme_status().contains("Could not save"));
    assert!(app.global::<Theme>().get_light());
    assert!(!app.global::<Theme>().get_matugen());
    assert_eq!(saved(&path), original);
}

#[test]
fn truncated_palette_uses_defaults_for_missing_roles_without_losing_valid_colors() {
    let dir = tempfile::tempdir().unwrap();
    let app = window();
    setup(&app, dir.path().join("theme.json"));
    let editor = app.global::<CustomTheme>();
    editor.set_palette(ModelRc::new(VecModel::from(vec![Color::from_rgb_u8(
        255, 255, 255,
    )])));
    editor.invoke_show(4);
    assert_eq!(editor.get_hex(), "#D4C4F4");
    editor.invoke_applied();
    assert_eq!(editor.get_palette().row_count(), 5);
    assert_eq!(
        editor.get_palette().row_data(0),
        Some(Color::from_rgb_u8(255, 255, 255))
    );
    assert_eq!(editor.get_on_accent(), Color::from_rgb_u8(0, 0, 0));
}
