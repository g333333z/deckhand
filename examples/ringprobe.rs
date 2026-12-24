//! Tries to light the Orbiter ring's LEDs one at a time, using the
//! sub-LED key that the 3x modules use, and shows the LED number on the
//! screen so a person can say which steps lit a single spot.
//! Stop Deckhand first: only one program can hold the port.

use std::io::Write;
use std::time::{Duration, Instant};

use reprise_core::display::{self, Screen};
use reprise_core::layout::{Layout, ModuleKind};
use reprise_core::protocol::{self, Deframer, DeviceMsg, HostMsg, LED_COMMIT, LED_KEY_MODULE, LED_KEY_SUBMODULE};

type Port = Box<dyn serialport::SerialPort>;

fn send(port: &mut Port, msg: &HostMsg) -> anyhow::Result<()> {
    port.write_all(&msg.encode())?;
    std::thread::sleep(msg.gap().max(Duration::from_millis(10)));
    Ok(())
}

fn show(port: &mut Port, title: &str, sub: &str) -> anyhow::Result<()> {
    let screen = Screen { title: title.into(), subtitle: sub.into(), lines: vec![], logo: None };
    for m in display::messages(&display::render(&screen, 0), false) {
        send(port, &m)?;
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let count: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(16);
    let name = reprise_core::device::find_port()?.ok_or_else(|| anyhow::anyhow!("no Core found"))?;
    let mut port: Port = serialport::new(&name, protocol::BAUD_RATE).timeout(Duration::from_millis(100)).open()?;
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(50));
    send(&mut port, &HostMsg::GetVersion)?;
    send(&mut port, &HostMsg::GetLayout)?;

    let mut deframer = Deframer::new();
    let mut buf = [0u8; 4096];
    let until = Instant::now() + Duration::from_secs(5);
    let mut layout = None;
    while layout.is_none() && Instant::now() < until {
        let n = port.bytes_to_read()? as usize;
        if n == 0 {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let n = n.min(buf.len());
        port.read_exact(&mut buf[..n])?;
        for payload in deframer.push(&buf[..n]) {
            for m in protocol::decode(&payload).unwrap_or_default() {
                if let DeviceMsg::Layout(root) = m {
                    layout = Some(Layout::from_root(&root));
                }
            }
        }
    }
    let layout = layout.ok_or_else(|| anyhow::anyhow!("no layout"))?;
    let orbiter = layout.modules.iter().find(|m| m.kind == ModuleKind::Orbiter).ok_or_else(|| anyhow::anyhow!("no Orbiter"))?;
    let id = orbiter.local_id;
    println!("Orbiter is module {id}");

    const RED: u32 = 0xFF;
    // Ring dark first.
    send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_MODULE, value: 0 })?;
    for i in 0..count {
        send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: i << 24 })?;
    }
    send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: LED_COMMIT })?;
    show(&mut port, "RING TEST", "ring should be dark")?;
    std::thread::sleep(Duration::from_millis(2500));

    for i in 0..count {
        if i > 0 {
            send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: (i - 1) << 24 })?;
        }
        send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: RED | i << 24 })?;
        send(&mut port, &HostMsg::SetModule { id, key: LED_KEY_SUBMODULE, value: LED_COMMIT })?;
        show(&mut port, &format!("LED {i}"), "red spot?")?;
        println!("LED {i}");
        std::io::stdout().flush().ok();
        std::thread::sleep(Duration::from_millis(1200));
    }
    show(&mut port, "DONE", "")?;
    Ok(())
}
