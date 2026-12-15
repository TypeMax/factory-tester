//! One CSV file per day in Documents\TypeMax test logs, one line per
//! keyboard, written when the keyboard is unplugged. Documents (not next to
//! the program) so it works when installed, and is easy to find.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

pub struct Entry<'a> {
    pub product: &'a str,
    pub firmware: &'a str,
    pub serial: &'a str,
    pub result: &'a str,
    pub seconds: u64,
    pub problems: &'a [String],
}

pub fn dir() -> PathBuf {
    let base = dirs::document_dir()
        .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("TypeMax test logs")
}

fn today_file() -> PathBuf {
    dir().join(format!("{}.csv", chrono::Local::now().format("%Y-%m-%d")))
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn write(e: &Entry) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir())?;
    let path = today_file();
    let new = !path.exists();
    let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
    if new {
        writeln!(f, "time,product,firmware,serial,result,seconds,problems")?;
    }
    writeln!(
        f,
        "{},{},{},{},{},{},{}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        csv(e.product),
        csv(e.firmware),
        csv(e.serial),
        e.result,
        e.seconds,
        csv(&e.problems.join("; "))
    )?;
    Ok(path)
}

/// (passed, failed) so far today, for the counters on screen.
pub fn today_counts() -> (u32, u32) {
    let Ok(text) = fs::read_to_string(today_file()) else { return (0, 0) };
    let mut pass = 0;
    let mut fail = 0;
    for line in text.lines().skip(1) {
        match line.split(',').nth(4) {
            Some("PASS") => pass += 1,
            Some(_) => fail += 1,
            None => {}
        }
    }
    (pass, fail)
}
