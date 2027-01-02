# V-SOL Read-Only SNMP Diagnostics Implementation Plan

> For agentic workers: use superpowers:executing-plans. Steps use checkbox syntax.

**Goal:** Query one selected ONU from the V-SOL V1600G1-B using read-only SNMPv2c and display its identity, registration and optical readings.

**Architecture:** Add snmp2 as a pure-Rust SNMP client. A focused module constructs only fixed read-only OIDs with validated PON/ONU indexes, runs a bounded set of GET requests in a worker thread, and returns a typed report to egui. Community string remains in memory only.

**Tech Stack:** Rust 2021, snmp2 0.6, existing eframe/egui and GitHub Actions.

**Spec:** docs/superpowers/specs/2027-01-02-vsol-snmp-readonly-design.md

## Global Constraints
- SNMPv2c GET only; never call SET.
- No community guessing, default credentials, or credential logging.
- PON index 1–8; ONU index 1–128.
- Each SNMP request timeout is at most 1.5 seconds; no unbounded loops.
- Missing or unknown data is unavailable, not a failed ONU.
- No optical pass thresholds until hardware-calibrated.

## Review Focus
- Invalid PON/ONU index must be rejected before any network request.
- A community string must never appear in logs, debug output, error text or persisted files.
- SNMP timeout/noSuchInstance must produce an unavailable field, not a panic or REJECT.
- OctetString optical readings may be signed decimals and must reject NaN/infinity/garbage.
- Unknown phase-status integers must be displayed as unknown, not treated as working.

### Task 1: Pure OID and value parsing
**Files:** Create src/vsol_snmp.rs; modify src/main.rs to declare module only after implementation.
**Interfaces:** VsolOnuReport, validate_indexes, indexed_oid, parse_optical_value, phase_status_label.
- [ ] Add unit tests for valid/invalid PON and ONU indexes, indexed OID suffix, phase states 0–6 and unknown values, signed optical decimals and malformed values.
- [ ] Run cargo test and verify tests fail because helpers are absent.
- [ ] Implement pure parsing and OID construction helpers.
- [ ] Run cargo fmt, Clippy and unit tests.
- [ ] Commit parser layer.

### Task 2: Read-only SNMP client
**Files:** Modify Cargo.toml; modify src/vsol_snmp.rs.
- [ ] Add snmp2 dependency (no MIB/libnetsnmp feature).
- [ ] Add a function that performs only SNMPv2c GET requests against fixed read-only OIDs, with 1.5-second request timeout.
- [ ] Query phase status, serial, read-only detail model, software version, RX/TX optical power, temperature, voltage, bias and distance.
- [ ] Ensure errors never include the community string.
- [ ] Run formatting, Clippy and tests.
- [ ] Commit SNMP client.

### Task 3: UI and worker integration
**Files:** Modify src/main.rs.
- [ ] Add OLT IP, masked community, PON index and ONU index fields.
- [ ] Add a read-only Read OLT diagnostics action disabled for invalid input or an active request.
- [ ] Execute SNMP in a background thread and display the typed result without blocking the UI.
- [ ] Display phase mapping and optical readings as reported values, not pass/fail thresholds.
- [ ] Ensure the community string is never written to activity logs.
- [ ] Run formatting, Clippy, tests and Windows release build.
- [ ] Commit UI integration.

### Task 4: Documentation and hardware test checklist
**Files:** Modify README.md.
- [ ] Document local-only OLT IP/community entry and the required read-only permission.
- [ ] Document PON/ONU index selection and MIB firmware caveat.
- [ ] Document that optical thresholds and final READY verdict require physical calibration.
- [ ] Run all CI checks and confirm artifact upload.
- [ ] Commit documentation.

## Completion Boundary
This provides targeted read-only OLT diagnostics, not automated selection of a physical ONU among all customer ONUs. Hardware validation and optical threshold calibration remain mandatory before production verdicts.
