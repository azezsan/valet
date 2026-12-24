//! The system's sound output.
//!
//! One output plays whichever player's feed it was last given. Its device
//! is let go of once nothing has played for [`UNUSED_FOR`], and opened again
//! when something does: Windows does not go to sleep by itself while a
//! program holds a sound device open, silent or not. `cpal` is used directly
//! rather than through a mixer, because the player needs to know exactly
//! which samples the device has taken: that is its clock.
//!
//! The clock must not stop with the device. A headset is unplugged, the
//! default device changes, Windows restarts its sound service, or there was
//! no device to begin with: a thread of the output's own then takes the
//! samples as fast as a device would, unheard, so that the video plays on,
//! and keeps asking for a device. It does the same for a device that is
//! open and asks for nothing. The device it gets is opened in the format
//! the first one had, which Windows and macOS convert to their own, so
//! whatever is playing need not know.
//!
//! The device itself is behind [`Open`], so that all but the last step is
//! tested without one.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::{Error, SoundFeed, SoundFormat};

/// What a player decodes sound into while there is no device to ask.
const WITHOUT_A_DEVICE: SoundFormat = SoundFormat {
    sample_rate: 48_000,
    channels: 2,
};
/// How often a lost device is asked for again.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// How often samples are taken in a device's place.
const TAKE_EVERY: Duration = Duration::from_millis(10);
/// A device that has asked for no samples for this long is lost, whether
/// it says so or not.
const SILENT_FOR: Duration = Duration::from_secs(3);
/// After this long samples are taken in its place, until it asks again. A
/// device that works asks every ten milliseconds or so.
const LATE_AFTER: Duration = Duration::from_millis(200);
/// How often a device that works is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How long nothing plays before the device is let go of. Long enough that
/// a video paused for a moment goes on at once.
const UNUSED_FOR: Duration = Duration::from_secs(30);
/// How often a paused video is asked whether it plays again, with no device
/// open.
const PLAYS_AGAIN_EVERY: Duration = Duration::from_millis(20);

/// The sound output. Dropping it closes the device.
pub struct SoundOut {
    format: SoundFormat,
    playing: Playing,
    news: Sender<News>,
    keeper: Option<JoinHandle<()>>,
}

/// The feed being heard, if any.
type Playing = Arc<Mutex<Option<SoundFeed>>>;

/// What the keeper's thread waits for.
enum News {
    /// The device opened as this one of them stopped working.
    Lost(u64, String),
    /// There is another feed to play, or none.
    Feed,
    /// Nobody wants sound any more.
    Closed,
}

/// Why an open device is let go of.
enum Left {
    /// It no longer works.
    Lost(String),
    /// Nothing played for a while.
    Unused,
    /// Nobody wants sound any more.
    Closed,
}

/// An open device: its format, and what keeps it open.
struct Opened {
    format: SoundFormat,
    _stream: Box<dyn Any>,
}

/// What an open device calls: `take` for the samples it wants next, with
/// how long it is until they are heard, and `lost` once it stops working.
struct Calls {
    take: Take,
    lost: Box<dyn FnMut(String) + Send>,
}

type Take = Box<dyn FnMut(&mut [f32], Duration) + Send>;

/// Opens a device, in the given format or in its own.
type Open = Box<dyn FnMut(Option<SoundFormat>, Calls) -> Result<Opened, Error> + Send>;

impl SoundOut {
    /// Opens the default output device in its own preferred format. Where
    /// there is none to open, what is played goes unheard until there is.
    pub fn open() -> Self {
        Self::over(Box::new(open_default), UNUSED_FOR)
    }

    fn over(open: Open, rest_after: Duration) -> Self {
        let playing = Playing::default();
        let (news, heard) = mpsc::channel();
        let (say, format) = mpsc::channel();
        let keeper = Keeper {
            open,
            playing: playing.clone(),
            news: news.clone(),
            devices: 0,
            taken: Arc::default(),
            rest_after,
            unused_since: None,
        };
        // The device is opened on the thread that keeps it: a stream may
        // not move between threads on every system.
        let keeper = std::thread::Builder::new()
            .name("sound output".into())
            .spawn(move || keeper.run(&heard, &say))
            .inspect_err(|e| log::warn!("could not start the sound output: {e}"))
            .ok();
        Self {
            format: format.recv().unwrap_or(WITHOUT_A_DEVICE),
            playing,
            news,
            keeper,
        }
    }

    /// The format a player must decode sound into for this output.
    pub fn format(&self) -> SoundFormat {
        self.format
    }

    /// Plays this feed from now on, in place of any other. `None` is
    /// silence.
    pub fn play(&self, feed: Option<SoundFeed>) {
        *self.playing.lock().unwrap_or_else(PoisonError::into_inner) = feed;
        let _ = self.news.send(News::Feed);
    }
}

impl Drop for SoundOut {
    fn drop(&mut self) {
        let _ = self.news.send(News::Closed);
        if let Some(keeper) = self.keeper.take() {
            let _ = keeper.join();
        }
    }
}

/// The thread that keeps a device open.
struct Keeper {
    open: Open,
    playing: Playing,
    news: Sender<News>,
    /// How many devices were opened: which of them a loss is of.
    devices: u64,
    /// How often the open device has asked for samples.
    taken: Arc<AtomicU64>,
    /// How long nothing plays before the device is let go of.
    rest_after: Duration,
    /// Since when nothing plays.
    unused_since: Option<Instant>,
}

impl Keeper {
    fn run(mut self, news: &Receiver<News>, say: &Sender<SoundFormat>) {
        let mut device = self
            .ask(None)
            .inspect_err(|e| log::warn!("{e}; playing unheard until there is one"))
            .ok();
        let format = device.as_ref().map_or(WITHOUT_A_DEVICE, |open| open.format);
        let _ = say.send(format);
        // Whether the last device played. One that did not is given no
        // time to begin: the next is likely to be the same.
        let mut played = true;
        loop {
            if self.is_unused() {
                drop(device.take());
                log::debug!("nothing plays: the sound output is closed until something does");
                if self.rest(news) {
                    return;
                }
                self.unused_since = None;
                device = self
                    .ask(Some(format))
                    .inspect_err(|e| log::warn!("{e}; playing unheard until there is one"))
                    .ok();
                played = true;
            }
            if let Some(open) = device.take() {
                let before = self.taken.load(Ordering::Relaxed);
                let why = match self.until_left(format, news, played) {
                    Left::Lost(why) => why,
                    Left::Unused => {
                        device = Some(open);
                        continue;
                    }
                    Left::Closed => return,
                };
                drop(open);
                let said_before = !played;
                played = self.taken.load(Ordering::Relaxed) != before;
                match said_before && !played {
                    true => log::debug!("the sound output still does not play ({why})"),
                    false => log::warn!("the sound output was lost ({why}); asking for it again"),
                }
                if played {
                    device = self
                        .ask(Some(format))
                        .inspect_err(|e| log::warn!("{e}; playing unheard until there is one"))
                        .ok();
                    continue;
                }
            }
            if self.stand_in(format, news) {
                return;
            }
            device = self
                .ask(Some(format))
                .inspect(|_| log::debug!("a sound output was opened again"))
                .inspect_err(|e| log::debug!("{e}"))
                .ok();
        }
    }

    fn ask(&mut self, format: Option<SoundFormat>) -> Result<Opened, Error> {
        self.devices += 1;
        let (device, news) = (self.devices, self.news.clone());
        let (playing, taken) = (self.playing.clone(), self.taken.clone());
        (self.open)(
            format,
            Calls {
                take: Box::new(move |out, latency| {
                    taken.fetch_add(1, Ordering::Relaxed);
                    take(&playing, out, latency);
                }),
                lost: Box::new(move |why| {
                    let _ = news.send(News::Lost(device, why));
                }),
            },
        )
    }

    /// Whether a video plays, and is to be heard.
    fn plays(&self) -> bool {
        let playing = self.playing.lock().unwrap_or_else(PoisonError::into_inner);
        playing.as_ref().is_some_and(SoundFeed::is_playing)
    }

    /// Whether nothing has played for long enough to let go of the device.
    fn is_unused(&mut self) -> bool {
        if self.plays() {
            self.unused_since = None;
            return false;
        }
        let since = self.unused_since.get_or_insert_with(Instant::now);
        since.elapsed() >= self.rest_after
    }

    /// Waits without a device until something plays. Returns whether nobody
    /// wants sound any more.
    fn rest(&self, news: &Receiver<News>) -> bool {
        while !self.plays() {
            let paused = {
                let playing = self.playing.lock().unwrap_or_else(PoisonError::into_inner);
                playing.is_some()
            };
            // A video that is paused does not say when it goes on; with
            // none there is nothing to do until one comes.
            let heard = match paused {
                true => news.recv_timeout(PLAYS_AGAIN_EVERY),
                false => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match heard {
                Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(News::Lost(..) | News::Feed) | Err(RecvTimeoutError::Timeout) => {}
            }
        }
        false
    }

    /// Waits while the open device works and is used, and takes the samples
    /// it does not ask for: at once if it is not `trusted` to begin, or else
    /// once it is late. Returns why it is to be let go of.
    fn until_left(&mut self, format: SoundFormat, news: &Receiver<News>, trusted: bool) -> Left {
        let mut taken = self.taken.load(Ordering::Relaxed);
        let mut asked_at = Instant::now();
        let mut late_after = match trusted {
            true => LATE_AFTER,
            false => Duration::ZERO,
        };
        let mut unheard: Option<Unheard> = None;
        loop {
            let wait = match unheard {
                Some(_) => TAKE_EVERY,
                None => LOOK_EVERY.min(late_after),
            };
            match news.recv_timeout(wait) {
                Ok(News::Lost(device, why)) if device == self.devices => return Left::Lost(why),
                // The device before this one, on its way out.
                Ok(News::Lost(..) | News::Feed) | Err(RecvTimeoutError::Timeout) => {}
                Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return Left::Closed,
            }
            if self.is_unused() {
                return Left::Unused;
            }
            let now = self.taken.load(Ordering::Relaxed);
            if now != taken {
                (taken, asked_at, late_after) = (now, Instant::now(), LATE_AFTER);
                unheard = None;
                continue;
            }
            let quiet = asked_at.elapsed();
            if quiet >= SILENT_FOR {
                return Left::Lost("it asks for no sound".into());
            }
            if quiet >= late_after {
                unheard
                    .get_or_insert_with(|| Unheard::new(format))
                    .take(&self.playing);
            }
        }
    }

    /// Takes the samples a device would, for as long as it is until the
    /// next time one is asked for. Returns whether nobody wants sound any
    /// more.
    fn stand_in(&self, format: SoundFormat, news: &Receiver<News>) -> bool {
        let mut unheard = Unheard::new(format);
        while unheard.started.elapsed() < ASK_EVERY {
            match news.recv_timeout(TAKE_EVERY) {
                Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(News::Lost(..) | News::Feed) | Err(RecvTimeoutError::Timeout) => {}
            }
            unheard.take(&self.playing);
        }
        false
    }
}

/// Samples taken in a device's place, as fast as a device would.
struct Unheard {
    format: SoundFormat,
    started: Instant,
    /// How many frames were taken since.
    taken: usize,
    samples: Vec<f32>,
}

impl Unheard {
    fn new(format: SoundFormat) -> Self {
        Self {
            format,
            started: Instant::now(),
            taken: 0,
            samples: Vec::new(),
        }
    }

    /// Takes what is due by now.
    fn take(&mut self, playing: &Playing) {
        let rate = f64::from(self.format.sample_rate);
        let due = (self.started.elapsed().as_secs_f64() * rate) as usize;
        let channels = usize::from(self.format.channels).max(1);
        self.samples.resize((due - self.taken) * channels, 0.0);
        take(playing, &mut self.samples, Duration::ZERO);
        self.taken = due;
    }
}

/// The next samples of what is playing, or silence.
fn take(playing: &Playing, out: &mut [f32], latency: Duration) {
    let feed = playing
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    match feed {
        Some(feed) => feed.fill(out, latency),
        None => out.fill(0.0),
    }
}

/// Opens the system's default output device.
fn open_default(format: Option<SoundFormat>, calls: Calls) -> Result<Opened, Error> {
    let failed = |e: cpal::Error| Error::new("could not open the sound output", e);
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| Error::new("could not open the sound output", "no device"))?;
    let mut config = device.default_output_config().map_err(failed)?.config();
    if let Some(format) = format {
        (config.sample_rate, config.channels) = (format.sample_rate, format.channels);
    }
    let format = SoundFormat {
        sample_rate: config.sample_rate,
        channels: config.channels,
    };
    let Calls { mut take, mut lost } = calls;
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let timestamp = info.timestamp();
                take(out, timestamp.playback.duration_since(timestamp.callback));
            },
            move |e| match e.kind() {
                // It plays on.
                cpal::ErrorKind::Xrun
                | cpal::ErrorKind::RealtimeDenied
                | cpal::ErrorKind::DeviceChanged => log::warn!("sound output: {e}"),
                _ => lost(e.to_string()),
            },
            None,
        )
        .map_err(failed)?;
    stream.play().map_err(failed)?;
    Ok(Opened {
        format,
        _stream: Box::new(stream),
    })
}

/// How long a sound played once may take before its output is closed
/// anyway.
const ONCE_WITHIN: Duration = Duration::from_secs(2);
/// How long the output stays open after the last sample was handed over,
/// for the device to play what it holds.
const DEVICE_HOLDS: Duration = Duration::from_millis(200);

/// Plays one short sound on the default output device, through an output
/// of its own, and returns when it has played. `sound` makes the samples
/// of one channel at the device's sample rate; every channel plays them.
pub(crate) fn play_once(sound: impl FnOnce(u32) -> Vec<f32>) -> Result<(), Error> {
    let failed = |e: cpal::Error| Error::new("could not open the sound output", e);
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| Error::new("could not open the sound output", "no device"))?;
    let supported = device.default_output_config().map_err(failed)?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return Err(Error::new(
            "could not open the sound output",
            format!("its format is {}", supported.sample_format()),
        ));
    }
    let config = supported.config();
    let channels = usize::from(config.channels).max(1);
    let samples = sound(config.sample_rate);
    let (done, played) = mpsc::channel();
    let mut at = 0;
    let stream = device
        .build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for frame in out.chunks_mut(channels) {
                    frame.fill(samples.get(at).copied().unwrap_or(0.0));
                    at += 1;
                }
                if at >= samples.len() {
                    // Nobody listens after the first.
                    let _ = done.send(());
                }
            },
            |e| log::warn!("sound output: {e}"),
            None,
        )
        .map_err(failed)?;
    stream.play().map_err(failed)?;
    if played.recv_timeout(ONCE_WITHIN).is_ok() {
        std::thread::sleep(DEVICE_HOLDS);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TestCodec, TestVideo};
    use crate::{Player, PlayerOptions};

    /// A device that opens or not as the test says, and hands the test
    /// its calls. It never asks for samples by itself.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<FakeState>>);

    #[derive(Default)]
    struct FakeState {
        is_there: bool,
        /// It opens, and says at once that it does not work.
        breaks: bool,
        /// The formats it was asked to open in.
        asked: Vec<Option<SoundFormat>>,
        open: Option<Calls>,
    }

    /// What keeps a fake device open: dropping it closes the device.
    struct Closes(Arc<Mutex<FakeState>>);

    impl Drop for Closes {
        fn drop(&mut self) {
            self.0.lock().unwrap().open = None;
        }
    }

    const HEADSET: SoundFormat = SoundFormat {
        sample_rate: 44_100,
        channels: 2,
    };

    impl Fake {
        fn new(is_there: bool) -> Self {
            let fake = Self::default();
            fake.0.lock().unwrap().is_there = is_there;
            fake
        }

        fn out(&self) -> SoundOut {
            self.out_resting_after(UNUSED_FOR)
        }

        fn out_resting_after(&self, rest_after: Duration) -> SoundOut {
            let state = self.0.clone();
            let state_of_the_device = state.clone();
            let open: Open = Box::new(move |format, calls| {
                let mut state = state.lock().unwrap();
                state.asked.push(format);
                if !state.is_there {
                    return Err(Error::new("could not open the sound output", "no device"));
                }
                state.open = Some(calls);
                if state.breaks {
                    let calls = state.open.as_mut().expect("just opened");
                    (calls.lost)("it would not start".into());
                }
                Ok(Opened {
                    format: format.unwrap_or(HEADSET),
                    _stream: Box::new(Closes(state_of_the_device.clone())),
                })
            });
            SoundOut::over(open, rest_after)
        }

        fn unplug(&self) {
            let mut state = self.0.lock().unwrap();
            state.is_there = false;
            let mut calls = state.open.take().expect("an open device");
            (calls.lost)("unplugged".into());
        }

        fn is_open(&self) -> bool {
            self.0.lock().unwrap().open.is_some()
        }
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A video of three seconds playing through `out`.
    fn playing(out: &SoundOut) -> (Player, crate::testing::TestFile) {
        let video = TestVideo {
            seconds: 3,
            ..TestVideo::new(TestCodec::H264)
        };
        let file = video.make();
        let options = PlayerOptions {
            sound: Some(out.format()),
            ..PlayerOptions::default()
        };
        let player = Player::open(file.path(), options).unwrap();
        out.play(Some(player.sound_feed()));
        player.play();
        (player, file)
    }

    #[test]
    fn a_video_plays_on_where_there_is_no_sound_device() {
        let fake = Fake::new(false);
        let out = fake.out();
        let (player, _file) = playing(&out);

        until("the video runs", || {
            player.take_picture();
            player.position() > Duration::from_millis(300)
        });
    }

    #[test]
    fn a_lost_device_is_opened_again_in_the_format_it_had() {
        let fake = Fake::new(true);
        let out = fake.out();
        assert_eq!(out.format(), HEADSET);
        let (player, _file) = playing(&out);

        fake.unplug();
        let before = player.position();
        until("the video runs without it", || {
            player.take_picture();
            player.position() > before + Duration::from_millis(100)
        });
        fake.0.lock().unwrap().is_there = true;
        until("the device is back", || fake.is_open());

        let state = fake.0.lock().unwrap();
        assert_eq!(state.asked.first(), Some(&None));
        assert!(state.asked[1..].iter().all(|&asked| asked == Some(HEADSET)));
    }

    #[test]
    fn the_device_is_let_go_of_while_nothing_plays_and_opened_again_to_play() {
        let fake = Fake::new(true);
        let out = fake.out_resting_after(Duration::from_millis(800));
        let (player, _file) = playing(&out);
        std::thread::sleep(Duration::from_millis(1000));
        assert!(fake.is_open(), "closed under a video that plays");

        player.pause();
        until("a paused video lets go of it", || !fake.is_open());
        player.play();
        until("it is open again to go on", || fake.is_open());
        // Paused again at once: the time without use begins anew.
        player.pause();
        std::thread::sleep(Duration::from_millis(250));
        assert!(fake.is_open(), "closed as soon as it was open");
        player.play();

        out.play(None);
        until("with no video it is closed", || !fake.is_open());
        out.play(Some(player.sound_feed()));
        until("the next video opens it", || fake.is_open());

        let state = fake.0.lock().unwrap();
        assert!(state.asked[1..].iter().all(|&asked| asked == Some(HEADSET)));
    }

    /// How far a video of three seconds gets in two through `fake`.
    fn gets_in_two_seconds(fake: &Fake) -> Duration {
        let out = fake.out();
        let (player, _file) = playing(&out);
        until("the first picture", || player.take_picture().is_some());
        let from = player.position();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(2) {
            player.take_picture();
            std::thread::sleep(Duration::from_millis(5));
        }
        player.position() - from
    }

    #[test]
    fn a_video_plays_on_through_a_device_that_never_asks_for_sound() {
        let gone = gets_in_two_seconds(&Fake::new(true));

        assert!(gone > Duration::from_millis(1500), "{gone:?}");
    }

    #[test]
    fn a_device_that_breaks_as_it_opens_is_not_opened_over_and_over() {
        let fake = Fake::new(true);
        fake.0.lock().unwrap().breaks = true;

        let gone = gets_in_two_seconds(&fake);

        assert!(gone > Duration::from_millis(1500), "{gone:?}");
        let asked = fake.0.lock().unwrap().asked.len();
        assert!(asked <= 4, "opened {asked} times");
    }

    #[test]
    fn a_device_that_appears_later_is_used() {
        let fake = Fake::new(false);
        let _out = fake.out();

        fake.0.lock().unwrap().is_there = true;

        until("the device is opened", || fake.is_open());
    }
}
