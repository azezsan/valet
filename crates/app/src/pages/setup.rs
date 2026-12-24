//! The help page: the setup checklist, live, with a test recording under
//! it, then the report to send when asking for help and what the app did
//! lately.
//!
//! It shows every check the core reports, in the core's words, and knows
//! none of them by name, so a recorder can add a check without this page
//! changing.

use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, IconName, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window};
use recorder_core::activity::Recent;
use recorder_core::setup::Check;

use crate::pages::activity::{ActivityPage, Report};
use crate::pages::test_recording::{TestRecorder, TestRecordingPage};
use crate::ui::{self, Section};

/// The checks as last reported, `None` until the first report arrives.
pub type Checklist = Option<Vec<Check>>;

/// The page's name in the sidebar.
pub const PAGE: &str = "Help";
/// The element id of the line that sums the checklist up.
pub const SUMMARY: &str = "setup-summary";

const CHECKING: &str = "Checking the setup…";
const ALL_READY: &str = "Ready to record";
const READY: &str = "Ready";
const NEEDS_ATTENTION: &str = "Needs attention";
/// Not ready, with nothing for the user to do.
const OPTIONAL: &str = "Nothing to do";

/// The element id of a check's title. `check` is its [`Check::id`].
pub fn title_id(check: &str) -> SharedString {
    format!("setup-{check}-title").into()
}

/// The element id of a check's state in words.
pub fn state_id(check: &str) -> SharedString {
    format!("setup-{check}-state").into()
}

/// The element id of what to do about a check. Absent when it is ready.
pub fn help_id(check: &str) -> SharedString {
    format!("setup-{check}-help").into()
}

/// The element id of a check's step `number`, counted from 1.
pub fn step_id(check: &str, number: usize) -> SharedString {
    format!("setup-{check}-step-{number}").into()
}

fn summary(checklist: &Checklist) -> String {
    let Some(checks) = checklist else {
        return CHECKING.into();
    };
    match checks.iter().filter(|check| check.needs_you).count() {
        0 => ALL_READY.into(),
        1 => format!("1 of {} needs attention", checks.len()),
        missing => format!("{missing} of {} need attention", checks.len()),
    }
}

pub struct HelpPage {
    checklist: Entity<Checklist>,
    test_recording: Entity<TestRecordingPage>,
    activity: Entity<ActivityPage>,
    _checklist_changed: Subscription,
}

impl HelpPage {
    pub fn new(
        checklist: Entity<Checklist>,
        activity: Entity<Recent>,
        report: Entity<Report>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _checklist_changed = cx.observe(&checklist, |_, _, cx| cx.notify());
        Self {
            checklist,
            test_recording: cx.new(|_| TestRecordingPage::new()),
            activity: cx.new(|cx| ActivityPage::new(activity, report, cx)),
            _checklist_changed,
        }
    }
}

impl Render for HelpPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let checklist = self.checklist.read(cx);
        let summary = Label::new(summary(checklist))
            .id(SUMMARY)
            .text_sm()
            .font_medium();
        let rows: Vec<_> = checklist
            .iter()
            .flatten()
            .map(|check| row(check, cx))
            .collect();
        let tests = cx.try_global::<TestRecorder>().is_some();
        let checks = Section::new("Is everything ready?")
            .row(summary)
            .rows(rows)
            .rows(tests.then(|| self.test_recording.clone()));
        ui::page(
            "help-page",
            PAGE,
            "",
            cx,
            vec![
                checks.into_any_element(),
                self.activity.clone().into_any_element(),
            ],
        )
    }
}

/// One check: its state as an icon and in words, what it found, and what to
/// do about it while it is not ready.
fn row(check: &Check, cx: &Context<HelpPage>) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let (icon, colour, state) = if check.ready {
        (IconName::CircleCheck, theme.success, READY)
    } else if check.needs_you {
        (IconName::CircleAlert, theme.warning, NEEDS_ATTENTION)
    } else {
        (IconName::Info, muted, OPTIONAL)
    };
    let steps: Vec<_> = check
        .steps
        .iter()
        .enumerate()
        .map(|(at, step)| {
            let number = at + 1;
            Label::new(format!("{number}. {step}"))
                .id(step_id(check.id, number))
                .text_sm()
                .text_color(muted)
        })
        .collect();
    h_flex()
        .items_start()
        .gap_3()
        .child(Icon::new(icon).size_5().flex_shrink_0().text_color(colour))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    h_flex()
                        .gap_3()
                        .child(
                            Label::new(check.title.clone())
                                .id(title_id(check.id))
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .font_medium(),
                        )
                        .child(
                            Label::new(state)
                                .id(state_id(check.id))
                                .flex_shrink_0()
                                .text_sm()
                                .text_color(colour),
                        ),
                )
                .children(check.help.clone().map(|help| {
                    Label::new(help)
                        .id(help_id(check.id))
                        .text_sm()
                        .text_color(muted)
                }))
                .when(!steps.is_empty(), |words| {
                    words.child(v_flex().pt_1().gap_1().children(steps))
                }),
        )
}
