//! TypeMax factory key tester (QwertyMax K1 / QwertzMax K1).
//!
//! Production-line flow: plug the keyboard in, press every key once, each
//! key turns green (red if something is wrong), then unplug. The result is
//! logged per keyboard. See README.md.
//!
//! `--demo` runs against a fake keyboard, for trying the program without
//! hardware.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod device;
mod layout;
mod log;
mod session;

use device::{DevCmd, DevEvent};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use session::{KeyState, Session, Verdict};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const GREY: Color32 = Color32::from_rgb(205, 208, 214);
const YELLOW: Color32 = Color32::from_rgb(245, 200, 60);
const GREEN: Color32 = Color32::from_rgb(52, 168, 83);
const RED: Color32 = Color32::from_rgb(214, 48, 49);
const BLUE: Color32 = Color32::from_rgb(40, 110, 200);
const ORANGE: Color32 = Color32::from_rgb(230, 126, 34);
const DARK: Color32 = Color32::from_rgb(40, 44, 52);

enum Phase {
    Waiting,
    Connecting,
    NoTestMode,
    Wireless(u8),
    Testing,
    UsbError(String),
}

struct Finished {
    result: &'static str,
    problems: Vec<String>,
    session: Session,
}

struct App {
    rx: Receiver<DevEvent>,
    cmd: Sender<DevCmd>,
    phase: Phase,
    session: Option<Session>,
    last: Option<Finished>,
    pid: u16,
    serial: String,
    firmware: String,
    led_fault: bool,
    passed: u32,
    failed: u32,
    log_error: Option<String>,
    demo: bool,
    /// TM_SNAPSHOT_DIR: save a PNG of the window every 2 s (for checking the
    /// screens without screen-recording permission). Not for the factory.
    snapshot_dir: Option<std::path::PathBuf>,
    last_snapshot: Instant,
    snapshots: u32,
}

impl App {
    fn new(cc: &eframe::CreationContext, demo: bool) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let (tx, rx) = channel();
        let (cmd, cmd_rx) = channel();
        let ctx = cc.egui_ctx.clone();
        let notify: device::Notify = Box::new(move || ctx.request_repaint());
        if demo {
            device::spawn_demo(tx, cmd_rx, notify);
        } else {
            device::spawn(tx, cmd_rx, notify);
        }
        let (passed, failed) = log::today_counts();
        App {
            rx,
            cmd,
            phase: Phase::Waiting,
            session: None,
            last: None,
            pid: 0,
            serial: String::new(),
            firmware: String::new(),
            led_fault: false,
            passed,
            failed,
            log_error: None,
            demo,
            snapshot_dir: std::env::var_os("TM_SNAPSHOT_DIR").map(Into::into),
            last_snapshot: Instant::now(),
            snapshots: 0,
        }
    }

    fn handle(&mut self, e: DevEvent) {
        match e {
            DevEvent::Searching => {
                if !matches!(self.phase, Phase::UsbError(_)) {
                    self.phase = Phase::Waiting;
                }
            }
            DevEvent::Connected { pid, serial } => {
                self.pid = pid;
                self.serial = serial;
                self.firmware.clear();
                self.session = None;
                self.phase = Phase::Connecting;
            }
            DevEvent::TestMode { version } => {
                self.firmware = version;
                self.session = Some(Session::new(layout::for_product(self.pid)));
                self.led_fault = false;
                self.phase = Phase::Testing;
                let _ = self.cmd.send(DevCmd::Leds(Some(device::ALL_LEDS)));
            }
            DevEvent::NoTestMode => self.phase = Phase::NoTestMode,
            DevEvent::WirelessActive(c) => self.phase = Phase::Wireless(c),
            DevEvent::Key { row, col, down, t, held } => {
                if let Some(s) = &mut self.session {
                    s.on_key(row, col, down, t, held, Instant::now());
                }
            }
            DevEvent::Disconnected => {
                self.finish();
                self.phase = Phase::Waiting;
            }
            DevEvent::Error(m) => self.phase = Phase::UsbError(m),
        }
    }

    /// Keyboard unplugged: log it and keep its picture on screen.
    fn finish(&mut self) {
        let Some(s) = self.session.take() else { return };
        let (result, mut problems) = match s.verdict() {
            Verdict::Pass if !self.led_fault => ("PASS", vec![]),
            Verdict::Pass => ("FAIL", vec![]),
            Verdict::Fail => ("FAIL", s.problems()),
            Verdict::InProgress { .. } => {
                let mut p = s.problems();
                let untested = s.untested_labels();
                let shown: Vec<_> = untested.iter().take(12).cloned().collect();
                let more = if untested.len() > 12 { format!(" and {} more", untested.len() - 12) } else { String::new() };
                p.push(format!("not tested ({}): {}{}", untested.len(), shown.join(" "), more));
                ("INCOMPLETE", p)
            }
        };
        if self.led_fault {
            problems.push("a light (LED) is off".into());
        }
        if result == "PASS" {
            self.passed += 1;
        } else {
            self.failed += 1;
        }
        if !self.demo {
            let entry = log::Entry {
                product: s.layout.product,
                firmware: &self.firmware,
                serial: &self.serial,
                result,
                seconds: s.started.elapsed().as_secs(),
                problems: &problems,
            };
            self.log_error = log::write(&entry).err().map(|e| format!("Could not write the log: {e}"));
        }
        self.last = Some(Finished { result, problems, session: s });
    }
}

fn banner(ui: &mut egui::Ui, color: Color32, title: &str, detail: &str) {
    let h = 110.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), color);
    p.text(rect.left_center() + Vec2::new(28.0, -16.0), Align2::LEFT_CENTER, title, FontId::proportional(44.0), Color32::WHITE);
    p.text(rect.left_center() + Vec2::new(30.0, 30.0), Align2::LEFT_CENTER, detail, FontId::proportional(22.0), Color32::WHITE);
}

fn draw_keyboard(ui: &mut egui::Ui, s: &Session, dim: bool, height: f32) {
    let l = &s.layout;
    let avail = Vec2::new(ui.available_width(), height);
    let unit = (avail.x / l.width).min(avail.y / l.height);
    let size = Vec2::new(l.width * unit, l.height * unit);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail.x, size.y), egui::Sense::hover());
    let origin = Pos2::new(rect.center().x - size.x / 2.0, rect.top());
    let p = ui.painter();
    let gap = (unit * 0.06).max(1.5);
    for (k, st) in l.keys.iter().zip(&s.state) {
        let r = Rect::from_min_size(
            origin + Vec2::new(k.x * unit + gap, k.y * unit + gap),
            Vec2::new(k.w * unit - 2.0 * gap, k.h * unit - 2.0 * gap),
        );
        let mut fill = match st {
            KeyState::Untested => GREY,
            KeyState::Down => YELLOW,
            KeyState::Retry => ORANGE,
            KeyState::Pass => GREEN,
            KeyState::Fail(_) => RED,
        };
        if dim {
            fill = fill.gamma_multiply(0.55);
        }
        let text_color = if matches!(st, KeyState::Untested | KeyState::Down) { DARK } else { Color32::WHITE };
        p.rect(r, CornerRadius::same((unit * 0.12) as u8), fill, Stroke::new(1.0, Color32::from_gray(150)), StrokeKind::Inside);
        let chars = k.label.chars().count().max(1) as f32;
        let fs = (unit * 0.27).min(r.width() * 1.6 / chars).max(7.0);
        p.text(r.center(), Align2::CENTER_CENTER, &k.label, FontId::proportional(fs), text_color);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(e) = self.rx.try_recv() {
            self.handle(e);
        }
        if let Some(s) = &mut self.session {
            s.tick(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if let Some(dir) = self.snapshot_dir.clone() {
            if self.last_snapshot.elapsed() > Duration::from_secs(2) {
                self.last_snapshot = Instant::now();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let shots: Vec<_> = ctx.input(|i| {
                i.raw.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect()
            });
            for img in shots {
                self.snapshots += 1;
                save_snapshot(&dir.join(format!("shot{:03}.ppm", self.snapshots)), &img);
            }
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(RichText::new("TypeMax factory key test").strong());
                if self.demo {
                    ui.label(RichText::new("  DEMO (no real keyboard)").color(ORANGE).strong());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("Failed today: {}", self.failed)).size(20.0).color(RED));
                    ui.label(RichText::new(format!("Passed today: {}", self.passed)).size(20.0).color(GREEN));
                });
            });
        });
        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let who = if self.firmware.is_empty() {
                    String::new()
                } else {
                    format!("{}   firmware {}   {}", layout::for_product(self.pid).product, self.firmware, self.serial)
                };
                ui.label(who);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("Log: {}", log::dir().display()));
                    if let Some(e) = &self.log_error {
                        ui.label(RichText::new(e).color(RED).strong());
                    }
                });
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let keyboard_h = (ui.available_height() - 230.0).max(200.0);
            match &self.phase {
                Phase::UsbError(m) => {
                    banner(ui, RED, "USB problem", m);
                }
                Phase::Waiting | Phase::Connecting => {
                    match &self.last {
                        Some(f) if f.result == "PASS" => banner(ui, GREEN, "PASS", "Plug in the next keyboard"),
                        Some(f) => banner(ui, RED, f.result, "Set that keyboard aside.  Plug in the next keyboard"),
                        None => banner(ui, BLUE, "Plug in a keyboard", "Use the USB cable"),
                    }
                    if let Some(f) = &self.last {
                        ui.add_space(12.0);
                        draw_keyboard(ui, &f.session, true, keyboard_h);
                        for p in &f.problems {
                            ui.label(RichText::new(p).size(20.0).color(RED));
                        }
                    }
                }
                Phase::NoTestMode => banner(
                    ui,
                    ORANGE,
                    "No test mode in this keyboard's firmware",
                    "Flash firmware 2.6.4 or newer, then plug it in again",
                ),
                Phase::Wireless(c) => banner(
                    ui,
                    ORANGE,
                    "Keyboard is in wireless mode",
                    if *c == 1 { "It is on Bluetooth: switch it to USB (cable) mode" } else { "It is on 2.4 GHz: switch it to USB (cable) mode" },
                ),
                Phase::Testing => {
                    let s = self.session.as_ref().expect("testing has a session");
                    match s.verdict() {
                        Verdict::InProgress { done, total } => {
                            banner(ui, BLUE, &format!("Press every key   {done} / {total}"), "Each key turns green")
                        }
                        Verdict::Fail => banner(ui, RED, "FAIL", "Set this keyboard aside (keep pressing to see all problems)"),
                        Verdict::Pass if self.led_fault => banner(ui, RED, "FAIL", "A light is off. Set this keyboard aside"),
                        Verdict::Pass => banner(
                            ui,
                            GREEN,
                            "PASS",
                            &format!("Check all {} lights are on, then unplug", device::LED_COUNT),
                        ),
                    }
                    ui.add_space(12.0);
                    draw_keyboard(ui, s, false, keyboard_h);
                    ui.add_space(8.0);
                    let verdict = s.verdict();
                    let problems = s.problems();
                    let notices = s.notices(Instant::now());
                    ui.horizontal(|ui| {
                        if verdict == Verdict::Pass && !self.led_fault {
                            let b = egui::Button::new(RichText::new("A light is off").size(26.0).color(Color32::WHITE))
                                .fill(RED)
                                .min_size(Vec2::new(260.0, 56.0));
                            if ui.add(b).clicked() {
                                self.led_fault = true;
                            }
                        }
                        let again = egui::Button::new(RichText::new("Test again").size(18.0)).min_size(Vec2::new(140.0, 40.0));
                        if ui.add(again).clicked() {
                            self.session = Some(Session::new(layout::for_product(self.pid)));
                            self.led_fault = false;
                        }
                    });
                    for p in problems {
                        ui.label(RichText::new(p).size(20.0).color(RED));
                    }
                    for n in notices {
                        ui.label(RichText::new(n).size(20.0).color(ORANGE).strong());
                    }
                }
            }
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Take the keyboard out of test mode before closing.
        let _ = self.cmd.send(DevCmd::Shutdown);
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Writes a PPM (no image crate needed); `sips` or any viewer converts it.
fn save_snapshot(path: &std::path::Path, img: &egui::ColorImage) {
    let mut out = format!("P6\n{} {}\n255\n", img.size[0], img.size[1]).into_bytes();
    for p in &img.pixels {
        out.extend_from_slice(&[p.r(), p.g(), p.b()]);
    }
    let _ = std::fs::write(path, out);
}

fn main() -> eframe::Result {
    let demo = std::env::args().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TypeMax factory key test")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icon"))
            .with_maximized(true)
            .with_min_inner_size([1000.0, 650.0]),
        ..Default::default()
    };
    eframe::run_native("TypeMax factory key test", options, Box::new(move |cc| Ok(Box::new(App::new(cc, demo)))))
}
