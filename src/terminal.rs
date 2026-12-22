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
use std::time::Duration;

#[cfg(windows)]
mod windows;

pub struct Screen {
    pub terminal: Terminal<CrosstermBackend<Stdout>>,
    pub mouse: bool,
    #[cfg(windows)]
    input: windows::Input,
}

fn leave() {
    #[cfg(windows)]
    let _ = windows::mouse(false);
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
            #[cfg(windows)]
            input: windows::Input::new()?,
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
        #[cfg(windows)]
        {
            self.input.enable()?;
            windows::mouse(on)?;
        }
        self.mouse = on;
        Ok(())
    }
    pub fn next_event(&mut self, timeout: Duration) -> io::Result<Option<crossterm::event::Event>> {
        #[cfg(windows)]
        return self.input.next(timeout);
        #[cfg(not(windows))]
        if crossterm::event::poll(timeout)? {
            crossterm::event::read().map(Some)
        } else {
            Ok(None)
        }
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
