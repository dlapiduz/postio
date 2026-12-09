import PostioFFI
import SwiftUI

public struct TodayScreen: View {
    let model: TodayModel

    public init(model: TodayModel) {
        self.model = model
    }

    public var body: some View {
        if let screen = model.screen {
            VStack(spacing: 0) {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(screen.parts.enumerated()), id: \.offset) { _, part in
                                section(part, loaded: screen.loaded)
                            }
                        }
                        .padding(.vertical, 8)
                        .frame(maxWidth: Self.column, alignment: .leading)
                        .frame(maxWidth: .infinity)
                    }
                    .onChange(of: Self.cursor(in: screen)) { _, row in
                        if let row { proxy.scrollTo(row) }
                    }
                }
                Divider()
                FocusHintRow(model.footer)
                    .padding(.horizontal, 20)
                    .frame(height: 30)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.bar)
            }
            .background(Color(nsColor: .textBackgroundColor))
            .accessibilityElement(children: .contain)
            .accessibilityLabel(screen.title)
        }
    }

    static let column: CGFloat = 720

    static func cursor(in screen: TodayScreenFfi) -> UInt32? {
        screen.parts.lazy.flatMap(\.rows).first(where: \.cursor)?.index
    }

    @ViewBuilder
    private func section(_ part: TodayPartFfi, loaded: Bool) -> some View {
        Text(part.title)
            .font(.system(size: 13, weight: .bold))
            .padding(.horizontal, 20)
            .padding(.top, 16)
            .padding(.bottom, 6)
            .accessibilityAddTraits(.isHeader)
        if part.rows.isEmpty {
            if loaded {
                Text(part.empty)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 6)
            }
        } else {
            ForEach(part.rows, id: \.index) { row in
                line(row).id(row.index)
            }
        }
    }

    private func line(_ row: TodayRowFfi) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(row.title).font(.system(size: 13.5, weight: .semibold)).lineLimit(1)
            Text(row.detail).font(.system(size: 12.5)).foregroundStyle(.secondary).lineLimit(1)
            if let why = row.why {
                Text(why).font(.system(size: 12.5)).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(row.cursor ? Color.accentColor.opacity(0.10) : .clear)
        .overlay(alignment: .leading) {
            if row.cursor { Rectangle().fill(Color.accentColor).frame(width: 3) }
        }
        .contentShape(Rectangle())
        .onTapGesture { model.point(row.index) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.accessible)
        .accessibilityAddTraits(row.cursor ? [.isSelected, .isButton] : .isButton)
    }
}
