//! The one thing this service tells Noctorium itself: the internet is there now, so load Home again.

use crate::{cmd::Res, network};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// The page's address with its key, once Noctorium has started.
const ADDRESS: &str = "/run/noctorium-tv-player/address";
const HOME: &str = r#"{"kind":"command","id":1,"command":{"type":"refreshHome"}}"#;

/// Home is loaded once, at the start. Where Wi-Fi took longer than that, it would stay empty.
pub fn watch() {
    let mut before = network::online();
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let now = network::online();
        if now && !before {
            if let Some((_, key)) = std::fs::read_to_string(ADDRESS).unwrap_or_default().trim().split_once("?key=") {
                let _ = say("127.0.0.1:7300", key, HOME);
            }
        }
        before = now;
    }
}

/// Commands only go through the page's WebSocket. This is as much of one as a single short message needs.
fn say(to: &str, key: &str, message: &str) -> Res<()> {
    assert!(message.len() < 126, "a longer one needs a longer header");
    let mut socket = TcpStream::connect(to)?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        socket,
        "GET /api/live HTTP/1.1\r\nHost: {to}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nX-Noctorium-Key: {key}\r\n\r\n"
    )?;
    let mut answer = [0; 12];
    socket.read_exact(&mut answer)?;
    if &answer != b"HTTP/1.1 101" {
        return crate::cmd::broke("Noctorium did not take the message.");
    }
    // One whole text message, with a mask of zeros: it never leaves this machine.
    let mut frame = vec![0x81, 0x80 | message.len() as u8, 0, 0, 0, 0];
    frame.extend(message.as_bytes());
    socket.write_all(&frame)?;
    // Closing at once could cost the message.
    std::thread::sleep(Duration::from_secs(2));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_it_in_one_text_message_with_the_key() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let to = server.local_addr().unwrap().to_string();
        let asked = std::thread::spawn(move || say(&to, "secret", HOME));
        let (mut page, _) = server.accept().unwrap();
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            page.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        assert!(String::from_utf8(head).unwrap().contains("\r\nX-Noctorium-Key: secret\r\n"));
        page.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
        let mut frame = vec![0; 6 + HOME.len()];
        page.read_exact(&mut frame).unwrap();
        assert_eq!(frame[..2], [0x81, 0x80 + HOME.len() as u8]);
        assert_eq!(&frame[6..], HOME.as_bytes());
        assert!(asked.join().unwrap().is_ok());
    }
}
