//! The Shortcuts page: every action with its hotkey. Clicking a key's box and
//! pressing a key gives the action that key, saved at once; the core checks
//! it first and the page shows why a key was refused
//! (`recorder_core::hotkeys`). Escape leaves a box without changing its key.
//!
//! Each action also has a box for a controller combination. Clicking it and
//! pressing the buttons together on a controller, then letting go, gives
//! the action that combination. The hotkeys thread takes the buttons down
//! and sends them as [`PressedButtons`]. A single button is taken with a
//! warning (`recorder_core::controller`).
//!
//! While a box has focus the hotkeys are not heard, so pressing a key that
//! is already a hotkey sets it and does not do its action. The page tells
//! the hotkeys thread through [`HotkeyListener`].

use std::sync::mpsc::Sender;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, KeyDownEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, NavigationDirection, Pixels, SharedString, Subscription, Window, div, px,
};
use recorder_core::controller::Combination;
use recorder_core::hotkeys::{Action, Code, Control, Key};

use crate::hotkeys::HotkeyListener;
use crate::settings::{SaveError, SettingsStore};
use crate::ui::{self, Section};

/// The page's name in the sidebar.
pub const PAGE: &str = "Shortcuts";
/// Shown in the box of an action without a key.
pub const NO_KEY: &str = "Not set";
/// Every action, under what it is for.
const GROUPS: [(&str, &[Action]); 3] = [
    (
        "Clips",
        &[
            Action::SaveClip,
            Action::QuickClip,
            Action::LookBack,
            Action::PauseInstantReplay,
        ],
    ),
    (
        "Recording",
        &[Action::Record, Action::PauseRecording, Action::Mark],
    ),
    ("Screenshots", &[Action::Screenshot]),
];
const BOX_WIDTH: Pixels = px(136.);
/// Shown in a box while it waits for a key.
pub const WAITING: &str = "Press a key…";
const NOT_A_HOTKEY: &str = "That key cannot be a hotkey.";

/// The element id of an action's box, which is clicked to change its key.
pub fn box_id(action: Action) -> SharedString {
    format!("hotkey-{}-box", action.id()).into()
}

/// The element id of the text in an action's box: its key.
pub fn key_id(action: Action) -> SharedString {
    format!("hotkey-{}", action.id()).into()
}

/// The element id of the button that leaves an action without a key.
pub fn clear_id(action: Action) -> SharedString {
    format!("hotkey-{}-clear", action.id()).into()
}

/// The element id of why an action's last key was refused. Absent when it
/// was not.
pub fn refusal_id(action: Action) -> SharedString {
    format!("hotkey-{}-refusal", action.id()).into()
}

// Controller buttons (#87).
/// Shown in a controller box while it waits for buttons.
pub const WAITING_FOR_BUTTONS: &str = "Press the buttons…";

/// The element id of an action's controller box, which is clicked to change
/// its controller combination.
pub fn buttons_box_id(action: Action) -> SharedString {
    format!("controller-{}-box", action.id()).into()
}

/// The element id of the text in an action's controller box: its
/// combination.
pub fn buttons_id(action: Action) -> SharedString {
    format!("controller-{}", action.id()).into()
}

/// The element id of the button that leaves an action without a controller
/// combination.
pub fn buttons_clear_id(action: Action) -> SharedString {
    format!("controller-{}-clear", action.id()).into()
}

/// The element id of why an action's last combination was refused. Absent
/// when it was not.
pub fn buttons_refusal_id(action: Action) -> SharedString {
    format!("controller-{}-refusal", action.id()).into()
}

/// The element id of what is said against an action's combination. Absent
/// when nothing is.
pub fn buttons_warning_id(action: Action) -> SharedString {
    format!("controller-{}-warning", action.id()).into()
}

/// The combination last pressed on a controller while the hotkeys were not
/// heard. Set when the hotkeys thread reports one; the page gives it to
/// the action whose controller box waits.
pub struct PressedButtons(pub Option<Combination>);

impl gpui_kit::Global for PressedButtons {}

pub struct HotkeysPage {
    store: Entity<SettingsStore>,
    /// One box an action, each with the focus that makes it wait for a key.
    boxes: Vec<(Action, FocusHandle)>,
    /// Why the last key pressed was not taken, and for which action.
    refused: Option<(Action, SharedString)>,
    /// One controller box an action, as `boxes`.
    button_boxes: Vec<(Action, FocusHandle)>,
    /// Why the last combination pressed was not taken, and for which
    /// action.
    buttons_refused: Option<(Action, SharedString)>,
    /// Whatever hears the hotkeys.
    listener: Option<Sender<Control>>,
    _subscriptions: Vec<Subscription>,
}

impl HotkeysPage {
    pub fn new(store: Entity<SettingsStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let boxes: Vec<_> = Action::ALL
            .into_iter()
            .map(|action| (action, cx.focus_handle()))
            .collect();
        let mut subscriptions = vec![cx.observe(&store, |_, _, cx| cx.notify())];
        for (_, focus) in &boxes {
            subscriptions.push(cx.on_focus(focus, window, |page, window, cx| {
                page.refused = None;
                page.focus_changed(window, cx);
            }));
            subscriptions.push(cx.on_blur(focus, window, Self::focus_changed));
        }
        let button_boxes: Vec<_> = Action::ALL
            .into_iter()
            .map(|action| (action, cx.focus_handle()))
            .collect();
        for (_, focus) in &button_boxes {
            subscriptions.push(cx.on_focus(focus, window, |page, window, cx| {
                page.buttons_refused = None;
                page.focus_changed(window, cx);
            }));
            subscriptions.push(cx.on_blur(focus, window, Self::focus_changed));
        }
        subscriptions.push(
            cx.observe_global_in::<PressedButtons>(window, |page, window, cx| {
                let pressed = cx.try_global::<PressedButtons>().and_then(|p| p.0);
                if let (Some(action), Some(pressed)) = (page.waiting_for_buttons(window), pressed) {
                    page.give_buttons(action, Some(pressed), window, cx);
                }
            }),
        );
        // A box must not keep the hotkeys off while the player is in a game.
        subscriptions.push(cx.observe_window_activation(window, |page, window, cx| {
            if !window.is_window_active() && page.any_waiting(window) {
                window.blur(cx);
            }
        }));
        Self {
            store,
            boxes,
            refused: None,
            button_boxes,
            buttons_refused: None,
            listener: cx.try_global::<HotkeyListener>().map(|l| l.0.clone()),
            _subscriptions: subscriptions,
        }
    }

    fn tell(&self, control: Control) {
        if let Some(listener) = &self.listener {
            let _ = listener.send(control);
        }
    }

    /// The action whose box waits for a key.
    fn waiting(&self, window: &Window) -> Option<Action> {
        let waiting = self
            .boxes
            .iter()
            .find(|(_, focus)| focus.is_focused(window));
        waiting.map(|(action, _)| *action)
    }

    /// The action whose controller box waits for buttons.
    fn waiting_for_buttons(&self, window: &Window) -> Option<Action> {
        let waiting = self
            .button_boxes
            .iter()
            .find(|(_, focus)| focus.is_focused(window));
        waiting.map(|(action, _)| *action)
    }

    fn any_waiting(&self, window: &Window) -> bool {
        self.waiting(window).is_some() || self.waiting_for_buttons(window).is_some()
    }

    /// The hotkeys are heard exactly while no box has focus.
    fn focus_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tell(Control::Suspend(self.any_waiting(window)));
        cx.notify();
    }

    /// Gives `action` the controller combination, or none, if the core
    /// takes it, and saves.
    fn give_buttons(
        &mut self,
        action: Action,
        combination: Option<Combination>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut combinations = self.store.read(cx).saved.controller_buttons.clone();
        let saved = match combinations.set(action, combination) {
            Ok(()) => self.store.update(cx, |store, cx| {
                store.save_controller_buttons(combinations.clone(), cx)
            }),
            Err(refusal) => Err(SaveError::Failed(refusal.message())),
        };
        match saved {
            Ok(()) => {
                self.buttons_refused = None;
                self.tell(Control::BindButtons(combinations));
                if self.waiting_for_buttons(window).is_some() {
                    window.blur(cx);
                }
            }
            Err(SaveError::Failed(message)) => {
                self.buttons_refused = Some((action, message.into()));
            }
            // The settings page's fields are not part of this save.
            Err(SaveError::Refused(_)) => {}
        }
        cx.notify();
    }

    /// An action's controller box, with the button that empties it.
    fn buttons_box(
        &self,
        action: Action,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let waiting = focus.is_focused(window);
        let combination = self
            .store
            .read(cx)
            .saved
            .controller_buttons
            .combination(action);
        let shown: SharedString = match (waiting, combination) {
            (true, _) => WAITING_FOR_BUTTONS.into(),
            (false, Some(combination)) => combination.to_string().into(),
            (false, None) => NO_KEY.into(),
        };
        let is_set = combination.is_some();
        let clear = Button::new(buttons_clear_id(action)).on_click(cx.listener(
            move |page, _, window, cx| {
                page.give_buttons(action, None, window, cx);
            },
        ));
        let label = Label::new(shown).id(buttons_id(action));
        let buttons_box = key_box(buttons_box_id(action), focus, label, waiting, is_set, cx)
            // The box takes buttons, not keys. Escape leaves it.
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    window.blur(cx);
                }
            }));
        with_clear(buttons_box, clear, is_set && !waiting)
    }

    fn pressed(
        &mut self,
        action: Action,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            return window.blur(cx);
        }
        match Code::from_name(&keystroke.key) {
            Some(code) => self.give(action, Some(key(keystroke.modifiers, code)), window, cx),
            None => {
                self.refused = Some((action, NOT_A_HOTKEY.into()));
                cx.notify();
            }
        }
    }

    /// Gives `action` the key, or none, if the core takes it, and saves.
    fn give(
        &mut self,
        action: Action,
        key: Option<Key>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut hotkeys = self.store.read(cx).saved.hotkeys.clone();
        let saved = match hotkeys.set(action, key) {
            Ok(()) => self
                .store
                .update(cx, |store, cx| store.save_hotkeys(hotkeys.clone(), cx)),
            Err(refusal) => Err(SaveError::Failed(refusal.message())),
        };
        match saved {
            Ok(()) => {
                self.refused = None;
                self.tell(Control::Bind(hotkeys));
                if self.waiting(window).is_some() {
                    window.blur(cx);
                }
            }
            Err(SaveError::Failed(message)) => self.refused = Some((action, message.into())),
            // The settings page's fields are not part of this save.
            Err(SaveError::Refused(_)) => {}
        }
        cx.notify();
    }

    /// What a spare mouse button does over an action's box: it is the
    /// action's key, if the box waits for one.
    fn button_pressed(
        action: Action,
        code: Code,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |page, event: &MouseDownEvent, window, cx| {
            if page.waiting(window) == Some(action) {
                cx.stop_propagation();
                page.give(action, Some(key(event.modifiers, code)), window, cx);
            }
        })
    }

    /// An action's key box, with the button that empties it.
    fn key_box(
        &self,
        action: Action,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let waiting = focus.is_focused(window);
        let key = self.store.read(cx).saved.hotkeys.key(action);
        let shown: SharedString = match (waiting, key) {
            (true, _) => WAITING.into(),
            (false, Some(key)) => key.to_string().into(),
            (false, None) => NO_KEY.into(),
        };
        let is_set = key.is_some();
        let middle = Self::button_pressed(action, Code::MouseMiddle, cx);
        let back = Self::button_pressed(action, Code::MouseBack, cx);
        let forward = Self::button_pressed(action, Code::MouseForward, cx);
        let clear =
            Button::new(clear_id(action)).on_click(cx.listener(move |page, _, window, cx| {
                page.give(action, None, window, cx);
            }));
        let label = Label::new(shown).id(key_id(action));
        let key_box = key_box(box_id(action), focus, label, waiting, is_set, cx)
            .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
                page.pressed(action, &event.keystroke, window, cx);
            }))
            .on_mouse_down(MouseButton::Middle, middle)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), back)
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), forward);
        with_clear(key_box, clear, is_set && !waiting)
    }

    /// One action: what it does, its key and its controller buttons, and
    /// what is said about them.
    fn row(
        &self,
        action: Action,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focus_of = |boxes: &[(Action, FocusHandle)]| {
            boxes
                .iter()
                .find(|(of, _)| *of == action)
                .map(|(_, focus)| focus.clone())
        };
        let key = focus_of(&self.boxes).map(|focus| self.key_box(action, &focus, window, cx));
        let buttons =
            focus_of(&self.button_boxes).map(|focus| self.buttons_box(action, &focus, window, cx));
        let refused = |refused: &Option<(Action, SharedString)>, id| {
            let refused = refused.clone().filter(|(of, _)| *of == action);
            refused.map(|(_, message)| ui::problem(id, message, cx))
        };
        let warning = self
            .store
            .read(cx)
            .saved
            .controller_buttons
            .combination(action)
            .and_then(|combination| combination.warning())
            .map(|message| {
                Label::new(message)
                    .id(buttons_warning_id(action))
                    .text_sm()
                    .text_color(cx.theme().warning)
            });
        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(div().text_sm().font_medium().child(action.name()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(about(action)),
                            ),
                    )
                    .children(key)
                    .children(buttons),
            )
            .children(refused(&self.refused, refusal_id(action)))
            .children(refused(&self.buttons_refused, buttons_refusal_id(action)))
            .children(warning)
    }
}

/// What an action does, for someone who meets it here.
fn about(action: Action) -> &'static str {
    match action {
        Action::SaveClip => "Keeps the last minutes of your game.",
        Action::QuickClip => "Keeps only the last seconds, once it is on under Clips.",
        Action::LookBack => "Watch what just happened, over the game.",
        Action::PauseInstantReplay => "For moments you do not want remembered.",
        Action::Record => "Record by hand, whatever is on your screen.",
        Action::PauseRecording => "The pause is left out of the video.",
        Action::Mark => "Puts a mark on the video, to find the moment again.",
        Action::Screenshot => "A picture of the game, saved in your library.",
    }
}

/// The box that shows a shortcut, and waits for a new one once clicked.
fn key_box(
    id: SharedString,
    focus: &FocusHandle,
    label: Label,
    waiting: bool,
    is_set: bool,
    cx: &App,
) -> impl InteractiveElement + IntoElement + use<> {
    let theme = cx.theme();
    let border = if waiting { theme.primary } else { theme.input };
    let ground = if is_set || waiting {
        theme.secondary
    } else {
        theme.transparent
    };
    let text = if is_set || waiting {
        theme.foreground
    } else {
        theme.muted_foreground
    };
    let focus_on_click = focus.clone();
    div()
        .id(id)
        .test_support()
        .track_focus(focus)
        .w(BOX_WIDTH)
        .h_8()
        .flex()
        .items_center()
        .justify_center()
        .px_2()
        .border_1()
        .border_color(border)
        .bg(ground)
        .hover(|style| style.border_color(theme.ring))
        .rounded_lg()
        .cursor_pointer()
        .on_click(move |_, window, cx| window.focus(&focus_on_click, cx))
        .child(label.text_sm().text_color(text).truncate())
}

/// A box with the button that empties it, which is there while it can be.
fn with_clear(key_box: impl IntoElement, clear: Button, can_clear: bool) -> Div {
    h_flex()
        .flex_shrink_0()
        .child(key_box)
        .child(div().w_7().children(can_clear.then(|| {
            clear
                .ghost()
                .xsmall()
                .icon(IconName::X)
                .tooltip("Clear")
                .accessibility_label("Clear")
        })))
}

/// The key a keystroke's modifiers and a code make. GPUI calls the Windows
/// key the platform key.
fn key(modifiers: Modifiers, code: Code) -> Key {
    Key {
        ctrl: modifiers.control,
        alt: modifiers.alt,
        shift: modifiers.shift,
        win: modifiers.platform,
        code,
    }
}

impl Drop for HotkeysPage {
    /// The window closing takes a waiting box with it: hear the hotkeys
    /// again.
    fn drop(&mut self) {
        self.tell(Control::Suspend(false));
    }
}

impl Render for HotkeysPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let column = |icon, name: &'static str| {
            h_flex()
                .w(BOX_WIDTH + px(28.))
                .gap_1p5()
                .text_xs()
                .text_color(muted)
                .child(Icon::new(icon).size_3p5())
                .child(name)
        };
        let columns = h_flex()
            .w_full()
            .px_4()
            .gap_3()
            .child(div().flex_1())
            .child(column(IconName::Keyboard, "Keyboard or mouse"))
            .child(column(IconName::Gamepad2, "Controller"));
        let mut parts = vec![columns.into_any_element()];
        for (title, actions) in GROUPS {
            let mut section = Section::new(title);
            for action in actions {
                section = section.row(self.row(*action, window, cx));
            }
            parts.push(section.into_any_element());
        }
        ui::page(
            "hotkeys",
            PAGE,
            "They work while you are in a game. Click one, then press the new keys, or the \
             buttons on your controller together.",
            cx,
            parts,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver};

    use gpui_kit::test::{ClickOptions, TestWindowExt};
    use gpui_kit::{TestAppContext, size};
    use recorder_core::controller::Combinations;
    use recorder_core::engine::Status;
    use recorder_core::hotkeys::Hotkeys;
    use recorder_core::report::ReportSource;
    use recorder_core::settings::Settings;

    use super::*;
    use crate::app::{self, AppEvent};
    use crate::engine::EngineRequest;
    use crate::pages::activity::Report;
    use crate::pages::settings as settings_page;
    use crate::settings::testing::FakeStartWithWindows;

    fn key(text: &str) -> Key {
        text.parse().unwrap()
    }

    /// The app with a settings file, on the Shortcuts page.
    struct Fixture {
        path: PathBuf,
        engine: Receiver<EngineRequest>,
        /// What the hotkeys thread would be told.
        told: Receiver<Control>,
        events: async_channel::Sender<AppEvent>,
        _dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(cx: &mut TestAppContext) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            let saved = Settings::default();
            saved.save(&path).unwrap();
            let (requests, engine) = mpsc::channel();
            let (control, told) = mpsc::channel();
            let (events, received) = async_channel::unbounded();
            let store = SettingsStore {
                saved,
                path: Some(path.clone()),
                engine: Some(requests),
                disk_total: |_| None,
                start_with_windows: std::rc::Rc::new(FakeStartWithWindows::default()),
                screen: || None,
            };
            let source = ReportSource {
                log_folder: dir.path().join("logs"),
                settings_file: path.clone(),
                app_version: "1.2.3".into(),
                system_version: "a test".into(),
                profile_folder: None,
            };
            cx.update(|cx| {
                gpui_kit::init(cx);
                cx.set_global(HotkeyListener(control));
                let report = Report::new(source, None);
                let library = crate::library::LibraryFiles::in_memory();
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
            // GPUI reports focus only in the window that is in front.
            let window = cx.windows()[0];
            // Tall enough for every action to be in view.
            cx.simulate_window_resize(window, size(px(1280.), px(1400.)));
            cx.update_window(window, |_, window, _| window.activate_window())
                .unwrap();
            cx.run_until_parked();
            let fixture = Self {
                path,
                engine,
                told,
                events,
                _dir: dir,
            };
            fixture.open(PAGE, cx);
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
                    window.render_frame(cx);
                    let result = act(window, cx);
                    window.render_frame(cx);
                    result
                })
                .unwrap();
            cx.run_until_parked();
            result
        }

        /// Clicks the sidebar's entry named `page`.
        fn open(&self, page: &str, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| {
                crate::window::testing::open_page(page, window, cx);
            });
        }

        fn click(&self, id: SharedString, cx: &mut TestAppContext) {
            self.in_window(cx, |window, cx| window.click(id, cx));
        }

        /// Clicks an action's box and presses `keys` on the keyboard.
        fn press(&self, action: Action, keys: &str, cx: &mut TestAppContext) {
            self.click(box_id(action), cx);
            self.in_window(cx, |window, cx| window.press(keys, cx));
        }

        fn shown(&self, id: SharedString, cx: &mut TestAppContext) -> Option<String> {
            self.in_window(cx, |window, _| {
                let element = window.try_find(id)?;
                Some(element.value().unwrap_or_default().to_string())
            })
        }

        /// The key an action's box shows.
        fn key_shown(&self, action: Action, cx: &mut TestAppContext) -> String {
            self.shown(key_id(action), cx).unwrap()
        }

        /// The hotkeys in the settings file.
        fn file(&self) -> Hotkeys {
            Settings::load(&self.path).hotkeys
        }

        /// What the hotkeys thread was told since the last call.
        fn told(&self) -> Vec<Control> {
            self.told.try_iter().collect()
        }
    }

    #[gpui_kit::test]
    fn the_page_lists_every_action_with_its_key(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        let shown: Vec<String> = Action::ALL
            .into_iter()
            .map(|action| f.key_shown(action, cx))
            .collect();

        assert_eq!(
            shown,
            [
                "Alt+F8",
                "Alt+F6",
                "Alt+F7",
                "Alt+Shift+F7",
                "Alt+F12",
                NO_KEY,
                NO_KEY,
                // Look back (#89).
                "Alt+F9"
            ]
        );
    }

    #[gpui_kit::test]
    fn a_key_pressed_in_a_box_becomes_the_action_s_key_and_is_saved(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.press(Action::Mark, "ctrl-f9", cx);

        assert_eq!(f.key_shown(Action::Mark, cx), "Ctrl+F9");
        assert_eq!(f.file().key(Action::Mark), Some(key("Ctrl+F9")));
        let applied = f.engine.try_iter().find_map(|request| match request {
            EngineRequest::ApplySettings(settings) => Some(settings.hotkeys),
            _ => None,
        });
        assert_eq!(applied, Some(f.file()), "the engine has them too");
        assert!(
            f.told().contains(&Control::Bind(f.file())),
            "the new key is heard from now on"
        );
    }

    #[gpui_kit::test]
    fn a_key_a_game_uses_by_itself_is_refused_with_advice(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.press(Action::Record, "shift-w", cx);

        assert_eq!(
            f.shown(refusal_id(Action::Record), cx).as_deref(),
            Some("Games use Shift+W by itself. Add Alt or Ctrl.")
        );
        assert_eq!(f.file(), Hotkeys::default(), "nothing was saved");

        // The box still waits: the advice can be followed at once.
        f.in_window(cx, |window, cx| window.press("ctrl-shift-w", cx));
        assert_eq!(f.key_shown(Action::Record, cx), "Ctrl+Shift+W");
        assert_eq!(f.shown(refusal_id(Action::Record), cx), None);
    }

    #[gpui_kit::test]
    fn a_key_another_action_has_is_refused_naming_it(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.press(Action::Mark, "alt-f8", cx);

        assert_eq!(
            f.shown(refusal_id(Action::Mark), cx).as_deref(),
            Some("Already used for \"Save clip\".")
        );
        assert_eq!(f.file(), Hotkeys::default());
        f.in_window(cx, |window, cx| window.press("escape", cx));
        assert_eq!(f.key_shown(Action::Mark, cx), NO_KEY);
        assert_eq!(f.key_shown(Action::SaveClip, cx), "Alt+F8");
    }

    #[gpui_kit::test]
    fn the_middle_mouse_button_can_be_a_key_and_the_left_one_cannot(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        let mark = box_id(Action::Mark);

        // The left button only chooses the box, however often.
        f.click(mark.clone(), cx);
        f.click(mark.clone(), cx);
        assert_eq!(f.key_shown(Action::Mark, cx), WAITING);

        f.in_window(cx, |window, cx| {
            let middle = ClickOptions::new().with_button(MouseButton::Middle);
            window.click_with_options(mark, middle, cx);
        });

        assert_eq!(f.key_shown(Action::Mark, cx), "Mouse middle");
        assert_eq!(f.file().key(Action::Mark), Some(key("Mouse middle")));
    }

    #[gpui_kit::test]
    fn hotkeys_are_not_heard_while_a_box_waits_for_a_key(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        assert_eq!(f.told(), []);

        f.click(box_id(Action::Record), cx);
        assert_eq!(f.key_shown(Action::Record, cx), WAITING);
        assert_eq!(f.told(), [Control::Suspend(true)]);

        // Escape leaves the box and the key as it was.
        f.in_window(cx, |window, cx| window.press("escape", cx));
        assert_eq!(f.told(), [Control::Suspend(false)]);
        assert_eq!(f.key_shown(Action::Record, cx), "Alt+F7");
        assert_eq!(f.file(), Hotkeys::default());
    }

    #[gpui_kit::test]
    fn hotkeys_are_heard_again_once_a_key_was_given(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.press(Action::Record, "ctrl-f10", cx);

        assert_eq!(f.told().last(), Some(&Control::Suspend(false)));
    }

    #[gpui_kit::test]
    fn hotkeys_are_heard_again_when_the_page_is_left_with_a_box_waiting(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        f.click(box_id(Action::Record), cx);
        assert_eq!(f.told(), [Control::Suspend(true)]);

        f.open(settings_page::GENERAL, cx);

        assert_eq!(f.told().last(), Some(&Control::Suspend(false)));
    }

    #[gpui_kit::test]
    fn hotkeys_are_heard_again_when_the_window_closes_with_a_box_waiting(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        f.click(box_id(Action::Record), cx);
        f.told();

        let window = cx.windows()[0];
        cx.update_window(window, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();

        assert_eq!(f.told().last(), Some(&Control::Suspend(false)));
    }

    #[gpui_kit::test]
    fn clear_leaves_an_action_without_a_key(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.click(clear_id(Action::SaveClip), cx);

        assert_eq!(f.key_shown(Action::SaveClip, cx), NO_KEY);
        assert_eq!(f.file().key(Action::SaveClip), None);
        // Its old key is free for another action.
        f.press(Action::Mark, "alt-f8", cx);
        assert_eq!(f.key_shown(Action::Mark, cx), "Alt+F8");
    }

    // Controller buttons (#87).
    fn combination(text: &str) -> Combination {
        text.parse().unwrap()
    }

    impl Fixture {
        /// Presses and lets go of `buttons` on a controller, as the hotkeys
        /// thread reports it while a box waits.
        fn press_buttons(&self, buttons: &str, cx: &mut TestAppContext) {
            self.events
                .send_blocking(AppEvent::ControllerButtons(combination(buttons)))
                .unwrap();
            cx.run_until_parked();
        }

        /// The combination an action's controller box shows.
        fn buttons_shown(&self, action: Action, cx: &mut TestAppContext) -> String {
            self.shown(buttons_id(action), cx).unwrap()
        }

        /// The controller combinations in the settings file.
        fn buttons_file(&self) -> Combinations {
            Settings::load(&self.path).controller_buttons
        }
    }

    #[gpui_kit::test]
    fn every_action_has_a_box_for_controller_buttons_empty_at_first(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        for action in Action::ALL {
            assert_eq!(f.buttons_shown(action, cx), NO_KEY, "{}", action.name());
        }
    }

    #[gpui_kit::test]
    fn buttons_pressed_while_a_controller_box_waits_become_the_action_s_and_are_saved(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::new(cx);

        f.click(buttons_box_id(Action::Mark), cx);
        assert_eq!(f.buttons_shown(Action::Mark, cx), WAITING_FOR_BUTTONS);
        assert_eq!(
            f.told(),
            [Control::Suspend(true)],
            "no action is done meanwhile"
        );
        f.press_buttons("LB+RB", cx);

        assert_eq!(f.buttons_shown(Action::Mark, cx), "LB+RB");
        assert_eq!(
            f.buttons_file().combination(Action::Mark),
            Some(combination("LB+RB"))
        );
        assert_eq!(f.file(), Hotkeys::default(), "the keys are as they were");
        assert_eq!(f.key_shown(Action::Mark, cx), NO_KEY);
        let applied = f.engine.try_iter().find_map(|request| match request {
            EngineRequest::ApplySettings(settings) => Some(settings.controller_buttons),
            _ => None,
        });
        assert_eq!(applied, Some(f.buttons_file()));
        let told = f.told();
        assert!(
            told.contains(&Control::BindButtons(f.buttons_file())),
            "the combination is heard from now on"
        );
        assert_eq!(told.last(), Some(&Control::Suspend(false)));
        assert_eq!(f.shown(buttons_warning_id(Action::Mark), cx), None);
    }

    #[gpui_kit::test]
    fn a_single_controller_button_is_taken_and_warned_against(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        f.click(buttons_box_id(Action::Screenshot), cx);
        f.press_buttons("Y", cx);

        assert_eq!(f.buttons_shown(Action::Screenshot, cx), "Y");
        assert_eq!(
            f.shown(buttons_warning_id(Action::Screenshot), cx)
                .as_deref(),
            Some("Games use Y by itself. Add another button.")
        );
        assert_eq!(
            f.buttons_file().combination(Action::Screenshot),
            Some(combination("Y"))
        );

        // Following the advice takes the warning away.
        f.click(buttons_box_id(Action::Screenshot), cx);
        f.press_buttons("View+Y", cx);
        assert_eq!(f.buttons_shown(Action::Screenshot, cx), "View+Y");
        assert_eq!(f.shown(buttons_warning_id(Action::Screenshot), cx), None);
    }

    #[gpui_kit::test]
    fn controller_buttons_another_action_has_are_refused_naming_it(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        f.click(buttons_box_id(Action::SaveClip), cx);
        f.press_buttons("LB+RB", cx);

        f.click(buttons_box_id(Action::Mark), cx);
        f.press_buttons("LB+RB", cx);

        assert_eq!(
            f.shown(buttons_refusal_id(Action::Mark), cx).as_deref(),
            Some("Already used for \"Save clip\".")
        );
        assert_eq!(f.buttons_file().combination(Action::Mark), None);
        // The box still waits: other buttons can be pressed at once.
        f.press_buttons("LB+RB+A", cx);
        assert_eq!(f.buttons_shown(Action::Mark, cx), "LB+RB+A");
        assert_eq!(f.shown(buttons_refusal_id(Action::Mark), cx), None);
        assert_eq!(f.buttons_shown(Action::SaveClip, cx), "LB+RB");
    }

    #[gpui_kit::test]
    fn controller_buttons_change_nothing_unless_a_controller_box_waits(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);

        // No box waits.
        f.press_buttons("LB+RB", cx);
        // A hotkey box waits: it takes keys, not buttons.
        f.click(box_id(Action::Mark), cx);
        f.press_buttons("View+Menu", cx);

        assert_eq!(f.buttons_file(), Combinations::none());
        assert_eq!(f.key_shown(Action::Mark, cx), WAITING);
    }

    #[gpui_kit::test]
    fn escape_leaves_a_controller_box_as_it_was_and_a_key_is_not_taken_for_it(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::new(cx);
        f.click(buttons_box_id(Action::Record), cx);
        f.told();

        f.in_window(cx, |window, cx| window.press("ctrl-f9", cx));
        assert_eq!(f.buttons_shown(Action::Record, cx), WAITING_FOR_BUTTONS);
        f.in_window(cx, |window, cx| window.press("escape", cx));

        assert_eq!(f.buttons_shown(Action::Record, cx), NO_KEY);
        assert_eq!(f.key_shown(Action::Record, cx), "Alt+F7");
        assert_eq!(f.told(), [Control::Suspend(false)]);
        // Buttons pressed after that are nobody's.
        f.press_buttons("LB+RB", cx);
        assert_eq!(f.buttons_file(), Combinations::none());
    }

    #[gpui_kit::test]
    fn clear_leaves_an_action_without_controller_buttons(cx: &mut TestAppContext) {
        let f = Fixture::new(cx);
        f.click(buttons_box_id(Action::SaveClip), cx);
        f.press_buttons("LB+RB", cx);

        f.click(buttons_clear_id(Action::SaveClip), cx);

        assert_eq!(f.buttons_shown(Action::SaveClip, cx), NO_KEY);
        assert_eq!(f.buttons_file(), Combinations::none());
        assert_eq!(f.key_shown(Action::SaveClip, cx), "Alt+F8", "its key stays");
        assert!(
            f.told()
                .contains(&Control::BindButtons(Combinations::none()))
        );
    }
}
