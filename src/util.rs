use std::collections::VecDeque;

/// Fixed-capacity history buffer (default 60 samples = 60 seconds at 1Hz,
/// matching Windows Task Manager's iconic 60-second rolling performance chart).
#[derive(Clone, Debug)]
pub struct RingBuffer {
    data: VecDeque<f64>,
    capacity: usize,
}

#[allow(dead_code)]
impl RingBuffer {
    pub fn new(capacity: usize) -> Self {
        let mut data = VecDeque::with_capacity(capacity);
        for _ in 0..capacity {
            data.push_back(0.0);
        }
        Self { data, capacity }
    }

    pub fn push(&mut self, value: f64) {
        if self.data.len() >= self.capacity {
            self.data.pop_front();
        }
        self.data.push_back(value);
    }

    pub fn as_slices(&self) -> (&[f64], &[f64]) {
        self.data.as_slices()
    }

    pub fn to_vec(&self) -> Vec<f64> {
        self.data.iter().copied().collect()
    }

    pub fn max_value(&self) -> f64 {
        self.data
            .iter()
            .copied()
            .fold(0.0_f64, |acc, v| acc.max(v))
    }

    pub fn latest(&self) -> f64 {
        self.data.back().copied().unwrap_or(0.0)
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;

    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TB", b / TIB)
    } else if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_bytes_short(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_rate_bytes(bytes_per_sec: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    if bytes_per_sec >= GB {
        format!("{:.2} GB/s", bytes_per_sec / GB)
    } else if bytes_per_sec >= MB {
        format!("{:.1} MB/s", bytes_per_sec / MB)
    } else if bytes_per_sec >= KB {
        format!("{:.0} KB/s", bytes_per_sec / KB)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

pub fn format_rate_bits(bytes_per_sec: f64) -> String {
    let bits = bytes_per_sec * 8.0;
    const KBPS: f64 = 1_000.0;
    const MBPS: f64 = 1_000_000.0;
    const GBPS: f64 = 1_000_000_000.0;

    if bits >= GBPS {
        format!("{:.2} Gbps", bits / GBPS)
    } else if bits >= MBPS {
        format!("{:.1} Mbps", bits / MBPS)
    } else if bits >= KBPS {
        format!("{:.0} Kbps", bits / KBPS)
    } else {
        format!("{:.0} bps", bits)
    }
}

pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{}:{:02}:{:02}:{:02}", days, hours, mins, s)
}
