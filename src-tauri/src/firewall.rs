//! Opens the two inbound ports. Needs admin rights (the service has them).

use anyhow::{bail, Result};

use crate::config::Config;
use crate::logs::{Logger, Tag};
use crate::win::hidden_command;

const UDP_RULE: &str = "TagPoint UDP Discovery";
const HTTP_RULE: &str = "TagPoint HTTP Upload";

pub fn ensure_rules(cfg: &Config, log: &Logger) {
    let result = ensure(UDP_RULE, "UDP", cfg.udp_port)
        .and_then(|a| ensure(HTTP_RULE, "TCP", cfg.http_port).map(|b| a || b));
    match result {
        Ok(true) => log.activity(Tag::Ok, "Firewall access set up successfully."),
        Ok(false) => log.activity(Tag::Ok, "Firewall access is already set up."),
        Err(e) => log.problem(
            Tag::Warn,
            "Couldn't set up Windows Firewall. The TagPoint app may not reach this PC.",
            &e,
        ),
    }
}

/// True if the rule had to be (re)created.
fn ensure(name: &str, protocol: &str, port: u16) -> Result<bool> {
    let name_arg = format!("name={name}");
    let port_text = port.to_string();
    let shown = hidden_command("netsh")
        .args(["advfirewall", "firewall", "show", "rule", &name_arg])
        .output()?;
    // Exit code and port number only: the rest of the output is localized.
    if shown.status.success() {
        let text = String::from_utf8_lossy(&shown.stdout);
        if text.split_whitespace().any(|word| word == port_text) {
            return Ok(false);
        }
        remove(name); // left over from a previous port number
    }
    let added = hidden_command("netsh")
        .args(["advfirewall", "firewall", "add", "rule", &name_arg, "dir=in", "action=allow"])
        .arg(format!("protocol={protocol}"))
        .arg(format!("localport={port}"))
        .output()?;
    if !added.status.success() {
        bail!("netsh: {}", String::from_utf8_lossy(&added.stdout).trim());
    }
    Ok(true)
}

fn remove(name: &str) {
    let _ = hidden_command("netsh")
        .args(["advfirewall", "firewall", "delete", "rule", &format!("name={name}")])
        .output();
}

pub fn remove_rules() {
    remove(UDP_RULE);
    remove(HTTP_RULE);
}
