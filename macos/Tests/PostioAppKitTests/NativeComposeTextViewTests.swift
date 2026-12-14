import AppKit
import PostioFFI
import Testing

@testable import PostioAppKit
@testable import PostioKit

@MainActor
@Suite struct NativeComposeTextViewTests {
    @Test func theComposerLeavesWritingToolsToMacOS() {
        guard #available(macOS 15.0, *) else { return }
        #expect(NativeComposeTextView(frame: .zero).writingToolsBehavior == .default)
    }

    @Test func pendingCompletionStopsNativeBodyEditsEvenBeforeSwiftUIUpdates() async {
        let (text, surface) = view("<p>before</p>")
        let initial = surface.doc.text()
        let end = NSRange(location: NSNotFound, length: 0)
        await surface.model.discard { _ in
            #expect(surface.model.isFinishing)
            text.insertText("late", replacementRange: end)
            text.pasteboard.setString("paste", forType: .string)
            text.pasteAsPlainText(nil)
            text.paste(nil)
            text.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
            _ = text.shouldChangeText(in: NSRange(location: 0, length: 1), replacementString: "x")
            text.setMarkedText("に", selectedRange: NSRange(location: 1, length: 0), replacementRange: end)
            #expect(!text.hasMarkedText())
            #expect(surface.doc.text() == initial && text.string == initial)
            return "Try again"
        }
        text.insertText(" again", replacementRange: end)
        #expect(surface.doc.text() == initial + " again")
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

    @Test func aTablesRowsShareTabStopsAlignedAsTheirColumns() {
        let (text, _) = view(
            "<table><tr><th>Item</th><th align=\"right\">Cost</th></tr>"
                + "<tr><td>Printer paper</td><td align=\"right\">12</td></tr></table>")
        let storage = try! #require(text.textStorage)
        let string = storage.string as NSString
        let header = string.range(of: "\tItem\tCost")
        let body = string.range(of: "\tPrinter paper\t12")
        let first = storage.attribute(.paragraphStyle, at: header.location, effectiveRange: nil)
            as? NSParagraphStyle
        let second = storage.attribute(.paragraphStyle, at: body.location, effectiveRange: nil)
            as? NSParagraphStyle
        #expect(first?.tabStops.map(\.alignment) == [.left, .right])
        #expect(first?.tabStops == second?.tabStops, "a column is as wide in every row")
        let paper = (storage.string as NSString).range(of: "Printer paper")
        let wide = try! #require(first?.tabStops.last?.location)
        #expect(wide > ceil(storage.attributedSubstring(from: paper).size().width), "the widest words fit")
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

    private func samplePng() -> Data {
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 4, pixelsHigh: 4, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
            bytesPerRow: 0, bitsPerPixel: 0)!
        return rep.representation(using: .png, properties: [:])!
    }

    @Test func inlineImageLoaderResolvesOffMainActorAndUpdatesAttachmentInPlace() async {
        let png = samplePng()
        let (text, surface) = view("<p>hi</p>")
        let cid = "pic-1@postio.invalid"

        final class Probe: @unchecked Sendable {
            let lock = NSLock()
            var calls = 0
            var ranOffMain = false

            func record(offMain: Bool) {
                lock.withLock {
                    calls += 1
                    ranOffMain = offMain
                }
            }

            func snapshot() -> (calls: Int, ranOffMain: Bool) {
                lock.withLock { (calls, ranOffMain) }
            }
        }
        let probe = Probe()

        var loadedSignal: CheckedContinuation<Void, Never>?
        let loader = InlineImageLoader(
            resolve: { _, _ in
                probe.record(offMain: !Thread.isMainThread)
                return png
            },
            onLoaded: { loadedCid, image in
                text.updateInlineImage(image, for: loadedCid)
                loadedSignal?.resume()
                loadedSignal = nil
            })

        text.image = { loader.image($0, draft: 4) }
        surface.insertImage(contentId: cid, alt: "Chart")
        let textBefore = text.string
        let selectionBefore = text.selectedRange()

        // Duplicate request while in flight must not trigger a second FFI call.
        #expect(loader.image(cid, draft: 4) == nil)

        await withCheckedContinuation { continuation in
            if loader.image(cid, draft: 4) != nil {
                continuation.resume()
            } else {
                loadedSignal = continuation
            }
        }

        let (calls, ranOffMain) = probe.snapshot()
        #expect(calls == 1)
        #expect(ranOffMain)
        #expect(loader.image(cid, draft: 4) != nil)
        #expect(text.string == textBefore)
        #expect(text.selectedRange() == selectionBefore)

        let storage = text.textStorage!
        var foundAttachmentImage = false
        storage.enumerateAttribute(.attachment, in: NSRange(location: 0, length: storage.length)) {
            value, _, _ in
            if let attachment = value as? NSTextAttachment, attachment.image != nil {
                foundAttachmentImage = true
            }
        }
        #expect(foundAttachmentImage)
    }

    @Test func inlineImageLoaderDiscardsStaleResolutionAfterDraftReset() async {
        let png = samplePng()
        let gate = DispatchSemaphore(value: 0)
        var delivered: [String] = []

        let loader = InlineImageLoader(
            resolve: { draftId, _ in
                if draftId == 1 {
                    gate.wait()
                    return png
                }
                return nil
            },
            onLoaded: { cid, _ in
                delivered.append(cid)
            })

        #expect(loader.image("old@postio.invalid", draft: 1) == nil)
        loader.reset(for: 2)
        gate.signal()
        try? await Task.sleep(nanoseconds: 50_000_000)

        #expect(delivered.isEmpty)
        #expect(loader.image("old@postio.invalid", draft: 2) == nil)
    }
}
