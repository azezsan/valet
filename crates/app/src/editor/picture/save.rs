//! Save: the edited picture drawn at its own size by the same canvas as
//! the preview, written as a PNG beside the original under a name that
//! marks it as not whole, and given its name only once it is
//! (`recorder_core::edit::picture::{temporary, keep}`). The original is
//! never written to, and no file is ever replaced.

use std::fs;
use std::path::PathBuf;

use recorder_core::edit::picture::{self, PictureEdit};
use recorder_core::library::Kind;

use super::*;
use crate::viewer;

impl PictureEditor {
    /// Saves the picture as the edit makes it, off the main thread.
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let edit = open.history.edit().clone();
        let made = edit.clone();
        if open.saving || open.error.is_some() || !edit.changes_anything() {
            return;
        }
        let (Some(picture), Some(canvas)) = (open.picture.clone(), self.canvas.clone()) else {
            return;
        };
        open.saving = true;
        open.said = None;
        let opened = self.opened;
        let saving = cx.background_spawn(async move {
            let drawn = at_its_own_size(&canvas, &picture, &edit)?;
            write(&drawn, &edit)
        });
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(file) = &saved {
                    // Listed as a screenshot the app made.
                    this.files.index(|index| index.made(file, Kind::Screenshot));
                }
                let Some(open) = this.open.as_mut().filter(|_| this.opened == opened) else {
                    return;
                };
                open.saving = false;
                open.said = Some(match saved {
                    Ok(file) => {
                        open.saved = Some(made);
                        let name = file.file_name().unwrap_or_default().to_string_lossy();
                        Said::Saved(format!("Saved as {name}"))
                    }
                    Err(e) => {
                        log::warn!("could not save {}: {e}", open.path.display());
                        Said::Failed(format!("Couldn't save the picture: {e}"))
                    }
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl PictureEditor {
    /// Copy: puts the picture as the edit makes it on the clipboard,
    /// without saving it.
    pub(super) fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.copying || open.error.is_some() {
            return;
        }
        let (Some(picture), Some(canvas)) = (open.picture.clone(), self.canvas.clone()) else {
            return;
        };
        open.copying = true;
        open.said = None;
        let (edit, opened) = (open.history.edit().clone(), self.opened);
        let copying = cx.background_spawn(async move {
            let drawn = at_its_own_size(&canvas, &picture, &edit)?;
            let mut png = std::io::Cursor::new(Vec::new());
            encode(&drawn, &mut png)?;
            let (width, height) = (drawn.width, drawn.height);
            viewer::put_on_clipboard(None, width, height, &drawn.bgra, png.into_inner())
        });
        cx.spawn(async move |this, cx| {
            let copied = copying.await;
            let _ = this.update(cx, |this, cx| {
                let said = match copied {
                    Ok(copied) => {
                        copied.finish(None, cx);
                        Said::Saved("Copied".to_string())
                    }
                    Err(e) => {
                        log::warn!("could not copy an edited picture: {e}");
                        Said::Failed(format!("Couldn't copy the picture: {e}"))
                    }
                };
                if let Some(open) = this.open.as_mut().filter(|_| this.opened == opened) {
                    open.copying = false;
                    open.said = Some(said);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

/// `picture` as `edit` makes it, as large as it is saved.
fn at_its_own_size(
    canvas: &Mutex<PictureCanvas>,
    picture: &Picture,
    edit: &PictureEdit,
) -> Result<Picture, String> {
    let (width, height) = edit.size();
    let mut canvas = canvas.lock().unwrap_or_else(PoisonError::into_inner);
    canvas
        .draw(picture, edit, Size::new(width, height))
        .map_err(|e| e.to_string())
}

/// Writes the frame `drawn` for `edit` beside its source. Returns where
/// it is.
fn write(drawn: &Picture, edit: &PictureEdit) -> Result<PathBuf, String> {
    let temporary = picture::temporary(&edit.source);
    let written = fs::File::create(&temporary)
        .map_err(|e| e.to_string())
        .and_then(|file| encode(drawn, &mut std::io::BufWriter::new(file)))
        .and_then(|()| picture::keep(&temporary, &edit.source).map_err(|e| e.to_string()));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Writes `drawn` to `file` as a PNG.
fn encode(drawn: &Picture, file: &mut (impl std::io::Write + std::io::Seek)) -> Result<(), String> {
    let mut rgba = drawn.bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let picture = image::RgbaImage::from_raw(drawn.width, drawn.height, rgba)
        .ok_or("the picture does not hold its own size")?;
    // Written as it is: no picture to save is half see-through.
    image::DynamicImage::ImageRgba8(picture)
        .into_rgb8()
        .write_to(file, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())
}
