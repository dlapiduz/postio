import PostioFFI
import Testing

@testable import PostioKit

struct MessageWindowWordsTests {
    static let bindings: [String: String] = [
        "reply": "e", "reply_all": "E", "forward": "f", "archive": "a", "snooze": "s",
        "remind_if_no_reply": "h", "add_label": "l", "move": "m", "delete": "BackSpace",
        "more_actions": ".", "prev_message": "k", "next_message": "j",
        "prev_in_thread": "[", "next_in_thread": "]", "dismiss_marker": "-",
        "switch_treatment": "O",
    ]

    static func binding(_ command: String) -> String? { bindings[command] }

    static func verb(_ command: String, _ label: String, folds: Bool = false) -> FocusVerbFfi {
        FocusVerbFfi(command: command, label: label, folds: folds)
    }

    static let row: [FocusVerbFfi] = [
        verb("reply", "Reply"), verb("reply_all", "Reply all"), verb("forward", "Forward"),
        verb("archive", "Archive"), verb("snooze", "Snooze"), verb("remind_if_no_reply", "Remind"),
        verb("add_label", "Label", folds: true), verb("move", "Move", folds: true),
        verb("delete", "Delete", folds: true),
    ]

    static func view(
        actions: [FocusVerbFfi] = row,
        more: FocusRowActionFfi? = FocusRowActionFfi(command: "more_actions", label: "More"),
        marker: MarkerLineFfi? = nil,
        signed: SignedMarkFfi? = nil
    ) -> FocusMessageViewFfi {
        FocusMessageViewFfi(
            message: 7, subject: "Harbor API draft v3",
            position: "Message 5 of 60",
            labels: [LabelPillFfi(name: "Harbor", color: "#3a9a6b")],
            addLabel: FocusRowActionFfi(command: "add_label", label: "+ Label"),
            fields: [
                FocusFieldFfi(
                    field: "From", people: [FocusPersonFfi(name: "Lena Park", address: "lena@example.com")],
                    more: nil, all: "Lena Park <lena@example.com>"),
            ],
            date: "Today, 15:22", marker: marker,
            dismiss: FocusRowActionFfi(command: "dismiss_marker", label: "Dismiss"), warning: nil,
            actions: actions, more: more,
            attachments: [FocusAttachmentFfi(id: 3, name: "draft-v3.pdf", size: "47 KB", saveName: "draft-v3.pdf")],
            signed: signed, validationCode: nil, copyCodeLabel: "Copy code", codeLabel: "Code")
    }

    @Test func theCodeWordsArriveWithTheOpenMessage() {
        let view = Self.view()
        let words = MessageHeaderWords(view: view, binding: Self.binding)
        #expect(words.code == nil)
        #expect(words.codeLabel == "Code")
        #expect(words.copyCodeLabel == "Copy code")
    }

    @Test func theTitleAreaIsTheSubjectThePositionAndOneKJCap() {
        let words = MessageChromeWords(view: Self.view(), folds: false, binding: Self.binding)
        #expect(words.title == "Harbor API draft v3")
        #expect(words.position == "Message 5 of 60")
        #expect(words.stepCap == "k j", "one cap for the pair, previous first, as screen 04")
        #expect(words.previous == "prev_message" && words.next == "next_message")
    }

    @MainActor @Test func theThreadAlreadyShowsItsPositionAboveTheSubject() {
        let view = Self.view()
        let plain = MessageChromeWords(view: view, folds: false, binding: Self.binding)
        let threaded = MessageChromeWords(view: view, folds: false, place: "Message 6 of 6", binding: Self.binding)
        let single = measured(MessageTitleView(words: plain), width: 420)
        let thread = measured(MessageTitleView(words: threaded), width: 420)
        #expect(threaded.position == "Message 6 of 6")
        #expect(thread.height < single.height)
    }

    @MainActor @Test func aShortSubjectFitsBesideLabelsAndALongSubjectStillWraps() {
        let words = MessageHeaderWords(view: Self.view(), binding: Self.binding)
        func heading(_ text: String) -> MessageHeading {
            MessageHeading(subject: text, labels: words.labels, add: words.addLabel, run: { _ in })
        }
        let short = measured(heading(words.subject), width: 560)
        let long = measured(heading(String(repeating: "Project schedule and budget ", count: 4)), width: 560)
        #expect(short.height <= MessageRhythm.subjectLine + 2)
        #expect(long.width <= 560)
        #expect(long.height > MessageRhythm.subjectLine * 2 + MessageRhythm.pillHeight)
    }

    @Test func aWideWindowDrawsEveryVerbAndNoMore() {
        let words = MessageChromeWords(view: Self.view(), folds: false, binding: Self.binding)
        #expect(words.row.map(\.label) == [
            "Reply", "Reply all", "Forward", "Archive", "Snooze", "Remind", "Label", "Move", "Delete",
        ])
        #expect(words.row.map(\.cap) == ["e", "⇧E", "f", "a", "s", "h", "l", "m", "⌫"])
        #expect(words.more == nil)
        #expect(words.folded.isEmpty)
    }

    @Test func aNarrowWindowFoldsLabelMoveAndDeleteIntoMore() {
        let words = MessageChromeWords(view: Self.view(), folds: true, binding: Self.binding)
        #expect(words.row.map(\.command) == [
            "reply", "reply_all", "forward", "archive", "snooze", "remind_if_no_reply",
        ])
        #expect(words.more?.label == "More" && words.more?.cap == ".")
        #expect(words.folded.map(\.command) == ["add_label", "move", "delete"])
    }

    @Test func whileTranslatedTheTranslateVerbIsTheWayBackWithEscsCap() {
        let offered = Self.row + [Self.verb("translate_message", "Translate")]
        let binding: (String) -> String? = {
            ["translate_message": "t", "back": "Escape"][$0] ?? Self.binding($0)
        }
        let plain = MessageChromeWords(view: Self.view(actions: offered), folds: false, binding: binding)
        #expect(plain.row.last == .init(command: "translate_message", label: "Translate", cap: "t"))

        let back = TranslatedWordsFfi(
            note: "Translated on this Mac", verb: Self.verb("back", "Original"),
            replaces: "translate_message")
        let words = MessageChromeWords(
            view: Self.view(actions: offered), folds: false, translation: back, binding: binding)
        #expect(words.row.last?.label == "Original" && words.row.last?.command == "back")
        #expect(words.row.last?.cap == KeyCapSpelling.cap("Escape"))
        #expect(words.row.count == offered.count, "relabelled in place, nothing added")
        #expect(words.row.dropLast().map(\.label) == plain.row.dropLast().map(\.label))
    }

    @Test func aDraftOnItsWayDrawsOnlyTheVerbsThatSettleIt() {
        let view = Self.view(
            actions: [Self.verb("retry_send", "Retry send"), Self.verb("open_message", "Edit")],
            more: nil)
        let words = MessageChromeWords(view: view, folds: true, binding: Self.binding)
        #expect(words.row.map(\.label) == ["Retry send", "Edit"])
        #expect(words.more == nil)
    }

    @Test func theHeaderBlockCarriesTheEnginesWordsAndTheKeys() {
        let marker = MarkerLineFfi(
            chip: "To-do", spoken: "To-do", automated: false, date: "Wed 30 Sep", quote: "Please leave comments by Wednesday",
            status: nil, note: nil, actions: [FocusRowActionFfi(command: "snooze", label: "Snooze")])
        let words = MessageHeaderWords(view: Self.view(marker: marker), binding: Self.binding)
        #expect(words.thread == .none, "the walk's words arrive from the controller")
        #expect(words.subject == "Harbor API draft v3")
        #expect(words.labels.map(\.name) == ["Harbor"])
        #expect(words.labels.first?.colour != nil, "the label's own dot")
        #expect(words.addLabel.label == "+ Label" && words.addLabel.cap == "l")
        #expect(words.fields.first?.people.first?.address == "lena@example.com")
        #expect(words.date == "Today, 15:22")
        let card = try? #require(words.card)
        #expect(card?.chip == "To-do")
        #expect(card?.quoted == "\u{201c}Please leave comments by Wednesday\u{201d}")
        #expect(card?.sentence == "Please leave comments by Wednesday", "what the body highlights")
        #expect(card?.actions.map(\.cap) == ["s"])
        #expect(card?.dismiss.label == "Dismiss" && card?.dismiss.cap == "-")
        #expect(words.attachments.map(\.name) == ["draft-v3.pdf"])
    }

    @Test(arguments: ["Clashes with Offsite prep", "Moved to Wed 10:00"])
    func anInvitationNoteChangesTheReadersCard(_ note: String) {
        let marker = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Wed 10:00", quote: nil,
            status: nil, note: note,
            actions: [FocusRowActionFfi(command: "accept_invite", label: "Accept")])
        let shown = MessageHeaderWords(view: Self.view(marker: marker), binding: Self.binding)
        #expect(shown.card?.note == note)
        #expect(shown.card?.actions.first?.command == "accept_invite")
    }

    @MainActor @Test func aLongSetOfLabelsWrapsBeforeItCrowdsTheAddButton() {
        let words = MessageHeaderWords(view: Self.view(), binding: Self.binding)
        let labels = (1...8).map { MessageHeaderWords.Pill(name: "Harbor project \($0)", colour: nil) }
        let line = MessageLabelsLine(labels: labels, add: words.addLabel, run: { _ in })
        let size = measured(line, width: 560)
        #expect(size.width <= 560)
        #expect(size.height >= MessageRhythm.pillHeight * 2)
    }

    @MainActor @Test func longConflictWrapsWithoutWideningTheReader() throws {
        let marker = MarkerLineFfi(
            chip: "Invite", spoken: "Invite", automated: false, date: "Wed 16 Dec · 10:00–10:45 AM",
            quote: nil, status: nil, note: "Clashes with " + String(repeating: "design review ", count: 12),
            actions: [
                FocusRowActionFfi(command: "accept_invite", label: "Accept"),
                FocusRowActionFfi(command: "decline_invite", label: "Decline"),
            ])
        let words = MessageHeaderWords(view: Self.view(marker: marker), binding: Self.binding)
        let card = try #require(words.card)
        let size = measured(MessageActionCard(card: card, run: { _ in }), width: 560)
        #expect(size.width <= 560)
        #expect(size.height > MessageRhythm.cardMinHeight)
    }

    @Test func noMarkerNoCard() {
        let words = MessageHeaderWords(view: Self.view(), binding: Self.binding)
        #expect(words.card == nil)
    }

    @Test func theRenderModeLineIsTheEnginesWithItsKey() {
        let mode = RenderModeWordsFfi(
            title: "App colours", detail: "sender colours and fonts removed",
            action: "Show original", offerAlways: true, always: "Always for this sender")
        let words = RenderModeLine(mode, binding: Self.binding)
        #expect(words.title == "App colours")
        #expect(words.action.label == "Show original")
        #expect(words.action.command == "switch_treatment")
        #expect(words.action.cap == "⇧O")
        #expect(words.always == "Always for this sender")
    }
}
