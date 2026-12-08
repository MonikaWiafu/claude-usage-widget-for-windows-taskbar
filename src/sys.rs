//! This PC's CPU and memory use, for the optional CPU / RAM rings.

use std::cell::Cell;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;

thread_local! {
    /// The last (idle, total) CPU time, to measure the next interval against.
    static PREV: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// CPU busy share since the last call, 0 to 100 (None on the first call).
pub fn cpu() -> Option<f64> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // Kernel time includes idle time.
    let now = (ticks(idle), ticks(kernel) + ticks(user));
    let prev = PREV.replace(Some(now))?;
    busy_percent(prev, now)
}

fn busy_percent(prev: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let idle = now.0.checked_sub(prev.0)?;
    let total = now.1.checked_sub(prev.1)?;
    if total == 0 {
        return None;
    }
    Some((100.0 * (total.saturating_sub(idle)) as f64 / total as f64).clamp(0.0, 100.0))
}

/// Memory in use, 0 to 100, and (used, total) bytes.
pub fn ram() -> Option<(f64, u64, u64)> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..unsafe { std::mem::zeroed() } };
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPhys == 0 {
        return None;
    }
    let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
    Some((100.0 * used as f64 / m.ullTotalPhys as f64, used, m.ullTotalPhys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy() {
        assert_eq!(busy_percent((0, 0), (75, 100)), Some(25.0));
        assert_eq!(busy_percent((10, 10), (10, 10)), None);
        assert_eq!(busy_percent((10, 10), (5, 20)), None);
    }
}
