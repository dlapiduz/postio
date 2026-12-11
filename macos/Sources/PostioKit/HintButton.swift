import PostioFFI
import SwiftUI

/// A key hint, pressable when its key runs one command: a pair or a run of keys stays words.
public struct HintButton: View {
    public enum Style { case footer, card, primary }

    let hint: FocusHintFfi
    let style: Style
    let run: (String) -> Void

    public init(_ hint: FocusHintFfi, style: Style = .footer, run: @escaping (String) -> Void) {
        self.hint = hint
        self.style = style
        self.run = run
    }

    public var body: some View {
        if let command = hint.command {
            Button { run(command) } label: { label }
                .buttonStyle(.plain)
                .accessibilityLabel(Self.sentence(hint.label))
        } else {
            label
        }
    }

    static func sentence(_ words: String) -> String {
        words.prefix(1).uppercased() + words.dropFirst()
    }

    @ViewBuilder private var label: some View {
        switch hint.command == nil ? .footer : style {
        case .footer:
            HStack(spacing: 5) {
                if let cap = KeyCapSpelling.cap(hint.key) { KeyCap(cap) }
                Text(hint.label).font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
            .contentShape(Rectangle())
        case .card, .primary:
            HStack(spacing: 6) {
                Text(Self.sentence(hint.label)).font(.system(size: 12, weight: .medium))
                    .foregroundStyle(style == .primary ? Color.white : Color.primary)
                if let cap = KeyCapSpelling.cap(hint.key) { KeyCap(cap) }
            }
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, 10)
            .frame(height: 26)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(style == .primary ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary))
            )
            .contentShape(Rectangle())
        }
    }
}

/// The dimmed window behind a card; a click on it leaves the card, as `Esc` does.
struct CardBackdrop: View {
    let dismiss: () -> Void

    var body: some View {
        Color.black.opacity(0.28)
            .contentShape(Rectangle())
            .onTapGesture(perform: dismiss)
            .accessibilityHidden(true)
    }
}
