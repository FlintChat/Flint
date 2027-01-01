use super::*;
use slint::platform::{
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    Platform, WindowAdapter,
};

struct Clock(Rc<Cell<Duration>>);
impl Platform for Clock {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

struct Viewer {
    runtime: Runtime,
    app: AppWindow,
    clock: Rc<Cell<Duration>>,
    directory: tempfile::TempDir,
}

fn path_text(path: &Path) -> slint::SharedString {
    path.to_str().unwrap().into()
}

impl Viewer {
    fn new() -> Self {
        let clock = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(Clock(clock.clone()))).unwrap();
        let app = AppWindow::new().unwrap();
        app.set_page(1);
        app.set_login_visible(false);
        app.set_chat_active_id("room".into());
        let runtime = setup(&app);
        Self {
            runtime,
            app,
            clock,
            directory: tempfile::tempdir().unwrap(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn photo(&self, name: &str) -> PathBuf {
        let path = self.file(name);
        image::RgbaImage::from_pixel(39, 21, image::Rgba([22u8, 41, 80, 255]))
            .save(&path)
            .unwrap();
        path
    }

    fn message(&self, path: &Path) {
        self.app
            .set_chat_messages(ModelRc::new(VecModel::from(vec![crate::ChatMessage {
                id: 1,
                attachment_path: path_text(path),
                ..Default::default()
            }])));
        self.app
            .set_chat_media_revision(self.app.get_chat_media_revision() + 1);
    }

    fn tick(&self) {
        self.clock.set(self.clock.get() + Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
    }

    // Only the media worker and local FFmpeg process need wall time.
    fn wait_for(&self, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            self.tick();
            if condition() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "media timeout, error={}",
                self.app.get_media_error()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn assert_closed(&self) {
        let inline = self.app.global::<ChatAudio>();
        assert!(!self.app.get_media_open());
        assert!(!self.app.get_media_playing() && !inline.get_playing());
        assert!(!self.app.get_media_fullscreen() && !inline.get_fullscreen());
        assert_eq!(self.app.get_media_frame().size().width, 0);
        assert_eq!(inline.get_frame().size().width, 0);
        assert!(inline.get_path().is_empty());
    }
}

#[test]
fn missing_video_reports_failure_inline_and_recovers_on_valid_photo() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let inline = app.global::<ChatAudio>();
    let missing = viewer.file("missing.mkv");
    viewer.message(&missing);
    inline.invoke_open(path_text(&missing));
    assert!(app.get_media_loading() && inline.get_loading());
    inline.invoke_toggle();
    inline.invoke_seek(10.);
    assert!(!app.get_media_playing());
    viewer.wait_for(|| !app.get_media_loading());
    assert_eq!(inline.get_error(), "This file is no longer available.");
    assert_eq!(app.get_media_error(), inline.get_error());
    inline.invoke_toggle();
    assert!(!app.get_media_playing());
    let photo = viewer.photo("next.png");
    viewer.message(&photo);
    inline.invoke_open(path_text(&photo));
    viewer.wait_for(|| !app.get_media_loading());
    assert!(inline.get_error().is_empty() && app.get_media_error().is_empty());
    assert_eq!(app.get_media_kind(), "image");
    assert_eq!(app.get_media_frame().size().width, 39);
    assert!(inline.get_path().is_empty());
    inline.invoke_toggle();
    assert!(!app.get_media_playing());
}

#[test]
fn unsupported_file_and_non_video_fullscreen_request_preserve_current_photo() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let inline = app.global::<ChatAudio>();
    let photo = viewer.photo("photo.png");
    viewer.message(&photo);
    app.invoke_chat_open_media(path_text(&photo));
    viewer.wait_for(|| !app.get_media_loading());
    let unknown = viewer.file("notes.dat");
    std::fs::write(&unknown, b"Not media").unwrap();
    inline.invoke_open(path_text(&unknown));
    inline.invoke_fullscreen_toggled(path_text(&photo));
    assert!(!app.get_media_fullscreen());
    assert_eq!(app.get_media_filename(), "photo.png");
    assert_eq!(app.get_media_frame().size().height, 21);
    app.invoke_media_dismissed();
    inline.invoke_toggle();
    inline.invoke_seek(1.);
    viewer.tick();
    viewer.assert_closed();
}

#[test]
fn fullscreen_reuses_open_video_and_dismissal_clears_both_surfaces() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let inline = app.global::<ChatAudio>();
    let path = viewer.file("clip.mkv");
    viewer.message(&path);
    inline.invoke_fullscreen_toggled(path_text(&path));
    assert!(app.get_media_open() && app.get_media_fullscreen() && inline.get_fullscreen());
    assert_eq!(inline.get_path(), path_text(&path));
    let generation = viewer.runtime._player.borrow().generation;
    inline.invoke_fullscreen_toggled(path_text(&path));
    assert!(app.get_media_open());
    assert!(!app.get_media_fullscreen() && !inline.get_fullscreen());
    inline.invoke_fullscreen_toggled(path_text(&path));
    assert_eq!(viewer.runtime._player.borrow().generation, generation);
    app.invoke_media_dismissed();
    viewer.tick();
    viewer.assert_closed();
}

#[test]
fn same_path_in_another_conversation_cannot_retain_a_private_preview() {
    let viewer = Viewer::new();
    let photo = viewer.photo("private.png");
    viewer.message(&photo);
    viewer.app.invoke_chat_open_media(path_text(&photo));
    viewer.wait_for(|| !viewer.app.get_media_loading());
    assert_eq!(viewer.app.get_media_frame().size().width, 39);
    viewer.app.set_chat_active_id("other".into());
    viewer.tick();
    viewer.assert_closed();
}

#[test]
fn removing_draft_attachment_dismisses_standalone_preview() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let photo = viewer.photo("draft.png");
    app.set_chat_draft_attachments(ModelRc::new(VecModel::from(vec![crate::ChatAttachment {
        path: path_text(&photo),
        ..Default::default()
    }])));
    app.invoke_chat_open_media(path_text(&photo));
    viewer.wait_for(|| !app.get_media_loading());
    assert!(app.get_media_standalone());
    assert_eq!(app.get_media_frame().size().width, 39);
    app.set_chat_draft_attachments(ModelRc::default());
    app.set_chat_media_epoch(app.get_chat_media_epoch() + 1);
    viewer.tick();
    viewer.assert_closed();
}

#[test]
fn secondary_attachment_owns_the_viewer_until_message_replacement() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let photo = viewer.photo("secondary.png");
    app.set_chat_messages(ModelRc::new(VecModel::from(vec![crate::ChatMessage {
        id: 1,
        attachment_path: path_text(&viewer.file("other.png")),
        extra_attachments: ModelRc::new(VecModel::from(vec![crate::ChatAttachment {
            path: path_text(&photo),
            index: 1,
            ..Default::default()
        }])),
        ..Default::default()
    }])));
    app.invoke_chat_open_media(path_text(&photo));
    viewer.wait_for(|| !app.get_media_loading());
    assert!(app.get_media_open() && !app.get_media_standalone());
    assert_eq!(app.get_media_frame().size().height, 21);
    viewer.message(&viewer.file("other.png"));
    viewer.tick();
    viewer.assert_closed();
}

#[test]
fn navigation_away_revokes_fullscreen_while_load_is_pending() {
    let viewer = Viewer::new();
    let path = viewer.file("pending.mp4");
    viewer.message(&path);
    viewer.app.invoke_media_fullscreen_toggled(path_text(&path));
    assert!(viewer.app.get_media_loading());
    viewer.app.set_page(3);
    viewer.tick();
    viewer.assert_closed();
    assert!(viewer.app.get_media_error().is_empty());
}

#[test]
fn global_and_viewer_volume_edits_share_the_clamped_output_gain() {
    let viewer = Viewer::new();
    let inline = viewer.app.global::<ChatAudio>();
    for (volume, gain) in [(150.0, 100), (-1.0, 0), (44.0, 44)] {
        inline.set_volume(volume);
        inline.invoke_volume_edited();
        assert_eq!(viewer.app.get_media_volume(), volume);
        assert_eq!(
            viewer.runtime._player.borrow().gain.load(Ordering::Acquire),
            gain
        );
    }
    viewer.app.set_media_volume(63.);
    viewer.app.invoke_media_volume_edited();
    viewer.tick();
    assert_eq!(inline.get_volume(), 63.);
    assert_eq!(
        viewer.runtime._player.borrow().gain.load(Ordering::Acquire),
        63
    );
}

#[test]
fn late_or_truncated_decoder_frames_cannot_replace_valid_pixels() {
    let viewer = Viewer::new();
    let path = viewer.photo("owned.png");
    viewer.message(&path);
    viewer.app.invoke_chat_open_media(path_text(&path));
    viewer.wait_for(|| !viewer.app.get_media_loading());
    let (generation, sender) = {
        let player = viewer.runtime._player.borrow();
        (player.generation, player.sender.clone())
    };
    sender
        .try_send(Event::Frame(generation - 1, vec![255; 39 * 21 * 4]))
        .unwrap();
    sender
        .try_send(Event::Frame(generation, vec![255; 7]))
        .unwrap();
    sender
        .try_send(Event::Loaded(generation - 1, Err("superseded".into())))
        .unwrap();
    viewer.tick();
    let frame = viewer.app.get_media_frame().to_rgba8().unwrap();
    assert_eq!(&frame.as_bytes()[..4], &[22, 41, 80, 255]);
    assert!(viewer.app.get_media_error().is_empty());
}

fn silent_video(path: &Path) {
    // Two distinct four-second segments make an actual decoded seek observable by color.
    let mut command = crate::process::command("ffmpeg");
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x48:r=5:d=4",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=64x48:r=5:d=4",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0",
            "-an",
            "-threads",
            "1",
            "-c:v",
            "ffv1",
        ])
        .arg(path);
    // FFmpeg writes to the fixture path only. The preview guard kills and reaps on timeout.
    crate::process::run_preview(
        &mut command,
        Duration::from_secs(15),
        &AtomicBool::new(false),
        0,
    )
    .expect("generate silent seek fixture with FFmpeg");
}

#[test]
fn paused_seek_decodes_target_frame_clamps_offsets_and_restarts_at_end() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let inline = app.global::<ChatAudio>();
    let path = viewer.file("seek.mkv");
    silent_video(&path);
    viewer.message(&path);
    inline.invoke_open(path_text(&path));
    viewer.wait_for(|| !app.get_media_loading());
    assert!(
        app.get_media_error().is_empty(),
        "{}",
        app.get_media_error()
    );
    assert!(inline.get_playing());
    assert_eq!(inline.get_duration(), 8.);
    let first = app.get_media_frame().to_rgba8().unwrap();
    assert!(first.as_slice()[0].r > 200 && first.as_slice()[0].b < 30);
    inline.invoke_toggle();
    assert!(!app.get_media_playing());
    inline.invoke_seek(5.);
    viewer.wait_for(|| {
        inline
            .get_frame()
            .to_rgba8()
            .is_some_and(|frame| frame.as_slice()[0].b > 200)
    });
    assert_eq!(inline.get_position(), 5.);
    assert_eq!(inline.get_time(), "00:05 / 00:08");
    assert!(!inline.get_playing());
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        inline.invoke_seek(invalid);
        viewer.tick();
        assert_eq!(app.get_media_position(), 5.);
    }
    inline.invoke_seek(-3.);
    viewer.tick();
    assert_eq!(app.get_media_position(), 0.);
    inline.invoke_seek(9.);
    viewer.tick();
    assert_eq!(app.get_media_position(), 8.);
    inline.invoke_toggle();
    viewer.tick();
    assert!(inline.get_playing());
    assert!(inline.get_position() < 5.);
    inline.invoke_seek(7.75);
    assert!(app.get_media_playing());
    viewer.wait_for(|| !app.get_media_playing());
    assert_eq!(inline.get_position(), 8.);
    assert_eq!(inline.get_time(), "00:08 / 00:08");
    assert!(inline.get_error().is_empty());
}

#[test]
fn video_browser_respects_aspect_ratio_and_cancel_before_open() {
    let viewer = Viewer::new();
    let path = viewer.file("thumbnail.mkv");
    assert!(matches!(thumbnail(&path,&AtomicBool::new(true)),Err(message) if message=="cancelled"));
    assert!(matches!(preview(&path),Err(message) if message.contains("no longer available")));
    silent_video(&path);
    let thumbnail = browse_thumbnail(&path, "video").unwrap();
    assert_eq!(thumbnail.width() * 3, thumbnail.height() * 4);
    let pixel = thumbnail.as_slice()[0];
    assert!(pixel.r > 200 && pixel.b < 30 && pixel.a == 255);
}

#[test]
fn deleted_file_while_paused_reports_decoder_failure_and_stops_playing() {
    let viewer = Viewer::new();
    let app = &viewer.app;
    let path = viewer.file("deleted.mkv");
    silent_video(&path);
    viewer.message(&path);
    app.invoke_chat_open_media(path_text(&path));
    viewer.wait_for(|| !app.get_media_loading());
    assert!(app.get_media_playing());
    app.invoke_media_toggle();
    assert!(!app.get_media_playing());
    std::fs::remove_file(&path).unwrap();
    app.invoke_media_toggle();
    viewer.wait_for(|| !app.get_media_error().is_empty());
    assert!(app.get_media_error().contains("Playback failed"));
    assert_eq!(app.get_media_error(), app.global::<ChatAudio>().get_error());
    assert!(!app.get_media_playing());
    app.invoke_media_toggle();
    assert!(!app.get_media_playing());
}
