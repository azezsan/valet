//! The Sound page: the sound rows a recording holds.
//!
//! Each row is one thing to record, with a name, a level from 0 to 200% and
//! a switch that is off while the row is muted. The four standard rows are always there; a row for an app or for
//! a recording device can be added and removed. Unlike the rest of the
//! settings, a change here is saved and sent to the engine at once, so a
//! level or a mute is heard in the recording that is running. A level is
//! applied when the slider is let go.
//!
//! The rules about the rows are the core's (`recorder_core::sound`).

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Global, SharedString, Subscription, Window, div, px};
use recorder_core::platform::{self, OpenWindow};
use recorder_core::settings::Draft;
use recorder_core::sound::{
    MOST_LEVEL, SoundDevice, SoundRow, SoundSettings, SoundSource, app_name,
};

use crate::pages::capture;
use crate::settings::{SaveError, SettingsStore};
use crate::ui::{self, Banner, Section, Setting, Tone};

/// The page's name in the sidebar.
pub const PAGE: &str = "Sound";

// Element ids. A row's controls are its id with the row's place, from 0.
pub const NAME: &str = "sound-name";
pub const LEVEL: &str = "sound-level";
pub const LEVEL_SLIDER: &str = "sound-level-slider";
/// Said of a row that has no track of its own.
pub const TRACK: &str = "sound-track";
pub const RECORDED: &str = "sound-recorded";
pub const REMOVE: &str = "sound-remove";
/// Shows and hides what can be added.
pub const ADD_MORE: &str = "sound-add-more";
/// With the app's place among those that are open.
pub const OPEN_APP: &str = "sound-open-app";
pub const ADD_OPEN_APP: &str = "sound-add-open-app";
pub const NEW_APP: &str = "sound-new-app";
pub const ADD_APP: &str = "sound-add-app";
/// With the device's place among those that can be added.
pub const ADD_DEVICE: &str = "sound-add-device";
pub const FIND_DEVICES: &str = "sound-find-devices";
pub const NOISE: &str = "sound-remove-noise";
pub const PROBLEM: &str = "sound-problem";

pub const MIX_ONLY: &str = "Mixed in with the rest: only the first five can be changed later.";

/// How far one press of an arrow key moves a level, in percent.
const LEVEL_STEP: f32 = 5.0;

/// Where the recording devices come from. Set in tests; without it they
/// are the ones Windows lists.
#[derive(Clone, Copy)]
pub struct SoundDevices(pub fn() -> Vec<SoundDevice>);

impl Global for SoundDevices {}

fn devices(cx: &App) -> Vec<SoundDevice> {
    match cx.try_global::<SoundDevices>() {
        Some(source) => (source.0)(),
        None => platform::microphones(),
    }
}

pub struct SoundPage {
    store: Entity<SettingsStore>,
    /// One for each saved row, in order.
    rows: Vec<RowControls>,
    new_app: Entity<InputState>,
    devices: Vec<SoundDevice>,
    /// Whether what can be added is shown, and the windows that were open
    /// when it was.
    adding: bool,
    windows: Vec<OpenWindow>,
    /// Why the last change was not saved.
    problem: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// The controls of one row that hold state of their own.
struct RowControls {
    source: SoundSource,
    name: Entity<InputState>,
    level: Entity<SliderState>,
    _subscriptions: [Subscription; 2],
}

impl SoundPage {
    pub fn new(store: Entity<SettingsStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new_app = cx.new(|cx| InputState::new(window, cx).placeholder("Spotify"));
        let _subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&new_app, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.add_app(window, cx);
                }
            }),
        ];
        let mut page = Self {
            store,
            rows: Vec::new(),
            new_app,
            devices: devices(cx),
            adding: false,
            windows: Vec::new(),
            problem: None,
            _subscriptions,
        };
        page.follow_rows(window, cx);
        page
    }

    fn saved(&self, cx: &App) -> SoundSettings {
        self.store.read(cx).saved.sound.clone()
    }

    /// Makes the rows' controls those of the saved rows. Controls are made
    /// again only when a row was added or removed, so typing is not
    /// disturbed by a save.
    fn follow_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.saved(cx);
        let same = self.rows.len() == saved.rows.len()
            && self
                .rows
                .iter()
                .zip(&saved.rows)
                .all(|(c, r)| c.source == r.source);
        if same {
            return;
        }
        self.rows = saved
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let name = cx.new(|cx| InputState::new(window, cx).default_value(row.name.clone()));
                let level = cx.new(|_| {
                    SliderState::new()
                        .min(0.0)
                        .max(f32::from(MOST_LEVEL))
                        .step(LEVEL_STEP)
                        .default_value(f32::from(row.level))
                });
                let _subscriptions = [
                    cx.subscribe_in(&name, window, move |this, _, event, window, cx| {
                        if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                            this.rename(index, window, cx);
                        }
                    }),
                    cx.subscribe(&level, move |this, _, event, cx| match event {
                        // The number beside the slider follows the drag.
                        SliderEvent::Change(_) => cx.notify(),
                        SliderEvent::Release(value) => {
                            let level = value.end().round().clamp(0.0, f32::from(MOST_LEVEL));
                            this.change(cx, |sound| sound.rows[index].level = level as u16);
                        }
                    }),
                ];
                RowControls {
                    source: row.source.clone(),
                    name,
                    level,
                    _subscriptions,
                }
            })
            .collect();
    }

    /// Saves the sound rows with `change` made to them, which also sends
    /// them to the engine. The other settings are saved as they were.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut SoundSettings)) {
        let saved = self.store.read(cx).saved.clone();
        let mut draft = Draft::of(&saved);
        change(&mut draft.sound);
        draft.sound = draft.sound.normalized();
        if draft.sound == saved.sound {
            return;
        }
        let result = self.store.update(cx, |store, cx| store.save(&draft, cx));
        self.problem = match result {
            Ok(()) => None,
            Err(SaveError::Failed(message)) => Some(message.into()),
            // Another setting, saved earlier, is refused now.
            Err(SaveError::Refused(refusals)) => {
                let first = refusals.into_iter().next();
                Some(first.map(|r| r.message).unwrap_or_default().into())
            }
        };
        cx.notify();
    }

    fn rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.rows.get(index).map(|row| row.name.clone()) else {
            return;
        };
        let typed = input.read(cx).value().to_string();
        self.change(cx, |sound| sound.rows[index].name = typed);
        // A name left empty goes back to the row's usual one.
        let name = self.saved(cx).rows.get(index).map(|row| row.name.clone());
        if let Some(name) = name
            && name != input.read(cx).value().as_ref()
        {
            input.update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    fn add_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.new_app.read(cx).value().to_string();
        self.change(cx, |sound| {
            sound.add_app(&typed);
        });
        self.new_app
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// The devices that have no row yet.
    fn devices_to_add(&self, cx: &App) -> Vec<SoundDevice> {
        let saved = self.saved(cx);
        let has_row = |device: &SoundDevice| {
            saved
                .rows
                .iter()
                .any(|row| matches!(&row.source, SoundSource::Device { id } if *id == device.id))
        };
        self.devices
            .iter()
            .filter(|device| !has_row(device))
            .cloned()
            .collect()
    }
}

impl SoundPage {
    /// One thing that is recorded: its name, its level, and whether it is
    /// recorded at all.
    fn row(
        &self,
        index: usize,
        row: &SoundRow,
        on_a_track: bool,
        controls: &RowControls,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let level = controls.level.read(cx).value().end().round();
        let icon = match &row.source {
            SoundSource::Microphone | SoundSource::Device { .. } => IconName::Mic,
            SoundSource::Game => IconName::Gamepad2,
            SoundSource::VoiceChat => IconName::MessagesSquare,
            SoundSource::Other => IconName::Volume2,
            SoundSource::App { .. } => IconName::AppWindow,
        };
        let remove = Button::new((REMOVE, index))
            .ghost()
            .small()
            .icon(IconName::X)
            .tooltip("Remove")
            .accessibility_label("Remove")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(cx, |sound| {
                    sound.remove(index);
                });
            }));
        let line = h_flex()
            .w_full()
            .gap_3()
            .child(
                Icon::new(icon)
                    .size_5()
                    .flex_shrink_0()
                    .text_color(match row.muted {
                        true => muted.opacity(0.5),
                        false => muted,
                    }),
            )
            // Reads as a name and is typed in where it stands.
            .child(
                div().w(px(170.)).flex_shrink_0().child(
                    Input::new(&controls.name)
                        .id((NAME, index))
                        .appearance(false),
                ),
            )
            .child(
                div()
                    .id((LEVEL_SLIDER, index))
                    .test_support()
                    .flex_1()
                    .min_w(px(80.))
                    .child(Slider::new(&controls.level).disabled(row.muted)),
            )
            .child(
                div().w(px(44.)).flex_shrink_0().text_right().child(
                    Label::new(format!("{level}%"))
                        .id((LEVEL, index))
                        .text_sm()
                        .text_color(muted),
                ),
            )
            .child(
                Switch::new((RECORDED, index))
                    .accessibility_label(format!("Record {}", row.name))
                    .checked(!row.muted)
                    .on_change(cx.listener(move |this, recorded: &bool, _, cx| {
                        let muted = !*recorded;
                        this.change(cx, |sound| sound.rows[index].muted = muted);
                    })),
            )
            .children(row.source.is_added().then_some(remove));
        v_flex()
            .w_full()
            .gap_1()
            .child(line)
            .children((!on_a_track).then(|| {
                Label::new(MIX_ONLY)
                    .id((TRACK, index))
                    .text_xs()
                    .text_color(muted)
            }))
    }

    /// The apps that can get a row: those open now, and any by name.
    fn apps_to_add(&self, saved: &SoundSettings, cx: &Context<Self>) -> Section {
        let have: Vec<String> = saved
            .rows
            .iter()
            .filter_map(|row| match &row.source {
                SoundSource::App { exe } => Some(exe.clone()),
                _ => None,
            })
            .collect();
        let open = capture::open_apps(&self.windows, &have)
            .into_iter()
            .enumerate()
            .map(|(place, app)| {
                let exe = app.exe.clone();
                capture::app_row(app_name(&app.exe), (OPEN_APP, place), Some(app.title), cx).child(
                    Button::new((ADD_OPEN_APP, place))
                        .label("Add")
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(cx, |sound| {
                                sound.add_app(&exe);
                            });
                        })),
                )
            });
        let by_name = Setting::new("Not open right now?")
            .help("Type the name of its program.")
            .control(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .w(px(170.))
                            .child(Input::new(&self.new_app).id(NEW_APP)),
                    )
                    .child(
                        Button::new(ADD_APP)
                            .label("Add")
                            .on_click(cx.listener(|this, _, window, cx| this.add_app(window, cx))),
                    ),
            );
        Section::new("Add an app").rows(open).row(by_name)
    }

    fn devices_section(&self, cx: &Context<Self>) -> Section {
        let to_add = self.devices_to_add(cx);
        let none = to_add.is_empty().then(|| {
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No other microphone is connected.")
        });
        let rows = to_add.into_iter().enumerate().map(|(place, device)| {
            let name = device.name.clone();
            let add = Button::new((ADD_DEVICE, place))
                .label("Add")
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |sound| {
                        sound.add_device(&device);
                    });
                }));
            Setting::new(name).icon(IconName::Mic).control(add)
        });
        let again = Setting::new("Just plugged it in?").control(
            Button::new(FIND_DEVICES)
                .ghost()
                .small()
                .icon(IconName::RefreshCw)
                .label("Look again")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.devices = devices(cx);
                    cx.notify();
                })),
        );
        Section::new("Add a microphone")
            .rows(rows)
            .rows(none)
            .row(again)
    }
}

impl Render for SoundPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_rows(window, cx);
        let saved = self.saved(cx);

        let rows = saved
            .rows
            .iter()
            .zip(&self.rows)
            .enumerate()
            .map(|(index, (row, controls))| {
                self.row(index, row, saved.track_of(index).is_some(), controls, cx)
            });
        let mix = Section::untitled().rows(rows);

        let noise = Section::new("Microphone").row(
            Setting::new("Remove background noise")
                .help("Takes out fans, keyboards and other steady sounds.")
                .control(
                    Switch::new(NOISE)
                        .accessibility_label("Remove background noise")
                        .checked(saved.remove_microphone_noise)
                        .on_change(cx.listener(|this, on: &bool, _, cx| {
                            let on = *on;
                            this.change(cx, |sound| sound.remove_microphone_noise = on);
                        })),
                ),
        );

        let more = v_flex()
            .gap_2()
            .items_start()
            .child(
                Button::new(ADD_MORE)
                    .ghost()
                    .small()
                    .icon(match self.adding {
                        true => IconName::ChevronDown,
                        false => IconName::Plus,
                    })
                    .label("Add an app or another microphone")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.adding = !this.adding;
                        this.windows = capture::open_windows(cx);
                        cx.notify();
                    })),
            )
            .when(self.adding, |part| {
                part.child(
                    v_flex()
                        .w_full()
                        .gap_4()
                        .child(self.apps_to_add(&saved, cx))
                        .child(self.devices_section(cx)),
                )
            });

        let problem = self.problem.clone().map(|problem| {
            Banner::new(Tone::Problem, Label::new(problem).id(PROBLEM)).into_any_element()
        });
        let parts = problem.into_iter().chain([
            mix.into_any_element(),
            more.into_any_element(),
            noise.into_any_element(),
        ]);
        ui::page(
            "sound-fields",
            PAGE,
            "What is heard in your recordings, and how loud. Each sound is kept on its own, so \
             you can still change it when you edit.",
            cx,
            parts.collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{ElementId, TestAppContext, WindowOptions};
    use recorder_core::settings::Settings;

    use super::*;
    use crate::engine::EngineRequest;

    /// The page alone in a window, with a settings file in a temp
    /// folder and the far end of what the engine thread would hear.
    struct Fixture {
        store: Entity<SettingsStore>,
        engine: Receiver<EngineRequest>,
        _dir: tempfile::TempDir,
    }

    fn two_devices() -> Vec<SoundDevice> {
        let device = |id: &str, name: &str| SoundDevice {
            id: id.into(),
            name: name.into(),
            is_default: false,
            enumerator: "USB".into(),
        };
        vec![
            device("{yeti}", "Microphone (Yeti)"),
            device("{line-in}", "Line In (Scarlett)"),
        ]
    }

    impl Fixture {
        fn new(sound: SoundSettings, cx: &mut TestAppContext) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            let saved = Settings {
                sound,
                ..Settings::default()
            };
            saved.save(&path).unwrap();
            let (requests, engine) = mpsc::channel();
            let store = cx.update(|cx| {
                gpui_kit::init(cx);
                cx.set_global(SoundDevices(two_devices));
                cx.new(|_| SettingsStore {
                    path: Some(path),
                    engine: Some(requests),
                    ..SettingsStore::detached(saved)
                })
            });
            cx.update(|cx| {
                let store = store.clone();
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    cx.new(|cx| SoundPage::new(store, window, cx))
                })
                .detach();
            });
            cx.run_until_parked();
            Self {
                store,
                engine,
                _dir: dir,
            }
        }

        fn in_window<R>(
            &self,
            cx: &mut TestAppContext,
            act: impl FnOnce(&mut Window, &mut App) -> R,
        ) -> R {
            let window = cx.windows()[0];
            let result = cx
                .update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    let result = act(window, cx);
                    window.render_frame(cx);
                    result
                })
                .unwrap();
            cx.run_until_parked();
            result
        }

        fn click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| window.click(id, cx));
        }

        fn type_into(&self, id: impl Into<ElementId>, text: &str, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| {
                window.click(id, cx);
                window.press("secondary-a", cx);
                window.press("backspace", cx);
                window.input(text, cx);
            });
        }

        fn press(&self, key: &str, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| window.press(key, cx));
        }

        fn shown(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Option<String> {
            self.in_window(cx, |window, _| {
                window
                    .try_find(id)
                    .map(|element| element.value().unwrap_or_default().to_string())
            })
        }

        fn checked(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
            self.in_window(cx, |window, _| window.find(id).checked().unwrap())
        }

        /// The sound rows as saved.
        fn saved(&self, cx: &mut TestAppContext) -> SoundSettings {
            let store = self.store.clone();
            let (saved, path) = cx.update(|cx| {
                let store = store.read(cx);
                (store.saved.sound.clone(), store.path.clone().unwrap())
            });
            assert_eq!(Settings::load(&path).sound, saved, "the file has them too");
            saved
        }

        /// The sound rows the engine thread was handed, oldest first.
        fn applied(&self) -> Vec<SoundSettings> {
            self.engine
                .try_iter()
                .filter_map(|request| match request {
                    EngineRequest::ApplySettings(settings) => Some(settings.sound),
                    _ => None,
                })
                .collect()
        }
    }

    #[gpui_kit::test]
    fn the_four_standard_rows_are_shown(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);

        let names: Vec<_> = (0..4usize)
            .map(|row| f.shown((NAME, row), cx).unwrap())
            .collect();
        assert_eq!(names, ["Microphone", "Game", "Voice chat", "Other sounds"]);
        assert_eq!(f.shown((LEVEL, 1usize), cx).as_deref(), Some("100%"));
        assert!(f.checked((RECORDED, 1usize), cx));
        assert_eq!(f.shown((REMOVE, 0usize), cx), None, "a standard row stays");
    }

    #[gpui_kit::test]
    fn a_mute_is_saved_and_reaches_the_engine_at_once(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);

        f.click((RECORDED, 2usize), cx);

        assert!(!f.checked((RECORDED, 2usize), cx));
        let saved = f.saved(cx);
        assert!(saved.rows[2].muted);
        assert_eq!(f.applied(), [saved]);
    }

    #[gpui_kit::test]
    fn a_level_is_set_with_the_slider_and_the_keys(cx: &mut TestAppContext) {
        let mut sound = SoundSettings::default();
        sound.rows[1].level = 40;
        let f = Fixture::new(sound, cx);
        assert_eq!(f.shown((LEVEL, 1usize), cx).as_deref(), Some("40%"));

        // The middle of a slider from 0 to 200.
        f.click((LEVEL_SLIDER, 1usize), cx);

        assert_eq!(f.shown((LEVEL, 1usize), cx).as_deref(), Some("100%"));
        assert_eq!(f.saved(cx).rows[1].level, 100);

        f.press("right", cx);
        f.press("end", cx);

        assert_eq!(f.shown((LEVEL, 1usize), cx).as_deref(), Some("200%"));
        let levels: Vec<_> = f.applied().iter().map(|s| s.rows[1].level).collect();
        assert_eq!(levels, [100, 105, 200]);
    }

    #[gpui_kit::test]
    fn a_row_is_renamed_when_its_name_is_left(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);

        f.type_into((NAME, 1usize), "Deadlock", cx);
        assert_eq!(f.saved(cx).rows[1].name, "Game", "not while typing");
        f.press("enter", cx);

        assert_eq!(f.saved(cx).rows[1].name, "Deadlock");
        assert_eq!(f.saved(cx).track_names()[2], "Deadlock");
    }

    #[gpui_kit::test]
    fn a_name_left_empty_goes_back_to_the_row_s_usual_one(cx: &mut TestAppContext) {
        let mut sound = SoundSettings::default();
        sound.rows[1].name = "Deadlock".into();
        let f = Fixture::new(sound, cx);

        f.type_into((NAME, 1usize), "", cx);
        f.press("enter", cx);

        assert_eq!(f.saved(cx).rows[1].name, "Game");
        assert_eq!(f.shown((NAME, 1usize), cx).as_deref(), Some("Game"));
    }

    #[gpui_kit::test]
    fn an_app_is_added_as_a_row_and_can_be_removed_again(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);

        f.click(ADD_MORE, cx);
        f.type_into(NEW_APP, "Spotify", cx);
        f.click(ADD_APP, cx);

        let saved = f.saved(cx);
        assert_eq!(
            saved.rows[4].source,
            SoundSource::App {
                exe: "spotify.exe".into()
            }
        );
        assert_eq!(f.shown((NAME, 4usize), cx).as_deref(), Some("Spotify"));
        assert_eq!(f.shown((TRACK, 4usize), cx), None, "it has its own track");
        assert_eq!(
            f.shown(NEW_APP, cx).as_deref(),
            Some(""),
            "ready for another"
        );

        f.click((REMOVE, 4usize), cx);

        assert_eq!(f.saved(cx), SoundSettings::default());
        assert_eq!(f.shown((NAME, 4usize), cx), None);
    }

    #[gpui_kit::test]
    fn an_app_that_is_open_is_added_with_its_button(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);
        cx.update(|cx| {
            cx.set_global(capture::OpenApps::new(|| {
                vec![OpenWindow {
                    id: 1,
                    pid: 7,
                    exe: "Spotify.exe".into(),
                    title: "A song".into(),
                    class: "Window".into(),
                    minimised: false,
                    in_front: false,
                }]
            }));
        });
        assert_eq!(f.shown((OPEN_APP, 0usize), cx), None, "not until asked for");

        f.click(ADD_MORE, cx);
        assert_eq!(f.shown((OPEN_APP, 0usize), cx).as_deref(), Some("Spotify"));
        f.click((ADD_OPEN_APP, 0usize), cx);

        assert_eq!(
            f.saved(cx).rows[4].source,
            SoundSource::App {
                exe: "spotify.exe".into()
            }
        );
        assert_eq!(f.shown((OPEN_APP, 0usize), cx), None, "it has a row now");
    }

    #[gpui_kit::test]
    fn a_sixth_row_is_said_to_be_in_the_full_mix_only(cx: &mut TestAppContext) {
        let mut sound = SoundSettings::default();
        sound.add_app("spotify.exe");
        sound.add_app("chrome.exe");
        let f = Fixture::new(sound, cx);

        assert_eq!(f.shown((TRACK, 4usize), cx), None);
        assert_eq!(f.shown((TRACK, 5usize), cx).as_deref(), Some(MIX_ONLY));
    }

    #[gpui_kit::test]
    fn a_recording_device_is_added_under_its_name_and_offered_once(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);

        f.click(ADD_MORE, cx);
        f.click((ADD_DEVICE, 1usize), cx);

        let saved = f.saved(cx);
        assert_eq!(
            saved.rows[4],
            SoundRow {
                name: "Line In (Scarlett)".into(),
                ..SoundRow::new(SoundSource::Device {
                    id: "{line-in}".into()
                })
            }
        );
        // Only the other device is still on offer.
        assert!(f.shown((ADD_DEVICE, 0usize), cx).is_some());
        assert_eq!(f.shown((ADD_DEVICE, 1usize), cx), None);
    }

    #[gpui_kit::test]
    fn the_noise_switch_is_saved_and_reaches_the_engine(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);
        assert!(!f.checked(NOISE, cx));

        f.click(NOISE, cx);

        assert!(f.checked(NOISE, cx));
        assert!(f.saved(cx).remove_microphone_noise);
        assert!(f.applied()[0].remove_microphone_noise);
    }

    #[gpui_kit::test]
    fn a_change_that_cannot_be_saved_says_why_and_changes_nothing(cx: &mut TestAppContext) {
        let f = Fixture::new(SoundSettings::default(), cx);
        f.store.update(cx, |store, _| store.path = None);

        f.click((RECORDED, 0usize), cx);

        assert_eq!(
            f.shown(PROBLEM, cx).as_deref(),
            Some("The app has no folder to keep its settings in.")
        );
        assert!(f.checked((RECORDED, 0usize), cx));
        assert!(f.applied().is_empty());
    }
}
