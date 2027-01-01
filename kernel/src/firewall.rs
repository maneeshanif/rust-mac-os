//! Outbound firewall. NovaOS opens no listening ports, so nothing can connect in;
//! this controls what the system itself may connect to.
use crate::{fs, security};
use alloc::{format, string::{String, ToString}, vec::Vec};

const FILE: &str = "system/firewall";

/// (blocking everything not listed, allowed "ip" or "ip:port" entries)
fn load() -> (bool, Vec<String>) {
    let text = fs::read(FILE).map(|d| String::from_utf8_lossy(&d).to_string()).unwrap_or_default();
    let mut lines = text.lines();
    let on = lines.next() == Some("on");
    (on, lines.map(String::from).collect())
}
fn save(on: bool, list: &[String]) -> Result<(), &'static str> {
    let mut text = String::from(if on { "on\n" } else { "off\n" });
    for entry in list { text.push_str(entry); text.push('\n'); }
    fs::write(FILE, text.as_bytes())
}

pub fn permits(ip: &str, port: u16) -> bool {
    let (on, list) = load();
    let full = format!("{ip}:{port}");
    let ok = !on || list.iter().any(|e| e == ip || *e == full);
    if !ok { security::audit("firewall", &format!("blocked {full}")); }
    ok
}

/// `firewall [on | off | allow <ip[:port]> | remove <ip[:port]>]`
pub fn command(args: &str) -> Vec<String> {
    let (mut on, mut list) = load();
    let (verb, value) = args.split_once(' ').unwrap_or((args, ""));
    let address = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b':');
    match verb {
        "" => {
            let mut out = alloc::vec![if on { "firewall on: only these may be reached".to_string() } else { "firewall off: every address may be reached".to_string() }];
            out.extend(list.into_iter().map(|e| format!("  allow {e}")));
            return out;
        }
        "on" => on = true,
        "off" => on = false,
        "allow" if address => { list.retain(|e| e != value); list.push(value.to_string()); }
        "remove" if address => list.retain(|e| e != value),
        _ => return alloc::vec!["usage: firewall [on | off | allow <ip[:port]> | remove <ip[:port]>]".to_string()],
    }
    alloc::vec![save(on, &list).map(|_| "firewall saved".to_string()).unwrap_or_else(|e| e.to_string())]
}
