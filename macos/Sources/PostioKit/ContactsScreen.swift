import PostioFFI
import SwiftUI

public struct ContactsScreen: View {
    let model: ContactsModel
    @FocusState private var filtering: Bool

    public init(model: ContactsModel) {
        self.model = model
    }

    static func listWidth(at width: CGFloat) -> CGFloat {
        min(420, max(312, (width * 0.32).rounded()))
    }

    public static let rowHeight: CGFloat = 52
    public static let letterHeight: CGFloat = 26

    public var body: some View {
        if let view = model.view {
            VStack(spacing: 0) {
                strip(view.strip)
                Divider()
                if let review = view.strip.review { reviewLine(review) }
                GeometryReader { proxy in
                    let directory = Self.listWidth(at: proxy.size.width)
                    let compact = proxy.size.width - directory < 780
                    HStack(spacing: 0) {
                        list(view)
                            .frame(width: directory)
                        Divider()
                        if let edit = model.edit {
                            ContactEditFormView(edit: edit, model: model, compact: compact)
                                .frame(maxWidth: .infinity)
                        } else {
                            ContactCardView(
                                card: model.card, compact: compact, run: { model.run($0) },
                                toggle: { model.toggle(switchAt: $0) },
                                split: { model.split($0) }
                            )
                            .frame(maxWidth: .infinity)
                        }
                    }
                }
                Divider()
                footer(view.footer)
            }
            .background(Color(nsColor: .textBackgroundColor))
            .coveredByPanel(model.merge != nil)
            .overlay(alignment: .top) {
                if let sheet = model.merge {
                    MergeSheetView(sheet: sheet, model: model)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(view.strip.title)
            .onChange(of: model.filterRequest) { _, _ in filtering = true }
        }
    }

    private func strip(_ strip: ContactsStripFfi) -> some View {
        SectionBarLayout {
            HStack(spacing: 8) {
                Text(strip.title).font(.system(size: 19, weight: .semibold))
                    .accessibilityAddTraits(.isHeader)
                if let cap = KeyCapSpelling.cap(strip.key) { KeyCap(cap) }
                Text(strip.total).foregroundStyle(.secondary)
            }
            HStack(spacing: 2) {
                ForEach(Array(strip.tabs.enumerated()), id: \.offset) { _, tab in
                    Button { model.choose(tab.tab) } label: {
                        HStack(spacing: 5) {
                            Text(tab.title).fontWeight(tab.on ? .semibold : .regular)
                            if let count = tab.count {
                                Text(count).foregroundStyle(.secondary)
                            }
                        }
                        .padding(.horizontal, 9)
                        .frame(height: 26)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(tab.on ? Color(nsColor: .controlBackgroundColor) : .clear)
                                .shadow(color: .black.opacity(tab.on ? 0.14 : 0), radius: 1, y: 1)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(ChromeButtonStyle())
                    .accessibilityAddTraits(tab.on ? .isSelected : [])
                }
            }
            .padding(2)
            .background(.quaternary, in: .rect(cornerRadius: 8))
            .fixedSize()
            HStack(spacing: 10) {
                filterField(strip)
                Button(action: model.startNew) {
                    HStack(spacing: 6) {
                        Image(systemName: "person.badge.plus")
                        Text(strip.newLabel)
                        if let cap = KeyCapSpelling.cap(strip.newKey) { KeyCap(cap) }
                    }
                }
                .buttonStyle(.bordered)
                .disabled(!strip.newEnabled)
                .accessibilityLabel(strip.newLabel)
            }
        }
        .font(.system(size: 13).monospacedDigit())
        .lineLimit(1)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.bar)
    }

    private func filterField(_ strip: ContactsStripFfi) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").font(.system(size: 11)).foregroundStyle(.secondary)
            TextField(
                strip.filterPlaceholder,
                text: Binding(get: { model.filter }, set: { model.filter = $0; model.typed($0) })
            )
            .textFieldStyle(.plain)
            .font(.system(size: 12.5))
            .focused($filtering)
            if let cap = KeyCapSpelling.cap(strip.filterKey) { KeyCap(cap) }
        }
        .padding(.horizontal, 8)
        .frame(width: 220, height: 28)
        .background(.background, in: .rect(cornerRadius: 6))
        .overlay {
            RoundedRectangle(cornerRadius: 6)
                .strokeBorder(filtering ? Color.accentColor : Color(nsColor: .separatorColor), lineWidth: filtering ? 2 : 1)
        }
    }

    private func reviewLine(_ line: ContactReviewLineFfi) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "person.2").foregroundStyle(.secondary).accessibilityHidden(true)
            Text(line.lead).fontWeight(.semibold)
            Text(line.text).foregroundStyle(.secondary)
            Spacer(minLength: 0)
            Button(action: model.review) {
                HStack(spacing: 6) {
                    Text(line.button).fontWeight(.medium)
                    if let cap = KeyCapSpelling.cap(line.key) { KeyCap(cap) }
                }
                .padding(.horizontal, 8)
                .frame(height: 26)
                .contentShape(Rectangle())
            }
            .buttonStyle(ChromeButtonStyle())
            .disabled(!line.enabled || model.edit != nil)
        }
        .font(.system(size: 12.5))
        .padding(.horizontal, 16)
        .frame(minHeight: 36)
        .overlay(alignment: .bottom) { Divider() }
    }

    private func list(_ view: ContactsViewFfi) -> some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(0..<model.total, id: \.self) { index in
                        ContactRowView(
                            row: model.row(at: index), selected: model.cursor == index,
                            point: { model.point(index) })
                            .id(index)
                    }
                }
            }
            .onChange(of: model.cursor) { _, cursor in
                if let cursor { proxy.scrollTo(cursor) }
            }
        }
        .background(Color(nsColor: .textBackgroundColor))
        .accessibilityLabel("Contacts")
    }

    private func footer(_ footer: ContactsFooterFfi) -> some View {
        HStack(spacing: 14) {
            FocusHintRow(
                model.edit.map { form in
                    form.hints.map { FocusHintRow.Hint(cap: KeyCapSpelling.cap($0.key) ?? $0.key, label: $0.label) }
                } ?? footer.hints.map { FocusHintRow.Hint(cap: KeyCapSpelling.cap($0.key) ?? $0.key, label: $0.label) })
            .fitting
            Spacer(minLength: 0)
            Text(footer.status).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize()
        }
        .lineLimit(1)
        .padding(.horizontal, 20)
        .frame(height: 34)
        .background(.bar)
    }
}

struct ContactRowView: View {
    let row: ContactRowViewFfi?
    let selected: Bool
    let point: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            if let letter = row?.letter {
                Text(letter)
                    .font(.system(size: 11.5, weight: .bold))
                    .foregroundStyle(.secondary)
                    .padding(.leading, 20)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .frame(height: ContactsScreen.letterHeight)
                    .background(Color(nsColor: .windowBackgroundColor))
                    .accessibilityAddTraits(.isHeader)
            }
            Group {
                if let row {
                    HStack(spacing: 10) {
                        ContactAvatarView(avatar: row.avatar, size: 32, radius: 8)
                            .overlay(alignment: .bottomTrailing) {
                                if row.marked {
                                    Image(systemName: "checkmark.circle.fill")
                                        .font(.system(size: 13)).foregroundStyle(Color.accentColor)
                                        .background(Circle().fill(Color(nsColor: .textBackgroundColor)))
                                        .offset(x: 4, y: 4)
                                        .accessibilityLabel("Marked")
                                }
                            }
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(row.name).font(.system(size: 13.5, weight: .semibold)).lineLimit(1)
                                if let tag = row.tag {
                                    Text(tag)
                                        .font(.system(size: 10.5)).foregroundStyle(.secondary)
                                        .padding(.horizontal, 6).padding(.vertical, 1)
                                        .overlay(Capsule().strokeBorder(.separator))
                                }
                            }
                            Text(row.address)
                                .font(.system(size: 12)).foregroundStyle(.secondary)
                                .lineLimit(1).truncationMode(.middle)
                                .help(row.address)
                        }
                        Spacer(minLength: 0)
                        VStack(alignment: .trailing, spacing: 2) {
                            Text(row.when).font(.system(size: 12))
                            Text(row.countLine).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        .fixedSize()
                    }
                    .padding(.horizontal, 10)
                } else {
                    Color.clear
                }
            }
            .frame(height: ContactsScreen.rowHeight)
            .background(selected ? Color.accentColor.opacity(0.08) : Color.clear, in: .rect(cornerRadius: 8))
            .overlay {
                if selected { RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 2) }
            }
            .padding(.horizontal, 5)
            .contentShape(Rectangle())
            .onTapGesture(perform: point)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { point() }
    }
}

struct ContactAvatarView: View {
    let avatar: AvatarFfi
    let size: CGFloat
    let radius: CGFloat

    var body: some View {
        Text(avatar.text)
            .font(.system(size: size * 0.36, weight: .bold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(
                RoundedRectangle(cornerRadius: avatar.round ? size / 2 : radius)
                    .fill(ContactPopoverModel.colour(avatar.rgb))
            )
            .accessibilityHidden(true)
    }
}
