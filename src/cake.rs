use crate::cake_capture::CakeGrabber;
use crate::cake_detect::{
    CLASS_NAMES, CakeDetector, CakeTemplate, DetectorConfig, Region, Target, make_template, template_too_large,
};
use crate::cake_overlay::CakeOverlay;
use crate::control::{claim_cake_instance, claim_game_instance, stop_requested, watch_ui_stdin};
use crate::frame::{Bgr, load_bgr, save_png};
use crate::host::{grab_screen, init_dpi};
use crate::paths::project_root;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreatePen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT, PS_SOLID,
    Rectangle, SelectObject, SetBkMode, SetTextColor, TextOutW, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, ReleaseCapture,
    SendInput, SetCapture,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetSystemMetrics, IDC_CROSS, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetForegroundWindow, ShowWindow,
    TranslateMessage, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::core::w;

const CLASS_NAME: windows::core::PCWSTR = w!("WarpathCakeSelect");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CakeConfig {
    #[serde(default = "default_interval")]
    pub interval_ms: u64,
    #[serde(default = "default_lead")]
    pub lead: f32,
    #[serde(default = "default_hold")]
    pub hold_ms: u64,
    #[serde(default = "default_threshold")]
    pub match_threshold: f32,
    #[serde(default)]
    pub largest_only: bool,
    #[serde(default)]
    pub region: Option<RegionConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegionConfig {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

fn default_interval() -> u64 { 8 }
fn default_lead() -> f32 { 1.15 }
fn default_hold() -> u64 { 4 }
fn default_threshold() -> f32 { 0.62 }

impl Default for CakeConfig {
    fn default() -> Self {
        Self {
            interval_ms: default_interval(),
            lead: default_lead(),
            hold_ms: default_hold(),
            match_threshold: default_threshold(),
            largest_only: false,
            region: None,
        }
    }
}

pub struct CakeArgs {
    pub watch: bool,
    pub click: bool,
    pub select: bool,
    pub template: Option<u8>,
    pub image: Option<PathBuf>,
}

pub fn run(args: CakeArgs) -> Result<()> {
    init_dpi();
    if args.select {
        let Some(region) = select_region("框选蛋糕出现的游戏区域，松开确认 · Esc 取消")? else {
            crate::logln!("已取消框选");
            return Ok(());
        };
        let mut config = load_config();
        config.region = Some(RegionConfig {
            left: region.left,
            top: region.top,
            width: region.width,
            height: region.height,
        });
        save_config(&config)?;
        crate::logln!("CAKE_REGION {} {} {} {}", region.left, region.top, region.width, region.height);
        return Ok(());
    }
    if let Some(index) = args.template {
        if !(1..=3).contains(&index) {
            bail!("蛋糕模板编号只能是 1/2/3");
        }
        let Some(region) = select_region(&format!("贴边框选一个完整的「{}」蛋糕，不要带背景 · Esc 取消", CLASS_NAMES[(index - 1) as usize]))? else {
            crate::logln!("已取消截取");
            return Ok(());
        };
        std::thread::sleep(Duration::from_millis(60));
        let image = grab_region(region)?;
        if image.width < 12 || image.height < 12 {
            bail!("截取范围太小，请把蛋糕完整框进去");
        }
        if template_too_large(image.width, image.height) {
            bail!("模板太大 {}x{}，请只框一颗蛋糕", image.width, image.height);
        }
        let path = template_path(index);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        save_png(&image, &path)?;
        crate::logln!("已保存{}模板 {}x{}", CLASS_NAMES[(index - 1) as usize], image.width, image.height);
        return Ok(());
    }
    if let Some(path) = args.image {
        let frame = load_bgr(&path)?;
        let templates = load_templates()?;
        let region = Region { left: 0, top: 0, width: frame.width as i32, height: frame.height as i32 };
        let mut detector = CakeDetector::new(region, DetectorConfig {
            match_threshold: load_config().match_threshold,
            lead: load_config().lead,
            templates,
        });
        let started = Instant::now();
        let targets = detector.detect(&frame, false);
        report_targets(&targets, false, started.elapsed().as_secs_f32() * 1000.0);
        for item in &targets {
            crate::logln!(
                "T{} {:.3} at {},{} {}x{} mobile={}",
                item.class_id,
                item.match_score,
                item.bbox.0,
                item.bbox.1,
                item.bbox.2,
                item.bbox.3,
                item.mobile
            );
        }
        return Ok(());
    }

    claim_cake_instance()?;
    claim_game_instance()?;
    watch_ui_stdin();
    let config = load_config();
    let region = config.region.as_ref().map(|item| Region {
        left: item.left,
        top: item.top,
        width: item.width,
        height: item.height,
    }).context("请先框选蛋糕出现的游戏区域")?;
    if region.width < 8 || region.height < 8 {
        bail!("检测区域太小");
    }
    let templates = load_templates()?;
    if templates.is_empty() {
        bail!("请先截取至少一种蛋糕模板");
    }
    let mut detector = CakeDetector::new(region, DetectorConfig {
        match_threshold: config.match_threshold,
        lead: config.lead,
        templates,
    });
    let click_window = || {
        let hwnd = crate::background::locate_game().context("请先打开战火勋章")?;
        crate::host::ensure_click_access(hwnd)?;
        Ok::<_, anyhow::Error>(hwnd)
    };
    let mut window = if args.click { Some(click_window()?) } else { None };
    let mut grabber = CakeGrabber::new(region)?;
    let overlay = match CakeOverlay::start(region) {
        Ok(overlay) => Some(overlay),
        Err(err) => {
            crate::logln!("检测框未能显示：{err}");
            None
        }
    };
    struct TimerGuard;
    impl Drop for TimerGuard {
        fn drop(&mut self) { set_timer_resolution(false); }
    }
    set_timer_resolution(true);
    let _timer = TimerGuard;
    let mut retry = crate::recovery::Recovery::default();
    crate::logln!(
        "开始识别蛋糕区域 {}x{}，{}。按 F8 暂停点击，F9 或停止结束",
        region.width,
        region.height,
        if args.click { "匹配后会点击" } else { "只识别不点击" }
    );
    let mut tracker = ClickTracker::default();
    let mut last_click = Instant::now() - Duration::from_secs(1);
    let mut clicking = args.click;
    let mut f8_was = false;
    let mut last_targets = Vec::new();
    let mut last_captured = Instant::now();
    let mut last_ms = 0.0f32;
    loop {
        if stop_requested() || f_held(0x78) {
            crate::logln!("已停止");
            return Ok(());
        }
        let f8 = f_held(0x77);
        if f8 && !f8_was {
            if clicking {
                clicking = false;
            } else {
                match click_window() {
                    Ok(hwnd) => {
                        window = Some(hwnd);
                        clicking = true;
                    }
                    Err(err) => crate::logln!("无法恢复点击：{err}"),
                }
            }
            crate::logln!("{}", if clicking { "已开始点击" } else { "已暂停点击" });
        }
        f8_was = f8;
        if !grabber.using_dxgi() {
            if let Some(overlay) = overlay.as_ref() {
                overlay.set_hidden(true);
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let grabbed = grabber.grab_frame();
        if !grabber.using_dxgi() {
            if let Some(overlay) = overlay.as_ref() {
                overlay.set_hidden(false);
            }
        }
        let grabbed = match grabbed {
            Ok(frame) if frame.fresh || frame.captured.elapsed() < Duration::from_secs(3) => frame,
            result => {
                let err = result.err().unwrap_or_else(|| anyhow::anyhow!("截图已过期"));
                if !args.watch { return Err(err); }
                clicking = false;
                tracker = ClickTracker::default();
                last_targets.clear();
                retry.pause("蛋糕截图，已暂停点击", err, || f_held(0x78))?;
                grabber = loop {
                    match CakeGrabber::new(region) {
                        Ok(next) => break next,
                        Err(err) => retry.pause("重建蛋糕截图", err, || f_held(0x78))?,
                    }
                };
                continue;
            }
        };
        if grabbed.fresh { retry.reset(); }
        if !grabbed.fresh {
            if let Some(overlay) = overlay.as_ref() {
                overlay.show(&last_targets, last_captured);
            }
            report_targets(&last_targets, clicking, last_ms);
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let captured = grabbed.captured;
        last_captured = captured;
        let detect_started = Instant::now();
        let targets = detector.detect(&grabbed.image, true);
        let detect_ms = detect_started.elapsed().as_secs_f32() * 1000.0;
        if clicking && window != Some(crate::host::foreground_window()) {
            clicking = false;
            tracker = ClickTracker::default();
            crate::logln!("游戏窗口已离开前台，点击已暂停。确认区域后按 F8 恢复");
        }
        if clicking {
            click_round(&region, &targets, &config, &mut tracker, &mut last_click, captured)?;
        }
        if let Some(overlay) = overlay.as_ref() {
            overlay.show(&targets, captured);
        }
        report_targets(&targets, clicking, detect_ms);
        last_targets = targets;
        last_ms = detect_ms;
        if !clicking {
            std::thread::sleep(Duration::from_millis(4));
        }
        if !args.watch {
            return Ok(());
        }
    }
}

fn report_targets(targets: &[Target], clicking: bool, detect_ms: f32) {
    let high = targets.iter().filter(|item| item.class_id == 1).count();
    let mid = targets.iter().filter(|item| item.class_id == 2).count();
    let low = targets.iter().filter(|item| item.class_id == 3).count();
    crate::logln!(
        "CAKE {{\"high\":{high},\"mid\":{mid},\"low\":{low},\"clicking\":{clicking},\"count\":{},\"ms\":{detect_ms:.0}}}",
        targets.len()
    );
}

fn click_round(region: &Region, targets: &[Target], config: &CakeConfig, tracker: &mut ClickTracker, last_click: &mut Instant, captured: Instant) -> Result<()> {
    let interval = Duration::from_millis(config.interval_ms.max(3));
    if last_click.elapsed() < interval {
        return Ok(());
    }
    let mut clicked = false;
    let gap = Duration::from_millis(config.interval_ms.max(config.hold_ms).max(8));
    for target in pick_targets(region, targets, config.largest_only) {
        if click_target(region, &target, config, tracker, captured)? {
            clicked = true;
            std::thread::sleep(gap);
        }
    }
    if clicked {
        *last_click = Instant::now();
    }
    Ok(())
}

fn pick_targets(region: &Region, targets: &[Target], largest_only: bool) -> Vec<Target> {
    let targets: Vec<Target> = targets.iter().filter(|item| region.contains(item.x, item.y)).cloned().collect();
    if targets.is_empty() {
        return targets;
    }
    let mut high: Vec<_> = targets
        .iter()
        .filter(|item| item.points() == 6 && (item.mobile || item.match_score >= 0.55))
        .cloned()
        .collect();
    if !high.is_empty() {
        high.sort_by(|a, b| b.y.cmp(&a.y).then(b.match_score.total_cmp(&a.match_score)));
        return high;
    }
    let rest: Vec<_> = targets.into_iter().filter(|item| item.points() < 6).collect();
    if rest.is_empty() {
        return rest;
    }
    let best = rest.iter().map(|item| item.points()).max().unwrap_or(0);
    let mut chosen: Vec<_> = rest.into_iter().filter(|item| item.points() == best).collect();
    chosen.sort_by(|a, b| b.y.cmp(&a.y).then(b.match_score.total_cmp(&a.match_score)));
    if largest_only {
        chosen.truncate(1);
    }
    chosen
}

fn click_target(region: &Region, target: &Target, config: &CakeConfig, tracker: &mut ClickTracker, captured: Instant) -> Result<bool> {
    let lag = captured.elapsed().as_secs_f32() + (config.hold_ms.max(1) as f32) / 1000.0;
    let (aim_x, aim_y) = target.aim(config.lead, lag);
    let (x, y) = region.clamp(aim_x, aim_y);
    if !region.contains(x, y) {
        return Ok(false);
    }
    let (mx, my) = cursor_pos()?;
    if mx <= 2 && my <= 2 {
        bail!("紧急停止：鼠标在左上角");
    }
    let (_, _, bw, bh) = target.bbox;
    let mut cooldown = (config.interval_ms.max(8) as f32) / 1000.0;
    let mut min_dist = (bw.min(bh) / 3).max(18);
    if target.points() == 6 {
        cooldown = (cooldown * 0.5).max(0.004);
        min_dist = (min_dist / 2).max(14);
    }
    if !tracker.allow(x, y, cooldown, min_dist) {
        return Ok(false);
    }
    click_screen(x, y, config.hold_ms.max(1))?;
    tracker.mark(x, y, (bw.min(bh) / 2).max(20), if target.points() == 6 { 0.12 } else { 0.18 });
    Ok(true)
}

fn click_screen(x: i32, y: i32, hold_ms: u64) -> Result<()> {
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y)?;
        send_mouse(MOUSEEVENTF_LEFTDOWN)?;
        std::thread::sleep(Duration::from_millis(hold_ms));
        send_mouse(MOUSEEVENTF_LEFTUP)?;
    }
    Ok(())
}

fn send_mouse(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> Result<()> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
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

fn set_timer_resolution(enable: bool) {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(period: u32) -> u32;
        fn timeEndPeriod(period: u32) -> u32;
    }
    unsafe {
        if enable {
            let _ = timeBeginPeriod(1);
        } else {
            let _ = timeEndPeriod(1);
        }
    }
}

fn cursor_pos() -> Result<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt)?;
        Ok((pt.x, pt.y))
    }
}

fn f_held(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

pub fn grab_region(region: Region) -> Result<Bgr> {
    CakeGrabber::new(region)?.grab().or_else(|_| grab_screen(region.left, region.top, region.width, region.height))
}

pub fn templates_dir() -> PathBuf {
    project_root().join("cake_templates")
}

pub fn template_path(index: u8) -> PathBuf {
    templates_dir().join(format!("{index}.png"))
}

pub fn config_path() -> PathBuf {
    project_root().join("cake_config.json")
}

pub fn load_config() -> CakeConfig {
    let path = config_path();
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

pub fn save_config(config: &CakeConfig) -> Result<()> {
    std::fs::write(config_path(), serde_json::to_string_pretty(config)?)?;
    Ok(())
}

pub fn load_templates() -> Result<Vec<CakeTemplate>> {
    let mut loaded = Vec::new();
    for (index, name) in CLASS_NAMES.iter().enumerate() {
        let path = template_path((index + 1) as u8);
        if !path.exists() {
            continue;
        }
        let image = load_bgr(&path)?;
        loaded.push(make_template(name, index + 1, image));
    }
    Ok(loaded)
}

struct SelectState {
    start: Option<(i32, i32)>,
    current: (i32, i32),
    result: Option<Region>,
    done: bool,
    origin: (i32, i32),
    hint: String,
}

static SELECT: Mutex<Option<SelectState>> = Mutex::new(None);

pub fn select_region(hint: &str) -> Result<Option<Region>> {
    let _ = hint;
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        *SELECT.lock().expect("select lock") = Some(SelectState {
            start: None,
            current: (0, 0),
            result: None,
            done: false,
            origin: (left, top),
            hint: hint.to_string(),
        });
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(select_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_CROSS)?,
            hbrBackground: CreateSolidBrush(COLORREF(0x00000000)),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            CLASS_NAME,
            w!("框选区域"),
            WS_POPUP | WS_VISIBLE,
            left,
            top,
            width,
            height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = windows::Win32::UI::WindowsAndMessaging::SetLayeredWindowAttributes(hwnd, COLORREF(0), 70, windows::Win32::UI::WindowsAndMessaging::LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let mut msg = MSG::default();
        loop {
            let done = SELECT.lock().expect("select lock").as_ref().is_none_or(|state| state.done);
            if done {
                break;
            }
            if windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(hwnd);
        Ok(SELECT.lock().expect("select lock").take().and_then(|state| state.result))
    }
}

unsafe extern "system" fn select_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_point(lparam);
                if let Some(state) = SELECT.lock().expect("select lock").as_mut() {
                    state.start = Some((x, y));
                    state.current = (x, y);
                }
                let _ = SetCapture(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, true);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if wparam.0 & 1 != 0 {
                    let (x, y) = lparam_point(lparam);
                    if let Some(state) = SELECT.lock().expect("select lock").as_mut() {
                        state.current = (x, y);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                if let Some(state) = SELECT.lock().expect("select lock").as_mut() {
                    if let Some((x1, y1)) = state.start {
                        let (x2, y2) = lparam_point(lparam);
                        let left = x1.min(x2);
                        let top = y1.min(y2);
                        let width = (x2 - x1).abs();
                        let height = (y2 - y1).abs();
                        if width >= 8 && height >= 8 {
                            state.result = Some(Region {
                                left: state.origin.0 + left,
                                top: state.origin.1 + top,
                                width,
                                height,
                            });
                        }
                    }
                    state.done = true;
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_KEYDOWN if wparam.0 == 27 => {
                if let Some(state) = SELECT.lock().expect("select lock").as_mut() {
                    state.done = true;
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let brush = CreateSolidBrush(COLORREF(0x00000000));
                let _ = FillRect(hdc, &ps.rcPaint, brush);
                let _ = DeleteObject(brush.into());
                let (hint, start, current) = SELECT
                    .lock()
                    .expect("select lock")
                    .as_ref()
                    .map(|state| (state.hint.clone(), state.start, state.current))
                    .unwrap_or_else(|| (String::new(), None, (0, 0)));
                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));
                let wide: Vec<u16> = hint.encode_utf16().collect();
                let _ = TextOutW(hdc, 48, 36, &wide);
                if let Some((x1, y1)) = start {
                    let pen = CreatePen(PS_SOLID, 2, COLORREF(0x0088FF00));
                    let old = SelectObject(hdc, pen.into());
                    let _ = Rectangle(hdc, x1.min(current.0), y1.min(current.1), x1.max(current.0), y1.max(current.1));
                    let _ = SelectObject(hdc, old);
                    let _ = DeleteObject(pen.into());
                }
                let _ = EndPaint(hwnd, &ps);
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

fn lparam_point(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as i16) as i32;
    let y = ((lparam.0 >> 16) as i16) as i32;
    (x, y)
}

#[derive(Default)]
struct ClickTracker {
    last: Vec<(i32, i32, Instant)>,
    zones: Vec<(i32, i32, i32, Instant)>,
}

impl ClickTracker {
    fn allow(&mut self, x: i32, y: i32, cooldown: f32, min_dist: i32) -> bool {
        let now = Instant::now();
        self.zones.retain(|zone| zone.3 > now);
        if self.zones.iter().any(|zone| {
            let dx = x - zone.0;
            let dy = y - zone.1;
            dx * dx + dy * dy <= zone.2 * zone.2
        }) {
            return false;
        }
        self.last.retain(|item| now.duration_since(item.2).as_secs_f32() < cooldown * 4.0);
        if self.last.iter().any(|item| {
            let dx = x - item.0;
            let dy = y - item.1;
            dx * dx + dy * dy <= min_dist * min_dist && now.duration_since(item.2).as_secs_f32() < cooldown
        }) {
            return false;
        }
        self.last.push((x, y, now));
        true
    }

    fn mark(&mut self, x: i32, y: i32, radius: i32, hold_s: f32) {
        self.zones.push((x, y, radius, Instant::now() + Duration::from_secs_f32(hold_s)));
    }
}

pub fn detect_image(path: &Path) -> Result<Vec<Target>> {
    let frame = load_bgr(path)?;
    let templates = load_templates()?;
    let region = Region { left: 0, top: 0, width: frame.width as i32, height: frame.height as i32 };
    let config = load_config();
    let mut detector = CakeDetector::new(region, DetectorConfig {
        match_threshold: config.match_threshold,
        lead: config.lead,
        templates,
    });
    Ok(detector.detect(&frame, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cake_detect::resize_bgr;

    #[test]
    fn finds_pasted_high_value_cake() {
        let templ = load_bgr(&template_path(1)).expect("template 1");
        let mut scene = Bgr::zeros(templ.width + 80, templ.height + 90);
        scene.fill_rect(0, 0, scene.width, scene.height, [28, 36, 42]);
        scene.blit(&templ, 36, 40);
        let templates = load_templates().unwrap();
        let region = Region { left: 0, top: 0, width: scene.width as i32, height: scene.height as i32 };
        let mut detector = CakeDetector::new(region, DetectorConfig {
            match_threshold: 0.56,
            lead: 1.0,
            templates,
        });
        let targets = detector.detect(&scene, false);
        assert!(targets.iter().any(|item| item.class_id == 1), "{targets:?}");
        let _ = resize_bgr(&scene, 120, 80);
    }

    #[test]
    fn finds_cakes_on_sample_image() {
        let path = crate::paths::project_root().join("samples").join("cake.png");
        let targets = detect_image(&path).expect("sample cake image");
        assert!(targets.iter().any(|item| item.class_id == 1), "{targets:?}");
        assert!(targets.iter().any(|item| item.class_id == 2), "{targets:?}");
        assert!(targets.iter().any(|item| item.class_id == 3), "{targets:?}");
    }

    #[test]
    fn live_detect_finds_sample_cakes() {
        let path = crate::paths::project_root().join("samples").join("cake.png");
        let frame = load_bgr(&path).expect("sample cake image");
        let templates = load_templates().unwrap();
        let region = Region { left: 0, top: 0, width: frame.width as i32, height: frame.height as i32 };
        let config = load_config();
        let mut detector = CakeDetector::new(region, DetectorConfig {
            match_threshold: config.match_threshold,
            lead: config.lead,
            templates,
        });
        let _ = detector.detect(&frame, true);
        let targets = detector.detect(&frame, true);
        assert!(targets.iter().any(|item| item.class_id == 1), "{targets:?}");
        assert!(targets.iter().any(|item| item.class_id == 2), "{targets:?}");
        assert!(targets.iter().any(|item| item.class_id == 3), "{targets:?}");
    }

    #[test]
    fn click_aim_leads_falling_cake() {
        let target = Target {
            x: 400,
            y: 300,
            vx: 0.0,
            vy: 530.0,
            bbox: (300, 200, 200, 200),
            class_id: 1,
            class_name: "高价值".into(),
            match_score: 0.9,
            mobile: true,
        };
        let (x, y) = target.aim(1.15, 0.12);
        assert_eq!(x, 400);
        assert!(y >= 360 && y <= 390, "lead y={y}");
    }

    #[test]
    fn pick_targets_keeps_new_high_cakes() {
        let region = Region { left: 0, top: 0, width: 800, height: 600 };
        let tracked = Target {
            x: 120,
            y: 200,
            vx: 0.0,
            vy: 530.0,
            bbox: (40, 120, 160, 180),
            class_id: 1,
            class_name: "高价值".into(),
            match_score: 0.88,
            mobile: true,
        };
        let spawned = Target {
            x: 420,
            y: 80,
            vx: 0.0,
            vy: 530.0,
            bbox: (340, 20, 160, 180),
            class_id: 1,
            class_name: "高价值".into(),
            match_score: 0.81,
            mobile: false,
        };
        let mid = Target {
            x: 300,
            y: 260,
            vx: 0.0,
            vy: 410.0,
            bbox: (250, 200, 120, 130),
            class_id: 2,
            class_name: "中价值".into(),
            match_score: 0.9,
            mobile: true,
        };
        let chosen = pick_targets(&region, &[tracked, spawned, mid], false);
        assert_eq!(chosen.len(), 2);
        assert!(chosen.iter().all(|item| item.class_id == 1));
    }
}
