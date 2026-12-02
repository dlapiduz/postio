import AppKit
import Testing

@testable import PostioAppKit

@MainActor
struct SleepWatcherTests {
    @Test func sleepingAndWakingEachReachTheirOwnClosure() {
        let centre = NotificationCenter()
        let watcher = SleepWatcher(centre: centre)
        var slept = 0
        var woke = 0

        watcher.start(slept: { slept += 1 }, woke: { woke += 1 })
        centre.post(name: SleepWatcher.sleeping, object: nil)
        #expect(slept == 1)
        #expect(woke == 0)

        centre.post(name: SleepWatcher.waking, object: nil)
        #expect(woke == 1)

        // A burst of wake notifications is fine: each is its own call, no debounce here.
        centre.post(name: SleepWatcher.waking, object: nil)
        #expect(woke == 2)

        watcher.stop()
        centre.post(name: SleepWatcher.sleeping, object: nil)
        centre.post(name: SleepWatcher.waking, object: nil)
        #expect(slept == 1)
        #expect(woke == 2)
    }

    @Test func startingTwiceWatchesOnce() {
        let centre = NotificationCenter()
        let watcher = SleepWatcher(centre: centre)
        var woke = 0

        watcher.start(slept: {}, woke: { woke += 1 })
        watcher.start(slept: {}, woke: { woke += 1 })
        centre.post(name: SleepWatcher.waking, object: nil)
        #expect(woke == 1, "one start, one observer")
        watcher.stop()
    }
}
