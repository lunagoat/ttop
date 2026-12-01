use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use crate::app::App;
use crate::ui::views::processes::{draw_scrollbar, truncate_str};

pub fn render_services(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();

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

    let services = app.filtered_services();
    let running_count = services.iter().filter(|s| s.sub_state == "running").count();

    // Header bar
    let header_y = inner.y;
    for y in header_y..header_y + 2 {
        for x in inner.x..inner.x + inner.width {
            buf[(x, y)].set_bg(theme.header_bg).set_char(' ');
        }
    }

    let col_name_w: u16 = 30.min(inner.width / 3);
    let col_status_w: u16 = 14;
    let col_load_w: u16 = 11;
    let col_desc_w: u16 = inner
        .width
        .saturating_sub(col_name_w + col_status_w + col_load_w);

    buf.set_string(
        inner.x + 2,
        header_y,
        format!(
            "systemd {} services · {} running / {} total  [u: toggle System/User · Enter: status]",
            app.service_scope.label(),
            running_count,
            services.len()
        ),
        Style::default().fg(theme.text_dim).bg(theme.header_bg),
    );

    let mut x = inner.x;
    buf.set_string(
        x + 2,
        header_y + 1,
        "Service Name",
        Style::default()
            .fg(theme.text)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_name_w;
    buf.set_string(
        x + 1,
        header_y + 1,
        "Status",
        Style::default()
            .fg(theme.text_muted)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_status_w;
    buf.set_string(
        x + 1,
        header_y + 1,
        "Load",
        Style::default()
            .fg(theme.text_muted)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );
    x += col_load_w;
    buf.set_string(
        x + 1,
        header_y + 1,
        "Description",
        Style::default()
            .fg(theme.text_muted)
            .bg(theme.header_bg)
            .add_modifier(Modifier::BOLD),
    );

    for cx in inner.x..inner.x + inner.width {
        buf[(cx, inner.y + 2)]
            .set_char('─')
            .set_fg(theme.border)
            .set_bg(theme.surface);
    }

    let body_area = Rect::new(inner.x, inner.y + 3, inner.width, inner.height.saturating_sub(3));
    let visible = body_area.height as usize;

    if !services.is_empty() && app.service_selected >= services.len() {
        app.service_selected = services.len() - 1;
    }
    if app.service_selected < app.service_scroll {
        app.service_scroll = app.service_selected;
    } else if visible > 0 && app.service_selected >= app.service_scroll + visible {
        app.service_scroll = app.service_selected + 1 - visible;
    }
    let max_scroll = services.len().saturating_sub(visible);
    if app.service_scroll > max_scroll {
        app.service_scroll = max_scroll;
    }

    app.hit_areas.table_headers.clear();
    app.hit_areas.table_body = Some(body_area);
    app.hit_areas.table_scroll_offset = app.service_scroll;

    if services.is_empty() {
        buf.set_string(
            body_area.x + 2,
            body_area.y + 1,
            "Loading systemd services...",
            Style::default().fg(theme.text_muted).bg(theme.surface),
        );
        return;
    }

    for row in 0..visible {
        let idx = app.service_scroll + row;
        let Some(svc) = services.get(idx) else { break };
        let y = body_area.y + row as u16;
        let selected = idx == app.service_selected;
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
        buf.set_string(
            cx + 2,
            y,
            truncate_str(&svc.name, col_name_w.saturating_sub(3) as usize),
            Style::default()
                .fg(theme.text)
                .bg(bg)
                .add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() }),
        );
        cx += col_name_w;

        let (dot, st_color, st_text) = match svc.sub_state.as_str() {
            "running" => ("● ", theme.ok, "Running"),
            "failed" => ("✖ ", theme.danger, "Failed"),
            "exited" => ("◐ ", theme.warn, "Exited"),
            "dead" => ("○ ", theme.text_dim, "Stopped"),
            other => ("○ ", theme.text_muted, other),
        };
        buf.set_string(cx + 1, y, dot, Style::default().fg(st_color).bg(bg));
        buf.set_string(
            cx + 3,
            y,
            truncate_str(st_text, col_status_w.saturating_sub(4) as usize),
            Style::default().fg(st_color).bg(bg),
        );
        cx += col_status_w;

        buf.set_string(
            cx + 1,
            y,
            truncate_str(&svc.load_state, col_load_w.saturating_sub(2) as usize),
            Style::default().fg(theme.text_dim).bg(bg),
        );
        cx += col_load_w;

        buf.set_string(
            cx + 1,
            y,
            truncate_str(&svc.description, col_desc_w.saturating_sub(3) as usize),
            Style::default().fg(theme.text_muted).bg(bg),
        );
    }

    draw_scrollbar(
        buf,
        body_area,
        app.service_scroll,
        services.len(),
        visible,
        theme.border,
        theme.accent,
    );
}
