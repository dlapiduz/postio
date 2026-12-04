import AppKit

/// The lid closing and opening, which only this side sees. In AppKit because `NSWorkspace` is: the
/// engine does the work, and is told what it cannot see.
@MainActor
public final class SleepWatcher {
    public static let sleeping = NSWorkspace.willSleepNotification
    public static let waking = NSWorkspace.didWakeNotification

    private let centre: NotificationCenter
    private var tokens: [NSObjectProtocol] = []

    public init(centre: NotificationCenter = NSWorkspace.shared.notificationCenter) {
        self.centre = centre
    }

    /// `woke` may run more than once in a burst; the boundary absorbs that, so no debounce here.
    public func start(
        slept: @escaping @MainActor () -> Void, woke: @escaping @MainActor () -> Void
    ) {
        guard tokens.isEmpty else { return }
        tokens = [(Self.sleeping, slept), (Self.waking, woke)].map { name, told in
            centre.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { told() }
            }
        }
    }

    public func stop() {
        for token in tokens { centre.removeObserver(token) }
        tokens = []
    }
}
