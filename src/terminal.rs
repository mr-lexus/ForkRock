use anyhow::{Result, ensure};
use crossterm::{
    cursor::Show,
    event::{
        DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
        EnableFocusChange, EnableMouseCapture,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io::{self, IsTerminal, Stdout};

pub struct Screen {
    pub terminal: Terminal<CrosstermBackend<Stdout>>,
    pub mouse: bool,
}

fn leave() {
    let _ = execute!(
        io::stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        DisableFocusChange,
        Show,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}

impl Screen {
    pub fn start() -> Result<Self> {
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "Interactive terminal required. See forkrock --help for CLI commands."
        );
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            leave();
            previous(p)
        }));
        let mut screen = Self {
            terminal: Terminal::new(CrosstermBackend::new(io::stdout()))?,
            mouse: true,
        };
        screen.enter()?;
        Ok(screen)
    }
    fn enter(&mut self) -> Result<()> {
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableFocusChange,
            EnableBracketedPaste
        )?;
        self.capture(self.mouse)?;
        self.terminal.clear()?;
        Ok(())
    }
    pub fn capture(&mut self, on: bool) -> Result<()> {
        if on {
            execute!(io::stdout(), EnableMouseCapture)?
        } else {
            execute!(io::stdout(), DisableMouseCapture)?
        }
        self.mouse = on;
        Ok(())
    }
    pub fn suspend<T>(&mut self, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        leave();
        let result = operation();
        self.enter()?;
        result
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        leave();
    }
}
