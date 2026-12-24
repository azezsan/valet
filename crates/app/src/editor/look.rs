//! What the video's editor and the picture's editor share in how they look:
//! the rail of tools at the left, and the sheet of the open tool at the
//! right of the picture.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, Selectable, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Div, ElementId, Stateful, Window, div, px};

/// How wide a sheet is.
const SHEET_WIDTH: f32 = 316.;

/// What a click calls.
pub type Pressed = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The rail the tools stand in, one under the other. It scrolls when the
/// window is too low for all of them.
pub fn rail(id: &'static str, cx: &App) -> Stateful<Div> {
    v_flex()
        .id(id)
        .flex_shrink_0()
        .h_full()
        .w(px(92.))
        .px_2()
        .py_2()
        .gap_0p5()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().title_bar)
}

/// One tool of the rail: its icon over its name. `on` while its sheet is
/// open.
pub fn tile(id: impl Into<ElementId>, icon: IconName, name: &'static str, on: bool) -> Button {
    Button::new(id)
        .ghost()
        .selected(on)
        .toggled(on)
        .accessibility_label(name)
        .w_full()
        .h(px(48.))
        .px_0()
        .child(
            v_flex()
                .items_center()
                .gap_1()
                .child(Icon::new(icon).size_4())
                .child(div().text_xs().child(name)),
        )
}

/// The sheet of a tool, beside the picture. What it holds is added to it.
pub fn sheet(
    id: &'static str,
    title: &'static str,
    close: Pressed,
    cx: &App,
) -> impl IntoElement + ParentElement + StatefulInteractiveElement + use<> {
    v_flex()
        .id(id)
        .flex_shrink_0()
        .h_full()
        .w(px(SHEET_WIDTH))
        .gap_4()
        .p_4()
        .overflow_y_scroll()
        .border_l_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().title_bar)
        // A click in the sheet is not a click on the picture.
        .on_click(|_, _, cx| cx.stop_propagation())
        .test_support()
        .child(
            h_flex()
                .flex_shrink_0()
                .justify_between()
                .child(Label::new(title).font_semibold())
                .child(
                    Button::new((id, 0usize))
                        .ghost()
                        .small()
                        .icon(IconName::X)
                        .accessibility_label("Close")
                        .on_click(close),
                ),
        )
}

/// What a sheet changes, or a word of help, under its title.
pub fn about(text: impl Into<gpui_kit::SharedString>, cx: &App) -> Label {
    Label::new(text)
        .text_sm()
        .text_color(cx.theme().muted_foreground)
}
