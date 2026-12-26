//! New versions of Noctorium TV OS's own part and of the player.
//!
//! Each has a folder with one folder per version and a link, `current`, to the one in use:
//! `/opt/noctorium/current -> 0.79.1`. A new version is unpacked beside the old one and the link is swapped
//! last, so a power cut at any moment leaves a whole copy. noctorium-tv-apply starts it once nothing plays.

use crate::cmd::{broke, refused, run, Fail, Res};
use crate::system::{replace_link, ARCH};
use crate::install;
use serde_json::{json, Value};
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Part {
    folder: &'static str,
    repository: &'static str,
    archive: &'static str,
    /// What must be in the archive for it to be worth switching to.
    program: &'static str,
}

pub const SYSTEM: &Part = &Part {
    folder: "/opt/noctorium-tv",
    repository: "Noctorium/noctorium-tv-os",
    archive: "noctorium-tv-os-",
    program: "bin/noctorium-tv-system",
};
const PLAYER: &Part = &Part {
    folder: "/opt/noctorium",
    repository: "Noctorium/Noctorium-Installer",
    archive: "noctorium-cli-",
    program: "bin/noctorium",
};

struct Release {
    version: String,
    archive: String,
    archive_url: String,
    sums_url: String,
}

struct State {
    name: &'static str,
    error: Option<String>,
    /// The newest version of the system and the player, and when GitHub was asked.
    newest: Option<(Instant, [Option<String>; 2])>,
}

static STATE: Mutex<State> = Mutex::new(State { name: "idle", error: None, newest: None });
/// Held while asking GitHub, so that several pages asking at once make one request.
static ASKING: Mutex<()> = Mutex::new(());

pub fn version(part: &Part) -> String {
    let link = fs::read_link(format!("{}/current", part.folder)).unwrap_or_default();
    link.file_name().map_or("0.0.0".into(), |name| name.to_string_lossy().into_owned())
}

/// `1.0.0`, or `1.0.0-beta.2`, which comes before it.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let (plain, beta) = match version.split_once("-beta.") {
        Some((plain, beta)) => (plain, beta.parse().ok()?),
        None => (version, u32::MAX),
    };
    let mut all = plain.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>()?;
    all.push(beta);
    (all.len() == 4).then_some(all)
}

fn newer(new: &str, old: &str) -> bool {
    numbers(new).is_some_and(|new| numbers(old).is_none_or(|old| new > old))
}

fn curl(url: &str, to: &str, seconds: u32) -> Res<String> {
    let https = ["curl", "-fsSL", "--proto", "=https", "--retry", "2", "--connect-timeout", "10"];
    run(&[&https[..], &["-A", "noctorium-tv-os", "-o", to, "--", url]].concat(), seconds)
}

fn latest(part: &Part) -> Res<Release> {
    let text = curl(&format!("https://api.github.com/repos/{}/releases/latest", part.repository), "-", 20)?;
    let release = serde_json::from_str(&text).or_else(|_| broke("GitHub gave no answer."))?;
    parse_release(part, &release)
}

fn parse_release(part: &Part, release: &Value) -> Res<Release> {
    let version = release["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_owned();
    // It becomes the name of a folder, so it may be nothing but a version.
    if numbers(&version).is_none() {
        return broke("The newest release has no proper version.");
    }
    let url = |wanted: &str| {
        let assets = release["assets"].as_array().into_iter().flatten();
        let ours = format!("https://github.com/{}/", part.repository);
        assets
            .filter(|a| a["name"].as_str().is_some_and(|n| n == wanted))
            .filter_map(|a| a["browser_download_url"].as_str())
            .find(|url| url.starts_with(&ours))
            .map(str::to_owned)
    };
    let archive = format!("{}{version}-linux-{ARCH}.tar.gz", part.archive);
    match (url(&archive), url("SHA256SUMS").or_else(|| url("SHA256SUMS.txt"))) {
        (Some(archive_url), Some(sums_url)) => Ok(Release { version, archive, archive_url, sums_url }),
        _ => broke("The newest release has nothing for this device yet."),
    }
}

/// How the versions of both parts are shown as one.
fn both(system: &str, player: &str) -> String {
    format!("{system} (Noctorium {player})")
}

pub fn status() -> Value {
    let _one = ASKING.lock().unwrap();
    let (state, asked) = {
        let state = STATE.lock().unwrap();
        (state.name, state.newest.as_ref().is_some_and(|(when, _)| when.elapsed() < Duration::from_secs(1800)))
    };
    if state != "working" && !asked && !install::live() {
        let newest = [SYSTEM, PLAYER].map(|part| latest(part).ok().map(|release| release.version));
        // Nothing at all most likely means no internet, which is worth asking again soon.
        if newest.iter().any(Option::is_some) {
            STATE.lock().unwrap().newest = Some((Instant::now(), newest));
        }
    }
    let state = STATE.lock().unwrap();
    let current = [SYSTEM, PLAYER].map(version);
    let mut value = json!({ "current": both(&current[0], &current[1]), "state": state.name });
    if let Some((_, [system, player])) = &state.newest {
        let pick = |new: &Option<String>, old: &String| new.clone().filter(|new| newer(new, old)).unwrap_or(old.clone());
        let newest = [pick(system, &current[0]), pick(player, &current[1])];
        if newest != current {
            value["newest"] = json!(both(&newest[0], &newest[1]));
        }
    }
    if let Some(error) = &state.error {
        value["error"] = json!(error);
    }
    value
}

pub fn start() -> Res<Value> {
    if install::live() {
        return refused("Install Noctorium TV OS first. The USB stick cannot be updated.");
    }
    {
        let mut state = STATE.lock().unwrap();
        if state.name == "working" {
            return refused("An update is already running.");
        }
        (state.name, state.error) = ("working", None);
    }
    std::thread::spawn(|| {
        let result = update_all();
        if matches!(result, Ok(true)) {
            // Waits until nothing plays, then starts the new versions.
            let _ = run(&["systemctl", "--no-block", "start", "noctorium-tv-apply.service"], 10);
        }
        let mut state = STATE.lock().unwrap();
        (state.name, state.error) = match result {
            Ok(true) => ("done", None),
            Ok(false) => ("idle", None),
            Err(Fail(_, message)) => ("failed", Some(message)),
        };
    });
    Ok(status())
}

/// Whether anything was updated. One part that cannot be asked about does not hold up the other.
fn update_all() -> Res<bool> {
    let found = [SYSTEM, PLAYER].map(|part| (part, latest(part)));
    if found.iter().all(|(_, release)| release.is_err()) {
        return broke("Could not look for updates. Check the internet connection.");
    }
    let mut updated = false;
    for (part, release) in found {
        let Ok(release) = release else { continue };
        if !newer(&release.version, &version(part)) {
            continue;
        }
        let download = format!("{}/.download", part.folder);
        let _ = fs::remove_dir_all(&download);
        fs::create_dir_all(&download)?;
        let archive = format!("{download}/{}", release.archive);
        let result = curl(&release.sums_url, "-", 60)
            .and_then(|sums| curl(&release.archive_url, &archive, 3600).map(|_| sums))
            .or_else(|_| broke("The download did not finish."))
            .and_then(|sums| swap_in(part.folder, part.program, &release.version, &archive, &sums));
        let _ = fs::remove_dir_all(&download);
        result?;
        updated = true;
    }
    Ok(updated)
}

fn swap_in(folder: &str, program: &str, version: &str, archive: &str, sums: &str) -> Res<()> {
    let name = archive.rsplit('/').next().unwrap();
    let wanted = sums.lines().find_map(|line| {
        let (sum, file) = line.split_once(' ')?;
        (file.trim_start_matches([' ', '*']) == name).then_some(sum)
    });
    let sum = run(&["sha256sum", "--", archive], 300)?;
    if wanted.is_none_or(|wanted| wanted.len() != 64 || !sum.trim_start_matches('\\').starts_with(wanted)) {
        return broke("The download is damaged, so it was not used.");
    }

    let new = format!("{folder}/.new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new)?;
    run(&["tar", "-xzf", archive, "-C", &new, "--strip-components=1", "--no-same-owner"], 600)?;
    if !fs::metadata(format!("{new}/{program}")).is_ok_and(|file| file.is_file()) {
        let _ = fs::remove_dir_all(&new);
        return broke("The download is not complete, so it was not used.");
    }
    let place = format!("{folder}/{version}");
    let old = fs::read_link(format!("{folder}/current")).unwrap_or_default();
    let _ = fs::remove_dir_all(&place);
    fs::rename(&new, &place)?;
    // All of it must be on the disk before anything points to it.
    run(&["sync", "-f", &place], 600)?;
    replace_link(&format!("{folder}/current"), version)?;
    run(&["sync", "-f", folder], 600)?;

    // The one still running stays until the next update; anything older goes.
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        if numbers(&name.to_string_lossy()).is_some() && name != version && *name != *old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("0.1.0", "unknown"));
        assert!(!newer("0.79.1", "0.79.1"));
        assert!(!newer("../../etc", "0.1.0"));
        assert!(!newer("1.0.0-beta.1/../..", "0.1.0"));
        assert!(newer("1.0.0-beta.10", "1.0.0-beta.9") && newer("1.0.0", "1.0.0-beta.10"));
        assert!(!newer("1.0.0-beta.1", "1.0.0"));
    }

    #[test]
    fn a_release_must_be_ours_and_for_this_device() {
        let name = format!("noctorium-cli-0.80.0-linux-{ARCH}.tar.gz");
        let release = |tag: &str, from: &str| {
            let asset = |n: &str| json!({ "name": n, "browser_download_url": format!("{from}/releases/{n}") });
            parse_release(PLAYER, &json!({ "tag_name": tag, "assets": [asset(&name), asset("SHA256SUMS.txt")] }))
        };
        let ours = "https://github.com/Noctorium/Noctorium-Installer";
        assert_eq!(release("v0.80.0", ours).unwrap().version, "0.80.0");
        assert!(release("v0.80.1", ours).is_err());
        assert!(release("v../../x", ours).is_err());
        assert!(release("v0.80.0", "https://github.com/Somebody/else").is_err());
    }

    #[test]
    fn only_a_whole_download_is_swapped_in() {
        let base = std::env::temp_dir().join("noctorium-update");
        let _ = fs::remove_dir_all(&base);
        let folder = base.join("opt").to_str().unwrap().to_owned();
        let archive = base.join("p-0.2.0.tar.gz").to_str().unwrap().to_owned();
        fs::create_dir_all(format!("{folder}/0.0.9")).unwrap();
        fs::create_dir_all(format!("{folder}/0.1.0")).unwrap();
        std::os::unix::fs::symlink("0.1.0", format!("{folder}/current")).unwrap();
        fs::create_dir_all(base.join("p/bin")).unwrap();
        fs::write(base.join("p/bin/noctorium"), "new").unwrap();
        run(&["tar", "-czf", &archive, "-C", base.to_str().unwrap(), "p"], 10).unwrap();
        let current = || fs::read_link(format!("{folder}/current")).unwrap().to_str().unwrap().to_owned();
        let sum = run(&["sha256sum", &archive], 10).unwrap()[..64].to_owned();

        let zeros = format!("{}  p-0.2.0.tar.gz\n", "0".repeat(64));
        for sums in [zeros.as_str(), "", &format!("{sum}  other.tar.gz\n")] {
            assert!(swap_in(&folder, "bin/noctorium", "0.2.0", &archive, sums).is_err());
            assert_eq!(current(), "0.1.0");
        }
        let sums = format!("{sum}  p-0.2.0.tar.gz\n");
        assert!(swap_in(&folder, "bin/missing", "0.2.0", &archive, &sums).is_err());
        assert_eq!(current(), "0.1.0");

        swap_in(&folder, "bin/noctorium", "0.2.0", &archive, &sums).unwrap();
        assert_eq!(current(), "0.2.0");
        assert_eq!(fs::read_to_string(format!("{folder}/current/bin/noctorium")).unwrap(), "new");
        assert!(fs::exists(format!("{folder}/0.1.0")).unwrap());
        assert!(!fs::exists(format!("{folder}/0.0.9")).unwrap());
        fs::remove_dir_all(base).unwrap();
    }
}
