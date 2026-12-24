//! The settings that are not of one feature: the General page, and the
//! Storage page with the recordings folder and what happens to old
//! recordings. Both are parts of one view, because the core checks and
//! saves them as one draft.
//!
//! The page holds what its controls show. A change is saved the moment it
//! is made: the draft goes to the [`SettingsStore`], which hands it to the
//! running engine, and the core's refusals come back with the field each
//! concerns and are shown under that field. Only the limits on old
//! recordings wait for a click on Apply, because a lower one deletes
//! recordings. "Start with Windows" is not part of the draft: Windows holds
//! it.
//!
//! The page asks the PC which cloud providers have a folder on it, each
//! time it is brought forward, and offers each as the recordings folder
//! (`recorder_core::cloud`). For a folder inside one it shows "Free up
//! space", or why no retention rule runs there, and a warning while the
//! provider's sync program is not running.
//!
//! To add a setting: give it a field in the core's `Settings` and `Draft`,
//! hold what its control shows here, put it in `draft` and `show`, and
//! render the control with an element id.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, PathPromptOptions, SharedString, Subscription, Window, div, px,
};
use recorder_core::cloud::{self, Found, Provider};
use recorder_core::engine::Status;
use recorder_core::retention::{self, Limit, Usage};
use recorder_core::settings::{Draft, Field, QualityDraft, Refusal, RetentionRule};

use crate::library::LibraryFiles;
use crate::pages::update::UpdateControls;
use crate::settings::{SaveError, SettingsStore};
use crate::ui::{self, Banner, Section, Setting, Tone};

/// The names of the two pages in the sidebar.
pub const GENERAL: &str = "General";
pub const STORAGE_PAGE: &str = "Storage";

/// Which of its two pages the view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPart {
    General,
    Storage,
}

impl SettingsPart {
    pub fn name(self) -> &'static str {
        match self {
            Self::General => GENERAL,
            Self::Storage => STORAGE_PAGE,
        }
    }
}

// Element ids. A field's refusal is shown in the element `<field>-error`.
pub const FOLDER: &str = "recordings-folder";
pub const CHOOSE_FOLDER: &str = "choose-recordings-folder";
pub const CONSOLE_LOG: &str = "console-log";
pub const CHOOSE_CONSOLE_LOG: &str = "choose-console-log";
pub const CLEAR_CONSOLE_LOG: &str = "clear-console-log";
pub const RULE_SIZE_CAP: &str = "rule-size-cap";
pub const RULE_FILL_DISK: &str = "rule-fill-disk";
pub const SIZE_CAP: &str = "size-cap";
pub const SIZE_CAP_ERROR: &str = "size-cap-error";
pub const STORAGE: &str = "storage";
pub const RESERVE_AUTOMATIC: &str = "reserve-automatic";
pub const RESERVE_MANUAL: &str = "reserve-manual";
pub const RESERVE: &str = "reserve";
pub const RESERVE_ERROR: &str = "reserve-error";
pub const STOP_DELAY: &str = "stop-delay";
pub const STOP_DELAY_ERROR: &str = "stop-delay-error";
pub const FOCUS_ON_MATCH_START: &str = "focus-on-match-start";
pub const START_WITH_WINDOWS: &str = "start-with-windows";
pub const START_WITH_WINDOWS_ERROR: &str = "start-with-windows-error";
/// Puts changed limits on old recordings into use, and takes them back.
/// Both are there only while the limits are changed.
pub const SAVE: &str = "save-settings";
/// The element ids of what the rule for old recordings does, and of what
/// Apply would do now.
pub const RULE: &str = "retention-rule-effect";
pub const APPLY_EFFECT: &str = "apply-effect";
pub const CANCEL: &str = "cancel-settings";
/// Why the last change could not be stored.
pub const SAVE_MESSAGE: &str = "save-message";

/// The library's size and how much of it is kept.
pub const USAGE: &str = "library-usage";
/// What the saved retention rule counts and where its limit is.
pub const LIMIT: &str = "retention-limit";

// Cloud folders (#47).
/// The button that sets the recordings folder to the app's own inside a
/// provider's folder. Shown for a provider found on the PC.
pub fn use_provider(provider: Provider) -> &'static str {
    match provider {
        Provider::OneDrive => "use-onedrive",
        Provider::Dropbox => "use-dropbox",
        Provider::GoogleDrive => "use-google-drive",
    }
}
/// The switch shown while the folder is in OneDrive or Dropbox.
pub const FREE_UP_SPACE: &str = "free-up-space";
/// Why no retention rule runs in the folder, shown for Google Drive.
pub const CLOUD_NOTE: &str = "cloud-note";
/// Says that the saved folder's provider is not running.
pub const CLOUD_WARNING: &str = "cloud-warning";

pub const NO_FOLDER: &str = "Not chosen yet. Nothing is recorded until you choose one.";
pub const NO_CONSOLE_LOG: &str = "Found through Steam";

pub struct SettingsPage {
    part: SettingsPart,
    store: Entity<SettingsStore>,
    status: Entity<Status>,
    update: Entity<UpdateControls>,
    // What the controls show. Together they are the draft.
    recordings_folder: Option<String>,
    console_log: Option<String>,
    retention_rule: RetentionRule,
    manual_reserve: bool,
    focus_on_match_start: bool,
    max_size_gb: Entity<InputState>,
    reserve_gb: Entity<InputState>,
    stop_delay_seconds: Entity<InputState>,
    /// The core's refusals from the last save.
    refusals: Vec<Refusal>,
    /// Why the last change could not be stored.
    message: Option<SharedString>,
    /// What Windows says, or why it could not be asked.
    start_with_windows: Result<bool, String>,
    /// Why the last flip of "Start with Windows" did not happen.
    start_with_windows_error: Option<String>,
    library: LibraryFiles,
    /// How much the library under the saved recordings folder holds, as of
    /// the last time it was measured. `None` before the first, and for a
    /// folder that is not set or cannot be read.
    usage: Option<Usage>,
    /// The folder `usage` is of.
    measured_folder: Option<String>,
    /// Counts the measurings, so that only the newest one's answer is used.
    measurings: u64,
    /// "Free up space" (#47), part of the draft.
    free_up_space: bool,
    /// The cloud providers found on the PC when it was last asked.
    found: Vec<Found>,
    /// Says that the saved folder's provider is not running.
    cloud_warning: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(
        store: Entity<SettingsStore>,
        status: Entity<Status>,
        library: LibraryFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = Draft::of(&store.read(cx).saved);
        let start_with_windows = store.read(cx).start_with_windows.is_enabled();
        let mut input = |text: &str| cx.new(|cx| InputState::new(window, cx).default_value(text));
        let max_size_gb = input(&draft.max_size_gb);
        let reserve_gb = input(&draft.reserve_gb);
        let stop_delay_seconds = input(&draft.stop_delay_seconds);
        let _subscriptions = vec![
            cx.observe(&store, |this, store, cx| {
                if store.read(cx).saved.recordings_folder != this.measured_folder {
                    this.measure(cx);
                }
                cx.notify();
            }),
            cx.observe(&status, |_, _, cx| cx.notify()),
            cx.subscribe(&max_size_gb, Self::limit_typed),
            cx.subscribe(&reserve_gb, Self::limit_typed),
            cx.subscribe(&stop_delay_seconds, Self::typed),
        ];
        let mut page = Self {
            library,
            usage: None,
            measured_folder: None,
            measurings: 0,
            part: SettingsPart::General,
            store,
            status,
            update: cx.new(UpdateControls::new),
            recordings_folder: draft.recordings_folder,
            console_log: draft.console_log,
            retention_rule: draft.retention_rule,
            manual_reserve: draft.manual_reserve,
            focus_on_match_start: draft.focus_on_match_start,
            max_size_gb,
            reserve_gb,
            stop_delay_seconds,
            refusals: Vec::new(),
            message: None,
            start_with_windows,
            start_with_windows_error: None,
            free_up_space: draft.free_up_space,
            found: Vec::new(),
            cloud_warning: None,
            _subscriptions,
        };
        page.measure(cx);
        page
    }

    /// The page was brought forward, showing `part`: what it says of the
    /// library is measured again.
    pub fn opened(&mut self, part: SettingsPart, cx: &mut Context<Self>) {
        self.part = part;
        self.refusals.clear();
        // A folder or a log that was refused is not shown as if it were in
        // use, and keeps nothing else from being saved.
        let saved = Draft::of(&self.store.read(cx).saved);
        self.recordings_folder = saved.recordings_folder;
        self.console_log = saved.console_log;
        let saved = saved.stop_delay_seconds;
        if part == SettingsPart::General && self.stop_delay_seconds.read(cx).value() != saved {
            // Still not saved: this says why again.
            self.save(cx);
        }
        self.measure(cx);
        cx.notify();
    }

    /// Measures the library under the saved recordings folder, off the
    /// main thread: it walks the folder.
    fn measure(&mut self, cx: &mut Context<Self>) {
        self.measurings += 1;
        let turn = self.measurings;
        self.measured_folder = self.store.read(cx).saved.recordings_folder.clone();
        let folder = self.measured_folder.clone();
        if folder.is_none() {
            self.usage = None;
        }
        let library = self.library.clone();
        // The PC is asked about cloud folders in the same turn (#47): that
        // reads the registry and a file.
        let measured = cx.background_spawn(async move {
            let found = cloud::find(&*library.cloud);
            let folder = folder.as_deref().map(std::path::Path::new);
            let warning = folder
                .and_then(|folder| cloud::provider_of(&found, folder))
                .and_then(|provider| cloud::not_running(&*library.cloud, provider));
            let usage = folder
                .and_then(|folder| library.items(folder))
                .map(|items| Usage::of(&items));
            (found, warning, usage)
        });
        cx.spawn(async move |this, cx| {
            let (found, warning, usage) = measured.await;
            let _ = this.update(cx, |this, cx| {
                if this.measurings == turn {
                    this.found = found;
                    this.cloud_warning = warning;
                    this.usage = usage;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The cloud provider whose folder `folder` is in, as last found.
    fn provider_of(&self, folder: Option<&String>) -> Option<Provider> {
        cloud::provider_of(&self.found, std::path::Path::new(folder?))
    }

    /// What the saved retention rule counts of the library and where its
    /// limit is, in words.
    fn limit(&self, usage: &Usage, cx: &Context<Self>) -> String {
        let saved = &self.store.read(cx).saved;
        let status = self.status.read(cx);
        let limit = match saved.retention_rule {
            RetentionRule::SizeCap => Limit::SizeCap(retention::gib_to_bytes(saved.max_size_gb)),
            RetentionRule::FillDisk => Limit::FillDisk {
                disk: status
                    .storage
                    .as_ref()
                    .map(|storage| (storage.disk.as_str(), storage.reserve_gb)),
            },
        };
        let provider = self.provider_of(saved.recordings_folder.as_ref());
        retention::limit_text_in(usage, limit, provider)
    }

    /// What the controls hold now.
    fn draft(&self, cx: &Context<Self>) -> Draft {
        let typed = |input: &Entity<InputState>| input.read(cx).value().to_string();
        Draft {
            recordings_folder: self.recordings_folder.clone(),
            retention_rule: self.retention_rule,
            max_size_gb: typed(&self.max_size_gb),
            manual_reserve: self.manual_reserve,
            reserve_gb: typed(&self.reserve_gb),
            // A number that cannot be saved is refused beside its field, so
            // it must not keep the other part of the settings from saving.
            stop_delay_seconds: match self.part {
                SettingsPart::General => typed(&self.stop_delay_seconds),
                SettingsPart::Storage => self.store.read(cx).saved.stop_delay_seconds.to_string(),
            },
            focus_on_match_start: self.focus_on_match_start,
            console_log: self.console_log.clone(),

            // The Sound page saves its own changes at once.
            sound: self.store.read(cx).saved.sound.clone(),

            // The Recording page's to change; this page saves it as it is.
            quality: QualityDraft::of(&self.store.read(cx).saved.quality),

            free_up_space: self.free_up_space,
        }
    }

    /// Whether the limits on old recordings differ from the saved ones.
    fn limits_changed(&self, cx: &Context<Self>) -> bool {
        self.draft(cx) != self.draft_with_saved_limits(cx)
    }

    /// What the controls hold, with the limits as they are saved.
    fn draft_with_saved_limits(&self, cx: &Context<Self>) -> Draft {
        let saved = Draft::of(&self.store.read(cx).saved);
        Draft {
            retention_rule: saved.retention_rule,
            max_size_gb: saved.max_size_gb,
            manual_reserve: saved.manual_reserve,
            reserve_gb: saved.reserve_gb,
            ..self.draft(cx)
        }
    }

    /// Puts the saved limits back into their controls.
    fn show_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = Draft::of(&self.store.read(cx).saved);
        self.retention_rule = draft.retention_rule;
        self.manual_reserve = draft.manual_reserve;
        for (input, text) in [
            (&self.max_size_gb, draft.max_size_gb),
            (&self.reserve_gb, draft.reserve_gb),
        ] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        self.refusals.clear();
        cx.notify();
    }

    /// A key was typed in the field of the stop delay.
    fn typed(&mut self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            self.save(cx);
        }
    }

    /// A limit was typed: it waits for Apply, and what was said about the
    /// one before is out of date.
    fn limit_typed(&mut self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            self.refusals.clear();
            cx.notify();
        }
    }

    /// Saves what the controls hold, but for changed limits.
    fn save(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft_with_saved_limits(cx);
        self.store(&draft, cx);
    }

    /// Saves the limits on old recordings too.
    fn apply_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        if self.store(&draft, cx) {
            self.show_limits(window, cx);
        }
    }

    /// True when `draft` was saved.
    fn store(&mut self, draft: &Draft, cx: &mut Context<Self>) -> bool {
        let saved = self.store.update(cx, |store, cx| store.save(draft, cx));
        self.refusals.clear();
        self.message = None;
        cx.notify();
        match saved {
            Ok(()) => {
                self.make_cloud_folder(cx);
                // What was saved can differ from what was chosen, such as
                // a folder moved down into the game's own.
                let saved = Draft::of(&self.store.read(cx).saved);
                self.recordings_folder = saved.recordings_folder;
                self.console_log = saved.console_log;
                return true;
            }
            Err(SaveError::Refused(refusals)) => self.refusals = refusals,
            Err(SaveError::Failed(message)) => self.message = Some(message.into()),
        }
        false
    }

    /// Makes the saved recordings folder when it is inside a cloud
    /// provider's folder and not there yet, as the one a provider's button
    /// names is until now.
    fn make_cloud_folder(&mut self, cx: &mut Context<Self>) {
        let saved = self.store.read(cx).saved.recordings_folder.clone();
        if self.provider_of(saved.as_ref()).is_some()
            && let Some(folder) = saved
            && let Err(e) = std::fs::create_dir_all(&folder)
        {
            log::warn!("could not make the recordings folder: {e}");
        }
    }

    /// Asks for a folder or a file with the OS's own picker and hands the
    /// choice to `chosen`. Nothing happens when the picker is cancelled.
    fn pick(
        &mut self,
        folder: bool,
        prompt: &'static str,
        chosen: fn(&mut Self, String),
        cx: &mut Context<Self>,
    ) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                chosen(this, path.to_string_lossy().into_owned());
                this.save(cx);
            });
        })
        .detach();
    }

    fn set_start_with_windows(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let windows = self.store.read(cx).start_with_windows.clone();
        match windows.set_enabled(enabled) {
            Ok(now) => {
                self.start_with_windows = Ok(now);
                self.start_with_windows_error = None;
            }
            Err(message) => {
                // Show what Windows really has, not what was asked for.
                self.start_with_windows = windows.is_enabled();
                self.start_with_windows_error = Some(message);
            }
        }
        cx.notify();
    }

    fn refusal(&self, field: Field) -> Option<SharedString> {
        self.refusals
            .iter()
            .find(|refusal| refusal.field == field)
            .map(|refusal| refusal.message.clone().into())
    }

    /// Fill the disk's last check, in words, once fill the disk is saved.
    fn storage(&self, cx: &Context<Self>) -> Option<String> {
        let saved = &self.store.read(cx).saved;
        if saved.retention_rule != RetentionRule::FillDisk {
            return None;
        }
        match &self.status.read(cx).storage {
            Some(storage) => Some(format!(
                "{} {} GB free, keeping {} GB in reserve ({})",
                storage.disk,
                storage.free_gb,
                storage.reserve_gb,
                if storage.automatic {
                    "automatic"
                } else {
                    "manual"
                }
            )),
            None => saved.recordings_folder.as_ref().map(|_| {
                "The free space on this disk can't be read, so nothing is deleted.".to_string()
            }),
        }
    }
}

/// A message under the field it concerns.
fn error(
    id: &'static str,
    message: Option<SharedString>,
    cx: &Context<SettingsPage>,
) -> Option<impl IntoElement + use<>> {
    message.map(|message| {
        Label::new(message)
            .id(id)
            .text_sm()
            .text_color(cx.theme().danger)
    })
}

/// A chosen path, or what its absence means.
fn path(
    id: &'static str,
    path: Option<&String>,
    unset: &'static str,
    cx: &Context<SettingsPage>,
) -> impl IntoElement + use<> {
    Label::new(path.cloned().unwrap_or_else(|| unset.into()))
        .id(id)
        .text_sm()
        .text_color(cx.theme().muted_foreground)
}

/// A field for a number, with the unit it is in after it.
fn number(input: Input, unit: &'static str, cx: &Context<SettingsPage>) -> impl IntoElement {
    h_flex().gap_2().child(div().w(px(88.)).child(input)).child(
        div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(unit),
    )
}

impl SettingsPage {
    fn general(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let start_with_windows_error = self
            .start_with_windows_error
            .clone()
            .or_else(|| self.start_with_windows.clone().err())
            .map(SharedString::from);
        let startup = Section::untitled().row(
            Setting::new("Start with Windows")
                .help("Valet waits in the tray, ready for your next game.")
                .control(
                    Switch::new(START_WITH_WINDOWS)
                        .accessibility_label("Start with Windows")
                        .checked(self.start_with_windows.clone().unwrap_or(false))
                        .disabled(self.start_with_windows.is_err())
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_start_with_windows(*checked, cx);
                        })),
                )
                .under_all(error(
                    START_WITH_WINDOWS_ERROR,
                    start_with_windows_error,
                    cx,
                )),
        );
        let deadlock = Section::new("Deadlock")
            .about("Each match gets a recording of its own.")
            .row(
                Setting::new("Bring the game to the front when a match is found")
                    .help("So you never miss a match while you wait in another window.")
                    .control(
                        Switch::new(FOCUS_ON_MATCH_START)
                            .accessibility_label("Bring the game to the front")
                            .checked(self.focus_on_match_start)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.focus_on_match_start = *checked;
                                this.save(cx);
                            })),
                    ),
            )
            .row(
                Setting::new("Keep recording after a match")
                    .help("Long enough to catch the end screen.")
                    .control(number(
                        Input::new(&self.stop_delay_seconds).id(STOP_DELAY),
                        "seconds",
                        cx,
                    ))
                    .under_all(error(
                        STOP_DELAY_ERROR,
                        self.refusal(Field::StopDelaySeconds),
                        cx,
                    )),
            )
            .row(
                Setting::new("Console log")
                    .help(
                        "The file that tells Valet when a match starts. Choose it yourself only \
                         if Deadlock is not installed through Steam.",
                    )
                    .control(
                        h_flex()
                            .gap_2()
                            .when(self.console_log.is_some(), |row| {
                                row.child(
                                    Button::new(CLEAR_CONSOLE_LOG)
                                        .ghost()
                                        .label("Clear")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.console_log = None;
                                            this.save(cx);
                                        })),
                                )
                            })
                            .child(Button::new(CHOOSE_CONSOLE_LOG).label("Choose…").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.pick(
                                        false,
                                        "Choose Deadlock's console log",
                                        |this, file| this.console_log = Some(file),
                                        cx,
                                    );
                                }),
                            )),
                    )
                    .under(path(
                        CONSOLE_LOG,
                        self.console_log.as_ref(),
                        NO_CONSOLE_LOG,
                        cx,
                    )),
            );
        let about = Section::new("About").row(self.update.clone());
        vec![
            startup.into_any_element(),
            deadlock.into_any_element(),
            about.into_any_element(),
        ]
    }

    fn folder(&self, cx: &Context<Self>) -> Section {
        let folder = Setting::new("Recordings folder")
            .help("Every game gets a folder of its own inside it.")
            .control(
                Button::new(CHOOSE_FOLDER)
                    .label("Choose…")
                    .when(self.recordings_folder.is_none(), ButtonVariants::primary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick(
                            true,
                            "Choose the recordings folder",
                            |this, folder| this.recordings_folder = Some(folder),
                            cx,
                        );
                    })),
            )
            .under(path(FOLDER, self.recordings_folder.as_ref(), NO_FOLDER, cx));
        // Cloud folders (#47): a button for each provider found, and what
        // holds for a folder inside one.
        let in_provider = self.provider_of(self.recordings_folder.as_ref());
        let others: Vec<_> = self
            .found
            .iter()
            .filter(|found| Some(found.provider) != in_provider)
            .collect();
        let cloud = (!others.is_empty()).then(|| {
            Setting::new("Keep them in the cloud")
                .help("Your recordings are then on your other devices too.")
                .control(h_flex().gap_2().children(others.iter().map(|found| {
                    let suggestion = found.suggestion().to_string_lossy().into_owned();
                    Button::new(use_provider(found.provider))
                        .label(format!("Use {}", found.provider.name()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.recordings_folder = Some(suggestion.clone());
                            this.save(cx);
                        }))
                })))
        });
        let free_up = in_provider
            .is_some_and(|provider| provider.frees_space())
            .then(|| {
                Setting::new("Free up space")
                    .help(
                        "Once a recording is uploaded, the copy on this PC is removed. It stays \
                         in your library and is downloaded when you play it.",
                    )
                    .control(
                        Switch::new(FREE_UP_SPACE)
                            .accessibility_label("Free up space")
                            .checked(self.free_up_space)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.free_up_space = *checked;
                                this.save(cx);
                            })),
                    )
            });
        let note = in_provider
            .and_then(retention::does_nothing_text)
            .map(|why| {
                Label::new(why)
                    .id(CLOUD_NOTE)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
            });
        Section::new("Where recordings go")
            .row(folder)
            .rows(cloud)
            .rows(free_up)
            .rows(note)
    }

    /// How full the saved limit is, from 0 to 1, where that is known.
    fn fullness(&self, usage: &Usage, cx: &Context<Self>) -> Option<f32> {
        let saved = &self.store.read(cx).saved;
        match saved.retention_rule {
            RetentionRule::SizeCap => {
                let cap = retention::gib_to_bytes(saved.max_size_gb);
                (cap > 0).then(|| usage.counted as f32 / cap as f32)
            }
            RetentionRule::FillDisk => {
                let storage = self.status.read(cx).storage.as_ref()?;
                let used = storage.total_gb.saturating_sub(storage.free_gb);
                (storage.total_gb > 0).then(|| used as f32 / storage.total_gb as f32)
            }
        }
    }

    fn old_recordings(&self, cx: &Context<Self>) -> Section {
        let muted = cx.theme().muted_foreground;
        let fill_disk = self.retention_rule == RetentionRule::FillDisk;
        // How much the library holds and where the saved rule's limit is
        // (#46).
        let usage = self.usage.map(|usage| {
            let fullness = self.fullness(&usage, cx).map(|full| {
                Progress::new("storage-used")
                    .value(full.clamp(0., 1.) * 100.)
                    .when(full >= 0.95, |bar| bar.color(cx.theme().warning))
            });
            v_flex()
                .gap_2()
                .child(
                    Label::new(retention::usage_text(&usage))
                        .id(USAGE)
                        .text_sm()
                        .font_weight(gpui_kit::FontWeight::MEDIUM),
                )
                .children(fullness)
                .child(
                    Label::new(self.limit(&usage, cx))
                        .id(LIMIT)
                        .text_sm()
                        .text_color(muted),
                )
        });
        let provider = self.provider_of(self.recordings_folder.as_ref());
        let rule = Setting::new("Make room for new recordings")
            .under_all(
                retention::rule_text(provider)
                    .map(|text| Label::new(text).id(RULE).text_sm().text_color(muted)),
            )
            .under(
                RadioGroup::vertical("retention-rule")
                    .selected_index(Some(usize::from(fill_disk)))
                    .child(Radio::new(RULE_SIZE_CAP).label("When recordings reach a size I choose"))
                    .child(Radio::new(RULE_FILL_DISK).label("Only when the disk is nearly full"))
                    .on_change(cx.listener(|this, rule: &usize, _, cx| {
                        this.retention_rule = match rule {
                            0 => RetentionRule::SizeCap,
                            _ => RetentionRule::FillDisk,
                        };
                        this.refusals.clear();
                        cx.notify();
                    })),
            );
        let size_cap = (!fill_disk).then(|| {
            Setting::new("Use at most")
                .control(number(Input::new(&self.max_size_gb).id(SIZE_CAP), "GB", cx))
                .under_all(error(SIZE_CAP_ERROR, self.refusal(Field::MaxSizeGb), cx))
        });
        let reserve = fill_disk.then(|| {
            let automatic = RadioGroup::vertical("free-space-reserve")
                .selected_index(Some(usize::from(self.manual_reserve)))
                .child(Radio::new(RESERVE_AUTOMATIC).label("Enough for a long recording"))
                .child(Radio::new(RESERVE_MANUAL).label("A size I choose"))
                .on_change(cx.listener(|this, reserve: &usize, _, cx| {
                    this.manual_reserve = *reserve == 1;
                    this.refusals.clear();
                    cx.notify();
                }));
            Setting::new("Always leave free")
                .under(automatic)
                .when(self.manual_reserve, |setting| {
                    setting.under(number(Input::new(&self.reserve_gb).id(RESERVE), "GB", cx))
                })
                .under_all(error(RESERVE_ERROR, self.refusal(Field::ReserveGb), cx))
                .under_all(
                    self.storage(cx)
                        .map(|storage| Label::new(storage).id(STORAGE).text_sm().text_color(muted)),
                )
        });
        let apply = self.limits_changed(cx).then(|| {
            Setting::new("Use this from now on?")
                .under(
                    Label::new(retention::apply_text(self.retention_rule, provider))
                        .id(APPLY_EFFECT)
                        .text_sm()
                        .text_color(muted),
                )
                .control(
                    h_flex()
                        .gap_2()
                        .child(Button::new(CANCEL).ghost().label("Cancel").on_click(
                            cx.listener(|this, _, window, cx| this.show_limits(window, cx)),
                        ))
                        .child(Button::new(SAVE).primary().label("Apply").on_click(
                            cx.listener(|this, _, window, cx| this.apply_limits(window, cx)),
                        )),
                )
        });
        Section::new("Old recordings")
            .rows(usage)
            .row(rule)
            .rows(size_cap)
            .rows(reserve)
            .rows(apply)
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let failed = self.message.clone().map(|message| {
            Banner::new(Tone::Problem, Label::new(message).id(SAVE_MESSAGE)).into_any_element()
        });
        let (about, parts) = match self.part {
            SettingsPart::General => ("", self.general(cx)),
            SettingsPart::Storage => {
                let warning = self.cloud_warning.clone().map(|warning| {
                    Banner::new(Tone::Warning, Label::new(warning).id(CLOUD_WARNING))
                        .into_any_element()
                });
                let mut parts: Vec<_> = warning.into_iter().collect();
                parts.push(self.folder(cx).into_any_element());
                parts.push(self.old_recordings(cx).into_any_element());
                (
                    "Where your videos live, and how much room they take.",
                    parts,
                )
            }
        };
        ui::page(
            "settings-fields",
            self.part.name(),
            about,
            cx,
            failed.into_iter().chain(parts).collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::mpsc::{self, Receiver};

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, TestAppContext};
    use recorder_core::engine::Storage;
    use recorder_core::retention::GIB;
    use recorder_core::settings::Settings;

    use super::*;
    use crate::app::{self, AppEvent};
    use crate::engine::EngineRequest;
    use crate::library::LibraryFiles;
    use crate::pages::activity::Report;
    use crate::settings::testing::FakeStartWithWindows;
    use crate::window::testing::open_page;
    use recorder_core::report::ReportSource;

    /// The app with its window on the Storage page, a settings file in a
    /// temp folder, and the far end of what the engine thread would hear.
    struct Fixture {
        path: PathBuf,
        engine: Receiver<EngineRequest>,
        events: async_channel::Sender<AppEvent>,
        windows: Rc<FakeStartWithWindows>,
        library: LibraryFiles,
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(saved: Settings, cx: &mut TestAppContext) -> Self {
            Self::with(saved, Rc::new(FakeStartWithWindows::default()), cx)
        }

        fn with(
            saved: Settings,
            windows: Rc<FakeStartWithWindows>,
            cx: &mut TestAppContext,
        ) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            saved.save(&path).unwrap();
            let (requests, engine) = mpsc::channel();
            let (events, received) = async_channel::unbounded();
            let library = LibraryFiles::in_memory();
            let files = library.clone();
            let store = SettingsStore {
                saved,
                path: Some(path.clone()),
                engine: Some(requests),
                disk_total: |_| Some(1000 * GIB),
                start_with_windows: windows.clone(),
                screen: || None,
            };
            cx.update(|cx| {
                gpui_kit::init(cx);
                let report = Report::new(
                    ReportSource {
                        log_folder: dir.path().join("logs"),
                        settings_file: path.clone(),
                        app_version: "1.2.3".into(),
                        system_version: "a test".into(),
                        profile_folder: None,
                    },
                    None,
                );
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
            let fixture = Self {
                path,
                engine,
                events,
                windows,
                library: files,
                dir,
            };
            fixture.in_window(cx, |window, cx| {
                open_page(STORAGE_PAGE, window, cx);
            });
            fixture
        }

        fn in_window<R>(
            &self,
            cx: &mut TestAppContext,
            act: impl FnOnce(&mut Window, &mut App) -> R,
        ) -> R {
            let window = cx.windows()[0];
            let result = cx
                .update_window(window, |_, window, cx| {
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
            self.in_window(cx, |window, cx| {
                window.render_frame(cx);
                window
                    .try_find(id)
                    .map(|element| element.value().unwrap_or_default().to_string())
            })
        }

        fn checked(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
            self.in_window(cx, |window, cx| {
                window.render_frame(cx);
                window.find(id).checked().unwrap()
            })
        }

        /// Clicks a "Choose…" button and answers the OS picker with `path`.
        fn choose(&self, button: &'static str, path: &Path, cx: &mut TestAppContext) {
            self.click(button, cx);
            let path = path.to_path_buf();
            cx.simulate_path_prompt_response(move |_| Some(vec![path]));
            cx.run_until_parked();
        }

        /// Puts changed limits into use.
        fn apply(&self, cx: &mut TestAppContext) {
            self.click(SAVE, cx);
        }

        /// Brings the General page forward.
        fn general(&self, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| open_page(GENERAL, window, cx));
        }

        fn storage(&self, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| open_page(STORAGE_PAGE, window, cx));
        }

        fn file(&self) -> Settings {
            Settings::load(&self.path)
        }

        /// The settings the engine thread was handed, oldest first.
        fn applied(&self) -> Vec<Settings> {
            self.engine
                .try_iter()
                .filter_map(|request| match request {
                    EngineRequest::ApplySettings(settings) => Some(settings),
                    _ => None,
                })
                .collect()
        }

        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.dir.path().join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        }
    }

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[gpui_kit::test]
    fn the_page_shows_the_saved_settings(cx: &mut TestAppContext) {
        let saved = Settings {
            recordings_folder: Some("/videos/deadlock".into()),
            max_size_gb: 120.0,
            stop_delay_seconds: 25,
            focus_on_match_start: false,
            ..Settings::default()
        };
        let f = Fixture::new(saved, cx);

        assert_eq!(f.shown(FOLDER, cx).unwrap(), "/videos/deadlock");
        assert!(f.checked(RULE_SIZE_CAP, cx));
        assert_eq!(f.shown(SIZE_CAP, cx).unwrap(), "120");
        f.general(cx);
        assert_eq!(f.shown(CONSOLE_LOG, cx).unwrap(), NO_CONSOLE_LOG);
        assert_eq!(f.shown(STOP_DELAY, cx).unwrap(), "25");
        assert!(!f.checked(FOCUS_ON_MATCH_START, cx));
    }

    #[gpui_kit::test]
    fn with_no_recordings_folder_the_page_says_nothing_is_recorded(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        assert_eq!(f.shown(FOLDER, cx).unwrap(), NO_FOLDER);
    }

    #[gpui_kit::test]
    fn a_folder_chosen_in_the_picker_is_saved_and_reaches_the_engine(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let videos = f.folder("videos");

        f.choose(CHOOSE_FOLDER, &videos, cx);
        assert_eq!(f.shown(FOLDER, cx).unwrap(), text(&videos));

        let expected = Settings {
            recordings_folder: Some(text(&videos)),
            ..Settings::default()
        };
        assert_eq!(f.file(), expected);
        assert_eq!(f.applied(), [expected]);
        assert_eq!(f.shown(SAVE_MESSAGE, cx), None);
    }

    #[gpui_kit::test]
    fn a_cancelled_picker_changes_nothing(cx: &mut TestAppContext) {
        let saved = Settings {
            recordings_folder: Some("/videos".into()),
            ..Settings::default()
        };
        let f = Fixture::new(saved, cx);

        f.click(CHOOSE_FOLDER, cx);
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();

        assert_eq!(f.shown(FOLDER, cx).unwrap(), "/videos");
    }

    #[gpui_kit::test]
    fn the_tray_opens_the_recordings_folder_saved_while_running(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let videos = f.folder("videos");
        f.choose(CHOOSE_FOLDER, &videos, cx);

        f.events
            .send_blocking(AppEvent::OpenRecordingsFolder)
            .unwrap();
        cx.run_until_parked();

        assert_eq!(cx.opened_path(), Some(videos));
    }

    #[gpui_kit::test]
    fn a_typed_size_cap_is_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        assert_eq!(f.shown(SAVE, cx), None, "nothing to apply yet");
        f.type_into(SIZE_CAP, "80", cx);
        assert_eq!(f.applied().len(), 0, "a limit waits for Apply");
        f.apply(cx);

        assert_eq!(f.file().max_size_gb, 80.0);
        assert_eq!(f.file().retention_rule, RetentionRule::SizeCap);
        assert_eq!(f.applied().len(), 1);
        assert_eq!(f.shown(SAVE, cx), None);
    }

    #[gpui_kit::test]
    fn a_changed_limit_can_be_taken_back(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let before = f.shown(SIZE_CAP, cx);

        f.type_into(SIZE_CAP, "5", cx);
        f.click(RULE_FILL_DISK, cx);
        f.click(CANCEL, cx);

        assert!(f.checked(RULE_SIZE_CAP, cx));
        assert_eq!(f.shown(SIZE_CAP, cx), before);
        assert_eq!(f.applied(), []);
    }

    #[gpui_kit::test]
    fn another_change_does_not_carry_a_limit_that_was_not_applied(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        f.type_into(SIZE_CAP, "5", cx);

        f.general(cx);
        f.click(FOCUS_ON_MATCH_START, cx);

        assert!(!f.file().focus_on_match_start);
        assert_eq!(f.file().max_size_gb, Settings::default().max_size_gb);
    }

    #[gpui_kit::test]
    fn a_refused_stop_delay_does_not_keep_a_new_folder_from_being_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let videos = f.folder("elsewhere");
        f.general(cx);
        f.type_into(STOP_DELAY, "soon", cx);
        assert!(f.shown(STOP_DELAY_ERROR, cx).is_some());

        f.storage(cx);
        f.choose(CHOOSE_FOLDER, &videos, cx);

        assert_eq!(f.file().recordings_folder, Some(text(&videos)));
        f.general(cx);
        assert!(f.shown(STOP_DELAY_ERROR, cx).is_some(), "still not saved");
    }

    #[gpui_kit::test]
    fn a_new_limit_says_what_is_deleted_and_when_before_it_is_applied(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        assert_eq!(f.shown(APPLY_EFFECT, cx), None);

        f.type_into(SIZE_CAP, "5", cx);
        assert!(
            f.shown(APPLY_EFFECT, cx)
                .unwrap()
                .ends_with("after the next game closes.")
        );

        f.click(RULE_FILL_DISK, cx);
        assert!(f.shown(APPLY_EFFECT, cx).unwrap().ends_with("right away."));
    }

    #[gpui_kit::test]
    fn fill_the_disk_is_saved_with_the_automatic_or_a_manual_reserve(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        f.click(RULE_FILL_DISK, cx);
        assert_eq!(f.shown(SIZE_CAP, cx), None, "the size cap is not in use");
        assert!(f.checked(RESERVE_AUTOMATIC, cx));
        f.apply(cx);

        assert_eq!(f.file().retention_rule, RetentionRule::FillDisk);
        assert!(!f.file().manual_reserve);

        f.click(RESERVE_MANUAL, cx);
        f.type_into(RESERVE, "75", cx);
        f.apply(cx);

        let file = f.file();
        assert!(file.manual_reserve);
        assert_eq!(file.reserve_gb, 75.0);
        assert_eq!(f.applied().len(), 2);
    }

    #[gpui_kit::test]
    fn the_stop_delay_the_focus_switch_and_the_console_log_are_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        let log = f.dir.path().join("console.log");
        fs::write(&log, "").unwrap();

        f.general(cx);
        f.type_into(STOP_DELAY, "45", cx);
        f.click(FOCUS_ON_MATCH_START, cx);
        f.choose(CHOOSE_CONSOLE_LOG, &log, cx);
        assert_eq!(f.shown(CONSOLE_LOG, cx).unwrap(), text(&log));

        let expected = Settings {
            stop_delay_seconds: 45,
            focus_on_match_start: false,
            console_log: Some(text(&log)),
            ..Settings::default()
        };
        assert_eq!(f.file(), expected);
        assert_eq!(f.applied().last(), Some(&expected), "each as it is made");
    }

    #[gpui_kit::test]
    fn clearing_the_console_log_goes_back_to_finding_it_through_steam(cx: &mut TestAppContext) {
        let saved = Settings {
            console_log: Some("/steam/console.log".into()),
            ..Settings::default()
        };
        let f = Fixture::new(saved, cx);

        f.general(cx);
        f.click(CLEAR_CONSOLE_LOG, cx);
        assert_eq!(f.shown(CONSOLE_LOG, cx).unwrap(), NO_CONSOLE_LOG);

        assert_eq!(f.file().console_log, None);
    }

    #[gpui_kit::test]
    fn a_refused_value_is_named_beside_its_field_and_nothing_is_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);

        f.type_into(SIZE_CAP, "lots", cx);
        f.apply(cx);
        assert_eq!(
            f.shown(SIZE_CAP_ERROR, cx).unwrap(),
            "Enter a size of 1 GB or more."
        );
        assert_eq!(f.shown(SAVE_MESSAGE, cx), None);

        f.type_into(SIZE_CAP, "90", cx);
        assert_eq!(f.shown(SIZE_CAP_ERROR, cx), None, "mended");
        f.apply(cx);
        assert_eq!(f.file().max_size_gb, 90.0);

        f.general(cx);
        f.applied();
        f.type_into(STOP_DELAY, "", cx);
        f.type_into(STOP_DELAY, "x", cx);
        assert_eq!(
            f.shown(STOP_DELAY_ERROR, cx).unwrap(),
            "Enter a whole number of seconds, from 0 to 600."
        );
        let saved = Settings::default().stop_delay_seconds;
        assert_eq!(f.file().stop_delay_seconds, saved);
        assert_eq!(f.applied(), []);

        f.type_into(STOP_DELAY, "600", cx);

        assert_eq!(f.file().stop_delay_seconds, 600);
        assert_eq!(f.shown(STOP_DELAY_ERROR, cx), None);
    }

    #[gpui_kit::test]
    fn a_refused_folder_does_not_look_saved_when_the_page_is_opened_again(cx: &mut TestAppContext) {
        let f = Fixture::new(
            Settings {
                recordings_folder: Some("/videos".into()),
                retention_rule: RetentionRule::FillDisk,
                manual_reserve: true,
                // More than half the fixture's disk of 1000 GB.
                reserve_gb: 600.0,
                ..Settings::default()
            },
            cx,
        );
        let elsewhere = f.folder("elsewhere");
        f.choose(CHOOSE_FOLDER, &elsewhere, cx);
        assert!(f.shown(RESERVE_ERROR, cx).is_some(), "refused, and why");

        f.general(cx);
        f.storage(cx);

        assert_eq!(f.shown(FOLDER, cx).unwrap(), "/videos");
        assert!(f.applied().is_empty());
    }

    #[gpui_kit::test]
    fn a_manual_reserve_over_half_the_disk_is_refused_beside_it(cx: &mut TestAppContext) {
        let saved = Settings {
            recordings_folder: Some("/videos".into()),
            retention_rule: RetentionRule::FillDisk,
            manual_reserve: true,
            ..Settings::default()
        };
        let f = Fixture::new(saved.clone(), cx);

        // The fixture's disk is 1000 GB.
        f.type_into(RESERVE, "501", cx);
        f.apply(cx);

        assert_eq!(
            f.shown(RESERVE_ERROR, cx).unwrap(),
            "The reserve can be at most half the disk, 500 GB."
        );
        assert_eq!(f.file(), saved);
        assert_eq!(f.applied(), []);
    }

    #[gpui_kit::test]
    fn a_settings_file_that_cannot_be_written_is_reported_and_nothing_applies(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::new(Settings::default(), cx);
        // A folder where the file should be.
        fs::remove_file(&f.path).unwrap();
        fs::create_dir(&f.path).unwrap();

        f.general(cx);
        f.type_into(STOP_DELAY, "30", cx);

        let message = f.shown(SAVE_MESSAGE, cx).unwrap();
        assert!(
            message.starts_with("Could not save the settings:"),
            "{message}"
        );
        assert_eq!(f.applied(), []);
        assert_eq!(f.shown(STOP_DELAY, cx).unwrap(), "30", "the edit is kept");
    }

    #[gpui_kit::test]
    fn start_with_windows_shows_what_windows_holds_and_applies_when_flipped(
        cx: &mut TestAppContext,
    ) {
        let windows = Rc::new(FakeStartWithWindows::default());
        *windows.enabled.borrow_mut() = true;
        let f = Fixture::with(Settings::default(), windows, cx);
        f.general(cx);
        assert!(f.checked(START_WITH_WINDOWS, cx));

        f.click(START_WITH_WINDOWS, cx);

        assert!(!*f.windows.enabled.borrow(), "applied at once");
        assert!(!f.checked(START_WITH_WINDOWS, cx));
        assert_eq!(f.applied(), [], "it is not a setting in the file");
    }

    #[gpui_kit::test]
    fn a_start_with_windows_that_windows_refuses_stays_as_it_was(cx: &mut TestAppContext) {
        let windows = Rc::new(FakeStartWithWindows::default());
        *windows.fails.borrow_mut() = Some("Could not change the startup entry: denied".into());
        let f = Fixture::with(Settings::default(), windows, cx);
        f.general(cx);

        f.click(START_WITH_WINDOWS, cx);

        assert!(!f.checked(START_WITH_WINDOWS, cx));
        assert_eq!(
            f.shown(START_WITH_WINDOWS_ERROR, cx).unwrap(),
            "Could not change the startup entry: denied"
        );
    }

    #[gpui_kit::test]
    fn fill_the_disk_shows_its_last_check_once_saved(cx: &mut TestAppContext) {
        let saved = Settings {
            recordings_folder: Some("/videos".into()),
            retention_rule: RetentionRule::FillDisk,
            ..Settings::default()
        };
        let f = Fixture::new(saved, cx);
        let status = Status {
            storage: Some(Storage {
                disk: "D:".into(),
                free_gb: 310,
                total_gb: 1000,
                reserve_gb: 42,
                automatic: true,
                short: false,
            }),
            ..Status::idle()
        };

        f.events.send_blocking(AppEvent::Status(status)).unwrap();
        cx.run_until_parked();

        assert_eq!(
            f.shown(STORAGE, cx).unwrap(),
            "D: 310 GB free, keeping 42 GB in reserve (automatic)"
        );
    }

    #[gpui_kit::test]
    fn the_sound_rows_have_a_page_of_their_own_and_a_save_here_keeps_them(cx: &mut TestAppContext) {
        let mut saved = Settings {
            recordings_folder: Some("D:/Videos".into()),
            ..Settings::default()
        };
        saved.sound.rows[1].muted = true;
        saved.sound.add_app("spotify.exe");
        let f = Fixture::new(saved.clone(), cx);
        let fifth_row = |cx: &mut TestAppContext| {
            f.in_window(cx, |window, _| {
                let name = window.try_find((crate::pages::sound::NAME, 4usize))?;
                Some(name.value().unwrap_or_default().to_string())
            })
        };
        assert_eq!(fifth_row(cx), None, "not on the settings page");

        f.general(cx);
        f.type_into(STOP_DELAY, "45", cx);

        assert_eq!(f.file().stop_delay_seconds, 45);
        assert_eq!(f.file().sound, saved.sound);

        f.in_window(cx, |window, cx| {
            open_page(crate::pages::sound::PAGE, window, cx);
        });
        assert_eq!(fifth_row(cx).as_deref(), Some("Spotify"));
    }

    // The library's usage and the rule's limit (#46).

    const MIB: u64 = 1024 * 1024;

    /// Writes a file of `mib` MiB under `root`, making its folder.
    fn video(root: &Path, name: &str, mib: u64) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(&path).unwrap().set_len(mib * MIB).unwrap();
        path
    }

    /// A library of 16 MiB: 4 the app recorded, 2 it recorded and the user
    /// kept, and 10 of the user's own.
    fn library(saved: Settings, cx: &mut TestAppContext) -> (Fixture, tempfile::TempDir) {
        use recorder_core::library::Kind;

        let videos = tempfile::tempdir().unwrap();
        let recording = video(
            videos.path(),
            "Deadlock/Deadlock 2026-12-09 20-00-00.mp4",
            4,
        );
        let kept = video(
            videos.path(),
            "Deadlock/Deadlock 2026-12-08 20-00-00.mp4",
            2,
        );
        video(videos.path(), "wedding.mp4", 10);
        let saved = Settings {
            recordings_folder: Some(text(videos.path())),
            ..saved
        };
        let f = Fixture::new(saved, cx);
        f.library.index(|index| {
            index.made(&recording, Kind::Recording);
            index.made(&kept, Kind::Recording);
            index.keep(&kept, true).unwrap();
        });
        // Coming back to the page measures the library again.
        f.in_window(cx, |window, cx| {
            open_page(crate::pages::library::PAGE, window, cx);
        });
        f.in_window(cx, |window, cx| open_page(STORAGE_PAGE, window, cx));
        (f, videos)
    }

    #[gpui_kit::test]
    fn the_page_says_how_much_the_library_uses_and_where_the_size_cap_is(cx: &mut TestAppContext) {
        let saved = Settings {
            max_size_gb: 1.0,
            ..Settings::default()
        };
        let (f, _videos) = library(saved, cx);

        assert_eq!(
            f.shown(USAGE, cx).unwrap(),
            "The library uses 16.0 MB. 2.0 MB of that is kept."
        );
        assert_eq!(
            f.shown(LIMIT, cx).unwrap(),
            "Recordings made by the app that you haven't kept use 4.0 MB of 1.0 GB. Past that, the oldest are deleted."
        );
    }

    #[gpui_kit::test]
    fn the_page_says_when_fill_the_disk_starts_deleting(cx: &mut TestAppContext) {
        let saved = Settings {
            retention_rule: RetentionRule::FillDisk,
            ..Settings::default()
        };
        let (f, _videos) = library(saved, cx);
        let limit = "Recordings made by the app that you haven't kept use 4.0 MB. The oldest are deleted when";
        assert_eq!(
            f.shown(LIMIT, cx).unwrap(),
            format!("{limit} the disk is nearly full.")
        );

        let status = Status {
            storage: Some(Storage {
                disk: "D:".into(),
                free_gb: 310,
                total_gb: 1000,
                reserve_gb: 42,
                automatic: true,
                short: false,
            }),
            ..Status::idle()
        };
        f.events.send_blocking(AppEvent::Status(status)).unwrap();
        cx.run_until_parked();

        assert_eq!(
            f.shown(LIMIT, cx).unwrap(),
            format!("{limit} D: has under 42 GB free.")
        );
    }

    #[gpui_kit::test]
    fn the_usage_follows_the_saved_recordings_folder(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        assert_eq!(f.shown(USAGE, cx), None, "no folder, no library");

        let videos = f.dir.path().join("videos");
        video(&videos, "Hollow Mole/session.mp4", 3);
        f.choose(CHOOSE_FOLDER, &videos, cx);

        assert_eq!(
            f.shown(USAGE, cx).unwrap(),
            "The library uses 3.0 MB. Nothing in it is kept."
        );
    }

    // Cloud folders (#47).

    use recorder_core::cloud::{Presence, Provider};

    /// A fixture whose PC has OneDrive, running, with its folder made.
    fn with_onedrive(saved: Settings, cx: &mut TestAppContext) -> (Fixture, PathBuf) {
        let f = Fixture::new(saved, cx);
        let onedrive = f.folder("OneDrive");
        f.library.pc.set_variable("OneDrive", &onedrive);
        f.library.pc.run(Provider::OneDrive, true);
        reopen(&f, cx);
        (f, onedrive)
    }

    /// Leaves the page and comes back, which looks at the PC again.
    fn reopen(f: &Fixture, cx: &mut TestAppContext) {
        f.in_window(cx, |window, cx| {
            open_page(crate::pages::library::PAGE, window, cx);
        });
        f.in_window(cx, |window, cx| open_page(STORAGE_PAGE, window, cx));
    }

    #[gpui_kit::test]
    fn there_is_a_button_for_each_provider_found_and_none_for_the_others(cx: &mut TestAppContext) {
        let f = Fixture::new(Settings::default(), cx);
        for provider in Provider::ALL {
            assert_eq!(f.shown(use_provider(provider), cx), None);
        }

        let onedrive = f.folder("OneDrive");
        f.library.pc.set_variable("OneDrive", &onedrive);
        let disk = f.folder("G");
        f.folder("G/My Drive");
        f.library.pc.add_drive(&disk, "Google Drive");
        reopen(&f, cx);

        let label = |id: &'static str, cx: &mut TestAppContext| {
            f.in_window(cx, |window, _| window.find(id).label().unwrap().to_string())
        };
        assert_eq!(label(use_provider(Provider::OneDrive), cx), "Use OneDrive");
        assert_eq!(
            label(use_provider(Provider::GoogleDrive), cx),
            "Use Google Drive"
        );
        assert_eq!(f.shown(use_provider(Provider::Dropbox), cx), None);
    }

    #[gpui_kit::test]
    fn a_provider_s_button_sets_the_folder_to_the_app_s_own_inside_it(cx: &mut TestAppContext) {
        let (f, onedrive) = with_onedrive(Settings::default(), cx);

        f.click(use_provider(Provider::OneDrive), cx);

        let folder = onedrive.join("Valet");
        assert_eq!(f.shown(FOLDER, cx).unwrap(), text(&folder));
        assert_eq!(f.file().recordings_folder, Some(text(&folder)));
        assert!(folder.is_dir(), "the folder is made");
    }

    #[gpui_kit::test]
    fn free_up_space_is_offered_in_onedrive_and_saved(cx: &mut TestAppContext) {
        let (f, _) = with_onedrive(Settings::default(), cx);
        assert_eq!(f.shown(FREE_UP_SPACE, cx), None, "no cloud folder chosen");

        f.click(use_provider(Provider::OneDrive), cx);
        assert!(f.checked(FREE_UP_SPACE, cx), "on until switched off");
        assert_eq!(f.shown(CLOUD_NOTE, cx), None);

        f.click(FREE_UP_SPACE, cx);

        assert!(!f.file().free_up_space);
        assert!(!f.applied().last().unwrap().free_up_space);
        assert!(!f.checked(FREE_UP_SPACE, cx));
    }

    #[gpui_kit::test]
    fn in_google_drive_the_page_says_why_no_rule_runs_and_offers_no_free_up_space(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::new(Settings::default(), cx);
        let disk = f.folder("G");
        f.folder("G/My Drive");
        f.library.pc.add_drive(&disk, "Google Drive");
        f.library.pc.run(Provider::GoogleDrive, true);
        reopen(&f, cx);

        f.click(use_provider(Provider::GoogleDrive), cx);

        assert_eq!(f.shown(FREE_UP_SPACE, cx), None);
        const WHY: &str = "The retention rule does nothing in a Google Drive folder, because \
                           deleting a file there deletes it from the cloud.";
        assert_eq!(f.shown(CLOUD_NOTE, cx).unwrap(), WHY);

        // The rule's own line says it too.
        assert_eq!(f.shown(LIMIT, cx).unwrap(), WHY);
        assert_eq!(f.shown(CLOUD_WARNING, cx), None);
    }

    #[gpui_kit::test]
    fn in_onedrive_the_page_says_that_the_rule_frees_local_copies(cx: &mut TestAppContext) {
        let saved = Settings {
            max_size_gb: 1.0,
            ..Settings::default()
        };
        let (f, videos) = library(saved, cx);
        let online = video(
            videos.path(),
            "Deadlock/Deadlock 2026-12-07 20-00-00.mp4",
            8,
        );
        f.library.index(|index| {
            index.made(&online, recorder_core::library::Kind::Recording);
        });
        f.library.pc.set_variable("OneDrive", videos.path());
        f.library.pc.run(Provider::OneDrive, true);
        f.library.pc.set_presence(&online, Presence::OnlineOnly);
        reopen(&f, cx);

        assert_eq!(
            f.shown(USAGE, cx).unwrap(),
            "The library uses 24.0 MB. 2.0 MB of that is kept. 8.0 MB of it is online only."
        );
        assert_eq!(
            f.shown(LIMIT, cx).unwrap(),
            "Local copies of recordings made by the app that you haven't kept use 4.0 MB of 1.0 GB. Past that, the \
             oldest are removed from this PC and stay in OneDrive."
        );
    }

    #[gpui_kit::test]
    fn a_provider_that_is_not_running_is_warned_about(cx: &mut TestAppContext) {
        let (f, onedrive) = with_onedrive(Settings::default(), cx);
        f.click(use_provider(Provider::OneDrive), cx);
        assert_eq!(f.shown(CLOUD_WARNING, cx), None, "OneDrive runs");

        f.library.pc.run(Provider::OneDrive, false);
        reopen(&f, cx);

        assert_eq!(
            f.shown(CLOUD_WARNING, cx).unwrap(),
            "OneDrive is not running, so recordings will not upload."
        );
        let _ = onedrive;
    }
}
