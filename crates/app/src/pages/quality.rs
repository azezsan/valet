//! The Recording page: how recordings look, how big they are, and what they
//! are a picture of ([`CapturePage`]). A change is saved as it is made.
//!
//! The page only offers what the core's rules allow (`recorder_core::quality`)
//! and what is of use on this screen: no resolution above the screen's, and
//! no frame rate it does not show unless one is chosen, which is then warned
//! about. Each level says what an hour of play takes, in the core's own
//! numbers. A saved change is used from the next recording; the built-in
//! recorder sees to that.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window, div, px};
use recorder_core::quality::{
    Codec, FRAME_RATES, Level, Quality, Resolution, Screen, above_refresh_rate,
};
use recorder_core::settings::{Draft, Field, QualityDraft, Refusal, Settings};

use crate::pages::capture::CapturePage;
use crate::settings::{SaveError, SettingsStore};
use crate::ui::{self, Banner, Section, Setting, Tone};

/// The page's name in the sidebar.
pub const PAGE: &str = "Recording";

// Element ids. Each choice is a radio with an id of its own, below.
pub const CUSTOM_QUALITY: &str = "custom-quality";
pub const CUSTOM_QUALITY_ERROR: &str = "custom-quality-error";
pub const CUSTOM_TOP: &str = "custom-top-bitrate";
pub const CUSTOM_TOP_ERROR: &str = "custom-top-bitrate-error";
/// Shown while the frame rate chosen is above the screen's.
pub const FRAME_RATE_WARNING: &str = "frame-rate-warning";
/// What the choice comes to on this screen.
pub const SUMMARY: &str = "quality-summary";
/// Why the last change could not be stored.
pub const SAVE_MESSAGE: &str = "save-quality-message";
/// Shows and hides what most people never need.
pub const ADVANCED: &str = "quality-advanced";

/// The levels to choose from, with what each is good for. Custom is a
/// switch under Advanced.
const LEVELS: [(Level, &str); 4] = [
    (Level::Light, "Small files, good for long sessions."),
    (Level::Balanced, "Looks good and keeps files reasonable."),
    (Level::High, "Sharp even when a lot is moving."),
    (Level::Ultra, "The sharpest picture, for editing."),
];

// HDR recordings (#88).
pub const HDR: &str = "hdr";
/// Shown while HDR is on with a codec that cannot hold it.
pub const HDR_WARNING: &str = "hdr-warning";

pub fn level_id(level: Level) -> &'static str {
    match level {
        Level::Light => "level-light",
        Level::Balanced => "level-balanced",
        Level::High => "level-high",
        Level::Ultra => "level-ultra",
        Level::Custom => "level-custom",
    }
}

pub fn codec_id(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "codec-h264",
        Codec::Hevc => "codec-hevc",
        Codec::Av1 => "codec-av1",
    }
}

pub fn resolution_id(resolution: Resolution) -> &'static str {
    match resolution {
        Resolution::Native => "resolution-native",
        Resolution::P2160 => "resolution-2160",
        Resolution::P1440 => "resolution-1440",
        Resolution::P1080 => "resolution-1080",
        Resolution::P720 => "resolution-720",
    }
}

/// The id of a frame rate's radio. Only the rates in `FRAME_RATES` have one.
pub fn frame_rate_id(frames_per_second: u32) -> &'static str {
    match frames_per_second {
        30 => "frame-rate-30",
        60 => "frame-rate-60",
        90 => "frame-rate-90",
        120 => "frame-rate-120",
        144 => "frame-rate-144",
        165 => "frame-rate-165",
        _ => "frame-rate-240",
    }
}

pub struct QualityPage {
    store: Entity<SettingsStore>,
    // What the controls show. Together they are the draft.
    level: Level,
    codec: Codec,
    resolution: Resolution,
    frames_per_second: u32,
    custom_quality: Entity<InputState>,
    custom_top_mbps: Entity<InputState>,
    hdr: bool,
    /// The core's refusals from the last save.
    refusals: Vec<Refusal>,
    /// Why the last change could not be stored.
    message: Option<SharedString>,
    advanced_open: bool,
    /// What is recorded.
    capture: Entity<CapturePage>,
    _subscriptions: Vec<Subscription>,
}

impl QualityPage {
    pub fn new(store: Entity<SettingsStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = QualityDraft::of(&store.read(cx).saved.quality);
        let mut input = |text: &str| cx.new(|cx| InputState::new(window, cx).default_value(text));
        let custom_quality = input(&draft.custom_quality);
        let custom_top_mbps = input(&draft.custom_top_mbps);
        let _subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe(&custom_quality, Self::on_typed),
            cx.subscribe(&custom_top_mbps, Self::on_typed),
        ];
        // Whoever chose one of these finds it again.
        let advanced_open =
            draft.level == Level::Custom || draft.hdr || draft.codec != Quality::default().codec;
        Self {
            capture: cx.new(|cx| CapturePage::new(store.clone(), cx)),
            advanced_open,
            store,
            level: draft.level,
            codec: draft.codec,
            resolution: draft.resolution,
            frames_per_second: draft.frames_per_second,
            custom_quality,
            custom_top_mbps,
            hdr: draft.hdr,
            refusals: Vec::new(),
            message: None,
            _subscriptions,
        }
    }

    /// What the controls hold now.
    fn draft(&self, cx: &Context<Self>) -> QualityDraft {
        let typed = |input: &Entity<InputState>| input.read(cx).value().to_string();
        QualityDraft {
            level: self.level,
            codec: self.codec,
            resolution: self.resolution,
            frames_per_second: self.frames_per_second,
            custom_quality: typed(&self.custom_quality),
            custom_top_mbps: typed(&self.custom_top_mbps),
            hdr: self.hdr,
        }
    }

    fn on_typed(&mut self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            self.save(cx);
        }
    }

    /// Saves the quality and nothing else: the other settings stay as they
    /// were last saved, whatever another page holds unsaved.
    fn save(&mut self, cx: &mut Context<Self>) {
        let draft = Draft {
            quality: self.draft(cx),
            ..Draft::of(&self.store.read(cx).saved)
        };
        let saved = self.store.update(cx, |store, cx| store.save(&draft, cx));
        self.refusals.clear();
        self.message = None;
        match saved {
            Ok(()) => {}
            Err(SaveError::Refused(refusals)) => {
                self.refusals = refusals;
                self.advanced_open = true;
            }
            Err(SaveError::Failed(message)) => self.message = Some(message.into()),
        }
        cx.notify();
    }

    fn refusal(&self, field: Field) -> Option<SharedString> {
        self.refusals
            .iter()
            .find(|refusal| refusal.field == field)
            .map(|refusal| refusal.message.clone().into())
    }

    /// What the draft comes to on `screen`, in words. `None` while Custom's
    /// numbers cannot be read.
    fn summary(&self, screen: Option<Screen>, cx: &Context<Self>) -> Option<String> {
        let draft = Draft {
            quality: self.draft(cx),
            ..Draft::of(&self.store.read(cx).saved)
        };
        let quality = draft.check(&Settings::default(), |_| None).ok()?.quality;
        let screen = screen.unwrap_or(Screen::ASSUMED);
        let (width, height) = screen.size_at(quality.resolution.height_on(screen));
        let rate = quality.rate((width, height), quality.frames_per_second, quality.codec);
        Some(format!(
            "{width}×{height} at {} frames a second in {}: {} Mbps at most, about {} GB an hour \
             at most.",
            quality.frames_per_second,
            quality.codec.name(),
            rate.top_kbps.div_ceil(1000),
            gigabytes_an_hour(rate.top_kbps),
        ))
    }
}

impl QualityPage {
    /// How many gigabytes an hour of play takes at most at `level`, with
    /// the rest as it is chosen.
    fn gigabytes_an_hour(&self, level: Level, screen: Option<Screen>) -> u64 {
        let quality = Quality {
            level,
            ..Quality::default()
        };
        let screen = screen.unwrap_or(Screen::ASSUMED);
        let size = screen.size_at(self.resolution.height_on(screen));
        gigabytes_an_hour(
            quality
                .rate(size, self.frames_per_second, self.codec)
                .top_kbps,
        )
    }

    fn levels(&self, screen: Option<Screen>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let levels = LEVELS.map(|(level, about)| {
            let size = self.gigabytes_an_hour(level, screen);
            Radio::new(level_id(level)).label(level.name()).child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(format!("{about} Up to {size} GB an hour.")),
            )
        });
        RadioGroup::vertical("quality-level")
            .gap_3()
            // None of them while the numbers are set by hand.
            .selected_index(LEVELS.iter().position(|(level, _)| *level == self.level))
            .children(levels)
            .on_change(cx.listener(|this, chosen: &usize, _, cx| {
                this.level = LEVELS[*chosen].0;
                this.save(cx);
            }))
    }

    fn resolutions(&self, screen: Option<Screen>, cx: &Context<Self>) -> impl IntoElement + use<> {
        // Never larger than the screen: only its own size and what is
        // below it.
        let choices = Resolution::choices(screen);
        let chosen = match choices.contains(&self.resolution) {
            true => self.resolution,
            // One saved for a larger screen records at this screen's size.
            false => Resolution::Native,
        };
        ui::segments(cx).children(choices.into_iter().map(|resolution| {
            let name = match resolution {
                Resolution::Native => "Same as screen",
                smaller => smaller.name(),
            };
            ui::segment(resolution_id(resolution), name, resolution == chosen).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.resolution = resolution;
                    this.save(cx);
                }),
            )
        }))
    }

    fn frame_rates(&self, screen: Option<Screen>, cx: &Context<Self>) -> impl IntoElement + use<> {
        // More than the screen shows is only on offer while it is chosen.
        let rates = FRAME_RATES
            .into_iter()
            .filter(|&rate| rate == self.frames_per_second || !above_refresh_rate(rate, screen));
        ui::segments(cx).children(rates.map(|rate| {
            let chosen = rate == self.frames_per_second;
            ui::segment(frame_rate_id(rate), rate.to_string(), chosen).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.frames_per_second = rate;
                    this.save(cx);
                },
            ))
        }))
    }

    /// What most people never need: the file format, HDR, and numbers set
    /// by hand.
    fn advanced(&self, screen: Option<Screen>, cx: &Context<Self>) -> Section {
        let warning = |id, text: String| {
            Label::new(text)
                .id(id)
                .text_sm()
                .text_color(cx.theme().warning)
        };
        let codecs = ui::segments(cx).children(Codec::ALL.map(|codec| {
            ui::segment(codec_id(codec), codec.name(), codec == self.codec).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.codec = codec;
                    this.save(cx);
                },
            ))
        }));
        let codec = Setting::new("Video format")
            .help(
                "H.264 plays everywhere. HEVC and AV1 make smaller files, if your graphics card \
                 can record them.",
            )
            .control(codecs);
        // HDR recordings (#88).
        let hdr = Setting::new("HDR")
            .help(
                "Keeps the game's brightness while Windows HDR is on. Needs HEVC or AV1, and an \
                 HDR screen to watch on.",
            )
            .control(
                Switch::new(HDR)
                    .accessibility_label("HDR")
                    .checked(self.hdr)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        this.hdr = *checked;
                        this.save(cx);
                    })),
            )
            .under_all((self.hdr && !self.codec.holds_hdr()).then(|| {
                warning(
                    HDR_WARNING,
                    format!(
                        "{} cannot hold HDR, so recordings are made without it. Choose HEVC or \
                         AV1 to keep the game's brightness.",
                        self.codec.name()
                    ),
                )
            }));
        let custom = self.level == Level::Custom;
        let by_hand = Setting::new("Set the quality by hand")
            .help("Instead of one of the levels above.")
            .control(
                Switch::new(level_id(Level::Custom))
                    .accessibility_label("Set the quality by hand")
                    .checked(custom)
                    .on_change(cx.listener(|this, checked: &bool, _, cx| {
                        this.level = match checked {
                            true => Level::Custom,
                            false => Quality::default().level,
                        };
                        this.save(cx);
                    })),
            );
        let number =
            |id, input: &Entity<InputState>| div().w(px(88.)).child(Input::new(input).id(id));
        let refused = |id, field| {
            self.refusal(field)
                .map(|message| ui::problem(id, message, cx))
        };
        let numbers = custom.then(|| {
            [
                Setting::new("Quality value")
                    .help("12 is the sharpest, 45 makes the smallest files.")
                    .control(number(CUSTOM_QUALITY, &self.custom_quality))
                    .under_all(refused(CUSTOM_QUALITY_ERROR, Field::CustomQuality)),
                Setting::new("Top bitrate")
                    .help("In Mbps. The most a busy picture may take.")
                    .control(number(CUSTOM_TOP, &self.custom_top_mbps))
                    .under_all(refused(CUSTOM_TOP_ERROR, Field::CustomTopMbps)),
            ]
        });
        let summary = self.summary(screen, cx).map(|summary| {
            Label::new(summary)
                .id(SUMMARY)
                .text_sm()
                .text_color(cx.theme().muted_foreground)
        });
        Section::untitled()
            .row(codec)
            .row(hdr)
            .row(by_hand)
            .rows(numbers.into_iter().flatten())
            .rows(summary)
    }
}

/// Kilobits a second to gigabytes an hour.
fn gigabytes_an_hour(kbps: u32) -> u64 {
    (u64::from(kbps) * 3600 / 8).div_ceil(1_000_000)
}

impl Render for QualityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let screen = (self.store.read(cx).screen)();
        let failed = self.message.clone().map(|message| {
            Banner::new(Tone::Problem, Label::new(message).id(SAVE_MESSAGE)).into_any_element()
        });
        let too_fast = screen
            .filter(|_| above_refresh_rate(self.frames_per_second, screen))
            .map(|screen| {
                Label::new(format!(
                    "Your screen shows {} frames a second. Recording {} makes bigger files with \
                     nothing more to see.",
                    screen.refresh, self.frames_per_second
                ))
                .id(FRAME_RATE_WARNING)
                .text_sm()
                .text_color(cx.theme().warning)
            });
        let picture = Section::new("Picture quality").row(self.levels(screen, cx));
        let size = Section::new("Size and smoothness")
            .row(
                Setting::new("Resolution")
                    .help("Smaller pictures make smaller files.")
                    .control(self.resolutions(screen, cx)),
            )
            .row(
                Setting::new("Frames a second")
                    .help("More is smoother, and makes bigger files.")
                    .control(self.frame_rates(screen, cx))
                    .under_all(too_fast),
            );
        let advanced = v_flex()
            .gap_2()
            .items_start()
            .child(
                ui::advanced(ADVANCED, self.advanced_open, cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        // Never closed over a number that keeps the page
                        // from saving.
                        this.advanced_open = !this.advanced_open || !this.refusals.is_empty();
                        cx.notify();
                    },
                )),
            )
            .when(self.advanced_open, |part| {
                part.child(self.advanced(screen, cx))
            });
        let parts = failed.into_iter().chain([
            picture.into_any_element(),
            size.into_any_element(),
            self.capture.clone().into_any_element(),
            advanced.into_any_element(),
        ]);
        ui::page(
            "quality-fields",
            PAGE,
            "A change is used from the next recording on.",
            cx,
            parts.collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver};

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, TestAppContext, WindowOptions, size};

    use super::*;
    use crate::engine::EngineRequest;
    use crate::settings::testing::FakeStartWithWindows;
    use recorder_core::quality::Quality;

    const QHD_165: fn() -> Option<Screen> = || {
        Some(Screen {
            width: 2560,
            height: 1440,
            refresh: 165,
        })
    };
    const FULL_HD_60: fn() -> Option<Screen> = || {
        Some(Screen {
            width: 1920,
            height: 1080,
            refresh: 60,
        })
    };

    /// The page alone in a window, with a settings file in a temp folder
    /// and the far end of what the engine thread would hear.
    struct Fixture {
        path: PathBuf,
        engine: Receiver<EngineRequest>,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(saved: Settings, screen: fn() -> Option<Screen>, cx: &mut TestAppContext) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            saved.save(&path).unwrap();
            let (requests, engine) = mpsc::channel();
            let store = SettingsStore {
                saved,
                path: Some(path.clone()),
                engine: Some(requests),
                disk_total: |_| None,
                start_with_windows: Rc::new(FakeStartWithWindows::default()),
                screen,
            };
            cx.update(|cx| {
                gpui_kit::init(cx);
                let store = cx.new(|_| store);
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    cx.new(|cx| QualityPage::new(store, window, cx))
                })
                .detach();
            });
            cx.run_until_parked();
            // Tall enough for the whole page to be in view.
            cx.simulate_window_resize(cx.windows()[0], size(px(1280.), px(1800.)));
            Self {
                path,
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

        fn click(&self, id: &'static str, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| window.click(id, cx));
        }

        /// With what most people never need shown.
        fn with_advanced(
            saved: Settings,
            screen: fn() -> Option<Screen>,
            cx: &mut TestAppContext,
        ) -> Self {
            let fixture = Self::new(saved, screen, cx);
            if !fixture.offered(HDR, cx) {
                fixture.click(ADVANCED, cx);
            }
            fixture
        }

        /// Replaces what the input `id` holds, as a person would.
        fn type_into(&self, id: &'static str, text: &str, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| {
                window.click(id, cx);
                window.press("secondary-a", cx);
                window.press("backspace", cx);
                window.input(text, cx);
            });
        }

        /// The text of the element `id`, or `None` when it is not shown.
        fn shown(&self, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
            self.in_window(cx, |window, _| {
                window
                    .try_find(id)
                    .map(|element| element.value().unwrap_or_default().to_string())
            })
        }

        fn offered(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
            self.in_window(cx, |window, _| window.try_find(id).is_some())
        }

        fn checked(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
            self.in_window(cx, |window, _| window.find(id).checked().unwrap())
        }

        fn file(&self) -> Quality {
            Settings::load(&self.path).quality
        }

        /// The quality the engine thread was handed, oldest first.
        fn applied(&self) -> Vec<Quality> {
            self.engine
                .try_iter()
                .filter_map(|request| match request {
                    EngineRequest::ApplySettings(settings) => Some(settings.quality),
                    _ => None,
                })
                .collect()
        }
    }

    #[gpui_kit::test]
    fn the_page_offers_the_levels_the_codecs_and_the_frame_rates(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);

        for level in Level::ALL {
            assert!(f.offered(level_id(level), cx), "{level:?}");
        }
        for codec in Codec::ALL {
            assert!(f.offered(codec_id(codec), cx), "{codec:?}");
        }
        for rate in FRAME_RATES {
            // The screen shows 165.
            assert_eq!(f.offered(frame_rate_id(rate), cx), rate <= 165, "{rate}");
        }
        // A new install's choices are the ones shown.
        assert!(f.checked(level_id(Level::Balanced), cx));
        assert!(f.checked(codec_id(Codec::H264), cx));
        assert!(f.checked(resolution_id(Resolution::Native), cx));
        assert!(f.checked(frame_rate_id(60), cx));
    }

    #[gpui_kit::test]
    fn no_resolution_larger_than_the_screen_is_offered(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);

        assert!(f.offered(resolution_id(Resolution::Native), cx));
        assert!(f.offered(resolution_id(Resolution::P1080), cx));
        assert!(f.offered(resolution_id(Resolution::P720), cx));
        assert!(!f.offered(resolution_id(Resolution::P1440), cx));
        assert!(!f.offered(resolution_id(Resolution::P2160), cx));
    }

    #[gpui_kit::test]
    fn a_resolution_saved_for_a_larger_screen_shows_as_native(cx: &mut TestAppContext) {
        let saved = Settings {
            quality: Quality {
                resolution: Resolution::P1440,
                ..Quality::default()
            },
            ..Settings::default()
        };
        let f = Fixture::with_advanced(saved, FULL_HD_60, cx);

        assert!(f.checked(resolution_id(Resolution::Native), cx));
        assert_eq!(
            f.shown(SUMMARY, cx).as_deref(),
            Some(
                "1920×1080 at 60 frames a second in H.264: 25 Mbps at most, about 11 GB an hour \
                 at most."
            )
        );
    }

    #[gpui_kit::test]
    fn the_choices_are_saved_and_reach_the_engine(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);

        f.click(level_id(Level::High), cx);
        f.click(codec_id(Codec::Hevc), cx);
        f.click(resolution_id(Resolution::P1080), cx);
        f.click(frame_rate_id(120), cx);

        let chosen = Quality {
            level: Level::High,
            codec: Codec::Hevc,
            resolution: Resolution::P1080,
            frames_per_second: 120,
            ..Quality::default()
        };
        assert_eq!(f.file(), chosen);
        assert_eq!(f.applied().last(), Some(&chosen), "each as it is made");
        assert_eq!(f.shown(SAVE_MESSAGE, cx), None);
    }

    #[gpui_kit::test]
    fn saving_the_quality_leaves_the_other_settings_alone(cx: &mut TestAppContext) {
        let saved = Settings {
            recordings_folder: Some("D:/Videos".into()),
            stop_delay_seconds: 42,
            ..Settings::default()
        };
        let f = Fixture::with_advanced(saved.clone(), QHD_165, cx);

        f.click(codec_id(Codec::Av1), cx);

        let mut expected = saved;
        expected.quality.codec = Codec::Av1;
        assert_eq!(Settings::load(&f.path), expected);
    }

    #[gpui_kit::test]
    fn a_frame_rate_above_the_screen_s_is_warned_about(cx: &mut TestAppContext) {
        let saved = Settings {
            quality: Quality {
                frames_per_second: 120,
                ..Quality::default()
            },
            ..Settings::default()
        };
        let f = Fixture::with_advanced(saved, FULL_HD_60, cx);
        assert_eq!(
            f.shown(FRAME_RATE_WARNING, cx).as_deref(),
            Some(
                "Your screen shows 60 frames a second. Recording 120 makes bigger files with \
                 nothing more to see."
            )
        );

        // It is a warning, not a refusal, and not on offer once another
        // is chosen.
        f.click(frame_rate_id(30), cx);
        assert_eq!(f.shown(FRAME_RATE_WARNING, cx), None);
        assert!(!f.offered(frame_rate_id(120), cx));
    }

    #[gpui_kit::test]
    fn custom_has_its_own_quality_and_top_bitrate(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);
        assert!(!f.offered(CUSTOM_QUALITY, cx));

        f.click(level_id(Level::Custom), cx);
        assert_eq!(f.shown(CUSTOM_QUALITY, cx).as_deref(), Some("22"));
        assert_eq!(f.shown(CUSTOM_TOP, cx).as_deref(), Some("40"));
        f.type_into(CUSTOM_QUALITY, "18", cx);
        f.type_into(CUSTOM_TOP, "75", cx);

        let saved = f.file();
        assert_eq!(saved.level, Level::Custom);
        assert_eq!((saved.custom_quality, saved.custom_top_mbps), (18, 75));
    }

    #[gpui_kit::test]
    fn a_custom_number_out_of_range_is_refused_beside_it(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);

        f.click(level_id(Level::Custom), cx);
        f.type_into(CUSTOM_QUALITY, "5", cx);
        f.type_into(CUSTOM_TOP, "900", cx);

        assert_eq!(
            f.shown(CUSTOM_QUALITY_ERROR, cx).as_deref(),
            Some("Enter a whole number from 12 (sharpest) to 45.")
        );
        assert_eq!(
            f.shown(CUSTOM_TOP_ERROR, cx).as_deref(),
            Some("Enter a whole number of Mbps, from 5 to 200.")
        );
        let file = f.file();
        assert_eq!((file.custom_quality, file.custom_top_mbps), (22, 40));

        // Nothing here saves until they are right, so they stay in view.
        f.click(ADVANCED, cx);
        assert!(f.shown(CUSTOM_TOP_ERROR, cx).is_some());
    }

    #[gpui_kit::test]
    fn the_page_says_what_the_choice_comes_to_on_this_screen(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);
        // Balanced H.264 at 1440p60: 25 Mbps × 1.5.
        assert_eq!(
            f.shown(SUMMARY, cx).as_deref(),
            Some(
                "2560×1440 at 60 frames a second in H.264: 38 Mbps at most, about 17 GB an hour \
                 at most."
            )
        );

        f.click(codec_id(Codec::Av1), cx);
        f.click(resolution_id(Resolution::P1080), cx);
        // 25 Mbps × 0.5625^0.75.
        assert_eq!(
            f.shown(SUMMARY, cx).as_deref(),
            Some(
                "1920×1080 at 60 frames a second in AV1: 17 Mbps at most, about 8 GB an hour at \
                 most."
            )
        );
    }

    #[gpui_kit::test]
    fn with_no_screen_known_every_resolution_is_offered_and_nothing_is_warned(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::with_advanced(Settings::default(), || None, cx);

        for resolution in Resolution::ALL {
            assert!(f.offered(resolution_id(resolution), cx), "{resolution:?}");
        }
        f.click(frame_rate_id(240), cx);
        assert_eq!(f.shown(FRAME_RATE_WARNING, cx), None);
    }

    #[gpui_kit::test]
    fn what_most_people_never_need_is_shown_when_asked_for_or_in_use(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), QHD_165, cx);
        assert!(!f.offered(codec_id(Codec::H264), cx));

        f.click(ADVANCED, cx);
        assert!(f.offered(codec_id(Codec::H264), cx));

        f.click(ADVANCED, cx);
        assert!(!f.offered(codec_id(Codec::H264), cx));
    }

    // HDR recordings (#88).

    #[gpui_kit::test]
    fn hdr_is_a_switch_that_is_off_until_chosen(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);
        assert!(!f.checked(HDR, cx));

        f.click(codec_id(Codec::Hevc), cx);
        f.click(HDR, cx);
        assert!(f.checked(HDR, cx));
        let chosen = Quality {
            codec: Codec::Hevc,
            hdr: true,
            ..Quality::default()
        };
        assert_eq!(f.file(), chosen);
        assert_eq!(f.applied().last(), Some(&chosen));
    }

    #[gpui_kit::test]
    fn a_saved_hdr_choice_shows_as_on(cx: &mut TestAppContext) {
        let saved = Settings {
            quality: Quality {
                codec: Codec::Av1,
                hdr: true,
                ..Quality::default()
            },
            ..Settings::default()
        };
        let f = Fixture::with_advanced(saved, QHD_165, cx);

        assert!(f.checked(HDR, cx));
        assert_eq!(f.shown(HDR_WARNING, cx), None);
    }

    #[gpui_kit::test]
    fn hdr_with_h264_says_recordings_are_normal(cx: &mut TestAppContext) {
        let f = Fixture::with_advanced(Settings::default(), QHD_165, cx);
        // H.264 without HDR: nothing to say.
        assert_eq!(f.shown(HDR_WARNING, cx), None);

        f.click(HDR, cx);
        assert_eq!(
            f.shown(HDR_WARNING, cx).as_deref(),
            Some(
                "H.264 cannot hold HDR, so recordings are made without it. Choose HEVC or AV1 \
                 to keep the game's brightness."
            )
        );
        // It is a warning, not a refusal.
        assert!(f.file().hdr);

        f.click(codec_id(Codec::Hevc), cx);
        assert_eq!(f.shown(HDR_WARNING, cx), None);
    }
}
