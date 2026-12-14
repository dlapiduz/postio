//! The table picker: `table` inside a table, over the cell the caret is in.

use postio_core::CommandId;

pub const TITLE: &str = "Table";

pub const COMMANDS: [CommandId; 10] = [
    CommandId::TableRowBelow,
    CommandId::TableRowAbove,
    CommandId::TableColumnRight,
    CommandId::TableColumnLeft,
    CommandId::TableDeleteRow,
    CommandId::TableDeleteColumn,
    CommandId::TableAlignLeft,
    CommandId::TableAlignCenter,
    CommandId::TableAlignRight,
    CommandId::TableDelete,
];

pub const NOT_IN_A_CELL: [CommandId; 16] = [
    CommandId::NormalText,
    CommandId::Heading1,
    CommandId::Heading2,
    CommandId::Heading3,
    CommandId::Heading4,
    CommandId::Heading5,
    CommandId::Heading6,
    CommandId::BulletList,
    CommandId::NumberedList,
    CommandId::TaskList,
    CommandId::Indent,
    CommandId::Outdent,
    CommandId::QuoteBlock,
    CommandId::CodeBlock,
    CommandId::Divider,
    CommandId::ToggleTask,
];

/// The alignment a row sets, which is the one ticked when the column already has it.
pub fn aligns(command: CommandId) -> Option<postio_body::Alignment> {
    match command {
        CommandId::TableAlignLeft => Some(postio_body::Alignment::Left),
        CommandId::TableAlignCenter => Some(postio_body::Alignment::Center),
        CommandId::TableAlignRight => Some(postio_body::Alignment::Right),
        _ => None,
    }
}

/// `row` 0 is the header; body rows count from 1, as a person reads them.
pub fn acts_on(row: u32, column: u32) -> String {
    match row {
        0 => format!("Header, column {}", column + 1),
        row => format!("Row {row}, column {}", column + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postio_core::{Context, registry};

    #[test]
    fn the_picker_lists_every_table_picker_command_once() {
        let mut registered: Vec<CommandId> = registry::all()
            .filter(|spec| spec.contexts == Context::TablePicker.as_set())
            .map(|spec| spec.id)
            .collect();
        let mut listed = COMMANDS.to_vec();
        registered.sort_unstable();
        listed.sort_unstable();
        assert_eq!(listed, registered);
    }
}
