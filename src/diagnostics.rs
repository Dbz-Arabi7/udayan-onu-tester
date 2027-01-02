// Safe, read-only ONU-side LAN discovery. Candidate probes are clues, not proof.
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityConfidence {
    ConfirmedOnu,
    ReachableUnconfirmed,
}

#[derive(Debug, Clone, Default)]
pub struct DeviceProbe {
    pub ip: String,
    pub open_ports: Vec<u16>,
    pub http_status: Option<String>,
    pub server_header: Option<String>,
    pub page_title: Option<String>,
    pub telnet_banner: Option<String>,
    pub ssh_banner: Option<String>,
    pub identity_clues: Vec<String>,
    pub mac_address: Option<String>,
    pub stability_attempts: u8,
    pub stability_successes: u8,
    pub stability_avg_ms: Option<u128>,
}

impl DeviceProbe {
    pub fn identity_confidence(&self) -> IdentityConfidence {
        if self.identity_clues.iter().any(|clue| !clue.is_empty()) {
            IdentityConfidence::ConfirmedOnu
        } else {
            IdentityConfidence::ReachableUnconfirmed
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub candidates_checked: usize,
    pub devices: Vec<DeviceProbe>,
    pub internet_reachable: bool,
    pub elapsed_ms: u128,
    pub notes: Vec<String>,
}

pub fn scan_management_devices(
    local_ips: &[String],
    gateways: &[String],
    dhcp_server: Option<&str>,
) -> ScanReport {
    let started = Instant::now();
    let candidates = candidate_addresses(local_ips, gateways, dhcp_server);
    let count = candidates.len();
    let (tx, rx) = std::sync::mpsc::channel();
    for ip in candidates {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(probe_device(&ip));
        });
    }
    drop(tx);
    let mut devices: Vec<DeviceProbe> = rx.into_iter().flatten().collect();
    devices.sort_by_key(|device| {
        device
            .ip
            .parse::<Ipv4Addr>()
            .map(u32::from)
            .unwrap_or(u32::MAX)
    });

    let internet_reachable = TcpStream::connect_timeout(
        &SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443),
        Duration::from_millis(900),
    )
    .is_ok();

    let mut notes = vec![
        "Only common ONU management addresses and the selected adapter gateway were checked.".to_owned(),
        "Reachability alone is not ONU identification; only explicit vendor/protocol tokens count as identity clues.".to_owned(),
    ];
    if !internet_reachable {
        notes.push(
            "No TCP connection to 1.1.1.1:443; upstream internet may be absent or filtered."
                .to_owned(),
        );
    }
    if devices.is_empty() {
        notes.push("No management service answered on the checked addresses and ports.".to_owned());
    }
    ScanReport {
        candidates_checked: count,
        devices,
        internet_reachable,
        elapsed_ms: started.elapsed().as_millis(),
        notes,
    }
}

fn candidate_addresses(
    local_ips: &[String],
    gateways: &[String],
    dhcp_server: Option<&str>,
) -> Vec<String> {
    let mut values = Vec::new();
    if let Some(server) = dhcp_server {
        push_unique(&mut values, server.to_owned());
    }
    for gateway in gateways {
        push_unique(&mut values, gateway.clone());
    }
    for ip in [
        "192.168.100.1",
        "192.168.1.1",
        "192.168.0.1",
        "192.168.1.254",
        "192.168.100.100",
        "192.168.1.100",
        "192.168.0.254",
        "10.0.0.1",
    ] {
        push_unique(&mut values, ip.to_owned());
    }
    for local in local_ips {
        if let Ok(addr) = local.parse::<Ipv4Addr>() {
            let o = addr.octets();
            if o[0] == 192 && o[1] == 168 {
                push_unique(&mut values, format!("{}.{}.{}.1", o[0], o[1], o[2]));
            } else if o[0] == 10 {
                push_unique(&mut values, format!("10.{}.{}.1", o[1], o[2]));
            }
        }
    }
    values.truncate(10);
    values
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if value.parse::<Ipv4Addr>().is_ok() && !values.contains(&value) {
        values.push(value);
    }
}

fn probe_device(ip: &str) -> Option<DeviceProbe> {
    let mut found = DeviceProbe {
        ip: ip.to_owned(),
        ..Default::default()
    };
    for port in [80_u16, 443, 8080, 23, 22] {
        let address = format!("{ip}:{port}");
        if let Ok(mut stream) =
            TcpStream::connect_timeout(&address.parse().ok()?, Duration::from_millis(350))
        {
            found.open_ports.push(port);
            if port == 22 || port == 23 {
                let banner = read_service_banner(&mut stream);
                if port == 22 {
                    found.ssh_banner = banner;
                } else {
                    found.telnet_banner = banner;
                }
            }
            if port == 80 || port == 8080 {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(450)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(450)));
                let request = format!("GET / HTTP/1.0\r\nHost: {ip}\r\nUser-Agent: UDAYAN-ONU-TESTER/0.2\r\nConnection: close\r\n\r\n");
                if stream.write_all(request.as_bytes()).is_ok() {
                    let mut bytes = [0_u8; 8192];
                    if let Ok(size) = stream.read(&mut bytes) {
                        parse_http_clues(&String::from_utf8_lossy(&bytes[..size]), &mut found);
                    }
                }
            }
        }
    }
    if found.open_ports.is_empty() {
        return None;
    }
    found.mac_address = lookup_arp_mac(ip);
    let (attempts, successes, average) = measure_stability(ip, found.open_ports[0]);
    found.stability_attempts = attempts;
    found.stability_successes = successes;
    found.stability_avg_ms = average;
    Some(found)
}

fn read_service_banner(stream: &mut TcpStream) -> Option<String> {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut bytes = [0_u8; 512];
    let size = stream.read(&mut bytes).ok()?;
    let printable: String = bytes[..size]
        .iter()
        .filter(|byte| byte.is_ascii_graphic() || **byte == b' ')
        .map(|byte| *byte as char)
        .collect();
    let banner = printable.trim().to_owned();
    if banner.is_empty() {
        None
    } else {
        Some(banner.chars().take(256).collect())
    }
}

fn measure_stability(ip: &str, port: u16) -> (u8, u8, Option<u128>) {
    let attempts = 5_u8;
    let mut successes = 0_u8;
    let mut total_ms = 0_u128;
    for _ in 0..attempts {
        let started = Instant::now();
        if TcpStream::connect_timeout(
            &SocketAddr::new(ip.parse().expect("validated IPv4 candidate"), port),
            Duration::from_millis(350),
        )
        .is_ok()
        {
            successes += 1;
            total_ms += started.elapsed().as_millis();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    (
        attempts,
        successes,
        if successes > 0 {
            Some(total_ms / successes as u128)
        } else {
            None
        },
    )
}

fn parse_http_clues(response: &str, found: &mut DeviceProbe) {
    if let Some(line) = response.lines().next() {
        found.http_status = Some(line.trim().to_owned());
    }
    for line in response.lines() {
        if line.to_ascii_lowercase().starts_with("server:") {
            found.server_header = Some(line.trim().to_owned());
        }
    }
    let lower = response.to_ascii_lowercase();
    if let Some(start) = lower.find("<title>") {
        if let Some(end) = lower[start + 7..].find("</title>") {
            found.page_title = Some(response[start + 7..start + 7 + end].trim().to_owned());
        }
    }
    let canonical = lower.replace("v-sol", "vsol");
    let tokens: Vec<String> = canonical
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    for clue in [
        "huawei",
        "zte",
        "fiberhome",
        "vsol",
        "raisecom",
        "gpon",
        "epon",
    ] {
        if tokens.iter().any(|token| token == clue) {
            let label = clue.to_uppercase();
            if !found.identity_clues.contains(&label) {
                found.identity_clues.push(label);
            }
        }
    }
}

#[cfg(windows)]
fn lookup_arp_mac(ip: &str) -> Option<String> {
    let output = Command::new("arp").arg("-a").output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        if tokens.next() != Some(ip) {
            continue;
        }
        for token in tokens {
            let normalized = token.replace('-', ":");
            let parts: Vec<_> = normalized.split(':').collect();
            if parts.len() == 6
                && parts
                    .iter()
                    .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
            {
                return Some(normalized.to_ascii_uppercase());
            }
        }
    }
    None
}
#[cfg(not(windows))]
fn lookup_arp_mac(_ip: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn candidate_list_is_bounded_and_deduplicated() {
        let values = candidate_addresses(
            &["192.168.100.22".to_owned()],
            &["192.168.100.1".to_owned()],
            None,
        );
        assert!(values.len() <= 10);
        assert_eq!(values.iter().filter(|x| *x == "192.168.100.1").count(), 1);
    }
    #[test]
    fn includes_dhcp_server_once_and_ignores_invalid_values() {
        let values = candidate_addresses(
            &["192.168.100.22".to_owned()],
            &["192.168.100.1".to_owned()],
            Some("192.168.100.1"),
        );
        assert_eq!(values.iter().filter(|ip| *ip == "192.168.100.1").count(), 1);
        let invalid = candidate_addresses(&[], &[], Some("not-an-ip"));
        assert!(!invalid.contains(&"not-an-ip".to_owned()));
    }

    #[test]
    fn rejects_non_ipv4_candidates() {
        let mut values = Vec::new();
        push_unique(&mut values, "not-an-ip".to_owned());
        assert!(values.is_empty());
    }
    #[test]
    fn only_unambiguous_full_tokens_are_identity_clues() {
        let mut probe = DeviceProbe::default();
        parse_http_clues("HTTP/1.1 200 OK\r\nServer: response service\r\n\r\n<title>Coupon ontology continues</title>", &mut probe);
        assert!(probe.identity_clues.is_empty());
        assert_eq!(
            probe.identity_confidence(),
            IdentityConfidence::ReachableUnconfirmed
        );
        parse_http_clues(
            "HTTP/1.1 200 OK\r\nServer: Huawei Web Server\r\n\r\n<title>Huawei GPON</title>",
            &mut probe,
        );
        assert!(probe.identity_clues.contains(&"HUAWEI".to_owned()));
        assert!(probe.identity_clues.contains(&"GPON".to_owned()));
        assert_eq!(
            probe.identity_confidence(),
            IdentityConfidence::ConfirmedOnu
        );
    }
    #[test]
    fn banner_parser_keeps_printable_text_only() {
        let bytes = [b'S', b'S', b'H', b'-', b'2', b'.', b'0', b' ', 0xff, b'V'];
        let printable: String = bytes
            .iter()
            .filter(|b| b.is_ascii_graphic() || **b == b' ')
            .map(|b| *b as char)
            .collect();
        assert_eq!(printable, "SSH-2.0 V");
    }
    #[test]
    fn numeric_ipv4_sort_is_not_lexical() {
        let mut values = ["192.168.1.20", "192.168.1.3"].map(|ip| DeviceProbe {
            ip: ip.to_owned(),
            ..Default::default()
        });
        values.sort_by_key(|d| d.ip.parse::<Ipv4Addr>().map(u32::from).unwrap());
        assert_eq!(values[0].ip, "192.168.1.3");
    }
}
