import AppKit
import PostioFFI
import SwiftUI
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite struct SearchAccessibilityTests {
    static let words = focusSearchWords()

    final class BarEngine: CommandBarEngine, SearchQueryEngine {
        func focusSearchEdit(_ edit: TermEditFfi) {}
        func focusSearchPopover(_ kind: FilterKindFfi) {}
        func focusBarTyped(_ text: String) {}
        func focusBarRun(_ token: UInt64) {}
        func focusBarTab() -> Bool { true }
        func invoke(_ id: String) {}
        func binding(for command: String) -> String? { nil }
        func focusSearchForget(_ token: UInt64) {}
        func focusSearchShowAll() {}
        func focusSearchHighlighted(_ token: UInt64) {}
        func focusSearchExclude(_ token: UInt64) {}
    }

    private struct Anchor: NSViewRepresentable {
        let view: NSView
        func makeNSView(context: Context) -> NSView { view }
        func updateNSView(_ view: NSView, context: Context) {}
    }

    @Test func theFromPickerFitsWhenCentredOnItsActualButton() throws {
        let query = SearchQueryModel(engine: BarEngine())
        let buttons: [(FilterKindFfi, String)] = [
            (.from, "From"), (.to, "To"), (.date, "Date"), (.anywhere, "Anywhere"), (.label, "Label"),
            (.attachment, "Attachment"), (.hasAction, "Has action"), (.unread, "Unread"),
        ]
        query.apply(.focusQuery(view: QueryViewFfi(
            chips: [], words: "atlas", hint: "", hintKey: nil, ringed: false,
            buttons: buttons.map { FilterButtonFfi(kind: $0, label: $1, applied: false, open: false, key: nil) })))
        let anchor = NSView()
        let tabs: [(ResultsTabFfi, String)] = [
            (.conversations, "Threads"), (.files, "Files"), (.people, "People"), (.events, "Events"),
        ]
        let bar = FilterBarView(
            query: query,
            tabs: tabs.map { TabFfi(tab: $0, label: $1, count: "49", selected: $0 == .conversations, key: nil) },
            order: .bestMatch, words: Self.words, pickTab: { _ in }, pickOrder: { _ in },
            anchor: { $0 == .from ? AnyView(Anchor(view: anchor)) : AnyView(EmptyView()) })
        let host = NSHostingView(rootView: bar)
        host.sizingOptions = []
        for width: CGFloat in [800, 1440, 1024] {
            host.frame = NSRect(x: 0, y: 0, width: width, height: 100)
            host.layoutSubtreeIfNeeded()
            try #require(anchor.isDescendant(of: host))
            let centre = host.convert(anchor.bounds, from: anchor).midX
            #expect(centre - FilterPopoverMetrics.listWidth / 2 >= 16)
            #expect(centre + FilterPopoverMetrics.listWidth / 2 <= width - 16)
        }
    }

    @Test func theToolbarFieldIsAComboboxThatSaysWhetherItsListIsOpen() {
        let box = ToolbarSearchBox()
        #expect(box.field.accessibilityRole() == .comboBox)
        #expect(box.field.accessibilityLabel() == Self.words.queryLabel)
        #expect(box.field.isAccessibilityExpanded() == false)
        box.open(true, windowWidth: 1200)
        #expect(box.field.isAccessibilityExpanded() == true)
        box.open(false, windowWidth: 1200)
        #expect(box.field.isAccessibilityExpanded() == false)
    }

    @Test func theResultsQueryIsAComboboxToo() {
        let field = ChipQueryField(frame: NSRect(x: 0, y: 0, width: 400, height: 34))
        #expect(field.accessibilityRole() == .comboBox)
        #expect(field.accessibilityLabel() == Self.words.queryLabel)
    }

    @Test func theSuggestionsPanelIsAListNamedByRust() {
        let panel = CommandBarPanel(model: CommandBarModel(engine: BarEngine()), saveCap: { nil })
        #expect(panel.listAccessibilityRole == .list)
        #expect(panel.listAccessibilityLabel == Self.words.suggestionsLabel)
    }

    @Test func theResultsAreATableAndTheFilesAGridNamedByRust() {
        let results = ResultsTable(model: ResultsModel(engine: FilesGridTests.Engine()))
        #expect(results.tableView.accessibilityLabel() == Self.words.resultsLabel)
        let files = FilesGrid(model: ResultsModel(engine: FilesGridTests.Engine()))
        #expect(files.collectionView.accessibilityLabel() == Self.words.filesLabel)
    }
}
