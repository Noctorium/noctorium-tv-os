//! Where the sound goes: PipeWire, in the session of the user the player runs as.

use crate::cmd::{bad, broke, run, Res};
use crate::{system, USER};
use serde_json::{json, Value};

enum Place {
    /// An output that is there now.
    Sink(u64),
    /// One that appears when its sound card is switched over: a card has either HDMI or its jack.
    Profile { device: u64, index: u64 },
}

struct Output {
    id: String,
    name: String,
    selected: bool,
    place: Place,
}

fn in_session(args: &[&str]) -> Res<String> {
    let runtime = format!("XDG_RUNTIME_DIR=/run/user/{}", system::user_id()?);
    run(&[&["runuser", "-u", USER, "--", "env", &runtime], args].concat(), 10)
}

fn dump() -> Res<Value> {
    let text = in_session(&["pw-dump"]).or_else(|_| broke("The sound system is not running."))?;
    serde_json::from_str(&text).or_else(|_| broke("The sound system gave no answer."))
}

fn parse(dump: &Value) -> Vec<Output> {
    let all: &[Value] = dump.as_array().map_or(&[], |a| a);
    let chosen = all
        .iter()
        .flat_map(|o| o["metadata"].as_array().into_iter().flatten())
        .find(|entry| entry["key"] == "default.audio.sink")
        .map_or("", |entry| entry["value"]["name"].as_str().unwrap_or(""));
    let mut found = Vec::new();
    for object in all {
        let props = &object["info"]["props"];
        let text = |name: &str| props[name].as_str().unwrap_or("").to_owned();
        let Some(id) = object["id"].as_u64() else { continue };
        match props["media.class"].as_str() {
            Some("Audio/Sink") if text("node.name") != "auto_null" => found.push(Output {
                selected: text("node.name") == chosen,
                id: text("node.name"),
                name: text("node.description"),
                place: Place::Sink(id),
            }),
            Some("Audio/Device") => {
                let params = &object["info"]["params"];
                let active = params["Profile"][0]["name"].as_str().unwrap_or("");
                for profile in params["EnumProfile"].as_array().into_iter().flatten() {
                    let name = profile["name"].as_str().unwrap_or("");
                    let plain = name.starts_with("output:") && name.contains("stereo") && !name.contains('+');
                    if !plain || profile["available"] == "no" || active.split('+').any(|part| part == name) {
                        continue;
                    }
                    let what = profile["description"].as_str().unwrap_or(name);
                    found.push(Output {
                        id: format!("{}/{name}", text("device.name")),
                        name: format!("{} – {what}", text("device.description")),
                        selected: false,
                        place: Place::Profile { device: id, index: profile["index"].as_u64().unwrap_or(0) },
                    });
                }
            }
            _ => {}
        }
    }
    found
}

pub fn list() -> Res<Value> {
    let list: Vec<Value> =
        parse(&dump()?).iter().map(|o| json!({ "id": o.id, "name": o.name, "selected": o.selected })).collect();
    Ok(json!({ "outputs": list }))
}

pub fn select(id: &str) -> Res<()> {
    let sink = match parse(&dump()?).into_iter().find(|o| o.id == id).map(|o| o.place) {
        None => return bad("There is no such sound output."),
        Some(Place::Sink(sink)) => sink,
        Some(Place::Profile { device, index }) => {
            in_session(&["wpctl", "set-profile", &device.to_string(), &index.to_string()])?;
            wait_for_sink(device)?
        }
    };
    in_session(&["wpctl", "set-default", &sink.to_string()]).map(drop)
}

fn wait_for_sink(device: u64) -> Res<u64> {
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let dump = dump()?;
        let sink = dump.as_array().into_iter().flatten().find(|o| {
            let props = &o["info"]["props"];
            props["media.class"] == "Audio/Sink" && props["device.id"] == device
        });
        if let Some(id) = sink.and_then(|o| o["id"].as_u64()) {
            return Ok(id);
        }
    }
    broke("This sound output did not start.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_offers_its_other_outputs() {
        let list = parse(&json!([
            { "id": 40, "info": { "props": { "media.class": "Audio/Device", "device.name": "card", "device.description": "Built-in" },
                "params": {
                    "Profile": [{ "index": 1, "name": "output:analog-stereo+input:analog-stereo" }],
                    "EnumProfile": [
                        { "index": 0, "name": "off", "available": "yes" },
                        { "index": 2, "name": "output:analog-stereo", "available": "yes" },
                        { "index": 3, "name": "output:hdmi-stereo", "description": "HDMI", "available": "yes" },
                        { "index": 4, "name": "output:hdmi-stereo-extra1", "available": "no" },
                        { "index": 5, "name": "output:hdmi-stereo+input:analog-stereo", "available": "yes" }] } } },
            { "id": 50, "info": { "props": { "media.class": "Audio/Sink", "node.name": "jack", "node.description": "Speakers" } } },
            { "id": 51, "info": { "props": { "media.class": "Audio/Sink", "node.name": "auto_null" } } },
            { "id": 30, "metadata": [{ "key": "default.audio.sink", "value": { "name": "jack" } }] }
        ]));
        let short: Vec<_> = list.iter().map(|o| (o.id.as_str(), o.name.as_str(), o.selected)).collect();
        assert_eq!(short, [("card/output:hdmi-stereo", "Built-in – HDMI", false), ("jack", "Speakers", true)]);
        assert!(matches!(list[0].place, Place::Profile { device: 40, index: 3 }));
    }
}
