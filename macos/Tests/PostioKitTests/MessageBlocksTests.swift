import PostioFFI
import Testing

@testable import PostioKit

@Suite struct MessageBlocksTests {
    static let summary = "This message is from news.example.org"
    static let caveat = "Parts of this message could not be decoded."
    static let offer = UnsubscribeOfferFfi(
        listIdentifier: "news.example.org", summary: summary, action: "Unsubscribe")

    static let warning = ThreadBannerFfi(
        text: "\u{201c}Please confirm your password today.\u{201d} Be careful.",
        action: "Dismiss warning", key: "_")

    static func words(warning: ThreadBannerFfi? = nil, warned: Bool = true) -> MessageHeaderWords {
        let action = FocusRowActionFfi(command: "dismiss_marker", label: "Dismiss")
        let view = FocusMessageViewFfi(
            message: 7, subject: "Harbor API draft v3", position: "Message 1 of 3",
            labels: [], addLabel: action,
            fields: [
                FocusFieldFfi(
                    field: "From",
                    people: [FocusPersonFfi(name: "Ada Lovelace", address: "ada@example.com")],
                    more: nil, all: "Ada Lovelace <ada@example.com>")
            ],
            date: "Today, 15:22", marker: nil, dismiss: action, warning: warning, actions: [],
            more: nil, attachments: [], signed: nil,
            validationCode: nil, copyCodeLabel: "Copy code", codeLabel: "Code")
        return MessageHeaderWords(view: view, warned: warned, binding: { _ in nil })
    }

    static func wordsWithCode(_ code: String) -> MessageHeaderWords {
        let action = FocusRowActionFfi(command: "dismiss_marker", label: "Dismiss")
        let view = FocusMessageViewFfi(
            message: 7, subject: "Your code", position: "", labels: [], addLabel: action,
            fields: [], date: "", marker: nil, dismiss: action, warning: nil, actions: [],
            more: nil, attachments: [], signed: nil,
            validationCode: code, copyCodeLabel: "Copy code", codeLabel: "Code")
        return MessageHeaderWords(view: view, binding: { _ in nil })
    }

    @Test func aCodeLineSitsAfterTheSenderAndBeforeTheBody() {
        let words = Self.wordsWithCode("483920")
        let drawn = MessageBlock.blocks(
            words: words, document: Self.document(), unsubscribe: .offered)
        let code = drawn.firstIndex(of: .code("483920"))
        #expect(code != nil, "\(drawn)")
        #expect(code! > drawn.firstIndex(of: .sender)!)
        #expect(code! < drawn.firstIndex(of: .body)!)
        #expect(words.codeLabel == "Code")
        #expect(words.copyCodeLabel == "Copy code")
    }

    @Test func aMessageWithoutACodeHasNoCodeLine() {
        let drawn = Self.blocks(Self.document())
        #expect(!drawn.contains { if case .code = $0 { return true }; return false })
    }

    static func document(
        unsubscribe: UnsubscribeOfferFfi? = nil, caveat: String? = nil,
        senderWarning: String? = nil, translation: TranslatedWordsFfi? = nil
    ) -> FocusReaderDocumentFfi {
        FocusReaderDocumentFfi(
            html: "<p>7</p>", notice: nil, caveat: caveat, senderWarning: senderWarning, unsubscribe: unsubscribe,
            treatmentShown: .appColours, treatmentClassified: .appColours, renderMode: nil,
            sender: "ada@example.com", senderChoice: nil, windowWidth: 720, columnWidth: 560,
            foldsIntoMore: false, paperFloor: 0.85, translation: translation)
    }

    static func blocks(
        _ document: FocusReaderDocumentFfi?, state: Unsubscribing.State = .offered
    ) -> [MessageBlock] {
        MessageBlock.blocks(words: words(), document: document, unsubscribe: state)
    }

    @Test func earlierConversationsAreTheLastThingUnderTheMessageAndAbsentWhenThereAreNone() {
        let earlier = EarlierFfi(
            heading: "Earlier about this",
            rows: [
                EarlierRowFfi(
                    message: 41, line: "Harbor lease renewal \u{b7} Tove Lindqvist \u{b7} Mar 3",
                    link: "postio://message/41")
            ])
        let drawn = MessageBlock.blocks(
            words: Self.words(), document: Self.document(), unsubscribe: .offered, earlier: earlier)
        #expect(drawn.last == .earlier(earlier))
        #expect(drawn.firstIndex(of: .body)! < drawn.count - 1)
        #expect(!Self.blocks(Self.document()).contains { if case .earlier = $0 { true } else { false } })
        let unread = MessageBlock.blocks(
            words: Self.words(), document: nil, unsubscribe: .offered, earlier: earlier)
        #expect(!unread.contains(.earlier(earlier)), "nothing sits under words that are not there yet")
    }

    @Test func theHeaderSaysWhatItIsAboutAndWhoItIsFrom() {
        let drawn = Self.blocks(Self.document())
        #expect(drawn.contains(.subject("Harbor API draft v3")))
        #expect(drawn.contains(.sender))
        #expect(Self.words().fields.first?.people.first?.name == "Ada Lovelace")
        #expect(Self.words().date == "Today, 15:22")
        #expect(drawn.firstIndex(of: .sender)! < drawn.firstIndex(of: .body)!)
    }

    @Test func listMailOffersUnsubscribeBetweenTheHeaderAndTheBody() {
        let drawn = Self.blocks(Self.document(unsubscribe: Self.offer))
        let banner = drawn.firstIndex(of: .unsubscribe(Self.offer, .offered))
        #expect(banner != nil, "\(drawn)")
        if let banner {
            #expect(banner > drawn.firstIndex(of: .sender)!)
            #expect(banner < drawn.firstIndex(of: .body)!)
        }
    }

    @Test func personalMailHasNoBanner() {
        let drawn = Self.blocks(Self.document())
        #expect(drawn.contains(.body), "the column was composed")
        #expect(!drawn.contains { if case .unsubscribe = $0 { true } else { false } })
    }

    @Test func theBannerSaysWhatItIsDoingAndGoesOnceTheListIsLeft() {
        #expect(
            Self.blocks(Self.document(unsubscribe: Self.offer), state: .leaving)
                .contains(.unsubscribe(Self.offer, .leaving)))
        let left = Self.blocks(Self.document(unsubscribe: Self.offer), state: .left)
        #expect(left.contains(.body))
        #expect(
            !left.contains { if case .unsubscribe = $0 { true } else { false } },
            "its absence is the confirmation")
    }

    @Test func aFlaggedMessageSaysWhatItAsksUnderItsLabelsUntilDismissed() {
        func ids(_ words: MessageHeaderWords) -> [String] {
            MessageBlock.blocks(words: words, document: Self.document(), unsubscribe: .offered).map(\.id)
        }
        let flagged = Self.words(warning: Self.warning)
        #expect(flagged.warning == Self.warning, "the engine's sentence, verb and key")
        #expect(Array(ids(flagged).prefix(4)) == ["subject", "labels", "warning", "sender"])
        #expect(!ids(Self.words(warning: Self.warning, warned: false)).contains("warning"), "dismissed")
        #expect(!ids(Self.words()).contains("warning"), "most mail carries no line")
    }

    @Test func aTranslatedBodyIsMarkedRightAboveItAndTheOriginalIsNot() {
        let words = TranslatedWordsFfi(
            note: "Translated on this Mac",
            verb: FocusVerbFfi(command: "back", label: "Original", folds: false),
            replaces: "translate_message")
        let blocks = Self.blocks(Self.document(translation: words))
        let body = blocks.firstIndex(of: .body)
        #expect(body != nil && blocks.firstIndex(of: .translated("Translated on this Mac")) == body.map { $0 - 1 })
        #expect(!Self.blocks(Self.document()).contains { $0.id == "translated" })
    }

    @Test func aBodyThatLostAPartSaysSoUnderIt() {
        let lost = Self.blocks(Self.document(caveat: Self.caveat))
        let caveat = lost.firstIndex(of: .caveat(Self.caveat))
        #expect(caveat != nil, "\(lost)")
        if let caveat { #expect(caveat > lost.firstIndex(of: .body)!) }
        #expect(!Self.blocks(Self.document()).contains { if case .caveat = $0 { true } else { false } })
    }

    @Test func aDoubtedSenderGetsOneSentenceUnderTheirHeaderAndOrdinaryMailGetsNone() {
        let said = "This message failed sender verification: it may not be from example.org."
        let drawn = Self.blocks(Self.document(senderWarning: said))
        let at = drawn.firstIndex(of: .senderWarning(said))
        #expect(at != nil, "\(drawn)")
        if let at {
            #expect(at > drawn.firstIndex(of: .sender)!)
            #expect(at < drawn.firstIndex(of: .body)!)
        }
        #expect(!Self.blocks(Self.document()).contains { if case .senderWarning = $0 { true } else { false } })
    }

    @Test func aMessageNotYetReadDrawsItsHeaderAndNoBody() {
        let drawn = Self.blocks(nil)
        #expect(drawn.contains(.subject("Harbor API draft v3")))
        #expect(!drawn.contains(.body))
    }

    @Test func theBannerSitsOnTheRhythmGTKsNoticeSlotDoes() {
        let banner = MessageBlock.unsubscribe(Self.offer, .offered)
        #expect(MessageBlock.gap(above: banner, after: .sender) == 12)
        #expect(MessageBlock.gap(above: .body, after: banner) == MessageRhythm.cardToBody)
    }
}
