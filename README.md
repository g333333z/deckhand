# Deckhand: a free, open-source app for the Monogram Creative Console (Windows)

**Deckhand** is a simple, friendly replacement for the Monogram Creator software. It drives the **Monogram Creative Console** (formerly Palette Gear) directly over USB: the Core with its screen, the button and dial modules, and the Orbiter. Set what every key, dial and Orbiter move does in plain language, give each app its own setup, and Deckhand switches between them automatically as you change programs.

![Deckhand's window: a Monogram Creative Console drawn with its Core, button module, two dial modules and the Orbiter, in a Premiere Pro setup, with the left dial's actions and light colour being edited](docs/editor.jpg)

> Deckhand is an independent community project. It is not made by, endorsed by or affiliated with Monogram. "Monogram" and "Creative Console" are their trademarks, used here only to say which hardware Deckhand works with.

## Why we built it

The official Monogram Creator app kept failing to connect, crashing or losing settings, which left a beautiful piece of hardware sitting on the desk doing nothing. [Reprise](https://github.com/rvanraamsdonk/reprise) showed that the Console can be driven without Monogram's software, but its options are aimed at MIDI and power users. Deckhand builds on Reprise's device code and puts a simpler app on top. Each control is set up in a sentence ("turn left: Volume down, turn right: Volume up"). There is no MIDI, no scripting and no account. Everything stays on your own PC.

## Features

**Works without Monogram Creator**
- Talks to the Console's Core directly over its USB serial port. No Monogram software, drivers or account needed.
- Finds the Console by itself, reconnects when you unplug and plug it back in, and clears any actions an older app left stored on the Core.

**Setups for every app (unlimited profiles)**
- Make as many setups as you like, each with its own name, light colour and screen picture.
- Setups switch on automatically when an app comes to the front, matched by program (for example `Adobe Premiere Pro.exe`) or by words in the window title (useful for web apps such as Canva in a browser).
- An **Everywhere** setup covers every other app.
- Ready-made setups for **Adobe Premiere Pro**, **CapCut** and **Canva**, plus a general Everywhere setup with volume, scrolling, undo/redo, zoom and tab switching.
- Switch setups by hand from the Core's two buttons, the tray icon or the app window. Duplicate a setup, reset it to its ready-made version, or delete it.

**Plain-language controls**
- Each key, dial press, dial turn, Orbiter spin and Orbiter tilt can do one of:
  - a **keyboard shortcut**: click and press the keys to record it;
  - a **media key**: volume, mute, play/pause, next or previous track;
  - **scrolling**: up, down, left or right;
  - **open** an app, file, folder or web address;
  - **switch setup**;
  - **press an app's own button** by its name, for buttons with no keyboard shortcut (for example "Dictate" in the Claude app, so one key starts and stops dictation in the chat you're in);
  - nothing.
- Quick-pick chips for common actions and for each supported app's own shortcuts.
- Dial sensitivity: choose how far to turn for each step.
- Orbiter tilt repeats its action, faster the further you tilt.
- Name each action. Button names appear on the console's screen.
- Touch any control on the console and it is selected in the editor, so you never hunt for "dial 2 on module 3".

**A console you can see**
- The window draws your console as it looks on your desk: brushed aluminium modules, keycaps, dials and the Orbiter, with each action printed on it.
- Only modules that are actually plugged in are shown.
- Drag modules and rotate them to match your own arrangement. The picture scales to fill the window.

![Setup settings for CapCut: name, light colour, the apps it turns on for, its screen picture and slideshow](docs/setup-settings.jpg)

**Lights**
- Pick a light colour for the whole setup, or for each key, dial, the Orbiter ring and the Core buttons.
- Dials and the Orbiter ring run through the colours as you turn them, then settle back. This can be switched off.
- Adjustable light brightness.

**The Core's screen**
- Give each setup a picture or icon. Choose any image (it is cropped to fit), or make an icon from up to three letters in the setup's colour.
- Slideshows: add several pictures to a setup and the screen changes every 10 seconds, or at whatever interval you choose.
- Without a picture, the screen shows the setup name and what the button module's keys do.

**Stays out of the way**
- Runs in the background. Closing the window doesn't stop it: your console keeps working, and Deckhand stays in the system tray. From there you can open the window, pick a setup, turn auto-switching on or off, pause, or quit.
- Pause stops all actions without unplugging. Controls don't fire while Deckhand's own window is in front, so you can test and pick them safely.
- Only one copy runs at a time. Opening it again just brings the window up.
- The settings window is a local page at `http://127.0.0.1:17650`, reachable only from your own PC, and opened as its own window with Microsoft Edge.
- Settings are saved in `%APPDATA%\Deckhand\config.json`, and pictures in `%APPDATA%\Deckhand\images`.

## Hardware

Tested on one Creative Console with firmware **2.0.18**, using the **Core**, the **3-button module**, two **3-dial modules** and the **Orbiter**.

The Slider module and the single-control modules are recognised by the code but **haven't been tested** on real hardware. Reports are welcome.

Known limits of the Console's firmware:
- The Orbiter ring shows one colour at a time; its LEDs can't be lit one by one.
- A full-screen picture takes about a second to draw, so animated GIFs and video aren't practical.

## Install

Deckhand is for **Windows 10 and 11**. Microsoft Edge must be installed; it comes with Windows.

**Download:** get `deckhand.exe` from the [latest release](../../releases/latest) and run it. Windows SmartScreen may warn that the app is unrecognised, because the file isn't code-signed: choose *More info* then *Run anyway*, or build it yourself (below).

Quit Monogram Creator (or any other app using the Console) first: only one program can talk to the Console at a time.

**Start with Windows:** press `Win+R`, type `shell:startup`, and in that folder create a shortcut to `deckhand.exe --hidden`.

## Build from source

Deckhand is written in Rust. It has been built and tested with the stable `x86_64-pc-windows-gnullvm` toolchain and [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw) (UCRT) on the `PATH`:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnullvm
cargo +stable-x86_64-pc-windows-gnullvm build --release
```

The app ends up at `target\release\deckhand.exe`. Run the tests with `cargo +stable-x86_64-pc-windows-gnullvm test --release --bin deckhand`.

`examples/screenbench.rs` and `examples/ringprobe.rs` are small hardware experiments: one times how fast the screen takes pictures, the other tests the Orbiter ring's LEDs. Quit Deckhand before running them.

## How it works

- `vendor/reprise-core`: the device protocol from Reprise (MIT): USB serial at 300000 baud, MessagePack messages, module layout, LEDs and the 240×240 RGB565 screen.
- `src/runtime.rs`: connects to the Console, turns control movement into actions, follows the app in front, and drives the lights and the screen.
- `src/input.rs`: sends keys, media keys and scrolling with Windows `SendInput`.
- `src/server.rs` and `ui/index.html`: the local settings page.
- `src/main.rs`: the tray icon and the window.

## Credits and licence

Deckhand is MIT licensed; see [LICENSE](LICENSE). The device code in `vendor/reprise-core` comes from [Reprise](https://github.com/rvanraamsdonk/reprise) by Contenu, MIT licensed. Thank you for working out the Console's protocol.

Contributions are welcome: open an issue or a pull request.

*Keywords: Monogram Creative Console software, Monogram Creator alternative, Monogram Creator not working, Palette Gear software, Monogram Orbiter, Monogram Core, macro keys, Premiere Pro controller, CapCut controller, Canva shortcuts, open source, Windows.*
