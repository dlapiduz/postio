import Foundation
import PostioFFI
import Testing

@testable import PostioKit

struct NewMailNotifierTests {
    @Test func theButtonsAreArchiveThenMarkReadInTheEnginesWords() {
        let buttons = NewMailNotifier.buttons
        #expect(buttons.map(\.label) == ["Archive", "Mark as Read"])
        #expect(buttons.map(\.action) == [.archive, .markRead])
    }

    @Test func eachButtonsIdNamesItsActionBothWays() {
        for action in NewMailNotifier.buttons.map(\.action) {
            let id = NewMailNotifier.identifier(of: action)
            #expect(id.hasPrefix(NewMailNotifier.category), "\(id) belongs to the category")
            #expect(NewMailNotifier.action(of: id) == action)
        }
        #expect(
            NewMailNotifier.identifier(of: .archive) != NewMailNotifier.identifier(of: .markRead))
        #expect(NewMailNotifier.action(of: "postio.new-mail.something") == nil)
        #expect(NewMailNotifier.action(of: "com.apple.UNNotificationDefaultActionIdentifier") == nil)
    }
}
