import PostioFFI
import PostioKit
import SwiftUI

struct ComposeSuggestionView: View {
    let suggestion: SuggestionFfi
    let use: (Int) -> Void
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(suggestion.title)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(.secondary)
                .accessibilityAddTraits(.isHeader)
            if suggestion.choices.count == 1, let only = suggestion.choices.first {
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(Array(only.paragraphs.enumerated()), id: \.offset) { _, paragraph in
                            Text(paragraph)
                                .font(.system(size: 13.5))
                                .lineSpacing(3)
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
                .frame(maxHeight: 220)
                .fixedSize(horizontal: false, vertical: true)
            } else {
                ForEach(Array(suggestion.choices.enumerated()), id: \.offset) { index, choice in
                    Button { use(index) } label: {
                        HStack(spacing: 8) {
                            Text(choice.line)
                                .font(.system(size: 13.5))
                                .fixedSize(horizontal: false, vertical: true)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            if index == 0, let cap = KeyCapSpelling.cap(suggestion.used.key) { KeyCap(cap) }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(choice.line)
                }
            }
            HStack(spacing: 14) {
                if suggestion.choices.count == 1 { hint(suggestion.used) { use(0) } }
                hint(suggestion.dismissed, act: dismiss)
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 8).fill(.quaternary.opacity(0.5)))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(suggestion.title)
    }

    private func hint(_ hint: FocusHintFfi, act: @escaping () -> Void) -> some View {
        Button(action: act) {
            HStack(spacing: 5) {
                Text(hint.label)
                    .font(.system(size: 12, weight: .semibold))
                if let cap = KeyCapSpelling.cap(hint.key) { KeyCap(cap) }
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(hint.label)
    }
}
