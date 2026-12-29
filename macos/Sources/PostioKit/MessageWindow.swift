import Foundation
import Observation
import PostioFFI

public protocol MessageWindowSource: AnyObject, Sendable {
    func focusMessageView(message: Int64, index: UInt32, total: UInt32) -> FocusMessageViewFfi
    func focusReaderDocument(
        message: Int64, remote: RemoteImagesFfi, chosen: TreatmentFfi?, mainWidth: Int32
    ) -> FocusReaderDocumentFfi
    func openChoices(_ message: Int64, _ document: String) -> OpenChoicesFfi
    func openAttachment(_ message: Int64, _ attachment: Int64) throws -> String
    func saveAttachment(_ message: Int64, _ attachment: Int64, to: String) throws -> String
    func saveAttachments(_ message: Int64, folder: String) throws -> String
    /// `nil` when recorded, else why not. Writes, so never on the main actor.
    func activateUnsubscribe(_ message: Int64) -> String?
    func listMailOffer(_ message: Int64) -> ListMailOfferFfi?
    func clearListMail(_ message: Int64, _ delete: Bool) -> String?
    func readingAttachment(_ name: String) -> String
    func attachmentSummary(_ attachment: Int64, name: String) async -> AttachmentSaidFfi
    func describingAttachment(_ name: String) -> String
    func imageDescription(_ attachment: Int64, name: String) async -> AttachmentSaidFfi
    func describableImages(_ message: Int64) -> [Int64]
    func focusTranslatedDocument(message: Int64, text: String, mainWidth: Int32)
        -> FocusReaderDocumentFfi
    func translationRefusal(_ shown: TranslationFfi) -> String?
    func earlierAbout(_ message: Int64) async -> EarlierFfi?
    func openConversation(_ link: String)
}

extension PostioSession: MessageWindowSource {}

/// Holds what the controller left on screen and fetches what to draw off the main actor, dropping
/// answers a later step overtook. No AppKit, so iOS stays reachable (#1264).
@MainActor
@Observable
public final class MessageWindowModel {
    public struct Place: Equatable, Sendable {
        public let message: Int64
        public let index: UInt32
        public let total: UInt32
    }

    public struct Download: Equatable, Sendable {
        public let message: Int64
        public let from: String
        public let to: String
    }

    public struct Said: Equatable, Sendable {
        public let title: String
        public let statements: [AttachmentStatementFfi]
    }

    /// Chrome and body are read together so neither is drawn over the other message's.
    public struct Screen: Equatable, Sendable {
        public let message: Int64
        public let view: FocusMessageViewFfi
        public let document: FocusReaderDocumentFfi
    }

    /// Waits this long for a body's first paint; a body that never reports still shows.
    public static let drawPatience: Duration = .milliseconds(200)

    public private(set) var place: Place?
    public private(set) var shown: Int64?
    public private(set) var displayed: Int64?
    public private(set) var view: FocusMessageViewFfi?
    public private(set) var document: FocusReaderDocumentFfi?
    /// Incremented whenever `.bodyLoaded` arrives for the open message so `WKWebView` reloads even
    /// when `document.html` is unchanged (e.g., an inline `cid:` image just finished downloading).
    public private(set) var bodyRevision: UInt64 = 0
    /// Drawn out of sight until its body is drawn (`bodyDrawn`), so `j` never shows a header over
    /// the last body.
    public private(set) var incoming: Screen?
    public private(set) var chosen: TreatmentFfi?
    /// The body keeps the place being read when the last document only switched treatment.
    public private(set) var keepsScroll = false
    public private(set) var moreOpen = false
    public private(set) var find = FindInMessage()
    public private(set) var unsubscribing = Unsubscribing()

    public private(set) var bar: ThreadBarFfi?
    public private(set) var kicker = ""
    public var walkPlace: String? {
        guard !kicker.isEmpty, let place = bar?.place, !place.isEmpty else { return nil }
        return place
    }
    public private(set) var olderBanner: ThreadBannerFfi?
    /// Overlays the foot; the window never moves by itself.
    public private(set) var newReply: ThreadBannerFfi?
    public private(set) var offer: ThreadBannerFfi?
    public private(set) var replyTo: String?
    public private(set) var matchBanner: MatchBannerFfi?
    public var searchWords = ""

    /// Kept while open so `j` and `k` never resize the window.
    public private(set) var mainWidth: Int32 = 0

    public var isOpen: Bool { place != nil }

    @ObservationIgnored private let engine: any MessageWindowSource
    @ObservationIgnored private let report: (Bool, Bool) -> Void
    @ObservationIgnored private let gate = RenderGate()
    @ObservationIgnored private let documentGate = RenderGate()
    @ObservationIgnored private let pending = RenderTasks()
    @ObservationIgnored private var reading = false
    @ObservationIgnored private var queuedRead: (message: Int64, keepingScroll: Bool)?
    @ObservationIgnored private var dwell: DwellClock?
    @ObservationIgnored private let markRead: (Int64) -> Void
    @ObservationIgnored private let matchEdge: (Bool) -> Void
    /// The next message shows its first match going forward, its last going back.
    @ObservationIgnored private var arriving: Bool?
    @ObservationIgnored private var passage: (message: Int64, quote: String)?
    /// The one place a chosen attachment leaves Postio.
    @ObservationIgnored private let handOff: (URL) -> Void
    public private(set) var notice: String?
    public private(set) var said: Said?
    private var dismissedWarning: Int64?
    /// What the model sees in the shown message's pictures, by attachment, for VoiceOver to read.
    /// Filled only while VoiceOver is on, apart from the work `settled` waits for: a fresh window
    /// shows after that, and must not wait on a model.
    public private(set) var descriptions: [Int64: String] = [:]
    public private(set) var summary: ThreadSummaryFfi?
    /// Other conversations about the displayed message. Asked once its words are drawn and apart
    /// from the work `settled` waits for, so neither the body nor a fresh window waits on the scan.
    public private(set) var earlier: EarlierFfi?
    @ObservationIgnored private var earlierFor: Int64?
    @ObservationIgnored private var earlierTask: Task<Void, Never>?
    @ObservationIgnored private var noticeTask: Task<Void, Never>?
    @ObservationIgnored private let voiceOver: @MainActor () -> Bool
    @ObservationIgnored private var describedFor: Int64?
    @ObservationIgnored private var describing: Task<Void, Never>?
    /// A pair macOS has not installed, for its own sheet to offer. Set only by the answer to the
    /// person's Translate, so a message merely opened downloads nothing.
    public private(set) var download: Download?
    @ObservationIgnored private var translated: (message: Int64, text: String)?
    @ObservationIgnored private var away = false
    /// Not started again for this message until another is shown.
    @ObservationIgnored private var settledRead: Int64?

    public init(
        source: any MessageWindowSource,
        report: @escaping (Bool, Bool) -> Void,
        markRead: @escaping (Int64) -> Void = { _ in },
        matchEdge: @escaping (Bool) -> Void = { _ in },
        handOff: @escaping (URL) -> Void = { _ in },
        voiceOver: @escaping @MainActor () -> Bool = { false },
        schedule: @escaping @MainActor (TimeInterval, @escaping () -> Void) -> DwellClock.Cancellable =
            DwellClock.afterOnMain
    ) {
        engine = source
        self.report = report
        self.markRead = markRead
        self.matchEdge = matchEdge
        self.handOff = handOff
        self.voiceOver = voiceOver
        dwell = DwellClock(schedule: schedule) { [weak self] message in
            self?.dwellRanOut(message)
        }
    }

    /// A message open behind another app is not being read: the clock stops and restarts on return.
    public func setAppActive(_ active: Bool) {
        away = !active
        if away {
            dwell?.stop()
        } else if let shown, settledRead != shown {
            armDwell()
        }
    }

    public func readStateSet() {
        settledRead = shown
        dwell?.stop()
    }

    private func armDwell() {
        guard place != nil, !away, let shown else {
            dwell?.stop()
            return
        }
        dwell?.cursorMoved(to: shown)
    }

    private func dwellRanOut(_ message: Int64) {
        settledRead = message
        guard place != nil, shown == message else { return }
        markRead(message)
    }

    /// `true` when the window was closed and opens now, which sets its frame; a step answers `false`.
    @discardableResult
    public func open(message: Int64, index: UInt32, total: UInt32, mainWidth: Int32) -> Bool {
        let fresh = place == nil
        let next = Place(message: message, index: index, total: total)
        guard next != place || shown != message else { return false }
        if fresh { self.mainWidth = mainWidth }
        place = next
        let wasOpen = (moreOpen, find.isOpen)
        moreOpen = false
        find.close()
        if wasOpen != (false, false) { tell() }
        show(message)
        return fresh
    }

    public func said(_ thread: FocusIntents.ThreadSaid) {
        switch thread {
        case let .bar(view): bar = view.chips.isEmpty ? nil : view
        case let .kicker(text): kicker = text
        case let .olderBanner(banner): olderBanner = banner
        case let .newReply(banner): newReply = banner
        case let .offer(banner): offer = banner
        case let .replyTo(text): replyTo = text
        case let .matchBanner(banner): matchBanner = banner
        }
    }

    public func closed() {
        bar = nil
        kicker = ""
        olderBanner = nil
        newReply = nil
        offer = nil
        replyTo = nil
        matchBanner = nil
        arriving = nil
        dwell?.stop()
        settledRead = nil
        _ = gate.begin()
        _ = documentGate.begin()
        queuedRead = nil
        let wasOpen = (moreOpen, find.isOpen)
        place = nil
        shown = nil
        displayed = nil
        incoming = nil
        view = nil
        document = nil
        chosen = nil
        keepsScroll = false
        moreOpen = false
        find.close()
        unsubscribing.clear()
        notice = nil
        noticeTask?.cancel()
        said = nil
        dismissedWarning = nil
        descriptions = [:]
        describedFor = nil
        describing?.cancel()
        translated = nil
        download = nil
        summary = nil
        earlier = nil
        earlierFor = nil
        earlierTask?.cancel()
        if wasOpen != (false, false) { tell() }
    }

    public func unsubscribeState(of message: Int64) -> Unsubscribing.State {
        unsubscribing.state(of: message)
    }

    /// Only on deliberate activation: the boundary re-derives the list from the message id and
    /// refuses one that offers nothing. A repeat press in flight does nothing.
    public func unsubscribe() {
        guard let message = displayed, unsubscribing.begin(message) else { return }
        let source = engine
        pending.run { [weak self] in
            let complaint = await Task.detached { source.activateUnsubscribe(message) }.value
            guard let self, self.place != nil else { return }
            self.unsubscribing.finish(message, complaint: complaint)
            guard complaint == nil else { return }
            let offer = await Task.detached { source.listMailOffer(message) }.value
            guard let offer, self.place != nil else { return }
            self.unsubscribing.offerSweep(
                message,
                .init(summary: offer.summary, button: offer.button, delete: offer.delete))
        }
    }

    /// `true` deletes, `false` archives, `nil` dismisses. One command on those messages, so one undo.
    public func clearListMail(delete: Bool?) {
        guard let message = displayed else { return }
        unsubscribing.answerSweep(message)
        guard let delete else { return }
        let source = engine
        pending.run {
            _ = await Task.detached { source.clearListMail(message, delete) }.value
        }
    }

    public func takeUpOffer() {
        guard let message = displayed,
            case .clearing(let sweep) = unsubscribing.state(of: message)
        else { return }
        clearListMail(delete: sweep.delete)
    }

    /// The header's date was made when the view was read; the scroll is kept (#2356).
    public func timesChanged() {
        guard let message = displayed else { return }
        read(message, keepingScroll: true)
    }

    /// A failure is a sentence, never an empty file. Off the main actor: it may reach the server.
    public func openAttachment(_ attachment: Int64) {
        guard let message = displayed else { return }
        let source = engine
        pending.run { [weak self] in
            let opened = await Task.detached { () -> Result<String, Error> in
                Result { try source.openAttachment(message, attachment) }
            }.value
            guard let self, self.place != nil else { return }
            switch opened {
            case let .success(path):
                self.handOff(URL(fileURLWithPath: path))
            case let .failure(error):
                if case let PartsError.Refused(message) = error {
                    self.say(message)
                } else {
                    self.say(String(describing: error))
                }
            }
        }
    }

    public func offerAttachments(present: @escaping (OpenChoicesFfi) -> Void) {
        guard let message = displayed else { return }
        let source = engine
        let shown = document?.html ?? ""
        pending.run { [weak self] in
            let choices = await Task.detached { source.openChoices(message, shown) }.value
            guard let self, self.displayed == message else { return }
            if let nothing = choices.nothing {
                self.say(nothing)
            } else {
                present(choices)
            }
        }
    }

    public func askWhatsIn(_ attachment: Int64, name: String) {
        guard displayed != nil else { return }
        let source = engine
        say(source.readingAttachment(name))
        ask { await source.attachmentSummary(attachment, name: name) }
    }

    public func askDescribe(_ attachment: Int64, name: String) {
        guard displayed != nil else { return }
        let source = engine
        say(source.describingAttachment(name))
        ask { await source.imageDescription(attachment, name: name) }
    }

    private func ask(_ answer: @escaping @Sendable () async -> AttachmentSaidFfi) {
        pending.run { [weak self] in
            let answer = await Task.detached { await answer() }.value
            guard let self, self.place != nil else { return }
            switch answer {
            case let .said(title, statements):
                self.said = Said(title: title, statements: statements)
            case let .notice(words):
                self.say(words)
            }
        }
    }

    /// Whether `message` may show the warning its view carries.
    public func warns(_ message: Int64) -> Bool {
        dismissedWarning != message
    }

    public func warningDismissed(_ message: Int64) {
        guard shown == message else { return }
        dismissedWarning = message
    }

    private func describeForVoiceOver(_ message: Int64, parts: [FocusAttachmentFfi]) {
        guard describedFor != message else { return }
        describedFor = message
        descriptions = [:]
        describing?.cancel()
        guard !parts.isEmpty, voiceOver() else { return }
        let source = engine
        describing = Task { [weak self] in
            let pictures = await Task.detached { source.describableImages(message) }.value
            for part in parts where pictures.contains(part.id) {
                let answer = await Task.detached {
                    await source.imageDescription(part.id, name: part.name)
                }.value
                guard let self, !Task.isCancelled, self.displayed == message else { return }
                if case let .said(_, statements) = answer, let seen = statements.first?.text {
                    self.descriptions[part.id] = seen
                }
            }
        }
    }

    public func translation(message: Int64, shown: TranslationFfi?) {
        guard place != nil, self.shown == message else { return }
        switch shown {
        case let .translated(text, _, _):
            translated = (message, text)
            loadDocument(keepingScroll: false)
        case nil:
            guard translated != nil else { return }
            translated = nil
            loadDocument(keepingScroll: false)
        case let .notInstalled(from, to):
            download = Download(message: message, from: from, to: to)
        case let refused?:
            if let words = engine.translationRefusal(refused) { say(words) }
        }
    }

    /// `true` when Translate is to be asked again: the pair is here now and the message still is.
    public func downloadAnswered(installed: Bool) -> Bool {
        guard let asked = download else { return false }
        download = nil
        return installed && shown == asked.message
    }

    private func documentReader(_ message: Int64) -> @Sendable () -> FocusReaderDocumentFfi {
        let source = engine
        let chosen = chosen
        let width = mainWidth
        if let translated, translated.message == message {
            let text = translated.text
            return { source.focusTranslatedDocument(message: message, text: text, mainWidth: width) }
        }
        return {
            source.focusReaderDocument(
                message: message, remote: .blocked, chosen: chosen, mainWidth: width)
        }
    }

    public func dismissSaid() {
        said = nil
    }

    public func openLink(_ target: String) {
        guard place != nil, let url = URL(string: target) else { return }
        handOff(url)
    }

    public func saveAttachment(_ attachment: Int64, to file: URL) {
        guard let message = displayed else { return }
        let source = engine
        let path = file.path
        saving { try source.saveAttachment(message, attachment, to: path) }
    }

    public func saveAttachments(to folder: URL) {
        guard let message = displayed else { return }
        let source = engine
        let path = folder.path
        saving { try source.saveAttachments(message, folder: path) }
    }

    private func saving(_ save: @escaping @Sendable () throws -> String) {
        pending.run { [weak self] in
            let saved = await Task.detached { () -> Result<String, Error> in
                Result { try save() }
            }.value
            guard let self, self.place != nil else { return }
            switch saved {
            case let .success(words):
                self.say(words)
            case let .failure(error):
                if case let PartsError.Refused(message) = error {
                    self.say(message)
                } else {
                    self.say(String(describing: error))
                }
            }
        }
    }

    private func say(_ words: String) {
        notice = words
        noticeTask?.cancel()
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    public func apply(_ verb: ReaderVerbFfi) {
        guard place != nil else { return }
        switch verb {
        case .closeMore:
            moreOpen = false
            tell()
        case .showMore:
            moreOpen = true
            tell()
        case .closeFind:
            find.close()
            tell()
        case .findInMessage:
            find.open()
            tell()
        case .findNext:
            _ = find.next()
        case .findPrevious:
            _ = find.previous()
        case .nextMatch:
            arriving = nil
            find.nextWithin(searchWords)
        case .prevMatch:
            arriving = nil
            find.previousWithin(searchWords)
        case .switchTreatment:
            guard let shownTreatment = document?.treatmentShown else { return }
            chosen = shownTreatment == .paper ? .appColours : .paper
            loadDocument(keepingScroll: true)
        }
    }

    public func keepForSender(_ keep: (String, TreatmentFfi) -> Void) {
        guard let document, let sender = document.sender else { return }
        keep(sender, document.treatmentShown)
        chosen = nil
        loadDocument(keepingScroll: true)
    }

    public func setFindQuery(_ text: String) {
        find.setQuery(text)
    }

    public func found(_ any: Bool) {
        let ranOut = !any && find.request?.bounded == true
        let backwards = find.request?.backwards ?? false
        find.found(any)
        if ranOut {
            arriving = !backwards
            matchEdge(!backwards)
        }
    }

    public func settled() async {
        await pending.settled()
    }

    private func tell() {
        report(moreOpen, find.isOpen)
    }

    public func refreshBody(_ message: Int64, loaded: Bool) {
        guard place != nil, shown == message else { return }
        if loaded { bodyRevision &+= 1 }
        read(message, keepingScroll: displayed == message)
    }

    public func networkReturned() {
        if let shown { refreshBody(shown, loaded: false) }
    }

    public func bodyDrawn(_ message: Int64) {
        guard let incoming, incoming.message == message else { return }
        put(incoming)
    }

    private func show(_ message: Int64) {
        shown = message
        incoming = nil
        chosen = nil
        dismissedWarning = nil
        translated = nil
        download = nil
        settledRead = nil
        armDwell()
        read(message, keepingScroll: false)
    }

    private func read(_ message: Int64, keepingScroll: Bool) {
        guard let place else { return }
        let token = gate.begin()
        let documentToken = documentGate.begin()
        // A key held down can outrun both the database and the renderer.
        if reading {
            queuedRead = (message, keepingScroll)
            return
        }
        reading = true
        let source = engine
        let readDocument = documentReader(message)
        pending.run { [weak self] in
            let (view, document) = await Task.detached {
                async let view = source.focusMessageView(
                    message: message, index: place.index, total: place.total)
                async let document = readDocument()
                return await (view, document)
            }.value
            guard let self else { return }
            self.reading = false
            if let queued = self.queuedRead {
                self.queuedRead = nil
                self.read(queued.message, keepingScroll: queued.keepingScroll)
                return
            }
            guard self.gate.isCurrent(token), self.documentGate.isCurrent(documentToken) else { return }
            let next = Screen(message: message, view: view, document: document)
            if self.displayed == nil || self.displayed == message {
                self.put(next, keepingScroll: keepingScroll)
            } else {
                self.incoming = next
                self.pending.run { [weak self] in
                    try? await Task.sleep(for: Self.drawPatience)
                    self?.bodyDrawn(message)
                }
            }
        }
    }

    private func put(_ screen: Screen, keepingScroll: Bool = false) {
        incoming = nil
        keepsScroll = keepingScroll
        displayed = screen.message
        view = screen.view
        document = screen.document
        describeForVoiceOver(screen.message, parts: screen.view.attachments)
        arrive(at: screen.message)
        if earlierFor != screen.message { askEarlier(about: screen.message) }
    }

    private func askEarlier(about message: Int64) {
        earlierFor = message
        earlier = nil
        earlierTask?.cancel()
        let source = engine
        earlierTask = Task { [weak self] in
            let found = await Task.detached { await source.earlierAbout(message) }.value
            guard let self, self.displayed == message, self.earlierFor == message else { return }
            self.earlier = found
        }
    }

    public func openEarlier(_ row: EarlierRowFfi) {
        guard place != nil else { return }
        engine.openConversation(row.link)
    }

    public func showSummary(_ view: ThreadSummaryFfi?) {
        summary = view
        if let reference = view?.reference {
            showPassage(reference.quote, in: reference.message)
        }
    }

    /// Today opened `message` for the sentence its why line quotes: select it once it is drawn.
    public func showPassage(_ quote: String, in message: Int64) {
        passage = (message, quote)
        if displayed == message { arrive(at: message) }
    }

    private func arrive(at message: Int64) {
        let backwards = arriving.map { !$0 } ?? false
        arriving = nil
        if let passage, passage.message == message {
            self.passage = nil
            pending.run { [weak self] in
                try? await Task.sleep(for: Self.drawPatience)
                guard let self, self.displayed == message else { return }
                self.find.select(passage.quote)
            }
            return
        }
        guard !searchWords.isEmpty else { return }
        pending.run { [weak self] in
            try? await Task.sleep(for: Self.drawPatience)
            guard let self, self.displayed == message, self.matchBanner != nil
            else { return }
            self.find.arrive(self.searchWords, backwards: backwards)
        }
    }

    private func loadDocument(keepingScroll: Bool) {
        guard let message = shown else { return }
        guard displayed == message else {
            read(message, keepingScroll: false)
            return
        }
        let token = documentGate.begin()
        let readDocument = documentReader(message)
        pending.run { [weak self] in
            let document = await Task.detached { readDocument() }.value
            guard let self, self.documentGate.isCurrent(token), self.displayed == message else { return }
            self.keepsScroll = keepingScroll
            self.document = document
        }
    }

    nonisolated static func sentence(_ error: SessionError) -> String {
        switch error {
        case let .StoreUnavailable(message), let .KeyringLocked(message),
             let .StoreFromAnotherBuild(message), let .StoreUnderAnotherKey(message),
             let .RuntimeUnavailable(message):
            return message
        }
    }
}
