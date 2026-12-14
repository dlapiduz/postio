import Foundation
import PostioFFI
import SwiftUI
import Testing

@testable import PostioKit

@MainActor
struct SearchQuerySyncTests {
    final class Engine: SearchQueryEngine {
        var edits: [TermEditFfi] = []
        var opened: [FilterKindFfi] = []
        func focusSearchEdit(_ edit: TermEditFfi) { edits.append(edit) }
        func focusSearchPopover(_ kind: FilterKindFfi) { opened.append(kind) }
    }

    static func button(_ kind: FilterKindFfi, _ label: String, applied: Bool = false) -> FilterButtonFfi {
        FilterButtonFfi(kind: kind, label: label, applied: applied, open: false, key: nil)
    }

    static func buttons(_ applied: [FilterKindFfi: String] = [:]) -> [FilterButtonFfi] {
        let plain: [(FilterKindFfi, String)] = [
            (.from, "From"), (.to, "To"), (.date, "Date"), (.anywhere, "Anywhere"), (.label, "Label"),
            (.attachment, "Attachment"), (.hasAction, "Has action"), (.unread, "Unread"),
        ]
        return plain.map { kind, label in
            button(kind, applied[kind] ?? label, applied: applied[kind] != nil)
        }
    }

    static func chip(_ token: UInt32, _ op: String, _ value: String, excluded: Bool = false) -> QueryChipFfi {
        QueryChipFfi(token: token, operator: op, value: value, excluded: excluded, focused: false)
    }

    static func query(_ chips: [QueryChipFfi], words: String = "atlas budget", applied: [FilterKindFfi: String] = [:])
        -> UiEvent
    {
        .focusQuery(
            view: QueryViewFfi(
                chips: chips, words: words, hint: "/ to edit", hintKey: nil, ringed: false, buttons: buttons(applied)))
    }

    static func applied(_ model: SearchQueryModel, _ kind: FilterKindFfi) -> SearchQueryModel.Button? {
        model.buttons.first { $0.kind == kind }
    }

    @Test func narrowResultsReflowAllFiltersUnderTheTabs() {
        let query = SearchQueryModel(engine: Engine())
        query.apply(Self.query([]))
        let labels: [(ResultsTabFfi, String)] = [
            (.conversations, "Threads"), (.files, "Files"), (.people, "People"), (.events, "Events"),
        ]
        let tabs = labels.map { TabFfi(tab: $0.0, label: $0.1, count: "12", selected: $0.0 == .conversations, key: nil) }
        let bar = FilterBarView(
            query: query, tabs: tabs, order: .bestMatch, words: focusSearchWords(),
            pickTab: { _ in }, pickOrder: { _ in })
        let wide = measured(bar, width: 1440)
        #expect(wide.height <= 48)
        let narrow = measured(bar, width: 800)
        #expect(narrow.width <= 800)
        #expect(narrow.height >= wide.height + 26)
        var filters = Self.buttons([.from: "From: Ada Moreno"])
        for (index, key) in ["alt+f", "alt+t", "alt+d", "alt+w", "alt+l"].enumerated() {
            filters[index].key = key
        }
        query.apply(.focusQuery(view: QueryViewFfi(
            chips: [Self.chip(3, "from:", "ada")], words: "atlas", hint: "/ to edit",
            hintKey: nil, ringed: false, buttons: filters)))
        let applied = measured(bar, width: 800)
        #expect(applied.width <= 800)
        #expect(applied.height == narrow.height)
    }

    @Test func tappingAttachmentSendsItsToggle() {
        let engine = Engine()
        let model = SearchQueryModel(engine: engine)
        model.apply(Self.query([]))

        model.tap(.attachment)

        #expect(engine.edits == [.toggle(field: "has", value: "attachment")])
    }

    @Test func theNextQueryShowsTheChipAndTheSolidButton() {
        let model = SearchQueryModel(engine: Engine())
        model.apply(Self.query([]))
        #expect(Self.applied(model, .attachment)?.applied == false)

        let change = model.apply(Self.query(
            [Self.chip(7, "has:", "attachment")], applied: [.attachment: "Attachment"]))

        #expect(change == .query)
        #expect(model.chips.map(\.id) == [7])
        #expect(model.chips.first?.op == "has:")
        #expect(model.chips.first?.value == "attachment")
        #expect(Self.applied(model, .attachment)?.applied == true)
        #expect(model.words == "atlas budget")
    }

    @Test func removingAChipSendsItsTokenAndTheButtonGoesBackToOutline() {
        let engine = Engine()
        let model = SearchQueryModel(engine: engine)
        model.apply(Self.query([Self.chip(7, "has:", "attachment")], applied: [.attachment: "Attachment"]))

        model.remove(7)
        #expect(engine.edits == [.remove(token: 7)])

        model.apply(Self.query([]))
        #expect(model.chips.isEmpty)
        #expect(Self.applied(model, .attachment)?.applied == false)
    }

    @Test func aTypedFromArrivingFromRustMakesFromSolidWithItsLabel() {
        let model = SearchQueryModel(engine: Engine())
        model.apply(Self.query([]))

        model.apply(Self.query([Self.chip(3, "from:", "ada")], words: "", applied: [.from: "From: Ada Moreno"]))

        let from = Self.applied(model, .from)
        #expect(from?.applied == true)
        #expect(from?.label == "From: Ada Moreno")
        #expect(model.words.isEmpty)
    }

    @Test func swiftNeverBuildsQueryText() {
        let engine = Engine()
        let model = SearchQueryModel(engine: engine)
        model.apply(Self.query([Self.chip(3, "from:", "ada"), Self.chip(4, "is:", "unread")]))

        for kind in [FilterKindFfi.attachment, .hasAction, .unread] { model.tap(kind) }
        model.remove(3)
        model.clearFilters()

        for edit in engine.edits {
            switch edit {
            case let .toggle(field, value), let .add(field, value, _):
                #expect(!field.contains(":") && !field.contains(" "))
                #expect(!value.contains(":"))
            case .remove, .setMonths, .clearFilters:
                break
            }
        }
        #expect(engine.edits == [
            .toggle(field: "has", value: "attachment"),
            .toggle(field: "has", value: "action"),
            .toggle(field: "is", value: "unread"),
            .remove(token: 3),
            .clearFilters,
        ])
    }

    @Test func aPopoverButtonAsksForItsPopoverAndEditsNothing() {
        let engine = Engine()
        let model = SearchQueryModel(engine: engine)
        model.apply(Self.query([]))

        for kind in [FilterKindFfi.from, .to, .date, .anywhere, .label] { model.tap(kind) }

        #expect(engine.edits.isEmpty)
        #expect(engine.opened == [.from, .to, .date, .anywhere, .label])
    }

    @Test func aHintWithAKeySpellsTheKeyAsItsCap() {
        let model = SearchQueryModel(engine: Engine())
        model.apply(
            .focusQuery(
                view: QueryViewFfi(
                    chips: [], words: "", hint: "clears filters", hintKey: "cmd+BackSpace", ringed: true,
                    buttons: Self.buttons())))
        #expect(model.hint == "⌘⌫ clears filters")
        #expect(model.ringed)
        model.apply(Self.query([]))
        #expect(model.hint == "/ to edit")
        #expect(!model.ringed)
    }

    @Test func leavingTheResultsForgetsTheQuery() {
        let model = SearchQueryModel(engine: Engine())
        model.apply(Self.query([Self.chip(3, "from:", "ada")]))

        #expect(model.apply(.focusLeaveResults) == .query)
        #expect(model.chips.isEmpty)
        #expect(model.buttons.isEmpty)
        #expect(model.words.isEmpty)
    }
}
