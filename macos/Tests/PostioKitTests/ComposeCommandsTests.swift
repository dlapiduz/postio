import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct ComposeCommandsTests {
    private func model(rich: Bool = true) -> ComposeModel {
        ComposeModel(
            id: 1,
            draft: DraftFfi(
                id: 0, account: 1, kind: .new,
                from: "Mara Ostwald <mara@example.com>",
                to: "", cc: "", bcc: "", subject: "", body: "",
                bodyHtml: nil, rich: rich, inReplyTo: nil,
                path: "/tmp/mail", attachments: []
            )
        )
    }

    @Test func aMarkReachesTheDocument() {
        let composer = model()
        for mark in ["bold", "italic", "heading_1", "bullet_list", "numbered_list", "quote_block"] {
            let before = composer.markRequest?.serial ?? 0
            #expect(ComposeCommands.run(mark, on: composer, through: nil))
            #expect(composer.markRequest?.command == mark)
            #expect(
                (composer.markRequest?.serial ?? 0) > before,
                "\(mark) did not ask again"
            )
        }
    }

    final class Source: MarkdownSourceProtocol, @unchecked Sendable {
        var opened: String
        var closes: MarkdownClosedFfi
        var edits: [String] = []
        init(_ text: String, closes: MarkdownClosedFfi) { opened = text; self.closes = closes }
        func text() -> String { opened }
        func edit(command: String, text: String, startUtf16: UInt32, endUtf16: UInt32) -> MarkdownEditFfi? {
            guard command != "send" else { return nil }
            edits.append(command)
            return MarkdownEditFfi(text: "## " + text, startUtf16: startUtf16 + 3, endUtf16: endUtf16 + 3)
        }
        func close(text: String) -> MarkdownClosedFfi { closes }
    }

    private func withSource(closes: MarkdownClosedFfi) -> (ComposeModel, Source) {
        let composer = model()
        composer.bodyHtml = "<p>Plan</p>"
        let source = Source("Plan", closes: closes)
        composer.makeSource = { html in
            #expect(html == "<p>Plan</p>")
            return source
        }
        return (composer, source)
    }

    @Test func theMarkdownViewOpensOnTheDocumentAndFormatsAsMarkdown() {
        let (composer, source) = withSource(closes: MarkdownClosedFfi(html: "<h2>Plan</h2>", notice: nil))
        #expect(ComposeCommands.run("toggle_markdown_source", on: composer, through: nil))
        #expect(composer.sourceShown)
        #expect(composer.sourceText == "Plan")
        composer.sourceSelection = NSRange(location: 4, length: 0)
        #expect(ComposeCommands.run("heading_2", on: composer, through: nil))
        #expect(ComposeCommands.run("bold", on: composer, through: nil))
        #expect(source.edits == ["heading_2", "bold"], "a mark in the Markdown view is Markdown")
        #expect(composer.markRequest == nil)
        #expect(composer.sourceText == "## ## Plan")
        #expect(composer.sourceSelection == NSRange(location: 10, length: 0))
        #expect(composer.bodyHtml == "<h2>Plan</h2>", "a save while it is up keeps what it says")
        #expect(ComposeCommands.run("toggle_markdown_source", on: composer, through: nil))
        #expect(!composer.sourceShown)
        #expect(composer.editorNotice == nil)
    }

    @Test func whatTheDocumentCouldNotKeepIsSaidAndUndone() {
        let (composer, _) = withSource(closes: MarkdownClosedFfi(html: "<p>a</p>", notice: "1 table became text"))
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        composer.sourceChanged("| a |")
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        #expect(composer.editorNotice == "1 table became text")
        #expect(composer.noticeUndoes)
        composer.undoNarrowing()
        #expect(composer.sourceShown)
        #expect(composer.sourceText == "| a |", "back to what was typed")
        #expect(composer.bodyHtml == "<p>Plan</p>")
        #expect(composer.editorNotice == nil)
    }

    @Test func theNextEditInTheRichViewEndsTheNotice() {
        let (composer, _) = withSource(closes: MarkdownClosedFfi(html: "<p>a</p>", notice: "1 table became text"))
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        composer.richEdited("<p>ab</p>")
        #expect(composer.bodyHtml == "<p>ab</p>")
        #expect(composer.editorNotice == nil)
        composer.undoNarrowing()
        #expect(!composer.sourceShown, "an edit since leaves nothing to undo")
    }

    private func withRemoteImage() -> (ComposeModel, String) {
        let composer = model()
        composer.bodyHtml = MarkdownSource(html: "<p></p>")
            .close(text: "![Plan](https://example.com/plan.png)").html
        return (composer, "https://example.com/plan.png")
    }

    @Test func aDraftWithNoRemoteImageSaysSoWhenAskedToDownloadOne() {
        let composer = model()
        #expect(ComposeCommands.run("attach_remote_image", on: composer, through: nil))
        #expect(composer.editorNotice == remoteImageWords().none)
    }

    @Test(arguments: ["unlink", "discard", "close", "edit"])
    func anObsoleteDownloadCannotWriteADraft(_ action: String) async {
        let (composer, href) = withRemoteImage()
        let before = composer.draft
        let download = composer.download(href) {
            switch action {
            case "unlink": composer.unlinkRemote(href)
            case "discard": await composer.discard { _ in nil }
            case "close": composer.cancelDownloads()
            default: composer.bodyHtml = "<p>Replaced</p>"
            }
        } attach: { draft, _ in
            Issue.record("A late picture must never reach the store")
            return InlineImageFfi(draft: draft, contentId: "plan@postio", alt: "")
        }
        #expect(download != nil)
        await download?.value
        #expect(composer.draft == before)
        #expect(composer.remoteStates.isEmpty)
        #expect(!composer.changingAttachments)
    }

    @Test(arguments: [false, true])
    func sendWithADownloadInFlightUsesTheAdvertisedLink(scheduled: Bool) async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let (composer, href) = withRemoteImage()
        let download = composer.download(href) {
            #expect(composer.remoteStates[href] == .downloading)
            composer.send(at: scheduled ? 4_102_444_800_000 : nil, through: session)
            #expect(composer.isFinishing)
            #expect(composer.remoteStates.isEmpty)
        } attach: { draft, _ in
            Issue.record("The draft was already submitted with the link")
            return InlineImageFfi(draft: draft, contentId: "", alt: "")
        }
        await download?.value
        await composer.enqueueWrite {}.value
        #expect(composer.status == "This message has no recipient yet.")
        #expect(composer.remoteImages.map(\.href) == [href])
        #expect(!composer.isFinishing && !composer.sent)
    }

    @Test func aDownloadUsesTheLatestSavedRowAndLeavesAutosaveFree() async {
        let (composer, href) = withRemoteImage()
        #expect(composer.remoteImages.map(\.host) == ["example.com"])
        #expect(composer.remoteWarning(key: "⌃⌥I") == remoteImagesWarning(count: 1, key: "⌃⌥I"))
        let refused = composer.download(href) { () throws -> Void in
            throw ComposeError.Refused(message: "Couldn't download from example.com")
        } attach: { draft, _ in
            Issue.record("A refusal has no attachment")
            return InlineImageFfi(draft: draft, contentId: "", alt: "")
        }
        await refused?.value
        #expect(composer.remoteStates[href] == .refused("Couldn't download from example.com"))

        let download = composer.download(href) {
            #expect(!composer.changingAttachments)
            await composer.enqueueWrite {
                var first = composer.edited
                first.id = 7
                #expect(composer.recordSave(first))
            }.value
            composer.subject = "Latest"
            composer.bodyHtml? += "<p>typed while it downloaded</p>"
        } attach: { snapshot, _ in
            #expect(composer.changingAttachments)
            #expect(snapshot.id == 7)
            #expect(snapshot.subject == "Latest")
            #expect(snapshot.bodyHtml?.contains("typed while it downloaded") == true)
            var saved = snapshot
            saved.attachments = [AttachmentFfi(id: 3, filename: "plan.png", mimeType: "image/png", size: "40 KB")]
            return InlineImageFfi(draft: saved, contentId: "plan@postio", alt: "Plan")
        }
        await download?.value
        #expect(composer.remoteImages.isEmpty)
        #expect(composer.remoteStates.isEmpty)
        #expect(composer.attachments.map(\.filename) == ["plan.png"])
        #expect(composer.bodyHtml?.contains("postio-cid:plan%40postio") == true)
        #expect(composer.bodyHtml?.contains("typed while it downloaded") == true)
        #expect(composer.remoteWarning(key: "⌃⌥I") == nil)
    }

    @Test func removingTheRowSendsALinkInstead() {
        let (composer, href) = withRemoteImage()
        #expect(composer.remoteImages.map(\.href) == [href])
        composer.unlinkRemote(href)
        #expect(composer.remoteImages.isEmpty)
        #expect(composer.bodyHtml?.contains(href) == true)
    }

    @Test func tableInTheRichViewAsksTheSurfaceAndSaysNothing() {
        let composer = model()
        let before = composer.tableRequest
        #expect(ComposeCommands.run("table", on: composer, through: nil))
        #expect(composer.tableRequest == before + 1)
        #expect(composer.markRequest == nil)
        #expect(composer.editorNotice == nil)
        let plain = model(rich: false)
        #expect(ComposeCommands.run("table", on: plain, through: nil))
        #expect(plain.tableRequest == 0)
    }

    @Test func everyTableRowIsAnEditTheSurfaceMakes() {
        for id in tablePickerCommands() {
            let composer = model()
            #expect(ComposeCommands.run(id, on: composer, through: nil))
            #expect(composer.markRequest?.command == id)
        }
    }

    @Test func everyBlockCommandIsAnEditTheSurfaceMakes() {
        for id in ["heading_3", "indent", "toggle_task", "divider", "line_break"] {
            let composer = model()
            #expect(ComposeCommands.run(id, on: composer, through: nil))
            #expect(composer.markRequest?.command == id)
            #expect(composer.editorNotice == nil)
        }
    }

    @Test func aMarkOnAPlainDraftIsStillClaimedAndDoesNothing() {
        let composer = model(rich: false)
        #expect(ComposeCommands.run("bold", on: composer, through: nil))
        #expect(composer.markRequest == nil)
    }

    @Test func insertImageAsksForAPicture() {
        let composer = model()
        #expect(ComposeCommands.run("insert_image", on: composer, through: nil))
        #expect(composer.wantsImage)
    }

    @Test func insertImageOnAPlainDraftSaysWhyNot() {
        // A plain draft has no document for a picture: claimed and said, since a silent key cannot
        // be told from a broken one.
        let composer = model(rich: false)
        #expect(ComposeCommands.run("insert_image", on: composer, through: nil))
        #expect(!composer.wantsImage)
        #expect(composer.status?.contains("Rich") == true, "\(composer.status ?? "nothing said")")
    }

    @Test func aPictureTheBoundaryStoredReachesTheDocumentOnce() {
        // The surface must run the script once: re-run on every SwiftUI update it would insert the
        // picture on every keystroke.
        let composer = model()
        var withPart = composer.draft
        withPart.id = 9
        withPart.attachments = [
            AttachmentFfi(id: 3, filename: "inline-image.png", mimeType: "image/png", size: "12 B")
        ]
        let before = composer.imageRequest?.serial ?? 0

        composer.took(InlineImageFfi(
            draft: withPart, contentId: "part1@example.com", alt: "inline-image.png"))

        #expect(composer.draft.id == 9, "the id the store assigned is kept")
        #expect(composer.attachments.count == 1)
        #expect(composer.imageRequest?.contentId == "part1@example.com")
        #expect((composer.imageRequest?.serial ?? 0) == before + 1)
    }

    @Test func theCopyFieldsCommandOpensThem() {
        let composer = model()
        #expect(!composer.showsCopyFields)
        #expect(ComposeCommands.run("copy_fields", on: composer, through: nil))
        #expect(composer.showsCopyFields)
    }

    @Test func aCommandTheComposerDoesNotOwnIsLeftAlone() {
        // Claiming `archive` in a compose window would be the bug this layer guards against, in
        // reverse.
        let composer = model()
        #expect(!ComposeCommands.run("archive", on: composer, through: nil))
        #expect(!ComposeCommands.run("next_message", on: composer, through: nil))
    }

    @Test func pasteMarkdownInTheRichViewAsksTheSurface() {
        let composer = model()
        let before = composer.pasteMarkdownRequest?.serial ?? 0
        #expect(ComposeCommands.run("paste_markdown", on: composer, through: nil) {
            "a **bold** word"
        })
        #expect(composer.pasteMarkdownRequest?.text == "a **bold** word")
        #expect((composer.pasteMarkdownRequest?.serial ?? 0) > before)
        #expect(composer.sourceText.isEmpty, "the splice is the source view's, not taken here")
    }

    @Test func pasteMarkdownInTheMarkdownViewSplicesTheText() {
        let (composer, _) = withSource(closes: MarkdownClosedFfi(html: "<p>Plan</p>", notice: nil))
        #expect(ComposeCommands.run("toggle_markdown_source", on: composer, through: nil))
        composer.sourceSelection = NSRange(location: 4, length: 0)
        #expect(ComposeCommands.run("paste_markdown", on: composer, through: nil) {
            " B"
        })
        #expect(composer.sourceText == "Plan B")
        #expect(composer.sourceSelection == NSRange(location: 6, length: 0))
        #expect(composer.pasteMarkdownRequest == nil, "the rich surface never hears it")
    }

    @Test func pasteMarkdownWithNothingOnThePasteboardStillClaimsTheKey() {
        let composer = model()
        #expect(ComposeCommands.run("paste_markdown", on: composer, through: nil) { nil })
        #expect(composer.pasteMarkdownRequest == nil)
    }

    @Test func codeLanguageAsksTheCoordinatorToOpen() {
        let composer = model()
        let before = composer.codeLanguageRequest
        #expect(ComposeCommands.run("code_language", on: composer, through: nil))
        #expect(composer.codeLanguageRequest > before, "only the coordinator can see the caret")
    }

    @Test func codeLanguageInTheMarkdownViewRefusesAtOnce() {
        let (composer, _) = withSource(closes: MarkdownClosedFfi(html: "<p>Plan</p>", notice: nil))
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        let before = composer.codeLanguageRequest
        #expect(ComposeCommands.run("code_language", on: composer, through: nil))
        #expect(composer.codeLanguageRequest == before, "the source view has no code block to be in")
        #expect(composer.editorNotice == codeLanguageWords().notInACodeBlock)
    }

    @Test func formattingAsksTheCoordinatorToOpen() {
        let composer = model()
        let before = composer.formattingRequest
        #expect(ComposeCommands.run("formatting", on: composer, through: nil))
        #expect(composer.formattingRequest > before, "only the coordinator can draw the picker")
    }

    @Test func formattingInTheMarkdownViewIsSilentlyNotMine() {
        let (composer, _) = withSource(closes: MarkdownClosedFfi(html: "<p>Plan</p>", notice: nil))
        ComposeCommands.run("toggle_markdown_source", on: composer, through: nil)
        let before = composer.formattingRequest
        #expect(ComposeCommands.run("formatting", on: composer, through: nil))
        #expect(composer.formattingRequest == before, "the source view has no rich marks to pick")
        #expect(composer.editorNotice == nil, "GTK's own formatting button is silent here too")
    }

    @Test func everyClaimedIdIsAComposerCommand() {
        let specs = Dictionary(
            uniqueKeysWithValues: PostioRegistry.commands.map { ($0.id, $0) }
        )
        for id in ComposeCommands.handled {
            let spec = specs[id]
            #expect(spec != nil, "`\(id)` is claimed and is not a command")
            let context: UiContext = ComposeCommands.tableRows.contains(id) ? .tablePicker : .composer
            #expect(
                spec?.contexts.contains(context) == true,
                "`\(id)` is claimed by the composer and the registry does not put it there"
            )
        }
    }
}
