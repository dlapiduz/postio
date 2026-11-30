import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct QuoteChipTests {
    let mark = markdownQuoteMark()
    var text: String { "Thanks.\n\n\(mark)▸ Quoted message\nPS" }
    var line: NSRange { (text as NSString).range(of: "\(mark)▸ Quoted message") }

    @Test func theQuoteLineIsFoundWhereverItIs() {
        #expect(QuoteChip.lines(in: text as NSString) == [line])
    }

    @Test func theMarkCannotBeTypedOrPasted() {
        let change = QuoteChip.change(in: text as NSString, range: NSRange(location: 0, length: 0),
                                      replacement: "a\(mark)b")
        #expect(change == .replace(NSRange(location: 0, length: 0), with: "ab"))
    }

    @Test func deletingIntoTheLineTakesTheWholeLine() {
        let backspace = NSRange(location: NSMaxRange(line) - 1, length: 1)
        let change = QuoteChip.change(in: text as NSString, range: backspace, replacement: "")
        #expect(change == .replace(NSRange(location: line.location, length: line.length + 1), with: ""))
    }

    @Test func typingInsideTheLineIsRefusedAndOutsideIsLeftAlone() {
        let inside = NSRange(location: line.location + 3, length: 0)
        #expect(QuoteChip.change(in: text as NSString, range: inside, replacement: "x") == .refuse)
        #expect(QuoteChip.change(in: text as NSString, range: NSRange(location: 2, length: 0), replacement: "x") == .allow)
    }
}
