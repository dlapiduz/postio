import Foundation
import PostioFFI
import Testing

@testable import PostioKit

struct ReminderNotifierTests {
    static let due = UiEvent.reminderDue(
        event: 7, startsMs: 1_795_000_000_000, dueMs: 1_794_999_700_000,
        title: "Reminder", body: "Atlas review in 5 minutes", identifier: "reminder-7-1795000000")

    @Test func aDueReminderIsANoticeWithTheEnginesWords() throws {
        let notice = try #require(ReminderNotifier.notice(Self.due))

        #expect(notice.title == "Reminder")
        #expect(notice.body == "Atlas review in 5 minutes", "already phrased; nothing is made here")
        #expect(notice.event == 7)
        #expect(notice.startsMs == 1_795_000_000_000)
        #expect(notice.dueMs == 1_794_999_700_000, "snooze needs the due instant, not just the start")
        #expect(
            notice.identifier == "reminder-7-1795000000",
            "the engine's id, so the same reminder replaces itself rather than stacking")
    }

    @Test func nothingElseIsAReminder() {
        #expect(ReminderNotifier.notice(.surfacedChanged) == nil)
        #expect(ReminderNotifier.notice(.focusTimesChanged) == nil)
    }

    @Test func theButtonsAreOpenThenSnoozeInTheEnginesWords() {
        let buttons = ReminderNotifier.buttons
        #expect(buttons.map(\.label) == ["Open", "Snooze 5 min"])
        #expect(buttons.map(\.action) == [.open, .snooze])
    }

    @Test func eachButtonsIdNamesItsActionBothWays() {
        for action in ReminderNotifier.buttons.map(\.action) {
            let id = ReminderNotifier.identifier(of: action)
            #expect(id.hasPrefix(ReminderNotifier.category), "\(id) belongs to the category")
            #expect(ReminderNotifier.action(of: id) == action)
        }
        #expect(ReminderNotifier.identifier(of: .open) != ReminderNotifier.identifier(of: .snooze))
        #expect(ReminderNotifier.action(of: "postio.reminder.something") == nil)
        #expect(ReminderNotifier.action(of: "com.apple.UNNotificationDefaultActionIdentifier") == nil)
    }
}
