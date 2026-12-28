//! Setups (what each control does) and where they are saved.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Something a control can do.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Action {
    /// What people see, such as "Frame forward". Empty means "describe it".
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum What {
    #[default]
    None,
    /// A key combination such as ["Ctrl", "Shift", "Z"].
    Keys { keys: Vec<String> },
    /// volume_up, volume_down, mute, play_pause, next, previous, stop.
    Media { key: String },
    /// up, down, left or right, in mouse-wheel notches.
    Scroll {
        direction: String,
        #[serde(default = "one")]
        amount: i32,
    },
    /// A program, file, folder or web address.
    Open { target: String },
    /// next or previous setup.
    Setup { which: String },
    /// Press a button in the app in front, by its name ("Dictate|Stop dictation").
    Press { button: String },
}

fn one() -> i32 {
    1
}

/// What one control does. Turning and tilting controls use both actions
/// (`a` for left/down/back, `b` for right/up/forward); buttons use `a`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    #[serde(default)]
    pub a: Action,
    #[serde(default)]
    pub b: Action,
    /// Dial clicks needed for one action: 1 is the most sensitive.
    #[serde(default = "one_u8")]
    pub step: u8,
    /// This control's light, "#rrggbb". None: the setup's colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn one_u8() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub id: String,
    pub name: String,
    /// LED colour, "#rrggbb".
    #[serde(default = "white")]
    pub color: String,
    /// Program file names it switches on for, such as "Adobe Premiere Pro.exe".
    #[serde(default)]
    pub apps: Vec<String>,
    /// Words in a window title it switches on for, for web apps such as Canva.
    #[serde(default)]
    pub titles: Vec<String>,
    /// Control id ("dial3x0.dial1") to what it does.
    #[serde(default)]
    pub controls: BTreeMap<String, Binding>,
    /// Pictures the screen cycles through, by image id. Empty: the setup's own picture.
    #[serde(default)]
    pub slides: Vec<String>,
    /// Seconds each slide stays up.
    #[serde(default = "ten")]
    pub slide_secs: u32,
}

fn ten() -> u32 {
    10
}

fn white() -> String {
    "#ffffff".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub setups: Vec<Setup>,
    /// Switch setups with the program in front.
    #[serde(default = "yes")]
    pub follow_apps: bool,
    /// LED brightness, 0 to 100.
    #[serde(default = "full")]
    pub brightness: u8,
    /// Where each module sits in the window's picture of the console,
    /// keyed by module ("dial3x0").
    #[serde(default)]
    pub layout: BTreeMap<String, Placement>,
    /// Lights of dials and the Orbiter shift colour as they turn.
    #[serde(default = "yes")]
    pub light_motion: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    /// Degrees clockwise: 0, 90, 180 or 270.
    #[serde(default)]
    pub rot: u16,
}

fn yes() -> bool {
    true
}
fn full() -> u8 {
    100
}

/// The setup used when no other one matches the program in front.
pub const EVERYWHERE: &str = "everywhere";

impl Config {
    pub fn setup(&self, id: &str) -> Option<&Setup> {
        self.setups.iter().find(|s| s.id == id)
    }

    /// The setup for this program and window title, else "Everywhere".
    pub fn pick(&self, program: &str, title: &str) -> String {
        let program = stem(program);
        let title = title.to_lowercase();
        self.setups
            .iter()
            .filter(|s| s.id != EVERYWHERE)
            .find(|s| {
                s.apps.iter().any(|a| {
                    let a = stem(a);
                    match a.strip_suffix('*') {
                        Some(prefix) => program.starts_with(prefix),
                        None => !a.is_empty() && program == a,
                    }
                }) || s.titles.iter().any(|t| !t.trim().is_empty() && title.contains(&t.trim().to_lowercase()))
            })
            .map(|s| s.id.clone())
            .unwrap_or_else(|| EVERYWHERE.into())
    }
}

fn stem(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.rsplit(['\\', '/']).next().unwrap_or(&name).to_owned();
    name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
}

/// The settings folder, %APPDATA%\Deckhand. Started from somewhere without
/// the usual environment, Deckhand still finds the same folder through the
/// user's profile, so it never starts over with blank settings.
pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming")))
        .or_else(|| {
            std::env::current_exe().ok().and_then(|exe| {
                // %LOCALAPPDATA%\Programs\Deckhand\deckhand.exe -> %USERPROFILE%\AppData\Roaming
                exe.ancestors().nth(4).map(|appdata| appdata.join("Roaming"))
            })
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("Deckhand")
}

/// Side of the Core's screen and of stored screen pictures.
pub const IMAGE_SIZE: usize = 240;

/// Setup ids are used in file names: letters, digits and dashes only.
pub fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Where a setup's screen picture lives: raw RGBA for the console, PNG for the window.
pub fn image_path(id: &str, ext: &str) -> PathBuf {
    dir().join("images").join(format!("{id}.{ext}"))
}

/// The setup's screen picture as 240x240 RGBA, if it has one.
pub fn image_rgba(id: &str) -> Option<Vec<u8>> {
    if !safe_id(id) {
        return None;
    }
    let bytes = std::fs::read(image_path(id, "rgba")).ok()?;
    (bytes.len() == IMAGE_SIZE * IMAGE_SIZE * 4).then_some(bytes)
}

fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn load() -> Config {
    let text = std::fs::read_to_string(path()).ok();
    let parsed = text.as_deref().map(serde_json::from_str::<Config>);
    if let Some(Err(_)) = parsed {
        // Keep a copy of settings we can't read, so starting fresh never loses them.
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = std::fs::copy(path(), dir().join(format!("config.unreadable-{stamp}.json")));
    }
    let mut config = parsed.and_then(Result::ok).unwrap_or_else(defaults);
    if config.setup(EVERYWHERE).is_none() {
        config.setups.insert(0, defaults().setups.remove(0));
    }
    config
}

pub fn save(config: &Config) -> Result<()> {
    std::fs::create_dir_all(dir()).context("cannot create the settings folder")?;
    let tmp = path().with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(config)?).context("cannot write settings")?;
    std::fs::rename(&tmp, path()).context("cannot save settings")?;
    Ok(())
}

// ---- Ready-made setups -------------------------------------------------

fn keys(name: &str, combo: &str) -> Action {
    Action { name: name.into(), what: What::Keys { keys: split_combo(combo) } }
}

/// "Ctrl+Shift+Z" to ["Ctrl", "Shift", "Z"]; a trailing "+" is the plus key.
pub fn split_combo(combo: &str) -> Vec<String> {
    let mut parts: Vec<String> = combo.split('+').filter(|p| !p.is_empty()).map(str::to_owned).collect();
    if combo.ends_with("++") || combo == "+" {
        parts.push("+".into());
    }
    parts
}

fn media(name: &str, key: &str) -> Action {
    Action { name: name.into(), what: What::Media { key: key.into() } }
}

fn scroll(name: &str, direction: &str, amount: i32) -> Action {
    Action { name: name.into(), what: What::Scroll { direction: direction.into(), amount } }
}

fn setup_switch(name: &str, which: &str) -> Action {
    Action { name: name.into(), what: What::Setup { which: which.into() } }
}

fn turn(a: Action, b: Action) -> Binding {
    Binding { a, b, step: 1, color: None }
}

fn slow(a: Action, b: Action, step: u8) -> Binding {
    Binding { a, b, step, color: None }
}

fn press(a: Action) -> Binding {
    Binding { a, ..Default::default() }
}

fn controls(pairs: Vec<(&str, Binding)>) -> BTreeMap<String, Binding> {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// Core buttons switch setups in every setup.
fn core_buttons() -> Vec<(&'static str, Binding)> {
    vec![
        ("core0.button1", press(setup_switch("Previous setup", "previous"))),
        ("core0.button2", press(setup_switch("Next setup", "next"))),
    ]
}

pub fn defaults() -> Config {
    let mut everywhere = vec![
        ("dial3x0.dial1", slow(media("Volume down", "volume_down"), media("Volume up", "volume_up"), 2)),
        ("dial3x0.dial2", turn(scroll("Scroll up", "up", 1), scroll("Scroll down", "down", 1))),
        ("dial3x0.dial3", turn(scroll("Scroll left", "left", 1), scroll("Scroll right", "right", 1))),
        ("dial3x0.press1", press(media("Mute", "mute"))),
        ("dial3x0.press2", press(media("Play / pause", "play_pause"))),
        ("dial3x0.press3", press(media("Next track", "next"))),
        ("dial3x1.dial1", slow(keys("Undo", "Ctrl+Z"), keys("Redo", "Ctrl+Y"), 3)),
        ("dial3x1.dial2", slow(keys("Zoom out", "Ctrl+-"), keys("Zoom in", "Ctrl+="), 2)),
        ("dial3x1.dial3", slow(keys("Previous tab", "Ctrl+Shift+Tab"), keys("Next tab", "Ctrl+Tab"), 3)),
        ("dial3x1.press1", press(keys("Save", "Ctrl+S"))),
        ("dial3x1.press2", press(keys("Actual size", "Ctrl+0"))),
        ("dial3x1.press3", press(keys("Close tab", "Ctrl+W"))),
        ("button3x0.button1", press(keys("Copy", "Ctrl+C"))),
        ("button3x0.button2", press(keys("Paste", "Ctrl+V"))),
        ("button3x0.button3", press(keys("Undo", "Ctrl+Z"))),
        ("orbiter0.ring", turn(scroll("Scroll up", "up", 1), scroll("Scroll down", "down", 1))),
        ("orbiter0.x", turn(scroll("Scroll left", "left", 1), scroll("Scroll right", "right", 1))),
        ("orbiter0.y", turn(scroll("Scroll down", "down", 1), scroll("Scroll up", "up", 1))),
    ];
    everywhere.extend(core_buttons());

    let mut premiere = vec![
        ("dial3x0.dial1", turn(keys("Frame back", "Left"), keys("Frame forward", "Right"))),
        ("dial3x0.dial2", slow(keys("5 frames back", "Shift+Left"), keys("5 frames forward", "Shift+Right"), 2)),
        ("dial3x0.dial3", slow(keys("Previous edit", "Up"), keys("Next edit", "Down"), 3)),
        ("dial3x0.press1", press(keys("Play / pause", "Space"))),
        ("dial3x0.press2", press(keys("Mark in", "I"))),
        ("dial3x0.press3", press(keys("Mark out", "O"))),
        ("dial3x1.dial1", slow(keys("Zoom out timeline", "-"), keys("Zoom in timeline", "="), 2)),
        ("dial3x1.dial2", slow(keys("Undo", "Ctrl+Z"), keys("Redo", "Ctrl+Shift+Z"), 3)),
        ("dial3x1.dial3", slow(keys("Nudge clip left", "Alt+Left"), keys("Nudge clip right", "Alt+Right"), 2)),
        ("dial3x1.press1", press(keys("Zoom to fit", "\\"))),
        ("dial3x1.press2", press(keys("Add marker", "M"))),
        ("dial3x1.press3", press(keys("Select clip at playhead", "D"))),
        ("button3x0.button1", press(keys("Cut at playhead", "Ctrl+K"))),
        ("button3x0.button2", press(keys("Ripple delete", "Shift+Delete"))),
        ("button3x0.button3", press(keys("Undo", "Ctrl+Z"))),
        ("orbiter0.ring", turn(keys("Frame back", "Left"), keys("Frame forward", "Right"))),
        ("orbiter0.x", turn(keys("Shuttle back", "J"), keys("Shuttle forward", "L"))),
        ("orbiter0.y", turn(scroll("Scroll down", "down", 1), scroll("Scroll up", "up", 1))),
    ];
    premiere.extend(core_buttons());

    let mut capcut = vec![
        ("dial3x0.dial1", turn(keys("Frame back", "Left"), keys("Frame forward", "Right"))),
        ("dial3x0.dial2", slow(keys("Jump back", "Shift+Left"), keys("Jump forward", "Shift+Right"), 2)),
        ("dial3x0.dial3", slow(keys("Previous clip", "Up"), keys("Next clip", "Down"), 3)),
        ("dial3x0.press1", press(keys("Play / pause", "Space"))),
        ("dial3x0.press2", press(keys("Add marker", "M"))),
        ("dial3x0.press3", press(keys("Delete", "Delete"))),
        ("dial3x1.dial1", slow(keys("Zoom out timeline", "Ctrl+-"), keys("Zoom in timeline", "Ctrl+="), 2)),
        ("dial3x1.dial2", slow(keys("Undo", "Ctrl+Z"), keys("Redo", "Ctrl+Shift+Z"), 3)),
        ("dial3x1.dial3", turn(scroll("Scroll up", "up", 1), scroll("Scroll down", "down", 1))),
        ("dial3x1.press1", press(keys("Copy", "Ctrl+C"))),
        ("dial3x1.press2", press(keys("Paste", "Ctrl+V"))),
        ("dial3x1.press3", press(keys("Duplicate", "Ctrl+D"))),
        ("button3x0.button1", press(keys("Split", "Ctrl+B"))),
        ("button3x0.button2", press(keys("Delete", "Delete"))),
        ("button3x0.button3", press(keys("Undo", "Ctrl+Z"))),
        ("orbiter0.ring", turn(keys("Frame back", "Left"), keys("Frame forward", "Right"))),
        ("orbiter0.x", turn(scroll("Scroll left", "left", 1), scroll("Scroll right", "right", 1))),
        ("orbiter0.y", turn(scroll("Scroll down", "down", 1), scroll("Scroll up", "up", 1))),
    ];
    capcut.extend(core_buttons());

    let mut canva = vec![
        ("dial3x0.dial1", turn(keys("Nudge left", "Left"), keys("Nudge right", "Right"))),
        ("dial3x0.dial2", turn(keys("Nudge up", "Up"), keys("Nudge down", "Down"))),
        ("dial3x0.dial3", slow(keys("Zoom out", "Ctrl+-"), keys("Zoom in", "Ctrl+="), 2)),
        ("dial3x0.press1", press(keys("Duplicate", "Ctrl+D"))),
        ("dial3x0.press2", press(keys("Group", "Ctrl+G"))),
        ("dial3x0.press3", press(keys("Fit to screen", "Ctrl+Alt+0"))),
        ("dial3x1.dial1", slow(keys("Undo", "Ctrl+Z"), keys("Redo", "Ctrl+Y"), 3)),
        ("dial3x1.dial2", turn(scroll("Scroll up", "up", 1), scroll("Scroll down", "down", 1))),
        ("dial3x1.dial3", slow(keys("Send backward", "Ctrl+["), keys("Bring forward", "Ctrl+]"), 3)),
        ("dial3x1.press1", press(keys("Copy", "Ctrl+C"))),
        ("dial3x1.press2", press(keys("Paste", "Ctrl+V"))),
        ("dial3x1.press3", press(keys("Delete", "Delete"))),
        ("button3x0.button1", press(keys("Copy style", "Ctrl+Alt+C"))),
        ("button3x0.button2", press(keys("Paste style", "Ctrl+Alt+V"))),
        ("button3x0.button3", press(keys("Undo", "Ctrl+Z"))),
        ("orbiter0.ring", turn(scroll("Scroll up", "up", 1), scroll("Scroll down", "down", 1))),
        ("orbiter0.x", turn(keys("Nudge left", "Left"), keys("Nudge right", "Right"))),
        ("orbiter0.y", turn(keys("Nudge down", "Down"), keys("Nudge up", "Up"))),
    ];
    canva.extend(core_buttons());

    Config {
        setups: vec![
            Setup {
                id: EVERYWHERE.into(),
                name: "Everywhere".into(),
                color: "#ffffff".into(),
                apps: vec![],
                titles: vec![],
                controls: controls(everywhere),
                slides: vec![],
                slide_secs: 10,
            },
            Setup {
                id: "premiere".into(),
                name: "Premiere Pro".into(),
                color: "#9b8cff".into(),
                apps: vec!["Adobe Premiere Pro.exe".into()],
                titles: vec![],
                controls: controls(premiere),
                slides: vec![],
                slide_secs: 10,
            },
            Setup {
                id: "capcut".into(),
                name: "CapCut".into(),
                color: "#20e3d2".into(),
                apps: vec!["CapCut.exe".into()],
                titles: vec![],
                controls: controls(capcut),
                slides: vec![],
                slide_secs: 10,
            },
            Setup {
                id: "canva".into(),
                name: "Canva".into(),
                color: "#00c4cc".into(),
                apps: vec!["Canva.exe".into()],
                titles: vec!["Canva".into()],
                controls: controls(canva),
                slides: vec![],
                slide_secs: 10,
            },
        ],
        follow_apps: true,
        brightness: 100,
        layout: BTreeMap::new(),
        light_motion: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_split_on_plus() {
        assert_eq!(split_combo("Ctrl+Shift+Z"), vec!["Ctrl", "Shift", "Z"]);
        assert_eq!(split_combo("Ctrl+="), vec!["Ctrl", "="]);
        assert_eq!(split_combo("Ctrl++"), vec!["Ctrl", "+"]);
    }

    #[test]
    fn programs_and_titles_pick_setups() {
        let c = defaults();
        assert_eq!(c.pick("C:\\x\\Adobe Premiere Pro.exe", "Project"), "premiere");
        assert_eq!(c.pick("capcut.EXE", ""), "capcut");
        assert_eq!(c.pick("msedge.exe", "My design - Canva - Edge"), "canva");
        assert_eq!(c.pick("notepad.exe", "notes"), EVERYWHERE);
    }

    #[test]
    fn config_round_trips_as_json() {
        let c = defaults();
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
    }
}
