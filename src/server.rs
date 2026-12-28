//! The local web server behind the setup window. It only answers this
//! computer, and only pages it served itself may change anything.

use std::io::Read;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use serde_json::json;
use tiny_http::{Header, Method, Request, Response, Server};

use crate::config::{self, Config};
use crate::runtime::Shared;

pub const PORT: u16 = 17650;
static BOOT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

/// Changes each time Deckhand starts.
fn boot() -> u64 {
    *BOOT.get_or_init(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    })
}
const PAGE: &str = include_str!("../ui/index.html");

pub fn bind() -> Result<Server> {
    Server::http(("127.0.0.1", PORT)).map_err(|e| anyhow!("cannot listen on port {PORT}: {e}"))
}

pub fn serve(server: Server, shared: Arc<Shared>) {
    for request in server.incoming_requests() {
        handle(&shared, request);
    }
}

fn header(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_owned())
}

fn reply(request: Request, status: u16, kind: &str, body: Vec<u8>) {
    let header = Header::from_bytes("Content-Type", kind).expect("valid header");
    let no_store = Header::from_bytes("Cache-Control", "no-store").expect("valid header");
    let _ = request.respond(Response::from_data(body).with_status_code(status).with_header(header).with_header(no_store));
}

fn json_reply(request: Request, status: u16, value: serde_json::Value) {
    reply(request, status, "application/json", value.to_string().into_bytes());
}

fn handle(shared: &Shared, mut request: Request) {
    // The Host header must name this machine: no DNS rebinding.
    let host = header(&request, "Host").unwrap_or_default();
    if host != format!("127.0.0.1:{PORT}") && host != format!("localhost:{PORT}") {
        return reply(request, 403, "text/plain", b"forbidden".to_vec());
    }
    let method = request.method().clone();
    let url = request.url().split('?').next().unwrap_or("/").to_owned();
    // Changes need a header that other web pages cannot send without asking.
    // Changes only come from a window this run of Deckhand served. A window
    // left open from before a restart holds old settings and must reload first.
    if method != Method::Get && header(&request, "X-Deckhand").as_deref() != Some(boot().to_string().as_str()) {
        return reply(request, 409, "text/plain", b"reload".to_vec());
    }
    let mut body = String::new();
    let _ = request.as_reader().take(4 << 20).read_to_string(&mut body);

    match (method, url.as_str()) {
        (Method::Get, "/") | (Method::Get, "/index.html") => {
            reply(request, 200, "text/html; charset=utf-8", PAGE.replace("__BOOT__", &boot().to_string()).into_bytes())
        }
        (Method::Get, "/icon.svg") => {
            reply(request, 200, "image/svg+xml", include_bytes!("../ui/icon.svg").to_vec())
        }
        (Method::Get, "/icon.png") => reply(request, 200, "image/png", include_bytes!("../ui/icon.png").to_vec()),
        (Method::Get, "/api/state") => {
            let live = shared.live.lock().unwrap().clone();
            let paused = *shared.paused.lock().unwrap();
            let mut value = serde_json::to_value(live).unwrap_or_default();
            value["paused"] = json!(paused);
            // Changes each time Deckhand starts, so an open window knows to reload.
            value["boot"] = json!(boot());
            json_reply(request, 200, value)
        }
        (Method::Get, "/api/config") => {
            let config = shared.config.lock().unwrap().clone();
            json_reply(request, 200, serde_json::to_value(config).unwrap_or_default())
        }
        (Method::Put, "/api/config") => match serde_json::from_str::<Config>(&body) {
            Ok(config) => match config::save(&config) {
                Ok(()) => {
                    shared.set_config(config);
                    json_reply(request, 200, json!({"ok": true}))
                }
                Err(e) => json_reply(request, 500, json!({"error": format!("{e:#}")})),
            },
            Err(e) => json_reply(request, 400, json!({"error": e.to_string()})),
        },
        (Method::Post, "/api/defaults") => {
            // Puts back one ready-made setup, or adds it if it is missing.
            let wanted: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let id = wanted["id"].as_str().unwrap_or_default().to_owned();
            let Some(fresh) = config::defaults().setups.into_iter().find(|s| s.id == id) else {
                return json_reply(request, 404, json!({"error": "no such ready-made setup"}));
            };
            let mut config = shared.config.lock().unwrap().clone();
            match config.setups.iter_mut().find(|s| s.id == id) {
                Some(existing) => *existing = fresh,
                None => config.setups.push(fresh),
            }
            if let Err(e) = config::save(&config) {
                return json_reply(request, 500, json!({"error": format!("{e:#}")}));
            }
            shared.set_config(config);
            json_reply(request, 200, json!({"ok": true}))
        }
        (Method::Post, "/api/activate") => {
            let wanted: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            if let Some(id) = wanted["id"].as_str() {
                shared.choose(id);
            }
            json_reply(request, 200, json!({"ok": true}))
        }
        (Method::Post, "/api/pause") => {
            let wanted: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            *shared.paused.lock().unwrap() = wanted["paused"].as_bool().unwrap_or(false);
            json_reply(request, 200, json!({"ok": true}))
        }
        (method, path) if path.starts_with("/api/image/") => {
            let id = &path["/api/image/".len()..];
            if !config::safe_id(id) {
                return reply(request, 400, "text/plain", b"bad setup id".to_vec());
            }
            match method {
                Method::Get => match std::fs::read(config::image_path(id, "png")) {
                    Ok(png) => reply(request, 200, "image/png", png),
                    Err(_) => reply(request, 404, "text/plain", b"no picture".to_vec()),
                },
                Method::Put => match save_image(id, &body) {
                    Ok(()) => {
                        shared.redraw();
                        json_reply(request, 200, json!({"ok": true}))
                    }
                    Err(e) => json_reply(request, 400, json!({"error": format!("{e:#}")})),
                },
                Method::Delete => {
                    let _ = std::fs::remove_file(config::image_path(id, "png"));
                    let _ = std::fs::remove_file(config::image_path(id, "rgba"));
                    shared.redraw();
                    json_reply(request, 200, json!({"ok": true}))
                }
                _ => reply(request, 405, "text/plain", b"not allowed".to_vec()),
            }
        }
        _ => reply(request, 404, "text/plain", b"not found".to_vec()),
    }
}

/// Stores a screen picture the window prepared: a PNG to show in the window
/// and the same picture as 240x240 RGBA for the console.
fn save_image(id: &str, body: &str) -> Result<()> {
    use base64::Engine;
    let value: serde_json::Value = serde_json::from_str(body)?;
    let decode = |key: &str| -> Result<Vec<u8>> {
        let text = value[key].as_str().ok_or_else(|| anyhow!("missing {key}"))?;
        Ok(base64::engine::general_purpose::STANDARD.decode(text)?)
    };
    let png = decode("png")?;
    let rgba = decode("rgba")?;
    if rgba.len() != config::IMAGE_SIZE * config::IMAGE_SIZE * 4 {
        return Err(anyhow!("the picture must be 240 by 240 pixels"));
    }
    if !png.starts_with(b"\x89PNG") {
        return Err(anyhow!("the preview is not a PNG"));
    }
    std::fs::create_dir_all(config::image_path(id, "png").parent().expect("has a folder"))?;
    std::fs::write(config::image_path(id, "rgba"), rgba)?;
    std::fs::write(config::image_path(id, "png"), png)?;
    Ok(())
}
