import AppKit
import PostioKit

/// The toolbar's sync status as a plain label: macOS 26+ draws a glass capsule behind every custom
/// toolbar view except a label, and a status in a capsule reads as a button.
@MainActor
public final class ToolbarSyncText {
    public let field = NSTextField(labelWithString: "")
    public static let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
    public static let symbolGap: CGFloat = 5

    public init() {
        field.lineBreakMode = .byClipping
        field.setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    /// `trouble` is a calendar account that needs the person (screen 11): it takes the line, in
    /// orange, until it is fixed.
    public func show(_ label: SyncLabel?, trouble: String? = nil) {
        let label = trouble.map { SyncLabel(text: $0, mark: .failed) } ?? label
        guard let label else {
            field.attributedStringValue = NSAttributedString()
            return
        }
        let color: NSColor =
            trouble != nil ? .systemOrange : label.isAlarming ? .systemRed : .secondaryLabelColor
        let words = NSMutableAttributedString()
        let config = NSImage.SymbolConfiguration(pointSize: 11, weight: .regular)
            .applying(NSImage.SymbolConfiguration(paletteColors: [color]))
        if let symbol = NSImage(systemSymbolName: label.symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(config)
        {
            let attachment = NSTextAttachment()
            attachment.image = symbol
            attachment.bounds = CGRect(
                x: 0, y: (Self.font.capHeight - symbol.size.height) / 2,
                width: symbol.size.width, height: symbol.size.height)
            words.append(NSAttributedString(attachment: attachment))
            let space = (" " as NSString).size(withAttributes: [.font: Self.font]).width
            words.append(NSAttributedString(string: " ", attributes: [.font: Self.font, .kern: Self.symbolGap - space]))
        }
        words.append(NSAttributedString(string: label.text, attributes: [.font: Self.font, .foregroundColor: color]))
        field.attributedStringValue = words
        field.setAccessibilityLabel(label.text)
    }
}
