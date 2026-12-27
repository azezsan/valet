//! The app's one window: a title bar of its own, and under it a sidebar
//! beside the page shown.
//!
//! The sidebar has two faces. Over the library, which the window opens on,
//! it lists the games; in the settings it lists the pages of settings, with
//! the way back to the library on top. The recorder card is at its foot in
//! both ([`RecorderCard`]).
//!
//! The player while a video is open, and the picture viewer while a
//! screenshot is, have the whole window, and their own top bar is its title
//! bar ([`ui::header`]). Over them and the pages, never over the title bar,
//! lie: the editor while a video is edited, above it the share panel, and
//! above everything the card that sends to a phone and the confirmation.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, ClickEvent, Context, ElementId, Entity, MouseButton, Pixels, Role, SharedString,
    Subscription, Window, div, px,
};
use recorder_core::activity::Recent;
use recorder_core::engine::Status;
use recorder_core::notices::Notice;

use crate::library::LibraryFiles;
use crate::pages::activity::Report;
use crate::pages::games::{self, GamesPage};
use crate::pages::hotkeys::{self, HotkeysPage};
use crate::pages::instant_replay::{self, Confirmation, InstantReplayPage};
use crate::pages::library::{self, LibraryEvent, LibraryPage};
use crate::pages::quality::{self, QualityPage};
use crate::pages::settings::{self, SettingsPage, SettingsPart};
use crate::pages::setup::{self, Checklist, HelpPage};
use crate::pages::sound::{self, SoundPage};
use crate::pages::status::{NOTICE, RecorderCard, ShownNotice};
use crate::player::{PlayerEvent, PlayerView};
use crate::settings::SettingsStore;
use crate::share::phone::{PhoneEvent, PhoneView};
use crate::share::{ShareEvent, ShareView};
use crate::ui::{self, Banner, Tone};
use crate::viewer::PictureView;
// The editor (#61).
use crate::editor::{EditorEvent, EditorView};
// A screenshot's editor (#72).
use crate::editor::picture::{PictureEditor, PictureEditorEvent};

// Posting (#53).
use crate::pages::accounts::{self, AccountsPage};
use crate::posting::line::{self, PostLine};

/// The app's name (#23), on its window, its site windows and its tray.
pub const TITLE: &str = "Valet";
/// The element id of the sidebar.
pub const PAGES: &str = "pages";
/// The element id of the sidebar's entry that leads to the settings.
pub const OPEN_SETTINGS: &str = "open-settings";
/// The element ids of what the window says is left to set up, and of the
/// button that leads there.
pub const SETUP_NEEDED: &str = "setup-needed";
pub const FINISH_SETUP: &str = "finish-setup";
/// The sidebar's width. A page gets the rest of the window.
pub const SIDEBAR_WIDTH: Pixels = px(224.);
/// The size the window opens at, and the least it can be made: room for
/// the sidebar and four cards of the library, and for one.
pub const SIZE: (f32, f32) = (1280., 820.);
pub const LEAST_SIZE: (f32, f32) = (680., 560.);

/// The element id of the sidebar's entry for the page called `name`.
pub fn page_id(name: &str) -> ElementId {
    ElementId::Name(format!("page-{name}").into())
}

/// A page of the settings.
struct Page {
    /// Shown in the sidebar.
    name: &'static str,
    icon: IconName,
    view: AnyView,
    /// Which part of the settings page this is, for the two that are one
    /// view.
    part: Option<SettingsPart>,
}

impl Page {
    fn new(name: &'static str, icon: IconName, view: Entity<impl Render>) -> Self {
        Self {
            name,
            icon,
            view: view.into(),
            part: None,
        }
    }
}

pub struct MainWindow {
    /// The settings' pages.
    pages: Vec<Page>,
    /// The position in `pages` of the page shown, or `None` for the
    /// library.
    shown: Option<usize>,
    /// The page of settings to come back to.
    last_shown: usize,
    library: Entity<LibraryPage>,
    _library_changed: Subscription,
    _library_asked: Subscription,
    recorder: Entity<RecorderCard>,
    /// What is wrong with recording, if anything.
    notice: Entity<Option<Notice>>,
    _notice_changed: Subscription,
    checklist: Entity<Checklist>,
    _checklist_changed: Subscription,
    settings: Entity<SettingsPage>,
    /// Whether something covered the pages when they were last drawn.
    covered: bool,
    /// Whether anything was open over the pages then, the share panel and
    /// the phone card too, which leave them in sight.
    under_something: bool,
    /// Drawn over the sidebar and the page while a video is open.
    player: Entity<PlayerView>,
    _asked_in_the_player: Subscription,
    /// Drawn over the sidebar and the page while a screenshot is open
    /// (#41).
    viewer: Entity<PictureView>,
    _asked_in_the_viewer: Subscription,
    /// Drawn over everything while a video is being shared.
    share: Entity<ShareView>,
    _share_closed: Subscription,
    /// What became of the last save of a clip, for a few seconds.
    confirmation: Entity<instant_replay::Shown>,
    _confirmation_changed: Subscription,
    /// Drawn over the pages and the player while a video is edited (#61).
    editor: Entity<EditorView>,
    _editor_closed: Subscription,
    /// Drawn over the pages, the viewer and the editor while a screenshot
    /// is edited (#72).
    picture_editor: Entity<PictureEditor>,
    _picture_editor_closed: Subscription,
    // Send to phone (#51).
    /// The card with the QR code, drawn over everything, the share panel
    /// too.
    phone: Entity<PhoneView>,
    _phone_closed: Subscription,

    // Posting (#53).
    /// The status line under the pages, while there is a post.
    post_line: Entity<PostLine>,
}

impl MainWindow {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        status: Entity<Status>,
        checklist: Entity<Checklist>,
        activity: Entity<Recent>,
        report: Entity<Report>,
        settings: Entity<SettingsStore>,
        library_files: LibraryFiles,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let settings_page = cx.new(|cx| {
            SettingsPage::new(
                settings.clone(),
                status.clone(),
                library_files.clone(),
                window,
                cx,
            )
        });
        let library = cx.new(|cx| LibraryPage::new(settings.clone(), library_files.clone(), cx));
        let recorder = cx.new(|cx| RecorderCard::new(status, settings.clone(), cx));
        let confirmation = Confirmation::of(cx);
        let part = |part: SettingsPart, icon| Page {
            part: Some(part),
            ..Page::new(part.name(), icon, settings_page.clone())
        };
        // Every page of the settings, in the order of the sidebar. A new
        // page is one line here.
        let pages = vec![
            part(SettingsPart::General, IconName::Settings2),
            part(SettingsPart::Storage, IconName::HardDrive),
            // Quality and encoders (#78), and what is recorded (#80).
            Page::new(
                quality::PAGE,
                IconName::Video,
                cx.new(|cx| QualityPage::new(settings.clone(), window, cx)),
            ),
            // Instant replay (#81).
            Page::new(
                instant_replay::PAGE,
                IconName::RotateCcwClock,
                cx.new(|cx| InstantReplayPage::new(settings.clone(), cx)),
            ),
            // Sound tracks (#79).
            Page::new(
                sound::PAGE,
                IconName::Volume2,
                cx.new(|cx| SoundPage::new(settings.clone(), window, cx)),
            ),
            Page::new(
                games::PAGE,
                IconName::Gamepad2,
                cx.new(|cx| GamesPage::new(settings.clone(), cx)),
            ),
            Page::new(
                hotkeys::PAGE,
                IconName::Keyboard,
                cx.new(|cx| HotkeysPage::new(settings.clone(), window, cx)),
            ),
            // The sites' accounts (#53).
            Page::new(
                accounts::PAGE,
                IconName::CircleUser,
                cx.new(AccountsPage::new),
            ),
            Page::new(
                setup::PAGE,
                IconName::LifeBuoy,
                cx.new(|cx| HelpPage::new(checklist.clone(), activity, report, cx)),
            ),
        ];
        // A video asked for before the window opened is taken by the
        // player as it is made.
        let player = cx.new(PlayerView::new);
        // What is asked in the player about the item it plays is the
        // library's to do: the library owns the items.
        let asked_in_the_player = cx.subscribe(&player, {
            let library = library.clone();
            move |_, event: &PlayerEvent, cx| {
                // Sharing is the share panel's.
                if event.request == crate::player::ItemRequest::Share {
                    return crate::share::open_at(event.path.clone(), event.at, cx);
                }
                // Editing is the editor's (#61). The player plays only
                // what is here, so there is nothing to download.
                if event.request == crate::player::ItemRequest::Edit {
                    return crate::editor::open_at(event.path.clone(), event.at, cx);
                }
                library.update(cx, |library, cx| library.asked_in_the_player(event, cx));
            }
        });
        // The picture viewer (#41) asks about its item the same way.
        let viewer = cx.new(PictureView::new);
        let asked_in_the_viewer = cx.subscribe(&viewer, {
            let library = library.clone();
            move |_, event: &PlayerEvent, cx| {
                // Editing is the picture editor's (#72). The viewer shows
                // only what is here.
                if event.request == crate::player::ItemRequest::Edit {
                    return crate::editor::picture::open(event.path.clone(), cx);
                }
                library.update(cx, |library, cx| library.asked_in_the_player(event, cx));
            }
        });
        // The share panel, and the player under it getting the keyboard
        // and the sound back when the panel closes.
        let share = cx.new(|cx| ShareView::new(settings.clone(), cx));
        let share_closed = cx.subscribe(&share, {
            let player = player.clone();
            move |_, event: &ShareEvent, cx| match event {
                ShareEvent::Closed => player.update(cx, PlayerView::uncovered),
            }
        });
        // The editor (#61), and the player under it getting the keyboard
        // and the sound back when it is left.
        let editor = cx.new(|cx| EditorView::new(settings.clone(), library_files.clone(), cx));
        let editor_closed = cx.subscribe(&editor, {
            let player = player.clone();
            move |_, event: &EditorEvent, cx| match event {
                EditorEvent::Closed => player.update(cx, PlayerView::uncovered),
                // Export options (#63): the player lets go of a video
                // that is being replaced by its export.
                EditorEvent::Replacing(video) => {
                    if player.read(cx).playing() == Some(video.as_path()) {
                        crate::player::close(cx);
                    }
                }
            }
        });
        // A screenshot's editor (#72), and the viewer under it getting the
        // keyboard back when it is left.
        let picture_editor = cx.new(|cx| PictureEditor::new(library_files, cx));
        let picture_editor_closed = cx.subscribe(&picture_editor, {
            let viewer = viewer.clone();
            move |_, event: &PictureEditorEvent, cx| match event {
                PictureEditorEvent::Closed => viewer.update(cx, PictureView::uncovered),
            }
        });
        // Send to phone (#51). What was under the card gets the keyboard
        // back when it closes: the share panel, or else the player.
        let phone = cx.new(|cx| PhoneView::new(settings, cx));
        let phone_closed = cx.subscribe(&phone, {
            let (share, player) = (share.clone(), player.clone());
            move |_, event: &PhoneEvent, cx| match event {
                PhoneEvent::Closed if share.read(cx).is_open() => {
                    share.update(cx, ShareView::uncovered);
                }
                PhoneEvent::Closed => player.update(cx, PlayerView::uncovered),
            }
        });
        let notice = ShownNotice::of(cx);
        cx.new(|cx| Self {
            pages,
            shown: None,
            last_shown: 0,
            _library_changed: cx.observe(&library, |_, _, cx| cx.notify()),
            _library_asked: cx.subscribe(&library, |window: &mut Self, _, event, cx| match event {
                LibraryEvent::ChooseFolder => window.show_page(settings::STORAGE_PAGE, cx),
            }),
            library,
            recorder,
            _notice_changed: cx.observe(&notice, |_, _, cx| cx.notify()),
            notice,
            _checklist_changed: cx.observe(&checklist, |_, _, cx| cx.notify()),
            checklist,
            settings: settings_page,
            covered: false,
            under_something: false,
            player,
            _asked_in_the_player: asked_in_the_player,
            viewer,
            _asked_in_the_viewer: asked_in_the_viewer,
            share,
            _share_closed: share_closed,
            _confirmation_changed: cx.observe(&confirmation, |_, _, cx| cx.notify()),
            confirmation,
            editor,
            _editor_closed: editor_closed,
            picture_editor,
            _picture_editor_closed: picture_editor_closed,
            phone,
            _phone_closed: phone_closed,
            post_line: cx.new(|cx| PostLine::new(line::MAIN, cx)),
        })
    }

    /// Brings the page of settings at `place` in the sidebar forward.
    fn show(&mut self, place: usize, cx: &mut Context<Self>) {
        self.shown = Some(place);
        self.last_shown = place;
        if let Some(part) = self.pages[place].part {
            self.settings
                .update(cx, |settings, cx| settings.opened(part, cx));
        }
        cx.notify();
    }

    /// Brings the page of settings called `name` forward.
    fn show_page(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(place) = self.pages.iter().position(|page| page.name == name) {
            self.show(place, cx);
        }
    }

    fn show_library(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        self.library.update(cx, LibraryPage::opened);
        cx.notify();
    }

    /// Shows one game's items in the library, or every game's.
    fn show_game(&mut self, game: Option<String>, cx: &mut Context<Self>) {
        self.library
            .update(cx, |library, cx| library.show_group(game, cx));
        cx.notify();
    }

    /// The bar on top of the window, which moves it and holds its buttons.
    fn title_bar(&self) -> impl IntoElement + use<> {
        TitleBar::new().child(
            h_flex()
                .gap_2()
                .child(ui::mark(px(14.)))
                .child(div().text_xs().font_semibold().child(TITLE)),
        )
    }

    /// The sidebar over the library: all games, then each game.
    fn library_entries(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let (shown, total) = (library.group(), library.count());
        let all = entry(
            page_id(library::PAGE),
            library::PAGE.into(),
            Some(IconName::LayoutGrid),
            shown.is_none(),
            (total > 0).then_some(total),
            cx,
        )
        .on_click(cx.listener(|window, _: &ClickEvent, _, cx| {
            window.show_game(None, cx);
            window.show_library(cx);
        }));
        let games = library.groups().into_iter().map(|(game, count)| {
            let chosen = shown.as_ref() == Some(&game);
            entry(
                library::game_id(&game),
                game.clone().into(),
                Some(IconName::Gamepad2),
                chosen,
                Some(count),
                cx,
            )
            .on_click(cx.listener(move |window, _: &ClickEvent, _, cx| {
                window.show_game(Some(game.clone()), cx);
            }))
        });
        let games: Vec<_> = games.collect();
        v_flex()
            .gap_0p5()
            .child(all)
            .when(!games.is_empty(), |list| list.child(heading("Games", cx)))
            .children(games)
    }

    /// The sidebar in the settings: back to the library, then each page.
    fn settings_entries(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pages = self.pages.iter().enumerate().map(|(place, page)| {
            entry(
                page_id(page.name),
                page.name.into(),
                Some(page.icon),
                self.shown == Some(place),
                None,
                cx,
            )
            .on_click(cx.listener(move |window, _: &ClickEvent, _, cx| window.show(place, cx)))
        });
        v_flex()
            .gap_0p5()
            .child(
                entry(
                    page_id(library::PAGE),
                    library::PAGE.into(),
                    Some(IconName::ArrowLeft),
                    false,
                    None,
                    cx,
                )
                .on_click(cx.listener(|window, _: &ClickEvent, _, cx| window.show_library(cx))),
            )
            .child(heading("Settings", cx))
            .children(pages)
    }

    fn sidebar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entries = match self.shown {
            None => self.library_entries(cx).into_any_element(),
            Some(_) => self.settings_entries(cx).into_any_element(),
        };
        v_flex()
            .id(PAGES)
            .test_support()
            .flex_shrink_0()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .bg(cx.theme().sidebar)
            // Leaving a page takes the keyboard from it: a shortcut's box
            // would wait for keys out of sight.
            .on_mouse_down(MouseButton::Left, |_, window, cx| window.blur(cx))
            .child(
                div()
                    .id("sidebar-entries")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .pt_2()
                    .pb_3()
                    .child(entries),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .px_3()
                    .pb_3()
                    .child(self.recorder.clone())
                    .when(self.shown.is_none(), |foot| {
                        foot.child(
                            entry(
                                OPEN_SETTINGS.into(),
                                "Settings".into(),
                                Some(IconName::Settings),
                                false,
                                None,
                                cx,
                            )
                            .on_click(cx.listener(
                                |window, _: &ClickEvent, _, cx| {
                                    window.show(window.last_shown, cx);
                                },
                            )),
                        )
                    }),
            )
    }

    /// What the user should know or do before recording works as it
    /// should, over every page: the notice, and what is left to set up.
    fn banners(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let notice = self.notice.read(cx).as_ref().map(|notice| {
            let tone = match notice {
                Notice::RecorderDown { .. }
                | Notice::BlackPicture
                | Notice::EncoderFailed { .. } => Tone::Problem,
                Notice::OtherRecorder { .. } | Notice::InstantReplayInMemory => Tone::Note,
                _ => Tone::Warning,
            };
            Banner::new(tone, Label::new(notice.text()).id(NOTICE))
        });
        // The help page lists the checks itself.
        let in_help = self
            .shown
            .is_some_and(|place| self.pages[place].name == setup::PAGE);
        let needed = self.checklist.read(cx).as_ref().filter(|_| !in_help);
        let needed = needed.and_then(|checks| {
            let mut left = checks.iter().filter(|check| check.needs_you);
            let first = left.next()?.title.clone();
            Some(match left.count() {
                0 => first,
                more => format!("{first}, and {more} more to finish"),
            })
        });
        let setup = needed.map(|needed| {
            Banner::new(Tone::Warning, Label::new(needed).id(SETUP_NEEDED)).action(
                Button::new(FINISH_SETUP)
                    .label("Finish setup")
                    .small()
                    .warning()
                    .on_click(cx.listener(|window, _, _, cx| window.show_page(setup::PAGE, cx))),
            )
        });
        (notice.is_some() || setup.is_some()).then(|| {
            v_flex()
                .flex_shrink_0()
                .gap_2()
                .px_6()
                .pt_4()
                .children(setup)
                .children(notice)
        })
    }

    /// Whether something over the whole window hides the pages.
    fn pages_are_covered(&self, cx: &App) -> bool {
        self.player.read(cx).playing().is_some()
            || self.viewer.read(cx).showing().is_some()
            || self.editor.read(cx).is_open()
            || self.picture_editor.read(cx).is_open()
    }

    /// Whether the view in front is the player or the viewer, whose top bar
    /// is then the window's title bar. What opens over them has none and
    /// leaves theirs out of reach, which both are told here, because they
    /// then draw none.
    fn view_in_front_has_the_title_bar(&self, cx: &mut Context<Self>) -> bool {
        let over_both = self.editor.read(cx).is_open()
            || self.picture_editor.read(cx).is_open()
            || self.share.read(cx).is_open()
            || self.phone.read(cx).is_open();
        let viewer = self.viewer.read(cx).showing().is_some();
        self.player
            .update(cx, |player, _| player.set_covered(viewer || over_both));
        self.viewer
            .update(cx, |viewer, _| viewer.set_covered(over_both));
        (viewer || self.player.read(cx).playing().is_some()) && !over_both
    }

    /// Carries over from the pages to what is over them, and back. Whatever
    /// closed the last thing over them, the pages have the keyboard again.
    /// They never fill the screen: they have no way out of it.
    fn cover_or_uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let covered = self.pages_are_covered(cx);
        let under_something =
            covered || self.share.read(cx).is_open() || self.phone.read(cx).is_open();
        if std::mem::replace(&mut self.under_something, under_something) && !under_something {
            // Before the page is drawn, which takes the keyboard when
            // nothing has it.
            window.blur(cx);
        }
        if covered == std::mem::replace(&mut self.covered, covered) {
            return covered;
        }
        if covered {
            // The cards are not drawn under it, so they do not hear that
            // the pointer has left them. Not during this draw, where the
            // window cannot give back a hover preview's picture.
            let library = self.library.clone();
            cx.defer(move |cx| library.update(cx, LibraryPage::covered));
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        covered
    }

    /// What became of the last save of a clip, for a few seconds, `top`
    /// under where the pages start.
    fn confirmation(&self, top: Pixels, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let said = self.confirmation.read(cx).said.clone()?;
        let tone = if said.saved {
            Tone::Good
        } else {
            Tone::Warning
        };
        Some(
            div()
                .absolute()
                .top(top)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    ui::floating(cx)
                        .max_w(px(520.))
                        .child(Icon::new(tone.icon()).small().text_color(tone.colour(cx)))
                        .child(
                            Label::new(said.text)
                                .id(instant_replay::CONFIRMATION)
                                .text_sm(),
                        ),
                ),
        )
    }
}

/// One entry of the sidebar.
fn entry(
    id: ElementId,
    name: SharedString,
    icon: Option<IconName>,
    chosen: bool,
    count: Option<usize>,
    cx: &App,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    let theme = cx.theme();
    let (muted, bright) = (theme.muted_foreground, theme.foreground);
    let ground = theme.accent;
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Link)
        .aria_label(name.clone())
        .aria_selected(chosen)
        .w_full()
        .h_8()
        .flex_shrink_0()
        .gap_2p5()
        .px_2p5()
        .rounded_lg()
        .text_sm()
        .text_color(if chosen { bright } else { muted })
        .when(chosen, |entry| entry.bg(ground).font_medium())
        .when(!chosen, |entry| {
            entry.hover(|entry| entry.bg(ground.opacity(0.5)).text_color(bright))
        })
        .children(icon.map(|icon| Icon::new(icon).size_4()))
        .child(div().flex_1().min_w_0().truncate().child(name))
        .children(count.map(|count| {
            div()
                .text_xs()
                .text_color(muted.opacity(0.8))
                .child(count.to_string())
        }))
}

/// A heading between the sidebar's entries.
fn heading(text: &'static str, cx: &App) -> impl IntoElement {
    div()
        .px_2p5()
        .pt_4()
        .pb_1()
        .text_xs()
        .font_medium()
        .text_color(cx.theme().muted_foreground.opacity(0.8))
        .child(text)
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covered = self.cover_or_uncover(window, cx);
        let page = match self.shown {
            None => self.library.clone().into(),
            Some(place) => self.pages[place].view.clone(),
        };
        let theme = cx.theme();
        let content = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .rounded_tl_xl()
            .border_t_1()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.background)
            .children(self.banners(cx))
            .child(div().flex_1().min_h_0().w_full().child(page))
            // Under the page, the line that follows a post (#53).
            .child(self.post_line.clone());
        let pages = h_flex()
            .size_full()
            .items_start()
            .child(self.sidebar(cx))
            .child(content);
        // What covers the pages whole is drawn at every picture of a video:
        // the cards under it are not drawn with it.
        let pages = (!covered).then_some(pages);
        // There is none in full screen, and one is enough where the view in
        // front brings its own.
        let has_its_own = self.view_in_front_has_the_title_bar(cx);
        let title_bar = (!has_its_own && !window.is_fullscreen()).then(|| {
            // Over the player, a press on it is not a click on the picture.
            div().occlude().child(self.title_bar())
        });
        // Clear of the top bar of what it is shown over, and of what the
        // player says under it.
        let confirmation = self.confirmation(
            match has_its_own {
                true => ui::HEADER_HEIGHT + px(44.),
                false => px(16.),
            },
            cx,
        );
        v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
            // These two have all of the window, and the title bar is drawn
            // over them when something else is open over them.
            .child(self.player.clone())
            .child(self.viewer.clone())
            .children(title_bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .children(pages)
                    // The editor (#61) is over the player and under the
                    // share panel.
                    .child(self.editor.clone())
                    // A screenshot's editor (#72), over the viewer.
                    .child(self.picture_editor.clone())
                    .child(self.share.clone())
                    .child(self.phone.clone())
                    .children(confirmation),
            )
    }
}

/// How a test reaches a page: by clicks in the sidebar.
#[cfg(test)]
pub(crate) mod testing {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, Window};

    use std::time::Duration;

    use super::{OPEN_SETTINGS, page_id};

    /// How long a test waits for work done on threads in real time (a
    /// decode, an export, a copy, a post) before it fails. Only a failing
    /// test waits this long; it is wide because Windows CI draws in
    /// software, and a 1080×1920 export there takes tens of seconds.
    pub(crate) const REAL_WORK_WITHIN: Duration = Duration::from_secs(120);

    /// Clicks the sidebar's entry named `page`, going into the settings
    /// for it if it is there, and draws the window.
    pub(crate) fn open_page(page: &str, window: &mut Window, cx: &mut App) {
        window.render_frame(cx);
        if window.try_find(page_id(page)).is_none() {
            window.click(OPEN_SETTINGS, cx);
            window.render_frame(cx);
        }
        let entry = window.find(page_id(page));
        assert!(entry.visible(), "{page} is not in view in the sidebar");
        window.click(page_id(page), cx);
        window.render_frame(cx);
    }
}
