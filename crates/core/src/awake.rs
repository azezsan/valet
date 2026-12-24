//! Keeping the PC awake while the app has a reason to, with nobody touching
//! it (`docs/apis/windows-power.md`). Windows does not count a busy disk or
//! processor, or a picture that moves, as the PC being used.
//!
//! - [`while_working`] is for work the user waits for: an export, a copy, an
//!   upload, a download. The PC does not go to sleep before it is done; the
//!   screen may go off.
//! - [`Watching`] is for a video being watched: the screen stays on.
//!
//! A recording has its own rule ([`crate::built_in::Pc::keep_awake`]).

use std::cell::Cell;
use std::marker::PhantomData;
use std::time::{Duration, Instant};

use crate::platform;

/// How often the screen is asked to stay on while a video plays. The
/// shortest time Windows can be set to turn it off after is a minute.
const WATCHED_EVERY: Duration = Duration::from_secs(30);

thread_local! {
    /// How many pieces of work this thread does that the PC is to stay awake
    /// for: work can be a part of other work.
    static WORKING: Cell<u32> = const { Cell::new(0) };
}

/// Keeps the PC from going to sleep until it is dropped.
#[must_use = "the PC may go to sleep again once this is dropped"]
pub struct Working {
    /// Windows holds the wish for the thread that made it, so it may not be
    /// taken back on another one.
    _this_thread: PhantomData<*const ()>,
}

/// Keeps the PC from going to sleep while this thread works, for as long as
/// what it answers is held.
pub fn while_working() -> Working {
    if WORKING.replace(WORKING.get() + 1) == 0 {
        platform::keep_working(true);
    }
    Working {
        _this_thread: PhantomData,
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        let left = WORKING.get() - 1;
        WORKING.set(left);
        if left == 0 {
            platform::keep_working(false);
        }
    }
}

/// Keeps the screen on while a video is watched. The wish runs out by
/// itself, so a video that is closed, or that nobody sees because the window
/// is hidden, never leaves the screen on.
#[derive(Default)]
pub struct Watching {
    asked_at: Option<Instant>,
}

impl Watching {
    /// To be called whenever the video's picture is drawn.
    pub fn drawn(&mut self, playing: bool) {
        if self.is_due(playing, Instant::now()) {
            platform::screen_is_watched();
        }
    }

    fn is_due(&mut self, playing: bool, now: Instant) -> bool {
        let due = playing
            && self
                .asked_at
                .is_none_or(|at| now.saturating_duration_since(at) >= WATCHED_EVERY);
        if due {
            self.asked_at = Some(now);
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pc_may_sleep_again_once_all_of_the_work_is_done() {
        let export = while_working();
        let part_of_it = while_working();
        assert_eq!(WORKING.get(), 2);
        drop(part_of_it);
        assert_eq!(WORKING.get(), 1);
        drop(export);
        assert_eq!(WORKING.get(), 0);
    }

    #[test]
    fn work_that_fails_does_not_keep_the_pc_awake() {
        let fails = || -> Result<(), String> {
            let _awake = while_working();
            Err("the disk is full".into())
        };
        assert!(fails().is_err());
        assert_eq!(WORKING.get(), 0);
    }

    #[test]
    fn the_screen_stays_on_for_as_long_as_a_video_plays() {
        let mut watching = Watching::default();
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);

        assert!(!watching.is_due(false, start), "it is paused");
        assert!(watching.is_due(true, start), "it plays");
        // Every picture is drawn, and Windows is not asked for each.
        assert!(!watching.is_due(true, after(1)));
        assert!(!watching.is_due(true, after(29)));
        assert!(watching.is_due(true, after(30)));
        // Paused: the screen may go off.
        assert!(!watching.is_due(false, after(70)));
        assert!(watching.is_due(true, after(90)));
    }
}
