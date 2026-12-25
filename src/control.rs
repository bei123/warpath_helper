use anyhow::{Result, bail};
use std::io::{self, BufRead, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTUP, mouse_event};
use windows::core::PCWSTR;

unsafe extern "C" {
    fn freopen(filename: *const i8, mode: *const i8, stream: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn __acrt_iob_func(index: u32) -> *mut core::ffi::c_void;
}

static STOP: AtomicBool = AtomicBool::new(false);
static INSTANCE: OnceLock<isize> = OnceLock::new();
static DATA_INSTANCE: OnceLock<isize> = OnceLock::new();
static QUIZ_INSTANCE: OnceLock<isize> = OnceLock::new();
static CAKE_INSTANCE: OnceLock<isize> = OnceLock::new();
static GAME_INSTANCE: OnceLock<isize> = OnceLock::new();

pub fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
}

pub fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

pub fn reset_stop() {
    STOP.store(false, Ordering::SeqCst);
}

pub fn release_mouse() {
    unsafe {
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    }
}

pub fn attach_parent_console() {
    unsafe {
        if let Ok(handle) = GetStdHandle(STD_OUTPUT_HANDLE) {
            if GetFileType(handle) == FILE_TYPE_PIPE {
                return;
            }
        }
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            freopen(c"CONIN$".as_ptr().cast(), c"r".as_ptr().cast(), __acrt_iob_func(0));
            freopen(c"CONOUT$".as_ptr().cast(), c"w".as_ptr().cast(), __acrt_iob_func(1));
            freopen(c"CONOUT$".as_ptr().cast(), c"w".as_ptr().cast(), __acrt_iob_func(2));
        }
    }
}

fn claim_named_instance(name: &str, slot: &OnceLock<isize>, busy: &str) -> Result<()> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(wide.as_ptr()))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            bail!("{busy}");
        }
        let _ = slot.set(handle.0 as isize);
    }
    Ok(())
}

pub fn claim_instance() -> Result<()> {
    claim_named_instance("Local\\WarpathHelperBackend", &INSTANCE, "助手后端已在运行")
}

pub fn claim_data_instance() -> Result<()> {
    claim_named_instance("Local\\WarpathHelperData", &DATA_INSTANCE, "数据分析已在运行")
}

pub fn claim_quiz_instance() -> Result<()> {
    claim_named_instance("Local\\WarpathHelperQuiz", &QUIZ_INSTANCE, "联盟竞答识别已在运行")
}

pub fn claim_cake_instance() -> Result<()> {
    claim_named_instance("Local\\WarpathHelperCake", &CAKE_INSTANCE, "蛋糕冲分已在运行")
}

pub fn claim_game_instance() -> Result<()> {
    claim_named_instance("Local\\WarpathHelperGame", &GAME_INSTANCE, "已有海军、竞答或蛋糕任务在运行")
}

pub fn watch_ui_stdin() {
    if std::env::var_os("WARPATH_UI").is_none() {
        return;
    }
    std::thread::spawn(|| {
        let stdin = io::stdin();
        let mut lines = stdin.lock().lines();
        loop {
            match lines.next() {
                Some(Ok(line)) if line.trim().eq_ignore_ascii_case("stop") => {
                    request_stop();
                    break;
                }
                Some(Ok(_)) => {}
                _ => {
                    request_stop();
                    break;
                }
            }
        }
    });
}

pub fn flush_stdio() {
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
}

pub fn write_stdout(args: std::fmt::Arguments<'_>) {
    let _ = io::stdout().write_fmt(args);
    let _ = io::stdout().write_all(b"\n");
    flush_stdio();
}

pub fn write_stderr(args: std::fmt::Arguments<'_>) {
    let _ = io::stderr().write_fmt(args);
    let _ = io::stderr().write_all(b"\n");
    flush_stdio();
}

#[macro_export]
macro_rules! logln {
    ($($arg:tt)*) => {{
        $crate::control::write_stdout(format_args!($($arg)*));
    }};
}

#[macro_export]
macro_rules! elogln {
    ($($arg:tt)*) => {{
        $crate::control::write_stderr(format_args!($($arg)*));
    }};
}

#[allow(dead_code)]
fn keep_handle_alive(_: HANDLE) {}
