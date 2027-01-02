// UDAYAN ONU TESTER — Milestone 0 + Milestone 1
//
// Implemented in this milestone:
// - Native Windows desktop dashboard.
// - Real Ethernet adapter link state, MAC address and negotiated link speed.
// - Manual re-test plus automatic refresh while the app is open.
//
// Implemented: Windows adapter discovery, active-lease DHCP metadata, bounded
// ONU management probes and targeted read-only V-SOL SNMP diagnostics.
// Still pending: passive DHCP OFFER capture, calibrated optical thresholds,
// throughput, inventory/history and reference-cable retest.

mod diagnostics;
mod link;
mod verdict;

mod vsol_snmp;

use eframe::egui;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum TestStatus {
    Waiting,
    Pass,
    Fail,
    NotAvailable,
}

impl TestStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Waiting => "WAITING",
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::NotAvailable => "NOT AVAILABLE",
        }
    }

    fn color(self) -> egui::Color32 {
        match self {
            Self::Waiting => egui::Color32::GRAY,
            Self::Pass => egui::Color32::from_rgb(91, 171, 112),
            Self::Fail => egui::Color32::from_rgb(211, 83, 83),
            Self::NotAvailable => egui::Color32::DARK_GRAY,
        }
    }
}

struct OnuTesterApp {
    adapters: Vec<link::AdapterLink>,
    selected_adapter: Option<usize>,
    link_status: TestStatus,
    link_detail: String,
    mac_address: String,
    speed_mbps: u64,
    log: Vec<String>,
    last_refresh: Instant,
    last_error: Option<String>,
    scan_receiver: Option<mpsc::Receiver<diagnostics::ScanReport>>,
    scan_report: Option<diagnostics::ScanReport>,
    scan_running: bool,
    fiber_connected: bool,
    reference_retest_confirmed: bool,
    olt_ip: String,
    olt_community: String,
    olt_pon_index: String,
    olt_onu_index: String,
    olt_receiver: Option<mpsc::Receiver<Result<vsol_snmp::VsolOnuReport, String>>>,
    olt_report: Option<vsol_snmp::VsolOnuReport>,
    olt_running: bool,
    olt_error: Option<String>,
}

impl Default for OnuTesterApp {
    fn default() -> Self {
        let mut app = Self {
            adapters: Vec::new(),
            selected_adapter: None,
            link_status: TestStatus::Waiting,
            link_detail: "Connect the ONU LAN port to this PC, then select its Ethernet adapter."
                .to_owned(),
            mac_address: "—".to_owned(),
            speed_mbps: 0,
            log: vec!["Ready. Connect one ONU and press Refresh / Test.".to_owned()],
            last_refresh: Instant::now() - Duration::from_secs(5),
            last_error: None,
            scan_receiver: None,
            scan_report: None,
            scan_running: false,
            fiber_connected: false,
            reference_retest_confirmed: false,
            olt_ip: String::new(),
            olt_community: String::new(),
            olt_pon_index: "1".to_owned(),
            olt_onu_index: "1".to_owned(),
            olt_receiver: None,
            olt_report: None,
            olt_running: false,
            olt_error: None,
        };
        app.refresh_adapters();
        app
    }
}

impl OnuTesterApp {
    fn add_log(&mut self, message: impl Into<String>) {
        self.log.push(message.into());
        if self.log.len() > 250 {
            self.log.drain(0..self.log.len() - 250);
        }
    }

    fn refresh_adapters(&mut self) {
        match link::list_ethernet_adapters() {
            Ok(adapters) => {
                let previous_name = self
                    .selected_adapter
                    .and_then(|i| self.adapters.get(i))
                    .map(|a| a.friendly_name.clone());

                self.adapters = adapters;
                self.selected_adapter = previous_name
                    .and_then(|name| self.adapters.iter().position(|a| a.friendly_name == name))
                    .or(if self.adapters.is_empty() {
                        None
                    } else {
                        Some(0)
                    });

                self.last_error = None;
                self.update_selected_adapter();
            }
            Err(error) => {
                self.last_error = Some(error.clone());
                self.link_status = TestStatus::NotAvailable;
                self.link_detail = format!("Adapter detection error: {error}");
                self.mac_address = "—".to_owned();
                self.speed_mbps = 0;
                self.add_log(format!("Adapter detection failed: {error}"));
            }
        }
        self.last_refresh = Instant::now();
    }

    fn start_diagnostics(&mut self) {
        let Some(adapter) = self.selected_adapter.and_then(|i| self.adapters.get(i)) else {
            self.add_log("Cannot start discovery: select a physical Ethernet adapter first.");
            return;
        };
        if !adapter.link_up {
            self.add_log("Cannot start discovery: Ethernet link is down.");
            return;
        }
        self.reference_retest_confirmed = false;
        let local_ips = adapter.ipv4_addresses.clone();
        let gateways = adapter.gateways.clone();
        let dhcp_server = adapter.dhcp_server.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_receiver = Some(rx);
        self.scan_report = None;
        self.scan_running = true;
        self.add_log("Started safe ONU management discovery.");
        std::thread::spawn(move || {
            let report =
                diagnostics::scan_management_devices(&local_ips, &gateways, dhcp_server.as_deref());
            let _ = tx.send(report);
        });

        let pon = self.olt_pon_index.parse::<u32>().ok();
        let onu = self.olt_onu_index.parse::<u32>().ok();
        if !self.olt_running
            && !self.olt_community.is_empty()
            && self.olt_ip.parse::<std::net::Ipv4Addr>().is_ok()
            && pon.zip(onu)
                .map(|(pon, onu)| vsol_snmp::validate_indexes(pon, onu))
                .unwrap_or(false)
        {
            self.start_olt_diagnostics();
        }
    }

    fn start_olt_diagnostics(&mut self) {
        let ip = self.olt_ip.trim().to_owned();
        let community = self.olt_community.clone();
        let pon = self.olt_pon_index.trim().parse::<u32>().ok();
        let onu = self.olt_onu_index.trim().parse::<u32>().ok();
        let (Some(pon), Some(onu)) = (pon, onu) else {
            self.olt_error = Some("Enter numeric PON and ONU indexes.".to_owned());
            return;
        };
        if !vsol_snmp::validate_indexes(pon, onu) {
            self.olt_error = Some("PON index must be 1–8 and ONU index must be 1–128.".to_owned());
            return;
        }
        if ip.parse::<std::net::Ipv4Addr>().is_err() {
            self.olt_error = Some("Enter a valid OLT management IPv4 address.".to_owned());
            return;
        }
        if community.is_empty() {
            self.olt_error = Some("Enter the configured read-only SNMP community.".to_owned());
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.olt_receiver = Some(rx);
        self.olt_report = None;
        self.olt_error = None;
        self.olt_running = true;
        self.add_log("Started read-only V-SOL OLT diagnostics.");
        std::thread::spawn(move || {
            let result = vsol_snmp::read_onu(&ip, &community, pon, onu);
            let _ = tx.send(result);
        });
    }

    fn update_selected_adapter(&mut self) {
        let Some(index) = self.selected_adapter else {
            self.link_status = TestStatus::NotAvailable;
            self.link_detail = "No physical Ethernet adapter was found.".to_owned();
            self.mac_address = "—".to_owned();
            self.speed_mbps = 0;
            return;
        };

        let Some(adapter) = self.adapters.get(index) else {
            self.link_status = TestStatus::NotAvailable;
            self.link_detail = "Selected adapter is no longer available.".to_owned();
            return;
        };

        self.mac_address = if adapter.mac_address.is_empty() {
            "Unavailable".to_owned()
        } else {
            adapter.mac_address.clone()
        };
        self.speed_mbps = adapter.speed_mbps;

        if adapter.link_up {
            self.link_status = TestStatus::Pass;
            self.link_detail = format!("{} — physical link is UP", adapter.friendly_name);
        } else {
            self.link_status = TestStatus::Fail;
            self.link_detail = format!("{} — no physical link detected", adapter.friendly_name);
            self.speed_mbps = 0;
        }
    }
}

impl eframe::App for OnuTesterApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let completed = self
            .scan_receiver
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(report) = completed {
            self.scan_running = false;
            self.add_log(format!(
                "Discovery complete: {} candidate addresses checked; {} management devices responded.",
                report.candidates_checked, report.devices.len()
            ));
            self.scan_report = Some(report);
            self.scan_receiver = None;
        }
        let olt_completed = self
            .olt_receiver
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(result) = olt_completed {
            self.olt_running = false;
            self.olt_receiver = None;
            match result {
                Ok(report) => {
                    self.add_log("Read-only OLT diagnostics completed.");
                    self.olt_report = Some(report);
                    self.olt_error = None;
                }
                Err(error) => {
                    self.add_log(format!("OLT diagnostics unavailable: {error}"));
                    self.olt_report = None;
                    self.olt_error = Some(error);
                }
            }
        }
        // Poll every two seconds so cable insertion/removal is reflected
        // without requiring the user to press the button repeatedly.
        if self.last_refresh.elapsed() >= Duration::from_secs(2) {
            self.refresh_adapters();
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("UDAYAN ONU TESTER");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Refresh / Test").clicked() {
                        self.refresh_adapters();
                        self.add_log("Manual Ethernet test refreshed.");
                    }
                });
            });
            ui.label(egui::RichText::new("Single-ONU bench diagnostics • Milestone 0+1").small().weak());
            ui.separator();

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new("ETHERNET ADAPTER").strong());
                if self.adapters.is_empty() {
                    ui.colored_label(egui::Color32::YELLOW, "No physical Ethernet adapter detected.");
                    ui.small("Check that the PC Ethernet adapter is enabled and its driver is installed.");
                } else {
                    let selected_text = self.selected_adapter
                        .and_then(|i| self.adapters.get(i))
                        .map(|a| a.friendly_name.as_str())
                        .unwrap_or("Select adapter");

                    egui::ComboBox::from_id_salt("ethernet_adapter")
                        .selected_text(selected_text)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for (index, adapter) in self.adapters.iter().enumerate() {
                                ui.selectable_value(
                                    &mut self.selected_adapter,
                                    Some(index),
                                    &adapter.friendly_name,
                                );
                            }
                        });
                    self.update_selected_adapter();

                    ui.add_space(6.0);
                    egui::Grid::new("device_info_grid")
                        .num_columns(2)
                        .show(ui, |ui| {
                            ui.label("MAC address");
                            ui.monospace(&self.mac_address);
                            ui.end_row();

                            ui.label("Negotiated speed");
                            ui.monospace(if self.speed_mbps > 0 {
                                format!("{} Mbps", self.speed_mbps)
                            } else {
                                "—".to_owned()
                            });
                            ui.end_row();

                            ui.label("Adapter description");
                            let description = self.selected_adapter
                                .and_then(|i| self.adapters.get(i))
                                .map(|a| a.description.as_str())
                                .unwrap_or("—");
                            ui.label(description);
                            ui.end_row();

                            ui.label("PC IPv4 address");
                            let ipv4 = self.selected_adapter
                                .and_then(|i| self.adapters.get(i))
                                .map(|a| if a.ipv4_addresses.is_empty() { "Not assigned".to_owned() } else { a.ipv4_addresses.join(", ") })
                                .unwrap_or_else(|| "—".to_owned());
                            ui.monospace(ipv4);
                            ui.end_row();

                            ui.label("Default gateway");
                            let gateway = self.selected_adapter
                                .and_then(|i| self.adapters.get(i))
                                .map(|a| if a.gateways.is_empty() { "Not detected".to_owned() } else { a.gateways.join(", ") })
                                .unwrap_or_else(|| "—".to_owned());
                            ui.monospace(gateway);
                            ui.end_row();

                            ui.label("DHCP server (active lease)");
                            let dhcp_server = self.selected_adapter
                                .and_then(|i| self.adapters.get(i))
                                .and_then(|a| a.dhcp_server.as_deref())
                                .unwrap_or("Not assigned / unavailable");
                            ui.monospace(dhcp_server);
                            ui.end_row();
                        });
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("ONU NETWORK DISCOVERY").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_start = !self.scan_running
                        && self.selected_adapter
                            .and_then(|i| self.adapters.get(i))
                            .map(|a| a.link_up)
                            .unwrap_or(false);
                    if ui.add_enabled(can_start, egui::Button::new(
                        if self.scan_running { "Scanning..." } else { "Start Full Test" }
                    )).clicked() {
                        self.start_diagnostics();
                    }
                });
            });
            ui.small("Read-only scan of common ONU management IPs, gateway and DHCP server from the active Windows lease. This does not capture DHCP OFFER packets or change adapter settings.");
            ui.checkbox(&mut self.fiber_connected, "Operator confirms fiber is connected (manual input)");
            if let Some(report) = &self.scan_report {
                ui.label(format!(
                    "Checked {} addresses in {} ms • Internet TCP check: {}",
                    report.candidates_checked,
                    report.elapsed_ms,
                    if report.internet_reachable { "reachable" } else { "not reachable" }
                ));
                if report.devices.is_empty() {
                    ui.small("No management service found on the checked addresses.");
                }
                for device in &report.devices {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(format!("Reachable device: {}", device.ip));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(format!("Ports: {:?}", device.open_ports));
                            });
                        });
                        if let Some(mac) = &device.mac_address {
                            ui.label(format!("ARP MAC: {mac}"));
                        }
                        ui.label(format!(
                            "LAN stability: {}/{} successful TCP reconnects{}",
                            device.stability_successes,
                            device.stability_attempts,
                            device.stability_avg_ms.map(|ms| format!(" • average {ms} ms")).unwrap_or_default()
                        ));
                        if let Some(status) = &device.http_status {
                            ui.label(format!("HTTP: {status}"));
                        }
                        if let Some(server) = &device.server_header {
                            ui.label(server);
                        }
                        if let Some(title) = &device.page_title {
                            ui.label(format!("Page title: {title}"));
                        }
                        if let Some(banner) = &device.ssh_banner {
                            ui.label(format!("SSH banner (no login): {banner}"));
                        }
                        if let Some(banner) = &device.telnet_banner {
                            ui.label(format!("Telnet banner (no login): {banner}"));
                        }
                        match device.identity_confidence() {
                            diagnostics::IdentityConfidence::ConfirmedOnu => {
                                ui.colored_label(egui::Color32::from_rgb(91, 171, 112), format!("ONU identity signal: {}", device.identity_clues.join(", ")));
                            }
                            diagnostics::IdentityConfidence::ReachableUnconfirmed => {
                                ui.colored_label(egui::Color32::YELLOW, "Reachable device — ONU identity unconfirmed (not a PASS)");
                            }
                        }
                    });
                }
                for note in &report.notes {
                    ui.small(note);
                }
            } else if self.scan_running {
                ui.label("Checking common ONU management addresses and reachable services...");
            } else {
                ui.small("Not run yet. Connect the ONU LAN port, select that PC adapter, then start the test.");
            }

            ui.add_space(10.0);
            ui.label(egui::RichText::new("V-SOL OLT DIAGNOSTICS — READ ONLY").strong());
            egui::Grid::new("olt_diagnostics_grid").num_columns(2).show(ui, |ui| {
                ui.label("OLT management IPv4");
                ui.text_edit_singleline(&mut self.olt_ip);
                ui.end_row();
                ui.label("Read-only SNMP community");
                ui.add(egui::TextEdit::singleline(&mut self.olt_community).password(true));
                ui.end_row();
                ui.label("PON port index (1–8)");
                ui.text_edit_singleline(&mut self.olt_pon_index);
                ui.end_row();
                ui.label("ONU index (1–128)");
                ui.text_edit_singleline(&mut self.olt_onu_index);
                ui.end_row();
            });
            let can_read_olt = !self.olt_running
                && !self.olt_community.is_empty()
                && self.olt_ip.parse::<std::net::Ipv4Addr>().is_ok()
                && self.olt_pon_index.parse::<u32>().ok().zip(self.olt_onu_index.parse::<u32>().ok())
                    .map(|(pon, onu)| vsol_snmp::validate_indexes(pon, onu))
                    .unwrap_or(false);
            if ui.add_enabled(can_read_olt, egui::Button::new(
                if self.olt_running { "Reading OLT..." } else { "Read OLT Diagnostics" }
            )).clicked() {
                self.start_olt_diagnostics();
            }
            ui.small("SNMPv2c GET only. The community is kept in memory for this app session and is never written to logs or files.");
            if let Some(error) = &self.olt_error {
                ui.colored_label(egui::Color32::YELLOW, error);
            }
            if let Some(report) = &self.olt_report {
                ui.separator();
                ui.label(format!(
                    "OLT: {}",
                    report.olt_system_description.as_deref().unwrap_or("SNMP description unavailable")
                ));
                ui.label(format!(
                    "ONU phase: {}",
                    report.phase_status.map(|s| format!("{} ({s})", vsol_snmp::phase_status_label(s))).unwrap_or_else(|| "Unavailable".to_owned())
                ));
                ui.label(format!("ONU vendor ID: {}", report.vendor_id.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("ONU serial: {}", report.serial.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("ONU model: {}", report.model.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("Software version: {}", report.software_version.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("ONU RX power: {}", report.rx_power_dbm.map(|v| format!("{v:.2} dBm")).unwrap_or_else(|| "Unavailable".to_owned())));
                ui.label(format!("ONU TX power: {}", report.tx_power_dbm.map(|v| format!("{v:.2} dBm")).unwrap_or_else(|| "Unavailable".to_owned())));
                ui.label(format!("Temperature (raw): {}", report.temperature.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("Voltage (raw): {}", report.voltage.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("Bias (raw): {}", report.bias.as_deref().unwrap_or("Unavailable")));
                ui.label(format!("OLT-to-ONU distance (raw): {}", report.distance.as_deref().unwrap_or("Unavailable")));
                ui.small("Optical values are displayed as reported by the OLT. Thresholds have not been calibrated on this office OLT/firmware.");
            } else if self.olt_running {
                ui.small("Querying only the selected PON/ONU indexes using read-only SNMP GET requests...");
            } else {
                ui.small("Enter the OLT management address, read-only community and indexes from the OLT management view.");
            }

            ui.add_space(10.0);
            ui.label(egui::RichText::new("TEST CHECKLIST").strong());
            checklist_row(ui, "1. Ethernet link / negotiated speed", self.link_status, &self.link_detail);
            if self.link_status == TestStatus::Fail {
                ui.checkbox(
                    &mut self.reference_retest_confirmed,
                    "Known-good ONU power and Ethernet cable retested; link still fails",
                );
            } else {
                self.reference_retest_confirmed = false;
            }
            let confirmed_identity = self.scan_report.as_ref().map(|r| r.devices.iter().any(|d| d.identity_confidence() == diagnostics::IdentityConfidence::ConfirmedOnu)).unwrap_or(false);
            let reachable_unconfirmed = self.scan_report.as_ref().map(|r| r.devices.iter().any(|d| d.identity_confidence() == diagnostics::IdentityConfidence::ReachableUnconfirmed)).unwrap_or(false);
            checklist_row(ui, "2. Management device discovery", if confirmed_identity { TestStatus::Pass } else if self.scan_report.is_some() { TestStatus::NotAvailable } else { TestStatus::Waiting }, if confirmed_identity { "An explicit vendor/protocol identity token was observed; exact model is not confirmed." } else if reachable_unconfirmed { "A service answered, but ONU identity is unconfirmed. This is not a PASS." } else { "No confirmed ONU identity. No response at guessed addresses is not proof of failure." });
            checklist_row(ui, "3. ONU identification", TestStatus::NotAvailable, "Only a vendor/protocol clue may be shown; exact model, serial and firmware are not implemented.");
            checklist_row(ui, "4. Candidate service stability", self.scan_report.as_ref().and_then(|r| r.devices.iter().find(|d| d.identity_confidence() == diagnostics::IdentityConfidence::ConfirmedOnu)).map(|d| if d.stability_successes >= 4 { TestStatus::Pass } else { TestStatus::NotAvailable }).unwrap_or(if self.scan_report.is_some() { TestStatus::NotAvailable } else { TestStatus::Waiting }), "Five reconnect samples are meaningful only for a device with a confirmed ONU identity; otherwise no ONU stability result is claimed.");
            let olt_phase = self.olt_report.as_ref().and_then(|r| r.phase_status);
            let pon_status = match olt_phase {
                Some(3) => TestStatus::Pass,
                Some(_) => TestStatus::Fail,
                None => if self.olt_report.is_some() { TestStatus::NotAvailable } else { TestStatus::Waiting },
            };
            let pon_detail = olt_phase
                .map(|s| format!("OLT phase status: {} ({s}).", vsol_snmp::phase_status_label(s)))
                .unwrap_or_else(|| "No OLT phase status. Requires reachable V-SOL SNMP and correct PON/ONU indexes.".to_owned());
            checklist_row(ui, "5. PON / GPON registration", pon_status, &pon_detail);
            let optical_detail = self.olt_report.as_ref()
                .map(|r| format!("OLT readings — RX: {}; TX: {}. Values are not pass/fail calibrated.",
                    r.rx_power_dbm.map(|v| format!("{v:.2} dBm")).unwrap_or_else(|| "unavailable".to_owned()),
                    r.tx_power_dbm.map(|v| format!("{v:.2} dBm")).unwrap_or_else(|| "unavailable".to_owned())))
                .unwrap_or_else(|| "Not tested: read-only OLT optical data has not been queried.".to_owned());
            checklist_row(ui, "6. Optical power", TestStatus::NotAvailable, &optical_detail);
            checklist_row(ui, "7. Internet reachability", self.scan_report.as_ref().map(|r| if r.internet_reachable { TestStatus::Pass } else { TestStatus::Fail }).unwrap_or(TestStatus::Waiting), "Basic TCP reachability to 1.1.1.1:443 only; this is not a bandwidth/speed test.");
            checklist_row(ui, "8. Internet throughput", TestStatus::NotAvailable, "A reliable throughput test requires an approved test endpoint; not implemented.");

            ui.add_space(8.0);
            ui.label(egui::RichText::new("ACTIVITY LOG").strong());
            egui::ScrollArea::vertical().max_height(110.0).stick_to_bottom(true).show(ui, |ui| {
                for line in &self.log {
                    ui.monospace(line);
                }
            });

            ui.add_space(8.0);
            let verdict = verdict::evaluate(
                if self.link_status == TestStatus::Pass { verdict::CheckState::Passed } else if self.link_status == TestStatus::Fail { verdict::CheckState::Failed } else { verdict::CheckState::NotRun },
                match olt_phase { Some(3) => verdict::CheckState::Passed, Some(_) => verdict::CheckState::Failed, None => verdict::CheckState::NotRun },
                verdict::CheckState::NotRun,
                if confirmed_identity { verdict::CheckState::Passed } else if self.scan_report.is_some() { verdict::CheckState::NotRun } else { verdict::CheckState::Pending },
                self.reference_retest_confirmed && self.link_status == TestStatus::Fail,
            );
            let (verdict_text, verdict_color) = match verdict.verdict {
                verdict::Verdict::Ready => ("READY", egui::Color32::from_rgb(91, 171, 112)),
                verdict::Verdict::Reject => ("REJECT", egui::Color32::from_rgb(211, 83, 83)),
                verdict::Verdict::Incomplete => ("INCOMPLETE", egui::Color32::from_rgb(220, 166, 70)),
            };
            ui.colored_label(verdict_color, format!("VERDICT: {verdict_text}"));
            ui.small(&verdict.reason);
            ui.small("A confirmed failure and known-good reference-cable retest are not yet implemented. PON and optical checks are unavailable, so this build cannot issue READY.");
        });
    }
}

fn checklist_row(ui: &mut egui::Ui, label: &str, status: TestStatus, detail: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(status.color(), status.label());
        });
    });
    ui.small(detail);
    ui.separator();
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 760.0])
            .with_min_inner_size([440.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "UDAYAN ONU TESTER",
        options,
        Box::new(|_cc| Ok(Box::new(OnuTesterApp::default()))),
    )
}
