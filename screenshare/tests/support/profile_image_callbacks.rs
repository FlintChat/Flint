use crate::{profile, AppWindow, ProfileRendering};
use serde_json::{json, Value};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use crate::artwork_window::window;

#[cfg(target_os = "linux")]
#[path = "profile_picker_linux.rs"]
mod linux_picker;

fn snapshot(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn png(file: &Path, width: u32, height: u32, color: [u8; 4]) {
    image::RgbaImage::from_pixel(width, height, image::Rgba(color))
        .save_with_format(file, image::ImageFormat::Png)
        .unwrap();
}

fn pixel(image: &slint::Image, x: u32, y: u32) -> [u8; 4] {
    let buffer = image.to_rgba8().unwrap();
    let pixel = buffer.as_slice()[(y * buffer.width() + x) as usize];
    [pixel.r, pixel.g, pixel.b, pixel.a]
}

#[derive(Debug, PartialEq)]
enum Change {
    Sync(PathBuf, bool),
    Appearance(i32, String, String),
    Remove,
}

fn changes(app: &AppWindow) -> Rc<RefCell<Vec<Change>>> {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = calls.clone();
    app.on_profile_sync_image(move |path, banner| {
        record
            .borrow_mut()
            .push(Change::Sync(PathBuf::from(path.as_str()), banner));
    });
    let record = calls.clone();
    app.on_profile_sync_appearance(move |style, primary, secondary| {
        record.borrow_mut().push(Change::Appearance(
            style,
            primary.to_string(),
            secondary.to_string(),
        ));
    });
    let record = calls.clone();
    app.on_profile_sync_remove_picture(move || record.borrow_mut().push(Change::Remove));
    calls
}

#[test]
fn downloaded_avatar_survives_source_cleanup_and_the_next_application_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account/profile.json");
    let source = dir.path().join("download");
    let red = [210, 12, 31, 255];
    png(&source, 512, 512, red);
    let app = window();
    profile::setup_at(&app, path.clone());
    let writes = changes(&app);

    app.invoke_profile_image_loaded(source.to_string_lossy().as_ref().into(), false);
    assert!(app.get_profile_feedback().is_empty());
    assert!(app.get_profile_has_picture());
    assert_eq!(pixel(&app.get_profile_picture(), 256, 256), red);
    let mini = app.get_profile_small_picture();
    assert_eq!(mini.size().width, 128);
    assert_eq!(mini.size().height, 128);
    assert_eq!(pixel(&mini, 64, 64), red);
    assert_eq!(pixel(&mini, 0, 0)[3], 0);
    let saved = snapshot(&path);
    let owned = PathBuf::from(saved["picture"].as_str().unwrap());
    assert_eq!(owned.parent().unwrap(), dir.path().join("account/images"));
    assert!(owned.is_file());
    assert_eq!(saved["has_picture"], true);
    assert!(saved["background"].is_null());
    fs::remove_file(source).unwrap();
    assert!(writes.borrow().is_empty());
    drop(app);
    let reopened = AppWindow::new().unwrap();
    profile::setup_at(&reopened, path);
    assert!(reopened.get_profile_feedback().is_empty());
    assert_eq!(pixel(&reopened.get_profile_small_picture(), 64, 64), red);
}

#[test]
fn remote_banner_and_avatar_clears_are_independent_and_do_not_echo_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let avatar = dir.path().join("avatar.png");
    let banner = dir.path().join("banner.png");
    png(&avatar, 48, 48, [145, 55, 17, 255]);
    png(&banner, 1280, 320, [14, 33, 99, 255]);
    fs::write(
        &path,
        json!({"picture":avatar, "has_picture":true}).to_string(),
    )
    .unwrap();
    let app = window();
    profile::setup_at(&app, path.clone());
    let writes = changes(&app);

    app.invoke_profile_image_loaded(banner.to_string_lossy().as_ref().into(), true);
    let background = app.get_profile_background_picture();
    assert_eq!(background.size().width, 1280);
    assert_eq!(background.size().height, 320);
    assert_eq!(pixel(&background, 640, 160), [14, 33, 99, 255]);
    assert_eq!(
        pixel(&app.get_profile_small_picture(), 24, 24),
        [145, 55, 17, 255]
    );
    let first = snapshot(&path);
    assert_eq!(first["picture"], json!(avatar));
    assert_ne!(first["background"], json!(banner));
    let owned = PathBuf::from(first["background"].as_str().unwrap());
    assert_eq!(owned.parent().unwrap(), dir.path().join("images"));
    assert!(owned.is_file());

    app.invoke_profile_image_loaded("".into(), false);
    assert!(!app.get_profile_has_picture());
    assert_eq!(app.get_profile_picture().size().width, 0);
    assert_eq!(app.get_profile_small_picture().size().width, 0);
    assert_eq!(
        pixel(&app.get_profile_background_picture(), 640, 160),
        [14, 33, 99, 255]
    );
    let second = snapshot(&path);
    assert!(second["picture"].is_null());
    assert_eq!(second["background"], json!(owned));

    app.invoke_profile_image_loaded("".into(), true);
    assert_eq!(app.get_profile_background_picture().size().width, 0);
    assert!(snapshot(&path)["background"].is_null());
    assert!(writes.borrow().is_empty());
}

#[test]
fn local_removal_requests_remote_deletion_and_persists_without_touching_originals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let avatar = dir.path().join("avatar.png");
    let banner = dir.path().join("banner.png");
    png(&avatar, 12, 12, [120, 45, 80, 255]);
    png(&banner, 32, 8, [50, 20, 40, 255]);
    let original = fs::read(&avatar).unwrap();
    fs::write(
        &path,
        json!({"picture":avatar, "background":banner,"style":2}).to_string(),
    )
    .unwrap();
    let app = window();
    profile::setup_at(&app, path.clone());
    assert!(app.get_profile_has_picture());
    let removals = Rc::new(std::cell::Cell::new(0));
    let count = removals.clone();
    app.on_profile_sync_remove_picture(move || count.set(count.get() + 1));
    app.invoke_profile_remove_picture();
    assert_eq!(removals.get(), 1);
    assert!(!app.get_profile_has_picture());
    assert_eq!(app.get_profile_small_picture().size().width, 0);
    let data = snapshot(&path);
    assert_eq!(data["picture"], Value::Null);
    assert_eq!(data["has_picture"], false);
    assert_eq!(data["background"], json!(banner));
    assert_eq!(data["style"], 2);
    assert_eq!(fs::read(avatar).unwrap(), original);
    let reopened = AppWindow::new().unwrap();
    profile::setup_at(&reopened, path);
    assert!(!reopened.get_profile_has_picture());
    assert_eq!(reopened.get_profile_small_picture().size().width, 0);
    assert_eq!(reopened.get_profile_style(), 2);
    assert_eq!(
        pixel(&reopened.get_profile_background_picture(), 8, 4),
        [50, 20, 40, 255]
    );
}

#[test]
fn unreadable_download_does_not_replace_a_good_picture_or_its_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let original = dir.path().join("old.png");
    png(&original, 32, 32, [55, 88, 123, 255]);
    let bytes = json!({"picture":original,"username":"peer"}).to_string();
    fs::write(&path, &bytes).unwrap();
    let app = window();
    profile::setup_at(&app, path.clone());
    let writes = changes(&app);
    let incoming = dir.path().join("incoming.png");
    for corrupt in [false, true] {
        if corrupt {
            fs::write(&incoming, b"not a PNG").unwrap();
        }
        app.invoke_profile_image_loaded(incoming.to_string_lossy().as_ref().into(), false);
        assert!(!app.get_profile_feedback().is_empty());
        assert!(app.get_profile_has_picture());
        assert_eq!(
            pixel(&app.get_profile_picture(), 10, 10),
            [55, 88, 123, 255]
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        assert!(!dir.path().join("images").exists());
    }
    app.invoke_profile_image_loaded("".into(), false);
    assert!(app.get_profile_feedback().is_empty());
    assert!(!app.get_profile_has_picture());
    assert!(writes.borrow().is_empty());
}

#[test]
fn metadata_save_failure_keeps_received_picture_for_the_next_successful_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let temporary = path.with_extension("json.tmp");
    let source = dir.path().join("source.png");
    png(&source, 512, 512, [31, 42, 63, 255]);
    let app = window();
    profile::setup_at(&app, path.clone());
    fs::create_dir(&temporary).unwrap();
    app.invoke_profile_image_loaded(source.to_string_lossy().as_ref().into(), false);
    assert!(app.get_profile_has_picture());
    assert_eq!(pixel(&app.get_profile_picture(), 45, 30), [31, 42, 63, 255]);
    assert!(app.get_profile_feedback().contains("could not be saved"));
    assert!(!path.exists());
    fs::remove_dir(&temporary).unwrap();
    fs::remove_file(source).unwrap();
    app.invoke_profile_select_status(2);
    assert!(app.get_profile_feedback().is_empty());
    let data = snapshot(&path);
    assert_eq!(data["status"], 2);
    assert!(Path::new(data["picture"].as_str().unwrap()).is_file());
    assert_eq!(data["has_picture"], true);
}

#[test]
fn legacy_profile_migrates_only_artwork_missing_from_the_account() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let avatar = dir.path().join("avatar.png");
    let banner = dir.path().join("banner.png");
    png(&avatar, 12, 12, [200, 30, 45, 255]);
    png(&banner, 64, 16, [80, 50, 15, 255]);
    let local = json!({"username":"prior","email":"cached@example.invalid","picture":avatar,
        "background":banner,"style":2,"palette":-1,"primary":"#AB1234","secondary":"#abcDEF"});
    fs::write(&path, local.to_string()).unwrap();
    let first = window();
    let storage_id = "00000000-0000-4000-8000-000000000002";
    for (has_avatar, has_banner) in [(false, false), (true, false), (false, true), (true, true)] {
        let user = serde_json::from_value(json!({
            "id":"00000000-0000-4000-8000-000000000001","username":"peer","display_name":"Sam",
            "avatar_storage_id":has_avatar.then_some(storage_id),
            "banner_storage_id":has_banner.then_some(storage_id)
        }))
        .unwrap();
        let app = AppWindow::new().unwrap();
        let writes = changes(&app);
        profile::setup_account(&app, path.clone(), Some(&user));
        assert_eq!(app.get_profile_preview_name(), "Sam");
        assert!(app.get_profile_email().is_empty());
        assert_eq!(app.get_profile_style(), 2);
        let mut expected = vec![Change::Appearance(2, "#ab1234".into(), "#abcdef".into())];
        if !has_banner {
            expected.push(Change::Sync(banner.clone(), true));
        }
        if !has_avatar {
            expected.push(Change::Sync(avatar.clone(), false));
        }
        assert_eq!(*writes.borrow(), expected);
        assert_eq!(snapshot(&path), local);
    }

    let remote = serde_json::from_value(json!({
        "id":"00000000-0000-4000-8000-000000000001","username":"peer","display_name":"Sam",
        "pill_style":1,"accent_color":"#132435","pill_secondary_color":"#abc123"
    }))
    .unwrap();
    let writes = changes(&first);
    profile::setup_account(&first, path, Some(&remote));
    assert!(writes.borrow().is_empty());
    assert_eq!(first.get_profile_style(), 1);
    assert_eq!(
        first.get_profile_secondary(),
        slint::Color::from_rgb_u8(0xab, 0xc1, 0x23)
    );
}

#[test]
fn losing_a_saved_avatar_reports_the_problem_without_overwriting_its_reference() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let data = json!({"picture":dir.path().join("missing.png"),"username":"Anna","style":1});
    fs::write(&path, data.to_string()).unwrap();
    let app = window();
    let fallback = app.get_profile_picture();
    profile::setup_at(&app, path.clone());
    assert!(app
        .get_profile_feedback()
        .contains("profile picture is missing"));
    assert_eq!(app.get_profile_picture(), fallback);
    assert_eq!(app.get_profile_preview_name(), "Anna");
    assert_eq!(snapshot(&path), data);
}

#[test]
fn invalid_json_recovers_to_safe_defaults_and_allows_the_next_valid_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    fs::write(&path, b"{").unwrap();
    let app = window();
    profile::setup_at(&app, path.clone());
    assert_eq!(app.get_profile_style(), 1);
    assert_eq!(app.get_profile_status(), 0);
    assert_eq!(fs::read(&path).unwrap(), b"{");
    app.invoke_profile_name_edited("New name".into());
    assert_eq!(snapshot(&path)["username"], "New name");
}

fn striped(width: u32, height: u32) -> slint::Image {
    let mut image = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    for (index, p) in image.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (index as u32 % width, index as u32 / width);
        *p = slint::Rgba8Pixel {
            r: (x * 10) as u8,
            g: (y * 10) as u8,
            b: 120,
            a: 197,
        };
    }
    slint::Image::from_rgba8(image)
}

#[test]
fn circular_profile_images_crop_the_center_and_do_not_mix_cached_sources() {
    let dir = tempfile::tempdir().unwrap();
    let app = window();
    profile::setup_at(&app, dir.path().join("profile.json"));
    let renderer = app.global::<ProfileRendering>();
    let wide = striped(16, 8);
    let initial = renderer.invoke_circle(wide.clone());
    assert_eq!(initial.size().width, 8);
    assert_eq!(initial.size().height, 8);
    assert_eq!(pixel(&initial, 4, 4), [80, 40, 120, 197]);
    assert_eq!(pixel(&initial, 0, 0)[3], 0);
    assert_eq!(renderer.invoke_circle(wide.clone()), initial);
    for height in 9..=22 {
        let tall = renderer.invoke_circle(striped(8, height));
        assert_eq!(pixel(&tall, 4, 4), [40, (height / 2 * 10) as u8, 120, 197]);
    }
    assert_eq!(
        pixel(&renderer.invoke_circle(wide), 4, 4),
        [80, 40, 120, 197]
    );
    assert_eq!(
        renderer.invoke_circle(slint::Image::default()).size().width,
        0
    );
}

#[test]
fn image_pill_keeps_a_center_crop_and_alpha_without_using_the_gradient() {
    let dir = tempfile::tempdir().unwrap();
    let app = window();
    profile::setup_at(&app, dir.path().join("profile.json"));
    let renderer = app.global::<ProfileRendering>();
    let red = slint::Color::from_rgb_u8(255, 0, 0);
    let pill = renderer.invoke_pill(striped(20, 12), red, red, 16., 8.);
    // The center samples the input's middle (100,60,120), darkened for text contrast.
    assert_eq!(pixel(&pill, 8, 4), [62, 37, 74, 197]);
    assert_eq!(pixel(&pill, 0, 0)[3], 0);
    let invisible = slint::Image::from_rgba8(slint::SharedPixelBuffer::new(8, 8));
    let fallback = renderer.invoke_pill(invisible, red, red, 16., 8.);
    assert_eq!(pixel(&fallback, 8, 4), [255, 0, 0, 255]);
}
