use postio_ui::terminal::SafeText;
use postio_ui::today::TodayScreen;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use crate::surface::Part;
use crate::theme::{Role, Theme};
use crate::view::fit;
use crate::view::hit::{Hits, Target};

pub fn strip(frame: &mut Frame, area: Rect, theme: &Theme) {
    frame.render_widget(
        Line::from(vec![Span::styled(
            " Today",
            theme.style(Role::Text).add_modifier(Modifier::BOLD),
        )]),
        area,
    );
}

pub fn body(frame: &mut Frame, area: Rect, screen: &TodayScreen, theme: &Theme, hits: &mut Hits) {
    let width = usize::from(area.width);
    let mut lines: Vec<(Line<'static>, bool, Option<usize>)> = Vec::new();
    if !screen.header.date_line.is_empty() {
        let mut head = format!(" {}", screen.header.date_line);
        if !screen.header.summary.is_empty() {
            head.push_str("  \u{b7}  ");
            head.push_str(&screen.header.summary);
        }
        lines.push((
            Line::styled(
                fit(SafeText::new(&head).as_str(), width),
                theme.style(Role::Text).add_modifier(Modifier::BOLD),
            ),
            false,
            None,
        ));
    }
    if !screen.header.glance.is_empty() {
        let chips: Vec<&str> = screen
            .header
            .glance
            .iter()
            .map(|chip| chip.label.as_str())
            .collect();
        let glance = format!(" {}", chips.join("  \u{b7}  "));
        lines.push((
            Line::styled(
                fit(SafeText::new(&glance).as_str(), width),
                theme.style(Role::Dim),
            ),
            false,
            None,
        ));
    }
    let mut place = 0;
    for part in &screen.parts {
        let heading = if part.subtitle.is_empty() {
            format!(" {}", part.kind.title())
        } else {
            format!(" {}  ({})", part.kind.title(), part.subtitle)
        };
        lines.push((
            Line::styled(
                fit(SafeText::new(&heading).as_str(), width),
                theme.style(Role::Text).add_modifier(Modifier::BOLD),
            ),
            false,
            None,
        ));
        if !part.note.is_empty() {
            lines.push((
                Line::styled(format!("   {}", part.note), theme.style(Role::Dim)),
                false,
                None,
            ));
        }
        if part.rows.is_empty() && screen.loaded {
            lines.push((
                Line::styled(format!("   {}", part.empty), theme.style(Role::Dim)),
                false,
                None,
            ));
        }
        for row in &part.rows {
            let detail = row.detail_line();
            let mut text = format!("   {}", row.title);
            if let Some(progress) = row.progress.filter(|&stage| stage >= 1) {
                let filled = usize::from(progress.min(4));
                let empty = 4 - filled;
                text.push_str(&format!(
                    "  [{}{}]",
                    "\u{25cf}".repeat(filled),
                    "\u{25cb}".repeat(empty)
                ));
            }
            if !detail.is_empty() {
                text.push_str("  ");
                text.push_str(&detail);
            }
            if !row.meta.is_empty() && !detail.contains(&row.meta) && !row.title.contains(&row.meta)
            {
                text.push_str(" \u{b7} ");
                text.push_str(&row.meta);
            }
            if let Some(why) = &row.why {
                text.push_str(" \u{b7} ");
                text.push_str(why);
            }
            let text = fit(SafeText::new(&text).as_str(), width);
            let role = if row.cursor {
                Role::Selection
            } else {
                Role::Text
            };
            lines.push((
                Line::styled(text, theme.style(role)),
                row.cursor,
                Some(place),
            ));
            place += 1;
        }
    }
    let keys: Vec<String> = screen
        .footer
        .iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect();
    if area.height > 1 {
        let footer = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
        frame.render_widget(
            Line::styled(
                format!(" {}", fit(&keys.join(" \u{b7} "), width.saturating_sub(1))),
                theme.style(Role::Dim),
            ),
            footer,
        );
    }
    let area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let height = usize::from(area.height);
    let ringed = lines.iter().position(|(_, ringed, _)| *ringed).unwrap_or(0);
    let top = ringed.saturating_sub(height.saturating_sub(1) / 2);
    for (offset, (line, _, row)) in lines.into_iter().skip(top).take(height).enumerate() {
        let y = area.y + u16::try_from(offset).unwrap_or(0);
        let at = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(line, at);
        if let Some(row) = row {
            hits.add(at, Target::Surface(Part::TodayRow, row));
        }
    }
}
