import Foundation
import Observation
import PostioFFI

public protocol ComposerEngine: AnyObject {
    func focusComposerEdited()
    func focusDraftSaved(_ composition: UInt64, kept: Bool, error: String?)
    func focusComposerDraft(edit: DraftEditFfi, draft: DraftFfi)
    func focusSuggestReply(draft: DraftFfi)
    func focusTranslateReply(draft: DraftFfi)
    func focusRewrite(style: RewriteStyleFfi, selected: String?, draft: DraftFfi?)
    func focusNewerMessages(_ ids: [Int64]) -> [NewerMessageFfi]
    func focusSurfaceOpened(_ kind: SurfaceKindFfi)
    func focusSurfaceClosed(_ kind: SurfaceKindFfi)
}

extension PostioSession: ComposerEngine {}

/// The controller decides when what is written is saved (`FocusSaveDraft`, after a 1500 ms quiet
/// period or at once when the composition ends); this side saves it and says how it went. The model
/// is kept after the window closes because the save that closing asks for comes after the close. No
/// AppKit, so iOS stays reachable (#1264).
@MainActor
@Observable
public final class ComposerWindow {
    public enum Change: Equatable {
        case open(ComposerKindFfi, Int64?)
        case save(UInt64)
        case close
        case threadChanged
    }

    public private(set) var isOpen = false
    public private(set) var model: ComposeModel?

    @ObservationIgnored private let engine: ComposerEngine
    @ObservationIgnored private var saving: Task<Void, Never>?
    @ObservationIgnored private var made: Int64 = 0

    public init(engine: ComposerEngine) {
        self.engine = engine
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Change? {
        switch event {
        case let .focusComposer(kind, message):
            isOpen = true
            return .open(kind, message)
        case let .focusSaveDraft(composition):
            return .save(composition)
        case .focusCloseSurface(.composer):
            guard isOpen else { return nil }
            isOpen = false
            return .close
        case let .focusForwardChooser(view):
            guard let model else { return nil }
            model.chooser = view
            return .threadChanged
        case let .focusOlderReply(view):
            guard let model else { return nil }
            model.olderReply = view
            return .threadChanged
        case let .focusNewerMessages(ids):
            guard let model else { return nil }
            model.newer = ids.map { engine.focusNewerMessages($0) }
            return .threadChanged
        case let .focusQuotedExpanded(expanded):
            guard let model else { return nil }
            model.setQuotedExpanded(expanded)
            return .threadChanged
        case let .focusComposerDraftWanted(edit):
            guard let model else { return nil }
            engine.focusComposerDraft(edit: edit, draft: model.edited)
            return .threadChanged
        case let .focusComposerDraft(draft):
            guard let model else { return nil }
            model.adopt(draft)
            return .threadChanged
        case .focusSuggestReplyWanted:
            guard let model else { return nil }
            engine.focusSuggestReply(draft: model.edited)
            return .threadChanged
        case .focusTranslateReplyWanted:
            guard let model else { return nil }
            engine.focusTranslateReply(draft: model.edited)
            return .threadChanged
        case let .focusRewriteWanted(style):
            guard let model else { return nil }
            let source = model.rewriteSource
            engine.focusRewrite(style: style, selected: source.selected, draft: source.draft)
            return .threadChanged
        case let .focusSuggestion(view):
            guard let model else { return nil }
            model.suggestion = view
            return .threadChanged
        case let .focusInsertSuggestion(paragraphs, replacing):
            guard let model else { return nil }
            model.takeSuggestion(paragraphs, replacing: replacing)
            return .threadChanged
        case let .focusDraftNote(line):
            guard let model else { return nil }
            model.draftNote = line
            return .threadChanged
        case let .focusSubjectSuggested(text, keys, spoken):
            guard let model else { return nil }
            model.subjectSuggestion = SubjectSuggestion(text: text, keys: keys, spoken: spoken)
            return .threadChanged
        default:
            return nil
        }
    }

    public func show(_ draft: DraftFfi) {
        made += 1
        model = ComposeModel(id: made, draft: draft)
    }

    public func open(own draft: DraftFfi) {
        show(draft)
        isOpen = true
        engine.focusSurfaceOpened(.composer)
    }

    public func couldNotOpen() {
        guard isOpen else { return }
        isOpen = false
        engine.focusSurfaceClosed(.composer)
    }

    public func edited() {
        guard isOpen, model != nil else { return }
        engine.focusComposerEdited()
    }

    @discardableResult
    public func save(
        _ composition: UInt64,
        through write: @escaping @MainActor (DraftFfi) async -> DraftFfi?
    ) -> Task<Void, Never> {
        // Capture the closing composer now, but wait for the previous write to assign its row id.
        let previous = saving
        let task = Task { [model, engine] in
            await previous?.value
            if let model, !model.sent, model.isDirty {
                let saved = await write(model.edited)
                // Reverting while the store writes still changes the baseline for the next save.
                if !model.sent, !model.recordSave(saved) {
                    engine.focusDraftSaved(composition, kept: false, error: ComposeModel.notSaved)
                    return
                }
            }
            let kept = model.map { !$0.sent && $0.draft.id != 0 } ?? false
            if kept { model?.savedAt = Date() }
            engine.focusDraftSaved(composition, kept: kept, error: nil)
        }
        saving = task
        return task
    }

    public func closedByToolkit() -> Bool {
        guard isOpen else { return false }
        isOpen = false
        return true
    }
}
