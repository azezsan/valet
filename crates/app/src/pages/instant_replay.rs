//! The Clips page: whether instant replay keeps the last minutes of play,
//! how many, and the quick clip and its length. Under Advanced: whether it
//! runs only while a game is in front, whether it starts fresh after a
//! save, and whether it is kept on disk or in memory (#82).
//!
//! Nothing here waits for a Save button: a switch or a length is one whole
//! choice, saved and handed to the engine as it is made. The keys that save
//! a clip are shown here and changed on the Shortcuts page.
//!
//! The module also holds the confirmation ([`Confirmation`]): the line the
//! window shows for a few seconds when a clip was saved, or was not.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::label::Label;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, Global, SharedString, Subscription, Window, div,
};
use recorder_core::engine::ClipNews;
use recorder_core::hotkeys::Action;
use recorder_core::instant_replay::{LENGTHS, QUICK_LENGTHS};
use recorder_core::replay_disk::KeptIn;
use recorder_core::settings::{InstantReplay, Settings};

use crate::settings::SettingsStore;
use crate::ui::{self, Banner, Section, Setting, Tone};

/// The page's name in the sidebar.
pub const PAGE: &str = "Clips";

// Element ids.
pub const ON: &str = "instant-replay-on";
pub const ONLY_IN_A_GAME: &str = "instant-replay-only-in-a-game";
pub const QUICK: &str = "instant-replay-quick";
pub const FRESH_AFTER_SAVE: &str = "instant-replay-fresh-after-save";
/// Shows and hides what most people never need.
pub const ADVANCED: &str = "instant-replay-advanced";
/// Why the last change was not saved.
pub const ERROR: &str = "instant-replay-error";
/// The line that says a clip was saved, or why it was not. The window has
/// none while there is nothing to say.
pub const CONFIRMATION: &str = "clip-confirmation";

/// The lengths of a clip on offer, in seconds. The core takes more
/// ([`LENGTHS`]); one chosen before stays on offer.
const FEW_LENGTHS: [u32; 7] = [30, 60, 120, 300, 600, 900, 1200];

/// How long the confirmation stays.
pub const CONFIRMATION_STAYS: Duration = Duration::from_secs(5);

/// The element id of the choice to keep `seconds`.
pub fn length(seconds: u32) -> ElementId {
    ElementId::Name(format!("instant-replay-length-{seconds}").into())
}

/// The element id of the choice of a quick clip of `seconds`.
pub fn quick_length(seconds: u32) -> ElementId {
    ElementId::Name(format!("instant-replay-quick-length-{seconds}").into())
}

// On disk (#82).
/// The element id of the choice of where instant replay is kept.
pub fn kept_in(kept_in: KeptIn) -> ElementId {
    ElementId::Name(
        match kept_in {
            KeptIn::Disk => "instant-replay-kept-on-disk",
            KeptIn::Memory => "instant-replay-kept-in-memory",
        }
        .into(),
    )
}

/// A length in words: "30 s", "1.5 min", "5 min".
pub fn in_words(seconds: u32) -> String {
    match seconds {
        s if s < 60 => format!("{s} s"),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{:.1} min", f64::from(s) / 60.),
    }
}

/// What the confirmation says, and whether it is good news.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub text: SharedString,
    pub saved: bool,
}

/// The confirmation the window shows, whether or not a window is open.
#[derive(Clone)]
pub struct Confirmation(Entity<Shown>);

/// What is shown, and which showing it is: a line that was replaced is not
/// taken away by the timer of the one before it.
#[derive(Default)]
pub struct Shown {
    pub said: Option<Said>,
    turn: u64,
}

impl Global for Confirmation {}

impl Confirmation {
    /// The app's one confirmation, made on first use.
    pub fn of(cx: &mut App) -> Entity<Shown> {
        if let Some(confirmation) = cx.try_global::<Self>() {
            return confirmation.0.clone();
        }
        let shown = cx.new(|_| Shown::default());
        cx.set_global(Self(shown.clone()));
        shown
    }

    /// Shows what became of a save for [`CONFIRMATION_STAYS`].
    pub fn show(news: &ClipNews, cx: &mut App) {
        let said = Said {
            text: news.confirmation().into(),
            saved: matches!(news, ClipNews::Saved { .. } | ClipNews::Recovered { .. }),
        };
        Self::put(said, cx);
    }

    /// Look back (#89): shows a sentence about something that could not
    /// be done, in the same line and for as long.
    pub fn say(text: String, cx: &mut App) {
        let said = Said {
            text: text.into(),
            saved: false,
        };
        Self::put(said, cx);
    }

    fn put(said: Said, cx: &mut App) {
        let shown = Self::of(cx);
        let turn = shown.update(cx, |shown, cx| {
            shown.said = Some(said);
            shown.turn += 1;
            cx.notify();
            shown.turn
        });
        cx.spawn(async move |cx| {
            cx.background_executor().timer(CONFIRMATION_STAYS).await;
            cx.update(|cx| {
                shown.update(cx, |shown, cx| {
                    if shown.turn == turn {
                        shown.said = None;
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }
}

pub struct InstantReplayPage {
    store: Entity<SettingsStore>,
    advanced_open: bool,
    /// Why the last change was not saved.
    error: Option<SharedString>,
    _settings_changed: Subscription,
}

impl InstantReplayPage {
    pub fn new(store: Entity<SettingsStore>, cx: &mut Context<Self>) -> Self {
        let _settings_changed = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            advanced_open: false,
            error: None,
            _settings_changed,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let changed = self.store.update(cx, |store, cx| store.change(change, cx));
        self.error = changed.err().map(SharedString::from);
        cx.notify();
    }
}

impl InstantReplayPage {
    /// A switch over one of instant replay's yes-or-no choices.
    fn switch(
        &self,
        id: &'static str,
        name: &'static str,
        checked: bool,
        set: fn(&mut InstantReplay, bool),
        cx: &Context<Self>,
    ) -> Switch {
        Switch::new(id)
            .accessibility_label(name)
            .checked(checked)
            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                let checked = *checked;
                this.change(|settings| set(&mut settings.instant_replay, checked), cx);
            }))
    }

    /// The buttons of a choice between lengths.
    fn lengths(
        &self,
        id: fn(u32) -> ElementId,
        offered: Vec<u32>,
        chosen: u32,
        set: fn(&mut InstantReplay, u32),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        ui::segments(cx).children(offered.into_iter().map(|seconds| {
            ui::segment(id(seconds), in_words(seconds), seconds == chosen).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.change(|settings| set(&mut settings.instant_replay, seconds), cx);
                },
            ))
        }))
    }

    /// The key of `action` as key caps, or that it has none.
    fn key(&self, action: Action, cx: &Context<Self>) -> impl IntoElement + use<> {
        let key = self.store.read(cx).saved.hotkeys.key(action);
        match key {
            Some(key) => ui::keys(&key.to_string(), cx),
            None => div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No shortcut yet"),
        }
    }

    fn advanced(&self, chosen: InstantReplay, cx: &Context<Self>) -> Section {
        let muted = cx.theme().muted_foreground;
        // On disk (#82).
        let place = RadioGroup::vertical("instant-replay-kept-in")
            .gap_3()
            .selected_index(KeptIn::ALL.iter().position(|&k| k == chosen.kept_in))
            .children(KeptIn::ALL.iter().map(|&place| {
                let about = match place {
                    KeptIn::Disk => {
                        "Takes no memory from the game, and a clip survives a crash. The file is \
                         encrypted, and removed when it is no longer used."
                    }
                    KeptIn::Memory => "Writes nothing to the disk until you save a clip.",
                };
                Radio::new(kept_in(place))
                    .label(place.label())
                    .child(div().text_sm().text_color(muted).child(about))
            }))
            .on_change(cx.listener(|this, place: &usize, _, cx| {
                let place = KeptIn::ALL[*place];
                this.change(|settings| settings.instant_replay.kept_in = place, cx);
            }));
        Section::untitled()
            .row(
                Setting::new("Only while a game is in front")
                    .help("Turn this off to be able to clip the desktop too.")
                    .control(self.switch(
                        ONLY_IN_A_GAME,
                        "Only while a game is in front",
                        chosen.only_in_a_game,
                        |replay, on| replay.only_in_a_game = on,
                        cx,
                    )),
            )
            .row(
                Setting::new("Start fresh after each clip")
                    .help("Two clips then never show the same moment.")
                    .control(self.switch(
                        FRESH_AFTER_SAVE,
                        "Start fresh after each clip",
                        chosen.fresh_after_save,
                        |replay, on| replay.fresh_after_save = on,
                        cx,
                    )),
            )
            .row(Setting::new("Where the last minutes wait").under(place))
    }
}

/// The lengths on offer: a few, and the chosen one when it is another.
fn offered_lengths(chosen: u32) -> Vec<u32> {
    let offered = |seconds: &u32| *seconds == chosen || FEW_LENGTHS.contains(seconds);
    LENGTHS.into_iter().filter(offered).collect()
}

impl Render for InstantReplayPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.store.read(cx).saved.instant_replay;
        let error = self
            .error
            .clone()
            .map(|message| Banner::new(Tone::Problem, Label::new(message).id(ERROR)));

        let on = Section::untitled()
            .row(
                Setting::new("Instant replay")
                    .help(
                        "Valet always remembers the last minutes of your game. When something \
                         great happens, save them as a clip.",
                    )
                    .icon(IconName::RotateCcwClock)
                    .control(self.switch(
                        ON,
                        "Instant replay",
                        chosen.on,
                        |replay, on| replay.on = on,
                        cx,
                    )),
            )
            .rows(chosen.on.then(|| {
                Setting::new("Save a clip")
                    .help("Press this in the game, right after the moment.")
                    .control(self.key(Action::SaveClip, cx))
            }))
            .rows(chosen.on.then(|| {
                Setting::new("Length of a clip").under(self.lengths(
                    length,
                    offered_lengths(chosen.seconds),
                    chosen.seconds,
                    |replay, seconds| replay.seconds = seconds,
                    cx,
                ))
            }));

        let quick = Section::untitled()
            .row(
                Setting::new("Quick clip")
                    .help("A second shortcut that saves only the last seconds.")
                    .icon(IconName::Zap)
                    .control(self.switch(
                        QUICK,
                        "Quick clip",
                        chosen.quick,
                        |replay, on| replay.quick = on,
                        cx,
                    )),
            )
            .rows(chosen.quick.then(|| {
                Setting::new("Save a quick clip").control(self.key(Action::QuickClip, cx))
            }))
            .rows(chosen.quick.then(|| {
                Setting::new("Length of a quick clip").under(self.lengths(
                    quick_length,
                    QUICK_LENGTHS.to_vec(),
                    chosen.quick_seconds,
                    |replay, seconds| replay.quick_seconds = seconds,
                    cx,
                ))
            }));

        let advanced = v_flex()
            .gap_2()
            .items_start()
            .child(
                ui::advanced(ADVANCED, self.advanced_open, cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.advanced_open = !this.advanced_open;
                        cx.notify();
                    },
                )),
            )
            .when(self.advanced_open, |part| {
                part.child(self.advanced(chosen, cx))
            });

        let mut parts: Vec<AnyElement> = Vec::new();
        parts.extend(error.map(IntoElement::into_any_element));
        parts.push(on.into_any_element());
        if chosen.on {
            parts.push(quick.into_any_element());
            parts.push(advanced.into_any_element());
        }
        ui::page(
            "instant-replay",
            PAGE,
            "Save the best moments after they happened.",
            cx,
            parts,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver};

    use async_channel::Sender;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{TestAppContext, px, size};
    use recorder_core::engine::Status;
    use recorder_core::report::ReportSource;

    use super::*;
    use crate::app::{self, AppEvent};
    use crate::engine::EngineRequest;
    use crate::library::LibraryFiles;
    use crate::pages::activity::Report;
    use crate::settings::testing::FakeStartWithWindows;

    /// The app's window over a settings file in a temporary folder.
    /// `events` stands in for the engine thread.
    struct Fixture {
        path: PathBuf,
        engine: Receiver<EngineRequest>,
        events: Sender<AppEvent>,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        /// With the instant replay page forward.
        fn new(saved: Settings, cx: &mut TestAppContext) -> Self {
            let fixture = Self::on_the_first_page(saved, cx);
            // Tall enough for the whole page to be in view.
            cx.simulate_window_resize(cx.windows()[0], size(px(1280.), px(1600.)));
            app::tests::open_page(PAGE, cx);
            fixture
        }

        fn on_the_first_page(saved: Settings, cx: &mut TestAppContext) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            saved.save(&path).unwrap();
            let (requests, engine) = mpsc::channel();
            let (events, received) = async_channel::unbounded();
            let store = SettingsStore {
                saved,
                path: Some(path.clone()),
                engine: Some(requests),
                disk_total: |_| None,
                screen: || None,
                start_with_windows: Rc::new(FakeStartWithWindows::default()),
            };
            cx.update(|cx| {
                gpui_kit::init(cx);
                let source = ReportSource {
                    log_folder: dir.path().join("logs"),
                    settings_file: path.clone(),
                    app_version: "1.2.3".into(),
                    system_version: "a test".into(),
                    profile_folder: None,
                };
                let report = Report::new(source, None);
                let library = LibraryFiles::in_memory();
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
            Self {
                path,
                engine,
                events,
                _dir: dir,
            }
        }

        fn checked(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
            let window = cx.windows()[0];
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.find(id).checked().unwrap()
            })
            .unwrap()
        }

        /// What the settings file says of instant replay.
        fn file(&self) -> InstantReplay {
            Settings::load(&self.path).instant_replay
        }

        /// What the engine thread was handed, oldest first.
        fn applied(&self) -> Vec<InstantReplay> {
            self.engine
                .try_iter()
                .filter_map(|request| match request {
                    EngineRequest::ApplySettings(settings) => Some(settings.instant_replay),
                    _ => None,
                })
                .collect()
        }

        fn clip(&self, news: ClipNews, cx: &mut TestAppContext) {
            app::tests::send(&self.events, AppEvent::Clip(news), cx);
        }
    }

    fn saved_clip() -> ClipNews {
        ClipNews::Saved {
            file: PathBuf::from("/videos/Hollow Mole/Hollow Mole 2026-12-10 21-04-09.mp4"),
        }
    }

    #[test]
    fn a_length_is_said_in_seconds_or_minutes() {
        let said: Vec<_> = [15, 60, 90, 300, 1200].map(in_words).into();

        assert_eq!(said, ["15 s", "1 min", "1.5 min", "5 min", "20 min"]);
    }

    #[gpui_kit::test]
    fn the_page_opens_on_the_defaults(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        app::tests::click(ADVANCED, cx);

        assert!(f.checked(ON, cx));
        assert!(f.checked(length(300), cx), "five minutes are kept");
        assert!(!f.checked(length(60), cx));
        assert!(f.checked(ONLY_IN_A_GAME, cx));
        assert!(!f.checked(QUICK, cx));
        assert!(!f.checked(FRESH_AFTER_SAVE, cx));
        assert!(f.applied().is_empty(), "nothing is saved by looking");
    }

    #[gpui_kit::test]
    fn turning_instant_replay_off_is_saved_and_reaches_the_engine_at_once(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        app::tests::click(ON, cx);

        assert!(!f.checked(ON, cx));
        assert!(!f.file().on);
        assert_eq!(
            f.applied().iter().map(|r| r.on).collect::<Vec<_>>(),
            [false]
        );
    }

    #[gpui_kit::test]
    fn another_length_is_saved_and_reaches_the_engine_at_once(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        app::tests::click(length(60), cx);

        assert!(f.checked(length(60), cx));
        assert!(!f.checked(length(300), cx));
        assert_eq!(f.file().seconds, 60);
        assert_eq!(
            f.applied().iter().map(|r| r.seconds).collect::<Vec<_>>(),
            [60]
        );
    }

    #[gpui_kit::test]
    fn a_length_chosen_before_stays_on_offer(cx: &mut TestAppContext) {
        let mut saved = Settings::default();
        saved.instant_replay.seconds = 420;
        let f = Fixture::new(saved, cx);
        assert!(f.checked(length(420), cx));

        app::tests::click(length(60), cx);

        assert_eq!(f.file().seconds, 60);
        assert!(!has(length(420), cx), "it is not one of the few");
    }

    /// Whether the element `id` is there.
    fn has(id: ElementId, cx: &mut TestAppContext) -> bool {
        let window = cx.windows()[0];
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn keeping_the_desktop_too_and_starting_fresh_are_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        app::tests::click(ADVANCED, cx);

        app::tests::click(ONLY_IN_A_GAME, cx);
        app::tests::click(FRESH_AFTER_SAVE, cx);

        assert!(!f.checked(ONLY_IN_A_GAME, cx));
        assert!(f.checked(FRESH_AFTER_SAVE, cx));
        let file = f.file();
        assert!(!file.only_in_a_game);
        assert!(file.fresh_after_save);
        assert_eq!(f.applied().len(), 2);
    }

    #[gpui_kit::test]
    fn the_quick_clip_shows_its_lengths_once_it_is_on(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let has_lengths = |cx: &mut TestAppContext| has(quick_length(30), cx);
        assert!(!has_lengths(cx));

        app::tests::click(QUICK, cx);

        assert!(has_lengths(cx));
        assert!(f.checked(quick_length(30), cx), "30 seconds to begin with");
        assert!(f.file().quick);

        app::tests::click(quick_length(10), cx);

        assert!(f.checked(quick_length(10), cx));
        assert_eq!(f.file().quick_seconds, 10);
        let applied = f.applied();
        assert_eq!(applied.last().unwrap().lengths().quick_seconds, Some(10));
    }

    #[gpui_kit::test]
    fn a_change_that_cannot_be_saved_stays_as_it_was_and_says_why(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        // The settings file's place is taken by a folder.
        std::fs::remove_file(&f.path).unwrap();
        std::fs::create_dir(&f.path).unwrap();

        app::tests::click(length(60), cx);

        assert!(f.checked(length(300), cx));
        assert!(app::tests::shown(ERROR, cx).starts_with("Could not save the settings"));
        assert!(f.applied().is_empty());
    }

    #[gpui_kit::test]
    fn a_saved_clip_is_confirmed_on_whatever_page_is_shown(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);
        assert_eq!(app::tests::try_shown(CONFIRMATION, cx), None);

        f.clip(saved_clip(), cx);

        assert_eq!(
            app::tests::shown(CONFIRMATION, cx),
            "Clip saved: Hollow Mole 2026-12-10 21-04-09"
        );

        app::tests::open_page(PAGE, cx);

        assert!(app::tests::try_shown(CONFIRMATION, cx).is_some());
    }

    #[gpui_kit::test]
    fn the_confirmation_goes_by_itself(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);
        f.clip(saved_clip(), cx);

        cx.executor().advance_clock(CONFIRMATION_STAYS / 2);
        cx.run_until_parked();
        assert!(app::tests::try_shown(CONFIRMATION, cx).is_some());

        cx.executor().advance_clock(CONFIRMATION_STAYS);
        cx.run_until_parked();
        assert_eq!(app::tests::try_shown(CONFIRMATION, cx), None);
    }

    #[gpui_kit::test]
    fn a_save_that_was_refused_says_why(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);

        f.clip(
            ClipNews::NotSaved {
                why: "Instant replay is waiting for a game.".into(),
            },
            cx,
        );

        assert_eq!(
            app::tests::shown(CONFIRMATION, cx),
            "No clip saved. Instant replay is waiting for a game."
        );
    }

    #[gpui_kit::test]
    fn a_newer_confirmation_stays_its_own_time(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);
        f.clip(saved_clip(), cx);
        cx.executor().advance_clock(CONFIRMATION_STAYS * 3 / 4);
        cx.run_until_parked();

        f.clip(
            ClipNews::NotSaved {
                why: "Still saving the previous clip.".into(),
            },
            cx,
        );
        // The first one's time is up; the second one's is not.
        cx.executor().advance_clock(CONFIRMATION_STAYS / 2);
        cx.run_until_parked();

        assert_eq!(
            app::tests::shown(CONFIRMATION, cx),
            "No clip saved. Still saving the previous clip."
        );
    }

    #[gpui_kit::test]
    fn a_clip_saved_while_the_window_is_closed_needs_no_window(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);
        let window = cx.windows()[0];
        cx.update_window(window, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();

        f.clip(saved_clip(), cx);

        assert!(cx.windows().is_empty(), "a clip does not open the window");
    }

    // On disk (#82).

    #[gpui_kit::test]
    fn instant_replay_is_kept_on_disk_until_memory_is_chosen(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        app::tests::click(ADVANCED, cx);
        assert!(f.checked(kept_in(KeptIn::Disk), cx));
        assert!(!f.checked(kept_in(KeptIn::Memory), cx));

        app::tests::click(kept_in(KeptIn::Memory), cx);

        assert!(f.checked(kept_in(KeptIn::Memory), cx));
        assert_eq!(f.file().kept_in, KeptIn::Memory);
        assert_eq!(
            f.applied().iter().map(|r| r.kept_in).collect::<Vec<_>>(),
            [KeptIn::Memory]
        );
    }

    #[gpui_kit::test]
    fn a_recovered_clip_is_confirmed_by_its_name(cx: &mut TestAppContext) {
        let f = Fixture::on_the_first_page(Settings::default(), cx);

        f.clip(
            ClipNews::Recovered {
                file: PathBuf::from("/videos/Hollow Mole/Hollow Mole 2026-12-10 21-04-09.mp4"),
            },
            cx,
        );

        assert_eq!(
            app::tests::shown(CONFIRMATION, cx),
            "Clip recovered: Hollow Mole 2026-12-10 21-04-09"
        );
    }
}
