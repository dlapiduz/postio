import Foundation
import PostioFFI

/// The text a native surface shows: `NSTextStorage` on the Mac, a string in tests.
@MainActor
public protocol ComposeStorage: AnyObject {
    func write(_ text: String, over range: NSRange)
    func restyle(_ range: NSRange, runs: [EditorRunFfi], lines: [EditorLineFfi])
    func place(_ range: NSRange)
}

/// A native composer surface's half that decides nothing: it hands each input to `EditorDoc` and
/// writes back what the document answers (spec 015). The storage is written by these patches
/// alone, while `writing` is set, so the view can tell them from a person's typing.
@MainActor
public final class ComposeSurfaceModel {
    public let doc: any EditorDocProtocol
    public weak var storage: (any ComposeStorage)?
    public var model: ComposeModel {
        didSet { lendSelection() }
    }
    public private(set) var writing = false
    public private(set) var composing = false
    public private(set) var canUndo = false
    public private(set) var canRedo = false

    public init(model: ComposeModel, doc: any EditorDocProtocol = EditorDoc()) {
        self.model = model
        self.doc = doc
        lendSelection()
    }

    private func lendSelection() {
        model.selectionReader = { [weak self] in self?.doc.selectedText() }
        model.imageRemover = { [weak self] in self?.removeImage(contentId: $0) }
    }

    public func insertSuggestion(_ paragraphs: [String], replacing: ReplacingFfi) {
        apply(doc.insertSuggestion(paragraphs: paragraphs, replacing: replacing))
    }

    public func load(_ html: String) {
        composing = false
        apply(doc.load(html: html), edited: false)
    }

    public func typed(_ text: String) {
        apply(doc.typed(text: text))
    }

    public func replace(_ range: NSRange, with text: String) {
        apply(doc.replace(
            startUtf16: UInt32(range.location), endUtf16: UInt32(NSMaxRange(range)), text: text))
    }

    /// False when the view should run the selector itself: caret movement, or Tab outside a list.
    public func perform(_ selector: String) -> Bool {
        guard let change = doc.perform(selector: selector) else { return false }
        apply(change)
        return true
    }

    /// False for a command that is not an edit of the body.
    public func command(_ id: String) -> Bool {
        guard let change = doc.command(id: id) else { return false }
        apply(change)
        return true
    }

    /// False when the address is not one a message may link to.
    public func link(_ href: String) -> Bool {
        guard let change = doc.setLink(href: href) else { return false }
        apply(change)
        return true
    }

    public func insertImage(contentId: String, alt: String) {
        guard let change = doc.insertImage(contentId: contentId, alt: alt) else { return }
        apply(change)
    }

    public func removeImage(contentId: String) {
        guard let change = doc.removeImage(contentId: contentId) else { return }
        apply(change)
    }

    public func paste(html: String) {
        apply(doc.pasteHtml(html: html))
    }

    public func paste(text: String) {
        apply(doc.pasteText(text: text))
    }

    public func pasteMarkdown(_ markdown: String) {
        apply(doc.pasteMarkdown(markdown: markdown))
    }

    public func codeLanguageAtCaret() -> CodeBlockFfi? {
        doc.codeLanguageAtCaret()
    }

    @discardableResult
    public func setCodeLanguage(_ language: String?) -> Bool {
        guard let change = doc.setCodeLanguage(language: language) else { return false }
        apply(change)
        return true
    }

    public func formatPicker(filter: String) -> FormatPickerViewFfi {
        doc.formatPicker(filter: filter)
    }

    public func tablePicker() -> FormatPickerViewFfi? {
        doc.tablePicker()
    }

    public func copy() -> EditorCopyFfi? {
        doc.copy()
    }

    public func cut() -> EditorCopyFfi? {
        guard let copied = doc.copy() else { return nil }
        _ = perform("deleteForward:")
        return copied
    }

    /// The person moved the caret. The view already shows it, so only the toolbar hears.
    public func selectionChanged(_ range: NSRange) {
        guard !writing, !composing else { return }
        let change = doc.select(
            anchorUtf16: UInt32(range.location), headUtf16: UInt32(NSMaxRange(range)))
        model.caretMarks = Set(change.active)
    }

    /// The input method's marked text sits in the storage, which then runs ahead of the document
    /// until `commitMarked` or `unmarked` takes it out.
    public func marked(_ text: String?) {
        composing = text?.isEmpty == false
        doc.setMarked(text: composing ? text : nil)
    }

    public func commitMarked(_ text: String) {
        composing = false
        apply(doc.commitMarked(text: text))
    }

    public func unmarked() {
        composing = false
        doc.setMarked(text: nil)
    }

    /// The storage's own writes that are not the document's: AppKit drawing marked text.
    public func writingNatively(_ body: () -> Void) {
        writing = true
        defer { writing = false }
        body()
    }

    public func undo() {
        apply(doc.undo())
    }

    public func redo() {
        apply(doc.redo())
    }

    public func setQuoteFolded(_ folded: Bool) {
        apply(doc.setQuoteFolded(folded: folded), edited: false)
    }

    private func apply(_ change: EditorChangeFfi, edited: Bool = true) {
        writing = true
        defer { writing = false }
        for patch in change.patches {
            storage?.write(
                patch.insert,
                over: NSRange(
                    location: Int(patch.startUtf16), length: Int(patch.endUtf16 - patch.startUtf16)))
        }
        if change.restyleEndUtf16 > change.restyleStartUtf16 {
            storage?.restyle(
                NSRange(
                    location: Int(change.restyleStartUtf16),
                    length: Int(change.restyleEndUtf16 - change.restyleStartUtf16)),
                runs: change.runs, lines: change.lines)
        }
        let anchor = Int(change.anchorUtf16)
        let head = Int(change.headUtf16)
        storage?.place(NSRange(location: min(anchor, head), length: abs(head - anchor)))
        model.caretMarks = Set(change.active)
        canUndo = change.canUndo
        canRedo = change.canRedo
        if edited, !change.patches.isEmpty {
            model.richEdited(doc.html())
        }
    }
}
