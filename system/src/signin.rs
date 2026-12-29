//! Signing in on the TV itself. The screen shows the service's own page instead of Noctorium's (tv-screen does, with
//! signin/ in it for the remote), and once that is signed in, or left, Noctorium's page comes back and asks here for
//! what came of it. The cookies are in memory alone from then on, until the page has taken them.

use crate::cmd::{bad, run, Res};
use crate::system::{replace, user_id};
use crate::USER;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The address to show, for as long as there is one to show.
const ADDRESS: &str = "/run/noctorium-tv/signin";
const YOUTUBE: &str = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com%2F";
const SOUNDCLOUD: &str = "https://soundcloud.com/signin";

struct State {
    /// Counts the sign-ins, so that one begun later is not ended by the one before it.
    number: u64,
    state: &'static str,
    service: String,
    cookies: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State { number: 0, state: "none", service: String::new(), cookies: None });

pub fn start(service: &str, url: Option<&str>) -> Res<()> {
    let url = match (service, url) {
        ("youtube", _) => YOUTUBE,
        ("soundcloud", _) => SOUNDCLOUD,
        (_, Some(url)) if is_page(url) => url,
        _ => return bad("There is no page to sign in on."),
    };
    let folder = format!("/run/user/{}/noctorium-signin", user_id()?);
    let number = {
        let mut state = STATE.lock().unwrap();
        *state = State { number: state.number + 1, state: "waiting", service: service.into(), cookies: None };
        state.number
    };
    forget(&folder);
    replace(ADDRESS, url, 0o644)?;
    show()?;
    let service = service.to_owned();
    std::thread::spawn(move || watch(number, &service, &folder));
    Ok(())
}

fn is_page(url: &str) -> bool {
    let plain = url.len() < 4000 && url.bytes().all(|b| b.is_ascii_graphic());
    plain && (url.starts_with("https://") || url.starts_with("http://127.0.0.1:"))
}

/// What came of it, for the page that is back. It says so with [seen], and then it is forgotten.
pub fn status() -> Value {
    let state = STATE.lock().unwrap();
    json!({ "state": state.state, "service": state.service, "cookies": state.cookies })
}

pub fn seen() {
    let mut state = STATE.lock().unwrap();
    if state.state != "waiting" {
        *state = State { number: state.number, state: "none", service: String::new(), cookies: None };
    }
}

fn show() -> Res<()> {
    run(&["systemctl", "--no-block", "restart", "noctorium-tv-screen.service"], 10).map(drop)
}

/// The browser's folder is its user's, so it is read and emptied as that user: a link in it leads nowhere new.
fn as_user(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("runuser").args(["-u", USER, "--"]).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn forget(folder: &str) {
    let _ = std::fs::remove_file(ADDRESS);
    as_user(&["rm", "-rf", folder]);
}

fn watch(number: u64, service: &str, folder: &str) {
    let (jar, closed) = (format!("{folder}/cookies"), format!("{folder}/closed"));
    let cookies = || as_user(&["cat", &jar]).filter(|jar| signed_in(service, jar));
    let began = Instant::now();
    let (found, left) = loop {
        std::thread::sleep(Duration::from_millis(1500));
        if STATE.lock().unwrap().number != number {
            return;
        }
        if cookies().is_some() {
            // The last of the cookies come with the page after the sign-in.
            std::thread::sleep(Duration::from_secs(4));
            break (cookies(), false);
        }
        if as_user(&["test", "-e", &closed]).is_some() {
            break (None, true);
        }
        if began.elapsed() > Duration::from_secs(20 * 60) {
            break (None, false);
        }
    };
    let mut state = STATE.lock().unwrap();
    if state.number != number {
        return;
    }
    (state.state, state.cookies) = (if found.is_some() { "done" } else { "left" }, found);
    // Still holding the state: a sign-in begun now would lose its address to this.
    forget(folder);
    // Left by its own button, the browser has gone already and Noctorium's page is there.
    if !left {
        let _ = show();
    }
}

/// Whether the browser's cookies, as cookies.txt has them, are those of somebody signed in.
fn signed_in(service: &str, jar: &str) -> bool {
    let (site, names): (_, &[&str]) = match service {
        "youtube" => ("youtube.com", &["SAPISID", "__Secure-3PAPISID"]),
        "soundcloud" => ("soundcloud.com", &["oauth_token"]),
        _ => return false,
    };
    jar.lines().any(|line| {
        let fields: Vec<&str> = line.trim_start_matches("#HttpOnly_").split('\t').collect();
        fields.len() >= 7 && fields[0].ends_with(site) && names.contains(&fields[5]) && !fields[6].is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_is_signed_in() {
        let google = ".google.com\tTRUE\t/\tTRUE\t1830035415\tSAPISID\tabc\tLax\n";
        let youtube = "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1830035415\t__Secure-3PAPISID\tabc\tLax\n";
        assert!(!signed_in("youtube", google) && !signed_in("youtube", ""));
        assert!(signed_in("youtube", &format!("{google}{youtube}")) && !signed_in("soundcloud", youtube));
        assert!(signed_in("soundcloud", "soundcloud.com\tFALSE\t/\tTRUE\t1830035415\toauth_token\t2-1\tLax"));
        assert!(!signed_in("soundcloud", "soundcloud.com\tFALSE\t/\tTRUE\t1830035415\toauth_token\t\tLax"));
        assert!(!signed_in("spotify", youtube));
    }

    #[test]
    fn opens_nothing_but_pages() {
        assert!(is_page("https://www.last.fm/api/auth/?api_key=1&token=2") && is_page("http://127.0.0.1:8888/login"));
        for url in ["file:///etc/shadow", "http://example.com/", "https://a b", "https://a\n--flag", "--help", ""] {
            assert!(!is_page(url), "{url}");
        }
    }
}
