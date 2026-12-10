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
                            ForEach(Self.lines(of: screen)) { line in
                                drawn(line)
                            }
                        }
                        .padding(.vertical, 8)
                        .frame(maxWidth: Self.column, alignment: .leading)
                        .frame(maxWidth: .infinity)
                    }
                    .onChange(of: Self.cursor(in: screen)) { _, index in
                        if let index { proxy.scrollTo(LineId.row(index)) }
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

    enum LineId: Hashable {
        case heading(String)
        case note(String)
        case row(UInt32)
        case empty(String)
    }

    enum Line: Hashable, Identifiable {
        case heading(String)
        case note(String)
        case row(TodayRowFfi)
        case empty(String)

        var id: LineId {
            switch self {
            case let .heading(title): .heading(title)
            case let .note(text): .note(text)
            case let .row(row): .row(row.index)
            case let .empty(text): .empty(text)
            }
        }
    }

    static func lines(of screen: TodayScreenFfi) -> [Line] {
        screen.parts.flatMap { part -> [Line] in
            let under: [Line] =
                part.rows.isEmpty
                ? (screen.loaded && !part.empty.isEmpty ? [.empty(part.empty)] : [])
                : part.rows.map(Line.row)
            return [.heading(part.title)] + (part.note.isEmpty ? [] : [.note(part.note)]) + under
        }
    }

    @ViewBuilder
    private func drawn(_ line: Line) -> some View {
        switch line {
        case let .heading(title):
            Text(title)
                .font(.system(size: 13, weight: .bold))
                .padding(.horizontal, 20)
                .padding(.top, 16)
                .padding(.bottom, 6)
                .accessibilityAddTraits(.isHeader)
        case let .note(text), let .empty(text):
            Text(text)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 20)
                .padding(.vertical, 6)
        case let .row(row):
            self.line(row)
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
        .onTapGesture(count: 2) { model.open(row.index) }
        .onTapGesture { model.point(row.index) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.accessible)
        .accessibilityAddTraits(row.cursor ? [.isSelected, .isButton] : .isButton)
    }
}
