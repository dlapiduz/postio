import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct MessageWindowModelTests {
    final class Source: MessageWindowSource, @unchecked Sendable {
        private let lock = NSLock()
        private var _views: [(Int64, UInt32, UInt32)] = []
        private var _documents: [(Int64, TreatmentFfi?, Int32)] = []
        var shown: TreatmentFfi = .paper
        var hold: DispatchSemaphore?

        var views: [(Int64, UInt32, UInt32)] { lock.withLock { _views } }
        var documents: [(Int64, TreatmentFfi?, Int32)] { lock.withLock { _documents } }

        func focusMessageView(message: Int64, index: UInt32, total: UInt32) -> FocusMessageViewFfi {
            lock.withLock { _views.append((message, index, total)) }
            var view = MessageWindowModelTests.view(message)
            view.attachments = (parts[message] ?? []).map {
                FocusAttachmentFfi(id: $0, name: "\($0).png", size: "2 MB", saveName: "\($0).png")
            }
            return view
        }

        func focusReaderDocument(
            message: Int64, remote: RemoteImagesFfi, chosen: TreatmentFfi?, mainWidth: Int32
        ) -> FocusReaderDocumentFfi {
            lock.withLock { _documents.append((message, chosen, mainWidth)) }
            if let hold { hold.wait() }
            return MessageWindowModelTests.document(shown: chosen ?? shown, of: message)
        }

        private var _activated: [Int64] = []
        var refusal: String?
        var activated: [Int64] { lock.withLock { _activated } }

        private var _opened: [(Int64, Int64)] = []
        var opened: [(Int64, Int64)] { lock.withLock { _opened } }
        var written: Result<String, Error> = .success("/tmp/postio-test/report.pdf")
        var choices = OpenChoicesFfi(
            links: [], parts: [], nothing: "Nothing to open", save: "Save", saveAll: "Save all",
            whatsInIt: nil, describe: nil)
        private var _asked: [(Int64, String)] = []
        var asked: [(Int64, String)] { lock.withLock { _asked } }

        func openChoices(_ message: Int64, _ document: String) -> OpenChoicesFfi {
            lock.withLock { _asked.append((message, document)) }
            return choices
        }

        private var _saved: [(Int64, Int64?, String)] = []
        var saved: [(Int64, Int64?, String)] { lock.withLock { _saved } }
        var saving: Result<String, Error> = .success("Saved report.pdf")

        func saveAttachment(_ message: Int64, _ attachment: Int64, to: String) throws -> String {
            lock.withLock { _saved.append((message, attachment, to)) }
            return try saving.get()
        }

        func saveAttachments(_ message: Int64, folder: String) throws -> String {
            lock.withLock { _saved.append((message, nil, folder)) }
            return try saving.get()
        }

        func openAttachment(_ message: Int64, _ attachment: Int64) throws -> String {
            lock.withLock { _opened.append((message, attachment)) }
            return try written.get()
        }

        func activateUnsubscribe(_ message: Int64) -> String? {
            lock.withLock { _activated.append(message) }
            return refusal
        }

        var leftBehind: ListMailOfferFfi?
        private var _cleared: [(Int64, Bool)] = []
        var cleared: [(Int64, Bool)] { lock.withLock { _cleared } }

        func listMailOffer(_ message: Int64) -> ListMailOfferFfi? { leftBehind }

        func clearListMail(_ message: Int64, _ delete: Bool) -> String? {
            lock.withLock { _cleared.append((message, delete)) }
            return nil
        }

        var said: AttachmentSaidFfi = .notice(words: "Nothing to say about report.pdf")
        private var _summarised: [Int64] = []
        var summarised: [Int64] { lock.withLock { _summarised } }

        func readingAttachment(_ name: String) -> String { "Reading \(name)\u{2026}" }

        func attachmentSummary(_ attachment: Int64, name: String) async -> AttachmentSaidFfi {
            lock.withLock { _summarised.append(attachment) }
            return said
        }

        var parts: [Int64: [Int64]] = [:]
        var seen: [Int64: AttachmentSaidFfi] = [:]
        var pictures: [Int64: [Int64]] = [:]
        private var _described: [Int64] = []
        var described: [Int64] { lock.withLock { _described } }

        func describingAttachment(_ name: String) -> String { "Looking at \(name)\u{2026}" }

        func imageDescription(_ attachment: Int64, name: String) async -> AttachmentSaidFfi {
            lock.withLock { _described.append(attachment) }
            return seen[attachment] ?? .notice(words: "Nothing to say about \(name)")
        }

        func describableImages(_ message: Int64) -> [Int64] { pictures[message] ?? [] }

        private var _translated: [(Int64, String)] = []
        var translated: [(Int64, String)] { lock.withLock { _translated } }

        func focusTranslatedDocument(message: Int64, text: String, mainWidth: Int32)
            -> FocusReaderDocumentFfi
        {
            lock.withLock { _translated.append((message, text)) }
            var document = MessageWindowModelTests.document(shown: .appColours, of: message)
            document.html = "<pre>\(text)</pre>"
            document.translation = MessageWindowModelTests.translatedWords
            return document
        }

        func translationRefusal(_ shown: TranslationFfi) -> String? {
            switch shown {
            case .translated, .notInstalled: nil
            case .sameLanguage: "Already in your language"
            default: "Could not be translated"
            }
        }

        var earlier: EarlierFfi?
        var earlierHold: DispatchSemaphore?
        private var _earlierAsked: [Int64] = []
        var earlierAsked: [Int64] { lock.withLock { _earlierAsked } }
        private var _followed: [String] = []
        var followed: [String] { lock.withLock { _followed } }

        func earlierAbout(_ message: Int64) async -> EarlierFfi? {
            lock.withLock { _earlierAsked.append(message) }
            holdEarlier()
            return earlier
        }

        private func holdEarlier() {
            earlierHold?.wait()
        }

        func openConversation(_ link: String) {
            lock.withLock { _followed.append(link) }
        }
    }

    static func harbor(_ words: String = "A harbor at dawn.") -> AttachmentSaidFfi {
        .said(title: "About photo.png", statements: [AttachmentStatementFfi(text: words, place: "")])
    }

    nonisolated static let translatedWords = TranslatedWordsFfi(
        note: "Translated on this Mac",
        verb: FocusVerbFfi(command: "back", label: "Original", folds: false),
        replaces: "translate_message")

    static func english(_ text: String = "Hello, the invoice is attached.") -> TranslationFfi {
        .translated(text: text, from: "de", to: "en")
    }

    nonisolated static func view(_ message: Int64) -> FocusMessageViewFfi {
        let action = FocusRowActionFfi(command: "dismiss_marker", label: "Dismiss")
        return FocusMessageViewFfi(
            message: message, subject: "Harbor API draft v3", position: "Message 1 of 3",
            labels: [], addLabel: action,
            fields: [], date: "Today, 15:22", marker: nil, dismiss: action, warning: nil, actions: [],
            more: nil, attachments: [], signed: nil,
            validationCode: nil, copyCodeLabel: "Copy code", codeLabel: "Code")
    }

    nonisolated static func document(shown: TreatmentFfi, of message: Int64 = 0) -> FocusReaderDocumentFfi {
        FocusReaderDocumentFfi(
            html: "<p>\(message)</p>", notice: nil, caveat: nil, senderWarning: nil, unsubscribe: nil,
            treatmentShown: shown,
            treatmentClassified: .paper, renderMode: nil, sender: "news@example.com",
            senderChoice: nil, windowWidth: 720, columnWidth: shown == .paper ? 640 : 560,
            foldsIntoMore: false, paperFloor: 0.85, translation: nil)
    }

    final class Reports { var said: [(Bool, Bool)] = [] }

    static func model(_ source: Source) -> (MessageWindowModel, Reports) {
        let reports = Reports()
        let model = MessageWindowModel(source: source) { more, finding in
            reports.said.append((more, finding))
        }
        return (model, reports)
    }

    @Test func aDismissedWarningStaysDownForTheMessageBeingReadOnly() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.warns(7))
        model.warningDismissed(8)
        #expect(model.warns(7), "another message's dismissal")
        model.warningDismissed(7)
        #expect(!model.warns(7))
        model.timesChanged()
        await model.settled()
        #expect(!model.warns(7), "a reread before the store has it does not put the line back")
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.warns(8) && model.warns(7))
    }

    @Test func aTranslationTakesTheBodysPlaceMarkedAndEscPutsTheOriginalBack() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()

        model.translation(message: 7, shown: Self.english())
        await model.settled()
        #expect(source.translated.map(\.0) == [7] && source.translated.first?.1 == "Hello, the invoice is attached.")
        #expect(model.document?.html == "<pre>Hello, the invoice is attached.</pre>")
        #expect(model.document?.translation == Self.translatedWords)
        #expect(!model.keepsScroll, "a translation is read from its top")
        #expect(model.view?.message == 7, "the header is the message's own")

        model.timesChanged()
        await model.settled()
        #expect(model.document?.translation != nil, "a redraw keeps the translation")

        model.translation(message: 7, shown: nil)
        await model.settled()
        #expect(model.document?.html == "<p>7</p>" && model.document?.translation == nil)
        model.timesChanged()
        await model.settled()
        #expect(model.document?.translation == nil, "and it stays the original")
    }

    @Test func aTranslationBelongsToItsMessageOnly() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.translation(message: 8, shown: Self.english())
        await model.settled()
        #expect(source.translated.isEmpty && model.document?.translation == nil, "a late answer for another message")

        model.translation(message: 7, shown: Self.english())
        await model.settled()
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.displayed == 8 && model.document?.translation == nil)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.document?.translation == nil, "coming back shows the original")
    }

    @Test func macOSsSheetIsAskedForOnlyByAPairThatIsNotInstalled() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.download == nil, "opening a message asks macOS for nothing")
        model.translation(message: 7, shown: Self.english())
        model.translation(message: 7, shown: nil)
        await model.settled()
        #expect(model.download == nil)

        model.translation(message: 7, shown: .notInstalled(from: "de", to: "en"))
        #expect(model.download == .init(message: 7, from: "de", to: "en"))
        #expect(model.notice == nil, "the sheet is the answer; nothing else is said")
        #expect(model.document?.translation == nil)

        #expect(model.downloadAnswered(installed: true), "the pair is here: ask again")
        #expect(model.download == nil)
        #expect(!model.downloadAnswered(installed: true), "once")
    }

    @Test func aSheetTurnedDownOrOutlivedAsksNothingAgain() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.translation(message: 7, shown: .notInstalled(from: "de", to: "en"))
        #expect(!model.downloadAnswered(installed: false))
        #expect(model.download == nil)

        model.translation(message: 7, shown: .notInstalled(from: "de", to: "en"))
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.download == nil, "the sheet does not follow to another message")
        #expect(!model.downloadAnswered(installed: true))

        model.translation(message: 8, shown: .notInstalled(from: "de", to: "en"))
        model.closed()
        #expect(model.download == nil)
    }

    @Test func aTranslationThatDidNotHappenSaysWhyInTheEnginesWords() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.translation(message: 7, shown: .sameLanguage)
        #expect(model.notice == "Already in your language")
        #expect(model.document?.translation == nil && source.translated.isEmpty)
        model.translation(message: 7, shown: .failed)
        #expect(model.notice == "Could not be translated")
        #expect(model.download == nil, "a failure is not a reason to offer a download")
    }

    @Test func returnOpensTheRowsMessageAndSaysTheWindowIsNew() async {
        let source = Source()
        let (model, _) = Self.model(source)
        #expect(!model.isOpen)
        #expect(model.open(message: 7, index: 2, total: 9, mainWidth: 1440), "a fresh open")
        await model.settled()
        #expect(model.isOpen)
        #expect(model.view?.message == 7)
        #expect(model.document?.windowWidth == 720)
        #expect(source.views.map(\.0) == [7] && source.views.first?.1 == 2)
        #expect(source.documents.first?.2 == 1440, "sized from the main window's width")
    }

    @Test func jReplacesTheContentWithoutReopening() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(!model.open(message: 8, index: 3, total: 9, mainWidth: 1024), "the same window")
        await model.settled()
        #expect(model.view?.message == 8)
        #expect(model.place?.index == 3)
        #expect(
            source.documents.last?.2 == 1440,
            "the window keeps the width it opened with, so j never resizes it")
    }

    static func until(_ done: () -> Bool) async throws {
        for _ in 0..<400 where !done() {
            try await Task.sleep(for: .milliseconds(5))
        }
    }

    @Test func keyRepeatReadsOnlyTheLastMessageWaitingBehindASlowDocument() async {
        let source = Source()
        let hold = DispatchSemaphore(value: 0)
        source.hold = hold
        let (model, _) = Self.model(source)
        model.open(message: 1, index: 0, total: 12, mainWidth: 900)
        for index in 1..<12 {
            model.open(message: Int64(index + 1), index: UInt32(index), total: 12, mainWidth: 900)
        }
        for _ in 0..<12 { hold.signal() }
        await model.settled()
        #expect(source.views.map(\.0) == [1, 12])
        #expect(source.documents.map(\.0) == [1, 12])
        #expect(model.view?.message == 12)
        #expect(model.document?.html == "<p>12</p>")
    }

    @Test func twoWindowPresentationsCanWaitForTheSameRead() async {
        let source = Source()
        let hold = DispatchSemaphore(value: 0)
        source.hold = hold
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 0, total: 1, mainWidth: 900)
        let (starts, started) = AsyncStream.makeStream(of: Void.self)
        let presentations = (0..<2).map { _ in
            Task { @MainActor in
                started.yield(())
                await model.settled()
                return model.displayed
            }
        }
        for await _ in starts.prefix(2) {}
        hold.signal()
        for presentation in presentations {
            let shown = await presentation.value
            #expect(shown == 7)
        }
    }

    @Test func aStepKeepsTheMessageWholeUntilTheNextBodyIsRead() async throws {
        // A header over the last message's body, or over none, is what the window flickered through
        // on every `j`.
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        let hold = DispatchSemaphore(value: 0)
        source.hold = hold
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        try await Self.until { source.views.contains { $0.0 == 8 } }
        try await Task.sleep(for: .milliseconds(50))
        #expect(model.view?.message == 7, "no header over a body not yet read")
        #expect(model.document?.html == "<p>7</p>")
        hold.signal()
        source.hold = nil
        try await Self.until { model.incoming != nil }
        #expect(model.incoming?.message == 8, "read whole, and drawn out of sight")
        #expect(model.view?.message == 7, "nor until that body is drawn")
        model.bodyDrawn(7)
        #expect(model.displayed == 7, "only the incoming body puts itself on screen")
        model.bodyDrawn(8)
        #expect(model.displayed == 8 && model.incoming == nil)
        #expect(model.view?.message == 8 && model.document?.html == "<p>8</p>")
        #expect(!model.keepsScroll, "a new message is read from its top")
    }

    @Test func aBodyThatNeverSaysItIsDrawnIsShownAnyway() async throws {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.displayed == 7, "a fresh window has nothing to keep, so waits for nothing")
        let started = ContinuousClock.now
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.displayed == 8)
        #expect(ContinuousClock.now - started >= MessageWindowModel.drawPatience)
    }

    @Test func theSameMessageAgainReadsNothing() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(source.views.count == 1)
    }

    @Test func aStepThatOvertakesALoadIsTheOneDrawn() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        model.open(message: 8, index: 3, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.view?.message == 8, "a stale answer is dropped, not drawn")
    }

    @Test func shiftOAsksForTheOtherTreatmentAndKeepsTheChrome() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.document?.treatmentShown == .paper)
        model.apply(.switchTreatment)
        await model.settled()
        #expect(source.documents.last?.1 == .appColours)
        #expect(model.document?.treatmentShown == .appColours)
        #expect(source.views.count == 1, "the chrome is the same message's")
        #expect(model.keepsScroll, "the switch keeps the place being read")
        model.apply(.switchTreatment)
        await model.settled()
        #expect(source.documents.last?.1 == .paper)
    }

    @Test func aBodyThatLandsWhileOpenIsReadAgainInPlace() async {
        // #1788: the window drew "Downloading this message" and never looked again when the words
        // came.
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.apply(.switchTreatment)
        await model.settled()
        let documents = source.documents.count
        let revision = model.bodyRevision
        model.refreshBody(8, loaded: true)
        await model.settled()
        #expect(source.documents.count == documents, "a body nobody is reading")
        #expect(model.bodyRevision == revision)
        model.refreshBody(7, loaded: true)
        await model.settled()
        #expect(source.documents.count == documents + 1)
        #expect(model.bodyRevision == revision + 1, "inline images can arrive without changing HTML")
        #expect(source.documents.last?.0 == 7)
        #expect(source.documents.last?.1 == .appColours, "the treatment chosen stays")
        #expect(source.views.last?.0 == 7, "its chips too: a fetch replaces them")
        #expect(model.keepsScroll, "the place being read stays")
        #expect(model.place?.message == 7 && model.shown == 7)
    }

    @Test func theOpenMessageIsReadAgainWhenTheNetworkReturns() async {
        // #1986: the plate said "Offline" and the network returning re-read nothing, so nothing
        // asked for the body.
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        let documents = source.documents.count
        let revision = model.bodyRevision
        model.networkReturned()
        await model.settled()
        #expect(source.documents.count == documents + 1)
        #expect(source.documents.last?.0 == 7)
        #expect(model.keepsScroll)
        #expect(model.bodyRevision == revision, "an unchanged page should stay on screen")
    }

    @Test func aStepTheControllerTookShowsItsMessageInPlace() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        let fresh = model.open(message: 5, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(!fresh)
        #expect(model.shown == 5)
        #expect(source.views.last.map { [$0.0, Int64($0.1), Int64($0.2)] } == [5, 2, 9])
    }

    @Test func moreAndFindAreReportedSoBackClosesThemFirst() async {
        let source = Source()
        let (model, reports) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.apply(.showMore)
        model.apply(.findInMessage)
        model.apply(.closeMore)
        model.apply(.closeFind)
        #expect(reports.said.map { [$0.0, $0.1] } == [[true, false], [true, true], [false, true], [false, false]])
        #expect(!model.moreOpen && !model.find.isOpen)
    }

    @Test func findStepsAskTheViewToSearchAgain() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.apply(.findInMessage)
        model.setFindQuery("Friday")
        let first = model.find.request
        model.apply(.findNext)
        #expect(model.find.request != first)
        model.apply(.findPrevious)
        #expect(model.find.request?.backwards == true)
    }

    @Test func theFindRunningOutInASearchWindowSaysSoAndTheNextMessageGetsItsFirstMatch() async {
        let source = Source()
        var edges: [Bool] = []
        let model = MessageWindowModel(
            source: source, report: { _, _ in }, matchEdge: { edges.append($0) })
        model.searchWords = "rate limit headers"
        model.open(message: 103, index: 0, total: 3, mainWidth: 1440)
        await model.settled()
        model.said(.matchBanner(MatchBannerFfi(
            text: "x", next: "Next", nextKey: "cmd+g", back: "Back to results", backKey: "escape")))

        model.apply(.nextMatch)
        #expect(model.find.request?.query == "rate limit headers", "the search's words, no bar typed")
        #expect(model.find.request?.bounded == true, "it stops at the last match instead of going round")
        #expect(!model.find.isOpen)
        model.found(true)
        #expect(edges.isEmpty, "a match was found: nothing to say")

        model.apply(.nextMatch)
        model.found(false)
        #expect(edges == [true], "the matches ran out going forward")

        model.open(message: 105, index: 0, total: 3, mainWidth: 1440)
        await model.settled()
        for _ in 0..<200 where model.find.request == nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.find.request?.backwards == false)
        #expect(model.find.request?.bounded == false, "arriving never counts as running out")
        model.found(false)
        #expect(edges == [true], "a message whose match is in a file is not an edge")

        model.apply(.prevMatch)
        model.found(false)
        #expect(edges == [true, false])
    }

    @Test func aWindowNotOpenedFromASearchHasNoMatchBanner() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(model.matchBanner == nil)
        model.said(.matchBanner(MatchBannerFfi(
            text: "x", next: "Next", nextKey: nil, back: "Back to results", backKey: nil)))
        #expect(model.matchBanner?.back == "Back to results")
        model.closed()
        #expect(model.matchBanner == nil)
    }

    @Test func closingForgetsTheMessage() async {
        let source = Source()
        let (model, reports) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.apply(.showMore)
        model.closed()
        #expect(!model.isOpen)
        #expect(model.view == nil && model.document == nil && !model.moreOpen)
        #expect(reports.said.last.map { [$0.0, $0.1] } == [false, false])
        #expect(model.open(message: 7, index: 2, total: 9, mainWidth: 1440), "a fresh open again")
    }

    @Test func alwaysForThisSenderKeepsWhatIsShownAndAsksAgain() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.apply(.switchTreatment)
        await model.settled()
        var kept: [(String, TreatmentFfi)] = []
        model.keepForSender { kept.append(($0, $1)) }
        await model.settled()
        #expect(kept.map(\.0) == ["news@example.com"])
        #expect(kept.map(\.1) == [.appColours], "what was shown when it was pressed")
        #expect(model.chosen == nil)
        #expect(source.documents.last?.1 == nil, "asked again as the sender's own")
    }

    @Test func unsubscribingRecordsOneActivationForTheMessageOnScreen() async throws {
        // Opening records nothing, and pressing twice (the button, then `M`) records once (#1585).
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        #expect(source.activated.isEmpty, "reading a message records nothing")
        #expect(model.unsubscribeState(of: 7) == .offered)

        model.unsubscribe()
        model.unsubscribe()
        try await Self.until { model.unsubscribeState(of: 7) == .left }
        #expect(model.unsubscribeState(of: 7) == .left, "the banner goes once it is recorded")
        #expect(source.activated == [7])
    }

    @Test func aListThatLeftMailBehindOffersToClearItAndDeletesNothingUntilAnswered() async throws {
        let source = Source()
        source.leftBehind = ListMailOfferFfi(
            summary: "Unsubscribed from news.example.org. 14 messages from it are still here",
            count: 14, button: "Archive 14", delete: false)
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()

        model.unsubscribe()
        try await Self.until {
            if case .clearing = model.unsubscribeState(of: 7) { return true }
            return false
        }
        #expect(source.cleared.isEmpty, "offered, not done")

        model.clearListMail(delete: true)
        try await Self.until { !source.cleared.isEmpty }
        #expect(source.cleared.map(\.0) == [7] && source.cleared.map(\.1) == [true])
        #expect(model.unsubscribeState(of: 7) == .left, "answered, so the banner goes")
    }

    @Test func theConfiguredDeleteIsTheOneActionTheOfferHands() async throws {
        let source = Source()
        source.leftBehind = ListMailOfferFfi(
            summary: "s", count: 2, button: "Delete 2", delete: true)
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.unsubscribe()
        try await Self.until {
            if case .clearing(let sweep) = model.unsubscribeState(of: 7) {
                return sweep.button == "Delete 2" && sweep.delete
            }
            return false
        }
        #expect(source.cleared.isEmpty, "offered, not done")
    }

    @Test func theOffersKeyTakesUpTheOneConfiguredAction() async throws {
        let source = Source()
        source.leftBehind = ListMailOfferFfi(
            summary: "s", count: 2, button: "Delete 2", delete: true)
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.takeUpOffer()
        #expect(source.cleared.isEmpty, "no offer on screen, nothing to take")

        model.unsubscribe()
        try await Self.until {
            if case .clearing = model.unsubscribeState(of: 7) { return true }
            return false
        }
        model.takeUpOffer()
        try await Self.until { !source.cleared.isEmpty }
        #expect(source.cleared.map(\.0) == [7] && source.cleared.map(\.1) == [true])
        #expect(model.unsubscribeState(of: 7) == .left, "taken, so the banner goes")
    }

    @Test func dismissingTheOfferSendsNothing() async throws {
        let source = Source()
        source.leftBehind = ListMailOfferFfi(
            summary: "s", count: 2, button: "Archive 2", delete: false)
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.unsubscribe()
        try await Self.until {
            if case .clearing = model.unsubscribeState(of: 7) { return true }
            return false
        }
        model.clearListMail(delete: nil)
        #expect(model.unsubscribeState(of: 7) == .left)
        #expect(source.cleared.isEmpty)
    }

    @Test func aRefusedUnsubscribeSaysWhyAndCanBePressedAgain() async throws {
        let source = Source()
        source.refusal = "There is no list to leave."
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()

        model.unsubscribe()
        try await Self.until { model.unsubscribeState(of: 7) != .leaving }
        #expect(model.unsubscribeState(of: 7) == .failed("There is no list to leave."))
        source.refusal = nil
        model.unsubscribe()
        try await Self.until { model.unsubscribeState(of: 7) == .left }
        #expect(source.activated == [7, 7])
    }

    @Test func unsubscribingWithNoMessageOnScreenDoesNothing() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.unsubscribe()
        await model.settled()
        #expect(source.activated.isEmpty)
    }

    @Test func closingTheWindowForgetsWhatWasLeft() async throws {
        let source = Source()
        let (model, _) = Self.model(source)
        model.open(message: 7, index: 2, total: 9, mainWidth: 1440)
        await model.settled()
        model.unsubscribe()
        try await Self.until { model.unsubscribeState(of: 7) == .left }
        model.closed()
        #expect(model.unsubscribeState(of: 7) == .offered)
    }

    private func settle(_ model: MessageWindowModel, until done: () -> Bool) async {
        for _ in 0..<200 where !done() { try? await Task.sleep(for: .milliseconds(10)) }
    }

    @Test func clickingAChipWritesThePartAndHandsItToTheSystem() async {
        let source = Source()
        var handed: [URL] = []
        let model = MessageWindowModel(source: source, report: { _, _ in }, handOff: { handed.append($0) })
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.openAttachment(41)
        await settle(model) { !handed.isEmpty }
        #expect(source.opened.map(\.1) == [41])
        #expect(source.opened.map(\.0) == [7], "the part of the message on screen")
        #expect(handed == [URL(fileURLWithPath: "/tmp/postio-test/report.pdf")])
    }

    @Test func aPartThatCannotBeHadIsASentenceAndOpensNothing() async {
        let source = Source()
        source.written = .failure(PartsError.Refused(message: "This account is not syncing"))
        var handed: [URL] = []
        let model = MessageWindowModel(source: source, report: { _, _ in }, handOff: { handed.append($0) })
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.openAttachment(41)
        await settle(model) { model.notice != nil }
        #expect(model.notice == "This account is not syncing")
        #expect(handed.isEmpty)
    }

    @Test func oWithNothingToOpenSaysSoAndOffersNoMenu() async {
        let source = Source()
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        var offered: [OpenChoicesFfi] = []
        model.offerAttachments { offered.append($0) }
        await settle(model) { model.notice != nil }
        #expect(model.notice == "Nothing to open")
        #expect(offered.isEmpty)
    }

    @Test func aOffersTheLinksOnScreenAndTheParts() async {
        let source = Source()
        source.choices = OpenChoicesFfi(
            links: [OpenLinkFfi(words: "the report", target: "https://example.com/report")],
            parts: [FocusAttachmentFfi(id: 41, name: "report.pdf", size: "48 KB", saveName: "report.pdf")],
            nothing: nil, save: "Save", saveAll: "Save all", whatsInIt: nil, describe: nil)
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        var offered: [OpenChoicesFfi] = []
        model.offerAttachments { offered.append($0) }
        await settle(model) { !offered.isEmpty }
        #expect(offered.first?.parts.map(\.id) == [41])
        #expect(offered.first?.links.map(\.target) == ["https://example.com/report"])
        #expect(source.asked.map(\.0) == [7])
        #expect(source.asked.map(\.1) == ["<p>7</p>"], "the links are the document's on screen")
        #expect(model.notice == nil)
    }

    @Test func aLinkChosenIsHandedToTheSystemAsItIs() async {
        let source = Source()
        var handed: [URL] = []
        let model = MessageWindowModel(source: source, report: { _, _ in }, handOff: { handed.append($0) })
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.openLink("https://example.com/report?q=1")
        #expect(handed == [URL(string: "https://example.com/report?q=1")!])
    }

    @Test func askingWhatIsInAPartSaysItIsReadingThenShowsWhatTheModelSaid() async {
        let source = Source()
        let statements = [AttachmentStatementFfi(text: "The total due is 99 EUR.", place: "Page 2")]
        source.said = .said(title: "What's in report.pdf", statements: statements)
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.askWhatsIn(41, name: "report.pdf")
        #expect(model.notice == "Reading report.pdf\u{2026}", "said at once, before the model answers")
        await settle(model) { model.said != nil }
        #expect(source.summarised == [41])
        #expect(model.said?.title == "What's in report.pdf")
        #expect(model.said?.statements == statements)
        model.dismissSaid()
        #expect(model.said == nil)
    }

    @Test func describingAPictureSaysItIsLookingThenShowsWhatTheModelSees() async {
        let source = Source()
        source.seen[42] = Self.harbor()
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.askDescribe(42, name: "photo.png")
        #expect(model.notice == "Looking at photo.png\u{2026}", "said at once, before the model answers")
        await settle(model) { model.said != nil }
        #expect(source.described == [42])
        #expect(model.said?.title == "About photo.png")
        #expect(model.said?.statements.map(\.text) == ["A harbor at dawn."])

        model.askDescribe(43, name: "chart.png")
        await settle(model) { model.notice == "Nothing to say about chart.png" }
    }

    @Test func withVoiceOverOnAShownMessagesPicturesAreDescribedUnasked() async {
        let source = Source()
        source.parts = [7: [41, 42, 43], 8: [44]]
        source.pictures = [7: [42, 43], 8: [44]]
        source.seen = [42: Self.harbor(), 44: Self.harbor("A receipt.")]
        let model = MessageWindowModel(source: source, report: { _, _ in }, voiceOver: { true })
        _ = model.open(message: 7, index: 0, total: 2, mainWidth: 1440)
        await settle(model) { source.described.count == 2 }
        await model.settled()
        #expect(source.described == [42, 43], "the pictures, not the other attachment")
        #expect(model.descriptions == [42: "A harbor at dawn."], "only what the model could say")
        #expect(model.said == nil && model.notice == nil, "nothing is shown or said for it")

        _ = model.open(message: 8, index: 1, total: 2, mainWidth: 1440)
        await settle(model) { model.descriptions[44] != nil }
        #expect(model.descriptions == [44: "A receipt."], "the last message's are gone")
        model.closed()
        #expect(model.descriptions.isEmpty)
    }

    @Test func withVoiceOverOffNoPictureIsDescribedUntilAsked() async {
        let source = Source()
        source.parts = [7: [42]]
        source.pictures = [7: [42]]
        source.seen = [42: Self.harbor()]
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        try? await Task.sleep(for: .milliseconds(50))
        await model.settled()
        #expect(source.described.isEmpty && model.descriptions.isEmpty)
    }

    @Test func aPartTheModelHasNothingToSayAboutIsANoticeAndNoSheet() async {
        let source = Source()
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.askWhatsIn(41, name: "report.pdf")
        await settle(model) { model.notice == "Nothing to say about report.pdf" }
        #expect(model.said == nil)
    }

    nonisolated static let lease = EarlierRowFfi(
        message: 41, line: "Harbor lease renewal \u{b7} Tove Lindqvist \u{b7} Mar 3",
        link: "postio://message/41")
    nonisolated static let nearby = EarlierFfi(heading: "Earlier about this", rows: [lease])

    @Test func earlierConversationsComeUnderTheMessageOnceItIsDrawnAndGoWithIt() async {
        let source = Source()
        source.earlier = Self.nearby
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 2, mainWidth: 1440)
        await model.settled()
        await settle(model) { model.earlier != nil }
        #expect(model.earlier == Self.nearby)
        #expect(source.earlierAsked == [7])

        source.earlier = nil
        _ = model.open(message: 8, index: 1, total: 2, mainWidth: 1440)
        await model.settled()
        await settle(model) { source.earlierAsked == [7, 8] && model.earlier == nil }
        #expect(model.displayed == 8)
        #expect(model.earlier == nil, "another message's conversations are not this one's")
    }

    @Test func theMessageIsDrawnWithoutWaitingForEarlierConversations() async {
        let source = Source()
        source.earlier = Self.nearby
        let hold = DispatchSemaphore(value: 0)
        source.earlierHold = hold
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        #expect(model.displayed == 7, "the words are on screen")
        #expect(model.earlier == nil)
        hold.signal()
        await settle(model) { model.earlier != nil }
        #expect(model.earlier == Self.nearby)
    }

    @Test func anAnswerForAMessageNoLongerShownIsDropped() async {
        let source = Source()
        source.earlier = Self.nearby
        let hold = DispatchSemaphore(value: 0)
        source.earlierHold = hold
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.closed()
        hold.signal()
        hold.signal()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(model.earlier == nil)
    }

    @Test func anEarlierRowOpensItsConversationByTheLinkItCarries() async {
        let source = Source()
        source.earlier = Self.nearby
        let (model, _) = Self.model(source)
        model.openEarlier(Self.lease)
        #expect(source.followed.isEmpty, "nothing is open to follow from")
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.openEarlier(Self.lease)
        #expect(source.followed == ["postio://message/41"])
    }

    nonisolated static func summary(of message: Int64, citing quote: String?) -> ThreadSummaryFfi {
        ThreadSummaryFfi(
            message: message, title: "Summary",
            body: .sections(sections: [
                SummarySectionFfi(heading: "Decided", lines: [
                    SummaryLineFfi(said: "Ada sends the deck [2]", message: message, focused: true)
                ])
            ]),
            footer: "From 3 messages", keys: [FocusHintFfi(key: "Return", label: "open")],
            reference: quote.map { SummaryReferenceFfi(message: message, quote: $0) })
    }

    @Test func aThreadsSummaryShowsOverItsMessageAndMarksTheSentenceItCites() async {
        let source = Source()
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.showSummary(Self.summary(of: 7, citing: "I will send the deck"))
        #expect(model.summary?.title == "Summary")
        for _ in 0..<200 where model.find.request == nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.find.request?.query == "I will send the deck")
        #expect(!model.find.isOpen)

        model.showSummary(nil)
        #expect(model.summary == nil, "the controller closed it")
    }

    @Test func aPassageSaidBeforeItsMessageIsDrawnIsArrivedAtOnceItIs() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.showPassage("Can you send the slides by Thursday noon?", in: 7)
        model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        for _ in 0..<200 where model.find.request == nil {
            try? await Task.sleep(for: .milliseconds(10))
        }
        #expect(model.find.request?.query == "Can you send the slides by Thursday noon?")
        #expect(!model.find.isOpen, "the passage is selected; no find bar opens")
    }

    @Test func aPassageForAnotherMessageIsNotLookedFor() async {
        let source = Source()
        let (model, _) = Self.model(source)
        model.showPassage("Can you send the slides by Thursday noon?", in: 8)
        model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        try? await Task.sleep(for: MessageWindowModel.drawPatience * 2)
        #expect(model.find.request == nil)
    }

    @Test func savingAPartWritesItWhereThePersonSaidAndSaysSo() async {
        let source = Source()
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.saveAttachment(41, to: URL(fileURLWithPath: "/tmp/postio-test/Quarterly.pdf"))
        await settle(model) { model.notice != nil }
        #expect(source.saved.map(\.0) == [7])
        #expect(source.saved.map(\.1) == [41])
        #expect(source.saved.map(\.2) == ["/tmp/postio-test/Quarterly.pdf"])
        #expect(model.notice == "Saved report.pdf", "the engine's words")
    }

    @Test func saveAllWritesIntoTheFolderChosenAndAFailureIsASentence() async {
        let source = Source()
        source.saving = .failure(PartsError.Refused(message: "There is no open store to read that message from"))
        let (model, _) = Self.model(source)
        _ = model.open(message: 7, index: 0, total: 1, mainWidth: 1440)
        await model.settled()
        model.saveAttachments(to: URL(fileURLWithPath: "/tmp/postio-test", isDirectory: true))
        await settle(model) { model.notice != nil }
        #expect(source.saved.map(\.1) == [nil], "every part, not one")
        #expect(source.saved.map(\.2) == ["/tmp/postio-test"])
        #expect(model.notice == "There is no open store to read that message from")
    }
}
