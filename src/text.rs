//! On-screen language. The factory line uses Simplified Chinese; English is
//! one click away (top right) for TypeMax staff. Key labels on the keyboard
//! picture stay as printed on the keycaps. The CSV log stays in English, so
//! TypeMax can read it.
//!
//! Chinese needs a CJK font, which egui does not ship. Every Windows has
//! Microsoft YaHei, so it is loaded from the system at start; without one
//! the program falls back to English instead of showing empty boxes.

use eframe::egui;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    /// The Chinese or the English text.
    pub fn t<'a>(self, zh: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Zh => zh,
            Lang::En => en,
        }
    }

    /// How a log result (PASS / FAIL / INCOMPLETE) is shown on screen.
    pub fn result(self, r: &str) -> String {
        match (self, r) {
            (Lang::Zh, "PASS") => "合格  PASS".into(),
            (Lang::Zh, "FAIL") => "不合格  FAIL".into(),
            (Lang::Zh, "INCOMPLETE") => "未测完  INCOMPLETE".into(),
            _ => r.into(),
        }
    }
}

const CJK_FONTS: &[&str] = &[
    // Windows (all language editions)
    r"C:\Windows\Fonts\msyh.ttc",
    r"C:\Windows\Fonts\msyh.ttf",
    r"C:\Windows\Fonts\simhei.ttf",
    r"C:\Windows\Fonts\simsun.ttc",
    // macOS and Linux, for development
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/STHeiti Medium.ttc",
    "/Library/Fonts/Arial Unicode.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
];

/// Makes a system Chinese font the main font (its Latin letters and digits
/// too, so numbers inside Chinese sentences sit on the same line), with
/// egui's own fonts as fallback. Returns whether one was found.
pub fn install_cjk_font(ctx: &egui::Context) -> bool {
    let Some(bytes) = CJK_FONTS.iter().find_map(|p| std::fs::read(p).ok()) else {
        return false;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("cjk".into(), Arc::new(egui::FontData::from_owned(bytes)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().insert(0, "cjk".into());
    }
    ctx.set_fonts(fonts);
    true
}

/// Starting language: `--lang en` / `--lang zh`, else Chinese when a Chinese
/// font is available.
pub fn initial(have_cjk: bool) -> Lang {
    let args: Vec<String> = std::env::args().collect();
    let asked = args.windows(2).find(|w| w[0] == "--lang").map(|w| w[1].clone());
    match asked.as_deref() {
        Some("en") => Lang::En,
        Some("zh") if have_cjk => Lang::Zh,
        _ if have_cjk => Lang::Zh,
        _ => Lang::En,
    }
}
