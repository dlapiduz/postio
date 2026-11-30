import Foundation
import Testing

@testable import PostioAppKit

@Suite struct PlatformAnchorsTests {
    @Test func theKeychainGivesDerCertificatesAndNoneTwice() {
        let anchors = PlatformAnchors.certificates()
        #expect(!anchors.isEmpty, "a Mac trusts some roots")
        #expect(anchors.allSatisfy { $0.first == 0x30 }, "DER starts a SEQUENCE")
        #expect(Set(anchors).count == anchors.count)
    }
}
