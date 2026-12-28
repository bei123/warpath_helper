use crate::background::BackgroundWindow;
use crate::control::stop_requested;
use crate::frame::Bgr;
use anyhow::{Result, bail};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetThreadDesktop, GetUserObjectInformationW,
    OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput, mouse_event,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetClientRect, GetClipCursor, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_RESTORE, SW_SHOW, SetCursorPos, SetForegroundWindow, SetProcessDPIAware, ShowWindow,
};

pub struct Host {
    pub hwnd: HWND,
    pub bounds: [i32; 4],
    pub background: Option<BackgroundWindow>,
    pub background_input: bool,
}

unsafe impl Send for Host {}
unsafe impl Sync for Host {}

static HOST: Mutex<Option<Host>> = Mutex::new(None);

pub fn init_dpi() {
    unsafe {
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).0.is_null() {
            let _ = SetProcessDPIAware();
        }
    }
}

pub fn with_host<T>(f: impl FnOnce(&mut Host) -> T) -> T {
    let mut guard = HOST.lock().expect("host lock");
    f(guard.as_mut().expect("host not initialized"))
}

pub fn set_host(host: Host) {
    *HOST.lock().expect("host lock") = Some(host);
}

impl Host {
    pub fn new(hwnd: HWND) -> Result<Self> {
        let mut host = Self { hwnd, bounds: [0; 4], background: None, background_input: false };
        host.bounds = host.read_geometry()?;
        Ok(host)
    }

    fn read_geometry(&self) -> Result<[i32; 4]> {
        unsafe {
            let mut p = POINT::default();
            let mut r = RECT::default();
            if !ClientToScreen(self.hwnd, &mut p).as_bool() || GetClientRect(self.hwnd, &mut r).is_err() {
                bail!("无法读取窗口");
            }
            Ok([p.x, p.y, r.right, r.bottom])
        }
    }

    pub fn check(&self) -> Result<()> {
        if stop_requested() {
            bail!("已停止");
        }
        unsafe {
            if GetAsyncKeyState(121) as u16 & 0x8000 != 0 {
                bail!("F10 已停止");
            }
        }
        Ok(())
    }

    fn live_bounds(&self) -> Result<[i32; 4]> {
        if self.background_input {
            return Ok(self.bounds);
        }
        let live = self.geometry()?;
        if live[2] != self.bounds[2] || live[3] != self.bounds[3] {
            bail!("窗口大小发生变化");
        }
        Ok(live)
    }

    pub fn wait(&self, seconds: f64) -> Result<()> {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            self.check()?;
            if Instant::now() >= end {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn geometry(&self) -> Result<[i32; 4]> {
        self.check()?;
        self.read_geometry()
    }

    pub fn capture(&self) -> Result<Bgr> {
        if let Some(bg) = &self.background {
            self.check()?;
            return bg.frame();
        }
        let bounds = self.live_bounds()?;
        grab_screen(bounds[0], bounds[1], bounds[2], bounds[3])
    }

    pub fn capture_latest(&self) -> Result<Bgr> {
        if let Some(bg) = &self.background {
            self.check()?;
            return bg.latest();
        }
        self.capture()
    }

    pub fn capture_timeout(&self, timeout_ms: u64) -> Result<Bgr> {
        if let Some(bg) = &self.background {
            self.check()?;
            return bg.frame_timeout(Duration::from_millis(timeout_ms.max(1)));
        }
        self.capture()
    }

    pub fn locate(&self) -> Result<(i32, i32)> {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p)?;
            let bounds = self.live_bounds()?;
            let x = p.x - bounds[0];
            let y = p.y - bounds[1];
            if !(0 <= x && x < bounds[2] && 0 <= y && y < bounds[3]) {
                bail!("鼠标在游戏窗口外");
            }
            Ok((x, y))
        }
    }

    fn sample(&self, pos: (i32, i32), radius: (i32, i32)) -> Result<Bgr> {
        if self.background_input {
            if let Some(bg) = &self.background {
                self.check()?;
                let frame = bg.frame()?;
                return Ok(frame.crop_i(pos.0 - radius.0, pos.1 - radius.1, pos.0 + radius.0, pos.1 + radius.1));
            }
        }
        let bounds = self.live_bounds()?;
        let left = bounds[0] + (pos.0 - radius.0).max(0);
        let top = bounds[1] + (pos.1 - radius.1).max(0);
        let right = bounds[0] + (pos.0 + radius.0).min(bounds[2]);
        let bottom = bounds[1] + (pos.1 + radius.1).min(bounds[3]);
        grab_screen(left, top, right - left, bottom - top)
    }

    pub fn mark(&self, pos: (i32, i32), radius: (i32, i32)) -> Result<Vec<u8>> {
        let im = self.sample(pos, radius)?;
        if channel_stddev(&im) < 8.0 {
            bail!("截图缺少可辨识特征，请检查截图是否黑屏或选择有文字的区域");
        }
        Ok(im.data)
    }

    pub fn matches_mark(&self, pos: (i32, i32), radius: (i32, i32), pixels: &[u8]) -> Result<bool> {
        let im = self.sample(pos, radius)?;
        if im.data.len() != pixels.len() {
            return Ok(false);
        }
        let mut sum = [0u64; 3];
        let mut changed = 0usize;
        let n = im.width * im.height;
        for i in 0..n {
            let mut max_diff = 0u8;
            for c in 0..3 {
                let d = im.data[i * 3 + c].abs_diff(pixels[i * 3 + c]);
                sum[c] += d as u64;
                max_diff = max_diff.max(d);
            }
            if max_diff > 36 {
                changed += 1;
            }
        }
        let mean_ok = sum.iter().all(|s| (*s as f32 / n as f32) <= 7.0);
        Ok(mean_ok && (changed as f32) <= n as f32 * 0.015)
    }

    pub fn move_checked(&self, pos: (i32, i32)) -> Result<(i32, i32)> {
        let start = self.live_bounds()?;
        if !(0 <= pos.0 && pos.0 < start[2] && 0 <= pos.1 && pos.1 < start[3]) {
            bail!("目标超出窗口 {:?}", pos);
        }
        unsafe {
            let mut p = POINT::default();
            for delay in [0.04, 0.08, 0.15] {
                let bounds = self.live_bounds()?;
                let dest = (bounds[0] + pos.0, bounds[1] + pos.1);
                set_cursor_pos(dest.0, dest.1)?;
                self.wait(delay)?;
                GetCursorPos(&mut p)?;
                if (p.x - dest.0).abs().max((p.y - dest.1).abs()) <= 2
                    && 0 <= p.x - bounds[0]
                    && p.x - bounds[0] < bounds[2]
                    && 0 <= p.y - bounds[1]
                    && p.y - bounds[1] < bounds[3]
                {
                    return Ok((p.x, p.y));
                }
            }
            let mut clip = RECT::default();
            let _ = GetClipCursor(&mut clip);
            let bounds = self.live_bounds().unwrap_or(self.bounds);
            let dest = (bounds[0] + pos.0, bounds[1] + pos.1);
            bail!("鼠标定位失败，目标屏幕坐标 {:?}，实际 {:?}", dest, (p.x, p.y));
        }
    }

    pub fn perform(&self, pos: (i32, i32), radius: (i32, i32), pixels: &[u8]) -> Result<()> {
        if !self.matches_mark(pos, radius, pixels)? {
            bail!("操作区域不匹配，停止");
        }
        if self.background_input {
            if let Some(bg) = &self.background {
                self.check()?;
                return bg.click(pos.0, pos.1);
            }
        }
        self.move_checked(pos)?;
        self.check()?;
        unsafe { mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0) };
        let result = self.wait(0.09);
        unsafe { mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0) };
        result
    }

    pub fn click_client(&self, x: i32, y: i32) -> Result<()> {
        self.click_client_hold(x, y, 40, 90)
    }

    pub fn click_client_fast(&self, x: i32, y: i32) -> Result<()> {
        self.click_client_hold(x, y, 12, 38)
    }

    fn click_client_hold(&self, x: i32, y: i32, move_ms: u64, hold_ms: u64) -> Result<()> {
        self.check()?;
        let bounds = self.read_geometry()?;
        if !(0 <= x && x < bounds[2] && 0 <= y && y < bounds[3]) {
            bail!("目标超出窗口 {:?}", (x, y));
        }
        let screen_x = bounds[0] + x;
        let screen_y = bounds[1] + y;
        set_cursor_pos(screen_x, screen_y)?;
        send_mouse_at(screen_x, screen_y, MOUSEEVENTF_MOVE)?;
        std::thread::sleep(Duration::from_millis(move_ms));
        self.check()?;
        let mut actual = POINT::default();
        unsafe { GetCursorPos(&mut actual)? };
        if (actual.x - screen_x).abs().max((actual.y - screen_y).abs()) > 3 {
            set_cursor_pos(screen_x, screen_y)?;
            send_mouse_at(screen_x, screen_y, MOUSEEVENTF_MOVE)?;
            std::thread::sleep(Duration::from_millis(20));
            unsafe { GetCursorPos(&mut actual)? };
            if (actual.x - screen_x).abs().max((actual.y - screen_y).abs()) > 3 {
                bail!("鼠标定位失败，目标屏幕坐标 {:?}，实际 {:?}", (screen_x, screen_y), (actual.x, actual.y));
            }
        }
        send_mouse_at(screen_x, screen_y, MOUSEEVENTF_LEFTDOWN)?;
        std::thread::sleep(Duration::from_millis(hold_ms));
        send_mouse_at(screen_x, screen_y, MOUSEEVENTF_LEFTUP)?;
        Ok(())
    }
}

fn send_mouse_at(
    x: i32,
    y: i32,
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
) -> Result<()> {
    let (dx, dy) = unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        let dx = ((x - vx) as i64 * 65535 / (vw as i64 - 1).max(1)) as i32;
        let dy = ((y - vy) as i64 * 65535 / (vh as i64 - 1).max(1)) as i32;
        (dx, dy)
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags | MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        bail!("SendInput 失败");
    }
    Ok(())
}

fn channel_stddev(im: &Bgr) -> f32 {
    let n = (im.width * im.height) as f32;
    if n == 0.0 {
        return 0.0;
    }
    let mut max_std: f32 = 0.0;
    for c in 0..3 {
        let mean = (0..im.width * im.height).map(|i| im.data[i * 3 + c] as f32).sum::<f32>() / n;
        let var = (0..im.width * im.height)
            .map(|i| {
                let d = im.data[i * 3 + c] as f32 - mean;
                d * d
            })
            .sum::<f32>()
            / n;
        max_std = max_std.max(var.sqrt());
    }
    max_std
}

pub fn grab_screen(x: i32, y: i32, w: i32, h: i32) -> Result<Bgr> {
    if w <= 0 || h <= 0 {
        bail!("empty capture");
    }
    unsafe {
        let hdc = GetDC(None);
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp.into());
        let blit = BitBlt(mem, 0, 0, w, h, Some(hdc), x, y, SRCCOPY);
        let mut info = BITMAPINFO {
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
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        if blit.is_ok() {
            GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, hdc);
        blit?;
        let mut data = vec![0u8; (w * h * 3) as usize];
        for i in 0..(w * h) as usize {
            data[i * 3] = buf[i * 4];
            data[i * 3 + 1] = buf[i * 4 + 1];
            data[i * 3 + 2] = buf[i * 4 + 2];
        }
        Bgr::new(w as usize, h as usize, data)
    }
}

pub fn window_title(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

pub fn foreground_window() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn activate_window(hwnd: HWND) -> Result<()> {
    if foreground_window() == hwnd {
        return Ok(());
    }
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let foreground = GetForegroundWindow();
        let mut current_tid = 0u32;
        let mut target_tid = 0u32;
        let foreground_tid = GetWindowThreadProcessId(foreground, Some(&mut current_tid));
        let target_tid_raw = GetWindowThreadProcessId(hwnd, Some(&mut target_tid));
        let this_tid = GetCurrentThreadId();
        if foreground_tid != 0 && foreground_tid != target_tid_raw {
            let _ = AttachThreadInput(this_tid, foreground_tid, true);
            let _ = AttachThreadInput(this_tid, target_tid_raw, true);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if foreground_tid != 0 && foreground_tid != target_tid_raw {
            let _ = AttachThreadInput(this_tid, target_tid_raw, false);
            let _ = AttachThreadInput(this_tid, foreground_tid, false);
        }
    }
    for _ in 0..10 {
        if foreground_window() == hwnd {
            return Ok(());
        }
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    bail!("无法将战火勋章窗口切到前台");
}

pub fn wait_for_foreground(hwnd: HWND, seconds: u64) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < deadline {
        if stop_requested() {
            bail!("已停止");
        }
        if foreground_window() == hwnd {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    bail!("请切到游戏");
}

pub fn process_elevated(pid: u32) -> Option<bool> {
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        if OpenProcessToken(proc, TOKEN_QUERY, &mut token).is_err() {
            let _ = CloseHandle(proc);
            return None;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        );
        let _ = CloseHandle(token);
        let _ = CloseHandle(proc);
        ok.ok().map(|_| elevation.TokenIsElevated != 0)
    }
}

fn elevation_label(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "已提升",
        Some(false) => "未提升",
        None => "无法查询",
    }
}

pub fn click_access_message() -> &'static str {
    "游戏正在以管理员权限运行，当前助手权限较低，无法移动鼠标或点击。请关闭游戏和启动器后用普通权限重新打开游戏，或以管理员身份重新启动助手。"
}

pub fn ensure_click_access(hwnd: HWND) -> Result<()> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let game = process_elevated(pid);
        let own = process_elevated(GetCurrentProcessId());
        crate::logln!(
            "游戏 PID {pid} 权限 {}，助手权限 {}",
            elevation_label(game),
            elevation_label(own)
        );
        if game == Some(true) && own == Some(false) {
            bail!("{}", click_access_message());
        }
    }
    Ok(())
}

fn set_cursor_pos(x: i32, y: i32) -> Result<()> {
    unsafe {
        if let Err(err) = SetCursorPos(x, y) {
            if err.code() == E_ACCESSDENIED {
                bail!("{}", click_access_message());
            }
            bail!("SetCursorPos ({x}, {y}) 失败，{err}");
        }
    }
    Ok(())
}

pub fn probe_access(game: bool, hwnd: HWND) -> Result<()> {
    unsafe {
        if game {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let target = process_elevated(pid);
            let own = process_elevated(GetCurrentProcessId());
            crate::logln!(
                "游戏 PID {pid} 权限 {}，助手权限 {}",
                elevation_label(target),
                elevation_label(own)
            );
            if target == Some(true) && own == Some(false) {
                crate::logln!("{}", click_access_message());
            }
        }
        let stage = if game { "游戏前台" } else { "切换前" };
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            crate::logln!("{stage} 无法读鼠标");
        } else if SetCursorPos(pt.x, pt.y).is_err() {
            crate::logln!("{stage} 原位定位失败");
        } else {
            crate::logln!("{stage} 原位定位成功");
        }
        let desk = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)?;
        let current = GetThreadDesktop(GetCurrentThreadId())?;
        crate::logln!("当前桌面 {} 输入桌面 {}", desktop_name(current), desktop_name(desk));
        let _ = CloseDesktop(desk);
    }
    Ok(())
}

unsafe fn desktop_name(handle: windows::Win32::System::StationsAndDesktops::HDESK) -> String {
    let mut name = [0u16; 256];
    let mut size = 0u32;
    if unsafe {
        GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(handle.0),
            UOI_NAME,
            Some(name.as_mut_ptr() as *mut _),
            (name.len() * 2) as u32,
            Some(&mut size),
        )
    }
    .is_ok()
    {
        let n = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..n])
    } else {
        "未知".into()
    }
}
