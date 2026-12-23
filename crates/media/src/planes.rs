//! A picture as a video holds it: how bright each pixel is, and at half
//! the size its colour, as two differences from that brightness.
//!
//! Turning that into red, green and blue is work for every pixel of every
//! picture. The renderer does it on the graphics card, so a picture meant
//! for it leaves the decoder as [`Planes`] and the processor only copies
//! it. Anything else gets red, green and blue from FFmpeg's scaler, told
//! the same [`Weights`] so that both give the same colours.

use std::ffi::c_int;

use ffmpeg::color::{Range, Space};
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use ffmpeg::{ffi, frame};
use ffmpeg_next as ffmpeg;

/// A picture's brightness and colour, eight bits each, as the video holds
/// them.
#[derive(Clone, PartialEq, Eq)]
pub struct Planes {
    pub width: u32,
    pub height: u32,
    /// `width * height` bytes, one a pixel, rows top to bottom with no
    /// padding.
    pub brightness: Vec<u8>,
    /// For every square of four pixels two bytes: how much bluer than its
    /// brightness it is, and how much redder. Rows are
    /// [`colour_size`](Self::colour_size) wide with no padding.
    pub colour: Vec<u8>,
    pub weights: Weights,
}

impl Planes {
    /// How many pairs of colour a row holds, and how many rows there are.
    pub fn colour_size(&self) -> (u32, u32) {
        (self.width.div_ceil(2), self.height.div_ceil(2))
    }

    /// The picture as BGRA at its own size, one pixel after another.
    pub(crate) fn to_bgra(&self) -> Vec<u8> {
        let rows = self.weights.rows();
        let pairs = self.colour_size().0 as usize;
        let mut bgra = Vec::with_capacity(self.brightness.len() * 4);
        let width = self.width.max(1) as usize;
        for (y, row) in self.brightness.chunks(width).enumerate() {
            let colours = &self.colour[y / 2 * pairs * 2..];
            for (x, bright) in row.iter().enumerate() {
                let pair = x / 2 * 2;
                let pixel = [*bright, colours[pair], colours[pair + 1]];
                let [red, green, blue] = colour_of(&rows, pixel);
                bgra.extend([blue, green, red, 255]);
            }
        }
        bgra
    }

    /// The planes of a decoded picture in ordinary memory, or `None` for
    /// one that is stored in another way: more bits, or colour at another
    /// size.
    pub(crate) fn of(decoded: &frame::Video, weights: Weights) -> Option<Self> {
        let (width, height) = (decoded.width(), decoded.height());
        let mut planes = Self {
            width,
            height,
            brightness: Vec::new(),
            colour: Vec::new(),
            weights,
        };
        let (pairs, rows) = planes.colour_size();
        let (pairs, rows) = (pairs as usize, rows as usize);
        match decoded.format() {
            // What graphics cards give.
            Pixel::NV12 => planes.colour = packed(decoded, 1, pairs * 2, rows),
            // What the processor's decoders give.
            Pixel::YUV420P | Pixel::YUVJ420P => {
                planes.colour = Vec::with_capacity(pairs * 2 * rows);
                let bluer = decoded.data(1).chunks(decoded.stride(1).max(1));
                let redder = decoded.data(2).chunks(decoded.stride(2).max(1));
                for (bluer, redder) in bluer.zip(redder).take(rows) {
                    let row = bluer[..pairs].iter().zip(&redder[..pairs]);
                    planes
                        .colour
                        .extend(row.flat_map(|(bluer, redder)| [*bluer, *redder]));
                }
            }
            _ => return None,
        }
        planes.brightness = packed(decoded, 0, width as usize, height as usize);
        Some(planes)
    }
}

/// A plane's rows of `row` bytes without the padding between them.
fn packed(decoded: &frame::Video, plane: usize, row: usize, rows: usize) -> Vec<u8> {
    let (data, stride) = (decoded.data(plane), decoded.stride(plane).max(1));
    if stride == row {
        return data[..row * rows].to_vec();
    }
    let mut packed = Vec::with_capacity(row * rows);
    for padded in data.chunks(stride).take(rows) {
        packed.extend_from_slice(&padded[..row]);
    }
    packed
}

/// Red, green and blue of a pixel's brightness and colour differences.
fn colour_of(rows: &[[f32; 4]; 3], pixel: [u8; 3]) -> [u8; 3] {
    let [bright, bluer, redder] = pixel.map(f32::from);
    // `as` cuts off at 0 and 255.
    rows.map(|row| {
        (row[0] * bright + row[1] * bluer + row[2] * redder + row[3] * 255.0).round() as u8
    })
}

/// How a video's brightness and colour stand for red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weights {
    pub standard: Standard,
    /// Whether black is 0 and white 255. Video normally has them at 16 and
    /// 235.
    pub full_range: bool,
}

/// The standard that says how much of the brightness each of the three
/// colours makes up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standard {
    /// Video of the size of old television.
    Bt601,
    /// Everything larger, and every recording of the app.
    Bt709,
    /// HDR.
    Bt2020,
}

impl Weights {
    /// What the app's own encoders write.
    pub(crate) const WRITTEN: Self = Self {
        standard: Standard::Bt709,
        full_range: false,
    };

    /// What a decoded picture says of itself. One that says nothing is
    /// taken for what its size suggests, as other players do.
    pub(crate) fn of(decoded: &frame::Video, hdr: bool) -> Self {
        let standard = match decoded.color_space() {
            Space::BT709 => Standard::Bt709,
            Space::BT2020NCL | Space::BT2020CL => Standard::Bt2020,
            _ if hdr => Standard::Bt2020,
            Space::BT470BG | Space::SMPTE170M | Space::FCC => Standard::Bt601,
            _ if decoded.width() >= 1280 || decoded.height() > 576 => Standard::Bt709,
            _ => Standard::Bt601,
        };
        Self {
            standard,
            full_range: decoded.color_range() == Range::JPEG || decoded.format() == Pixel::YUVJ420P,
        }
    }

    /// Red, green and blue, each as a weighted sum of a pixel's
    /// brightness, its two colour differences and one. All of them run
    /// from 0 to 1, as a graphics card reads bytes.
    pub fn rows(&self) -> [[f32; 4]; 3] {
        let (red, blue) = match self.standard {
            Standard::Bt601 => (0.299, 0.114),
            Standard::Bt709 => (0.2126, 0.0722),
            Standard::Bt2020 => (0.2627, 0.0593),
        };
        let green = 1.0 - red - blue;
        // How far brightness and colour are stretched, and where black is.
        let (bright, colour, black) = if self.full_range {
            (1.0, 1.0, 0.0)
        } else {
            (255.0 / 219.0, 255.0 / 224.0, 16.0 / 255.0)
        };
        let row = |bluer: f64, redder: f64| {
            let (bluer, redder) = (bluer * colour, redder * colour);
            let constant = -bright * black - (bluer + redder) * 128.0 / 255.0;
            [bright, bluer, redder, constant].map(|number| number as f32)
        };
        [
            row(0.0, 2.0 * (1.0 - red)),
            row(
                -2.0 * blue * (1.0 - blue) / green,
                -2.0 * red * (1.0 - red) / green,
            ),
            row(2.0 * (1.0 - blue), 0.0),
        ]
    }

    /// Makes `context`, which turns video into red, green and blue, read
    /// the video by these weights. Left alone, FFmpeg's scaler takes every
    /// video for BT.601, which tints all of a recording's colours.
    pub(crate) fn read_by(&self, context: &mut scaling::Context) {
        self.set(context, self.full_range, true);
    }

    /// Makes `context`, which turns red, green and blue into video, write
    /// the video by these weights.
    pub(crate) fn written_by(&self, context: &mut scaling::Context) {
        self.set(context, true, self.full_range);
    }

    fn set(&self, context: &mut scaling::Context, full_from: bool, full_to: bool) {
        let standard = match self.standard {
            Standard::Bt601 => ffi::SWS_CS_ITU601,
            Standard::Bt709 => ffi::SWS_CS_ITU709,
            Standard::Bt2020 => ffi::SWS_CS_BT2020,
        };
        // SAFETY: the context is a scaler's own. The table FFmpeg returns
        // is static, and the call copies it. Brightness 0, contrast and
        // saturation 1 (in 16.16 fixed point) change nothing else.
        unsafe {
            let table = ffi::sws_getCoefficients(standard as c_int);
            ffi::sws_setColorspaceDetails(
                context.as_mut_ptr(),
                table,
                c_int::from(full_from),
                table,
                c_int::from(full_to),
                0,
                1 << 16,
                1 << 16,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colour(weights: Weights, bytes: [u8; 3]) -> [i32; 3] {
        colour_of(&weights.rows(), bytes).map(i32::from)
    }

    #[test]
    fn grey_has_no_colour_and_runs_from_black_to_white() {
        for standard in [Standard::Bt601, Standard::Bt709, Standard::Bt2020] {
            let video = Weights {
                standard,
                full_range: false,
            };
            assert_eq!(colour(video, [16, 128, 128]), [0, 0, 0]);
            assert_eq!(colour(video, [235, 128, 128]), [255, 255, 255]);
            let full = Weights {
                standard,
                full_range: true,
            };
            assert_eq!(colour(full, [0, 128, 128]), [0, 0, 0]);
            assert_eq!(colour(full, [255, 128, 128]), [255, 255, 255]);
        }
    }

    #[test]
    fn red_is_red_by_the_standard_it_was_written_with() {
        // Pure red's bytes, from each standard's own tables.
        let near = |weights, bytes| {
            let [r, g, b] = colour(weights, bytes);
            (r - 255).abs() <= 2 && g.abs() <= 2 && b.abs() <= 2
        };
        let by = |standard| Weights {
            standard,
            full_range: false,
        };
        assert!(near(by(Standard::Bt709), [63, 102, 240]));
        assert!(near(by(Standard::Bt601), [81, 90, 240]));
        assert!(!near(by(Standard::Bt601), [63, 102, 240]));
    }
}
