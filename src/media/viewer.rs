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

#[derive(Debug, PartialEq, Eq)]
enum Graphics {
    Kitty { passthrough: bool },
    Sixel { max_bytes: usize },
    Auto,
}

// Native sixel is handled by tmux itself. Kitty needs explicit passthrough
// and a matching client because icat cannot probe through the multiplexer.
fn tmux_graphics(capabilities: &str) -> Option<Graphics> {
    let parts: Vec<_> = capabilities.trim().split('|').collect();
    match parts.as_slice() {
        ["kitty" | "xterm-kitty", _, _, "on" | "all", _, _, _] => {
            Some(Graphics::Kitty { passthrough: true })
        }
        // Without client pixel dimensions tmux draws a rectangle of '+' placeholders.
        [_, features, "1", _, width, height, limit]
            if features.split(',').any(|f| f == "sixel")
                && [width, height]
                    .iter()
                    .all(|n| n.parse::<u16>().is_ok_and(|v| v > 0)) =>
        {
            Some(Graphics::Sixel {
                max_bytes: limit.parse().ok()?,
            })
        }
        _ => None,
    }
}

fn detect(repo: &Repo, inline: bool) -> Result<Graphics> {
    let tmux = std::env::var_os("TMUX").is_some();
    if tmux {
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
        let capability = tmux_graphics(std::str::from_utf8(&output.stdout)?)
            .context("No graphics in this pane")?;
        if inline || matches!(capability, Graphics::Sixel { .. }) {
            return Ok(capability);
        }
    }
    // A background job must never read keys from the interactive terminal.
    if inline {
        if matches!(
            std::env::var("TERM").as_deref(),
            Ok("kitty" | "xterm-kitty")
        ) && projects::command(repo, "kitten").is_ok()
        {
            return Ok(Graphics::Kitty { passthrough: false });
        }
        return Ok(Graphics::Auto);
    }
    if let Ok(mut kitten) = projects::command(repo, "kitten")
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
        return Ok(Graphics::Kitty { passthrough: tmux });
    }
    ensure!(!tmux, "Kitty graphics unavailable");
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

struct Renderer {
    graphics: Graphics,
    frame: Vec<u8>,
    id: u32,
}

impl Renderer {
    fn new(repo: &Repo, image: &DynamicImage, inline: bool) -> Result<Self> {
        let graphics = detect(repo, inline)?;
        if !matches!(graphics, Graphics::Kitty { .. }) {
            projects::command(repo, "chafa")?;
        }
        let mut nonce = [0; 4];
        getrandom::fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Cannot allocate a unique placement"))?;
        Ok(Self {
            graphics,
            frame: png(image)?,
            id: u32::from_ne_bytes(nonce).max(1),
        })
    }

    fn draw(&self, repo: &Repo, out: &mut impl Write, area: Rect) -> Result<&'static str> {
        let Rect {
            x,
            y,
            width: cols,
            height: rows,
        } = area;
        if matches!(self.graphics, Graphics::Kitty { .. }) {
            let mut command = projects::command(repo, "kitten")?;
            command
                // Kitty 0.32 needs "auto" to use the native PNG decoder.
                .args([
                    "icat",
                    "--engine=auto",
                    "--transfer-mode=stream",
                    "--passthrough=detect",
                    "--stdin=yes",
                ])
                .arg(format!("--place={cols}x{rows}@{x}x{y}"))
                .arg(format!("--image-id={}", self.id));
            send(&mut command, &self.frame)?;
            return Ok("Kitty");
        }

        let (mode, data) = self.chafa(repo, cols, rows, true)?;
        out.write_all(&data)?;
        Ok(mode)
    }

    fn chafa(
        &self,
        repo: &Repo,
        cols: u16,
        rows: u16,
        probe: bool,
    ) -> Result<(&'static str, Vec<u8>)> {
        let (mut width, mut height) = (cols.min(160), rows.min(60));
        let data = loop {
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
                .arg(format!("--size={width}x{height}"))
                .stdout(Stdio::piped());
            let limit = if let Graphics::Sixel { max_bytes } = self.graphics {
                command.args(["--format=sixels", "--probe=off"]);
                max_bytes
            } else {
                if probe {
                    command.args(["--probe=0.25", "--probe-mode=ctty"]);
                } else {
                    command.arg("--probe=off");
                }
                usize::MAX
            };
            let data = send(command.arg("-"), &self.frame)?;
            if data.len() <= limit {
                break data;
            }
            // tmux silently drops a graphics sequence larger than input-buffer-size.
            width /= 2;
            height /= 2;
            ensure!(width > 0 && height > 0, "Sixel exceeds the tmux buffer");
        };
        // Chafa can succeed with plain character art. Use our own consistent
        // block renderer unless the result really is a graphics stream.
        let mode = if data.windows(2).any(|s| s == b"\x1bP") {
            "Sixel"
        } else if data.windows(3).any(|s| s == b"\x1b_G") {
            "Kitty"
        } else if data.windows(7).any(|s| s == b"\x1b]1337;") {
            "iTerm"
        } else {
            anyhow::bail!("No graphics response");
        };
        Ok((mode, data))
    }

    fn clear(&self, out: &mut impl Write) -> io::Result<()> {
        if let Graphics::Kitty { passthrough } = self.graphics {
            out.write_all(deletion(self.id, passthrough).as_bytes())?;
        }
        Ok(())
    }
}

/// Prepared off the UI thread. Only the foreground can write to the terminal.
pub struct Inline {
    area: Rect,
    content: Content,
}

enum Content {
    Kitty(Renderer),
    Stream(Vec<u8>),
}

impl Inline {
    pub fn prepare(repo: &Repo, image: &Picture, area: Rect) -> Result<Self> {
        let renderer = Renderer::new(repo, &image.frame, true)?;
        let content = match renderer.graphics {
            Graphics::Kitty { .. } => Content::Kitty(renderer),
            _ => Content::Stream(renderer.chafa(repo, area.width, area.height, false)?.1),
        };
        Ok(Self { area, content })
    }

    pub fn paint(&self, repo: &Repo) -> Result<()> {
        let area = self.area;
        let mut out = io::stdout();
        // Clear any block preview, including cells behind transparent pixels.
        write!(out, "\x1b7\x1b[0m")?;
        for y in area.y..area.bottom() {
            write!(out, "\x1b[{};{}H\x1b[{}X", y + 1, area.x + 1, area.width)?;
        }
        execute!(out, MoveTo(area.x, area.y))?;
        let result = match &self.content {
            Content::Kitty(renderer) => renderer.draw(repo, &mut out, area).map(|_| ()),
            Content::Stream(data) => out.write_all(data).map_err(Into::into),
        };
        write!(out, "\x1b8")?;
        out.flush()?;
        result
    }

    pub fn clear(&self) -> io::Result<()> {
        if let Content::Kitty(renderer) = &self.content {
            let mut out = io::stdout();
            renderer.clear(&mut out)?;
            out.flush()?;
        }
        Ok(())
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
    let mut renderer = Renderer::new(repo, image, false).ok();
    let mut pixels = false;
    loop {
        let (cols, rows) = size()?;
        ensure!(cols >= 8 && rows >= 5, "Terminal too small");
        execute!(out, Clear(ClearType::All), MoveTo(0, 0))?;
        let mut mode = "Pixels";
        if !pixels && let Some(r) = &renderer {
            match r.draw(repo, out, Rect::new(0, 0, cols - 1, rows - 3)) {
                Ok(label) => mode = label,
                Err(_) => {
                    r.clear(out)?;
                    execute!(out, Clear(ClearType::All), MoveTo(0, 0))?;
                    renderer = None;
                }
            }
        }
        if pixels || renderer.is_none() {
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
    fn tmux_requires_a_capable_client_and_server() {
        assert_eq!(
            tmux_graphics("xterm-256color|rgb,sixel,title|1|off|10|20|1048576\n"),
            Some(Graphics::Sixel { max_bytes: 1048576 })
        );
        for pane in [
            "xterm-256color|rgb,nosixel|1|on|10|20|1048576",
            "xterm-256color|sixel|0|on|10|20|1048576",
            "xterm-256color|sixel|1|off|0|0|1048576",
            "xterm-256color|sixel|1|off|10||1048576",
            "kitty|rgb|0|off|10|20|1048576",
            "",
        ] {
            assert_eq!(tmux_graphics(pane), None, "{pane}");
        }
        assert_eq!(
            tmux_graphics("xterm-kitty|rgb||on|||"),
            Some(Graphics::Kitty { passthrough: true })
        );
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
