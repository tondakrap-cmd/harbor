mod ui;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    io::{self, IsTerminal},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}
fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
}
fn run() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = harbor_core::cli::run(&args) {
        std::process::exit(code);
    }
    if args.iter().any(|a| a == "--version") {
        println!("harbor-tui {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--help") {
        println!("harbor-tui [--demo] [--ascii] [--colors=16|mono|truecolor]\nF1 nebo ? nápověda • : hledat akci • / filtr • F2 SQL • F3 profily • F5 obnovit\nF10, F9 nebo Alt+M nabídka • Ctrl+C konec • minimálně 56 × 16\nBez --demo se aplikace nepřipojí automaticky k žádnému serveru.\n\n{}\n{}", harbor_core::cli::USAGE, harbor_core::cli::PLATFORM_HELP);
        return Ok(());
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(
            "Harbor TUI potřebuje interaktivní terminál (v SSH použijte PTY, například ssh -t).",
        ));
    }
    let stop = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    for signal in [
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        hook(info);
    }));
    let mut app = ui::App::new(&args);
    let result = interactive(&mut app, &stop);
    // A closed SSH transport can end the event loop independently of the keyboard.
    // Restore the terminal first, then let accepted jobs finish on their own threads.
    app.finish_jobs();
    result
}
fn interactive(app: &mut ui::App, stop: &AtomicBool) -> io::Result<()> {
    let _guard = TerminalGuard;
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    terminal.clear()?;
    while !app.quit && !stop.load(Ordering::Relaxed) {
        app.tick();
        let area = terminal.draw(|frame| app.draw(frame))?.area;
        if event::poll(app.wakeup().min(Duration::from_millis(500)))? {
            if let Event::Key(key) = event::read()? {
                // Never accept a blind confirmation in an undersized SSH pane.
                if ui::App::fits(area)
                    || key.modifiers.contains(event::KeyModifiers::CONTROL)
                        && key.code == event::KeyCode::Char('c')
                {
                    app.key(key);
                }
            }
        }
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
