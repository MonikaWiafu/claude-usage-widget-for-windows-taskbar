//! Windows 10 taskbar support.
//!
//! Windows 11 centers its app buttons, so the space next to the tray is free.
//! The classic Windows 10 taskbar instead stretches its app-button band
//! (`MSTaskSwWClass` inside `ReBarWindow32`) all the way to the tray, so the
//! widget would sit on top of your open apps. Here we shrink that band just
//! enough to leave room for the widget, put it back after Explorer re-lays it
//! out (the layout timer calls `make_room` every second), and give the space
//! back when the widget exits.
//!
//! Drawing differs too. Windows 11 composites a per-pixel-alpha layered child
//! window (`UpdateLayeredWindow`) over its taskbar fine, but Windows 10's
//! taskbar shows it as a black or empty box. So on Windows 10 the widget is a
//! color-keyed layered window (like other taskbar tools use there): the frame
//! is blended onto the taskbar's color, fully transparent pixels get the key
//! color, and the result is painted in `WM_PAINT`.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint, InvalidateRect,
    ScreenToClient, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, PAINTSTRUCT,
    SRCCOPY,
};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows_sys::Win32::Foundation::{BOOL, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetParent, GetWindowThreadProcessId, IsWindowVisible,
    FindWindowExW, GetWindowRect, IsWindow, SetLayeredWindowAttributes, SetWindowPos, LWA_COLORKEY, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_NOZORDER,
};
use crate::render::Frame;

/// Smallest app-button band we'll leave behind, so a huge widget can't make
/// the app buttons vanish completely.
const MIN_BAND_PX: i32 = 48;

#[derive(Clone, Copy)]
struct Saved {
    /// The app-button band we resized.
    band: HWND,
    /// Its rect before we touched it, in its parent's (the rebar's) client coordinates.
    original: RECT,
    /// The rect it had right after our last resize, in screen coordinates.
    applied: RECT,
    /// (vertical taskbar, widget at the start of the button area)
    mode: (bool, bool),
}

thread_local! {
    static SAVED: Cell<Option<Saved>> = const { Cell::new(None) };
    static IS_WIN10: Cell<Option<bool>> = const { Cell::new(None) };
    /// The last frame, made opaque, waiting for `WM_PAINT`: (bitmap, width, height).
    static FRAME: Cell<Option<(HBITMAP, i32, i32)>> = const { Cell::new(None) };
}

/// True on Windows 10 (any build before Windows 11's 22000).
pub fn is_win10() -> bool {
    IS_WIN10.with(|c| {
        if let Some(v) = c.get() {
            return v;
        }
        let v = build_number().is_some_and(|b| b < 22000);
        c.set(Some(v));
        v
    })
}

pub fn build_number() -> Option<u32> {
    let mut buf = [0u16; 32];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut size,
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n]).trim().parse().ok()
}

/// The rebar that holds the app buttons, and the app-button band inside it.
unsafe fn task_area(taskbar: HWND) -> Option<(HWND, HWND)> {
    let rebar = FindWindowExW(taskbar, null_mut(), w!("ReBarWindow32"), null());
    if rebar.is_null() {
        return None;
    }
    let band = FindWindowExW(rebar, null_mut(), w!("MSTaskSwWClass"), null());
    (!band.is_null()).then_some((rebar, band))
}

unsafe fn rect_of(hwnd: HWND) -> RECT {
    let mut r = std::mem::zeroed::<RECT>();
    GetWindowRect(hwnd, &mut r);
    r
}

fn same(a: &RECT, b: &RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// Converts a screen rect to `parent`'s client coordinates.
unsafe fn to_client(parent: HWND, r: RECT) -> RECT {
    let mut a = POINT { x: r.left, y: r.top };
    let mut b = POINT { x: r.right, y: r.bottom };
    ScreenToClient(parent, &mut a);
    ScreenToClient(parent, &mut b);
    RECT { left: a.x, top: a.y, right: b.x, bottom: b.y }
}

unsafe fn place(band: HWND, r: RECT) {
    SetWindowPos(
        band, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top,
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
    );
}

/// Where the app-button area starts, measured from the taskbar's top-left
/// along its length. On Windows 10 the Start, Search and Task View buttons
/// come before it, so the "left side" option places the widget here instead
/// of on top of the Start button.
pub unsafe fn start_offset(taskbar: HWND, vertical: bool) -> Option<i32> {
    let (rebar, _) = task_area(taskbar)?;
    let tb = rect_of(taskbar);
    let rb = rect_of(rebar);
    Some(if vertical { rb.top - tb.top } else { rb.left - tb.left })
}

/// Keeps the app buttons clear of the widget, which spans `lo..hi` along the
/// taskbar (measured from the taskbar's top-left). `at_start`: the widget sits
/// at the start of the button area rather than next to the tray.
pub unsafe fn make_room(taskbar: HWND, vertical: bool, at_start: bool, lo: i32, hi: i32, gap: i32) {
    let Some((rebar, band)) = task_area(taskbar) else { return };
    let mode = (vertical, at_start);
    // A new taskbar (Explorer restarted) or a different placement: undo the
    // old change before making a new one.
    if let Some(s) = SAVED.get() {
        if s.band != band || s.mode != mode {
            restore();
        }
    }

    let tb = rect_of(taskbar);
    let rb = rect_of(rebar);
    let cur = rect_of(band);
    let along = |r: &RECT| if vertical { (r.top, r.bottom) } else { (r.left, r.right) };
    let origin = if vertical { tb.top } else { tb.left };
    let (rb_lo, rb_hi) = along(&rb);
    let (cur_lo, cur_hi) = along(&cur);

    // Is the band still the way we left it? Then we may also hand space back
    // (the widget got narrower). Otherwise Explorer laid it out afresh.
    let saved = SAVED.get().filter(|s| same(&s.applied, &cur));

    let (mut want_lo, mut want_hi) = (cur_lo, cur_hi);
    if at_start {
        let target = (origin + hi + gap).min(rb_hi);
        if cur_lo < target || saved.is_some() {
            want_lo = target;
        }
    } else {
        let target = (origin + lo - gap).max(rb_lo);
        if cur_hi > target || saved.is_some() {
            want_hi = target;
        }
    }

    if (want_lo, want_hi) == (cur_lo, cur_hi) {
        if saved.is_none() {
            // Explorer's own layout already leaves room: nothing to undo later.
            SAVED.set(None);
        }
        return;
    }
    if want_hi - want_lo < MIN_BAND_PX {
        return;
    }

    let mut new = cur;
    if vertical {
        new.top = want_lo;
        new.bottom = want_hi;
    } else {
        new.left = want_lo;
        new.right = want_hi;
    }
    let original = match saved {
        Some(s) => s.original,
        None => to_client(rebar, cur),
    };
    place(band, to_client(rebar, new));
    SAVED.set(Some(Saved { band, original, applied: rect_of(band), mode }));
}

/// Gives the app buttons their space back (on exit or when the placement changes).
pub unsafe fn restore() {
    let Some(s) = SAVED.take() else { return };
    // Only if it's still the way we left it; otherwise Explorer has already
    // laid it out again and knows better.
    if IsWindow(s.band) != 0 && same(&rect_of(s.band), &s.applied) {
        place(s.band, s.original);
    }
}

// ---------- other apps in the taskbar ----------

/// A window another app put inside the taskbar (CPU/RAM meters, network
/// speed, toolbars and the like).
pub struct Other {
    /// Its span along the taskbar, measured from the taskbar's top-left.
    pub lo: i32,
    pub hi: i32,
    pub class: String,
}

struct Search {
    explorer: u32,
    me: u32,
    /// Windows 10's band holder: toolbars there (deskbands, which run inside
    /// Explorer) count as other apps too, except the app buttons themselves.
    rebar: HWND,
    taskbar: RECT,
    vertical: bool,
    found: Vec<Other>,
}

unsafe extern "system" fn visit(hwnd: HWND, lp: LPARAM) -> BOOL {
    let s = &mut *(lp as *mut Search);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || pid == s.me || IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut buf = [0u16; 128];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    if pid == s.explorer && (s.rebar.is_null() || GetParent(hwnd) != s.rebar || class == "MSTaskSwWClass") {
        return 1;
    }
    let r = rect_of(hwnd);
    let tb = s.taskbar;
    let (lo, hi, len) = if s.vertical {
        (r.top - tb.top, r.bottom - tb.top, tb.bottom - tb.top)
    } else {
        (r.left - tb.left, r.right - tb.left, tb.right - tb.left)
    };
    // Skip empty windows and anything as big as half the taskbar (an overlay,
    // not a meter).
    if hi <= lo || hi - lo >= len / 2 || hi <= 0 || lo >= len {
        return 1;
    }
    s.found.push(Other { lo, hi, class });
    1
}

/// Windows from other apps (not Explorer, not us) inside the taskbar, plus
/// toolbars added to Windows 10's taskbar.
pub unsafe fn others(taskbar: HWND, vertical: bool) -> Vec<Other> {
    let mut explorer = 0u32;
    GetWindowThreadProcessId(taskbar, &mut explorer);
    let rebar = FindWindowExW(taskbar, null_mut(), w!("ReBarWindow32"), null());
    let mut s = Search { explorer, me: std::process::id(), rebar, taskbar: rect_of(taskbar), vertical, found: Vec::new() };
    EnumChildWindows(taskbar, Some(visit), &mut s as *mut Search as LPARAM);
    s.found
}

/// Where the widget may end (tray side) or start (left side), so it sits next
/// to other apps' taskbar windows instead of on top of them. `edge` is the
/// tray's start (tray side) or the button area's start (left side); `len` is
/// the taskbar's length.
pub fn clear_of(others: &[Other], at_start: bool, edge: i32, len: i32) -> i32 {
    let mid = len / 2;
    if at_start {
        others.iter().filter(|o| o.hi <= mid && o.hi > edge).map(|o| o.hi).fold(edge, i32::max)
    } else {
        others.iter().filter(|o| o.lo >= mid && o.lo < edge).map(|o| o.lo).fold(edge, i32::min)
    }
}

// ---------- drawing ----------

/// The transparent color (magenta, B G R order). Nothing the widget draws is
/// exactly this; a blended pixel that lands on it is nudged off.
const KEY: [u8; 3] = [0xFF, 0x00, 0xFF];
/// Pixels at most this opaque become fully transparent. The renderer gives
/// its empty background alpha 1 (to keep it clickable on Windows 11), which
/// would otherwise turn into a solid box here.
const CLEAR_ALPHA: u8 = 2;

/// Makes a freshly created widget window color-keyed.
pub unsafe fn setup_widget(widget: HWND) -> bool {
    let key = KEY[2] as u32 | (KEY[1] as u32) << 8 | (KEY[0] as u32) << 16;
    SetLayeredWindowAttributes(widget, key, 0, LWA_COLORKEY) != 0
}

fn read_dword(key: *const u16, name: *const u16) -> Option<u32> {
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as *mut _, &mut size)
    };
    (r == ERROR_SUCCESS).then_some(v)
}

/// The Windows 10 taskbar's color (B G R), to blend soft edges against:
/// the accent color when "Show accent color on Start, taskbar and action
/// center" is on, otherwise dark or light gray.
pub fn taskbar_color(dark: bool) -> [u8; 3] {
    let accent_on = read_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("ColorPrevalence"),
    ) == Some(1);
    if accent_on {
        // 0xAABBGGRR. The taskbar shows a darker shade of it.
        if let Some(c) = read_dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")) {
            let d = |v: u32| ((v & 0xFF) * 3 / 4) as u8;
            return [d(c >> 16), d(c >> 8), d(c)];
        }
    }
    if dark { [0x1C, 0x1C, 0x1C] } else { [0xEE, 0xEE, 0xEE] }
}

/// Converts a premultiplied BGRA frame to opaque BGR pixels on `bg`, with
/// (nearly) transparent pixels set to the key color.
pub fn flatten(f: &Frame, bg: [u8; 3]) -> Vec<[u8; 4]> {
    f.px.iter()
        .map(|p| {
            let a = p[3];
            if a <= CLEAR_ALPHA {
                return [KEY[0], KEY[1], KEY[2], 0];
            }
            let k = 255 - a as u32;
            let ch = |i: usize| (p[i] as u32 + (bg[i] as u32 * k + 127) / 255).min(255) as u8;
            let mut out = [ch(0), ch(1), ch(2), 0];
            if out[..3] == KEY {
                out[1] = 1;
            }
            out
        })
        .collect()
}

/// Stores the frame for `WM_PAINT` and asks for a repaint. Returns false if
/// the bitmap couldn't be made.
pub unsafe fn present(widget: HWND, f: &Frame, bg: [u8; 3]) -> bool {
    let px = flatten(f, bg);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: f.w,
            biHeight: -f.h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        },
        ..std::mem::zeroed()
    };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bmp.is_null() || bits.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut [u8; 4], px.len());
    if let Some((old, _, _)) = FRAME.replace(Some((bmp, f.w, f.h))) {
        DeleteObject(old);
    }
    InvalidateRect(widget, null(), 0);
    true
}

/// `WM_PAINT` for the widget on Windows 10.
pub unsafe fn paint(widget: HWND) {
    let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
    let dc = BeginPaint(widget, &mut ps);
    if let Some((bmp, w, h)) = FRAME.get() {
        let mem = CreateCompatibleDC(dc);
        let old = SelectObject(mem, bmp);
        BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteDC(mem);
    }
    EndPaint(widget, &ps);
}

/// Frees the stored frame (the widget window is gone).
pub unsafe fn drop_frame() {
    if let Some((bmp, _, _)) = FRAME.take() {
        DeleteObject(bmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_of_other_apps() {
        let o = |lo, hi| Other { lo, hi, class: String::new() };
        // Taskbar 1000 long, tray starts at 900, a meter at 780..890.
        let others = [o(780, 890), o(100, 160)];
        assert_eq!(clear_of(&others, false, 900, 1000), 780);
        // Left side after Start/Search at 200; the window at 100..160 is before it.
        assert_eq!(clear_of(&others, true, 200, 1000), 200);
        assert_eq!(clear_of(&[o(210, 300)], true, 200, 1000), 300);
        assert_eq!(clear_of(&[], false, 900, 1000), 900);
    }

    #[test]
    fn flatten_keys_clear_pixels_and_blends_the_rest() {
        let f = Frame { w: 4, h: 1, px: vec![[0, 0, 0, 0], [0, 0, 0, 1], [255, 255, 255, 255], [64, 64, 64, 128]] };
        let out = flatten(&f, [100, 100, 100]);
        assert_eq!(out[0][..3], KEY);
        assert_eq!(out[1][..3], KEY);
        assert_eq!(out[2][..3], [255, 255, 255]);
        // 64 + 100 * 127 / 255 = 64 + 50
        assert_eq!(out[3][..3], [114, 114, 114]);
    }

    #[test]
    fn flatten_never_produces_the_key_by_accident() {
        let f = Frame { w: 1, h: 1, px: vec![[KEY[0], KEY[1], KEY[2], 255]] };
        assert_ne!(flatten(&f, [0, 0, 0])[0][..3], KEY);
    }
}
