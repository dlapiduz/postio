import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct ClockTickerTests {
    @Test func theZoneMovingAndTheDayTurningEachTickOnce() {
        let centre = NotificationCenter()
        let ticker = ClockTicker(centre: centre)
        var ticks = 0

        ticker.start { ticks += 1 }
        #expect(ticks == 1, "once at the start: a later tick is measured against the last")

        for name in ClockTicker.names { centre.post(name: name, object: nil) }
        #expect(ticks == 4, "the zone, the day and the clock setting each reach the engine")

        ticker.stop()
        for name in ClockTicker.names { centre.post(name: name, object: nil) }
        #expect(ticks == 4, "and nothing after it is stopped")
    }

    @Test func itWatchesTheZoneTheDayAndTheClockSetting() {
        #expect(ClockTicker.names.contains(.NSSystemTimeZoneDidChange))
        #expect(ClockTicker.names.contains(.NSCalendarDayChanged))
        #expect(ClockTicker.names.contains(NSLocale.currentLocaleDidChangeNotification))
        #expect(
            ClockTicker.interval == 60,
            "a minute: the shortest drawn time is a minute, so sooner draws the same words")
    }

    @Test func theHourCycleIsTheLocalesOwn() {
        #expect(ClockTicker.cycle(of: .oneToTwelve) == .twelve)
        #expect(ClockTicker.cycle(of: .zeroToEleven) == .twelve)
        #expect(ClockTicker.cycle(of: .zeroToTwentyThree) == .twentyFour)
        #expect(ClockTicker.cycle(of: .oneToTwentyFour) == .twentyFour)
        #expect(ClockTicker.hourCycle(Locale(identifier: "en_US")) == .twelve)
        #expect(ClockTicker.hourCycle(Locale(identifier: "en_GB")) == .twentyFour)
    }

    @Test func theClockSettingReachesTheEngineAndIsAnsweredOnce() async throws {
        let session = try PostioSession.openDemo("small")
        defer {
            // `postio_ui::times` is process-wide: the clock every other case reads goes back.
            session.setHourCycle(.twentyFour)
            session.shutdown()
        }
        let heard = ThreadBarTests.Heard(session)
        session.openFocus(.inbox)
        try await Self.until("the inbox's rows") { session.focusRowCount > 0 }
        _ = heard.drain()

        session.setHourCycle(.twelve)
        #expect(
            try await Self.timesChanged(heard, within: 250),
            "the clock the Mac reads reaches the engine, which says the times are new")

        session.setHourCycle(.twelve)
        #expect(
            try await Self.timesChanged(heard, within: 10) == false,
            "the ticker pushes the clock every minute: the same one again remakes no row")
    }

    private static func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<250 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(20))
        }
        Issue.record("never saw: \(what)")
    }

    private static func timesChanged(
        _ heard: ThreadBarTests.Heard, within turns: Int
    ) async throws -> Bool {
        for _ in 0..<turns {
            let said = heard.drain().contains {
                if case .focusTimesChanged = $0 { return true } else { return false }
            }
            if said { return true }
            try await Task.sleep(for: .milliseconds(20))
        }
        return false
    }

    @Test func startingTwiceWatchesOnce() {
        let centre = NotificationCenter()
        let ticker = ClockTicker(centre: centre)
        var ticks = 0

        ticker.start { ticks += 1 }
        ticker.start { ticks += 1 }
        centre.post(name: .NSSystemTimeZoneDidChange, object: nil)
        #expect(ticks == 2, "one start, one observer each")
        ticker.stop()
    }
}
