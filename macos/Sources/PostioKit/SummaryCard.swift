import PostioFFI
import SwiftUI

/// A thread's summary over its message, or the catch-up brief over the inbox. The controller moves
/// its cursor and opens its references; the card only draws what it is sent.
public struct SummaryCard: View {
    let view: ThreadSummaryFfi

    public init(view: ThreadSummaryFfi) {
        self.view = view
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let title = view.title {
                Text(title).font(.system(size: 13, weight: .semibold)).accessibilityAddTraits(.isHeader)
            }
            switch view.body {
            case let .waiting(words), let .notice(words):
                Text(words).font(.system(size: 13)).foregroundStyle(.secondary)
            case let .sections(sections):
                ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                    Text(section.heading)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .padding(.top, 2)
                        .accessibilityAddTraits(.isHeader)
                    ForEach(Array(section.lines.enumerated()), id: \.offset) { _, line in
                        Text(line.said)
                            .font(.system(size: 13))
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(
                                RoundedRectangle(cornerRadius: 4)
                                    .fill(line.focused ? Color.accentColor.opacity(0.12) : .clear))
                            .accessibilityAddTraits(line.focused ? .isSelected : [])
                    }
                }
            case let .passage(title, quote):
                Text(title).font(.system(size: 12, weight: .semibold)).foregroundStyle(.secondary)
                Text(quote)
                    .font(.system(size: 13))
                    .italic()
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.leading, 8)
                    .overlay(alignment: .leading) {
                        Rectangle().fill(.quaternary).frame(width: 2)
                    }
            }
            if let footer = view.footer {
                Text(footer).font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
            FocusHintRow(
                view.keys.compactMap { hint in
                    KeyCapSpelling.cap(hint.key).map { FocusHintRow.Hint(cap: $0, label: hint.label) }
                })
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(.quaternary.opacity(0.5)))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .accessibilityElement(children: .contain)
    }
}
