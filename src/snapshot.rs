//! Pixel-exact snapshots of the widget, for checking how it looks without a
//! real taskbar (e.g. in a Linux cloud session under Wine).
//!
//! Run with `cargo test snapshots -- --ignored`. Each variant is rendered with
//! fixed numbers, laid onto Windows 11 light and dark taskbar colors, and saved
//! as `target/snapshots/<name>-<theme>.png`.

use crate::render::{self, Model, Row};
use crate::{DEFAULT_ICON_SIZE, DEFAULT_PER_COL, DEFAULT_RING_MARGIN};

/// Windows 11 taskbar background colors.
const DARK_BAR: [u8; 3] = [0x20, 0x20, 0x20];
const LIGHT_BAR: [u8; 3] = [0xF3, 0xF3, 0xF3];
/// Windows 11 taskbar height at 100% scaling.
const BAR_H: i32 = 48;
/// Bar shown on each side of the widget.
const PAD: i32 = 16;

fn row(five: f64, week: f64, fable: Option<f64>) -> Row {
    Row { five: Some(five), week: Some(week), fable, roll: None, stale: false }
}

fn base(rows: Vec<Row>) -> Model {
    Model {
        rows,
        hover: false,
        dark: true,
        show_left: false,
        font_size: render::DEFAULT_FONT_SIZE,
        icon_size: DEFAULT_ICON_SIZE,
        hide_icon: false,
        pixel_icon: false,
        rings: false,
        ring_text: false,
        ring_color_only: false,
        ring_space: false,
        ring_margin: DEFAULT_RING_MARGIN,
        hide_labels: false,
        hide_percent: false,
        hide_five: false,
        hide_week: false,
        hide_fable: false,
        rows_per_col: DEFAULT_PER_COL as usize,
    }
}

/// (file name, model, scale, vertical bar width).
fn variants() -> Vec<(&'static str, Model, f32, Option<i32>)> {
    // 42% normal, 81% warning, 96% critical.
    let one = || vec![row(42.0, 81.0, Some(96.0))];
    let two = || vec![row(42.0, 81.0, Some(96.0)), row(7.0, 55.0, None)];
    let with = |rows: Vec<Row>, f: fn(&mut Model)| {
        let mut m = base(rows);
        f(&mut m);
        m
    };
    vec![
        ("default", base(one()), 1.0, None),
        ("default-150", base(one()), 1.5, None),
        ("hover", with(one(), |m| m.hover = true), 1.0, None),
        ("no-fable", base(vec![row(42.0, 81.0, None)]), 1.0, None),
        ("remaining", with(one(), |m| m.show_left = true), 1.0, None),
        ("compact", with(one(), |m| { m.hide_labels = true; m.hide_percent = true; m.hide_icon = true }), 1.0, None),
        ("pixel-icon", with(one(), |m| m.pixel_icon = true), 1.0, None),
        ("rings", with(one(), |m| m.rings = true), 1.0, None),
        ("rings-inside", with(one(), |m| { m.rings = true; m.ring_text = true }), 1.0, None),
        ("rings-color-only", with(one(), |m| { m.rings = true; m.ring_color_only = true }), 1.0, None),
        ("two-accounts", base(two()), 1.0, None),
        ("two-accounts-rings", with(two(), |m| { m.rings = true; m.ring_text = true }), 1.0, None),
        ("vertical", base(one()), 1.0, Some(62)),
    ]
}

#[test]
#[ignore = "writes PNGs; run with `cargo test snapshots -- --ignored`"]
fn snapshots() {
    let dir = std::path::Path::new("target").join("snapshots");
    std::fs::create_dir_all(&dir).unwrap();
    let mut written = 0;
    for (name, mut model, scale, vert) in variants() {
        for (theme, dark, bar) in [("dark", true, DARK_BAR), ("light", false, LIGHT_BAR)] {
            model.dark = dark;
            let h = (BAR_H as f32 * scale).round() as i32;
            let frame = render::render(&model, h, scale, vert);
            assert!(frame.w > 0 && frame.h > 0, "{name}: empty frame");
            let png = compose(&frame, bar, vert.is_some());
            std::fs::write(dir.join(format!("{name}-{theme}.png")), png).unwrap();
            written += 1;
        }
    }
    println!("wrote {written} snapshots to {}", dir.display());
}

/// Lays the premultiplied frame onto a strip of taskbar and encodes it as PNG.
fn compose(f: &render::Frame, bar: [u8; 3], vertical: bool) -> Vec<u8> {
    let (px, py) = if vertical { (0, PAD) } else { (PAD, 0) };
    let (w, h) = (f.w + 2 * px, f.h + 2 * py);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x - px, y - py);
            let [b, g, r, a] = if fx >= 0 && fy >= 0 && fx < f.w && fy < f.h {
                f.px[(fy * f.w + fx) as usize]
            } else {
                [0; 4]
            };
            let over = |src: u8, dst: u8| src.saturating_add(((dst as u32 * (255 - a as u32) + 127) / 255) as u8);
            rgb.extend_from_slice(&[over(r, bar[0]), over(g, bar[1]), over(b, bar[2])]);
        }
    }
    png(w as u32, h as u32, &rgb)
}

/// Minimal RGB PNG encoder (uncompressed deflate), to stay dependency-free.
fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgb.len() + h as usize);
    for line in rgb.chunks(w as usize * 3) {
        raw.push(0); // filter: none
        raw.extend_from_slice(line);
    }
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(b) = blocks.next() {
        z.push(blocks.peek().is_none() as u8);
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &byte in &raw {
        s1 = (s1 + byte as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &ihdr[..]), (b"IDAT", &z[..]), (b"IEND", &[][..])] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}
