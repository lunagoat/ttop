use std::time::{Duration, Instant};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;

use crate::app::{App, Modal, OverallCardTarget, PerfResource, Tab, UpdateSpeed};
use crate::collectors::services::ServiceScope;

pub fn handle_event(app: &mut App, event: Event) {
    match event {
        Event::Key(key) => {
            if key.kind == KeyEventKind::Press {
                handle_key(app, key);
            }
        }
        Event::Mouse(mouse) => handle_mouse(app, mouse),
        _ => {}
    }
}

fn handle_key(app: &mut App, key: KeyEvent) {
    // Global hard quit
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    // 1. Modal active? Route all keys to modal
    if let Some(modal) = app.modal.clone() {
        match modal {
            Modal::ConfirmKill {
                pids,
                label,
                selected_btn,
            } => match key.code {
                KeyCode::Esc | KeyCode::Char('q') => app.modal = None,
                KeyCode::Left | KeyCode::Char('h') => {
                    app.modal = Some(Modal::ConfirmKill {
                        pids,
                        label,
                        selected_btn: selected_btn.saturating_sub(1),
                    });
                }
                KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                    app.modal = Some(Modal::ConfirmKill {
                        pids,
                        label,
                        selected_btn: (selected_btn + 1) % 3,
                    });
                }
                KeyCode::Enter => {
                    app.modal = None;
                    match selected_btn {
                        0 => app.execute_kill(&pids, false),
                        1 => app.execute_kill(&pids, true),
                        _ => {}
                    }
                }
                _ => {}
            },
            Modal::ProcessDetail(detail) => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => app.modal = None,
                KeyCode::Delete | KeyCode::Char('k') | KeyCode::Char('x') => {
                    app.modal = Some(Modal::ConfirmKill {
                        pids: vec![detail.info.pid],
                        label: format!("{} (PID {})", detail.info.name, detail.info.pid),
                        selected_btn: 0,
                    });
                }
                KeyCode::Char('+') | KeyCode::Char('=') => {
                    app.renice_selected(-1);
                    if let Some(updated) = app.collector.processes.inspect_pid(detail.info.pid) {
                        app.modal = Some(Modal::ProcessDetail(updated));
                    }
                }
                KeyCode::Char('-') => {
                    app.renice_selected(1);
                    if let Some(updated) = app.collector.processes.inspect_pid(detail.info.pid) {
                        app.modal = Some(Modal::ProcessDetail(updated));
                    }
                }
                _ => {}
            },
            Modal::ServiceDetail { name, scope, .. } => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => app.modal = None,
                KeyCode::Char('s') if scope == ServiceScope::User => {
                    app.service_action("start");
                    app.modal = None;
                }
                KeyCode::Char('x') if scope == ServiceScope::User => {
                    app.service_action("stop");
                    app.modal = None;
                }
                KeyCode::Char('r') if scope == ServiceScope::User => {
                    app.service_action("restart");
                    app.modal = None;
                }
                _ => {
                    let _ = name;
                }
            },
            Modal::Help => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?') | KeyCode::Char('q') => {
                    app.modal = None;
                }
                _ => {}
            },
        }
        return;
    }

    // 2. Search input focused?
    if app.search_focused {
        match key.code {
            KeyCode::Esc => {
                app.search_focused = false;
                app.search_query.clear();
                app.rebuild_process_rows();
            }
            KeyCode::Enter => {
                app.search_focused = false;
            }
            KeyCode::Backspace => {
                app.search_query.pop();
                app.rebuild_process_rows();
            }
            KeyCode::Char(c) => {
                app.search_query.push(c);
                app.proc_selected = 0;
                app.proc_scroll = 0;
                app.details_selected = 0;
                app.service_selected = 0;
                app.rebuild_process_rows();
            }
            _ => {}
        }
        return;
    }

    // 3. Normal navigation & shortcuts
    match key.code {
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Esc => {
            if !app.search_query.is_empty() {
                app.search_query.clear();
                app.rebuild_process_rows();
            }
        }
        KeyCode::Char('/') => {
            app.search_focused = true;
        }
        KeyCode::Char('?') | KeyCode::F(1) => {
            app.modal = Some(Modal::Help);
        }
        KeyCode::Char('1') => app.tab = Tab::Overall,
        KeyCode::Char('2') => app.tab = Tab::Processes,
        KeyCode::Char('3') => app.tab = Tab::Performance,
        KeyCode::Char('4') => app.tab = Tab::Services,
        KeyCode::Char('5') => app.tab = Tab::Details,
        KeyCode::Tab => app.tab = app.tab.next(),
        KeyCode::BackTab => app.tab = app.tab.prev(),

        KeyCode::Down | KeyCode::Char('j') => app.move_selection(1),
        KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1),
        KeyCode::PageDown => app.move_selection(12),
        KeyCode::PageUp => app.move_selection(-12),
        KeyCode::Home => app.move_selection(-10_000),
        KeyCode::End => app.move_selection(10_000),

        KeyCode::Enter | KeyCode::Char(' ') => app.activate_selected(),
        KeyCode::Right | KeyCode::Char('l') => {
            if app.tab == Tab::Processes {
                app.activate_selected();
            }
        }
        KeyCode::Char('i') => app.inspect_selected_process(),
        KeyCode::Delete | KeyCode::Char('x') => app.open_end_task_modal(),

        KeyCode::Char('g') if app.tab == Tab::Processes => {
            app.grouped_mode = !app.grouped_mode;
            app.rebuild_process_rows();
        }
        KeyCode::Char('v') if app.tab == Tab::Performance && app.perf_selected == PerfResource::Cpu => {
            app.toggle_cpu_mode();
        }
        KeyCode::Char('u') if app.tab == Tab::Services => {
            app.service_scope = match app.service_scope {
                ServiceScope::System => ServiceScope::User,
                ServiceScope::User => ServiceScope::System,
            };
            app.service_selected = 0;
            app.service_scroll = 0;
        }
        KeyCode::Char('+') | KeyCode::Char('=') => app.renice_selected(-1),
        KeyCode::Char('-') => app.renice_selected(1),

        KeyCode::Char('p') => {
            app.speed = if app.speed == UpdateSpeed::Paused {
                UpdateSpeed::Normal
            } else {
                UpdateSpeed::Paused
            };
            app.set_toast(format!("Update speed: {}", app.speed.label()), false);
        }
        KeyCode::Char('s') => {
            app.speed = app.speed.next();
            app.set_toast(format!("Update speed: {}", app.speed.label()), false);
        }
        KeyCode::Char('r') => {
            app.refresh_now();
            app.collector.services.force_refresh();
            app.set_toast("Refreshed", false);
        }
        KeyCode::Char('t') => {
            app.theme_kind = app.theme_kind.next();
            app.set_toast(format!("Theme: {}", app.theme_kind.name()), false);
        }
        _ => {}
    }
}

fn handle_mouse(app: &mut App, mouse: MouseEvent) {
    let col = mouse.column;
    let row = mouse.row;

    match mouse.kind {
        MouseEventKind::ScrollDown => {
            if app.modal.is_none() {
                app.move_selection(3);
            }
        }
        MouseEventKind::ScrollUp => {
            if app.modal.is_none() {
                app.move_selection(-3);
            }
        }
        MouseEventKind::Down(MouseButton::Left) => {
            // Check modal buttons first
            if let Some(modal) = app.modal.clone() {
                if let Modal::ConfirmKill { pids, .. } = modal {
                    for (rect, btn_idx) in &app.hit_areas.modal_buttons.clone() {
                        if contains(*rect, col, row) {
                            app.modal = None;
                            match *btn_idx {
                                0 => app.execute_kill(&pids, false),
                                1 => app.execute_kill(&pids, true),
                                _ => {}
                            }
                            return;
                        }
                    }
                }
                return;
            }

            // Search box click
            if let Some(sb) = app.hit_areas.search_box {
                if contains(sb, col, row) {
                    app.search_focused = true;
                    return;
                }
            }
            app.search_focused = false;

            // Top action buttons
            for (rect, action) in app.hit_areas.top_actions.clone() {
                if contains(rect, col, row) {
                    app.handle_top_action(action);
                    return;
                }
            }

            // Left nav rail tabs
            for (rect, tab) in app.hit_areas.nav_items.clone() {
                if contains(rect, col, row) {
                    app.tab = tab;
                    return;
                }
            }

            // Overall dashboard drill-down cards
            if app.tab == Tab::Overall {
                for (rect, target) in app.hit_areas.overall_cards.clone() {
                    if contains(rect, col, row) {
                        match target {
                            OverallCardTarget::Perf(res) => {
                                app.perf_selected = res;
                                app.tab = Tab::Performance;
                            }
                            OverallCardTarget::Tab(t) => {
                                app.tab = t;
                            }
                        }
                        return;
                    }
                }
            }

            // Performance resource cards
            if app.tab == Tab::Performance {
                for (rect, res) in app.hit_areas.perf_cards.clone() {
                    if contains(rect, col, row) {
                        app.perf_selected = res;
                        return;
                    }
                }
            }

            // Table sort column headers
            for (rect, sort_col) in app.hit_areas.table_headers.clone() {
                if contains(rect, col, row) {
                    app.toggle_sort(sort_col);
                    return;
                }
            }

            // Table body row click (+ double-click detection!)
            if let Some(body) = app.hit_areas.table_body {
                if contains(body, col, row) {
                    let clicked_row =
                        app.hit_areas.table_scroll_offset + (row - body.y) as usize;
                    let is_double = app
                        .last_click
                        .is_some_and(|(t, lc, lr)| {
                            t.elapsed() < Duration::from_millis(380)
                                && lc.abs_diff(col) <= 2
                                && lr == row
                        });
                    app.last_click = Some((Instant::now(), col, row));

                    match app.tab {
                        Tab::Overall => {
                            let len = app.overall_top_groups().len();
                            if clicked_row < len {
                                app.overall_selected = clicked_row;
                                if is_double {
                                    app.activate_selected();
                                }
                            }
                        }
                        Tab::Processes => {
                            if let Some(r) = app.cached_proc_rows.get(clicked_row) {
                                if r.is_selectable() {
                                    app.proc_selected = clicked_row;
                                    if is_double {
                                        app.activate_selected();
                                    }
                                }
                            }
                        }
                        Tab::Details => {
                            let len = app.details_processes().len();
                            if clicked_row < len {
                                app.details_selected = clicked_row;
                                if is_double {
                                    app.activate_selected();
                                }
                            }
                        }
                        Tab::Services => {
                            let len = app.filtered_services().len();
                            if clicked_row < len {
                                app.service_selected = clicked_row;
                                if is_double {
                                    app.activate_selected();
                                }
                            }
                        }
                        Tab::Performance => {}
                    }
                }
            }
        }
        _ => {}
    }
}

fn contains(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}
