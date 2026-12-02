import Foundation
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
