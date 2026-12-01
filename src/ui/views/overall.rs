use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, OverallCardTarget, PerfResource, Tab};
use crate::ui::theme::Theme;
use crate::ui::views::processes::truncate_str;
use crate::ui::widgets::area_graph::{AreaGraph, CompositionBar};
use crate::util::{format_bytes, format_bytes_short, format_rate_bits, format_rate_bytes, format_uptime};

pub fn render_overall(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();
    app.hit_areas.overall_cards.clear();
    app.hit_areas.table_headers.clear();

    if area.width < 54 || area.height < 16 {
        buf.set_string(
            area.x + 2,
            area.y + 1,
            "Enlarge window to view Overall dashboard",
            Style::default().fg(theme.text_muted).bg(theme.bg),
        );
        return;
    }

    // 3 calm horizontal bands:
    // 1. Hero telemetry cards (CPU / Memory / GPU)
    // 2. Storage & Network + System Info
    // 3. Top Consumers process table
    let top_h = ((area.height as f32) * 0.38).round().clamp(8.0, 13.0) as u16;
    let mid_h = if area.height >= 28 { 8 } else { 7 };

    let bands = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(top_h),
            Constraint::Length(mid_h),
            Constraint::Min(6),
        ])
        .spacing(1)
        .split(area);

    // Band 1: 3 side-by-side cards (or 2 if no GPU and narrow)
    let has_gpu = !app.collector.gpu.gpus.is_empty();
    let hero_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(if has_gpu || area.width >= 96 {
            vec![
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
            ]
        } else {
            vec![Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)]
        })
        .spacing(1)
        .split(bands[0]);

    render_cpu_card(app, hero_cols[0], buf, &theme);
    render_memory_card(app, hero_cols[1], buf, &theme);
    if hero_cols.len() == 3 {
        if has_gpu {
            render_gpu_card(app, hero_cols[2], buf, &theme);
        } else {
            render_network_hero_card(app, hero_cols[2], buf, &theme);
        }
    }

    // Band 2: Storage & Network + System Summary
    let mid_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .spacing(1)
        .split(bands[1]);

    render_io_net_card(app, mid_cols[0], buf, &theme);
    render_system_card(app, mid_cols[1], buf, &theme);

    // Band 3: Top Consumers table
    render_top_consumers(app, bands[2], buf, &theme);
}

fn render_cpu_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    app.hit_areas
        .overall_cards
        .push((area, OverallCardTarget::Perf(PerfResource::Cpu)));

    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let m = &app.collector.cpu.metrics;

    // Header: CPU on left, live % + GHz on right
    let right = format!("{:.1}% · {:.2} GHz", m.total_percent, m.avg_mhz / 1000.0);
    card_header(buf, inner, "CPU", &right, theme.cpu_line, theme);

    // Graph area
    let graph_h = inner.height.saturating_sub(2);
    if graph_h >= 2 {
        let g_rect = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), graph_h);
        let data = m.history.to_vec();
        AreaGraph::new(&data, 100.0, theme.cpu_line, theme.cpu_fill)
            .grid(true, theme.grid_line)
            .bg(theme.bg)
            .labels(None, Some("100%".to_string()), theme.text_dim)
            .render(g_rect, buf);
    }

    // Footer: temp + cores + load
    let foot_y = inner.y + inner.height - 1;
    let temp_str = m
        .temp_celsius
        .map(|t| format!("{:.0}°C", t))
        .unwrap_or_else(|| "—".to_string());
    let foot = format!(
        "{} · {} cores · load {:.2}",
        temp_str, m.info.logical_cores, m.load_avg.0
    );
    buf.set_string(
        inner.x + 1,
        foot_y,
        truncate_str(&foot, inner.width.saturating_sub(2) as usize),
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
}

fn render_memory_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    app.hit_areas
        .overall_cards
        .push((area, OverallCardTarget::Perf(PerfResource::Memory)));

    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let m = &app.collector.memory.metrics;

    let right = format!(
        "{}/{} ({:.0}%)",
        format_bytes(m.used_bytes),
        format_bytes(m.total_bytes),
        m.percent
    );
    card_header(buf, inner, "Memory", &right, theme.mem_line, theme);

    let graph_h = inner.height.saturating_sub(3);
    if graph_h >= 2 {
        let g_rect = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), graph_h);
        let data = m.history.to_vec();
        AreaGraph::new(&data, 100.0, theme.mem_line, theme.mem_fill)
            .grid(true, theme.grid_line)
            .bg(theme.bg)
            .labels(None, Some("100%".to_string()), theme.text_dim)
            .render(g_rect, buf);
    }

    // Composition mini-bar
    if inner.height >= 4 {
        let bar_y = inner.y + inner.height - 2;
        let bar_rect = Rect::new(inner.x + 1, bar_y, inner.width.saturating_sub(2), 1);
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
    }

    // Footer
    let foot_y = inner.y + inner.height - 1;
    let foot = if m.zram.present {
        format!(
            "Avail {} · ZRAM {:.1}x",
            format_bytes(m.available_bytes),
            m.zram.ratio()
        )
    } else {
        format!(
            "Avail {} · Cache {}",
            format_bytes(m.available_bytes),
            format_bytes(m.cached_bytes)
        )
    };
    buf.set_string(
        inner.x + 1,
        foot_y,
        truncate_str(&foot, inner.width.saturating_sub(2) as usize),
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
}

fn render_gpu_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    app.hit_areas
        .overall_cards
        .push((area, OverallCardTarget::Perf(PerfResource::Gpu(0))));

    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let Some(g) = app.collector.gpu.gpus.first() else {
        return;
    };

    let right = format!("{:.0}% · {:.0}°C", g.util_percent, g.temp_celsius);
    card_header(buf, inner, "GPU", &right, theme.gpu_line, theme);

    let graph_h = inner.height.saturating_sub(3);
    if graph_h >= 2 {
        let g_rect = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), graph_h);
        let data = g.util_history.to_vec();
        AreaGraph::new(&data, 100.0, theme.gpu_line, theme.gpu_fill)
            .grid(true, theme.grid_line)
            .bg(theme.bg)
            .labels(None, Some("100%".to_string()), theme.text_dim)
            .render(g_rect, buf);
    }

    // VRAM bar
    if inner.height >= 4 {
        let bar_y = inner.y + inner.height - 2;
        let bar_rect = Rect::new(inner.x + 1, bar_y, inner.width.saturating_sub(2), 1);
        CompositionBar {
            segments: &[(g.vram_used_bytes as f64, theme.gpu_line)],
            total: g.vram_total_bytes.max(1) as f64,
            empty_color: theme.border,
        }
        .render(bar_rect, buf);
    }

    let foot_y = inner.y + inner.height - 1;
    let foot = format!(
        "VRAM {}/{} · {:.0}W",
        format_bytes(g.vram_used_bytes),
        format_bytes(g.vram_total_bytes),
        g.power_draw_w
    );
    buf.set_string(
        inner.x + 1,
        foot_y,
        truncate_str(&foot, inner.width.saturating_sub(2) as usize),
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
}

fn render_network_hero_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    if !app.collector.network.interfaces.is_empty() {
        app.hit_areas
            .overall_cards
            .push((area, OverallCardTarget::Perf(PerfResource::Network(0))));
    }
    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 4 || inner.width < 16 {
        return;
    }
    let Some(n) = app.collector.network.interfaces.first() else {
        buf.set_string(
            inner.x + 1,
            inner.y,
            "Network — No active adapter",
            Style::default().fg(theme.text_muted).bg(theme.surface),
        );
        return;
    };

    let right = format!("↓ {}", format_rate_bits(n.rx_bytes_sec));
    card_header(buf, inner, &n.conn_type, &right, theme.net_rx_line, theme);

    let graph_h = inner.height.saturating_sub(2);
    if graph_h >= 2 {
        let g_rect = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), graph_h);
        let rx = n.rx_history.to_vec();
        let tx = n.tx_history.to_vec();
        let peak = n
            .rx_history
            .max_value()
            .max(n.tx_history.max_value())
            .max(1_000_000.0);
        AreaGraph::new(&rx, peak, theme.net_rx_line, theme.net_rx_fill)
            .secondary(&tx, theme.net_tx_line)
            .grid(true, theme.grid_line)
            .bg(theme.bg)
            .render(g_rect, buf);
    }

    let foot_y = inner.y + inner.height - 1;
    let foot = format!("{} · ↑ {}", n.name, format_rate_bits(n.tx_bytes_sec));
    buf.set_string(
        inner.x + 1,
        foot_y,
        truncate_str(&foot, inner.width.saturating_sub(2) as usize),
        Style::default().fg(theme.text_muted).bg(theme.surface),
    );
}

fn render_io_net_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 3 || inner.width < 24 {
        return;
    }

    // Split vertically inside card: Storage top half, Network bottom half
    let mid = inner.height / 2;
    let disk_area = Rect::new(inner.x, inner.y, inner.width, mid.max(2));
    let net_area = Rect::new(
        inner.x,
        inner.y + disk_area.height,
        inner.width,
        inner.height.saturating_sub(disk_area.height),
    );

    if !app.collector.disks.disks.is_empty() {
        app.hit_areas
            .overall_cards
            .push((disk_area, OverallCardTarget::Perf(PerfResource::Disk(0))));
    }
    if !app.collector.network.interfaces.is_empty() {
        app.hit_areas
            .overall_cards
            .push((net_area, OverallCardTarget::Perf(PerfResource::Network(0))));
    }

    // Storage section
    let total_disk_io =
        app.collector.disks.total_read_bytes_sec + app.collector.disks.total_write_bytes_sec;
    card_header(
        buf,
        disk_area,
        "Storage",
        &format!(
            "{:.0}% · {}",
            app.collector.disks.max_active_percent,
            format_rate_bytes(total_disk_io)
        ),
        theme.disk_line,
        theme,
    );

    for (i, d) in app
        .collector
        .disks
        .disks
        .iter()
        .take(disk_area.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let y = disk_area.y + 1 + i as u16;
        let temp_s = d
            .temp_celsius
            .map(|t| format!(" · {:.0}°C", t))
            .unwrap_or_default();
        let line = format!(
            "{:<9} {:>3.0}%  R {:<9} W {:<9}{}",
            d.name,
            d.active_percent,
            format_rate_bytes(d.read_bytes_sec),
            format_rate_bytes(d.write_bytes_sec),
            temp_s
        );
        buf.set_string(
            disk_area.x + 1,
            y,
            truncate_str(&line, disk_area.width.saturating_sub(2) as usize),
            Style::default().fg(theme.text_muted).bg(theme.surface),
        );
    }

    // Network section
    if net_area.height >= 2 {
        card_header(
            buf,
            net_area,
            "Network",
            &format!(
                "↓ {}  ↑ {}",
                format_rate_bits(app.collector.network.total_rx_bytes_sec),
                format_rate_bits(app.collector.network.total_tx_bytes_sec)
            ),
            theme.net_rx_line,
            theme,
        );

        let active_nets: Vec<_> = app
            .collector
            .network
            .interfaces
            .iter()
            .filter(|n| n.is_up)
            .collect();
        let shown = if active_nets.is_empty() {
            app.collector.network.interfaces.iter().collect::<Vec<_>>()
        } else {
            active_nets
        };

        for (i, n) in shown
            .into_iter()
            .take(net_area.height.saturating_sub(1) as usize)
            .enumerate()
        {
            let y = net_area.y + 1 + i as u16;
            let dot_col = if n.is_up { theme.ok } else { theme.text_dim };
            buf.set_string(
                net_area.x + 1,
                y,
                "●",
                Style::default().fg(dot_col).bg(theme.surface),
            );
            let line = format!(
                " {:<11} ↓ {:<10} ↑ {:<10} {}",
                truncate_str(&n.name, 11),
                format_rate_bits(n.rx_bytes_sec),
                format_rate_bits(n.tx_bytes_sec),
                n.ipv4
            );
            buf.set_string(
                net_area.x + 2,
                y,
                truncate_str(&line, net_area.width.saturating_sub(3) as usize),
                Style::default().fg(theme.text_muted).bg(theme.surface),
            );
        }
    }
}

fn render_system_card(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    app.hit_areas
        .overall_cards
        .push((area, OverallCardTarget::Tab(Tab::Services)));

    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 3 || inner.width < 20 {
        return;
    }
    let cpu = &app.collector.cpu.metrics;
    let running_svc = app
        .collector
        .services
        .system_services
        .iter()
        .filter(|s| s.sub_state == "running")
        .count();

    card_header(
        buf,
        inner,
        "System",
        &cpu.info.hostname,
        theme.accent,
        theme,
    );

    let rows = [
        ("OS", cpu.info.os_name.clone()),
        ("Kernel", cpu.info.kernel_version.clone()),
        (
            "Scheduler",
            format!("{} · {}", cpu.scheduler, cpu.governor),
        ),
        ("Uptime", format_uptime(cpu.uptime_secs)),
        (
            "Activity",
            format!(
                "{} procs · {} threads · {} FDs",
                cpu.process_count, cpu.thread_count, cpu.open_fds
            ),
        ),
        (
            "Services",
            format!(
                "{} running / {} system units",
                running_svc,
                app.collector.services.system_services.len()
            ),
        ),
    ];

    let key_w = 11u16;
    for (i, (k, v)) in rows
        .iter()
        .take(inner.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let y = inner.y + 1 + i as u16;
        buf.set_string(
            inner.x + 1,
            y,
            *k,
            Style::default().fg(theme.text_dim).bg(theme.surface),
        );
        let vw = inner.width.saturating_sub(key_w + 2) as usize;
        buf.set_string(
            inner.x + 1 + key_w,
            y,
            truncate_str(v, vw),
            Style::default().fg(theme.text).bg(theme.surface),
        );
    }
}

fn render_top_consumers(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let inner = card_frame(area, buf, theme, theme.border);
    if inner.height < 4 || inner.width < 40 {
        return;
    }

    let groups = app.overall_top_groups();
    let header_right = format!(
        "Top {} apps · [Enter: inspect · 2: all processes]",
        groups.len().min(inner.height.saturating_sub(2) as usize)
    );
    card_header(buf, inner, "Top Consumers", &header_right, theme.accent, theme);

    let show_gpu = !app.collector.gpu.gpus.is_empty() && inner.width >= 76;
    let col_gpu_w: u16 = if show_gpu { 12 } else { 0 };
    let col_disk_w: u16 = if inner.width >= 64 { 13 } else { 0 };
    let col_mem_w: u16 = 14;
    let col_cpu_w: u16 = 11;
    let col_name_w: u16 = inner
        .width
        .saturating_sub(col_cpu_w + col_mem_w + col_disk_w + col_gpu_w);

    // Column sub-header
    let hdr_y = inner.y + 1;
    for x in inner.x..inner.x + inner.width {
        buf[(x, hdr_y)].set_bg(theme.header_bg).set_char(' ');
    }
    let mut x = inner.x;
    buf.set_string(
        x + 2,
        hdr_y,
        "Application",
        Style::default()
            .fg(theme.text_muted)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_name_w;
    paint_right(
        buf,
        x,
        hdr_y,
        col_cpu_w,
        "CPU ▼ ",
        Style::default()
            .fg(theme.cpu_line)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_cpu_w;
    paint_right(
        buf,
        x,
        hdr_y,
        col_mem_w,
        "Memory ",
        Style::default()
            .fg(theme.mem_line)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_mem_w;
    if col_disk_w > 0 {
        paint_right(
            buf,
            x,
            hdr_y,
            col_disk_w,
            "Disk ",
            Style::default()
                .fg(theme.disk_line)
                .bg(theme.header_bg)
                .add_modifier(Modifier::BOLD),
        );
        x += col_disk_w;
    }
    if col_gpu_w > 0 {
        paint_right(
            buf,
            x,
            hdr_y,
            col_gpu_w,
            "GPU ",
            Style::default()
                .fg(theme.gpu_line)
                .bg(theme.header_bg)
                .add_modifier(Modifier::BOLD),
        );
    }

    let body_area = Rect::new(inner.x, inner.y + 2, inner.width, inner.height.saturating_sub(2));
    let visible = body_area.height as usize;

    if !groups.is_empty() && app.overall_selected >= groups.len().min(visible.max(1)) {
        app.overall_selected = groups.len().min(visible.max(1)).saturating_sub(1);
    }

    app.hit_areas.table_body = Some(body_area);
    app.hit_areas.table_scroll_offset = 0;

    for (row_idx, g) in groups.iter().take(visible).enumerate() {
        let y = body_area.y + row_idx as u16;
        let selected = row_idx == app.overall_selected;
        let bg = if selected {
            theme.selected_bg
        } else {
            theme.surface
        };

        for cx in body_area.x..body_area.x + body_area.width {
            buf[(cx, y)].set_bg(bg).set_char(' ');
        }
        if selected {
            buf[(body_area.x, y)]
                .set_char('┃')
                .set_fg(theme.accent)
                .set_bg(bg);
        }

        let name = if g.members.len() > 1 {
            format!("{} ({})", g.display_name, g.members.len())
        } else {
            g.display_name.clone()
        };
        buf.set_string(
            body_area.x + 2,
            y,
            truncate_str(&name, col_name_w.saturating_sub(3) as usize),
            Style::default()
                .fg(theme.text)
                .bg(bg)
                .add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() }),
        );

        let mut cx = body_area.x + col_name_w;
        paint_right(
            buf,
            cx,
            y,
            col_cpu_w,
            &format!("{:.1}% ", g.cpu_percent),
            theme.heat_cell(g.cpu_percent * 2.2, selected),
        );
        cx += col_cpu_w;

        paint_right(
            buf,
            cx,
            y,
            col_mem_w,
            &format!("{} ", format_bytes_short(g.mem_rss_bytes)),
            theme.heat_cell(g.mem_percent * 2.5, selected),
        );
        cx += col_mem_w;

        if col_disk_w > 0 {
            let disk_mb = g.disk_total_sec / (1024.0 * 1024.0);
            let ds = if g.disk_total_sec >= 1024.0 {
                format!("{} ", format_rate_bytes(g.disk_total_sec))
            } else {
                "— ".to_string()
            };
            paint_right(
                buf,
                cx,
                y,
                col_disk_w,
                &ds,
                theme.heat_cell(disk_mb * 4.0, selected),
            );
            cx += col_disk_w;
        }

        if col_gpu_w > 0 {
            let vram_mb = g.gpu_vram_bytes as f64 / (1024.0 * 1024.0);
            let gs = if g.gpu_vram_bytes > 0 {
                format!("{} ", format_bytes_short(g.gpu_vram_bytes))
            } else {
                "— ".to_string()
            };
            paint_right(
                buf,
                cx,
                y,
                col_gpu_w,
                &gs,
                theme.heat_cell(vram_mb / 120.0, selected),
            );
        }
    }
}

fn card_frame(area: Rect, buf: &mut Buffer, theme: &Theme, border_color: Color) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);
    inner
}

fn card_header(
    buf: &mut Buffer,
    area: Rect,
    title: &str,
    right: &str,
    accent: Color,
    theme: &Theme,
) {
    if area.height == 0 || area.width < 6 {
        return;
    }
    buf.set_string(
        area.x + 1,
        area.y,
        title,
        Style::default()
            .fg(theme.text)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    let max_right = area.width.saturating_sub(title.width() as u16 + 3) as usize;
    let shown = truncate_str(right, max_right);
    let rw = shown.width() as u16;
    let rx = (area.x + area.width).saturating_sub(rw + 1);
    buf.set_string(
        rx,
        area.y,
        shown,
        Style::default()
            .fg(accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
}

fn paint_right(buf: &mut Buffer, x: u16, y: u16, w: u16, text: &str, style: Style) {
    for cx in x..x + w {
        buf[(cx, y)].set_char(' ').set_style(style);
    }
    let shown = truncate_str(text, w as usize);
    let tw = shown.width() as u16;
    let sx = (x + w).saturating_sub(tw).max(x);
    buf.set_string(sx, y, shown, style);
}
