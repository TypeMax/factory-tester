//! Keyboard layouts, read from the same keyboard definitions the TypeMax
//! Power app uses (identical to qmk_firmware's keyboard.json). Each key has
//! its matrix position, its place on the drawing (in key units) and a label.

use serde::Deserialize;

pub const VENDOR_ID: u16 = 0xF35B;
pub const PID_QWERTYMAX: u16 = 0xFAC0;
pub const PID_QWERTZMAX: u16 = 0xFAC1;

#[derive(Clone, Debug)]
pub struct Key {
    pub row: u8,
    pub col: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub product: &'static str,
    pub keys: Vec<Key>,
    pub width: f32,
    pub height: f32,
}

#[derive(Deserialize)]
struct Def {
    layouts: std::collections::HashMap<String, DefLayout>,
}
#[derive(Deserialize)]
struct DefLayout {
    layout: Vec<DefKey>,
}
#[derive(Deserialize)]
struct DefKey {
    matrix: [u8; 2],
    x: f32,
    y: f32,
    #[serde(default = "one")]
    w: f32,
    #[serde(default = "one")]
    h: f32,
    #[serde(default)]
    label: String,
}
fn one() -> f32 {
    1.0
}

const QWERTYMAX_JSON: &str = include_str!("../../config-app/src/keyboards/qwertymax/keyboard.json");
const QWERTZMAX_JSON: &str = include_str!("../../config-app/src/keyboards/qwertymax/keyboard-qwertz.json");

fn parse(product: &'static str, json: &str) -> Layout {
    let def: Def = serde_json::from_str(json).expect("embedded keyboard definition is valid");
    let keys: Vec<Key> = def.layouts["LAYOUT"]
        .layout
        .iter()
        .map(|k| Key { row: k.matrix[0], col: k.matrix[1], x: k.x, y: k.y, w: k.w, h: k.h, label: k.label.replace("\\\\", "\\") })
        .collect();
    let width = keys.iter().map(|k| k.x + k.w).fold(0.0, f32::max);
    let height = keys.iter().map(|k| k.y + k.h).fold(0.0, f32::max);
    Layout { product, keys, width, height }
}

pub fn is_typemax(vendor_id: u16, product_id: u16) -> bool {
    vendor_id == VENDOR_ID && (product_id == PID_QWERTYMAX || product_id == PID_QWERTZMAX)
}

/// Layout for a USB product id (QwertzMax has its own caps).
pub fn for_product(pid: u16) -> Layout {
    if pid == PID_QWERTZMAX {
        parse("QwertzMax K1", QWERTZMAX_JSON)
    } else {
        parse("QwertyMax K1", QWERTYMAX_JSON)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_layouts_have_163_unique_matrix_positions() {
        for pid in [PID_QWERTYMAX, PID_QWERTZMAX] {
            let l = for_product(pid);
            assert_eq!(l.keys.len(), 163, "{}", l.product);
            let mut pos: Vec<_> = l.keys.iter().map(|k| (k.row, k.col)).collect();
            pos.sort();
            pos.dedup();
            assert_eq!(pos.len(), 163, "{} has duplicate matrix positions", l.product);
            assert!(l.keys.iter().all(|k| k.row < 9 && k.col < 24));
            assert!(l.keys.iter().all(|k| !k.label.contains("\\\\")), "doubled backslash label");
        }
    }
}
