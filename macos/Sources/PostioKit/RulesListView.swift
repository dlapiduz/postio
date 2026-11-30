import PostioFFI
import SwiftUI

public struct RulesListView: View {
    let model: RulesListModel

    public init(model: RulesListModel) {
        self.model = model
    }

    public var body: some View {
        if let view = model.view {
            VStack(spacing: 0) {
                header(view)
                Divider()
                if let empty = view.empty {
                    emptyState(empty, hint: view.emptyHint)
                } else {
                    rows(view)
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
            .accessibilityLabel(view.title)
        }
    }

    private func header(_ view: RulesListFfi) -> some View {
        ZStack {
            VStack(spacing: 1) {
                Text(view.title).font(.system(size: 13.5, weight: .bold))
                Text(view.subtitle).font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            HStack {
                Button(action: model.back) {
                    HStack(spacing: 4) {
                        Image(systemName: "chevron.left").font(.system(size: 12, weight: .semibold))
                        Text("Inbox").font(.system(size: 13.5, weight: .semibold))
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Back to the inbox")
                Spacer()
                Text(view.count).font(.system(size: 12).monospacedDigit()).foregroundStyle(.secondary)
            }
            .padding(.horizontal, 16)
        }
        .frame(height: 44)
    }

    private func emptyState(_ said: String, hint: String?) -> some View {
        VStack(spacing: 6) {
            Spacer()
            Text(said).font(.system(size: 15, weight: .semibold))
            if let hint { Text(hint).font(.system(size: 13)).foregroundStyle(.secondary) }
            Spacer()
        }
        .frame(maxWidth: .infinity)
    }

    private func rows(_ view: RulesListFfi) -> some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(Array(view.rows.enumerated()), id: \.offset) { index, row in
                    line(row, at: index, cursor: view.cursor.map(Int.init) == index, buttons: view.buttons)
                    Divider()
                }
            }
        }
    }

    private func line(_ row: RuleRowFfi, at index: Int, cursor: Bool, buttons: [RuleButtonFfi]) -> some View {
        HStack(spacing: 12) {
            Text(row.name)
                .font(.system(size: 13.5, weight: .semibold))
                .lineLimit(1)
                .frame(width: 180, alignment: .leading)
            Text(row.matches)
                .font(.system(size: 13, design: .monospaced))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
            if cursor {
                ForEach(buttons, id: \.command) { button in
                    FocusVerbButton(button.label, cap: KeyCapSpelling.cap(button.key), bold: false) {
                        model.press(row: index, command: button.command)
                    }
                }
            }
            if let when = row.when {
                Text(when).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
            }
            if let next = row.next {
                Text(next).font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(1)
            }
            Text(row.holds)
                .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                .padding(.horizontal, 8)
                .frame(height: 20)
                .background(Capsule().fill(.quaternary))
        }
        .padding(.horizontal, 20)
        .frame(height: 44)
        .background(cursor ? Color.accentColor.opacity(0.10) : .clear)
        .overlay(alignment: .leading) {
            if cursor { Rectangle().fill(Color.accentColor).frame(width: 3) }
        }
        .contentShape(Rectangle())
        .onTapGesture { model.point(index) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(cursor ? [.isSelected, .isButton] : .isButton)
    }
}
