import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct ComposerWindowTests {
    final class Engine: ComposerEngine {
        var edits = 0
        var saved: [(UInt64, Bool, String?)] = []
        var closed: [SurfaceKindFfi] = []

        var asked: [(DraftEditFfi, DraftFfi)] = []
        var newerAsked: [[Int64]] = []

        func focusSuggestReply(draft: DraftFfi) {}
        func focusTranslateReply(draft: DraftFfi) {}
        func focusRewrite(style: RewriteStyleFfi, selected: String?, draft: DraftFfi?) {}
        func focusComposerEdited() { edits += 1 }
        func focusComposerDraft(edit: DraftEditFfi, draft: DraftFfi) { asked.append((edit, draft)) }
        func focusNewerMessages(_ ids: [Int64]) -> [NewerMessageFfi] {
            newerAsked.append(ids)
            return ids.map { NewerMessageFfi(id: $0, who: "Lena Park", when: "Tue 22 Sep 15:22", text: "Six.") }
        }
        func focusDraftSaved(_ composition: UInt64, kept: Bool, error: String?) {
            saved.append((composition, kept, error))
        }
        func focusSurfaceClosed(_ kind: SurfaceKindFfi) { closed.append(kind) }
    }

    static func draft(id: Int64 = 0, to: String = "", body: String = "") -> DraftFfi {
        DraftFfi(
            id: id, account: 1, kind: .reply, from: "Mara Ostwald <mara@example.com>",
            to: to, cc: "", bcc: "", subject: "Re: the gate", body: body, bodyHtml: nil,
            rich: false, inReplyTo: 7, path: "/Users/someone/mail", attachments: [])
    }

    @Test func theControllersComposerOpensAndCloses() {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        #expect(window.apply(.focusComposer(kind: .reply, message: 7)) == .open(.reply, 7))
        #expect(window.isOpen)
        window.show(Self.draft())
        #expect(window.model?.draft.subject == "Re: the gate")

        #expect(window.apply(.focusCloseSurface(kind: .composer)) == .close)
        #expect(!window.isOpen)
        #expect(window.closedByToolkit() == false, "the controller closed it: nothing to report")
        #expect(engine.closed.isEmpty, "the controller keeps its own stack")
    }

    @Test func otherEventsAreNotTheComposers() {
        let window = ComposerWindow(engine: Engine())
        #expect(window.apply(.focusCloseSurface(kind: .message)) == nil)
        #expect(window.apply(.focusCloseSurface(kind: .composer)) == nil, "not open")
        #expect(window.apply(.focusKeyboardHome) == nil)
    }

    @Test func aCloseTheToolkitMadeIsReportedOnce() {
        let window = ComposerWindow(engine: Engine())
        _ = window.apply(.focusComposer(kind: .new, message: nil))
        #expect(window.closedByToolkit())
        #expect(!window.closedByToolkit(), "once")
    }

    @Test func everyEditIsSaidWhileItIsOpen() {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        window.edited()
        #expect(engine.edits == 0, "no composer, no edit")
        _ = window.apply(.focusComposer(kind: .new, message: nil))
        window.show(Self.draft())
        window.edited()
        window.edited()
        #expect(engine.edits == 2, "the controller waits out the quiet period, not the Mac")
    }

    @Test func aSaveWritesWhatIsTypedAndSaysItWasKept() async {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        _ = window.apply(.focusComposer(kind: .reply, message: 7))
        window.show(Self.draft(to: "ada@example.com"))
        window.model?.body = "Six is fine."
        var written: [DraftFfi] = []
        #expect(window.apply(.focusSaveDraft(composition: 3)) == .save(3))
        await window.save(3) { draft in
            written.append(draft)
            var saved = draft
            saved.id = 42
            return saved
        }.value
        #expect(written.map(\.body) == ["Six is fine."])
        #expect(window.model?.draft.id == 42, "the id the store gave is kept for the next save")
        #expect(window.model?.savedAt != nil, "the title says when")
        #expect(engine.saved.count == 1)
        #expect(engine.saved.first?.0 == 3 && engine.saved.first?.1 == true)
    }

    @Test func revertingDuringAnAutosaveKeepsTheRowForTheNextWrite() async throws {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        let original = Self.draft()
        window.show(original)
        let model = try #require(window.model)
        model.subject = "First edit"
        await window.save(1) { snapshot in
            model.subject = original.subject
            var stored = snapshot
            stored.id = 42
            return stored
        }.value
        #expect(model.draft.id == 42)
        #expect(model.subject == original.subject)
        #expect(model.savedWords == nil)
        #expect(model.isDirty)
        var writes: [DraftFfi] = []
        await window.save(1) { edited in
            writes.append(edited)
            return edited
        }.value
        #expect(writes.map(\.id) == [42])
        #expect(writes.first?.subject == original.subject)
        #expect(!model.isDirty)
    }

    @Test func aManualSaveDuringTheFirstWriteKeepsOneRow() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let window = ComposerWindow(engine: Engine())
        window.show(try #require(session.newDraft()))
        let model = try #require(window.model)
        model.body = "Earlier"
        var first: Int64?
        await window.save(1) { snapshot in
            let saved = session.saveDraft(snapshot)
            first = saved?.id
            model.body = "Later"
            model.save(through: session)
            return saved
        }.value
        await window.save(1) { _ in
            Issue.record("The manual save should already have stored the last edit")
            return nil
        }.value
        let id = try #require(first)
        #expect(model.draft.id == id)
        #expect(session.draft(id)?.body == "Later")
        #expect(model.savedWords != nil)
    }

    @Test func sendingWhileTheFirstSaveReturnsUsesItsRow() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        window.show(try #require(session.newDraft()))
        let model = try #require(window.model)
        model.to = "ada@example.com"
        model.body = "Once"
        var first: Int64?
        await window.save(1) { snapshot in
            let saved = session.saveDraft(snapshot)
            first = saved?.id
            model.send(through: session)
            return saved
        }.value
        await window.save(1) { _ in
            Issue.record("Closing cannot save a queued message")
            return nil
        }.value
        #expect(model.sent)
        let id = try #require(first)
        #expect(model.draft.id == id)
        #expect(engine.saved.map { $0.1 } == [true, false])
    }

    @Test func attachmentsAndPastedPicturesWaitForTheFirstSave() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try Data("Agenda".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let window = ComposerWindow(engine: Engine())
        window.show(try #require(session.newDraft()))
        let model = try #require(window.model)
        model.rich = true
        model.subject = "Earlier"
        var first: Int64?
        await window.save(1) { snapshot in
            let saved = session.saveDraft(snapshot)
            first = saved?.id
            model.attach([file], through: session)
            model.insertImage(Data([1, 2, 3]), mimeType: "image/png", through: session)
            model.subject = "Later"
            return saved
        }.value
        await model.enqueueWrite {}.value
        let id = try #require(first)
        #expect(model.draft.id == id)
        #expect(model.subject == "Later")
        #expect(model.attachments.count == 2)
        #expect(session.draft(id)?.attachments.count == 2)
        let picture = try #require(model.imageRequest)
        #expect(session.resolveDraftCid(draft: id, contentId: picture.contentId)?.bytes == Data([1, 2, 3]))
        let filePart = try #require(model.attachments.first)
        model.detach(filePart, through: session)
        await model.enqueueWrite {}.value
        #expect(session.draft(id)?.attachments.count == 1)
    }

    @Test func removingAnInlinePicturesRowTakesThePictureOutOfTheBody() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let model = ComposeModel(id: 1, draft: try #require(session.newDraft()))
        model.rich = true
        let surface = ComposeSurfaceModel(model: model)
        surface.load("<p>Plan:</p>")
        model.insertImage(Data([1, 2, 3]), mimeType: "image/png", through: session)
        await model.enqueueWrite {}.value
        let picture = try #require(model.imageRequest)
        surface.insertImage(contentId: picture.contentId, alt: picture.alt)
        let row = try #require(model.attachments.first)
        #expect(row.inlineContentId == picture.contentId)
        #expect(model.bodyHtml?.contains("postio-cid:") == true)

        model.detach(row, through: session)
        await model.enqueueWrite {}.value

        #expect(model.bodyHtml?.contains("postio-cid:") == false, "\(model.bodyHtml ?? "")")
        #expect(model.attachments.isEmpty)
        #expect(session.draft(model.draft.id)?.attachments.isEmpty == true)
    }

    @Test func aPictureMustMatchItsBytesAndFitBeforeTheDraftIsWritten() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let model = ComposeModel(id: 1, draft: try #require(session.newDraft()))
        model.rich = true
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".png")
        try Data("Text in a file with a picture extension".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        model.insertImage(from: file, through: session)
        await model.enqueueWrite {}.value
        #expect(model.status?.contains("Attach file") == true)
        #expect(model.draft.id == 0)
        #expect(model.attachments.isEmpty)

        let handle = try FileHandle(forWritingTo: file)
        try handle.truncate(atOffset: maxAttachmentBytes() + 1)
        try handle.close()
        model.insertImage(from: file, through: session)
        await model.enqueueWrite {}.value
        #expect(model.status?.contains("attachment limit") == true)
        #expect(model.draft.id == 0)
        #expect(model.attachments.isEmpty)
    }

    @Test func sendCannotOvertakeAFileThatFailsToAttach() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let model = ComposeModel(id: 9, draft: try #require(session.newDraft()))
        model.to = "ada@example.com"
        let missing = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        model.attach([missing], through: session)
        model.send(through: session)
        await model.enqueueWrite {}.value
        #expect(!model.sent)
        let refusal = try #require(model.status)
        #expect(refusal.contains("could not be read"))
        #expect(!refusal.contains("ComposeError"))
        #expect(!refusal.contains(missing.deletingLastPathComponent().path))
        model.save(through: session)
        await model.enqueueWrite {}.value
        #expect(model.status == refusal, "a successful save cannot erase the missing file warning")
    }

    @Test func aQueuedCloseSavesOnlyItsOwnComposer() async throws {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        window.show(Self.draft())
        let closing = try #require(window.model)
        closing.body = "Closing"
        var writes: [DraftFfi] = []
        window.save(7) { snapshot in
            writes.append(snapshot)
            closing.body = "Last edit"
            var stored = snapshot
            stored.id = 42
            return stored
        }
        let queued = window.save(7) { snapshot in
            writes.append(snapshot)
            return snapshot
        }
        window.show(Self.draft())
        window.model?.subject = "Next draft"
        await queued.value
        #expect(writes.map(\.id) == [0, 42])
        #expect(writes.map(\.body) == ["Closing", "Last edit"])
        #expect(!closing.isDirty)
        #expect(window.model?.draft.id == 0)
        #expect(window.model?.isDirty == true)
        #expect(engine.saved.map { $0.0 } == [7, 7])
    }

    @Test func aClosedComposersDraftIsStillSaved() async {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        _ = window.apply(.focusComposer(kind: .new, message: nil))
        window.show(Self.draft())
        window.model?.body = "Kept."
        _ = window.apply(.focusCloseSurface(kind: .composer))
        await window.save(1) { draft in
            var saved = draft
            saved.id = 5
            return saved
        }.value
        #expect(engine.saved.first?.1 == true)
    }

    @Test func discardingWaitsForTheFirstRowAndARefusalKeepsItEditable() async throws {
        let window = ComposerWindow(engine: Engine())
        window.show(Self.draft())
        let model = try #require(window.model)
        model.body = "Keep if the store refuses"
        window.save(1) { snapshot in
            var saved = snapshot
            saved.id = 42
            return saved
        }
        var ids: [Int64] = []
        await model.discard { id in
            ids.append(id)
            return "The store is busy."
        }
        #expect(ids == [42])
        #expect(!model.sent)
        #expect(model.status == "The store is busy.")
        #expect(model.body == "Keep if the store refuses")
        await model.discard { id in
            ids.append(id)
            return nil
        }
        #expect(ids == [42, 42])
        #expect(model.sent && model.status == nil)
    }

    @Test func discardingAnUnwrittenDraftDoesNotDeleteARow() async {
        let model = ComposeModel(id: 7, draft: Self.draft())
        await model.discard { _ in
            Issue.record("An unsaved editor has no store row")
            return nil
        }
        #expect(model.sent)
    }

    @Test func aRefusedScheduledSendLeavesTheDraftEditable() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let draft = try #require(session.newDraft())
        let model = ComposeModel(id: 7, draft: draft)
        model.body = "Missing a recipient"
        model.send(at: 4_102_444_800_000, through: session)
        #expect(model.isFinishing)
        await model.discard { _ in
            Issue.record("A second action cannot discard a message mid-send")
            return nil
        }
        await model.enqueueWrite {}.value
        #expect(!model.isFinishing && !model.sent)
        #expect(model.status == "This message has no recipient yet.")
        #expect(model.body == "Missing a recipient")
    }

    @Test func aSaveThatFailsSaysWhy() async {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        _ = window.apply(.focusComposer(kind: .new, message: nil))
        window.show(Self.draft())
        window.model?.body = "Lost?"
        await window.save(1) { _ in nil }.value
        #expect(engine.saved.first?.1 == false)
        #expect(engine.saved.first?.2 == "This draft could not be saved.")
    }

    @Test func aMailLinkKeepsWhatWasBeingWrittenBeforeTheTimerFires() async throws {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        window.apply(.focusOpenDraft(draft: Self.draft()))
        let original = try #require(window.model)
        original.body = "Keep this reply"
        window.edited()
        var writes: [String] = []
        let saving = window.save(1) { draft in
            writes.append(draft.body)
            var saved = draft
            saved.id = 17
            return saved
        }
        let next = Self.draft(to: "bo@example.com")
        #expect(window.apply(.focusOpenDraft(draft: next)) == .present)
        await saving.value
        #expect(window.isOpen)
        #expect(writes == ["Keep this reply"])
        #expect(original.draft.id == 17)
        #expect(window.model?.to == "bo@example.com")
        #expect(window.model?.draft.id == 0)
        #expect(engine.saved.first?.1 == true)
    }

    @Test func aComposerThatCouldNotBeMadePutsTheStackRight() {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        _ = window.apply(.focusComposer(kind: .reply, message: 7))
        window.couldNotOpen()
        #expect(!window.isOpen)
        #expect(engine.closed == [.composer])
    }

    @Test func theComposeWindowIsOfferedNoPopOut() throws {
        let popOut = try #require(
            PostioRegistry.commands.first { $0.id == "pop_out" },
            "`pop_out` is in the registry")

        #expect(
            !popOut.contexts.contains(.composer),
            "compose is a window here already, so nothing may list a key that does nothing")
        #expect(
            popOut.contexts.contains(.calendar),
            "and Calendar is why the command crosses at all")
    }
}
