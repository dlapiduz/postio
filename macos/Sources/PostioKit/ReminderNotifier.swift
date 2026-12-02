import Foundation
import PostioFFI

public struct ReminderNotice: Equatable, Sendable {
    /// Stable per event and start, so a reminder shown again replaces the one on screen.
    public let identifier: String
    public let title: String
    public let body: String
    public let event: Int64
    public let startsMs: Int64
    public let dueMs: Int64

    public init(
        identifier: String, title: String, body: String, event: Int64, startsMs: Int64,
        dueMs: Int64
    ) {
        self.identifier = identifier
        self.title = title
        self.body = body
        self.event = event
        self.startsMs = startsMs
        self.dueMs = dueMs
    }
}

/// `postio_ui::notify` phrases it and names the buttons; delivery needs an authorised bundle.
public enum ReminderNotifier {
    public static let category = "postio.reminder"

    public static var buttons: [ReminderButtonFfi] { PostioFFI.reminderActions() }

    public static func notice(_ event: UiEvent) -> ReminderNotice? {
        guard case let .reminderDue(event, startsMs, dueMs, title, body, identifier) = event else {
            return nil
        }
        return ReminderNotice(
            identifier: identifier, title: title, body: body, event: event,
            startsMs: startsMs, dueMs: dueMs)
    }

    /// Per action rather than per position: a button's id outlives the order they are listed in.
    public static func identifier(of action: ReminderActionFfi) -> String {
        switch action {
        case .open: return "\(category).open"
        case .snooze: return "\(category).snooze"
        }
    }

    public static func action(of identifier: String) -> ReminderActionFfi? {
        buttons.map(\.action).first { Self.identifier(of: $0) == identifier }
    }
}
