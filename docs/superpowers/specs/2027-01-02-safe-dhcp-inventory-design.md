# UDAYAN ONU TESTER — Safe DHCP and Inventory Design

## Intent
Improve the Windows single-ONU bench tester so it discovers useful DHCP lease information from the selected Ethernet adapter, uses the discovered DHCP server as a management candidate, and records test runs locally without changing network settings.

## Goals
- Read the DHCPv4 server address reported by Windows for the selected physical Ethernet adapter.
- Show the source clearly as an active Windows DHCP lease, not as a captured DHCP OFFER.
- Include the DHCP server address in the bounded management discovery candidate list.
- Preserve read-only behavior: no DHCP DISCOVER packets, no adapter reconfiguration, no driver installation, and no OLT/MikroTik writes.
- Keep READY impossible until actual identity, PON registration, and optical power are confirmed.

## Non-goals
- Passive packet capture of transient DHCP OFFER messages; that requires an approved packet-capture driver such as Npcap.
- Claiming DHCP lease information proves ONU identity.
- Guessing V-SOL OIDs or credentials.
- Claiming physical hardware verification without a real ONU/OLT bench test.

## Approaches
1. Windows IP Helper API (chosen): read the DHCPv4 server from GetAdaptersAddresses. No extra dependency or driver; works when Windows has an active DHCP lease. It does not capture an unaccepted OFFER.
2. Npcap packet capture: can observe DHCP OFFER packets even without a lease, but adds a driver dependency and installation requirement.
3. Active DHCP discovery: sends broadcast packets and may affect the connected segment; not selected without explicit approval.

## Architecture
Keep Windows adapter enumeration in src/link.rs. Expose the DHCP server as an optional adapter field. Pass it into the existing bounded scanner in src/diagnostics.rs, which continues probing only explicit candidate IPs and never sweeps a subnet. Display the result and its limitations in src/main.rs.

## Safety and verdict rules
- DHCP server, gateway, MAC, open ports, banners and vendor strings are clues only.
- No DHCP lease is not a failure verdict.
- No response to a candidate IP is not a failure verdict.
- READY requires real passed evidence for link, ONU identity, PON registration and optical power.
- REJECT requires a confirmed failure after a known-good reference retest; otherwise INCOMPLETE.

## Verification
Use unit tests for candidate inclusion and parsing helpers, plus GitHub Actions formatting, Clippy, unit tests and Windows release compilation. Physical DHCP/ONU/OLT behavior remains a required office bench test.
