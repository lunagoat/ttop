use std::collections::{BTreeMap, HashMap};
use std::ffi::CStr;
use std::fs;
use std::time::Instant;

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub group_key: String,
    pub state: char,
    pub user: String,
    pub uid: u32,
    pub cpu_percent: f64,
    pub mem_rss_bytes: u64,
    pub mem_virt_bytes: u64,
    pub mem_percent: f64,
    pub disk_read_sec: f64,
    pub disk_write_sec: f64,
    pub disk_total_sec: f64,
    pub gpu_vram_bytes: u64,
    pub threads: u32,
    pub nice: i32,
    pub cmdline: String,
    pub category: ProcessCategory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessCategory {
    App,
    Background,
    System,
}

impl ProcessCategory {
    pub fn label(&self) -> &'static str {
        match self {
            ProcessCategory::App => "Apps",
            ProcessCategory::Background => "Background processes",
            ProcessCategory::System => "System processes",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProcessGroup {
    pub group_key: String,
    pub display_name: String,
    pub category: ProcessCategory,
    pub cpu_percent: f64,
    pub mem_rss_bytes: u64,
    pub mem_percent: f64,
    pub disk_total_sec: f64,
    pub gpu_vram_bytes: u64,
    pub members: Vec<ProcessInfo>,
}

#[derive(Clone, Debug)]
pub struct ProcessDetail {
    pub info: ProcessInfo,
    pub exe_path: String,
    pub cwd: String,
    pub open_fds: usize,
    pub total_read_bytes: u64,
    pub total_write_bytes: u64,
    pub cgroup: String,
}

#[derive(Clone, Copy, Debug)]
struct PrevProcSample {
    cpu_ticks: u64,
    read_bytes: u64,
    write_bytes: u64,
}

pub struct ProcessCollector {
    prev_samples: HashMap<i32, PrevProcSample>,
    prev_total_cpu_ticks: u64,
    last_time: Instant,
    uid_cache: HashMap<u32, String>,
    current_uid: u32,
    page_size: u64,
    pub processes: Vec<ProcessInfo>,
    pub total_threads: usize,
}

impl ProcessCollector {
    pub fn new() -> Self {
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
        let current_uid = unsafe { libc::getuid() };
        let mut c = Self {
            prev_samples: HashMap::new(),
            prev_total_cpu_ticks: read_total_cpu_ticks(),
            last_time: Instant::now(),
            uid_cache: HashMap::new(),
            current_uid,
            page_size,
            processes: Vec::new(),
            total_threads: 0,
        };
        c.update(1, &HashMap::new());
        c
    }

    pub fn update(&mut self, total_mem_bytes: u64, pid_vram: &HashMap<i32, u64>) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_time).as_secs_f64().max(0.05);
        self.last_time = now;

        let total_cpu_ticks = read_total_cpu_ticks();
        let delta_total_ticks = total_cpu_ticks.saturating_sub(self.prev_total_cpu_ticks);
        self.prev_total_cpu_ticks = total_cpu_ticks;

        let Ok(entries) = fs::read_dir("/proc") else {
            return;
        };

        let mut next_samples: HashMap<i32, PrevProcSample> = HashMap::new();
        let mut procs: Vec<ProcessInfo> = Vec::with_capacity(512);
        let mut total_threads = 0usize;

        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(s) = fname.to_str() else { continue };
            let Ok(pid) = s.parse::<i32>() else { continue };

            let Some(stat_str) = fs::read_to_string(format!("/proc/{}/stat", pid)).ok() else {
                continue;
            };

            let Some(parsed) = parse_proc_stat(&stat_str) else {
                continue;
            };

            let (uid, rss_bytes, virt_bytes, threads) =
                read_proc_status_fast(pid, parsed.rss_pages * self.page_size, parsed.vsize_bytes);
            total_threads += threads.max(1) as usize;

            let (io_read, io_write) = read_proc_io(pid);
            let cpu_ticks = parsed.utime.saturating_add(parsed.stime);

            let (cpu_pct, r_sec, w_sec) = if let Some(prev) = self.prev_samples.get(&pid) {
                let d_proc = cpu_ticks.saturating_sub(prev.cpu_ticks);
                let pct = if delta_total_ticks > 0 {
                    // Normalized 0..100% of total CPU capacity (Windows Task Manager convention)
                    (d_proc as f64 / delta_total_ticks as f64 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let dr = io_read.saturating_sub(prev.read_bytes) as f64 / dt;
                let dw = io_write.saturating_sub(prev.write_bytes) as f64 / dt;
                (pct, dr, dw)
            } else {
                (0.0, 0.0, 0.0)
            };

            next_samples.insert(
                pid,
                PrevProcSample {
                    cpu_ticks,
                    read_bytes: io_read,
                    write_bytes: io_write,
                },
            );

            let cmdline = read_cmdline(pid, &parsed.comm);
            let user = self.resolve_uid(uid);
            let mem_pct = if total_mem_bytes > 0 {
                (rss_bytes as f64 / total_mem_bytes as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            let group_key = compute_group_key(&parsed.comm, &cmdline);
            let category = classify_process(uid, self.current_uid, &parsed.comm, &cmdline, rss_bytes);
            let gpu_vram_bytes = pid_vram.get(&pid).copied().unwrap_or(0);

            procs.push(ProcessInfo {
                pid,
                ppid: parsed.ppid,
                name: parsed.comm,
                group_key,
                state: parsed.state,
                user,
                uid,
                cpu_percent: cpu_pct,
                mem_rss_bytes: rss_bytes,
                mem_virt_bytes: virt_bytes,
                mem_percent: mem_pct,
                disk_read_sec: r_sec,
                disk_write_sec: w_sec,
                disk_total_sec: r_sec + w_sec,
                gpu_vram_bytes,
                threads: threads.max(1),
                nice: parsed.nice,
                cmdline,
                category,
            });
        }

        self.prev_samples = next_samples;
        self.processes = procs;
        self.total_threads = total_threads;
    }

    pub fn build_groups(&self, filter: &str) -> Vec<ProcessGroup> {
        let q = filter.trim().to_lowercase();
        let mut map: BTreeMap<String, ProcessGroup> = BTreeMap::new();

        for p in &self.processes {
            if !q.is_empty()
                && !p.name.to_lowercase().contains(&q)
                && !p.group_key.to_lowercase().contains(&q)
                && !p.cmdline.to_lowercase().contains(&q)
                && !p.pid.to_string().contains(&q)
                && !p.user.to_lowercase().contains(&q)
            {
                continue;
            }

            let entry = map.entry(p.group_key.clone()).or_insert_with(|| ProcessGroup {
                group_key: p.group_key.clone(),
                display_name: prettify_group_name(&p.group_key),
                category: p.category,
                cpu_percent: 0.0,
                mem_rss_bytes: 0,
                mem_percent: 0.0,
                disk_total_sec: 0.0,
                gpu_vram_bytes: 0,
                members: Vec::new(),
            });

            // Upgrade group category if any member is an App
            if p.category < entry.category {
                entry.category = p.category;
            }
            entry.cpu_percent += p.cpu_percent;
            entry.mem_rss_bytes = entry.mem_rss_bytes.saturating_add(p.mem_rss_bytes);
            entry.mem_percent += p.mem_percent;
            entry.disk_total_sec += p.disk_total_sec;
            entry.gpu_vram_bytes = entry.gpu_vram_bytes.saturating_add(p.gpu_vram_bytes);
            entry.members.push(p.clone());
        }

        let mut groups: Vec<ProcessGroup> = map.into_values().collect();
        for g in &mut groups {
            g.members.sort_by(|a, b| {
                b.cpu_percent
                    .partial_cmp(&a.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(b.mem_rss_bytes.cmp(&a.mem_rss_bytes))
            });
        }
        groups
    }

    pub fn inspect_pid(&self, pid: i32) -> Option<ProcessDetail> {
        let info = self.processes.iter().find(|p| p.pid == pid)?.clone();
        let exe_path = fs::read_link(format!("/proc/{}/exe", pid))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "N/A".to_string());
        let cwd = fs::read_link(format!("/proc/{}/cwd", pid))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "N/A".to_string());
        let open_fds = fs::read_dir(format!("/proc/{}/fd", pid))
            .map(|it| it.count())
            .unwrap_or(0);
        let (total_read_bytes, total_write_bytes) = read_proc_io(pid);
        let cgroup = fs::read_to_string(format!("/proc/{}/cgroup", pid))
            .ok()
            .and_then(|s| {
                s.lines()
                    .next()
                    .and_then(|l| l.rsplit(':').next())
                    .map(|v| v.to_string())
            })
            .unwrap_or_else(|| "—".to_string());

        Some(ProcessDetail {
            info,
            exe_path,
            cwd,
            open_fds,
            total_read_bytes,
            total_write_bytes,
            cgroup,
        })
    }

    fn resolve_uid(&mut self, uid: u32) -> String {
        if let Some(u) = self.uid_cache.get(&uid) {
            return u.clone();
        }
        let name = unsafe {
            let pw = libc::getpwuid(uid);
            if pw.is_null() || (*pw).pw_name.is_null() {
                uid.to_string()
            } else {
                CStr::from_ptr((*pw).pw_name)
                    .to_string_lossy()
                    .to_string()
            }
        };
        self.uid_cache.insert(uid, name.clone());
        name
    }
}

struct ParsedStat {
    comm: String,
    state: char,
    ppid: i32,
    utime: u64,
    stime: u64,
    nice: i32,
    vsize_bytes: u64,
    rss_pages: u64,
}

fn parse_proc_stat(stat: &str) -> Option<ParsedStat> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = stat[open + 1..close].to_string();
    let rest: Vec<&str> = stat[close + 2..].split_whitespace().collect();
    if rest.len() < 22 {
        return None;
    }
    Some(ParsedStat {
        comm,
        state: rest[0].chars().next().unwrap_or('?'),
        ppid: rest[1].parse().unwrap_or(0),
        utime: rest[11].parse().unwrap_or(0),
        stime: rest[12].parse().unwrap_or(0),
        nice: rest[16].parse().unwrap_or(0),
        vsize_bytes: rest[20].parse().unwrap_or(0),
        rss_pages: rest[21].parse::<i64>().unwrap_or(0).max(0) as u64,
    })
}

fn read_proc_status_fast(pid: i32, fallback_rss: u64, fallback_virt: u64) -> (u32, u64, u64, u32) {
    let Ok(s) = fs::read_to_string(format!("/proc/{}/status", pid)) else {
        return (0, fallback_rss, fallback_virt, 1);
    };
    let mut uid = 0u32;
    let mut rss = fallback_rss;
    let mut virt = fallback_virt;
    let mut threads = 1u32;

    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            uid = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("VmRSS:") {
            if let Some(kb) = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()) {
                rss = kb * 1024;
            }
        } else if let Some(rest) = line.strip_prefix("VmSize:") {
            if let Some(kb) = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()) {
                virt = kb * 1024;
            }
        } else if let Some(rest) = line.strip_prefix("Threads:") {
            threads = rest.trim().parse().unwrap_or(1);
        }
    }
    (uid, rss, virt, threads)
}

fn read_proc_io(pid: i32) -> (u64, u64) {
    let Ok(s) = fs::read_to_string(format!("/proc/{}/io", pid)) else {
        return (0, 0);
    };
    let mut r = 0u64;
    let mut w = 0u64;
    for line in s.lines() {
        if let Some(rest) = line.strip_prefix("read_bytes:") {
            r = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("write_bytes:") {
            w = rest.trim().parse().unwrap_or(0);
        }
    }
    (r, w)
}

fn read_cmdline(pid: i32, comm: &str) -> String {
    let Ok(bytes) = fs::read(format!("/proc/{}/cmdline", pid)) else {
        return format!("[{}]", comm);
    };
    if bytes.is_empty() {
        return format!("[{}]", comm);
    }
    let parts: Vec<String> = bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).to_string())
        .collect();
    if parts.is_empty() {
        format!("[{}]", comm)
    } else {
        parts.join(" ")
    }
}

fn read_total_cpu_ticks() -> u64 {
    let Ok(content) = fs::read_to_string("/proc/stat") else {
        return 0;
    };
    let Some(first) = content.lines().next() else {
        return 0;
    };
    first
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .sum()
}

fn compute_group_key(comm: &str, cmdline: &str) -> String {
    let lower_comm = comm.to_lowercase();
    let lower_cmd = cmdline.to_lowercase();

    // Common multi-process desktop apps on Linux/CachyOS
    let known_apps = [
        ("firefox", "firefox"),
        ("zen-bin", "zen-browser"),
        ("floorp", "floorp"),
        ("librewolf", "librewolf"),
        ("chromium", "chromium"),
        ("chrome", "google-chrome"),
        ("brave", "brave"),
        ("vivaldi", "vivaldi"),
        ("electron", "electron"),
        ("discord", "discord"),
        ("vesktop", "vesktop"),
        ("steam", "steam"),
        ("spotify", "spotify"),
        ("code", "vscode"),
        ("antigravity", "antigravity"),
        ("obs", "obs-studio"),
        ("blender", "blender"),
        ("plasma", "kde-plasma"),
        ("kwin", "kwin"),
        ("hyprland", "hyprland"),
        ("pipewire", "pipewire"),
        ("wireplumber", "wireplumber"),
        ("ghostty", "ghostty"),
        ("kitty", "kitty"),
        ("alacritty", "alacritty"),
        ("wezterm", "wezterm"),
        ("konsole", "konsole"),
    ];

    // Special case: Firefox content/isolated web processes
    if lower_comm.contains("web content")
        || lower_comm.contains("isolated web")
        || lower_comm.contains("rdd process")
        || lower_comm.contains("privileged cont")
    {
        if lower_cmd.contains("zen") {
            return "zen-browser".to_string();
        }
        return "firefox".to_string();
    }

    for (needle, group) in known_apps {
        if lower_comm == needle || lower_comm.starts_with(needle) {
            return group.to_string();
        }
    }

    // Kernel threads
    if cmdline.starts_with('[') && cmdline.ends_with(']') {
        return "kernel-threads".to_string();
    }

    // Use executable basename if cmdline has a path, else comm
    if let Some(first) = cmdline.split_whitespace().next() {
        if let Some(base) = first.rsplit('/').next() {
            let clean = base.trim_start_matches('-');
            if !clean.is_empty() && clean.len() <= 28 {
                return clean.to_string();
            }
        }
    }

    comm.to_string()
}

fn prettify_group_name(key: &str) -> String {
    match key {
        "firefox" => "Firefox".to_string(),
        "zen-browser" => "Zen Browser".to_string(),
        "google-chrome" => "Google Chrome".to_string(),
        "chromium" => "Chromium".to_string(),
        "brave" => "Brave Browser".to_string(),
        "vscode" => "Visual Studio Code".to_string(),
        "discord" => "Discord".to_string(),
        "vesktop" => "Vesktop".to_string(),
        "steam" => "Steam".to_string(),
        "spotify" => "Spotify".to_string(),
        "kde-plasma" => "KDE Plasma".to_string(),
        "obs-studio" => "OBS Studio".to_string(),
        "kernel-threads" => "Linux Kernel Threads".to_string(),
        other => other.to_string(),
    }
}

fn classify_process(
    uid: u32,
    current_uid: u32,
    comm: &str,
    cmdline: &str,
    rss_bytes: u64,
) -> ProcessCategory {
    if uid == 0 || (cmdline.starts_with('[') && cmdline.ends_with(']')) {
        return ProcessCategory::System;
    }
    if uid != current_uid {
        return ProcessCategory::System;
    }

    let lc = comm.to_lowercase();
    let app_hints = [
        "firefox",
        "zen",
        "chrome",
        "chromium",
        "brave",
        "code",
        "discord",
        "vesktop",
        "steam",
        "spotify",
        "obs",
        "blender",
        "ghostty",
        "kitty",
        "alacritty",
        "wezterm",
        "konsole",
        "dolphin",
        "antigravity",
        "ttop",
        "nvim",
        "vim",
        "cargo",
        "rustc",
        "node",
        "python",
        "wine",
        "proton",
        "gamescope",
    ];
    if app_hints.iter().any(|h| lc.contains(h)) || rss_bytes > 120 * 1024 * 1024 {
        ProcessCategory::App
    } else {
        ProcessCategory::Background
    }
}

pub fn send_signal(pid: i32, sig: i32) -> Result<(), String> {
    let rc = unsafe { libc::kill(pid, sig) };
    if rc == 0 {
        Ok(())
    } else {
        let err = std::io::Error::last_os_error();
        Err(format!("Failed to signal PID {}: {}", pid, err))
    }
}

pub fn adjust_nice(pid: i32, new_nice: i32) -> Result<(), String> {
    let clamped = new_nice.clamp(-20, 19);
    let rc = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid as libc::id_t, clamped) };
    if rc == 0 {
        Ok(())
    } else {
        let err = std::io::Error::last_os_error();
        Err(format!("Failed to renice PID {}: {}", pid, err))
    }
}
