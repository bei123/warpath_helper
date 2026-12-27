use crate::frame::Bgr;
use anyhow::{Result, bail};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetCursorPos, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetCursorPos,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};
use windows::core::BOOL;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

pub fn locate_game() -> Result<HWND> {
    let found = Mutex::new(Vec::<HWND>::new());
    unsafe {
        EnumWindows(Some(enum_game), LPARAM(&found as *const _ as isize))?;
    }
    let found = found.into_inner().unwrap();
    if found.len() != 1 {
        bail!("发现 {} 个战火勋章窗口，请只打开一个客户端", found.len());
    }
    Ok(found[0])
}

unsafe extern "system" fn enum_game(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let found = unsafe { &*(lparam.0 as *const Mutex<Vec<HWND>>) };
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            let mut class = [0u16; 256];
            let n = GetClassNameW(hwnd, &mut class);
            let class = String::from_utf16_lossy(&class[..n as usize]);
            let mut title = [0u16; 512];
            let t = GetWindowTextW(hwnd, &mut title);
            let title = String::from_utf16_lossy(&title[..t as usize]);
            if class == "UnityWndClass" && title.contains("战火勋章") {
                found.lock().unwrap().push(hwnd);
            }
        }
    }
    BOOL(1)
}

struct CaptureFlags {
    last: Arc<Mutex<Option<(Instant, Bgr)>>>,
    closed: Arc<Mutex<bool>>,
}

struct CaptureHandler {
    last: Arc<Mutex<Option<(Instant, Bgr)>>>,
    closed: Arc<Mutex<bool>>,
}

impl GraphicsCaptureApiHandler for CaptureHandler {
    type Flags = CaptureFlags;
    type Error = anyhow::Error;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { last: ctx.flags.last, closed: ctx.flags.closed })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<(), Self::Error> {
        let mut buffer = frame.buffer()?;
        let width = buffer.width() as usize;
        let height = buffer.height() as usize;
        let pitch = buffer.row_pitch() as usize;
        let raw = buffer.as_raw_buffer();
        if width == 0 || height == 0 || pitch < width * 4 {
            bail!("捕获帧尺寸无效");
        }
        let needed = (height - 1).saturating_mul(pitch).saturating_add(width * 4);
        if raw.len() < needed {
            bail!("捕获帧缓冲不足");
        }
        let mut data = vec![0u8; width * height * 3];
        for y in 0..height {
            for x in 0..width {
                let i = y * pitch + x * 4;
                let o = (y * width + x) * 3;
                data[o] = raw[i];
                data[o + 1] = raw[i + 1];
                data[o + 2] = raw[i + 2];
            }
        }
        let mut last = self.last.lock().unwrap();
        *last = Some((Instant::now(), Bgr { width, height, data }));
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        *self.closed.lock().unwrap() = true;
        Ok(())
    }
}

pub struct BackgroundWindow {
    pub hwnd: HWND,
    pub pid: u32,
    pub size: (i32, i32),
    pub sync: bool,
    pub align_cursor: bool,
    last: Arc<Mutex<Option<(Instant, Bgr)>>>,
    closed: Arc<Mutex<bool>>,
    control: Option<CaptureControl<CaptureHandler, anyhow::Error>>,
}

unsafe impl Send for BackgroundWindow {}
unsafe impl Sync for BackgroundWindow {}

impl BackgroundWindow {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect)? };
        let mut win = Self {
            hwnd,
            pid,
            size: (rect.right, rect.bottom),
            sync: false,
            align_cursor: false,
            last: Arc::new(Mutex::new(None)),
            closed: Arc::new(Mutex::new(false)),
            control: None,
        };
        win.validate()?;
        crate::logln!("后台窗口 {:?} {:?}", hwnd, win.size);
        let item = Window::from_raw_hwnd(hwnd.0);
        let settings = Settings::new(
            item,
            CursorCaptureSettings::WithoutCursor,
            DrawBorderSettings::Default,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            CaptureFlags { last: win.last.clone(), closed: win.closed.clone() },
        );
        match CaptureHandler::start_free_threaded(settings) {
            Ok(control) => {
                win.control = Some(control);
                let _ = win.frame()?;
                crate::logln!("Windows Graphics Capture 已取得画面");
            }
            Err(err) => {
                crate::logln!("窗口捕获不可用 {err}，尝试 PrintWindow");
                win.frame()?;
                crate::logln!("PrintWindow 已取得画面");
            }
        }
        Ok(win)
    }

    pub fn validate(&self) -> Result<()> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(self.hwnd, Some(&mut pid));
            if !IsWindow(Some(self.hwnd)).as_bool() || pid != self.pid {
                bail!("游戏窗口已关闭或重建");
            }
            if IsIconic(self.hwnd).as_bool() || !IsWindowVisible(self.hwnd).as_bool() {
                bail!("请保持游戏窗口非最小化，可以被其他窗口遮挡");
            }
            let mut rect = RECT::default();
            GetClientRect(self.hwnd, &mut rect)?;
            if (rect.right, rect.bottom) != self.size {
                bail!("游戏窗口尺寸改变，停止");
            }
        }
        Ok(())
    }

    fn crop(&self, image: &Bgr) -> Result<Bgr> {
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        if image.width == width && image.height == height {
            return Ok(image.clone());
        }
        unsafe {
            let mut boxes = Vec::new();
            let mut wr = RECT::default();
            GetWindowRect(self.hwnd, &mut wr)?;
            boxes.push(wr);
            let mut dwm = RECT::default();
            if DwmGetWindowAttribute(
                self.hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut dwm as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
            {
                boxes.push(dwm);
            }
            let mut origin = POINT::default();
            let _ = ClientToScreen(self.hwnd, &mut origin);
            for b in boxes {
                let x = origin.x - b.left;
                let y = origin.y - b.top;
                if image.height == (b.bottom - b.top) as usize
                    && image.width == (b.right - b.left) as usize
                    && x >= 0
                    && y >= 0
                    && x as usize <= image.width.saturating_sub(width)
                    && y as usize <= image.height.saturating_sub(height)
                {
                    return Ok(image.crop(x as usize, y as usize, width, height));
                }
            }
        }
        bail!("窗口捕获尺寸不匹配 {}x{}", image.width, image.height);
    }

    fn printed(&self) -> Result<Bgr> {
        let (width, height) = self.size;
        unsafe {
            let dc = GetDC(Some(self.hwnd));
            let mem = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, width, height);
            let old = SelectObject(mem, bmp.into());
            let printed = PrintWindow(self.hwnd, mem, PRINT_WINDOW_FLAGS(3)).as_bool();
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut buf = vec![0u8; (width * height * 4) as usize];
            if printed {
                GetDIBits(mem, bmp, 0, height as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
            }
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(Some(self.hwnd), dc);
            if !printed {
                bail!("PrintWindow 失败");
            }
            let mut data = vec![0u8; (width * height * 3) as usize];
            for i in 0..(width * height) as usize {
                data[i * 3] = buf[i * 4];
                data[i * 3 + 1] = buf[i * 4 + 1];
                data[i * 3 + 2] = buf[i * 4 + 2];
            }
            Bgr::new(width as usize, height as usize, data)
        }
    }

    pub fn latest(&self) -> Result<Bgr> {
        self.validate()?;
        if self.control.is_some() {
            if let Some((stamp, frame)) = self.last.lock().unwrap().clone() {
                if stamp.elapsed() > Duration::from_secs(3) {
                    bail!("游戏帧已过期");
                }
                return self.checked(self.crop(&frame)?);
            }
        }
        self.frame()
    }

    pub fn frame(&self) -> Result<Bgr> {
        self.frame_timeout(Duration::from_millis(400))
    }

    pub fn frame_timeout(&self, timeout: Duration) -> Result<Bgr> {
        self.validate()?;
        let image = if self.control.is_none() {
            self.printed()?
        } else {
            let start = Instant::now();
            loop {
                if *self.closed.lock().unwrap() {
                    bail!("没有收到新的游戏帧");
                }
                if let Some((stamp, frame)) = self.last.lock().unwrap().clone() {
                    if stamp.elapsed() > Duration::from_secs(3) && start.elapsed() >= timeout {
                        bail!("游戏帧已过期");
                    }
                    if stamp >= start || start.elapsed() > timeout {
                        break self.crop(&frame)?;
                    }
                } else if start.elapsed() >= timeout {
                    bail!("没有收到新的游戏帧");
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        };
        self.checked(image)
    }

    fn checked(&self, image: Bgr) -> Result<Bgr> {
        let mut sample = Vec::new();
        for y in (0..image.height).step_by(16) {
            for x in (0..image.width).step_by(16) {
                sample.push(image.pixel(x, y)[0] as f32);
            }
        }
        let mean = sample.iter().sum::<f32>() / sample.len().max(1) as f32;
        let var = sample.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / sample.len().max(1) as f32;
        if var.sqrt() < 3.0 {
            bail!("捕获到空白画面");
        }
        Ok(image)
    }

    pub fn click(&self, x: i32, y: i32) -> Result<()> {
        self.validate()?;
        if !(0 <= x && x < self.size.0 && 0 <= y && y < self.size.1) {
            bail!("坐标超出客户区");
        }
        if !self.align_cursor {
            return self.send_click(x, y);
        }
        unsafe {
            for key in [1, 2, 4] {
                if GetAsyncKeyState(key) as u16 & 0x8000 != 0 {
                    bail!("鼠标正被使用，未移动光标");
                }
            }
            let mut original = POINT::default();
            GetCursorPos(&mut original)?;
            let mut dest = POINT { x, y };
            let _ = ClientToScreen(self.hwnd, &mut dest);
            SetCursorPos(dest.x, dest.y)?;
            std::thread::sleep(Duration::from_millis(80));
            let result = self.send_click(x, y);
            let mut now = POINT::default();
            let _ = GetCursorPos(&mut now);
            if now.x == dest.x && now.y == dest.y {
                let _ = SetCursorPos(original.x, original.y);
            }
            result
        }
    }

    fn send_click(&self, x: i32, y: i32) -> Result<()> {
        let point = LPARAM(((y as isize) << 16) | (x as isize & 0xffff));
        let post = |msg: u32, button: usize| -> Result<()> {
            unsafe {
                if self.sync {
                    let mut result = 0usize;
                    let _ = SendMessageTimeoutW(
                        self.hwnd,
                        msg,
                        WPARAM(button),
                        point,
                        SMTO_ABORTIFHUNG,
                        600,
                        Some(&mut result),
                    );
                } else {
                    PostMessageW(Some(self.hwnd), msg, WPARAM(button), point)?;
                }
            }
            Ok(())
        };
        post(WM_MOUSEMOVE, 0)?;
        std::thread::sleep(Duration::from_millis(160));
        self.validate()?;
        post(WM_LBUTTONDOWN, 1)?;
        std::thread::sleep(Duration::from_millis(240));
        if unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            let _ = post(WM_LBUTTONUP, 0);
        }
        Ok(())
    }
}

impl Drop for BackgroundWindow {
    fn drop(&mut self) {
        if let Some(control) = self.control.take() {
            let _ = control.stop();
        }
    }
}
