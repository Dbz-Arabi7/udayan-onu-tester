# UDAYAN ONU TESTER

A Windows 10/11 desktop bench tool for checking one returned ONU at a time.

## Implemented

- Rust + eframe/egui desktop dashboard.
- Reads Windows physical Ethernet adapter details: adapter name, description, MAC, link state and negotiated speed.
- Selects the exact PC Ethernet adapter connected to the ONU.
- Displays the PC-side IPv4 address, default gateway and DHCPv4 server reported by the active Windows lease.
- Includes the DHCP server as a bounded management-IP discovery candidate when Windows has an active DHCP lease; this is lease metadata, not passive DHCP OFFER capture.
- Refreshes physical adapter state every two seconds.
- Runs a read-only ONU management discovery in a background thread.
- Checks a small allow-list of common private ONU management addresses plus the selected adapter gateway.
- Probes common management service ports (HTTP/HTTPS, SSH and Telnet) without attempting logins.
- Reads an HTTP page title and server header when a plain HTTP management page responds.
- Reads the Windows ARP cache for a candidate IP's MAC address when available.
- Runs five repeat TCP connections to a discovered management service and reports a short LAN stability sample.
- Labels the fiber checkbox as an operator confirmation, not an automatic sensor.
- Separates reachable devices with unconfirmed identity from devices with explicit vendor/protocol identity clues; reachability alone is never ONU confirmation.
- Sorts discovered IPv4 candidates numerically.
- Uses a unit-tested verdict engine; READY requires link, confirmed identity, PON registration and calibrated optical power. The current build deliberately cannot issue READY because identity matching and optical thresholds are not fully validated.
- Performs a basic outbound TCP reachability check to 1.1.1.1:443.
- Supports targeted read-only SNMPv2c GET queries to a V-SOL OLT for a selected PON/ONU index: phase status, vendor ID, serial, model, software version, RX/TX power, temperature, voltage, bias and distance.
- Includes unit tests for bounded candidate selection and basic HTTP fingerprint parsing.
- Reads V-SOL PON phase status and raw optical readings when the OLT is reachable; optical thresholds are not calibrated. Throughput testing is not implemented.

## Safety boundaries

- The tool does not configure the PC network adapter.
- The tool does not set a static IP, change routes, or alter DNS.
- The tool does not send configuration commands to the ONU, OLT or MikroTik. The V-SOL integration uses SNMP GET requests only; it does not issue SNMP SET.
- The discovery scan does not sweep the whole subnet. It checks only a small list of common management IPs, the selected adapter's gateway and its active-lease DHCP server when available.
- The application does not passively capture transient DHCP OFFER packets and does not send DHCP DISCOVER packets.
- The tool does not attempt default passwords, credential guessing, or authentication bypass.
- The OLT community string is entered locally, masked in the UI and kept only in app memory; it is not saved or logged.
- An open port, HTTP title, ARP MAC, or vendor keyword is only a clue. It is not proof of exact model or device health.

## What cannot be confirmed from the PC Ethernet cable alone

- GPON/EPON registration state.
- Optical receive/transmit power and optical alarms.
- ONU temperature, uptime, firmware and serial number unless a supported, accessible management interface exposes them.
- Reliable Internet throughput without a known test endpoint.
- Full hardware health.

PON registration and optical values can be queried from a reachable V-SOL OLT using the configured read-only SNMP community and the correct PON/ONU indexes. This integration has not yet been tested against the office OLT firmware. Optical thresholds are not calibrated, so a returned reading is displayed as evidence but is not automatically marked healthy. The app must return **INCOMPLETE**, not READY, while required evidence or calibration is missing.

## Run the application

Download the `udayan-onu-tester-windows-x64` artifact from the latest successful GitHub Actions run. Extract the ZIP and launch `udayan-onu-tester.exe`.

## Bench test

1. Use a known-good power adapter and Ethernet cable.
2. Connect the ONU LAN port directly to the PC Ethernet port.
3. Keep other Ethernet adapters disconnected or select the correct adapter manually.
4. Wait for physical link-up.
5. Confirm the selected adapter and review its IP, gateway and DHCP server (if Windows has an active lease).
6. If OLT access is available, enter its management IP, read-only SNMP community, and the target PON/ONU indexes in the V-SOL panel. The community stays in app memory only.
7. Press **Start Full Test**; configured OLT checks run alongside local discovery. The separate **Read OLT Diagnostics** button can also run them independently.
8. Review discovered IPs, open ports, HTTP clues, ARP MAC and OLT readings if available.
9. Connect fiber only when ready to test on the authorized optical/OLT setup.
10. Never label the ONU healthy solely because Ethernet or an HTTP page responds.

## Verification

GitHub Actions runs formatting, Windows release compilation and unit tests. CI confirms that the code compiles; it cannot perform a physical ONU, fiber, optical-power or OLT test.
