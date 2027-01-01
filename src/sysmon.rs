//! Data for the System page. This thread sleeps while its page is closed.

use crate::post::{News, Post};
use crate::sys;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::*;

#[derive(Default, Clone)]
pub struct Info {
    pub cpu: f32,
    pub gpu: Option<f32>,
    pub memory: f32,
    /// (used, total) bytes on C:
    pub disk: (u64, u64),
    /// Bytes per second.
    pub down: u64,
    pub up: u64,
    /// (name, CPU 0..1, memory in bytes)
    pub top: Vec<(String, f32, u64)>,
}

/// `open` reports that the page was opened (true) or closed (false).
pub fn run(open: Receiver<bool>, post: Post) {
    while let Ok(now) = open.recv() {
        if !now {
            continue;
        }
        let gpu = Gpu::open();
        let mut last = Instant::now();
        let (mut cpu, mut net, mut procs) = (sys::cpu_times(), traffic(), processes());
        // The first numbers need a difference, so just wait briefly.
        let mut pause = 400;
        while let Err(RecvTimeoutError::Timeout) | Ok(true) = open.recv_timeout(Duration::from_millis(pause)) {
            pause = 1000;
            let secs = last.elapsed().as_secs_f64();
            last = Instant::now();
            let (c, n, p) = (sys::cpu_times(), traffic(), processes());
            let all = c.1.saturating_sub(cpu.1).max(1);
            let mut top: Vec<_> = p
                .iter()
                .map(|(pid, (name, time, mem))| {
                    let was = procs.get(pid).filter(|o| o.0 == *name).map_or(*time, |o| o.1);
                    (name.clone(), time.saturating_sub(was) as f32 / all as f32, *mem)
                })
                .collect();
            top.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
            top.truncate(5);
            let rate = |now: u64, was: u64| (now.saturating_sub(was) as f64 / secs) as u64;
            post.send(News::System(Info {
                cpu: 1.0 - (c.0.saturating_sub(cpu.0) as f32 / all as f32).min(1.0),
                gpu: gpu.as_ref().and_then(Gpu::read),
                memory: sys::memory(),
                disk: disk(),
                down: rate(n.0, net.0),
                up: rate(n.1, net.1),
                top,
            }));
            (cpu, net, procs) = (c, n, p);
        }
    }
}

fn disk() -> (u64, u64) {
    let (mut free, mut total) = (0, 0);
    let _ = unsafe { GetDiskFreeSpaceExW(w!("C:\\"), None, Some(&mut total), Some(&mut free)) };
    (total - free.min(total), total)
}

/// Total bytes in and out of the physical network cards.
fn traffic() -> (u64, u64) {
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut t) != NO_ERROR || t.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // Bit 0: HardwareInterface. Virtual adapters would count twice.
        let sum = rows
            .iter()
            .filter(|r| r.OperStatus == IfOperStatusUp && r.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
            .fold((0, 0), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(t.cast());
        sum
    }
}

type Procs = HashMap<u32, (String, u64, u64)>;

/// Name, CPU time, and memory of every process that can be read without admin rights.
fn processes() -> Procs {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if e.th32ProcessID != 0 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let mut m = PROCESS_MEMORY_COUNTERS::default();
                    let _ = K32GetProcessMemoryInfo(h, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
                    if GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() {
                        let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                        let name = String::from_utf16_lossy(&e.szExeFile[..len]);
                        let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                        out.insert(e.th32ProcessID, (name, sys::ticks(k) + sys::ticks(u), m.WorkingSetSize as u64));
                    }
                    let _ = CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Gpu {
    fn open() -> Option<Self> {
        let mut g = Self { query: Default::default(), counter: Default::default() };
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut g.query) != 0 {
                return None;
            }
            let path = w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
            if PdhAddEnglishCounterW(g.query, path, 0, &mut g.counter) != 0 {
                return None;
            }
            PdhCollectQueryData(g.query);
        }
        Some(g)
    }

    /// 3D engine use summed over all processes, like Task Manager.
    fn read(&self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut bytes, mut n) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut n, None);
            if bytes == 0 {
                return None;
            }
            // u64 so the structure is aligned to 8 bytes; the name text follows it.
            let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
            let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut bytes, &mut n, Some(items)) != 0 {
                return None;
            }
            let all = std::slice::from_raw_parts(items, n as usize);
            let sum: f64 = all.iter().filter(|i| i.FmtValue.CStatus == 0).map(|i| i.FmtValue.Anonymous.doubleValue).sum();
            Some((sum / 100.0).clamp(0.0, 1.0) as f32)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}
