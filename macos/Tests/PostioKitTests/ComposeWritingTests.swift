import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
@Suite struct ComposeWritingTests {
    final class Engine: ComposerEngine {
        var replies: [DraftFfi] = []
        var translations: [DraftFfi] = []
        var rewrites: [(RewriteStyleFfi, String?, DraftFfi?)] = []

        func focusComposerEdited() {}
        func focusComposerDraft(edit: DraftEditFfi, draft: DraftFfi) {}
        func focusNewerMessages(_ ids: [Int64]) -> [NewerMessageFfi] { [] }
        func focusDraftSaved(_ composition: UInt64, kept: Bool, error: String?) {}
        func focusSurfaceOpened(_ kind: SurfaceKindFfi) {}
        func focusSurfaceClosed(_ kind: SurfaceKindFfi) {}
        func focusSuggestReply(draft: DraftFfi) { replies.append(draft) }
        func focusTranslateReply(draft: DraftFfi) { translations.append(draft) }
        func focusRewrite(style: RewriteStyleFfi, selected: String?, draft: DraftFfi?) {
            rewrites.append((style, selected, draft))
        }
    }

    static func draft(body: String = "", html: String? = nil) -> DraftFfi {
        DraftFfi(
            id: 0, account: 1, kind: .reply, from: "Mara Ostwald <mara@example.com>",
            to: "ada@example.com", cc: "", bcc: "", subject: "Re: the gate", body: body,
            bodyHtml: html, rich: html != nil, inReplyTo: 7, path: "/Users/someone/mail",
            attachments: [])
    }

    static let offered = SuggestionFfi(
        title: "Suggested reply",
        choices: [SuggestionChoiceFfi(paragraphs: ["Yes.", "Friday."], line: "Yes. Friday.")],
        used: FocusHintFfi(key: "Tab", label: "Use it"),
        dismissed: FocusHintFfi(key: "Esc", label: "Dismiss"))

    private func composing(_ draft: DraftFfi) -> (ComposerWindow, Engine, ComposeModel) {
        let engine = Engine()
        let window = ComposerWindow(engine: engine)
        _ = window.apply(.focusComposer(kind: .reply, message: 7))
        window.show(draft)
        return (window, engine, window.model!)
    }

    @Test func aSuggestedReplyIsAskedWithWhatIsWritten() {
        let (window, engine, model) = composing(Self.draft())
        model.body = "Sounds good."
        _ = window.apply(.focusSuggestReplyWanted)
        #expect(engine.replies.map(\.body) == ["Sounds good."])
    }

    @Test func aTranslatedReplyIsAskedWithWhatIsWrittenAndWaitsInTheSameBlock() {
        let (window, engine, model) = composing(Self.draft())
        model.body = "I will pay on Friday."
        _ = window.apply(.focusTranslateReplyWanted)
        #expect(engine.translations.map(\.body) == ["I will pay on Friday."])
        #expect(engine.replies.isEmpty, "no model is asked for a reply")

        let translated = SuggestionFfi(
            title: "Your reply in German \u{b7} translated on this computer",
            choices: [SuggestionChoiceFfi(paragraphs: ["Ich zahle am Freitag."], line: "Ich zahle am Freitag.")],
            used: FocusHintFfi(key: "Tab", label: "Use it"),
            dismissed: FocusHintFfi(key: "Esc", label: "Dismiss"))
        _ = window.apply(.focusSuggestion(view: translated))
        #expect(model.suggestion == translated)
        #expect(model.body == "I will pay on Friday.", "it stays outside the draft until Tab")
        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Ich zahle am Freitag."], replacing: .draft))
        #expect(model.body == "Ich zahle am Freitag.")
        model.undoSuggestion()
        #expect(model.body == "I will pay on Friday.", "one step back")
    }

    @Test func theSuggestionIsHeldBesideTheDraftAndNeverInIt() {
        let (window, _, model) = composing(Self.draft(body: "Sounds good."))
        let before = model.edited
        _ = window.apply(.focusSuggestion(view: Self.offered))
        #expect(model.suggestion == Self.offered)
        #expect(model.edited == before, "what would be saved is what was typed")
        #expect(!model.isDirty, "showing one is not an edit")
        _ = window.apply(.focusSuggestion(view: nil))
        #expect(model.suggestion == nil)
    }

    @Test func aPlainDraftTakesItAsOneStepThatUndoGivesBack() {
        let (window, _, model) = composing(Self.draft(body: "Sounds good."))
        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Yes.", "Friday."], replacing: .nothing))
        #expect(model.body == "Sounds good.\n\nYes.\n\nFriday.")
        #expect(model.suggestionUndo?.body == "Sounds good.")
        model.undoSuggestion()
        #expect(model.body == "Sounds good.")
        #expect(model.suggestionUndo == nil, "one step")

        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Fine."], replacing: .draft))
        #expect(model.body == "Fine.")
    }

    @Test func aRichDraftLeavesTheInsertToItsDocument() {
        let (window, _, model) = composing(Self.draft(html: "<p>Sounds good.</p>"))
        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Yes."], replacing: .nothing))
        #expect(model.insertRequest?.paragraphs == ["Yes."])
        #expect(model.insertRequest?.replacing == .nothing)
        #expect(model.bodyHtml == "<p>Sounds good.</p>", "the document writes it, not the model")
        let first = model.insertRequest?.serial
        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Yes."], replacing: .nothing))
        #expect(model.insertRequest?.serial != first, "the same words twice are two inserts")
    }

    @Test func theDocumentTakesASuggestionInOneUndoStep() {
        let model = ComposeModel(id: 1, draft: Self.draft(html: "<p>hi tove</p>"))
        let surface = ComposeSurfaceModel(model: model)
        let storage = StringStorage()
        surface.storage = storage
        surface.load("<p>hi tove</p>")

        surface.insertSuggestion(["Hi Tove."], replacing: .draft)
        #expect(storage.text as String == "Hi Tove.")
        #expect(model.bodyHtml == "<p>Hi Tove.</p>", "the draft follows the document")
        surface.undo()
        #expect(storage.text as String == "hi tove")
        #expect(!surface.canUndo)
    }

    @Test func aRewriteIsAskedOfTheSelectionOrTheWholeDraft() {
        let (window, engine, model) = composing(Self.draft(html: "<p>hi tove wich bits</p>"))
        _ = window.apply(.focusRewriteWanted(style: .grammar))
        #expect(engine.rewrites.last?.1 == nil)
        #expect(engine.rewrites.last?.2?.bodyHtml == "<p>hi tove wich bits</p>")

        model.selectionReader = { "wich bits" }
        _ = window.apply(.focusRewriteWanted(style: .shorter))
        #expect(engine.rewrites.last?.0 == .shorter)
        #expect(engine.rewrites.last?.1 == "wich bits")
    }

    @Test func theMarkdownSourceHasNoDocumentToRewrite() {
        let (window, engine, model) = composing(Self.draft(html: "<p>hi tove</p>"))
        model.selectionReader = { "tove" }
        model.toggleSource()
        _ = window.apply(.focusRewriteWanted(style: .shorter))
        #expect(engine.rewrites.count == 1, "it still answers")
        #expect(engine.rewrites.last?.1 == nil)
        #expect(engine.rewrites.last?.2 == nil, "the controller says there is nothing to rewrite")

        _ = window.apply(.focusInsertSuggestion(paragraphs: ["Hi."], replacing: .draft))
        #expect(model.insertRequest == nil)
    }

    @Test func aSubjectIsOfferedUnderTheFieldUntilTabTypingOrEsc() {
        let (window, _, model) = composing(Self.draft())
        let keys = "Suggestion from your model \u{b7} Tab use \u{b7} Esc dismiss"
        let spoken = "Slides for Thursday. \(keys)"
        _ = window.apply(.focusSubjectSuggested(text: "Slides for Thursday", keys: keys, spoken: spoken))
        #expect(
            model.subjectSuggestion
                == SubjectSuggestion(text: "Slides for Thursday", keys: keys, spoken: spoken))
        #expect(model.subject == "Re: the gate", "offered, not written")

        #expect(model.takeSubjectSuggestion())
        #expect(model.subject == "Slides for Thursday")
        #expect(model.subjectSuggestion == nil)
        #expect(!model.takeSubjectSuggestion(), "nothing left to take")
        #expect(model.subjectUndo == "Re: the gate")
        model.undoSubject()
        #expect(model.subject == "Re: the gate")

        _ = window.apply(.focusSubjectSuggested(text: "Slides", keys: keys, spoken: spoken))
        model.subject = "Re: the gate, again"
        #expect(model.subjectSuggestion == nil, "typing a subject answers the offer")

        _ = window.apply(.focusSubjectSuggested(text: "Slides", keys: keys, spoken: spoken))
        #expect(ComposeCommands.run("back", on: model, through: nil), "Esc is the offer's first")
        #expect(model.subjectSuggestion == nil)
        #expect(!ComposeCommands.run("back", on: model, through: nil), "then the controller's")
    }

    @Test func theCheckIsALineUnderTheEditorAndNotAnEdit() {
        let (window, _, model) = composing(Self.draft(body: "The slides are attached."))
        _ = window.apply(.focusDraftNote(line: "You mention an attachment but none is attached"))
        #expect(model.draftNote == "You mention an attachment but none is attached")
        #expect(!model.isDirty)
        _ = window.apply(.focusDraftNote(line: nil))
        #expect(model.draftNote == nil)
    }
}
