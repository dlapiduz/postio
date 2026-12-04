import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct LastPlaceTests {
    @Test func aStartIsResumedSoTheEngineNamesThePlaceItOpens() async throws {
        let session = try PostioSession.openDemo("small")
        defer { session.shutdown() }
        let places = PlacesModel(engine: session)
        let heard = ThreadBarTests.Heard(session)
        var named: [String] = []
        func settle(until done: () -> Bool) async throws {
            for _ in 0..<50 {
                for event in heard.drain() {
                    if case let .focusPlace(name) = event { named.append(name) }
                    _ = places.apply(event)
                }
                if done() { return }
                try await Task.sleep(for: .milliseconds(20))
            }
        }

        session.openFocus(.inbox)
        try await settle(until: { session.focusRowCount > 0 })
        #expect(
            named.isEmpty,
            "a scope opened by name says no place, so a title drawn then is the Mac's own guess")

        session.resumeFocus()
        try await settle(until: { !named.isEmpty })
        #expect(named == ["Inbox"], "resume names it: Focus's Inbox, with no place kept yet")
        #expect(places.placeName == "Inbox")
        #expect(session.focusRowCount > 0, "and its rows are there")
    }
}
