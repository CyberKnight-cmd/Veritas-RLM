//! `veritas tui`: the demo. Ask with a live deadline, read cited pages, browse the ledger,
//! contradictions, the library and eval passes, all in the terminal and offline.
mod app;
pub mod highlight;
mod ui;

pub use app::Opts;
use anyhow::Result;
use ratatui::crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind};
use ratatui::crossterm::execute;
use runtime::ask::Ctx;
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Points fd 2 at `log` until dropped: library warnings (ONNX Runtime, runtime eprintln!) would tear the screen.
struct StderrTo(i32);

impl StderrTo {
    fn new(log: &std::path::Path) -> Option<StderrTo> {
        use std::os::fd::IntoRawFd;
        let f = std::fs::OpenOptions::new().create(true).append(true).open(log).ok()?.into_raw_fd();
        // SAFETY: plain fd juggling on fds we own; restored in Drop.
        unsafe {
            let saved = libc::dup(2);
            libc::dup2(f, 2);
            libc::close(f);
            (saved >= 0).then_some(StderrTo(saved))
        }
    }
}

impl Drop for StderrTo {
    fn drop(&mut self) {
        // SAFETY: self.0 is the dup of the original stderr taken in new().
        unsafe {
            libc::dup2(self.0, 2);
            libc::close(self.0);
        }
    }
}

/// Blocking: run it on a blocking thread inside a Tokio runtime (asks are spawned onto that runtime).
pub fn run(ctx: Arc<Ctx>, opts: Opts) -> Result<()> {
    let _quiet = StderrTo::new(&opts.log);
    let (tx, rx) = mpsc::channel();
    let mut app = app::App::new(ctx, tokio::runtime::Handle::current(), tx, opts);
    let mut term = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    let res = (|| -> Result<()> {
        while !app.quit {
            term.draw(|f| ui::draw(f, &mut app))?;
            if event::poll(Duration::from_millis(80))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => app.key(k),
                    Event::Mouse(m) => app.mouse(m),
                    Event::Paste(t) => app.paste(&t),
                    _ => {}
                }
            }
            while let Ok(m) = rx.try_recv() {
                app.msg(m);
            }
        }
        Ok(())
    })();
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    res
}
