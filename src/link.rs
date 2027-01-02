// Milestone 1-2: Windows Ethernet and local IPv4 discovery.
//
// This reads adapter state only. It never changes the PC network settings or
// sends configuration commands to an ONU, OLT, or MikroTik device.

#[derive(Debug, Clone)]
pub struct AdapterLink {
    pub friendly_name: String,
    pub description: String,
    pub mac_address: String,
    pub link_up: bool,
    pub speed_mbps: u64,
    pub ipv4_addresses: Vec<String>,
    pub gateways: Vec<String>,
    pub dhcp_server: Option<String>,
}

#[cfg(windows)]
pub fn list_ethernet_adapters() -> Result<Vec<AdapterLink>, String> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::AF_UNSPEC;

    const IF_TYPE_ETHERNET_CSMACD: u32 = 6;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size: u32 = 16_384;

    // Use usize storage so the API's linked-list structs are properly aligned.
    let buffer: Vec<usize> = loop {
        let words = (size as usize).div_ceil(std::mem::size_of::<usize>());
        let mut candidate = vec![0usize; words];
        let ptr = candidate.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;

        let result =
            unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(ptr), &mut size) };

        if result == ERROR_SUCCESS.0 {
            break candidate;
        }
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        return Err(format!("GetAdaptersAddresses failed: error code {result}"));
    };

    let mut results = Vec::new();
    let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;

    while !current.is_null() {
        let adapter = unsafe { &*current };

        if adapter.IfType == IF_TYPE_ETHERNET_CSMACD {
            let friendly_name = unsafe { adapter.FriendlyName.to_string().unwrap_or_default() };
            let description = unsafe { adapter.Description.to_string().unwrap_or_default() };

            let mac_len = (adapter.PhysicalAddressLength as usize).min(8);
            let mac_address = adapter.PhysicalAddress[..mac_len]
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(":");

            let link_up = adapter.OperStatus == IfOperStatusUp;
            let speed_mbps = if link_up {
                adapter.TransmitLinkSpeed / 1_000_000
            } else {
                0
            };

            let ipv4_addresses = unsafe { collect_ipv4_addresses(adapter.FirstUnicastAddress) };
            let gateways = unsafe { collect_ipv4_addresses(adapter.FirstGatewayAddress) };
            let dhcp_server = unsafe { read_ipv4_socket_address(adapter.Dhcpv4Server.lpSockaddr) };

            results.push(AdapterLink {
                friendly_name,
                description,
                mac_address,
                link_up,
                speed_mbps,
                ipv4_addresses,
                gateways,
                dhcp_server,
            });
        }

        current = adapter.Next;
    }

    Ok(results)
}

fn ipv4_from_parts(family: u16, octets: [u8; 4]) -> Option<String> {
    if family != 2 {
        return None;
    }
    let address = std::net::Ipv4Addr::from(octets);
    if address.is_unspecified() || address.is_loopback() {
        None
    } else {
        Some(address.to_string())
    }
}

#[cfg(windows)]
unsafe fn read_ipv4_socket_address(
    socket_address: *const windows::Win32::Networking::WinSock::SOCKADDR,
) -> Option<String> {
    if socket_address.is_null() {
        return None;
    }
    let raw = socket_address as *const u8;
    let family = unsafe { std::ptr::read_unaligned(raw as *const u16) };
    let octets = unsafe { [*raw.add(4), *raw.add(5), *raw.add(6), *raw.add(7)] };
    ipv4_from_parts(family, octets)
}

#[cfg(windows)]
unsafe fn collect_ipv4_addresses<T>(mut current: *mut T) -> Vec<String>
where
    T: HasSocketAddress,
{
    let mut addresses = Vec::new();

    while !current.is_null() {
        let item = unsafe { &*current };
        let socket_address = item.socket_address();

        if !socket_address.is_null() {
            // SOCKADDR family is a 16-bit value at offset 0. IPv4 address
            // bytes in SOCKADDR_IN are at offsets 4..8.
            let raw = socket_address as *const u8;
            let family = unsafe { std::ptr::read_unaligned(raw as *const u16) };
            if family == 2 {
                let octets = unsafe { [*raw.add(4), *raw.add(5), *raw.add(6), *raw.add(7)] };
                let address = std::net::Ipv4Addr::from(octets);
                if !address.is_unspecified() && !address.is_loopback() {
                    addresses.push(address.to_string());
                }
            }
        }

        current = item.next();
    }

    addresses
}

#[cfg(windows)]
trait HasSocketAddress {
    unsafe fn socket_address(&self) -> *const windows::Win32::Networking::WinSock::SOCKADDR;
    unsafe fn next(&self) -> *mut Self;
}

#[cfg(windows)]
impl HasSocketAddress
    for windows::Win32::NetworkManagement::IpHelper::IP_ADAPTER_UNICAST_ADDRESS_LH
{
    unsafe fn socket_address(&self) -> *const windows::Win32::Networking::WinSock::SOCKADDR {
        self.Address.lpSockaddr
    }

    unsafe fn next(&self) -> *mut Self {
        self.Next
    }
}

#[cfg(windows)]
impl HasSocketAddress
    for windows::Win32::NetworkManagement::IpHelper::IP_ADAPTER_GATEWAY_ADDRESS_LH
{
    unsafe fn socket_address(&self) -> *const windows::Win32::Networking::WinSock::SOCKADDR {
        self.Address.lpSockaddr
    }

    unsafe fn next(&self) -> *mut Self {
        self.Next
    }
}

#[cfg(not(windows))]
pub fn list_ethernet_adapters() -> Result<Vec<AdapterLink>, String> {
    Err("Ethernet and IP discovery require Windows and the Windows IP Helper API.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ipv4_dhcp_server_address() {
        assert_eq!(
            ipv4_from_parts(2, [192, 168, 100, 1]),
            Some("192.168.100.1".to_owned())
        );
    }

    #[test]
    fn ignores_non_ipv4_dhcp_server_address() {
        assert_eq!(ipv4_from_parts(23, [192, 168, 100, 1]), None);
    }

    #[test]
    fn ignores_unspecified_and_loopback_dhcp_server_addresses() {
        assert_eq!(ipv4_from_parts(2, [0, 0, 0, 0]), None);
        assert_eq!(ipv4_from_parts(2, [127, 0, 0, 1]), None);
    }
}
