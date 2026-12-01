use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::util::RingBuffer;

#[derive(Clone, Debug)]
pub struct GpuMetrics {
    pub index: usize,
    pub name: String,
    pub vendor: String,
    pub util_percent: f64,
    pub mem_util_percent: f64,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub temp_celsius: f64,
    pub power_draw_w: f64,
    pub power_limit_w: f64,
    pub clock_graphics_mhz: u32,
    pub clock_memory_mhz: u32,
    pub fan_percent: Option<u32>,
    pub driver_version: String,
    pub util_history: RingBuffer,
    pub vram_history: RingBuffer,
}

#[derive(Clone, Debug, Default)]
struct RawGpuSample {
    name: String,
    vendor: String,
    util_percent: f64,
    mem_util_percent: f64,
    vram_used_bytes: u64,
    vram_total_bytes: u64,
    temp_celsius: f64,
    power_draw_w: f64,
    power_limit_w: f64,
    clock_graphics_mhz: u32,
    clock_memory_mhz: u32,
    fan_percent: Option<u32>,
    driver_version: String,
}

#[derive(Clone, Debug, Default)]
struct SharedGpuState {
    samples: Vec<RawGpuSample>,
    pid_vram: HashMap<i32, u64>,
}

pub struct GpuCollector {
    shared: Arc<Mutex<SharedGpuState>>,
    pub gpus: Vec<GpuMetrics>,
    pub pid_vram: HashMap<i32, u64>,
}

impl GpuCollector {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(SharedGpuState::default()));
        // Synchronously collect first sample if fast (AMD sysfs) or spawn background poller
        let initial = poll_gpus_once();
        if let Ok(mut guard) = shared.lock() {
            *guard = initial;
        }

        let shared_bg = Arc::clone(&shared);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(1200));
            let snapshot = poll_gpus_once();
            if let Ok(mut guard) = shared_bg.lock() {
                *guard = snapshot;
            }
        });

        let mut collector = Self {
            shared,
            gpus: Vec::new(),
            pid_vram: HashMap::new(),
        };
        collector.update();
        collector
    }

    pub fn update(&mut self) {
        let state = match self.shared.lock() {
            Ok(g) => g.clone(),
            Err(_) => return,
        };

        self.pid_vram = state.pid_vram;

        for (idx, raw) in state.samples.into_iter().enumerate() {
            let vram_pct = if raw.vram_total_bytes > 0 {
                (raw.vram_used_bytes as f64 / raw.vram_total_bytes as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            if idx < self.gpus.len() {
                let g = &mut self.gpus[idx];
                g.name = raw.name;
                g.vendor = raw.vendor;
                g.util_percent = raw.util_percent;
                g.mem_util_percent = raw.mem_util_percent;
                g.vram_used_bytes = raw.vram_used_bytes;
                g.vram_total_bytes = raw.vram_total_bytes;
                g.temp_celsius = raw.temp_celsius;
                g.power_draw_w = raw.power_draw_w;
                g.power_limit_w = raw.power_limit_w;
                g.clock_graphics_mhz = raw.clock_graphics_mhz;
                g.clock_memory_mhz = raw.clock_memory_mhz;
                g.fan_percent = raw.fan_percent;
                g.driver_version = raw.driver_version;
                g.util_history.push(raw.util_percent);
                g.vram_history.push(vram_pct);
            } else {
                let mut util_history = RingBuffer::new(60);
                let mut vram_history = RingBuffer::new(60);
                util_history.push(raw.util_percent);
                vram_history.push(vram_pct);
                self.gpus.push(GpuMetrics {
                    index: idx,
                    name: raw.name,
                    vendor: raw.vendor,
                    util_percent: raw.util_percent,
                    mem_util_percent: raw.mem_util_percent,
                    vram_used_bytes: raw.vram_used_bytes,
                    vram_total_bytes: raw.vram_total_bytes,
                    temp_celsius: raw.temp_celsius,
                    power_draw_w: raw.power_draw_w,
                    power_limit_w: raw.power_limit_w,
                    clock_graphics_mhz: raw.clock_graphics_mhz,
                    clock_memory_mhz: raw.clock_memory_mhz,
                    fan_percent: raw.fan_percent,
                    driver_version: raw.driver_version,
                    util_history,
                    vram_history,
                });
            }
        }
    }

    pub fn primary_util(&self) -> Option<f64> {
        self.gpus.first().map(|g| g.util_percent)
    }
}

fn poll_gpus_once() -> SharedGpuState {
    let mut state = SharedGpuState::default();

    // 1. Try NVIDIA via nvidia-smi
    if let Some((nv_gpus, pid_map)) = poll_nvidia() {
        state.samples.extend(nv_gpus);
        state.pid_vram = pid_map;
    }

    // 2. Also detect AMD GPUs via DRM sysfs
    let amd_gpus = poll_amd_sysfs();
    state.samples.extend(amd_gpus);

    state
}

fn poll_nvidia() -> Option<(Vec<RawGpuSample>, HashMap<i32, u64>)> {
    let out = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,utilization.gpu,utilization.memory,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.gr,clocks.mem,fan.speed,driver_version",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;

    if !out.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut gpus = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if parts.len() < 12 {
            continue;
        }
        let parse_f = |s: &str| s.parse::<f64>().unwrap_or(0.0);
        let parse_u = |s: &str| s.parse::<u32>().unwrap_or(0);

        gpus.push(RawGpuSample {
            name: parts[0].to_string(),
            vendor: "NVIDIA".to_string(),
            util_percent: parse_f(parts[1]).clamp(0.0, 100.0),
            mem_util_percent: parse_f(parts[2]).clamp(0.0, 100.0),
            vram_used_bytes: (parse_f(parts[3]) * 1024.0 * 1024.0) as u64,
            vram_total_bytes: (parse_f(parts[4]) * 1024.0 * 1024.0) as u64,
            temp_celsius: parse_f(parts[5]),
            power_draw_w: parse_f(parts[6]),
            power_limit_w: parse_f(parts[7]),
            clock_graphics_mhz: parse_u(parts[8]),
            clock_memory_mhz: parse_u(parts[9]),
            fan_percent: parts[10].parse::<u32>().ok(),
            driver_version: parts[11].to_string(),
        });
    }

    if gpus.is_empty() {
        return None;
    }

    // Best-effort per-process VRAM lookup (fast, ignores failure)
    let mut pid_map = HashMap::new();
    if let Ok(pout) = Command::new("nvidia-smi")
        .args([
            "--query-compute-apps=pid,used_memory",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        if pout.status.success() {
            for line in String::from_utf8_lossy(&pout.stdout).lines() {
                let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 2 {
                    if let (Ok(pid), Ok(mb)) = (parts[0].parse::<i32>(), parts[1].parse::<f64>()) {
                        *pid_map.entry(pid).or_insert(0) += (mb * 1024.0 * 1024.0) as u64;
                    }
                }
            }
        }
    }

    Some((gpus, pid_map))
}

fn poll_amd_sysfs() -> Vec<RawGpuSample> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return out;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let dev = entry.path().join("device");
        let vendor = fs::read_to_string(dev.join("vendor"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if vendor != "0x1002" {
            continue;
        }

        let util = fs::read_to_string(dev.join("gpu_busy_percent"))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        let vram_used = fs::read_to_string(dev.join("mem_info_vram_used"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let vram_total = fs::read_to_string(dev.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);

        let (temp, power_w) = read_amd_hwmon(&dev);

        out.push(RawGpuSample {
            name: format!("AMD Radeon GPU ({})", name),
            vendor: "AMD".to_string(),
            util_percent: util.clamp(0.0, 100.0),
            mem_util_percent: if vram_total > 0 {
                vram_used as f64 / vram_total as f64 * 100.0
            } else {
                0.0
            },
            vram_used_bytes: vram_used,
            vram_total_bytes: vram_total,
            temp_celsius: temp,
            power_draw_w: power_w,
            power_limit_w: 0.0,
            clock_graphics_mhz: 0,
            clock_memory_mhz: 0,
            fan_percent: None,
            driver_version: "amdgpu".to_string(),
        });
    }

    out
}

fn read_amd_hwmon(dev: &Path) -> (f64, f64) {
    let mut temp = 0.0;
    let mut power = 0.0;
    let Ok(entries) = fs::read_dir(dev.join("hwmon")) else {
        return (temp, power);
    };
    if let Some(entry) = entries.flatten().next() {
        let p = entry.path();
        if let Ok(t) = fs::read_to_string(p.join("temp1_input")) {
            if let Ok(milli) = t.trim().parse::<f64>() {
                temp = milli / 1000.0;
            }
        }
        if let Ok(pw) = fs::read_to_string(p.join("power1_average")) {
            if let Ok(micro) = pw.trim().parse::<f64>() {
                power = micro / 1_000_000.0;
            }
        }
    }
    (temp, power)
}
