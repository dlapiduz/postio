import AppKit
import PostioAppKit
import PostioFFI
import PostioKit
import UserNotifications
import os

/// `MailNotifier`'s system half: everything here needs an authorised bundle, which a test lacks.
@MainActor
final class MailNotifications: NSObject, UNUserNotificationCenterDelegate {
    var open: ((Int64, Int64?) -> Void)?
    var reminded: ((ReminderActionFfi, ReminderNotice) -> Void)?
    var newMailPressed: ((NewMailActionFfi, [Int64]) -> Void)?

    private var asked = false

    /// `nil` unbundled (`swift run`), where `UNUserNotificationCenter.current()` traps.
    private var center: UNUserNotificationCenter? {
        guard Bundle.main.bundleIdentifier != nil else { return nil }
        return .current()
    }

    func start() {
        center?.delegate = self
        registerCategories()
        // Read at launch and whenever Postio returns to the front: the person may turn badges off
        // in System Settings.
        offerTheBadge()
        NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.readSystemBadge() }
        }
    }

    private var unread: UInt32?
    private var badgeOn = true
    private var system = SystemBadge.unknown

    private static let log = Logger(subsystem: "dev.postio.Postio", category: "notifications")

    func unread(_ unread: UInt32?, badge: Bool) {
        let withdraw = MailBadge.withdrawsDelivered(unread: unread) && self.unread != 0
        self.unread = unread
        badgeOn = badge
        drawBadge()
        if withdraw { center?.removeAllDeliveredNotifications() }
    }

    /// Needs no notification permission. `setBadgeCount` draws on this same tile and needs
    /// permission, so it is not a second writer.
    private func drawBadge() {
        let label = MailBadge.label(unread: unread, enabled: badgeOn, system: system)
        guard NSApp.dockTile.badgeLabel != label else { return }
        NSApp.dockTile.badgeLabel = label
        // A count, never content.
        Self.log.debug("dock badge \(label ?? "cleared", privacy: .public)")
    }

    /// The Dock draws no badge without `.badge`; asking after an answer registers it with no prompt.
    private func offerTheBadge() {
        guard let center else { return }
        Task { @MainActor in
            let settings = await center.notificationSettings()
            if settings.authorizationStatus != .notDetermined {
                asked = true
                _ = try? await center.requestAuthorization(options: [.alert, .sound, .badge])
            }
            readSystemBadge()
        }
    }

    private func readSystemBadge() {
        guard let center else { return }
        Task { @MainActor in
            let settings = await center.notificationSettings()
            system = SystemBadge(status: settings.authorizationStatus, badge: settings.badgeSetting)
            drawBadge()
        }
    }

    func opened(_ message: Int64) {
        guard let center else { return }
        Task { @MainActor in
            let delivered = await center.deliveredNotifications().map {
                DeliveredNotice(
                    identifier: $0.request.identifier,
                    message: $0.request.content.userInfo[Self.messageKey] as? Int64)
            }
            let gone = MailNotifier.withdrawn(delivered, opened: message)
            if !gone.isEmpty { center.removeDeliveredNotifications(withIdentifiers: gone) }
        }
    }

    private func registerCategories() {
        guard let center else { return }
        let reminderActions = ReminderNotifier.buttons.map { button in
            UNNotificationAction(
                identifier: ReminderNotifier.identifier(of: button.action),
                title: button.label,
                options: button.action == .open ? [.foreground] : [])
        }
        let newMailActions = NewMailNotifier.buttons.map { button in
            UNNotificationAction(
                identifier: NewMailNotifier.identifier(of: button.action),
                title: button.label, options: [])
        }
        center.setNotificationCategories([
            UNNotificationCategory(
                identifier: ReminderNotifier.category, actions: reminderActions,
                intentIdentifiers: [], options: []),
            UNNotificationCategory(
                identifier: NewMailNotifier.category, actions: newMailActions,
                intentIdentifiers: [], options: []),
        ])
    }

    func post(_ reminder: ReminderNotice) {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = reminder.title
        content.body = reminder.body
        content.categoryIdentifier = ReminderNotifier.category
        content.userInfo = [
            Self.eventKey: reminder.event,
            Self.startsKey: reminder.startsMs,
            Self.dueKey: reminder.dueMs,
            Self.titleKey: reminder.title,
            Self.bodyKey: reminder.body,
        ]
        add(
            UNNotificationRequest(
                identifier: reminder.identifier, content: content, trigger: nil))
    }

    func post(_ notification: MailNotification) {
        guard let center else { return }
        let content = UNMutableNotificationContent()
        content.title = notification.title
        content.body = notification.body
        content.threadIdentifier = notification.thread
        content.categoryIdentifier = NewMailNotifier.category
        // Ids only: anything extra in `userInfo` would be content leaving for the notification
        // database.
        content.userInfo = [
            Self.mailboxKey: notification.mailbox,
            Self.messageKey: notification.message as Any,
            Self.messagesKey: notification.messages,
        ]

        let request = UNNotificationRequest(
            // Stable per folder, so a second batch replaces the one on screen.
            identifier: notification.identifier,
            content: content,
            trigger: nil
        )

        add(request)
    }

    /// The first notification worth showing is what asks: macOS remembers a refusal for good.
    private func add(_ request: UNNotificationRequest) {
        guard let center else { return }
        guard asked else {
            asked = true
            // `.badge` too, so System Settings offers its badge switch, which `readSystemBadge`
            // honours.
            Task { @MainActor in
                let granted = (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
                readSystemBadge()
                guard granted else { return }
                try? await center.add(request)
            }
            return
        }
        center.add(request)
    }

    nonisolated func userNotificationCenter(
        _: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        let category = response.notification.request.content.categoryIdentifier
        if category == ReminderNotifier.category {
            await reminderPressed(response, info)
            return
        }
        if category == NewMailNotifier.category,
            let action = NewMailNotifier.action(of: response.actionIdentifier)
        {
            let messages = info[Self.messagesKey] as? [Int64] ?? []
            let thread = response.notification.request.content.threadIdentifier
            await newMailActionPressed(action, messages, thread)
            return
        }
        guard let mailbox = info[Self.mailboxKey] as? Int64 else { return }
        let message = info[Self.messageKey] as? Int64
        await MainActor.run {
            // Raise the window first: opening a message behind another app is the same as doing
            // nothing.
            NSApp.activate(ignoringOtherApps: true)
            open?(mailbox, message)
        }
    }

    // Not `nonisolated` like `reminderPressed`: `center` itself is not `Sendable`.
    private func newMailActionPressed(
        _ action: NewMailActionFfi, _ messages: [Int64], _ thread: String
    ) async {
        newMailPressed?(action, messages)
        guard let center else { return }
        let delivered = await center.deliveredNotifications()
        let gone = delivered
            .filter { $0.request.content.threadIdentifier == thread }
            .map(\.request.identifier)
        if !gone.isEmpty { center.removeDeliveredNotifications(withIdentifiers: gone) }
    }

    nonisolated private func reminderPressed(
        _ response: UNNotificationResponse, _ info: [AnyHashable: Any]
    ) async {
        guard let event = info[Self.eventKey] as? Int64,
            let starts = info[Self.startsKey] as? Int64,
            let due = info[Self.dueKey] as? Int64
        else { return }
        let notice = ReminderNotice(
            identifier: response.notification.request.identifier,
            title: info[Self.titleKey] as? String ?? "",
            body: info[Self.bodyKey] as? String ?? "",
            event: event, startsMs: starts, dueMs: due)
        let action =
            ReminderNotifier.action(of: response.actionIdentifier)
            ?? (response.actionIdentifier == UNNotificationDefaultActionIdentifier ? .open : nil)
        guard let action else { return }
        await MainActor.run {
            if action == .open { NSApp.activate(ignoringOtherApps: true) }
            reminded?(action, notice)
        }
    }

    // `nonisolated` because the delegate callback is; hopping to the main actor to read constants
    // is waste.
    nonisolated private static let mailboxKey = "mailbox"
    nonisolated private static let messageKey = "message"
    nonisolated private static let messagesKey = "messages"
    nonisolated private static let eventKey = "event"
    nonisolated private static let startsKey = "starts"
    nonisolated private static let dueKey = "due"
    nonisolated private static let titleKey = "reminder-title"
    nonisolated private static let bodyKey = "reminder-body"
}
