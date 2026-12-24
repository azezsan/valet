//! The picture viewer: one screenshot over the whole window but its title bar,
//! the way the player shows a video.
//!
//! The window holds one [`PictureView`] and draws it above its pages. It
//! shows nothing until a picture is asked for with [`show`], and nothing
//! again once it is closed.
//!
//! - The library's thumbnail of the picture is shown at once, and the
//!   picture itself takes its place when it has been read: a large
//!   screenshot takes a moment to decode.
//! - Copy puts the picture on the clipboard both as a picture and as its
//!   file. On Windows that is `recorder_core::platform::copy_picture`,
//!   because GPUI's clipboard carries no file there; elsewhere GPUI's
//!   clipboard takes both.
//! - What is asked about the item (the one before or after, keep, show in
//!   folder, recycle) leaves as a [`PlayerEvent`], as it does from the
//!   player; the window hands it to the library page. The keys are the
//!   core's (`recorder_core::pictures::viewer_key_request`).
//!
//! In full screen the picture has all of the screen, with only the arrows
//! and the way out lying on it.
//!
//! There is no zoom.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, ClickEvent, ClipboardEntry, ClipboardItem, Context, Entity, EventEmitter,
    ExternalPaths, FocusHandle, Global, Image, ImageFormat, KeyDownEvent, ObjectFit, RenderImage,
    Subscription, Window, div, img, px,
};
use recorder_core::library::size_text;
use recorder_core::pictures::{ViewerRequest, viewer_key_request};
use recorder_core::platform;

use crate::player::{ItemRequest, PlayerEvent, made_text};
use crate::ui;

/// Element ids of what the viewer shows.
pub const VIEWER: &str = "viewer";
pub const BACK: &str = "viewer-back";
pub const TITLE: &str = "viewer-title";
/// When the picture was made, its size as a file, and its size in pixels.
pub const DETAILS: &str = "viewer-details";
/// The star. Its name says what a press does: `Keep` or `Stop keeping`.
pub const KEEP: &str = "viewer-keep";
pub const COPY: &str = "viewer-copy";
pub const SHOW_IN_FOLDER: &str = "viewer-show-in-folder";
pub const RECYCLE: &str = "viewer-recycle";
/// Opens the picture in the picture editor (#72).
pub const EDIT: &str = "viewer-edit";
pub const PREVIOUS: &str = "viewer-previous";
pub const NEXT: &str = "viewer-next";
/// The library's thumbnail, on show until the picture itself is read.
pub const THUMBNAIL: &str = "viewer-thumbnail";
/// The area the picture is drawn in: a double click fills the screen.
pub const SCREEN: &str = "viewer-screen";
pub const FULL_SCREEN: &str = "viewer-full-screen";
/// On the picture in full screen, where there is no top bar.
pub const LEAVE_FULL_SCREEN: &str = "viewer-leave-full-screen";
/// The picture itself.
pub const PICTURE: &str = "viewer-picture";
/// What the viewer says for a moment: that the picture was copied, or why
/// it was not.
pub const SAID: &str = "viewer-said";
/// Why the picture cannot be shown.
pub const ERROR: &str = "viewer-error";

/// How long the viewer says something for.
const SAID_FOR: Duration = Duration::from_secs(4);

/// A picture to show and what the viewer says about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    pub title: String,
    /// When it was made.
    pub made: SystemTime,
    /// The file's size in bytes.
    pub size: u64,
    /// Whether the item is marked kept: the star's state.
    pub kept: bool,
    /// The library's cached thumbnail of it, shown first. The file need
    /// not be there.
    pub thumbnail: Option<PathBuf>,
}

/// What another part of the app asked of the viewer. It waits here until
/// a window's viewer exists to take it.
#[derive(Default)]
pub struct Asked(Vec<Ask>);

enum Ask {
    Show(Picture),
    Close,
    MakeWay,
    /// The item of this file was marked kept, or the mark was taken off.
    Kept(PathBuf, bool),
}

struct AskedGlobal(Entity<Asked>);

impl Global for AskedGlobal {}

fn asked(cx: &mut App) -> Entity<Asked> {
    if let Some(global) = cx.try_global::<AskedGlobal>() {
        return global.0.clone();
    }
    let asked = cx.new(|_| Asked::default());
    cx.set_global(AskedGlobal(asked.clone()));
    asked
}

fn ask(ask: Ask, cx: &mut App) {
    asked(cx).update(cx, |asked, cx| {
        asked.0.push(ask);
        cx.notify();
    });
}

/// Shows `picture` in the viewer, now or when the window next opens.
pub fn show(picture: Picture, cx: &mut App) {
    ask(Ask::Show(picture), cx);
}

/// Closes the viewer for the video that takes its place: full screen
/// stays as it is.
pub fn make_way(cx: &mut App) {
    ask(Ask::MakeWay, cx);
}

/// Closes the viewer, if a picture is open in it.
pub fn close(cx: &mut App) {
    ask(Ask::Close, cx);
}

/// Tells the viewer that the item of `file` is now kept, or no longer:
/// its star follows if that is the picture it shows.
pub fn set_kept(file: &Path, kept: bool, cx: &mut App) {
    ask(Ask::Kept(file.to_path_buf(), kept), cx);
}

pub struct PictureView {
    focus: FocusHandle,
    open: Option<Open>,
    /// The viewer was just opened and has not taken the keyboard yet.
    wants_focus: bool,
    /// Counts the pictures opened, so that what was read or said for an
    /// earlier one is not taken for this one's.
    opened: u64,
    /// The viewer was closed without a window at hand: the next draw
    /// leaves full screen.
    leave_full_screen: bool,
    _subscriptions: [Subscription; 2],
}

/// The picture in the viewer.
struct Open {
    picture: Picture,
    /// The library's thumbnail, until `full` is there.
    small: Option<Arc<RenderImage>>,
    full: Option<Arc<RenderImage>>,
    /// Why the picture itself could not be read.
    error: Option<String>,
    said: Option<String>,
    /// Counts what was said, so that only the last one's timer clears it.
    says: u64,
}

impl Open {
    /// Gives back the pictures GPUI holds.
    fn give_back(self, cx: &mut App) {
        for picture in [self.small, self.full].into_iter().flatten() {
            cx.drop_image(picture, None);
        }
    }

    /// The line under the title.
    fn details(&self) -> String {
        let mut details = vec![made_text(self.picture.made), size_text(self.picture.size)];
        if let Some(full) = &self.full {
            let size = full.size(0);
            details.push(format!("{}×{}", size.width.0, size.height.0));
        }
        details.join(" · ")
    }
}

impl EventEmitter<PlayerEvent> for PictureView {}

impl PictureView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let asked = asked(cx);
        let subscriptions = [
            cx.observe(&asked, |this, asked, cx| this.take_asked(&asked, cx)),
            cx.on_release(|this, cx| {
                if let Some(open) = this.open.take() {
                    open.give_back(cx);
                }
            }),
        ];
        let mut view = Self {
            focus: cx.focus_handle(),
            open: None,
            wants_focus: false,
            opened: 0,
            leave_full_screen: false,
            _subscriptions: subscriptions,
        };
        view.take_asked(&asked, cx);
        view
    }

    /// The file of the picture in the viewer, if one is open.
    pub fn showing(&self) -> Option<&Path> {
        self.open.as_ref().map(|open| open.picture.path.as_path())
    }

    fn take_asked(&mut self, asked: &Entity<Asked>, cx: &mut Context<Self>) {
        for ask in asked.update(cx, |asked, _| std::mem::take(&mut asked.0)) {
            match ask {
                Ask::Show(picture) => self.open(picture, cx),
                Ask::Close => {
                    self.leave_full_screen = self.open.is_some();
                    self.shut(cx);
                }
                Ask::MakeWay => self.shut(cx),
                Ask::Kept(file, kept) => {
                    if let Some(open) = &mut self.open
                        && open.picture.path == file
                    {
                        open.picture.kept = kept;
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Shows `picture` in place of the current one: its thumbnail now, and
    /// the picture itself once it is read.
    fn open(&mut self, picture: Picture, cx: &mut Context<Self>) {
        self.shut(cx);
        self.opened += 1;
        let opened = self.opened;
        // A thumbnail is a few kilobytes: read here, so that the first
        // draw already has it.
        let small = picture
            .thumbnail
            .as_ref()
            .and_then(|file| image::open(file).ok())
            .map(render_image);
        let file = picture.path.clone();
        let reading = cx.background_spawn(async move {
            image::open(&file)
                .map(render_image)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|_| this.opened == opened) else {
                    // Closed or replaced meanwhile: nobody draws it.
                    return;
                };
                match read {
                    Ok(full) => {
                        open.full = Some(full);
                        if let Some(small) = open.small.take() {
                            cx.drop_image(small, None);
                        }
                    }
                    Err(e) => {
                        log::warn!("could not show {}: {e}", open.picture.path.display());
                        open.error = Some(format!("This picture can't be shown: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        self.open = Some(Open {
            picture,
            small,
            full: None,
            error: None,
            said: None,
            says: 0,
        });
        self.wants_focus = true;
        cx.notify();
    }

    /// What was over the viewer was left: the viewer has the keyboard
    /// again (#72).
    pub fn uncovered(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.wants_focus = true;
            cx.notify();
        }
    }

    /// Takes the picture away, if one is open, and gives back what it held.
    fn shut(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.open.take() {
            open.give_back(cx);
            cx.notify();
        }
    }

    /// Closes the viewer: the library is shown again, and has the
    /// keyboard.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shut(cx);
        window.blur(cx);
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    /// Carries out what a key or a button asked for.
    pub fn ask(&mut self, request: ViewerRequest, window: &mut Window, cx: &mut Context<Self>) {
        let about_the_item = match request {
            ViewerRequest::Previous => ItemRequest::Previous,
            ViewerRequest::Next => ItemRequest::Next,
            ViewerRequest::KeepOrNot => ItemRequest::KeepOrNot,
            ViewerRequest::ShowInFolder => ItemRequest::ShowInFolder,
            ViewerRequest::Recycle => ItemRequest::Recycle,
            ViewerRequest::Edit => ItemRequest::Edit,
            ViewerRequest::Copy => return self.copy(cx),
            ViewerRequest::FullScreenOrWindow => return window.toggle_fullscreen(),
            ViewerRequest::Leave if window.is_fullscreen() => return window.toggle_fullscreen(),
            ViewerRequest::Leave => return self.close(window, cx),
        };
        if let Some(path) = self.showing() {
            let path = path.to_path_buf();
            cx.emit(PlayerEvent {
                request: about_the_item,
                path,
                at: Duration::ZERO,
            });
        }
    }

    /// Says `what` over the picture for a moment.
    fn say(&mut self, what: String, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.said = Some(what);
        open.says += 1;
        let (says, opened) = (open.says, self.opened);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAID_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.open.as_mut().filter(|_| this.opened == opened)
                    && open.says == says
                {
                    open.said = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Puts the picture and its file on the clipboard.
    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.showing().map(Path::to_path_buf) else {
            return;
        };
        let opened = self.opened;
        let copying = cx.background_spawn({
            let file = file.clone();
            async move { copy(&file) }
        });
        cx.spawn(async move |this, cx| {
            let copied = copying.await;
            let _ = this.update(cx, |this, cx| {
                let said = match copied {
                    Ok(copied) => {
                        copied.finish(Some(file), cx);
                        "Copied".to_string()
                    }
                    Err(e) => {
                        log::warn!("could not copy {}: {e}", file.display());
                        format!("Couldn't copy the picture: {e}")
                    }
                };
                if this.opened == opened {
                    this.say(said, cx);
                }
            });
        })
        .detach();
    }

    fn key_pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt || modifiers.platform || modifiers.function {
            return;
        }
        if let Some(request) = viewer_key_request(&event.keystroke.key, modifiers.control) {
            // Before the control that has the keyboard sees the key.
            cx.stop_propagation();
            self.ask(request, window, cx);
        }
    }
}

/// What became of a copy.
pub(crate) enum Copied {
    /// The picture and its file are on the clipboard.
    Done,
    /// This system's clipboard is the window's to write: the picture as a
    /// PNG file's bytes.
    ForTheWindow(Vec<u8>),
}

impl Copied {
    /// Does the window's part of the copy, if it is left to do. `file` is
    /// the picture's, when it is in one.
    pub(crate) fn finish(self, file: Option<PathBuf>, cx: &mut App) {
        let Self::ForTheWindow(png) = self else {
            return;
        };
        // The picture first: an app that takes either pastes the picture.
        let picture = ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, png));
        let file = file.map(|file| {
            let paths = ExternalPaths(vec![file].into());
            ClipboardEntry::ExternalPaths(paths)
        });
        cx.write_to_clipboard(ClipboardItem {
            entries: std::iter::once(picture).chain(file).collect(),
        });
    }
}

/// Reads the picture in `file` and puts it on the clipboard with its file,
/// where the system's clipboard is reached from here.
fn copy(file: &Path) -> Result<Copied, String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let is_png = image::guess_format(&bytes).is_ok_and(|format| format == image::ImageFormat::Png);
    let png = if is_png {
        bytes
    } else {
        let mut png = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        png.into_inner()
    };
    let mut pixels = picture.into_rgba8();
    let (width, height) = pixels.dimensions();
    // Windows wants blue first.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    put_on_clipboard(Some(file), width, height, &pixels, png)
}

/// Puts a picture, `width * height` BGRA pixels and the same as a PNG
/// file's bytes, on the clipboard, with its file when it is in one.
pub(crate) fn put_on_clipboard(
    file: Option<&Path>,
    width: u32,
    height: u32,
    bgra: &[u8],
    png: Vec<u8>,
) -> Result<Copied, String> {
    if cfg!(test) {
        // A test never writes the PC's clipboard: it reads what was copied
        // from the test window's.
        return Ok(Copied::ForTheWindow(png));
    }
    match platform::copy_picture(file, width, height, bgra, &png) {
        Ok(()) => Ok(Copied::Done),
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => Ok(Copied::ForTheWindow(png)),
        Err(e) => Err(e.to_string()),
    }
}

/// Wraps a picture for GPUI, which draws BGRA bytes held in the `image`
/// crate's RGBA type.
fn render_image(picture: image::DynamicImage) -> Arc<RenderImage> {
    let mut picture = picture.into_rgba8();
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(picture)]))
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let leave_full_screen = std::mem::take(&mut self.leave_full_screen);
        let Some(open) = &self.open else {
            if leave_full_screen && window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            return div().into_any_element();
        };
        if std::mem::take(&mut self.wants_focus) {
            window.focus(&self.focus, cx);
        }
        let muted = cx.theme().muted_foreground;
        let ask = |request: ViewerRequest| {
            cx.listener(move |this, _: &ClickEvent, window, cx| this.ask(request, window, cx))
        };
        let (star, star_name) = if open.picture.kept {
            (
                Icon::new(IconName::Star).text_color(cx.theme().warning),
                "Stop keeping",
            )
        } else {
            (Icon::new(IconName::Star), "Keep")
        };
        // Laid out as the player's, so each button is where it was.
        let top_bar = h_flex()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .py_2()
            .items_center()
            .bg(cx.theme().title_bar)
            .child(
                Button::new(BACK)
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label("Back")
                    .on_click(ask(ViewerRequest::Leave)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .child(
                        Label::new(open.picture.title.clone())
                            .id(TITLE)
                            .text_sm()
                            .font_semibold()
                            .truncate(),
                    )
                    .child(
                        Label::new(open.details())
                            .id(DETAILS)
                            .text_xs()
                            .truncate()
                            .text_color(muted),
                    ),
            )
            .child(
                Button::new(KEEP)
                    .ghost()
                    .icon(star)
                    .tooltip(star_name)
                    .accessibility_label(star_name)
                    .on_click(ask(ViewerRequest::KeepOrNot)),
            )
            .child(
                Button::new(SHOW_IN_FOLDER)
                    .ghost()
                    .icon(IconName::FolderOpen)
                    .tooltip("Show in folder")
                    .accessibility_label("Show in folder")
                    .on_click(ask(ViewerRequest::ShowInFolder)),
            )
            .child(
                Button::new(RECYCLE)
                    .ghost()
                    .icon(IconName::Trash)
                    .tooltip("Move to Recycle Bin")
                    .accessibility_label("Move to Recycle Bin")
                    .on_click(ask(ViewerRequest::Recycle)),
            )
            .child(
                Button::new(FULL_SCREEN)
                    .ghost()
                    .icon(IconName::Maximize)
                    .tooltip("Full screen (F)")
                    .accessibility_label("Full screen")
                    .on_click(ask(ViewerRequest::FullScreenOrWindow)),
            )
            // The picture editor (#72).
            .child(
                Button::new(EDIT)
                    .icon(IconName::Pencil)
                    .label("Edit")
                    .on_click(ask(ViewerRequest::Edit)),
            )
            .child(
                Button::new(COPY)
                    .primary()
                    .icon(IconName::Copy)
                    .label("Copy")
                    .on_click(ask(ViewerRequest::Copy)),
            );

        let shown = match (&open.full, &open.small) {
            (Some(full), _) => Some((PICTURE, full.clone())),
            (None, Some(small)) => Some((THUMBNAIL, small.clone())),
            (None, None) => None,
        };
        let picture = shown.map(|(id, picture)| {
            img(picture)
                .id(id)
                .size_full()
                .object_fit(ObjectFit::Contain)
                // Lets a test see which picture is on show.
                .test_support()
        });
        let over_the_picture = |id: &'static str, text: String| {
            let message = ui::floating(cx);
            div()
                .absolute()
                .bottom_4()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(message.child(Label::new(text).id(id).text_sm()))
        };
        let said = open.said.clone().map(|said| over_the_picture(SAID, said));
        let error = open
            .error
            .clone()
            .filter(|_| open.said.is_none())
            .map(|error| over_the_picture(ERROR, error));
        let beside = |id: &'static str, icon: IconName, name: &'static str, request| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(
                    // On the picture, so dark and white whatever the
                    // theme says.
                    div()
                        .rounded_full()
                        .bg(gpui_kit::black().opacity(0.5))
                        .child(
                            Button::new(id)
                                .ghost()
                                .rounded(px(999.))
                                .icon(Icon::new(icon).text_color(gpui_kit::white()))
                                .tooltip(name)
                                .accessibility_label(name)
                                .on_click(ask(request)),
                        ),
                )
        };
        let screen = div()
            .id(SCREEN)
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(gpui_kit::black())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    this.ask(ViewerRequest::FullScreenOrWindow, window, cx);
                }
            }))
            .children(picture)
            .children(said)
            .children(error)
            .child(
                beside(
                    PREVIOUS,
                    IconName::ChevronLeft,
                    "Previous",
                    ViewerRequest::Previous,
                )
                .left_4(),
            )
            .child(beside(NEXT, IconName::ChevronRight, "Next", ViewerRequest::Next).right_4())
            .when(window.is_fullscreen(), |screen| {
                let leave = beside(
                    LEAVE_FULL_SCREEN,
                    IconName::Minimize,
                    "Leave full screen",
                    ViewerRequest::FullScreenOrWindow,
                );
                screen.child(leave.right_4().top_4().bottom_auto())
            });

        v_flex()
            .id(VIEWER)
            .test_support()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_pressed))
            .absolute()
            .inset_0()
            .bg(gpui_kit::black())
            // Nothing under the viewer is hovered, clicked or scrolled.
            .occlude()
            // The picture has all of the screen in full screen.
            .children((!window.is_fullscreen()).then_some(top_bar))
            .child(screen)
            .into_any_element()
    }
}
