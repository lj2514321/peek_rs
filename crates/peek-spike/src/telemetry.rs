use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub working_set_mb: f64,
    pub private_mb: f64,
}

pub fn sample_memory() -> MemorySnapshot {
    unsafe {
        let mut pmc = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS_EX>();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX) as *mut _,
            pmc.cb,
        );
        if ok != 0 {
            let mb = 1024.0 * 1024.0;
            MemorySnapshot {
                working_set_mb: pmc.WorkingSetSize as f64 / mb,
                private_mb: pmc.PrivateUsage as f64 / mb,
            }
        } else {
            MemorySnapshot {
                working_set_mb: 0.0,
                private_mb: 0.0,
            }
        }
    }
}

pub struct FrameStats {
    pub count: usize,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub max_ms: f32,
}

pub fn compute_frame_stats(samples: &[f32]) -> FrameStats {
    if samples.is_empty() {
        return FrameStats {
            count: 0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
        };
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |q: f32| -> f32 {
        let idx = ((sorted.len() - 1) as f32 * q).round() as usize;
        sorted[idx.min(sorted.len() - 1)]
    };
    FrameStats {
        count: sorted.len(),
        p50_ms: pick(0.50),
        p95_ms: pick(0.95),
        p99_ms: pick(0.99),
        max_ms: *sorted.last().unwrap_or(&0.0),
    }
}

pub fn log_line(line: &str) {
    println!("{line}");
    if let Some(path) = log_file_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn log_file_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("PEeK")
            .join("logs")
            .join("peek_spike.log")
    })
}
