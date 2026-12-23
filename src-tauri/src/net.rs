use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr, UdpSocket};

/// This PC's LAN IPv4 addresses, sorted. Never empty.
pub fn local_ips() -> Vec<String> {
    let ips: BTreeSet<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => Some(ip.to_string()),
            _ => None,
        })
        .collect();
    if ips.is_empty() {
        vec!["127.0.0.1".into()]
    } else {
        ips.into_iter().collect()
    }
}

/// The local address that actually reaches `peer`, which matters on PCs that
/// also have VPN, Hyper-V or WSL adapters. Sends nothing.
pub fn ip_towards(peer: SocketAddr) -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(peer).ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}
