pub mod modals;
pub mod theme;
pub mod views;
pub mod widgets;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, CpuGraphMode, PerfResource, Tab, TopAction, UpdateSpeed};
use crate::ui::modals::render_modal;
use crate::ui::theme::Theme;
use crate::ui::views::details::render_details;
use crate::ui::views::overall::render_overall;
use crate::ui::views::performance::render_performance;
use crate::ui::views::processes::{render_processes, truncate_str};
use crate::ui::views::services::render_services;
use crate::util::format_uptime;

pub fn render(app: &mut App, area: Rect, buf: &mut Buffer) {
    let theme = app.theme();

    // Paint clean calm full-screen canvas background
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            buf[(x, y)].set_bg(theme.bg).set_fg(theme.text).set_char(' ');
        }
    }

    if area.width < 56 || area.height < 16 {
        buf.set_string(
            area.x + 2,
            area.y + 2,
            "ttop: please enlarge terminal window (min 56x16)",
            Style::default().fg(theme.warn).bg(theme.bg),
        );
        return;
    }

    // Main vertical layout:
    // 1. Top title + search + action bar (3 rows)
    // 2. Main workspace (left nav rail + active view)
    // 3. Bottom status bar (1 row)
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(1),
        ])
        .split(area);

    render_top_bar(app, root[0], buf, &theme);

    // Responsive left navigation rail (full Windows 11 sidebar on wide terminals, compact icons on narrow)
    let compact_nav = area.width < 98;
    let nav_w = if compact_nav { 6 } else { 19 };
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(nav_w), Constraint::Min(36)])
        .spacing(1)
        .split(root[1]);

    render_nav_rail(app, body[0], buf, &theme, compact_nav);

    match app.tab {
        Tab::Overall => render_overall(app, body[1], buf),
        Tab::Processes => render_processes(app, body[1], buf),
        Tab::Performance => render_performance(app, body[1], buf),
        Tab::Services => render_services(app, body[1], buf),
        Tab::Details => render_details(app, body[1], buf),
    }

    render_status_bar(app, root[2], buf, &theme);

    // Overlay modal if active
    if app.modal.is_some() {
        render_modal(app, area, buf, &theme);
    }
}

fn render_top_bar(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(21), // Brand badge
            Constraint::Min(22),    // Search bar
            Constraint::Length(52), // Contextual action buttons
        ])
        .spacing(1)
        .split(area);

    // Brand block
    let brand_y = chunks[0].y + 1;
    buf.set_string(
        chunks[0].x + 1,
        brand_y,
        "◫ ttop",
        Style::default()
            .fg(theme.text)
            .bg(theme.bg)
            .add_modifier(Modifier::BOLD),
    );
    buf.set_string(
        chunks[0].x + 9,
        brand_y,
        " CachyOS ",
        Style::default()
            .fg(theme.badge_fg)
            .bg(theme.badge_bg)
            .add_modifier(Modifier::BOLD),
    );

    // Search bar (Windows 11 Task Manager style centered rounded pill!)
    let search_rect = chunks[1];
    app.hit_areas.search_box = Some(search_rect);
    let search_border = if app.search_focused {
        theme.border_focus
    } else {
        theme.border
    };
    let search_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(search_border))
        .style(Style::default().bg(theme.surface));
    let s_inner = search_block.inner(search_rect);
    search_block.render(search_rect, buf);

    if s_inner.width > 4 {
        let max_w = s_inner.width.saturating_sub(3) as usize;
        if app.search_query.is_empty() && !app.search_focused {
            let placeholder = match app.tab {
                Tab::Services => "⌕ Type / to filter services...",
                _ => "⌕ Type / to search name, PID, or command...",
            };
            buf.set_string(
                s_inner.x + 1,
                s_inner.y,
                truncate_str(placeholder, max_w),
                Style::default().fg(theme.text_dim).bg(theme.surface),
            );
        } else {
            let cursor = if app.search_focused { "▏" } else { "" };
            let txt = format!("⌕ {}{}", app.search_query, cursor);
            buf.set_string(
                s_inner.x + 1,
                s_inner.y,
                truncate_str(&txt, max_w),
                Style::default().fg(theme.text).bg(theme.surface),
            );
        }
    }

    // Contextual right-aligned action buttons
    app.hit_areas.top_actions.clear();
    let mut buttons: Vec<(String, TopAction, ratatui::style::Color)> = Vec::new();
    match app.tab {
        Tab::Overall => {
            buttons.push((" End task ".to_string(), TopAction::EndTask, theme.danger));
        }
        Tab::Processes => {
            buttons.push((" End task ".to_string(), TopAction::EndTask, theme.danger));
            let grp = if app.grouped_mode { " Grouped " } else { " Flat " };
            buttons.push((grp.to_string(), TopAction::ToggleGroup, theme.accent));
        }
        Tab::Details => {
            buttons.push((" End task ".to_string(), TopAction::EndTask, theme.danger));
        }
        Tab::Performance => {
            if app.perf_selected == PerfResource::Cpu {
                let lbl = match app.cpu_graph_mode {
                    CpuGraphMode::Overall => " Logical CPUs ",
                    CpuGraphMode::LogicalProcessors => " Overall CPU ",
                };
                buttons.push((lbl.to_string(), TopAction::ToggleCpuMode, theme.cpu_line));
            }
        }
        Tab::Services => {
            let lbl = format!(" {} ", app.service_scope.label());
            buttons.push((lbl, TopAction::ToggleServiceScope, theme.accent));
        }
    }

    let speed_lbl = if app.speed == UpdateSpeed::Paused {
        " ⏸ Paused "
    } else {
        " ↻ Speed "
    };
    buttons.push((
        speed_lbl.to_string(),
        TopAction::CycleSpeed,
        if app.speed == UpdateSpeed::Paused {
            theme.warn
        } else {
            theme.text_muted
        },
    ));
    buttons.push((" ◐ Theme ".to_string(), TopAction::CycleTheme, theme.text_muted));
    buttons.push((" ? ".to_string(), TopAction::ShowHelp, theme.text_muted));

    // Lay out buttons right-to-left inside chunks[2]
    let btn_y = chunks[2].y + 1;
    let mut right_x = chunks[2].x + chunks[2].width.saturating_sub(1);
    for (label, action, fg) in buttons.into_iter().rev() {
        let w = label.width() as u16;
        if right_x < chunks[2].x + w {
            break;
        }
        let x = right_x - w;
        let rect = Rect::new(x, btn_y, w, 1);
        app.hit_areas.top_actions.push((rect, action));
        buf.set_string(
            x,
            btn_y,
            label,
            Style::default()
                .fg(fg)
                .bg(theme.surface_alt)
                .add_modifier(if action == TopAction::EndTask {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        );
        right_x = x.saturating_sub(1);
    }
}

fn render_nav_rail(
    app: &mut App,
    area: Rect,
    buf: &mut Buffer,
    theme: &Theme,
    compact: bool,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    block.render(area, buf);

    app.hit_areas.nav_items.clear();

    for (idx, tab) in Tab::ALL.iter().enumerate() {
        let y = inner.y + 1 + (idx as u16) * 2;
        if y >= inner.y + inner.height {
            break;
        }
        let item_rect = Rect::new(inner.x, y, inner.width, 1);
        app.hit_areas.nav_items.push((item_rect, *tab));

        let active = app.tab == *tab;
        let bg = if active {
            theme.selected_bg
        } else {
            theme.surface
        };

        for x in item_rect.x..item_rect.x + item_rect.width {
            buf[(x, y)].set_bg(bg).set_char(' ');
        }

        if active {
            buf[(item_rect.x, y)]
                .set_char('┃')
                .set_fg(theme.accent)
                .set_bg(bg);
        }

        if compact {
            buf.set_string(
                item_rect.x + 1,
                y,
                format!("{} ", tab.icon()),
                Style::default()
                    .fg(if active { theme.accent } else { theme.text_muted })
                    .bg(bg)
                    .add_modifier(if active { Modifier::BOLD } else { Modifier::empty() }),
            );
        } else {
            buf.set_string(
                item_rect.x + 2,
                y,
                tab.icon(),
                Style::default()
                    .fg(if active { theme.accent } else { theme.text_muted })
                    .bg(bg),
            );
            buf.set_string(
                item_rect.x + 4,
                y,
                tab.label(),
                Style::default()
                    .fg(if active { theme.text } else { theme.text_muted })
                    .bg(bg)
                    .add_modifier(if active { Modifier::BOLD } else { Modifier::empty() }),
            );
        }
    }

    // Subtle mini system summary pinned at bottom of nav rail when wide
    if !compact && inner.height >= 18 {
        let bot_y = inner.y + inner.height.saturating_sub(5);
        for x in (inner.x + 1)..(inner.x + inner.width.saturating_sub(1)) {
            buf[(x, bot_y)]
                .set_char('─')
                .set_fg(theme.border)
                .set_bg(theme.surface);
        }
        let cpu = app.collector.cpu.metrics.total_percent;
        let mem = app.collector.memory.metrics.percent;
        let gpu_str = app
            .collector
            .gpu
            .primary_util()
            .map(|u| format!("GPU {:>4.0}%", u))
            .unwrap_or_else(|| "GPU   N/A".to_string());

        buf.set_string(
            inner.x + 2,
            bot_y + 1,
            format!("CPU {:>4.1}%", cpu),
            Style::default().fg(theme.cpu_line).bg(theme.surface),
        );
        buf.set_string(
            inner.x + 2,
            bot_y + 2,
            format!("RAM {:>4.1}%", mem),
            Style::default().fg(theme.mem_line).bg(theme.surface),
        );
        buf.set_string(
            inner.x + 2,
            bot_y + 3,
            gpu_str,
            Style::default().fg(theme.gpu_line).bg(theme.surface),
        );
        buf.set_string(
            inner.x + 2,
            bot_y + 4,
            truncate_str(app.theme_kind.name(), inner.width.saturating_sub(3) as usize),
            Style::default().fg(theme.text_dim).bg(theme.surface),
        );
    }
}

fn render_status_bar(app: &App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    for x in area.x..area.x + area.width {
        buf[(x, area.y)].set_bg(theme.header_bg).set_char(' ');
    }

    // Right side: Host / Uptime / Speed
    let right = format!(
        "{} · up {} · {} ",
        app.collector.cpu.metrics.info.hostname,
        format_uptime(app.collector.cpu.metrics.uptime_secs),
        app.speed.label()
    );
    let rw = right.width() as u16;
    let left_max = area.width.saturating_sub(rw + 4) as usize;

    // Toast takes priority on left side when present
    if let Some((msg, _, is_err)) = &app.toast {
        let fg = if *is_err { theme.danger } else { theme.ok };
        buf.set_string(
            area.x + 1,
            area.y,
            truncate_str(&format!("● {}", msg), left_max),
            Style::default()
                .fg(fg)
                .bg(theme.header_bg)
                .add_modifier(Modifier::BOLD),
        );
    } else {
        let hint = match app.tab {
            Tab::Overall => {
                "1-5 Tabs · Click cards to drill down · ↑↓ Top apps · Enter Info · Del End task · p Pause · ? Help"
            }
            Tab::Processes => {
                "1-5 Tabs · / Search · Enter Expand/Info · Del End task · g Group/Flat · p Pause · ? Help"
            }
            Tab::Performance => {
                "1-5 Tabs · ↑↓ Select resource · v Overall/Logical CPUs · p Pause · t Theme · ? Help"
            }
            Tab::Services => {
                "1-5 Tabs · / Search · u System/User · Enter Status · t Theme · ? Help"
            }
            Tab::Details => {
                "1-5 Tabs · / Search · Enter Inspect · Del End task · +/- Nice · p Pause · ? Help"
            }
        };
        buf.set_string(
            area.x + 1,
            area.y,
            truncate_str(hint, left_max),
            Style::default().fg(theme.text_muted).bg(theme.header_bg),
        );
    }

    if area.width > rw + 4 {
        buf.set_string(
            area.x + area.width - rw,
            area.y,
            right,
            Style::default().fg(theme.text_dim).bg(theme.header_bg),
        );
    }
}
