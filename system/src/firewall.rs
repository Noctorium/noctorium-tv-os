//! The firewall, Linux's own (nftables). Nothing on the network reaches this device; the one thing that can be let in is
//! the listener's phone, as a remote for the music. Loaded from here rather than from /etc, so that an update brings it.

use crate::cmd::{run, run_with, Res};
use crate::system::replace;
use serde_json::{json, Value};

const PHONE: &str = "/etc/noctorium-tv/phone";
/// Where Noctorium answers the listener's other devices (parts/bin/tv-player), and where they call out to each other
/// (ConnectProtocol.DISCOVERY_PORTS in Noctorium-Base). From the home network's own addresses alone.
const PHONE_RULES: &str = "
        ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 } tcp dport 7302 accept
        ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 } udp dport 45633-45635 accept
        ip6 saddr { fe80::/10, fc00::/7 } tcp dport 7302 accept
        ip6 saddr { fe80::/10, fc00::/7 } udp dport 45633-45635 accept";

fn phone() -> bool {
    std::fs::read_to_string(PHONE).is_ok_and(|text| text.trim() == "on")
}

/// The first two lines take away what was there, in the same step as the new rules come: there is no moment without any.
fn rules(phone: bool) -> String {
    let phone = if phone { PHONE_RULES } else { "" };
    format!(
        "table inet filter
delete table inet filter
table inet filter {{
    chain input {{
        type filter hook input priority 0; policy drop;
        iif lo accept
        ct state established,related accept
        ct state invalid drop
        meta l4proto {{ 1, 58 }} accept
        udp dport {{ 68, 546 }} accept{phone}
        counter drop
    }}
    chain forward {{ type filter hook forward priority 0; policy drop; }}
}}
"
    )
}

pub fn load() -> Res<()> {
    run_with(&["nft", "-f", "-"], &rules(phone()), 20).map(drop)
}

pub fn set_phone(on: bool) -> Res<()> {
    std::fs::create_dir_all("/etc/noctorium-tv")?;
    replace(PHONE, if on { "on\n" } else { "off\n" }, 0o644)?;
    load()
}

/// What Linux says is in force, not what was asked for.
pub fn status() -> Value {
    let chain = run(&["nft", "list", "chain", "inet", "filter", "input"], 10).unwrap_or_default();
    json!({ "on": chain.contains("policy drop"), "phone": chain.contains("dport 7302"), "blocked": blocked(&chain) })
}

fn blocked(chain: &str) -> u64 {
    let after = chain.split_once("counter packets ").map_or("0", |(_, after)| after);
    after.split_whitespace().next().and_then(|number| number.parse().ok()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes the firewall of the container the tests run in, which tests/Dockerfile says how to allow.
    #[test]
    fn lets_in_the_phone_and_nothing_else() {
        for on in [true, false] {
            run_with(&["nft", "-f", "-"], &rules(on), 20).unwrap();
            let now = status();
            assert_eq!((now["on"].as_bool(), now["phone"].as_bool()), (Some(true), Some(on)));
            let chain = run(&["nft", "list", "chain", "inet", "filter", "input"], 10).unwrap();
            assert_eq!(chain.matches(" accept").count(), if on { 8 } else { 4 }, "{chain}");
        }
        assert_eq!(blocked("    counter packets 12 bytes 480 drop"), 12);
        run(&["nft", "flush", "ruleset"], 10).unwrap();
    }
}
