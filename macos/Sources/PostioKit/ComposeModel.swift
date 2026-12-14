import Foundation
import PostioFFI

public enum RecipientField: Equatable, Sendable {
    case to, cc, bcc
}

public struct SubjectSuggestion: Equatable, Sendable {
    public let text: String
    public let keys: String
    public let spoken: String
}

/// Decides almost nothing: reply addressing, subject and quote are `postio_model::reply`'s, and
/// what leaves the machine is `postio_ui::compose`'s sentence. What is local is the unsaved state,
/// which must not be lost, so it is autosaved.
@MainActor
@Observable
public final class ComposeModel: Identifiable {
    public let id: Int64

    public private(set) var draft: DraftFfi

    public var to: String
    public var cc: String
    /// `edited` copied the draft wholesale, so a `bcc` that arrived on the draft (`mailto:?bcc=`)
    /// rode through to the send with nothing on screen showing it.
    public var bcc: String
    public var subject: String {
        didSet {
            guard subject != oldValue else { return }
            subjectSuggestion = nil
            if !takingSubject { subjectUndo = nil }
        }
    }
    public var body: String

    /// Held beside `body`: the switch does not throw the other away. The editing surface reports it
    /// on every keystroke and the boundary narrows it on the way into the store, so this is a
    /// working copy, never the record (ADR 0004 Q3).
    public var bodyHtml: String?

    /// The switch is on the document: turning it off changes what is built from the words, not the
    /// words.
    public var rich: Bool

    public private(set) var status: String?

    public private(set) var sent = false

    public internal(set) var savedAt: Date?
    @ObservationIgnored private var pendingWrite: Task<Void, Never>?
    public private(set) var isFinishing = false

    public var heading: String { composerTitle(kind: draft.kind) }

    public var savedWords: String? {
        guard !isDirty else { return nil }
        return savedAt.map { draftSavedWords(at: Int64($0.timeIntervalSince1970 * 1000)) }
    }

    public var summary: String { draftSummary(draft: edited, markdown: sourceShown) }

    public var remindAt: Int64?

    public var remindWords: String { remindMeaning(at: remindAt) }

    public private(set) var labels: [DraftLabelFfi]

    public private(set) var labelsFromThread: Bool

    public func removeLabel(_ id: Int64) {
        labels.removeAll { $0.id == id }
        labelsFromThread = false
    }

    /// `body` holds only what is written above the quote and `edited` puts it back, so what is
    /// saved and sent still quotes.
    public private(set) var quoteFold: QuoteFoldFfi?

    public func showQuote() {
        guard let fold = quoteFold else { return }
        body += fold.quote
        quoteFold = nil
    }

    public var chooser: ChooserFfi? {
        didSet {
            // Takes the keyboard when it appears, not on each redraw with another card ringed.
            if chooser == nil { chooserHasKeyboard = false } else if oldValue == nil { chooserHasKeyboard = true }
        }
    }

    public private(set) var chooserHasKeyboard = false

    public func releaseChooser() { chooserHasKeyboard = false }

    public var olderReply: OlderReplyFfi?

    public var newer: [NewerMessageFfi]?

    public private(set) var quotedExpanded = false

    public var forwardedRows: [ForwardedRow] {
        quoteFold.map { ForwardedRows.rows(in: $0.quote) } ?? []
    }

    static func fold(_ body: String) -> QuoteFoldFfi? {
        ForwardedRows.fold(body) ?? foldQuote(body: body)
    }

    public func setQuotedExpanded(_ expanded: Bool) {
        quotedExpanded = expanded
        if expanded {
            showQuote()
        } else if !rich, quoteFold == nil, let fold = Self.fold(body) {
            body = fold.written
            quoteFold = fold
        }
    }

    /// Replace the body only when it differs, so the caret stays where a switch of the quote left
    /// what is written.
    public func adopt(_ new: DraftFfi) {
        var next = new
        next.from = draft.from
        next.path = draft.path
        next.labels = new.labels.map { label in
            labels.first { $0.id == label.id } ?? label
        }
        draft = next
        to = next.to
        cc = next.cc
        bcc = next.bcc
        showsCopyFields = showsCopyFields || !next.cc.isEmpty || !next.bcc.isEmpty
        subject = next.subject
        bodyHtml = next.bodyHtml
        rich = next.rich
        labels = next.labels
        let fold = next.rich ? nil : Self.fold(next.body)
        let written: String
        if let fold, !quotedExpanded {
            written = fold.written
            quoteFold = fold
        } else {
            written = next.body
            quoteFold = nil
        }
        if body != written { body = written }
        htmlAtSwitch = bodyHtml
        textAtSwitch = plainText
    }

    public private(set) var account: Int64
    public private(set) var from: String

    public func choose(account: AccountFfi) {
        self.account = account.id
        from = account.displayName.isEmpty
            ? account.address : "\(account.displayName) <\(account.address)>"
    }

    public private(set) var suggestions: [RecipientSuggestionFfi] = []
    public private(set) var suggesting: RecipientField?
    public private(set) var highlighted = 0

    public func text(of field: RecipientField) -> String {
        switch field {
        case .to: return to
        case .cc: return cc
        case .bcc: return bcc
        }
    }

    private func set(_ field: RecipientField, to text: String) {
        switch field {
        case .to: to = text
        case .cc: cc = text
        case .bcc: bcc = text
        }
    }

    public func suggest(_ answer: [RecipientSuggestionFfi], in field: RecipientField, for text: String) {
        guard self.text(of: field) == text else { return }
        suggestions = answer
        suggesting = answer.isEmpty ? nil : field
        highlighted = 0
    }

    public func moveSuggestion(by step: Int) {
        guard !suggestions.isEmpty else { return }
        highlighted = min(max(highlighted + step, 0), suggestions.count - 1)
    }

    @discardableResult
    public func acceptSuggestion() -> Bool {
        guard let field = suggesting, suggestions.indices.contains(highlighted) else { return false }
        set(field, to: suggestions[highlighted].accepted)
        dismissSuggestions()
        return true
    }

    public func dismissSuggestions() {
        suggestions = []
        suggesting = nil
        highlighted = 0
    }

    public init(id: Int64, draft: DraftFfi) {
        self.id = id
        self.draft = draft
        to = draft.to
        cc = draft.cc
        bcc = draft.bcc
        // Shown from the start when they hold somebody: `reply_all` puts every other original
        // recipient in `cc`, and a hidden one cannot be removed.
        showsCopyFields = !draft.cc.isEmpty || !draft.bcc.isEmpty
        subject = draft.subject
        bodyHtml = draft.bodyHtml
        rich = draft.rich
        account = draft.account
        from = draft.from
        remindAt = draft.remindAt
        labels = draft.labels
        labelsFromThread =
            draft.id == 0 && !draft.labels.isEmpty && (draft.kind == .reply || draft.kind == .replyAll)
        // A rich draft keeps its document whole: the quote is a block of it, not a fold.
        if !draft.rich, let fold = Self.fold(draft.body) {
            body = fold.written
            quoteFold = fold
        } else {
            body = draft.body
        }
        htmlAtSwitch = bodyHtml
        textAtSwitch = plainText
    }

    /// The subject is in the title bar so compose windows can be told apart in the Window menu.
    public var title: String {
        let trimmed = subject.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "New message" : trimmed
    }

    /// The path is abbreviated the way a person writes it (`~/Library/…`).
    public var footer: String {
        "draft in \(PostioPath.abbreviated(draft.path)) · \(outgoingShape(rich: sendsRich))"
    }

    /// `nil` until there is more than one person on it. A reply-to-all to a large list looks
    /// exactly like a reply until it is sent.
    public var recipientSummary: String? { PostioFFI.recipientSummary(draft: edited) }

    public var sendsRich: Bool { rich }

    public var bodyEditable: Bool { !isHandedOff && !isFinishing && !sent }
    public var marksApply: Bool { rich && bodyEditable }

    /// Reported by the editing bridge on selection changes and edits, so a toolbar toggle reflects
    /// the document rather than guessing.
    public var caretMarks: Set<String> = []

    public func isMarkActive(_ command: String) -> Bool { caretMarks.contains(command) }

    /// The button lives in SwiftUI and the document in an `NSViewRepresentable`, so the press is
    /// left for the surface's next update.
    public struct MarkRequest: Equatable, Sendable {
        public let command: String
        /// Bold is a toggle: a request keyed only on the command would look unchanged the second
        /// time and the second press would be swallowed.
        public let serial: Int
        public let href: String?
    }

    public private(set) var markRequest: MarkRequest?
    private var marksAsked = 0

    /// Beside the draft: `edited` never reads it, so it is not saved, synced or sent until taken.
    public internal(set) var suggestion: SuggestionFfi?

    public internal(set) var draftNote: String?

    public struct InsertRequest: Equatable, Sendable {
        public let paragraphs: [String]
        public let replacing: ReplacingFfi
        public let serial: Int
    }

    public private(set) var insertRequest: InsertRequest?
    private var insertsAsked = 0

    public struct SuggestionUndo: Equatable, Sendable {
        public let body: String
        public let serial: Int
    }

    /// A plain draft has no document to undo in, so the step is held here for the window's undo.
    public private(set) var suggestionUndo: SuggestionUndo?

    @ObservationIgnored public var selectionReader: (() -> String?)?
    @ObservationIgnored public var imageRemover: ((String) -> Void)?

    func takeSuggestion(_ paragraphs: [String], replacing: ReplacingFfi) {
        guard !sourceShown, !isHandedOff else { return }
        insertsAsked += 1
        if rich {
            insertRequest = InsertRequest(paragraphs: paragraphs, replacing: replacing, serial: insertsAsked)
            return
        }
        suggestionUndo = SuggestionUndo(body: body, serial: insertsAsked)
        body = plainWithSuggestion(body: body, paragraphs: paragraphs, replacing: replacing)
    }

    public func undoSuggestion() {
        guard let undo = suggestionUndo else { return }
        suggestionUndo = nil
        body = undo.body
    }

    var rewriteSource: (selected: String?, draft: DraftFfi?) {
        guard !sourceShown else { return (nil, nil) }
        return (rich ? selectionReader?() : nil, edited)
    }

    public internal(set) var subjectSuggestion: SubjectSuggestion?
    public private(set) var subjectUndo: String?
    @ObservationIgnored private var takingSubject = false

    @discardableResult
    public func takeSubjectSuggestion() -> Bool {
        guard let offered = subjectSuggestion else { return false }
        let before = subject
        takingSubject = true
        subject = offered.text
        takingSubject = false
        subjectSuggestion = nil
        subjectUndo = before
        return true
    }

    public func dismissSubjectSuggestion() { subjectSuggestion = nil }

    public func undoSubject() {
        guard let before = subjectUndo else { return }
        subject = before
    }

    public struct PasteMarkdownRequest: Equatable, Sendable {
        public let text: String
        public let serial: Int
    }

    public private(set) var pasteMarkdownRequest: PasteMarkdownRequest?
    private var pastesAsked = 0

    public func wantsPasteMarkdown(_ text: String) {
        guard marksApply, !sourceShown else { return }
        pastesAsked += 1
        pasteMarkdownRequest = PasteMarkdownRequest(text: text, serial: pastesAsked)
    }

    public private(set) var codeLanguageRequest = 0

    /// Only the surface knows the caret, so this only asks the coordinator to look.
    public func wantsCodeLanguage() {
        guard marksApply else { return }
        guard !sourceShown else {
            editorNotice = codeLanguageWords().notInACodeBlock
            return
        }
        codeLanguageRequest += 1
    }

    /// The coordinator's: it alone can see the caret is outside a code block.
    public func refuseCodeLanguage(_ reason: String) {
        editorNotice = reason
    }

    public private(set) var formattingRequest = 0

    public func wantsFormatting() {
        guard marksApply, !sourceShown else { return }
        formattingRequest += 1
    }

    public private(set) var source: (any MarkdownSourceProtocol)?
    public var sourceShown: Bool { source != nil }
    public private(set) var sourceText = ""
    public var sourceSelection = NSRange(location: 0, length: 0)
    public private(set) var sourceRevision = 0
    public private(set) var editorNotice: String?
    public private(set) var noticeUndoes = false
    @ObservationIgnored var makeSource: (String) -> any MarkdownSourceProtocol = { MarkdownSource(html: $0) }
    @ObservationIgnored private var htmlAtSource: String?
    @ObservationIgnored private var typedBeforeNarrowing: String?

    public func toggleSource() {
        guard marksApply else { return }
        guard let source else {
            openSource(typed: nil)
            return
        }
        let closed = source.close(text: sourceText)
        typedBeforeNarrowing = closed.notice == nil ? nil : sourceText
        bodyHtml = closed.html
        self.source = nil
        editorNotice = closed.notice
        noticeUndoes = closed.notice != nil
    }

    public func sourceChanged(_ text: String) {
        guard let source, text != sourceText else { return }
        sourceText = text
        bodyHtml = source.close(text: text).html
    }

    /// Markdown pasted while the source is shown is already its own words: a splice, not a parse.
    public func pasteIntoSource(_ text: String) {
        guard sourceShown else { return }
        let replaced = (sourceText as NSString).replacingCharacters(in: sourceSelection, with: text)
        let caret = sourceSelection.location + (text as NSString).length
        sourceSelection = NSRange(location: caret, length: 0)
        sourceChanged(replaced)
    }

    public func formatSource(_ command: String) -> Bool {
        guard let source else { return false }
        let start = UInt32(sourceSelection.location)
        let end = UInt32(sourceSelection.location + sourceSelection.length)
        guard let edit = source.edit(command: command, text: sourceText, startUtf16: start, endUtf16: end)
        else { return false }
        sourceSelection = NSRange(location: Int(edit.startUtf16), length: Int(edit.endUtf16 - edit.startUtf16))
        sourceChanged(edit.text)
        sourceRevision += 1
        return true
    }

    public private(set) var tableRequest = 0

    /// The coordinator decides between the picker and a new table: only the document knows whether
    /// the caret is in a cell.
    public func wantsTable() {
        guard marksApply, !sourceShown else { return }
        tableRequest += 1
    }

    public enum RemoteState: Equatable {
        case downloading
        case refused(String)
    }

    public private(set) var remoteStates: [String: RemoteState] = [:]
    public private(set) var bodyRevision = 0

    public var remoteImages: [RemoteImageFfi] {
        guard marksApply else { return [] }
        let html = bodyHtml ?? ""
        if let remoteRead, remoteRead.html == html { return remoteRead.images }
        let images = PostioFFI.remoteImages(html: html)
        remoteRead = (html, images)
        return images
    }

    @ObservationIgnored private var remoteRead: (html: String, images: [RemoteImageFfi])?

    public func remoteWarning(key: String) -> String? {
        remoteImagesWarning(count: UInt32(remoteImages.count), key: key)
    }

    public func attachRemote(_ href: String?, key: String, through session: PostioSession?) {
        guard marksApply else { return }
        let target = href ?? remoteImages.map(\.href).first { remoteStates[$0] != .downloading }
        guard let target, let session else {
            editorNotice = remoteImageWords().none
            noticeUndoes = false
            return
        }
        let id = draft.id
        download(target) {
            try await session.downloadRemoteImage(id, href: target, key: key)
        } attach: { draft, image in
            try await session.attachDownloadedImage(draft, image)
        }
    }

    @ObservationIgnored private var downloads: [String: UUID] = [:]

    @discardableResult
    func download<Picture>(
        _ href: String,
        fetch: @escaping @MainActor () async throws -> Picture,
        attach: @escaping @MainActor (DraftFfi, Picture) async throws -> InlineImageFfi
    ) -> Task<Void, Never>? {
        guard !sent, !isFinishing, downloads[href] == nil, remoteImages.contains(where: { $0.href == href }) else {
            return nil
        }
        let token = UUID()
        downloads[href] = token
        remoteStates[href] = .downloading
        return Task { [weak self] in
            // Never put a network wait ahead of autosave. Only the local attachment needs
            // a draft snapshot, taken after earlier writes have returned the stored row.
            let fetched: Result<Picture, Error>
            do { fetched = .success(try await fetch()) }
            catch { fetched = .failure(error) }
            guard let self, downloads[href] == token else { return }
            await enqueueWrite { [self] in
                guard downloads[href] == token else { return }
                defer { downloads[href] = nil }
                guard !sent, !isFinishing, remoteImages.contains(where: { $0.href == href }) else {
                    remoteStates[href] = nil
                    return
                }
                attachmentWrites += 1
                defer { attachmentWrites -= 1 }
                do {
                    let inserted = try await attach(edited, fetched.get())
                    draft = inserted.draft
                    remoteStates[href] = nil
                    rewriteBody(attachRemoteImageInto(
                        html: bodyHtml ?? "", href: href, contentId: inserted.contentId))
                } catch {
                    remoteStates[href] = .refused(Self.refusal(error))
                }
            }.value
        }
    }

    func cancelDownloads() {
        for href in downloads.keys { remoteStates[href] = nil }
        downloads.removeAll()
    }

    public func unlinkRemote(_ href: String) {
        downloads[href] = nil
        remoteStates[href] = nil
        rewriteBody(unlinkRemoteImage(html: bodyHtml ?? "", href: href))
    }

    private func rewriteBody(_ html: String) {
        bodyHtml = html
        bodyRevision += 1
        guard source != nil else { return }
        let reopened = makeSource(html)
        source = reopened
        sourceText = reopened.text()
        sourceSelection = NSRange(location: min(sourceSelection.location, (sourceText as NSString).length), length: 0)
        sourceRevision += 1
    }

    public func richEdited(_ html: String) {
        bodyHtml = html
        editorNotice = nil
        noticeUndoes = false
        typedBeforeNarrowing = nil
    }

    public func undoNarrowing() {
        guard let typed = typedBeforeNarrowing else { return }
        bodyHtml = htmlAtSource
        openSource(typed: typed)
    }

    private func openSource(typed: String?) {
        htmlAtSource = bodyHtml
        let opened = makeSource(bodyHtml ?? "")
        source = opened
        sourceText = typed ?? opened.text()
        sourceSelection = NSRange(location: (sourceText as NSString).length, length: 0)
        sourceRevision += 1
        typedBeforeNarrowing = nil
        editorNotice = nil
        noticeUndoes = false
    }

    /// A request, not a call: the address comes from a sheet, which a command cannot put up.
    public var wantsLink = false

    /// `Recovery::Confirm` in the registry: a command that discarded on the spot would be a
    /// destructive verb with no way back.
    public var wantsDiscard = false

    /// The file comes from an open panel, which a command cannot present.
    public var wantsAttachment = false

    public var wantsImage = false

    /// The part is already in the store and on the draft; what is left is placing it in the
    /// document, once.
    public struct ImageRequest: Equatable, Sendable {
        public let contentId: String
        public let alt: String
        public let serial: Int
    }

    public private(set) var imageRequest: ImageRequest?
    private var imagesAsked = 0

    public var wantsRemind = false

    public var wantsSchedule = false

    /// Ignored on a plain draft: the keyboard reaches this too, and ⌘B over a document that cannot
    /// carry marks has nothing to apply to.
    public func applyMark(_ command: String, href: String? = nil) {
        guard marksApply else { return }
        marksAsked += 1
        markRequest = MarkRequest(command: command, serial: marksAsked, href: href)
    }

    /// "Whichever surface is active is authoritative" says nothing about the moment of the switch,
    /// when the field about to become authoritative is stale: everything typed in Rich went into
    /// the document, so without this Plain then send queued an empty message (#1293). Words already
    /// in the plain field are kept while the document is as Rich found it; once written in, the
    /// document is newer and `text` replaces them.
    public func switchedToPlain(text: String) {
        rich = false
        if body.isEmpty || bodyHtml != htmlAtSwitch {
            body = text
            quoteFold = nil
        }
        textAtSwitch = plainText
    }

    /// New drafts open plain, so turning Rich on met an empty document with the person's words
    /// gone. Marks are kept while the plain text is as it was; words written in Plain since are
    /// newer and replace them.
    public func switchedToRich(html: String) {
        rich = true
        if (bodyHtml ?? "").isEmpty || plainText != textAtSwitch {
            bodyHtml = html
        }
        htmlAtSwitch = bodyHtml
    }

    public var plainText: String { body + (quoteFold?.quote ?? "") }

    private var htmlAtSwitch: String?
    private var textAtSwitch: String?

    /// A plain draft has no document to hold a picture, and a handed-off one may not be written
    /// from this window. Both are said, since doing nothing is indistinguishable from broken.
    public func askForImage() {
        guard marksApply else {
            status = isHandedOff
                ? "This draft is open in another editor, so nothing can be added to its body here."
                : "A picture goes in the body of a rich message. Turn on Rich to put one there."
            return
        }
        wantsImage = true
    }

    public func insertImage(
        _ bytes: Data, mimeType: String, through session: PostioSession?,
        ready: (@MainActor (InlineImageFfi) -> Void)? = nil
    ) {
        guard let session, marksApply else { return }
        queueImage(ready: ready) { try session.insertImage(bytes, mimeType: mimeType, into: $0) }
    }

    public func insertImage(from file: URL, through session: PostioSession?) {
        guard let session, marksApply else { return }
        queueImage { snapshot in
            let unreadable = ComposeError.Refused(message: "That picture could not be read.")
            guard (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
                  let handle = try? FileHandle(forReadingFrom: file) else { throw unreadable }
            defer { try? handle.close() }
            guard let size = try? handle.seekToEnd() else { throw unreadable }
            let limit = maxAttachmentBytes()
            guard size <= limit else {
                let shown = ByteCountFormatter.string(fromByteCount: Int64(limit), countStyle: .binary)
                throw ComposeError.Refused(message: "That picture exceeds the \(shown) attachment limit.")
            }
            // The file can grow after the size check. Never pass a partial image to the store.
            guard (try? handle.seek(toOffset: 0)) != nil,
                  let bytes = try? handle.read(upToCount: Int(size) + 1),
                  bytes.count == Int(size) else { throw unreadable }
            guard let mime = MimeType.ofImage(bytes) else {
                throw ComposeError.Refused(message: "That file is not an image. Use Attach file to send it alongside.")
            }
            return try session.insertImage(bytes, mimeType: mime, into: snapshot)
        }
    }

    private func queueImage(
        ready: (@MainActor (InlineImageFfi) -> Void)? = nil,
        _ insert: @escaping @Sendable (DraftFfi) throws -> InlineImageFfi
    ) {
        changeAttachments { [self] in
            let snapshot = edited
            let inserted = try await Task.detached(priority: .userInitiated) { try insert(snapshot) }.value
            ready?(inserted)
            took(inserted)
        }
    }

    public func took(_ inserted: InlineImageFfi) {
        draft = inserted.draft
        imagesAsked += 1
        imageRequest = ImageRequest(
            contentId: inserted.contentId, alt: inserted.alt,
            serial: imagesAsked)
        status = nil
    }

    public func refuseLink(_ href: String) {
        status = "A message can only link to http, https or mailto — not \(href)."
    }

    /// `nil` says nothing, the right answer when nothing was lost: announcing every paste would
    /// train people to ignore the one that mattered.
    public func tookPaste(_ pasted: PastedFfi) {
        // Only the sentence: the surface inserts the paste at the caret and the bridge reports the
        // document back on `input`, so writing the body here would replace everything typed.
        status = pasted.dropped
    }


    public var edited: DraftFfi {
        var edited = draft
        edited.to = to
        edited.cc = cc
        edited.bcc = bcc
        edited.subject = subject
        edited.body = plainText
        edited.bodyHtml = bodyHtml
        edited.rich = rich
        edited.account = account
        edited.from = from
        edited.remindAt = remindAt
        edited.labels = labels
        return edited
    }

    public private(set) var showsCopyFields: Bool = false

    /// They refuse to hide while they hold addresses (GTK's rule): hiding a field that holds
    /// somebody makes a recipient invisible.
    public func toggleCopyFields() {
        if showsCopyFields && (!cc.isEmpty || !bcc.isEmpty) { return }
        showsCopyFields.toggle()
    }

    // The first write assigns the row. Take each snapshot only after its predecessor returns.
    @discardableResult
    func enqueueWrite(_ action: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let previous = pendingWrite
        let task = Task {
            await previous?.value
            await action()
        }
        pendingWrite = task
        return task
    }

    @discardableResult
    private func finish(_ action: @escaping @MainActor (DraftFfi) async -> String?) -> Task<Void, Never>? {
        guard !isFinishing, !sent else { return nil }
        // Send keeps a pending download as the link already shown in the warning.
        cancelDownloads()
        isFinishing = true
        return enqueueWrite { [self] in
            defer { isFinishing = false }
            status = await action(edited)
            sent = status == nil
        }
    }

    public func discard(through discard: @escaping @MainActor (Int64) async -> String?) async {
        await finish { draft in
            guard draft.id != 0 else { return nil }
            return await discard(draft.id)
        }?.value
    }

    public var isDirty: Bool { edited != draft }

    public func save(through session: PostioSession) {
        enqueueWrite { [self] in
            guard !sent else { return }
            let snapshot = edited
            let saved = await Task.detached(priority: .userInitiated) { session.saveDraft(snapshot) }.value
            _ = recordSave(saved)
        }
    }

    public static let notSaved = "This draft could not be saved."

    func recordSave(_ saved: DraftFfi?) -> Bool {
        guard let saved else {
            status = Self.notSaved
            return false
        }
        draft = saved
        savedAt = Date()
        if status == Self.notSaved { status = nil }
        return true
    }

    private var attachmentWrites = 0

    public var changingAttachments: Bool { attachmentWrites > 0 }

    private static func refusal(_ error: Error) -> String {
        if case let ComposeError.Refused(message) = error { return message }
        return "The attachment could not be stored."
    }

    private func changeAttachments(_ change: @escaping @MainActor () async throws -> Void) {
        guard !sent, !isFinishing else { return }
        attachmentWrites += 1
        enqueueWrite { [self] in
            defer { attachmentWrites -= 1 }
            do {
                try await change()
            } catch {
                status = Self.refusal(error)
            }
        }
    }

    public func attach(_ files: [URL], through session: PostioSession?) {
        guard let session, !files.isEmpty else { return }
        changeAttachments { [self] in
            var refused: [String] = []
            for file in files {
                let snapshot = edited
                do {
                    draft = try await Task.detached(priority: .userInitiated) {
                        try session.attach(file, to: snapshot)
                    }.value
                } catch {
                    refused.append("\(file.lastPathComponent): \(Self.refusal(error))")
                }
            }
            status = refused.isEmpty ? nil : refused.joined(separator: "\n")
        }
    }

    /// `when` is epoch milliseconds. A refusal keeps the window open for correction.
    public func send(at when: Int64? = nil, through session: PostioSession?) {
        guard let session, !changingAttachments else { return }
        finish { draft in
            await Task.detached(priority: .userInitiated) {
                if let when { return session.sendDraftLater(draft, at: when) }
                return session.sendDraft(draft)
            }.value
        }
    }

    public func detach(_ attachment: AttachmentFfi, through session: PostioSession?) {
        guard let session else { return }
        // Before the write takes its snapshot, so the saved body does not point at a part it lost.
        if let contentId = attachment.inlineContentId { imageRemover?(contentId) }
        changeAttachments { [self] in
            let snapshot = edited
            draft = try await Task.detached(priority: .userInitiated) {
                try session.detach(attachment.id, from: snapshot)
            }.value
            status = nil
        }
    }

    public var attachments: [AttachmentFfi] { draft.attachments }

    public private(set) var handedOffTo: String?

    /// Another editor holds the draft; two writers would each silently undo the other.
    public var isHandedOff: Bool { handedOffTo != nil }

    public var editor = ""

    public func refreshEditor() {
        editor = ComposeHandoff.configuredEditor()
    }

    /// The draft is saved first, since an editor on a body Postio has not written down is one crash
    /// from being the only copy. Not `$EDITOR`: a Finder-launched app has no shell environment
    /// (#1288). A refusal takes the draft straight back, so the window is never left read-only
    /// waiting for an editor that never opened.
    public func handOff(
        through session: PostioSession?,
        open: (URL) async -> String?
    ) async {
        guard let session, !isHandedOff else { return }
        let path: String
        do {
            path = try session.beginHandoff(of: edited)
        } catch {
            status = error.localizedDescription
            return
        }
        draft = session.saveDraft(edited) ?? draft
        handedOffTo = path

        if let complaint = await open(URL(fileURLWithPath: path)) {
            status = complaint
            takeBack(through: session)
        } else {
            status = "Editing elsewhere. This window is read-only until you come back."
        }
    }

    public func takeBack(through session: PostioSession?) {
        guard let session, let path = handedOffTo else { return }
        do {
            draft = try session.endHandoff(of: edited, at: path)
            body = draft.body
            quoteFold = nil
            handedOffTo = nil
            status = nil
        } catch {
            // Left out there on purpose: the file is still the newer copy,
            // and a failed read that dropped the hand-off would strand it.
            status = error.localizedDescription
        }
    }
}
