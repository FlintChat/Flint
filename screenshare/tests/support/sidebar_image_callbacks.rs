use super::*;
use crate::artwork_window::window;
use serde_json::{json, Value};

fn wait(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "sidebar worker did not publish its result"
        );
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Opening the destination to poll for new bytes can block MoveFileExW on Windows.
// Observe the real worker result first, then open the persisted file exactly once.
pub(crate) fn tracked_sidebar(
    app: &AppWindow,
    path: PathBuf,
    picker: impl FnMut() -> Option<PathBuf> + Send + 'static,
) -> (Timer, impl Fn() -> bool) {
    let (tx, rx) = mpsc::channel();
    let timer = setup_worker(app, path, picker, move |result| {
        let _ = tx.send(result.clone());
    });
    let completed = move || match rx.try_recv() {
        Ok(Ok(())) => true,
        Ok(Err(error)) => panic!("sidebar save failed: {error}"),
        Err(mpsc::TryRecvError::Empty) => false,
        Err(mpsc::TryRecvError::Disconnected) => panic!("sidebar timer stopped before saving"),
    };
    (timer, completed)
}

#[cfg(windows)]
#[test]
fn locked_destination_reports_failure_and_preserves_previous_preferences() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let file = png(dir.path(), 8, 16);
    let original = json!({"path":file,"enabled":true});
    let original_bytes = serde_json::to_vec(&original).unwrap();
    std::fs::write(&path, &original_bytes).unwrap();
    let app = window();
    let _timer = setup(&app, path.clone());
    let ui = app.global::<SidebarImage>();
    wait(|| ui.get_has_picture());

    // Explicitly deny replacement while a reader owns the old destination.
    let reader = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    ui.invoke_remove();
    wait(|| {
        ui.get_status()
            .contains("Could not save sidebar preferences")
    });
    drop(reader);
    assert_eq!(std::fs::read(&path).unwrap(), original_bytes);
    assert_eq!(read(&path), Some(original));
    assert!(file.is_file());
}

fn png(dir: &Path, width: u32, height: u32) -> PathBuf {
    let file = dir.join("art.png");
    image::RgbaImage::from_pixel(width, height, image::Rgba([20, 30, 40, 120]))
        .save(&file)
        .unwrap();
    file
}

fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[test]
fn selected_image_and_latest_slider_values_are_saved_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let file = png(dir.path(), 64, 16);
    let choice = file.clone();
    let app = window();
    let (_timer, saved) = tracked_sidebar(&app, path.clone(), move || Some(choice.clone()));
    let ui = app.global::<SidebarImage>();
    ui.invoke_choose();
    assert!(ui.get_busy());
    wait(|| !ui.get_busy());
    assert!(ui.get_has_picture() && ui.get_enabled());
    assert_eq!(ui.get_picture().size().width, 64);
    assert_eq!(ui.get_picture().size().height, 16);
    ui.set_size(150.);
    ui.invoke_changed();
    ui.set_size(999.);
    ui.set_offset_x(-800.);
    ui.set_offset_y(500.);
    ui.set_position(3);
    ui.set_opacity(60.);
    ui.invoke_changed();
    let expected = json!({"path":file,"enabled":true,"size":200.0,"position":2,"opacity":60.0,"x":-300.0,"y":300.0});
    wait(saved);
    assert_eq!(read(&path), Some(expected));
    assert!(file.is_file());
}

#[test]
fn removal_wins_over_pending_picker_and_older_saved_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let file = png(dir.path(), 8, 16);
    std::fs::write(&path, json!({"path":file,"enabled":true}).to_string()).unwrap();
    let (send, recv) = mpsc::channel();
    let (invoked, count) = mpsc::channel();
    let app = window();
    let (_timer, saved) = tracked_sidebar(&app, path.clone(), move || {
        invoked.send(()).unwrap();
        recv.recv_timeout(Duration::from_secs(5)).unwrap()
    });
    let ui = app.global::<SidebarImage>();
    ui.invoke_choose();
    ui.invoke_choose();
    count.recv_timeout(Duration::from_secs(5)).unwrap();
    ui.invoke_remove();
    send.send(Some(file.clone())).unwrap();
    wait(|| !ui.get_busy());
    wait(saved);
    let persisted = read(&path).unwrap();
    assert_eq!(persisted["path"], "");
    assert_eq!(persisted["enabled"], false);
    assert!(count.try_recv().is_err());
    assert!(!ui.get_has_picture() && !ui.get_enabled());
    assert!(ui.get_status().is_empty());
    assert!(file.is_file());
}

#[test]
fn cancelling_or_choosing_invalid_art_does_not_replace_current_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    let file = png(dir.path(), 10, 22);
    let damaged = dir.path().join("bad.svg");
    std::fs::write(&damaged, b"broken").unwrap();
    let original = json!({"path":file,"enabled":true,"opacity":125,"position":-2});
    std::fs::write(&path, original.to_string()).unwrap();
    let mut replies = [Some(damaged), None].into_iter();
    let app = window();
    let _timer = setup_with_picker(&app, path.clone(), move || replies.next().unwrap());
    let ui = app.global::<SidebarImage>();
    wait(|| ui.get_has_picture());
    assert_eq!(ui.get_opacity(), 100.);
    assert_eq!(ui.get_position(), 0);
    ui.invoke_choose();
    wait(|| !ui.get_busy());
    assert!(ui.get_status().contains("SVG"));
    ui.invoke_choose();
    wait(|| !ui.get_busy());
    assert!(ui.get_status().is_empty());
    assert!(ui.get_has_picture() && ui.get_enabled());
    assert_eq!(ui.get_picture().size().height, 22);
    assert_eq!(read(&path), Some(original));
}

#[test]
fn missing_saved_file_reports_error_and_valid_replacement_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    std::fs::write(
        &path,
        json!({"path":dir.path().join("gone.png"),"size":70}).to_string(),
    )
    .unwrap();
    let file = png(dir.path(), 4096, 32);
    let app = window();
    let _timer = setup_with_picker(&app, path, move || Some(file.clone()));
    let ui = app.global::<SidebarImage>();
    wait(|| !ui.get_status().is_empty());
    assert!(ui.get_status().contains("unavailable"));
    assert!(!ui.get_has_picture());
    assert_eq!(ui.get_size(), 70.);
    ui.invoke_choose();
    wait(|| !ui.get_busy());
    assert!(ui.get_status().is_empty() && ui.get_enabled());
    let size = ui.get_picture().size();
    assert_eq!((size.width, size.height), (2048, 16));
}

#[test]
fn save_failure_is_reported_without_discarding_the_published_image() {
    let dir = tempfile::tempdir().unwrap();
    let file = png(dir.path(), 32, 16);
    let path = dir.path().join("prefs.json");
    std::fs::create_dir(&path).unwrap();
    let app = window();
    let _timer = setup_with_picker(&app, path.clone(), move || Some(file.clone()));
    let ui = app.global::<SidebarImage>();
    ui.invoke_choose();
    wait(|| !ui.get_busy());
    wait(|| ui.get_status().contains("Could not save"));
    assert!(ui.get_enabled() && ui.get_has_picture());
    assert!(path.is_dir());
}

#[test]
fn oversized_input_is_rejected_before_decoder_and_svg_scale_preserves_aspect() {
    let dir = tempfile::tempdir().unwrap();
    let huge = dir.path().join("oversize.png");
    std::fs::File::create(&huge)
        .unwrap()
        .set_len(25 * 1024 * 1024 + 1)
        .unwrap();
    assert!(decode(&huge).unwrap_err().contains("25 MB"));
    let svg = dir.path().join("wide.SVG");
    std::fs::write(&svg,r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="128"><rect width="4096" height="128" fill="blue"/></svg>"#).unwrap();
    let pixels = decode(&svg).unwrap();
    assert_eq!(pixels.dimensions(), (2048, 64));
    assert_eq!(pixels.get_pixel(1024, 32).0, [0, 0, 255, 255]);
}
