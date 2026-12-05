import AppKit
import Testing

@testable import PostioAppKit

@MainActor
struct CodeClipboardTests {
    @Test func itWritesExactlyTheCodeAndNothingElse() {
        let board = NSPasteboard(name: .init("postio.test.\(UUID().uuidString)"))
        defer { board.releaseGlobally() }
        board.clearContents()
        board.setString("old", forType: .string)
        CodeClipboard.copy("483920", to: board)
        #expect(board.string(forType: .string) == "483920")
        #expect(board.pasteboardItems?.count == 1)
        #expect(board.string(forType: .init("public.utf8-plain-text")) == "483920")
    }
}
