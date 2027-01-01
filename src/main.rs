// UDAYAN ONU TESTER — Milestone 0 + Milestone 1
//
// Implemented in this milestone:
// - Native Windows desktop dashboard.
// - Real Ethernet adapter link state, MAC address and negotiated link speed.
// - Manual re-test plus automatic refresh while the app is open.
//
// Not implemented yet: DHCP/IP discovery, ONU fingerprinting, LAN soak test,
// PON/GPON registration, optical power, internet throughput, inventory or
// final health verdict. Those must not be represented as passed tests.

mod diagnostics;
mod link;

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
                    .or_else(|| if self.adapters.is_empty() { None } else { Some(0) });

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
        let local_ips = adapter.ipv4_addresses.clone();
        let gateways = adapter.gateways.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_receiver = Some(rx);
        self.scan_report = None;
        self.scan_running = true;
        self.add_log("Started safe ONU management discovery.");
        std::thread::spawn(move || {
            let report = diagnostics::scan_management_devices(&local_ips, &gateways);
            let _ = tx.send(report);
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
        let completed = self.scan_receiver.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(report) = completed {
            self.scan_running = false;
            self.add_log(format!(
                "Discovery complete: {} candidate addresses checked; {} management devices responded.",
                report.candidates_checked, report.devices.len()
            ));
            self.scan_report = Some(report);
            self.scan_receiver = None;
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
            ui.small("Read-only scan of common ONU management IPs and the selected gateway. No subnet-wide scan and no device configuration changes.");
            ui.checkbox(&mut self.fiber_connected, "Fiber cable connected to this ONU");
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
                            ui.strong(format!("Device candidate: {}", device.ip));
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
                        if !device.identity_clues.is_empty() {
                            ui.label(format!("Identity clues (unconfirmed): {}", device.identity_clues.join(", ")));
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
            ui.label(egui::RichText::new("TEST CHECKLIST").strong());
            checklist_row(ui, "1. Ethernet link / negotiated speed", self.link_status, &self.link_detail);
            checklist_row(ui, "2. ONU management IP discovery", if self.scan_report.as_ref().map(|r| !r.devices.is_empty()).unwrap_or(false) { TestStatus::Pass } else if self.scan_report.is_some() { TestStatus::NotAvailable } else { TestStatus::Waiting }, "Checks a limited set of common management addresses and reports reachable services. No response is not proof of a faulty ONU.");
            checklist_row(ui, "3. ONU identification", TestStatus::NotAvailable, "Not implemented — later milestone.");
            checklist_row(ui, "4. LAN stability", self.scan_report.as_ref().and_then(|r| r.devices.first()).map(|d| if d.stability_successes >= 4 { TestStatus::Pass } else { TestStatus::Fail }).unwrap_or(if self.scan_report.is_some() { TestStatus::NotAvailable } else { TestStatus::Waiting }), "Five TCP reconnect samples are taken against the first discovered management service; this is a short check, not a long soak test.");
            checklist_row(ui, "5. PON / GPON registration", if self.fiber_connected { TestStatus::NotAvailable } else { TestStatus::Waiting }, if self.fiber_connected { "Fiber marked connected, but PON registration needs supported ONU/OLT management access." } else { "PENDING — connect the fiber cable to attempt optical/PON diagnostics." });
            checklist_row(ui, "6. Optical power", if self.fiber_connected { TestStatus::NotAvailable } else { TestStatus::Waiting }, if self.fiber_connected { "Fiber marked connected, but optical power needs supported ONU/OLT diagnostics." } else { "PENDING — waiting for fiber connection." });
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
            ui.colored_label(
                egui::Color32::from_rgb(220, 166, 70),
                "VERDICT: INCOMPLETE — PON registration and optical power are not yet verified.",
            );
            ui.small("Adapter state refreshes automatically every 2 seconds. A link failure can also be caused by a bad cable, disabled NIC, or power issue.");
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
