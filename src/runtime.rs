//! The live part: talks to the console, turns control movement into
//! actions, follows the program in front and keeps the lights and screen
//! showing the active setup.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reprise_core::device::{Device, DeviceEvent};
use reprise_core::display::{self, Screen};
use reprise_core::layout::{read_controls, ControlValue, Layout, Module, ModuleKind};
use reprise_core::protocol::{DeviceMsg, HostMsg, LED_COMMIT, LED_KEY_MODULE, LED_KEY_SUBMODULE};
use serde::Serialize;

use crate::config::{self, Config, What, EVERYWHERE};
use crate::input;

/// Orbiter tilt below this (out of 128) is ignored.
const DEAD_ZONE: i16 = 22;

#[derive(Debug, Clone, Serialize)]
pub struct ModuleInfo {
    /// "dial3x0": the prefix of its control ids.
    pub key: String,
    pub kind: String,
    pub index: usize,
    pub controls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Live {
    /// searching, connected, paused
    pub connection: String,
    pub port: Option<String>,
    pub firmware: Option<String>,
    pub modules: Vec<ModuleInfo>,
    pub active: String,
    pub active_name: String,
    pub program: String,
    /// Programs seen in front recently, newest first.
    pub recent_programs: Vec<String>,
    /// The control last moved, and a counter that rises with every touch.
    pub touched: Option<String>,
    pub touch_seq: u64,
    /// The name of the action the touch did, if any.
    pub touched_action: String,
}

pub struct Shared {
    pub live: Mutex<Live>,
    pub config: Mutex<Config>,
    /// Raised whenever the config changes.
    pub config_rev: Mutex<u64>,
    /// A setup chosen by hand (tray, window or Core button).
    pub manual: Mutex<Option<String>>,
    pub paused: Mutex<bool>,
}

impl Shared {
    pub fn new(config: Config) -> Arc<Self> {
        Arc::new(Shared {
            live: Mutex::new(Live {
                connection: "searching".into(),
                port: None,
                firmware: None,
                modules: Vec::new(),
                active: EVERYWHERE.into(),
                active_name: "Everywhere".into(),
                program: String::new(),
                recent_programs: Vec::new(),
                touched: None,
                touch_seq: 0,
                touched_action: String::new(),
            }),
            config: Mutex::new(config),
            config_rev: Mutex::new(0),
            manual: Mutex::new(None),
            paused: Mutex::new(false),
        })
    }

    pub fn set_config(&self, config: Config) {
        *self.config.lock().unwrap() = config;
        self.redraw();
    }

    /// Makes the console's lights and screen be sent again.
    pub fn redraw(&self) {
        *self.config_rev.lock().unwrap() += 1;
    }

    pub fn choose(&self, id: &str) {
        *self.manual.lock().unwrap() = Some(id.to_owned());
    }
}

/// Program file name and window title of the window in front.
#[cfg(windows)]
fn foreground() -> Option<(String, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut title = [0u16; 512];
        let n = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
        let title = String::from_utf16_lossy(&title[..n]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        Some((path.rsplit(['\\', '/']).next().unwrap_or("").to_owned(), title))
    }
}

#[cfg(not(windows))]
fn foreground() -> Option<(String, String)> {
    None
}

/// Windows that should never switch the setup: our own window and the
/// taskbar, Start menu and the like.
fn ignored(program: &str, title: &str) -> bool {
    let p = program.to_lowercase();
    is_own(program, title)
        || [
            "explorer.exe",
            "searchhost.exe",
            "startmenuexperiencehost.exe",
            "shellexperiencehost.exe",
            "lockapp.exe",
            "deckhand.exe",
        ]
        .contains(&p.as_str())
}

pub fn is_own(program: &str, title: &str) -> bool {
    let p = program.to_lowercase();
    p == "deckhand.exe" || (p == "msedge.exe" && title.starts_with("Deckhand"))
}

fn rgb(color: &str) -> u32 {
    let hex = color.trim().trim_start_matches('#');
    let v = u32::from_str_radix(hex, 16).unwrap_or(0xFFFFFF);
    let (r, g, b) = (v >> 16 & 0xFF, v >> 8 & 0xFF, v & 0xFF);
    r | g << 8 | b << 16
}

struct Runtime {
    shared: Arc<Shared>,
    device: Device,
    layout: Layout,
    layout_time: Option<u64>,
    /// Applied setup and the config revision its look was sent for.
    shown: Option<(String, u64, usize)>,
    /// When the slideshow clock started.
    slides_since: Instant,
    /// What the screen shows now, to skip sending the same picture again.
    screen_image: Option<Vec<u8>>,
    /// Lights of turning controls, by control id.
    motion: HashMap<String, Motion>,
    /// When each module's lights were last sent for motion.
    lights_sent: HashMap<u8, Instant>,
    pressed: HashMap<String, bool>,
    ticks: HashMap<String, i32>,
    /// Orbiter tilt per control id, -128..127, and when it may fire next.
    tilt: HashMap<String, (i16, Instant)>,
    last_focus_check: Instant,
    last_program: (String, String),
}

pub fn start(shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("deckhand-runtime".into())
        .spawn(move || {
            let mut rt = Runtime {
                shared,
                device: Device::spawn(None),
                layout: Layout::default(),
                layout_time: None,
                shown: None,
                slides_since: Instant::now(),
                screen_image: None,
                motion: HashMap::new(),
                lights_sent: HashMap::new(),
                pressed: HashMap::new(),
                ticks: HashMap::new(),
                tilt: HashMap::new(),
                last_focus_check: Instant::now() - Duration::from_secs(1),
                last_program: (String::new(), String::new()),
            };
            rt.run();
        })
        .expect("cannot start the runtime thread");
}

impl Runtime {
    fn run(&mut self) {
        loop {
            match self.device.events().recv_timeout(Duration::from_millis(10)) {
                Ok(event) => self.on_device(event),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
            if self.last_focus_check.elapsed() >= Duration::from_millis(250) {
                self.last_focus_check = Instant::now();
                self.follow_focus();
            }
            self.repeat_tilt();
            self.refresh_look();
            self.animate_lights();
        }
    }

    fn set_connection(&self, state: &str, port: Option<String>) {
        let mut live = self.shared.live.lock().unwrap();
        live.connection = state.into();
        if port.is_some() || state != "connected" {
            live.port = port;
        }
    }

    fn on_device(&mut self, event: DeviceEvent) {
        match event {
            DeviceEvent::Searching => self.set_connection("searching", None),
            DeviceEvent::Connected { port } => {
                self.set_connection("connected", Some(port));
                self.shown = None;
                self.screen_image = None;
            }
            DeviceEvent::Disconnected { .. } => {
                self.set_connection("searching", None);
                self.layout = Layout::default();
                self.layout_time = None;
                self.shared.live.lock().unwrap().modules.clear();
            }
            DeviceEvent::BadFrame(_) => {}
            DeviceEvent::Message(message) => self.on_message(message),
        }
    }

    fn on_message(&mut self, message: DeviceMsg) {
        match message {
            DeviceMsg::Version(v) => self.shared.live.lock().unwrap().firmware = Some(v.version),
            DeviceMsg::Layout(root) => {
                self.layout = Layout::from_root(&root);
                // Actions stored in the Core by other software would fire
                // alongside ours: clear them.
                for module in &self.layout.modules {
                    self.device.send(HostMsg::ClearAction(module.local_id as u32));
                }
                let modules = self
                    .layout
                    .modules
                    .iter()
                    .filter(|m| m.kind != ModuleKind::Unknown)
                    .map(|m| ModuleInfo {
                        key: format!("{}{}", m.kind.key(), m.index),
                        kind: m.kind.key().into(),
                        index: m.index,
                        controls: m.kind.control_names().iter().map(|s| s.to_string()).collect(),
                    })
                    .collect();
                self.shared.live.lock().unwrap().modules = modules;
                self.pressed.clear();
                self.ticks.clear();
                self.tilt.clear();
                self.shown = None;
                self.screen_image = None;
            }
            DeviceMsg::LayoutTime(t) => {
                if self.layout_time.is_some_and(|old| old != t) {
                    self.device.send(HostMsg::GetLayout);
                }
                self.layout_time = Some(t);
            }
            DeviceMsg::Input { events, noop } => {
                for event in events {
                    let Some(module) = self.layout.module(event.id).cloned() else { continue };
                    let prefix = format!("{}{}", module.kind.key(), module.index);
                    for (name, value) in read_controls(module.kind, &event.v) {
                        self.on_control(&format!("{prefix}.{name}"), value, noop);
                    }
                }
            }
            DeviceMsg::Error(_) | DeviceMsg::Other { .. } => {}
        }
    }

    fn binding(&self, id: &str) -> Option<config::Binding> {
        let active = self.shared.live.lock().unwrap().active.clone();
        let config = self.shared.config.lock().unwrap();
        config.setup(&active).and_then(|s| s.controls.get(id).cloned())
    }

    fn touch(&self, id: &str, action_name: &str) {
        let mut live = self.shared.live.lock().unwrap();
        live.touched = Some(id.to_owned());
        live.touch_seq += 1;
        live.touched_action = action_name.to_owned();
    }

    /// Whether actions should run: not while paused, and not while our own
    /// window is in front (there, touching a control only selects it).
    fn acting(&self) -> bool {
        !*self.shared.paused.lock().unwrap() && !is_own(&self.last_program.0, &self.last_program.1)
    }

    fn fire(&mut self, action: &config::Action) {
        if !self.acting() {
            return;
        }
        match &action.what {
            What::Setup { which } => self.step_setup(which == "previous"),
            other => input::perform(other),
        }
    }

    fn on_control(&mut self, id: &str, value: ControlValue, noop: bool) {
        match value {
            ControlValue::Pressed(down) => {
                let was = self.pressed.insert(id.to_owned(), down).unwrap_or(false);
                if down && !was && !noop {
                    let binding = self.binding(id).unwrap_or_default();
                    self.touch(id, &binding.a.name);
                    self.fire(&binding.a);
                }
            }
            ControlValue::Ticks(n) => {
                if n == 0 || noop {
                    return;
                }
                let binding = self.binding(id).unwrap_or_default();
                let step = binding.step.max(1) as i32;
                let total = self.ticks.entry(id.to_owned()).or_insert(0);
                // A change of direction starts counting afresh.
                if (*total > 0 && n < 0) || (*total < 0 && n > 0) {
                    *total = 0;
                }
                *total += n as i32;
                let mut fires = Vec::new();
                while *total >= step {
                    *total -= step;
                    fires.push(binding.b.clone());
                }
                while *total <= -step {
                    *total += step;
                    fires.push(binding.a.clone());
                }
                let name = if n > 0 { &binding.b.name } else { &binding.a.name };
                self.touch(id, name);
                self.stir(id, n);
                for action in fires.iter().take(8) {
                    self.fire(action);
                }
            }
            ControlValue::Position(p) => {
                let offset = p as i16 - 128;
                let previous = self.tilt.get(id).map(|t| t.0).unwrap_or(0);
                let now_active = offset.abs() > DEAD_ZONE;
                if now_active && previous.abs() <= DEAD_ZONE {
                    let binding = self.binding(id).unwrap_or_default();
                    let name = if offset > 0 { binding.b.name } else { binding.a.name };
                    self.touch(id, &name);
                    // Fire on the next pass.
                    self.tilt.insert(id.to_owned(), (offset, Instant::now()));
                } else {
                    let next = self.tilt.get(id).map(|t| t.1).unwrap_or_else(Instant::now);
                    self.tilt.insert(id.to_owned(), (offset, next));
                }
            }
        }
    }

    /// Tilting the Orbiter repeats its action, faster the further it tilts.
    fn repeat_tilt(&mut self) {
        let now = Instant::now();
        let due: Vec<(String, i16)> = self
            .tilt
            .iter()
            .filter(|(_, (offset, next))| offset.abs() > DEAD_ZONE && *next <= now)
            .map(|(id, (offset, _))| (id.clone(), *offset))
            .collect();
        for (id, offset) in due {
            let strength = ((offset.abs() - DEAD_ZONE) as f32 / (127 - DEAD_ZONE) as f32).clamp(0.0, 1.0);
            let interval = Duration::from_millis((320.0 - 280.0 * strength) as u64);
            if let Some(entry) = self.tilt.get_mut(&id) {
                entry.1 = now + interval;
            }
            if let Some(binding) = self.binding(&id) {
                let action = if offset > 0 { binding.b } else { binding.a };
                self.fire(&action);
            }
        }
    }

    fn step_setup(&mut self, back: bool) {
        let (ids, active) = {
            let config = self.shared.config.lock().unwrap();
            let ids: Vec<String> = config.setups.iter().map(|s| s.id.clone()).collect();
            (ids, self.shared.live.lock().unwrap().active.clone())
        };
        if ids.is_empty() {
            return;
        }
        let at = ids.iter().position(|i| *i == active).unwrap_or(0);
        let next = if back { (at + ids.len() - 1) % ids.len() } else { (at + 1) % ids.len() };
        self.shared.choose(&ids[next]);
    }

    fn follow_focus(&mut self) {
        let (program, title) = foreground().unwrap_or_default();
        let changed = (program.clone(), title.clone()) != self.last_program;
        self.last_program = (program.clone(), title.clone());

        let manual = self.shared.manual.lock().unwrap().take();
        let mut live = self.shared.live.lock().unwrap();
        live.program = program.clone();
        if !program.is_empty() && !ignored(&program, &title) && live.recent_programs.first() != Some(&program) {
            live.recent_programs.retain(|p| *p != program);
            live.recent_programs.insert(0, program.clone());
            live.recent_programs.truncate(12);
        }
        let config = self.shared.config.lock().unwrap();
        let mut target = None;
        if let Some(id) = manual {
            target = Some(id);
        } else if config.follow_apps && changed && !program.is_empty() && !ignored(&program, &title) {
            target = Some(config.pick(&program, &title));
        }
        if let Some(id) = target {
            if let Some(setup) = config.setup(&id) {
                live.active = setup.id.clone();
                live.active_name = setup.name.clone();
            }
        }
        // A deleted setup falls back to Everywhere.
        if config.setup(&live.active).is_none() {
            live.active = EVERYWHERE.into();
            live.active_name = config.setup(EVERYWHERE).map(|s| s.name.clone()).unwrap_or_default();
        }
    }

    /// The controls whose lights a module has, in light order: three for
    /// the 3x modules, one for the others, none for the Core.
    fn light_controls(module: &Module) -> Vec<String> {
        let prefix = format!("{}{}", module.kind.key(), module.index);
        let names = module.kind.control_names();
        let n = match module.kind {
            ModuleKind::Unknown => 0,
            kind if kind.has_sub_leds() => 3,
            _ => 1,
        };
        names.iter().take(n).map(|name| format!("{prefix}.{name}")).collect()
    }

    /// Sends one module's lights, each control's colour put through `shade`.
    fn send_lights(&self, module: &Module, setup: &config::Setup, shade: &dyn Fn(&str, u32) -> u32) {
        let id = module.local_id;
        let base = rgb(&setup.color);
        let colours: Vec<u32> = Self::light_controls(module)
            .iter()
            .map(|c| {
                let own = setup.controls.get(c).and_then(|b| b.color.as_deref()).map(rgb).unwrap_or(base);
                shade(c, own)
            })
            .collect();
        if module.kind.has_sub_leds() {
            for (i, colour) in colours.iter().enumerate() {
                self.device.send(HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: colour | (i as u32) << 24 });
            }
            self.device.send(HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: LED_COMMIT });
        } else if let Some(colour) = colours.first() {
            self.device.send(HostMsg::SetModule { id, key: LED_KEY_MODULE, value: *colour });
        }
    }

    /// Sends lights when the setup or the config changed, and the screen
    /// when what it shows changed.
    fn refresh_look(&mut self) {
        if self.layout.modules.is_empty() {
            return;
        }
        let rev = *self.shared.config_rev.lock().unwrap();
        let active = self.shared.live.lock().unwrap().active.clone();
        let config = self.shared.config.lock().unwrap().clone();
        let Some(setup) = config.setup(&active) else { return };
        let slide = if setup.slides.len() > 1 {
            (self.slides_since.elapsed().as_secs() / setup.slide_secs.max(2) as u64) as usize % setup.slides.len()
        } else {
            0
        };
        if self.shown.as_ref() == Some(&(active.clone(), rev, slide)) {
            return;
        }
        let lights_changed = self.shown.as_ref().is_none_or(|(id, r, _)| *id != active || *r != rev);
        self.shown = Some((active.clone(), rev, slide));
        if lights_changed {
            let level = config.brightness.min(100);
            self.device.send(HostMsg::SetBrightness { leds: level, display: level.max(20) });
            self.motion.clear();
            for module in &self.layout.modules {
                self.send_lights(module, setup, &|_, c| c);
            }
        }
        let screen = Screen {
            title: setup.name.clone(),
            subtitle: "Deckhand".into(),
            lines: ["button3x0.button1", "button3x0.button2", "button3x0.button3"]
                .iter()
                .filter_map(|id| setup.controls.get(*id))
                .filter(|b| !b.a.name.is_empty())
                .map(|b| {
                    let c = rgb(b.color.as_deref().unwrap_or(&setup.color));
                    (b.a.name.clone(), Some(((c & 0xFF) as u8, (c >> 8 & 0xFF) as u8, (c >> 16 & 0xFF) as u8)))
                })
                .collect(),
            logo: setup
                .slides
                .get(slide)
                .and_then(|id| config::image_rgba(id))
                .or_else(|| config::image_rgba(&setup.id))
                .map(|rgba| (config::IMAGE_SIZE, rgba)),
        };
        // Changing a colour or a name does not always change the picture:
        // only send it when it differs from what is on the screen.
        let image = display::render(&screen, 0);
        if self.screen_image.as_deref() != Some(&image[..]) {
            self.device.send_batch(display::messages(&image, false));
            self.screen_image = Some(image);
        }
    }

    /// A dial or the Orbiter ring turned: its light starts shifting colour.
    fn stir(&mut self, id: &str, ticks: i8) {
        if !self.shared.config.lock().unwrap().light_motion {
            return;
        }
        let m = self.motion.entry(id.to_owned()).or_insert(Motion { phase: 0.0, last: Instant::now(), settled: false });
        m.phase = (m.phase + ticks as f32 * HUE_PER_TICK).rem_euclid(360.0);
        m.last = Instant::now();
        m.settled = false;
    }

    /// Moves the lights of turning controls on: their colour runs round the
    /// colour wheel while they turn and fades back once they stop.
    fn animate_lights(&mut self) {
        if self.motion.is_empty() || self.layout.modules.is_empty() {
            return;
        }
        let active = self.shared.live.lock().unwrap().active.clone();
        let config = self.shared.config.lock().unwrap().clone();
        let Some(setup) = config.setup(&active) else { return };
        let now = Instant::now();
        for module in self.layout.modules.clone() {
            let controls = Self::light_controls(&module);
            if !controls.iter().any(|c| self.motion.contains_key(c)) {
                continue;
            }
            // A 3x module takes four messages per update, the others one.
            let every = if module.kind.has_sub_leds() { Duration::from_millis(70) } else { Duration::from_millis(35) };
            if self.lights_sent.get(&module.local_id).is_some_and(|t| now.duration_since(*t) < every) {
                continue;
            }
            let amounts: HashMap<String, (f32, f32)> = controls
                .iter()
                .filter_map(|c| self.motion.get(c).map(|m| (c.clone(), (m.phase, fade(now.duration_since(m.last))))))
                .collect();
            self.send_lights(&module, setup, &|c, base| match amounts.get(c) {
                Some((phase, amount)) => shift(base, *phase, *amount),
                None => base,
            });
            self.lights_sent.insert(module.local_id, now);
            // Once faded out and sent at the base colour, stop.
            for c in &controls {
                if let Some(m) = self.motion.get_mut(c) {
                    if fade(now.duration_since(m.last)) == 0.0 {
                        m.settled = true;
                    }
                }
            }
            self.motion.retain(|_, m| !m.settled);
        }
    }
}

/// Degrees round the colour wheel per dial click.
const HUE_PER_TICK: f32 = 14.0;

/// A turning control's light.
struct Motion {
    phase: f32,
    last: Instant,
    settled: bool,
}

/// How strongly a light shows its shifted colour, some time after the
/// last click: full while turning, then fading out over about a second.
fn fade(since: Duration) -> f32 {
    let ms = since.as_millis() as f32;
    if ms < 150.0 {
        1.0
    } else if ms > 1150.0 {
        0.0
    } else {
        1.0 - (ms - 150.0) / 1000.0
    }
}

/// `base` turned `phase` degrees round the colour wheel (fully saturated,
/// so white lights also show colour), mixed in by `amount`.
fn shift(base: u32, phase: f32, amount: f32) -> u32 {
    let (r, g, b) = ((base & 0xFF) as f32, (base >> 8 & 0xFF) as f32, (base >> 16 & 0xFF) as f32);
    let (h, _, _) = to_hsv(r, g, b);
    let (sr, sg, sb) = from_hsv((h + phase).rem_euclid(360.0), 1.0, 1.0);
    let mix = |a: f32, b: f32| (a + (b - a) * amount).round().clamp(0.0, 255.0) as u32;
    mix(r, sr) | mix(g, sg) << 8 | mix(b, sb) << 16
}

fn to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max / 255.0)
}

fn from_hsv(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    ((r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_turns_round_the_wheel_and_fades_back() {
        let red = 0xFF; // r | g<<8 | b<<16
        assert_eq!(shift(red, 0.0, 1.0), red);
        assert_eq!(shift(red, 120.0, 1.0), 0xFF << 8, "a third of the way round is green");
        assert_eq!(shift(red, 120.0, 0.0), red, "no amount leaves the base");
        let white = 0xFFFFFF;
        assert_ne!(shift(white, 200.0, 1.0), white, "white lights still show colour");
        assert_eq!(fade(Duration::from_millis(50)), 1.0);
        assert_eq!(fade(Duration::from_millis(2000)), 0.0);
    }
}
