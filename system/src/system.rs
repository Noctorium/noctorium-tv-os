//! The state of the device, and its small settings: language, time zone, screen mode and power.

use crate::cmd::{bad, refused, run, Res};
use crate::{install, network, update, USER};
use serde_json::{json, Value};
use std::os::unix::fs::{symlink, OpenOptionsExt};
use std::path::Path;
use std::{fs, io::Write};

const SCREEN_FILE: &str = "/etc/noctorium-tv/screen";
const ZONES: &str = "/usr/share/zoneinfo/";

/// The name of this kind of machine in the names of the archives.
pub const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };

pub fn user_id() -> Res<u32> {
    run(&["id", "-u", USER], 5)?.trim().parse().or_else(|_| bad("The noctorium user is missing."))
}

/// Writes a whole new file beside the old one and swaps them, so a power cut leaves one or the other.
pub fn replace(path: &str, contents: &str, mode: u32) -> Res<()> {
    let new = format!("{path}.new");
    let _ = fs::remove_file(&new);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&new)?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    Ok(fs::rename(new, path)?)
}

pub fn replace_link(path: &str, to: &str) -> Res<()> {
    let new = format!("{path}.new");
    let _ = fs::remove_file(&new);
    symlink(to, &new)?;
    Ok(fs::rename(new, path)?)
}

pub fn status() -> Res<Value> {
    let locale = fs::read_to_string("/etc/locale.conf").unwrap_or_default();
    let zone = fs::read_link("/etc/localtime").unwrap_or_default().to_string_lossy().into_owned();
    let mut status = json!({
        "version": update::version(update::SYSTEM),
        "live": install::live(),
        "arch": ARCH,
        "online": network::online(),
        "language": if locale.contains("LANG=ru") { "ru" } else { "en" },
        "timezone": zone.split_once("zoneinfo/").map_or("Etc/UTC", |(_, name)| name),
    });
    if let Some(ssid) = network::connected_wifi() {
        status["wifi"] = json!({ "ssid": ssid });
    }
    Ok(status)
}

fn locale(language: &str) -> Res<&'static str> {
    match language {
        "en" => Ok("LANG=en_US.UTF-8\n"),
        "ru" => Ok("LANG=ru_RU.UTF-8\n"),
        _ => bad("The language must be en or ru."),
    }
}

fn zone_file(timezone: &str) -> Res<String> {
    let plain = timezone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c));
    let path = format!("{ZONES}{timezone}");
    // Every zone file starts with these letters; the lists and folders beside them do not.
    if plain && !timezone.starts_with('/') && fs::read(&path).is_ok_and(|zone| zone.starts_with(b"TZif")) {
        return Ok(path);
    }
    bad("There is no such time zone.")
}

pub fn check_place(language: &str, timezone: &str) -> Res<()> {
    locale(language)?;
    zone_file(timezone).map(drop)
}

/// `root` is empty for this system, or where the one being installed is mounted.
pub fn set_language(root: &str, language: &str) -> Res<()> {
    replace(&format!("{root}/etc/locale.conf"), locale(language)?, 0o644)
}

pub fn set_timezone(root: &str, timezone: &str) -> Res<()> {
    replace_link(&format!("{root}/etc/localtime"), &zone_file(timezone)?)
}

/// The sizes the connected screens say they can show, biggest first as the kernel gives them.
fn modes(drm: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for entry in fs::read_dir(drm).into_iter().flatten().flatten() {
        let read = |name| fs::read_to_string(entry.path().join(name)).unwrap_or_default();
        if read("status").trim() != "connected" {
            continue;
        }
        for mode in read("modes").lines() {
            // An interlaced mode ends in an i, and no screen service here can ask for one.
            let size = mode.split_once('x').filter(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok());
            if size.is_some() && !found.iter().any(|m| m == mode) {
                found.push(mode.to_owned());
            }
        }
    }
    found
}

pub fn screen() -> Res<Value> {
    let chosen = fs::read_to_string(SCREEN_FILE).unwrap_or_default();
    let modes = modes(Path::new("/sys/class/drm"));
    let chosen = modes.iter().find(|m| *m == chosen.trim());
    let mut list = vec![json!({ "id": "auto", "name": "Automatic", "selected": chosen.is_none() })];
    list.extend(modes.iter().map(|mode| {
        json!({ "id": mode, "name": mode.replace('x', " × "), "selected": Some(mode) == chosen })
    }));
    Ok(json!({ "modes": list }))
}

pub fn set_screen(id: &str) -> Res<()> {
    if id != "auto" && !modes(Path::new("/sys/class/drm")).iter().any(|m| m == id) {
        return bad("The screen cannot show that.");
    }
    fs::create_dir_all("/etc/noctorium-tv")?;
    replace(SCREEN_FILE, &format!("{id}\n"), 0o644)?;
    run(&["systemctl", "--no-block", "restart", "noctorium-tv-screen.service"], 10).map(drop)
}

pub fn power(action: &str) -> Res<()> {
    let verb = match action {
        "restart" => "reboot",
        "off" => "poweroff",
        _ => return bad("The action must be restart or off."),
    };
    if install::working() {
        return refused("Noctorium TV OS is being installed. Wait until it is done.");
    }
    run(&["systemctl", "--no-block", verb], 10).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_time_zones_and_languages() {
        assert!(check_place("ru", "Europe/Moscow").is_ok());
        assert!(check_place("en", "Etc/GMT+5").is_ok());
        for zone in ["", "Europe", "../../../etc/passwd", "/etc/localtime", "tzdata.zi", "Mars/Base"] {
            assert!(check_place("en", zone).is_err(), "{zone}");
        }
        assert!(check_place("en_US.UTF-8\nX=1", "Etc/UTC").is_err());
    }

    #[test]
    fn modes_of_connected_screens_only() {
        let drm = std::env::temp_dir().join("noctorium-drm");
        for (name, status, modes) in
            [("card1-HDMI-A-1", "connected", "3840x2160\n1920x1080\n1920x1080\n1920x1080i\n"), ("card1-DP-1", "disconnected", "640x480\n")]
        {
            fs::create_dir_all(drm.join(name)).unwrap();
            fs::write(drm.join(name).join("status"), format!("{status}\n")).unwrap();
            fs::write(drm.join(name).join("modes"), modes).unwrap();
        }
        assert_eq!(modes(&drm), ["3840x2160", "1920x1080"]);
        fs::remove_dir_all(drm).unwrap();
    }
}
