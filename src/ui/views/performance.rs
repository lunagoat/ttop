use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use crate::app::{App, CpuGraphMode, PerfResource};
use crate::ui::theme::Theme;
use crate::ui::views::processes::{draw_scrollbar, truncate_str};
use crate::ui::widgets::area_graph::{AreaGraph, CompositionBar, MiniSparkline};
use crate::util::{format_bytes, format_rate_bits, format_rate_bytes, format_uptime};

pub fn render_performance(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();

    let sidebar_w = if area.width >= 100 { 30 } else { 25 };
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(sidebar_w), Constraint::Min(40)])
        .spacing(1)
        .split(area);

    render_resource_sidebar(app, chunks[0], buf, &theme);
    render_resource_detail(app, chunks[1], buf, &theme);
}

fn render_resource_sidebar(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);

    app.hit_areas.perf_cards.clear();
    let resources = app.perf_resources();
    let card_h: u16 = 4;
    let visible_cards = (inner.height / card_h).max(1) as usize;

    let sel_idx = resources
        .iter()
        .position(|r| *r == app.perf_selected)
        .unwrap_or(0);
    if sel_idx < app.perf_sidebar_scroll {
        app.perf_sidebar_scroll = sel_idx;
    } else if sel_idx >= app.perf_sidebar_scroll + visible_cards {
        app.perf_sidebar_scroll = sel_idx + 1 - visible_cards;
    }

    for (slot, res) in resources
        .iter()
        .skip(app.perf_sidebar_scroll)
        .take(visible_cards)
        .enumerate()
    {
        let card_rect = Rect::new(
            inner.x,
            inner.y + slot as u16 * card_h,
            inner.width,
            card_h,
        );
        app.hit_areas.perf_cards.push((card_rect, *res));
        let selected = *res == app.perf_selected;

        let card_bg = if selected {
            theme.selected_bg
        } else {
            theme.surface
        };
        for y in card_rect.y..card_rect.y + card_rect.height {
            for x in card_rect.x..card_rect.x + card_rect.width {
                buf[(x, y)].set_bg(card_bg).set_char(' ');
            }
        }

        // Gather card metadata
        let (title, line1, line2, data, max_val, line_col, fill_col) = match *res {
            PerfResource::Cpu => {
                let m = &app.collector.cpu.metrics;
                (
                    "CPU".to_string(),
                    format!("{:.0}%  {:.2} GHz", m.total_percent, m.avg_mhz / 1000.0),
                    m.temp_celsius
                        .map(|t| format!("{:.0}°C · {} cores", t, m.info.logical_cores))
                        .unwrap_or_else(|| format!("{} cores", m.info.logical_cores)),
                    m.history.to_vec(),
                    100.0,
                    theme.cpu_line,
                    theme.cpu_fill,
                )
            }
            PerfResource::Memory => {
                let m = &app.collector.memory.metrics;
                (
                    "Memory".to_string(),
                    format!(
                        "{}/{} ({:.0}%)",
                        format_bytes(m.used_bytes),
                        format_bytes(m.total_bytes),
                        m.percent
                    ),
                    if m.zram.present {
                        format!("ZRAM {:.1}x compr", m.zram.ratio())
                    } else {
                        format!("Avail {}", format_bytes(m.available_bytes))
                    },
                    m.history.to_vec(),
                    100.0,
                    theme.mem_line,
                    theme.mem_fill,
                )
            }
            PerfResource::Disk(i) => {
                let d = &app.collector.disks.disks[i];
                (
                    format!("Disk {} ({})", i, d.name),
                    format!("{} · {:.0}%", d.disk_type, d.active_percent),
                    format!(
                        "R {} W {}",
                        format_rate_bytes(d.read_bytes_sec),
                        format_rate_bytes(d.write_bytes_sec)
                    ),
                    d.active_history.to_vec(),
                    100.0,
                    theme.disk_line,
                    theme.disk_fill,
                )
            }
            PerfResource::Network(i) => {
                let n = &app.collector.network.interfaces[i];
                let peak = n
                    .rx_history
                    .max_value()
                    .max(n.tx_history.max_value())
                    .max(100_000.0);
                (
                    n.display_label.clone(),
                    if n.is_up {
                        format!(
                            "↓ {} ↑ {}",
                            format_rate_bits(n.rx_bytes_sec),
                            format_rate_bits(n.tx_bytes_sec)
                        )
                    } else {
                        "Disconnected".to_string()
                    },
                    n.ipv4.clone(),
                    n.rx_history.to_vec(),
                    peak,
                    theme.net_rx_line,
                    theme.net_rx_fill,
                )
            }
            PerfResource::Gpu(i) => {
                let g = &app.collector.gpu.gpus[i];
                (
                    format!("GPU {}", i),
                    format!("{:.0}% ({:.0}°C)", g.util_percent, g.temp_celsius),
                    truncate_str(&g.name, 16),
                    g.util_history.to_vec(),
                    100.0,
                    theme.gpu_line,
                    theme.gpu_fill,
                )
            }
        };

        // Windows 11 selection pill on left edge
        if selected {
            for dy in 0..3 {
                buf[(card_rect.x, card_rect.y + dy)]
                    .set_char('┃')
                    .set_fg(line_col)
                    .set_bg(card_bg);
            }
        }

        // Mini sparkline box on the left of the card (7 cols x 3 rows)
        let spark_w = 7u16.min(card_rect.width.saturating_sub(12));
        if spark_w >= 5 {
            let spark_box = Rect::new(card_rect.x + 1, card_rect.y, spark_w, 3);
            let spark_bg = if selected {
                theme.surface
            } else {
                theme.bg
            };
            MiniSparkline {
                data: &data,
                max_value: max_val,
                line_color: line_col,
                fill_color: fill_col,
                bg_color: spark_bg,
            }
            .render(spark_box, buf);
        }

        // Text labels to the right of sparkline
        let text_x = card_rect.x + 1 + spark_w + 1;
        let text_w = (card_rect.x + card_rect.width).saturating_sub(text_x + 1) as usize;
        if text_w > 3 {
            buf.set_string(
                text_x,
                card_rect.y,
                truncate_str(&title, text_w),
                Style::default()
                    .fg(theme.text)
                    .bg(card_bg)
                    .add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                text_x,
                card_rect.y + 1,
                truncate_str(&line1, text_w),
                Style::default().fg(if selected { line_col } else { theme.text_muted }).bg(card_bg),
            );
            buf.set_string(
                text_x,
                card_rect.y + 2,
                truncate_str(&line2, text_w),
                Style::default().fg(theme.text_dim).bg(card_bg),
            );
        }

        // Subtle card separator line at bottom of card
        if slot + 1 < visible_cards {
            let sy = card_rect.y + 3;
            for cx in (card_rect.x + 1)..(card_rect.x + card_rect.width.saturating_sub(1)) {
                buf[(cx, sy)]
                    .set_char('─')
                    .set_fg(theme.border)
                    .set_bg(theme.surface);
            }
        }
    }

    if resources.len() > visible_cards {
        draw_scrollbar(
            buf,
            inner,
            app.perf_sidebar_scroll,
            resources.len(),
            visible_cards,
            theme.border,
            theme.accent,
        );
    }
}

fn render_resource_detail(app: &App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);

    if inner.width < 30 || inner.height < 12 {
        return;
    }

    match app.perf_selected {
        PerfResource::Cpu => render_cpu_detail(app, inner, buf, theme),
        PerfResource::Memory => render_memory_detail(app, inner, buf, theme),
        PerfResource::Disk(i) => {
            if i < app.collector.disks.disks.len() {
                render_disk_detail(app, i, inner, buf, theme);
            }
        }
        PerfResource::Network(i) => {
            if i < app.collector.network.interfaces.len() {
                render_network_detail(app, i, inner, buf, theme);
            }
        }
        PerfResource::Gpu(i) => {
            if i < app.collector.gpu.gpus.len() {
                render_gpu_detail(app, i, inner, buf, theme);
            }
        }
    }
}

fn draw_perf_header(
    buf: &mut Buffer,
    area: Rect,
    title: &str,
    model: &str,
    accent: Color,
    theme: &Theme,
) {
    buf.set_string(
        area.x + 1,
        area.y,
        title,
        Style::default()
            .fg(theme.text)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );

    let max_model = area.width.saturating_sub(title.len() as u16 + 4) as usize;
    let model_shown = truncate_str(model, max_model);
    let mx = (area.x + area.width).saturating_sub(model_shown.len() as u16 + 1);
    buf.set_string(
        mx,
        area.y,
        model_shown,
        Style::default().fg(accent).bg(theme.surface),
    );
}

fn render_cpu_detail(app: &App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let m = &app.collector.cpu.metrics;

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Title + model
            Constraint::Min(10),   // Main graph or logical core grid
            Constraint::Length(1), // Axis footer
            Constraint::Length(9), // Bottom stats grid
        ])
        .split(area);

    let mode_hint = match app.cpu_graph_mode {
        CpuGraphMode::Overall => "CPU",
        CpuGraphMode::LogicalProcessors => "CPU · Logical processors",
    };
    draw_perf_header(buf, chunks[0], mode_hint, &m.info.model_name, theme.cpu_line, theme);

    match app.cpu_graph_mode {
        CpuGraphMode::Overall => {
            let graph_block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Plain)
                .border_style(Style::default().fg(theme.cpu_fill))
                .style(Style::default().bg(theme.bg));
            let g_inner = graph_block.inner(chunks[1]);
            graph_block.render(chunks[1], buf);

            let data = m.history.to_vec();
            AreaGraph::new(&data, 100.0, theme.cpu_line, theme.cpu_fill)
                .grid(true, theme.grid_line)
                .bg(theme.bg)
                .labels(
                    Some("% Utilization".to_string()),
                    Some("100%".to_string()),
                    theme.text_dim,
                )
                .render(g_inner, buf);
        }
        CpuGraphMode::LogicalProcessors => {
            render_logical_cpu_grid(app, chunks[1], buf, theme);
        }
    }

    // Time axis
    draw_time_axis(buf, chunks[2], "60 seconds", "0", theme);

    // Bottom Windows Task Manager 2-column stats grid
    let stats_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(chunks[3]);

    let left_metrics = [
        ("Utilization", format!("{:.1}%", m.total_percent), Some(theme.cpu_line)),
        ("Speed", format!("{:.2} GHz", m.avg_mhz / 1000.0), None),
        ("Processes", m.process_count.to_string(), None),
        ("Threads", m.thread_count.to_string(), None),
        ("Handles (FDs)", m.open_fds.to_string(), None),
        ("Up time", format_uptime(m.uptime_secs), None),
        (
            "Temperature",
            m.temp_celsius
                .map(|t| format!("{:.1} °C", t))
                .unwrap_or_else(|| "N/A".to_string()),
            m.temp_celsius.map(|t| {
                if t >= 82.0 {
                    theme.danger
                } else if t >= 68.0 {
                    theme.warn
                } else {
                    theme.ok
                }
            }),
        ),
        (
            "Load avg",
            format!("{:.2}  {:.2}  {:.2}", m.load_avg.0, m.load_avg.1, m.load_avg.2),
            None,
        ),
    ];
    draw_big_kv_grid(buf, stats_cols[0], &left_metrics, theme);

    let right_specs = [
        ("Max speed:", format!("{:.2} GHz", m.info.max_mhz / 1000.0)),
        ("Sockets:", m.info.sockets.to_string()),
        (
            "Cores / Logical:",
            format!("{} / {}", m.info.physical_cores, m.info.logical_cores),
        ),
        ("Virtualization:", m.info.virtualization.clone()),
        (
            "Caches (L1/L2/L3):",
            format!("{} / {} / {}", m.info.l1_cache, m.info.l2_cache, m.info.l3_cache),
        ),
        ("Kernel:", m.info.kernel_version.clone()),
        ("Scheduler:", m.scheduler.clone()),
        ("Governor:", m.governor.clone()),
    ];
    draw_spec_list(buf, stats_cols[1], &right_specs, theme);
}

fn render_logical_cpu_grid(app: &App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let m = &app.collector.cpu.metrics;
    let n = m.per_core_history.len();
    if n == 0 {
        return;
    }

    // Choose balanced columns x rows grid (e.g., 20 cores -> 5x4, 16 -> 4x4, 12 -> 4x3, 8 -> 4x2)
    let cols = if n >= 24 {
        6
    } else if n >= 15 {
        5
    } else if n >= 8 {
        4
    } else if n >= 4 {
        2
    } else {
        n
    };
    let rows = (n + cols - 1) / cols;

    let row_constraints = vec![Constraint::Ratio(1, rows as u32); rows];
    let row_rects = Layout::default()
        .direction(Direction::Vertical)
        .constraints(row_constraints)
        .split(area);

    for r in 0..rows {
        let col_constraints = vec![Constraint::Ratio(1, cols as u32); cols];
        let col_rects = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(col_constraints)
            .split(row_rects[r]);

        for c in 0..cols {
            let idx = r * cols + c;
            if idx >= n {
                break;
            }
            let cell_rect = col_rects[c];
            let block = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Plain)
                .border_style(Style::default().fg(theme.cpu_fill))
                .style(Style::default().bg(theme.bg));
            let inner = block.inner(cell_rect);
            block.render(cell_rect, buf);

            let pct = m.per_core_percent.get(idx).copied().unwrap_or(0.0);
            let data = m.per_core_history[idx].to_vec();
            AreaGraph::new(&data, 100.0, theme.cpu_line, theme.cpu_fill)
                .grid(false, theme.grid_line)
                .bg(theme.bg)
                .labels(
                    Some(format!("C{}", idx)),
                    Some(format!("{:.0}%", pct)),
                    if pct >= 70.0 {
                        theme.warn
                    } else {
                        theme.text_muted
                    },
                )
                .render(inner, buf);
        }
    }
}

fn render_memory_detail(app: &App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let m = &app.collector.memory.metrics;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Title
            Constraint::Min(8),    // Main RAM area graph
            Constraint::Length(1), // Axis
            Constraint::Length(4), // Windows-style Memory Composition Bar
            Constraint::Length(8), // Stats grid
        ])
        .split(area);

    draw_perf_header(
        buf,
        chunks[0],
        "Memory",
        &format!("{} Total RAM", format_bytes(m.total_bytes)),
        theme.mem_line,
        theme,
    );

    let graph_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(theme.mem_fill))
        .style(Style::default().bg(theme.bg));
    let g_inner = graph_block.inner(chunks[1]);
    graph_block.render(chunks[1], buf);

    let data = m.history.to_vec();
    AreaGraph::new(&data, 100.0, theme.mem_line, theme.mem_fill)
        .grid(true, theme.grid_line)
        .bg(theme.bg)
        .labels(
            Some("Memory usage".to_string()),
            Some(format_bytes(m.total_bytes)),
            theme.text_dim,
        )
        .render(g_inner, buf);

    draw_time_axis(buf, chunks[2], "60 seconds", "0", theme);

    // Memory Composition Bar (just like Windows Task Manager!)
    let comp_area = chunks[3];
    buf.set_string(
        comp_area.x + 1,
        comp_area.y,
        "Memory composition",
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
    let bar_rect = Rect::new(
        comp_area.x + 1,
        comp_area.y + 1,
        comp_area.width.saturating_sub(2),
        1,
    );
    let standby = m.cached_bytes.saturating_add(m.buffers_bytes);
    CompositionBar {
        segments: &[
            (m.used_bytes as f64, theme.mem_line),
            (standby as f64, theme.mem_fill),
        ],
        total: m.total_bytes.max(1) as f64,
        empty_color: theme.border,
    }
    .render(bar_rect, buf);

    let legend = format!(
        "■ In use ({})   ■ Standby/Cache ({})   ░ Free ({})",
        format_bytes(m.used_bytes),
        format_bytes(standby),
        format_bytes(m.free_bytes)
    );
    buf.set_string(
        comp_area.x + 1,
        comp_area.y + 2,
        truncate_str(&legend, comp_area.width.saturating_sub(2) as usize),
        Style::default().fg(theme.text_dim).bg(theme.surface),
    );

    // Bottom stats
    let stats_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .split(chunks[4]);

    let left = [
        (
            "In use",
            format!("{} ({:.1}%)", format_bytes(m.used_bytes), m.percent),
            Some(theme.mem_line),
        ),
        ("Available", format_bytes(m.available_bytes), None),
        (
            "Committed",
            format!(
                "{} / {}",
                format_bytes(m.committed_bytes),
                format_bytes(m.commit_limit_bytes)
            ),
            None,
        ),
        ("Cached", format_bytes(m.cached_bytes), None),
        ("Buffers", format_bytes(m.buffers_bytes), None),
        ("Shared (Shmem)", format_bytes(m.shmem_bytes), None),
    ];
    draw_big_kv_grid(buf, stats_cols[0], &left, theme);

    let mut right = vec![
        ("Total physical:", format_bytes(m.total_bytes)),
        (
            "Swap used:",
            format!(
                "{} / {}",
                format_bytes(m.swap_used_bytes),
                format_bytes(m.swap_total_bytes)
            ),
        ),
        ("Slab reclaimable:", format_bytes(m.slab_reclaimable_bytes)),
        ("Dirty pages:", format_bytes(m.dirty_bytes)),
    ];
    if m.zram.present {
        right.push((
            "ZRAM stored:",
            format!(
                "{} → {}",
                format_bytes(m.zram.orig_data_bytes),
                format_bytes(m.zram.compr_data_bytes)
            ),
        ));
        right.push(("ZRAM ratio:", format!("{:.2}x (CachyOS zram0)", m.zram.ratio())));
    }
    draw_spec_list(buf, stats_cols[1], &right, theme);
}

fn render_disk_detail(app: &App, idx: usize, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let d = &app.collector.disks.disks[idx];
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(7),
            Constraint::Length(1),
            Constraint::Length(6),
            Constraint::Length(7),
        ])
        .split(area);

    draw_perf_header(
        buf,
        chunks[0],
        &format!("Disk {} ({})", idx, d.name),
        &d.model,
        theme.disk_line,
        theme,
    );

    // Top graph: Active Time %
    let block1 = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(theme.disk_fill))
        .style(Style::default().bg(theme.bg));
    let inner1 = block1.inner(chunks[1]);
    block1.render(chunks[1], buf);

    let act_data = d.active_history.to_vec();
    AreaGraph::new(&act_data, 100.0, theme.disk_line, theme.disk_fill)
        .grid(true, theme.grid_line)
        .bg(theme.bg)
        .labels(
            Some("Active time".to_string()),
            Some("100%".to_string()),
            theme.text_dim,
        )
        .render(inner1, buf);

    draw_time_axis(buf, chunks[2], "60 seconds", "0", theme);

    // Second graph: Disk transfer rate (Read solid + Write dashed)
    let block2 = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(theme.disk_fill))
        .style(Style::default().bg(theme.bg));
    let inner2 = block2.inner(chunks[3]);
    block2.render(chunks[3], buf);

    let r_data = d.read_history.to_vec();
    let w_data = d.write_history.to_vec();
    let max_rate = d
        .read_history
        .max_value()
        .max(d.write_history.max_value())
        .max(1024.0 * 1024.0);
    AreaGraph::new(&r_data, max_rate, theme.disk_line, theme.disk_fill)
        .secondary(&w_data, theme.warn)
        .grid(true, theme.grid_line)
        .bg(theme.bg)
        .labels(
            Some("Read (solid) / Write (dashed)".to_string()),
            Some(format_rate_bytes(max_rate)),
            theme.text_dim,
        )
        .render(inner2, buf);

    let stats_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[4]);

    let left = [
        ("Active time", format!("{:.0}%", d.active_percent), Some(theme.disk_line)),
        ("Read speed", format_rate_bytes(d.read_bytes_sec), None),
        ("Write speed", format_rate_bytes(d.write_bytes_sec), Some(theme.warn)),
        (
            "Temperature",
            d.temp_celsius
                .map(|t| format!("{:.1} °C", t))
                .unwrap_or_else(|| "N/A".to_string()),
            None,
        ),
    ];
    draw_big_kv_grid(buf, stats_cols[0], &left, theme);

    let right = [
        ("Capacity:", format_bytes(d.capacity_bytes)),
        ("Type:", d.disk_type.clone()),
        ("Device:", format!("/dev/{}", d.name)),
        ("Mounts:", d.mount_points.clone()),
    ];
    draw_spec_list(buf, stats_cols[1], &right, theme);
}

fn render_network_detail(app: &App, idx: usize, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let n = &app.collector.network.interfaces[idx];
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(10),
            Constraint::Length(1),
            Constraint::Length(8),
        ])
        .split(area);

    draw_perf_header(
        buf,
        chunks[0],
        &n.display_label,
        &format!("{} · {}", n.conn_type, if n.is_up { "Connected" } else { "Down" }),
        theme.net_rx_line,
        theme,
    );

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(theme.net_rx_fill))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(chunks[1]);
    block.render(chunks[1], buf);

    let rx = n.rx_history.to_vec();
    let tx = n.tx_history.to_vec();
    let peak_bits = n
        .rx_history
        .max_value()
        .max(n.tx_history.max_value());
    let scale_bits = nice_network_scale_bits(peak_bits);

    AreaGraph::new(&rx, scale_bits, theme.net_rx_line, theme.net_rx_fill)
        .secondary(&tx, theme.net_tx_line)
        .grid(true, theme.grid_line)
        .bg(theme.bg)
        .labels(
            Some("Receive (solid) · Send (dashed)".to_string()),
            Some(format_rate_bits(scale_bits / 8.0)),
            theme.text_dim,
        )
        .render(inner, buf);

    draw_time_axis(buf, chunks[2], "60 seconds", "0", theme);

    let stats_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(chunks[3]);

    let left = [
        ("Receive", format_rate_bits(n.rx_bytes_sec), Some(theme.net_rx_line)),
        ("Send", format_rate_bits(n.tx_bytes_sec), Some(theme.net_tx_line)),
        ("Total Rx", format_bytes(n.total_rx_bytes), None),
        ("Total Tx", format_bytes(n.total_tx_bytes), None),
    ];
    draw_big_kv_grid(buf, stats_cols[0], &left, theme);

    let right = [
        ("Adapter:", n.name.clone()),
        ("Connection type:", n.conn_type.clone()),
        ("IPv4 address:", n.ipv4.clone()),
        ("IPv6 address:", n.ipv6.clone()),
        (
            "Link state:",
            if n.is_up { "Up".to_string() } else { "Down".to_string() },
        ),
    ];
    draw_spec_list(buf, stats_cols[1], &right, theme);
}

fn render_gpu_detail(app: &App, idx: usize, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let g = &app.collector.gpu.gpus[idx];
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(4),
            Constraint::Length(8),
        ])
        .split(area);

    draw_perf_header(
        buf,
        chunks[0],
        &format!("GPU {}", g.index),
        &g.name,
        theme.gpu_line,
        theme,
    );

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(theme.gpu_fill))
        .style(Style::default().bg(theme.bg));
    let inner = block.inner(chunks[1]);
    block.render(chunks[1], buf);

    let data = g.util_history.to_vec();
    AreaGraph::new(&data, 100.0, theme.gpu_line, theme.gpu_fill)
        .grid(true, theme.grid_line)
        .bg(theme.bg)
        .labels(
            Some("3D / Compute".to_string()),
            Some("100%".to_string()),
            theme.text_dim,
        )
        .render(inner, buf);

    draw_time_axis(buf, chunks[2], "60 seconds", "0", theme);

    // Dedicated GPU Memory (VRAM) bar
    let vram_area = chunks[3];
    let vram_pct = if g.vram_total_bytes > 0 {
        g.vram_used_bytes as f64 / g.vram_total_bytes as f64 * 100.0
    } else {
        0.0
    };
    buf.set_string(
        vram_area.x + 1,
        vram_area.y,
        format!(
            "Dedicated GPU memory   {} / {} ({:.1}%)",
            format_bytes(g.vram_used_bytes),
            format_bytes(g.vram_total_bytes),
            vram_pct
        ),
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
    let bar_rect = Rect::new(
        vram_area.x + 1,
        vram_area.y + 1,
        vram_area.width.saturating_sub(2),
        1,
    );
    CompositionBar {
        segments: &[(g.vram_used_bytes as f64, theme.gpu_line)],
        total: g.vram_total_bytes.max(1) as f64,
        empty_color: theme.border,
    }
    .render(bar_rect, buf);

    let stats_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[4]);

    let temp_col = if g.temp_celsius >= 82.0 {
        theme.danger
    } else if g.temp_celsius >= 68.0 {
        theme.warn
    } else {
        theme.ok
    };
    let left = [
        ("Utilization", format!("{:.0}%", g.util_percent), Some(theme.gpu_line)),
        ("GPU Temperature", format!("{:.1} °C", g.temp_celsius), Some(temp_col)),
        (
            "Power draw",
            if g.power_limit_w > 0.0 {
                format!("{:.1} W / {:.0} W", g.power_draw_w, g.power_limit_w)
            } else {
                format!("{:.1} W", g.power_draw_w)
            },
            None,
        ),
        (
            "Dedicated VRAM",
            format!("{} / {}", format_bytes(g.vram_used_bytes), format_bytes(g.vram_total_bytes)),
            None,
        ),
    ];
    draw_big_kv_grid(buf, stats_cols[0], &left, theme);

    let right = [
        ("Vendor:", g.vendor.clone()),
        ("Driver version:", g.driver_version.clone()),
        ("Graphics clock:", format!("{} MHz", g.clock_graphics_mhz)),
        ("Memory clock:", format!("{} MHz", g.clock_memory_mhz)),
        (
            "Fan speed:",
            g.fan_percent
                .map(|f| format!("{}%", f))
                .unwrap_or_else(|| "N/A".to_string()),
        ),
        ("Memory ctrl util:", format!("{:.0}%", g.mem_util_percent)),
    ];
    draw_spec_list(buf, stats_cols[1], &right, theme);
}

fn draw_time_axis(buf: &mut Buffer, area: Rect, left: &str, right: &str, theme: &Theme) {
    buf.set_string(
        area.x + 1,
        area.y,
        left,
        Style::default().fg(theme.text_dim).bg(theme.surface),
    );
    let rx = (area.x + area.width).saturating_sub(right.len() as u16 + 1);
    buf.set_string(
        rx,
        area.y,
        right,
        Style::default().fg(theme.text_dim).bg(theme.surface),
    );
}

fn draw_big_kv_grid(
    buf: &mut Buffer,
    area: Rect,
    items: &[(&str, String, Option<Color>)],
    theme: &Theme,
) {
    let cols = 2usize;
    let col_w = (area.width / cols as u16).max(12);
    for (i, (label, value, color)) in items.iter().enumerate() {
        let r = i / cols;
        let c = i % cols;
        let y = area.y + (r as u16) * 2;
        if y + 1 >= area.y + area.height {
            break;
        }
        let x = area.x + 1 + (c as u16) * col_w;
        let avail = col_w.saturating_sub(2) as usize;
        buf.set_string(
            x,
            y,
            truncate_str(label, avail),
            Style::default().fg(theme.text_dim).bg(theme.surface),
        );
        buf.set_string(
            x,
            y + 1,
            truncate_str(value, avail),
            Style::default()
                .fg(color.unwrap_or(theme.text))
                .bg(theme.surface)
                .add_modifier(Modifier::BOLD),
        );
    }
}

fn draw_spec_list(buf: &mut Buffer, area: Rect, specs: &[(&str, String)], theme: &Theme) {
    let label_w = 18u16.min(area.width / 2);
    for (i, (label, val)) in specs.iter().enumerate() {
        let y = area.y + i as u16;
        if y >= area.y + area.height {
            break;
        }
        buf.set_string(
            area.x + 1,
            y,
            truncate_str(label, label_w as usize),
            Style::default().fg(theme.text_dim).bg(theme.surface),
        );
        let vx = area.x + 1 + label_w + 1;
        let vw = (area.x + area.width).saturating_sub(vx + 1) as usize;
        buf.set_string(
            vx,
            y,
            truncate_str(val, vw),
            Style::default().fg(theme.text).bg(theme.surface),
        );
    }
}

fn nice_network_scale_bits(peak: f64) -> f64 {
    let tiers = [
        100_000.0,         // 100 Kbps
        1_000_000.0,       // 1 Mbps
        10_000_000.0,      // 10 Mbps
        50_000_000.0,      // 50 Mbps
        100_000_000.0,     // 100 Mbps
        500_000_000.0,     // 500 Mbps
        1_000_000_000.0,   // 1 Gbps
        2_500_000_000.0,   // 2.5 Gbps
        10_000_000_000.0,  // 10 Gbps
    ];
    for t in tiers {
        if peak <= t {
            return t;
        }
    }
    peak * 1.2
}
