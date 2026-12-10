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
                    ScrollViewReader { proxy in
                        ScrollView {
                            VStack(alignment: .leading, spacing: 18) {
                                header(screen.header)
                                if geometry.size.width >= Self.twoColumnWidth {
                                    twoColumnBody(screen)
                                } else {
                                    singleColumnBody(screen)
                                }
                            }
                            .padding(.horizontal, 24)
                            .padding(.vertical, 20)
                            .frame(
                                maxWidth: geometry.size.width >= Self.twoColumnWidth
                                    ? Self.dashboardWidth : Self.column,
                                alignment: .leading
                            )
                            .frame(maxWidth: .infinity)
                        }
                        .onChange(of: Self.cursor(in: screen)) { _, index in
                            if let index { proxy.scrollTo(LineId.row(index)) }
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

    static let column: CGFloat = 720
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

    private func header(_ header: TodayHeaderFfi) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(header.dateLine.isEmpty ? "Today" : header.dateLine)
                    .font(.system(size: 22, weight: .bold))
                    .accessibilityAddTraits(.isHeader)
                if !header.summary.isEmpty {
                    Text(header.summary)
                        .font(.system(size: 13.5))
                        .foregroundStyle(.secondary)
                }
            }
            if !header.glance.isEmpty {
                TodayChipWrap(spacing: 8) {
                    ForEach(Array(header.glance.enumerated()), id: \.offset) { _, chip in
                        glanceChip(chip)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func glanceChip(_ chip: TodayGlanceChipFfi) -> some View {
        let tint = Self.toneColor(chip.tone)
        return HStack(spacing: 5) {
            Image(systemName: Self.glanceSymbol(chip.kind))
                .font(.system(size: 11, weight: .semibold))
            Text(chip.label)
                .font(.system(size: 12, weight: .medium))
                .monospacedDigit()
        }
        .foregroundStyle(chip.tone == .neutral ? AnyShapeStyle(.secondary) : AnyShapeStyle(tint))
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(
            Capsule()
                .fill(chip.tone == .neutral ? Color.primary.opacity(0.05) : tint.opacity(0.11))
        )
        .overlay(
            Capsule()
                .strokeBorder(
                    chip.tone == .neutral ? Color.primary.opacity(0.10) : tint.opacity(0.24),
                    lineWidth: 0.75
                )
        )
    }

    private func twoColumnBody(_ screen: TodayScreenFfi) -> some View {
        let split = Self.columns(of: screen)
        return HStack(alignment: .top, spacing: 16) {
            VStack(alignment: .leading, spacing: 14) {
                ForEach(split.primary, id: \.kind) { part in
                    card(part, loaded: screen.loaded)
                }
            }
            .frame(maxWidth: .infinity, alignment: .topLeading)

            VStack(alignment: .leading, spacing: 14) {
                ForEach(split.secondary, id: \.kind) { part in
                    card(part, loaded: screen.loaded)
                }
            }
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }

    private func singleColumnBody(_ screen: TodayScreenFfi) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(screen.parts, id: \.kind) { part in
                card(part, loaded: screen.loaded)
            }
        }
    }

    private func card(_ part: TodayPartFfi, loaded: Bool) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 7) {
                Image(systemName: Self.partSymbol(part.kind))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(Self.partTint(part.kind))
                Text(part.title)
                    .font(.system(size: 13.5, weight: .bold))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                if !part.subtitle.isEmpty {
                    Text(part.subtitle)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 12)
            .padding(.bottom, part.note.isEmpty ? 10 : 4)

            if !part.note.isEmpty {
                Text(part.note)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 14)
                    .padding(.bottom, 10)
            }

            Divider().opacity(0.6)

            if part.rows.isEmpty {
                if loaded && !part.empty.isEmpty {
                    Text(part.empty)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 14)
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
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(Color(nsColor: .controlBackgroundColor).opacity(0.65))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(.separator.opacity(0.75), lineWidth: 1)
        )
        .clipShape(RoundedRectangle(cornerRadius: 12))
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
                        .font(.system(size: 13.5, weight: .semibold))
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
                            badgePill(badge)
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
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(row.cursor ? Color.accentColor.opacity(0.11) : .clear)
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

    private func badgePill(_ badge: TodayBadgeFfi) -> some View {
        let tint = Self.toneColor(badge.tone)
        return Text(badge.label)
            .font(.system(size: 10.5, weight: .semibold))
            .foregroundStyle(badge.tone == .neutral ? AnyShapeStyle(.secondary) : AnyShapeStyle(tint))
            .padding(.horizontal, 6.5)
            .padding(.vertical, 2)
            .background(
                Capsule()
                    .fill(badge.tone == .neutral ? Color.primary.opacity(0.06) : tint.opacity(0.13))
            )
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

private struct TodayChipWrap: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var widest: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > maxWidth {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            x += size.width + spacing
            widest = max(widest, x - spacing)
            rowHeight = max(rowHeight, size.height)
        }
        return CGSize(width: min(maxWidth, widest), height: y + rowHeight)
    }

    func placeSubviews(
        in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
    ) {
        var x = bounds.minX
        var y = bounds.minY
        var rowHeight: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX {
                x = bounds.minX
                y += rowHeight + spacing
                rowHeight = 0
            }
            subview.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}
