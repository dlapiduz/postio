import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct ProposalModelTests {
    static func review(
        count: String = "Delete 214 messages", empty: ProposalEmptyFfi? = nil,
        buttons: [ProposalButtonFfi] = [
            ProposalButtonFfi(command: "accept_proposal", label: "Delete 214", key: "Return"),
            ProposalButtonFfi(command: "dismiss_proposal", label: "Dismiss", key: "d"),
            ProposalButtonFfi(command: "back", label: "Decide later", key: "Escape"),
        ]
    ) -> ProposalReviewFfi {
        ProposalReviewFfi(
            title: "Cleanup proposal 1 of 2",
            subtitle: "An agent proposed deleting this mail · Postio counted what it matches now",
            count: count, moved: "Proposed as 220; 214 match now", range: "3 Jan 2024 – 9 Mar 2026",
            senders: [
                ProposalSenderFfi(address: "news@example.com", count: "180"),
                ProposalSenderFfi(address: "offers@example.org", count: "34"),
            ],
            samples: [
                ProposalSampleFfi(from: "Atlas News", subject: "Weekly digest", when: "9 Mar 2026")
            ],
            warnings: ["1 is flagged", "You replied to 2"],
            empty: empty, buttons: buttons,
            footer: [
                KeyHintFfi(key: "Return", label: "delete"),
                KeyHintFfi(key: "Escape", label: "later"),
            ])
    }

    @Test func aProposalWaitingIsALineForTheStripAndNothingElse() {
        let model = ProposalModel()
        #expect(model.apply(.focusProposalsWaiting(line: "2 cleanup proposals")) == .waiting)
        #expect(model.waiting == "2 cleanup proposals")
        #expect(!model.isOpen, "the line is not the review")
        #expect(model.apply(.focusProposalsWaiting(line: nil)) == .waiting)
        #expect(model.waiting == nil)
    }

    @Test func theReviewDrawsWhatTheEngineCountedNow() throws {
        let model = ProposalModel()
        #expect(model.apply(.focusProposalReview(view: Self.review())) == .open)
        let words = try #require(model.words)

        #expect(words.title == "Cleanup proposal 1 of 2")
        #expect(words.count == "Delete 214 messages")
        #expect(words.moved == "Proposed as 220; 214 match now")
        #expect(words.range == "3 Jan 2024 – 9 Mar 2026")
        #expect(words.senders.map(\.address) == ["news@example.com", "offers@example.org"])
        #expect(words.senders.map(\.count) == ["180", "34"])
        #expect(words.samples.map(\.subject) == ["Weekly digest"])
        #expect(words.warnings == ["1 is flagged", "You replied to 2"], "the warnings are the engine's")
        #expect(words.emptyTitle == nil)
    }

    @Test func theButtonsAndFooterCarryTheirKeysAsTheMenusSpellThem() throws {
        let model = ProposalModel()
        model.apply(.focusProposalReview(view: Self.review()))
        let words = try #require(model.words)

        #expect(words.buttons.map(\.command) == ["accept_proposal", "dismiss_proposal", "back"])
        #expect(words.buttons.map(\.label) == ["Delete 214", "Dismiss", "Decide later"])
        #expect(words.buttons.map(\.cap) == ["↩", "d", "Esc"])
        #expect(words.footer.map(\.cap) == ["↩", "Esc"])
        #expect(words.footer.map(\.label) == ["delete", "later"])
    }

    @Test func aProposalThatMatchesNothingSaysSoAndOffersNoDelete() throws {
        let model = ProposalModel()
        model.apply(
            .focusProposalReview(
                view: Self.review(
                    count: "Nothing matches now, so there is nothing to delete",
                    empty: ProposalEmptyFfi(
                        title: "No cleanup proposals waiting",
                        why: "An agent you let propose cleanups puts them here"),
                    buttons: [
                        ProposalButtonFfi(command: "dismiss_proposal", label: "Dismiss", key: "d")
                    ])))
        let words = try #require(model.words)

        #expect(words.emptyTitle == "No cleanup proposals waiting")
        #expect(words.emptyWhy == "An agent you let propose cleanups puts them here")
        #expect(words.buttons.map(\.command) == ["dismiss_proposal"], "nothing to accept")
    }

    @Test func aSecondReviewRedrawsAndNoneTakesItDown() {
        let model = ProposalModel()
        #expect(model.apply(.focusProposalReview(view: Self.review())) == .open)
        #expect(model.apply(.focusProposalReview(view: Self.review(count: "Delete 3 messages"))) == .redraw)
        #expect(model.words?.count == "Delete 3 messages")
        #expect(model.apply(.focusProposalReview(view: nil)) == .close)
        #expect(!model.isOpen)
        #expect(model.apply(.focusProposalReview(view: nil)) == nil, "closed once")
    }

    @Test func theProposalCommandsNameRealCommands() {
        let known = Set(PostioRegistry.commands.map(\.id))
        for command in [
            HeaderStripWords.Command.proposals, "accept_proposal", "dismiss_proposal",
            "next_proposal", "previous_proposal",
        ] {
            #expect(known.contains(command), "`\(command)` is not a command")
        }
    }

    @Test func theStripSaysWhatIsWaitingWithItsKey() {
        let words = HeaderStripWords(
            strip: nil, hasActionOn: false, proposals: "2 cleanup proposals",
            binding: { $0 == HeaderStripWords.Command.proposals ? "g p" : nil })
        #expect(words.proposals == "2 cleanup proposals")
        #expect(words.proposalsCap == "g p")

        let quiet = HeaderStripWords(strip: nil, hasActionOn: false, binding: { _ in nil })
        #expect(quiet.proposals == nil, "nothing waiting, nothing in the strip")
    }
}
