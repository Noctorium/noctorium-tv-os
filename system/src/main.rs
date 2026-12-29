//! What the TV page of Noctorium TV OS may not do itself, for that page alone.

mod cmd;
mod firewall;
mod install;
mod network;
mod player;
mod signin;
mod sound;
mod system;
mod update;

use cmd::{bad, Fail, Res};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::{chown, OpenOptionsExt};
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const ORIGINS: [&str; 2] = ["http://127.0.0.1:7300", "http://localhost:7300"];
const KEY_FILE: &str = "/run/noctorium-tv/key";
pub const USER: &str = "noctorium";

fn main() {
    if let Err(Fail(_, message)) = serve() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn serve() -> Res<()> {
    let server = Server::http("127.0.0.1:7301").map_err(|e| Fail(500, format!("Port 7301: {e}")))?;
    let key = Arc::new(new_key()?);
    // The rules in /etc, which let nothing in at all, hold until these do.
    if let Err(Fail(_, message)) = firewall::load() {
        eprintln!("The firewall: {message}");
    }
    std::thread::spawn(player::watch);
    for request in server.incoming_requests() {
        let key = key.clone();
        std::thread::spawn(move || answer(request, &key));
    }
    Ok(())
}

/// A new key each time the machine starts, in a file only the user the player runs as can read. One from before
/// this service was restarted stays, or the page on the screen would be shut out.
fn new_key() -> Res<String> {
    if let Some(key) = std::fs::read_to_string(KEY_FILE).ok().filter(|key| key.len() == 64) {
        return Ok(key);
    }
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all("/run/noctorium-tv")?;
    let _ = std::fs::remove_file(KEY_FILE);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o400).open(KEY_FILE)?;
    file.write_all(key.as_bytes())?;
    chown(KEY_FILE, Some(system::user_id()?), None)?;
    Ok(key)
}

fn answer(mut request: Request, key: &str) {
    let header = |name: &'static str| {
        request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_owned())
    };
    let origin = header("Origin");
    let allowed = origin.as_deref().is_none_or(|o| ORIGINS.contains(&o));
    let known = header("X-Noctorium-Key").is_some_and(|k| same(&k, key));

    let result = if !allowed {
        Err(Fail(403, "This page may not use this service.".into()))
    } else if *request.method() == Method::Options {
        Ok(Value::Null)
    } else if !known {
        Err(Fail(401, "The key is missing or wrong.".into()))
    } else {
        body(&mut request).and_then(|b| route(request.method(), request.url(), &b))
    };

    let (status, value) = match result {
        Ok(Value::Null) => (204, String::new()),
        Ok(value) => (200, value.to_string()),
        Err(Fail(status, message)) => (status, json!({ "error": message }).to_string()),
    };
    let mut response = Response::from_string(value).with_status_code(status);
    let mut add = |name: &str, value: &str| response.add_header(Header::from_bytes(name, value).unwrap());
    add("Content-Type", "application/json");
    add("Cache-Control", "no-store");
    add("Vary", "Origin");
    if let Some(origin) = origin.filter(|_| allowed) {
        add("Access-Control-Allow-Origin", &origin);
        add("Access-Control-Allow-Methods", "GET, POST");
        add("Access-Control-Allow-Headers", "X-Noctorium-Key, Content-Type");
        add("Access-Control-Max-Age", "600");
    }
    let _ = request.respond(response);
}

/// Compares without stopping at the first difference, which would tell how much of a guess was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn body(request: &mut Request) -> Res<Value> {
    let mut text = String::new();
    if request.as_reader().take(16 * 1024).read_to_string(&mut text).is_err() {
        return bad("The request could not be read.");
    }
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text).or_else(|_| bad("The request is not valid JSON."))
}

fn route(method: &Method, path: &str, body: &Value) -> Res<Value> {
    let text = |name: &str| match body[name].as_str() {
        Some(value) => Ok(value),
        None => bad(&format!("“{name}” is missing.")),
    };
    let done = |_| json!({ "ok": true });
    match (method, path) {
        (Method::Get, "/status") => system::status(),
        (Method::Get, "/wifi") => network::wifi(),
        (Method::Post, "/wifi/connect") => {
            network::wifi_connect(text("ssid")?, body["password"].as_str().unwrap_or("")).map(done)
        }
        (Method::Post, "/wifi/forget") => network::wifi_forget(text("ssid")?).map(done),
        (Method::Get, "/bluetooth") => network::bluetooth(),
        (Method::Post, "/bluetooth/scan") => network::bluetooth_scan().map(done),
        (Method::Post, "/bluetooth/pair") => network::bluetooth_pair(text("address")?).map(done),
        (Method::Post, "/bluetooth/remove") => network::bluetooth_remove(text("address")?).map(done),
        (Method::Get, "/sound") => sound::list(),
        (Method::Post, "/sound") => sound::select(text("id")?).map(done),
        (Method::Get, "/screen") => system::screen(),
        (Method::Post, "/screen") => system::set_screen(text("id")?).map(done),
        (Method::Post, "/language") => system::set_language("", text("language")?).map(done),
        (Method::Post, "/timezone") => system::set_timezone("", text("timezone")?).map(done),
        (Method::Post, "/power") => system::power(text("action")?).map(done),
        (Method::Get, "/firewall") => Ok(firewall::status()),
        (Method::Post, "/firewall") => match body["phone"].as_bool() {
            Some(on) => firewall::set_phone(on).map(done),
            None => bad("“phone” is missing."),
        },
        (Method::Get, "/signin") => Ok(signin::status()),
        (Method::Post, "/signin") => signin::start(text("service")?, body["url"].as_str()).map(done),
        (Method::Post, "/signin/seen") => Ok(done(signin::seen())),
        (Method::Get, "/update") => Ok(update::status()),
        (Method::Post, "/update") => update::start(),
        (Method::Get, "/disks") => install::disks(),
        (Method::Get, "/install") => install::status(),
        (Method::Post, "/install") => {
            install::start(text("disk")?, text("fingerprint")?, text("language")?, text("timezone")?)
        }
        _ => Err(Fail(404, "There is no such request.".into())),
    }
}
