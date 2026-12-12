import PostioFFI
import SwiftUI

/// The results' Events tab. Keys go through the resolver; a click tells the controller, which
/// moves the ring, and a double click opens the event's day in Calendar.
public struct EventsListView: View {
    let model: ResultsModel

    public init(model: ResultsModel) {
        self.model = model
    }

    public var body: some View {
        let _ = model.frame
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(0..<model.eventCount, id: \.self) { at in
                        let position = UInt64(at)
                        EventRowView(row: model.event(at: position), focused: model.cursor == position)
                            .frame(height: ResultsModel.Metrics.row)
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) { model.open(event: position) }
                            .simultaneousGesture(TapGesture().onEnded { model.point(event: position) })
                            .id(position)
                    }
                }
            }
            .onChange(of: model.cursor) { _, cursor in
                guard let cursor else { return }
                proxy.scrollTo(cursor)
            }
        }
        .background(Color(nsColor: .textBackgroundColor))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(model.tabs.first { $0.tab == .events }?.label ?? "")
        .accessibilityAddTraits(.isSummaryElement)
    }
}

public struct EventRowView: View {
    @Environment(\.colorScheme) private var scheme
    let row: EventRowFfi?
    let focused: Bool

    public init(row: EventRowFfi?, focused: Bool) {
        self.row = row
        self.focused = focused
    }

    public var body: some View {
        HStack(spacing: PeopleListView.Columns.gap) {
            if let row {
                RoundedRectangle(cornerRadius: 3)
                    .fill(CalendarColour.of(row.colour ?? ""))
                    .frame(width: 10, height: 10)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 3) {
                    Text(row.title).font(.system(size: 13.5, weight: .semibold))
                    Text([row.location, row.calendarName].filter { !$0.isEmpty }.joined(separator: " \u{b7} "))
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                Text(row.when)
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .fixedSize()
            } else {
                Spacer()
            }
        }
        .lineLimit(1)
        .padding(.leading, PeopleListView.Columns.leading)
        .padding(.trailing, PeopleListView.Columns.trailing)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            if focused { Color.accentColor.opacity(SearchRuns.focusFill(scheme)) }
        }
        .overlay(alignment: .bottom) {
            Rectangle().fill(.separator).frame(height: 1)
        }
        .overlay {
            Rectangle()
                .strokeBorder(Color.accentColor, lineWidth: 2)
                .opacity(focused ? 1 : 0)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row?.accessible ?? "")
        .accessibilityAddTraits(focused ? [.isSelected, .isButton] : .isButton)
    }
}
