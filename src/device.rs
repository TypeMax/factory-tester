//! USB side: finds a plugged-in QwertyMax/QwertzMax, puts it in factory key
//! test mode (firmware handlers/factory_test.c) and forwards its key events
//! to the window. Runs on its own thread; a demo variant fakes a keyboard.

use crate::layout::{self, Layout};
use hidapi::{HidApi, HidDevice};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const RAW_USAGE_PAGE: u16 = 0xFF60;
const RAW_USAGE: u16 = 0x61;
const REPORT_LEN: usize = 32;
const PROTOCOL_VERSION: u8 = 1;

const MSG_CHANNEL_INACTIVE: u8 = 0x50;
const MSG_FT_START: u8 = 0x70;
const MSG_FT_STATUS: u8 = 0x71;
const MSG_FT_STOP: u8 = 0x72;
const MSG_FT_LEDS: u8 = 0x73;
const MSG_FT_KEY: u8 = 0x74;

/// Every populated indicator LED: Fn-Lock 3, Mute 4, BT2 6, BT1 7, 2.4G 8,
/// Power 9, Caps 10 (leds.h).
pub const ALL_LEDS: u16 = (1 << 3) | (1 << 4) | (1 << 6) | (1 << 7) | (1 << 8) | (1 << 9) | (1 << 10);
pub const LED_COUNT: usize = 7;

const KEEPALIVE: Duration = Duration::from_millis(1000);
const STATUS_WAIT: Duration = Duration::from_millis(2000);

pub enum DevEvent {
    Searching,
    Connected { pid: u16, serial: String },
    TestMode { version: String },
    /// No reply to START: firmware older than the test mode.
    NoTestMode,
    /// The keyboard is in Bluetooth (1) or 2.4 GHz (2) mode.
    WirelessActive(u8),
    Key { row: u8, col: u8, down: bool, t: u16, held: bool },
    Disconnected,
    Error(String),
}

pub enum DevCmd {
    /// Some(mask) = tester drives the LEDs; None = give them back.
    Leds(Option<u16>),
    Shutdown,
}

pub type Notify = Box<dyn Fn() + Send>;

fn report(msg: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
    let mut b = [0u8; REPORT_LEN];
    b[0] = PROTOCOL_VERSION;
    b[1] = msg;
    b[2..2 + payload.len()].copy_from_slice(payload);
    b
}

fn write(dev: &HidDevice, r: &[u8; REPORT_LEN]) -> hidapi::HidResult<usize> {
    // Same framing as the helper (hid_link.rs write_report): macOS takes the
    // 32 bytes as-is, Windows/Linux want the report id (0) in front.
    #[cfg(target_os = "macos")]
    {
        dev.write(r)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut buf = [0u8; REPORT_LEN + 1];
        buf[1..].copy_from_slice(r);
        dev.write(&buf)
    }
}

fn find(api: &mut HidApi) -> Option<(HidDevice, u16, String)> {
    let _ = api.refresh_devices();
    let info = api.device_list().find(|d| {
        layout::is_typemax(d.vendor_id(), d.product_id())
            && matches!(d.bus_type(), hidapi::BusType::Usb)
            && d.usage_page() == RAW_USAGE_PAGE
            && d.usage() == RAW_USAGE
            // Not the 2.4 GHz dongle, which can mirror the keyboard's ids.
            && !d.manufacturer_string().is_some_and(|m| m.eq_ignore_ascii_case("Telinkature"))
    })?;
    let pid = info.product_id();
    let serial = info.serial_number().unwrap_or("").to_string();
    let dev = info.open_device(api).ok()?;
    Some((dev, pid, serial))
}

enum Read {
    Msg([u8; REPORT_LEN]),
    Nothing,
    Gone,
}

fn read(dev: &HidDevice, ms: i32) -> Read {
    let mut buf = [0u8; 64];
    match dev.read_timeout(&mut buf, ms) {
        Ok(0) => Read::Nothing,
        Ok(n) => {
            let mut r = [0u8; REPORT_LEN];
            let n = n.min(REPORT_LEN);
            r[..n].copy_from_slice(&buf[..n]);
            Read::Msg(r)
        }
        Err(_) => Read::Gone,
    }
}

pub fn spawn(tx: Sender<DevEvent>, cmds: Receiver<DevCmd>, notify: Notify) {
    thread::spawn(move || run(tx, cmds, notify));
}

fn run(tx: Sender<DevEvent>, cmds: Receiver<DevCmd>, notify: Notify) {
    let send = |e: DevEvent| {
        let _ = tx.send(e);
        notify();
    };
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            send(DevEvent::Error(format!("USB HID not available: {e}")));
            return;
        }
    };
    let mut leds: Option<u16> = None;
    send(DevEvent::Searching);
    loop {
        // Commands while nothing is plugged in.
        while let Ok(c) = cmds.try_recv() {
            match c {
                DevCmd::Leds(m) => leds = m,
                DevCmd::Shutdown => return,
            }
        }
        let Some((dev, pid, serial)) = find(&mut api) else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };
        send(DevEvent::Connected { pid, serial });
        let shutdown = serve(&dev, &send, &cmds, &mut leds);
        if shutdown {
            let _ = write(&dev, &report(MSG_FT_STOP, &[]));
            return;
        }
        send(DevEvent::Disconnected);
        send(DevEvent::Searching);
        // Give Windows a moment to drop the old handle before searching.
        thread::sleep(Duration::from_millis(500));
    }
}

/// Talks to one keyboard until it is unplugged. Returns true on shutdown.
fn serve(dev: &HidDevice, send: &dyn Fn(DevEvent), cmds: &Receiver<DevCmd>, leds: &mut Option<u16>) -> bool {
    let start = report(MSG_FT_START, b"TM");
    let mut last_start = Instant::now();
    let mut asked_at = Instant::now();
    let mut active = false;
    let mut said_no_test = false;
    if write(dev, &start).is_err() {
        return false;
    }
    loop {
        while let Ok(c) = cmds.try_recv() {
            match c {
                DevCmd::Shutdown => return true,
                DevCmd::Leds(m) => {
                    *leds = m;
                    if active {
                        let _ = write(dev, &leds_report(*leds));
                    }
                }
            }
        }
        if last_start.elapsed() >= KEEPALIVE {
            if write(dev, &start).is_err() {
                return false;
            }
            last_start = Instant::now();
            if active && leds.is_some() {
                let _ = write(dev, &leds_report(*leds));
            }
        }
        if !active && !said_no_test && asked_at.elapsed() > STATUS_WAIT {
            send(DevEvent::NoTestMode);
            said_no_test = true;
        }
        match read(dev, 20) {
            Read::Gone => return false,
            Read::Nothing => {}
            Read::Msg(r) => {
                if r[0] != PROTOCOL_VERSION {
                    continue;
                }
                match r[1] {
                    MSG_FT_STATUS if r[2] == 1 => {
                        if !active {
                            active = true;
                            let version = String::from_utf8_lossy(&r[5..10]).trim_end_matches('\0').to_string();
                            send(DevEvent::TestMode { version });
                            let _ = write(dev, &leds_report(*leds));
                        }
                    }
                    MSG_FT_STATUS => {
                        // Keyboard left test mode (e.g. after a hiccup): ask again.
                        active = false;
                        asked_at = Instant::now();
                    }
                    MSG_FT_KEY => send(DevEvent::Key {
                        row: r[2],
                        col: r[3],
                        down: r[4] == 1,
                        t: u16::from_le_bytes([r[5], r[6]]),
                        held: r[7] == 1,
                    }),
                    MSG_CHANNEL_INACTIVE => {
                        send(DevEvent::WirelessActive(r[2]));
                        said_no_test = true;
                    }
                    _ => {}
                }
            }
        }
    }
}

fn leds_report(leds: Option<u16>) -> [u8; REPORT_LEN] {
    let m = leds.unwrap_or(0);
    report(MSG_FT_LEDS, &[leds.is_some() as u8, (m & 0xFF) as u8, (m >> 8) as u8])
}

/// Fake keyboard for trying the app without hardware: plugs in, presses
/// every key (one of them bouncing on every other unit, twice: orange, then
/// red), unplugs, repeats.
pub fn spawn_demo(tx: Sender<DevEvent>, cmds: Receiver<DevCmd>, notify: Notify) {
    thread::spawn(move || {
        let send = |e: DevEvent| {
            let _ = tx.send(e);
            notify();
        };
        let mut unit = 0u32;
        loop {
            if matches!(cmds.try_recv(), Ok(DevCmd::Shutdown)) {
                return;
            }
            send(DevEvent::Searching);
            thread::sleep(Duration::from_millis(1500));
            let pid = if unit % 3 == 2 { layout::PID_QWERTZMAX } else { layout::PID_QWERTYMAX };
            let l: Layout = layout::for_product(pid);
            send(DevEvent::Connected { pid, serial: format!("DEMO{unit:04}") });
            send(DevEvent::TestMode { version: "2.6.4".into() });
            let mut t: u16 = 1000;
            let bad = l.keys.len() / 3;
            for (i, k) in l.keys.iter().enumerate() {
                send(DevEvent::Key { row: k.row, col: k.col, down: true, t, held: false });
                thread::sleep(Duration::from_millis(25));
                t = t.wrapping_add(25);
                send(DevEvent::Key { row: k.row, col: k.col, down: false, t, held: false });
                if unit % 2 == 1 && i == bad {
                    send(DevEvent::Key { row: k.row, col: k.col, down: true, t: t + 8, held: false });
                    send(DevEvent::Key { row: k.row, col: k.col, down: false, t: t + 20, held: false });
                }
                thread::sleep(Duration::from_millis(15));
                t = t.wrapping_add(15);
            }
            if unit % 2 == 1 {
                // The bounce made the key orange; the worker presses it again
                // on its own and it bounces again: red.
                thread::sleep(Duration::from_millis(2500));
                let k = &l.keys[bad];
                t = t.wrapping_add(2500);
                send(DevEvent::Key { row: k.row, col: k.col, down: true, t, held: false });
                send(DevEvent::Key { row: k.row, col: k.col, down: false, t: t + 60, held: false });
                send(DevEvent::Key { row: k.row, col: k.col, down: true, t: t + 68, held: false });
                send(DevEvent::Key { row: k.row, col: k.col, down: false, t: t + 90, held: false });
            }
            thread::sleep(Duration::from_millis(4000));
            send(DevEvent::Disconnected);
            unit += 1;
        }
    });
}
