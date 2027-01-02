# V-SOL OLT Read-Only ONU Diagnostics Design

## Intent
Use the ISP's V-SOL V1600G1-B OLT as the authoritative source for ONU registration, serial/model and optical diagnostics when the OLT management network is reachable from the test PC.

## Goals
- Query the OLT with SNMPv2c GET only; the implementation must never call SNMP SET.
- Accept OLT management IP and a read-only community string in the local UI. Keep the community only in process memory for the current run; never log it or write it to the repository.
- Accept PON port index (1–8) and ONU index (1–128) to target one ONU without walking every customer.
- Read ONU phase status, serial, model, software version, RX/TX optical power, temperature, voltage, bias and distance where the MIB exposes them.
- Treat missing OIDs, timeout, wrong index, unsupported firmware and absent ONU as NOT AVAILABLE / INCOMPLETE, never as hardware failure.
- Parse optical values as signed dBm/engineering values from the returned OctetString; do not infer pass thresholds until calibrated against the OLT web UI and vendor specs.

## Non-goals
- Writing OLT/ONU configuration, registration, authorization or profile changes.
- Guessing a community string or trying default credentials.
- Scanning all OLT addresses or all customer ONUs automatically.
- Declaring an ONU healthy from a single optical value.
- Claiming firmware compatibility before testing the office V1600G1-B firmware.

## Approaches
1. Targeted SNMPv2c GET for a user-selected PON/ONU index (chosen): a small number of explicit read-only OIDs, low traffic and predictable. Operator obtains PON/ONU indexes from the OLT read-only management view.
2. Full SNMP table walk and automatic ONU selection: more automatic but can touch every customer record and requires a reliable way to associate the physical test ONU with a row. Deferred.
3. CLI/Telnet scraping: firmware and output-format dependent, less reliable and higher risk; not selected.

## OID evidence
The V1600G MIB documents two table indexes (PON index and ONU index). Relevant read-only columns include phase status .1.3.6.1.4.1.37950.1.1.6.1.1.1.1.5, serial .1.3.6.1.4.1.37950.1.1.6.1.1.4.1.5, vendor ID .1.3.6.1.4.1.37950.1.1.6.1.1.4.1.3, model .1.3.6.1.4.1.37950.1.1.6.1.1.4.1.17, software version .1.3.6.1.4.1.37950.1.1.6.1.1.4.1.4, temperature .1.3.6.1.4.1.37950.1.1.6.1.1.3.1.3, voltage .1.3.6.1.4.1.37950.1.1.6.1.1.3.1.4, bias .1.3.6.1.4.1.37950.1.1.6.1.1.3.1.5, TX power .1.3.6.1.4.1.37950.1.1.6.1.1.3.1.6, RX power .1.3.6.1.4.1.37950.1.1.6.1.1.3.1.7, and distance .1.3.6.1.4.1.37950.1.1.6.1.1.12.1.3. Phase status values: 0 logging, 1 LOS, 2 syncMib, 3 working, 4 dyingGasp, 5 authFail, 6 offLine.

## Architecture
Add a small V-SOL SNMP module using snmp2's synchronous SNMPv2c client. Run all requests in a background worker with bounded timeouts. Build OIDs from fixed read-only base arcs plus validated PON/ONU indexes. Return a typed report to the UI. Keep secrets in memory only and omit them from debug output/logs.

## Verdict rules
- PON registration passes only when phase status is exactly 3 (working).
- LOS/authFail/offLine are reported as observed OLT state, not automatically as hardware damage; the final verdict remains INCOMPLETE unless a confirmed failure/retest rule is met.
- Optical power is displayed with raw value and unit; no green/red pass threshold until calibrated and approved.
- READY still requires all required evidence, including physical Ethernet/link check and trusted ONU identity.

## Verification
Unit-test OID construction, index validation, phase-state mapping and OctetString numeric parsing. GitHub Actions must pass format, Clippy, tests and Windows release compile. Physical validation requires the office OLT, firmware, authorized read-only community and a known-good ONU for comparison.
