//! Single-channel source art. Preserve all eight bits until the final crop
//! so that dim overlays and small resampled symbols retain their edges.
use crate::{Result, source};
use std::fs::File;
use std::io::BufReader;

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 96;

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Image {
    pub fn from_fn(width: usize, height: usize, pixel: impl Fn(usize, usize) -> u8) -> Self {
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect();
        Self {
            width,
            height,
            data,
        }
    }

    pub fn canvas() -> Self {
        Self::from_fn(WIDTH, HEIGHT, |_, _| 0)
    }

    pub fn load(name: &str) -> Result<Self> {
        let path = source().join(format!("{name}.png"));
        let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
        let mut data = vec![0; reader.output_buffer_size().ok_or("oversized image")?];
        let frame = reader.next_frame(&mut data)?;
        if frame.color_type != png::ColorType::Grayscale || frame.bit_depth != png::BitDepth::Eight
        {
            return Err(format!("{name}.png must be 8-bit grayscale").into());
        }
        Ok(Self {
            width: frame.width as usize,
            height: frame.height as usize,
            data,
        })
    }

    pub fn artwork(name: &str, level: u8) -> Result<Self> {
        let mut image = Self::load(name)?;
        if (image.width, image.height) != (WIDTH * 8, HEIGHT * 8) {
            return Err(format!("{name}.png must be {} × {}", WIDTH * 8, HEIGHT * 8).into());
        }
        image.map(|v| scale(v, level));
        Ok(image.reduce(8))
    }

    pub fn map(&mut self, f: impl Fn(u8) -> u8) {
        for p in &mut self.data {
            *p = f(*p);
        }
    }

    pub fn overlay(&mut self, left: i32, top: i32, image: &Image, level: u8) {
        for y in 0..image.height {
            let row = (y as i32 + top) as usize;
            if row >= self.height {
                continue;
            }
            for x in 0..image.width {
                let col = (x as i32 + left) as usize;
                if col < self.width {
                    let p = &mut self.data[row * self.width + col];
                    *p = (*p).max(scale(image.data[y * image.width + x], level));
                }
            }
        }
    }

    /// Smallest non-black rectangle. A space keeps its advance despite having no ink.
    pub fn crop(&self) -> (usize, usize, Self) {
        let (mut left, mut top, mut right, mut bottom) = (self.width, self.height, 0, 0);
        for (i, &v) in self.data.iter().enumerate() {
            if v == 0 {
                continue;
            }
            let (x, y) = (i % self.width, i / self.width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        if right == 0 {
            left = 0;
            top = 0;
        }
        let pixels = Self::from_fn(right - left, bottom - top, |x, y| {
            self.data[(top + y) * self.width + left + x]
        });
        (left, top, pixels)
    }

    // Both filters round once per axis. The first pass transposes the
    // image so the next pass can use the same contiguous row operation.
    fn rows(&self, width: usize, filter: impl Fn(&[u8], usize) -> u8) -> Self {
        Self::from_fn(self.height, width, |y, x| {
            filter(&self.data[y * self.width..(y + 1) * self.width], x)
        })
    }

    /// Average non-overlapping squares of the source drawing.
    pub fn reduce(&self, factor: usize) -> Self {
        let average = |row: &[u8], x: usize| {
            let sum: usize = row[x * factor..(x + 1) * factor]
                .iter()
                .map(|&v| usize::from(v))
                .sum();
            ((sum + factor / 2) / factor) as u8
        };
        self.rows(self.width / factor, average)
            .rows(self.height / factor, average)
    }

    /// The Matter mark and the small fan shrink by nonintegral factors.
    pub fn resize(&self, width: usize, height: usize) -> Self {
        self.resample_rows(width).resample_rows(height)
    }

    fn resample_rows(&self, width: usize) -> Self {
        // Lanczos-3, normalized at the edges. 22 fractional bits leave
        // room for the eight-bit input, negative lobes and rounding.
        const ONE: i64 = 1 << 22;
        let ratio = self.width as f64 / width as f64;
        let scale = ratio.max(1.0);
        let kernel = |x: usize| {
            let center = (x as f64 + 0.5) * ratio;
            let start = (center - 3.0 * scale + 0.5) as usize;
            let end = ((center + 3.0 * scale + 0.5) as usize).min(self.width);
            let taps: Vec<_> = (start..end)
                .map(|p| {
                    let d = (p as f64 + 0.5 - center) / scale;
                    if d.abs() >= 3.0 {
                        0.0
                    } else {
                        sinc(d) * sinc(d / 3.0)
                    }
                })
                .collect();
            let norm: f64 = taps.iter().sum();
            let fixed: Vec<_> = taps
                .iter()
                .map(|&v| (v / norm * ONE as f64).round() as i64)
                .collect();
            (start, fixed)
        };
        let kernels: Vec<_> = (0..width).map(kernel).collect();
        self.rows(width, |row, x| {
            let (first, taps) = &kernels[x];
            let sum: i64 = taps
                .iter()
                .zip(&row[*first..])
                .map(|(t, &v)| t * i64::from(v))
                .sum();
            ((sum + ONE / 2) / ONE).clamp(0, 255) as u8
        })
    }
}

fn sinc(x: f64) -> f64 {
    let a = x * std::f64::consts::PI;
    if a == 0.0 { 1.0 } else { a.sin() / a }
}

pub fn scale(value: u8, level: u8) -> u8 {
    (u16::from(value) * u16::from(level) / 255) as u8
}

pub fn gray4(value: u8) -> u8 {
    ((u16::from(value) * 15 + 127) / 255) as u8
}
