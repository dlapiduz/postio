import AppKit
import PostioFFI
import PostioKit
import SwiftUI

/// The Source surface: Verification, Headers and Raw over the list or the open message. The words
/// are the engine's; the bytes of a message go to native text views that are not editable and do not
/// detect links, and to nothing that would run their markup.
public struct SourcePanel: View {
    let model: SourceModel

    public init(model: SourceModel) {
        self.model = model
    }

    public static let size = CGSize(width: 780, height: 620)

    public var body: some View {
        VStack(spacing: 0) {
            if let view = model.view {
                top(view)
                strip(view)
                Divider()
                pages(view)
                if let notice = model.notice {
                    Divider()
                    Text(notice)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                        .background(MessageSurface.chrome)
                        .accessibilityIdentifier("sourceNotice")
                }
            } else {
                state
            }
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .background(MessageSurface.content)
        .focusEffectDisabled()
    }

    @ViewBuilder
    private var state: some View {
        switch model.phase {
        case let .failed(said):
            Text(said)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        default:
            Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func cap(_ button: SourceButtonFfi) -> String? {
        KeyCapSpelling.cap(button.key)
    }

    private func top(_ view: SourceViewFfi) -> some View {
        ZStack {
            Text(view.title)
                .font(.system(size: 14, weight: .bold))
                .lineLimit(1)
                .truncationMode(.tail)
                .padding(.horizontal, 110)
                .accessibilityAddTraits(.isHeader)
            HStack {
                Spacer()
                FocusVerbButton(view.close.title, cap: cap(view.close), bold: false) {
                    model.press(view.close.command)
                }
                .background(RoundedRectangle(cornerRadius: 7).fill(.quaternary))
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 50)
        .background(MessageSurface.chrome)
    }

    private func strip(_ view: SourceViewFfi) -> some View {
        HStack(spacing: 4) {
            ForEach(view.tabs, id: \.button.command) { tab in
                FocusVerbButton(tab.button.title, cap: cap(tab.button), bold: model.tab == tab.tab) {
                    model.press(tab.button.command)
                }
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(model.tab == tab.tab ? AnyShapeStyle(.quaternary) : AnyShapeStyle(Color.clear))
                )
                .accessibilityAddTraits(model.tab == tab.tab ? .isSelected : [])
            }
            Spacer()
            ForEach([view.importKey, view.copy, view.save], id: \.command) { action in
                FocusVerbButton(action.title, cap: cap(action), bold: false) {
                    model.press(action.command)
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
    }

    private func pages(_ view: SourceViewFfi) -> some View {
        ZStack {
            page(.verification) { verification(view) }
            page(.headers) {
                SourceTextView(
                    model: model, tab: .headers, content: SourceText.headers(view.headers),
                    label: view.tabs[1].button.title, folds: [])
            }
            page(.raw) { raw(view) }
        }
    }

    /// Every page stays alive and the others hide, so a tab keeps its scroll while another is shown.
    private func page<Content: View>(_ tab: SourceTabFfi, @ViewBuilder _ content: () -> Content)
        -> some View
    {
        content()
            .opacity(model.tab == tab ? 1 : 0)
            .allowsHitTesting(model.tab == tab)
            .accessibilityHidden(model.tab != tab)
    }

    @ViewBuilder
    private func raw(_ view: SourceViewFfi) -> some View {
        if let state = view.raw.stateLine {
            Text(state)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let layout = model.rawLayout {
            SourceTextView(
                model: model, tab: .raw, content: SourceText.raw(layout),
                label: view.tabs[2].button.title, folds: layout.folds.map(\.range))
        }
    }

    private func verification(_ view: SourceViewFfi) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                ForEach(Array(view.verification.enumerated()), id: \.offset) { _, section in
                    sectionView(section, keys: view)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(20)
        }
    }

    private func sectionView(_ section: SourceSectionFfi, keys: SourceViewFfi) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(verbatim: section.title)
                .font(.system(size: 13.5, weight: .bold))
                .accessibilityAddTraits(.isHeader)
            if let intro = section.intro { prose(intro, quiet: false) }
            if let mono = section.mono { code(mono, quiet: false) }
            ForEach(Array(section.lines.enumerated()), id: \.offset) { _, line in
                VStack(alignment: .leading, spacing: 2) {
                    prose(line.text, quiet: section.quiet)
                    if let mono = line.mono { code(mono, quiet: true) }
                    if let action = line.action {
                        Button {
                            model.press(action.command)
                        } label: {
                            HStack(spacing: 6) {
                                Text(verbatim: action.title)
                                if let cap = cap(action) { KeyCap(cap) }
                            }
                        }
                        .padding(.top, 4)
                    }
                }
            }
        }
    }

    private func prose(_ text: String, quiet: Bool) -> some View {
        Text(verbatim: text)
            .font(.system(size: 13))
            .foregroundStyle(quiet ? .secondary : .primary)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func code(_ text: String, quiet: Bool) -> some View {
        Text(verbatim: text)
            .font(.system(size: 12, design: .monospaced))
            .foregroundStyle(quiet ? .secondary : .primary)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// What the Headers and Raw tabs show, as attributed text with no link in it.
public enum SourceText {
    static var mono: NSFont { .monospacedSystemFont(ofSize: 12, weight: .regular) }
    static var name: NSFont { .monospacedSystemFont(ofSize: 12, weight: .bold) }
    static var body: NSFont { .systemFont(ofSize: 12.5) }
    static var small: NSFont { .systemFont(ofSize: 11.5) }

    public static func raw(_ layout: RawLayout) -> NSAttributedString {
        let text = NSMutableAttributedString(
            string: layout.text,
            attributes: [.font: mono, .foregroundColor: NSColor.labelColor])
        for fold in layout.folds {
            text.addAttributes(
                [.font: name, .foregroundColor: NSColor.controlAccentColor], range: fold.range)
        }
        return text
    }

    public static func headers(_ view: SourceHeadersFfi) -> NSAttributedString {
        let widest = view.rows.map { "\($0.name):" }.max { $0.count < $1.count } ?? ""
        let measure = { (sample: String) in
            (sample as NSString).size(withAttributes: [.font: name]).width
        }
        let column = ceil(min(measure(widest), measure(String(repeating: "M", count: 30)))) + 14

        let hanging = NSMutableParagraphStyle()
        hanging.tabStops = [NSTextTab(textAlignment: .left, location: column)]
        hanging.defaultTabInterval = column
        hanging.headIndent = column
        let under = NSMutableParagraphStyle()
        under.headIndent = column
        under.firstLineHeadIndent = column
        let hop = NSMutableParagraphStyle()
        hop.firstLineHeadIndent = 14
        hop.headIndent = 14

        let out = NSMutableAttributedString()
        func add(_ text: String, _ attributes: [NSAttributedString.Key: Any]) {
            out.append(NSAttributedString(string: text, attributes: attributes))
        }
        let quiet: [NSAttributedString.Key: Any] = [
            .font: small, .foregroundColor: NSColor.secondaryLabelColor,
        ]
        if let note = view.note { add("\(note)\n\n", quiet) }
        if !view.hops.isEmpty {
            add("\(view.hopsTitle)\n", [.font: name, .foregroundColor: NSColor.labelColor])
            for line in view.hops {
                add("\(line)\n", [
                    .font: body, .foregroundColor: NSColor.labelColor, .paragraphStyle: hop,
                ])
            }
            add("\n", quiet)
        }
        for row in view.rows {
            if let boundary = row.boundary { add("\(boundary)\n", quiet) }
            add("\(row.name):", [
                .font: name, .foregroundColor: NSColor.labelColor, .paragraphStyle: hanging,
            ])
            add("\t\(row.value)\n", [
                .font: body, .foregroundColor: NSColor.labelColor, .paragraphStyle: hanging,
            ])
            if let written = row.asWritten {
                var attributes = quiet
                attributes[.paragraphStyle] = under
                add("\(written)\n", attributes)
            }
        }
        return out
    }
}

/// A read-only text view: selectable and searchable, never editable, with no link or data
/// detection, so a message's bytes stay text.
final class SourceNSTextView: NSTextView {
    var folds: [NSRange] = []
    var onFold: ((Int) -> Void)?

    override func mouseDown(with event: NSEvent) {
        let at = characterIndexForInsertion(at: convert(event.locationInWindow, from: nil))
        if event.clickCount == 1, folds.contains(where: { NSLocationInRange(at, $0) }) {
            onFold?(at)
            return
        }
        super.mouseDown(with: event)
    }
}

struct SourceTextView: NSViewRepresentable {
    let model: SourceModel
    let tab: SourceTabFfi
    let content: NSAttributedString
    let label: String
    let folds: [NSRange]

    func makeCoordinator() -> Coordinator { Coordinator(model: model) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        let text = SourceNSTextView(frame: .zero)
        text.minSize = .zero
        text.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        text.isVerticallyResizable = true
        text.isHorizontallyResizable = false
        text.autoresizingMask = [.width]
        text.textContainer?.widthTracksTextView = true
        text.isEditable = false
        text.isSelectable = true
        text.isRichText = false
        text.importsGraphics = false
        text.isAutomaticLinkDetectionEnabled = false
        text.isAutomaticDataDetectionEnabled = false
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.isAutomaticTextReplacementEnabled = false
        text.isAutomaticSpellingCorrectionEnabled = false
        text.allowsUndo = false
        text.usesFindBar = true
        text.isIncrementalSearchingEnabled = true
        text.drawsBackground = false
        text.textContainerInset = NSSize(width: 14, height: 14)
        text.delegate = context.coordinator
        text.setAccessibilityLabel(label)
        text.onFold = { [model] offset in model.unfold(clickedAt: offset) }
        scroll.documentView = text
        context.coordinator.text = text
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let text = context.coordinator.text else { return }
        text.folds = folds
        if context.coordinator.shown?.isEqual(to: content) != true {
            let kept = text.selectedRange()
            text.textStorage?.setAttributedString(content)
            context.coordinator.shown = content
            if kept.location + kept.length <= content.length { text.setSelectedRange(kept) }
        }
        let active = model.tab == tab
        if active, context.coordinator.token != model.tabToken || !context.coordinator.wasActive {
            context.coordinator.token = model.tabToken
            Task { @MainActor in _ = text.window?.makeFirstResponder(text) }
        }
        context.coordinator.wasActive = active
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        let model: SourceModel
        weak var text: SourceNSTextView?
        var shown: NSAttributedString?
        var token = -1
        var wasActive = false

        init(model: SourceModel) {
            self.model = model
        }

        func textViewDidChangeSelection(_ notification: Notification) {
            guard let text, model.tab != .verification else { return }
            let range = text.selectedRange()
            let selection = range.length > 0 ? (text.string as NSString).substring(with: range) : nil
            // Not inside a view update: a programmatic selection arrives here synchronously.
            Task { @MainActor [model] in model.caretMoved(to: range.location, selected: selection) }
        }
    }
}
