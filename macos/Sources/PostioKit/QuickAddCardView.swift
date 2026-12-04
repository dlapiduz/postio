import PostioFFI
import SwiftUI

public struct QuickAddCardView: View {
    let model: CalendarModel
    let view: QuickAddFfi

    @FocusState private var focused: Bool

    public init(model: CalendarModel, view: QuickAddFfi) {
        self.model = model
        self.view = view
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("New event").font(.system(size: 13, weight: .bold))
            TextField(
                "Lunch with Ana thursday 12:30 at Harbor Café",
                text: Binding(get: { view.text }, set: { model.quickAddTyped($0) })
            )
            .textFieldStyle(.plain)
            .font(.system(size: 14))
            .focused($focused)
            .onSubmit { model.run("save_event") }
            .onExitCommand { model.run("back") }
            .onKeyPress(.tab) {
                model.quickAddNextCalendar()
                return .handled
            }
            .accessibilityLabel("New event, in plain words")
            if !view.rows.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(view.rows.enumerated()), id: \.offset) { _, row in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text(row.label).font(.system(size: 11.5)).foregroundStyle(.secondary)
                                .frame(width: 60, alignment: .trailing)
                            Text(row.value).font(.system(size: 12.5, weight: .medium))
                            Text(row.from).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            if let strip = view.strip {
                Text(strip).font(.system(size: 11.5)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !view.keys.isEmpty {
                HStack(spacing: 10) {
                    ForEach(Array(view.keys.enumerated()), id: \.offset) { _, hint in
                        HStack(spacing: 5) {
                            if let cap = KeyCapSpelling.cap(hint.key) { KeyCap(cap) }
                            Text(hint.label).font(.system(size: 11)).foregroundStyle(.tertiary)
                        }
                    }
                }
            }
        }
        .padding(16)
        .frame(width: 420)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .windowBackgroundColor)))
        .shadow(radius: 12, y: 4)
        .onAppear { focused = true }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("New event")
    }
}
