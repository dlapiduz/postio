import AppKit
import PostioFFI
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite struct NativeComposeTextViewTests {
    @Test func theComposerOffersWritingToolsInFull() {
        guard #available(macOS 15.0, *) else { return }
        #expect(NativeComposeTextView(frame: .zero).writingToolsBehavior == .complete)
    }

    private func view(_ html: String) -> (NativeComposeTextView, ComposeSurfaceModel) {
        let draft = DraftFfi(
            id: 4, account: 1, kind: .new, from: "Ada <ada@example.com>", to: "", cc: "", bcc: "",
            subject: "", body: "", bodyHtml: html, rich: true, inReplyTo: nil, path: "/tmp/postio",
            attachments: [])
        let surface = ComposeSurfaceModel(model: ComposeModel(id: 4, draft: draft))
        let text = NativeComposeTextView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
        text.surface = surface
        text.pasteboard = NSPasteboard(name: .init("postio.test.\(UUID().uuidString)"))
        surface.storage = text
        surface.load(html)
        text.setSelectedRange(NSRange(location: (text.string as NSString).length, length: 0))
        return (text, surface)
    }

    private func type(_ text: String, into view: NSTextView) {
        view.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
    }

    @Test func typingAndReturnAreEditsOfTheDocument() {
        let (text, surface) = view("<p>one</p>")
        text.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        type("- two", into: text)
        #expect(surface.doc.html().contains("<ul>"))
        #expect(text.string == surface.doc.text())
    }

    @Test func markedTextStaysOutOfTheDocumentUntilItsCommit() {
        let (text, surface) = view("<ul><li><p>a</p></li></ul>")
        let before = surface.doc.html()
        let none = NSRange(location: NSNotFound, length: 0)
        text.setMarkedText("に", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        text.setMarkedText("にほん", selectedRange: NSRange(location: 3, length: 0), replacementRange: none)
        #expect(text.string.hasSuffix("aにほん"), "AppKit draws the composition")
        #expect(surface.doc.html() == before)
        type("日本語", into: text)
        #expect(!text.hasMarkedText())
        #expect(text.string == surface.doc.text(), "view \(text.string.debugDescription) doc \(surface.doc.text().debugDescription)")
        #expect(surface.doc.text().hasSuffix("a日本語"))
    }

    @Test func aCancelledCompositionLeavesNothing() {
        let (text, surface) = view("<p>a</p>")
        let none = NSRange(location: NSNotFound, length: 0)
        text.setMarkedText("に", selectedRange: NSRange(location: 1, length: 0), replacementRange: none)
        text.setMarkedText("", selectedRange: NSRange(location: 0, length: 0), replacementRange: none)
        #expect(text.string == surface.doc.text())
        type("b", into: text)
        #expect(surface.doc.text() == "ab")
    }

    @Test func focusLeavingMidCompositionKeepsWhatWasComposedOnce() {
        let (text, surface) = view("<p>a</p>")
        let none = NSRange(location: NSNotFound, length: 0)
        text.setMarkedText("にほん", selectedRange: NSRange(location: 3, length: 0), replacementRange: none)
        text.unmarkText()
        #expect(surface.doc.text() == "aにほん")
        #expect(text.string == surface.doc.text())
    }

    @Test func aSubstitutionOverARangeIsAskedOfTheDocument() {
        let (text, surface) = view("<p>teh cat</p>")
        text.insertText("the", replacementRange: NSRange(location: 0, length: 3))
        #expect(surface.doc.text() == "the cat")
        #expect(text.shouldChangeText(in: NSRange(location: 3, length: 4), replacementString: "") == false)
        #expect(surface.doc.text() == "the")
        #expect(text.string == "the")
    }

    @Test func tabOutsideAListLeavesTheTextAlone() {
        let (text, surface) = view("<p>plain</p>")
        text.doCommand(by: #selector(NSResponder.insertTab(_:)))
        #expect(surface.doc.text() == "plain")
        #expect(text.string == "plain")
    }

    @Test func copyCarriesMarkupAndTextAndPasteNarrowsThroughTheDocument() {
        let (text, surface) = view("<p><b>bold</b> plain</p>")
        text.setSelectedRange(NSRange(location: 0, length: 4))
        text.copy(nil)
        #expect(text.pasteboard.string(forType: .html)?.contains("<strong>bold</strong>") == true)
        #expect(text.pasteboard.string(forType: .string) == "bold")
        text.setSelectedRange(NSRange(location: 10, length: 0))
        text.pasteboard.clearContents()
        text.pasteboard.setString("one\ntwo", forType: .string)
        text.paste(nil)
        #expect(surface.doc.text() == "bold plainone\ntwo")
        #expect(text.string == surface.doc.text())
    }

    @Test func undoIsTheDocumentsAndTheMenuItemKnowsWhenThereIsNone() {
        let (text, surface) = view("<p></p>")
        let item = NSMenuItem(title: "Undo", action: #selector(NativeComposeTextView.undo(_:)), keyEquivalent: "")
        #expect(!text.validateUserInterfaceItem(item))
        type("word", into: text)
        #expect(text.validateUserInterfaceItem(item))
        text.undo(nil)
        #expect(surface.doc.text() == "")
        #expect(text.string == "")
    }

    @Test func headingsAndBoldAreDrawnFromTheDocument() {
        let (text, _) = view("<h1>Plan</h1><p><b>bold</b></p>")
        let storage = text.textStorage!
        let heading = storage.attribute(.font, at: 0, effectiveRange: nil) as? NSFont
        let bold = storage.attribute(.font, at: 5, effectiveRange: nil) as? NSFont
        #expect((heading?.pointSize ?? 0) > ComposeTextStyle.size)
        #expect(bold.map { NSFontManager.shared.traits(of: $0).contains(.boldFontMask) } == true)
    }
}
