import Foundation
import PostioFFI

/// `postio_ui::notify` names the buttons; delivery is `MailNotifications`, as `ReminderNotifier`'s.
public enum NewMailNotifier {
    public static let category = "postio.new-mail"

    public static var buttons: [NewMailButtonFfi] { PostioFFI.newMailActions() }

    /// Per action rather than per position: a button's id outlives the order it is listed in.
    public static func identifier(of action: NewMailActionFfi) -> String {
        switch action {
        case .archive: return "\(category).archive"
        case .markRead: return "\(category).markRead"
        }
    }

    public static func action(of identifier: String) -> NewMailActionFfi? {
        buttons.map(\.action).first { Self.identifier(of: $0) == identifier }
    }
}
