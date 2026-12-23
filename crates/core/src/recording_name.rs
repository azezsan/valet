//! The name and place of a finished recording when the recordings folder
//! holds one folder per game:
//!
//! `<recordings folder>\<Game>\<Game> yyyy-MM-dd HH-mm-ss[ match <id>][ (n)].mp4`
//!
//! The time is when the match or play session started, on the user's clock
//! and always in the Gregorian calendar, so names sort by time in Explorer.
//! A recording of a match carries the word "match" and the match id. A
//! taken name gets " (2)", " (3)" and so on: a file is never replaced.
//!
//! [`file`] moves a recording there, [`stem`] is the name by itself, and
//! [`read`] takes a name apart again. `read` also knows the name today's app
//! gives, the match id alone (`81038409.mp4`), as a Deadlock match
//! recording.
//!
//! Today's app, whose recordings folder is the one folder ShadowPlay saves
//! in, names its files with `recorder::name_recording` instead.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use regex::Regex;
use same_file::is_same_file;

use crate::game::DEADLOCK;
use crate::recognise::clean_name;

/// How many recordings with one name are told apart by a number.
const MOST_PARTS: u32 = 99;
/// The folder and name of a game whose own name leaves nothing usable.
const UNNAMED_GAME: &str = "Game";
/// How often, and for how long, the name a file had is tried to be removed
/// while something has the file open. A recording's that is still there
/// after that is removed at the next start ([`remove_second_names`]).
const REMOVE_EVERY: Duration = Duration::from_millis(500);
const REMOVE_FOR: Duration = Duration::from_secs(10 * 60);
/// The word before a match id in a name.
const MATCH_WORD: &str = "match";

/// The name of a game's folder inside the recordings folder, which is also
/// how the game is written in its recordings' names.
pub fn game_folder(game: &str) -> String {
    let name = clean_name(game);
    if name.is_empty() {
        UNNAMED_GAME.to_string()
    } else {
        name
    }
}

/// A recording's file name without its extension. `started` is read on the
/// clock of `zone`.
pub fn stem(game: &str, started: SystemTime, zone: &TimeZone, match_id: Option<&str>) -> String {
    // A time before 1970 or past jiff's range cannot be a real start.
    let started = Timestamp::try_from(started).unwrap_or(Timestamp::UNIX_EPOCH);
    // jiff's civil time is Gregorian with ASCII digits whatever the
    // system's region, unlike the system's own date formatting.
    let when = zone.to_datetime(started).strftime("%Y-%m-%d %H-%M-%S");
    let mut name = format!("{} {when}", game_folder(game));
    // One word, so the name can be taken apart again.
    let id = match_id.map(|id| clean_name(id).replace(' ', "_"));
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        name.push_str(&format!(" {MATCH_WORD} {id}"));
    }
    name
}

/// Moves a finished recording into its game's folder, under its name. The
/// game's folder is made beside the recording, which the recorder wrote in
/// the recordings folder. Returns the new path, or `None` if the file stays
/// where it is: nothing is ever replaced or deleted to make room.
pub fn file(
    recording: &Path,
    game: &str,
    started: SystemTime,
    zone: &TimeZone,
    match_id: Option<&str>,
) -> Option<PathBuf> {
    let folder = recording.parent()?.join(game_folder(game));
    if let Err(e) = fs::create_dir_all(&folder) {
        log::warn!("could not make the folder {folder:?}: {e}; leaving {recording:?} where it is");
        return None;
    }
    let stem = stem(game, started, zone, match_id);
    for part in 1..=MOST_PARTS {
        let mut name = match part {
            1 => stem.clone(),
            _ => format!("{stem} ({part})"),
        };
        if let Some(extension) = recording.extension() {
            name.push_str(&format!(".{}", extension.to_string_lossy()));
        }
        let target = folder.join(name);
        match move_without_replacing(recording, &target) {
            Ok(()) => return Some(target),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                log::warn!("could not move {recording:?} to {target:?}: {e}");
                return None;
            }
        }
    }
    log::warn!("{MOST_PARTS} recordings are named {stem:?}; leaving {recording:?} where it is");
    None
}

/// Renames `from` to `to`, failing with `AlreadyExists` when something is
/// at `to`. A plain rename would replace it, on Windows too.
pub(crate) fn move_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    // A hard link is refused by the file system itself when the name is
    // taken, so nothing can slip in between a check and the move.
    match fs::hard_link(from, to) {
        Ok(()) => {
            // The file is whole under its new name either way. Windows
            // refuses to remove a name while a program that does not allow
            // it has the file open, as FFmpeg does for a thumbnail.
            if let Err(e) = fs::remove_file(from) {
                log::info!("{from:?} could not be removed yet, trying again: {e}");
                remove_when_free(from.to_path_buf(), to.to_path_buf());
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        // A file system without hard links (exFAT, some network shares).
        Err(_) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
    }
}

/// Keeps trying, in the background, to remove `name` as a second name of the
/// file at `kept`.
fn remove_when_free(name: PathBuf, kept: PathBuf) {
    thread::spawn(move || {
        for _ in 0..REMOVE_FOR.as_millis() / REMOVE_EVERY.as_millis() {
            thread::sleep(REMOVE_EVERY);
            // Whatever became of either name meanwhile, only a second name
            // of a file that is still there is ever removed.
            match is_same_file(&name, &kept) {
                Ok(true) if fs::remove_file(&name).is_err() => {}
                Err(e) if e.kind() != io::ErrorKind::NotFound => {}
                _ => return,
            }
        }
        log::warn!("{name:?} stayed open, and is still a second name of {kept:?}");
    });
}

/// Removes the names recordings had before they were filed, where one
/// stayed: a recording listed twice, whose space deleting one of the two
/// does not give back. A recording that was never filed has no other name,
/// and is left alone.
pub fn remove_second_names(root: &Path) {
    static FIRST_NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^recording-\d+(-\d+)?\.").expect("the pattern is valid"));
    let (files, folders) = files_and_folders(root);
    let first_names: Vec<_> = files
        .into_iter()
        .filter(|file| {
            file.file_name()
                .is_some_and(|name| FIRST_NAME.is_match(&name.to_string_lossy()))
        })
        .collect();
    if first_names.is_empty() {
        return;
    }
    let filed: Vec<_> = folders
        .iter()
        .flat_map(|folder| files_and_folders(folder).0)
        .collect();
    for name in first_names {
        let Some(kept) = filed
            .iter()
            .find(|kept| is_same_file(kept, &name).unwrap_or(false))
        else {
            continue;
        };
        match fs::remove_file(&name) {
            Ok(()) => log::info!("removed {name:?}, a second name of {kept:?}"),
            Err(e) => log::warn!("could not remove {name:?}, a second name of {kept:?}: {e}"),
        }
    }
}

/// The files and the folders in `folder`. A link to either is neither: a
/// file reached through a link has no name of its own there, and removing
/// the one it does have would lose it.
fn files_and_folders(folder: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_file() => files.push(entry.path()),
            Ok(kind) if kind.is_dir() => folders.push(entry.path()),
            _ => {}
        }
    }
    (files, folders)
}

/// Where a screenshot taken at `taken` goes: in the game's folder inside
/// `root`, named as that game's recordings are, with `extension`. The
/// folder is made; the file is not. A taken name gets a number, and `None`
/// means the folder could not be made or every name is taken.
pub fn screenshot(
    root: &Path,
    game: &str,
    taken: SystemTime,
    zone: &TimeZone,
    extension: &str,
) -> Option<PathBuf> {
    let folder = root.join(game_folder(game));
    if let Err(e) = fs::create_dir_all(&folder) {
        log::warn!("could not make the folder {folder:?}: {e}");
        return None;
    }
    let stem = stem(game, taken, zone, None);
    (1..=MOST_PARTS)
        .map(|part| match part {
            1 => format!("{stem}.{extension}"),
            _ => format!("{stem} ({part}).{extension}"),
        })
        .map(|name| folder.join(name))
        .find(|file| fs::symlink_metadata(file).is_err())
}

/// What a recording's name says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The words before the time: the game, until the item is renamed.
    pub title: String,
    /// When the match or play session started, on the clock of whoever
    /// recorded it. `None` for a file named only with a match id.
    pub started: Option<DateTime>,
    pub match_id: Option<String>,
    /// 1, or the number in " (2)" for a later file with the same name.
    pub part: u32,
}

/// Takes the name of a recording apart: `stem` is the file name without
/// its extension. `None` for a name the app does not give a recording,
/// such as an export's (" (edited)") or another program's.
pub fn read(stem: &str) -> Option<Named> {
    static DATED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(.+?) (\d{4})-(\d{2})-(\d{2}) (\d{2})-(\d{2})-(\d{2})(?: match (\S+?))?(?: \((\d+)\))?$",
        )
        .unwrap()
    });
    static MATCH_ID_ONLY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(\d+)(?: \((\d+)\))?$").unwrap());

    let part = |found: Option<regex::Match>| found.map_or(Some(1), |n| n.as_str().parse().ok());
    if let Some(name) = MATCH_ID_ONLY.captures(stem) {
        return Some(Named {
            title: DEADLOCK.name.to_string(),
            started: None,
            match_id: Some(name[1].to_string()),
            part: part(name.get(2))?,
        });
    }
    let name = DATED.captures(stem)?;
    let number = |at: usize| name[at].parse::<i16>().ok();
    let started = DateTime::new(
        number(2)?,
        number(3)? as i8,
        number(4)? as i8,
        number(5)? as i8,
        number(6)? as i8,
        number(7)? as i8,
        0,
    )
    .ok()?;
    Some(Named {
        title: name[1].to_string(),
        started: Some(started),
        match_id: name.get(8).map(|id| id.as_str().to_string()),
        part: part(name.get(9))?,
    })
}

#[cfg(test)]
pub(crate) mod testing {
    use std::time::Duration;

    use super::*;

    /// Tuesday 8 December 2026, 19:03:00 UTC.
    pub fn eighth_of_december() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_756_580)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::datetime;

    use super::testing::eighth_of_december;
    use super::*;

    fn two_hours_east() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(2))
    }

    #[test]
    fn a_name_is_the_game_then_the_start_on_the_users_clock() {
        let at = eighth_of_december();
        assert_eq!(
            stem("Hollow Mole", at, &TimeZone::UTC, None),
            "Hollow Mole 2026-12-08 19-03-00"
        );
        assert_eq!(
            stem("Hollow Mole", at, &two_hours_east(), None),
            "Hollow Mole 2026-12-08 21-03-00"
        );
    }

    #[test]
    fn a_match_recording_carries_the_word_match_and_the_match_id() {
        assert_eq!(
            stem(
                "Deadlock",
                eighth_of_december(),
                &TimeZone::UTC,
                Some("81038409")
            ),
            "Deadlock 2026-12-08 19-03-00 match 81038409"
        );
    }

    #[test]
    fn a_game_name_is_made_safe_for_a_folder_and_a_file() {
        assert_eq!(game_folder("Hades: II?"), "Hades II");
        assert_eq!(game_folder("ホロウ"), "ホロウ");
        assert_eq!(game_folder("CON"), "CON_");
        assert_eq!(game_folder(" ?? "), "Game");
        assert_eq!(
            stem("a/b", eighth_of_december(), &TimeZone::UTC, Some(" 4:5 ")),
            "a b 2026-12-08 19-03-00 match 4_5"
        );
        assert_eq!(
            stem("Deadlock", eighth_of_december(), &TimeZone::UTC, Some("?")),
            "Deadlock 2026-12-08 19-03-00"
        );
    }

    fn recording(folder: &Path, content: &[u8]) -> PathBuf {
        let path = folder.join("recording-1796756580.mp4");
        fs::write(&path, content).unwrap();
        path
    }

    fn file_it(recording: &Path, match_id: Option<&str>) -> Option<PathBuf> {
        file(
            recording,
            "Deadlock",
            eighth_of_december(),
            &TimeZone::UTC,
            match_id,
        )
    }

    #[test]
    fn a_recording_moves_into_its_games_folder_under_its_name() {
        let root = tempfile::tempdir().unwrap();
        let raw = recording(root.path(), b"video");

        let filed = file_it(&raw, Some("81038409")).unwrap();

        assert_eq!(
            filed,
            root.path()
                .join("Deadlock")
                .join("Deadlock 2026-12-08 19-03-00 match 81038409.mp4")
        );
        assert_eq!(fs::read(&filed).unwrap(), b"video");
        assert!(!raw.exists());
    }

    #[test]
    fn a_taken_name_gets_a_number_and_nothing_is_replaced() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Deadlock");
        let first = file_it(&recording(root.path(), b"first"), None).unwrap();
        assert_eq!(first, folder.join("Deadlock 2026-12-08 19-03-00.mp4"));

        let second = file_it(&recording(root.path(), b"second"), None).unwrap();
        let third = file_it(&recording(root.path(), b"third"), None).unwrap();

        assert_eq!(second, folder.join("Deadlock 2026-12-08 19-03-00 (2).mp4"));
        assert_eq!(third, folder.join("Deadlock 2026-12-08 19-03-00 (3).mp4"));
        assert_eq!(fs::read(&first).unwrap(), b"first");
        assert_eq!(fs::read(&second).unwrap(), b"second");
        assert_eq!(fs::read(&third).unwrap(), b"third");
    }

    #[test]
    fn a_name_taken_by_a_folder_is_taken_too() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Deadlock");
        let taken = folder.join("Deadlock 2026-12-08 19-03-00.mp4");
        fs::create_dir_all(&taken).unwrap();

        let filed = file_it(&recording(root.path(), b"video"), None).unwrap();

        assert_eq!(filed, folder.join("Deadlock 2026-12-08 19-03-00 (2).mp4"));
        assert!(taken.is_dir());
    }

    #[test]
    fn a_recording_stays_where_it_is_when_its_games_folder_cannot_be_made() {
        let root = tempfile::tempdir().unwrap();
        // A file has the name the game's folder needs.
        fs::write(root.path().join("Deadlock"), b"not a folder").unwrap();
        let raw = recording(root.path(), b"video");

        assert_eq!(file_it(&raw, None), None);

        assert_eq!(fs::read(&raw).unwrap(), b"video");
        assert_eq!(
            fs::read(root.path().join("Deadlock")).unwrap(),
            b"not a folder"
        );
    }

    #[test]
    fn a_recording_stays_where_it_is_when_every_number_is_taken() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Deadlock");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("Deadlock 2026-12-08 19-03-00.mp4"), b"1").unwrap();
        for part in 2..=99 {
            let name = format!("Deadlock 2026-12-08 19-03-00 ({part}).mp4");
            fs::write(folder.join(name), b"n").unwrap();
        }
        let raw = recording(root.path(), b"video");

        assert_eq!(file_it(&raw, None), None);

        assert_eq!(fs::read(&raw).unwrap(), b"video");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 99);
    }

    #[test]
    fn a_recording_that_is_gone_files_nothing() {
        let root = tempfile::tempdir().unwrap();
        let gone = root.path().join("recording-1.mp4");

        assert_eq!(file_it(&gone, None), None);

        let folder = root.path().join("Deadlock");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
    }

    #[test]
    fn a_recording_open_while_it_is_named_loses_its_first_name_once_it_is_free() {
        let root = tempfile::tempdir().unwrap();
        let raw = recording(root.path(), b"video");
        fs::create_dir_all(root.path().join("Deadlock")).unwrap();
        let open = crate::platform::keep_name(&raw).unwrap();

        let filed = file_it(&raw, None).unwrap();

        assert!(raw.exists(), "nothing kept the name");
        assert_eq!(fs::read(&filed).unwrap(), b"video");
        drop(open);
        let since = std::time::Instant::now();
        while raw.exists() && since.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!raw.exists());
        assert_eq!(fs::read(&filed).unwrap(), b"video");
    }

    #[test]
    fn only_a_second_name_of_a_filed_recording_is_removed() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Deadlock");
        fs::create_dir_all(&folder).unwrap();
        let filed = folder.join("Deadlock 2026-12-08 19-03-00 match 81038409.mp4");
        fs::write(&filed, b"video").unwrap();
        let second = root.path().join("recording-1796756580.mp4");
        fs::hard_link(&filed, &second).unwrap();
        // Never filed, and as it happens the same video.
        let unfiled = root.path().join("recording-1796756581-1.mp4");
        fs::write(&unfiled, b"video").unwrap();
        // A second name the user gave.
        let users = root.path().join("the pentakill.mp4");
        fs::hard_link(&filed, &users).unwrap();

        remove_second_names(root.path());

        assert!(!second.exists());
        for kept in [&filed, &unfiled, &users] {
            assert_eq!(fs::read(kept).unwrap(), b"video", "{kept:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_recording_reached_through_a_link_keeps_its_only_name() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let only = recording(root.path(), b"video");
        let folder = root.path().join("Deadlock");
        fs::create_dir_all(&folder).unwrap();
        symlink(&only, folder.join("a link to it.mp4")).unwrap();
        symlink(root.path(), root.path().join("a link to the folder")).unwrap();

        remove_second_names(root.path());

        assert_eq!(fs::read(&only).unwrap(), b"video");
    }

    #[test]
    fn a_name_the_app_gave_is_taken_apart_again() {
        assert_eq!(
            read("Deadlock 2026-12-08 19-03-00 match 81038409 (2)"),
            Some(Named {
                title: "Deadlock".into(),
                started: Some(datetime(2026, 12, 8, 19, 3, 0, 0)),
                match_id: Some("81038409".into()),
                part: 2,
            })
        );
        assert_eq!(
            read("Hollow Mole 2026-12-08 19-03-00"),
            Some(Named {
                title: "Hollow Mole".into(),
                started: Some(datetime(2026, 12, 8, 19, 3, 0, 0)),
                match_id: None,
                part: 1,
            })
        );
    }

    #[test]
    fn a_name_that_is_only_a_match_id_is_a_deadlock_match_recording() {
        assert_eq!(
            read("81038409"),
            Some(Named {
                title: "Deadlock".into(),
                started: None,
                match_id: Some("81038409".into()),
                part: 1,
            })
        );
        assert_eq!(read("81038409 (3)").unwrap().part, 3);
        assert_eq!(read("81038409 (3)").unwrap().match_id.unwrap(), "81038409");
    }

    #[test]
    fn other_names_are_not_recordings_the_app_named() {
        for name in [
            "Deadlock 2026-12-08 19-03-00 (edited)",
            "Deadlock 2026-12-08 19-03-00 (0.05-0.20)",
            "2026-12-08 19-03-00",
            "Deadlock 2026-13-08 19-03-00",
            "Deadlock 2026.12.08 - 19.03.00.01",
            "recording-1796756580",
            "the pentakill",
            "match-81038409",
            "",
        ] {
            assert_eq!(read(name), None, "{name:?}");
        }
    }
}
