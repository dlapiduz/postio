import PostioFFI
import SwiftUI

public struct FilterBarView: View {
    let query: SearchQueryModel
    let tabs: [TabFfi]
    let order: ConversationOrderFfi
    let sortable: Bool
    let words: SearchWordsFfi
    let pickTab: (ResultsTabFfi) -> Void
    let pickOrder: (ConversationOrderFfi) -> Void
    let anchor: (FilterKindFfi) -> AnyView

    public init(
        query: SearchQueryModel, tabs: [TabFfi], order: ConversationOrderFfi, sortable: Bool = true,
        words: SearchWordsFfi,
        pickTab: @escaping (ResultsTabFfi) -> Void, pickOrder: @escaping (ConversationOrderFfi) -> Void,
        anchor: @escaping (FilterKindFfi) -> AnyView = { _ in AnyView(EmptyView()) }
    ) {
        self.query = query
        self.tabs = tabs
        self.order = order
        self.sortable = sortable
        self.words = words
        self.pickTab = pickTab
        self.pickOrder = pickOrder
        self.anchor = anchor
    }

    public var body: some View {
        SectionBarLayout {
            tabStrip
            WrapLayout(spacing: 5) {
                // Lead with one-click filters so the first picker has room to
                // open over the results without pointing at a different button.
                ForEach(query.buttons.filter(\.isToggle)) { button in
                    FilterButton(button: button) { query.tap(button.kind) }
                }
                ForEach(query.buttons.filter { !$0.isToggle }) { button in
                    FilterButton(button: button) { query.tap(button.kind) }
                        .background(anchor(button.kind))
                }
            }
            HStack(spacing: 6) {
                Text(words.sort).font(.system(size: 12)).foregroundStyle(.secondary)
                sortMenu
            }
        }
        .lineLimit(1)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }

    private var tabStrip: some View {
        HStack(spacing: 2) {
            ForEach(tabs, id: \.tab) { tab in
                Button { pickTab(tab.tab) } label: {
                    HStack(spacing: 6) {
                        Text(tab.label).fontWeight(tab.selected ? .semibold : .regular)
                        Text(tab.count).foregroundStyle(.secondary)
                    }
                    .font(.system(size: 12.5))
                    .padding(.horizontal, 10)
                    .frame(height: 26)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(tab.selected ? AnyShapeStyle(Color(nsColor: .textBackgroundColor)) : AnyShapeStyle(.clear))
                            .shadow(color: .black.opacity(tab.selected ? 0.12 : 0), radius: 1, y: 0.5)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(ChromeButtonStyle())
                .accessibilityAddTraits(tab.selected ? [.isSelected, .isButton] : .isButton)
                .accessibilityLabel("\(tab.label), \(tab.count)")
            }
        }
        .padding(2)
        .background(RoundedRectangle(cornerRadius: 8).fill(.quaternary))
    }

    private var sortMenu: some View {
        let label = order == .bestMatch ? words.bestMatch : words.newest
        return Group {
            if sortable {
                Menu {
                    Button(words.bestMatch) { pickOrder(.bestMatch) }
                    Button(words.newest) { pickOrder(.newest) }
                } label: {
                    Text(label).font(.system(size: 12.5, weight: .semibold))
                }
                .menuStyle(.borderlessButton)
            } else {
                Text(label)
                    .font(.system(size: 12.5, weight: .semibold))
                    .padding(.trailing, 4)
            }
        }
        .fixedSize()
        .accessibilityLabel("\(words.sort): \(label)")
    }
}

struct FilterButton: View {
    let button: SearchQueryModel.Button
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                if button.applied {
                    Image(systemName: "checkmark").font(.system(size: 10, weight: .semibold))
                }
                Text(button.label)
                    .font(.system(size: 12.5, weight: button.applied ? .semibold : .regular))
                    .truncationMode(.middle)
                    .frame(maxWidth: 190)
                if !button.isToggle {
                    Image(systemName: "chevron.down").font(.system(size: 9, weight: .medium))
                        .foregroundStyle(.secondary)
                }
                if let cap = button.cap { KeyCap(cap) }
            }
            .padding(.horizontal, 6)
            .frame(height: 26)
            .background(
                button.applied ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.055),
                in: .rect(cornerRadius: 6)
            )
            .overlay {
                if button.open {
                    RoundedRectangle(cornerRadius: 6).strokeBorder(.tint, lineWidth: 2)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(ChromeButtonStyle())
        .fixedSize()
        .help(button.cap.map { "\(button.label)  \($0)" } ?? button.label)
        .accessibilityLabel(button.label)
        .accessibilityAddTraits(button.applied ? [.isSelected, .isButton] : .isButton)
    }
}
