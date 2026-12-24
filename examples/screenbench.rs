//! Times how fast the Core's screen takes pictures, with different chunk
//! sizes and pauses. Stop Deckhand first: only one program can hold the port.
//! Each trial fills the screen with its own colour and number, so a dropped
//! chunk shows up as a band of the previous colour.

use std::io::Write;
use std::time::{Duration, Instant};

use reprise_core::display::{self, Screen};
use reprise_core::protocol::{self, Deframer, HostMsg, DISPLAY_SIZE};

fn rgb565(r: u8, g: u8, b: u8) -> [u8; 2] {
    let v = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
    v.to_be_bytes()
}

fn frame(n: usize, label: &str, colour: (u8, u8, u8)) -> Vec<u8> {
    let screen = Screen {
        title: format!("TEST {n}"),
        subtitle: label.into(),
        lines: vec![],
        logo: None,
    };
    let mut img = display::render(&screen, 0);
    let bg = rgb565(colour.0, colour.1, colour.2);
    for px in img.chunks_mut(2) {
        if px == [0, 0] {
            px.copy_from_slice(&bg);
        }
    }
    img
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let port_name = protocol_port()?;
    let hold = Duration::from_millis(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(4000));
    let mut port = serialport::new(&port_name, protocol::BAUD_RATE).timeout(Duration::from_millis(100)).open()?;
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(50));
    let mut deframer = Deframer::new();
    let mut drain = |port: &mut Box<dyn serialport::SerialPort>, wait: Duration| -> usize {
        let until = Instant::now() + wait;
        let mut got = 0;
        let mut buf = [0u8; 4096];
        loop {
            let n = port.bytes_to_read().unwrap_or(0) as usize;
            if n > 0 {
                let n = n.min(buf.len());
                if port.read_exact(&mut buf[..n]).is_ok() {
                    for payload in deframer.push(&buf[..n]) {
                        if let Ok(msgs) = protocol::decode(&payload) {
                            for m in msgs {
                                got += 1;
                                let s = format!("{m:?}");
                                if !s.starts_with("Input") && !s.starts_with("Check") {
                                    println!("    device: {}", &s[..s.len().min(110)]);
                                }
                            }
                        }
                    }
                }
            } else if Instant::now() >= until {
                return got;
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    };
    port.write_all(&HostMsg::GetVersion.encode())?;
    drain(&mut port, Duration::from_millis(600));

    // (rows per chunk, pause after each chunk in ms)
    let trials: &[(usize, u64)] =
        &[(4, 25), (4, 10), (4, 5), (4, 2), (4, 0), (8, 5), (8, 0), (16, 5), (16, 0), (24, 0), (30, 0)];
    let colours = [(200, 40, 40), (40, 160, 60), (40, 70, 200), (190, 140, 20), (140, 40, 170), (20, 150, 150)];
    println!("trial  rows  pause  chunks  bytes/chunk  send time  => frames/s");
    for (i, &(rows, gap)) in trials.iter().enumerate() {
        let n = i + 1;
        let img = frame(n, &format!("{rows} rows, {gap} ms"), colours[i % colours.len()]);
        let block = DISPLAY_SIZE * rows * 2;
        let msgs: Vec<Vec<u8>> = img
            .chunks(block)
            .enumerate()
            .map(|(k, c)| {
                let y0 = (k * rows) as u16;
                HostMsg::WriteDisplay { y0, y1: y0 + rows as u16, data: c.to_vec() }.encode()
            })
            .collect();
        let start = Instant::now();
        for m in &msgs {
            port.write_all(m)?;
            if gap > 0 {
                std::thread::sleep(Duration::from_millis(gap));
            }
        }
        port.flush()?;
        let took = start.elapsed();
        port.write_all(&HostMsg::InvokeDisplay(protocol::DISPLAY_ON).encode())?;
        println!(
            "{n:>5}  {rows:>4}  {gap:>3}ms  {:>6}  {:>11}  {:>7.0}ms  => {:.1}",
            msgs.len(),
            msgs[0].len(),
            took.as_secs_f64() * 1000.0,
            1.0 / took.as_secs_f64()
        );
        std::io::stdout().flush().ok();
        // Is the Core still answering?
        port.write_all(&HostMsg::GetVersion.encode())?;
        drain(&mut port, hold);
    }
    Ok(())
}

fn protocol_port() -> anyhow::Result<String> {
    reprise_core::device::find_port()?.ok_or_else(|| anyhow::anyhow!("no Core found"))
}
