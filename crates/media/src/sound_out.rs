//! The system's sound output.
//!
//! One output stays open for as long as its owner wants sound, and plays
//! whichever player's feed it was last given. `cpal` is used directly
//! rather than through a mixer, because the player needs to know exactly
//! which samples the device has taken: that is its clock.
//!
//! The clock must not stop with the device. A headset is unplugged, the
//! default device changes, Windows restarts its sound service, or there was
//! no device to begin with: a thread of the output's own then takes the
//! samples as fast as a device would, unheard, so that the video plays on,
//! and keeps asking for a device. The one it gets is opened in the format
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
        Self::over(Box::new(open_default))
    }

    fn over(open: Open) -> Self {
        let playing = Playing::default();
        let (news, heard) = mpsc::channel();
        let (say, format) = mpsc::channel();
        let keeper = Keeper {
            open,
            playing: playing.clone(),
            news: news.clone(),
            devices: 0,
            taken: Arc::default(),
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
}

impl Keeper {
    fn run(mut self, news: &Receiver<News>, say: &Sender<SoundFormat>) {
        let mut device = self
            .ask(None)
            .inspect_err(|e| log::warn!("{e}; playing unheard until there is one"))
            .ok();
        let format = device.as_ref().map_or(WITHOUT_A_DEVICE, |open| open.format);
        let _ = say.send(format);
        loop {
            let open = match device.take() {
                Some(open) => Some(open),
                None => {
                    if self.stand_in(format, news) {
                        return;
                    }
                    self.ask(Some(format))
                        .inspect(|_| log::info!("the sound output is back"))
                        .inspect_err(|e| log::debug!("{e}"))
                        .ok()
                }
            };
            let Some(open) = open else {
                continue;
            };
            let Some(why) = self.until_lost(news) else {
                return;
            };
            log::warn!("the sound output was lost ({why}); asking for it again");
            drop(open);
            device = self
                .ask(Some(format))
                .inspect_err(|e| log::warn!("{e}; playing unheard until there is one"))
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

    /// Waits while the open device works. Returns why it no longer does,
    /// or `None` once nobody wants sound.
    fn until_lost(&self, news: &Receiver<News>) -> Option<String> {
        let mut taken = self.taken.load(Ordering::Relaxed);
        loop {
            match news.recv_timeout(SILENT_FOR) {
                Ok(News::Lost(device, why)) if device == self.devices => return Some(why),
                // The device before this one, on its way out.
                Ok(News::Lost(..)) => {}
                Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {
                    let now = self.taken.load(Ordering::Relaxed);
                    if now == taken {
                        return Some("it asks for no more sound".into());
                    }
                    taken = now;
                }
            }
        }
    }

    /// Takes the samples a device would, for as long as it is until the
    /// next time one is asked for. Returns whether nobody wants sound any
    /// more.
    fn stand_in(&self, format: SoundFormat, news: &Receiver<News>) -> bool {
        let started = Instant::now();
        let channels = usize::from(format.channels).max(1);
        let mut unheard = Vec::new();
        let mut taken = 0;
        while started.elapsed() < ASK_EVERY {
            match news.recv_timeout(TAKE_EVERY) {
                Ok(News::Closed) | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(News::Lost(..)) | Err(RecvTimeoutError::Timeout) => {}
            }
            let due = (started.elapsed().as_secs_f64() * f64::from(format.sample_rate)) as usize;
            unheard.resize((due - taken) * channels, 0.0);
            take(&self.playing, &mut unheard, Duration::ZERO);
            taken = due;
        }
        false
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
        /// The formats it was asked to open in.
        asked: Vec<Option<SoundFormat>>,
        open: Option<Calls>,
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
            let state = self.0.clone();
            SoundOut::over(Box::new(move |format, calls| {
                let mut state = state.lock().unwrap();
                state.asked.push(format);
                if !state.is_there {
                    return Err(Error::new("could not open the sound output", "no device"));
                }
                state.open = Some(calls);
                Ok(Opened {
                    format: format.unwrap_or(HEADSET),
                    _stream: Box::new(()),
                })
            }))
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
        // This device asks for nothing, so the video stands still.
        let before = player.position();

        fake.unplug();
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
    fn a_device_that_appears_later_is_used() {
        let fake = Fake::new(false);
        let _out = fake.out();

        fake.0.lock().unwrap().is_there = true;

        until("the device is opened", || fake.is_open());
    }
}
