//! The FDMs that announce themselves on the local network (mDNS / DNS-SD,
//! RFC 6762 and 6763), service `_pili-fdm._tcp.local`.
//!
//! What a Pili FDM answers: instance name = its `fdmId`, SRV port = the port
//! of its GraphQL endpoint, TXT `txtvers=1`, `id=<fdmId>`, `path=/graphql`,
//! `proto=http|https`, and its IPv4 address.
//!
//! The question goes out from an ordinary UDP port (RFC 6762 section 5.1), so
//! the answers come back to the till alone: no multicast is received, which on
//! Android would take a lock and a permission. Anyone on the network can send
//! such an answer: it is an address to try, never a proof.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::time::Instant;

/// Where an mDNS question goes.
pub const MDNS_GROUP: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353));

/// The service of the Pili FDM.
pub const FDM_SERVICE: &str = "_pili-fdm._tcp.local";

const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_SRV: u16 = 33;
const CLASS_IN: u16 = 1;

/// Most announcements kept of one question, and most records read of one
/// packet: a shop has one FDM, sometimes a few.
const MAX_FOUND: usize = 16;
const MAX_RECORDS: usize = 64;

/// One FDM as it announces itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnouncedFdm {
    pub id: String,
    pub address: SocketAddrV4,
    /// `proto=https`.
    pub https: bool,
    /// The GraphQL path, `/graphql`.
    pub path: String,
}

/// Ask `group` who offers [`FDM_SERVICE`] and collect the answers for `wait`.
/// The question is sent from each of `own` (the till's addresses), twice.
pub async fn browse_fdms(group: SocketAddr, own: &[Ipv4Addr], wait: Duration) -> Vec<AnnouncedFdm> {
    let mut found: Vec<AnnouncedFdm> = Vec::new();
    let asks = own.iter().map(|ip| {
        let ip = *ip;
        tokio::spawn(async move { ask(group, ip, wait).await })
    });
    for asked in asks.collect::<Vec<_>>() {
        for fdm in asked.await.unwrap_or_default() {
            if found.len() < MAX_FOUND && !found.contains(&fdm) {
                found.push(fdm);
            }
        }
    }
    found.sort_by(|a, b| (&a.id, a.address).cmp(&(&b.id, b.address)));
    found
}

async fn ask(group: SocketAddr, own: Ipv4Addr, wait: Duration) -> Vec<AnnouncedFdm> {
    let mut found = Vec::new();
    let socket = match UdpSocket::bind((own, 0)).await {
        Ok(socket) => socket,
        Err(e) => {
            tracing::debug!(%own, %e, "mdns: no socket");
            return found;
        }
    };
    let question = question(FDM_SERVICE);
    let start = Instant::now();
    let deadline = start + wait;
    // Asked again half way: a multicast packet is easily lost on Wi-Fi.
    let mut again = Some(start + wait / 2);
    if let Err(e) = socket.send_to(&question, group).await {
        tracing::debug!(%own, %e, "mdns: question not sent");
    }
    let mut buffer = [0u8; 4096];
    loop {
        let until = again.unwrap_or(deadline);
        match tokio::time::timeout_at(until, socket.recv_from(&mut buffer)).await {
            Ok(Ok((n, from))) => {
                // An answer is about the machine that sends it.
                let IpAddr::V4(from) = from.ip() else {
                    continue;
                };
                for fdm in read_answer(&buffer[..n], from) {
                    if found.len() < MAX_FOUND && !found.contains(&fdm) {
                        found.push(fdm);
                    }
                }
            }
            // An error of an earlier send shows here: keep listening.
            Ok(Err(_)) => tokio::time::sleep(Duration::from_millis(20)).await,
            Err(_) if again.take().is_some() => {
                let _ = socket.send_to(&question, group).await;
            }
            Err(_) => return found,
        }
        if Instant::now() >= deadline {
            return found;
        }
    }
}

/// A PTR question for `service`.
fn question(service: &str) -> Vec<u8> {
    let mut packet = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in service.split('.') {
        packet.push(u8::try_from(label.len()).unwrap_or(0));
        packet.extend_from_slice(label.as_bytes());
    }
    packet.push(0);
    packet.extend_from_slice(&TYPE_PTR.to_be_bytes());
    packet.extend_from_slice(&CLASS_IN.to_be_bytes());
    packet
}

/// The FDMs of one answer packet sent by `from`. A packet that does not read
/// to its end gives what came before; a record of another service is skipped.
///
/// The address is the sender's: an announcement cannot name another machine.
fn read_answer(packet: &[u8], from: Ipv4Addr) -> Vec<AnnouncedFdm> {
    let mut instances: Vec<String> = Vec::new();
    let mut ports: HashMap<String, u16> = HashMap::new();
    let mut texts: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut read = || -> Option<()> {
        // Header: the QR bit says answer; counts at 4, 6, 8, 10.
        if packet.get(2)? & 0x80 == 0 {
            return None;
        }
        let questions = be16(packet, 4)?;
        let records = usize::from(be16(packet, 6)?)
            + usize::from(be16(packet, 8)?)
            + usize::from(be16(packet, 10)?);
        let mut at = 12;
        for _ in 0..questions.min(8) {
            at = name(packet, at)?.1 + 4;
        }
        for _ in 0..records.min(MAX_RECORDS) {
            let (owner, next) = name(packet, at)?;
            let kind = be16(packet, next)?;
            let length = usize::from(be16(packet, next + 8)?);
            let start = next + 10;
            let data = packet.get(start..start + length)?;
            at = start + length;
            match kind {
                TYPE_PTR if owner.eq_ignore_ascii_case(FDM_SERVICE) => {
                    instances.push(name(packet, start)?.0.to_ascii_lowercase());
                }
                TYPE_SRV => {
                    ports.insert(owner.to_ascii_lowercase(), be16(packet, start + 4)?);
                }
                TYPE_TXT => {
                    texts.insert(owner.to_ascii_lowercase(), text_pairs(data));
                }
                // The A record too: the sender's address is the one that counts.
                _ => {}
            }
        }
        Some(())
    };
    let _ = read();
    instances
        .iter()
        .filter_map(|instance| {
            let port = *ports.get(instance)?;
            let text = texts.get(instance)?;
            let id = text.get("id").filter(|id| is_fdm_id(id))?.clone();
            let https = match text.get("proto").map(String::as_str) {
                Some("https") => true,
                Some("http") => false,
                _ => return None,
            };
            let path = text.get("path").map_or("/graphql", String::as_str);
            let path_ok = path.starts_with('/')
                && path.len() <= 64
                && path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b));
            (port != 0 && path_ok).then(|| AnnouncedFdm {
                id,
                address: SocketAddrV4::new(from, port),
                https,
                path: path.to_string(),
            })
        })
        .collect()
}

/// An `fdmId` as the SPF writes them: three letters or digits of the maker,
/// then digits (`PIL01000001`).
fn is_fdm_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn be16(packet: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
}

/// The name at `at` and where it ends. A pointer only goes backwards, so a
/// packet cannot make this loop.
fn name(packet: &[u8], at: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut at = at;
    let mut end = None;
    let mut limit = at;
    loop {
        let length = usize::from(*packet.get(at)?);
        match length & 0xC0 {
            0 if length == 0 => {
                return Some((labels.join("."), end.unwrap_or(at + 1)));
            }
            0 => {
                let label = packet.get(at + 1..=at + length)?;
                labels.push(String::from_utf8_lossy(label).into_owned());
                at += length + 1;
                if labels.len() > 16 {
                    return None;
                }
            }
            0xC0 => {
                let to = usize::from(be16(packet, at)? & 0x3FFF);
                end.get_or_insert(at + 2);
                if to >= limit {
                    return None;
                }
                limit = to;
                at = to;
            }
            _ => return None,
        }
    }
}

/// The `key=value` strings of a TXT record; the first of a key counts.
fn text_pairs(mut data: &[u8]) -> HashMap<String, String> {
    let mut pairs = HashMap::new();
    while let Some((length, rest)) = data.split_first() {
        let length = usize::from(*length).min(rest.len());
        let (text, rest) = rest.split_at(length);
        if let Ok(text) = std::str::from_utf8(text)
            && let Some((key, value)) = text.split_once('=')
        {
            pairs
                .entry(key.to_ascii_lowercase())
                .or_insert_with(|| value.to_string());
        }
        data = rest;
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 20);

    fn wire_name(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for label in text.split('.') {
            out.push(u8::try_from(label.len()).unwrap());
            out.extend_from_slice(label.as_bytes());
        }
        out.push(0);
        out
    }

    fn record(owner: &[u8], kind: u16, data: &[u8]) -> Vec<u8> {
        let mut out = owner.to_vec();
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&[0x80, 1, 0, 0, 0, 120]);
        out.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        out.extend_from_slice(data);
        out
    }

    /// PTR + SRV + TXT + two A, the instance name compressed as responders do.
    fn answer(id: &str, port: u16, texts: &[&str]) -> Vec<u8> {
        let mut packet = vec![0, 0, 0x84, 0, 0, 0, 0, 5, 0, 0, 0, 0];
        let service = wire_name(FDM_SERVICE);
        let mut instance = vec![u8::try_from(id.len()).unwrap()];
        instance.extend_from_slice(id.as_bytes());
        instance.extend_from_slice(&[0xC0, 12]); // the service at offset 12
        let instance_at = 12 + service.len() + 10;
        packet.extend(record(&service, TYPE_PTR, &instance));
        let pointer = [0xC0, u8::try_from(instance_at).unwrap()];
        let host = wire_name(&format!("{}.local", id.to_lowercase()));
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&port.to_be_bytes());
        srv.extend_from_slice(&host);
        packet.extend(record(&pointer, TYPE_SRV, &srv));
        let mut txt = Vec::new();
        for text in texts {
            txt.push(u8::try_from(text.len()).unwrap());
            txt.extend_from_slice(text.as_bytes());
        }
        packet.extend(record(&pointer, TYPE_TXT, &txt));
        // Cable and Wi-Fi on one network: an A record for each.
        packet.extend(record(&host, 1, &[10, 9, 9, 9]));
        packet.extend(record(&host, 1, &[10, 9, 9, 10]));
        packet
    }

    const GOOD: [&str; 5] = [
        "txtvers=1",
        "id=PIL01000001",
        "path=/graphql",
        "proto=https",
        "later=ignored",
    ];

    #[test]
    fn an_announcement_reads_and_its_address_is_the_senders() {
        let found = read_answer(&answer("PIL01000001", 443, &GOOD), FROM);
        assert_eq!(
            found,
            [AnnouncedFdm {
                id: "PIL01000001".into(),
                address: SocketAddrV4::new(FROM, 443),
                https: true,
                path: "/graphql".into(),
            }]
        );
    }

    #[test]
    fn an_incomplete_or_odd_announcement_is_left_out() {
        for texts in [
            &["id=PIL01000001"][..],
            &["proto=https"],
            &["id=<script>", "proto=http"],
            &["id=PIL01000001", "proto=ftp"],
            &["id=PIL01000001", "proto=http", "path=//evil@host"],
        ] {
            let found = read_answer(&answer("PIL01000001", 80, texts), FROM);
            assert_eq!(found, [], "{texts:?}");
        }
        assert_eq!(read_answer(&answer("PIL01000001", 0, &GOOD), FROM), []);
    }

    #[test]
    fn a_question_is_not_an_answer() {
        assert_eq!(read_answer(&question(FDM_SERVICE), FROM), []);
    }

    #[test]
    fn no_packet_panics_or_loops() {
        let good = answer("PIL01000001", 443, &GOOD);
        for cut in 0..good.len() {
            let _ = read_answer(&good[..cut], FROM);
        }
        for at in 0..good.len() {
            for value in [0x00, 0x3F, 0xC0, 0xFF] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = read_answer(&bad, FROM);
            }
        }
        // A name that points at itself.
        let mut own = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        own.extend_from_slice(&[0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(read_answer(&own, FROM), []);
    }

    #[tokio::test]
    async fn the_till_asks_and_hears_the_answer() {
        let fdm = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let group = fdm.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buffer = [0u8; 512];
            loop {
                let (n, from) = fdm.recv_from(&mut buffer).await.unwrap();
                assert_eq!(&buffer[..n], question(FDM_SERVICE));
                let reply = answer("PIL01000001", 8081, &GOOD);
                fdm.send_to(&reply, from).await.unwrap();
            }
        });
        let found = browse_fdms(group, &[Ipv4Addr::LOCALHOST], Duration::from_millis(400)).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].address.to_string(), "127.0.0.1:8081");
    }
}
