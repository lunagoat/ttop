use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, SortCol};
use crate::ui::views::processes::{draw_scrollbar, sort_arrow, truncate_str};
use crate::util::{format_bytes_short, format_rate_bytes};

pub fn render_details(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);

    if inner.width < 50 || inner.height < 5 {
        return;
    }

    let procs = app.details_processes();

    // Column layout
    let col_pid: u16 = 8;
    let col_name: u16 = 20;
    let col_user: u16 = 11;
    let col_cpu: u16 = 9;
    let col_mem: u16 = 11;
    let col_disk: u16 = if inner.width >= 95 { 11 } else { 0 };
    let col_thr: u16 = if inner.width >= 84 { 6 } else { 0 };
    let col_nice: u16 = if inner.width >= 80 { 6 } else { 0 };
    let fixed = col_pid + col_name + col_user + col_cpu + col_mem + col_disk + col_thr + col_nice;
    let col_cmd: u16 = inner.width.saturating_sub(fixed);

    // Header row
    let header_y = inner.y;
    for x in inner.x..inner.x + inner.width {
        buf[(x, header_y)].set_bg(theme.header_bg).set_char(' ');
    }

    app.hit_areas.table_headers.clear();
    let mut x = inner.x;

    let mut cols: Vec<(&str, u16, Option<SortCol>, bool)> = vec![
        ("PID", col_pid, Some(SortCol::Pid), true),
        ("Name", col_name, Some(SortCol::Name), false),
        ("User", col_user, Some(SortCol::User), false),
        ("CPU", col_cpu, Some(SortCol::Cpu), true),
        ("Memory", col_mem, Some(SortCol::Memory), true),
    ];
    if col_disk > 0 {
        cols.push(("Disk", col_disk, Some(SortCol::Disk), true));
    }
    if col_thr > 0 {
        cols.push(("Thr", col_thr, Some(SortCol::Threads), true));
    }
    if col_nice > 0 {
        cols.push(("NI", col_nice, Some(SortCol::Nice), true));
    }
    if col_cmd > 6 {
        cols.push(("Command", col_cmd, None, false));
    }

    for (title, w, sort_opt, right_align) in &cols {
        let rect = Rect::new(x, header_y, *w, 1);
        if let Some(sc) = sort_opt {
            app.hit_areas.table_headers.push((rect, *sc));
        }
        let active = sort_opt.is_some_and(|sc| sc == app.details_sort_col);
        let arrow = sort_opt
            .map(|sc| sort_arrow(app.details_sort_col, sc, app.details_sort_desc))
            .unwrap_or("");
        let text = format!("{}{}", title, arrow);
        let style = Style::default()
            .fg(if active { theme.accent } else { theme.text_muted })
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD);
        if *right_align {
            let tw = text.width() as u16;
            let sx = (x + *w).saturating_sub(tw + 1).max(x + 1);
            buf.set_string(sx, header_y, text, style);
        } else {
            buf.set_string(x + 1, header_y, text, style);
        }
        x += *w;
    }

    for cx in inner.x..inner.x + inner.width {
        buf[(cx, inner.y + 1)]
            .set_char('─')
            .set_fg(theme.border)
            .set_bg(theme.surface);
    }

    let body_area = Rect::new(inner.x, inner.y + 2, inner.width, inner.height.saturating_sub(2));
    let visible = body_area.height as usize;

    if !procs.is_empty() && app.details_selected >= procs.len() {
        app.details_selected = procs.len() - 1;
    }
    if app.details_selected < app.details_scroll {
        app.details_scroll = app.details_selected;
    } else if visible > 0 && app.details_selected >= app.details_scroll + visible {
        app.details_scroll = app.details_selected + 1 - visible;
    }
    let max_scroll = procs.len().saturating_sub(visible);
    if app.details_scroll > max_scroll {
        app.details_scroll = max_scroll;
    }

    app.hit_areas.table_body = Some(body_area);
    app.hit_areas.table_scroll_offset = app.details_scroll;

    for row in 0..visible {
        let idx = app.details_scroll + row;
        let Some(p) = procs.get(idx) else { break };
        let y = body_area.y + row as u16;
        let selected = idx == app.details_selected;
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

        let mut cx = body_area.x;
        // PID
        let pid_s = format!("{:>6} ", p.pid);
        buf.set_string(
            cx + 1,
            y,
            pid_s,
            Style::default().fg(theme.text_dim).bg(bg),
        );
        cx += col_pid;

        // Name
        buf.set_string(
            cx + 1,
            y,
            truncate_str(&p.name, col_name.saturating_sub(2) as usize),
            Style::default()
                .fg(theme.text)
                .bg(bg)
                .add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() }),
        );
        cx += col_name;

        // User
        buf.set_string(
            cx + 1,
            y,
            truncate_str(&p.user, col_user.saturating_sub(2) as usize),
            Style::default().fg(theme.text_muted).bg(bg),
        );
        cx += col_user;

        // CPU (heat cell)
        let cpu_style = theme.heat_cell(p.cpu_percent * 2.2, selected);
        paint_right(buf, cx, y, col_cpu, &format!("{:.1}% ", p.cpu_percent), cpu_style);
        cx += col_cpu;

        // Mem (heat cell)
        let mem_style = theme.heat_cell(p.mem_percent * 2.5, selected);
        paint_right(
            buf,
            cx,
            y,
            col_mem,
            &format!("{} ", format_bytes_short(p.mem_rss_bytes)),
            mem_style,
        );
        cx += col_mem;

        // Disk
        if col_disk > 0 {
            let d_s = if p.disk_total_sec >= 1024.0 {
                format!("{} ", format_rate_bytes(p.disk_total_sec))
            } else {
                "— ".to_string()
            };
            paint_right(
                buf,
                cx,
                y,
                col_disk,
                &d_s,
                Style::default().fg(theme.text_muted).bg(bg),
            );
            cx += col_disk;
        }

        // Threads
        if col_thr > 0 {
            paint_right(
                buf,
                cx,
                y,
                col_thr,
                &format!("{} ", p.threads),
                Style::default().fg(theme.text_dim).bg(bg),
            );
            cx += col_thr;
        }

        // Nice
        if col_nice > 0 {
            let ni_color = if p.nice < 0 {
                theme.accent
            } else if p.nice > 0 {
                theme.text_dim
            } else {
                theme.text_muted
            };
            paint_right(
                buf,
                cx,
                y,
                col_nice,
                &format!("{} ", p.nice),
                Style::default().fg(ni_color).bg(bg),
            );
            cx += col_nice;
        }

        // Command
        if col_cmd > 6 {
            buf.set_string(
                cx + 1,
                y,
                truncate_str(&p.cmdline, col_cmd.saturating_sub(3) as usize),
                Style::default().fg(theme.text_dim).bg(bg),
            );
        }
    }

    draw_scrollbar(
        buf,
        body_area,
        app.details_scroll,
        procs.len(),
        visible,
        theme.border,
        theme.accent,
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
