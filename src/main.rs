//! Deckhand: a simple controller app for Monogram Creative Console modules.
//! Runs in the tray, turns dials and buttons into shortcuts, and serves its
//! setup window on this computer only.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod input;
mod runtime;
mod server;

use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

use runtime::Shared;

fn url() -> String {
    format!("http://127.0.0.1:{}/", server::PORT)
}

/// Opens the setup window: an Edge app window, else the default browser.
fn open_window() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let app = format!("--app={}", url());
        let edge = Command::new("cmd")
            .args(["/C", "start", "", "msedge", &app, "--window-size=1180,760"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if !edge.is_ok_and(|s| s.success()) {
            let _ = Command::new("cmd").args(["/C", "start", "", &url()]).creation_flags(CREATE_NO_WINDOW).status();
        }
    }
}

#[cfg(windows)]
fn message_box(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Deckhand"));
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(windows)]
fn pump() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// A 32x32 tray icon: a dial on a dark rounded square.
fn icon() -> Icon {
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square, corner radius 7.
            let cx = fx.clamp(7.0, 25.0);
            let cy = fy.clamp(7.0, 25.0);
            let inside = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() <= 7.0;
            if !inside {
                continue;
            }
            let d = ((fx - 16.0).powi(2) + (fy - 16.0).powi(2)).sqrt();
            let angle = (fy - 16.0).atan2(fx - 16.0);
            let (r, g, b) = if (8.0..=11.0).contains(&d) {
                (32, 227, 210)
            } else if d < 4.0 || (d < 8.0 && (angle + 1.5708).abs() < 0.28) {
                (255, 255, 255)
            } else {
                (24, 26, 33)
            };
            let i = (y * 32 + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Icon::from_rgba(rgba, 32, 32).expect("icon size is valid")
}

struct Menus {
    open: MenuItem,
    follow: CheckMenuItem,
    pause: CheckMenuItem,
    quit: MenuItem,
    setups: Vec<(CheckMenuItem, String)>,
    built_from: (Vec<(String, String)>, String),
}

fn build_menu(shared: &Shared) -> Result<(Menu, Menus)> {
    let menu = Menu::new();
    let open = MenuItem::new("Open Deckhand", true, None);
    let config = shared.config.lock().unwrap().clone();
    let active = shared.live.lock().unwrap().active.clone();
    let entries: Vec<(String, String)> = config.setups.iter().map(|s| (s.id.clone(), s.name.clone())).collect();
    let submenu = Submenu::new("Setup", true);
    let mut setups = Vec::new();
    for (id, name) in &entries {
        let item = CheckMenuItem::new(name, true, *id == active, None);
        submenu.append(&item)?;
        setups.push((item, id.clone()));
    }
    let follow = CheckMenuItem::new("Switch with the app in front", true, config.follow_apps, None);
    let pause = CheckMenuItem::new("Pause", true, *shared.paused.lock().unwrap(), None);
    let quit = MenuItem::new("Quit Deckhand", true, None);
    menu.append_items(&[
        &open,
        &PredefinedMenuItem::separator(),
        &submenu,
        &follow,
        &pause,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    Ok((menu, Menus { open, follow, pause, quit, setups, built_from: (entries, active) }))
}

fn tooltip(shared: &Shared) -> String {
    let live = shared.live.lock().unwrap();
    let state = if *shared.paused.lock().unwrap() {
        "paused"
    } else if live.connection == "connected" {
        "console connected"
    } else {
        "looking for the console"
    };
    format!("Deckhand: {} ({state})", live.active_name)
}

fn run() -> Result<()> {
    let hidden = std::env::args().any(|a| a == "--hidden");
    let server = match server::bind() {
        Ok(server) => server,
        Err(_) => {
            // Already running: show its window instead.
            if !hidden {
                open_window();
            }
            return Ok(());
        }
    };
    let shared = Shared::new(config::load());
    runtime::start(shared.clone());
    {
        let shared = shared.clone();
        std::thread::Builder::new().name("deckhand-http".into()).spawn(move || server::serve(server, shared))?;
    }
    if !hidden {
        open_window();
    }

    let (menu, mut menus) = build_menu(&shared)?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(tooltip(&shared))
        .with_icon(icon())
        .build()?;
    let mut checked = Instant::now();
    loop {
        #[cfg(windows)]
        pump();
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open_window();
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == menus.open.id() {
                open_window();
            } else if event.id == menus.quit.id() {
                return Ok(());
            } else if event.id == menus.pause.id() {
                *shared.paused.lock().unwrap() = menus.pause.is_checked();
            } else if event.id == menus.follow.id() {
                let mut config = shared.config.lock().unwrap().clone();
                config.follow_apps = menus.follow.is_checked();
                let _ = config::save(&config);
                shared.set_config(config);
            } else if let Some((_, id)) = menus.setups.iter().find(|(item, _)| event.id == *item.id()) {
                shared.choose(id);
                let chosen = id.clone();
                for (item, id) in &menus.setups {
                    item.set_checked(*id == chosen);
                }
            }
        }
        if checked.elapsed() > Duration::from_millis(700) {
            checked = Instant::now();
            let _ = tray.set_tooltip(Some(tooltip(&shared)));
            let entries: Vec<(String, String)> = shared
                .config
                .lock()
                .unwrap()
                .setups
                .iter()
                .map(|s| (s.id.clone(), s.name.clone()))
                .collect();
            let active = shared.live.lock().unwrap().active.clone();
            if (entries, active) != menus.built_from {
                if let Ok((menu, rebuilt)) = build_menu(&shared) {
                    tray.set_menu(Some(Box::new(menu)));
                    menus = rebuilt;
                }
            }
            menus.follow.set_checked(shared.config.lock().unwrap().follow_apps);
            menus.pause.set_checked(*shared.paused.lock().unwrap());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn main() {
    if let Err(error) = run() {
        #[cfg(windows)]
        message_box(&format!("{error:#}"));
        eprintln!("Deckhand: {error:#}");
        std::process::exit(1);
    }
}
