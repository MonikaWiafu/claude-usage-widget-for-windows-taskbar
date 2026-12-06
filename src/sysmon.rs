//! The PC monitor: CPU and memory use, network speed, and the apps using the
//! most of them. Everything comes from counters Windows keeps anyway, so a
//! sample costs a few system calls.
//!
//! - CPU: Task Manager's own figure ("% Processor Utility", which counts
//!   turbo boost), or the processors' busy time where that counter is missing.
//! - Memory: in use = total - available, as Task Manager counts it.
//! - Network: bytes in and out of the physical adapters (Wi-Fi, Ethernet,
//!   cellular), summed. See `physical`.
//! - Apps: one snapshot of every process, grouped by program. Only taken
//!   while the tooltip is open.

use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::Instant;
use windows_sys::core::w;
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows_sys::Win32::Foundation::{FILETIME, STATUS_INFO_LENGTH_MISMATCH};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, GetSystemTimes, ALL_PROCESSOR_GROUPS};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;

#[derive(Clone, Default)]
pub struct Stats {
    /// CPU use in percent, 0 to 100. None until a second sample exists.
    pub cpu: Option<f64>,
    pub mem: Option<Memory>,
    /// None until a second sample exists.
    pub net: Option<Net>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Memory {
    /// Bytes.
    pub used: u64,
    pub total: u64,
}

impl Memory {
    pub fn percent(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        (self.used as f64 * 100.0 / self.total as f64).clamp(0.0, 100.0)
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Net {
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
    /// The connected adapters' names, e.g. "Wi-Fi". Empty when offline.
    pub connected: Vec<String>,
}

/// A program and everything its processes use.
#[derive(Clone, PartialEq, Debug)]
pub struct App {
    /// The exe's name without ".exe", e.g. "chrome".
    pub name: String,
    /// Percent of the whole CPU (all cores) since the previous snapshot.
    /// None on the first snapshot.
    pub cpu: Option<f64>,
    /// Private memory in bytes, like Task Manager's Memory column.
    pub mem: u64,
}

pub struct Monitor {
    /// Task Manager's CPU counter; None until opened, Err if it isn't there.
    utility: Option<Result<Pdh, ()>>,
    times: Option<CpuTimes>,
    /// When the adapters were last read, and their (received, sent) bytes by LUID.
    net: Option<(Instant, HashMap<u64, (u64, u64)>)>,
    /// When the processes were last read, and their CPU time by (id, start time).
    procs: Option<(Instant, HashMap<(usize, i64), u64>)>,
}

impl Monitor {
    pub fn new() -> Monitor {
        Monitor { utility: None, times: None, net: None, procs: None }
    }

    /// CPU, memory and network since the previous call.
    pub fn sample(&mut self) -> Stats {
        // Always keep the busy time too: it's the fallback, and costs nothing.
        let now = cpu_times();
        let by_time = self.times.zip(now).and_then(|(a, b)| busy_percent(a, b));
        self.times = now;
        let utility = match &self.utility {
            None => {
                // Opening takes the first reading; values start with the next.
                self.utility = Some(Pdh::open().ok_or(()));
                None
            }
            Some(Ok(pdh)) => pdh.read(),
            Some(Err(())) => None,
        };
        Stats {
            cpu: utility.or(by_time).map(|p| p.clamp(0.0, 100.0)),
            mem: memory(),
            net: self.network(),
        }
    }

    fn network(&mut self) -> Option<Net> {
        let Some(list) = adapters() else {
            self.net = None;
            return None;
        };
        let at = Instant::now();
        let counters: HashMap<u64, (u64, u64)> = list.iter().map(|a| (a.luid, (a.rx, a.tx))).collect();
        let prev = self.net.replace((at, counters));
        let (then, prev) = prev?;
        let (down, up) = rates(&prev, &list, at.duration_since(then).as_secs_f64());
        let connected = list.into_iter().filter(|a| a.up).map(|a| a.name).collect();
        Some(Net { down, up, connected })
    }

    /// What each program uses, CPU since the previous call. Empty if the
    /// processes can't be read.
    pub fn apps(&mut self) -> Vec<App> {
        let Some(procs) = processes() else {
            self.procs = None;
            return Vec::new();
        };
        let at = Instant::now();
        let cores = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1) as f64;
        let prev = self.procs.take();
        let apps = group(
            &procs,
            prev.as_ref().map(|(then, times)| (times, at.duration_since(*then).as_nanos() as f64 / 100.0 * cores)),
        );
        self.procs = Some((at, procs.iter().map(|p| ((p.pid, p.started), p.cpu_time)).collect()));
        apps
    }

    /// Forget the process snapshot, so the next `apps` starts afresh.
    pub fn forget_apps(&mut self) {
        self.procs = None;
    }
}

// ---------- CPU ----------

#[derive(Clone, Copy)]
struct CpuTimes {
    /// 100 ns units, summed over all processors.
    idle: u64,
    total: u64,
}

fn cpu_times() -> Option<CpuTimes> {
    let v = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    unsafe {
        let (mut idle, mut kernel, mut user) = std::mem::zeroed::<(FILETIME, FILETIME, FILETIME)>();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
            return None;
        }
        // Kernel time includes the idle time.
        Some(CpuTimes { idle: v(idle), total: v(kernel) + v(user) })
    }
}

fn busy_percent(a: CpuTimes, b: CpuTimes) -> Option<f64> {
    let total = b.total.checked_sub(a.total).filter(|&t| t > 0)?;
    let idle = b.idle.checked_sub(a.idle)?.min(total);
    Some((total - idle) as f64 * 100.0 / total as f64)
}

/// A performance counter, read through PDH.
struct Pdh {
    query: isize,
    counter: isize,
}

impl Pdh {
    /// Task Manager's CPU figure (Windows 8 and later).
    fn open() -> Option<Pdh> {
        Pdh::open_path(w!("\\Processor Information(_Total)\\% Processor Utility"))
    }

    fn open_path(path: *const u16) -> Option<Pdh> {
        unsafe {
            let mut query = 0;
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut pdh = Pdh { query, counter: 0 }; // dropping it closes the query
            if PdhAddEnglishCounterW(query, path, 0, &mut pdh.counter) != 0 || PdhCollectQueryData(query) != 0 {
                return None;
            }
            Some(pdh)
        }
    }

    /// The counter's value since the previous reading.
    fn read(&self) -> Option<f64> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let mut v = std::mem::zeroed::<PDH_FMT_COUNTERVALUE>();
            if PdhGetFormattedCounterValue(self.counter, PDH_FMT_DOUBLE, null_mut(), &mut v) != 0 {
                return None;
            }
            // PDH_CSTATUS_VALID_DATA or PDH_CSTATUS_NEW_DATA.
            let x = v.Anonymous.doubleValue;
            (v.CStatus <= 1 && x.is_finite()).then_some(x)
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

// ---------- memory ----------

fn memory() -> Option<Memory> {
    unsafe {
        let mut m = std::mem::zeroed::<MEMORYSTATUSEX>();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 || m.ullTotalPhys == 0 {
            return None;
        }
        Some(Memory { used: m.ullTotalPhys.saturating_sub(m.ullAvailPhys), total: m.ullTotalPhys })
    }
}

// ---------- network ----------

struct Adapter {
    luid: u64,
    /// e.g. "Wi-Fi" or "Ethernet 2".
    name: String,
    /// Bytes received and sent since the adapter started.
    rx: u64,
    tx: u64,
    /// Connected.
    up: bool,
}

// MIB_IF_ROW2.InterfaceAndOperStatusFlags bits.
const HARDWARE_INTERFACE: u8 = 1 << 0;
const FILTER_INTERFACE: u8 = 1 << 1;
const CONNECTOR_PRESENT: u8 = 1 << 2;

/// Whether an adapter's traffic counts, in two passes: `strict` wants a
/// physical adapter (Wi-Fi, Ethernet, cellular). That leaves out loopback,
/// the filter drivers layered on each adapter (they repeat its counters), and
/// virtual adapters (VPN, Hyper-V, WSL, VMs), whose traffic also crosses a
/// physical adapter and would count twice. If no adapter is physical by that
/// test, any hardware adapter that isn't a filter will do.
fn counts(flags: u8, if_type: u32, strict: bool) -> bool {
    let needed = if strict { HARDWARE_INTERFACE | CONNECTOR_PRESENT } else { HARDWARE_INTERFACE };
    flags & needed == needed && flags & FILTER_INTERFACE == 0 && if_type != IF_TYPE_SOFTWARE_LOOPBACK
}

fn adapters() -> Option<Vec<Adapter>> {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let rows: &[MIB_IF_ROW2] = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let pick = |strict: bool| -> Vec<Adapter> {
            rows.iter()
                .filter(|r| counts(r.InterfaceAndOperStatusFlags._bitfield, r.Type, strict))
                .map(|r| {
                    let n = r.Alias.iter().position(|&c| c == 0).unwrap_or(r.Alias.len());
                    Adapter {
                        luid: r.InterfaceLuid.Value,
                        name: String::from_utf16_lossy(&r.Alias[..n]),
                        rx: r.InOctets,
                        tx: r.OutOctets,
                        up: r.OperStatus == IfOperStatusUp,
                    }
                })
                .collect()
        };
        let mut list = pick(true);
        if list.is_empty() {
            list = pick(false);
        }
        FreeMibTable(table as *const _);
        Some(list)
    }
}

/// Bytes per second (down, up) between two readings `secs` apart. An adapter
/// that is new, or whose counters went backwards (it restarted), counts as idle.
fn rates(prev: &HashMap<u64, (u64, u64)>, now: &[Adapter], secs: f64) -> (f64, f64) {
    if !(secs > 0.0) {
        return (0.0, 0.0);
    }
    let (mut down, mut up) = (0u64, 0u64);
    for a in now {
        if let Some(&(rx, tx)) = prev.get(&a.luid) {
            down += a.rx.checked_sub(rx).unwrap_or(0);
            up += a.tx.checked_sub(tx).unwrap_or(0);
        }
    }
    (down as f64 / secs, up as f64 / secs)
}

// ---------- apps ----------

struct Proc {
    pid: usize,
    /// Start time; with the id, tells a process from a later one that reused its id.
    started: i64,
    name: String,
    /// User + kernel time, 100 ns units.
    cpu_time: u64,
    /// Private working set, bytes.
    mem: u64,
}

/// Every process, in one call (cheaper than opening each one, and it sees
/// the protected ones too).
fn processes() -> Option<Vec<Proc>> {
    let mut buf: Vec<u64> = vec![0; 128 * 1024]; // 1 MB, 8-byte aligned
    let mut len = 0u32;
    let mut ok = false;
    for _ in 0..5 {
        let size = (buf.len() * 8) as u32;
        let st = unsafe { NtQuerySystemInformation(SystemProcessInformation, buf.as_mut_ptr() as *mut _, size, &mut len) };
        if st == STATUS_INFO_LENGTH_MISMATCH {
            // Processes may start before the next try: ask for some extra.
            buf = vec![0; (len.max(size) as usize + 256 * 1024) / 8];
            continue;
        }
        ok = st >= 0;
        break;
    }
    if !ok {
        return None;
    }
    let end = (len as usize).min(buf.len() * 8);
    let base = buf.as_ptr() as *const u8;
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + std::mem::size_of::<SYSTEM_PROCESS_INFORMATION>() <= end {
        let p = unsafe { &*(base.add(off) as *const SYSTEM_PROCESS_INFORMATION) };
        // Reserved1 holds, in order: WorkingSetPrivateSize, HardFaultCount,
        // NumberOfThreadsHighWatermark, CycleTime, CreateTime, UserTime, KernelTime.
        let field = |at: usize| i64::from_le_bytes(p.Reserved1[at..at + 8].try_into().unwrap());
        let name = if p.ImageName.Buffer.is_null() {
            String::new()
        } else {
            let chars = unsafe { std::slice::from_raw_parts(p.ImageName.Buffer, p.ImageName.Length as usize / 2) };
            String::from_utf16_lossy(chars)
        };
        out.push(Proc {
            pid: p.UniqueProcessId as usize,
            started: field(24),
            name,
            cpu_time: (field(32).max(0) + field(40).max(0)) as u64,
            mem: field(0).max(0) as u64,
        });
        if p.NextEntryOffset == 0 {
            break;
        }
        off += p.NextEntryOffset as usize;
    }
    Some(out)
}

/// Groups processes by program. `prev`: the previous snapshot's CPU times, and
/// the CPU time all cores had between the two snapshots (100 ns units).
fn group(procs: &[Proc], prev: Option<(&HashMap<(usize, i64), u64>, f64)>) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for p in procs {
        // The idle process, and memory Windows compresses (not an app).
        if p.pid == 0 || p.name.is_empty() || p.name.eq_ignore_ascii_case("Memory Compression") {
            continue;
        }
        let name = match p.name.len().checked_sub(4) {
            Some(n) if p.name.is_char_boundary(n) && p.name[n..].eq_ignore_ascii_case(".exe") => &p.name[..n],
            _ => &p.name,
        };
        let cpu = prev.map(|(times, avail)| {
            let used = times.get(&(p.pid, p.started)).map_or(0, |&t| p.cpu_time.saturating_sub(t));
            if avail > 0.0 { used as f64 * 100.0 / avail } else { 0.0 }
        });
        let i = *index.entry(name.to_lowercase()).or_insert_with(|| {
            apps.push(App { name: name.to_string(), cpu: prev.map(|_| 0.0), mem: 0 });
            apps.len() - 1
        });
        let a = &mut apps[i];
        a.mem += p.mem;
        if let (Some(total), Some(c)) = (&mut a.cpu, cpu) {
            *total += c;
        }
    }
    for a in &mut apps {
        a.cpu = a.cpu.map(|c| c.clamp(0.0, 100.0));
    }
    apps
}

// ---------- text ----------

/// Network speed for the taskbar: "0.4 KB/s", "120 KB/s", "2.4 MB/s"; with
/// `bits`, as internet plans count it: "960 Kbps", "19.2 Mbps". `short`, for
/// narrow vertical taskbars: "120K", "2.4M", or "960Kb", "19.2Mb".
pub fn speed_text(bytes_per_sec: f64, bits: bool, short: bool) -> String {
    let v = if bytes_per_sec.is_finite() { bytes_per_sec.max(0.0) } else { 0.0 };
    let (sep, units) = speed_units(bits, short);
    if bits {
        scaled(v * 8.0 / 1000.0, 1000.0, sep, &units)
    } else {
        scaled(v / 1024.0, 1024.0, sep, &units)
    }
}

fn speed_units(bits: bool, short: bool) -> (&'static str, [&'static str; 4]) {
    match (bits, short) {
        (false, false) => (" ", ["KB/s", "MB/s", "GB/s", "TB/s"]),
        (true, false) => (" ", ["Kbps", "Mbps", "Gbps", "Tbps"]),
        (false, true) => ("", ["K", "M", "G", "T"]),
        (true, true) => ("", ["Kb", "Mb", "Gb", "Tb"]),
    }
}

/// The widest texts `speed_text` can give (Segoe UI's digits are all one
/// width), to keep room for them so the widget doesn't change size every second.
pub fn widest_speed_texts(bits: bool, short: bool) -> Vec<String> {
    let (sep, units) = speed_units(bits, short);
    units.iter().flat_map(|u| [format!("88.8{sep}{u}"), format!("888{sep}{u}")]).collect()
}

/// A size: "850 MB", "15.8 GB".
pub fn size_text(bytes: u64) -> String {
    scaled(bytes as f64 / 1024.0, 1024.0, " ", &["KB", "MB", "GB", "TB"])
}

/// Three digits at most: one decimal below 100, then the next unit up from 1000.
fn scaled(mut v: f64, base: f64, sep: &str, units: &[&str]) -> String {
    let mut i = 0;
    while v >= 999.5 && i + 1 < units.len() {
        v /= base;
        i += 1;
    }
    if v < 99.95 {
        format!("{v:.1}{sep}{}", units[i])
    } else {
        format!("{v:.0}{sep}{}", units[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds() {
        assert_eq!(speed_text(0.0, false, false), "0.0 KB/s");
        assert_eq!(speed_text(400.0, false, false), "0.4 KB/s");
        assert_eq!(speed_text(120.0 * 1024.0, false, false), "120 KB/s");
        assert_eq!(speed_text(99.94 * 1024.0, false, false), "99.9 KB/s");
        assert_eq!(speed_text(999.0 * 1024.0, false, false), "999 KB/s");
        // Never four digits: 1000 KB/s is already 1.0 MB/s.
        assert_eq!(speed_text(1000.0 * 1024.0, false, false), "1.0 MB/s");
        assert_eq!(speed_text(2.4 * 1024.0 * 1024.0, false, false), "2.4 MB/s");
        assert_eq!(speed_text(1.5 * 1024.0 * 1024.0 * 1024.0, false, false), "1.5 GB/s");
        assert_eq!(speed_text(5e12, false, false), "4.5 TB/s");
        assert_eq!(speed_text(f64::NAN, false, false), "0.0 KB/s");
        assert_eq!(speed_text(-5.0, false, false), "0.0 KB/s");
        // Bits are decimal, like internet plans and speed tests.
        assert_eq!(speed_text(120_000.0, true, false), "960 Kbps");
        assert_eq!(speed_text(2_400_000.0, true, false), "19.2 Mbps");
        assert_eq!(speed_text(125_000_000.0, true, false), "1.0 Gbps");
        assert_eq!(speed_text(120.0 * 1024.0, false, true), "120K");
        assert_eq!(speed_text(2_400_000.0, true, true), "19.2Mb");
        // Every possible text is as wide as a reserved one at most.
        for (bits, short) in [(false, false), (true, false), (false, true), (true, true)] {
            let widest = widest_speed_texts(bits, short);
            for b in [0.0, 1e3, 5e4, 1e6, 3e7, 5e8, 9e9, 5e12] {
                let t = speed_text(b, bits, short);
                let unit = t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
                assert!(widest.iter().any(|w| w.len() >= t.len() && w.ends_with(unit)), "{t}");
            }
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(850 * 1024 * 1024), "850 MB");
        assert_eq!(size_text(16 * 1024 * 1024 * 1024), "16.0 GB");
        assert_eq!(size_text(1023 * 1024 * 1024), "1.0 GB");
        assert_eq!(size_text(0), "0.0 KB");
    }

    #[test]
    fn cpu() {
        let a = CpuTimes { idle: 1000, total: 4000 };
        assert_eq!(busy_percent(a, CpuTimes { idle: 1750, total: 5000 }), Some(25.0));
        assert_eq!(busy_percent(a, CpuTimes { idle: 2000, total: 5000 }), Some(0.0));
        // No time passed, or the counters went backwards.
        assert_eq!(busy_percent(a, a), None);
        assert_eq!(busy_percent(a, CpuTimes { idle: 0, total: 0 }), None);
    }

    #[test]
    fn memory_percent() {
        assert_eq!(Memory { used: 4, total: 16 }.percent(), 25.0);
        assert_eq!(Memory { used: 0, total: 0 }.percent(), 0.0);
    }

    #[test]
    fn network_filter() {
        let hw = HARDWARE_INTERFACE | CONNECTOR_PRESENT;
        assert!(counts(hw, 71, true)); // Wi-Fi
        assert!(!counts(hw | FILTER_INTERFACE, 6, true)); // "-WFP Native MAC Layer LightWeight Filter-0000"
        assert!(!counts(HARDWARE_INTERFACE, 6, true)); // virtual: no connector
        assert!(counts(HARDWARE_INTERFACE, 6, false));
        assert!(!counts(0, 53, false)); // VPN
        assert!(!counts(hw, IF_TYPE_SOFTWARE_LOOPBACK, false));
    }

    #[test]
    fn network_rates() {
        let ad = |luid, rx, tx| Adapter { luid, name: String::new(), rx, tx, up: true };
        let prev: HashMap<u64, (u64, u64)> = [(1, (1000, 500)), (2, (9000, 9000))].into();
        // Adapter 1 moved 2000 down and 100 up in 2 s; 2 restarted; 3 is new.
        let now = [ad(1, 3000, 600), ad(2, 10, 10), ad(3, 50_000, 50_000)];
        assert_eq!(rates(&prev, &now, 2.0), (1000.0, 50.0));
        assert_eq!(rates(&prev, &now, 0.0), (0.0, 0.0));
    }

    #[test]
    fn apps_grouped() {
        let p = |pid, name: &str, cpu_time, mem| Proc { pid, started: 7, name: name.into(), cpu_time, mem };
        let procs = [
            p(0, "", 999_999, 0),
            p(10, "chrome.exe", 300, 100),
            p(11, "Chrome.EXE", 200, 50),
            p(12, "Memory Compression", 0, 4000),
            p(13, "System", 100, 10),
            p(14, "new.exe", 900, 1),
        ];
        // No earlier snapshot: memory only.
        let apps = group(&procs, None);
        assert_eq!(apps.len(), 3);
        assert_eq!(apps[0], App { name: "chrome".into(), cpu: None, mem: 150 });
        // 1000 units of CPU time available; pid 14 is new, so it isn't counted yet.
        let prev: HashMap<(usize, i64), u64> = [((10, 7), 100), ((11, 7), 200), ((13, 7), 50)].into();
        let apps = group(&procs, Some((&prev, 1000.0)));
        let cpu = |n: &str| apps.iter().find(|a| a.name == n).unwrap().cpu;
        assert_eq!(cpu("chrome"), Some(20.0));
        assert_eq!(cpu("System"), Some(5.0));
        assert_eq!(cpu("new"), Some(0.0));
        // A reused process id doesn't count the old process's time.
        let prev: HashMap<(usize, i64), u64> = [((10, 6), 100)].into();
        assert_eq!(group(&procs, Some((&prev, 1000.0)))[0].cpu, Some(0.0));
    }

    /// Reads the real counters (on Windows or Wine).
    #[test]
    fn live() {
        let mut m = Monitor::new();
        let first = m.sample();
        assert!(first.net.is_none());
        let mem = first.mem.expect("memory");
        assert!(mem.total > 0 && mem.used <= mem.total);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = m.sample();
        if let Some(c) = s.cpu {
            assert!((0.0..=100.0).contains(&c));
        }
        if let Some(n) = &s.net {
            assert!(n.down >= 0.0 && n.up >= 0.0);
        }
        let apps = m.apps();
        assert!(!apps.is_empty());
        assert!(apps.iter().all(|a| a.cpu.is_none()));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(m.apps().iter().all(|a| a.cpu.is_some_and(|c| (0.0..=100.0).contains(&c))));
        // This test's own process is in there.
        let me = std::env::current_exe().unwrap();
        let me = me.file_stem().unwrap().to_string_lossy().to_lowercase();
        assert!(m.apps().iter().any(|a| a.name.to_lowercase() == me), "{me}");
    }

    /// The PDH plumbing, with a counter Wine has too.
    #[test]
    fn pdh() {
        let Some(p) = Pdh::open_path(w!("\\Processor(_Total)\\% Processor Time")) else {
            return; // performance counters switched off on this machine
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        if let Some(v) = p.read() {
            assert!(v >= 0.0 && v <= 100.0 * 1.01, "{v}");
        }
    }
}
