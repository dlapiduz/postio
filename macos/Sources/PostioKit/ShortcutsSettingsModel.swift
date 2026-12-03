import Observation
import PostioFFI

@MainActor
public protocol ShortcutsEngine: AnyObject {
    func shortcuts(query: String) -> [ShortcutSectionFfi]
    func checkShortcut(command: String, binding: String) -> ShortcutVerdictFfi
    func assignShortcut(command: String, binding: String)
    func resetShortcut(command: String)
    func resetAllShortcuts()
}

extension SettingsStore: ShortcutsEngine {}

extension ModifiersFfi {
    fileprivate var isEmpty: Bool { !control && !option && !shift && !command }
}

/// One row records at a time; the verdict on a chord is `postio_ui::shortcuts`'s alone.
@MainActor
@Observable
public final class ShortcutsSettingsModel {
    public enum Note: Equatable {
        case second(String)
        case invalid(String)
        case ask(binding: String, question: String)
    }

    public private(set) var query = ""
    public private(set) var sections: [ShortcutSectionFfi] = []
    public private(set) var capturing: String?
    public private(set) var note: (command: String, kind: Note)?

    @ObservationIgnored private let engine: ShortcutsEngine
    @ObservationIgnored private var recorder: ShortcutRecorderFfi?

    public init(engine: ShortcutsEngine) {
        self.engine = engine
        refresh()
    }

    public func typed(_ text: String) {
        query = text
        refresh()
    }

    /// Clicking the row already recording cancels it, the way its keycap button toggles on GTK.
    public func startCapture(_ command: String) {
        if capturing == command {
            cancelCapture()
            return
        }
        capturing = command
        note = nil
        recorder = ShortcutRecorderFfi()
    }

    public func cancelCapture() {
        capturing = nil
        note = nil
        recorder = nil
    }

    /// `true` while recording or asking, whatever the key meant: nothing leaks to the window.
    @discardableResult
    public func press(_ reduced: KeyEvent.Reduced) -> Bool {
        if let command = capturing, let recorder {
            switch recorder.press(
                character: reduced.character, name: reduced.name, modifiers: reduced.modifiers
            ) {
            case .second(let first):
                note = (command, .second(first))
            case .cancelled:
                capturing = nil
                note = nil
                self.recorder = nil
            case .done(let binding):
                capturing = nil
                self.recorder = nil
                resolve(command: command, binding: binding)
            case .unrecognized:
                break
            }
            return true
        }
        if case .ask = note?.kind, reduced.modifiers.isEmpty {
            if reduced.name == "return" {
                move()
                return true
            }
            if reduced.name == "escape" {
                cancelAsk()
                return true
            }
        }
        return false
    }

    private func resolve(command: String, binding: String) {
        switch engine.checkShortcut(command: command, binding: binding) {
        case .free:
            engine.assignShortcut(command: command, binding: binding)
            note = nil
            refresh()
        case .unchanged:
            note = nil
        case .invalid(let reason):
            note = (command, .invalid(reason))
        case .taken(_, let question):
            note = (command, .ask(binding: binding, question: question))
        }
    }

    public func move() {
        guard let note, case .ask(let binding, _) = note.kind else { return }
        engine.assignShortcut(command: note.command, binding: binding)
        self.note = nil
        refresh()
    }

    public func cancelAsk() {
        note = nil
    }

    public func reset(_ command: String) {
        note = nil
        engine.resetShortcut(command: command)
        refresh()
    }

    public func resetAll() {
        note = nil
        engine.resetAllShortcuts()
        refresh()
    }

    private func refresh() {
        sections = engine.shortcuts(query: query)
    }
}
