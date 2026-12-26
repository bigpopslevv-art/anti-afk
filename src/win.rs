//! Everything that talks to Windows: finding Roblox, switching windows, pressing keys.
use std::{thread::sleep, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    System::{
        Diagnostics::Debug::MessageBeep,
        Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED},
        SystemInformation::GetTickCount,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy)]
struct Key(u8, u8, u32); // virtual key, scan code, extra flags

const F24: Key = Key(0x87, 0, 0);

/// Keys that count as "you are playing yourself".
const PLAY_KEYS: [i32; 11] = [0x01, 0x02, 0x20, 0x25, 0x26, 0x27, 0x28, 0x41, 0x44, 0x53, 0x57];

fn press(key: Key, hold_ms: u64) {
    unsafe { keybd_event(key.0, key.1, key.2, 0) };
    sleep(Duration::from_millis(hold_ms));
    unsafe { keybd_event(key.0, key.1, key.2 | KEYEVENTF_KEYUP, 0) };
}

fn process_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return String::new();
        }
        let (mut buffer, mut len) = ([0u16; 512], 512u32);
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len);
        CloseHandle(process);
        let path = if ok != 0 { String::from_utf16_lossy(&buffer[..len as usize]) } else { String::new() };
        path.rsplit('\\').next().unwrap_or("").to_lowercase()
    }
}

/// Main windows of every running Roblox client.
pub fn game_windows(exe: &str) -> Vec<isize> {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> i32 {
        let titled = GetWindowTextLengthW(hwnd) > 0 && GetWindow(hwnd, GW_OWNER).is_null();
        if IsWindowVisible(hwnd) != 0 && titled {
            (*(list as *mut Vec<isize>)).push(hwnd as isize);
        }
        1
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut all as *mut _ as LPARAM) };
    all.retain(|&hwnd| process_name(hwnd as HWND) == exe);
    all
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

fn focus(hwnd: isize) -> bool {
    for _ in 0..3 {
        if foreground() == hwnd {
            return true;
        }
        press(F24, 20); // does nothing itself: Windows only lets a program switch windows right after input
        unsafe { SetForegroundWindow(hwnd as HWND) };
        sleep(Duration::from_millis(300));
    }
    foreground() == hwnd
}

/// Switch to one Roblox window, do the movement and put everything back. False when Windows refused the switch.
pub fn move_in(hwnd: isize, action: &str) -> bool {
    let before = foreground();
    let minimized = unsafe { IsIconic(hwnd as HWND) } != 0;
    if minimized {
        unsafe { ShowWindow(hwnd as HWND, SW_RESTORE) };
    }
    let keys: &[(Key, u64)] = match action {
        "camera" => &[(Key(0x25, 0x4B, KEYEVENTF_EXTENDEDKEY), 150), (Key(0x27, 0x4D, KEYEVENTF_EXTENDEDKEY), 150)],
        "zoom" => &[(Key(0x4F, 0x18, 0), 120), (Key(0x49, 0x17, 0), 120)],
        "walk" => &[(Key(0x57, 0x11, 0), 200), (Key(0x53, 0x1F, 0), 200)],
        _ => &[(Key(0x20, 0x39, 0), 100)],
    };
    let mut done = focus(hwnd);
    for &(key, hold) in keys {
        done = done && foreground() == hwnd; // never type into another window
        if done {
            press(key, hold);
            sleep(Duration::from_millis(60));
        }
    }
    if minimized {
        unsafe { ShowWindow(hwnd as HWND, SW_SHOWMINNOACTIVE) };
    }
    if before != 0 && before != hwnd {
        focus(before);
    }
    playing(); // forget our own key presses
    done
}

/// Was a play key or mouse button used since the last call?
pub fn playing() -> bool {
    PLAY_KEYS.iter().fold(false, |any, &key| unsafe { GetAsyncKeyState(key) } != 0 || any)
}

pub fn idle_ms() -> u32 {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        GetLastInputInfo(&mut info);
        GetTickCount().wrapping_sub(info.dwTime)
    }
}

/// Only lasts as long as the calling thread, so call it from the worker.
pub fn keep_awake(on: bool) {
    let extra = if on { ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { 0 };
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | extra) };
}

pub fn beep() {
    unsafe { MessageBeep(MB_ICONWARNING) };
}

/// Set the global shortcut (F-key number, 0 = none) for the calling thread. False when another program has it.
pub fn set_hotkey(f_key: u8) -> bool {
    unsafe {
        UnregisterHotKey(std::ptr::null_mut(), 1);
        f_key == 0 || RegisterHotKey(std::ptr::null_mut(), 1, MOD_NOREPEAT, 0x6F + f_key as u32) != 0
    }
}

pub fn hotkey_pressed() -> bool {
    let (mut message, mut pressed) = (unsafe { std::mem::zeroed::<MSG>() }, false);
    while unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
        pressed |= message.message == WM_HOTKEY;
    }
    pressed
}

/// False when the app is already running; that window is brought to the front instead.
pub fn first_instance(name: &str) -> bool {
    use windows_sys::Win32::{Foundation::{GetLastError, ERROR_ALREADY_EXISTS}, System::Threading::CreateMutexW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        CreateMutexW(std::ptr::null(), 0, wide(name).as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        let window = FindWindowW(std::ptr::null(), wide("Anti-AFK").as_ptr());
        ShowWindow(window, SW_SHOW);
        ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window);
    }
    false
}
