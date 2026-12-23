//! Answers the TagPoint app's "TAGPOINT_DISCOVER" UDP broadcasts.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::net::UdpSocket;

use crate::config::Config;
use crate::logs::{Logger, Tag};
use crate::net;

const LOG_SAME_DEVICE_EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Serialize)]
struct Reply {
    r#type: &'static str,
    name: String,
    /// Older app builds read this single address instead of `ips`.
    ip: String,
    ips: Vec<String>,
    http_port: u16,
}

/// Runs until the task is dropped.
pub async fn run(cfg: Arc<Config>, log: Arc<Logger>) {
    let mut reported = false;
    let socket = loop {
        match UdpSocket::bind(("0.0.0.0", cfg.udp_port)).await {
            Ok(socket) => break socket,
            Err(e) => {
                if !reported {
                    log.problem(
                        Tag::Error,
                        &format!(
                            "Couldn't listen for the TagPoint app on UDP port {}. The app may not find this PC automatically.",
                            cfg.udp_port
                        ),
                        &e,
                    );
                    reported = true;
                }
                tokio::time::sleep(Duration::from_secs(15)).await;
            }
        }
    };
    log.activity(Tag::Ok, "Ready to be found by the TagPoint app on the network.");

    let mut last_logged = HashMap::new();
    let mut buf = [0u8; 2048];
    loop {
        let (len, peer) = match socket.recv_from(&mut buf).await {
            Ok(received) => received,
            Err(e) => {
                // Windows reports a peer that went away as an error on the next receive.
                log.detail("DEBUG", &format!("UDP receive: {e}"));
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        if String::from_utf8_lossy(&buf[..len]).trim() != cfg.discover_message {
            continue;
        }
        let ips = net::local_ips();
        let reply = Reply {
            r#type: "TAGPOINT_RECEIVER",
            name: cfg.name(),
            ip: net::ip_towards(peer).unwrap_or_else(|| ips[0].clone()),
            ips,
            http_port: cfg.http_port,
        };
        let payload = serde_json::to_vec(&reply).expect("reply always serializes");
        if let Err(e) = socket.send_to(&payload, peer).await {
            log.detail("DEBUG", &format!("UDP reply to {peer}: {e}"));
            continue;
        }
        // The app broadcasts repeatedly while its PC list is open.
        let now = Instant::now();
        last_logged.retain(|_, at| now.duration_since(*at) < LOG_SAME_DEVICE_EVERY);
        if last_logged.insert(peer.ip(), now).is_none() {
            log.activity(Tag::Found, &format!("The TagPoint app found this PC (device at {}).", peer.ip()));
        }
    }
}
