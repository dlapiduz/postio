import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct MessageOfferTests {
    static let offer = ThreadBannerFfi(
        text: "Ada Byron \u{b7} Chief Engineer \u{2014} from the signature", action: "Add contact",
        key: "Return")

    @Test func anOfferCrossesAsTheOpenMessagesOwn() {
        #expect(
            FocusIntents.surface(.focusMessageOffer(banner: Self.offer)) == .thread(.offer(Self.offer)))
        #expect(FocusIntents.surface(.focusMessageOffer(banner: nil)) == .thread(.offer(nil)))
    }

    @Test func theWindowHoldsItUntilItIsPutAwayOrTheMessageCloses() throws {
        let window = try ThreadBarTests.Window()
        defer { window.session.shutdown() }
        window.model.said(.offer(Self.offer))
        #expect(window.model.offer == Self.offer)
        window.model.said(.offer(nil))
        #expect(window.model.offer == nil)
        window.model.said(.offer(Self.offer))
        window.model.closed()
        #expect(window.model.offer == nil, "an offer is about the message it was read from")
    }

    @Test func itIsDrawnUnderTheSenderAndAboveTheBody() {
        let plain = MessageBlock.blocks(
            words: MessageBlocksTests.words(), document: nil, unsubscribe: .offered)
        #expect(!plain.map(\.id).contains("offer"), "none read, none drawn")

        var thread = MessageHeaderWords.Thread.none
        thread.offer = Self.offer
        let action = FocusRowActionFfi(command: "dismiss_marker", label: "Dismiss")
        let view = FocusMessageViewFfi(
            message: 7, subject: "The crane", position: "", labels: [], addLabel: action, fields: [],
            date: "", marker: nil, dismiss: action, warning: nil, actions: [], more: nil, attachments: [],
            signed: nil, validationCode: nil, copyCodeLabel: "Copy code", codeLabel: "Code")
        let words = MessageHeaderWords(view: view, thread: thread, binding: { _ in nil })
        let blocks = MessageBlock.blocks(words: words, document: nil, unsubscribe: .offered)
        let ids = blocks.map(\.id)
        let at = try? #require(ids.firstIndex(of: "offer"))
        #expect(blocks.contains(.offer(Self.offer)), "with Rust's words and its button's name")
        if let at, let sender = ids.firstIndex(of: "sender") {
            #expect(at > sender)
            #expect(ids.firstIndex(of: "body").map { at < $0 } ?? true)
        }
        #expect(MessageBlock.offerCommand == "accept_offer", "its button takes the offer")
    }
}
