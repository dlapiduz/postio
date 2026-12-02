use postio_body::{Block, Document, HeadingLevel, Language, ListKind, Selection, block_context};
use postio_core::{CommandId, registry};

use crate::editor::markdown::{Marker, SEQUENCES, Trigger};

pub const TITLE: &str = "Formatting";
pub const IN_THE_QUOTED_MESSAGE: &str = "The quoted message is kept as it was sent";
pub const A_CELL_IS_ONE_LINE: &str = "A table cell holds one line of text";
pub const LANGUAGE_TITLE: &str = "Code language";
pub const LANGUAGE_ACTS_ON: &str = "Code block";
pub const LANGUAGE_FIELD: &str = "Any language";
pub const LANGUAGE_REFUSED: &str = "One word of up to 32 letters, digits and + # . _ -";
pub const LANGUAGE_NONE_YET: &str =
    "Type a language and press Return \u{b7} the last four you name come back here as 1 to 4";
pub const NOT_IN_A_CODE_BLOCK: &str = "Code language is for a code block";
const RECENT_LANGUAGES: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct RecentLanguages(Vec<Language>);

impl RecentLanguages {
    pub fn presets(&self) -> &[Language] {
        &self.0
    }

    pub fn used(&mut self, language: Language) {
        self.0.retain(|held| *held != language);
        self.0.insert(0, language);
        self.0.truncate(RECENT_LANGUAGES);
    }
}

pub fn language_typed(typed: &str) -> Result<Option<Language>, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    Language::parse(typed).map(Some).ok_or(LANGUAGE_REFUSED)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caret {
    Selection { words: usize },
    Paragraph,
    Heading(HeadingLevel),
    ListItem,
    Task,
    Quote,
    CodeBlock { language: Option<String> },
    Table { row: u32, column: u32 },
    Quoted,
}

pub fn caret_of(document: &Document, selection: &Selection) -> Caret {
    if !selection.is_collapsed() {
        let words = postio_body::slice(document, selection)
            .to_text()
            .split_whitespace()
            .count();
        return Caret::Selection { words };
    }
    let head = &selection.head;
    if matches!(document.blocks.get(head.top()), Some(Block::Quoted(_))) {
        return Caret::Quoted;
    }
    let context = block_context(document, head);
    if let Some((row, column)) = context.cell {
        return Caret::Table { row, column };
    }
    if context.code {
        let language = match postio_body::block_at(&document.blocks, &head.path) {
            Some(Block::Code { language, .. }) => language.as_ref().map(|l| l.as_str().to_owned()),
            _ => None,
        };
        return Caret::CodeBlock { language };
    }
    match (context.heading, context.list, context.quoted) {
        (Some(level), ..) => Caret::Heading(level),
        (None, Some((_, true)), _) => Caret::Task,
        (None, Some(_), _) => Caret::ListItem,
        (None, None, true) => Caret::Quote,
        (None, None, false) => Caret::Paragraph,
    }
}

pub fn in_force(document: &Document, selection: &Selection) -> Vec<CommandId> {
    let state = crate::editor::format::format_state(document, selection);
    let context = block_context(document, &selection.head);
    let mut on: Vec<CommandId> = [
        (state.bold, CommandId::Bold),
        (state.italic, CommandId::Italic),
        (state.strikethrough, CommandId::Strikethrough),
        (state.inline_code, CommandId::InlineCode),
    ]
    .into_iter()
    .filter_map(|(lit, id)| lit.then_some(id))
    .collect();
    on.push(match (context.code, context.heading, context.list) {
        (true, ..) => CommandId::CodeBlock,
        (false, Some(level), _) => heading_command(level),
        (false, None, Some((_, true))) => CommandId::TaskList,
        (false, None, Some((ListKind::Bullet, false))) => CommandId::BulletList,
        (false, None, Some((ListKind::Ordered { .. }, false))) => CommandId::NumberedList,
        (false, None, None) => CommandId::NormalText,
    });
    if context.quoted {
        on.push(CommandId::QuoteBlock);
    }
    on
}

fn heading_command(level: HeadingLevel) -> CommandId {
    match level {
        HeadingLevel::One => CommandId::Heading1,
        HeadingLevel::Two => CommandId::Heading2,
        HeadingLevel::Three => CommandId::Heading3,
        HeadingLevel::Four => CommandId::Heading4,
        HeadingLevel::Five => CommandId::Heading5,
        HeadingLevel::Six => CommandId::Heading6,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub command: CommandId,
    pub title: &'static str,
    pub sequence: Option<String>,
    pub in_force: bool,
    pub unavailable: Option<&'static str>,
}

const GROUPS: [(&str, &[CommandId]); 4] = [
    (
        "Text",
        &[
            CommandId::Bold,
            CommandId::Italic,
            CommandId::Strikethrough,
            CommandId::InlineCode,
            CommandId::InsertLink,
            CommandId::ClearFormatting,
        ],
    ),
    (
        "Paragraph",
        &[
            CommandId::NormalText,
            CommandId::Heading1,
            CommandId::Heading2,
            CommandId::Heading3,
            CommandId::Heading4,
            CommandId::Heading5,
            CommandId::Heading6,
        ],
    ),
    (
        "Lists",
        &[
            CommandId::BulletList,
            CommandId::NumberedList,
            CommandId::TaskList,
            CommandId::Indent,
            CommandId::Outdent,
        ],
    ),
    (
        "Blocks",
        &[
            CommandId::QuoteBlock,
            CommandId::CodeBlock,
            CommandId::Table,
            CommandId::Divider,
            CommandId::InsertImage,
            CommandId::LineBreak,
        ],
    ),
];

#[derive(Clone, Debug)]
pub struct FormatPicker {
    caret: Caret,
    in_force: Vec<CommandId>,
}

impl FormatPicker {
    pub fn new(caret: Caret, in_force: &[CommandId]) -> Self {
        FormatPicker {
            caret,
            in_force: in_force.to_vec(),
        }
    }

    pub fn title(&self) -> &'static str {
        TITLE
    }

    pub fn acts_on(&self) -> String {
        match &self.caret {
            Caret::Selection { words: 1 } => "Selection \u{b7} 1 word".to_owned(),
            Caret::Selection { words } => format!("Selection \u{b7} {words} words"),
            Caret::Paragraph => "Paragraph".to_owned(),
            Caret::Heading(level) => format!("Heading {}", level.digit()),
            Caret::ListItem => "List item".to_owned(),
            Caret::Task => "Task".to_owned(),
            Caret::Quote => "Quote".to_owned(),
            Caret::CodeBlock { language: None } => "Code block".to_owned(),
            Caret::CodeBlock {
                language: Some(language),
            } => format!("Code block \u{b7} {language}"),
            Caret::Table { row, column } => crate::table_picker::acts_on(*row, *column),
            Caret::Quoted => "Quoted message".to_owned(),
        }
    }

    pub fn groups(&self, filter: &str) -> Vec<Group> {
        let filter = filter.trim().to_lowercase();
        GROUPS
            .iter()
            .map(|(title, commands)| Group {
                title,
                rows: commands
                    .iter()
                    .map(|command| self.row(*command))
                    .filter(|row| matches(row, &filter))
                    .collect(),
            })
            .filter(|group| !group.rows.is_empty())
            .collect()
    }

    pub fn empty(&self, filter: &str) -> Option<String> {
        self.groups(filter)
            .is_empty()
            .then(|| format!("No formatting called \u{201c}{}\u{201d}", filter.trim()))
    }

    fn row(&self, command: CommandId) -> Row {
        let unavailable = match (&self.caret, command) {
            (Caret::Quoted, _) => Some(IN_THE_QUOTED_MESSAGE),
            (Caret::Table { .. }, command)
                if crate::table_picker::NOT_IN_A_CELL.contains(&command) =>
            {
                Some(A_CELL_IS_ONE_LINE)
            }
            _ => None,
        };
        Row {
            command,
            title: registry::get(command).title,
            sequence: sequence(command),
            in_force: self.in_force.contains(&command),
            unavailable,
        }
    }
}

fn matches(row: &Row, filter: &str) -> bool {
    filter.is_empty()
        || row.title.to_lowercase().contains(filter)
        || row
            .sequence
            .as_deref()
            .is_some_and(|sequence| marker_of(sequence) == filter)
}

fn marker_of(sequence: &str) -> &str {
    let typed = sequence.trim();
    typed
        .split_once("text")
        .or_else(|| typed.split_once("code"))
        .map_or(typed, |(opening, _)| opening)
}

fn sequence(command: CommandId) -> Option<String> {
    let id = command.as_str();
    SEQUENCES
        .iter()
        .find(|sequence| {
            sequence.commands.contains(&id)
                && (sequence.commands.len() == 1 || sequence.trigger == Trigger::LineComplete)
        })
        .and_then(|sequence| match (sequence.marker, sequence.trigger) {
            (Marker::Literal(marker), Trigger::Wrapping) => Some(format!("{marker}text{marker}")),
            (Marker::Literal(marker), Trigger::LinePrefix) => Some(format!("{marker} ")),
            (Marker::Literal(marker), _) => Some(marker.to_owned()),
            (Marker::Ordered, _) => Some("1. ".to_owned()),
            (Marker::Fence, _) => Some("```".to_owned()),
            (Marker::BacktickRun, _) => Some("`code`".to_owned()),
            (Marker::Link, _) => Some("[text](url)".to_owned()),
            (Marker::DelimiterRow, _) => Some("| --- |".to_owned()),
            (Marker::AngleLink | Marker::Autolink, _) => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(groups: &[Group]) -> Vec<(&'static str, Vec<&'static str>)> {
        groups
            .iter()
            .map(|group| {
                (
                    group.title,
                    group.rows.iter().map(|row| row.title).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn four_groups_in_the_spec_order_with_the_registry_titles() {
        let picker = FormatPicker::new(Caret::Paragraph, &[]);
        assert_eq!(picker.title(), "Formatting");
        let groups = picker.groups("");
        assert_eq!(
            groups.iter().map(|group| group.title).collect::<Vec<_>>(),
            ["Text", "Paragraph", "Lists", "Blocks"]
        );
        for group in &groups {
            for row in &group.rows {
                assert_eq!(row.title, registry::get(row.command).title);
            }
        }
        assert_eq!(
            groups[3].rows.last().map(|row| row.command),
            Some(CommandId::LineBreak),
            "the spec's Blocks group ends with Line break"
        );
        assert_eq!(
            groups[1]
                .rows
                .iter()
                .map(|row| row.command)
                .collect::<Vec<_>>(),
            [
                CommandId::NormalText,
                CommandId::Heading1,
                CommandId::Heading2,
                CommandId::Heading3,
                CommandId::Heading4,
                CommandId::Heading5,
                CommandId::Heading6,
            ],
            "normal text then the six levels, the picker's 0 to 6"
        );
    }

    #[test]
    fn each_row_teaches_the_sequence_that_makes_it() {
        for (command, typed) in [
            (CommandId::Bold, Some("**text**")),
            (CommandId::Strikethrough, Some("~~text~~")),
            (CommandId::InlineCode, Some("`code`")),
            (CommandId::Heading2, Some("## ")),
            (CommandId::TaskList, Some("- [ ] ")),
            (CommandId::NumberedList, Some("1. ")),
            (CommandId::QuoteBlock, Some("> ")),
            (CommandId::CodeBlock, Some("```")),
            (CommandId::Divider, Some("---")),
            (CommandId::NormalText, None),
        ] {
            assert_eq!(sequence(command).as_deref(), typed, "{command:?}");
        }
    }

    #[test]
    fn it_names_what_it_acts_on() {
        for (caret, said) in [
            (Caret::Selection { words: 4 }, "Selection \u{b7} 4 words"),
            (Caret::Selection { words: 1 }, "Selection \u{b7} 1 word"),
            (Caret::Paragraph, "Paragraph"),
            (Caret::Heading(HeadingLevel::Two), "Heading 2"),
            (Caret::ListItem, "List item"),
            (Caret::Task, "Task"),
            (Caret::Quote, "Quote"),
            (
                Caret::CodeBlock {
                    language: Some("rust".into()),
                },
                "Code block \u{b7} rust",
            ),
            (Caret::Table { row: 0, column: 1 }, "Header, column 2"),
            (Caret::Table { row: 2, column: 0 }, "Row 2, column 1"),
        ] {
            assert_eq!(FormatPicker::new(caret, &[]).acts_on(), said);
        }
    }

    #[test]
    fn typing_filters_by_title_and_by_sequence() {
        let picker = FormatPicker::new(Caret::Paragraph, &[]);
        for filter in ["str", "through", "STRIKE"] {
            assert_eq!(
                titles(&picker.groups(filter)),
                [("Text", vec!["Strikethrough"])],
                "{filter:?}"
            );
        }
        assert_eq!(
            titles(&picker.groups("##")),
            [("Paragraph", vec!["Heading 2"])],
            "a heading's hashes find it"
        );
        assert_eq!(
            titles(&picker.groups("~~")),
            [("Text", vec!["Strikethrough"])],
            "a wrapping marker finds its row"
        );
        assert_eq!(picker.empty("str"), None);
        assert_eq!(
            picker.empty("xyz").as_deref(),
            Some("No formatting called \u{201c}xyz\u{201d}")
        );
    }

    #[test]
    fn what_is_in_force_is_checked() {
        let picker = FormatPicker::new(
            Caret::Heading(HeadingLevel::One),
            &[CommandId::Heading1, CommandId::Bold],
        );
        let lit: Vec<CommandId> = picker
            .groups("")
            .iter()
            .flat_map(|group| &group.rows)
            .filter(|row| row.in_force)
            .map(|row| row.command)
            .collect();
        assert_eq!(lit, [CommandId::Bold, CommandId::Heading1]);
    }

    #[test]
    fn the_last_four_languages_are_the_presets_newest_first() {
        let mut recent = RecentLanguages::default();
        for word in ["rust", "sql", "toml", "sh", "sql", "python"] {
            recent.used(Language::parse(word).unwrap());
        }
        let words: Vec<&str> = recent.presets().iter().map(Language::as_str).collect();
        assert_eq!(words, ["python", "sql", "sh", "toml"]);
    }

    #[test]
    fn a_typed_language_is_one_word_or_nothing() {
        assert_eq!(language_typed(" rust "), Ok(Language::parse("rust")));
        assert_eq!(language_typed(""), Ok(None), "an empty field clears it");
        assert_eq!(language_typed("c sharp"), Err(LANGUAGE_REFUSED));
        assert_eq!(language_typed(&"x".repeat(33)), Err(LANGUAGE_REFUSED));
    }

    fn at(markdown: &str, path: &[u32], offset: u32) -> (postio_body::Document, Selection) {
        (
            postio_body::markdown::to_document(markdown),
            Selection::caret(postio_body::DocPosition::new(path, offset)),
        )
    }

    #[test]
    fn the_caret_says_what_it_is_in() {
        for (markdown, path, said) in [
            ("plain words", &[0][..], Caret::Paragraph),
            ("## Plan", &[0], Caret::Heading(HeadingLevel::Two)),
            ("- one", &[0, 0, 0], Caret::ListItem),
            ("- [ ] call Ada", &[0, 0, 0], Caret::Task),
            ("> said", &[0, 0], Caret::Quote),
            (
                "```rust\nlet x;\n```",
                &[0],
                Caret::CodeBlock {
                    language: Some("rust".into()),
                },
            ),
        ] {
            let (document, selection) = at(markdown, path, 1);
            assert_eq!(caret_of(&document, &selection), said, "{markdown:?}");
        }
        let document = postio_body::markdown::to_document("four words are here");
        let selection = Selection::range(
            postio_body::DocPosition::new([0], 0),
            postio_body::DocPosition::new([0], 14),
        );
        assert_eq!(
            caret_of(&document, &selection),
            Caret::Selection { words: 3 }
        );
    }

    #[test]
    fn in_force_names_the_marks_and_the_block() {
        let (document, selection) = at("## **Plan** now", &[0], 2);
        assert_eq!(
            in_force(&document, &selection),
            [CommandId::Bold, CommandId::Heading2]
        );
        let (document, selection) = at("plain", &[0], 2);
        assert_eq!(in_force(&document, &selection), [CommandId::NormalText]);
        let (document, selection) = at("- [ ] ~~gone~~", &[0, 0, 0], 2);
        assert_eq!(
            in_force(&document, &selection),
            [CommandId::Strikethrough, CommandId::TaskList]
        );
    }

    #[test]
    fn a_caret_in_a_cell_is_in_a_table() {
        let (document, selection) = at("| A | B |\n|---|---|\n| a | b |", &[0, 1, 1], 1);
        assert_eq!(
            caret_of(&document, &selection),
            Caret::Table { row: 1, column: 1 }
        );
    }

    #[test]
    fn a_row_that_cannot_apply_says_why() {
        let in_a_table = FormatPicker::new(Caret::Table { row: 1, column: 1 }, &[]);
        let rows: Vec<Row> = in_a_table
            .groups("")
            .into_iter()
            .flat_map(|g| g.rows)
            .collect();
        let one_line = [
            CommandId::NormalText,
            CommandId::Heading1,
            CommandId::Heading6,
            CommandId::BulletList,
            CommandId::TaskList,
            CommandId::Indent,
            CommandId::QuoteBlock,
            CommandId::CodeBlock,
            CommandId::Divider,
        ];
        for row in &rows {
            let expected = one_line
                .contains(&row.command)
                .then_some(A_CELL_IS_ONE_LINE);
            if one_line.contains(&row.command) || row.command == CommandId::Table {
                assert_eq!(row.unavailable, expected, "{:?}", row.command);
            }
        }
        assert!(
            rows.iter()
                .any(|row| row.command == CommandId::Bold && row.unavailable.is_none()),
            "a cell's words still format"
        );
        let quoted = FormatPicker::new(Caret::Quoted, &[]);
        assert!(
            quoted
                .groups("")
                .iter()
                .flat_map(|group| &group.rows)
                .all(|row| row.unavailable == Some(IN_THE_QUOTED_MESSAGE)),
            "nothing formats the quoted message"
        );
    }
}
