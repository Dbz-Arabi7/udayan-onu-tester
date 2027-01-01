// Milestone 1: real Windows Ethernet adapter/link detection.
//
// Reads Windows IP Helper adapter information. This does not query or change
// ONU/OLT configuration. Link-up means only that the PC NIC sees an Ethernet
// physical link; it is not proof that the ONU's PON or optical side is healthy.

#[derive(Debug, Clone)]
pub struct AdapterLink {
    pub friendly_name: String,
    pub description: String,
    pub mac_address: String,
    pub link_up: bool,
    pub speed_mbps: u64,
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
    let buffer: Vec<u8> = loop {
        let mut candidate = vec![0u8; size as usize];
        let ptr = candidate.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;

        let result = unsafe {
            GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(ptr), &mut size)
        };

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

        // IF_TYPE_ETHERNET_CSMACD is the IANA interface type for wired
        // Ethernet. This avoids relying on localized adapter descriptions
        // containing the English word "Ethernet".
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

            results.push(AdapterLink {
                friendly_name,
                description,
                mac_address,
                link_up,
                speed_mbps,
            });
        }

        current = adapter.Next;
    }

    Ok(results)
}

#[cfg(not(windows))]
pub fn list_ethernet_adapters() -> Result<Vec<AdapterLink>, String> {
    Err("Ethernet link detection requires Windows and the Windows IP Helper API.".to_owned())
}
