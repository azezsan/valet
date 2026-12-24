//! The recorder card: what the recorder is doing, live, with buttons that
//! record, save a clip and take a screenshot as the hotkeys do. It sits at
//! the foot of the sidebar, so it is in view on every page.
//!
//! The module also holds the notice: what is wrong with recording, if
//! anything, which the window shows over every page. It is the one the
//! engine thread found most important (`recorder_core::notices`), in an
//! entity of its own ([`ShownNotice`]) that the app's event handler keeps
//! current.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, App, Context, Entity, Global, Hsla, Subscription, Window, div,
    pulsating_between, px,
};
use recorder_core::engine::Status;
use recorder_core::hotkeys::Action;
use recorder_core::notices::Notice;
use recorder_core::session::Phase;

use crate::settings::SettingsStore;

/// The element id of the phase's label.
pub const PHASE: &str = "phase";
/// The element id of what to expect while no game runs.
pub const ABOUT: &str = "phase-about";
/// The element id of the notice. There is none while nothing is wrong.
pub const NOTICE: &str = "notice";
/// The element id of the button that starts and stops a recording.
pub const RECORD: &str = "record-by-hand";
/// The element id of the button that saves a clip, there while instant
/// replay is on.
pub const SAVE_CLIP: &str = "save-clip";
/// The element id of the button that takes a screenshot.
pub const SCREENSHOT: &str = "take-screenshot";

/// The notice the window shows, whether or not a window is open.
#[derive(Clone)]
pub struct ShownNotice(Entity<Option<Notice>>);

impl Global for ShownNotice {}

impl ShownNotice {
    /// The app's one notice, made on first use.
    pub fn of(cx: &mut App) -> Entity<Option<Notice>> {
        if let Some(shown) = cx.try_global::<Self>() {
            return shown.0.clone();
        }
        let notice = cx.new(|_| None);
        cx.set_global(Self(notice.clone()));
        notice
    }

    /// Shows `notice` from now on, or none.
    pub fn set(notice: Option<Notice>, cx: &mut App) {
        Self::of(cx).update(cx, |shown, cx| {
            *shown = notice;
            cx.notify();
        });
    }
}

/// Whether a recording is under way in this phase, so that the record
/// button stops one.
fn records(phase: Phase) -> bool {
    matches!(phase, Phase::Starting | Phase::Recording)
}

pub struct RecorderCard {
    status: Entity<Status>,
    /// How the card reaches the engine, and the hotkeys it names.
    settings: Entity<SettingsStore>,
    notice: Entity<Option<Notice>>,
    _changed: [Subscription; 3],
}

impl RecorderCard {
    pub fn new(
        status: Entity<Status>,
        settings: Entity<SettingsStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let notice = ShownNotice::of(cx);
        Self {
            _changed: [
                cx.observe(&status, |_, _, cx| cx.notify()),
                cx.observe(&settings, |_, _, cx| cx.notify()),
                cx.observe(&notice, |_, _, cx| cx.notify()),
            ],
            notice,
            status,
            settings,
        }
    }

    /// What to expect while no game runs, and whether all is well.
    fn waiting(&self, cx: &App) -> (Option<&'static str>, bool) {
        let saved = &self.settings.read(cx).saved;
        let broken = matches!(
            self.notice.read(cx),
            Some(Notice::RecorderDown { .. } | Notice::EncoderFailed { .. })
        );
        if broken {
            // The banner at the top of the window says what it is.
            (Some("Nothing is recorded right now."), false)
        } else if saved.recordings_folder.is_none() {
            (Some("Choose a recordings folder first."), false)
        } else if !saved.record_play_sessions {
            (
                Some("Only games with matches, like Deadlock, record by themselves."),
                true,
            )
        } else {
            (Some("Recording starts by itself when you play."), true)
        }
    }

    /// What a button does, with its hotkey if it has one.
    fn tooltip(&self, action: Action, words: &str, cx: &App) -> String {
        match self.settings.read(cx).saved.hotkeys.key(action) {
            Some(key) => format!("{words} ({key})"),
            None => words.to_string(),
        }
    }

    fn button(&self, id: &'static str, action: Action, cx: &Context<Self>) -> Button {
        Button::new(id)
            .small()
            .secondary()
            .on_click(cx.listener(move |card, _, _, cx| {
                card.settings.read(cx).act(action);
            }))
    }
}

impl Render for RecorderCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let theme = cx.theme();
        let recording = records(status.phase);
        let (phase, about, colour) = if status.test_recording_running {
            ("Test recording".to_string(), None, theme.danger)
        } else {
            let (about, colour) = match status.phase {
                Phase::Idle => match self.waiting(cx) {
                    (about, true) => (about, theme.success),
                    (about, false) => (about, theme.warning),
                },
                Phase::GameRunning | Phase::InMatch => (None, theme.success),
                Phase::Starting | Phase::Finishing => (None, theme.warning),
                Phase::Recording => (None, theme.danger),
            };
            (status.label.clone(), about, colour)
        };
        let live = recording || status.test_recording_running;
        let instant_replay = self.settings.read(cx).saved.instant_replay.on;
        let record = if recording { "Stop" } else { "Record" };
        let record_does = if recording {
            "Stop recording"
        } else {
            "Start recording"
        };
        v_flex()
            .w_full()
            .gap_2p5()
            .p_3()
            .rounded_xl()
            .border_1()
            .border_color(if live {
                theme.danger.opacity(0.4)
            } else {
                theme.border
            })
            .bg(theme.group_box)
            .child(
                h_flex()
                    .items_start()
                    .gap_2p5()
                    .child(dot(live, colour))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Label::new(phase)
                                    .id(PHASE)
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM),
                            )
                            .children(about.map(|about| {
                                Label::new(about)
                                    .id(ABOUT)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .child(
                        self.button(RECORD, Action::Record, cx)
                            .flex_1()
                            .label(record)
                            .when(recording, ButtonVariants::danger)
                            .tooltip(self.tooltip(Action::Record, record_does, cx)),
                    )
                    .when(instant_replay, |row| {
                        row.child(
                            self.button(SAVE_CLIP, Action::SaveClip, cx)
                                .icon(IconName::RotateCcwClock)
                                .accessibility_label("Save clip")
                                .tooltip(self.tooltip(
                                    Action::SaveClip,
                                    "Save the last moments as a clip",
                                    cx,
                                )),
                        )
                    })
                    .child(
                        self.button(SCREENSHOT, Action::Screenshot, cx)
                            .icon(IconName::Camera)
                            .accessibility_label(Action::Screenshot.name())
                            .tooltip(self.tooltip(Action::Screenshot, "Take a screenshot", cx)),
                    ),
            )
    }
}

/// The light beside the phase. It breathes while something is recorded.
fn dot(live: bool, colour: Hsla) -> impl IntoElement {
    let light = div()
        .flex_shrink_0()
        .mt(px(5.))
        .size_2p5()
        .rounded_full()
        .bg(colour);
    if live {
        light
            .with_animation(
                "recording-light",
                // Each step draws the whole window, for as long as a game is
                // recorded: ten a second look the same as every refresh of
                // the screen, and leave the PC to the game.
                Animation::new(Duration::from_secs(2))
                    .with_max_fps(10.)
                    .repeat()
                    .with_easing(pulsating_between(0.35, 1.)),
                |light, strength| light.opacity(strength),
            )
            .into_any_element()
    } else {
        light.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt;
    use recorder_core::hotkeys::Action;

    use super::*;
    use crate::app::AppEvent;
    use crate::app::tests::{click, send, shown, start_app_with};
    use crate::engine::EngineRequest;
    use crate::library::LibraryFiles;
    use crate::settings::SettingsStore;

    #[gpui_kit::test]
    fn the_screenshot_button_asks_the_engine_for_one_as_the_key_does(cx: &mut TestAppContext) {
        let (requests, engine) = mpsc::channel();
        let store = SettingsStore {
            engine: Some(requests),
            ..SettingsStore::detached(Default::default())
        };
        let _events = start_app_with(store, LibraryFiles::in_memory(), None, false, cx);

        let window = cx.windows()[0];
        cx.update_window(window, |_, window, cx| {
            assert_eq!(window.find(SCREENSHOT).label(), Some("Take a screenshot"));
            window.click(SCREENSHOT, cx);
        })
        .unwrap();
        cx.run_until_parked();

        let asked: Vec<_> = engine.try_iter().collect();
        assert!(
            matches!(asked[..], [EngineRequest::Act(Action::Screenshot)]),
            "one screenshot was asked for"
        );
    }

    #[gpui_kit::test]
    fn the_card_promises_a_recording_only_when_one_will_be_made(cx: &mut TestAppContext) {
        use recorder_core::settings::Settings;

        let store = SettingsStore::detached(Settings::default());
        start_app_with(store, LibraryFiles::in_memory(), None, false, cx);
        assert_eq!(shown(ABOUT, cx), "Choose a recordings folder first.");
    }

    #[gpui_kit::test]
    fn the_card_agrees_with_the_banner_that_nothing_is_recorded(cx: &mut TestAppContext) {
        use recorder_core::settings::Settings;

        let store = SettingsStore::detached(Settings {
            recordings_folder: Some("/videos".into()),
            ..Settings::default()
        });
        start_app_with(store, LibraryFiles::in_memory(), None, false, cx);
        assert_eq!(
            shown(ABOUT, cx),
            "Recording starts by itself when you play."
        );

        cx.update(|cx| {
            let why = "The recorder stopped.".into();
            ShownNotice::set(Some(Notice::RecorderDown { why }), cx);
        });
        cx.run_until_parked();

        assert_eq!(shown(ABOUT, cx), "Nothing is recorded right now.");
    }

    #[gpui_kit::test]
    fn the_record_button_starts_a_recording_and_stops_the_one_that_runs(cx: &mut TestAppContext) {
        let (requests, engine) = mpsc::channel();
        let store = SettingsStore {
            engine: Some(requests),
            ..SettingsStore::detached(Default::default())
        };
        let events = start_app_with(store, LibraryFiles::in_memory(), None, false, cx);
        let label = |cx: &mut TestAppContext| {
            let window = cx.windows()[0];
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.find(RECORD).label().map(str::to_string)
            })
            .unwrap()
        };
        assert_eq!(label(cx).as_deref(), Some("Record"));

        click(RECORD, cx);
        let recording = Status::new("Hades II", Phase::Recording, None, false);
        send(&events, AppEvent::Status(recording), cx);

        assert_eq!(shown(PHASE, cx), "Recording Hades II");
        assert_eq!(label(cx).as_deref(), Some("Stop"));

        click(RECORD, cx);

        let asked = engine
            .try_iter()
            .filter(|asked| matches!(asked, EngineRequest::Act(Action::Record)))
            .count();
        assert_eq!(asked, 2);
    }
}
