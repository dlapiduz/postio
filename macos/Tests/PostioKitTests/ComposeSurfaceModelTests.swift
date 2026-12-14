import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
final class StringStorage: ComposeStorage {
    var text = NSMutableString()
    var selection = NSRange(location: 0, length: 0)
    var restyled: [NSRange] = []
    var runs: [EditorRunFfi] = []
    var lines: [EditorLineFfi] = []

    func write(_ text: String, over range: NSRange) {
        self.text.replaceCharacters(in: range, with: text)
    }

    func restyle(_ range: NSRange, runs: [EditorRunFfi], lines: [EditorLineFfi]) {
        restyled.append(range)
        self.runs = runs
        self.lines = lines
    }

    func place(_ range: NSRange) {
        selection = range
    }
}

/// The table picker's rows in `postio_ui::table_picker::COMMANDS` order.
func tablePickerCommands() -> [String] {
    [
        "table_row_below", "table_row_above", "table_column_right", "table_column_left",
        "table_delete_row", "table_delete_column", "table_align_left", "table_align_center",
        "table_align_right", "table_delete",
    ]
}

@MainActor
@Suite struct ComposeSurfaceModelTests {
    private func surface(_ html: String) -> (ComposeSurfaceModel, StringStorage) {
        let draft = DraftFfi(
            id: 0, account: 1, kind: .new, from: "Mara Ostwald <mara@example.com>",
            to: "", cc: "", bcc: "", subject: "", body: "", bodyHtml: html, rich: true,
            inReplyTo: nil, path: "/Users/someone/mail", attachments: [])
        let surface = ComposeSurfaceModel(model: ComposeModel(id: 1, draft: draft))
        let storage = StringStorage()
        surface.storage = storage
        surface.load(html)
        return (surface, storage)
    }

    private func atEnd(_ surface: ComposeSurfaceModel, _ storage: StringStorage) {
        let end = NSRange(location: storage.text.length, length: 0)
        storage.selection = end
        surface.selectionChanged(end)
    }

    @Test func theStorageIsWrittenByTheDocumentsPatchesAlone() {
        let (surface, storage) = surface("<p>Hi 🎉</p>")
        atEnd(surface, storage)
        surface.typed(" there")
        #expect(surface.perform("insertNewline:"))
        surface.typed("- item")
        #expect(storage.text as String == surface.doc.text())
        #expect(storage.selection == NSRange(location: storage.text.length, length: 0))
        #expect(surface.model.bodyHtml?.contains("<ul>") == true, "the draft follows the document")
    }

    @Test func aSelectorTheDocumentDoesNotOwnIsLeftToTheView() {
        let (surface, storage) = surface("<p>plain</p>")
        atEnd(surface, storage)
        #expect(!surface.perform("moveLeft:"))
        #expect(!surface.perform("insertTab:"), "Tab outside a list moves the keyboard on")
    }

    @Test func theToolbarReflectsTheMarksAtTheCaret() {
        let (surface, _) = surface("<p><b>bold</b> plain</p>")
        surface.selectionChanged(NSRange(location: 2, length: 0))
        #expect(surface.model.caretMarks == ["bold"])
        surface.selectionChanged(NSRange(location: 7, length: 0))
        #expect(surface.model.caretMarks.isEmpty)
    }

    @Test func markedTextChangesNothingUntilItsCommitWhichIsOneUndoStep() {
        let (surface, storage) = surface("<ul><li><p>a</p></li></ul>")
        atEnd(surface, storage)
        let before = surface.doc.html()
        surface.marked("に")
        surface.typed("x")
        #expect(surface.doc.html() == before, "typing inside a composition is the input method's")
        surface.marked("にほん")
        surface.selectionChanged(NSRange(location: 1, length: 0))
        surface.commitMarked("日本語")
        #expect(surface.doc.text().hasSuffix("a日本語"))
        surface.undo()
        #expect(surface.doc.html() == before)
        #expect(storage.text as String == surface.doc.text())
    }

    @Test func aCommandAtTheCaretIsAnEditOfTheDocument() {
        let (surface, storage) = surface("<p>word</p>")
        storage.selection = NSRange(location: 0, length: 4)
        surface.selectionChanged(storage.selection)
        #expect(surface.command("bold"))
        #expect(surface.model.caretMarks.contains("bold"))
        #expect(!surface.command("archive"))
        #expect(!surface.link("javascript:alert(1)"))
    }

    @Test func aChangeRestylesTheBlockItTouched() {
        let (surface, storage) = surface("<h2>Plan</h2><p>one</p>")
        #expect(storage.lines.first?.heading == 2)
        atEnd(surface, storage)
        storage.restyled = []
        surface.typed("x")
        let whole = storage.text.length
        #expect(storage.restyled.allSatisfy { $0.length < whole })
    }

    @Test func everyScriptInTheConformanceTableLeavesItsDraft() {
        let selectors = [
            "Return": "insertNewline:", "BackSpace": "deleteBackward:",
            "Delete": "deleteForward:", "Tab": "insertTab:", "shift+Tab": "insertBacktab:",
        ]
        var failures: [String] = []
        for scenario in composerConformanceCases() {
            let (surface, storage) = surface(scenario.start)
            atEnd(surface, storage)
            for step in scenario.steps {
                switch step {
                case .text(let text): surface.typed(text)
                case .key(let key): _ = surface.perform(selectors[key] ?? key)
                case .command(let id): _ = surface.command(id)
                case .mark(let text): surface.marked(text)
                case .commit(let text): surface.commitMarked(text)
                }
            }
            let made = composerConformanceWritten(html: surface.doc.html())
            if made != scenario.expect {
                failures.append("\(scenario.name): made \(made)")
            }
            if storage.text as String != surface.doc.text() {
                failures.append("\(scenario.name): the storage drifted from the document")
            }
        }
        #expect(failures.isEmpty, "\(failures.joined(separator: "\n"))")
    }

    @Test func tableInsertsAGridWhoseLinesNameTheirCells() {
        let (surface, storage) = surface("<p>Costs</p>")
        atEnd(surface, storage)
        #expect(surface.tablePicker() == nil, "outside a table there is no picker")
        #expect(surface.command("table"))
        #expect(surface.model.bodyHtml?.contains("<table") == true)
        let cells = storage.lines.compactMap(\.cell)
        #expect(!cells.isEmpty)
        #expect(Set(cells.map(\.tableUtf16)).count == 1)
        #expect(cells.first?.row == 0 && cells.first?.column == 0)
        let picker = surface.tablePicker()
        #expect(picker?.title == "Table")
        #expect(picker?.groups.flatMap(\.rows).map(\.command) == tablePickerCommands())
    }
}
