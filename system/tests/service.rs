//! The real program on its real port. Needs root and a `noctorium` user, as in tests/Dockerfile.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::MetadataExt;
use std::process::{Child, Command};

struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn ask(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
    let mut to = TcpStream::connect("127.0.0.1:7301").unwrap();
    let headers: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    let length = body.len();
    write!(to, "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {length}\r\n{headers}\r\n{body}").unwrap();
    let mut text = String::new();
    to.read_to_string(&mut text).unwrap();
    (text[9..12].parse().unwrap(), text)
}

#[test]
fn answers_only_the_page_with_the_key() {
    let _ = std::fs::remove_file("/run/noctorium-tv/key");
    let _service = Service(Command::new(env!("CARGO_BIN_EXE_noctorium-tv-system")).spawn().unwrap());
    let mut key = String::new();
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        key = std::fs::read_to_string("/run/noctorium-tv/key").unwrap_or_default();
        if key.len() == 64 {
            break;
        }
    }
    let file = std::fs::metadata("/run/noctorium-tv/key").unwrap();
    let user = Command::new("id").args(["-u", "noctorium"]).output().unwrap().stdout;
    assert_eq!((file.mode() & 0o777, file.uid().to_string()), (0o400, String::from_utf8(user).unwrap().trim().into()));

    let with_key = ("X-Noctorium-Key", key.as_str());
    let page = ("Origin", "http://127.0.0.1:7300");
    let status = |headers: &[(&str, &str)]| ask("GET", "/status", headers, "");

    assert_eq!(status(&[]).0, 401);
    assert_eq!(status(&[page]).0, 401);
    assert_eq!(status(&[("X-Noctorium-Key", &"0".repeat(64)), page]).0, 401);
    for origin in ["https://example.com", "null", "http://127.0.0.1:7300.example.com", "http://localhost:7301"] {
        let (code, text) = status(&[with_key, ("Origin", origin)]);
        assert_eq!(code, 403, "{origin}");
        assert!(!text.contains("Access-Control-Allow-Origin"));
        assert_eq!(ask("OPTIONS", "/status", &[("Origin", origin)], "").0, 403);
    }
    let (code, text) = ask("OPTIONS", "/wifi/connect", &[("Origin", "http://localhost:7300")], "");
    assert_eq!(code, 204);
    assert!(text.contains("Access-Control-Allow-Origin: http://localhost:7300"));
    assert!(text.contains("X-Noctorium-Key"));

    let (code, text) = status(&[with_key, page]);
    assert_eq!(code, 200);
    assert!(text.contains(r#""live":false"#), "{text}");

    let post = |path: &str, body: &str| ask("POST", path, &[with_key, page], body);
    assert_eq!(post("/language", r#"{"language":"xx"}"#).0, 400);
    assert_eq!(post("/language", "not json").0, 400);
    assert_eq!(post("/timezone", "{}").0, 400);
    assert_eq!(post("/power", r#"{"action":"explode"}"#).0, 400);
    assert_eq!(post("/nothing", "").0, 404);
    assert_eq!(post("/firewall", r#"{"phone":"yes"}"#).0, 400);
    assert_eq!(post("/signin", r#"{"service":"other","url":"file:///etc/shadow"}"#).0, 400);
    assert!(ask("GET", "/signin", &[with_key], "").1.contains(r#""state":"none""#));
    let firewall = || ask("GET", "/firewall", &[with_key], "").1;
    assert!(firewall().contains(r#""on":true"#) && firewall().contains(r#""phone":false"#), "{}", firewall());
    assert_eq!(post("/firewall", r#"{"phone":true}"#).0, 200);
    assert!(firewall().contains(r#""phone":true"#));
    assert_eq!(post("/firewall", r#"{"phone":false}"#).0, 200);
    assert!(firewall().contains(r#""phone":false"#));
    assert_eq!(post("/language", r#"{"language":"ru"}"#).0, 200);
    assert_eq!(post("/timezone", r#"{"timezone":"Europe/Moscow"}"#).0, 200);
    let (_, text) = status(&[with_key]);
    assert!(text.contains(r#""language":"ru""#) && text.contains(r#""timezone":"Europe/Moscow""#), "{text}");

    // Not started from the stick, so no disk may even be listed.
    assert_eq!(ask("GET", "/disks", &[with_key], "").0, 409);
    let install = r#"{"disk":"/dev/sda","fingerprint":"0","language":"en","timezone":"Etc/UTC"}"#;
    assert_eq!(post("/install", install).0, 409);
}
