use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::util::RingBuffer;

#[derive(Clone, Debug)]
struct DiskSample {
    read_sectors: u64,
    write_sectors: u64,
    io_ms: u64,
}

#[derive(Clone, Debug)]
pub struct DiskMetrics {
    pub name: String,
    pub model: String,
    pub disk_type: String, // NVMe, SSD, HDD
    pub capacity_bytes: u64,
    pub mount_points: String,
    pub active_percent: f64,
    pub read_bytes_sec: f64,
    pub write_bytes_sec: f64,
    pub temp_celsius: Option<f64>,
    pub active_history: RingBuffer,
    pub read_history: RingBuffer,
    pub write_history: RingBuffer,
}

pub struct DiskCollector {
    prev: HashMap<String, DiskSample>,
    last_time: Instant,
    pub disks: Vec<DiskMetrics>,
    pub total_read_bytes_sec: f64,
    pub total_write_bytes_sec: f64,
    pub max_active_percent: f64,
}

impl DiskCollector {
    pub fn new() -> Self {
        let mut c = Self {
            prev: HashMap::new(),
            last_time: Instant::now(),
            disks: Vec::new(),
            total_read_bytes_sec: 0.0,
            total_write_bytes_sec: 0.0,
            max_active_percent: 0.0,
        };
        c.discover_disks();
        c.update();
        c
    }

    fn discover_disks(&mut self) {
        let mounts = read_mount_map();
        let nvme_temp = find_nvme_temp();
        let Ok(entries) = fs::read_dir("/sys/block") else {
            return;
        };

        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_physical_disk(n))
            .collect();

        // Put NVMe drives first, then sd*, etc.
        names.sort_by(|a, b| {
            let rank = |s: &str| {
                if s.starts_with("nvme") {
                    0
                } else if s.starts_with("sd") {
                    1
                } else {
                    2
                }
            };
            rank(a).cmp(&rank(b)).then(a.cmp(b))
        });

        for name in names {
            let block_dir = Path::new("/sys/block").join(&name);
            let sectors = fs::read_to_string(block_dir.join("size"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            if sectors == 0 {
                continue;
            }
            let capacity_bytes = sectors * 512;
            let rotational = fs::read_to_string(block_dir.join("queue/rotational"))
                .ok()
                .map(|s| s.trim() == "1")
                .unwrap_or(false);
            let model = fs::read_to_string(block_dir.join("device/model"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| name.clone());

            let disk_type = if name.starts_with("nvme") {
                "SSD (NVMe)".to_string()
            } else if rotational {
                "HDD".to_string()
            } else {
                "SSD".to_string()
            };

            let mount_points = mounts
                .get(&name)
                .cloned()
                .unwrap_or_else(|| "Unmounted".to_string());

            let temp_celsius = if name.starts_with("nvme") {
                nvme_temp
            } else {
                None
            };

            self.disks.push(DiskMetrics {
                name,
                model,
                disk_type,
                capacity_bytes,
                mount_points,
                active_percent: 0.0,
                read_bytes_sec: 0.0,
                write_bytes_sec: 0.0,
                temp_celsius,
                active_history: RingBuffer::new(60),
                read_history: RingBuffer::new(60),
                write_history: RingBuffer::new(60),
            });
        }
    }

    pub fn update(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_time).as_secs_f64().max(0.05);
        self.last_time = now;

        let Ok(content) = fs::read_to_string("/proc/diskstats") else {
            return;
        };

        let mut current: HashMap<String, DiskSample> = HashMap::new();
        for line in content.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 13 {
                continue;
            }
            let name = fields[2];
            if !is_physical_disk(name) {
                continue;
            }
            let read_sectors = fields[5].parse::<u64>().unwrap_or(0);
            let write_sectors = fields[9].parse::<u64>().unwrap_or(0);
            let io_ms = fields[12].parse::<u64>().unwrap_or(0);
            current.insert(
                name.to_string(),
                DiskSample {
                    read_sectors,
                    write_sectors,
                    io_ms,
                },
            );
        }

        let nvme_temp = find_nvme_temp();
        let mut total_r = 0.0;
        let mut total_w = 0.0;
        let mut max_act = 0.0_f64;

        for disk in &mut self.disks {
            if disk.name.starts_with("nvme") {
                disk.temp_celsius = nvme_temp;
            }
            if let Some(cur) = current.get(&disk.name) {
                if let Some(prev) = self.prev.get(&disk.name) {
                    let dr = cur.read_sectors.saturating_sub(prev.read_sectors) as f64 * 512.0;
                    let dw = cur.write_sectors.saturating_sub(prev.write_sectors) as f64 * 512.0;
                    let dio = cur.io_ms.saturating_sub(prev.io_ms) as f64;

                    let r_rate = dr / dt;
                    let w_rate = dw / dt;
                    let act = (dio / (dt * 1000.0) * 100.0).clamp(0.0, 100.0);

                    disk.read_bytes_sec = r_rate;
                    disk.write_bytes_sec = w_rate;
                    disk.active_percent = act;
                    disk.active_history.push(act);
                    disk.read_history.push(r_rate);
                    disk.write_history.push(w_rate);

                    total_r += r_rate;
                    total_w += w_rate;
                    max_act = max_act.max(act);
                }
            }
        }

        self.total_read_bytes_sec = total_r;
        self.total_write_bytes_sec = total_w;
        self.max_active_percent = max_act;
        self.prev = current;
    }
}

fn is_physical_disk(name: &str) -> bool {
    if name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("sr")
        || name.starts_with("md")
    {
        return false;
    }
    // Skip partitions: nvme0n1p1, sda1
    if name.starts_with("nvme") {
        return !name.contains('p') || name.ends_with("n1") || {
            // nvme0n1 is whole disk, nvme0n1p1 is partition
            if let Some(idx) = name.find('n') {
                !name[idx..].contains('p')
            } else {
                true
            }
        };
    }
    if name.starts_with("sd") || name.starts_with("vd") || name.starts_with("hd") {
        return !name.chars().last().is_some_and(|c| c.is_ascii_digit());
    }
    if name.starts_with("mmcblk") {
        return !name.contains('p');
    }
    false
}

fn read_mount_map() -> HashMap<String, String> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let Ok(content) = fs::read_to_string("/proc/mounts") else {
        return HashMap::new();
    };
    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(dev) = parts.next() else { continue };
        let Some(mnt) = parts.next() else { continue };
        if let Some(dev_name) = dev.strip_prefix("/dev/") {
            // Map partition back to base disk name
            let base = if dev_name.starts_with("nvme") {
                dev_name
                    .split('p')
                    .next()
                    .unwrap_or(dev_name)
                    .to_string()
            } else {
                dev_name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
            };
            let entry = map.entry(base).or_default();
            if !entry.contains(&mnt.to_string()) && entry.len() < 3 {
                entry.push(mnt.to_string());
            }
        }
    }
    map.into_iter()
        .map(|(k, v)| (k, v.join(", ")))
        .collect()
}

fn find_nvme_temp() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if name == "nvme" {
            if let Ok(raw) = fs::read_to_string(dir.join("temp1_input")) {
                if let Ok(milli) = raw.trim().parse::<f64>() {
                    return Some(milli / 1000.0);
                }
            }
        }
    }
    None
}
