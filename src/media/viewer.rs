use super::{Picture, png};
use crate::{projects, repository::Repo};
use anyhow::{Context, Result, ensure};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    style::ResetColor,
    terminal::{
        Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
        enable_raw_mode, size,
    },
};
use image::DynamicImage;
use ratatui::{buffer::Buffer, layout::Rect, style::Color, widgets::Widget};
use std::io::{self, IsTerminal, Write};
use std::process::{Command, Stdio};

mod native;
mod sixel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Graphics {
    Kitty {
        passthrough: bool,
    },
    Iterm {
        passthrough: bool,
    },
    Sixel {
        max_bytes: usize,
        cell: Option<(u16, u16)>,
    },
    Auto,
}

const KITTY: Graphics = Graphics::Kitty { passthrough: false };
const ITERM: Graphics = Graphics::Iterm { passthrough: false };
const SIXEL: Graphics = Graphics::Sixel {
    max_bytes: usize::MAX,
    cell: None,
};

fn direct_graphics(term: &str, program: &str) -> Option<Graphics> {
    if term == "dumb" || program == "apple_terminal" {
        return None;
    }
    // A multiplexer can inherit the outer terminal's environment even
    // when it does not forward its graphics commands.
    if term.starts_with("screen") || term.starts_with("tmux") || program == "tmux" {
        return Some(Graphics::Auto);
    }
    match (term, program) {
        ("xterm-kitty" | "kitty" | "xterm-ghostty" | "ghostty", _) | (_, "kitty" | "ghostty") => {
            Some(KITTY)
        }
        ("wezterm" | "iterm2", _) | (_, "iterm.app" | "iterm2" | "wezterm") => Some(ITERM),
        ("foot" | "foot-extra" | "mlterm" | "xterm-sixel" | "sixel" | "contour", _)
        | (_, "foot" | "mintty" | "contour" | "mlterm") => Some(SIXEL),
        _ => Some(Graphics::Auto),
    }
}

// tmux handles Sixel itself. Other protocols need explicit passthrough.
// Never infer the client from the server environment.
fn tmux_graphics(capabilities: &str, protocol: &str) -> Option<Graphics> {
    let parts: Vec<_> = capabilities.trim().split('|').collect();
    match parts.as_slice() {
        [_, _, _, "on" | "all", _, _, _] if matches!(protocol, "iterm" | "iterm2") => {
            Some(Graphics::Iterm { passthrough: true })
        }
        [term, _, _, "on" | "all", _, _, _]
            if protocol == "kitty"
                || (protocol == "auto" && direct_graphics(term, "") == Some(KITTY)) =>
        {
            Some(Graphics::Kitty { passthrough: true })
        }
        [_, features, "1", _, width, height, limit]
            if matches!(protocol, "auto" | "sixel")
                && features.split(',').any(|f| f == "sixel") =>
        {
            // Without cell dimensions tmux draws a rectangle of '+' placeholders.
            let cell = (width.parse().ok()?, height.parse().ok()?);
            (cell.0 > 0 && cell.1 > 0).then_some(Graphics::Sixel {
                max_bytes: limit.parse().ok()?,
                cell: Some(cell),
            })
        }
        _ => None,
    }
}

fn detect(repo: &Repo, inline: bool) -> Result<Graphics> {
    let protocol = std::env::var("FORKROCK_IMAGE_PROTOCOL")
        .unwrap_or_else(|_| "auto".into())
        .to_ascii_lowercase();
    ensure!(protocol != "pixels", "Pixels requested");
    if std::env::var_os("TMUX").is_some() {
        let pane = std::env::var("TMUX_PANE")?;
        ensure!(
            pane.strip_prefix('%')
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())),
            "Unknown tmux pane"
        );
        let output = projects::command(repo, "tmux")?
            .args([
                "display-message",
                "-p",
                "-t",
                &pane,
                concat!(
                    "#{client_termname}|#{client_termfeatures}|#{sixel_support}|",
                    "#{allow-passthrough}|#{client_cell_width}|#{client_cell_height}|#{input-buffer-size}"
                ),
            ])
            .output()?;
        ensure!(output.status.success(), "Cannot inspect tmux pane");
        return tmux_graphics(std::str::from_utf8(&output.stdout)?, &protocol)
            .context("No graphics in this pane");
    }
    let term = std::env::var("TERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let program = std::env::var("TERM_PROGRAM")
        .or_else(|_| std::env::var("LC_TERMINAL"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let graphics = match protocol.as_str() {
        "auto" => direct_graphics(&term, &program).context("No terminal graphics")?,
        "kitty" => KITTY,
        "iterm" | "iterm2" => ITERM,
        "sixel" => SIXEL,
        _ => anyhow::bail!("Unknown image protocol"),
    };
    if graphics != Graphics::Auto {
        return Ok(graphics);
    }
    if program.is_empty() && !term.starts_with("screen") && !term.starts_with("tmux") {
        if std::env::var_os("KITTY_WINDOW_ID").is_some() {
            return Ok(KITTY);
        }
        if std::env::var_os("ITERM_SESSION_ID").is_some()
            || std::env::var_os("WEZTERM_PANE").is_some()
        {
            return Ok(ITERM);
        }
    }
    // Only probe an unidentified terminal in the foreground. A preview
    // worker must never read keys from the interactive terminal.
    if !inline
        && let Ok(mut kitten) = projects::command(repo, "kitten")
        && kitten
            .args([
                "icat",
                "--detect-support",
                "--detection-timeout=2",
                "--passthrough=detect",
            ])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        return Ok(KITTY);
    }
    Ok(Graphics::Auto)
}

fn deletion(id: u32, passthrough: bool) -> String {
    let delete = format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\");
    if passthrough {
        format!("\x1bPtmux;{}\x1b\\", delete.replace('\x1b', "\x1b\x1b"))
    } else {
        delete
    }
}

fn send(command: &mut Command, frame: &[u8]) -> Result<Vec<u8>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .context("No image pipe")?
        .write_all(frame);
    if sent.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output()?;
    sent?;
    ensure!(output.status.success(), "Image renderer failed");
    Ok(output.stdout)
}

// An optional last resort for terminals that do not identify themselves.
fn chafa(
    repo: &Repo,
    image: &DynamicImage,
    area: Rect,
    probe: bool,
) -> Result<(&'static str, Vec<u8>)> {
    let (cols, rows) = (area.width, area.height);
    let mut command = projects::command(repo, "chafa")?;
    command
        .args([
            "--animate=off",
            "--passthrough=none",
            "--relative=on",
            "--align=center,center",
            "--polite=on",
            "--scale=max",
        ])
        .arg(format!("--view-size={cols}x{rows}"))
        .arg(format!("--size={}x{}", cols.min(160), rows.min(60)))
        .stdout(Stdio::piped());
    if probe {
        command.args(["--probe=0.25", "--probe-mode=ctty"]);
    } else {
        command.arg("--probe=off");
    }
    let data = send(command.arg("-"), &png(image)?)?;
    // Chafa can succeed with plain character art. Use our own consistent
    // block renderer unless the result really is a graphics stream.
    let mode = if data.windows(2).any(|s| s == b"\x1bP") {
        "Sixel"
    } else if data.windows(3).any(|s| s == b"\x1b_G") {
        "Kitty"
    } else if data.windows(7).any(|s| s == b"\x1b]1337;") {
        "iTerm2"
    } else {
        anyhow::bail!("No graphics response");
    };
    Ok((mode, data))
}

struct Graphic {
    mode: &'static str,
    rect: Rect,
    data: Vec<u8>,
    delete: Option<String>,
}

impl Graphic {
    fn prepare(repo: &Repo, image: &DynamicImage, area: Rect, inline: bool) -> Result<Self> {
        ensure!(!area.is_empty(), "No space for image");
        let mut delete = None;
        let (mode, rect, data) = match detect(repo, inline)? {
            Graphics::Kitty { passthrough } => {
                let mut nonce = [0; 4];
                getrandom::fill(&mut nonce)
                    .map_err(|_| anyhow::anyhow!("Cannot allocate a unique placement"))?;
                let id = u32::from_ne_bytes(nonce).max(1);
                delete = Some(deletion(id, passthrough));
                let rect = native::fit(image, area, native::cell_size());
                (
                    "Kitty",
                    rect,
                    native::kitty(&png(image)?, rect, id, passthrough)?,
                )
            }
            Graphics::Iterm { passthrough } => {
                let rect = native::fit(image, area, native::cell_size());
                (
                    "iTerm2",
                    rect,
                    native::iterm(&png(image)?, rect, passthrough),
                )
            }
            Graphics::Sixel { max_bytes, cell } => {
                let (rect, data) = native::raster(
                    image,
                    area,
                    cell.unwrap_or_else(native::cell_size),
                    max_bytes,
                )?;
                ("Sixel", rect, data)
            }
            Graphics::Auto => {
                let (mode, data) = chafa(repo, image, area, !inline)?;
                (mode, area, data)
            }
        };
        Ok(Self {
            mode,
            rect,
            data,
            delete,
        })
    }

    fn draw(&self, out: &mut impl Write) -> io::Result<()> {
        execute!(out, MoveTo(self.rect.x, self.rect.y))?;
        out.write_all(&self.data)
    }

    fn clear(&self, out: &mut impl Write) -> io::Result<()> {
        if let Some(delete) = &self.delete {
            out.write_all(delete.as_bytes())?;
            out.flush()?;
        }
        Ok(())
    }
}

/// Prepared off the UI thread. Only the foreground can write to the terminal.
pub struct Inline {
    area: Rect,
    graphic: Graphic,
}

impl Inline {
    pub fn prepare(repo: &Repo, image: &Picture, area: Rect) -> Result<Self> {
        let graphic = Graphic::prepare(repo, &image.frame, area, true)?;
        Ok(Self { area, graphic })
    }

    pub fn paint(&self, _repo: &Repo) -> Result<()> {
        let area = self.area;
        let mut out = io::stdout().lock();
        // Clear any block preview, including cells behind transparent pixels.
        write!(out, "\x1b7\x1b[0m")?;
        for y in area.y..area.bottom() {
            write!(out, "\x1b[{};{}H\x1b[{}X", y + 1, area.x + 1, area.width)?;
        }
        let result = self.graphic.draw(&mut out);
        write!(out, "\x1b8")?;
        out.flush()?;
        result.map_err(Into::into)
    }

    pub fn clear(&self) -> io::Result<()> {
        self.graphic.clear(&mut io::stdout())
    }
}

// One text cell holds two vertical samples. A checkerboard keeps transparent
// regions visible on both light and dark terminals.
fn samples(image: &DynamicImage, cols: u16, rows: u16) -> image::RgbaImage {
    let mut thumb = image
        .thumbnail(u32::from(cols.min(512)), 2 * u32::from(rows.min(256)))
        .into_rgba8();
    for (x, y, pixel) in thumb.enumerate_pixels_mut() {
        let bg = if (x / 4 + y / 4) % 2 == 0 { 48 } else { 80 };
        let a = u16::from(pixel[3]);
        for v in &mut pixel.0[..3] {
            *v = ((u16::from(*v) * a + bg * (255 - a)) / 255) as u8;
        }
    }
    thumb
}

impl Widget for &Picture {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let thumb = samples(&self.frame, area.width, area.height);
        let left = area.x + (area.width - thumb.width() as u16) / 2;
        let top = area.y + (area.height - thumb.height().div_ceil(2) as u16) / 2;
        for (x, y, pixel) in thumb.enumerate_pixels() {
            let [r, g, b, _] = pixel.0;
            let cell = &mut buf[(left + x as u16, top + (y / 2) as u16)];
            if y % 2 == 0 {
                cell.set_char('▀').set_fg(Color::Rgb(r, g, b));
            } else {
                cell.set_bg(Color::Rgb(r, g, b));
            }
        }
    }
}

fn blocks(out: &mut impl Write, image: &DynamicImage, cols: u16, rows: u16) -> io::Result<()> {
    let thumb = samples(image, cols, rows);
    let left = (u32::from(cols) - thumb.width()) / 2 + 1;
    let top = (u32::from(rows) - thumb.height().div_ceil(2)) / 2 + 1;
    let mut line = Vec::new();
    for y in (0..thumb.height()).step_by(2) {
        line.clear();
        write!(line, "\x1b[{};{left}H", top + y / 2)?;
        for x in 0..thumb.width() {
            let [r, g, b, _] = thumb.get_pixel(x, y).0;
            write!(line, "\x1b[38;2;{r};{g};{b}m")?;
            if y + 1 < thumb.height() {
                let [r, g, b, _] = thumb.get_pixel(x, y + 1).0;
                write!(line, "\x1b[48;2;{r};{g};{b}m▀")?;
            } else {
                write!(line, "\x1b[49m▀")?;
            }
        }
        out.write_all(&line)?;
    }
    write!(out, "\x1b[0m")
}

enum Action {
    Close,
    Toggle,
    Resize,
}

fn wait() -> io::Result<Action> {
    loop {
        match event::read()? {
            Event::Resize(..) => return Ok(Action::Resize),
            Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => return Ok(Action::Close),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(Action::Close);
                }
                KeyCode::Char('p' | 'з') => return Ok(Action::Toggle),
                _ => {}
            },
            _ => {}
        }
    }
}

fn run(repo: &Repo, image: &DynamicImage, out: &mut impl Write) -> Result<()> {
    let mut pixels = false;
    let mut renderer = None;
    let mut resized = true;
    loop {
        let (cols, rows) = size()?;
        ensure!(cols >= 8 && rows >= 5, "Terminal too small");
        if resized {
            let area = Rect::new(0, 0, cols - 1, rows - 3);
            renderer = Graphic::prepare(repo, image, area, false).ok();
            resized = false;
        }
        execute!(out, Clear(ClearType::All), MoveTo(0, 0))?;
        let mut mode = "Pixels";
        if !pixels && let Some(r) = &renderer {
            if let Err(error) = r.draw(out) {
                r.clear(out)?;
                return Err(error.into());
            }
            mode = r.mode;
        } else {
            blocks(out, image, cols - 1, rows - 3)?;
        }
        let switch = match (&renderer, pixels) {
            (None, _) => "",
            (_, true) => "  p graphics",
            (_, false) => "  p pixels",
        };
        let hint = if cols >= 48 {
            format!("{mode}{switch}  Press Enter or Esc to close")
        } else {
            format!("Esc close  {mode}{switch}")
        };
        let action = (|| {
            write!(
                out,
                "\x1b[{rows};1H{}",
                &hint[..hint.len().min(usize::from(cols - 1))]
            )?;
            out.flush()?;
            wait()
        })();
        if !pixels && let Some(r) = &renderer {
            r.clear(out)?;
        }
        match action? {
            Action::Close => return Ok(()),
            Action::Resize => resized = true,
            Action::Toggle if renderer.is_some() => pixels = !pixels,
            _ => {}
        }
    }
}

pub(super) fn show(repo: &Repo, image: &DynamicImage) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "Interactive terminal required"
    );
    let mut stdout = io::stdout();
    enable_raw_mode()?;
    let result = execute!(stdout, EnterAlternateScreen, Hide)
        .map_err(Into::into)
        .and_then(|_| run(repo, image, &mut stdout));
    let cleanup = execute!(stdout, ResetColor, Show, LeaveAlternateScreen);
    let restored = disable_raw_mode();
    cleanup?;
    restored?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn terminal_identification_does_not_depend_on_the_cpu_or_helpers() {
        for (term, program, expected) in [
            ("xterm-kitty", "", Some(KITTY)),
            ("xterm-ghostty", "", Some(KITTY)),
            ("xterm-256color", "ghostty", Some(KITTY)),
            ("xterm-256color", "iterm.app", Some(ITERM)),
            ("xterm-256color", "iterm2", Some(ITERM)),
            ("xterm-256color", "wezterm", Some(ITERM)),
            ("foot", "", Some(SIXEL)),
            ("xterm-256color", "mintty", Some(SIXEL)),
            ("xterm-256color", "", Some(Graphics::Auto)),
            ("screen-256color", "iterm.app", Some(Graphics::Auto)),
            ("tmux-256color", "ghostty", Some(Graphics::Auto)),
            ("xterm-256color", "apple_terminal", None),
            ("dumb", "kitty", None),
        ] {
            assert_eq!(direct_graphics(term, program), expected, "{term} {program}");
        }
    }

    #[test]
    fn tmux_requires_a_capable_client_and_server() {
        assert_eq!(
            tmux_graphics(
                "xterm-256color|rgb,sixel,title|1|off|10|20|1048576\n",
                "auto"
            ),
            Some(Graphics::Sixel {
                max_bytes: 1048576,
                cell: Some((10, 20))
            })
        );
        for pane in [
            "xterm-256color|rgb,nosixel|1|on|10|20|1048576",
            "xterm-256color|sixel|0|on|10|20|1048576",
            "xterm-256color|sixel|1|off|0|0|1048576",
            "xterm-256color|sixel|1|off|10||1048576",
            "kitty|rgb|0|off|10|20|1048576",
            "",
        ] {
            assert_eq!(tmux_graphics(pane, "auto"), None, "{pane}");
        }
        assert_eq!(
            tmux_graphics("xterm-kitty|rgb||on|||", "auto"),
            Some(Graphics::Kitty { passthrough: true })
        );
        assert_eq!(
            tmux_graphics("xterm-ghostty|rgb||all|||", "auto"),
            Some(Graphics::Kitty { passthrough: true })
        );
        assert_eq!(
            tmux_graphics("xterm-256color|rgb||on|||", "iterm2"),
            Some(Graphics::Iterm { passthrough: true })
        );
        for protocol in ["iterm2", "kitty"] {
            assert_eq!(tmux_graphics("xterm-kitty|rgb||off|||", protocol), None);
        }
    }

    #[test]
    fn scoped_cleanup() {
        assert_eq!(deletion(101, false), "\x1b_Ga=d,d=I,i=101,q=2\x1b\\");
        assert_eq!(
            deletion(101, true),
            "\x1bPtmux;\x1b\x1b_Ga=d,d=I,i=101,q=2\x1b\x1b\\\x1b\\"
        );
    }

    #[test]
    fn blocks_center_two_samples_per_cell_and_blend_alpha() -> Result<()> {
        let pixels = RgbaImage::from_fn(1, 2, |_, y| {
            if y == 0 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 0])
            }
        });
        let mut output = Vec::new();
        blocks(&mut output, &DynamicImage::ImageRgba8(pixels), 5, 1)?;
        assert_eq!(
            String::from_utf8(output)?,
            "\x1b[1;3H\x1b[38;2;255;0;0m\x1b[48;2;48;48;48m▀\x1b[0m"
        );
        let mut output = Vec::new();
        blocks(&mut output, &DynamicImage::new_rgb8(5, 3), 5, 2)?;
        let text = String::from_utf8(output)?;
        assert_eq!(text.matches('▀').count(), 10);
        assert!(text.contains("\x1b[2;1H") && text.ends_with("\x1b[49m▀\x1b[0m"));
        Ok(())
    }
}
