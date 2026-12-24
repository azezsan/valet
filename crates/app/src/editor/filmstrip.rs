//! The pictures on the part cards: a few from along each video of the
//! edit, so that a person sees where in the video a part is.
//!
//! They are decoded small, on a background thread, one after the other,
//! and shown as they come. A card shows the ones of its own footage.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ObjectFit, RenderImage, div, img};
use recorder_core::edit::{Edit, Part};

use super::EditorView;
use crate::player::SmallPictures;

/// How many pictures are taken from along a video, and at most shown on
/// the whole row of cards.
const PICTURES: usize = 16;

#[derive(Default)]
pub(super) struct Filmstrip(Vec<Strip>);

struct Strip {
    video: PathBuf,
    /// How long the video runs, in seconds.
    length: f64,
    /// The pictures made so far, from the start of the video.
    pictures: Vec<Arc<RenderImage>>,
}

impl Strip {
    /// The picture nearest `at` seconds.
    fn at(&self, at: f64) -> Option<Arc<RenderImage>> {
        let place = (at / self.length.max(0.001) * PICTURES as f64) as usize;
        let last = self.pictures.len().checked_sub(1)?;
        self.pictures.get(place.min(last)).cloned()
    }
}

impl Filmstrip {
    /// Gives back the pictures GPUI holds.
    pub(super) fn close(self, cx: &mut App) {
        for picture in self.0.into_iter().flat_map(|strip| strip.pictures) {
            cx.drop_image(picture, None);
        }
    }

    /// The pictures of `part` side by side, filling its card. `share` is
    /// how much of the row the card takes.
    pub(super) fn of_part(
        &self,
        edit: &Edit,
        part: &Part,
        share: f64,
    ) -> Option<impl IntoElement + use<>> {
        let file = edit.file_of(part);
        let strip = self.0.iter().find(|strip| strip.video == file)?;
        let count = ((share * PICTURES as f64).round() as usize).clamp(1, PICTURES);
        let pictures = (0..count).filter_map(|place| {
            let mut through = (place as f64 + 0.5) / count as f64;
            if part.reversed {
                through = 1. - through;
            }
            let picture = strip.at(part.start + part.length() * through)?;
            Some(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(img(picture).size_full().object_fit(ObjectFit::Cover)),
            )
        });
        Some(
            h_flex()
                .absolute()
                .inset_0()
                .children(pictures.collect::<Vec<_>>()),
        )
    }
}

impl EditorView {
    /// Starts on the pictures of every video of the edit that has none.
    pub(super) fn follow_the_filmstrip(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|open| open.error.is_none()) else {
            return;
        };
        let edit = open.history.edit();
        let videos: Vec<PathBuf> = std::iter::once(&edit.source)
            .chain(&edit.joined)
            .filter(|video| open.filmstrip.0.iter().all(|strip| strip.video != **video))
            .cloned()
            .collect();
        for video in videos {
            open.filmstrip.0.push(Strip {
                video: video.clone(),
                length: 0.,
                pictures: Vec::new(),
            });
            make(video, self.opened, cx);
        }
    }
}

/// Makes the pictures of `video` for the edit that is the editor's
/// `opened`th.
fn make(video: PathBuf, opened: u64, cx: &mut Context<EditorView>) {
    cx.spawn(async move |editor, cx| {
        let reading = {
            let video = video.clone();
            cx.background_spawn(async move { super::read_length(&video) })
        };
        let Ok(length) = reading.await else {
            return;
        };
        let small = SmallPictures::default();
        for place in 0..PICTURES {
            let at = length.mul_f64((place as f64 + 0.5) / PICTURES as f64);
            let (small, file) = (small.clone(), video.clone());
            let picture = cx
                .background_spawn(async move { small.at(&file, at) })
                .await;
            let Some(picture) = picture else {
                return;
            };
            let kept = editor.update(cx, |editor, cx| {
                let kept = editor.opened == opened && editor.keep_picture(&video, length, picture);
                cx.notify();
                kept
            });
            // The editor was left, or is on another video.
            if !kept.unwrap_or(false) {
                return;
            }
        }
    })
    .detach();
}

impl EditorView {
    fn keep_picture(&mut self, video: &Path, length: Duration, picture: Arc<RenderImage>) -> bool {
        let strips = self.open.as_mut().map(|open| &mut open.filmstrip.0);
        let Some(strip) = strips.and_then(|all| all.iter_mut().find(|one| one.video == video))
        else {
            return false;
        };
        strip.length = length.as_secs_f64();
        strip.pictures.push(picture);
        true
    }
}
