# UDAYAN ONU TESTER — Milestone 0 + 1

A Windows desktop bench tool for checking returned ONUs one at a time.

## Implemented now

- Native desktop dashboard using Rust + eframe/egui.
- Reads actual Windows Ethernet adapter information through the Windows IP Helper API.
- Lists physical Ethernet adapters and lets the operator choose which PC port is connected to the ONU.
- Displays the selected adapter MAC address, physical link state and negotiated link speed.
- Refreshes adapter state automatically every two seconds and supports manual refresh.
- Clearly labels all later diagnostic stages as not implemented.

## Important limitation

A detected Ethernet link proves only that the PC network adapter sees a physical Ethernet link. It does **not** prove that the ONU is fully healthy, that its PON is registered, that optical power is good, or that it can pass internet traffic.

A no-link result can also be caused by a bad Ethernet cable, disabled PC adapter, missing driver, or power issue. Retest with a known-good cable and PC port before rejecting an ONU.

## Not implemented yet

- DHCP / IP discovery
- ONU brand/model/serial/firmware fingerprinting
- Management-interface probing
- LAN stability / soak test
- PON registration and optical power
- Internet connectivity / throughput test
- Final ready/reject/incomplete verdict and inventory

These features will be added only after the current milestone is compiled and hardware-tested. OLT/MikroTik configuration will not be changed by this tool.

## Build on Windows 10/11

1. Install Rust with the MSVC toolchain from https://rustup.rs.
2. Open PowerShell in the project folder.
3. Run:

   ```powershell
   cargo build --release
   ```

4. Run:

   ```powershell
   .\target\release\udayan-onu-tester.exe
   ```

The Windows GitHub Actions workflow also compiles the release build and uploads the executable as a workflow artifact when the build succeeds.

## Hardware check required

1. Connect the ONU power adapter.
2. Connect the ONU LAN port to the PC Ethernet port.
3. Open the app and select the Ethernet adapter connected to the ONU.
4. Confirm the link status and negotiated speed.
5. Remove the Ethernet cable and confirm the app changes to no-link.
6. Reconnect and confirm the link returns.

Use a known-good Ethernet cable and PC port. The physical hardware check cannot be performed by GitHub Actions.

## Next milestone

After Milestone 0+1 builds successfully and the operator confirms link-up/link-down behavior on the actual Windows PC, proceed to Milestone 2: safe local IP discovery. Do not claim full ONU health until the required PON/optical/network checks are implemented and passed.
