//! The accounts page: a row for each site a video can be posted to, with
//! whether the user is signed in there and a button to sign in or out.
//!
//! Signing in opens the site's own sign-in page in its site window; the
//! app never sees what is typed there, and the window closes itself once
//! the site's session is there. Signing out deletes the site's profile
//! folder, and with it everything the site kept on this PC.
//!
//! The rows come from the core's list of sites
//! (`recorder_core::site_browser::sites::ALL`), and all the work is
//! `crate::posting`'s.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, ElementId, Entity, Subscription, Window, div};
use recorder_core::posting::accounts::Account;
use recorder_core::site_browser::sites;

use crate::posting::{Posting, posting};
use crate::ui::{self, Banner, Section, Tone};

/// The page's name in the sidebar.
pub const PAGE: &str = "Accounts";

// Element ids.
pub const SIGN_OUT_OF_ALL: &str = "accounts-sign-out-of-all";
/// Why the last sign-out or sign-in did not work.
pub const ERROR: &str = "accounts-error";

pub const HELP: &str = "You sign in on each site's own page. Valet never sees your password, \
                        and signing out deletes everything the site kept on this PC.";

/// The state of the site with this name: `Connected`, `Not connected`.
pub fn state_id(site: &str) -> ElementId {
    ElementId::Name(format!("account-state-{site}").into())
}

/// The Sign in or Sign out button of the site with this name.
pub fn button_id(site: &str) -> ElementId {
    ElementId::Name(format!("account-button-{site}").into())
}

pub struct AccountsPage {
    posting: Entity<Posting>,
    _posting_changed: Subscription,
}

impl AccountsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let posting = posting(cx);
        Self {
            _posting_changed: cx.observe(&posting, |_, _, cx| cx.notify()),
            posting,
        }
    }
}

impl Render for AccountsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let posting = self.posting.read(cx);
        let rows: Vec<_> = sites::ALL
            .iter()
            .copied()
            .map(|listed| {
                let account = posting.account(listed, cx);
                let free = posting.account_is_free(listed);
                (listed, account, free)
            })
            .collect();
        let error = posting.error().map(str::to_string);
        let any_signed_in = rows
            .iter()
            .any(|(_, account, _)| *account != Account::NotConnected);

        let rows = rows.into_iter().map(|(listed, account, free)| {
            let colour = match account {
                Account::Connected => cx.theme().success,
                Account::NeedsSignIn => cx.theme().warning,
                Account::NotConnected | Account::Checking => muted,
            };
            let posting = self.posting.clone();
            let button = Button::new(button_id(listed.name)).small();
            let button = if account.signs_out() {
                button.label("Sign out").on_click(move |_, _, cx| {
                    posting.update(cx, |posting, cx| posting.sign_out(listed, cx));
                })
            } else {
                button.primary().label("Sign in").on_click(move |_, _, cx| {
                    posting.update(cx, |posting, cx| posting.sign_in(listed, cx));
                })
            };
            h_flex()
                .w_full()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(div().text_sm().font_medium().child(listed.label))
                        .child(
                            Label::new(account.label())
                                .id(state_id(listed.name))
                                .text_sm()
                                .text_color(colour),
                        ),
                )
                .child(button.disabled(!free || account == Account::Checking))
        });
        let sites = Section::untitled().rows(rows);

        let sign_out_of_all = any_signed_in.then(|| {
            let posting = self.posting.clone();
            let button = Button::new(SIGN_OUT_OF_ALL)
                .small()
                .ghost()
                .label("Sign out of all accounts")
                .on_click(move |_, _, cx| {
                    posting.update(cx, |posting, cx| posting.sign_out_of_all(cx));
                });
            h_flex().child(button).into_any_element()
        });
        let error = error.map(|error| {
            Banner::new(Tone::Problem, Label::new(error).id(ERROR)).into_any_element()
        });
        let help = div().px_1().text_sm().text_color(muted).child(HELP);
        ui::page(
            "accounts",
            PAGE,
            "Sign in once, and post your clips straight from Valet.",
            cx,
            error
                .into_iter()
                .chain([sites.into_any_element()])
                .chain(sign_out_of_all)
                .chain([help.into_any_element()])
                .collect(),
        )
    }
}
