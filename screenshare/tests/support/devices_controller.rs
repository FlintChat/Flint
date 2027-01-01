use super::*;
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        Platform, WindowAdapter,
    },
    Model,
};
use std::{cell::Cell, fs};

struct Headless;
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn device(id: &str, label: &str) -> Device {
    Device {
        id: id.into(),
        label: label.into(),
    }
}

fn snapshot() -> DeviceSnapshot {
    DeviceSnapshot {
        monitors: vec![
            device("monitor:DP-2", "Studio"),
            device("monitor:DP-1", "Desk"),
        ],
        default_monitor: "monitor:DP-1".into(),
        microphones: vec![
            device("usb:B", "USB microphone"),
            device("usb:A", "Built-in"),
        ],
        default_label: "System microphone".into(),
        cameras: vec![device("camera:B", "Studio"), device("camera:A", "Laptop")],
        #[cfg(target_os = "linux")]
        sinks: vec![device("sink:B", "USB"), device("sink:A", "Analog")],
        #[cfg(target_os = "linux")]
        output_label: "System default · Analog".into(),
    }
}

fn controller(path: &Path) -> (AppWindow, Arc<Mutex<State>>) {
    slint::platform::set_platform(Box::new(Headless)).unwrap();
    let app = AppWindow::new().unwrap();
    let state = Arc::new(Mutex::new(State {
        monitors: vec![],
        microphones: vec![],
        cameras: vec![],
        #[cfg(target_os = "linux")]
        outputs: vec![],
        preferences: load_preferences(path),
    }));
    bind_selection(&app, &state, path);
    (app, state)
}

fn row(items: ModelRc<SharedString>, index: i32) -> SharedString {
    items.row_data(index.try_into().unwrap()).unwrap()
}

#[test]
fn legacy_connector_migrates_only_after_detection_and_survives_reordering_and_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    fs::write(
        &path,
        r#"{"monitor":"DP-2","microphone":"usb:B","camera":"camera:B","output":"sink:B"}"#,
    )
    .unwrap();
    let (app, state) = controller(&path);
    let mut missing = snapshot();
    missing.monitors.clear();
    missing.microphones.clear();
    missing.cameras.clear();
    app.set_devices_loading(true);
    apply_snapshot(&app, &mut state.lock().unwrap(), missing, false);
    assert!(!app.get_devices_loading());
    assert_eq!(row(app.get_monitor_ids(), app.get_monitor_index()), "DP-2");
    assert_eq!(
        row(app.get_microphones(), app.get_microphone_index()),
        "usb:B (unavailable)"
    );
    assert_eq!(
        row(app.get_cameras(), app.get_camera_index()),
        "camera:B (unavailable)"
    );

    apply_snapshot(&app, &mut state.lock().unwrap(), snapshot(), false);
    assert_eq!(
        row(app.get_monitor_ids(), app.get_monitor_index()),
        "monitor:DP-2"
    );
    assert_eq!(row(app.get_monitors(), app.get_monitor_index()), "Studio");
    assert_eq!(
        row(app.get_microphone_ids(), app.get_microphone_index()),
        "usb:B"
    );
    assert_eq!(
        row(app.get_microphones(), app.get_microphone_index()),
        "USB microphone"
    );
    assert_eq!(
        row(app.get_camera_ids(), app.get_camera_index()),
        "camera:B"
    );
    assert_eq!(row(app.get_cameras(), app.get_camera_index()), "Studio");
    #[cfg(target_os = "linux")]
    assert_eq!(row(app.get_audio_outputs(), app.get_output_index()), "USB");
    assert_eq!(
        load_preferences(&path).monitor,
        "DP-2",
        "refresh alone must not rewrite the file"
    );
    app.invoke_camera_selected(0);
    assert_eq!(load_preferences(&path).monitor, "monitor:DP-2");

    let mut changed = snapshot();
    changed.monitors.retain(|d| d.id != "monitor:DP-2");
    changed.microphones.reverse();
    changed.microphones[1].label = "AAA renamed".into();
    apply_snapshot(&app, &mut state.lock().unwrap(), changed, false);
    assert_eq!(
        row(app.get_monitors(), app.get_monitor_index()),
        "monitor:DP-2 (unavailable)"
    );
    assert_eq!(
        row(app.get_microphone_ids(), app.get_microphone_index()),
        "usb:B"
    );
    assert_eq!(
        row(app.get_microphones(), app.get_microphone_index()),
        "AAA renamed"
    );
    assert_eq!(app.get_camera_index(), 0);
}

#[test]
fn status_counts_real_devices_only_and_explains_wayland_sharing() {
    let dir = tempfile::tempdir().unwrap();
    let (app, state) = controller(&dir.path().join("devices.json"));
    for (monitors, mics, wayland, expected) in [
        (false, false, false, "No devices found"),
        (true, false, false, "No microphones found"),
        (false, true, false, "No monitors found"),
        (false, false, true, "No active monitors found"),
        (true, false, true, "Choose a monitor or All monitors"),
        (true, true, false, ""),
    ] {
        let mut data = snapshot();
        if !monitors {
            data.monitors.clear();
            data.default_monitor.clear();
        }
        if !mics {
            data.microphones.clear();
        }
        app.set_devices_loading(true);
        apply_snapshot(&app, &mut state.lock().unwrap(), data, wayland);
        assert!(!app.get_devices_loading());
        assert_eq!(row(app.get_microphones(), 0), "System microphone");
        assert_eq!(app.get_microphone_index(), 0);
        if expected.is_empty() {
            assert!(app.get_device_status().is_empty());
        } else {
            assert!(app.get_device_status().starts_with(expected));
        }
    }
}

#[test]
fn microphone_changes_stop_checks_and_update_live_calls_but_camera_and_monitor_do_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/devices.json");
    let (app, state) = controller(&path);
    apply_snapshot(&app, &mut state.lock().unwrap(), snapshot(), false);
    let stops = Rc::new(Cell::new(0));
    let changes = Rc::new(Cell::new(0));
    let count = stops.clone();
    app.on_microphone_check_toggled(move || count.set(count.get() + 1));
    let count = changes.clone();
    app.on_audio_settings_changed(move || count.set(count.get() + 1));
    app.invoke_microphone_selected(1);
    assert_eq!(app.get_microphone_preferred_id(), "usb:A");
    assert_eq!((stops.get(), changes.get()), (0, 0));

    app.set_call_active(true);
    app.set_microphone_check_active(true);
    let monitor_index = if cfg!(target_os = "linux") { 1 } else { 2 };
    assert_eq!(row(app.get_monitor_ids(), monitor_index), "monitor:DP-2");
    app.invoke_monitor_selected(monitor_index);
    app.invoke_camera_selected(2);
    assert_eq!(app.get_device_status(), "Default camera saved.");
    assert_eq!((stops.get(), changes.get()), (0, 0));
    app.invoke_microphone_selected(2);
    assert_eq!((stops.get(), changes.get()), (1, 1));
    assert_eq!(app.get_microphone_preferred_id(), "usb:B");
    assert_eq!(app.get_device_status(), "Default device saved.");
    let stored = load_preferences(&path);
    assert_eq!(stored.microphone, "usb:B");
    assert_eq!(stored.monitor, "monitor:DP-2");
    assert_eq!(stored.camera, "camera:B");
    assert!(!path.with_extension("json.tmp").exists());
    app.set_microphone_check_active(false);
    app.invoke_microphone_selected(0);
    assert_eq!((stops.get(), changes.get()), (1, 2));
    assert!(app.get_microphone_preferred_id().is_empty());
    assert_eq!(load_preferences(&path).microphone, "");
}

#[test]
fn stale_and_negative_indices_do_not_update_live_audio_or_write_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    let (app, state) = controller(&path);
    app.on_microphone_check_toggled(|| panic!("invalid selection stopped the microphone check"));
    app.on_audio_settings_changed(|| panic!("invalid selection changed the call"));
    app.set_microphone_check_active(true);
    app.set_call_active(true);
    apply_snapshot(&app, &mut state.lock().unwrap(), snapshot(), false);
    app.set_device_status("prior notice".into());
    for index in [-1, i32::MAX] {
        app.invoke_camera_selected(index);
        app.invoke_monitor_selected(index);
        app.invoke_microphone_selected(index);
    }
    assert_eq!(app.get_device_status(), "prior notice");
    assert!(app.get_microphone_preferred_id().is_empty());
    assert!(!path.exists());
}

#[test]
fn failed_atomic_write_preserves_old_preferences_and_reports_session_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    let original = br#"{"camera":"camera:A","microphone":"usb:A"}"#;
    fs::write(&path, original).unwrap();
    fs::create_dir(path.with_extension("json.tmp")).unwrap();
    let (app, state) = controller(&path);
    apply_snapshot(&app, &mut state.lock().unwrap(), snapshot(), false);
    app.invoke_camera_selected(2);
    assert_eq!(
        app.get_device_status(),
        "Could not save the camera preference."
    );
    app.invoke_microphone_selected(2);
    assert_eq!(
        app.get_device_status(),
        "Could not save the device preference."
    );
    assert_eq!(app.get_microphone_preferred_id(), "usb:B");
    apply_snapshot(&app, &mut state.lock().unwrap(), snapshot(), false);
    assert_eq!(
        row(app.get_camera_ids(), app.get_camera_index()),
        "camera:B"
    );
    assert_eq!(
        row(app.get_microphone_ids(), app.get_microphone_index()),
        "usb:B"
    );
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn invalid_preferences_default_only_the_unreadable_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    fs::write(
        &path,
        r#"{"monitor":true,"camera":"kamera-ż","microphone":{"id":"a"},"output":"speaker"}"#,
    )
    .unwrap();
    let stored = load_preferences(&path);
    assert!(stored.microphone.is_empty() && stored.monitor.is_empty());
    assert_eq!(stored.output, "speaker");
    assert_eq!(stored.camera, "kamera-ż");
    fs::write(&path, b"{").unwrap();
    let stored = load_preferences(&path);
    assert!(
        stored.microphone.is_empty()
            && stored.monitor.is_empty()
            && stored.output.is_empty()
            && stored.camera.is_empty()
    );
}

#[test]
fn compositor_reports_skip_unusable_entries_and_read_the_selected_mode() {
    assert!(niri_monitors(&json!([])).is_empty());
    assert!(hyprland_monitors(&json!({})).is_empty());
    let niri = json!({
        "DP-2":{"model":"","current_mode":1,"modes":[{"width":800,"height":600},{"width":2560,"height":1440}]},
        "DP-3":{"current_mode":-1},
        "DP-4":{"current_mode":"0"}
    });
    assert_eq!(
        niri_monitors(&niri),
        [device("DP-2", "DP-2 · DP-2 (2560 × 1440)")]
    );
    let hypr = json!([
        {"name":"off","disabled":true},
        {"name":42},
        {"name":"HDMI-1","disabled":false,"width":1920,"height":1080},
        {"name":"DP-3","width":3840,"height":2160}
    ]);
    assert_eq!(
        hyprland_monitors(&hypr),
        [
            device("HDMI-1", "HDMI-1 (1920 × 1080)"),
            device("DP-3", "DP-3 (3840 × 2160)")
        ]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn pulse_sinks_require_a_nonempty_id_and_default_to_it_when_description_is_missing() {
    let sinks = json!([{"description":"no ID"},{"name":""},{"name":"usb","description":""},{"name":"hdmi","description":"Monitor"}]);
    assert_eq!(
        outputs(&sinks),
        [device("usb", "usb"), device("hdmi", "Monitor")]
    );
    assert!(outputs(&json!({"name":"not a list"})).is_empty());
}

fn detected() -> Discovered {
    use screenshare::{
        audio_devices::InputDevice,
        capture_sources::{Rect, Source},
    };
    let monitor = |name: &str, x| Source {
        id: format!("monitor:{name}"),
        name: name.into(),
        rect: Rect {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        },
    };
    Discovered {
        cameras: vec![device("camera:B", "Studio")],
        monitors: vec![monitor("Desk", -1920), monitor("Studio", 0)],
        windows: vec![("window:8".into(), "Browser".into())],
        microphones: vec![InputDevice {
            id: "usb:B".into(),
            name: "USB microphone".into(),
        }],
        #[cfg(target_os = "linux")]
        default_source: Some("usb:B".into()),
        #[cfg(target_os = "linux")]
        sinks: vec![device("sink:A", "Analog")],
        #[cfg(target_os = "linux")]
        default_sink: "sink:A\n".into(),
    }
}

#[test]
fn discovery_uses_origin_monitor_and_keeps_windows_distinct_from_displays() {
    let list = detected().into_snapshot();
    assert_eq!(list.default_monitor, "monitor:Studio");
    assert_eq!(
        list.monitors,
        [
            device("monitor:Desk", "Desk"),
            device("monitor:Studio", "Studio"),
            device("window:8", "Browser"),
        ]
    );
    assert_eq!(list.microphones, [device("usb:B", "USB microphone")]);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(
            list.default_label,
            "System default microphone · USB microphone"
        );
        assert_eq!(list.output_label, "System default · Analog");
    }

    let mut unplugged = detected();
    unplugged.monitors.clear();
    unplugged.microphones.clear();
    #[cfg(target_os = "linux")]
    unplugged.sinks.clear();
    let list = unplugged.into_snapshot();
    assert_eq!(list.default_monitor, "");
    assert_eq!(list.monitors, [device("window:8", "Browser")]);
    assert_eq!(list.default_label, "System default microphone");
    #[cfg(target_os = "linux")]
    assert_eq!(list.output_label, "System default");
}

// Slint's event loop proxy is process-wide. Queue worker completions locally
// so parallel tests can deliver them on the owning UI thread in a known order.
fn queued_refresh(
    app: &AppWindow,
    state: Arc<Mutex<State>>,
) -> std::sync::mpsc::Receiver<Box<dyn FnOnce() + Send>> {
    let (send, receive) = std::sync::mpsc::channel();
    let owner = std::thread::current().id();
    bind_refresh(
        app,
        state,
        move || {
            assert_ne!(std::thread::current().id(), owner);
            detected()
        },
        move |apply| {
            send.send(apply).unwrap();
            Ok(())
        },
    );
    receive
}

#[test]
fn repeated_refresh_clicks_coalesce_and_pending_scan_honors_new_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    let (app, state) = controller(&path);
    let queue = queued_refresh(&app, state.clone());
    let timeout = std::time::Duration::from_secs(10);
    assert!(app.get_devices_loading());
    let initial = queue.recv_timeout(timeout).unwrap();
    assert!(state.lock().unwrap().cameras.is_empty());
    app.invoke_refresh_devices();
    app.invoke_refresh_devices();
    initial();
    assert!(!app.get_devices_loading());
    assert_eq!(row(app.get_camera_ids(), 1), "camera:B");
    assert_eq!(row(app.get_microphone_ids(), 1), "usb:B");

    app.invoke_refresh_devices();
    assert!(app.get_devices_loading());
    let update = queue.recv_timeout(timeout).unwrap();
    app.invoke_camera_selected(1);
    app.invoke_microphone_selected(1);
    update();
    assert!(!app.get_devices_loading());
    assert_eq!(
        row(app.get_camera_ids(), app.get_camera_index()),
        "camera:B"
    );
    assert_eq!(
        row(app.get_microphone_ids(), app.get_microphone_index()),
        "usb:B"
    );
    assert_eq!(load_preferences(&path).microphone, "usb:B");

    // Dropping the owner closes the last sender once all workers have posted.
    drop(app);
    assert!(matches!(
        queue.recv_timeout(timeout),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
    ));
}

#[test]
fn queued_completion_after_window_teardown_does_not_replace_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("devices.json");
    let (app, state) = controller(&path);
    let weak = app.as_weak();
    let queue = queued_refresh(&app, state.clone());
    let apply = queue
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    drop(app);
    assert!(weak.upgrade().is_none());
    apply();
    let state = state.lock().unwrap();
    assert!(state.cameras.is_empty());
    assert!(state.microphones.is_empty());
    assert!(state.monitors.is_empty());
    assert!(!path.exists());
}
