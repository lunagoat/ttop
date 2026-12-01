use std::collections::HashSet;
use std::time::{Duration, Instant};

use ratatui::layout::Rect;

use crate::collectors::processes::{
    adjust_nice, send_signal, ProcessCategory, ProcessDetail, ProcessGroup, ProcessInfo,
};
use crate::collectors::services::{query_service_status, run_service_action, ServiceInfo, ServiceScope};
use crate::collectors::SystemCollector;
use crate::config::Config;
use crate::ui::theme::{Theme, ThemeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Overall,
    Processes,
    Performance,
    Services,
    Details,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Overall,
        Tab::Processes,
        Tab::Performance,
        Tab::Services,
        Tab::Details,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overall => "Overall",
            Tab::Processes => "Processes",
            Tab::Performance => "Performance",
            Tab::Services => "Services",
            Tab::Details => "Details",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tab::Overall => "◈",
            Tab::Processes => "◫",
            Tab::Performance => "∿",
            Tab::Services => "⚙",
            Tab::Details => "≡",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Tab::Overall => Tab::Processes,
            Tab::Processes => Tab::Performance,
            Tab::Performance => Tab::Services,
            Tab::Services => Tab::Details,
            Tab::Details => Tab::Overall,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Tab::Overall => Tab::Details,
            Tab::Processes => Tab::Overall,
            Tab::Performance => Tab::Processes,
            Tab::Services => Tab::Performance,
            Tab::Details => Tab::Services,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfResource {
    Cpu,
    Memory,
    Disk(usize),
    Network(usize),
    Gpu(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuGraphMode {
    Overall,
    LogicalProcessors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Pid,
    User,
    Cpu,
    Memory,
    Disk,
    Gpu,
    Threads,
    Nice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateSpeed {
    Fast,
    Normal,
    Slow,
    Paused,
}

impl UpdateSpeed {
    pub fn next(self) -> Self {
        match self {
            UpdateSpeed::Normal => UpdateSpeed::Fast,
            UpdateSpeed::Fast => UpdateSpeed::Slow,
            UpdateSpeed::Slow => UpdateSpeed::Paused,
            UpdateSpeed::Paused => UpdateSpeed::Normal,
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            UpdateSpeed::Fast => Some(Duration::from_millis(500)),
            UpdateSpeed::Normal => Some(Duration::from_millis(1000)),
            UpdateSpeed::Slow => Some(Duration::from_millis(2000)),
            UpdateSpeed::Paused => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UpdateSpeed::Fast => "Fast (0.5s)",
            UpdateSpeed::Normal => "Normal (1s)",
            UpdateSpeed::Slow => "Slow (2s)",
            UpdateSpeed::Paused => "Paused",
        }
    }
}

#[derive(Clone, Debug)]
pub enum ProcessRow {
    CategoryHeader(ProcessCategory, usize),
    Group {
        group_key: String,
        display_name: String,
        count: usize,
        expanded: bool,
        cpu_percent: f64,
        mem_rss_bytes: u64,
        mem_percent: f64,
        disk_total_sec: f64,
        gpu_vram_bytes: u64,
        primary_pid: i32,
        all_pids: Vec<i32>,
    },
    Child {
        info: ProcessInfo,
    },
    Flat {
        info: ProcessInfo,
    },
}

impl ProcessRow {
    pub fn is_selectable(&self) -> bool {
        !matches!(self, ProcessRow::CategoryHeader(_, _))
    }

    pub fn primary_pid(&self) -> Option<i32> {
        match self {
            ProcessRow::CategoryHeader(_, _) => None,
            ProcessRow::Group { primary_pid, .. } => Some(*primary_pid),
            ProcessRow::Child { info } | ProcessRow::Flat { info } => Some(info.pid),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Modal {
    ConfirmKill {
        pids: Vec<i32>,
        label: String,
        selected_btn: usize, // 0 = End (SIGTERM), 1 = Force (SIGKILL), 2 = Cancel
    },
    ProcessDetail(ProcessDetail),
    ServiceDetail {
        name: String,
        scope: ServiceScope,
        status_text: String,
    },
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopAction {
    EndTask,
    ToggleGroup,
    ToggleCpuMode,
    ToggleServiceScope,
    CycleSpeed,
    CycleTheme,
    ShowHelp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverallCardTarget {
    Perf(PerfResource),
    Tab(Tab),
}

#[derive(Default, Clone, Debug)]
pub struct HitAreas {
    pub nav_items: Vec<(Rect, Tab)>,
    pub search_box: Option<Rect>,
    pub top_actions: Vec<(Rect, TopAction)>,
    pub table_headers: Vec<(Rect, SortCol)>,
    pub table_body: Option<Rect>,
    pub table_scroll_offset: usize,
    pub perf_cards: Vec<(Rect, PerfResource)>,
    pub overall_cards: Vec<(Rect, OverallCardTarget)>,
    pub modal_buttons: Vec<(Rect, usize)>,
}

pub struct App {
    pub collector: SystemCollector,
    pub tab: Tab,
    pub theme_kind: ThemeKind,
    pub speed: UpdateSpeed,
    pub last_refresh: Instant,

    // Search bar
    pub search_query: String,
    pub search_focused: bool,

    // Overall tab state
    pub overall_selected: usize,

    // Processes tab state
    pub grouped_mode: bool,
    pub expanded_groups: HashSet<String>,
    pub proc_sort_col: SortCol,
    pub proc_sort_desc: bool,
    pub proc_selected: usize,
    pub proc_scroll: usize,
    pub cached_proc_rows: Vec<ProcessRow>,

    // Performance tab state
    pub perf_selected: PerfResource,
    pub cpu_graph_mode: CpuGraphMode,
    pub perf_sidebar_scroll: usize,

    // Services tab state
    pub service_scope: ServiceScope,
    pub service_selected: usize,
    pub service_scroll: usize,

    // Details tab state
    pub details_sort_col: SortCol,
    pub details_sort_desc: bool,
    pub details_selected: usize,
    pub details_scroll: usize,

    // Overlays & toast feedback
    pub modal: Option<Modal>,
    pub toast: Option<(String, Instant, bool)>, // (message, expires, is_error)
    pub hit_areas: HitAreas,

    // Double-click detection
    pub last_click: Option<(Instant, u16, u16)>,
    pub should_quit: bool,
}

impl App {
    pub fn new() -> Self {
        let mut collector = SystemCollector::new();
        // Let 60ms pass for clean initial delta on startup
        std::thread::sleep(Duration::from_millis(60));
        collector.update();

        let mut app = Self {
            collector,
            tab: Tab::Overall,
            theme_kind: ThemeKind::MicaDark,
            speed: UpdateSpeed::Normal,
            last_refresh: Instant::now(),

            search_query: String::new(),
            search_focused: false,

            overall_selected: 0,

            grouped_mode: true,
            expanded_groups: HashSet::new(),
            proc_sort_col: SortCol::Cpu,
            proc_sort_desc: true,
            proc_selected: 1, // Skip first category header
            proc_scroll: 0,
            cached_proc_rows: Vec::new(),

            perf_selected: PerfResource::Cpu,
            cpu_graph_mode: CpuGraphMode::Overall,
            perf_sidebar_scroll: 0,

            service_scope: ServiceScope::System,
            service_selected: 0,
            service_scroll: 0,

            details_sort_col: SortCol::Cpu,
            details_sort_desc: true,
            details_selected: 0,
            details_scroll: 0,

            modal: None,
            toast: None,
            hit_areas: HitAreas::default(),
            last_click: None,
            should_quit: false,
        };
        app.rebuild_process_rows();
        app
    }

    pub fn theme(&self) -> Theme {
        Theme::from_kind(self.theme_kind)
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(4), is_error));
    }

    pub fn tick(&mut self) {
        if let Some((_, exp, _)) = &self.toast {
            if Instant::now() >= *exp {
                self.toast = None;
            }
        }
        if let Some(dur) = self.speed.duration() {
            if self.last_refresh.elapsed() >= dur {
                self.refresh_now();
            }
        }
    }

    pub fn refresh_now(&mut self) {
        self.collector.update();
        self.last_refresh = Instant::now();
        self.rebuild_process_rows();
    }

    pub fn perf_resources(&self) -> Vec<PerfResource> {
        let mut list = vec![PerfResource::Cpu, PerfResource::Memory];
        // Show GPUs & primary disk/network near the top so key hardware is visible without scrolling
        for i in 0..self.collector.gpu.gpus.len() {
            list.push(PerfResource::Gpu(i));
        }
        if !self.collector.disks.disks.is_empty() {
            list.push(PerfResource::Disk(0));
        }
        if !self.collector.network.interfaces.is_empty() {
            list.push(PerfResource::Network(0));
        }
        for i in 1..self.collector.disks.disks.len() {
            list.push(PerfResource::Disk(i));
        }
        for i in 1..self.collector.network.interfaces.len() {
            list.push(PerfResource::Network(i));
        }
        list
    }

    pub fn rebuild_process_rows(&mut self) {
        let mut rows = Vec::new();

        if self.grouped_mode {
            let groups = self.collector.processes.build_groups(&self.search_query);
            let mut by_cat: [Vec<ProcessGroup>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            for g in groups {
                match g.category {
                    ProcessCategory::App => by_cat[0].push(g),
                    ProcessCategory::Background => by_cat[1].push(g),
                    ProcessCategory::System => by_cat[2].push(g),
                }
            }

            let cats = [
                ProcessCategory::App,
                ProcessCategory::Background,
                ProcessCategory::System,
            ];
            for (idx, mut list) in by_cat.into_iter().enumerate() {
                if list.is_empty() {
                    continue;
                }
                self.sort_groups(&mut list);
                rows.push(ProcessRow::CategoryHeader(cats[idx], list.len()));
                for g in list {
                    let expanded = self.expanded_groups.contains(&g.group_key);
                    let count = g.members.len();
                    let primary_pid = g.members.first().map(|m| m.pid).unwrap_or(0);
                    let all_pids: Vec<i32> = g.members.iter().map(|m| m.pid).collect();
                    rows.push(ProcessRow::Group {
                        group_key: g.group_key.clone(),
                        display_name: g.display_name,
                        count,
                        expanded,
                        cpu_percent: g.cpu_percent,
                        mem_rss_bytes: g.mem_rss_bytes,
                        mem_percent: g.mem_percent,
                        disk_total_sec: g.disk_total_sec,
                        gpu_vram_bytes: g.gpu_vram_bytes,
                        primary_pid,
                        all_pids,
                    });
                    if expanded && count > 1 {
                        for m in g.members {
                            rows.push(ProcessRow::Child { info: m });
                        }
                    }
                }
            }
        } else {
            let mut list = self.filtered_flat_processes();
            self.sort_flat_processes(&mut list, self.proc_sort_col, self.proc_sort_desc);
            for p in list {
                rows.push(ProcessRow::Flat { info: p });
            }
        }

        self.cached_proc_rows = rows;
        self.clamp_proc_selection();
    }

    fn sort_groups(&self, list: &mut [ProcessGroup]) {
        let desc = self.proc_sort_desc;
        list.sort_by(|a, b| {
            let ord = match self.proc_sort_col {
                SortCol::Name => a
                    .display_name
                    .to_lowercase()
                    .cmp(&b.display_name.to_lowercase()),
                SortCol::Cpu => a
                    .cpu_percent
                    .partial_cmp(&b.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortCol::Memory => a.mem_rss_bytes.cmp(&b.mem_rss_bytes),
                SortCol::Disk => a
                    .disk_total_sec
                    .partial_cmp(&b.disk_total_sec)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortCol::Gpu => a.gpu_vram_bytes.cmp(&b.gpu_vram_bytes),
                _ => a
                    .cpu_percent
                    .partial_cmp(&b.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            let primary = if desc { ord.reverse() } else { ord };
            primary.then(b.mem_rss_bytes.cmp(&a.mem_rss_bytes))
        });
    }

    pub fn filtered_flat_processes(&self) -> Vec<ProcessInfo> {
        let q = self.search_query.trim().to_lowercase();
        self.collector
            .processes
            .processes
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.cmdline.to_lowercase().contains(&q)
                    || p.pid.to_string().contains(&q)
                    || p.user.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    pub fn details_processes(&self) -> Vec<ProcessInfo> {
        let mut list = self.filtered_flat_processes();
        self.sort_flat_processes(&mut list, self.details_sort_col, self.details_sort_desc);
        list
    }

    fn sort_flat_processes(&self, list: &mut [ProcessInfo], col: SortCol, desc: bool) {
        list.sort_by(|a, b| {
            let ord = match col {
                SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortCol::Pid => a.pid.cmp(&b.pid),
                SortCol::User => a.user.cmp(&b.user),
                SortCol::Cpu => a
                    .cpu_percent
                    .partial_cmp(&b.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortCol::Memory => a.mem_rss_bytes.cmp(&b.mem_rss_bytes),
                SortCol::Disk => a
                    .disk_total_sec
                    .partial_cmp(&b.disk_total_sec)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortCol::Gpu => a.gpu_vram_bytes.cmp(&b.gpu_vram_bytes),
                SortCol::Threads => a.threads.cmp(&b.threads),
                SortCol::Nice => a.nice.cmp(&b.nice),
            };
            let primary = if desc { ord.reverse() } else { ord };
            primary.then(b.mem_rss_bytes.cmp(&a.mem_rss_bytes))
        });
    }

    pub fn overall_top_groups(&self) -> Vec<ProcessGroup> {
        let mut groups = self.collector.processes.build_groups(&self.search_query);
        groups.sort_by(|a, b| {
            b.cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.mem_rss_bytes.cmp(&a.mem_rss_bytes))
        });
        groups.truncate(20);
        groups
    }

    pub fn filtered_services(&self) -> Vec<ServiceInfo> {
        let q = self.search_query.trim().to_lowercase();
        self.collector
            .services
            .list(self.service_scope)
            .iter()
            .filter(|s| {
                q.is_empty()
                    || s.name.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.sub_state.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    fn clamp_proc_selection(&mut self) {
        if self.cached_proc_rows.is_empty() {
            self.proc_selected = 0;
            return;
        }
        if self.proc_selected >= self.cached_proc_rows.len() {
            self.proc_selected = self.cached_proc_rows.len() - 1;
        }
        if !self.cached_proc_rows[self.proc_selected].is_selectable() {
            // Find nearest selectable row
            if let Some(pos) = self.cached_proc_rows[self.proc_selected..]
                .iter()
                .position(|r| r.is_selectable())
            {
                self.proc_selected += pos;
            } else if let Some(pos) = self.cached_proc_rows[..self.proc_selected]
                .iter()
                .rposition(|r| r.is_selectable())
            {
                self.proc_selected = pos;
            }
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        match self.tab {
            Tab::Overall => {
                let len = self.overall_top_groups().len();
                if len == 0 {
                    self.overall_selected = 0;
                    return;
                }
                let next = (self.overall_selected as isize + delta).clamp(0, len as isize - 1);
                self.overall_selected = next as usize;
            }
            Tab::Processes => {
                if self.cached_proc_rows.is_empty() {
                    return;
                }
                let len = self.cached_proc_rows.len() as isize;
                let step = if delta >= 0 { 1 } else { -1 };
                let count = delta.unsigned_abs();
                let mut idx = self.proc_selected as isize;
                for _ in 0..count {
                    let mut next = (idx + step).clamp(0, len - 1);
                    while next > 0
                        && next < len - 1
                        && !self.cached_proc_rows[next as usize].is_selectable()
                    {
                        next += step;
                    }
                    if self.cached_proc_rows[next as usize].is_selectable() {
                        idx = next;
                    }
                }
                self.proc_selected = idx as usize;
            }
            Tab::Performance => {
                let res = self.perf_resources();
                if res.is_empty() {
                    return;
                }
                let cur = res
                    .iter()
                    .position(|r| *r == self.perf_selected)
                    .unwrap_or(0) as isize;
                let next = (cur + delta).clamp(0, res.len() as isize - 1) as usize;
                self.perf_selected = res[next];
            }
            Tab::Services => {
                let len = self.filtered_services().len();
                if len == 0 {
                    self.service_selected = 0;
                    return;
                }
                let next = (self.service_selected as isize + delta).clamp(0, len as isize - 1);
                self.service_selected = next as usize;
            }
            Tab::Details => {
                let len = self.details_processes().len();
                if len == 0 {
                    self.details_selected = 0;
                    return;
                }
                let next = (self.details_selected as isize + delta).clamp(0, len as isize - 1);
                self.details_selected = next as usize;
            }
        }
    }

    pub fn toggle_sort(&mut self, col: SortCol) {
        match self.tab {
            Tab::Processes => {
                if self.proc_sort_col == col {
                    self.proc_sort_desc = !self.proc_sort_desc;
                } else {
                    self.proc_sort_col = col;
                    self.proc_sort_desc = col != SortCol::Name;
                }
                self.rebuild_process_rows();
            }
            Tab::Details => {
                if self.details_sort_col == col {
                    self.details_sort_desc = !self.details_sort_desc;
                } else {
                    self.details_sort_col = col;
                    self.details_sort_desc = !matches!(col, SortCol::Name | SortCol::Pid | SortCol::User);
                }
            }
            _ => {}
        }
    }

    pub fn open_end_task_modal(&mut self) {
        match self.tab {
            Tab::Overall => {
                let groups = self.overall_top_groups();
                if let Some(g) = groups.get(self.overall_selected) {
                    let pids: Vec<i32> = g.members.iter().map(|m| m.pid).collect();
                    let label = if g.members.len() > 1 {
                        format!("{} ({} processes)", g.display_name, g.members.len())
                    } else {
                        format!("{} (PID {})", g.display_name, pids[0])
                    };
                    self.modal = Some(Modal::ConfirmKill {
                        pids,
                        label,
                        selected_btn: 0,
                    });
                }
            }
            Tab::Processes => {
                let Some(row) = self.cached_proc_rows.get(self.proc_selected) else {
                    return;
                };
                match row {
                    ProcessRow::Group {
                        display_name,
                        count,
                        all_pids,
                        ..
                    } => {
                        let label = if *count > 1 {
                            format!("{} ({} processes)", display_name, count)
                        } else {
                            format!("{} (PID {})", display_name, all_pids[0])
                        };
                        self.modal = Some(Modal::ConfirmKill {
                            pids: all_pids.clone(),
                            label,
                            selected_btn: 0,
                        });
                    }
                    ProcessRow::Child { info } | ProcessRow::Flat { info } => {
                        self.modal = Some(Modal::ConfirmKill {
                            pids: vec![info.pid],
                            label: format!("{} (PID {})", info.name, info.pid),
                            selected_btn: 0,
                        });
                    }
                    ProcessRow::CategoryHeader(_, _) => {}
                }
            }
            Tab::Details => {
                let list = self.details_processes();
                if let Some(p) = list.get(self.details_selected) {
                    self.modal = Some(Modal::ConfirmKill {
                        pids: vec![p.pid],
                        label: format!("{} (PID {})", p.name, p.pid),
                        selected_btn: 0,
                    });
                }
            }
            _ => {}
        }
    }

    pub fn execute_kill(&mut self, pids: &[i32], force: bool) {
        let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
        let sig_name = if force { "SIGKILL" } else { "SIGTERM" };
        let mut ok_count = 0usize;
        let mut last_err = None;
        for &pid in pids {
            match send_signal(pid, sig) {
                Ok(()) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }
        if ok_count > 0 && last_err.is_none() {
            self.set_toast(
                format!("Sent {} to {} process(es)", sig_name, ok_count),
                false,
            );
        } else if let Some(err) = last_err {
            self.set_toast(err, true);
        }
        self.refresh_now();
    }

    pub fn activate_selected(&mut self) {
        match self.tab {
            Tab::Overall => {
                let groups = self.overall_top_groups();
                if let Some(g) = groups.get(self.overall_selected) {
                    if let Some(m) = g.members.first() {
                        if let Some(detail) = self.collector.processes.inspect_pid(m.pid) {
                            self.modal = Some(Modal::ProcessDetail(detail));
                        }
                    }
                }
            }
            Tab::Processes => {
                let Some(row) = self.cached_proc_rows.get(self.proc_selected).cloned() else {
                    return;
                };
                match row {
                    ProcessRow::Group {
                        group_key,
                        count,
                        primary_pid,
                        ..
                    } => {
                        if count > 1 {
                            if !self.expanded_groups.remove(&group_key) {
                                self.expanded_groups.insert(group_key);
                            }
                            self.rebuild_process_rows();
                        } else if let Some(detail) = self.collector.processes.inspect_pid(primary_pid) {
                            self.modal = Some(Modal::ProcessDetail(detail));
                        }
                    }
                    ProcessRow::Child { info } | ProcessRow::Flat { info } => {
                        if let Some(detail) = self.collector.processes.inspect_pid(info.pid) {
                            self.modal = Some(Modal::ProcessDetail(detail));
                        }
                    }
                    ProcessRow::CategoryHeader(_, _) => {}
                }
            }
            Tab::Details => {
                let list = self.details_processes();
                if let Some(p) = list.get(self.details_selected) {
                    if let Some(detail) = self.collector.processes.inspect_pid(p.pid) {
                        self.modal = Some(Modal::ProcessDetail(detail));
                    }
                }
            }
            Tab::Services => {
                let list = self.filtered_services();
                if let Some(svc) = list.get(self.service_selected) {
                    let status_text = query_service_status(&svc.name, self.service_scope);
                    self.modal = Some(Modal::ServiceDetail {
                        name: svc.name.clone(),
                        scope: self.service_scope,
                        status_text,
                    });
                }
            }
            Tab::Performance => {
                if self.perf_selected == PerfResource::Cpu {
                    self.toggle_cpu_mode();
                }
            }
        }
    }

    pub fn inspect_selected_process(&mut self) {
        let pid = match self.tab {
            Tab::Overall => self
                .overall_top_groups()
                .get(self.overall_selected)
                .and_then(|g| g.members.first().map(|m| m.pid)),
            Tab::Processes => self
                .cached_proc_rows
                .get(self.proc_selected)
                .and_then(|r| r.primary_pid()),
            Tab::Details => self
                .details_processes()
                .get(self.details_selected)
                .map(|p| p.pid),
            _ => None,
        };
        if let Some(pid) = pid {
            if let Some(detail) = self.collector.processes.inspect_pid(pid) {
                self.modal = Some(Modal::ProcessDetail(detail));
            }
        }
    }

    pub fn renice_selected(&mut self, delta: i32) {
        let target = match self.tab {
            Tab::Details => self
                .details_processes()
                .get(self.details_selected)
                .map(|p| (p.pid, p.nice)),
            Tab::Processes => self
                .cached_proc_rows
                .get(self.proc_selected)
                .and_then(|r| r.primary_pid())
                .and_then(|pid| {
                    self.collector
                        .processes
                        .processes
                        .iter()
                        .find(|p| p.pid == pid)
                        .map(|p| (p.pid, p.nice))
                }),
            _ => None,
        };
        if let Some((pid, cur_nice)) = target {
            match adjust_nice(pid, cur_nice + delta) {
                Ok(()) => {
                    self.set_toast(format!("Set PID {} nice to {}", pid, (cur_nice + delta).clamp(-20, 19)), false);
                    self.refresh_now();
                }
                Err(e) => self.set_toast(e, true),
            }
        }
    }

    pub fn service_action(&mut self, action: &str) {
        let list = self.filtered_services();
        if let Some(svc) = list.get(self.service_selected) {
            match run_service_action(&svc.name, self.service_scope, action) {
                Ok(msg) => {
                    self.set_toast(msg, false);
                    self.collector.services.force_refresh();
                }
                Err(e) => self.set_toast(e, true),
            }
        }
    }

    pub fn toggle_cpu_mode(&mut self) {
        self.cpu_graph_mode = match self.cpu_graph_mode {
            CpuGraphMode::Overall => CpuGraphMode::LogicalProcessors,
            CpuGraphMode::LogicalProcessors => CpuGraphMode::Overall,
        };
    }

    pub fn handle_top_action(&mut self, action: TopAction) {
        match action {
            TopAction::EndTask => self.open_end_task_modal(),
            TopAction::ToggleGroup => {
                self.grouped_mode = !self.grouped_mode;
                self.rebuild_process_rows();
            }
            TopAction::ToggleCpuMode => self.toggle_cpu_mode(),
            TopAction::ToggleServiceScope => {
                self.service_scope = match self.service_scope {
                    ServiceScope::System => ServiceScope::User,
                    ServiceScope::User => ServiceScope::System,
                };
                self.service_selected = 0;
                self.service_scroll = 0;
            }
            TopAction::CycleSpeed => {
                self.speed = self.speed.next();
                self.set_toast(format!("Update speed: {}", self.speed.label()), false);
            }
            TopAction::CycleTheme => {
                self.cycle_theme();
            }
            TopAction::ShowHelp => {
                self.modal = Some(Modal::Help);
            }
        }
    }

    pub fn cycle_theme(&mut self) {
        self.theme_kind = self.theme_kind.next();
        self.save_config();
        self.set_toast(format!("Theme: {}", self.theme_kind.name()), false);
    }

    pub fn save_config(&self) {
        Config {
            theme: self.theme_kind,
        }
        .save();
    }
}
