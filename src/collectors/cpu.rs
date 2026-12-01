use std::fs;
use std::path::Path;

use crate::util::RingBuffer;

#[derive(Clone, Debug, Default)]
struct CpuTicks {
    user: u64,
    nice: u64,
    system: u64,
    idle: u64,
    iowait: u64,
    irq: u64,
    softirq: u64,
    steal: u64,
}

impl CpuTicks {
    fn total(&self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }

    fn busy(&self) -> u64 {
        self.total().saturating_sub(self.idle + self.iowait)
    }

    fn parse_line(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        let _label = parts.next()?;
        Some(Self {
            user: parts.next()?.parse().ok()?,
            nice: parts.next()?.parse().ok()?,
            system: parts.next()?.parse().ok()?,
            idle: parts.next()?.parse().ok()?,
            iowait: parts.next().and_then(|s| s.parse().ok()).unwrap_or(0),
            irq: parts.next().and_then(|s| s.parse().ok()).unwrap_or(0),
            softirq: parts.next().and_then(|s| s.parse().ok()).unwrap_or(0),
            steal: parts.next().and_then(|s| s.parse().ok()).unwrap_or(0),
        })
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct CpuInfo {
    pub model_name: String,
    pub logical_cores: usize,
    pub physical_cores: usize,
    pub sockets: usize,
    pub base_mhz: f64,
    pub max_mhz: f64,
    pub virtualization: String,
    pub l1_cache: String,
    pub l2_cache: String,
    pub l3_cache: String,
    pub kernel_version: String,
    pub os_name: String,
    pub hostname: String,
}

#[derive(Clone, Debug)]
pub struct CpuMetrics {
    pub info: CpuInfo,
    pub total_percent: f64,
    pub kernel_percent: f64,
    pub per_core_percent: Vec<f64>,
    pub per_core_mhz: Vec<f64>,
    pub avg_mhz: f64,
    pub history: RingBuffer,
    pub per_core_history: Vec<RingBuffer>,
    pub temp_celsius: Option<f64>,
    pub uptime_secs: u64,
    pub open_fds: u64,
    pub load_avg: (f64, f64, f64),
    pub scheduler: String,
    pub governor: String,
    pub process_count: usize,
    pub thread_count: usize,
}

pub struct CpuCollector {
    prev_total: Option<CpuTicks>,
    prev_cores: Vec<CpuTicks>,
    temp_path: Option<String>,
    pub metrics: CpuMetrics,
}

impl CpuCollector {
    pub fn new() -> Self {
        let info = read_static_cpu_info();
        let n = info.logical_cores.max(1);
        let temp_path = find_cpu_temp_path();
        let mut collector = Self {
            prev_total: None,
            prev_cores: Vec::new(),
            temp_path,
            metrics: CpuMetrics {
                info,
                total_percent: 0.0,
                kernel_percent: 0.0,
                per_core_percent: vec![0.0; n],
                per_core_mhz: vec![0.0; n],
                avg_mhz: 0.0,
                history: RingBuffer::new(60),
                per_core_history: (0..n).map(|_| RingBuffer::new(60)).collect(),
                temp_celsius: None,
                uptime_secs: 0,
                open_fds: 0,
                load_avg: (0.0, 0.0, 0.0),
                scheduler: read_scheduler(),
                governor: read_governor(),
                process_count: 0,
                thread_count: 0,
            },
        };
        // Prime initial ticks so first real sample is meaningful
        collector.sample_ticks(false);
        collector
    }

    pub fn update(&mut self, process_count: usize, thread_count: usize) {
        self.sample_ticks(true);
        self.read_frequencies();
        self.metrics.temp_celsius = self.read_temp();
        self.metrics.uptime_secs = read_uptime();
        self.metrics.open_fds = read_open_fds();
        self.metrics.load_avg = read_loadavg();
        self.metrics.scheduler = read_scheduler();
        self.metrics.governor = read_governor();
        self.metrics.process_count = process_count;
        self.metrics.thread_count = thread_count;
    }

    fn sample_ticks(&mut self, push_history: bool) {
        let Ok(content) = fs::read_to_string("/proc/stat") else {
            return;
        };

        let mut total_ticks = None;
        let mut core_ticks = Vec::new();

        for line in content.lines() {
            if line.starts_with("cpu ") {
                total_ticks = CpuTicks::parse_line(line);
            } else if line.starts_with("cpu") {
                if let Some(t) = CpuTicks::parse_line(line) {
                    core_ticks.push(t);
                }
            } else if !core_ticks.is_empty() {
                break;
            }
        }

        if let Some(cur) = total_ticks {
            if let Some(prev) = &self.prev_total {
                let d_total = cur.total().saturating_sub(prev.total());
                let d_busy = cur.busy().saturating_sub(prev.busy());
                let d_sys = (cur.system + cur.irq + cur.softirq)
                    .saturating_sub(prev.system + prev.irq + prev.softirq);

                if d_total > 0 {
                    let pct = (d_busy as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0);
                    let kpct = (d_sys as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0);
                    self.metrics.total_percent = pct;
                    self.metrics.kernel_percent = kpct;
                    if push_history {
                        self.metrics.history.push(pct);
                    }
                }
            }
            self.prev_total = Some(cur);
        }

        if !core_ticks.is_empty() {
            if self.metrics.per_core_percent.len() != core_ticks.len() {
                self.metrics.per_core_percent = vec![0.0; core_ticks.len()];
                self.metrics.per_core_history =
                    (0..core_ticks.len()).map(|_| RingBuffer::new(60)).collect();
            }
            if self.prev_cores.len() == core_ticks.len() {
                for (i, (cur, prev)) in core_ticks.iter().zip(self.prev_cores.iter()).enumerate() {
                    let d_total = cur.total().saturating_sub(prev.total());
                    let d_busy = cur.busy().saturating_sub(prev.busy());
                    let pct = if d_total > 0 {
                        (d_busy as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0)
                    } else {
                        0.0
                    };
                    self.metrics.per_core_percent[i] = pct;
                    if push_history {
                        self.metrics.per_core_history[i].push(pct);
                    }
                }
            }
            self.prev_cores = core_ticks;
        }
    }

    fn read_frequencies(&mut self) {
        let n = self.metrics.per_core_percent.len();
        if self.metrics.per_core_mhz.len() != n {
            self.metrics.per_core_mhz = vec![0.0; n];
        }

        let mut sum = 0.0;
        let mut count = 0usize;
        for i in 0..n {
            let path = format!("/sys/devices/system/cpu/cpu{}/cpufreq/scaling_cur_freq", i);
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(khz) = raw.trim().parse::<f64>() {
                    let mhz = khz / 1000.0;
                    self.metrics.per_core_mhz[i] = mhz;
                    sum += mhz;
                    count += 1;
                }
            }
        }

        if count > 0 {
            self.metrics.avg_mhz = sum / count as f64;
        } else if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
            let mut idx = 0;
            for line in cpuinfo.lines() {
                if line.starts_with("cpu MHz") {
                    if let Some(val) = line.split(':').nth(1).and_then(|s| s.trim().parse::<f64>().ok()) {
                        if idx < self.metrics.per_core_mhz.len() {
                            self.metrics.per_core_mhz[idx] = val;
                        }
                        sum += val;
                        count += 1;
                        idx += 1;
                    }
                }
            }
            if count > 0 {
                self.metrics.avg_mhz = sum / count as f64;
            }
        }
    }

    fn read_temp(&self) -> Option<f64> {
        let path = self.temp_path.as_ref()?;
        let raw = fs::read_to_string(path).ok()?;
        let milli: f64 = raw.trim().parse().ok()?;
        Some(milli / 1000.0)
    }
}

fn find_cpu_temp_path() -> Option<String> {
    let preferred = ["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"];
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    let mut candidates: Vec<(usize, String)> = Vec::new();

    for entry in entries.flatten() {
        let dir = entry.path();
        let name = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if let Some(rank) = preferred.iter().position(|p| name == *p) {
            let t1 = dir.join("temp1_input");
            if t1.exists() {
                candidates.push((rank, t1.to_string_lossy().to_string()));
            }
        }
    }

    candidates.sort_by_key(|(rank, _)| *rank);
    candidates.into_iter().next().map(|(_, p)| p)
}

fn read_uptime() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

fn read_open_fds() -> u64 {
    fs::read_to_string("/proc/sys/fs/file-nr")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok())
        .unwrap_or(0)
}

fn read_loadavg() -> (f64, f64, f64) {
    let Ok(s) = fs::read_to_string("/proc/loadavg") else {
        return (0.0, 0.0, 0.0);
    };
    let mut parts = s.split_whitespace();
    let a = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let b = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let c = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    (a, b, c)
}

fn read_scheduler() -> String {
    if let Ok(state) = fs::read_to_string("/sys/kernel/sched_ext/state") {
        if state.trim() == "enabled" {
            let ops = fs::read_to_string("/sys/kernel/sched_ext/root/ops")
                .unwrap_or_else(|_| "sched_ext".to_string());
            let ops = ops.trim();
            if !ops.is_empty() {
                return format!("sched_ext ({})", ops);
            }
            return "sched_ext".to_string();
        }
    }
    "EEVDF (default)".to_string()
}

fn read_governor() -> String {
    fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

fn read_static_cpu_info() -> CpuInfo {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model_name = String::from("Unknown CPU");
    let mut logical_cores = 0usize;
    let mut phys_ids = std::collections::HashSet::new();
    let mut core_ids = std::collections::HashSet::new();
    let mut virt = String::from("Disabled");

    let mut cur_phys = String::from("0");
    for line in cpuinfo.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            match k {
                "processor" => logical_cores += 1,
                "model name" if model_name == "Unknown CPU" => model_name = v.to_string(),
                "physical id" => {
                    cur_phys = v.to_string();
                    phys_ids.insert(v.to_string());
                }
                "core id" => {
                    core_ids.insert((cur_phys.clone(), v.to_string()));
                }
                "flags" if virt == "Disabled" => {
                    if v.split_whitespace().any(|f| f == "vmx" || f == "svm") {
                        virt = "Enabled".to_string();
                    }
                }
                _ => {}
            }
        }
    }

    let max_mhz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|khz| khz / 1000.0)
        .unwrap_or(0.0);

    let base_mhz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|khz| khz / 1000.0)
        .unwrap_or(max_mhz);

    let (l1_cache, l2_cache, l3_cache) = read_cache_sizes();

    let kernel_version = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "Linux".to_string());

    let hostname = fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "localhost".to_string());

    let os_name = read_os_pretty_name();

    CpuInfo {
        model_name,
        logical_cores: logical_cores.max(1),
        physical_cores: if core_ids.is_empty() {
            logical_cores.max(1)
        } else {
            core_ids.len()
        },
        sockets: phys_ids.len().max(1),
        base_mhz,
        max_mhz,
        virtualization: virt,
        l1_cache,
        l2_cache,
        l3_cache,
        kernel_version,
        os_name,
        hostname,
    }
}

fn read_os_pretty_name() -> String {
    let Ok(content) = fs::read_to_string("/etc/os-release") else {
        return "Linux".to_string();
    };
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            return rest.trim_matches('"').to_string();
        }
    }
    "Linux".to_string()
}

fn read_cache_sizes() -> (String, String, String) {
    let base = Path::new("/sys/devices/system/cpu/cpu0/cache");
    let mut l1 = String::from("N/A");
    let mut l2 = String::from("N/A");
    let mut l3 = String::from("N/A");

    let Ok(entries) = fs::read_dir(base) else {
        return (l1, l2, l3);
    };

    for entry in entries.flatten() {
        let p = entry.path();
        let level = fs::read_to_string(p.join("level"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let ctype = fs::read_to_string(p.join("type"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let size = fs::read_to_string(p.join("size"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if size.is_empty() {
            continue;
        }
        match level.as_str() {
            "1" if ctype == "Data" || l1 == "N/A" => l1 = size,
            "2" => l2 = size,
            "3" => l3 = size,
            _ => {}
        }
    }

    (l1, l2, l3)
}
