import SwiftUI

/// A calendar's own colour, as its server or the person set it (`#rrggbb`), so it is data and not
/// a literal; an empty or unreadable one is the secondary label colour.
public enum CalendarColour {
    public static func of(_ stored: String) -> Color {
        guard let rgb = components(stored) else { return .secondary }
        return Color(.sRGB, red: rgb.0, green: rgb.1, blue: rgb.2)
    }

    static func components(_ stored: String) -> (Double, Double, Double)? {
        let digits = stored.hasPrefix("#") ? String(stored.dropFirst()) : stored
        guard digits.count == 6 || digits.count == 8, let value = UInt64(digits, radix: 16) else {
            return nil
        }
        let rgb = digits.count == 8 ? value >> 8 : value
        return (
            Double((rgb >> 16) & 0xff) / 255, Double((rgb >> 8) & 0xff) / 255,
            Double(rgb & 0xff) / 255
        )
    }

    /// The card's tint over the window: stronger in dark, where 14% disappears.
    public static func tint(_ stored: String, dark: Bool) -> Color {
        of(stored).opacity(dark ? 0.26 : 0.14)
    }
}
