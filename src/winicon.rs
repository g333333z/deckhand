//! Gives the settings window Deckhand's own taskbar button and icon.
//!
//! The window is an Edge app window, so Windows groups it under Edge and shows
//! Edge's logo. Every couple of seconds this looks for Edge windows titled
//! "Deckhand" and gives each one Deckhand's app id (so it gets its own taskbar
//! button, which pins to deckhand.exe) and Deckhand's icon.

use std::{collections::HashSet, ffi::c_void, time::Duration};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowTextW, IsWindow, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL,
    IMAGE_ICON, LR_DEFAULTCOLOR, WM_SETICON,
};

const APP_ID: &str = "Deckhand.Console";

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct PropertyKey {
    fmtid: Guid,
    pid: u32,
}

/// A PROPVARIANT holding a VT_LPWSTR.
#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    text: *const u16,
    pad: usize,
}

#[repr(C)]
struct PropertyStoreVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: usize,
    get_at: usize,
    get_value: usize,
    set_value: unsafe extern "system" fn(*mut c_void, *const PropertyKey, *const PropVariant) -> i32,
    commit: unsafe extern "system" fn(*mut c_void) -> i32,
}

#[link(name = "shell32")]
extern "system" {
    fn SHGetPropertyStoreForWindow(hwnd: HWND, riid: *const Guid, ppv: *mut *mut c_void) -> i32;
}

const IID_PROPERTY_STORE: Guid =
    Guid(0x886d8eeb, 0x8cf2, 0x4446, [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99]);

fn app_user_model(pid: u32) -> PropertyKey {
    PropertyKey {
        fmtid: Guid(0x9F4C2855, 0x9F79, 0x4B39, [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3]),
        pid,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), 64) as usize;
    if String::from_utf16_lossy(&class[..n]) == "Chrome_WidgetWin_1" {
        let mut title = [0u16; 64];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), 64) as usize;
        if String::from_utf16_lossy(&title[..n]) == "Deckhand" {
            (*(list as *mut Vec<HWND>)).push(hwnd);
        }
    }
    1
}

unsafe fn claim(hwnd: HWND) {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let mut store: *mut c_void = std::ptr::null_mut();
    if SHGetPropertyStoreForWindow(hwnd, &IID_PROPERTY_STORE, &mut store) >= 0 && !store.is_null() {
        let vtbl = &**(store as *mut *const PropertyStoreVtbl);
        let values = [
            (5, wide(APP_ID)),
            (2, wide(&format!("\"{exe}\""))),
            (3, wide(&format!("{exe},0"))),
            (4, wide("Deckhand")),
        ];
        for (pid, text) in &values {
            let value = PropVariant { vt: 31, reserved: [0; 3], text: text.as_ptr(), pad: 0 };
            (vtbl.set_value)(store, &app_user_model(*pid), &value);
        }
        (vtbl.commit)(store);
        (vtbl.release)(store);
    }
    let module = GetModuleHandleW(std::ptr::null());
    for (which, size) in [(ICON_BIG, 32), (ICON_SMALL, 16)] {
        let icon = LoadImageW(module, 1 as _, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
        if !icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
        }
    }
}

/// Watches for Deckhand's window for as long as the app runs.
pub fn watch() {
    std::thread::spawn(|| {
        let mut done: HashSet<usize> = HashSet::new();
        loop {
            let mut found: Vec<HWND> = Vec::new();
            unsafe { EnumWindows(Some(collect), &mut found as *mut Vec<HWND> as LPARAM) };
            for hwnd in found {
                if done.insert(hwnd as usize) {
                    unsafe { claim(hwnd) };
                }
            }
            done.retain(|&h| unsafe { IsWindow(h as HWND) } != 0);
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}
