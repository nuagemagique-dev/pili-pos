//! Which hosts of the till's own networks accept a TCP connection on a port.
//!
//! Android gives an app neither the ARP table nor MAC addresses, so the till
//! connects to each address of its /24 and closes at once. Only private,
//! link-local and loopback IPv4 networks are ever looked at.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// How long a host may take to accept: a local one answers in milliseconds,
/// a sleeping Wi-Fi device in a few hundred.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(800);

/// Connections opened at the same time.
const PARALLEL: usize = 64;

/// Never sent anything: only the route towards it is asked.
const SOMEWHERE_ELSE: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

/// An address a device of the shop can have.
pub fn is_local(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || ip.is_loopback()
}

/// The till's own address on the route towards `target`. Connecting a UDP
/// socket sends nothing.
fn own_address_towards(target: Ipv4Addr) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((target, 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if is_local(ip) => Some(ip),
        _ => None,
    }
}

/// The till's own addresses: towards the outside, and towards each of `near`
/// (a till can be on Ethernet and Wi-Fi at once). Loopback only when a device
/// of `near` is on loopback (mocks): the shop's network is then left alone.
pub fn own_addresses(near: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut found = BTreeSet::new();
    if near.is_empty() || near.iter().any(|ip| !ip.is_loopback()) {
        found.extend(own_address_towards(SOMEWHERE_ELSE));
    }
    found.extend(near.iter().filter_map(|ip| own_address_towards(*ip)));
    found.into_iter().collect()
}

/// The hosts of the /24 of each of `own`, without `own` themselves (the till
/// is not one of its devices; on loopback a mock may be).
pub fn hosts(own: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut found = BTreeSet::new();
    for ip in own {
        let [a, b, c, _] = ip.octets();
        found.extend((1..=254).map(|d| Ipv4Addr::new(a, b, c, d)));
    }
    found
        .into_iter()
        .filter(|ip| ip.is_loopback() || !own.contains(ip))
        .collect()
}

/// Those of `hosts` that accept a connection on one of `ports`.
pub async fn open_ports(hosts: &[Ipv4Addr], ports: &BTreeSet<u16>) -> Vec<SocketAddrV4> {
    let slots = Arc::new(Semaphore::new(PARALLEL));
    let mut tries = JoinSet::new();
    for host in hosts {
        for port in ports {
            let address = SocketAddrV4::new(*host, *port);
            let slots = Arc::clone(&slots);
            tries.spawn(async move {
                let _slot = slots.acquire_owned().await.ok()?;
                let connect = TcpStream::connect(SocketAddr::V4(address));
                match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
                    Ok(Ok(_)) => Some(address),
                    _ => None,
                }
            });
        }
    }
    let mut open = Vec::new();
    while let Some(tried) = tries.join_next().await {
        if let Ok(Some(address)) = tried {
            open.push(address);
        }
    }
    open.sort_unstable();
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_a_shop_are_local() {
        for ip in ["192.168.1.20", "10.42.0.1", "172.16.4.4", "169.254.3.3"] {
            assert!(is_local(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.64.0.1", "0.0.0.0"] {
            assert!(!is_local(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn the_hosts_are_the_neighbours_without_the_till() {
        let own: Ipv4Addr = "192.168.1.50".parse().unwrap();
        let hosts = hosts(&[own]);
        assert_eq!(hosts.len(), 253);
        assert!(!hosts.contains(&own));
        assert!(hosts.contains(&"192.168.1.254".parse().unwrap()));
        assert!(!hosts.contains(&"192.168.1.255".parse().unwrap()));
    }

    #[test]
    fn mocks_on_loopback_keep_the_search_on_loopback() {
        assert_eq!(own_addresses(&[Ipv4Addr::LOCALHOST]), [Ipv4Addr::LOCALHOST]);
    }

    #[tokio::test]
    async fn an_open_port_is_found_and_a_closed_one_is_not() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let found = open_ports(&[Ipv4Addr::LOCALHOST], &BTreeSet::from([open, closed])).await;
        assert_eq!(found, [SocketAddrV4::new(Ipv4Addr::LOCALHOST, open)]);
    }
}
