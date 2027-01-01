use super::*;
use serde_json::{json, Value};
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use std::{cell::Cell, rc::Rc, sync::Mutex, time::Instant};

struct Headless(Rc<Cell<u64>>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.0.get())
    }
}

struct Form {
    app: AppWindow,
    clock: Rc<Cell<u64>>,
    ready: Rc<Cell<u32>>,
    _directory: tempfile::TempDir,
    path: PathBuf,
}

impl Form {
    fn new() -> Self {
        let clock = Rc::new(Cell::new(0));
        slint::platform::set_platform(Box::new(Headless(clock.clone()))).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("login.json");
        let app = AppWindow::new().unwrap();
        let ready = Rc::new(Cell::new(0));
        let count = ready.clone();
        app.on_session_ready(move || count.set(count.get() + 1));
        Self {
            app,
            clock,
            ready,
            _directory: directory,
            path,
        }
    }

    fn enter_login(&self) {
        self.app.set_login_identifier("  fixture  ".into());
        self.app.set_login_password("test input".into());
        self.app.set_login_reveal(true);
        self.app.invoke_login_submitted();
    }

    fn tick(&self) {
        self.clock.set(self.clock.get() + 60);
        slint::platform::update_timers_and_animations();
    }

    fn settle(&self) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.app.get_login_busy() {
            assert!(
                Instant::now() < deadline,
                "login worker did not report its outcome"
            );
            self.tick();
            std::thread::yield_now();
        }
    }

    fn saved(&self) -> Value {
        serde_json::from_slice(&std::fs::read(&self.path).unwrap()).unwrap()
    }

    fn seed(&self, value: Value) {
        std::fs::write(&self.path, serde_json::to_vec(&value).unwrap()).unwrap();
    }
}

struct Unavailable;

impl LoginBackend for Unavailable {
    fn login(&self, _: &str, _: &str) -> Result<(), String> {
        Err("Sign-in unavailable".into())
    }
    fn logout(&self) -> Result<(), String> {
        Err("Local sign-out failed".into())
    }
}

// Exercise the UI contract when sign-in succeeds but the separate storage operation fails.
#[derive(Default)]
struct LocalSession {
    retained: bool,
    feedback: Mutex<Option<String>>,
}

impl LoginBackend for LocalSession {
    fn login(&self, identifier: &str, _: &str) -> Result<(), String> {
        if identifier == "fixture" {
            Ok(())
        } else {
            Err("Wrong account".into())
        }
    }
    fn retained_session(&self) -> bool {
        self.retained
    }
    fn restore_without_marker(&self) -> bool {
        true
    }
    fn restore_on_startup(&self, _: &str, marker: Option<&str>) -> Result<bool, String> {
        if marker.is_some() {
            Err("Unexpected marker".into())
        } else {
            Ok(self.retained)
        }
    }
    fn remembered_session(&self, _: &str) -> Result<Option<String>, String> {
        Err("Storage unavailable".into())
    }
    fn current_name(&self) -> Option<String> {
        Some("Local display name".into())
    }
    fn poll_feedback(&self) -> Option<String> {
        self.feedback.lock().unwrap().take()
    }
}

#[test]
fn login_validates_before_dispatch_and_rejects_duplicate_actions_until_settled() {
    let f = Form::new();
    let app = &f.app;
    let _runtime = setup(app, f.path.clone());
    app.invoke_login_submitted();
    assert!(app.get_login_status().contains("username"));
    app.set_login_identifier("fixture".into());
    app.invoke_login_submitted();
    assert!(app.get_login_status().contains("password"));
    assert!(!app.get_login_busy());
    assert!(!f.path.exists());
    app.set_chat_media_epoch(i32::MAX);
    f.enter_login();
    assert!(app.get_login_busy());
    assert!(app.get_login_password().is_empty());
    assert!(!app.get_login_reveal());
    app.invoke_login_submitted();
    app.invoke_login_signup();
    app.invoke_login_signed_out();
    assert!(!app.get_register_visible());
    assert!(app.get_login_status().is_empty());
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert!(!app.get_login_visible());
    assert_eq!(app.get_chat_media_epoch(), i32::MIN);
    assert_eq!(
        f.saved(),
        json!({"remember":true,"identifier":"fixture","session":"flint-local-demo-v1"})
    );
    app.invoke_login_signup();
    app.invoke_login_submitted();
    assert!(!app.get_register_visible() && !app.get_login_busy());
}

#[test]
fn disabled_remember_ignores_stale_marker_and_overwrites_it_after_login() {
    let f = Form::new();
    f.seed(json!({"remember":false,"identifier":"old","session":"flint-local-demo-v1"}));
    let _runtime = setup(&f.app, f.path.clone());
    assert!(f.app.get_login_identifier().is_empty());
    assert!(!f.app.get_login_busy() && !f.app.get_login_remember());
    f.enter_login();
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert_eq!(
        f.saved(),
        json!({"remember":false,"identifier":"","session":null})
    );
}

#[test]
fn legacy_demo_session_restores_once_and_signout_clears_private_ui_state() {
    let f = Form::new();
    let app = &f.app;
    f.seed(json!({"remember":true,"identifier":"fixture","session":"shareview-local-demo-v1"}));
    let _runtime = setup(app, f.path.clone());
    assert!(app.get_login_busy());
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert!(!app.get_login_visible());
    let cleared = Rc::new(Cell::new(0));
    let calls = cleared.clone();
    app.on_session_cleared(move || calls.set(calls.get() + 1));
    let epoch = app.get_chat_media_epoch();
    app.set_register_password("transient".into());
    app.set_register_reveal(true);
    app.set_chat_friend_open(true);
    app.set_call_open(true);
    app.set_profile_color_dialog(true);
    app.set_profile_account_dialog("account".into());
    app.set_remember_warning("stale".into());
    app.invoke_login_signed_out();
    assert_eq!(cleared.get(), 1);
    assert_eq!(app.get_chat_media_epoch(), epoch.wrapping_add(1));
    assert!(app.get_login_visible());
    assert!(app.get_register_password().is_empty() && !app.get_register_reveal());
    assert!(!app.get_chat_friend_open() && !app.get_call_open());
    assert!(!app.get_profile_color_dialog() && app.get_profile_account_dialog().is_empty());
    assert!(app.get_remember_warning().is_empty());
    assert_eq!(
        f.saved(),
        json!({"remember":true,"identifier":"fixture","session":null})
    );
}

#[test]
fn expired_marker_leaves_sign_in_available_for_manual_retry() {
    let f = Form::new();
    f.seed(json!({"remember":true,"identifier":"fixture","session":"expired"}));
    let _runtime = setup(&f.app, f.path.clone());
    f.settle();
    assert!(f.app.get_login_visible());
    assert_eq!(f.ready.get(), 0);
    assert!(f.app.get_login_status().contains("expired"));
    f.enter_login();
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert!(f.app.get_login_status().is_empty());
}

#[test]
fn failed_sign_in_does_not_overwrite_preferences_or_restore_password() {
    let f = Form::new();
    let old = json!({"remember":true,"identifier":"saved"});
    f.seed(old.clone());
    let _runtime = setup_with_backend(&f.app, f.path.clone(), Arc::new(Unavailable));
    f.enter_login();
    f.settle();
    assert_eq!(f.ready.get(), 0);
    assert!(f.app.get_login_visible());
    assert!(f.app.get_login_password().is_empty() && !f.app.get_login_reveal());
    assert_eq!(f.app.get_login_status(), "Sign-in unavailable");
    assert_eq!(f.saved(), old);
    f.app.invoke_login_recovery();
    assert!(f.app.get_login_status().contains("Password recovery"));
}

#[test]
fn provider_signout_error_disables_restore_even_when_preferences_are_writable() {
    let f = Form::new();
    f.seed(json!({"remember":true,"identifier":"saved","session":"stale"}));
    let _runtime = setup_with_backend(&f.app, f.path.clone(), Arc::new(Unavailable));
    f.settle();
    assert!(f
        .app
        .get_login_status()
        .contains("Saved sign-in is unavailable"));
    f.app.invoke_login_signed_out();
    assert!(!f.app.get_login_remember());
    assert_eq!(f.app.get_login_status(), "Local sign-out failed");
    assert_eq!(
        f.saved(),
        json!({"remember":false,"identifier":"","session":null})
    );
}

#[test]
fn missing_marker_probes_session_then_reports_storage_warning_separately() {
    let f = Form::new();
    std::fs::write(&f.path, b"{broken").unwrap();
    let account = Arc::new(LocalSession::default());
    let _runtime = setup_with_backend(&f.app, f.path.clone(), account.clone());
    assert!(f.app.get_login_busy());
    f.settle();
    assert!(f.app.get_login_visible() && f.app.get_login_status().is_empty());
    assert_eq!(f.ready.get(), 0);
    f.enter_login();
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert_eq!(f.app.get_profile_name(), "Local display name");
    assert!(f.app.get_remember_warning().contains("Storage unavailable"));
    assert_eq!(
        f.saved(),
        json!({"remember":true,"identifier":"fixture","session":null})
    );
    f.app.invoke_login_signed_out();
    *account.feedback.lock().unwrap() = Some("Server revocation pending".into());
    f.tick();
    assert_eq!(f.app.get_login_status(), "Server revocation pending");
}

#[test]
fn retained_session_restores_without_importing_disabled_preference_data() {
    let f = Form::new();
    f.seed(json!({"remember":false,"identifier":"other","session":"stale"}));
    let account = LocalSession {
        retained: true,
        ..Default::default()
    };
    let _runtime = setup_with_backend(&f.app, f.path.clone(), Arc::new(account));
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert!(!f.app.get_login_visible());
    assert_eq!(f.app.get_profile_name(), "Local display name");
    assert!(f.app.get_login_identifier().is_empty());
    assert!(!f.app.get_login_remember());
}

#[test]
fn failed_atomic_replace_warns_and_removes_temporary_preferences() {
    let f = Form::new();
    std::fs::create_dir(&f.path).unwrap();
    let _runtime = setup(&f.app, f.path.clone());
    f.enter_login();
    f.settle();
    assert_eq!(f.ready.get(), 1);
    assert!(f
        .app
        .get_remember_warning()
        .contains("Could not save your login preference"));
    assert!(!f.path.with_extension("json.tmp").exists());
    f.app.invoke_login_signed_out();
    assert!(f.app.get_login_visible());
    assert!(f
        .app
        .get_login_status()
        .contains("could not clear saved sign-in"));
    assert!(f.path.is_dir());
}

#[test]
fn failed_signout_write_removes_old_marker_instead_of_restoring_it_next_time() {
    let f = Form::new();
    f.seed(json!({"remember":true,"identifier":"fixture","session":"flint-local-demo-v1"}));
    let _runtime = setup(&f.app, f.path.clone());
    f.settle();
    assert_eq!(f.ready.get(), 1);
    std::fs::create_dir(f.path.with_extension("json.tmp")).unwrap();
    f.app.invoke_login_signed_out();
    assert!(!f.path.exists());
    assert!(f.app.get_login_visible());
    assert_eq!(f.app.get_login_status(), "You have been signed out.");
}

#[test]
fn demo_registration_requires_explicit_login_and_blocks_navigation_while_busy() {
    let f = Form::new();
    let app = &f.app;
    let _runtime = setup(app, f.path.clone());
    app.set_login_password("old input".into());
    app.set_login_reveal(true);
    app.invoke_login_signup();
    assert!(app.get_register_visible());
    assert!(app.get_login_password().is_empty() && !app.get_login_reveal());
    app.invoke_login_submitted();
    assert!(app.get_login_status().contains("Demo registration"));
    app.set_register_username("  test-user  ".into());
    app.set_register_password("short".into());
    app.invoke_register_submitted();
    assert!(app.get_login_status().contains("8 characters"));
    app.set_register_password("test input".into());
    app.set_register_reveal(true);
    app.invoke_register_submitted();
    assert!(app.get_login_busy());
    app.invoke_register_back();
    app.invoke_register_submitted();
    assert!(app.get_register_visible());
    assert!(app.get_register_password().is_empty() && !app.get_register_reveal());
    f.settle();
    assert_eq!(app.get_login_identifier(), "test-user");
    assert!(!app.get_register_visible());
    assert!(app.get_login_visible());
    assert_eq!(f.ready.get(), 0);
    assert!(app.get_login_status().contains("Demo profile created"));
    assert!(!f.path.exists());
    app.invoke_login_signup();
    app.invoke_register_back();
    assert!(app.get_login_status().contains("Demo login"));
}

#[test]
fn online_registration_checks_server_policy_and_preserves_form_on_rejection() {
    let f = Form::new();
    let app = &f.app;
    let _runtime = setup_with_backend(app, f.path.clone(), Arc::new(Unavailable));
    app.invoke_register_submitted();
    assert!(app.get_login_status().is_empty());
    app.invoke_login_signup();
    app.set_register_username("test.user".into());
    app.set_register_password("TEST.USER suffix".into());
    app.invoke_register_submitted();
    assert!(!app.get_login_busy());
    assert!(app.get_login_status().contains("must not contain"));
    app.set_register_password("test input".into());
    app.invoke_register_submitted();
    f.settle();
    assert!(app.get_register_visible());
    assert!(app
        .get_login_status()
        .contains("Registration is not connected"));
    assert!(app.get_register_password().is_empty());
    assert_eq!(f.ready.get(), 0);
    app.invoke_register_back();
    assert!(!app.get_register_visible());
    assert!(app.get_login_status().is_empty());
}
