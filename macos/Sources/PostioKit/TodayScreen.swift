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
                GeometryReader { geometry in
                    let wide = geometry.size.width >= Self.twoColumnWidth
                    let width = wide ? Self.dashboardWidth : Self.column
                    VStack(spacing: 0) {
                        TodayHeader(header: screen.header)
                            .frame(maxWidth: width)
                            .frame(maxWidth: .infinity)
                            .background(.bar)
                        Divider()
                        ScrollViewReader { proxy in
                            ScrollView {
                                Group {
                                    if wide {
                                        twoColumnBody(screen)
                                    } else {
                                        singleColumnBody(screen)
                                    }
                                }
                                .padding(.horizontal, 18)
                                .padding(.vertical, 12)
                                .frame(maxWidth: width, alignment: .leading)
                                .frame(maxWidth: .infinity)
                            }
                            .onChange(of: Self.cursor(in: screen)) { _, index in
                                if let index { proxy.scrollTo(LineId.row(index)) }
                            }
                        }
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

    static let column: CGFloat = 840
    static let twoColumnWidth: CGFloat = 880
    static let dashboardWidth: CGFloat = 1120

    static func cursor(in screen: TodayScreenFfi) -> UInt32? {
        screen.parts.lazy.flatMap(\.rows).first(where: \.cursor)?.index
    }

    static func columns(of screen: TodayScreenFfi) -> (primary: [TodayPartFfi], secondary: [TodayPartFfi]) {
        (
            screen.parts.filter { $0.column == .primary },
            screen.parts.filter { $0.column == .secondary }
        )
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

    private func twoColumnBody(_ screen: TodayScreenFfi) -> some View {
        let split = Self.columns(of: screen)
        return HStack(alignment: .top, spacing: 30) {
            VStack(alignment: .leading, spacing: 14) {
                ForEach(split.primary, id: \.kind) { part in
                    section(part, loaded: screen.loaded)
                }
            }
            .frame(maxWidth: .infinity, alignment: .topLeading)

            VStack(alignment: .leading, spacing: 14) {
                ForEach(split.secondary, id: \.kind) { part in
                    section(part, loaded: screen.loaded)
                }
            }
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }

    private func singleColumnBody(_ screen: TodayScreenFfi) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(screen.parts, id: \.kind) { part in
                section(part, loaded: screen.loaded)
            }
        }
    }

    private func section(_ part: TodayPartFfi, loaded: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 7) {
                Image(systemName: Self.partSymbol(part.kind))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(Self.partTint(part.kind))
                    .accessibilityHidden(true)
                Text(part.title)
                    .font(.system(size: 15, weight: .semibold))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                if !part.subtitle.isEmpty {
                    Text(part.subtitle)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
            }
            .padding(.horizontal, 10)
            .padding(.top, 6)
            .padding(.bottom, part.note.isEmpty ? 10 : 4)

            if !part.note.isEmpty {
                Text(part.note)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.bottom, 10)
            }

            Divider().opacity(0.6)

            if part.rows.isEmpty {
                if loaded && !part.empty.isEmpty {
                    Text(part.empty)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 12)
                }
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(part.rows.enumerated()), id: \.element.index) { offset, row in
                        if offset > 0 {
                            Divider().opacity(0.45).padding(.leading, 14)
                        }
                        self.line(row, part: part.kind)
                            .id(LineId.row(row.index))
                    }
                }
            }
        }
    }

    private func line(_ row: TodayRowFfi, part: TodayPartKindFfi) -> some View {
        let secondary = Self.displayDetail(for: row)
        return HStack(alignment: .top, spacing: 10) {
            if let hex = row.accentColor, !hex.isEmpty {
                RoundedRectangle(cornerRadius: 2)
                    .fill(CalendarColour.of(hex))
                    .frame(width: 3.5, height: 32)
                    .padding(.top, 2)
            }
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(row.title)
                        .font(.system(size: 13.5, weight: part == .catchUp ? .medium : .semibold))
                        .lineLimit(1)
                    Spacer(minLength: 6)
                    if !row.meta.isEmpty {
                        Text(row.meta)
                            .font(.system(size: 12, weight: part == .billsDue ? .semibold : .medium))
                            .foregroundStyle(part == .billsDue ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                            .monospacedDigit()
                            .lineLimit(1)
                    }
                }
                if row.badge != nil || !secondary.isEmpty {
                    HStack(spacing: 6) {
                        if let badge = row.badge {
                            badgeLabel(badge)
                        }
                        if !secondary.isEmpty {
                            Text(secondary)
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                if let progress = row.progress, progress >= 1 {
                    progressTrack(stage: Int(progress), tone: row.badge?.tone ?? .accent)
                        .padding(.top, 2)
                }
                if let why = row.why {
                    Text(why)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(row.cursor ? Color.accentColor.opacity(0.08) : .clear, in: .rect(cornerRadius: 8))
        .overlay {
            if row.cursor { RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 2) }
        }
        .help(row.accessible)
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { model.open(row.index) }
        .onTapGesture { model.point(row.index) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.accessible)
        .accessibilityAction { model.open(row.index) }
        .accessibilityAddTraits(row.cursor ? [.isSelected, .isButton] : .isButton)
    }

    private func badgeLabel(_ badge: TodayBadgeFfi) -> some View {
        HStack(spacing: 5) {
            Circle().fill(Self.toneColor(badge.tone)).frame(width: 6, height: 6)
            Text(badge.label).font(.system(size: 12, weight: .medium))
        }
        .fixedSize()
    }

    private func progressTrack(stage: Int, tone: TodayBadgeToneFfi) -> some View {
        let fill = Self.toneColor(tone)
        return HStack(spacing: 4) {
            ForEach(1...4, id: \.self) { step in
                Capsule()
                    .fill(step <= stage ? fill : Color.primary.opacity(0.10))
                    .frame(height: 3.5)
            }
        }
        .accessibilityHidden(true)
    }

    static func displayDetail(for row: TodayRowFfi) -> String {
        guard let badge = row.badge else { return row.detail }
        if row.detail == badge.label { return "" }
        let prefix = "\(badge.label) \u{b7} "
        if row.detail.hasPrefix(prefix) {
            return String(row.detail.dropFirst(prefix.count))
        }
        return row.detail
    }

    static func toneColor(_ tone: TodayBadgeToneFfi) -> Color {
        switch tone {
        case .neutral: .secondary
        case .accent: .accentColor
        case .success: .green
        case .warning: .orange
        case .danger: .red
        }
    }

    static func glanceSymbol(_ kind: TodayGlanceKindFfi) -> String {
        switch kind {
        case .calendar: "calendar"
        case .flight: "airplane"
        case .package: "shippingbox.fill"
        case .bill: "creditcard.fill"
        case .needsYou: "envelope.badge.fill"
        case .followUp: "clock.arrow.circlepath"
        }
    }

    static func partSymbol(_ kind: TodayPartKindFfi) -> String {
        switch kind {
        case .calendar: "calendar"
        case .comingUp: "airplane"
        case .onTheWay: "shippingbox.fill"
        case .billsDue: "creditcard.fill"
        case .needsYou: "envelope.badge.fill"
        case .followUps: "arrow.uturn.left.circle.fill"
        case .catchUp: "sparkles"
        }
    }

    static func partTint(_ kind: TodayPartKindFfi) -> Color {
        switch kind {
        case .calendar, .comingUp, .needsYou: .accentColor
        case .onTheWay: .green
        case .billsDue: .orange
        case .followUps, .catchUp: .secondary
        }
    }
}

struct TodayHeader: View {
    let header: TodayHeaderFfi

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline, spacing: 14) { heading }.fixedSize()
                VStack(alignment: .leading, spacing: 4) { heading }
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !header.glance.isEmpty {
                WrapLayout(spacing: 12) {
                    ForEach(Array(header.glance.enumerated()), id: \.offset) { _, chip in
                        HStack(spacing: 5) {
                            Image(systemName: TodayScreen.glanceSymbol(chip.kind))
                                .foregroundStyle(TodayScreen.toneColor(chip.tone))
                                .accessibilityHidden(true)
                            Text(chip.label).monospacedDigit()
                        }
                        .font(.system(size: 12, weight: .medium))
                    }
                }
            }
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private var heading: some View {
        Text(header.dateLine.isEmpty ? "Today" : header.dateLine)
            .font(.system(size: 20, weight: .semibold))
            .accessibilityAddTraits(.isHeader)
        if !header.summary.isEmpty {
            Text(header.summary)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
        }
    }
}
