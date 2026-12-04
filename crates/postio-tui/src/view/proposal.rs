use postio_core::CommandId;
use postio_ui::terminal::SafeText;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::App;
use crate::surface::Part;
use crate::theme::{Role, Theme};
use crate::view::bottom::cap;
use crate::view::boxed::{self, Button};
use crate::view::hit::{Hits, Target};

fn styled(text: &str, role: Role, theme: &Theme) -> Line<'static> {
    Line::styled(SafeText::new(text).as_str().to_owned(), theme.style(role))
}

pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, hits: &mut Hits) {
    let Some(view) = app.proposal() else {
        return;
    };
    let mut lines = vec![styled(view.subtitle, Role::Dim, theme), Line::default()];
    if let Some((line, why)) = &view.empty {
        lines.push(styled(line, Role::Text, theme));
        lines.push(styled(why, Role::Dim, theme));
    } else {
        lines.push(styled(&view.count, Role::Text, theme));
        for line in view.moved.iter().chain(&view.range) {
            lines.push(styled(line, Role::Dim, theme));
        }
        for warning in &view.warnings {
            lines.push(styled(&format!("! {warning}"), Role::Text, theme));
        }
        if !view.senders.is_empty() {
            lines.push(Line::default());
            lines.push(styled("Senders", Role::Dim, theme));
            for sender in &view.senders {
                lines.push(Line::from(vec![
                    Span::styled(
                        SafeText::new(&sender.address).as_str().to_owned(),
                        theme.style(Role::Text),
                    ),
                    Span::styled(format!("  {}", sender.count), theme.style(Role::Dim)),
                ]));
            }
        }
        if !view.samples.is_empty() {
            lines.push(Line::default());
            lines.push(styled("Among them", Role::Dim, theme));
            for sample in &view.samples {
                lines.push(Line::from(vec![
                    Span::styled(
                        SafeText::new(&sample.from).as_str().to_owned(),
                        theme.style(Role::Text),
                    ),
                    Span::styled(
                        format!("  {}", SafeText::new(&sample.subject).as_str()),
                        theme.style(Role::Text),
                    ),
                    Span::styled(format!("  {}", sample.when), theme.style(Role::Dim)),
                ]));
            }
        }
    }
    let width = 76.min(area.width);
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(5);
    let title = SafeText::new(&view.title);
    let inside = boxed::draw(frame, area, width, height, title.as_str(), theme, hits);
    for (offset, line) in lines.into_iter().enumerate() {
        let y = inside.y + 1 + u16::try_from(offset).unwrap_or(0);
        if y >= inside.y + inside.height.saturating_sub(1) {
            break;
        }
        frame.render_widget(
            line,
            Rect::new(inside.x + 1, y, inside.width.saturating_sub(2), 1),
        );
    }
    let buttons: Vec<Button> = view
        .buttons
        .iter()
        .enumerate()
        .map(|(at, button)| Button {
            words: button.label.clone(),
            key: app
                .hint(button.command)
                .map(|key| cap(&key))
                .unwrap_or_default(),
            target: Target::Surface(Part::ProposalButton, at),
            primary: button.command == CommandId::AcceptProposal,
        })
        .collect();
    boxed::buttons(
        frame,
        inside,
        inside.y + inside.height.saturating_sub(1),
        &buttons,
        theme,
        hits,
    );
}
