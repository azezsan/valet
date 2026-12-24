//! Pictures of the window, drawn for a person to look at: the real app
//! over a folder of recordings, on the graphics card and with the real
//! fonts, but with no window on the screen. `pnpm app:pictures <folder of
//! recordings> <folder for the pictures> [names]` runs it; on macOS only,
//! where GPUI can draw without a window. It checks nothing, so it is
//! ignored among the tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::platform::current_headless_renderer;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, ElementId, HeadlessAppContext, Window, px, size};
use recorder_core::engine::Status;
use recorder_core::notices::Notice;
use recorder_core::report::ReportSource;
use recorder_core::session::Phase;
use recorder_core::settings::Settings;

use crate::app::{self, AppEvent};
use crate::editor;
use crate::library::LibraryFiles;
use crate::pages::activity::Report;
use crate::pages::*;
use crate::settings::SettingsStore;
use crate::window::{self, testing::open_page};

struct Studio {
    cx: HeadlessAppContext,
    events: async_channel::Sender<AppEvent>,
    pictures: PathBuf,
    /// Only the pictures named, or all when empty.
    wanted: Vec<String>,
    _data: tempfile::TempDir,
}

impl Studio {
    fn new(recordings: &Path, pictures: PathBuf, wanted: Vec<String>) -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(crate::ui::Assets),
            current_headless_renderer,
        );
        cx.allow_parking();
        let data = tempfile::tempdir().unwrap();
        let settings = Settings {
            recordings_folder: Some(recordings.to_string_lossy().into_owned()),
            ..Settings::default()
        };
        let mut store = SettingsStore::detached(settings);
        store.path = Some(data.path().join("settings.json"));
        let library = LibraryFiles::in_folder(data.path());
        let (events, received) = async_channel::unbounded();
        let report = Report::new(
            ReportSource {
                log_folder: data.path().join("logs"),
                settings_file: data.path().join("settings.json"),
                app_version: "1.2.3".into(),
                system_version: "a picture".into(),
                profile_folder: None,
            },
            None,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            app::start(
                Status::idle(),
                received,
                None,
                store,
                library,
                report,
                false,
                cx,
            );
        });
        cx.run_until_parked();
        std::fs::create_dir_all(&pictures).unwrap();
        Self {
            cx,
            events,
            pictures,
            wanted,
            _data: data,
        }
    }

    fn window(&mut self) -> AnyWindowHandle {
        self.cx.update(|cx| cx.windows()[0])
    }

    fn act<R>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let window = self.window();
        let result = self
            .cx
            .update_window(window, |_, window, cx| {
                window.render_frame(cx);
                act(window, cx)
            })
            .unwrap();
        self.cx.run_until_parked();
        result
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        self.act(|window, cx| window.click(id, cx));
    }

    fn open(&mut self, page: &str) {
        self.act(|window, cx| open_page(page, window, cx));
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.act(|window, _| window.resize(size(px(width), px(height))));
        // The window hears of its new size with this.
        let window = self.window();
        self.cx.simulate_window_scale_factor_change(window, 2.);
        self.act(|window, _| window.refresh());
    }

    fn send(&mut self, event: AppEvent) {
        self.events.send_blocking(event).unwrap();
        self.cx.run_until_parked();
    }

    /// Lets threads and timers work for `real`.
    fn wait(&mut self, real: Duration) {
        let until = std::time::Instant::now() + real;
        while std::time::Instant::now() < until {
            self.act(|_, _| ());
            self.cx.advance_clock(Duration::from_millis(50));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn is_wanted(&self, name: &str) -> bool {
        self.wanted.is_empty() || self.wanted.iter().any(|wanted| name.starts_with(wanted))
    }

    /// Whether a picture whose name starts with one of `names` is wanted.
    fn wants(&self, names: &[&str]) -> bool {
        self.wanted.is_empty()
            || names
                .iter()
                .any(|name| self.wanted.iter().any(|wanted| wanted.starts_with(name)))
    }

    /// Writes the window as it is now to `<name>.png`.
    fn take(&mut self, name: &str) {
        if !self.is_wanted(name) {
            return;
        }
        self.act(|_, _| ());
        let window = self.window();
        let picture = self.cx.capture_screenshot(window).unwrap();
        picture
            .save(self.pictures.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
#[ignore = "draws pictures for a person to look at"]
fn pictures_of_the_app() {
    let folder = |name: &str| PathBuf::from(std::env::var(name).expect(name));
    let wanted = std::env::var("PICTURES_WANTED").unwrap_or_default();
    let wanted = wanted.split_whitespace().map(str::to_string).collect();
    let mut app = Studio::new(&folder("PICTURES_OF"), folder("PICTURES_IN"), wanted);

    app.wait(Duration::from_secs(3));
    app.take("library");
    if app.is_wanted("library-hover") {
        app.act(|window, cx| {
            // A new user's library has no card.
            if window.try_find(library::card_id(1)).is_some() {
                window.hover(library::card_id(1), cx);
            }
        });
        app.take("library-hover");
    }
    for page in [
        settings::GENERAL,
        settings::STORAGE_PAGE,
        quality::PAGE,
        instant_replay::PAGE,
        sound::PAGE,
        games::PAGE,
        hotkeys::PAGE,
        accounts::PAGE,
        setup::PAGE,
    ] {
        app.open(page);
        app.take(&page.to_lowercase().replace(' ', "-"));
    }
    app.open(library::PAGE);
    let video = library::card_id(1);
    if app.wants(&["player", "share", "editor"]) {
        app.click(video);
        app.wait(Duration::from_secs(2));
        // Paused, so that its bars show for as long as they are needed.
        app.act(|window, cx| window.press("space", cx));
        app.take("player");
        app.act(|window, cx| window.press("f", cx));
        app.wait(Duration::from_millis(300));
        app.take("player-full-screen");
        app.act(|window, cx| window.press("f", cx));
        // And a window with all of a 1080p screen but the taskbar, which is
        // wider than the video.
        app.resize(1920., 1032.);
        app.take("player-maximized");
        app.resize(window::SIZE.0, window::SIZE.1);
    }
    if app.wants(&["share"]) {
        app.click(crate::player::SHARE);
        app.wait(Duration::from_secs(2));
        app.take("share");
        app.click(crate::share::site::site_id("youtube"));
        app.take("share-site");
        app.click(crate::share::CLOSE);
    }
    if app.wants(&["editor"]) {
        app.click(crate::player::EDIT);
        app.wait(Duration::from_secs(3));
        app.take("editor");
        let sheets = [
            ("speed", editor::pace::SPEED),
            ("zoom", editor::zoom::TILE),
            ("sound", editor::sound::TILE),
            ("colours", editor::colours::COLOURS),
            ("transitions", editor::transitions::TILE),
            ("vertical", editor::vertical::TILE),
            ("text", editor::text::TEXT),
        ];
        app.act(|window, cx| {
            for key in ["right", "right", "right", "s"] {
                window.press(key, cx);
            }
        });
        for (name, tile) in sheets {
            app.click(tile);
            app.wait(Duration::from_millis(300));
            app.take(&format!("editor-{name}"));
        }
        app.click(editor::EXPORT);
        app.wait(Duration::from_millis(300));
        app.take("editor-export");
        app.click(editor::export_panel::MORE);
        app.take("editor-export-more");
        app.click(editor::export_panel::CLOSE);
        app.click(editor::BACK);
        app.take("editor-question");
        app.click(editor::drafts::LEAVE);
    }
    if app.wants(&["player", "share", "editor"]) {
        app.click(crate::player::BACK);
    }
    if app.wants(&["viewer", "picture"]) {
        app.open(library::PAGE);
        app.click(library::SHOW_SCREENSHOTS);
        app.click(library::card_id(0));
        app.wait(Duration::from_secs(1));
        app.take("viewer");
        app.click(crate::viewer::EDIT);
        app.wait(Duration::from_secs(1));
        app.take("picture-editor");
        app.click("picture-editor-shapes");
        app.take("picture-shapes");
        app.click("picture-editor-text");
        app.take("picture-text");
        app.click(editor::picture::BACK);
        app.click(crate::viewer::BACK);
        app.click(library::SHOW_ALL);
    }
    if app.wants(&["recording", "notice", "small"]) {
        app.send(AppEvent::Status(Status {
            phase: Phase::Recording,
            match_id: Some("81038409".into()),
            label: "Recording match 81038409".into(),
            ..Status::idle()
        }));
        app.take("recording-now");
        app.send(AppEvent::Notice(Some(Notice::DriverTooOld)));
        app.take("notice");
        app.resize(700., 560.);
        app.take("small");
        app.open(quality::PAGE);
        app.take("small-recording");
    }
}
