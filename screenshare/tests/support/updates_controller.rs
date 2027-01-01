use super::*;
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use std::{cell::Cell, collections::VecDeque, rc::Rc, sync::atomic::AtomicUsize, time::Instant};

struct Headless(Rc<Cell<Duration>>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

fn window() -> (AppWindow, Rc<Cell<Duration>>) {
    let time = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless(time.clone()))).unwrap();
    (AppWindow::new().unwrap(), time)
}

fn pump_until(time: &Cell<Duration>, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "update controller stalled");
        time.set(time.get() + Duration::from_millis(51));
        slint::platform::update_timers_and_animations();
        std::thread::yield_now();
    }
}

fn finish(app: &AppWindow, time: &Cell<Duration>) {
    pump_until(time, || !app.get_updates_scanning());
    assert!(!app.get_updates_installing());
}

struct Script {
    replies: Mutex<VecDeque<Result<CheckResult, String>>>,
    checks: AtomicUsize,
    installs: AtomicUsize,
    before_commit: Option<Mutex<mpsc::Receiver<()>>>,
}

impl Script {
    fn new(replies: impl IntoIterator<Item = Result<CheckResult, String>>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            checks: AtomicUsize::new(0),
            installs: AtomicUsize::new(0),
            before_commit: None,
        }
    }
}

impl UpdateChecker for Script {
    fn check(&self, installed: &str) -> Result<CheckResult, String> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        if installed != env!("CARGO_PKG_VERSION") {
            return Err("wrong local version".into());
        }
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err("unexpected extra check".into()))
    }

    fn install(&self, approve: &dyn Fn() -> bool) -> Result<(), String> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = &self.before_commit {
            gate.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .map_err(|_| "commit gate timed out")?;
        }
        if !approve() {
            return Err("handoff denied".into());
        }
        Ok(())
    }
}

fn available() -> Result<CheckResult, String> {
    Ok(CheckResult::Available("2.0.0".into()))
}

#[test]
fn unavailable_profile_reports_the_same_failure_on_manual_retry_without_restarting() {
    let (app, time) = window();
    let runtime =
        setup_with_activity_guard(&app, Arc::new(|| false), Some("profile locked".into()));
    let reason = "Native updates unavailable: profile locked";
    assert_eq!(app.get_updates_status(), reason);
    app.invoke_updates_install();
    assert!(app.get_updates_scanning());
    finish(&app, &time);
    assert_eq!(app.get_updates_status(), reason);
    assert!(!app.get_updates_ready());
    assert!(!runtime.restart_requested());
}

#[test]
fn recheck_failure_clears_previous_readiness_and_consent_does_not_survive_retry() {
    let (app, time) = window();
    let script = Arc::new(Script::new([
        available(),
        Err("signature rejected".into()),
        available(),
        Ok(CheckResult::Current),
    ]));
    let runtime = setup_with_checker(&app, script.clone());
    app.invoke_updates_scan();
    finish(&app, &time);
    assert!(app.get_updates_ready());
    assert!(app.get_updates_status().contains("2.0.0"));
    app.invoke_updates_install();
    assert!(!app.get_updates_ready());
    finish(&app, &time);
    assert_eq!(app.get_updates_status(), "signature rejected");
    assert!(!app.get_updates_ready());
    app.invoke_updates_scan();
    finish(&app, &time);
    assert!(app.get_updates_ready());
    app.invoke_updates_install();
    finish(&app, &time);
    assert!(app.get_updates_status().contains(env!("CARGO_PKG_VERSION")));
    assert!(!app.get_updates_ready());
    assert_eq!(script.checks.load(Ordering::SeqCst), 4);
    assert_eq!(script.installs.load(Ordering::SeqCst), 0);
    assert!(!runtime.restart_requested());
}

#[test]
fn consent_during_a_call_never_authorizes_install_even_if_the_call_ends_during_scan() {
    let (app, time) = window();
    let script = Arc::new(Script::new([available(), available()]));
    let runtime = setup_with_checker(&app, script.clone());
    app.set_call_active(true);
    app.invoke_updates_install();
    app.invoke_updates_install();
    assert!(!app.get_updates_installing());
    finish(&app, &time);
    assert!(app.get_updates_status().contains("after the call"));
    app.invoke_updates_install();
    app.set_call_active(false);
    finish(&app, &time);
    assert!(app.get_updates_ready());
    assert!(app.get_updates_status().contains("verified and ready"));
    assert_eq!(script.checks.load(Ordering::SeqCst), 2);
    assert_eq!(script.installs.load(Ordering::SeqCst), 0);
    assert!(!runtime.restart_requested());
}

#[test]
fn transfer_blocks_initial_click_and_call_starting_during_scan_blocks_preparation() {
    let (app, time) = window();
    let script = Arc::new(Script::new([available()]));
    let active = Arc::new(AtomicBool::new(true));
    let guard = active.clone();
    let runtime = setup_with_checker_and_activity_guard(
        &app,
        script.clone(),
        Arc::new(move || guard.load(Ordering::SeqCst)),
    );
    app.invoke_updates_install();
    assert!(!app.get_updates_scanning());
    assert!(app.get_updates_status().contains("active transfer"));
    active.store(false, Ordering::SeqCst);
    app.invoke_updates_install();
    assert!(app.get_updates_installing());
    app.set_call_active(true);
    finish(&app, &time);
    assert!(app.get_updates_ready());
    assert!(app.get_updates_status().contains("after the call"));
    assert_eq!(script.checks.load(Ordering::SeqCst), 1);
    assert_eq!(script.installs.load(Ordering::SeqCst), 0);
    assert!(!runtime.restart_requested());
}

#[test]
fn final_guard_denies_transfer_race_then_explicit_retry_joins_one_check_and_freezes_restart() {
    let (app, time) = window();
    let (release, gate) = mpsc::channel();
    let mut script = Script::new([available(), available()]);
    script.before_commit = Some(Mutex::new(gate));
    let script = Arc::new(script);
    let active = Arc::new(AtomicBool::new(false));
    let guard = active.clone();
    let runtime = setup_with_checker_and_activity_guard(
        &app,
        script.clone(),
        Arc::new(move || guard.load(Ordering::SeqCst)),
    );
    app.invoke_updates_install();
    pump_until(&time, || script.installs.load(Ordering::SeqCst) == 1);
    active.store(true, Ordering::SeqCst);
    release.send(()).unwrap();
    finish(&app, &time);
    assert_eq!(app.get_updates_status(), "handoff denied");
    assert!(!app.get_updates_ready());
    assert!(!app.get_updates_restarting());
    assert!(!runtime.restart_requested());

    active.store(false, Ordering::SeqCst);
    app.invoke_updates_scan();
    app.invoke_updates_scan();
    app.invoke_updates_install();
    app.invoke_updates_install();
    release.send(()).unwrap();
    finish(&app, &time);
    assert!(app.get_updates_restarting());
    assert!(runtime.restart_requested());
    assert!(app.get_updates_status().contains("Restarting"));
    app.invoke_updates_install();
    app.invoke_updates_scan();
    assert!(!app.get_updates_scanning());
    assert!(!app.get_updates_installing());
    assert_eq!(script.checks.load(Ordering::SeqCst), 2);
    assert_eq!(script.installs.load(Ordering::SeqCst), 2);
}

fn cached() -> Stage {
    Stage {
        version: "2.0.0".into(),
        id: uuid::Uuid::from_u128(1),
        rollback: Some(uuid::Uuid::from_u128(2)),
    }
}

#[test]
fn terminal_or_incomplete_fresh_reply_never_downloads_or_returns_cached_stage() {
    for (reply, reason) in [
        (serde_json::json!({"status":"up-to-date"}), None),
        (
            serde_json::json!({"status":"source-unavailable"}),
            Some("No trusted update source"),
        ),
        (
            serde_json::json!({"status":"incompatible"}),
            Some("different installed version"),
        ),
        (
            serde_json::json!({"status":"available"}),
            Some("Missing update version"),
        ),
        (
            serde_json::json!({"status":"downloaded"}),
            Some("Unexpected update helper response"),
        ),
    ] {
        let result = latest_stage("1.0.0", Some(cached()), |action| {
            assert_eq!(action, "check");
            Ok(reply.clone())
        });
        match (result, reason) {
            (Ok((CheckResult::Current, None)), None) => (),
            (Err(error), Some(reason)) => assert!(error.contains(reason)),
            _ => panic!("unexpected cached stage decision for {reply}"),
        }
    }
}

#[test]
fn new_download_requires_strict_precedence_and_preserves_a_distinct_rollback_id() {
    let release = cached();
    let reply = serde_json::json!({
        "status":"downloaded","version":"2.0.0+build2","stage":release.id,"rollback":release.rollback
    });
    let download = |action: &str| {
        assert_eq!(action, "download");
        Ok(reply.clone())
    };
    assert!(
        matches!(latest_stage("2.0.0+build1", None, download), Err(e) if e.contains("must be newer"))
    );
    let (result, selected) = latest_stage("2.0.0-rc.3", None, download).unwrap();
    assert_eq!(result, CheckResult::Available("2.0.0+build2".into()));
    let stage = selected.unwrap();
    assert_eq!(stage.id, release.id);
    assert_eq!(stage.rollback, release.rollback);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_cache_without_rollback_is_redownloaded_even_when_version_matches() {
    let mut stale = cached();
    stale.rollback = None;
    let mut actions = Vec::new();
    let (_, stage) = latest_stage("1.0.0", Some(stale), |action| {
        actions.push(action.to_string());
        match action {
            "check" => Ok(serde_json::json!({"status":"available","version":"2.0.0"})),
            "download" => Ok(serde_json::json!({"status":"downloaded","version":"2.0.0","stage":uuid::Uuid::from_u128(3),"rollback":uuid::Uuid::from_u128(4)})),
            _ => panic!("unexpected action"),
        }
    }).unwrap();
    assert_eq!(actions, ["check", "download"]);
    let stage = stage.unwrap();
    assert_eq!(stage.id, uuid::Uuid::from_u128(3));
    assert_eq!(stage.rollback, Some(uuid::Uuid::from_u128(4)));
}

#[test]
fn failed_native_recheck_discards_old_stage_and_refuses_installation() {
    let root = tempfile::tempdir().unwrap();
    let checker = NativeChecker {
        helper: root.path().join("missing-updater"),
        install: root.path().to_owned(),
        store: root.path().join("updates"),
        #[cfg(target_os = "linux")]
        profile_name: "test".into(),
        stage: Mutex::new(Some(cached())),
    };
    assert!(checker.check("1.0.0").is_err());
    assert!(checker.stage.lock().unwrap().is_none());
    assert_eq!(
        checker
            .install(&|| panic!("unexpected handoff"))
            .unwrap_err(),
        "Scan and verify an update before installing it."
    );
    assert!(!checker.store.exists());
}

#[test]
fn profile_creation_preserves_existing_data_and_refuses_file_as_parent() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("profiles/default");
    ensure_profile_directories(&path).unwrap();
    let existing = path.join("data");
    std::fs::write(&existing, b"preserve").unwrap();
    ensure_profile_directories(&path).unwrap();
    assert!(ensure_profile_directories(&existing.join("updates")).is_err());
    assert_eq!(std::fs::read(existing).unwrap(), b"preserve");
}
