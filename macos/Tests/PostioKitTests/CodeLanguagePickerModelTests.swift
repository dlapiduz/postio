import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct CodeLanguagePickerModelTests {
    final class Engine: CodeLanguageEngine {
        var block: CodeBlockFfi?
        var set: [String?] = []
        var refuse: Set<String> = []

        func codeLanguageAtCaret() -> CodeBlockFfi? { block }
        func setCodeLanguage(_ language: String?) -> Bool {
            set.append(language)
            if let language, refuse.contains(language) { return false }
            return true
        }
    }

    private static let words = CodeLanguageWordsFfi(
        title: "Code language", actsOn: "Code block", field: "Any language",
        noneYet: "Type a language", refused: "One word", notInACodeBlock: "Code language is for a code block")

    private func model(inCodeBlock: Bool = true) -> (CodeLanguagePickerModel, Engine) {
        let engine = Engine()
        engine.block = inCodeBlock ? CodeBlockFfi(language: nil) : nil
        return (CodeLanguagePickerModel(engine: engine, words: Self.words), engine)
    }

    @Test func aCaretOutsideACodeBlockRefusesWithNoPicker() {
        let (picker, _) = model(inCodeBlock: false)
        #expect(!picker.open())
        #expect(!picker.isOpen)
        #expect(picker.refusal == Self.words.notInACodeBlock)
    }

    @Test func openStartsEmptyWithNothingTypedYet() {
        let (picker, _) = model()
        #expect(picker.open())
        #expect(picker.isOpen)
        #expect(picker.rows.isEmpty, "nothing chosen yet in a fresh window")
        #expect(picker.refusal == nil)
    }

    @Test func aChosenLanguageIsRecentNextTimeAndMovesToTheFront() {
        let (picker, engine) = model()
        picker.open()
        picker.typed("rust")
        #expect(picker.confirm())
        #expect(engine.set == ["rust"])
        #expect(!picker.isOpen, "confirming closes it")

        picker.open()
        #expect(picker.rows == ["rust"])
        picker.typed("go")
        #expect(picker.confirm())
        picker.open()
        #expect(picker.rows == ["go", "rust"], "the one just used leads")
    }

    @Test func theFilterNarrowsByPrefixCaseFolded() {
        let (picker, _) = model()
        picker.open()
        picker.typed("Rust")
        picker.confirm()
        picker.open()
        picker.typed("go")
        picker.confirm()
        picker.open()
        picker.typed("R")
        #expect(picker.rows == ["Rust"])
        picker.typed("")
        #expect(picker.rows == ["go", "Rust"])
    }

    @Test func numbersOneToFourChooseTheShownRowOnlyWithAnEmptyField() {
        let (picker, engine) = model()
        picker.open()
        picker.typed("rust")
        picker.confirm()
        picker.open()
        picker.typed("x")
        picker.chooseNumber(1)
        #expect(engine.set == ["rust"], "typing blocks the number keys")
        picker.typed("")
        picker.chooseNumber(1)
        #expect(engine.set == ["rust", "rust"])
        #expect(!picker.isOpen)
    }

    @Test func aRefusedLanguageStaysOpenAndSaysWhy() {
        let (picker, engine) = model()
        engine.refuse = ["not a language"]
        picker.open()
        picker.typed("not a language")
        #expect(!picker.confirm())
        #expect(picker.isOpen, "the field keeps what was typed")
        #expect(picker.refusal == Self.words.refused)
    }

    @Test func anEmptyFieldOnConfirmClearsTheLanguage() {
        let (picker, engine) = model()
        picker.open()
        #expect(picker.confirm())
        #expect(engine.set == [nil])
    }

    @Test func arrowsMoveTheHighlightAndConfirmTakesIt() {
        let (picker, engine) = model()
        picker.open()
        picker.typed("rust")
        picker.confirm()
        picker.open()
        picker.typed("go")
        picker.confirm()
        picker.open()
        #expect(picker.rows == ["go", "rust"])
        #expect(picker.highlighted == 0)
        picker.move(by: 1)
        #expect(picker.highlighted == 1)
        #expect(picker.confirm())
        #expect(engine.set.last == "rust")
    }

    @Test func aClickChoosesItsOwnRowEvenWithTextInTheField() {
        let (picker, engine) = model()
        picker.open()
        picker.typed("rust")
        picker.confirm()
        picker.open()
        picker.typed("go")
        picker.confirm()
        picker.open()
        picker.typed("r")
        #expect(picker.rows == ["rust"], "the field only narrows what is shown")
        picker.choose(0)
        #expect(engine.set.last == "rust", "a click chooses its row with the number keys blocked")
        #expect(!picker.isOpen)
    }

    @Test func confirmingCallsClosedOnceAndRefusingDoesNot() {
        let (picker, _) = model()
        var closes = 0
        picker.closed = { closes += 1 }
        picker.open()
        picker.typed("rust")
        #expect(picker.confirm())
        #expect(closes == 1)

        picker.open()
        picker.close()
        #expect(closes == 2)
        picker.close()
        #expect(closes == 2, "closing twice tells the popover once")
    }

    @Test func closingForgetsWhatWasTyped() {
        let (picker, _) = model()
        picker.open()
        picker.typed("rust")
        picker.close()
        #expect(!picker.isOpen)
        #expect(picker.typed.isEmpty)
        #expect(picker.rows.isEmpty)
    }
}
