use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, ProcessRow, SortCol};
use crate::util::{format_bytes_short, format_rate_bytes};

pub fn render_processes(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();

    // Outer surface container with sleek rounded border
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);

    if inner.width < 40 || inner.height < 5 {
        return;
    }

    // Reserve 1 column on right for scrollbar breathing room
    let content_w = inner.width.saturating_sub(1);
    let show_gpu = !app.collector.gpu.gpus.is_empty() && content_w >= 78;
    let col_gpu_w: u16 = if show_gpu { 12 } else { 0 };
    let col_disk_w: u16 = if content_w >= 66 { 13 } else { 0 };
    let col_mem_w: u16 = 14;
    let col_cpu_w: u16 = 11;
    let col_name_w: u16 = content_w
        .saturating_sub(col_cpu_w + col_mem_w + col_disk_w + col_gpu_w);

    // 2-line Windows Task Manager summary header
    let header_area = Rect::new(inner.x, inner.y, inner.width, 2);
    for y in header_area.y..header_area.y + 2 {
        for x in header_area.x..header_area.x + header_area.width {
            buf[(x, y)].set_bg(theme.header_bg).set_char(' ');
        }
    }

    let mut x = inner.x;
    app.hit_areas.table_headers.clear();

    // Name column header
    let name_rect = Rect::new(x, header_area.y, col_name_w, 2);
    app.hit_areas.table_headers.push((name_rect, SortCol::Name));
    let name_arrow = sort_arrow(app.proc_sort_col, SortCol::Name, app.proc_sort_desc);
    let mode_tag = if app.grouped_mode { "Grouped" } else { "Flat" };
    buf.set_string(
        x + 2,
        header_area.y,
        format!("{} processes · {}", app.collector.processes.processes.len(), mode_tag),
        Style::default().fg(theme.text_dim).bg(theme.header_bg),
    );
    buf.set_string(
        x + 2,
        header_area.y + 1,
        format!("Name{}", name_arrow),
        header_label_style(app.proc_sort_col == SortCol::Name, &theme),
    );
    x += col_name_w;

    // CPU column header (big live %)
    let cpu_rect = Rect::new(x, header_area.y, col_cpu_w, 2);
    app.hit_areas.table_headers.push((cpu_rect, SortCol::Cpu));
    draw_metric_header(
        buf,
        cpu_rect,
        &format!("{:.1}%", app.collector.cpu.metrics.total_percent),
        &format!("CPU{}", sort_arrow(app.proc_sort_col, SortCol::Cpu, app.proc_sort_desc)),
        theme.cpu_line,
        app.proc_sort_col == SortCol::Cpu,
        &theme,
    );
    x += col_cpu_w;

    // Memory column header
    let mem_rect = Rect::new(x, header_area.y, col_mem_w, 2);
    app.hit_areas.table_headers.push((mem_rect, SortCol::Memory));
    draw_metric_header(
        buf,
        mem_rect,
        &format!("{:.0}%", app.collector.memory.metrics.percent),
        &format!(
            "Memory{}",
            sort_arrow(app.proc_sort_col, SortCol::Memory, app.proc_sort_desc)
        ),
        theme.mem_line,
        app.proc_sort_col == SortCol::Memory,
        &theme,
    );
    x += col_mem_w;

    // Disk column header
    if col_disk_w > 0 {
        let disk_rect = Rect::new(x, header_area.y, col_disk_w, 2);
        app.hit_areas.table_headers.push((disk_rect, SortCol::Disk));
        let disk_total =
            app.collector.disks.total_read_bytes_sec + app.collector.disks.total_write_bytes_sec;
        let disk_top = if disk_total >= 1024.0 {
            format_rate_bytes(disk_total)
        } else {
            format!("{:.0}%", app.collector.disks.max_active_percent)
        };
        draw_metric_header(
            buf,
            disk_rect,
            &disk_top,
            &format!(
                "Disk{}",
                sort_arrow(app.proc_sort_col, SortCol::Disk, app.proc_sort_desc)
            ),
            theme.disk_line,
            app.proc_sort_col == SortCol::Disk,
            &theme,
        );
        x += col_disk_w;
    }

    // GPU column header
    if col_gpu_w > 0 {
        let gpu_rect = Rect::new(x, header_area.y, col_gpu_w, 2);
        app.hit_areas.table_headers.push((gpu_rect, SortCol::Gpu));
        let gpu_top = app
            .collector
            .gpu
            .primary_util()
            .map(|u| format!("{:.0}%", u))
            .unwrap_or_else(|| "0%".to_string());
        draw_metric_header(
            buf,
            gpu_rect,
            &gpu_top,
            &format!(
                "GPU{}",
                sort_arrow(app.proc_sort_col, SortCol::Gpu, app.proc_sort_desc)
            ),
            theme.gpu_line,
            app.proc_sort_col == SortCol::Gpu,
            &theme,
        );
    }

    // Divider rule below header
    let sep_y = inner.y + 2;
    for cx in inner.x..inner.x + inner.width {
        buf[(cx, sep_y)]
            .set_char('─')
            .set_fg(theme.border)
            .set_bg(theme.surface);
    }

    // Table body
    let body_area = Rect::new(inner.x, inner.y + 3, inner.width, inner.height.saturating_sub(3));
    let visible_rows = body_area.height as usize;

    // Maintain smooth scroll viewport around selected item
    if app.proc_selected < app.proc_scroll {
        app.proc_scroll = app.proc_selected;
    } else if visible_rows > 0 && app.proc_selected >= app.proc_scroll + visible_rows {
        app.proc_scroll = app.proc_selected + 1 - visible_rows;
    }
    let max_scroll = app.cached_proc_rows.len().saturating_sub(visible_rows);
    if app.proc_scroll > max_scroll {
        app.proc_scroll = max_scroll;
    }

    app.hit_areas.table_body = Some(body_area);
    app.hit_areas.table_scroll_offset = app.proc_scroll;

    if app.cached_proc_rows.is_empty() {
        let msg = if app.search_query.is_empty() {
            "No processes found."
        } else {
            "No processes match your search filter."
        };
        buf.set_string(
            body_area.x + 2,
            body_area.y + 1,
            msg,
            Style::default().fg(theme.text_muted).bg(theme.surface),
        );
        return;
    }

    for row_offset in 0..visible_rows {
        let idx = app.proc_scroll + row_offset;
        let Some(row) = app.cached_proc_rows.get(idx) else {
            break;
        };
        let y = body_area.y + row_offset as u16;
        let is_selected = idx == app.proc_selected;

        match row {
            ProcessRow::CategoryHeader(cat, count) => {
                for cx in body_area.x..body_area.x + body_area.width {
                    buf[(cx, y)].set_bg(theme.surface_alt).set_char(' ');
                }
                let title = format!("  {} ({})", cat.label(), count);
                buf.set_string(
                    body_area.x,
                    y,
                    title,
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.surface_alt)
                        .add_modifier(Modifier::BOLD),
                );
            }
            ProcessRow::Group {
                display_name,
                count,
                expanded,
                cpu_percent,
                mem_rss_bytes,
                mem_percent,
                disk_total_sec,
                gpu_vram_bytes,
                ..
            } => {
                let row_bg = if is_selected {
                    theme.selected_bg
                } else {
                    theme.surface
                };
                for cx in body_area.x..body_area.x + body_area.width {
                    buf[(cx, y)].set_bg(row_bg).set_char(' ');
                }

                // Accent left bar on selected row (Win11 style)
                if is_selected {
                    buf[(body_area.x, y)]
                        .set_char('┃')
                        .set_fg(theme.accent)
                        .set_bg(row_bg);
                }

                let chevron = if *count > 1 {
                    if *expanded { "▾ " } else { "▸ " }
                } else {
                    "  "
                };
                let label = if *count > 1 {
                    format!("{}{} ({})", chevron, display_name, count)
                } else {
                    format!("{}{}", chevron, display_name)
                };
                let truncated = truncate_str(&label, col_name_w.saturating_sub(3) as usize);
                buf.set_string(
                    body_area.x + 2,
                    y,
                    truncated,
                    Style::default()
                        .fg(theme.text)
                        .bg(row_bg)
                        .add_modifier(if is_selected || *count > 1 {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );

                draw_metric_cells(
                    buf,
                    body_area.x + col_name_w,
                    y,
                    col_cpu_w,
                    col_mem_w,
                    col_disk_w,
                    col_gpu_w,
                    *cpu_percent,
                    *mem_rss_bytes,
                    *mem_percent,
                    *disk_total_sec,
                    *gpu_vram_bytes,
                    is_selected,
                    &theme,
                );
            }
            ProcessRow::Child { info } => {
                let row_bg = if is_selected {
                    theme.selected_bg
                } else {
                    theme.surface
                };
                for cx in body_area.x..body_area.x + body_area.width {
                    buf[(cx, y)].set_bg(row_bg).set_char(' ');
                }
                if is_selected {
                    buf[(body_area.x, y)]
                        .set_char('┃')
                        .set_fg(theme.accent)
                        .set_bg(row_bg);
                }

                let label = format!("    └ {}  [{}]", info.name, info.pid);
                let truncated = truncate_str(&label, col_name_w.saturating_sub(3) as usize);
                buf.set_string(
                    body_area.x + 2,
                    y,
                    truncated,
                    Style::default()
                        .fg(if is_selected { theme.text } else { theme.text_muted })
                        .bg(row_bg),
                );

                draw_metric_cells(
                    buf,
                    body_area.x + col_name_w,
                    y,
                    col_cpu_w,
                    col_mem_w,
                    col_disk_w,
                    col_gpu_w,
                    info.cpu_percent,
                    info.mem_rss_bytes,
                    info.mem_percent,
                    info.disk_total_sec,
                    info.gpu_vram_bytes,
                    is_selected,
                    &theme,
                );
            }
            ProcessRow::Flat { info } => {
                let row_bg = if is_selected {
                    theme.selected_bg
                } else {
                    theme.surface
                };
                for cx in body_area.x..body_area.x + body_area.width {
                    buf[(cx, y)].set_bg(row_bg).set_char(' ');
                }
                if is_selected {
                    buf[(body_area.x, y)]
                        .set_char('┃')
                        .set_fg(theme.accent)
                        .set_bg(row_bg);
                }

                let label = format!("{}  ({})", info.name, info.pid);
                let truncated = truncate_str(&label, col_name_w.saturating_sub(3) as usize);
                buf.set_string(
                    body_area.x + 2,
                    y,
                    truncated,
                    Style::default()
                        .fg(theme.text)
                        .bg(row_bg)
                        .add_modifier(if is_selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );

                draw_metric_cells(
                    buf,
                    body_area.x + col_name_w,
                    y,
                    col_cpu_w,
                    col_mem_w,
                    col_disk_w,
                    col_gpu_w,
                    info.cpu_percent,
                    info.mem_rss_bytes,
                    info.mem_percent,
                    info.disk_total_sec,
                    info.gpu_vram_bytes,
                    is_selected,
                    &theme,
                );
            }
        }
    }

    // Subtle right-edge scroll thumb when list overflows
    if app.cached_proc_rows.len() > visible_rows && visible_rows > 2 {
        draw_scrollbar(
            buf,
            body_area,
            app.proc_scroll,
            app.cached_proc_rows.len(),
            visible_rows,
            theme.border,
            theme.accent,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_metric_cells(
    buf: &mut Buffer,
    start_x: u16,
    y: u16,
    col_cpu_w: u16,
    col_mem_w: u16,
    col_disk_w: u16,
    col_gpu_w: u16,
    cpu_pct: f64,
    mem_bytes: u64,
    mem_pct: f64,
    disk_sec: f64,
    gpu_vram: u64,
    is_selected: bool,
    theme: &crate::ui::theme::Theme,
) {
    let mut x = start_x;

    // CPU cell (heat mapped!)
    let cpu_style = theme.heat_cell(cpu_pct * 2.2, is_selected);
    let cpu_str = format!("{:>5.1}% ", cpu_pct);
    fill_cell_right(buf, x, y, col_cpu_w, &cpu_str, cpu_style, theme.border);
    x += col_cpu_w;

    // Memory cell (heat mapped!)
    let mem_style = theme.heat_cell(mem_pct * 2.5, is_selected);
    let mem_str = format!("{} ", format_bytes_short(mem_bytes));
    fill_cell_right(buf, x, y, col_mem_w, &mem_str, mem_style, theme.border);
    x += col_mem_w;

    // Disk cell
    if col_disk_w > 0 {
        let disk_mb = disk_sec / (1024.0 * 1024.0);
        let disk_style = theme.heat_cell(disk_mb * 4.0, is_selected);
        let disk_str = if disk_sec >= 1024.0 {
            format!("{} ", format_rate_bytes(disk_sec))
        } else {
            "0 B/s ".to_string()
        };
        fill_cell_right(buf, x, y, col_disk_w, &disk_str, disk_style, theme.border);
        x += col_disk_w;
    }

    // GPU cell
    if col_gpu_w > 0 {
        let vram_mb = gpu_vram as f64 / (1024.0 * 1024.0);
        let gpu_style = theme.heat_cell(vram_mb / 120.0, is_selected);
        let gpu_str = if gpu_vram > 0 {
            format!("{} ", format_bytes_short(gpu_vram))
        } else {
            "— ".to_string()
        };
        fill_cell_right(buf, x, y, col_gpu_w, &gpu_str, gpu_style, theme.border);
    }
}

fn fill_cell_right(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    width: u16,
    text: &str,
    style: Style,
    divider_color: ratatui::style::Color,
) {
    if width < 2 {
        return;
    }
    buf[(x, y)].set_char('│').set_fg(divider_color);
    for cx in (x + 1)..(x + width) {
        buf[(cx, y)].set_char(' ').set_style(style);
    }
    let avail = (width - 1) as usize;
    let shown = truncate_str(text, avail);
    let w = shown.width() as u16;
    let start = (x + width).saturating_sub(w).max(x + 1);
    buf.set_string(start, y, shown, style);
}

fn draw_metric_header(
    buf: &mut Buffer,
    rect: Rect,
    top_val: &str,
    label: &str,
    accent: ratatui::style::Color,
    active: bool,
    theme: &crate::ui::theme::Theme,
) {
    if rect.width < 3 {
        return;
    }
    buf[(rect.x, rect.y)]
        .set_char('│')
        .set_fg(theme.border)
        .set_bg(theme.header_bg);
    buf[(rect.x, rect.y + 1)]
        .set_char('│')
        .set_fg(theme.border)
        .set_bg(theme.header_bg);

    let top_s = format!("{} ", top_val);
    let top_w = top_s.width() as u16;
    let top_x = (rect.x + rect.width).saturating_sub(top_w).max(rect.x + 1);
    buf.set_string(
        top_x,
        rect.y,
        top_s,
        Style::default()
            .fg(accent)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );

    let lbl_s = format!("{} ", label);
    let lbl_w = lbl_s.width() as u16;
    let lbl_x = (rect.x + rect.width).saturating_sub(lbl_w).max(rect.x + 1);
    buf.set_string(lbl_x, rect.y + 1, lbl_s, header_label_style(active, theme));
}

fn header_label_style(active: bool, theme: &crate::ui::theme::Theme) -> Style {
    if active {
        Style::default()
            .fg(theme.text)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted).bg(theme.header_bg)
    }
}

pub fn sort_arrow(active: SortCol, this: SortCol, desc: bool) -> &'static str {
    if active == this {
        if desc { " ▼" } else { " ▲" }
    } else {
        ""
    }
}

pub fn truncate_str(s: &str, max_width: usize) -> String {
    if s.width() <= max_width {
        return s.to_string();
    }
    if max_width <= 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    for ch in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
        if w + cw + 1 > max_width {
            out.push('…');
            break;
        }
        out.push(ch);
        w += cw;
    }
    out
}

pub fn draw_scrollbar(
    buf: &mut Buffer,
    area: Rect,
    scroll: usize,
    total: usize,
    visible: usize,
    track_color: ratatui::style::Color,
    thumb_color: ratatui::style::Color,
) {
    if area.width == 0 || area.height < 2 || total <= visible {
        return;
    }
    let x = area.x + area.width - 1;
    let h = area.height as usize;
    let thumb_h = ((visible as f64 / total as f64) * h as f64)
        .round()
        .max(1.0) as usize;
    let max_scroll = total.saturating_sub(visible).max(1);
    let thumb_y = ((scroll as f64 / max_scroll as f64) * (h.saturating_sub(thumb_h)) as f64)
        .round() as usize;

    for row in 0..h {
        let ch = if row >= thumb_y && row < thumb_y + thumb_h {
            '┃'
        } else {
            '│'
        };
        let fg = if row >= thumb_y && row < thumb_y + thumb_h {
            thumb_color
        } else {
            track_color
        };
        buf[(x, area.y + row as u16)].set_char(ch).set_fg(fg);
    }
}
