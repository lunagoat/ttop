use std::fs;

use crate::util::RingBuffer;

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct ZramMetrics {
    pub present: bool,
    pub orig_data_bytes: u64,
    pub compr_data_bytes: u64,
    pub mem_used_total_bytes: u64,
    pub disksize_bytes: u64,
}

impl ZramMetrics {
    pub fn ratio(&self) -> f64 {
        if self.compr_data_bytes > 0 {
            self.orig_data_bytes as f64 / self.compr_data_bytes as f64
        } else {
            1.0
        }
    }
}

#[derive(Clone, Debug)]
pub struct MemoryMetrics {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub buffers_bytes: u64,
    pub cached_bytes: u64,
    pub slab_reclaimable_bytes: u64,
    pub shmem_bytes: u64,
    pub dirty_bytes: u64,
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub zram: ZramMetrics,
    pub percent: f64,
    pub history: RingBuffer,
}

pub struct MemoryCollector {
    pub metrics: MemoryMetrics,
}

impl MemoryCollector {
    pub fn new() -> Self {
        let mut c = Self {
            metrics: MemoryMetrics {
                total_bytes: 0,
                available_bytes: 0,
                used_bytes: 0,
                free_bytes: 0,
                buffers_bytes: 0,
                cached_bytes: 0,
                slab_reclaimable_bytes: 0,
                shmem_bytes: 0,
                dirty_bytes: 0,
                committed_bytes: 0,
                commit_limit_bytes: 0,
                swap_total_bytes: 0,
                swap_used_bytes: 0,
                zram: ZramMetrics::default(),
                percent: 0.0,
                history: RingBuffer::new(60),
            },
        };
        c.update();
        c
    }

    pub fn update(&mut self) {
        let Ok(content) = fs::read_to_string("/proc/meminfo") else {
            return;
        };

        let mut total = 0u64;
        let mut free = 0u64;
        let mut available = 0u64;
        let mut buffers = 0u64;
        let mut cached = 0u64;
        let mut sreclaim = 0u64;
        let mut shmem = 0u64;
        let mut dirty = 0u64;
        let mut committed = 0u64;
        let mut commit_limit = 0u64;
        let mut swap_total = 0u64;
        let mut swap_free = 0u64;

        for line in content.lines() {
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let kb = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let bytes = kb * 1024;
            match key {
                "MemTotal" => total = bytes,
                "MemFree" => free = bytes,
                "MemAvailable" => available = bytes,
                "Buffers" => buffers = bytes,
                "Cached" => cached = bytes,
                "SReclaimable" => sreclaim = bytes,
                "Shmem" => shmem = bytes,
                "Dirty" => dirty = bytes,
                "Committed_AS" => committed = bytes,
                "CommitLimit" => commit_limit = bytes,
                "SwapTotal" => swap_total = bytes,
                "SwapFree" => swap_free = bytes,
                _ => {}
            }
        }

        let used = total.saturating_sub(available);
        let pct = if total > 0 {
            (used as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

        self.metrics.total_bytes = total;
        self.metrics.available_bytes = available;
        self.metrics.used_bytes = used;
        self.metrics.free_bytes = free;
        self.metrics.buffers_bytes = buffers;
        self.metrics.cached_bytes = cached;
        self.metrics.slab_reclaimable_bytes = sreclaim;
        self.metrics.shmem_bytes = shmem;
        self.metrics.dirty_bytes = dirty;
        self.metrics.committed_bytes = committed;
        self.metrics.commit_limit_bytes = commit_limit;
        self.metrics.swap_total_bytes = swap_total;
        self.metrics.swap_used_bytes = swap_total.saturating_sub(swap_free);
        self.metrics.zram = read_zram_metrics();
        self.metrics.percent = pct;
        self.metrics.history.push(pct);
    }
}

fn read_zram_metrics() -> ZramMetrics {
    let Ok(mm_stat) = fs::read_to_string("/sys/block/zram0/mm_stat") else {
        return ZramMetrics::default();
    };
    let nums: Vec<u64> = mm_stat
        .split_whitespace()
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 3 {
        return ZramMetrics::default();
    }
    let disksize = fs::read_to_string("/sys/block/zram0/disksize")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    ZramMetrics {
        present: true,
        orig_data_bytes: nums[0],
        compr_data_bytes: nums[1],
        mem_used_total_bytes: nums[2],
        disksize_bytes: disksize,
    }
}
