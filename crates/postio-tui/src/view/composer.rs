use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use postio_ui::terminal::SafeText;

use crate::composer::{Composer, Field};
use crate::theme::{Role, Theme};
use crate::view::fit;
use crate::view::hit::{Hits, Target};

const LABEL: u16 = 9;

pub fn screen(
    frame: &mut Frame,
    area: Rect,
    app: &crate::app::App,
    theme: &Theme,
    now: jiff::ZonedDateTime,
    hits: &mut Hits,
) {
    use crate::view::bottom::cap;
    use unicode_width::UnicodeWidthStr;
    let Some(composer) = app.composer() else {
        return;
    };
    if area.width < 20 || area.height < 8 {
        return;
    }
    let dim = theme.style(Role::Dim);
    let text = theme.style(Role::Text);
    let inner = usize::from(area.width);
    let click = |hits: &mut Hits, x: u16, y: u16, width: usize, id: &'static str| {
        hits.add(
            Rect::new(x, y, u16::try_from(width).unwrap_or(0), 1),
            Target::ComposerAction(id),
        );
    };

    let detach = "Detach";
    frame.render_widget(
        Line::styled(detach, dim),
        Rect::new(area.x + 1, area.y, area.width - 1, 1),
    );
    click(hits, area.x + 1, area.y, detach.width(), "pop_out");
    let close = match app.hint(postio_core::CommandId::Back) {
        Some(key) => format!("{} ✕", cap(&key)),
        None => "✕".to_owned(),
    };
    let close_x = area.x + u16::try_from(inner.saturating_sub(close.width() + 1)).unwrap_or(0);
    frame.render_widget(
        Line::styled(close.clone(), text),
        Rect::new(
            close_x,
            area.y,
            u16::try_from(close.width()).unwrap_or(0),
            1,
        ),
    );
    click(hits, close_x, area.y, close.width(), "back");
    let title = postio_ui::compose::title(composer.kind());
    let at = area.x + u16::try_from(inner.saturating_sub(title.width()) / 2).unwrap_or(0);
    frame.render_widget(
        Line::styled(title, text.add_modifier(Modifier::BOLD)),
        Rect::new(at, area.y, u16::try_from(title.width()).unwrap_or(0), 1),
    );

    let words = composer.words();
    let summary = format!(
        "Markdown · {}",
        if words == 1 {
            "1 word".to_owned()
        } else {
            format!("{words} words")
        }
    );
    let subtitle = postio_ui::compose::subtitle(&summary, &app.saved_note().unwrap_or_default());
    let subtitle = fit(&subtitle, inner.saturating_sub(2));
    let at = area.x + u16::try_from(inner.saturating_sub(subtitle.width()) / 2).unwrap_or(0);
    frame.render_widget(
        Line::styled(subtitle.clone(), dim),
        Rect::new(
            at,
            area.y + 1,
            u16::try_from(subtitle.width()).unwrap_or(0),
            1,
        ),
    );

    let remind_key = app
        .keymap()
        .bindings(postio_core::CommandId::RemindIfNoReply)
        .iter()
        .find(|binding| binding.contains('+'))
        .map(|binding| cap(binding));
    let verbs: Vec<(String, Option<String>, &'static str)> = vec![
        (
            "Send".to_owned(),
            app.hint(postio_core::CommandId::Send),
            "send",
        ),
        (
            "Send later".to_owned(),
            app.hint(postio_core::CommandId::ScheduleSend),
            "schedule_send",
        ),
        (
            "Attach".to_owned(),
            app.hint(postio_core::CommandId::AttachFile),
            "attach_file",
        ),
        (
            postio_ui::compose::remind_words(composer.remind_at()),
            remind_key,
            "remind_if_no_reply",
        ),
    ];
    let mut x = area.x + 1;
    let end = area.x + area.width;
    for (index, (word, key, id)) in verbs.into_iter().enumerate() {
        let key = key.map(|key| cap(&key));
        let shown = match &key {
            Some(key) => format!("{word} {key}"),
            None => word.clone(),
        };
        let w = u16::try_from(shown.width()).unwrap_or(u16::MAX);
        if x + w > end {
            break;
        }
        let primary = |style: ratatui::style::Style| {
            if index == 0 {
                style.add_modifier(Modifier::BOLD)
            } else {
                style
            }
        };
        let mut spans = vec![Span::styled(word.clone(), primary(text))];
        if let Some(key) = key {
            spans.push(Span::styled(format!(" {key}"), primary(dim)));
        }
        frame.render_widget(Line::from(spans), Rect::new(x, area.y + 2, w, 1));
        click(hits, x, area.y + 2, shown.width(), id);
        x += w + 2;
    }
    frame.render_widget(
        Line::styled("─".repeat(inner), dim),
        Rect::new(area.x, area.y + 3, area.width, 1),
    );

    let writing = app.writing();
    let top = thread_rows(frame, area, area.y + 4, writing, theme, hits);
    let body = Rect::new(
        area.x,
        top,
        area.width,
        (area.y + area.height).saturating_sub(top),
    );
    draw(
        frame,
        body,
        composer,
        app.preview_shown(),
        app.focus() == crate::app::Focus::Composer
            && !writing.on_chooser
            && app.scheduling().is_none()
            && app.path_prompt().is_none(),
        writing.quoted,
        theme,
        hits,
    );
    if let Some(times) = app.scheduling() {
        draw_schedule(frame, body, "Send later", times, theme, now);
    }
    if let Some(typed) = app.path_prompt() {
        draw_path_prompt(frame, body, typed, theme);
    }
}

fn thread_rows(
    frame: &mut Frame,
    area: Rect,
    y: u16,
    writing: &crate::app::Writing,
    theme: &Theme,
    hits: &mut Hits,
) -> u16 {
    use crate::surface::Part;
    use crate::view::bottom::cap;
    use unicode_width::UnicodeWidthStr;
    let mut rows = Rect::new(area.x + 1, y, area.width.saturating_sub(2), 0);
    let end = area.y + area.height;
    let (dim, text) = (theme.style(Role::Dim), theme.style(Role::Text));
    let room = usize::from(rows.width);
    let mut put =
        |frame: &mut Frame, hits: &mut Hits, spans: Vec<(Span<'static>, Option<Target>)>| {
            let y = rows.y + rows.height;
            if y >= end {
                return;
            }
            let mut x = rows.x;
            for (span, target) in spans {
                let wide = u16::try_from(span.content.width())
                    .unwrap_or(u16::MAX)
                    .min((rows.x + rows.width).saturating_sub(x));
                let rect = Rect::new(x, y, wide, 1);
                frame.render_widget(Line::from(span), rect);
                if let Some(target) = target {
                    hits.add(rect, target);
                }
                x = x.saturating_add(wide + 2);
            }
            rows.height += 1;
        };
    let plain = |words: String, style| vec![(Span::styled(fit(&words, room), style), None)];
    if let Some(chooser) = &writing.chooser {
        let mark = if writing.on_chooser { "▌" } else { " " };
        put(
            frame,
            hits,
            plain(format!("{mark}{}", chooser.heading), dim),
        );
        for (index, card) in chooser.cards.iter().enumerate() {
            let chosen = card.form == chooser.selected;
            let key = card.key.as_deref().map(cap).unwrap_or_default();
            let said = format!(
                " {} {key} {} \u{b7} {}",
                if chosen { "●" } else { "○" },
                card.title,
                card.detail
            );
            let style = if chosen {
                theme.style(Role::Accent).add_modifier(Modifier::BOLD)
            } else {
                text
            };
            let target = Some(Target::Surface(Part::ForwardCard, index));
            put(
                frame,
                hits,
                vec![(Span::styled(fit(&said, room), style), target)],
            );
        }
    }
    if let Some(older) = &writing.older {
        put(
            frame,
            hits,
            plain(older.title.clone(), text.add_modifier(Modifier::BOLD)),
        );
        for line in crate::view::wrap::wrap(&Line::styled(older.detail.clone(), dim), room) {
            put(frame, hits, plain(line.to_string(), dim));
        }
        let actions = older
            .actions
            .iter()
            .zip(["show_newer", "reply_to_latest"])
            .map(|(action, id)| {
                let said = match &action.key {
                    Some(key) => format!("{} {}", action.label, cap(key)),
                    None => action.label.clone(),
                };
                (Span::styled(said, text), Some(Target::ComposerAction(id)))
            })
            .collect();
        put(frame, hits, actions);
    }
    // Everything in them came from a sender.
    for newer in &writing.newer {
        let who = newer.from.as_ref().map_or("Someone", |from| from.display());
        let when = newer
            .received_at
            .to_zoned_datetime(jiff::tz::TimeZone::system());
        let said = format!(
            "{who} \u{b7} {}  {}",
            postio_ui::times::day_time(when.datetime()),
            newer.preview.as_deref().unwrap_or_default()
        );
        put(
            frame,
            hits,
            plain(SafeText::new(&said).as_str().to_owned(), dim),
        );
    }
    if let Some(suggested) = &writing.suggestion {
        use postio_ui::compose::{DISMISS_SUGGESTION, USE_SUGGESTION};
        put(
            frame,
            hits,
            plain(suggested.title.clone(), text.add_modifier(Modifier::BOLD)),
        );
        let safe = |words: &str| SafeText::new(words).as_str().to_owned();
        let mut actions = Vec::new();
        if let [only] = suggested.choices.as_slice() {
            for paragraph in only {
                for line in crate::view::wrap::wrap(&Line::raw(safe(paragraph)), room) {
                    put(frame, hits, plain(line.to_string(), text));
                }
            }
            actions.push((
                Span::styled(format!("{USE_SUGGESTION} {}", cap("Tab")), text),
                Some(Target::ComposerAction("use_suggestion")),
            ));
        } else {
            for (at, choice) in suggested.choices.iter().enumerate() {
                let key = if at == 0 { cap("Tab") } else { String::new() };
                let said = format!(" › {} {key}", safe(&choice.join(" ")));
                let target = Some(Target::Surface(Part::SuggestionChoice, at));
                put(
                    frame,
                    hits,
                    vec![(Span::styled(fit(&said, room), text), target)],
                );
            }
        }
        actions.push((
            Span::styled(format!("{DISMISS_SUGGESTION} {}", cap("Escape")), dim),
            Some(Target::ComposerAction("dismiss_suggestion")),
        ));
        put(frame, hits, actions);
    }
    if writing.chooser.is_some() || writing.older.is_some() || writing.suggestion.is_some() {
        put(frame, hits, plain("─".repeat(room), dim));
    }
    (rows.y + rows.height).min(end)
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    composer: &Composer,
    preview: Option<postio_config::Preview>,
    focused: bool,
    quoted: bool,
    theme: &Theme,
    hits: &mut Hits,
) {
    let area = Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(2),
        area.height,
    );
    let mut fields = Vec::new();
    if composer.shows_identities() {
        fields.push((Field::From, "From"));
    }
    fields.push((Field::To, "To"));
    if composer.shows_extra_recipients() {
        fields.push((Field::Cc, "Cc"));
        fields.push((Field::Bcc, "Bcc"));
    }
    fields.push((Field::Subject, "Subject"));

    let value_width = area.width.saturating_sub(LABEL);
    let mut y = area.y;
    for (field, label) in fields {
        if y >= area.y + area.height {
            return;
        }
        let here = composer.field() == field;
        let label_style = if here {
            theme.style(Role::Accent).add_modifier(Modifier::BOLD)
        } else {
            theme.style(Role::Dim)
        };
        // The fields hold only what `Composer::new` sanitized and what was
        // typed; typing cannot produce a control character.
        let value = fit(composer.value(field), usize::from(value_width));
        let line = Line::from(vec![
            Span::styled(
                format!("{label:<width$}", width = usize::from(LABEL)),
                label_style,
            ),
            Span::styled(value, theme.style(Role::Text)),
        ]);
        frame.render_widget(line, Rect::new(area.x, y, area.width, 1));
        hits.add(
            Rect::new(area.x, y, area.width, 1),
            Target::ComposerField(field),
        );
        if focused && here {
            let column = u16::try_from(composer.cursor_in(field)).unwrap_or(u16::MAX);
            frame.set_cursor_position(Position::new(area.x + LABEL + column.min(value_width), y));
        }
        y += 1;
        if here {
            y = draw_suggestions(frame, area, y, composer, theme);
        }
        if field == Field::Subject
            && let Some((text, source)) = composer.subject_offer()
            && y < area.y + area.height
        {
            let offer = SafeText::new(text);
            let width = usize::from(value_width);
            let lines = [
                (fit(&format!("› {offer}"), width), Role::Text),
                (
                    fit(&postio_ui::compose::suggestion_keys(source), width),
                    Role::Dim,
                ),
            ];
            for (line, role) in lines {
                if y >= area.y + area.height {
                    break;
                }
                frame.render_widget(
                    Line::styled(line, theme.style(role)),
                    Rect::new(area.x + LABEL, y, value_width, 1),
                );
                y += 1;
            }
        }
    }
    if y < area.y + area.height {
        frame.render_widget(
            Line::styled("─".repeat(usize::from(area.width)), theme.style(Role::Dim)),
            Rect::new(area.x, y, area.width, 1),
        );
        y += 1;
    }
    let mut height = (area.y + area.height).saturating_sub(y);
    // A forwarded file's name is the sender's.
    let files = composer.attachments();
    let shown = files.len().min(ATTACHMENTS);
    let mut listed: Vec<Line> = files[..shown]
        .iter()
        .map(|file| {
            let name = SafeText::new(file.display_name());
            Line::from(vec![
                Span::styled("📎 ", theme.style(Role::Dim)),
                Span::styled(name.as_str().to_owned(), theme.style(Role::Text)),
                Span::styled(
                    format!("  {}", postio_ui::format::human_size(file.size)),
                    theme.style(Role::Dim),
                ),
            ])
        })
        .collect();
    if files.len() > shown {
        listed.push(Line::styled(
            format!("   and {} more", files.len() - shown),
            theme.style(Role::Dim),
        ));
    }
    let key = postio_ui::terminal::deliverable_binding(
        postio_core::Keymap::defaults(),
        postio_core::CommandId::AttachRemoteImage,
        false,
    )
    .unwrap_or_default();
    let remote = composer.remote_rows(&key);
    if !remote.is_empty() {
        listed.push(Line::styled(
            postio_ui::compose::NOT_ATTACHED_YET,
            theme.style(Role::Dim),
        ));
    }
    for (alt, words) in remote {
        let alt = SafeText::new(if alt.is_empty() { "image" } else { &alt });
        listed.push(Line::from(vec![
            Span::styled("\u{1f5bc} ", theme.style(Role::Dim)),
            Span::styled(alt.as_str().to_owned(), theme.style(Role::Text)),
            Span::styled(format!("  {words}"), theme.style(Role::Dim)),
            Span::styled(
                format!("  {} {key}", postio_ui::compose::DOWNLOAD_AND_ATTACH),
                theme.style(Role::Dim),
            ),
        ]));
    }
    if let Some(note) = composer.note() {
        let note = SafeText::new(note);
        listed.insert(
            0,
            Line::styled(
                fit(note.as_str(), usize::from(area.width)),
                theme.style(Role::Dim),
            ),
        );
    }
    let needed = u16::try_from(listed.len()).unwrap_or(u16::MAX);
    if needed > 0 && height > needed {
        height -= needed;
        for (offset, line) in listed.into_iter().enumerate() {
            let row = y + height + u16::try_from(offset).unwrap_or(u16::MAX);
            frame.render_widget(line, Rect::new(area.x, row, area.width, 1));
        }
    }
    // Folded unless the controller says otherwise: it is sent, not edited here, and whole it
    // would push what is being written off the screen.
    let lines = composer.quote_lines();
    if lines > 0 && height > 1 {
        let text = composer.quote();
        let shown: Vec<&str> = match quoted {
            true => text.lines().take(usize::from(height / 2)).collect(),
            false => Vec::new(),
        };
        height -= 1 + u16::try_from(shown.len()).unwrap_or(0);
        let summary = format!(
            "{} Quoted message, {lines} line{}",
            if quoted { "▾" } else { "▸" },
            if lines == 1 { "" } else { "s" }
        );
        let style = theme.style(Role::Quote);
        let words = std::iter::once(summary).chain(shown.iter().map(|line| (*line).to_owned()));
        for (offset, said) in words.enumerate() {
            let row = Rect::new(
                area.x,
                y + height + u16::try_from(offset).unwrap_or(0),
                area.width,
                1,
            );
            frame.render_widget(
                Line::styled(fit(&said, usize::from(area.width)), style),
                row,
            );
            hits.add(row, Target::ComposerAction("expand_quoted"));
        }
    }
    if height == 0 {
        return;
    }
    let body = Rect::new(area.x, y, area.width, height);
    hits.add(body, Target::ComposerBody);
    // Where the textarea will have scrolled to, for where a click lands.
    composer.body_top(height);
    match preview {
        None => frame.render_widget(composer.body(), body),
        Some(postio_config::Preview::Toggle) => draw_preview(frame, body, composer),
        Some(postio_config::Preview::Split) => {
            let half = body.width / 2;
            frame.render_widget(
                composer.body(),
                Rect::new(body.x, body.y, half, body.height),
            );
            for row in body.y..body.y + body.height {
                frame.render_widget(
                    Line::styled("│", theme.style(Role::Dim)),
                    Rect::new(body.x + half, row, 1, 1),
                );
            }
            let right = Rect::new(
                body.x + half + 2,
                body.y,
                body.width.saturating_sub(half + 2),
                body.height,
            );
            draw_preview(frame, right, composer);
        }
    }
}

fn draw_preview(frame: &mut Frame, area: Rect, composer: &Composer) {
    let lines = composer.preview().lines();
    for (offset, line) in lines.into_iter().take(usize::from(area.height)).enumerate() {
        let row = area.y + u16::try_from(offset).unwrap_or(u16::MAX);
        frame.render_widget(line, Rect::new(area.x, row, area.width, 1));
    }
}

const ATTACHMENTS: usize = 4;

const SUGGESTIONS: usize = 5;

fn draw_suggestions(
    frame: &mut Frame,
    area: Rect,
    mut y: u16,
    composer: &Composer,
    theme: &Theme,
) -> u16 {
    let width = usize::from(area.width.saturating_sub(LABEL));
    for (index, candidate) in composer.suggestions().iter().take(SUGGESTIONS).enumerate() {
        if y >= area.y + area.height {
            break;
        }
        let chosen = index == composer.suggestion();
        // A contact's name is whatever a sender's header said.
        let label = SafeText::new(&postio_ui::recipients::candidate_label(candidate));
        let (mark, role) = if chosen {
            ("› ", Role::Surface)
        } else {
            ("  ", Role::Dim)
        };
        frame.render_widget(
            Line::styled(fit(&format!("{mark}{label}"), width), theme.style(role)),
            Rect::new(area.x + LABEL, y, area.width.saturating_sub(LABEL), 1),
        );
        y += 1;
    }
    y
}

pub fn draw_schedule(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    times: &[(&'static str, jiff::ZonedDateTime)],
    theme: &Theme,
    now: jiff::ZonedDateTime,
) {
    let area = Rect::new(
        area.x + 2,
        area.y,
        area.width.saturating_sub(2),
        area.height,
    );
    let wanted = u16::try_from(times.len() + 1).unwrap_or(u16::MAX);
    if area.height < wanted {
        return;
    }
    let top = area.y + area.height - wanted;
    let width = usize::from(area.width);
    let mut lines = vec![Line::styled(
        fit(&format!("{title} — a number picks, Esc goes back"), width),
        theme.style(Role::Accent).add_modifier(Modifier::BOLD),
    )];
    for (index, (label, when)) in times.iter().enumerate() {
        let at = if when.date() == now.date() {
            postio_ui::times::time(when.time())
        } else {
            postio_ui::times::weekday_time(when.datetime())
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{} ", index + 1), theme.style(Role::Accent)),
            Span::styled(format!("{label:<18}"), theme.style(Role::Text)),
            Span::styled(at, theme.style(Role::Dim)),
        ]));
    }
    for (offset, line) in lines.into_iter().enumerate() {
        let y = top + u16::try_from(offset).unwrap_or(u16::MAX);
        let row = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(ratatui::widgets::Clear, row);
        frame.render_widget(line, row);
    }
}

pub fn draw_path_prompt(frame: &mut Frame, area: Rect, typed: &str, theme: &Theme) {
    let area = Rect::new(
        area.x + 2,
        area.y,
        area.width.saturating_sub(2),
        area.height,
    );
    if area.height == 0 {
        return;
    }
    let row = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
    // What was typed or pasted here is the person's own, but a paste can
    // carry anything.
    let typed = SafeText::new(typed);
    let label = "Attach: ";
    let line = Line::from(vec![
        Span::styled(
            label,
            theme.style(Role::Accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            fit(
                typed.as_str(),
                usize::from(area.width).saturating_sub(label.len()),
            ),
            theme.style(Role::Text),
        ),
    ]);
    frame.render_widget(ratatui::widgets::Clear, row);
    frame.render_widget(line, row);
    let column = unicode_width::UnicodeWidthStr::width(typed.as_str()) + label.len();
    frame.set_cursor_position(Position::new(
        row.x
            + u16::try_from(column)
                .unwrap_or(u16::MAX)
                .min(row.width.saturating_sub(1)),
        row.y,
    ));
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyModifiers};
    use postio_model::{AccountId, DraftKind, EmailAddress, MessageId};
    use postio_ui::focus_list::FocusRow;

    use crate::app::{App, Effect, Front, Input, Pointer, update};
    use crate::test_support::{
        app, conversation, ctrl, hits_of, key, local, places, press, screen, seed_places,
        show_focus, type_text, unread,
    };

    fn inbox(size: (u16, u16)) -> App {
        let mut app = app(size);
        seed_places(&mut app, places());
        show_focus(
            &mut app,
            vec![FocusRow::conversation(unread(conversation(
                1,
                "Lena Park",
                "Harbor API draft v3",
                "",
                local(23, 11, 22),
            )))],
        );
        app
    }

    fn composing(size: (u16, u16), kind: DraftKind) -> App {
        let mut app = inbox(size);
        let mut draft = postio_model::Draft::new(AccountId::new(1));
        draft.kind = kind;
        draft.to = vec![EmailAddress::new(Some("Lena Park"), "lena@example.com")];
        draft.subject = "Re: Harbor API draft v3".into();
        app.compose(draft);
        app
    }

    fn lines_of(drawn: &str) -> Vec<&str> {
        drawn.lines().collect()
    }

    #[test]
    fn the_composer_is_the_frame_with_detach_the_title_and_close_then_the_subtitle_then_the_verbs()
    {
        let app = composing((120, 36), DraftKind::Reply);
        let drawn = screen(120, 36, &app);
        let lines = lines_of(&drawn);
        let top: Vec<char> = lines[1].chars().collect();
        assert_eq!((top[14], top[105]), ('╭', '╮'), "{drawn}");
        assert!(lines[2].contains("Detach"), "{drawn}");
        assert!(lines[2].contains("Reply"), "{drawn}");
        assert!(lines[2].contains("Esc ✕"), "{drawn}");
        assert!(lines[3].contains("Markdown · 0 words"), "{drawn}");
        let verbs = lines[4];
        for wanted in ["Send ", "Send later", "Attach", "Remind"] {
            assert!(verbs.contains(wanted), "{wanted}:\n{drawn}");
        }
        assert!(
            verbs.find("Send ").unwrap() < verbs.find("Send later").unwrap(),
            "{drawn}"
        );
        let tee: Vec<char> = lines[5].chars().collect();
        assert_eq!((tee[14], tee[105]), ('├', '┤'), "{drawn}");
        assert!(
            lines[6].contains("To") && lines[6].contains("lena@example.com"),
            "{drawn}"
        );
        assert!(drawn.contains("Re: Harbor API draft v3"), "{drawn}");
        let titles = [
            (DraftKind::New, "New message"),
            (DraftKind::ReplyAll, "Reply to all"),
            (DraftKind::Forward, "Forward"),
        ];
        for (kind, title) in titles {
            let drawn = screen(120, 36, &composing((120, 36), kind));
            assert!(lines_of(&drawn)[2].contains(title), "{title}:\n{drawn}");
        }
    }

    #[test]
    fn the_subtitle_counts_the_words_and_says_when_the_draft_was_saved() {
        let mut app = composing((120, 36), DraftKind::Reply);
        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        update(&mut app, key(KeyCode::Tab, KeyModifiers::NONE));
        type_text(&mut app, "two words");
        let drawn = screen(120, 36, &app);
        assert!(
            lines_of(&drawn)[3].contains("Markdown · 2 words"),
            "{drawn}"
        );
        assert!(!lines_of(&drawn)[3].contains("saved"), "{drawn}");
        update(
            &mut app,
            Input::DraftSaved {
                generation: 1,
                composition: None,
                saved: Ok(postio_model::DraftId::new(4)),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(
            lines_of(&drawn)[3].contains("Markdown · 2 words · Draft saved locally "),
            "{drawn}"
        );
    }

    #[test]
    fn the_list_behind_the_composer_is_dimmed() {
        use ratatui::style::Modifier;
        let app = composing((120, 36), DraftKind::New);
        let buffer = crate::test_support::buffer(120, 36, &app);
        assert!(buffer[(2, 4)].modifier.contains(Modifier::DIM));
    }

    #[test]
    fn detach_gives_the_composer_the_whole_screen_between_the_bars_and_detach_or_escape_brings_it_back()
     {
        let mut app = composing((120, 36), DraftKind::Reply);
        let hit = hits_of(120, 36, &app);
        let drawn = screen(120, 36, &app);
        let (y, line) = lines_of(&drawn)
            .into_iter()
            .enumerate()
            .find(|(_, line)| line.contains("Detach"))
            .unwrap();
        let x = u16::try_from(line[..line.find("Detach").unwrap()].chars().count()).unwrap();
        let target = hit.at(x, u16::try_from(y).unwrap()).expect("a click");
        update(
            &mut app,
            Input::Pointer(Pointer::Click {
                hit: target,
                ctrl: false,
                shift: false,
            }),
        );
        assert!(app.composer_detached());
        let drawn = screen(120, 36, &app);
        let lines = lines_of(&drawn);
        assert!(!drawn.contains('╭'), "no frame:\n{drawn}");
        assert!(lines[0].contains("Compose"), "the top bar stays:\n{drawn}");
        assert!(
            lines[1].contains("Detach") && lines[1].contains("Reply"),
            "{drawn}"
        );
        assert!(!lines[1].contains("Inbox"), "the strip gave way:\n{drawn}");
        update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.composer_detached());
        assert_eq!(app.front(), Front::Composer);
        assert!(screen(120, 36, &app).contains('╭'));
    }

    #[test]
    fn remind_asks_when_and_the_chosen_day_is_on_the_verb_and_goes_with_the_send() {
        let mut app = composing((120, 36), DraftKind::Reply);
        let remind = app
            .keymap()
            .bindings(postio_core::CommandId::RemindIfNoReply)
            .iter()
            .find(|binding| binding.contains('+'))
            .expect("a chord for it")
            .clone();
        assert_eq!(remind, "ctrl+h", "{remind}");
        update(&mut app, ctrl('h'));
        let drawn = screen(120, 36, &app);
        assert!(
            drawn.contains("Or type a date"),
            "the one remind picker, as the row's `h` opens:\n{drawn}"
        );
        for (index, (name, _)) in postio_ui::schedule::remind_presets(jiff::ZonedDateTime::now())
            .iter()
            .enumerate()
        {
            assert!(drawn.contains(&format!("{} {name}", index + 1)), "{drawn}");
        }
        update(&mut app, press('2'));
        let at = app.composer().unwrap().remind_at().expect("chosen");
        let drawn = screen(120, 36, &app);
        let said = postio_ui::compose::remind_words(Some(at));
        assert!(lines_of(&drawn)[4].contains(&said), "{said}:\n{drawn}");
        let effects = update(&mut app, key(KeyCode::Char('s'), KeyModifiers::ALT));
        let sent = effects.iter().find_map(|effect| match effect {
            Effect::QueueSend { draft, .. } => Some(draft.remind_at),
            _ => None,
        });
        assert_eq!(sent, Some(Some(at)), "{effects:?}");
    }

    #[test]
    fn each_verb_in_the_header_is_a_click_for_its_command() {
        let mut app = composing((120, 36), DraftKind::Reply);
        let drawn = screen(120, 36, &app);
        let (y, line) = lines_of(&drawn)
            .into_iter()
            .enumerate()
            .find(|(_, line)| line.contains("Attach"))
            .unwrap();
        let x = u16::try_from(line[..line.find("Attach").unwrap()].chars().count()).unwrap();
        let hit = hits_of(120, 36, &app)
            .at(x, u16::try_from(y).unwrap())
            .expect("a target");
        update(
            &mut app,
            Input::Pointer(Pointer::Click {
                hit,
                ctrl: false,
                shift: false,
            }),
        );
        assert!(app.path_prompt().is_some(), "Attach asks for a path");
        update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
        let (y, line) = lines_of(&screen(120, 36, &app))
            .into_iter()
            .map(str::to_owned)
            .enumerate()
            .find(|(_, line)| line.contains("Esc ✕"))
            .unwrap();
        let x = u16::try_from(
            line.find("Esc ✕")
                .map(|at| line[..at].chars().count())
                .unwrap(),
        )
        .unwrap();
        let hit = hits_of(120, 36, &app)
            .at(x, u16::try_from(y).unwrap())
            .expect("a target");
        update(
            &mut app,
            Input::Pointer(Pointer::Click {
                hit,
                ctrl: false,
                shift: false,
            }),
        );
        assert!(app.composer().is_none());
        assert_eq!(app.front(), Front::List);
    }

    #[test]
    fn replying_from_the_open_message_writes_in_the_frame_and_escape_goes_back_to_the_list() {
        let mut app = inbox((120, 36));
        update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        update(
            &mut app,
            Input::Body {
                message: MessageId::new(1),
                answer: Ok(postio_client::protocol::Body::Ready {
                    body: postio_model::MessageBody {
                        text: Some("Hello".into()),
                        html: None,
                    },
                    encoding_problems: false,
                }),
            },
        );
        for (key_char, kind) in [
            ('r', postio_body::replying::ReplyKind::Reply),
            ('a', postio_body::replying::ReplyKind::ReplyAll),
            ('f', postio_body::replying::ReplyKind::Forward),
        ] {
            let effects = update(&mut app, press(key_char));
            assert!(
                effects.contains(&Effect::ReplySource {
                    kind,
                    message: MessageId::new(1)
                }),
                "{effects:?}"
            );
        }
        let found = crate::composer::tests::a_message_and_its_account();
        app.compose(postio_body::replying::reply_draft(
            postio_body::replying::ReplyKind::Reply,
            &found.0,
            &found.1,
        ));
        assert_eq!(app.front(), Front::Composer);
        update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(
            app.front(),
            Front::List,
            "the composer replaced the message"
        );
    }
}
