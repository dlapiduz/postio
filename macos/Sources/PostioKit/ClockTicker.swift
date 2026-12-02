import Foundation
import PostioFFI

/// The platform observes; Rust decides. Four things stale a drawn time and only this side sees
/// them: the minute, the zone, the day, and the person's clock setting.
@MainActor
public final class ClockTicker {
    /// The locale's is here for the 12- or 24-hour setting, which moves no zone (#2421).
    public static let names: [Notification.Name] = [
        .NSSystemTimeZoneDidChange, .NSCalendarDayChanged,
        NSLocale.currentLocaleDidChangeNotification,
    ]

    public static let interval: TimeInterval = 60

    private let centre: NotificationCenter
    private var timer: Timer?
    private var tokens: [NSObjectProtocol] = []

    public init(centre: NotificationCenter = .default) {
        self.centre = centre
    }

    /// Ticks at the start: a later tick is measured against the last, so the first is never idle.
    public func start(_ tick: @escaping @MainActor () -> Void) {
        guard tokens.isEmpty, timer == nil else { return }
        tokens = Self.names.map { name in
            centre.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { tick() }
            }
        }
        let timer = Timer(timeInterval: Self.interval, repeats: true) { _ in
            MainActor.assumeIsolated { tick() }
        }
        // `.common`, so a tracked run loop (a scroll, a menu held open) does not stop the clock.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        tick()
    }

    public func stop() {
        timer?.invalidate()
        timer = nil
        for token in tokens { centre.removeObserver(token) }
        tokens = []
    }

    /// Follows System Settings ▸ Date & Time, its 24-hour override included.
    public static func hourCycle(_ locale: Locale = .current) -> HourCycleFfi {
        cycle(of: locale.hourCycle)
    }

    /// Never read off a format pattern: a locale's literals hold letters ("HH 'Uhr' mm").
    static func cycle(of hour: Locale.HourCycle) -> HourCycleFfi {
        switch hour {
        case .zeroToEleven, .oneToTwelve: return .twelve
        case .zeroToTwentyThree, .oneToTwentyFour: return .twentyFour
        @unknown default: return .twentyFour
        }
    }
}
