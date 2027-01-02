# Safe DHCP Adapter Discovery Implementation Plan

> For agentic workers: use the executing-plans workflow. Steps use checkbox syntax for tracking.

**Goal:** Read DHCPv4 server information from the selected Windows Ethernet adapter and use it as an additional bounded ONU-management discovery candidate.

**Architecture:** Extend the existing Windows IP Helper adapter snapshot with an optional DHCPv4 server IPv4 address. Thread that value through the existing discovery call and UI; keep discovery read-only and bounded.

**Tech Stack:** Rust 2021, existing windows 0.58 crate, eframe/egui, Cargo tests and GitHub Actions.

**Spec:** docs/superpowers/specs/2027-01-02-safe-dhcp-inventory-design.md

## Global Constraints
- Windows 10/11 x64.
- No new runtime dependency or packet-capture driver.
- No changes to Windows IP configuration.
- No active DHCP broadcasts.
- No subnet-wide scanning.
- DHCP lease data is not proof of ONU identity.
- PON and optical checks remain unavailable until a verified read-only source exists.

## Review Focus
- Non-IPv4 or null DHCP server socket address must be treated as absent, not dereferenced.
- A DHCP server candidate must be deduplicated and remain within the existing scan bound.
- A stale/no DHCP lease must not produce REJECT.
- DHCP server metadata must be associated with the selected adapter only.
- Existing no-network and adapter-refresh paths must remain safe.

### Task 1: Read DHCPv4 server from Windows adapter
**Files:** Modify src/link.rs.
**Interface:** AdapterLink.dhcp_server: Option<String>.
- [ ] Add a pure test for IPv4 socket-address decoding; IPv4 family and bytes produce the expected address; null/unsupported family produces no address.
- [ ] Run cargo test and verify the new test fails because the helper is absent.
- [ ] Implement the minimal safe decoder and read IP_ADAPTER_ADDRESSES_LH.Dhcpv4Server.
- [ ] Populate the optional field for each Ethernet adapter.
- [ ] Run cargo fmt --all -- --check, cargo clippy --all-targets -- -D warnings, and cargo test.
- [ ] Commit the adapter DHCP metadata change.

### Task 2: Use DHCP server as a bounded discovery candidate
**Files:** Modify src/diagnostics.rs and src/main.rs.
**Interface:** scan_management_devices(local_ips, gateways, dhcp_server).
- [ ] Add a test proving a valid DHCP server is included once in the candidate list and invalid values are ignored.
- [ ] Run cargo test and verify the new test fails.
- [ ] Thread the selected adapter DHCP server into the scanner.
- [ ] Keep the existing candidate cap and no-subnet-sweep behavior.
- [ ] Display DHCP server address with label 'DHCP server (active lease)' and note that this is not a captured OFFER.
- [ ] Run formatting, Clippy and all unit tests.
- [ ] Commit the bounded discovery integration.

### Task 3: Documentation and CI release
**Files:** Modify README.md.
- [ ] Document active-lease DHCP discovery and the absence of passive OFFER capture.
- [ ] Document the physical bench checks still required.
- [ ] Run formatting, Clippy and unit tests.
- [ ] Confirm Windows x64 release artifact is uploaded by GitHub Actions.
- [ ] Commit documentation and report the exact workflow run.

## Completion Boundary
This plan completes DHCP lease-based discovery only. It does not make the full ONU tester production-ready: passive DHCP OFFER capture, verified V-SOL OLT integration, optical readings, throughput testing, inventory, and physical validation remain separate milestones.
