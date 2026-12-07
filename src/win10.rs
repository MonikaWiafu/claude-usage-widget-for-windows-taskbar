//! Windows 10 taskbar support.
//!
//! Windows 11 centers its app buttons, so the space next to the tray is free.
//! The classic Windows 10 taskbar instead stretches its app-button band
//! (`MSTaskSwWClass` inside `ReBarWindow32`) all the way to the tray, so the
//! widget would sit on top of your open apps. Here we shrink that band just
//! enough to leave room for the widget, put it back after Explorer re-lays it
//! out (the layout timer calls `make_room` every second), and give the space
//! back when the widget exits.

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::core::w;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowRect, IsWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
};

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
