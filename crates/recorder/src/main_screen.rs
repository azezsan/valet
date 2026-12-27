//! Following the main screen while the recorder process runs. The process
//! starts with Windows, which may be before the monitor is up: Windows then
//! has a stand-in screen of 640×480, and the real one comes later under
//! another name, size or handle. These are the rules and nothing else: no
//! OBS, no Windows. `capture` looks at the screen about once a second and
//! right before a recording.
//!
//! - The screen capture is aimed again whenever the main screen is another
//!   one, recording or not.
//! - The scene takes the screen's size only while nothing is encoded: OBS
//!   refuses otherwise. Until then the whole screen is scaled into the size
//!   there is, never cut off.

pub use recorder_core::platform::MainDisplay;

/// The main screen the capture is aimed at.
#[derive(Debug)]
pub struct Follow {
    aimed: MainDisplay,
    /// Another screen that the last look found.
    candidate: Option<MainDisplay>,
}

impl Follow {
    pub fn new(aimed: MainDisplay) -> Self {
        Self {
            aimed,
            candidate: None,
        }
    }

    pub fn aimed(&self) -> &MainDisplay {
        &self.aimed
    }

    /// Takes in a regular look. True when the capture is to be aimed again:
    /// two looks in a row found the same other screen. One look may fall in
    /// the middle of a change. With no screen at all the old aim stays.
    pub fn look(&mut self, seen: Option<MainDisplay>) -> bool {
        let other = seen.filter(|seen| *seen != self.aimed);
        if other.is_some() && other == self.candidate {
            return self.look_now(other);
        }
        self.candidate = other;
        false
    }

    /// Takes in a look right before a recording, which cannot wait for a
    /// second one.
    pub fn look_now(&mut self, seen: Option<MainDisplay>) -> bool {
        self.candidate = None;
        match seen {
            Some(seen) if seen != self.aimed => {
                self.aimed = seen;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, handle: u64, width: u32, height: u32) -> MainDisplay {
        MainDisplay {
            name: name.into(),
            handle,
            width,
            height,
        }
    }

    fn stand_in() -> MainDisplay {
        screen(r"\\.\DISPLAY1", 65537, 640, 480)
    }

    fn monitor() -> MainDisplay {
        screen(r"\\.\DISPLAY2", 65539, 1920, 1080)
    }

    #[test]
    fn a_monitor_that_comes_after_the_start_is_followed_once_it_has_settled() {
        let mut follow = Follow::new(stand_in());

        assert!(!follow.look(Some(stand_in())));
        assert!(!follow.look(Some(monitor())), "it may still be changing");
        assert!(follow.look(Some(monitor())));
        assert_eq!(*follow.aimed(), monitor());
        assert!(!follow.look(Some(monitor())), "aimed once");
    }

    #[test]
    fn the_same_monitor_is_followed_through_a_new_size_name_or_handle() {
        let changes = [
            screen(&monitor().name, monitor().handle, 2560, 1440),
            screen(r"\\.\DISPLAY1", monitor().handle, 1920, 1080),
            screen(&monitor().name, 7, 1920, 1080),
        ];
        for changed in changes {
            let mut follow = Follow::new(monitor());
            follow.look(Some(changed.clone()));
            assert!(follow.look(Some(changed.clone())), "{changed:?}");
        }
    }

    #[test]
    fn a_change_that_goes_away_or_goes_on_is_not_followed() {
        let mut follow = Follow::new(monitor());

        assert!(!follow.look(Some(stand_in())));
        assert!(!follow.look(Some(monitor())));
        assert!(!follow.look(Some(stand_in())), "counted from the start");
        assert!(!follow.look(Some(screen("other", 1, 800, 600))));
        assert_eq!(*follow.aimed(), monitor());
    }

    #[test]
    fn before_a_recording_one_look_is_enough() {
        let mut follow = Follow::new(stand_in());

        assert!(follow.look_now(Some(monitor())));
        assert!(!follow.look_now(Some(monitor())));
    }

    #[test]
    fn no_screen_at_all_leaves_the_aim_as_it_is() {
        let mut follow = Follow::new(monitor());

        assert!(!follow.look(None));
        assert!(!follow.look(None));
        assert!(!follow.look_now(None));
        assert_eq!(*follow.aimed(), monitor());
    }
}
