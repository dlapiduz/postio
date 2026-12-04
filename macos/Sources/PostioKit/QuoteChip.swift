import Foundation
import PostioFFI

public enum QuoteChip {
    public enum Change: Equatable {
        case allow
        case refuse
        case replace(NSRange, with: String)
    }

    static let mark = markdownQuoteMark()

    public static func lines(in text: NSString) -> [NSRange] {
        var found: [NSRange] = []
        text.enumerateSubstrings(in: NSRange(location: 0, length: text.length), options: .byLines) {
            line, range, _, _ in
            if line?.hasPrefix(mark) == true { found.append(range) }
        }
        return found
    }

    public static func change(in text: NSString, range: NSRange, replacement: String) -> Change {
        let typed = replacement.replacingOccurrences(of: mark, with: "")
        for line in lines(in: text) {
            if range.length == 0 {
                let starts = range.location == line.location && typed.hasSuffix("\n")
                let ends = range.location == NSMaxRange(line) && typed.hasPrefix("\n")
                if range.location >= line.location, range.location <= NSMaxRange(line), !starts, !ends {
                    return .refuse
                }
                continue
            }
            guard NSIntersectionRange(range, line).length > 0 else { continue }
            if NSUnionRange(range, line) == range { continue }
            guard typed.isEmpty else { return .refuse }
            let newline = NSMaxRange(line) < text.length ? 1 : 0
            return .replace(NSUnionRange(range, NSRange(location: line.location, length: line.length + newline)), with: "")
        }
        return typed == replacement ? .allow : .replace(range, with: typed)
    }
}
