//! Project selection before a Workspace is available.
use super::*;
use ratatui::{
    layout::Rect,
    style::Style,
    widgets::{Block, Borders, Paragraph},
};
use theme::Palette;

impl App {
    pub(super) fn browse_projects(&mut self, screen: &mut Screen, add_only: bool) -> Result<()> {
        let start = self.ws.repo.root.parent().unwrap_or(&self.ws.repo.root);
        let selected = navigator::browse(screen, start, add_only, &Palette::new(self.theme()));
        if let Ok(None) = selected {
            return Ok(());
        }
        self.menu = None;
        self.interrupt_gesture();
        if let Some(repo) = selected? {
            if add_only {
                projects::remember(&repo)?;
                self.notice = format!("Added {}", plain_text(&repo.root.to_string_lossy()));
            } else {
                self.open_project(repo, vec!["open".into()])?;
            }
        }
        Ok(())
    }
}

pub(super) fn choose(screen: &mut Screen) -> Result<Option<Repo>> {
    let cwd = std::env::current_dir()?;
    let p = Palette::new(theme::Theme::default());
    let saved = projects::choices()?;
    let mut field = Editor {
        mode: Mode::Command,
        text: String::new(),
        cursor: 0,
        select_all: false,
        choice: 0,
        choice_scroll: ListScroll::default(),
    };
    let mut creating = false;
    let mut confirm = false;
    let mut index = 0usize;
    let mut message = String::new();
    loop {
        let term = field.text.to_lowercase();
        let mut choices = vec![(None, "Open local repository…"), (None, "New project…")];
        if creating {
            choices = vec![(
                None,
                if confirm {
                    "Y  Create repository"
                } else {
                    "Enter  Review path"
                },
            )];
        } else {
            choices.extend(
                saved
                    .iter()
                    .filter(|(_, name)| name.to_lowercase().contains(&term))
                    .map(|(id, name)| (Some(*id), name.as_str())),
            );
            if !term.is_empty() && choices.len() > 2 {
                choices.drain(..2);
            }
        }
        index = index.min(choices.len() - 1);
        let mut list = Rect::default();
        let mut actions = Areas::default();
        let mut first = 0;
        screen.terminal.draw(|f| {
            let a = f.area();
            let bg = Style::default().bg(p.bg).fg(p.fg);
            f.render_widget(Block::default().style(bg), a);
            if a.width < 36 || a.height < 9 {
                f.render_widget(Paragraph::new("Enlarge terminal · Esc exit"), a);
                return;
            }
            let w = a.width.saturating_sub(2).min(100);
            let h = a.height.saturating_sub(2).min(22);
            let panel = Rect::new((a.width - w) / 2, (a.height - h) / 2, w, h);
            let inner = Block::default()
                .borders(Borders::ALL)
                .title(" ForkRock · Repositories ")
                .border_style(bg.fg(p.accent))
                .style(bg.bg(p.panel));
            let bounds = inner.inner(panel);
            f.render_widget(inner, panel);
            let line = |n| Rect::new(bounds.x, bounds.y + n, bounds.width, 1);
            let prompt = if creating { "New path" } else { "Search" };
            let (left, right) = field.text.split_at(field.cursor);
            let input = format!(" {prompt}  {left}▏{right}");
            let overflow = unicode_width::UnicodeWidthStr::width(input.as_str())
                .saturating_sub(bounds.width as usize);
            let offset = overflow.min(unicode_width::UnicodeWidthStr::width(left)) as u16;
            f.render_widget(
                Paragraph::new(input)
                    .scroll((0, offset))
                    .style(bg.fg(p.accent)),
                line(0),
            );
            first = index
                .saturating_sub(usize::from(bounds.height - 3) / 2)
                .min(choices.len().saturating_sub(usize::from(bounds.height - 3)));
            let count = (choices.len() - first).min(usize::from(bounds.height - 3));
            list = Rect::new(bounds.x, bounds.y + 2, bounds.width, count as u16);
            for (i, (_, name)) in choices.iter().enumerate().skip(first).take(count) {
                let (mark, style) = if i == index {
                    ("›", bg.bg(p.select).fg(p.accent))
                } else {
                    (" ", bg.bg(p.panel))
                };
                f.render_widget(
                    Paragraph::new(format!(" {mark} {name}")).style(style),
                    line(2 + (i - first) as u16),
                );
            }
            let hint = if message.is_empty() {
                let keys = if creating {
                    " Use an absolute path   Esc back"
                } else {
                    " ↑↓ Select   Enter open   Esc exit"
                };
                actions.shortcuts(line(bounds.height - 1), keys);
                keys
            } else {
                message.as_str()
            };
            f.render_widget(
                Paragraph::new(hint).style(bg.fg(if message.is_empty() { p.muted } else { p.bad })),
                line(bounds.height - 1),
            );
        })?;
        let event = loop {
            if let Some(ev) = screen.next_event(Duration::from_secs(2))?
                && !matches!(ev, Event::Mouse(m) if m.kind==MouseEventKind::Moved)
            {
                break ev;
            }
        };
        message.clear();
        let event = match event {
            Event::Mouse(m) if m.kind == MouseEventKind::Down(MouseButton::Left) => actions
                .shortcuts
                .iter()
                .find_map(|(rect, key)| match key {
                    draw::shortcuts::Shortcut::Key(code)
                        if rect.contains(Position::new(m.column, m.row)) =>
                    {
                        Some(Event::Key(KeyEvent::new(*code, KeyModifiers::NONE)))
                    }
                    _ => None,
                })
                .unwrap_or(Event::Mouse(m)),
            other => other,
        };
        let mut submit = false;
        match event {
            Event::Key(k) if k.kind != KeyEventKind::Release => match keyboard::control_key(k) {
                KeyCode::Esc if creating => {
                    creating = false;
                    confirm = false;
                    field.text.clear();
                    field.cursor = 0;
                    index = 0;
                }
                KeyCode::Esc => return Ok(None),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(None);
                }
                KeyCode::Char('Y') if confirm && confirmation_press(k) => submit = true,
                KeyCode::Enter if !confirm && confirmation_press(k) => submit = true,
                KeyCode::Up => index = index.saturating_sub(1),
                KeyCode::Down => index += 1,
                _ if !confirm => {
                    field.edit(
                        keyboard::control_key(k),
                        k.modifiers.contains(KeyModifiers::CONTROL),
                    );
                    index = 0;
                }
                _ => {}
            },
            Event::Paste(text) if !confirm => {
                field.insert(&plain_text(&text));
                index = 0;
            }
            Event::Mouse(m) => match m.kind {
                MouseEventKind::Down(MouseButton::Left)
                    if list.contains(Position::new(m.column, m.row)) =>
                {
                    index = first + usize::from(m.row - list.y);
                    submit = true;
                }
                MouseEventKind::ScrollUp => index = index.saturating_sub(1),
                MouseEventKind::ScrollDown => index += 1,
                _ => {}
            },
            _ => {}
        }
        if !submit || list.is_empty() {
            continue;
        }
        let result = if creating {
            let path = std::path::Path::new(&field.text);
            if !confirm {
                if path.is_absolute() && !path.exists() {
                    confirm = true
                } else {
                    message = "Choose an unused absolute directory path".into()
                }
                continue;
            }
            confirm = false;
            projects::init(path)
                .and_then(|_| Repo::discover(path))
                .map(Some)
        } else if let Some(id) = choices[index].0 {
            projects::resolve(&id.to_string()).map(Some)
        } else if index == 0 {
            navigator::browse(screen, &cwd, false, &p)
        } else {
            creating = true;
            index = 0;
            field.text = cwd.join("").to_string_lossy().into_owned();
            field.cursor = field.text.len();
            continue;
        };
        match result {
            Ok(Some(repo)) => return Ok(Some(repo)),
            Ok(None) => {}
            Err(e) => message = plain_text(&format!("{e:#}")),
        }
    }
}
