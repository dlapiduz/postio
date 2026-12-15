import AppKit
import PostioFFI
import SwiftUI
import PostioKit

public struct ComposeView: View {
    private let session: PostioSession
    private let model: ComposeModel
    private let accounts: [AccountFfi]
    private let contacts: ContactsSource?
    private let edited: () -> Void
    private let close: () -> Void

    @FocusState private var focus: ComposeField?
    @Environment(\.undoManager) private var undoManager
    @FocusState private var chooserFocus: Bool
    // AppKit gives the native rich editor first responder separately.
    @State private var richKeyboard = 0
    @State private var askingForLink = false
    @State private var confirmingDiscard = false
    /// Held, not computed in the dialog, because they are computed as it opens (`schedulePresets`).
    @State private var schedule: [SchedulePresetFfi] = []
    @State private var reminders: [SchedulePresetFfi] = []
    @State private var linkAddress = ""

    enum Metrics {
        static let rowHeight: CGFloat = 42
        static let labelWidth: CGFloat = 82
        static let inset: CGFloat = 20
        static let narrowSource: CGFloat = 760
        static let valueSize: CGFloat = 13.5
        static let labelSize: CGFloat = 13
        static let suggestionWidth: CGFloat = 440
        static let suggestionsShown = 6
        static let bodySize: CGFloat = 15
        static let suggestionBlock: CGFloat = 300
        static let besideFrom: CGFloat = 860
        static let bodyLeading: CGFloat = 6
    }

    public init(
        session: PostioSession,
        model: ComposeModel,
        accounts: [AccountFfi] = [],
        contacts: ContactsSource? = nil,
        edited: @escaping () -> Void,
        close: @escaping () -> Void
    ) {
        self.session = session
        self.model = model
        self.accounts = accounts
        self.contacts = contacts
        self.edited = edited
        self.close = close
    }

    public var body: some View {
        VStack(spacing: 0) {
            if let bar = model.olderReply {
                OlderReplyBar(bar: bar) { session.invoke($0) }
                Divider()
            }
            if let chooser = model.chooser {
                ForwardChooserView(chooser: chooser) { session.focusForwardFormClicked($0) }
                    .focusable()
                    .focused($chooserFocus)
                    .focusEffectDisabled()
                    .onKeyPress(keys: [.tab]) { press in
                        guard !press.modifiers.contains(.shift) else { return .ignored }
                        focus = .to
                        return .handled
                    }
                Divider()
            }
            fromRow
            Divider()
            recipientRow("To", field: .to, text: Bindable(model).to, hint: !model.showsCopyFields)
                .zIndex(model.suggesting == .to ? 1 : 0)
            if model.showsCopyFields {
                Divider()
                recipientRow("Cc", field: .cc, text: Bindable(model).cc, hint: false)
                    .zIndex(model.suggesting == .cc ? 1 : 0)
                Divider()
                recipientRow("Bcc", field: .bcc, text: Bindable(model).bcc, hint: false)
                    .zIndex(model.suggesting == .bcc ? 1 : 0)
            }
            Divider()
            row("Subject", field: .subject) {
                TextField("", text: Bindable(model).subject)
                    .textFieldStyle(.plain)
                    .font(.system(size: Metrics.valueSize, weight: .semibold))
                    .focused($focus, equals: .subject)
                    .accessibilityLabel("Subject")
                    .onKeyPress(keys: [.tab]) { press in
                        if press.modifiers.contains(.shift) { return stepBack(from: .subject) }
                        return model.takeSubjectSuggestion() ? .handled : .ignored
                    }
            }
            if let offered = model.subjectSuggestion { subjectOffer(offered) }
            Divider()
            if !model.labels.isEmpty {
                labelsRow
                Divider()
            }
            if let newer = model.newer, !newer.isEmpty {
                NewerMessagesView(messages: newer)
                Divider()
            }
            if model.rich { formatBar }
            bodyEditor
                .overlay(alignment: .top) {
                    if focus == .body {
                        Rectangle().fill(.tint.opacity(0.7)).frame(height: 2)
                            .allowsHitTesting(false)
                    }
                }
            if !model.attachments.isEmpty { attachments }
            let remote = model.remoteImages
            if !remote.isEmpty { remoteRows(remote) }
            if model.changingAttachments { statusRow("Updating attachments…") }
            if let status = model.status { statusRow(status) }
            if let warning = model.remoteWarning(key: remoteKey ?? "") { statusRow(warning) }
            Divider()
            footer
        }
        .background(Color(nsColor: .textBackgroundColor))
        .task {
            // A moment after appearing, once the window is key: set before, AppKit gave To the
            // keyboard over it.
            try? await Task.sleep(for: .milliseconds(60))
            if model.chooserHasKeyboard {
                chooserFocus = true
                return
            }
            focus = model.to.isEmpty ? .to : .body
            if !model.to.isEmpty && model.rich { richKeyboard += 1 }
        }
        .onChange(of: model.chooserHasKeyboard) { _, holds in
            if holds { chooserFocus = true }
        }
        .onChange(of: focus) { before, field in
            if field != nil { model.releaseChooser() }
            if before == .subject, field != .subject { model.dismissSubjectSuggestion() }
        }
        .onChange(of: model.subjectSuggestion) { _, offered in
            if offered != nil { focus = .subject }
        }
        .onChange(of: model.suggestionUndo) { _, step in
            guard step != nil else { return }
            undoManager?.registerUndo(withTarget: model) { model in
                MainActor.assumeIsolated { model.undoSuggestion() }
            }
        }
        .onChange(of: model.subjectUndo) { _, step in
            guard step != nil else { return }
            undoManager?.registerUndo(withTarget: model) { model in
                MainActor.assumeIsolated { model.undoSubject() }
            }
        }
        .onAppear {
            // Read now: this window may have been open since before the setting was chosen (#1288).
            model.refreshEditor()
        }
        .onReceive(
            NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)
        ) { _ in
            if model.isHandedOff { model.takeBack(through: session) }
        }
        // On a pause rather than a keystroke: the controller waits out the quiet period
        // (`FocusSaveDraft`) and saves at once on close.
        .onChange(of: model.edited) { _, _ in edited() }
        // Only typing completes: a reply opens with no list showing.
        .onChange(of: model.to) { _, text in complete(.to, text) }
        .onChange(of: model.cc) { _, text in complete(.cc, text) }
        .onChange(of: model.bcc) { _, text in complete(.bcc, text) }
        .onChange(of: focus) { _, now in
            if now?.recipient != model.suggesting { model.dismissSuggestions() }
        }
        .modifier(Requests(
            model: model, session: session, close: close, schedule: $schedule,
            reminders: $reminders, askingForLink: $askingForLink, linkAddress: $linkAddress,
            confirmingDiscard: $confirmingDiscard, attach: attach, insertImage: insertImage))
    }

    private func row<Value: View>(
        _ label: String, field: ComposeField? = nil, @ViewBuilder value: () -> Value
    ) -> some View {
        let active = field != nil && focus == field
        return HStack(spacing: 0) {
            Text(label)
                .font(.system(size: Metrics.labelSize, weight: active ? .semibold : .regular))
                .foregroundStyle(active ? Color.primary : Color.secondary)
                .frame(width: Metrics.labelWidth, alignment: .leading)
            value()
        }
        .padding(.horizontal, Metrics.inset)
        .frame(height: Metrics.rowHeight)
        .background(active ? Color.accentColor.opacity(0.055) : .clear)
        .overlay(alignment: .leading) {
            if active {
                Capsule().fill(.tint).frame(width: 3, height: 24).padding(.leading, 6)
            }
        }
    }

    private var fromRow: some View {
        row("From") {
            Text(fromName)
                .font(.system(size: Metrics.valueSize))
                .lineLimit(1)
            Spacer(minLength: 12)
            let senders = accounts.filter(\.enabled)
            if senders.count > 1 {
                Menu {
                    ForEach(senders, id: \.id) { account in
                        Button(account.address) { model.choose(account: account) }
                    }
                } label: {
                    Text(fromAddress).font(.system(size: 13))
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .accessibilityLabel("Write from")
            } else {
                Text(fromAddress).foregroundStyle(.secondary).lineLimit(1)
                    .truncationMode(.middle).help(fromAddress)
            }
        }
        .accessibilityElement(children: .contain)
    }

    private var chosen: AccountFfi? { accounts.first { $0.id == model.account } }

    private var fromName: String {
        if let chosen, !chosen.displayName.isEmpty { return chosen.displayName }
        return model.from
    }

    private var fromAddress: String { chosen?.address ?? "" }

    private var labelsRow: some View {
        row("Labels") {
            HStack(spacing: 6) {
                ForEach(model.labels, id: \.id) { label in
                    HStack(spacing: 6) {
                        Text(label.name)
                            .font(.system(size: 12.5, weight: .semibold))
                            .lineLimit(1)
                        Button { model.removeLabel(label.id) } label: {
                            Image(systemName: "xmark")
                                .font(.system(size: 9, weight: .semibold))
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove the label \(label.name)")
                    }
                    .padding(.horizontal, 9)
                    .frame(height: 24)
                    .background(Capsule().fill(.quaternary))
                    .accessibilityElement(children: .contain)
                }
            }
            Spacer(minLength: 12)
            if model.labelsFromThread {
                Text("from the thread")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Labels")
    }

    private func recipientRow(
        _ label: String, field: ComposeField, text: Binding<String>, hint: Bool
    ) -> some View {
        row(label, field: field) {
            TextField("", text: text)
                .textFieldStyle(.plain)
                .font(.system(size: Metrics.valueSize))
                .focused($focus, equals: field)
                .accessibilityLabel(label)
                .onKeyPress(.downArrow) { suggestionKey { model.moveSuggestion(by: 1) } }
                .onKeyPress(.upArrow) { suggestionKey { model.moveSuggestion(by: -1) } }
                .onKeyPress(.return) { suggestionKey { model.acceptSuggestion() } }
                .onKeyPress(keys: [.tab]) { press in
                    if press.modifiers.contains(.shift) { return stepBack(from: field) }
                    return suggestionKey { model.acceptSuggestion() }
                }
            if hint {
                Button { model.toggleCopyFields() } label: {
                    HStack(spacing: 6) {
                        Text("Cc \u{b7} Bcc").font(.system(size: 12.5, weight: .medium))
                        if let key = cap("copy_fields") { KeyCap(key) }
                        Image(systemName: "chevron.down").font(.system(size: 9))
                    }
                    .padding(.horizontal, 6)
                    .frame(height: 26)
                    .contentShape(Rectangle())
                }
                .buttonStyle(ChromeButtonStyle())
                .accessibilityLabel("Show the Cc and Bcc fields")
            }
        }
        .overlay(alignment: .topLeading) {
            if model.suggesting == field.recipient, !model.suggestions.isEmpty {
                suggestionList
                    .offset(x: Metrics.inset + Metrics.labelWidth - 12, y: Metrics.rowHeight - 2)
            }
        }
    }

    /// At the top it is handled and goes nowhere, rather than leaving the composer.
    private func stepBack(from field: ComposeField) -> KeyPress.Result {
        model.dismissSuggestions()
        if let previous = field.previous(showingCopyFields: model.showsCopyFields) {
            focus = previous
        }
        return .handled
    }

    private func suggestionKey(_ act: () -> Void) -> KeyPress.Result {
        guard model.suggesting != nil else { return .ignored }
        act()
        return .handled
    }

    /// The chord, not the list's bare `h`, which is a letter being typed here.
    private var remindCap: String? {
        session.bindings(for: "remind_if_no_reply")
            .first { $0.contains("+") }
            .flatMap { KeyCapSpelling.cap($0) }
    }

    private var suggestionList: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(Array(model.suggestions.prefix(Metrics.suggestionsShown).enumerated()), id: \.offset) { index, suggestion in
                Button {
                    model.moveSuggestion(by: index - model.highlighted)
                    model.acceptSuggestion()
                } label: {
                    HStack {
                        Text(suggestion.label)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                        Spacer(minLength: 8)
                        if suggestion.group {
                            Text("group").font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                    }
                    .padding(.horizontal, 8)
                    .frame(height: 30)
                    .contentShape(Rectangle())
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .strokeBorder(Color.accentColor, lineWidth: index == model.highlighted ? 2 : 0)
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(6)
        .frame(width: Metrics.suggestionWidth, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8).fill(Color(nsColor: .windowBackgroundColor))
                .shadow(color: .black.opacity(0.18), radius: 10, y: 4)
        )
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Suggested recipients")
    }

    private func complete(_ field: RecipientField, _ text: String) {
        guard focus?.recipient == field else { return }
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty else {
            model.dismissSuggestions()
            return
        }
        let session = session
        let account = model.account
        Task { @MainActor in
            let answer: [RecipientSuggestionFfi]
            if let contacts {
                answer = await contacts.suggestions(for: text) { words, extra in
                    session.recipientSuggestions(account: account, text: words, limit: 8, extra: extra)
                }
            } else {
                answer = await Task.detached {
                    session.recipientSuggestions(account: account, text: text, limit: 8, extra: [])
                }.value
            }
            model.suggest(answer, in: field, for: text)
        }
    }

    private var bodyEditor: some View {
        GeometryReader { window in
            let column = ComposeColumn.width(window: window.size.width)
            let beside = window.size.width >= Metrics.besideFrom
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top, spacing: 0) {
                    bodyEditor(column: column, window: window.size.width)
                    if beside, let suggestion = model.suggestion {
                        suggestionBlock(suggestion)
                            .frame(width: Metrics.suggestionBlock)
                            .padding(.trailing, Metrics.inset)
                            .padding(.top, 14)
                    }
                }
                if !beside, let suggestion = model.suggestion {
                    suggestionBlock(suggestion)
                        .frame(maxWidth: column, alignment: .leading)
                        .padding(.horizontal, Metrics.inset)
                        .padding(.bottom, 10)
                }
                if let note = model.draftNote { draftNote(note) }
                if let notice = model.editorNotice { editorNotice(notice) }
            }
        }
    }

    private func suggestionBlock(_ suggestion: SuggestionFfi) -> some View {
        ComposeSuggestionView(
            suggestion: suggestion,
            use: { session.focusUseChoice($0) },
            dismiss: { session.invoke("dismiss_suggestion") })
    }

    private func subjectOffer(_ offered: SubjectSuggestion) -> some View {
        Button { model.takeSubjectSuggestion() } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(offered.text)
                    .font(.system(size: Metrics.valueSize, weight: .semibold))
                    .lineLimit(1)
                Text(offered.keys)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.leading, Metrics.inset + Metrics.labelWidth)
        .padding(.trailing, Metrics.inset)
        .padding(.bottom, 8)
        .accessibilityLabel(offered.spoken)
    }

    private func draftNote(_ note: String) -> some View {
        Text(note)
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, Metrics.inset)
            .padding(.vertical, 6)
            .accessibilityAddTraits(.updatesFrequently)
    }

    private func editorNotice(_ notice: String) -> some View {
        HStack(spacing: 8) {
            Text(notice).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            if model.noticeUndoes {
                Button("Undo") { model.undoNarrowing() }
            }
        }
        .font(.callout)
        .foregroundStyle(.secondary)
        .padding(.horizontal, Metrics.inset)
        .padding(.vertical, 6)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }

    @ViewBuilder
    private func bodyEditor(column: CGFloat, window: CGFloat) -> some View {
        if model.rich, model.sourceShown {
            VStack(alignment: .leading, spacing: 0) {
                Text(markdownSourceStrip(
                    key: KeyCapSpelling.cap(session.binding(for: "toggle_markdown_source")) ?? "",
                    narrow: window < Metrics.narrowSource))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, Metrics.inset)
                    .padding(.top, 8)
                MarkdownSourceEditor(model: model)
                    .disabled(model.isHandedOff)
            }
            .frame(maxWidth: column + 2 * Metrics.inset)
            .frame(maxWidth: .infinity, alignment: .leading)
        } else if model.rich {
            NativeComposeEditor(
                session: session, model: model, keyboard: richKeyboard,
                backtab: { _ = stepBack(from: .body) })
                .disabled(model.isHandedOff)
                .accessibilityLabel("Message body")
                .frame(maxWidth: column + 2 * Metrics.inset)
                .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            VStack(alignment: .leading, spacing: 0) {
                TextEditor(text: Bindable(model).body)
                    .font(.system(size: Metrics.bodySize))
                    .lineSpacing(Metrics.bodyLeading)
                    .scrollContentBackground(.hidden)
                    .focused($focus, equals: .body)
                    .onKeyPress(keys: [.tab]) { press in
                        press.modifiers.contains(.shift) ? stepBack(from: .body) : .ignored
                    }
                    .disabled(model.isHandedOff)
                    .accessibilityLabel("Message body")
                if let fold = model.quoteFold {
                    if model.forwardedRows.isEmpty {
                        quoteFold(fold)
                    } else {
                        ForwardedRowsView(rows: model.forwardedRows, cap: expandQuotedCap) {
                            session.invoke("expand_quoted")
                        }
                    }
                }
            }
            .frame(maxWidth: column, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Metrics.inset - 5)
            .padding(.vertical, 14)
        }
    }

    private func quoteFold(_ fold: QuoteFoldFfi) -> some View {
        Button { session.invoke("expand_quoted") } label: {
            HStack(spacing: 8) {
                Image(systemName: "chevron.right").font(.system(size: 10, weight: .medium))
                Image(systemName: "text.quote").foregroundStyle(.secondary)
                Text(fold.summary).font(.system(size: 13)).lineLimit(1)
                    .truncationMode(.middle).help(fold.summary)
                Spacer(minLength: 4)
                if let cap = expandQuotedCap { KeyCap(cap) }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(RoundedRectangle(cornerRadius: 6).fill(.quaternary.opacity(0.6)))
            .contentShape(Rectangle())
        }
        .buttonStyle(ChromeButtonStyle())
        .padding(.leading, 5)
        .padding(.bottom, 8)
        .accessibilityLabel("\(fold.summary). Show the quoted text")
    }

    private var expandQuotedCap: String? {
        KeyCapSpelling.cap(session.binding(for: "expand_quoted"))
    }

    private var attachments: some View {
        HStack(spacing: 8) {
            ForEach(model.attachments, id: \.id) { attachment in
                HStack(spacing: 8) {
                    Image(systemName: attachment.inlineContentId == nil ? "doc" : "photo")
                    VStack(alignment: .leading, spacing: 1) {
                        Text(attachment.filename)
                            .font(.system(size: 12.5, design: .monospaced))
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Text(attachment.inlineContentId == nil
                            ? attachment.size : inlineAttachmentNote(size: attachment.size))
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                    Button {
                        model.detach(attachment, through: session)
                    } label: {
                        Image(systemName: "xmark")
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Remove \(attachment.filename)")
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
                .accessibilityElement(children: .contain)
            }
            Spacer()
        }
        .padding(.horizontal, Metrics.inset)
        .padding(.vertical, 10)
    }

    private var remoteKey: String? {
        KeyCapSpelling.cap(session.binding(for: "attach_remote_image"))
    }

    private func remoteRows(_ images: [RemoteImageFfi]) -> some View {
        let words = remoteImageWords()
        return VStack(alignment: .leading, spacing: 6) {
            Text(words.heading)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(.secondary)
                .accessibilityAddTraits(.isHeader)
            ForEach(images, id: \.href) { image in
                HStack(spacing: 10) {
                    Image(systemName: "photo")
                    Text(image.alt.isEmpty ? image.host : image.alt)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                    Text(remoteLine(image, words: words))
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                    Spacer(minLength: 8)
                    if model.remoteStates[image.href] != .downloading {
                        Button {
                            model.attachRemote(image.href, key: remoteKey ?? "", through: session)
                        } label: {
                            HStack(spacing: 5) {
                                Text(words.download)
                                if let remoteKey { KeyCap(remoteKey) }
                            }
                        }
                        .buttonStyle(.plain)
                    }
                    Button {
                        model.unlinkRemote(image.href)
                    } label: {
                        Image(systemName: "xmark")
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Send \(image.alt.isEmpty ? image.host : image.alt) as a link")
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
                .accessibilityElement(children: .contain)
            }
        }
        .padding(.horizontal, Metrics.inset)
        .padding(.vertical, 10)
    }

    private func remoteLine(_ image: RemoteImageFfi, words: RemoteImageWordsFfi) -> String {
        switch model.remoteStates[image.href] {
        case .downloading: return words.downloading
        case let .refused(said): return said
        case nil: return image.host
        }
    }

    private func statusRow(_ status: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange).accessibilityHidden(true)
            Text(status).fixedSize(horizontal: false, vertical: true)
            Spacer()
        }
        .font(.callout)
        .padding(.horizontal, Metrics.inset)
        .padding(.vertical, 8)
        .background(.quaternary.opacity(0.5))
        .accessibilityElement(children: .combine)
    }

    private var formatBar: some View {
        HStack(spacing: 8) {
            ForEach(ComposeFormat.marks, id: \.command) { mark in
                Button {
                    session.invoke(mark.command)
                    if mark.command == ComposeFormat.link {
                        linkAddress = ""
                        askingForLink = true
                    } else if mark.command == ComposeFormat.formatting {
                        model.wantsFormatting()
                    } else {
                        model.applyMark(mark.command)
                    }
                } label: {
                    Image(systemName: mark.symbol)
                        .foregroundStyle(
                            model.isMarkActive(mark.command)
                                ? Color(nsColor: PostioTokens.colorAccent) : Color.primary
                        )
                }
                .buttonStyle(ChromeButtonStyle())
                .help(tooltip(mark.title, mark.command))
                .accessibilityLabel(mark.title)
                .disabled(!model.marksApply)
            }
            Spacer()
        }
        .padding(.horizontal, Metrics.inset)
        .frame(height: 32)
    }

    private var footer: some View {
        HStack(spacing: 6) {
            Button(action: attach) {
                HStack(spacing: 5) {
                    Label("Attach", systemImage: "paperclip")
                    if let cap = cap("attach_file") { KeyCap(cap) }
                }
                .padding(.horizontal, 8)
                .frame(height: 28)
                .contentShape(Rectangle())
            }
            .buttonStyle(ChromeButtonStyle())
            .help(tooltip("Attach", "attach_file"))
            Menu {
                ForEach(remindPresets(), id: \.when) { preset in
                    Button(preset.label) { model.remindAt = preset.when }
                }
                if model.remindAt != nil {
                    Divider()
                    Button("Don\u{2019}t remind") { model.remindAt = nil }
                }
            } label: {
                Text(model.remindWords).font(.system(size: 13, weight: .medium))
                .padding(.horizontal, 8)
                .frame(height: 28)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .strokeBorder(.separator, lineWidth: model.remindAt == nil ? 0 : 1)
                )
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.visible)
            .fixedSize()
            .accessibilityLabel(model.remindWords)
            // Beside the menu, not in its label: a menu's label is drawn as text and drops a keycap.
            if let cap = remindCap { KeyCap(cap) }
            Spacer()
            if let recipients = model.recipientSummary {
                Text(recipients)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .accessibilityLabel("This message goes to \(recipients)")
                Text("\u{b7}").foregroundStyle(.secondary)
            }
            Picker("", selection: richSwitch) {
                Text("Rich").tag(true)
                Text("Plain").tag(false)
            }
            .pickerStyle(.segmented)
            .controlSize(.small)
            .fixedSize()
            .disabled(model.isHandedOff)
            .help("Rich sends html and a plain-text alternative; Plain sends flowed text")
            .accessibilityLabel("How this message is written")
            Text(model.summary)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
                .padding(.leading, 4)
        }
        .padding(.horizontal, Metrics.inset - 8)
        .frame(minHeight: 44)
        .background(.bar)
    }

    /// In the setter rather than an `onChange`: that runs after the body is drawn, and the rich
    /// surface seeds itself once when made, so it would show the stale document (#1293).
    private var richSwitch: Binding<Bool> {
        Binding(
            get: { model.rich },
            set: { rich in
                guard rich != model.rich else { return }
                if rich {
                    model.switchedToRich(html: session.richHtmlOf(model.plainText))
                    if focus == .body { richKeyboard += 1 }
                } else {
                    model.switchedToPlain(text: session.plainTextOf(model.bodyHtml ?? ""))
                }
            }
        )
    }

    private func attach() {
        // POSTIO-CONSENT: a file leaves this machine only because somebody
        // chose it in an open panel.
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK else { return }
        model.attach(panel.urls, through: session)
    }

    private func insertImage() {
        // POSTIO-CONSENT: a picture leaves this machine only because somebody
        // chose it in an open panel, and it leaves inside the message they are writing.
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let file = panel.url else { return }
        model.insertImage(from: file, through: session)
    }

    private func cap(_ command: String) -> String? {
        KeyCapSpelling.cap(session.binding(for: command))
    }

    private func tooltip(_ title: String, _ command: String) -> String {
        guard let chord = session.accelerator(for: command) else { return title }
        return "\(title) (\(chord))"
    }
}

/// `ComposeCommands` runs with no view in reach; it records the wish and this grants it.
private struct Requests: ViewModifier {
    let model: ComposeModel
    let session: PostioSession
    let close: () -> Void
    @Binding var schedule: [SchedulePresetFfi]
    @Binding var reminders: [SchedulePresetFfi]
    @Binding var askingForLink: Bool
    @Binding var linkAddress: String
    @Binding var confirmingDiscard: Bool
    let attach: () -> Void
    let insertImage: () -> Void

    func body(content: Content) -> some View {
        content
            .disabled(model.isFinishing)
            .onChange(of: model.sent) { _, sent in
                if sent { close() }
            }
            .onChange(of: model.wantsLink) { _, wanted in
                guard wanted else { return }
                model.wantsLink = false
                linkAddress = ""
                askingForLink = true
            }
            .onChange(of: model.wantsAttachment) { _, wanted in
                guard wanted else { return }
                model.wantsAttachment = false
                attach()
            }
            .onChange(of: model.wantsImage) { _, wanted in
                guard wanted else { return }
                model.wantsImage = false
                insertImage()
            }
            .onChange(of: model.wantsSchedule) { _, wanted in
                guard wanted else { return }
                model.wantsSchedule = false
                schedule = schedulePresets()
            }
            .onChange(of: model.wantsRemind) { _, wanted in
                guard wanted else { return }
                model.wantsRemind = false
                reminders = remindPresets()
            }
            .confirmationDialog(
                "Send this message later?",
                isPresented: Binding(get: { !schedule.isEmpty }, set: { if !$0 { schedule = [] } }),
                titleVisibility: .visible
            ) {
                ForEach(schedule, id: \.when) { preset in
                    Button(preset.label) {
                        model.send(at: preset.when, through: session)
                        schedule = []
                    }
                }
                Button("Cancel", role: .cancel) { schedule = [] }
            }
            .confirmationDialog(
                remindMeaning(at: nil),
                isPresented: Binding(get: { !reminders.isEmpty }, set: { if !$0 { reminders = [] } }),
                titleVisibility: .visible
            ) {
                ForEach(reminders, id: \.when) { preset in
                    Button(preset.label) {
                        model.remindAt = preset.when
                        reminders = []
                    }
                }
                if model.remindAt != nil {
                    Button("Don\u{2019}t remind") {
                        model.remindAt = nil
                        reminders = []
                    }
                }
                Button("Cancel", role: .cancel) { reminders = [] }
            }
            .onChange(of: model.wantsDiscard) { _, wanted in
                guard wanted else { return }
                model.wantsDiscard = false
                confirmingDiscard = true
            }
            .confirmationDialog(
                "Discard this draft?",
                isPresented: $confirmingDiscard,
                titleVisibility: .visible
            ) {
                Button("Discard", role: .destructive) {
                    Task {
                        await model.discard { id in
                            await Task.detached(priority: .userInitiated) { session.discardDraft(id) }.value
                        }
                    }
                }
                Button("Keep writing", role: .cancel) {}
            } message: {
                Text("What you have written will not be kept.")
            }
            .alert("Link to", isPresented: $askingForLink) {
                TextField("https://example.com", text: $linkAddress)
                Button("Link") { model.applyMark(ComposeFormat.link, href: linkAddress) }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("A message can link to http, https or mailto.")
            }
    }
}

public enum ComposeFormat {
    public struct Mark: Equatable, Sendable {
        public let command: String
        public let symbol: String
        public let title: String
    }

    /// Named so a literal that no longer matches the registry cannot become a button that silently
    /// does nothing.
    public static let link = "insert_link"

    public static let formatting = "formatting"

    private static let faces: [String: (symbol: String, title: String)] = [
        "bold": ("bold", "Bold"),
        "italic": ("italic", "Italic"),
        "strikethrough": ("strikethrough", "Strikethrough"),
        "bullet_list": ("list.bullet", "Bulleted list"),
        "numbered_list": ("list.number", "Numbered list"),
        "task_list": ("checklist", "Task list"),
        "quote_block": ("text.quote", "Quote"),
        "inline_code": ("chevron.left.forwardslash.chevron.right", "Inline code"),
        link: ("link", "Link"),
        formatting: ("textformat", "Formatting"),
    ]

    /// GTK's order (`TOOLBAR_MARKS`), then link and the picker that holds the rest.
    public static let marks: [Mark] = (composerToolbarMarks() + [link, formatting]).map { id in
        Mark(command: id, symbol: faces[id]?.symbol ?? "", title: faces[id]?.title ?? id)
    }
}
