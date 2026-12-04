import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct FormatPickerModelTests {
    final class Engine: FormatPickerEngine {
        var view: FormatPickerViewFfi
        var asked: [String] = []

        init(view: FormatPickerViewFfi) { self.view = view }

        func formatPicker(filter: String) -> FormatPickerViewFfi {
            asked.append(filter)
            guard !filter.isEmpty else { return view }
            let groups = view.groups.map { group in
                FormatGroupFfi(
                    title: group.title,
                    rows: group.rows.filter { $0.title.lowercased().contains(filter) })
            }.filter { !$0.rows.isEmpty }
            return FormatPickerViewFfi(
                title: view.title, actsOn: view.actsOn, groups: groups,
                empty: groups.isEmpty ? "No formatting called \u{201c}\(filter)\u{201d}" : nil)
        }
    }

    static func row(
        _ command: String, _ title: String, sequence: String? = nil, inForce: Bool = false,
        unavailable: String? = nil
    ) -> FormatRowFfi {
        FormatRowFfi(
            command: command, title: title, sequence: sequence, inForce: inForce,
            unavailable: unavailable)
    }

    static let text = FormatGroupFfi(
        title: "Text",
        rows: [row("bold", "Bold", sequence: "**text**"), row("italic", "Italic")])
    static let paragraph = FormatGroupFfi(
        title: "Paragraph",
        rows: [row("normal_text", "Normal text")] + (1...6).map { row("heading_\($0)", "Heading \($0)") })

    private func model(
        groups: [FormatGroupFfi] = [text, paragraph], actsOn: String = "Paragraph"
    ) -> (FormatPickerModel, Engine) {
        let engine = Engine(
            view: FormatPickerViewFfi(title: "Formatting", actsOn: actsOn, groups: groups, empty: nil))
        return (FormatPickerModel(engine: engine), engine)
    }

    @Test func openReadsTheCaretAndStartsOnTheFirstRow() {
        let (picker, engine) = model()
        picker.open()
        #expect(picker.title == "Formatting")
        #expect(picker.actsOn == "Paragraph")
        #expect(picker.groups.map(\.title) == ["Text", "Paragraph"])
        #expect(picker.highlighted == 0)
        #expect(engine.asked == [""])
    }

    @Test func typingAsksTheEngineAgainWithTheFilter() {
        let (picker, engine) = model()
        picker.open()
        picker.typed("bo")
        #expect(engine.asked == ["", "bo"])
        #expect(picker.rows.map(\.command) == ["bold"])
        #expect(picker.empty == nil)

        picker.typed("zzz")
        #expect(picker.rows.isEmpty)
        #expect(picker.empty != nil)
        #expect(picker.highlighted == nil)
    }

    @Test func confirmRunsTheHighlightedRowAndCloses() {
        let (picker, _) = model()
        picker.open()
        #expect(picker.confirm() == "bold")
        #expect(!picker.isOpen)
        #expect(picker.rows.isEmpty)
    }

    @Test func anUnavailableRowConfirmsToNothingAndStaysOpen() {
        let unavailable = FormatGroupFfi(
            title: "Text",
            rows: [Self.row("bold", "Bold", unavailable: "The quoted message is kept as it was sent")])
        let (picker, _) = model(groups: [unavailable])
        picker.open()
        #expect(picker.confirm() == nil)
        #expect(picker.isOpen, "nothing to run leaves the picker up")
    }

    @Test func aClickChoosesItsOwnRow() {
        let (picker, _) = model()
        picker.open()
        #expect(picker.choose(2) == "normal_text")
        #expect(!picker.isOpen)
    }

    @Test func arrowsMoveAcrossGroupBoundaries() {
        let (picker, _) = model()
        picker.open()
        #expect(picker.rows[0].command == "bold")
        picker.move(by: 1)
        #expect(picker.rows[picker.highlighted!].command == "italic")
        picker.move(by: 1)
        #expect(picker.rows[picker.highlighted!].command == "normal_text", "the next group follows")
    }

    @Test func numbersZeroToSixChooseByIdentityOnlyWithAnEmptyField() {
        let (picker, _) = model()
        picker.open()
        #expect(picker.chooseNumber(0) == "normal_text")
        picker.open()
        #expect(picker.chooseNumber(3) == "heading_3")
        picker.open()
        picker.typed("bo")
        #expect(picker.chooseNumber(3) == nil, "typing blocks the number keys")
        #expect(picker.isOpen)
    }

    @Test func numberedChoiceRefusesAnUnavailableRowToo() {
        let paragraph = FormatGroupFfi(
            title: "Paragraph",
            rows: [Self.row("normal_text", "Normal text", unavailable: "A table cell holds one line of text")])
        let (picker, _) = model(groups: [paragraph])
        picker.open()
        #expect(picker.chooseNumber(0) == nil)
        #expect(picker.isOpen)
    }

    @Test func confirmingCallsClosedOnceAndRefusingDoesNot() {
        let (picker, _) = model()
        var closes = 0
        picker.closed = { closes += 1 }
        picker.open()
        #expect(picker.confirm() != nil)
        #expect(closes == 1)

        picker.open()
        picker.close()
        #expect(closes == 2)
        picker.close()
        #expect(closes == 2, "closing twice tells the popover once")
    }

    @Test func closingForgetsWhatWasTypedAndShown() {
        let (picker, _) = model()
        picker.open()
        picker.typed("bo")
        picker.close()
        #expect(!picker.isOpen)
        #expect(picker.typed.isEmpty)
        #expect(picker.groups.isEmpty)
        #expect(picker.highlighted == nil)
    }

    @Test func theCapComesFromWhoeverIsInjectedNeverTheModelItself() {
        let engine = Engine(
            view: FormatPickerViewFfi(title: "Formatting", actsOn: "Paragraph", groups: [Self.text], empty: nil))
        let picker = FormatPickerModel(engine: engine, keyCap: { $0 == "bold" ? "\u{2318}B" : nil })
        #expect(picker.cap(for: "bold") == "\u{2318}B")
        #expect(picker.cap(for: "italic") == nil)
    }
}
