//! How the app looks: its one dark theme, and the pieces every page is
//! built from, so that no page picks its own spacing, colours or shapes.
//!
//! - [`page`] is a page of settings: a title, a line about it, and
//!   [`Section`]s under each other in one column.
//! - A [`Section`] is a card of rows. A [`Setting`] is the usual row: what
//!   it is in plain words, one line of help, and its control at the right.
//! - [`Banner`] says something the user should know or do.
//! - [`segments`] holds the buttons of a choice between a few things.
//! - [`advanced`] opens what most people never need.
//! - [`keys`] draws a hotkey as key caps.
//! - [`empty`] stands where a list has nothing to show.
//! - [`header`] is the top of a view that has the whole window, and the
//!   window's title bar at the same time.
//! - [`whole_picture`] shows a picture or a video's frame whole, whatever
//!   shape the window has.
//!
//! Words on a page follow the same rule as its shapes: say what a setting
//! does for the person, and leave how it works to the "Advanced" section.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::component::{
    ActiveTheme, Icon, Selectable, Sizable, StyledExt, Theme, ThemeConfig, ThemeConfigColors,
    ThemeMode, TitleBar, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, ObjectFit, Pixels, RenderImage, SharedString, Stateful,
    Window, div, img, px,
};

/// Every icon there is, so that none can be missing from the app: the
/// default set holds only what the Kit's own controls draw, and any other
/// icon would be a blank space.
pub use gpui_kit::assets::AllAssets as Assets;

/// The width a page of settings is read at.
const PAGE_WIDTH: Pixels = px(720.);

/// Puts the app's theme on. Call it once, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    let theme = Rc::new(theme());
    Theme::update(cx, |current| current.apply_config(&theme));
}

/// The colours are few on purpose: greys from the title bar up to a
/// popover, one accent for what is chosen or comes next, and red, amber
/// and green that always mean the same thing. What is not named here the
/// Kit works out from these.
fn theme() -> ThemeConfig {
    let is = |colour: &'static str| Some(SharedString::from(colour));
    let mut colors = ThemeConfigColors::default();
    colors.background = is("#101116");
    colors.foreground = is("#ECEDF3");
    colors.muted = is("#1C1E26");
    colors.muted_foreground = is("#989DAE");
    colors.border = is("#262934");
    colors.input = is("#343845");
    colors.group_box = is("#171920");
    colors.popover = is("#1B1D25");
    colors.overlay = is("#000000A6");
    colors.title_bar = is("#0A0B0F");
    colors.title_bar_border = is("#0A0B0F");
    colors.sidebar = is("#0A0B0F");
    colors.sidebar_border = is("#0A0B0F");
    colors.window_border = is("#262934");

    colors.primary = is("#3F6DF2");
    colors.primary_hover = is("#5680F7");
    colors.primary_active = is("#345DD6");
    colors.primary_foreground = is("#FFFFFF");
    colors.ring = is("#5680F7");
    colors.link = is("#8FADFF");
    colors.caret = is("#8FADFF");
    colors.slider_thumb = is("#FFFFFF");
    colors.selection = is("#3F6DF266");

    colors.secondary = is("#232631");
    colors.secondary_hover = is("#2C303D");
    colors.secondary_active = is("#353A49");
    colors.accent = is("#282C38");
    colors.switch = is("#3A3F4E");
    colors.switch_thumb = is("#FFFFFF");
    colors.tab_bar_segmented = is("#1C1E26");
    colors.scrollbar = is("#00000000");
    colors.scrollbar_thumb = is("#3A3F4E");
    colors.scrollbar_thumb_hover = is("#4D5366");
    colors.skeleton = is("#1C1E26");

    colors.danger = is("#F2555A");
    colors.success = is("#3CCB7F");
    colors.warning = is("#F4B23E");
    colors.info = is("#5680F7");
    colors.list_highlight_foreground = is("#8FADFF");

    let mut theme = ThemeConfig::default();
    theme.name = "Valet".into();
    theme.mode = ThemeMode::Dark;
    theme.radius = Some(8);
    theme.radius_lg = Some(12);
    theme.colors = colors;
    theme
}

/// The dark see-through ground of what is drawn on a picture, so that it
/// can be read on a bright one.
pub fn on_picture() -> Hsla {
    gpui_kit::black().opacity(0.62)
}

/// A page of settings under its title.
pub fn page(
    id: &'static str,
    title: &'static str,
    about: &'static str,
    cx: &App,
    parts: Vec<AnyElement>,
) -> impl IntoElement + use<> {
    let muted = cx.theme().muted_foreground;
    div().id(id).size_full().overflow_y_scroll().child(
        v_flex()
            .w_full()
            .max_w(PAGE_WIDTH + px(64.))
            .mx_auto()
            .px_8()
            .pt_8()
            .pb_12()
            .gap_7()
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_2xl().font_semibold().child(title))
                    .when(!about.is_empty(), |header| {
                        header.child(div().text_sm().text_color(muted).child(about))
                    }),
            )
            .children(parts),
    )
}

/// A card of rows with a title over it.
#[derive(IntoElement)]
pub struct Section {
    title: Option<SharedString>,
    about: Option<SharedString>,
    rows: Vec<AnyElement>,
}

impl Section {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: Some(title.into()),
            about: None,
            rows: Vec::new(),
        }
    }

    /// A card that needs no title: the page's own says it.
    pub fn untitled() -> Self {
        Self {
            title: None,
            about: None,
            rows: Vec::new(),
        }
    }

    /// A line under the title.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }

    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        let rows = rows.into_iter().map(IntoElement::into_any_element);
        self.rows.extend(rows);
        self
    }
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let heading = (self.title.is_some() || self.about.is_some()).then(|| {
            v_flex()
                .gap_0p5()
                .px_1()
                .children(
                    self.title
                        .map(|title| div().text_sm().font_semibold().child(title)),
                )
                .children(self.about.map(|about| {
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(about)
                }))
        });
        let rows = self.rows.into_iter().enumerate().map(|(at, row)| {
            div()
                .w_full()
                .px_4()
                .py_3()
                .when(at > 0, |row| row.border_t_1().border_color(theme.border))
                .child(row)
        });
        v_flex().w_full().gap_2().children(heading).child(
            v_flex()
                .w_full()
                .rounded_xl()
                .border_1()
                .border_color(theme.border)
                .bg(theme.group_box)
                .children(rows),
        )
    }
}

/// One setting: its name, a line of help, and its control at the right.
#[derive(IntoElement)]
pub struct Setting {
    name: SharedString,
    help: Option<SharedString>,
    icon: Option<IconName>,
    control: Option<AnyElement>,
    /// What belongs to the setting and needs the row's whole width.
    under: Vec<AnyElement>,
}

impl Setting {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            help: None,
            icon: None,
            control: None,
            under: Vec::new(),
        }
    }

    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.under.push(under.into_any_element());
        self
    }

    pub fn under_all(mut self, under: impl IntoIterator<Item = impl IntoElement>) -> Self {
        let under = under.into_iter().map(IntoElement::into_any_element);
        self.under.extend(under);
        self
    }
}

impl RenderOnce for Setting {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let words = v_flex()
            .flex_1()
            // Narrower than this, the control goes under the words.
            .min_w(px(180.))
            .gap_0p5()
            .child(div().text_sm().font_medium().child(self.name))
            .children(
                self.help
                    .map(|help| div().text_sm().text_color(muted).child(help)),
            );
        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .gap_x_4()
                    .gap_y_2()
                    .children(
                        self.icon
                            .map(|icon| Icon::new(icon).size_5().text_color(muted)),
                    )
                    .child(words)
                    .children(
                        self.control
                            .map(|control| div().flex_shrink_0().child(control)),
                    ),
            )
            .children(self.under)
    }
}

/// What a [`Banner`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Good to know.
    Note,
    /// Needs the user, or something works less well.
    Warning,
    /// Does not work.
    Problem,
    Good,
}

impl Tone {
    pub fn colour(self, cx: &App) -> Hsla {
        let theme = cx.theme();
        match self {
            Self::Note => theme.link,
            Self::Warning => theme.warning,
            Self::Problem => theme.danger,
            Self::Good => theme.success,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Note => IconName::Info,
            Self::Warning | Self::Problem => IconName::TriangleAlert,
            Self::Good => IconName::CircleCheck,
        }
    }
}

/// A line the user should not miss, with what can be done about it.
#[derive(IntoElement)]
pub struct Banner {
    tone: Tone,
    text: Label,
    actions: Vec<AnyElement>,
}

impl Banner {
    /// `text` is a label, so that it can have an element id.
    pub fn new(tone: Tone, text: Label) -> Self {
        Self {
            tone,
            text,
            actions: Vec::new(),
        }
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for Banner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colour = self.tone.colour(cx);
        h_flex()
            .w_full()
            .gap_3()
            .px_4()
            .py_2p5()
            .rounded_xl()
            .border_1()
            .border_color(colour.opacity(0.35))
            .bg(colour.opacity(0.1))
            .child(
                Icon::new(self.tone.icon())
                    .size_4()
                    .flex_shrink_0()
                    .text_color(colour),
            )
            .child(self.text.text_sm().flex_1().min_w_0())
            .children(self.actions)
    }
}

/// The ground under the buttons of one choice; each is a [`segment`].
pub fn segments(cx: &App) -> Div {
    h_flex()
        // As wide as its buttons, wherever it stands.
        .self_start()
        .flex_shrink_0()
        .p_0p5()
        .gap_0p5()
        .rounded_lg()
        .bg(cx.theme().muted)
}

/// One of a few things to choose from, inside [`segments`].
pub fn segment(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Button {
    use gpui_kit::component::button::ButtonVariants;
    Button::new(id)
        .label(label)
        .small()
        .ghost()
        .selected(chosen)
        .toggled(chosen)
        .px_3()
}

/// One of several things to choose from that stand on their own, not in
/// [`segments`]: there are too many, or their names are long.
pub fn choice(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Button {
    use gpui_kit::component::button::ButtonVariants;
    let button = Button::new(id).label(label);
    match chosen {
        true => button.primary(),
        false => button,
    }
}

/// The line that shows or hides what most people never need.
pub fn advanced(id: impl Into<ElementId>, open: bool, cx: &App) -> Button {
    use gpui_kit::component::button::ButtonVariants;
    let icon = match open {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    };
    Button::new(id)
        .ghost()
        .small()
        .icon(Icon::new(icon).text_color(cx.theme().muted_foreground))
        .label("Advanced")
}

/// Why something was refused or did not work, under what it concerns.
pub fn problem(id: impl Into<ElementId>, message: impl Into<SharedString>, cx: &App) -> Label {
    Label::new(message)
        .id(id)
        .text_sm()
        .text_color(cx.theme().danger)
}

/// A hotkey as key caps, from its words: `Alt+F8`.
pub fn keys(hotkey: &str, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex().gap_1().children(
        hotkey
            .split('+')
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(|key| {
                div()
                    .px_1p5()
                    .py_0p5()
                    .min_w_6()
                    .text_center()
                    .rounded_md()
                    .border_1()
                    .border_b_2()
                    .border_color(theme.input)
                    .bg(theme.secondary)
                    .text_xs()
                    .font_medium()
                    .child(key.to_string())
            }),
    )
}

/// A badge on a picture.
pub fn badge(content: impl IntoElement) -> Div {
    h_flex()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded_md()
        .bg(on_picture())
        .text_color(gpui_kit::white())
        .text_xs()
        .font_medium()
        .child(content)
}

/// A round ground with an icon in it.
pub fn round_icon(icon: IconName, size: Pixels, colour: Hsla) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(size)
        .rounded_full()
        .bg(colour.opacity(0.14))
        .child(Icon::new(icon).size(size * 0.46).text_color(colour))
}

/// How high a [`header`] is.
pub const HEADER_HEIGHT: Pixels = px(52.);

/// The top of a view that has the whole window: its buttons at both ends
/// and what it shows between them. In a window it is the title bar too, so
/// that there is one bar and not two: between the buttons it moves the
/// window, and the window's own buttons are at its end.
///
/// It has no ground of its own, because it may lie on a picture.
pub fn header(
    start: impl InteractiveElement + IntoElement,
    title: impl IntoElement,
    end: impl InteractiveElement + IntoElement,
    window: &Window,
) -> AnyElement {
    let row = h_flex()
        .gap_2()
        .items_center()
        // Windows takes a press for the start of a move wherever the title
        // bar is not hidden by something in front of it, and the button
        // under the pointer would never hear of it.
        .child(start.occlude())
        .child(title)
        .child(end.occlude());
    if window.is_fullscreen() {
        return h_flex()
            .h(HEADER_HEIGHT)
            .px_3()
            .child(row.size_full())
            .into_any_element();
    }
    TitleBar::new()
        .h(HEADER_HEIGHT)
        .border_0()
        .bg(gpui_kit::transparent_black())
        // Out of the flow, where a long title is cut short and cannot push
        // the window's buttons out of the window.
        .child(row.absolute().inset_0().pr_2())
        .into_any_element()
}

/// A picture shown whole, as large as its place allows. The place is the
/// element it is put in.
///
/// GPUI gives an image the shape of its picture. In the flow, one that is
/// as wide as its place is then as high as that width makes it, and a
/// place that is wider than the picture cuts it off at the bottom. Out of
/// the flow it is exactly its place, and the picture is fitted into that.
pub fn whole_picture(id: &'static str, picture: Arc<RenderImage>) -> impl IntoElement + use<> {
    img(picture)
        .id(id)
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Contain)
        // Lets a test see that the picture is on show, and where.
        .test_support()
}

/// What stands where there is nothing to list: an icon, a title, a line of
/// words, and what to do next.
pub fn empty(
    icon: IconName,
    title: impl Into<SharedString>,
    words: Label,
    cx: &App,
    next: impl IntoIterator<Item = AnyElement>,
) -> Div {
    let theme = cx.theme();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_4()
        .p_8()
        .child(round_icon(icon, px(64.), theme.link))
        .child(
            v_flex()
                .items_center()
                .gap_1()
                .max_w(px(460.))
                .text_center()
                .child(div().text_lg().font_semibold().child(title.into()))
                .child(words.text_sm().text_color(theme.muted_foreground)),
        )
        .children(next)
}

/// The app's mark: the red dot in its ring, as in the tray.
pub fn mark(size: Pixels) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(size)
        .rounded_full()
        .border_2()
        .border_color(gpui_kit::white())
        .child(
            div()
                .size(size * 0.42)
                .rounded_full()
                .bg(gpui_kit::rgb(0xF2555A)),
        )
}

/// A panel that floats over the page: a question, a selection, a message.
pub fn floating(cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_xl()
        .border_1()
        .border_color(theme.input)
        .bg(theme.popover)
        .shadow_lg()
}

/// A question or a form over everything else: a card in the middle with the
/// rest dimmed, which cannot be clicked.
pub fn dialog(
    id: impl Into<ElementId>,
    width: f32,
    what: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .bg(gpui_kit::black().opacity(0.6))
        .child(
            v_flex()
                .w(px(width))
                .max_w_full()
                .max_h_full()
                .p_6()
                .rounded_xl()
                .border_1()
                .border_color(theme.input)
                .bg(theme.popover)
                .shadow_lg()
                .child(what),
        )
}
