//! Wi-Fi through NetworkManager and Bluetooth through BlueZ, by their own command line programs.

use crate::cmd::{bad, broke, run, Fail, Res};
use crate::system::replace;
use serde_json::{json, Value};
use std::process::{Command, Stdio};

const CONNECTIONS: &str = "/etc/NetworkManager/system-connections";

struct Network {
    ssid: String,
    signal: u32,
    security: String,
    connected: bool,
}

/// One line of `nmcli -t`: fields between colons, where a colon or backslash inside one has a backslash.
fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut letters = line.chars();
    while let Some(c) = letters.next() {
        match c {
            ':' => all.push(String::new()),
            '\\' => all.last_mut().unwrap().extend(letters.next()),
            _ => all.last_mut().unwrap().push(c),
        }
    }
    all
}

/// One entry per name, with the strongest signal: a house with three access points has one network.
fn parse_networks(text: &str) -> Vec<Network> {
    let mut found: Vec<Network> = Vec::new();
    for line in text.lines() {
        let [used, signal, security, ssid] = &fields(line)[..] else { continue };
        if ssid.is_empty() {
            continue;
        }
        let (signal, connected) = (signal.parse().unwrap_or(0), used == "*");
        match found.iter_mut().find(|n| n.ssid == *ssid) {
            Some(same) => {
                same.signal = same.signal.max(signal);
                same.connected |= connected;
            }
            None => found.push(Network { ssid: ssid.clone(), signal, security: security.clone(), connected }),
        }
    }
    found.sort_by_key(|n| (!n.connected, std::cmp::Reverse(n.signal)));
    found
}

fn networks(rescan: &str) -> Res<Vec<Network>> {
    let list = ["nmcli", "-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", rescan];
    Ok(parse_networks(&run(&list, 25)?))
}

pub fn wifi() -> Res<Value> {
    let list: Vec<Value> = networks("auto")?
        .iter()
        .map(|n| {
            json!({ "ssid": n.ssid, "signal": n.signal, "secure": !n.security.is_empty(), "connected": n.connected })
        })
        .collect();
    Ok(json!({ "networks": list }))
}

pub fn connected_wifi() -> Option<String> {
    networks("no").ok()?.into_iter().find(|n| n.connected).map(|n| n.ssid)
}

pub fn online() -> bool {
    run(&["nmcli", "-t", "-f", "STATE", "general"], 10).is_ok_and(|state| state.trim() == "connected")
}

/// The saved connections to a network, by NetworkManager's own ids.
fn saved(ssid: &str) -> Res<Vec<String>> {
    let all = run(&["nmcli", "-t", "-f", "UUID,TYPE", "connection", "show"], 10)?;
    let wifi = all.lines().filter_map(|line| line.strip_suffix(":802-11-wireless"));
    Ok(wifi
        .filter(|uuid| {
            run(&["nmcli", "-e", "no", "-g", "802-11-wireless.ssid", "connection", "show", "uuid", uuid], 10)
                .is_ok_and(|name| name.strip_suffix('\n').unwrap_or(&name) == ssid)
        })
        .map(str::to_owned)
        .collect())
}

/// The `[wifi-security]` part of a connection, or why there cannot be one.
fn security_section(security: Option<&str>, password: &str) -> Res<String> {
    let kinds = security.unwrap_or("WPA2");
    let has = |kind| kinds.split(' ').any(|k| k == kind);
    if kinds.is_empty() || (security.is_none() && password.is_empty()) {
        return Ok(String::new());
    }
    if has("OWE") || has("OWE-TM") {
        return Ok("[wifi-security]\nkey-mgmt=owe\n".into());
    }
    if has("802.1X") {
        return bad("This network asks for a user name, which Noctorium TV OS cannot give.");
    }
    if !has("WPA1") && !has("WPA2") && !has("WPA3") {
        return bad("This network uses old protection (WEP) that is not supported.");
    }
    if password.is_empty() {
        return bad("This network needs a password.");
    }
    let only_wpa3 = !has("WPA1") && !has("WPA2");
    let fits = if only_wpa3 { password.len() <= 128 } else { (8..=63).contains(&password.len()) };
    let is_key = password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
    if !(fits || is_key) || password.chars().any(char::is_control) {
        return bad("The password must have 8 to 63 characters.");
    }
    // The two letters that mean something in a key file. With no control characters it stays one line.
    let password = password.replace('\\', "\\\\").replace(' ', "\\s");
    let kind = if only_wpa3 { "sae" } else { "wpa-psk" };
    Ok(format!("[wifi-security]\nkey-mgmt={kind}\npsk={password}\n"))
}

/// The password only ever goes into NetworkManager's own file, never into an argument.
pub fn wifi_connect(ssid: &str, password: &str) -> Res<()> {
    if ssid.is_empty() || ssid.len() > 32 {
        return bad("The network name must have 1 to 32 characters.");
    }
    let old = saved(ssid)?;
    if let (Some(uuid), true) = (old.first(), password.is_empty()) {
        return up(uuid);
    }
    let around = networks("auto")?;
    let seen = around.iter().find(|n| n.ssid == ssid);
    let security = security_section(seen.map(|n| n.security.as_str()), password)?;

    let uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid")?.trim().to_owned();
    // As numbers, a name can hold any letter without meaning anything in the file.
    let name: String = ssid.bytes().map(|b| format!("{b};")).collect();
    let hidden = seen.is_none();
    let file = format!("{CONNECTIONS}/noctorium-{uuid}.nmconnection");
    let text = format!(
        "[connection]\nid=noctorium-{uuid}\nuuid={uuid}\ntype=wifi\n\n[wifi]\nssid={name}\nhidden={hidden}\n\n{security}"
    );
    replace(&file, &text, 0o600)?;
    let result = run(&["nmcli", "connection", "load", &file], 10).and_then(|_| up(&uuid));
    // A new password that works replaces the old connection; one that does not leaves the old one alone.
    let unwanted = if result.is_ok() { old } else { vec![uuid] };
    for uuid in unwanted {
        let _ = run(&["nmcli", "connection", "delete", "uuid", &uuid], 15);
    }
    if result.is_err() {
        let _ = std::fs::remove_file(&file);
    }
    result
}

fn up(uuid: &str) -> Res<()> {
    run(&["nmcli", "--wait", "45", "connection", "up", "uuid", uuid], 60).map(drop).map_err(|Fail(_, reason)| {
        let password = reason.contains("Secrets were required") || reason.contains("secrets");
        Fail(502, if password { "The password is wrong." } else { "Could not connect to this network." }.into())
    })
}

pub fn wifi_forget(ssid: &str) -> Res<()> {
    let saved = saved(ssid)?;
    if saved.is_empty() {
        return Err(Fail(404, "This network is not saved.".into()));
    }
    for uuid in saved {
        run(&["nmcli", "connection", "delete", "uuid", &uuid], 15)?;
    }
    Ok(())
}

/// Lines such as `Device 00:11:22:33:44:55 Name`, as address and name.
fn parse_devices(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| line.split_once("Device ")?.1.split_once(' '))
        .filter(|(address, _)| is_address(address))
        .collect()
}

fn is_address(text: &str) -> bool {
    text.len() == 17
        && text.bytes().enumerate().all(|(i, b)| if i % 3 == 2 { b == b':' } else { b.is_ascii_hexdigit() })
}

/// Without an adapter BlueZ does not run, and its program would wait for it.
fn has_bluetooth() -> Res<()> {
    if std::fs::read_dir("/sys/class/bluetooth").is_ok_and(|mut adapters| adapters.next().is_some()) {
        return Ok(());
    }
    Err(Fail(404, "This device has no Bluetooth.".into()))
}

pub fn bluetooth() -> Res<Value> {
    has_bluetooth()?;
    let all = run(&["bluetoothctl", "devices"], 8).or_else(|_| broke("Bluetooth is not available."))?;
    let paired = run(&["bluetoothctl", "devices", "Paired"], 8)?;
    let connected = run(&["bluetoothctl", "devices", "Connected"], 8)?;
    let (paired, connected) = (parse_devices(&paired), parse_devices(&connected));
    let has = |list: &[(&str, &str)], address: &str| list.iter().any(|(a, _)| *a == address);
    let list: Vec<Value> = parse_devices(&all)
        .into_iter()
        // A device that has told no name shows its address, which helps nobody choose it.
        .filter(|(address, name)| has(&paired, *address) || name.replace('-', ":") != *address)
        .map(|(address, name)| {
            json!({ "address": address, "name": name, "paired": has(&paired, address), "connected": has(&connected, address) })
        })
        .collect();
    Ok(json!({ "devices": list }))
}

/// Looks around for 20 seconds in the background; what turns up shows in the list.
pub fn bluetooth_scan() -> Res<()> {
    has_bluetooth()?;
    run(&["bluetoothctl", "power", "on"], 8).or_else(|_| broke("Bluetooth is not available."))?;
    let mut scan = Command::new("timeout")
        .args(["25", "bluetoothctl", "--timeout", "20", "scan", "on"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || scan.wait());
    Ok(())
}

pub fn bluetooth_pair(address: &str) -> Res<()> {
    if !is_address(address) {
        return bad("That is not a Bluetooth address.");
    }
    let is = |what: &str| run(&["bluetoothctl", "info", address], 8).is_ok_and(|info| info.contains(what));
    // bluetoothctl's own exit code says little, so what counts is what the device looks like afterwards.
    let _ = run(&["bluetoothctl", "--agent", "NoInputNoOutput", "pair", address], 40);
    if !is("Paired: yes") {
        return Err(Fail(502, "Could not pair. Put the device in pairing mode and try again.".into()));
    }
    let _ = run(&["bluetoothctl", "trust", address], 8);
    let _ = run(&["bluetoothctl", "connect", address], 25);
    if !is("Connected: yes") {
        return Err(Fail(502, "The device is paired but did not connect. Turn it on and try again.".into()));
    }
    Ok(())
}

pub fn bluetooth_remove(address: &str) -> Res<()> {
    if !is_address(address) {
        return bad("That is not a Bluetooth address.");
    }
    run(&["bluetoothctl", "remove", address], 10).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_networks() {
        let list = parse_networks("*:40:WPA2:Home\\: 5\\\\G\n :80:WPA2:Home\\: 5\\\\G\n :90::Café\n :70:WPA2:\nrubbish\n");
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].ssid.as_str(), list[0].signal, list[0].connected), ("Home: 5\\G", 80, true));
        assert_eq!((list[1].ssid.as_str(), list[1].security.as_str()), ("Café", ""));
    }

    #[test]
    fn a_password_cannot_add_lines() {
        assert!(security_section(Some("WPA2"), "12345678\n[wifi]").is_err());
        assert!(security_section(Some("WPA2"), "short").is_err());
        assert!(security_section(Some("WPA2"), "").is_err());
        assert!(security_section(Some("WPA2 802.1X"), "12345678").is_err());
        assert!(security_section(Some("WEP"), "12345678").is_err());
        assert_eq!(security_section(Some(""), "").unwrap(), "");
        assert!(security_section(Some("WPA1 WPA2"), " a\\b c;d#").unwrap().ends_with("wpa-psk\npsk=\\sa\\\\b\\sc;d#\n"));
        assert!(security_section(Some("WPA3"), "short").unwrap().contains("sae"));
    }

    #[test]
    fn reads_bluetooth_devices() {
        let text = "Device 00:11:22:AA:bb:55 Living room\n[NEW] Device 00:11:22:AA:BB:56 X\nDevice nonsense here\n";
        assert_eq!(parse_devices(text), [("00:11:22:AA:bb:55", "Living room"), ("00:11:22:AA:BB:56", "X")]);
        assert!(!is_address("00:11:22:33:44:5 "));
        assert!(!is_address("--help"));
    }
}
