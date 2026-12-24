use anyhow::{Context, Result, bail};
use image::ImageReader;
use std::io::Cursor;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Bgr {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Bgr {
    pub fn new(width: usize, height: usize, data: Vec<u8>) -> Result<Self> {
        if data.len() != width * height * 3 {
            bail!("BGR buffer size mismatch");
        }
        Ok(Self { width, height, data })
    }

    pub fn zeros(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height * 3],
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let x2 = (x + w).min(self.width);
        let y2 = (y + h).min(self.height);
        let x = x.min(self.width);
        let y = y.min(self.height);
        let cw = x2.saturating_sub(x);
        let ch = y2.saturating_sub(y);
        let mut data = vec![0u8; cw * ch * 3];
        for row in 0..ch {
            let src = ((y + row) * self.width + x) * 3;
            let dst = row * cw * 3;
            data[dst..dst + cw * 3].copy_from_slice(&self.data[src..src + cw * 3]);
        }
        Self { width: cw, height: ch, data }
    }

    pub fn crop_i(&self, x: i32, y: i32, r: i32, b: i32) -> Self {
        let x = x.max(0) as usize;
        let y = y.max(0) as usize;
        let r = r.max(0) as usize;
        let b = b.max(0) as usize;
        self.crop(x, y, r.saturating_sub(x), b.saturating_sub(y))
    }

    pub fn red_channel(&self) -> Gray {
        let mut data = vec![0u8; self.width * self.height];
        for i in 0..data.len() {
            data[i] = self.data[i * 3 + 2];
        }
        Gray { width: self.width, height: self.height, data }
    }

    pub fn gray(&self) -> Gray {
        let mut data = vec![0u8; self.width * self.height];
        for i in 0..data.len() {
            let b = self.data[i * 3] as u32;
            let g = self.data[i * 3 + 1] as u32;
            let r = self.data[i * 3 + 2] as u32;
            data[i] = ((r * 4899 + g * 9617 + b * 1868 + 8192) >> 14) as u8;
        }
        Gray { width: self.width, height: self.height, data }
    }

    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, bgr: [u8; 3]) {
        for yy in y..(y + h).min(self.height) {
            for xx in x..(x + w).min(self.width) {
                let i = (yy * self.width + xx) * 3;
                self.data[i..i + 3].copy_from_slice(&bgr);
            }
        }
    }

    pub fn blit(&mut self, src: &Bgr, x: usize, y: usize) {
        for row in 0..src.height {
            if y + row >= self.height {
                break;
            }
            let copy_w = src.width.min(self.width.saturating_sub(x));
            let dst = ((y + row) * self.width + x) * 3;
            let s = row * src.width * 3;
            self.data[dst..dst + copy_w * 3].copy_from_slice(&src.data[s..s + copy_w * 3]);
        }
    }
}

impl Gray {
    pub fn new(width: usize, height: usize, data: Vec<u8>) -> Result<Self> {
        if data.len() != width * height {
            bail!("gray buffer size mismatch");
        }
        Ok(Self { width, height, data })
    }

    pub fn pixel(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Self {
        let x2 = (x + w).min(self.width);
        let y2 = (y + h).min(self.height);
        let x = x.min(self.width);
        let y = y.min(self.height);
        let cw = x2.saturating_sub(x);
        let ch = y2.saturating_sub(y);
        let mut data = vec![0u8; cw * ch];
        for row in 0..ch {
            let src = (y + row) * self.width + x;
            let dst = row * cw;
            data[dst..dst + cw].copy_from_slice(&self.data[src..src + cw]);
        }
        Self { width: cw, height: ch, data }
    }

    pub fn crop_i(&self, x: i32, y: i32, r: i32, b: i32) -> Self {
        let x = x.max(0) as usize;
        let y = y.max(0) as usize;
        let r = r.max(0) as usize;
        let b = b.max(0) as usize;
        self.crop(x, y, r.saturating_sub(x), b.saturating_sub(y))
    }

    pub fn stddev(&self) -> f32 {
        if self.data.is_empty() {
            return 0.0;
        }
        let n = self.data.len() as f32;
        let mean = self.data.iter().map(|v| *v as f32).sum::<f32>() / n;
        let var = self.data.iter().map(|v| {
            let d = *v as f32 - mean;
            d * d
        }).sum::<f32>() / n;
        var.sqrt()
    }
}

pub fn load_bgr(path: &Path) -> Result<Bgr> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    decode_bgr(&bytes)
}

pub fn decode_bgr(bytes: &[u8]) -> Result<Bgr> {
    let img = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .decode()
        .context("decode image")?
        .to_rgb8();
    let width = img.width() as usize;
    let height = img.height() as usize;
    let mut data = vec![0u8; width * height * 3];
    for (i, p) in img.pixels().enumerate() {
        data[i * 3] = p[2];
        data[i * 3 + 1] = p[1];
        data[i * 3 + 2] = p[0];
    }
    Bgr::new(width, height, data)
}

pub fn decode_gray(bytes: &[u8]) -> Result<Gray> {
    Ok(decode_bgr(bytes)?.gray())
}

pub fn save_png(frame: &Bgr, path: &Path) -> Result<()> {
    let mut rgb = vec![0u8; frame.data.len()];
    for i in 0..frame.width * frame.height {
        rgb[i * 3] = frame.data[i * 3 + 2];
        rgb[i * 3 + 1] = frame.data[i * 3 + 1];
        rgb[i * 3 + 2] = frame.data[i * 3];
    }
    image::save_buffer(path, &rgb, frame.width as u32, frame.height as u32, image::ColorType::Rgb8)?;
    Ok(())
}

pub fn save_gray_png(frame: &Gray, path: &Path) -> Result<()> {
    image::save_buffer(
        path,
        &frame.data,
        frame.width as u32,
        frame.height as u32,
        image::ColorType::L8,
    )?;
    Ok(())
}
