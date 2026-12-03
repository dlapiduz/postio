import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct ShortcutsSettingsModelTests {
    final class Engine: ShortcutsEngine {
        var rows: [ShortcutRowFfi]
        var verdict: ShortcutVerdictFfi = .free
        var queries: [String] = []
        var assigned: [(command: String, binding: String)] = []
        var resets: [String] = []
        var resetAllCount = 0

        init(rows: [ShortcutRowFfi]) { self.rows = rows }

        func shortcuts(query: String) -> [ShortcutSectionFfi] {
            queries.append(query)
            let filtered = query.isEmpty ? rows : rows.filter { $0.title.lowercased().contains(query.lowercased()) }
            return filtered.isEmpty ? [] : [ShortcutSectionFfi(title: "Move and select", rows: filtered)]
        }

        func checkShortcut(command: String, binding: String) -> ShortcutVerdictFfi { verdict }

        func assignShortcut(command: String, binding: String) {
            assigned.append((command, binding))
            set(command, keys: [binding], changed: true)
        }

        func resetShortcut(command: String) {
            resets.append(command)
            set(command, keys: ["j"], changed: false)
        }

        func resetAllShortcuts() {
            resetAllCount += 1
            rows = rows.map { ShortcutRowFfi(command: $0.command, title: $0.title, keys: ["j"], changed: false) }
        }

        private func set(_ command: String, keys: [String], changed: Bool) {
            guard let index = rows.firstIndex(where: { $0.command == command }) else { return }
            rows[index] = ShortcutRowFfi(command: command, title: rows[index].title, keys: keys, changed: changed)
        }
    }

    static func row(_ command: String, _ title: String, keys: [String] = ["j"], changed: Bool = false) -> ShortcutRowFfi {
        ShortcutRowFfi(command: command, title: title, keys: keys, changed: changed)
    }

    private func model(rows: [ShortcutRowFfi]? = nil) -> (ShortcutsSettingsModel, Engine) {
        let engine = Engine(rows: rows ?? [Self.row("next_message", "Next message"), Self.row("archive", "Archive")])
        return (ShortcutsSettingsModel(engine: engine), engine)
    }

    private func character(_ text: String) -> KeyEvent.Reduced {
        KeyEvent.Reduced(
            character: text, name: nil,
            modifiers: ModifiersFfi(control: false, option: false, shift: false, command: false))
    }

    private func named(_ name: String) -> KeyEvent.Reduced {
        KeyEvent.Reduced(
            character: nil, name: name,
            modifiers: ModifiersFfi(control: false, option: false, shift: false, command: false))
    }

    @Test func openingReadsTheEngineAndTypingFilters() {
        let (shortcuts, engine) = model()
        #expect(shortcuts.sections.flatMap(\.rows).map(\.title) == ["Next message", "Archive"])
        shortcuts.typed("archiv")
        #expect(engine.queries == ["", "archiv"])
        #expect(shortcuts.sections.flatMap(\.rows).map(\.title) == ["Archive"])
    }

    @Test func twoPressesRecordASequenceAndAFreeBindingIsAssignedAtOnce() {
        let (shortcuts, engine) = model()
        engine.verdict = .free
        shortcuts.startCapture("next_message")
        #expect(shortcuts.capturing == "next_message")

        #expect(shortcuts.press(character("g")))
        #expect(shortcuts.note?.command == "next_message")

        #expect(shortcuts.press(character("i")))
        #expect(shortcuts.capturing == nil, "resolved, so no row is still recording")
        #expect(shortcuts.note == nil)
        #expect(engine.assigned.map(\.binding) == ["g i"])
    }

    @Test func aTakenBindingAsksAndMoveAssignsTheQuestionsBinding() {
        let (shortcuts, engine) = model()
        engine.verdict = .taken(holder: "archive", question: "j is used by Archive. Move j to Next message?")
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("j"))
        _ = shortcuts.press(named("return"))

        guard case .ask(let binding, let question) = shortcuts.note?.kind else {
            Issue.record("expected an ask note")
            return
        }
        #expect(binding == "j")
        #expect(question.contains("Archive"))
        #expect(engine.assigned.isEmpty, "asking is not assigning")

        #expect(shortcuts.press(named("return")), "Return is the ask's own key, not the window's")
        #expect(engine.assigned.map(\.command) == ["next_message"])
        #expect(engine.assigned.map(\.binding) == ["j"])
        #expect(shortcuts.note == nil)
    }

    @Test func escapeWhileAskingCancelsItWithoutAssigning() {
        let (shortcuts, engine) = model()
        engine.verdict = .taken(holder: "archive", question: "taken")
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("j"))
        _ = shortcuts.press(named("return"))

        #expect(shortcuts.press(named("escape")))
        #expect(shortcuts.note == nil)
        #expect(engine.assigned.isEmpty)
    }

    @Test func aKeyThatIsNeitherRecordingNorBeingAskedIsNotClaimed() {
        let (shortcuts, _) = model()
        #expect(!shortcuts.press(character("g")))
    }

    @Test func cancelAskLeavesTheBindingUnassigned() {
        let (shortcuts, engine) = model()
        engine.verdict = .taken(holder: "archive", question: "taken")
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("j"))
        _ = shortcuts.press(named("return"))
        shortcuts.cancelAsk()
        #expect(shortcuts.note == nil)
        #expect(engine.assigned.isEmpty)
    }

    @Test func anInvalidBindingShowsItsReasonAndStopsRecording() {
        let (shortcuts, engine) = model()
        engine.verdict = .invalid(reason: "it is empty")
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("g"))
        _ = shortcuts.press(named("return"))
        guard case .invalid(let reason) = shortcuts.note?.kind else {
            Issue.record("expected an invalid note")
            return
        }
        #expect(reason == "it is empty")
        #expect(shortcuts.capturing == nil)
    }

    @Test func escapeCancelsARecordingWithNoNote() {
        let (shortcuts, engine) = model()
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("g"))
        #expect(shortcuts.press(KeyEvent.Reduced(
            character: nil, name: "escape",
            modifiers: ModifiersFfi(control: false, option: false, shift: false, command: false))))
        #expect(shortcuts.capturing == nil)
        #expect(shortcuts.note == nil)
        #expect(engine.assigned.isEmpty)
    }

    @Test func startingCaptureOnTheSameRowTwiceCancelsIt() {
        let (shortcuts, _) = model()
        shortcuts.startCapture("next_message")
        shortcuts.startCapture("next_message")
        #expect(shortcuts.capturing == nil)
    }

    @Test func startingCaptureOnAnotherRowReplacesTheFirst() {
        let (shortcuts, _) = model()
        shortcuts.startCapture("next_message")
        shortcuts.startCapture("archive")
        #expect(shortcuts.capturing == "archive")
    }

    @Test func resettingACommandAsksTheEngineAndRefreshes() {
        let (shortcuts, engine) = model(rows: [Self.row("next_message", "Next message", keys: ["n"], changed: true)])
        shortcuts.reset("next_message")
        #expect(engine.resets == ["next_message"])
        #expect(shortcuts.sections.flatMap(\.rows).first?.changed == false)
    }

    @Test func resetAllAsksTheEngineAndClearsAnyNote() {
        let (shortcuts, engine) = model()
        engine.verdict = .taken(holder: "archive", question: "taken")
        shortcuts.startCapture("next_message")
        _ = shortcuts.press(character("j"))
        _ = shortcuts.press(named("return"))
        #expect(shortcuts.note != nil)

        shortcuts.resetAll()
        #expect(engine.resetAllCount == 1)
        #expect(shortcuts.note == nil)
    }
}
