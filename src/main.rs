mod app;
mod collectors;
mod config;
mod input;
mod ui;
mod util;

use std::io;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::app::{App, Tab};
use crate::config::Config;
use crate::ui::theme::ThemeKind;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = Config::load();
    let mut initial_tab = Tab::Overall;
    let mut initial_theme = cfg.theme;
    let mut theme_cli_override = false;
    let mut snapshot_mode = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-v" | "--version" => {
                println!("ttop 0.1.0");
                return Ok(());
            }
            "--tab" => {
                if let Some(t) = args.get(i + 1) {
                    initial_tab = match t.to_lowercase().as_str() {
                        "overall" | "overview" => Tab::Overall,
                        "processes" | "proc" => Tab::Processes,
                        "performance" | "perf" => Tab::Performance,
                        "services" | "svc" => Tab::Services,
                        "details" => Tab::Details,
                        _ => Tab::Overall,
                    };
                    i += 1;
                }
            }
            "--theme" => {
                if let Some(th) = args.get(i + 1) {
                    if let Some(kind) = ThemeKind::from_key(th) {
                        initial_theme = kind;
                        theme_cli_override = true;
                    }
                    i += 1;
                }
            }
            "--snapshot" => {
                snapshot_mode = true;
            }
            _ => {}
        }
        i += 1;
    }

    let mut app = App::new();
    app.tab = initial_tab;
    app.theme_kind = initial_theme;

    if snapshot_mode {
        // Non-interactive 1-frame render into a TestBackend for headless visual verification
        use ratatui::backend::TestBackend;
        let backend = TestBackend::new(124, 34);
        let mut terminal = Terminal::new(backend)?;
        std::thread::sleep(Duration::from_millis(250));
        app.refresh_now();
        terminal.draw(|f| {
            let area = f.area();
            ui::render(&mut app, area, f.buffer_mut());
        })?;
        let buf = terminal.backend().buffer();
        for y in 0..buf.area.height {
            let mut line = String::new();
            for x in 0..buf.area.width {
                line.push_str(buf[(x, y)].symbol());
            }
            println!("{}", line);
        }
        return Ok(());
    }

    // Install panic hook so terminal is always cleanly restored
    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let run_res = run_loop(&mut terminal, &mut app);

    if !theme_cli_override {
        app.save_config();
    }

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    run_res
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    while !app.should_quit {
        app.tick();

        terminal.draw(|frame| {
            let area = frame.area();
            ui::render(app, area, frame.buffer_mut());
        })?;

        // Poll smoothly at ~30fps for zero-lag input while keeping CPU usage negligible
        if event::poll(Duration::from_millis(33))? {
            let ev = event::read()?;
            input::handle_event(app, ev);
            // Drain any burst events (like fast mouse scrolling)
            while event::poll(Duration::from_millis(0))? {
                let ev = event::read()?;
                input::handle_event(app, ev);
            }
        }
    }
    Ok(())
}

fn print_help() {
    println!(
        "ttop 0.1.0 — A calm, Windows Task Manager-inspired terminal task manager for CachyOS\n\
         \n\
         USAGE:\n\
             ttop [OPTIONS]\n\
         \n\
         OPTIONS:\n\
             --tab <overall|processes|performance|services|details>   Start on a specific tab\n\
             --theme <mica|nord|oled>                                 Select initial color theme\n\
             -v, --version                                    Print version\n\
             -h, --help                                       Print help"
    );
}
