use crate::cake_detect::{Region, Target};
use crate::host::init_dpi;
use anyhow::{Result, bail};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    CreatePen, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetStockObject, HOLLOW_BRUSH, PS_SOLID, Rectangle, SelectObject,
    SetBkMode, SetTextColor, TextOutW, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, MSG, PostMessageW,
    PostQuitMessage, PostThreadMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SetTimer, SetWindowDisplayAffinity, ShowWindow,
    TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::w;

const CLASS_NAME: windows::core::PCWSTR = w!("WarpathCakeOverlay");
const WM_OVERLAY_UPDATE: u32 = WM_APP + 1;
const WM_OVERLAY_STOP: u32 = WM_APP + 2;
const OVERLAY_TIMER_ID: usize = 1;
const OVERLAY_TICK_MS: u32 = 20;

#[derive(Clone)]
struct OverlayBox {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    vy: f32,
    class_id: usize,
    label: String,
}

struct OverlayState {
    region: Region,
    boxes: Vec<OverlayBox>,
    captured: Instant,
}

static STATE: Mutex<Option<OverlayState>> = Mutex::new(None);
static PAINT: Mutex<Option<PaintCache>> = Mutex::new(None);

struct PaintCache {
    hdc: windows::Win32::Graphics::Gdi::HDC,
    bmp: windows::Win32::Graphics::Gdi::HBITMAP,
    bits: *mut core::ffi::c_void,
    width: i32,
    height: i32,
}

unsafe impl Send for PaintCache {}

pub struct CakeOverlay {
    hwnd: Arc<AtomicIsize>,
    thread_id: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CakeOverlay {
    pub fn start(region: Region) -> Result<Self> {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let thread_id = Arc::new(AtomicU32::new(0));
        let running = Arc::new(AtomicBool::new(true));
        *STATE.lock().expect("overlay lock") = Some(OverlayState {
            region,
            boxes: Vec::new(),
            captured: Instant::now(),
        });
        let thread_hwnd = hwnd.clone();
        let thread_tid = thread_id.clone();
        let thread_running = running.clone();
        let handle = thread::spawn(move || overlay_thread(region, thread_hwnd, thread_tid, thread_running));
        let started = Instant::now();
        while hwnd.load(Ordering::SeqCst) == 0 && started.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        if hwnd.load(Ordering::SeqCst) == 0 {
            running.store(false, Ordering::SeqCst);
            let tid = thread_id.load(Ordering::SeqCst);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_OVERLAY_STOP, WPARAM(0), LPARAM(0));
                }
            }
            let _ = handle.join();
            bail!("无法创建检测框窗口");
        }
        Ok(Self { hwnd, thread_id, running, thread: Some(handle) })
    }

    pub fn set_hidden(&self, hidden: bool) {
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(HWND(hwnd as *mut _), if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
        }
    }

    pub fn show(&self, targets: &[Target], captured: Instant) {
        let boxes = targets.iter().map(target_box).collect();
        if let Ok(mut guard) = STATE.lock() {
            if let Some(state) = guard.as_mut() {
                state.boxes = boxes;
                state.captured = captured;
            }
        }
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_OVERLAY_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for CakeOverlay {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_OVERLAY_STOP, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        *STATE.lock().expect("overlay lock") = None;
        release_paint_cache();
    }
}

fn target_box(target: &Target) -> OverlayBox {
    let (x, y, w, h) = target.bbox;
    OverlayBox {
        x,
        y,
        w: w.max(2),
        h: h.max(2),
        vy: target.fall_px_s(),
        class_id: target.class_id,
        label: format!("{} {:.0}%", target.class_name, target.match_score * 100.0),
    }
}

fn fallen_box(item: &OverlayBox, lag_s: f32, region_height: i32) -> Option<OverlayBox> {
    let dy = (item.vy * lag_s.clamp(0.0, 0.45)).round() as i32;
    let y = item.y + dy;
    if y >= region_height - 2 {
        return None;
    }
    Some(OverlayBox {
        y,
        h: item.h.min(region_height - y).max(2),
        ..item.clone()
    })
}

fn overlay_thread(region: Region, hwnd_slot: Arc<AtomicIsize>, thread_id: Arc<AtomicU32>, running: Arc<AtomicBool>) {
    init_dpi();
    thread_id.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    unsafe {
        let instance = match GetModuleHandleW(None) {
            Ok(instance) => instance,
            Err(_) => return,
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(overlay_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        let hwnd = match CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            CLASS_NAME,
            w!("蛋糕检测框"),
            WS_POPUP | WS_VISIBLE,
            region.left,
            region.top,
            region.width,
            region.height,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(_) => return,
        };
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(Some(hwnd), OVERLAY_TIMER_ID, OVERLAY_TICK_MS, None);
        paint_overlay(hwnd);
        hwnd_slot.store(hwnd.0 as isize, Ordering::SeqCst);
        let mut msg = MSG::default();
        while running.load(Ordering::SeqCst) {
            let result = GetMessageW(&mut msg, None, 0, 0);
            if result.0 <= 0 {
                break;
            }
            if msg.message == WM_OVERLAY_STOP {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hwnd_slot.store(0, Ordering::SeqCst);
        let _ = KillTimer(Some(hwnd), OVERLAY_TIMER_ID);
        let _ = DestroyWindow(hwnd);
    }
}

fn mark_alpha(buf: &mut [u8], width: i32, height: i32, x: i32, y: i32, w: i32, h: i32) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(width);
    let y1 = (y + h).min(height);
    for yy in y0..y1 {
        for xx in x0..x1 {
            let i = ((yy * width + xx) * 4) as usize;
            if i + 3 >= buf.len() {
                continue;
            }
            if buf[i] != 0 || buf[i + 1] != 0 || buf[i + 2] != 0 {
                buf[i + 3] = 255;
            }
        }
    }
}

fn class_color(class_id: usize) -> COLORREF {
    match class_id {
        1 => COLORREF(0x0000D7FF),
        2 => COLORREF(0x00FF50C8),
        3 => COLORREF(0x0050B4FF),
        _ => COLORREF(0x00C8C8C8),
    }
}

fn release_paint_cache() {
    if let Ok(mut guard) = PAINT.lock() {
        if let Some(cache) = guard.take() {
            unsafe {
                let _ = DeleteObject(cache.bmp.into());
                let _ = DeleteDC(cache.hdc);
            }
        }
    }
}

fn ensure_paint_cache(width: i32, height: i32) -> Option<()> {
    let mut guard = PAINT.lock().ok()?;
    if guard.as_ref().is_some_and(|cache| cache.width == width && cache.height == height) {
        return Some(());
    }
    if let Some(cache) = guard.take() {
        unsafe {
            let _ = DeleteObject(cache.bmp.into());
            let _ = DeleteDC(cache.hdc);
        }
    }
    unsafe {
        let hdc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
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
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(hdc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        SelectObject(hdc, bmp.into());
        *guard = Some(PaintCache { hdc, bmp, bits, width, height });
    }
    Some(())
}

fn paint_overlay(hwnd: HWND) {
    let (region, boxes, captured) = STATE
        .lock()
        .ok()
        .and_then(|guard| {
            guard.as_ref().map(|state| (state.region, state.boxes.clone(), state.captured))
        })
        .unwrap_or((Region { left: 0, top: 0, width: 0, height: 0 }, Vec::new(), Instant::now()));
    if region.width < 2 || region.height < 2 {
        return;
    }
    let lag = captured.elapsed().as_secs_f32();
    let boxes: Vec<OverlayBox> = boxes.iter().filter_map(|item| fallen_box(item, lag, region.height)).collect();
    if ensure_paint_cache(region.width, region.height).is_none() {
        return;
    }
    let Ok(guard) = PAINT.lock() else {
        return;
    };
    let Some(cache) = guard.as_ref() else {
        return;
    };
    unsafe {
        let pixels = (region.width * region.height) as usize;
        let buf = std::slice::from_raw_parts_mut(cache.bits as *mut u8, pixels * 4);
        buf.fill(0);
        let border = CreatePen(PS_SOLID, 2, COLORREF(0x004AA2D4));
        let old_pen = SelectObject(cache.hdc, border.into());
        let old_brush = SelectObject(cache.hdc, GetStockObject(HOLLOW_BRUSH));
        let _ = Rectangle(cache.hdc, 1, 1, region.width - 1, region.height - 1);
        let _ = SetBkMode(cache.hdc, TRANSPARENT);
        for item in &boxes {
            let color = class_color(item.class_id);
            let pen = CreatePen(PS_SOLID, 3, color);
            let prev = SelectObject(cache.hdc, pen.into());
            let _ = Rectangle(cache.hdc, item.x, item.y, item.x + item.w, item.y + item.h);
            let _ = SelectObject(cache.hdc, prev);
            let _ = DeleteObject(pen.into());
            let _ = SetTextColor(cache.hdc, color);
            let wide: Vec<u16> = item.label.encode_utf16().collect();
            let _ = TextOutW(cache.hdc, item.x, (item.y - 18).max(2), &wide);
        }
        let _ = SelectObject(cache.hdc, old_brush);
        let _ = SelectObject(cache.hdc, old_pen);
        let _ = DeleteObject(border.into());
        mark_alpha(buf, region.width, region.height, 0, 0, region.width, 3);
        mark_alpha(buf, region.width, region.height, 0, region.height - 3, region.width, 3);
        mark_alpha(buf, region.width, region.height, 0, 0, 3, region.height);
        mark_alpha(buf, region.width, region.height, region.width - 3, 0, 3, region.height);
        for item in &boxes {
            mark_alpha(buf, region.width, region.height, item.x, item.y, item.w, 4);
            mark_alpha(buf, region.width, region.height, item.x, item.y + item.h - 4, item.w, 4);
            mark_alpha(buf, region.width, region.height, item.x, item.y, 4, item.h);
            mark_alpha(buf, region.width, region.height, item.x + item.w - 4, item.y, 4, item.h);
            mark_alpha(buf, region.width, region.height, item.x, (item.y - 20).max(0), item.w.max(80), 20);
        }
        let dst = POINT { x: region.left, y: region.top };
        let size = SIZE { cx: region.width, cy: region.height };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(hwnd, None, Some(&dst), Some(&size), Some(cache.hdc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_OVERLAY_UPDATE | WM_TIMER => {
                paint_overlay(hwnd);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::target_box;
    use crate::cake_detect::Target;

    #[test]
    fn overlay_box_keeps_target_rect() {
        let target = Target {
            x: 40,
            y: 50,
            vx: 0.0,
            vy: 8.0,
            bbox: (10, 20, 30, 40),
            class_id: 1,
            class_name: "高价值".into(),
            match_score: 0.81,
            mobile: true,
        };
        let item = target_box(&target);
        assert_eq!((item.x, item.y, item.w, item.h), (10, 20, 30, 40));
        assert!(item.label.contains("高价值"));
        let fallen = super::fallen_box(&item, 0.10, 400).expect("box still visible");
        assert_eq!(fallen.x, 10);
        assert!(fallen.y >= 70 && fallen.y <= 76, "fallen y={}", fallen.y);
    }
}
