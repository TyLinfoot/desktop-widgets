//! System readings. Samples are taken only when a widget asks, at most once a second,
//! and shared, so unused readings cost nothing.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::net::UdpSocket;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use serde_json::{Value, json};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{
    GetPerformanceInfo, GetProcessMemoryInfo, PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::SystemInformation::{
    ComputerNamePhysicalDnsHostname, GetComputerNameExW, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{HSTRING, PWSTR, w};

use super::shell;

const HISTORY: usize = 60;
/// A little under a second, so a widget ticking each second always gets a fresh sample.
const MIN_GAP_MS: u128 = 900;

/// A reading with its recent past.
#[derive(Clone, Default)]
pub struct Series {
    last: Option<Instant>,
    pub now: f32,
    pub history: VecDeque<f32>,
}

impl Series {
    fn due(&self) -> bool {
        self.last.is_none_or(|t| t.elapsed().as_millis() >= MIN_GAP_MS)
    }

    fn push(&mut self, v: f32) {
        self.last = Some(Instant::now());
        self.now = v;
        self.history.push_back(v);
        if self.history.len() > HISTORY {
            self.history.pop_front();
        }
    }

    /// Plausible made-up data for gallery previews.
    fn demo(base: f32, swing: f32) -> Self {
        let wave = |i: usize| {
            let x = i as f32;
            base + swing * ((x * 0.31).sin() * 0.6 + (x * 0.83).sin() * 0.3 + (x * 1.7).cos() * 0.1)
        };
        let history: VecDeque<f32> = (0..HISTORY).map(wave).collect();
        Self { last: None, now: *history.back().unwrap(), history }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
    pub commit: u64,
    pub commit_limit: u64,
}

impl Memory {
    pub fn fraction(&self) -> f32 {
        self.used as f32 / self.total.max(1) as f32
    }
}

#[derive(Clone)]
pub struct Drive {
    pub letter: char,
    pub name: String,
    pub free: u64,
    pub total: u64,
}

impl Drive {
    pub fn used_fraction(&self) -> f32 {
        1.0 - self.free as f32 / self.total.max(1) as f32
    }
}

#[derive(Clone, Copy)]
pub struct Battery {
    /// 0 to 1.
    pub level: f32,
    pub plugged_in: bool,
    pub charging: bool,
    pub seconds_left: Option<i64>,
}

#[derive(Default)]
struct Inner {
    cpu_times: (u64, u64),
    cpu: Series,
    memory: Series,
    gpu: Series,
    disk_read: Series,
    disk_write: Series,
    down: Series,
    up: Series,
    net_totals: Option<(Instant, u64, u64)>,
    pdh: Option<Pdh>,
}

#[derive(Default)]
pub struct Sys {
    demo: bool,
    inner: RefCell<Inner>,
    specs: OnceCell<Vec<(&'static str, String)>>,
}

impl Sys {
    /// Returns sample data instead of real readings.
    pub fn demo() -> Self {
        Self { demo: true, ..Default::default() }
    }

    /// Total processor load, 0 to 1.
    pub fn cpu(&self) -> Series {
        if self.demo {
            return Series::demo(0.36, 0.2);
        }
        let s = &mut *self.inner.borrow_mut();
        if s.cpu.due() {
            let (mut idle, mut kernel, mut user) = Default::default();
            let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
            // Kernel time includes idle time.
            let (idle, total) = (ticks(idle), ticks(kernel) + ticks(user));
            let (idle_was, total_was) = std::mem::replace(&mut s.cpu_times, (idle, total));
            let busy = 1.0 - (idle - idle_was) as f32 / (total - total_was).max(1) as f32;
            s.cpu.push(if total_was == 0 { 0.0 } else { busy.clamp(0.0, 1.0) });
        }
        s.cpu.clone()
    }

    /// Load of each logical processor, 0 to 1.
    pub fn cores(&self) -> Vec<f32> {
        if self.demo {
            return (0..12).map(|i| 0.2 + 0.7 * ((i * 7 % 12) as f32 / 12.0)).collect();
        }
        let mut cores: Vec<(u32, f32)> = self
            .counter(r"\Processor(*)\% Processor Time")
            .into_iter()
            .filter_map(|(name, v)| Some((name.parse().ok()?, (v / 100.0) as f32)))
            .collect();
        cores.sort_by_key(|c| c.0);
        cores.into_iter().map(|c| c.1.clamp(0.0, 1.0)).collect()
    }

    /// Load of the busiest graphics card's 3D engine, 0 to 1.
    pub fn gpu(&self) -> Series {
        if self.demo {
            return Series::demo(0.45, 0.3);
        }
        if self.inner.borrow().gpu.due() {
            let mut cards: HashMap<String, f64> = HashMap::new();
            for (name, v) in self.counter(r"\GPU Engine(*engtype_3D)\Utilization Percentage") {
                // pid_123_luid_0x0_0x1_phys_0_eng_0_engtype_3D
                let card = name.split_once("luid_").map_or("", |n| n.1).to_owned();
                *cards.entry(card).or_default() += v;
            }
            let busiest = cards.into_values().fold(0.0, f64::max);
            self.inner.borrow_mut().gpu.push((busiest / 100.0).clamp(0.0, 1.0) as f32);
        }
        self.inner.borrow().gpu.clone()
    }

    /// Dedicated graphics memory in use and in total.
    pub fn gpu_memory(&self) -> (u64, u64) {
        if self.demo {
            return (3_400 << 20, 11_264 << 20);
        }
        static TOTAL: LazyLock<u64> = LazyLock::new(|| gpus().into_iter().map(|g| g.1).max().unwrap_or(0));
        let used = self
            .counter(r"\GPU Adapter Memory(*)\Dedicated Usage")
            .into_iter()
            .map(|c| c.1 as u64)
            .max()
            .unwrap_or(0);
        (used, *TOTAL)
    }

    pub fn memory(&self) -> Memory {
        if self.demo {
            return Memory { used: 13 << 30, total: 32 << 30, commit: 19 << 30, commit_limit: 40 << 30 };
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
        Memory {
            used: m.ullTotalPhys - m.ullAvailPhys,
            total: m.ullTotalPhys,
            commit: m.ullTotalPageFile - m.ullAvailPageFile,
            commit_limit: m.ullTotalPageFile,
        }
    }

    pub fn memory_series(&self) -> Series {
        if self.demo {
            return Series::demo(0.41, 0.06);
        }
        let used = self.memory().fraction();
        let s = &mut self.inner.borrow_mut().memory;
        if s.due() {
            s.push(used);
        }
        s.clone()
    }

    /// Bytes read and written per second across all disks.
    pub fn disk_io(&self) -> (Series, Series) {
        if self.demo {
            return (Series::demo(42e6, 40e6), Series::demo(18e6, 16e6));
        }
        if self.inner.borrow().disk_read.due() {
            let total = |path| self.counter(path).first().map_or(0.0, |c| c.1 as f32);
            let read = total(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
            let write = total(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
            let s = &mut *self.inner.borrow_mut();
            s.disk_read.push(read);
            s.disk_write.push(write);
        }
        let s = self.inner.borrow();
        (s.disk_read.clone(), s.disk_write.clone())
    }

    /// Bytes received and sent per second.
    pub fn network(&self) -> (Series, Series) {
        if self.demo {
            return (Series::demo(6.2e6, 5e6), Series::demo(1.1e6, 0.9e6));
        }
        let s = &mut *self.inner.borrow_mut();
        if s.down.due() {
            let (down, up) = adapters().iter().fold((0, 0), |t, a| (t.0 + a.received, t.1 + a.sent));
            let now = Instant::now();
            if let Some((at, d, u)) = s.net_totals.replace((now, down, up)) {
                let secs = (now - at).as_secs_f32().max(0.1);
                s.down.push(down.saturating_sub(d) as f32 / secs);
                s.up.push(up.saturating_sub(u) as f32 / secs);
            } else {
                s.down.push(0.0);
                s.up.push(0.0);
            }
        }
        (s.down.clone(), s.up.clone())
    }

    /// Name and link speed (bits per second) of the main adapter, and this PC's address on it.
    pub fn connection(&self) -> Option<(String, u64, String)> {
        if self.demo {
            return Some(("Ethernet".into(), 1_000_000_000, "192.168.1.20".into()));
        }
        let adapter = adapters().into_iter().max_by_key(|a| a.received)?;
        // "Connecting" UDP only picks a route; nothing is sent.
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        Some((adapter.name, adapter.speed, socket.local_addr().ok()?.ip().to_string()))
    }

    pub fn drives(&self) -> Vec<Drive> {
        if self.demo {
            let drive = |letter, name: &str, free: u64, total: u64| Drive {
                letter,
                name: name.into(),
                free: free << 30,
                total: total << 30,
            };
            return vec![
                drive('C', "Windows", 352, 931),
                drive('D', "Games", 1210, 1863),
                drive('E', "Backup", 90, 465),
            ];
        }
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8).filter(|i| mask & (1 << i) != 0).filter_map(|i| drive((b'A' + i) as char)).collect()
    }

    /// `None` on PCs without one.
    pub fn battery(&self) -> Option<Battery> {
        if self.demo {
            return Some(Battery {
                level: 0.78,
                plugged_in: false,
                charging: false,
                seconds_left: Some(4 * 3600 + 720),
            });
        }
        let mut p = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut p) }.ok()?;
        // 128 means no battery; 255 means unknown.
        (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then(|| Battery {
            level: p.BatteryLifePercent as f32 / 100.0,
            plugged_in: p.ACLineStatus == 1,
            charging: p.BatteryFlag & 8 != 0,
            seconds_left: (p.BatteryLifeTime != u32::MAX).then_some(p.BatteryLifeTime as i64),
        })
    }

    pub fn uptime_seconds(&self) -> i64 {
        if self.demo { 273_900 } else { (unsafe { GetTickCount64() } / 1000) as i64 }
    }

    /// Running processes, threads and open handles.
    pub fn counts(&self) -> (u32, u32, u32) {
        if self.demo {
            return (287, 3912, 141_208);
        }
        let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
        let mut p = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
        let _ = unsafe { GetPerformanceInfo(&mut p, size) };
        (p.ProcessCount, p.ThreadCount, p.HandleCount)
    }

    /// Facts that do not change while the app runs.
    pub fn specs(&self) -> &[(&'static str, String)] {
        self.specs.get_or_init(|| {
            if self.demo {
                return [
                    ("Name", "MY-PC"),
                    ("Windows", "Windows 11 24H2"),
                    ("Processor", "8-core processor"),
                    ("Graphics", "Graphics card"),
                    ("Memory", "32 GB"),
                ]
                .map(|(k, v)| (k, v.to_owned()))
                .to_vec();
            }
            let cpu = shell::read_machine_string(
                w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
                w!("ProcessorNameString"),
            );
            let version = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
            let read = |name| shell::read_machine_string(version, name).unwrap_or_default();
            let build = read(w!("CurrentBuild"));
            // The registry still says "Windows 10" on Windows 11.
            let windows = if build.parse::<u32>().unwrap_or(0) >= 22_000 { 11 } else { 10 };
            vec![
                ("Name", computer_name()),
                ("Windows", format!("Windows {windows} {} ({build})", read(w!("DisplayVersion")))),
                ("Processor", cpu.unwrap_or_default().trim().to_owned()),
                ("Graphics", gpus().into_iter().max_by_key(|g| g.1).map_or("—".into(), |g| g.0)),
                ("Memory", bytes(self.memory().total)),
            ]
        })
    }

    fn counter(&self, path: &'static str) -> Vec<(String, f64)> {
        self.inner.borrow_mut().pdh.get_or_insert_with(Pdh::new).read(path)
    }
}

/// `1.4 GB`, using binary units like Explorer does.
pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let (mut v, mut unit) = (n as f64, 0);
    while v >= 1000.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 || v >= 10.0 { format!("{v:.0} {}", UNITS[unit]) } else { format!("{v:.1} {}", UNITS[unit]) }
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

fn wide_str(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

fn computer_name() -> String {
    let mut buffer = [0u16; 256];
    let mut len = buffer.len() as u32;
    let name = PWSTR(buffer.as_mut_ptr());
    let _ = unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, Some(name), &mut len) };
    wide_str(&buffer)
}

/// Name and dedicated memory of each graphics card.
fn gpus() -> Vec<(String, u64)> {
    let list = || -> windows::core::Result<Vec<_>> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let mut out = Vec::new();
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(out.len() as u32) } {
            let d = unsafe { adapter.GetDesc1() }?;
            out.push((wide_str(&d.Description), d.DedicatedVideoMemory as u64));
        }
        Ok(out)
    };
    list().unwrap_or_default()
}

fn drive(letter: char) -> Option<Drive> {
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    let root = HSTRING::from(format!("{letter}:\\"));
    let (mut free, mut total) = (0, 0);
    let mut name = [0u16; 64];
    unsafe {
        // Network drives are skipped because a sleeping server would stall the interface.
        if !matches!(GetDriveTypeW(&root), REMOVABLE | FIXED) {
            return None;
        }
        GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
        let _ = GetVolumeInformationW(&root, Some(&mut name), None, None, None, None);
    }
    Some(Drive { letter, name: wide_str(&name), free, total })
}

struct Adapter {
    name: String,
    speed: u64,
    received: u64,
    sent: u64,
}

/// Physical adapters that are connected.
fn adapters() -> Vec<Adapter> {
    const HARDWARE: u8 = 1;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).is_err() {
            return Vec::new();
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let out = rows
            .iter()
            .filter(|r| {
                r.InterfaceAndOperStatusFlags._bitfield & HARDWARE != 0 && r.OperStatus == IfOperStatusUp
            })
            .map(|r| Adapter {
                name: wide_str(&r.Alias),
                speed: r.ReceiveLinkSpeed,
                received: r.InOctets,
                sent: r.OutOctets,
            })
            .collect();
        FreeMibTable(table.cast());
        out
    }
}

/// The busiest programs, with processes of the same name added together:
/// `{"cpu": [[name, fraction]], "memory": [[name, bytes]]}`. Slow; run it as a job.
pub fn top_processes() -> Option<Value> {
    static BEFORE: LazyLock<Mutex<(u64, HashMap<u32, u64>)>> = LazyLock::new(Mutex::default);
    let mut before = BEFORE.lock().unwrap();
    let (mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(None, Some(&mut kernel), Some(&mut user)) }.ok()?;
    let total = ticks(kernel) + ticks(user);
    let elapsed = (total - before.0).max(1) as f64;
    let mut times = HashMap::new();
    let mut programs: HashMap<String, (f64, u64)> = HashMap::new();
    for (pid, name) in processes()? {
        let Some((time, memory)) = usage(pid) else { continue };
        let program = programs.entry(name.trim_end_matches(".exe").to_owned()).or_default();
        if let Some(was) = before.1.get(&pid) {
            program.0 += time.saturating_sub(*was) as f64 / elapsed;
        }
        program.1 += memory;
        times.insert(pid, time);
    }
    *before = (total, times);
    let top = |key: fn(&(f64, u64)) -> f64| {
        let mut list: Vec<_> = programs.iter().map(|(n, p)| (n, key(p))).collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.truncate(8);
        json!(list)
    };
    Some(json!({"cpu": top(|p| p.0), "memory": top(|p| p.1 as f64)}))
}

fn processes() -> Option<Vec<(u32, String)>> {
    let mut out = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut e).is_ok();
        while more {
            out.push((e.th32ProcessID, wide_str(&e.szExeFile)));
            more = Process32NextW(snapshot, &mut e).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    Some(out)
}

/// Processor time and memory of a process, if this user may see it.
fn usage(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        let timed = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let _ = GetProcessMemoryInfo(process, &mut memory, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        let _ = CloseHandle(process);
        timed.ok()?;
        Some((ticks(kernel) + ticks(user), memory.WorkingSetSize as u64))
    }
}

/// Performance counters, for readings with no simpler API.
struct Pdh {
    query: PDH_HQUERY,
    counters: HashMap<&'static str, PDH_HCOUNTER>,
    collected: Option<Instant>,
}

impl Pdh {
    fn new() -> Self {
        let mut query = PDH_HQUERY::default();
        unsafe { PdhOpenQueryW(None, 0, &mut query) };
        Self { query, counters: HashMap::new(), collected: None }
    }

    /// Every instance matching `path` with its value. Rates need two samples, so the first is empty.
    fn read(&mut self, path: &'static str) -> Vec<(String, f64)> {
        let fresh = !self.counters.contains_key(path);
        let counter = *self.counters.entry(path).or_insert_with(|| {
            let mut counter = PDH_HCOUNTER::default();
            unsafe { PdhAddEnglishCounterW(self.query, &HSTRING::from(path), 0, &mut counter) };
            counter
        });
        if fresh || self.collected.is_none_or(|t| t.elapsed().as_millis() >= MIN_GAP_MS) {
            unsafe { PdhCollectQueryData(self.query) };
            self.collected = Some(Instant::now());
        }
        let (mut size, mut count) = (0u32, 0u32);
        unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return Vec::new();
            }
            // The strings the items point at are stored after them in the same buffer.
            let items = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items];
            let first = Some(buffer.as_mut_ptr());
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, first) != 0 {
                return Vec::new();
            }
            buffer[..count as usize]
                .iter()
                .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(32 << 30), "32 GB");
        assert_eq!(bytes(1023 << 30), "1.0 TB");
    }

    #[test]
    fn readings_are_sane() {
        let sys = Sys::default();
        assert!((0.0..=1.0).contains(&sys.cpu().now));
        assert!(sys.memory().fraction() > 0.0);
        assert!(!sys.drives().is_empty());
        assert!(top_processes().is_some());
    }
}
