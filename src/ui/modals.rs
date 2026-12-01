use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Widget};

use crate::app::{App, Modal};
use crate::ui::theme::Theme;
use crate::ui::views::processes::truncate_str;
use crate::util::format_bytes;

pub fn render_modal(app: &mut App, area: Rect, buf: &mut Buffer, theme: &Theme) {
    let Some(modal) = app.modal.clone() else {
        app.hit_areas.modal_buttons.clear();
        return;
    };

    // Subtle dim backdrop effect over background text
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            buf[(x, y)].set_fg(theme.text_dim);
        }
    }

    app.hit_areas.modal_buttons.clear();

    match modal {
        Modal::ConfirmKill {
            label,
            selected_btn,
            ..
        } => {
            let popup = centered_rect(58.min(area.width.saturating_sub(4)), 10, area);
            Clear.render(popup, buf);
            let block = Block::default()
                .title(" End task ")
                .title_style(
                    Style::default()
                        .fg(theme.danger)
                        .add_modifier(Modifier::BOLD),
                )
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.danger))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(popup);
            block.render(popup, buf);

            let prompt = format!("End {}?", label);
            buf.set_string(
                inner.x + 2,
                inner.y + 1,
                truncate_str(&prompt, inner.width.saturating_sub(4) as usize),
                Style::default()
                    .fg(theme.text)
                    .bg(theme.surface)
                    .add_modifier(Modifier::BOLD),
            );
            buf.set_string(
                inner.x + 2,
                inner.y + 3,
                "Unsaved work in this application may be lost.",
                Style::default().fg(theme.text_muted).bg(theme.surface),
            );

            // Clickable buttons row
            let btns = [
                (" End (SIGTERM) ", theme.warn),
                (" Force (SIGKILL) ", theme.danger),
                (" Cancel ", theme.text_muted),
            ];
            let btn_y = inner.y + inner.height.saturating_sub(2);
            let mut bx = inner.x + 2;
            for (idx, (text, accent)) in btns.iter().enumerate() {
                let w = text.len() as u16;
                if bx + w > inner.x + inner.width {
                    break;
                }
                let r = Rect::new(bx, btn_y, w, 1);
                app.hit_areas.modal_buttons.push((r, idx));
                let style = if idx == selected_btn {
                    Style::default()
                        .bg(*accent)
                        .fg(theme.bg)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().bg(theme.surface_alt).fg(*accent)
                };
                buf.set_string(bx, btn_y, *text, style);
                bx += w + 2;
            }
        }
        Modal::ProcessDetail(detail) => {
            let w = 74.min(area.width.saturating_sub(4));
            let h = 19.min(area.height.saturating_sub(4));
            let popup = centered_rect(w, h, area);
            Clear.render(popup, buf);

            let title = format!(" {} (PID {}) ", detail.info.name, detail.info.pid);
            let block = Block::default()
                .title(title)
                .title_style(
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.border_focus))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(popup);
            block.render(popup, buf);

            let rows = [
                ("PID / Parent:", format!("{} / {}", detail.info.pid, detail.info.ppid)),
                ("User:", format!("{} (UID {})", detail.info.user, detail.info.uid)),
                (
                    "State / Nice:",
                    format!("{}  ·  Nice {}  ·  {} threads", detail.info.state, detail.info.nice, detail.info.threads),
                ),
                (
                    "CPU / Memory:",
                    format!(
                        "{:.1}% CPU  ·  {} RSS ({:.1}%)  ·  {} Virt",
                        detail.info.cpu_percent,
                        format_bytes(detail.info.mem_rss_bytes),
                        detail.info.mem_percent,
                        format_bytes(detail.info.mem_virt_bytes)
                    ),
                ),
                (
                    "Total Disk I/O:",
                    format!(
                        "Read {}  ·  Write {}",
                        format_bytes(detail.total_read_bytes),
                        format_bytes(detail.total_write_bytes)
                    ),
                ),
                ("Open FDs:", detail.open_fds.to_string()),
                ("Executable:", detail.exe_path),
                ("Working Dir:", detail.cwd),
                ("CGroup:", detail.cgroup),
                ("Command:", detail.info.cmdline),
            ];

            let label_w = 16u16;
            for (i, (k, v)) in rows.iter().enumerate() {
                let y = inner.y + 1 + i as u16;
                if y >= inner.y + inner.height.saturating_sub(2) {
                    break;
                }
                buf.set_string(
                    inner.x + 2,
                    y,
                    *k,
                    Style::default().fg(theme.text_dim).bg(theme.surface),
                );
                let vw = inner.width.saturating_sub(label_w + 4) as usize;
                buf.set_string(
                    inner.x + 2 + label_w,
                    y,
                    truncate_str(v, vw),
                    Style::default().fg(theme.text).bg(theme.surface),
                );
            }

            let footer_y = inner.y + inner.height.saturating_sub(1);
            buf.set_string(
                inner.x + 2,
                footer_y,
                "[Del/k] End task   [+/-] Adjust nice   [Esc/Enter] Close",
                Style::default().fg(theme.text_muted).bg(theme.surface),
            );
        }
        Modal::ServiceDetail {
            name,
            scope,
            status_text,
        } => {
            let w = 84.min(area.width.saturating_sub(4));
            let h = 22.min(area.height.saturating_sub(4));
            let popup = centered_rect(w, h, area);
            Clear.render(popup, buf);

            let title = format!(" {}.service ({}) ", name, scope.label());
            let block = Block::default()
                .title(title)
                .title_style(
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.border_focus))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(popup);
            block.render(popup, buf);

            let max_lines = inner.height.saturating_sub(2) as usize;
            let max_w = inner.width.saturating_sub(3) as usize;
            for (i, line) in status_text.lines().take(max_lines).enumerate() {
                let style = if line.contains("active (running)") {
                    Style::default().fg(theme.ok).bg(theme.surface)
                } else if line.contains("failed") {
                    Style::default().fg(theme.danger).bg(theme.surface)
                } else {
                    Style::default().fg(theme.text_muted).bg(theme.surface)
                };
                buf.set_string(
                    inner.x + 2,
                    inner.y + i as u16,
                    truncate_str(line, max_w),
                    style,
                );
            }

            let footer_y = inner.y + inner.height.saturating_sub(1);
            let hint = if scope == crate::collectors::services::ServiceScope::User {
                "[s] Start   [x] Stop   [r] Restart   [Esc] Close"
            } else {
                "[Esc/Enter] Close   (Switch to User scope with 'u' for direct start/stop)"
            };
            buf.set_string(
                inner.x + 2,
                footer_y,
                truncate_str(hint, max_w),
                Style::default().fg(theme.accent).bg(theme.surface),
            );
        }
        Modal::Help => {
            let w = 68.min(area.width.saturating_sub(4));
            let h = 22.min(area.height.saturating_sub(4));
            let popup = centered_rect(w, h, area);
            Clear.render(popup, buf);

            let block = Block::default()
                .title(" ttop — Keyboard & Mouse Guide ")
                .title_style(
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.border_focus))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(popup);
            block.render(popup, buf);

            let items = [
                ("1 - 5 / Tab", "Switch tabs (Overall, Processes, Performance, Services, Details)"),
                ("Mouse", "Click tabs, cards to drill down, column headers to sort & scroll"),
                ("↑ / ↓ / j / k", "Navigate rows or Performance hardware cards"),
                ("Enter / Space", "Expand app group or inspect process / service details"),
                ("/", "Focus search bar (filter processes, PIDs, or services)"),
                ("Del / x", "End task (safe SIGTERM / SIGKILL confirmation dialog)"),
                ("g", "Toggle Grouped (Windows-style) vs Flat process list"),
                ("v", "Toggle CPU Overall graph vs Logical Processors grid"),
                ("u", "Toggle System vs User systemd services"),
                ("+ / -", "Adjust process nice priority (user-owned processes)"),
                ("p", "Pause / resume live updates (freeze list)"),
                ("s", "Cycle update speed (Fast 0.5s / Normal 1s / Slow 2s)"),
                ("t", "Cycle theme (Mica Dark / Nord / OLED Dark)"),
                ("q / Ctrl+C", "Quit ttop"),
            ];

            for (i, (k, desc)) in items.iter().enumerate() {
                let y = inner.y + 1 + i as u16;
                if y >= inner.y + inner.height.saturating_sub(2) {
                    break;
                }
                buf.set_string(
                    inner.x + 2,
                    y,
                    format!("{:<15}", k),
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.surface)
                        .add_modifier(Modifier::BOLD),
                );
                buf.set_string(
                    inner.x + 18,
                    y,
                    truncate_str(desc, inner.width.saturating_sub(20) as usize),
                    Style::default().fg(theme.text).bg(theme.surface),
                );
            }

            let fy = inner.y + inner.height.saturating_sub(1);
            buf.set_string(
                inner.x + 2,
                fy,
                "Press Esc, Enter, or ? to close",
                Style::default().fg(theme.text_muted).bg(theme.surface),
            );
        }
    }
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width.min(area.width), height.min(area.height))
}
