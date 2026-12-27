use super::*;
use settings::Setting;

pub(super) fn hint(m: &Menu, width: u16, env_icons: bool) -> &'static str {
    match (m.kind, m.current()) {
        (Kind::Themes(_), _) => " ↑↓ preview  Tab scope  Enter  Esc",
        (Kind::Settings(_), Some(Action::Setting(Setting::Icons))) if env_icons => {
            " FORKROCK_ICONS overrides icons"
        }
        (Kind::Settings(Scope::Repository), _) if width >= 51 => {
            " Tab scope   * override   Del reset   Esc back"
        }
        (Kind::Settings(Scope::Repository), _) => " Tab scope  * override  Del reset",
        (Kind::Settings(_), _) => " Tab scope   Enter change   Esc",
        (Kind::Bindings(_), _) => " Tab scope   Enter select   Esc",
        (Kind::Privacy, _) => " Enter select   Esc cancel",
        _ => " ↑↓ select   Enter run   Esc back",
    }
}

pub(super) fn render_item(frame: &mut Frame, area: Rect, p: &Palette, m: &Menu, n: usize) {
    let active = n == m.selected;
    let bg = if active { p.select } else { p.panel };
    let fg = if active { bold(p.accent) } else { style(p.fg) };
    let detail = style(if active { p.fg } else { p.muted });
    let label = m.label(n);
    let (mut name, mut value) = label.split_once('\t').unwrap_or((label, ""));
    let width = usize::from(area.width) - 4;
    let mut spans = vec![Span::styled(if active { " › " } else { "   " }, fg)];
    let mut remaining = width;
    match &m.items[m.visible[n]].1 {
        Action::Setting(Setting::Apply(theme)) => {
            let swatch = Palette::new(*theme);
            for color in [swatch.bg, swatch.accent, swatch.good, swatch.bad] {
                spans.push(Span::styled(" ", style(color).bg(color)));
            }
            spans.push(Span::raw(" "));
            remaining -= 5;
        }
        _ if matches!(m.kind, Kind::Settings(_)) => {
            if let Some((group, item)) = name.split_once(" · ") {
                name = item;
                if width >= 52 {
                    let repeated = n > m.scroll.top
                        && m.label(n - 1)
                            .split_once(" · ")
                            .is_some_and(|(previous, _)| previous == group);
                    let heading = if repeated { "" } else { group };
                    spans.push(Span::styled(format!("{heading:<13}"), detail));
                    remaining -= 13;
                } else if group == "Diff" && item == "Default view" {
                    name = "Diff view";
                }
            }
        }
        _ => {}
    }
    if name.width() + value.width() + 2 > remaining {
        if m.kind == Kind::Palette {
            value = value.split_once(" · ").map_or("", |(_, key)| key);
        } else if matches!(m.kind, Kind::Themes(_)) {
            value = if value.starts_with('✓') { "✓" } else { "" };
        }
    }
    let value = clipped(value, remaining.saturating_sub(10));
    let name = clipped(name, remaining.saturating_sub(value.width() + 1));
    let gap = remaining.saturating_sub(name.width() + value.width());
    spans.push(Span::styled(name, fg));
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::styled(value, detail));
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(style(p.fg).bg(bg)),
        area,
    );
}
