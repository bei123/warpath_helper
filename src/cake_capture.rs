use crate::cake_detect::Region;
use crate::frame::Bgr;
use crate::host::grab_screen;
use anyhow::{Result, bail};
use std::time::Instant;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HBITMAP, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_capture::dxgi_duplication_api::{DxgiDuplicationApi, Error as DxgiError};
use windows_capture::monitor::Monitor;

pub struct CakeFrame {
    pub image: Bgr,
    pub captured: Instant,
    pub fresh: bool,
}

pub struct CakeGrabber {
    region: Region,
    dxgi: Option<DxgiGrab>,
    gdi: GdiGrab,
    last: Option<Bgr>,
    last_captured: Instant,
}

struct DxgiGrab {
    dup: DxgiDuplicationApi,
    monitor: Monitor,
    crop: (u32, u32, u32, u32),
}

struct GdiGrab {
    w: i32,
    h: i32,
    hdc: HDC,
    mem: HDC,
    bmp: HBITMAP,
    info: BITMAPINFO,
    buf: Vec<u8>,
}

impl CakeGrabber {
    pub fn new(region: Region) -> Result<Self> {
        let gdi = GdiGrab::new(region.width, region.height)?;
        let dxgi = DxgiGrab::new(region).ok();
        Ok(Self {
            region,
            dxgi,
            gdi,
            last: None,
            last_captured: Instant::now(),
        })
    }

    pub fn grab(&mut self) -> Result<Bgr> {
        Ok(self.grab_frame()?.image)
    }

    pub fn using_dxgi(&self) -> bool {
        self.dxgi.is_some()
    }

    pub fn grab_frame(&mut self) -> Result<CakeFrame> {
        if let Some(dxgi) = self.dxgi.as_mut() {
            match dxgi.grab() {
                Ok(Some(frame)) => {
                    self.last = Some(frame.clone());
                    self.last_captured = Instant::now();
                    return Ok(CakeFrame {
                        image: frame,
                        captured: self.last_captured,
                        fresh: true,
                    });
                }
                Ok(None) => {
                    if let Some(frame) = &self.last {
                        return Ok(CakeFrame {
                            image: frame.clone(),
                            captured: self.last_captured,
                            fresh: false,
                        });
                    }
                }
                Err(_) => {
                    self.dxgi = None;
                }
            }
        }
        let frame = self.gdi.grab(self.region.left, self.region.top)?;
        self.last = Some(frame.clone());
        self.last_captured = Instant::now();
        Ok(CakeFrame {
            image: frame,
            captured: self.last_captured,
            fresh: true,
        })
    }
}

impl DxgiGrab {
    fn new(region: Region) -> Result<Self> {
        let cx = region.left + region.width / 2;
        let cy = region.top + region.height / 2;
        let monitor = unsafe { MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                bail!("无法读取显示器信息");
            }
        }
        let mon = info.rcMonitor;
        if region.left < mon.left || region.top < mon.top || region.left + region.width > mon.right || region.top + region.height > mon.bottom {
            bail!("检测区域跨显示器");
        }
        let crop = (
            (region.left - mon.left) as u32,
            (region.top - mon.top) as u32,
            (region.left + region.width - mon.left) as u32,
            (region.top + region.height - mon.top) as u32,
        );
        let monitor = Monitor::from_raw_hmonitor(monitor.0);
        let dup = DxgiDuplicationApi::new(monitor)?;
        Ok(Self { dup, monitor, crop })
    }

    fn grab(&mut self) -> Result<Option<Bgr>> {
        match self.dup.acquire_next_frame(4) {
            Ok(mut frame) => {
                let buffer = frame.buffer_crop(self.crop.0, self.crop.1, self.crop.2, self.crop.3)?;
                let width = buffer.width() as usize;
                let height = buffer.height() as usize;
                let mut packed = Vec::new();
                let raw = buffer.as_nopadding_buffer(&mut packed);
                Ok(Some(bgra_to_bgr(raw, width, height)?))
            }
            Err(DxgiError::Timeout) => Ok(None),
            Err(DxgiError::AccessLost) => {
                self.dup = DxgiDuplicationApi::new(self.monitor)?;
                Ok(None)
            }
            Err(err) => bail!("{err:?}"),
        }
    }
}

impl GdiGrab {
    fn new(w: i32, h: i32) -> Result<Self> {
        unsafe {
            let hdc = GetDC(None);
            let mem = CreateCompatibleDC(Some(hdc));
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            SelectObject(mem, bmp.into());
            Ok(Self {
                w,
                h,
                hdc,
                mem,
                bmp,
                info: BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                buf: vec![0u8; (w * h * 4) as usize],
            })
        }
    }

    fn grab(&mut self, x: i32, y: i32) -> Result<Bgr> {
        unsafe {
            BitBlt(self.mem, 0, 0, self.w, self.h, Some(self.hdc), x, y, SRCCOPY)?;
            GetDIBits(
                self.mem,
                self.bmp,
                0,
                self.h as u32,
                Some(self.buf.as_mut_ptr() as *mut _),
                &mut self.info,
                DIB_RGB_COLORS,
            );
            let mut data = vec![0u8; (self.w * self.h * 3) as usize];
            for (src, dst) in self.buf.chunks_exact(4).zip(data.chunks_exact_mut(3)) {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
            }
            Bgr::new(self.w as usize, self.h as usize, data)
        }
    }
}

impl Drop for GdiGrab {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
            ReleaseDC(None, self.hdc);
        }
    }
}

#[allow(dead_code)]
fn fallback_grab(region: Region) -> Result<Bgr> {
    grab_screen(region.left, region.top, region.width, region.height)
}

fn bgra_to_bgr(raw: &[u8], width: usize, height: usize) -> Result<Bgr> {
    let needed = width.saturating_mul(height).saturating_mul(4);
    if raw.len() < needed {
        bail!("DXGI buffer too small");
    }
    let mut data = vec![0u8; width * height * 3];
    for (src, dst) in raw[..needed].chunks_exact(4).zip(data.chunks_exact_mut(3)) {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
    }
    Bgr::new(width, height, data)
}

fn _keep_rect(_: RECT) {}

#[cfg(test)]
mod tests {
    use super::bgra_to_bgr;

    #[test]
    fn packed_bgra_to_bgr_reads_every_pixel() {
        let raw = [
            1, 2, 3, 255, 4, 5, 6, 255, //
            7, 8, 9, 255, 10, 11, 12, 255,
        ];
        let frame = bgra_to_bgr(&raw, 2, 2).unwrap();
        assert_eq!(frame.pixel(0, 0), [1, 2, 3]);
        assert_eq!(frame.pixel(1, 0), [4, 5, 6]);
        assert_eq!(frame.pixel(0, 1), [7, 8, 9]);
        assert_eq!(frame.pixel(1, 1), [10, 11, 12]);
    }
}
