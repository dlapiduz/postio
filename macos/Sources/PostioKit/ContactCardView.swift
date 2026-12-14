import PostioFFI
import SwiftUI

struct ContactCardView: View {
    let card: ContactCardViewFfi?
    let compact: Bool
    let run: (CardButtonFfi) -> Void
    let toggle: (Int) -> Void
    let split: (String) -> Void

    var body: some View {
        if let card {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    head(card)
                    Divider()
                    let layout = compact
                        ? AnyLayout(VStackLayout(alignment: .leading, spacing: 22))
                        : AnyLayout(HStackLayout(alignment: .top, spacing: 32))
                    layout {
                        left(card).frame(maxWidth: .infinity, alignment: .leading)
                        right(card).frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(compact ? 20 : 28)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(card.name)
        } else {
            Color.clear
        }
    }

    private func head(_ card: ContactCardViewFfi) -> some View {
        let layout = compact
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
            : AnyLayout(HStackLayout(spacing: 16))
        return layout {
            HStack(spacing: 14) {
                ContactAvatarView(avatar: card.avatar, size: compact ? 48 : 60, radius: 12)
                VStack(alignment: .leading, spacing: 3) {
                    Text(card.name).font(.system(size: 23, weight: .semibold))
                        .accessibilityAddTraits(.isHeader)
                    Text(card.role).font(.system(size: 13)).foregroundStyle(.secondary)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                ForEach(Array(card.buttons.enumerated()), id: \.offset) { _, button in
                    Button { run(button) } label: {
                        HStack(spacing: 6) {
                            Text(button.label).fontWeight(button.primary ? .semibold : .regular)
                            if let cap = KeyCapSpelling.cap(button.key) { KeyCap(cap) }
                        }
                    }
                    .buttonStyle(.bordered)
                    .disabled(!button.enabled)
                    .accessibilityLabel(button.label)
                }
            }
            .fixedSize()
        }
    }

    private func left(_ card: ContactCardViewFfi) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            section(card.addressesTitle) {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(card.addresses.enumerated()), id: \.offset) { _, line in
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(.secondary)
                                .opacity(line.primary ? 1 : 0)
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(line.address).font(.system(size: 14))
                                    .textSelection(.enabled)
                                    .fixedSize(horizontal: false, vertical: true)
                                Text(line.note).font(.system(size: 11.5)).foregroundStyle(.secondary)
                            }
                            Spacer(minLength: 0)
                            if let bounced = line.bounced {
                                Text(bounced).font(.system(size: 11.5)).foregroundStyle(.orange)
                            }
                            if line.canSplit {
                                Button("Split") { split(line.address) }
                                    .buttonStyle(.bordered).font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                                    .accessibilityLabel("Split \(line.address) into its own contact")
                            }
                        }
                    }
                    if let seen = card.alsoSeen {
                        Text(seen).font(.system(size: 12)).foregroundStyle(.secondary)
                    }
                }
            }
            section(card.arrivalTitle) {
                VStack(alignment: .leading, spacing: 12) {
                    if let route = card.arrival.first(where: \.on) {
                        Label(route.label, systemImage: "tray")
                    }
                    ForEach(Array(card.switches.enumerated()), id: \.offset) { index, line in
                        Toggle(isOn: Binding(get: { line.on }, set: { _ in toggle(index) })) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(line.title).fontWeight(.medium)
                                Text(line.note).font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .toggleStyle(.switch)
                        .disabled(!line.canToggle)
                        .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            section(card.notesTitle) {
                VStack(alignment: .leading, spacing: 8) {
                    if let notes = card.notes {
                        Text(notes).font(.system(size: 13)).padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(RoundedRectangle(cornerRadius: 8).fill(Color(nsColor: .windowBackgroundColor)))
                    }
                    Text(card.notesFoot).font(.system(size: 12)).foregroundStyle(.secondary)
                }
            }
        }
    }

    private func right(_ card: ContactCardViewFfi) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            section(card.statsTitle) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 6) {
                        ForEach(Array(card.tiles.enumerated()), id: \.offset) { _, tile in
                            VStack(alignment: .leading, spacing: 1) {
                                Text(tile.value).font(.system(size: 17, weight: .semibold)).lineLimit(1)
                                Text(tile.caption).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(2)
                            }
                            .frame(maxWidth: .infinity, minHeight: 52, alignment: .topLeading)
                            .accessibilityElement(children: .combine)
                        }
                    }
                    MonthStrip(months: card.months)
                }
            }
            if !card.lines.isEmpty {
                section(card.linesTitle) {
                    VStack(spacing: 6) {
                        ForEach(Array(card.lines.enumerated()), id: \.offset) { _, line in
                            HStack(spacing: 10) {
                                Text(line.label)
                                    .font(.system(size: 12, weight: .semibold))
                                    .foregroundStyle(line.yours ? Color.accentColor : Color.secondary)
                                    .lineLimit(1).frame(width: 112, alignment: .leading)
                                Text(line.text).font(.system(size: 12.5)).lineLimit(1)
                                Spacer(minLength: 0)
                                Text(line.state).font(.system(size: 11.5)).foregroundStyle(.secondary)
                            }
                            .padding(.horizontal, 12).frame(height: 34)
                            .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(.separator))
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
            if let title = card.filesTitle, !card.files.isEmpty {
                section(title) {
                    WrapLayout(spacing: 8) {
                        ForEach(Array(card.files.enumerated()), id: \.offset) { _, file in
                            HStack(spacing: 6) {
                                Text(file.kind).font(.system(size: 9.5, weight: .bold, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                Text(file.name).font(.system(size: 12.5))
                            }
                            .padding(.horizontal, 8).frame(height: 28)
                            .background(RoundedRectangle(cornerRadius: 6).fill(Color(nsColor: .windowBackgroundColor)))
                            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
                            .fixedSize()
                        }
                    }
                }
            }
            if let title = card.keysTitle, !card.keys.isEmpty {
                section(title) {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(Array(card.keys.enumerated()), id: \.offset) { _, key in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(key.text).font(.system(size: 12.5))
                                Text(key.fingerprint)
                                    .font(.system(size: 11.5, design: .monospaced))
                                    .foregroundStyle(.secondary)
                                    .textSelection(.enabled)
                            }
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
        }
    }

    private func section<Content: View>(_ title: String, @ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.system(size: 14, weight: .semibold)).accessibilityAddTraits(.isHeader)
            content()
        }
    }
}

private struct MonthStrip: View {
    let months: CardMonthsFfi

    var body: some View {
        VStack(spacing: 4) {
            HStack(alignment: .bottom, spacing: 3) {
                ForEach(Array(months.bars.enumerated()), id: \.offset) { _, bar in
                    RoundedRectangle(cornerRadius: 1.5)
                        .fill(Color.primary.opacity(0.18))
                        .frame(height: max(3, 44 * CGFloat(bar) / 1000))
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(height: 44, alignment: .bottom)
            HStack {
                Text(months.from)
                Spacer()
                Text(months.caption)
                Spacer()
                Text(months.to)
            }
            .font(.system(size: 11)).foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(months.caption), \(months.from) to \(months.to)")
    }
}
