use crate::{message_selection, AppWindow, ChatMessage, ChatSelection};
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::rc::Rc;

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn set_rows(app: &AppWindow, rows: &[(i32, &str)]) {
    let messages: Vec<_> = rows
        .iter()
        .map(|&(id, body)| ChatMessage {
            id,
            body: body.into(),
            ..Default::default()
        })
        .collect();
    app.set_chat_messages(ModelRc::new(VecModel::from(messages)));
}

fn chat(rows: &[(i32, &str)]) -> AppWindow {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone()))).unwrap();
    window.set_size(slint::LogicalSize::new(1100.0, 740.0));
    let app = AppWindow::new().unwrap();
    message_selection::setup(&app);
    set_rows(&app, rows);
    app
}

#[test]
fn reverse_drag_keeps_focus_direction_but_copies_in_display_order() {
    let app = chat(&[(41, "a🦀"), (3, ""), (16, "middle"), (2, "żółć")]);
    let selection = app.global::<ChatSelection>();
    selection.invoke_range(2, 4, 41, 1);
    let span = |id| selection.invoke_span(id, selection.get_text_revision());
    assert_eq!(selection.invoke_range_text().as_str(), "🦀\nmiddle\nżó");
    assert_eq!((span(2).anchor, span(2).focus), (4, 0));
    assert_eq!((span(41).anchor, span(41).focus), (5, 1));
    assert_eq!((span(16).anchor, span(16).focus), (0, 6));
    assert!(!span(3).active);

    selection.invoke_range(41, 1, 2, 4);
    assert_eq!(selection.invoke_range_text().as_str(), "🦀\nmiddle\nżó");
    assert_eq!((span(2).anchor, span(2).focus), (0, 4));
    assert_eq!((span(41).anchor, span(41).focus), (1, 5));
}

#[test]
fn every_utf8_boundary_pair_preserves_the_selected_substring() {
    let app = chat(&[(7, "a🦀ż!")]);
    let selection = app.global::<ChatSelection>();
    let offsets = [0, 1, 5, 7, 8];
    let characters = ['a', '🦀', 'ż', '!'];
    for (i, &anchor) in offsets.iter().enumerate() {
        for (j, &focus) in offsets.iter().enumerate() {
            selection.invoke_range(7, anchor, 7, focus);
            let expected: String = characters[i.min(j)..i.max(j)].iter().collect();
            assert_eq!(
                selection.invoke_range_text().as_str(),
                expected,
                "{anchor}..{focus}"
            );
        }
    }
    selection.invoke_range(7, i32::MAX, 7, i32::MIN);
    assert_eq!(selection.invoke_range_text().as_str(), "a🦀ż!");
    let span = selection.invoke_span(7, selection.get_text_revision());
    assert_eq!((span.anchor, span.focus), (8, 0));
}

#[test]
fn stale_drag_endpoints_do_not_retarget_the_selection() {
    let app = chat(&[(1, "alpha"), (2, "beta")]);
    let selection = app.global::<ChatSelection>();
    selection.invoke_range(1, 1, 2, 2);
    let revision = selection.get_text_revision();
    set_rows(&app, &[(3, "unrelated"), (2, "beta")]);
    for (anchor, focus) in [(1, 3), (3, 1)] {
        selection.invoke_range(anchor, 0, focus, 4);
        assert_eq!(selection.invoke_range_text().as_str(), "be");
        assert!(!selection.invoke_span(3, revision).active);
        assert_eq!(selection.get_text_revision(), revision);
    }
}

#[test]
fn edits_that_invalidate_byte_ranges_skip_only_the_affected_rows() {
    let app = chat(&[(1, "abc"), (2, "row"), (3, "safe")]);
    let selection = app.global::<ChatSelection>();
    selection.invoke_range(1, 1, 3, 4);
    assert_eq!(selection.invoke_range_text().as_str(), "bc\nrow\nsafe");
    set_rows(&app, &[(1, "🦀"), (2, "x"), (3, "safe")]);
    assert_eq!(selection.invoke_range_text().as_str(), "safe");
}

#[test]
fn revision_changes_only_on_new_selection_or_nonempty_clear() {
    let app = chat(&[(1, "abc"), (2, "middle"), (3, "xyz")]);
    let selection = app.global::<ChatSelection>();
    selection.set_text_revision(i32::MAX);
    selection.invoke_range(1, 3, 3, 0);
    assert_eq!(selection.get_text_revision(), i32::MIN);
    assert_eq!(selection.invoke_range_text().as_str(), "middle");
    selection.invoke_range(1, 99, 3, -1);
    assert_eq!(selection.get_text_revision(), i32::MIN);
    selection.invoke_clear_range();
    assert_eq!(selection.get_text_revision(), i32::MIN + 1);
    assert!(
        !selection
            .invoke_span(2, selection.get_text_revision())
            .active
    );
    assert!(selection.invoke_range_text().is_empty());
    selection.invoke_clear_range();
    assert_eq!(selection.get_text_revision(), i32::MIN + 1);
}

#[test]
fn unmounted_rows_have_no_click_targets_or_caret_offset() {
    let app = chat(&[]);
    let selection = app.global::<ChatSelection>();
    let body: slint::SharedString = "https://example.test/".into();
    assert!(selection.invoke_may_have_links(body.clone()));
    assert!(!selection.invoke_may_have_links("plain text".into()));
    assert_eq!(
        selection.invoke_links(42, body, -500.0, -500.0).row_count(),
        0
    );
    assert_eq!(
        selection
            .invoke_links(42, "plain text".into(), 0.0, 0.0)
            .row_count(),
        0
    );
    assert_eq!(
        selection.invoke_text_offset(42, 15.0, 20.0, -500.0, -500.0),
        0
    );
}

#[test]
fn switching_accounts_or_chats_discards_selection_even_if_row_ids_repeat() {
    let app = chat(&[(42, "first")]);
    app.set_login_visible(false);
    app.set_page(1);
    app.set_chat_active_id("one".into());
    slint::platform::update_timers_and_animations();
    let selection = app.global::<ChatSelection>();
    selection.invoke_range(42, 0, 42, 5);
    assert_eq!(selection.invoke_range_text().as_str(), "first");

    app.set_chat_active_id("two".into());
    set_rows(&app, &[(42, "other")]);
    slint::platform::update_timers_and_animations();
    assert!(selection.invoke_range_text().is_empty());

    selection.invoke_range(42, 0, 42, 5);
    assert_eq!(selection.invoke_range_text().as_str(), "other");
    app.set_login_visible(true);
    slint::platform::update_timers_and_animations();
    assert!(selection.invoke_range_text().is_empty());
}

#[test]
fn link_hit_targets_align_with_utf8_carets_and_exclude_punctuation() {
    use slint::private_unstable_api::re_exports::{ItemRc, TextInput, WindowInner};
    use std::ops::ControlFlow;

    let body = "Żółć (https://example.test/a).";
    let app = chat(&[(42, body)]);
    app.set_login_visible(false);
    app.set_page(1);
    app.set_chat_active_id("one".into());
    app.show().unwrap();
    slint::platform::update_timers_and_animations();

    // Locate the actual text delegate so the test is independent of font metrics.
    let tree = WindowInner::from_pub(app.window()).try_component().unwrap();
    let origin = ItemRc::new_root(tree)
        .visit_descendants(|item| {
            if let Some(input) = item.downcast::<TextInput>() {
                if input.as_pin_ref().text().as_str() == body {
                    return ControlFlow::Break(item.map_to_window(item.geometry().origin));
                }
            }
            ControlFlow::Continue(())
        })
        .expect("chat body");
    let selection = app.global::<ChatSelection>();
    let links = selection.invoke_links(42, body.into(), origin.x, origin.y);
    assert_eq!(links.row_count(), 1);
    let link = links.row_data(0).unwrap();
    assert_eq!(link.address.as_str(), "https://example.test/a");
    assert!(link.width > 0.0 && link.height > 0.0);
    let caret = |x| {
        selection.invoke_text_offset(
            42,
            origin.x + x,
            origin.y + link.top + link.height / 2.0,
            origin.x,
            origin.y,
        )
    };
    selection.invoke_range(42, caret(link.left), 42, caret(link.left + link.width));
    assert_eq!(
        selection.invoke_range_text().as_str(),
        "https://example.test/a"
    );
}
