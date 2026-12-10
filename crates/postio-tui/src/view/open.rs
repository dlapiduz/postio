//! The open message: three header rows, a hairline, and one column that scrolls as a whole.
//! [`document`] lays the column out and records what each row is for, so the mouse does what the
//! keys do. Everything from mail reaches here as `SafeText` or as lines `reader` made safe.
use postio_core::CommandId;
use postio_ui::focus_dialog;
use postio_ui::terminal::SafeText;
use postio_ui::thread_bar::Chip;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, Thread};
use crate::conversation::At;
use crate::reader::{Block, LineTarget};
use crate::row::Row;
use crate::surface::Part;
use crate::theme::{Role, Theme};
use crate::view::bottom::cap;
use crate::view::fit;
use crate::view::hit::{Hits, Target};
use crate::view::wrap::wrap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub start: u16,
    pub width: u16,
    pub target: Target,
}

#[derive(Debug, Clone)]
pub struct DocLine {
    pub line: Line<'static>,
    pub at: At,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, Default)]
pub struct Document {
    pub lines: Vec<DocLine>,
}

struct Rows<'a> {
    width: usize,
    theme: &'a Theme,
    lines: Vec<DocLine>,
}

impl Rows<'_> {
    fn push(&mut self, line: Line<'static>, at: At, segments: Vec<Segment>) {
        self.lines.push(DocLine { line, at, segments });
    }

    fn plain(&mut self, line: Line<'static>) {
        self.push(line, At::Nothing, Vec::new());
    }

    fn blank(&mut self) {
        self.plain(Line::default());
    }

    fn hairline(&mut self) {
        self.plain(Line::styled(
            "─".repeat(self.width),
            self.theme.style(Role::Dim),
        ));
    }

    fn click(
        spans: &mut Vec<Span<'static>>,
        segments: &mut Vec<Segment>,
        words: String,
        style: Style,
        target: Target,
    ) {
        segments.push(Segment {
            start: u16::try_from(width_of(spans)).unwrap_or(0),
            width: u16::try_from(words.width()).unwrap_or(0),
            target,
        });
        spans.push(Span::styled(words, style));
    }
}

fn width_of(spans: &[Span]) -> usize {
    spans.iter().map(|span| span.content.width()).sum()
}

fn names_line(names: &[SafeText]) -> String {
    use postio_ui::reader::header::RECIPIENTS_SHOWN;
    let shown: Vec<&str> = names
        .iter()
        .take(RECIPIENTS_SHOWN)
        .map(SafeText::as_str)
        .collect();
    let mut said = shown.join(", ");
    if names.len() > RECIPIENTS_SHOWN {
        let hidden = names.len() - RECIPIENTS_SHOWN;
        said.push_str(&format!(
            " and {hidden} {}",
            if hidden == 1 { "other" } else { "others" }
        ));
    }
    said
}

/// The marker's sentence in the body's own words, as the character ranges to mark on each line:
/// whitespace is not matched, so a sentence the sender wrapped is still found.
pub(super) fn locate(lines: &[Line<'static>], excerpt: &str) -> Vec<(usize, usize, usize)> {
    let wanted: Vec<&str> = excerpt.split_whitespace().collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut words: Vec<(usize, usize, usize, String)> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let text = line.to_string();
        let mut start = None;
        let mut word = String::new();
        let mut at = 0;
        for c in text.chars() {
            if c.is_whitespace() {
                if let Some(from) = start.take() {
                    words.push((index, from, at, std::mem::take(&mut word)));
                }
            } else {
                if start.is_none() {
                    start = Some(at);
                }
                word.push(c);
            }
            at += 1;
        }
        if let Some(from) = start {
            words.push((index, from, at, word));
        }
    }
    let Some(first) = words
        .windows(wanted.len())
        .position(|run| run.iter().zip(&wanted).all(|(word, want)| word.3 == *want))
    else {
        return Vec::new();
    };
    let run = &words[first..first + wanted.len()];
    let mut ranges: Vec<(usize, usize, usize)> = Vec::new();
    for (line, from, to, _) in run {
        match ranges.last_mut() {
            Some((last, _, end)) if last == line => *end = *to,
            _ => ranges.push((*line, *from, *to)),
        }
    }
    ranges
}

pub(super) fn restyle(line: &Line<'static>, from: usize, to: usize, style: Style) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut at = 0;
    for span in &line.spans {
        let mut before = String::new();
        let mut inside = String::new();
        let mut after = String::new();
        for c in span.content.chars() {
            let target = if at < from {
                &mut before
            } else if at < to {
                &mut inside
            } else {
                &mut after
            };
            target.push(c);
            at += 1;
        }
        for (text, marked) in [(before, false), (inside, true), (after, false)] {
            if !text.is_empty() {
                spans.push(Span::styled(
                    text,
                    if marked {
                        span.style.patch(style)
                    } else {
                        span.style
                    },
                ));
            }
        }
    }
    Line::from(spans).style(line.style)
}

fn card(
    rows: &mut Rows,
    row: &Row,
    now: jiff::ZonedDateTime,
    hint: &dyn Fn(CommandId) -> Option<String>,
    capture: bool,
) {
    let Some(marker) = &row.marker else {
        return;
    };
    let theme = rows.theme;
    let line =
        postio_ui::focus_row::marker_line(marker, now.timestamp(), &jiff::tz::TimeZone::system())
            .capturing(capture);
    let accent = theme.style(super::list::marker_role(&line));
    let surface = theme.style(Role::Surface);
    let width = rows.width;

    let mut left: Vec<Span<'static>> = vec![Span::styled(
        line.chip.to_owned(),
        accent.add_modifier(Modifier::BOLD),
    )];
    if let Some(date) = &line.date {
        left.push(Span::styled(format!("  {date}"), accent));
    }
    if let Some(quote) = &line.quote {
        left.push(Span::styled(
            format!("  “{}”", SafeText::new(quote).as_str()),
            accent.add_modifier(Modifier::ITALIC),
        ));
    }
    let mut answers: Vec<(String, Option<&'static str>)> = Vec::new();
    match line.status {
        Some(status) => answers.push((status.to_owned(), None)),
        None => {
            for (command, word) in &line.actions {
                if let Some(key) = hint(*command) {
                    answers.push((format!("{word} {}", cap(&key)), Some(command.as_str())));
                }
            }
        }
    }
    if let Some(key) = hint(CommandId::DismissMarker) {
        answers.push((
            format!("Dismiss {}", cap(&key)),
            Some(CommandId::DismissMarker.as_str()),
        ));
    }
    let answers_width: usize = answers.iter().map(|(text, _)| text.width()).sum::<usize>()
        + 2 * answers.len().saturating_sub(1);

    let pad = |spans: &mut Vec<Span<'static>>, to: usize| {
        let used = width_of(spans);
        if used < to {
            spans.push(Span::raw(" ".repeat(to - used)));
        }
    };
    let left_width = width_of(&left);
    let make = |mut spans: Vec<Span<'static>>, answers: &[(String, Option<&'static str>)]| {
        let mut segments = Vec::new();
        let total: usize = answers.iter().map(|(text, _)| text.width()).sum::<usize>()
            + 2 * answers.len().saturating_sub(1);
        pad(&mut spans, width.saturating_sub(total));
        for (index, (text, command)) in answers.iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw("  "));
            }
            match command {
                Some(command) => Rows::click(
                    &mut spans,
                    &mut segments,
                    text.clone(),
                    theme.style(Role::Dim),
                    Target::Command(command),
                ),
                None => spans.push(Span::styled(text.clone(), theme.style(Role::Dim))),
            }
        }
        pad(&mut spans, width);
        (Line::from(spans).style(surface), segments)
    };
    if left_width + 2 + answers_width <= width {
        let (card, segments) = make(left, &answers);
        rows.push(card, At::Nothing, segments);
    } else {
        let mut first = left;
        if left_width > width {
            let words: String = first.iter().map(|span| span.content.as_ref()).collect();
            first = vec![Span::styled(fit(&words, width), accent)];
        }
        pad(&mut first, width);
        rows.push(Line::from(first).style(surface), At::Nothing, Vec::new());
        let (second, segments) = make(Vec::new(), &answers);
        rows.push(second, At::Nothing, segments);
    }
}

fn thread_rows(rows: &mut Rows, thread: &Thread) {
    let theme = rows.theme;
    let (dim, text) = (theme.style(Role::Dim), theme.style(Role::Text));
    if let Some(bar) = thread.bar.as_ref().filter(|bar| !bar.chips.is_empty()) {
        let mut spans = vec![Span::styled(
            format!("{} {}", bar.title, bar.count_line),
            dim,
        )];
        let mut segments = Vec::new();
        for chip in &bar.chips {
            let (words, style, index) = match chip {
                Chip::Message {
                    label,
                    current: true,
                    ..
                } => (
                    format!("[{label}]"),
                    theme.style(Role::Accent).add_modifier(Modifier::BOLD),
                    None,
                ),
                Chip::Message {
                    index,
                    initials,
                    unread,
                    matched,
                    ..
                } => {
                    let style = if *unread {
                        text.add_modifier(Modifier::BOLD)
                    } else {
                        dim
                    };
                    let style = if *matched {
                        style.add_modifier(Modifier::UNDERLINED)
                    } else {
                        style
                    };
                    (initials.clone(), style, Some(*index as usize))
                }
                Chip::More { count, .. } => (format!("+{count}"), dim, None),
            };
            if width_of(&spans) + 2 + words.width() > rows.width {
                break;
            }
            spans.push(Span::raw("  "));
            match index {
                Some(index) => Rows::click(
                    &mut spans,
                    &mut segments,
                    words,
                    style,
                    Target::Surface(Part::ThreadChip, index),
                ),
                None => spans.push(Span::styled(words, style)),
            }
        }
        rows.push(Line::from(spans), At::Nothing, segments);
    }
    if !thread.kicker.is_empty() {
        let mut spans = Vec::new();
        let mut segments = Vec::new();
        for (at, part) in thread.kicker.split(" \u{b7} ").enumerate() {
            if at > 0 {
                spans.push(Span::styled(" \u{b7} ", dim));
            }
            let step = if part.ends_with(" newer") {
                Some(CommandId::NextInConversation)
            } else if part.ends_with(" older") {
                Some(CommandId::PrevInConversation)
            } else {
                None
            };
            match step {
                Some(command) => Rows::click(
                    &mut spans,
                    &mut segments,
                    part.to_owned(),
                    dim,
                    Target::Command(command.as_str()),
                ),
                None => spans.push(Span::styled(part.to_owned(), dim)),
            }
        }
        rows.push(Line::from(spans), At::Nothing, segments);
    }
    for banner in [&thread.older, &thread.new_reply].into_iter().flatten() {
        let latest = (
            banner.action.as_str(),
            banner.key.as_deref(),
            CommandId::LatestInConversation,
        );
        banner_rows(rows, &banner.text, &[latest]);
    }
    if let Some(found) = &thread.matches {
        let actions = [
            (
                found.next.as_str(),
                found.next_key.as_deref(),
                CommandId::FindNext,
            ),
            (
                found.back.as_str(),
                found.back_key.as_deref(),
                CommandId::Back,
            ),
        ];
        banner_rows(rows, &found.text, &actions);
    }
    if let Some(summary) = &thread.summary {
        summary_rows(rows, summary);
    }
}

fn summary_rows(rows: &mut Rows, summary: &postio_focus::ThreadSummaryView) {
    use postio_focus::ThreadSummaryBody as Body;
    let theme = rows.theme;
    let (text, dim, accent) = (
        theme.style(Role::Text),
        theme.style(Role::Dim),
        theme.style(Role::Accent),
    );
    let say = |rows: &mut Rows, words: String, style| {
        for line in wrap(&Line::styled(words, style), rows.width) {
            rows.plain(line);
        }
    };
    match &summary.body {
        Body::Waiting(words) | Body::Notice(words) => say(rows, words.clone(), dim),
        Body::Sections { sections, focused } => {
            for section in sections {
                say(rows, section.heading.to_owned(), accent);
                for line in &section.lines {
                    let style = if Some(line.index) == *focused {
                        theme.style(Role::Selection)
                    } else {
                        text
                    };
                    say(rows, format!("{} [{}]", line.text, line.number), style);
                }
            }
        }
        Body::Passage { title, quote } => {
            say(rows, title.clone(), accent);
            say(rows, quote.clone(), theme.style(Role::Quote));
        }
    }
    if let Some(footer) = &summary.footer {
        say(rows, footer.clone(), dim);
    }
    let keys: Vec<String> = summary
        .keys
        .iter()
        .map(|(words, key)| format!("{words} {}", cap(key)))
        .collect();
    if !keys.is_empty() {
        say(rows, keys.join("  "), dim);
    }
}

fn banner_rows(rows: &mut Rows, text: &str, actions: &[(&str, Option<&str>, CommandId)]) {
    let theme = rows.theme;
    for line in wrap(
        &Line::styled(text.to_owned(), theme.style(Role::Accent)),
        rows.width,
    ) {
        rows.plain(line);
    }
    let mut spans = Vec::new();
    let mut segments = Vec::new();
    for (words, key, command) in actions {
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
        }
        let said = match key {
            Some(key) => format!("{words} {}", cap(key)),
            None => (*words).to_owned(),
        };
        Rows::click(
            &mut spans,
            &mut segments,
            said,
            theme.style(Role::Text),
            Target::Command(command.as_str()),
        );
    }
    rows.push(Line::from(spans), At::Nothing, segments);
}

pub fn document(app: &App, theme: &Theme, width: u16, now: jiff::ZonedDateTime) -> Document {
    let Some(member) = app.reading().map(|reading| &reading.shown) else {
        return Document::default();
    };
    let row = app.row_of_open();
    let hint = |command| app.hint(command);
    let mut rows = Rows {
        width: usize::from(width),
        theme,
        lines: Vec::new(),
    };
    let dim = theme.style(Role::Dim);
    let text = theme.style(Role::Text);

    thread_rows(&mut rows, app.thread());

    let subject = match row {
        Some(row) if !row.subject.as_str().trim().is_empty() => row.subject.as_str(),
        _ => "(no subject)",
    };
    for line in wrap(
        &Line::styled(subject.to_owned(), text.add_modifier(Modifier::BOLD)),
        usize::from(width),
    )
    .into_iter()
    .take(3)
    {
        rows.plain(line);
    }

    let mut spans: Vec<Span<'static>> = Vec::new();
    for pill in row.iter().flat_map(|row| &row.labels) {
        spans.push(Span::styled("●", theme.label(pill.colour)));
        spans.push(Span::styled(format!("{}  ", pill.name.as_str()), dim));
    }
    let mut segments = Vec::new();
    let add = match hint(CommandId::AddLabel) {
        Some(key) => format!("+ Label {}", cap(&key)),
        None => "+ Label".to_owned(),
    };
    Rows::click(
        &mut spans,
        &mut segments,
        add,
        dim,
        Target::Command(CommandId::AddLabel.as_str()),
    );
    rows.push(Line::from(spans), At::Nothing, segments);
    rows.hairline();

    let label = |name: &str| Span::styled(format!("{name:<6}"), dim);
    let date = postio_ui::focus_row::message_date(member.when, now.clone());
    let from = match &member.address {
        Some(address) if address != member.from.as_str() && !member.from.as_str().is_empty() => {
            format!(
                "{} <{}>",
                member.from.as_str(),
                SafeText::new(address).as_str()
            )
        }
        Some(address) => SafeText::new(address).as_str().to_owned(),
        None => member.from.as_str().to_owned(),
    };
    let mark = member
        .mark
        .map(|mark| format!("  {}", mark.label()))
        .unwrap_or_default();
    let room = usize::from(width).saturating_sub(6 + date.width() + mark.width() + 2);
    let from = fit(&from, room);
    let gap = usize::from(width).saturating_sub(6 + from.width() + mark.width() + date.width());
    rows.plain(Line::from(vec![
        label("From"),
        Span::styled(from, text),
        Span::styled(mark, dim),
        Span::raw(" ".repeat(gap)),
        Span::styled(date, dim),
    ]));
    for (name, people) in [("To", &member.to), ("Cc", &member.cc)] {
        if people.is_empty() {
            continue;
        }
        rows.plain(Line::from(vec![
            label(name),
            Span::styled(
                fit(&names_line(people), usize::from(width).saturating_sub(6)),
                text,
            ),
        ]));
    }
    if let Some(answered) = &app.thread().reply_to {
        let said = fit(answered, usize::from(width).saturating_sub(9));
        rows.plain(Line::from(vec![
            Span::styled("Reply to ", dim),
            Span::styled(said, text),
        ]));
    }
    // Only when the host doubts the sender.
    if let Some(warning) = &member.warning {
        let style = theme.style(Role::Warning);
        let said = Line::styled(warning.as_str().to_owned(), style);
        for (at, wrapped) in wrap(&said, usize::from(width).saturating_sub(6))
            .into_iter()
            .enumerate()
        {
            let mut spans = vec![if at == 0 {
                label("Note")
            } else {
                Span::raw("      ")
            }];
            spans.extend(wrapped.spans);
            rows.plain(Line::from(spans));
        }
    }
    if let Some(asked) = &member.asked {
        let style = theme.style(Role::Warning);
        let said = Line::styled(postio_ui::reader::watched::said(asked.as_str()), style);
        for (at, wrapped) in wrap(&said, usize::from(width).saturating_sub(6))
            .into_iter()
            .enumerate()
        {
            let mut spans = vec![if at == 0 {
                label("Asks")
            } else {
                Span::raw("      ")
            }];
            spans.extend(wrapped.spans);
            rows.plain(Line::from(spans));
        }
    }
    rows.hairline();

    let carded = row.is_some_and(|row| app.marker_shown(row, member));
    if let (true, Some(row)) = (carded, row) {
        card(&mut rows, row, now, &hint, app.captures());
    }
    rows.blank();

    let notice = |text: String| Line::styled(text, dim);
    if member.images_allowed {
        rows.plain(notice(
            "Remote images allowed — a terminal draws none".to_owned(),
        ));
    } else if member.held_back.remote_images + member.held_back.trackers > 0 {
        rows.plain(notice(format!(
            "{} · alt+i to show",
            member.held_back.summary()
        )));
    }
    let at_of = |target: LineTarget, links: &[SafeText]| match target {
        LineTarget::Text => At::Nothing,
        LineTarget::Fold(block) => At::Fold(block),
        LineTarget::Link(link) => At::Link(links[link].as_str().to_owned()),
    };
    let mut closing_fold: Option<(Line<'static>, At)> = None;
    match &member.body {
        Some(body) => {
            let mut lines = body.lines();
            let mut targets = body.targets();
            if matches!(body.blocks.last(), Some(Block::Fold { folded: true, .. }))
                && let (Some(line), Some(target)) = (lines.pop(), targets.pop())
            {
                closing_fold = Some((line, at_of(target, &body.links)));
            }
            if carded
                && let Some(excerpt) = row
                    .and_then(|row| row.marker.as_ref())
                    .and_then(|marker| marker.excerpt.as_deref())
            {
                let mark = surface_underline(theme);
                for (index, from, to) in locate(&lines, excerpt) {
                    lines[index] = restyle(&lines[index], from, to, mark);
                }
            }
            for (line, target) in lines.iter().zip(targets) {
                let at = at_of(target, &body.links);
                for wrapped in wrap(line, usize::from(width)) {
                    rows.push(wrapped, at.clone(), Vec::new());
                }
            }
        }
        None => rows.plain(Line::raw("…")),
    }

    let parts = member.attachments();
    if !parts.is_empty() {
        rows.blank();
        let mut spans: Vec<Span<'static>> = Vec::new();
        let mut used = 0;
        for part in parts {
            let name = SafeText::new(part.filename.as_deref().unwrap_or(&part.mime_type));
            let chip = format!(
                "⎘ {} {}",
                name.as_str(),
                postio_ui::format::human_size(part.size)
            );
            let chip = fit(&chip, usize::from(width));
            let w = chip.width();
            if used > 0 && used + 3 + w > usize::from(width) {
                rows.plain(Line::from(std::mem::take(&mut spans)));
                used = 0;
            }
            if used > 0 {
                spans.push(Span::raw("   "));
                used += 3;
            }
            spans.push(Span::styled(chip, text));
            used += w;
        }
        rows.plain(Line::from(spans));
    }
    if let Some((line, at)) = closing_fold {
        rows.push(line, at, Vec::new());
    }
    if let Some((_, earlier)) = app
        .open_earlier()
        .filter(|(message, _)| *message == member.id)
    {
        rows.blank();
        rows.plain(Line::styled(earlier.heading, theme.style(Role::Dim)));
        for row in &earlier.rows {
            let count = row
                .count
                .as_deref()
                .map_or_else(String::new, |count| format!(" ({count})"));
            let line = format!(
                "{}{count} \u{b7} {} \u{b7} {}",
                row.subject, row.from, row.when
            );
            rows.push(
                Line::styled(fit(SafeText::new(&line).as_str(), usize::from(width)), text),
                At::Earlier(row.message),
                Vec::new(),
            );
        }
    }
    if let Some(find) = app.find() {
        let text: Vec<String> = rows.lines.iter().map(|row| row.line.to_string()).collect();
        let found = postio_ui::find::matches(&text, find.query());
        let on = find
            .current()
            .map(|at| at.min(found.len().saturating_sub(1)));
        for (index, at) in found.iter().enumerate() {
            let style = find_style(theme, on == Some(index));
            let row = &mut rows.lines[at.line];
            row.line = restyle(&row.line, at.from, at.to, style);
        }
    }
    Document { lines: rows.lines }
}

pub(super) fn find_style(theme: &Theme, current: bool) -> Style {
    let style = theme.style(Role::Accent).add_modifier(Modifier::REVERSED);
    if current {
        style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        style
    }
}

pub(super) fn surface_underline(theme: &Theme) -> Style {
    theme
        .style(Role::Surface)
        .patch(theme.style(Role::Accent))
        .add_modifier(Modifier::UNDERLINED)
}

fn verb(app: &App, theme: &Theme, command: CommandId, label: &str) -> (Vec<Span<'static>>, usize) {
    let mut spans = vec![Span::styled(label.to_owned(), theme.style(Role::Text))];
    if let Some(key) = app.hint(command) {
        spans.push(Span::styled(
            format!(" {}", cap(&key)),
            theme.style(Role::Dim),
        ));
    }
    let width = width_of(&spans);
    (spans, width)
}

fn action_verbs(app: &App, folded: bool) -> Vec<focus_dialog::Verb> {
    let state = app.row_of_open().and_then(|row| row.send_state);
    match focus_dialog::send_verbs(state) {
        Some(allowed) => focus_dialog::SEND_TOOLBAR
            .iter()
            .filter(|item| allowed.contains(&item.command))
            .copied()
            .collect(),
        None => focus_dialog::open_toolbar(false)
            .iter()
            .filter(|item| {
                if folded {
                    !focus_dialog::FOLDED.contains(&item.command)
                } else {
                    item.command != CommandId::MoreActions
                }
            })
            .copied()
            .collect(),
    }
}

pub fn folded(app: &App, width: u16, inside: u16) -> bool {
    if app
        .row_of_open()
        .is_some_and(|row| focus_dialog::send_verbs(row.send_state).is_some())
    {
        return false;
    }
    if crate::layout::folds_into_more(width) {
        return true;
    }
    let theme = crate::theme::Theme::plain();
    let all: Vec<focus_dialog::Verb> = focus_dialog::open_toolbar(false)
        .iter()
        .filter(|item| item.command != CommandId::MoreActions)
        .copied()
        .collect();
    let used: usize = all
        .iter()
        .map(|item| verb(app, &theme, item.command, item.label).1)
        .sum::<usize>()
        + 2 * all.len().saturating_sub(1);
    used + 2 > usize::from(inside)
}

pub fn over_list(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    now: jiff::ZonedDateTime,
    hits: &mut Hits,
) {
    let Some((outer, inside)) = framed(frame, area, theme, hits) else {
        return;
    };
    draw(frame, inside, outer.width, app, theme, now, hits);
    if let Some(menu) = app.menu() {
        draw_menu(frame, inside, menu, theme, hits);
    }
}

pub fn framed(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    hits: &mut Hits,
) -> Option<(Rect, Rect)> {
    use ratatui::widgets::{Block, BorderType, Borders, Clear};
    let outer = crate::layout::open_frame(area);
    if outer.width < 12 || outer.height < 8 {
        return None;
    }
    let behind = Rect::new(
        area.x,
        area.y + 1,
        area.width,
        area.height.saturating_sub(2),
    );
    frame
        .buffer_mut()
        .set_style(behind, Style::default().add_modifier(Modifier::DIM));
    hits.add(behind, Target::Overlay);
    frame.render_widget(Clear, outer);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.style(Role::Dim));
    let inside = block.inner(outer);
    frame.render_widget(block, outer);
    hits.add(outer, Target::Overlay);
    let tee = outer.y + 4;
    let buffer = frame.buffer_mut();
    buffer[(outer.x, tee)].set_symbol("├");
    buffer[(outer.x + outer.width - 1, tee)].set_symbol("┤");
    Some((outer, inside))
}

pub(super) fn draw_menu(
    frame: &mut Frame,
    area: Rect,
    menu: &crate::app::Menu,
    theme: &Theme,
    hits: &mut Hits,
) {
    use ratatui::widgets::{Block, BorderType, Borders, Clear};
    let words = menu
        .items
        .iter()
        .map(|item| item.words.width() + 2 + item.detail.width())
        .max()
        .unwrap_or(10)
        .max(menu.title.width() + 4);
    let width = u16::try_from((words + 6).min(usize::from(area.width).saturating_sub(4)))
        .unwrap_or(area.width)
        .max(20);
    let height = u16::try_from(menu.items.len() + 2)
        .unwrap_or(area.height)
        .min(area.height.saturating_sub(2));
    let rect = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 3,
        width.min(area.width),
        height,
    );
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(format!(" {} ", menu.title))
        .border_style(theme.style(Role::Dim));
    let inside = block.inner(rect);
    frame.render_widget(block, rect);
    hits.add(rect, Target::Overlay);
    let room = usize::from(inside.width).saturating_sub(2);
    for (index, item) in menu
        .items
        .iter()
        .take(usize::from(inside.height))
        .enumerate()
    {
        let y = inside.y + u16::try_from(index).unwrap_or(0);
        let here = index == menu.at;
        let detail = fit(&item.detail, room / 2);
        let words = fit(&item.words, room.saturating_sub(detail.width() + 2));
        let gap = room.saturating_sub(words.width() + detail.width());
        let line = Line::from(vec![
            Span::styled(if here { "▌" } else { " " }, theme.style(Role::Focus)),
            Span::styled(
                words,
                if here {
                    theme.style(Role::Text).add_modifier(Modifier::BOLD)
                } else {
                    theme.style(Role::Text)
                },
            ),
            Span::raw(" ".repeat(gap)),
            Span::styled(detail, theme.style(Role::Dim)),
        ]);
        let row = Rect::new(inside.x, y, inside.width, 1);
        frame.render_widget(line, row);
        hits.add(row, Target::MenuRow(index));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    frame: &mut Frame,
    area: Rect,
    outer: u16,
    app: &App,
    theme: &Theme,
    now: jiff::ZonedDateTime,
    hits: &mut Hits,
) {
    if area.width < 10 || area.height < 5 {
        return;
    }
    if app.reading().is_none() {
        return;
    }
    let row = app.row_of_open();
    let dim = theme.style(Role::Dim);
    let text = theme.style(Role::Text);
    let accent = theme.style(Role::Accent);
    let inner = usize::from(area.width);
    let at = |y: u16| Rect::new(area.x, area.y + y, area.width, 1);

    let mut left: Vec<Span<'static>> = Vec::new();
    let mut targets: Vec<(usize, usize, &'static str)> = Vec::new();
    for (arrow, command) in [("↑", CommandId::PrevMessage), ("↓", CommandId::NextMessage)] {
        if !left.is_empty() {
            left.push(Span::raw("  "));
        }
        let start = 1 + width_of(&left);
        left.push(Span::styled(format!("{arrow} "), dim));
        if let Some(key) = app.hint(command) {
            left.push(Span::styled(cap(&key), accent));
        }
        targets.push((start, 1 + width_of(&left), command.as_str()));
    }
    let mut right: Vec<Span<'static>> = Vec::new();
    if let Some(key) = app.hint(CommandId::Back) {
        right.push(Span::styled(format!("{} ", cap(&key)), dim));
    }
    right.push(Span::styled("✕", text));
    let right_width = width_of(&right);
    let title = if let Some(raw) = app.raw() {
        postio_ui::source::Tab::ALL
            .iter()
            .zip(["1", "2", "3"])
            .map(|(tab, key)| {
                if *tab == raw.tab {
                    format!("[{}] {key}", tab.title())
                } else {
                    format!("{} {key}", tab.title())
                }
            })
            .fold("Source".to_owned(), |title, tab| format!("{title} · {tab}"))
    } else {
        match row {
            Some(row) if !row.subject.as_str().trim().is_empty() => row.subject.as_str().to_owned(),
            _ => "(no subject)".to_owned(),
        }
    };
    let left_width = width_of(&left);
    let room = inner.saturating_sub(2 * (left_width.max(right_width) + 3));
    let title = fit(&title, room.max(8));
    let centred = inner.saturating_sub(title.width()) / 2;
    frame.render_widget(
        Line::from(left.clone()),
        Rect::new(
            area.x + 1,
            area.y,
            u16::try_from(left_width).unwrap_or(0),
            1,
        ),
    );
    frame.render_widget(
        Line::styled(title, text.add_modifier(Modifier::BOLD)),
        Rect::new(
            area.x + u16::try_from(centred).unwrap_or(0),
            area.y,
            area.width - u16::try_from(centred).unwrap_or(0),
            1,
        ),
    );
    let rx = area.x
        + area
            .width
            .saturating_sub(u16::try_from(right_width + 1).unwrap_or(0));
    frame.render_widget(
        Line::from(right),
        Rect::new(rx, area.y, u16::try_from(right_width).unwrap_or(0), 1),
    );
    for (from, to, command) in targets {
        hits.add(
            Rect::new(
                area.x + u16::try_from(from).unwrap_or(0),
                area.y,
                u16::try_from(to - from).unwrap_or(0),
                1,
            ),
            Target::Command(command),
        );
    }
    hits.add(
        Rect::new(rx, area.y, u16::try_from(right_width).unwrap_or(0), 1),
        Target::Command(CommandId::Back.as_str()),
    );

    let position = app.position_line();
    let position = fit(&position, inner.saturating_sub(2));
    let at_x = inner.saturating_sub(position.width()) / 2;
    frame.render_widget(
        Line::styled(position, dim),
        Rect::new(
            area.x + u16::try_from(at_x).unwrap_or(0),
            area.y + 1,
            area.width - u16::try_from(at_x).unwrap_or(0),
            1,
        ),
    );

    if app.raw().is_none() {
        let fold = folded(app, outer, area.width);
        let mut x = area.x + 1;
        let end = area.x + area.width;
        for item in action_verbs(app, fold) {
            let (spans, w) = verb(app, theme, item.command, item.label);
            let w16 = u16::try_from(w).unwrap_or(u16::MAX);
            if x + w16 > end {
                break;
            }
            frame.render_widget(Line::from(spans), Rect::new(x, area.y + 2, w16, 1));
            hits.add(
                Rect::new(x, area.y + 2, w16, 1),
                Target::Command(item.command.as_str()),
            );
            x += w16 + 2;
        }
    }

    frame.render_widget(Line::styled("─".repeat(inner), dim), at(3));
    let find_height = app.find_rows().min(area.height.saturating_sub(5));
    let body = Rect::new(
        area.x,
        area.y + 4,
        area.width,
        area.height - 4 - find_height,
    );
    if find_height > 0 {
        let field = Rect::new(area.x, area.y + area.height - 1, area.width, 1);
        draw_find(frame, field, app, theme, hits);
    }
    if let Some(raw) = app.raw() {
        draw_raw(frame, body, raw, app, theme, hits);
        return;
    }
    let column = crate::layout::column_width(outer).min(area.width);
    let x = area.x + (area.width - column) / 2;
    let doc = document(app, theme, column, now);
    let top = app.reader_top().min(doc.lines.len().saturating_sub(1));
    for (offset, line) in doc
        .lines
        .iter()
        .skip(top)
        .take(usize::from(body.height))
        .enumerate()
    {
        let y = body.y + u16::try_from(offset).unwrap_or(0);
        let rect = Rect::new(x, y, column, 1);
        frame.render_widget(line.line.clone(), rect);
        hits.add(rect, Target::Reader(Some(top + offset)));
        for segment in &line.segments {
            hits.add(
                Rect::new(x + segment.start, y, segment.width, 1),
                segment.target,
            );
        }
    }
}

fn draw_find(frame: &mut Frame, row: Rect, app: &App, theme: &Theme, hits: &mut Hits) {
    let Some(find) = app.find() else {
        return;
    };
    let dim = theme.style(Role::Dim);
    let text = theme.style(Role::Text);
    let accent = theme.style(Role::Accent);
    let total = app.find_total();
    let says = find.says(total);
    let mut hints: Vec<(String, &'static str)> = Vec::new();
    for (command, word) in [
        (CommandId::FindNext, "next"),
        (CommandId::FindPrevious, "previous"),
        (CommandId::Back, "close"),
    ] {
        if let Some(key) = app.hint(command) {
            hints.push((format!("{} {word}", cap(&key)), command.as_str()));
        }
    }
    let inner = usize::from(row.width);
    let mut keep = hints.len();
    let used = |keep: usize| {
        hints[..keep]
            .iter()
            .map(|(h, _)| h.width() + 2)
            .sum::<usize>()
    };
    while keep > 0 && used(keep) + says.width() + 12 > inner {
        keep -= 1;
    }
    let mut right: Vec<Span<'static>> = Vec::new();
    let mut targets: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut at = 0;
    if !says.is_empty() {
        right.push(Span::styled(says.clone(), text));
        at += says.width();
    }
    for (hint, command) in &hints[..keep] {
        right.push(Span::raw("  "));
        at += 2;
        right.push(Span::styled(hint.clone(), dim));
        targets.push((at, at + hint.width(), command));
        at += hint.width();
    }
    let right_width = at;
    let query = find.query();
    let typed = fit(query, inner.saturating_sub(right_width + 5).max(1));
    let mut left = vec![Span::styled(" ⌕ ", accent)];
    if query.is_empty() {
        left.push(Span::styled("Find in message", dim));
    } else {
        left.push(Span::styled(typed.clone(), text));
    }
    frame.render_widget(Line::from(left), Rect::new(row.x, row.y, row.width, 1));
    let before: String = query.chars().take(find.caret()).collect();
    frame.set_cursor_position(ratatui::layout::Position::new(
        (row.x + 3 + u16::try_from(before.width()).unwrap_or(0)).min(row.x + row.width - 1),
        row.y,
    ));
    let rx = row.x
        + row
            .width
            .saturating_sub(u16::try_from(right_width + 1).unwrap_or(0));
    frame.render_widget(
        Line::from(right),
        Rect::new(rx, row.y, u16::try_from(right_width).unwrap_or(0), 1),
    );
    for (from, to, command) in targets {
        hits.add(
            Rect::new(
                rx + u16::try_from(from).unwrap_or(0),
                row.y,
                u16::try_from(to - from).unwrap_or(0),
                1,
            ),
            Target::Command(command),
        );
    }
}

fn draw_raw(
    frame: &mut Frame,
    area: Rect,
    raw: &crate::app::Raw,
    app: &App,
    theme: &Theme,
    hits: &mut Hits,
) {
    let top = app.reader_top();
    let width = usize::from(area.width).saturating_sub(2).max(1);
    let Some(text) = &raw.text else {
        frame.render_widget(
            Line::styled(" Reading the source…", theme.style(Role::Dim)),
            Rect::new(area.x, area.y, area.width, 1),
        );
        return;
    };
    let lines = raw_lines(text, width);
    let found = app
        .find()
        .map(|find| (find, postio_ui::find::matches(&lines, find.query())));
    let first = top.min(lines.len().saturating_sub(1));
    for (offset, line) in lines
        .iter()
        .skip(first)
        .take(usize::from(area.height))
        .enumerate()
    {
        let y = area.y + u16::try_from(offset).unwrap_or(0);
        let rect = Rect::new(area.x + 1, y, area.width - 1, 1);
        let mut drawn = Line::styled(line.clone(), theme.style(Role::Text));
        if let Some((find, found)) = &found {
            let on = find
                .current()
                .map(|at| at.min(found.len().saturating_sub(1)));
            for (index, at) in found.iter().enumerate() {
                if at.line == first + offset {
                    drawn = restyle(&drawn, at.from, at.to, find_style(theme, on == Some(index)));
                }
            }
        }
        frame.render_widget(drawn, rect);
        hits.add(Rect::new(area.x, y, area.width, 1), Target::Reader(None));
    }
}

pub fn raw_lines(text: &SafeText, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.as_str().lines() {
        let mut row = String::new();
        let mut used = 0;
        for c in line.chars() {
            let w = c.width().unwrap_or(0);
            if used + w > width {
                rows.push(std::mem::take(&mut row));
                used = 0;
            }
            row.push(c);
            used += w;
        }
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use postio_model::listing::{MarkerKind, MarkerSummary, MarkerWhen};
    use postio_model::{EmailAddress, MessageId, ThreadId};
    use postio_ui::focus_list::{Conversation, FocusRow};

    use crate::app::{App, Effect, Input, Pointer, update};
    use crate::test_support::{
        app, conversation, enter_thread, header, hits_of, key, label, local, places, press, screen,
        seed_places, show_focus, unread,
    };
    use crossterm::event::{KeyCode, KeyModifiers};

    const QUOTE: &str = "Please leave comments by Wednesday";

    fn inbox(size: (u16, u16)) -> App {
        let mut app = app(size);
        seed_places(&mut app, places());
        let mut harbor = unread(conversation(
            6,
            "Lena Park",
            "Harbor API draft v3",
            "Uploaded v3",
            local(23, 11, 22),
        ));
        harbor.id = Some(ThreadId::new(60));
        harbor.representative.thread = Some(ThreadId::new(60));
        harbor.message_count = 6;
        harbor.marker = Some(MarkerSummary {
            kind: MarkerKind::Todo,
            when: Some(MarkerWhen::Due(local(30, 9, 0))),
            excerpt: Some(QUOTE.into()),
            answer: None,
            cancelled: false,
            clash: None,
            moved_from: None,
            notice: false,
        });
        let mut rows = vec![FocusRow::Conversation(Conversation {
            summary: harbor,
            labels: vec![label(1, "Harbor")],
        })];
        for (id, who) in [(7, "Ben Adeyemi"), (8, "Grace Oyelaran")] {
            rows.push(FocusRow::conversation(unread(conversation(
                id,
                who,
                &format!("Later {id}"),
                "",
                local(23, 9, id as u32),
            ))));
        }
        show_focus(&mut app, rows);
        app
    }

    fn body(text: &str) -> Input {
        Input::Body {
            message: MessageId::new(6),
            answer: Ok(postio_client::protocol::Body::Ready {
                body: postio_model::MessageBody {
                    text: Some(text.into()),
                    html: None,
                },
                encoding_problems: false,
            }),
        }
    }

    fn opened(size: (u16, u16)) -> App {
        opened_warning(size, None, None)
    }

    fn opened_warning(
        size: (u16, u16),
        warning: Option<&str>,
        mark: Option<postio_ui::reader::authenticity::Mark>,
    ) -> App {
        let mut app = inbox(size);
        enter_thread(&mut app, &[1, 2, 3, 4, 5, 6]);
        let mut row = header(&app, MessageId::new(6));
        row.to = vec![
            EmailAddress::new(None::<String>, "you@example.com"),
            EmailAddress::new(Some("Ben Adeyemi"), "ben@example.com"),
        ];
        row.cc = vec![EmailAddress::new(
            Some("Grace Oyelaran"),
            "grace@example.com",
        )];
        update(
            &mut app,
            Input::Addressed {
                message: MessageId::new(6),
                row,
                warning: warning.map(str::to_owned),
                mark,
            },
        );
        update(
            &mut app,
            body(&format!(
                "Hi all,\nUploaded v3 of the Harbor API draft with the pagination changes.\n{QUOTE}\n\n> earlier\n> words"
            )),
        );
        app
    }

    #[test]
    fn a_thread_summary_reads_over_the_message_under_its_headings_with_its_footer() {
        use postio_focus::{Intent, ThreadSummaryBody, ThreadSummaryView};
        let mut app = opened((120, 36));
        let view = |body, footer: Option<&str>| {
            Intent::ThreadSummary(Some(Box::new(ThreadSummaryView {
                message: MessageId::new(6),
                title: None,
                body,
                footer: footer.map(str::to_owned),
                keys: vec![("Back", "Escape".to_owned())],
                reference: None,
            })))
        };
        app.intent_for_tests(view(
            ThreadSummaryBody::Waiting("Summarising\u{2026}".into()),
            None,
        ));
        assert!(screen(120, 36, &app).contains("Summarising\u{2026}"));

        let section = postio_ui::thread_summary::Section {
            heading: "Decided",
            lines: vec![postio_ui::thread_summary::Line {
                index: 0,
                text: "The launch moves to May.".into(),
                number: 2,
                message: MessageId::new(5),
            }],
        };
        app.intent_for_tests(view(
            ThreadSummaryBody::Sections {
                sections: vec![section],
                focused: Some(0),
            },
            Some("Written by a-small-model on this computer \u{b7} All 6 messages"),
        ));
        let drawn = screen(120, 36, &app);
        for said in [
            "Decided",
            "The launch moves to May. [2]",
            "Written by a-small-model on this computer",
        ] {
            assert!(drawn.contains(said), "{said}:\n{drawn}");
        }
        assert!(
            drawn.contains("Uploaded v3"),
            "the message is still there:\n{drawn}"
        );

        app.intent_for_tests(Intent::ThreadSummary(None));
        assert!(!screen(120, 36, &app).contains("Decided"));
    }

    #[test]
    fn a_signed_message_says_signed_after_the_sender_as_a_quiet_word() {
        use postio_ui::reader::authenticity::Mark;
        let drawn = screen(
            120,
            36,
            &opened_warning((120, 36), None, Some(Mark::SignedAccepted)),
        );
        let from = drawn
            .lines()
            .find(|line| line.contains("From"))
            .unwrap_or_else(|| panic!("a From line:\n{drawn}"));
        assert!(from.contains("Signed · accepted"), "{from}");
        let plain = screen(120, 36, &opened_warning((120, 36), None, None));
        assert!(!plain.contains("Signed"), "ordinary mail says nothing");
    }

    #[test]
    fn a_sender_warning_is_a_quiet_line_under_the_header_and_ordinary_mail_has_none() {
        let said = "This message failed sender verification: it may not be from example.org.";
        let ordinary = screen(120, 36, &opened((120, 36)));
        assert!(
            !ordinary.contains("sender verification"),
            "nothing to say, nothing said:\n{ordinary}"
        );
        let drawn = screen(120, 36, &opened_warning((120, 36), Some(said), None));
        let lines = lines_of(&drawn);
        let at = lines
            .iter()
            .position(|line| line.contains("failed sender verification"))
            .unwrap_or_else(|| panic!("the warning is drawn:\n{drawn}"));
        let cc = lines
            .iter()
            .position(|line| line.contains("Cc"))
            .expect("the Cc line");
        assert!(at > cc, "under the recipients, not above them:\n{drawn}");
        assert!(
            drawn.contains("Uploaded v3"),
            "the body is still here:\n{drawn}"
        );

        let narrow = screen(60, 36, &opened_warning((60, 36), Some(said), None));
        assert!(narrow.contains("example.org."), "the end of it:\n{narrow}");
    }

    #[test]
    fn a_sentence_the_model_flagged_is_a_line_under_the_header_and_ordinary_mail_has_none() {
        let asked = "Send me the code from your phone today.";
        let mut app = opened((120, 36));
        assert!(!screen(120, 36, &app).contains("Asks"));
        update(
            &mut app,
            Input::Watched {
                message: MessageId::new(6),
                warning: Some(asked.to_owned()),
            },
        );
        let drawn = screen(120, 36, &app);
        let lines = lines_of(&drawn);
        let at = lines
            .iter()
            .position(|line| line.contains(asked))
            .unwrap_or_else(|| panic!("the sentence is drawn:\n{drawn}"));
        assert!(lines[at].contains("Asks"), "{drawn}");
        let cc = lines
            .iter()
            .position(|line| line.contains("Cc"))
            .expect("Cc");
        assert!(at > cc, "under the recipients:\n{drawn}");
    }

    fn lines_of(drawn: &str) -> Vec<&str> {
        drawn.lines().collect()
    }

    #[test]
    fn the_open_message_is_a_rounded_frame_under_the_top_bar_and_over_the_bottom_line() {
        let app = opened((120, 36));
        let drawn = screen(120, 36, &app);
        let lines = lines_of(&drawn);
        assert!(lines[0].contains("Compose"), "the top bar stays:\n{drawn}");
        let frame: Vec<char> = lines[1].chars().collect();
        assert_eq!(
            (frame[14], frame[105]),
            ('╭', '╮'),
            "92 wide at 120:\n{drawn}"
        );
        let last: Vec<char> = lines[34].chars().collect();
        assert_eq!((last[14], last[105]), ('╰', '╯'), "{drawn}");
        assert!(
            lines[35].trim().is_empty() || !lines[35].contains('│'),
            "{drawn}"
        );
        let tee: Vec<char> = lines[5].chars().collect();
        assert_eq!(
            (tee[14], tee[105]),
            ('├', '┤'),
            "the header's hairline:\n{drawn}"
        );
    }

    #[test]
    fn the_header_is_the_step_keys_the_subject_and_close_then_the_position_then_the_verbs() {
        let app = opened((120, 36));
        let drawn = screen(120, 36, &app);
        let lines = lines_of(&drawn);
        let step = lines[2];
        assert!(step.contains("↑ k  ↓ j"), "{drawn}");
        assert!(step.contains("Harbor API draft v3"), "{drawn}");
        assert!(step.contains("Esc ✕"), "{drawn}");
        assert!(lines[3].contains("Message 1 of 3"), "{drawn}");
        let verbs = lines[4];
        for wanted in [
            "Reply r",
            "Reply all a",
            "Forward f",
            "Archive e",
            "Snooze b",
            "Remind h",
            "More .",
        ] {
            assert!(verbs.contains(wanted), "{wanted}:\n{drawn}");
        }
        assert!(
            !verbs.contains("Label") && !verbs.contains("Delete"),
            "92 columns of frame fold Label, Move and Delete into More:\n{drawn}"
        );
    }

    #[test]
    fn a_wide_frame_keeps_every_verb_and_has_no_more() {
        let app = opened((160, 36));
        let drawn = screen(160, 36, &app);
        let verbs = lines_of(&drawn)[4];
        for wanted in ["Label l", "Move v", "Delete #"] {
            assert!(verbs.contains(wanted), "{wanted}:\n{drawn}");
        }
        assert!(!verbs.contains("More"), "{drawn}");
    }

    #[test]
    fn the_column_is_the_thread_line_subject_labels_the_sender_grid_the_card_and_the_body() {
        let app = opened((120, 36));
        let drawn = screen(120, 36, &app);
        let text = reader(&drawn);
        let at = |needle: &str| {
            text.iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} missing:\n{drawn}"))
        };
        let thread = at("Thread 6");
        assert!(
            text[thread].contains("LP  LP"),
            "a chip a message:\n{drawn}"
        );
        assert!(
            text[thread + 1].contains("Message 6 of 6 · [ older"),
            "{drawn}"
        );
        let subject = text
            .iter()
            .enumerate()
            .skip(thread)
            .find(|(_, line)| line.contains("Harbor API draft v3"))
            .map(|(at, _)| at)
            .unwrap();
        assert_eq!(subject, thread + 2, "{drawn}");
        assert_eq!(at("●Harbor"), subject + 1, "{drawn}");
        assert!(text[subject + 1].contains("+ Label l"), "{drawn}");
        assert!(text[subject + 2].contains("────"), "a hairline:\n{drawn}");
        let from = at("From");
        assert_eq!(from, subject + 3, "{drawn}");
        assert!(
            text[from].contains("Lena Park <lena@example.com>"),
            "{drawn}"
        );
        assert!(
            text[from].trim_end().ends_with("23 Sep 2026, 11:22")
                || text[from].trim_end().ends_with("Today, 11:22"),
            "{drawn}"
        );
        assert!(text[from + 1].contains("To"), "{drawn}");
        assert!(
            text[from + 1].contains("you@example.com, Ben Adeyemi"),
            "{drawn}"
        );
        assert!(
            text[from + 2].contains("Cc") && text[from + 2].contains("Grace Oyelaran"),
            "{drawn}"
        );
        assert!(text[from + 3].contains("────"), "{drawn}");
        let card = at("To-do");
        assert_eq!(card, from + 4, "{drawn}");
        assert!(text[card].contains("Wed 30 Sep"), "{drawn}");
        assert!(text[card].contains(&format!("“{QUOTE}”")), "{drawn}");
        assert!(
            text[card + 1].trim_end().ends_with("Snooze b  Dismiss -"),
            "{drawn}"
        );
        assert!(
            text[card + 2].trim().is_empty(),
            "a blank row after the card:\n{drawn}"
        );
        assert!(text[card + 3].contains("Hi all,"), "{drawn}");
        assert!(
            drawn.contains("▸ 2 quoted lines"),
            "the fold line:\n{drawn}"
        );
    }

    fn earlier_thread(id: i64, subject: &str) -> postio_model::listing::MessageSummary {
        postio_model::listing::MessageSummary {
            id: MessageId::new(id),
            thread: None,
            from: Some(EmailAddress::new(Some("Ada Lovelace"), "ada@example.com")),
            subject: Some(subject.to_owned()),
            preview: None,
            received_at: jiff::Timestamp::from_second(1_700_000_000).unwrap(),
            seen: true,
            flagged: false,
            answered: false,
            send_state: None,
            send_at: None,
            has_attachments: false,
            thread_count: 1,
            to: Vec::new(),
            validation_code: None,
        }
    }

    #[test]
    fn earlier_about_this_lists_the_nearest_threads_under_the_body_and_only_when_there_are_some() {
        let mut app = opened((120, 36));
        let bare = screen(120, 36, &app);
        assert!(!bare.contains("Earlier about this"), "{bare}");

        update(
            &mut app,
            Input::Earlier {
                message: MessageId::new(6),
                found: vec![earlier_thread(41, "Harbor lease renewal")],
            },
        );
        let drawn = screen(120, 36, &app);
        let text = reader(&drawn);
        let heading = text
            .iter()
            .position(|line| line.contains("Earlier about this"))
            .unwrap_or_else(|| panic!("the section is missing:\n{drawn}"));
        assert!(
            text[heading + 1].contains("Harbor lease renewal")
                && text[heading + 1].contains("Ada Lovelace"),
            "{drawn}"
        );
        assert!(
            text.iter()
                .position(|line| line.contains("Hi all,"))
                .unwrap()
                < heading,
            "under the body:\n{drawn}"
        );
    }

    #[test]
    fn an_earlier_row_opens_its_conversation_by_a_click_and_from_the_menu() {
        let size = (120, 36);
        let found = || {
            let mut row = earlier_thread(41, "Harbor lease renewal");
            row.thread_count = 3;
            Input::Earlier {
                message: MessageId::new(6),
                found: vec![row],
            }
        };

        let mut app = opened(size);
        update(&mut app, found());
        let drawn = screen(size.0, size.1, &app);
        assert!(drawn.contains("Harbor lease renewal (3)"), "{drawn}");
        let (x, y) = find(&app, size, "Harbor lease", 0);
        let effects = click_at(&mut app, size, x, y);
        assert!(
            effects.contains(&Effect::ReadBody(MessageId::new(41))),
            "a click opens it: {effects:?}"
        );

        let mut app = opened(size);
        update(&mut app, found());
        update(&mut app, press('A'));
        let drawn = screen(size.0, size.1, &app);
        assert!(
            drawn.contains("Harbor lease renewal"),
            "in the menu:\n{drawn}"
        );
        let effects = update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            effects.contains(&Effect::ReadBody(MessageId::new(41))),
            "Return opens it: {effects:?}"
        );
    }

    fn reader(drawn: &str) -> Vec<String> {
        drawn
            .lines()
            .map(|line| {
                let chars: Vec<char> = line.chars().collect();
                chars
                    .get(15..105)
                    .map(|inside| inside.iter().collect::<String>())
                    .unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn the_quote_is_marked_in_the_body_on_the_surface_with_an_accent_underline() {
        use crate::caps::{Background, Colour};
        use ratatui::style::Modifier;
        let app = opened((120, 36));
        let theme =
            crate::theme::Theme::new(Colour::TrueColor, Background::Dark, &Default::default()).0;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 36)).unwrap();
        terminal
            .draw(|frame| {
                crate::view::draw(frame, &app, &theme, crate::test_support::now());
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let plain = screen(120, 36, &app);
        let (y, line) = lines_of(&plain)
            .into_iter()
            .enumerate()
            .rfind(|(_, line)| line.contains(QUOTE))
            .expect("the sentence is in the body");
        let x = u16::try_from(line[..line.find(QUOTE).unwrap()].chars().count()).unwrap();
        let cell = &buffer[(x + 3, u16::try_from(y).unwrap())];
        assert!(cell.modifier.contains(Modifier::UNDERLINED), "{cell:?}");
        assert_eq!(
            cell.bg,
            theme.style(crate::theme::Role::Surface).bg.unwrap(),
            "{cell:?}"
        );
        let before = &buffer[(x.saturating_sub(2), u16::try_from(y).unwrap())];
        assert!(
            !before.modifier.contains(Modifier::UNDERLINED),
            "{before:?}"
        );
    }

    #[test]
    fn the_list_behind_is_dimmed() {
        use ratatui::style::Modifier;
        let app = opened((120, 36));
        let buffer = crate::test_support::buffer(120, 36, &app);
        assert!(buffer[(2, 1)].modifier.contains(Modifier::DIM), "the strip");
        assert!(buffer[(2, 4)].modifier.contains(Modifier::DIM), "the rows");
        assert!(
            !buffer[(2, 0)].modifier.contains(Modifier::DIM),
            "the top bar"
        );
    }

    #[test]
    fn a_thread_is_read_once_by_the_controller_and_only_the_message_shown_has_its_body_read() {
        let mut app = inbox((120, 36));
        let effects = enter_thread(&mut app, &[1, 2, 3, 4, 5, 6]);
        let bodies: Vec<&Effect> = effects
            .iter()
            .filter(|effect| matches!(effect, Effect::ReadBody(_)))
            .collect();
        assert_eq!(
            bodies,
            [&Effect::ReadBody(MessageId::new(6))],
            "{effects:?}"
        );
    }

    #[test]
    fn the_thread_keys_and_its_chips_step_through_it_and_each_message_reads_its_own_body() {
        let size = (120, 36);
        let mut app = opened(size);
        let effects = update(&mut app, press('['));
        assert!(
            effects.contains(&Effect::ReadBody(MessageId::new(5))),
            "{effects:?}"
        );
        let drawn = screen(size.0, size.1, &app);
        assert!(
            drawn.contains("Message 5 of 6 · ] newer · [ older"),
            "{drawn}"
        );
        assert!(
            drawn.contains("Harbor API draft v3"),
            "the row's subject stays:\n{drawn}"
        );
        let (x, y) = find(&app, size, "LP", 6);
        let effects = click_at(&mut app, size, x, y);
        assert!(
            effects.contains(&Effect::ReadBody(MessageId::new(1))),
            "the first chip: {effects:?}"
        );
        assert!(screen(size.0, size.1, &app).contains("Message 1 of 6"));
    }

    #[test]
    fn the_message_counts_as_read_after_the_dwell_and_shift_i_stops_the_clock() {
        let mut app = inbox((120, 36));
        let effects = enter_thread(&mut app, &[1, 2, 3, 4, 5, 6]);
        let Some(Effect::ArmDwell {
            generation,
            message,
            after,
        }) = effects
            .iter()
            .find(|e| matches!(e, Effect::ArmDwell { .. }))
            .cloned()
        else {
            panic!("a clock for the message shown: {effects:?}");
        };
        assert_eq!(message, MessageId::new(6));
        assert_eq!(after, postio_ui::dwell::DWELL_TO_READ);
        let read = update(
            &mut app,
            Input::DwellDue {
                generation,
                message,
            },
        );
        assert!(
            read.contains(&Effect::Send(postio_core::Command::MarkReadOnDwell {
                message
            })),
            "{read:?}"
        );
        update(&mut app, press('I'));
        let read = update(
            &mut app,
            Input::DwellDue {
                generation,
                message,
            },
        );
        assert!(read.is_empty(), "{read:?}");
    }

    #[test]
    fn stepping_to_another_message_starts_its_own_clock_and_the_old_one_does_nothing() {
        let mut app = opened((120, 36));
        let first = match update(&mut app, press('j')).iter().find_map(|e| match e {
            Effect::ArmDwell {
                generation,
                message,
                ..
            } => Some((*generation, *message)),
            _ => None,
        }) {
            Some(armed) => armed,
            None => panic!("armed"),
        };
        assert_eq!(first.1, MessageId::new(7));
        let stale = update(
            &mut app,
            Input::DwellDue {
                generation: first.0 - 1,
                message: MessageId::new(6),
            },
        );
        assert!(stale.is_empty(), "{stale:?}");
    }

    #[test]
    fn shift_v_shows_the_raw_source_in_the_frame_and_escape_goes_back_to_the_message() {
        let mut app = opened((120, 36));
        let effects = update(&mut app, press('V'));
        assert!(
            effects.contains(&Effect::ReadSource(MessageId::new(6))),
            "{effects:?}"
        );
        update(
            &mut app,
            Input::Source {
                message: MessageId::new(6),
                view: Ok(crate::test_support::source_view(
                    b"From: lena@example.com\r\nSubject: Harbor\x1b[2J\r\n\r\nbody",
                )),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(
            drawn.contains("Source · [Verification] 1 · Headers 2 · Raw 3"),
            "{drawn}"
        );
        assert!(
            drawn.contains(
                postio_ui::source::NOT_CHECKED_HERE
                    .split('.')
                    .next()
                    .unwrap_or_default()
            ),
            "{drawn}"
        );
        update(&mut app, press('2'));
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("[Headers] 2"), "{drawn}");
        assert!(drawn.contains("Subject: Harbor"), "{drawn}");
        update(&mut app, press('3'));
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("[Raw] 3"), "{drawn}");
        assert!(drawn.contains("From: lena@example.com"), "{drawn}");
        assert!(!drawn.contains('\u{1b}'), "made safe: {drawn:?}");
        update(&mut app, key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(
            screen(120, 36, &app).contains("Hi all,"),
            "back to the message"
        );
        assert_eq!(app.front(), crate::app::Front::Reader);
    }

    #[test]
    fn i_on_the_source_imports_the_attached_keys_and_says_what_it_kept() {
        let mut app = opened((120, 36));
        update(&mut app, press('V'));
        let effects = update(&mut app, press('i'));
        assert!(
            effects.contains(&Effect::ImportKeys(MessageId::new(6))),
            "{effects:?}"
        );
        update(
            &mut app,
            Input::Imported(Ok(postio_ui::source::Imported {
                keys: 1,
                addresses: vec!["lena@example.com".to_owned()],
            })),
        );
        assert_eq!(app.notice(), Some("Imported 1 key for lena@example.com."));
        update(
            &mut app,
            Input::Imported(Ok(postio_ui::source::Imported::default())),
        );
        assert_eq!(app.notice(), Some(postio_ui::source::NO_KEY_ATTACHED));
    }

    #[test]
    fn shift_a_lists_the_links_and_attachments_and_choosing_one_opens_it() {
        let mut app = inbox((120, 36));
        enter_thread(&mut app, &[6]);
        let nothing = update(&mut app, press('A'));
        assert!(app.menu().is_none(), "{nothing:?}");
        assert_eq!(app.notice(), Some(postio_ui::focus_target::NOTHING_TO_OPEN));
        update(
            &mut app,
            Input::Body {
                message: MessageId::new(6),
                answer: Ok(postio_client::protocol::Body::Ready {
                    body: postio_model::MessageBody {
                        text: None,
                        html: Some(
                            "<p>See <a href=\"https://example.com/report\">the report</a></p>"
                                .into(),
                        ),
                    },
                    encoding_problems: false,
                }),
            },
        );
        update(&mut app, press('A'));
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("Open attachment or link"), "{drawn}");
        assert!(drawn.contains("https://example.com/report"), "{drawn}");
        let effects = update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            effects.contains(&Effect::OpenLink("https://example.com/report".into())),
            "{effects:?}"
        );
        assert!(app.menu().is_none());
    }

    fn with_a_lease(summaries: bool) -> App {
        let mut app = inbox((120, 36));
        enter_thread(&mut app, &[6]);
        let mut lease = postio_model::Attachment::new(MessageId::new(6), "application/pdf", 4_000);
        lease.id = postio_model::ids::AttachmentId::new(9);
        lease.filename = Some("lease.pdf".to_owned());
        app.hold_attachment_for_tests(lease, false, summaries);
        app
    }

    #[test]
    fn w_on_an_attachment_says_whats_in_it_page_by_page_and_enter_leaves_it_alone() {
        let mut app = with_a_lease(true);
        update(&mut app, press('A'));
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("w: what's in it"), "{drawn}");

        let asked = update(&mut app, press('w'));
        assert!(
            asked.contains(&Effect::Summarise {
                attachment: postio_model::ids::AttachmentId::new(9),
                name: "lease.pdf".to_owned()
            }),
            "{asked:?}"
        );
        assert_eq!(app.notice(), Some("Reading lease.pdf\u{2026}"));

        update(
            &mut app,
            Input::Summarised {
                name: "lease.pdf".to_owned(),
                found: Ok(Some(postio_model::summary::AttachmentSummary {
                    statements: vec![postio_model::summary::AttachmentStatement {
                        text: "It runs for a year.".to_owned(),
                        place: "Page 3".to_owned(),
                        passage: 2,
                        excerpt: "twelve months from 1 March".to_owned(),
                    }],
                })),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("What's in lease.pdf"), "{drawn}");
        assert!(drawn.contains("It runs for a year."), "{drawn}");
        assert!(drawn.contains("Page 3"), "{drawn}");
        let effects = update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::SavePart { .. })),
            "{effects:?}"
        );
        assert!(app.menu().is_none());
    }

    #[test]
    fn without_the_switch_or_an_answer_w_asks_nothing_and_says_so() {
        let mut off = with_a_lease(false);
        update(&mut off, press('A'));
        assert!(!screen(120, 36, &off).contains("what's in it"));
        let asked = update(&mut off, press('w'));
        assert!(!asked.iter().any(|e| matches!(e, Effect::Summarise { .. })));

        let mut on = with_a_lease(true);
        update(&mut on, press('A'));
        update(&mut on, press('w'));
        update(
            &mut on,
            Input::Summarised {
                name: "lease.pdf".to_owned(),
                found: Ok(None),
            },
        );
        assert_eq!(on.notice(), Some("Nothing to say about lease.pdf"));
    }

    fn with_a_picture(describes: bool) -> App {
        let mut app = inbox((120, 36));
        enter_thread(&mut app, &[6]);
        let mut picture = postio_model::Attachment::new(MessageId::new(6), "image/png", 4_000);
        picture.id = postio_model::ids::AttachmentId::new(9);
        picture.filename = Some("harbor.png".to_owned());
        app.hold_attachment_for_tests(picture, describes, false);
        app
    }

    #[test]
    fn d_on_a_picture_describes_it_in_plain_words_and_enter_leaves_it_alone() {
        let mut app = with_a_picture(true);
        update(&mut app, press('A'));
        assert!(screen(120, 36, &app).contains("d: describe"));

        let asked = update(&mut app, press('d'));
        assert!(
            asked.contains(&Effect::Describe {
                attachment: postio_model::ids::AttachmentId::new(9),
                name: "harbor.png".to_owned()
            }),
            "{asked:?}"
        );
        assert_eq!(app.notice(), Some("Looking at harbor.png\u{2026}"));

        update(
            &mut app,
            Input::Described {
                name: "harbor.png".to_owned(),
                found: Ok(Some("A harbor at dawn, with <b>two</b> boats.".to_owned())),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(drawn.contains("About harbor.png"), "{drawn}");
        assert!(
            drawn.contains("A harbor at dawn, with <b>two</b> boats."),
            "{drawn}"
        );
        let effects = update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::SavePart { .. })),
            "{effects:?}"
        );
    }

    #[test]
    fn without_the_switch_d_asks_nothing_and_with_no_answer_it_says_so() {
        let mut off = with_a_picture(false);
        update(&mut off, press('A'));
        assert!(!screen(120, 36, &off).contains("d: describe"));
        let asked = update(&mut off, press('d'));
        assert!(!asked.iter().any(|e| matches!(e, Effect::Describe { .. })));

        let mut on = with_a_picture(true);
        update(&mut on, press('A'));
        update(&mut on, press('d'));
        update(
            &mut on,
            Input::Described {
                name: "harbor.png".to_owned(),
                found: Ok(None),
            },
        );
        assert_eq!(on.notice(), Some("Nothing to say about harbor.png"));
    }

    #[test]
    fn the_dot_opens_the_folded_verbs_and_a_choice_runs_its_command() {
        let mut app = opened((120, 36));
        let effects = update(&mut app, press('.'));
        assert!(app.menu().is_some(), "{effects:?} {:?}", app.notice());
        let drawn = screen(120, 36, &app);
        for wanted in ["Label", "Move", "Delete"] {
            assert!(drawn.contains(wanted), "{wanted}:\n{drawn}");
        }
        update(&mut app, press('j'));
        update(&mut app, press('j'));
        let effects = update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            effects.iter().any(|e| matches!(
                e,
                Effect::Focus {
                    request: postio_focus::Request::Send {
                        command: postio_core::Command::Delete { .. },
                        ..
                    },
                    ..
                }
            )),
            "{effects:?}"
        );
        let mut wide = opened((160, 36));
        update(&mut wide, press('.'));
        assert!(wide.menu().is_none());
    }

    fn click_at(app: &mut App, size: (u16, u16), x: u16, y: u16) -> Vec<Effect> {
        let hit = hits_of(size.0, size.1, app).at(x, y).expect("a target");
        update(
            app,
            Input::Pointer(Pointer::Click {
                hit,
                ctrl: false,
                shift: false,
            }),
        )
    }

    fn find(app: &App, size: (u16, u16), word: &str, from_row: usize) -> (u16, u16) {
        let drawn = screen(size.0, size.1, app);
        let (y, line) = drawn
            .lines()
            .enumerate()
            .skip(from_row)
            .find(|(_, line)| line.contains(word))
            .unwrap_or_else(|| panic!("no {word}:\n{drawn}"));
        let x = line[..line.find(word).unwrap()].chars().count();
        (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
    }

    #[test]
    fn every_header_control_and_the_card_is_a_click_for_its_key() {
        let size = (120, 36);
        let mut app = opened(size);
        let (x, y) = find(&app, size, "Archive e", 2);
        let effects = click_at(&mut app, size, x, y);
        assert!(
            effects.iter().any(|e| matches!(
                e,
                Effect::Focus {
                    request: postio_focus::Request::Send {
                        command: postio_core::Command::Archive { .. },
                        ..
                    },
                    ..
                }
            )),
            "{effects:?}"
        );
        let (x, y) = find(&app, size, "Dismiss -", 6);
        let effects = click_at(&mut app, size, x, y);
        assert!(
            effects.iter().any(|e| matches!(
                e,
                Effect::Focus {
                    request: postio_focus::Request::Post(postio_core::Command::DismissMarker {
                        dismissed: true,
                        ..
                    }),
                    ..
                }
            )),
            "{effects:?}"
        );
        assert!(
            !screen(size.0, size.1, &app).contains("To-do"),
            "the card goes"
        );
        let (x, y) = find(&app, size, "[ older", 2);
        click_at(&mut app, size, x, y);
        assert_eq!(app.reading().unwrap().shown.id, MessageId::new(5));
        let (x, y) = find(&app, size, "↓ j", 2);
        click_at(&mut app, size, x, y);
        assert_eq!(app.cursor(), 1);
        let (x, y) = find(&app, size, "Esc ✕", 2);
        click_at(&mut app, size, x, y);
        assert_eq!(app.front(), crate::app::Front::List);
    }

    #[test]
    fn a_click_outside_the_frame_does_nothing_and_the_wheel_scrolls_the_column() {
        let size = (120, 36);
        let mut app = opened(size);
        let effects = click_at(&mut app, size, 3, 10);
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!(app.front(), crate::app::Front::Reader);
        let mut app = inbox(size);
        enter_thread(&mut app, &[6]);
        let long: Vec<String> = (0..80).map(|n| format!("paragraph {n}")).collect();
        update(&mut app, body(&long.join("\n")));
        let hit = hits_of(size.0, size.1, &app).at(60, 20).unwrap();
        update(&mut app, Input::Pointer(Pointer::Wheel { hit, down: true }));
        assert!(app.reader_top() > 0);
        let drawn = screen(size.0, size.1, &app);
        assert!(
            !drawn.contains("+ Label"),
            "scrolled past the head:\n{drawn}"
        );
    }

    #[test]
    fn a_draft_on_its_way_offers_the_verbs_that_settle_it_and_not_the_received_ones() {
        let mut app = app((120, 36));
        seed_places(&mut app, places());
        let mut queued = unread(conversation(1, "Ada", "Queued note", "", local(23, 9, 0)));
        queued.representative.send_state = Some(postio_model::DraftState::Queued);
        show_focus(&mut app, vec![FocusRow::conversation(queued)]);
        update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        let drawn = screen(120, 36, &app);
        let verbs = lines_of(&drawn)[4];
        assert!(
            verbs.contains("Cancel send") && verbs.contains("Edit"),
            "{drawn}"
        );
        assert!(!verbs.contains("Reply"), "{drawn}");
        assert!(
            lines_of(&drawn)[3].contains("Queued")
                || lines_of(&drawn)[3].contains("Message 1 of 1"),
            "{drawn}"
        );
    }

    #[test]
    fn hostile_text_in_the_header_and_body_reaches_the_screen_harmless() {
        let mut app = app((120, 36));
        seed_places(&mut app, places());
        let mut evil = unread(conversation(
            1,
            "Mallory\u{1b}[31m",
            "Pay\u{1b}]0;owned\u{7}",
            "",
            local(23, 9, 0),
        ));
        evil.representative.from = Some(EmailAddress::new(
            Some("Mallory\u{1b}[31m"),
            "m\u{1b}@example.com",
        ));
        show_focus(&mut app, vec![FocusRow::conversation(evil)]);
        update(&mut app, key(KeyCode::Enter, KeyModifiers::NONE));
        update(
            &mut app,
            Input::Body {
                message: MessageId::new(1),
                answer: Ok(postio_client::protocol::Body::Ready {
                    body: postio_model::MessageBody {
                        text: Some("pwn\u{1b}[2J\u{9b}".into()),
                        html: None,
                    },
                    encoding_problems: false,
                }),
            },
        );
        let drawn = screen(120, 36, &app);
        assert!(
            !drawn.contains('\u{1b}') && !drawn.contains('\u{9b}'),
            "{drawn:?}"
        );
    }
}
