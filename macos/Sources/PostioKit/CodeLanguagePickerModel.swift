import Foundation
import Observation
import PostioFFI

@MainActor
public protocol CodeLanguageEngine: AnyObject {
    func codeLanguageAtCaret() -> CodeBlockFfi?
    func setCodeLanguage(_ language: String?) -> Bool
}

extension ComposeSurfaceModel: CodeLanguageEngine {}

/// Recency lives here, not the document: a fresh window starts with no names typed yet.
@MainActor
@Observable
public final class CodeLanguagePickerModel {
    private static let cap = 4

    public private(set) var isOpen = false
    public private(set) var typed = ""
    public private(set) var rows: [String] = []
    public private(set) var highlighted: Int?
    public private(set) var refusal: String?

    @ObservationIgnored private var recent: [String] = []
    @ObservationIgnored private let engine: CodeLanguageEngine
    public let words: CodeLanguageWordsFfi
    /// The toolkit's popover closes itself through this; `close()` runs from either side.
    @ObservationIgnored public var closed: (() -> Void)?

    public init(engine: CodeLanguageEngine, words: CodeLanguageWordsFfi = codeLanguageWords()) {
        self.engine = engine
        self.words = words
    }

    @discardableResult
    public func open() -> Bool {
        guard engine.codeLanguageAtCaret() != nil else {
            refusal = words.notInACodeBlock
            return false
        }
        isOpen = true
        typed = ""
        refusal = nil
        show()
        return true
    }

    public func close() {
        let was = isOpen
        isOpen = false
        typed = ""
        rows = []
        highlighted = nil
        refusal = nil
        if was { closed?() }
    }

    public func typed(_ text: String) {
        guard isOpen, text != typed else { return }
        typed = text
        refusal = nil
        show()
    }

    public func move(by delta: Int) {
        guard isOpen, !rows.isEmpty else { return }
        let next: Int
        if let highlighted {
            next = min(max(highlighted + delta, 0), rows.count - 1)
        } else {
            next = delta > 0 ? 0 : rows.count - 1
        }
        highlighted = next
    }

    /// `1`–`4` while the field is empty: the shown row in that position, as the contract spells.
    public func chooseNumber(_ number: Int) {
        guard isOpen, typed.isEmpty, rows.indices.contains(number - 1) else { return }
        apply(rows[number - 1])
    }

    public func choose(_ index: Int) {
        guard isOpen, rows.indices.contains(index) else { return }
        highlighted = index
        apply(rows[index])
    }

    @discardableResult
    public func confirm() -> Bool {
        guard isOpen else { return false }
        if let highlighted, rows.indices.contains(highlighted) {
            return apply(rows[highlighted])
        }
        let text = typed.trimmingCharacters(in: .whitespaces)
        return apply(text.isEmpty ? nil : text)
    }

    private func show() {
        let filter = typed.trimmingCharacters(in: .whitespaces).lowercased()
        rows = recent.filter { filter.isEmpty || $0.lowercased().hasPrefix(filter) }
        highlighted = rows.isEmpty ? nil : 0
    }

    @discardableResult
    private func apply(_ language: String?) -> Bool {
        guard engine.setCodeLanguage(language) else {
            refusal = words.refused
            return false
        }
        if let language {
            recent.removeAll { $0 == language }
            recent.insert(language, at: 0)
            recent = Array(recent.prefix(Self.cap))
        }
        close()
        return true
    }
}
