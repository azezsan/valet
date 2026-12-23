//! Measures what a picture costs on its way to the window:
//! `cargo run --release -p recorder-render --example play_cost -- <video> [seconds]`.
//!
//! Decodes the video as the player does and draws every picture with the
//! renderer into a frame of its own size, as the player's decoder thread
//! does, and prints what each of the two took. A 60 frames per second
//! video leaves 16.7 ms for both.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use recorder_media::{DecodeOptions, Decoded};
use recorder_render::{Renderer, Size};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().expect("usage: play_cost <video> [seconds]"));
    let seconds: f64 = args.next().map_or(Ok(10.0), |s| s.parse())?;

    let renderer = Renderer::new()?;
    let mut canvas = renderer.canvas();
    let mut decoder = recorder_media::open(&path)?.decoder(DecodeOptions {
        keep_hdr: true,
        keep_planes: true,
        ..DecodeOptions::default()
    })?;
    let (mut decoding, mut drawing) = (Vec::new(), Vec::new());
    let mut size = Size::new(0, 0);
    loop {
        let started = Instant::now();
        let Some(decoded) = decoder.next()? else {
            break;
        };
        let decoded_at = Instant::now();
        let Decoded::Picture(picture) = decoded else {
            continue;
        };
        size = Size::of(&picture);
        canvas.draw(&picture, size)?;
        decoding.push(decoded_at - started);
        drawing.push(decoded_at.elapsed());
        if picture.at.as_secs_f64() > seconds {
            break;
        }
    }
    println!(
        "{} pictures of {} by {}, decoded by {}, drawn by {}",
        decoding.len(),
        size.width,
        size.height,
        decoder.accelerator().unwrap_or("the processor"),
        renderer.name(),
    );
    println!("decoding: {}", told(&mut decoding));
    println!("drawing:  {}", told(&mut drawing));
    Ok(())
}

/// The middle and the slow end of `times`.
fn told(times: &mut [Duration]) -> String {
    times.sort();
    let at = |share: f64| {
        let place = ((times.len() as f64 * share) as usize).min(times.len().saturating_sub(1));
        times
            .get(place)
            .map_or(0.0, |time| time.as_secs_f64() * 1000.0)
    };
    format!(
        "{:.2} ms each, 1 in 20 over {:.2} ms, at most {:.2} ms",
        at(0.5),
        at(0.95),
        at(1.0)
    )
}
