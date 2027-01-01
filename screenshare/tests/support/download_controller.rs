use super::*;
use crate::{ChatAttachment, ChatMessage};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use std::time::Instant;

fn chat(local: Option<&Path>) -> AppWindow {
    let app = crate::chat::tests::headless_chat_window();
    app.set_chat_active_id("original".into());
    app.set_chat_messages(ModelRc::new(VecModel::from(vec![ChatMessage {
        id: 33,
        attachment: "first.txt".into(),
        attachment_path: local
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into(),
        extra_attachments: ModelRc::new(VecModel::from(vec![ChatAttachment {
            index: 3,
            name: "extra.pdf".into(),
            ..Default::default()
        }])),
        ..Default::default()
    }])));
    app
}

fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "download callback did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
        slint::platform::update_timers_and_animations();
    }
}

#[test]
fn unavailable_messages_and_indices_do_not_open_the_picker() {
    let app = chat(None);
    let _runtime = setup_with_destination(&app, |_| panic!("unexpected dialog"));
    app.invoke_chat_download_attachment(98);
    assert_eq!(
        app.get_chat_status(),
        "This attachment is no longer available."
    );
    for index in [-1, 1, 2, 4] {
        app.invoke_chat_download_attachment_at(33, index);
        assert_eq!(app.get_chat_status(), "Attachment unavailable.");
    }
}

#[test]
fn local_copy_replaces_complete_file_without_requesting_a_remote_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("input");
    let target = dir.path().join("target");
    fs::write(&source, b"first\x00last").unwrap();
    fs::write(&target, b"previous").unwrap();
    let app = chat(Some(&source));
    let remote = Rc::new(Cell::new(0));
    let count = remote.clone();
    app.on_chat_save_attachment_to(move |_, _, _| count.set(count.get() + 1));
    let out = target.clone();
    let _runtime = setup_with_destination(&app, move |name| {
        assert_eq!(name, "first.txt");
        Ok(Some(out.clone()))
    });
    app.invoke_chat_download_attachment(33);
    until(|| app.get_chat_status().starts_with("Saved to "));
    assert_eq!(fs::read(&target).unwrap(), b"first\x00last");
    assert_eq!(fs::read(&source).unwrap(), b"first\x00last");
    assert_eq!(remote.get(), 0);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn remote_extra_uses_stored_index_and_duplicate_requests_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("download");
    let app = chat(None);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let record = requests.clone();
    app.on_chat_save_attachment_to(move |id, index, path| {
        record.borrow_mut().push((id, index, path.to_string()))
    });
    let out = target.clone();
    let _runtime = setup_with_destination(&app, move |name| {
        assert_eq!(name, "extra.pdf");
        Ok(Some(out.clone()))
    });
    app.invoke_chat_download_attachment_at(33, 3);
    app.invoke_chat_download_attachment(33);
    assert_eq!(app.get_chat_status(), "A download is already in progress.");
    until(|| !requests.borrow().is_empty());
    assert_eq!(
        *requests.borrow(),
        vec![(33, 3, target.to_string_lossy().into_owned())]
    );
    assert!(!target.exists());
}

#[test]
fn cancel_and_picker_failure_release_the_busy_state() {
    let app = chat(None);
    let _runtime = setup_with_destination(&app, |name| {
        if name == "first.txt" {
            Ok(None)
        } else {
            Err("picker unavailable".into())
        }
    });
    app.invoke_chat_download_attachment(33);
    until(|| app.get_chat_status() == "Download cancelled.");
    app.invoke_chat_download_attachment_at(33, 3);
    until(|| app.get_chat_status() == "picker unavailable");
    app.invoke_chat_download_attachment(33);
    until(|| app.get_chat_status() == "Download cancelled.");
}

#[test]
fn failed_copy_leaves_existing_directory_and_no_staging_files() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("folder");
    fs::write(&source, b"new").unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("old"), b"keep").unwrap();
    assert!(save(&source, &target)
        .unwrap_err()
        .contains("Could not save attachment"));
    assert_eq!(fs::read(target.join("old")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(
        save(&target, &source).unwrap_err(),
        "The attachment is not a file."
    );
    assert_eq!(fs::read(&source).unwrap(), b"new");
}

#[test]
fn switching_rooms_discards_the_pending_target_and_allows_the_next_request() {
    let dir = tempfile::tempdir().unwrap();
    let app = chat(None);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let record = requests.clone();
    app.on_chat_save_attachment_to(move |id, index, path| {
        record.borrow_mut().push((id, index, path.to_string()));
    });
    let parent = dir.path().to_owned();
    let _runtime = setup_with_destination(&app, move |name| Ok(Some(parent.join(name))));
    app.invoke_chat_download_attachment_at(33, 3);
    app.set_chat_active_id("replacement".into());
    // The timer is pumped only after changing rooms, even if the worker has finished.
    until(|| {
        app.invoke_chat_download_attachment(33);
        app.get_chat_status() != "A download is already in progress."
    });
    until(|| !requests.borrow().is_empty());
    let expected = dir.path().join("first.txt").to_string_lossy().into_owned();
    assert_eq!(*requests.borrow(), vec![(33, 0, expected)]);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
