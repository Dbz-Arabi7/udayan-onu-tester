// Safe, read-only ONU-side LAN discovery.
// Only probes a short allow-list of common private management addresses plus
// the selected adapter's configured gateway. No subnet sweep or configuration writes.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct DeviceProbe {
    pub ip: String,
    pub open_ports: Vec<u16>,
    pub http_status: Option<String>,
    pub server_header: Option<String>,
    pub page_title: Option<String>,
    pub identity_clues: Vec<String>,
    pub mac_address: Option<String>,
    pub stability_attempts: u8,
    pub stability_successes: u8,
    pub stability_avg_ms: Option<u128>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub candidates_checked: usize,
    pub devices: Vec<DeviceProbe>,
    pub internet_reachable: bool,
    pub elapsed_ms: u128,
    pub notes: Vec<String>,
}

pub fn scan_management_devices(local_ips: &[String], gateways: &[String]) -> ScanReport {
    let started = Instant::now();
    let candidates = candidate_addresses(local_ips, gateways);
    let count = candidates.len();
    let (tx, rx) = std::sync::mpsc::channel();

    for ip in candidates {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let result = probe_device(&ip);
            let _ = tx.send(result);
        });
    }
    drop(tx);

    let mut devices = Vec::new();
    for result in rx {
        if let Some(device) = result {
            devices.push(device);
        }
    }
    devices.sort_by(|a, b| a.ip.cmp(&b.ip));

    let internet_reachable = TcpStream::connect_timeout(
        &SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::new(1, 1, 1, 1)), 443),
        Duration::from_millis(900),
    ).is_ok();

    let mut notes = vec![
        "Only common ONU management addresses and the selected adapter gateway were checked.".to_owned(),
        "An open management port identifies a reachable service, not a confirmed ONU model or healthy PON.".to_owned(),
    ];
    if !internet_reachable {
        notes.push("No TCP connection to 1.1.1.1:443; upstream internet may be absent or filtered.".to_owned());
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

fn candidate_addresses(local_ips: &[String], gateways: &[String]) -> Vec<String> {
    let mut values = Vec::new();
    for gateway in gateways {
        push_unique(&mut values, gateway.clone());
    }
    // Deliberately limited known management addresses. No broad network sweep.
    for ip in [
        "192.168.100.1", "192.168.1.1", "192.168.0.1",
        "192.168.1.254", "192.168.100.100", "192.168.1.100",
        "192.168.0.254", "10.0.0.1",
    ] {
        push_unique(&mut values, ip.to_owned());
    }
    // If the PC itself is on a common ONU private range, test that range's
    // conventional gateway address. This does not enumerate other hosts.
    for local in local_ips {
        if let Ok(addr) = local.parse::<std::net::Ipv4Addr>() {
            let octets = addr.octets();
            if octets[0] == 192 && octets[1] == 168 {
                push_unique(&mut values, format!("{}.{}.{}.1", octets[0], octets[1], octets[2]));
            } else if octets[0] == 10 {
                push_unique(&mut values, format!("10.{}.{}.1", octets[1], octets[2]));
            }
        }
    }
    values
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if value.parse::<std::net::Ipv4Addr>().is_ok() && !values.contains(&value) {
        values.push(value);
    }
}

fn probe_device(ip: &str) -> Option<DeviceProbe> {
    let ports = [80_u16, 443, 8080, 23, 22];
    let mut found = DeviceProbe { ip: ip.to_owned(), ..Default::default() };
    for port in ports {
        let address = format!("{ip}:{port}");
        if let Ok(mut stream) = TcpStream::connect_timeout(
            &address.parse().ok()?,
            Duration::from_millis(350),
        ) {
            found.open_ports.push(port);
            if port == 80 || port == 8080 {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(450)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(450)));
                let request = format!("GET / HTTP/1.0\r\nHost: {ip}\r\nUser-Agent: UDAYAN-ONU-TESTER/0.2\r\nConnection: close\r\n\r\n");
                if stream.write_all(request.as_bytes()).is_ok() {
                    let mut bytes = [0_u8; 8192];
                    if let Ok(size) = stream.read(&mut bytes) {
                        let text = String::from_utf8_lossy(&bytes[..size]);
                        parse_http_clues(&text, &mut found);
                    }
                }
            }
        }
    }
    if found.open_ports.is_empty() {
        None
    } else {
        found.mac_address = lookup_arp_mac(ip);
        let (attempts, successes, average) = measure_stability(ip, found.open_ports[0]);
        found.stability_attempts = attempts;
        found.stability_successes = successes;
        found.stability_avg_ms = average;
        Some(found)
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
        ).is_ok() {
            successes += 1;
            total_ms += started.elapsed().as_millis();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let average = if successes > 0 { Some(total_ms / successes as u128) } else { None };
    (attempts, successes, average)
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
    for clue in ["huawei", "zte", "fiberhome", "v-sol", "vsoll", "raisecom", "epon", "gpon", "pon", "onu", "ont"] {
        if lower.contains(clue) {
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
            if parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit())) {
                return Some(normalized.to_ascii_uppercase());
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn lookup_arp_mac(_ip: &str) -> Option<String> { None }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_list_is_bounded_and_deduplicated() {
        let values = candidate_addresses(
            &["192.168.100.22".to_owned()],
            &["192.168.100.1".to_owned()],
        );
        assert!(values.len() <= 10);
        assert_eq!(values.iter().filter(|x| *x == "192.168.100.1").count(), 1);
    }

    #[test]
    fn rejects_non_ipv4_candidates() {
        let mut values = Vec::new();
        push_unique(&mut values, "not-an-ip".to_owned());
        assert!(values.is_empty());
    }

    #[test]
    fn extracts_http_title_and_vendor_clues() {
        let mut probe = DeviceProbe::default();
        parse_http_clues("HTTP/1.1 200 OK\r\nServer: Huawei Web Server\r\n\r\n<title>Huawei ONT</title>", &mut probe);
        assert_eq!(probe.http_status.as_deref(), Some("HTTP/1.1 200 OK"));
        assert_eq!(probe.page_title.as_deref(), Some("Huawei ONT"));
        assert!(probe.identity_clues.contains(&"HUAWEI".to_owned()));
    }
}
