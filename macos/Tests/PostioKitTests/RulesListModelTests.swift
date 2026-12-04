import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct RulesListModelTests {
    final class Engine: RulesListEngine {
        var points: [UInt32] = []
        var invoked: [String] = []
        func focusRulesPoint(_ index: UInt32) { points.append(index) }
        func invoke(_ id: String) { invoked.append(id) }
        func binding(for command: String) -> String? { command == "back" ? "escape" : nil }
    }

    static func view(cursor: UInt32? = 0) -> RulesListFfi {
        RulesListFfi(
            title: "Digest rules", subtitle: "Held mail skips the inbox", count: "1 rule",
            empty: nil, emptyHint: nil,
            rows: [
                RuleRowFfi(
                    name: "Newsletters", matches: "from:news@example.com", when: "Daily, 09:00",
                    next: "next Sun 27 Sep 09:00", holds: "holds 4")
            ],
            cursor: cursor,
            buttons: [
                RuleButtonFfi(command: "open_message", label: "Edit", key: "return"),
                RuleButtonFfi(command: "delete", label: "Remove", key: "#"),
            ],
            footer: [FocusHintFfi(key: "escape", label: "inbox")])
    }

    @Test func theControllersListIsDrawnAndGoesWhenItSaysSo() {
        let engine = Engine()
        let model = RulesListModel(engine: engine)
        #expect(model.apply(.focusRulesList(view: Self.view())))
        #expect(model.isOpen)
        #expect(model.view?.rows.map(\.name) == ["Newsletters"])
        #expect(model.apply(.focusRulesList(view: nil)))
        #expect(!model.isOpen)
        #expect(!model.apply(.focusPlacesChanged))
    }

    @Test func aRowsButtonPointsAtItsRowThenRunsItsCommand() {
        let engine = Engine()
        let model = RulesListModel(engine: engine)
        model.apply(.focusRulesList(view: Self.view()))
        model.press(row: 0, command: "delete")
        #expect(engine.points == [0])
        #expect(engine.invoked == ["delete"])
        #expect(model.footer.map(\.cap) == [KeyCapSpelling.cap("escape")])
    }
}
