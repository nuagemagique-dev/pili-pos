//! The till's own addresses on the local network, for the pairing code.

use std::net::{IpAddr, Ipv4Addr};

/// A pairing code holds no more.
const MAX: usize = 4;

/// Where a handheld reaches a server bound to `bound`: that address, or for
/// `0.0.0.0` every LAN address of this machine, the most likely first.
pub(crate) fn reachable(bound: IpAddr) -> Vec<Ipv4Addr> {
    match bound {
        IpAddr::V4(ip) if !ip.is_unspecified() => return vec![ip],
        _ => {}
    }
    let interfaces = if_addrs::get_if_addrs().unwrap_or_else(|error| {
        tracing::error!(%error, "network interfaces not readable");
        Vec::new()
    });
    let found = interfaces
        .into_iter()
        .filter(|i| !i.is_p2p())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) => Some((i.name, ip)),
            IpAddr::V6(_) => None,
        });
    sorted(found.collect())
}

fn sorted(mut found: Vec<(String, Ipv4Addr)>) -> Vec<Ipv4Addr> {
    found.retain(|(_, ip)| !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified());
    // Stable: the order of the system decides between equals.
    found.sort_by_key(|(name, ip)| (!is_likely(name), !ip.is_private()));
    let mut ips: Vec<Ipv4Addr> = Vec::new();
    for (_, ip) in found {
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips.truncate(MAX);
    ips
}

/// Cable and Wi-Fi: a phone modem, a tunnel or a container bridge is not
/// where the handhelds are.
fn is_likely(name: &str) -> bool {
    ["eth", "en", "wlan", "wl"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cable_and_wifi_come_first_and_no_useless_address() {
        let found = [
            ("lo", [127, 0, 0, 1]),
            ("rmnet0", [10, 200, 0, 2]),
            ("docker0", [172, 17, 0, 1]),
            ("eth0", [169, 254, 3, 4]),
            ("eth1", [81, 82, 83, 84]),
            ("wlan0", [192, 168, 1, 20]),
            ("wlan0:1", [192, 168, 1, 20]),
            ("eth0", [192, 168, 1, 21]),
            ("ap0", [192, 168, 43, 1]),
        ]
        .map(|(name, ip)| (name.to_string(), Ipv4Addr::from(ip)));
        let texts: Vec<String> = sorted(found.to_vec())
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            texts,
            ["192.168.1.20", "192.168.1.21", "81.82.83.84", "10.200.0.2"]
        );
    }

    #[test]
    fn a_server_bound_to_one_address_is_there() {
        let ip = Ipv4Addr::LOCALHOST;
        assert_eq!(reachable(IpAddr::V4(ip)), [ip]);
        assert!(!reachable(IpAddr::V4(Ipv4Addr::UNSPECIFIED)).contains(&ip));
    }
}
