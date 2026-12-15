import AppKit
import PostioKit

/// The toolbar's sync status as a plain label: macOS 26+ draws a glass capsule behind every custom
/// toolbar view except a label, and a status in a capsule reads as a button.
@MainActor
public final class ToolbarSyncText {
    public let field = NSTextField(labelWithString: "")
    public static let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
    public static let symbolGap: CGFloat = 5
    private var status = NSAttributedString()
    private var compact = NSAttributedString()
    private var available: CGFloat = .infinity

    public init() {
        field.lineBreakMode = .byClipping
        field.setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    public func fit(windowWidth: CGFloat) {
        available = MainToolbarLayout.widths(window: windowWidth).status
        display()
    }

    private func display() {
        let text = status.size().width > available ? compact : status
        if field.attributedStringValue != text { field.attributedStringValue = text }
    }

    /// `trouble` is a calendar account that needs the person (screen 11): it takes the line, in
    /// orange, until it is fixed.
    public func show(_ label: SyncLabel?, trouble: String? = nil) {
        let label = trouble.map { SyncLabel(text: $0, mark: .failed) } ?? label
        field.setAccessibilityLabel(label?.text)
        field.toolTip = label?.text
        guard let label else {
            status = NSAttributedString()
            compact = status
            display()
            return
        }
        let color: NSColor =
            trouble != nil ? .systemOrange : label.isAlarming ? .systemRed : .secondaryLabelColor
        let words = NSMutableAttributedString()
        let text = NSAttributedString(string: label.text, attributes: [.font: Self.font, .foregroundColor: color])
        compact = text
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
            let icon = NSAttributedString(attachment: attachment)
            words.append(icon)
            if label.mark != .synced { compact = icon }
            let space = (" " as NSString).size(withAttributes: [.font: Self.font]).width
            words.append(NSAttributedString(string: " ", attributes: [.font: Self.font, .kern: Self.symbolGap - space]))
        }
        words.append(text)
        status = words
        display()
    }
}
