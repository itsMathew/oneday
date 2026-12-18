// win32_watcher.rs — Zero-polling Win32 event hook for foreground window changes,
// idle/AFK detection (keyboard+mouse+XInput), and WTS session unlock notifications.

#![allow(non_snake_case)]
#![allow(dead_code)]
#![allow(unused_must_use)]
#![allow(function_casts_as_integer)]

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, DispatchMessageW, GetMessageW,
    GetWindowTextW, SetWindowLongPtrW, TranslateMessage, GWLP_WNDPROC, MSG,
    EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT, WM_WTSSESSION_CHANGE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
// GetTickCount is in SystemInformation on 0.58
use windows::Win32::System::SystemInformation::GetTickCount;

// WTS_SESSION_UNLOCK & Power/Shutdown constants
const WTS_SESSION_UNLOCK: u16 = 8;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMSUSPEND: usize = 0x0004;
const WM_QUERYENDSESSION: u32 = 0x0011;
const WM_ENDSESSION: u32 = 0x0016;
const WM_HOTKEY: u32 = 0x0312;
const HOTKEY_ID: i32 = 101;

// AFK threshold in milliseconds (300 seconds = 5 minutes)
const AFK_THRESHOLD_MS: u32 = 300_000;

/// A window focus change or idle event from the Win32 watcher thread.
#[derive(Debug, Clone)]
pub struct WindowEvent {
    pub hwnd: isize,
    pub exe_name: String,
    pub exe_path: String,
    pub window_title: String,
    pub process_id: u32,
    pub is_afk: bool,
}

// ── Global channel sender (used from the static WinEvent callback) ────────────
// We use a thread-local to store the sender because the hook callback is a
// bare C function pointer with no userdata parameter in `SetWinEventHook`.

use std::cell::RefCell;
thread_local! {
    static EVENT_TX: RefCell<Option<mpsc::Sender<WindowEvent>>> = RefCell::new(None);
    static AFK_TX: RefCell<Option<mpsc::Sender<WindowEvent>>> = RefCell::new(None);
}

// ── WinEvent callback (called on the hook thread) ─────────────────────────────

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _event_time: u32,
) {
    // Extract window title
    let mut title_buf = [0u16; 512];
    let title_len: i32 = GetWindowTextW(hwnd, &mut title_buf);
    let window_title: String = String::from_utf16_lossy(&title_buf[..title_len as usize]);

    // Extract process ID
    let mut pid: u32 = 0;
    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));

    // Extract exe name & full path
    let (exe_name, exe_path) = get_exe_info_for_pid(pid);

    let ev = WindowEvent {
        hwnd: hwnd.0 as isize,
        exe_name,
        exe_path,
        window_title,
        process_id: pid,
        is_afk: false,
    };

    EVENT_TX.with(|tx| {
        if let Some(sender) = tx.borrow().as_ref() {
            let _ = sender.try_send(ev);
        }
    });
}

/// Retrieve the executable base name and full path for a given process ID.
unsafe fn get_exe_info_for_pid(pid: u32) -> (String, String) {
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
    if let Ok(h) = handle {
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok {
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            let name = std::path::Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            return (name, path);
        }
    }
    (String::new(), String::new())
}

// ── Idle detection ────────────────────────────────────────────────────────────

/// Returns the number of milliseconds since the last keyboard or mouse event.
unsafe fn keyboard_mouse_idle_ms() -> u32 {
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if GetLastInputInfo(&mut lii).as_bool() {
        GetTickCount().wrapping_sub(lii.dwTime)
    } else {
        0
    }
}

/// Best-effort XInput controller activity check.
/// Returns `true` if a controller reported non-zero input recently.
fn xinput_has_recent_input() -> bool {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    for port in 0u32..4 {
        let mut state = XINPUT_STATE::default();
        // ERROR_SUCCESS == 0
        if unsafe { XInputGetState(port, &mut state) } == 0 {
            let g = &state.Gamepad;
            // Any button pressed or significant thumbstick / trigger movement
            if g.wButtons.0 != 0
                || g.bLeftTrigger > 10
                || g.bRightTrigger > 10
                || g.sThumbLX.unsigned_abs() > 3000
                || g.sThumbLY.unsigned_abs() > 3000
                || g.sThumbRX.unsigned_abs() > 3000
                || g.sThumbRY.unsigned_abs() > 3000
            {
                return true;
            }
        }
    }
    false
}

/// Returns true if the user should be considered AFK.
unsafe fn is_afk() -> bool {
    let kbd_idle = keyboard_mouse_idle_ms();
    if kbd_idle < AFK_THRESHOLD_MS {
        return false; // keyboard/mouse still recent
    }
    // If controller is active, NOT afk
    !xinput_has_recent_input()
}

// ── WTS subclassing (session unlock) ─────────────────────────────────────────

static PREV_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static UNLOCK_TX: OnceLock<mpsc::Sender<WindowEvent>> = OnceLock::new();

unsafe extern "system" fn subclassed_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_WTSSESSION_CHANGE {
        let event_code = wparam.0 as u16;
        if event_code == WTS_SESSION_UNLOCK {
            if let Some(tx) = UNLOCK_TX.get() {
                let _ = tx.try_send(WindowEvent {
                    hwnd: hwnd.0 as isize,
                    exe_name: "__SESSION_UNLOCK__".into(),
                    exe_path: String::new(),
                    window_title: String::new(),
                    process_id: 0,
                    is_afk: false,
                });
            }
        }
    } else if msg == WM_POWERBROADCAST && wparam.0 == PBT_APMSUSPEND {
        if let Some(tx) = UNLOCK_TX.get() {
            let _ = tx.try_send(WindowEvent {
                hwnd: hwnd.0 as isize,
                exe_name: "__SYSTEM_SUSPEND__".into(),
                exe_path: String::new(),
                window_title: String::new(),
                process_id: 0,
                is_afk: true,
            });
        }
    } else if msg == WM_QUERYENDSESSION || (msg == WM_ENDSESSION && wparam.0 != 0) {
        if let Some(tx) = UNLOCK_TX.get() {
            let _ = tx.try_send(WindowEvent {
                hwnd: hwnd.0 as isize,
                exe_name: "__SYSTEM_SHUTDOWN__".into(),
                exe_path: String::new(),
                window_title: String::new(),
                process_id: 0,
                is_afk: true,
            });
        }
    } else if msg == WM_HOTKEY && wparam.0 as i32 == HOTKEY_ID {
        if let Some(tx) = UNLOCK_TX.get() {
            let _ = tx.try_send(WindowEvent {
                hwnd: hwnd.0 as isize,
                exe_name: "__GLOBAL_HOTKEY__".into(),
                exe_path: String::new(),
                window_title: String::new(),
                process_id: 0,
                is_afk: false,
            });
        }
    }

    let prev_raw = PREV_WNDPROC.load(Ordering::Acquire);
    if prev_raw != 0 {
        let prev: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(prev_raw);
        CallWindowProcW(Some(prev), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Spawn the Win32 watcher on a dedicated OS thread.
/// Returns a receiver of `WindowEvent`s and a stop flag.
///
/// We accept the HWND as `isize` to allow cross-thread transfer (`HWND` is not `Send`).
pub fn spawn_watcher(tauri_hwnd_raw: isize) -> (mpsc::Receiver<WindowEvent>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel::<WindowEvent>(256);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = stop_flag.clone();

    let tx_foreground = tx.clone();
    let tx_afk = tx.clone();
    let tx_unlock = tx.clone();

    std::thread::Builder::new()
        .name("win32-watcher".into())
        .spawn(move || {
            // Reconstruct HWND on this thread (safe: we only use it on this dedicated thread)
            let tauri_hwnd = HWND(tauri_hwnd_raw as *mut std::ffi::c_void);

            unsafe {
                // ── Register WinEvent hook ────────────────────────────────────
                EVENT_TX.with(|cell| {
                    *cell.borrow_mut() = Some(tx_foreground);
                });

                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(win_event_proc),
                    0, // any process
                    0, // any thread
                    WINEVENT_OUTOFCONTEXT,
                );
                if hook.is_invalid() {
                    eprintln!("OneDay: SetWinEventHook failed; relying on timer foreground poll");
                }

                // ── Register WTS session notification ────────────────────────
                let _ = UNLOCK_TX.set(tx_unlock);

                if !tauri_hwnd.is_invalid() {
                    let _ = WTSRegisterSessionNotification(tauri_hwnd, NOTIFY_FOR_THIS_SESSION);
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        RegisterHotKey, MOD_CONTROL, MOD_SHIFT,
                    };
                    let _ = RegisterHotKey(tauri_hwnd, HOTKEY_ID, MOD_CONTROL | MOD_SHIFT, 0x20);
                    let prev_raw = SetWindowLongPtrW(
                        tauri_hwnd,
                        GWLP_WNDPROC,
                        subclassed_wnd_proc as isize,
                    );
                    if prev_raw != 0 {
                        PREV_WNDPROC.store(prev_raw, Ordering::Release);
                    }
                }

                // ── Seed initial foreground window immediately on startup ────
                {
                    use windows::Win32::UI::WindowsAndMessaging::{
                        GetForegroundWindow, GetWindowThreadProcessId,
                    };
                    let fg = GetForegroundWindow();
                    if !fg.is_invalid() {
                        let mut title_buf = [0u16; 512];
                        let title_len = GetWindowTextW(fg, &mut title_buf);
                        let window_title =
                            String::from_utf16_lossy(&title_buf[..title_len as usize]);
                        let mut pid: u32 = 0;
                        GetWindowThreadProcessId(fg, Some(&mut pid));
                        let (exe_name, exe_path) = get_exe_info_for_pid(pid);
                        let _ = tx_afk.try_send(WindowEvent {
                            hwnd: fg.0 as isize,
                            exe_name,
                            exe_path,
                            window_title,
                            process_id: pid,
                            is_afk: false,
                        });
                    }
                }

                // ── Coarse 10-second idle poll via SetTimer ───────────────────
                use windows::Win32::UI::WindowsAndMessaging::SetTimer;
                SetTimer(HWND::default(), 1, 10_000, None);

                // ── Message pump (zero polling) ───────────────────────────────
                let mut msg = MSG::default();
                loop {
                    if stop_clone.load(Ordering::Relaxed) {
                        break;
                    }

                    // GetMessageW blocks until a message arrives
                    let ret = GetMessageW(&mut msg, None, 0, 0);
                    if ret.0 <= 0 {
                        break; // WM_QUIT or error
                    }

                    // Handle timer tick for AFK detection & recovery
                    use windows::Win32::UI::WindowsAndMessaging::WM_TIMER;
                    if msg.message == WM_TIMER {
                        let afk_now = is_afk();
                        if afk_now {
                            let _ = tx_afk.try_send(WindowEvent {
                                hwnd: 0,
                                exe_name: String::new(),
                                exe_path: String::new(),
                                window_title: String::new(),
                                process_id: 0,
                                is_afk: true,
                            });
                        } else {
                            use windows::Win32::UI::WindowsAndMessaging::{
                                GetForegroundWindow, GetWindowThreadProcessId,
                            };
                            let fg = GetForegroundWindow();
                            if !fg.is_invalid() {
                                let mut title_buf = [0u16; 512];
                                let title_len = GetWindowTextW(fg, &mut title_buf);
                                let window_title =
                                    String::from_utf16_lossy(&title_buf[..title_len as usize]);
                                let mut pid: u32 = 0;
                                GetWindowThreadProcessId(fg, Some(&mut pid));
                                let (exe_name, exe_path) = get_exe_info_for_pid(pid);
                                let _ = tx_afk.try_send(WindowEvent {
                                    hwnd: fg.0 as isize,
                                    exe_name,
                                    exe_path,
                                    window_title,
                                    process_id: pid,
                                    is_afk: false,
                                });
                            }
                        }
                    }

                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                // Cleanup
                if !hook.is_invalid() {
                    let _ = UnhookWinEvent(hook);
                }
                if !tauri_hwnd.is_invalid() {
                    use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
                    let _ = UnregisterHotKey(tauri_hwnd, HOTKEY_ID);
                    let _ = WTSUnRegisterSessionNotification(tauri_hwnd);
                }
            }
        })
        .expect("Failed to spawn win32-watcher thread");

    (rx, stop_flag)
}
