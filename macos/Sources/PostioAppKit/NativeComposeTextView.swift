import AppKit
import PostioFFI
import PostioKit
import SwiftUI

/// The composer's editing surface: an `NSTextView` over the engine's document (spec 015). Every
/// input goes to `ComposeSurfaceModel`; the text changes only by the patches it writes back.
public struct NativeComposeEditor: NSViewRepresentable {
    private let session: PostioSession
    private let model: ComposeModel
    private let keyboard: Int
    private let backtab: () -> Void

    public init(
        session: PostioSession, model: ComposeModel, keyboard: Int = 0,
        backtab: @escaping () -> Void = {}
    ) {
        self.session = session
        self.model = model
        self.keyboard = keyboard
        self.backtab = backtab
    }

    public func makeCoordinator() -> Coordinator {
        Coordinator(session: session, model: model)
    }

    public func makeNSView(context: Context) -> NSScrollView {
        let coordinator = context.coordinator
        let text = NativeComposeTextView(frame: .zero)
        text.surface = coordinator.surface
        text.onBacktab = backtab
        text.onPasteHTML = { [weak coordinator] html in coordinator?.paste(html) }
        text.onPasteImage = { [weak coordinator] png in coordinator?.pasteImage(png) }
        text.image = { [weak coordinator] contentId in coordinator?.image(contentId) }
        coordinator.textView = text
        coordinator.surface.storage = text

        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        scroll.documentView = text
        text.minSize = .zero
        text.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        text.isVerticallyResizable = true
        text.isHorizontallyResizable = false
        text.autoresizingMask = [.width]
        text.textContainer?.widthTracksTextView = true
        coordinator.seed(into: text)
        return scroll
    }

    public func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let text = scroll.documentView as? NativeComposeTextView else { return }
        let coordinator = context.coordinator
        coordinator.model = model
        coordinator.surface.model = model
        text.onBacktab = backtab
        text.isEditable = model.bodyEditable
        coordinator.reseedIfNeeded(text)
        coordinator.applyPendingMark()
        coordinator.insertPendingImage()
        coordinator.applyPendingPasteMarkdown()
        coordinator.applyPendingSuggestion()
        coordinator.applyPendingCodeLanguage(in: text)
        coordinator.applyPendingFormatting(in: text)
        coordinator.applyPendingTable(in: text)
        coordinator.takeKeyboard(keyboard, in: text)
    }

    @MainActor
    public final class Coordinator {
        private let session: PostioSession
        var model: ComposeModel
        let surface: ComposeSurfaceModel
        weak var textView: NativeComposeTextView?
        private var seeded: Int64?
        private var seededRevision = 0
        private var appliedMark = 0
        private var insertedImage = 0
        private var pastedMarkdown = 0
        private var insertedSuggestion: Int
        private var keyboardGranted = 0
        private lazy var imageLoader: InlineImageLoader = InlineImageLoader(
            resolve: { [session] draftId, contentId in
                session.resolveDraftCid(draft: draftId, contentId: contentId)?.bytes
            },
            onLoaded: { [weak self] contentId, image in
                self?.textView?.updateInlineImage(image, for: contentId)
            })
        private var openedCodeLanguage = 0
        private lazy var codeLanguagePicker: CodeLanguagePickerModel = {
            let picker = CodeLanguagePickerModel(engine: surface)
            picker.closed = { [weak self] in self?.codeLanguagePopover?.close() }
            return picker
        }()
        private var codeLanguagePopover: CodeLanguagePopover?
        private var openedFormatting = 0
        private var openedTable = 0
        private var tablePickerPopover: TablePickerPopover?
        private lazy var tablePicker: FormatPickerModel = {
            FormatPickerModel(engine: TablePickerEngine(surface: surface)) { [weak self] command in
                KeyCapSpelling.cap(self?.session.binding(for: command))
            }
        }()
        private lazy var formatPicker: FormatPickerModel = {
            let picker = FormatPickerModel(engine: surface) { [weak self] command in
                KeyCapSpelling.cap(self?.session.binding(for: command))
            }
            picker.closed = { [weak self] in self?.formatPickerPopover?.close() }
            return picker
        }()
        private var formatPickerPopover: FormatPickerPopover?

        init(session: PostioSession, model: ComposeModel) {
            self.session = session
            self.model = model
            // A surface made after the switch from Plain must not replay an insert already taken.
            insertedSuggestion = model.insertRequest?.serial ?? 0
            surface = ComposeSurfaceModel(model: model)
        }

        func seed(into text: NativeComposeTextView) {
            seeded = model.id
            seededRevision = model.bodyRevision
            imageLoader.reset(for: model.draft.id)
            surface.load(model.bodyHtml ?? "")
            text.scrollRangeToVisible(text.selectedRange())
        }

        func reseedIfNeeded(_ text: NativeComposeTextView) {
            guard seeded != model.id || seededRevision != model.bodyRevision else { return }
            seed(into: text)
        }

        /// On the next turn of the run loop: a view made in this update has no window yet.
        func takeKeyboard(_ request: Int, in text: NSTextView) {
            guard request != keyboardGranted else { return }
            keyboardGranted = request
            DispatchQueue.main.async { [weak text] in
                guard let text, let window = text.window else { return }
                window.makeFirstResponder(text)
            }
        }

        /// A command with no edit is not an error: `insert_link` takes the sheet's path.
        func applyPendingMark() {
            guard let request = model.markRequest, request.serial != appliedMark else { return }
            appliedMark = request.serial
            if let href = request.href {
                if !surface.link(href) { model.refuseLink(href) }
            } else {
                _ = surface.command(request.command)
            }
        }

        func insertPendingImage() {
            guard let request = model.imageRequest, request.serial != insertedImage else { return }
            insertedImage = request.serial
            surface.insertImage(contentId: request.contentId, alt: request.alt)
        }

        func applyPendingPasteMarkdown() {
            guard let request = model.pasteMarkdownRequest, request.serial != pastedMarkdown
            else { return }
            pastedMarkdown = request.serial
            surface.pasteMarkdown(request.text)
        }

        func applyPendingSuggestion() {
            guard let request = model.insertRequest, request.serial != insertedSuggestion
            else { return }
            insertedSuggestion = request.serial
            surface.insertSuggestion(request.paragraphs, replacing: request.replacing)
        }

        func applyPendingCodeLanguage(in text: NativeComposeTextView) {
            guard model.codeLanguageRequest != openedCodeLanguage else { return }
            openedCodeLanguage = model.codeLanguageRequest
            guard codeLanguagePicker.open() else {
                model.refuseCodeLanguage(codeLanguagePicker.refusal ?? "")
                return
            }
            let popover = codeLanguagePopover ?? {
                let made = CodeLanguagePopover(model: codeLanguagePicker)
                codeLanguagePopover = made
                return made
            }()
            popover.show(relativeTo: caretRect(in: text), of: text)
        }

        func applyPendingTable(in text: NativeComposeTextView) {
            guard model.tableRequest != openedTable else { return }
            openedTable = model.tableRequest
            guard surface.tablePicker() != nil else {
                _ = surface.command("table")
                return
            }
            tablePicker.open()
            let popover = tablePickerPopover ?? {
                let made = TablePickerPopover(
                    model: tablePicker,
                    resolve: { [weak self] event in self?.tableRow(for: event) },
                    runCommand: { [weak self] command in _ = self?.surface.command(command) })
                tablePickerPopover = made
                return made
            }()
            popover.show(relativeTo: caretRect(in: text), of: text)
        }

        private func tableRow(for event: NSEvent) -> String? {
            guard let reduced = KeyEvent.reduce(event),
                  case .command(let id) = session.key(reduced, in: .tablePicker, typing: false),
                  ComposeCommands.tableRows.contains(id)
            else { return nil }
            return id
        }

        func applyPendingFormatting(in text: NativeComposeTextView) {
            guard model.formattingRequest != openedFormatting else { return }
            openedFormatting = model.formattingRequest
            formatPicker.open()
            let popover = formatPickerPopover ?? {
                let made = FormatPickerPopover(model: formatPicker) { [weak self] command in
                    self?.surface.command(command)
                }
                formatPickerPopover = made
                return made
            }()
            popover.show(relativeTo: caretRect(in: text), of: text)
        }

        private func caretRect(in text: NSTextView) -> NSRect {
            let range = text.selectedRange()
            let screen = text.firstRect(forCharacterRange: range, actualRange: nil)
            guard let window = text.window else { return .zero }
            return text.convert(window.convertFromScreen(screen), from: nil)
        }

        /// Narrowed once, in front of the person, with the sentence `postio_body` writes.
        func paste(_ html: String) {
            let pasted = session.narrowPaste(html)
            model.tookPaste(pasted)
            surface.paste(html: pasted.html)
        }

        func pasteImage(_ png: Data) {
            let id = model.id
            model.insertImage(png, mimeType: "image/png", through: session) { [weak self] inserted in
                guard let self, self.model.id == id, let decoded = NSImage(data: png) else { return }
                self.imageLoader.seed(decoded, for: inserted.contentId, draft: inserted.draft.id)
            }
        }

        /// From the draft's own parts only (#1571). Returns a cached image synchronously and
        /// fetches uncached parts off `@MainActor` so AppKit layout never blocks on SQLite/blobs.
        func image(_ contentId: String) -> NSImage? {
            imageLoader.image(contentId, draft: model.draft.id)
        }
    }
}

/// AppKit's text input, answered by the document. Marked text is AppKit's to draw: it sits in the
/// storage while the composition is open, and comes out before its commit is applied.
public final class NativeComposeTextView: NSTextView, ComposeStorage {
    var surface: ComposeSurfaceModel?

    // Custom input can bypass AppKit's editable check before SwiftUI delivers the next update.
    private var acceptsEdits: Bool { isEditable && surface?.model.bodyEditable != false }
    var onBacktab: (() -> Void)?
    var onPasteHTML: ((String) -> Void)?
    var onPasteImage: ((Data) -> Void)?
    var image: ((String) -> NSImage?)?
    var pasteboard = NSPasteboard.general
    private var quoteFolded = true

    override init(frame: NSRect, textContainer: NSTextContainer?) {
        super.init(frame: frame, textContainer: textContainer)
        configure()
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        configure()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a nib") }

    private func configure() {
        isRichText = true
        importsGraphics = false
        allowsImageEditing = false
        allowsUndo = false
        usesFontPanel = false
        usesFindBar = true
        smartInsertDeleteEnabled = false
        isAutomaticLinkDetectionEnabled = false
        isAutomaticDataDetectionEnabled = false
        isContinuousSpellCheckingEnabled = true
        drawsBackground = false
        textContainerInset = NSSize(width: ComposeTextStyle.inset.width, height: ComposeTextStyle.inset.height)
        typingAttributes = ComposeTextStyle.base
        setAccessibilityLabel("Message body")
    }

    // MARK: ComposeStorage

    public func write(_ text: String, over range: NSRange) {
        textStorage?.replaceCharacters(
            in: range, with: NSAttributedString(string: text, attributes: ComposeTextStyle.base))
    }

    public func place(_ range: NSRange) {
        setSelectedRange(range)
        scrollRangeToVisible(range)
    }

    public func restyle(_ range: NSRange, runs: [EditorRunFfi], lines: [EditorLineFfi]) {
        guard let storage = textStorage else { return }
        let whole = NSRange(location: 0, length: storage.length)
        storage.beginEditing()
        storage.setAttributes(ComposeTextStyle.base, range: NSIntersectionRange(range, whole))
        for line in lines {
            ComposeTextStyle.draw(line, in: storage)
        }
        for run in runs {
            ComposeTextStyle.draw(run, in: storage, image: image)
        }
        ComposeTextStyle.tables(lines, in: storage)
        storage.endEditing()
        typingAttributes = ComposeTextStyle.base
    }

    /// A table's rules sit under its words, measured from the grid `restyle` left on its range.
    public override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        guard let storage = textStorage, let layout = layoutManager, let container = textContainer
        else { return }
        let whole = NSRange(location: 0, length: storage.length)
        storage.enumerateAttribute(ComposeTextStyle.tableGrid, in: whole) { value, range, _ in
            guard let grid = value as? TableGrid else { return }
            let glyphs = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            let bounds = layout.boundingRect(forGlyphRange: glyphs, in: container)
            let origin = textContainerOrigin
            let left = origin.x + container.lineFragmentPadding
            var rows: [CGFloat] = []
            (storage.string as NSString).enumerateSubstrings(
                in: range, options: [.byParagraphs, .substringNotRequired]
            ) { _, paragraph, _, _ in
                let glyph = layout.glyphIndexForCharacter(at: paragraph.location)
                rows.append(origin.y + layout.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY)
            }
            let bottom = origin.y + bounds.maxY + ComposeTextStyle.rowPad
            let right = left + grid.columns.reduce(0, +)
            guard let top = rows.first, NSRect(x: left, y: top, width: right - left, height: bottom - top)
                .intersects(rect)
            else { return }
            ComposeTextStyle.ground.setFill()
            NSRect(x: left, y: top, width: right - left, height: (rows.dropFirst().first ?? bottom) - top).fill()
            NSColor.separatorColor.setFill()
            for y in rows + [bottom] {
                NSRect(x: left, y: min(y, bottom - 1), width: right - left, height: 1).fill()
            }
            var x = left
            for width in [0] + grid.columns {
                x += width
                NSRect(x: min(x, right - 1), y: top, width: 1, height: bottom - top).fill()
            }
        }
    }

    /// Replaces the attachment image for `contentId` once an async `resolveDraftCid` finishes,
    /// without disturbing text or selection.
    public func updateInlineImage(_ image: NSImage, for contentId: String) {
        guard let storage = textStorage, storage.length > 0 else { return }
        let whole = NSRange(location: 0, length: storage.length)
        var ranges: [(NSRange, String)] = []
        storage.enumerateAttribute(ComposeTextStyle.inlineImageContentId, in: whole) { value, range, _ in
            guard let cid = value as? String, cid == contentId else { return }
            let alt = storage.attribute(.toolTip, at: range.location, effectiveRange: nil) as? String ?? ""
            ranges.append((range, alt))
        }
        guard !ranges.isEmpty else { return }
        let applyUpdate = {
            storage.beginEditing()
            for (range, alt) in ranges {
                var attributes = ComposeTextStyle.attachment(image, alt: alt)
                attributes[ComposeTextStyle.inlineImageContentId] = contentId
                storage.addAttributes(attributes, range: range)
            }
            storage.endEditing()
        }
        if let surface {
            surface.writingNatively(applyUpdate)
        } else {
            applyUpdate()
        }
    }

    // MARK: Input

    public override func insertText(_ string: Any, replacementRange: NSRange) {
        guard let surface, !surface.writing else {
            return super.insertText(string, replacementRange: replacementRange)
        }
        guard acceptsEdits else { return }
        let text = Self.plain(string)
        if hasMarkedText() {
            takeMarkedTextOut()
            surface.commitMarked(text)
            return
        }
        if replacementRange.location != NSNotFound, replacementRange != selectedRange() {
            surface.replace(replacementRange, with: text)
        } else {
            surface.typed(text)
        }
    }

    public override func setMarkedText(
        _ string: Any, selectedRange: NSRange, replacementRange: NSRange
    ) {
        guard let surface else {
            return super.setMarkedText(
                string, selectedRange: selectedRange, replacementRange: replacementRange)
        }
        guard acceptsEdits else { return }
        if !surface.composing, self.selectedRange().length > 0 {
            surface.replace(self.selectedRange(), with: "")
        }
        surface.writingNatively {
            super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
        }
        let text = Self.plain(string)
        if text.isEmpty {
            surface.unmarked()
        } else {
            surface.marked(text)
        }
    }

    /// AppKit keeps the marked text as typed when focus leaves mid-composition: that is a commit.
    public override func unmarkText() {
        guard let surface, hasMarkedText() else { return super.unmarkText() }
        let text = (string as NSString).substring(with: markedRange())
        takeMarkedTextOut()
        surface.commitMarked(text)
    }

    /// Emptied rather than unmarked: `unmarkText` keeps the text and inserts it through
    /// `insertText`, which would type it into the document a second time.
    private func takeMarkedTextOut() {
        surface?.writingNatively {
            super.setMarkedText(
                "", selectedRange: NSRange(location: 0, length: 0),
                replacementRange: NSRange(location: NSNotFound, length: 0))
        }
    }

    public override func doCommand(by selector: Selector) {
        guard let surface else { return super.doCommand(by: selector) }
        let name = NSStringFromSelector(selector)
        if acceptsEdits, surface.perform(name) { return }
        switch name {
        case "insertTab:":
            window?.selectNextKeyView(self)
        case "insertBacktab:":
            if let onBacktab { onBacktab() } else { window?.selectPreviousKeyView(self) }
        default:
            super.doCommand(by: selector)
        }
    }

    /// Whatever else would write the text -- a spelling correction, a drop, dictation, Writing
    /// Tools -- is asked of the document instead. A change of attributes alone is refused.
    public override func shouldChangeText(in range: NSRange, replacementString: String?) -> Bool {
        guard let surface, !surface.writing else {
            return super.shouldChangeText(in: range, replacementString: replacementString)
        }
        if acceptsEdits, let replacementString {
            surface.replace(range, with: replacementString)
        }
        return false
    }

    public override func setSelectedRanges(
        _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        guard !stillSelecting, let surface, !surface.writing else { return }
        surface.selectionChanged(selectedRange())
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let at = characterIndexForInsertion(at: point)
        if at < (textStorage?.length ?? 0),
           textStorage?.attribute(ComposeTextStyle.quote, at: at, effectiveRange: nil) != nil
        {
            quoteFolded.toggle()
            surface?.setQuoteFolded(quoteFolded)
            return
        }
        super.mouseDown(with: event)
    }

    // MARK: Undo and the pasteboard

    @objc func undo(_ sender: Any?) { if acceptsEdits { surface?.undo() } }

    @objc func redo(_ sender: Any?) { if acceptsEdits { surface?.redo() } }

    public override func validateUserInterfaceItem(_ item: any NSValidatedUserInterfaceItem) -> Bool {
        switch item.action {
        case #selector(undo(_:)): return acceptsEdits && surface?.canUndo == true
        case #selector(redo(_:)): return acceptsEdits && surface?.canRedo == true
        default: return super.validateUserInterfaceItem(item)
        }
    }

    public override func copy(_ sender: Any?) {
        guard let copied = surface?.copy() else { return }
        put(copied)
    }

    public override func cut(_ sender: Any?) {
        guard acceptsEdits, let copied = surface?.cut() else { return }
        put(copied)
    }

    private func put(_ copied: EditorCopyFfi) {
        let board = pasteboard
        board.clearContents()
        board.setString(copied.html, forType: .html)
        board.setString(copied.text, forType: .string)
    }

    /// A picture is checked last: a word processor's copy carries a rendered image of the
    /// selection beside its text.
    public override func paste(_ sender: Any?) {
        guard acceptsEdits else { return }
        let board = pasteboard
        if let html = board.string(forType: .html) {
            onPasteHTML?(html)
        } else if let text = board.string(forType: .string) {
            surface?.paste(text: text)
        } else if let png = Self.png(on: board) {
            onPasteImage?(png)
        }
    }

    public override func pasteAsPlainText(_ sender: Any?) {
        guard acceptsEdits, let text = pasteboard.string(forType: .string) else { return }
        surface?.paste(text: text)
    }

    public override func pasteAsRichText(_ sender: Any?) { paste(sender) }

    /// Whatever form it was put there in: screenshots and Preview put TIFF, browsers put PNG.
    static func png(on board: NSPasteboard) -> Data? {
        if let png = board.data(forType: .png) { return png }
        guard let tiff = board.data(forType: .tiff), let bitmap = NSBitmapImageRep(data: tiff)
        else { return nil }
        return bitmap.representation(using: .png, properties: [:])
    }

    private static func plain(_ string: Any) -> String {
        (string as? NSAttributedString)?.string ?? (string as? String) ?? ""
    }
}

/// The composer's measures: 15 pt on a 21 pt line, as the plain body draws (`ComposeView.Metrics`),
/// and the reader's heading scale.
@MainActor
enum ComposeTextStyle {
    static let inset = (width: 20.0, height: 14.0)
    static let size: CGFloat = 15
    static let leading: CGFloat = 21
    static let indent: CGFloat = 24
    static let blockGap: CGFloat = 12
    static let headingScale: [CGFloat] = [1.6, 1.35, 1.2, 1.1, 1.0, 0.9]
    static let quote = NSAttributedString.Key("PostioReplyQuote")
    static let inlineImageContentId = NSAttributedString.Key("PostioInlineImageCid")
    static let ground = NSColor.secondaryLabelColor.withAlphaComponent(0.12)

    static var base: [NSAttributedString.Key: Any] {
        [.font: NSFont.systemFont(ofSize: size), .foregroundColor: NSColor.labelColor,
         .paragraphStyle: paragraph(nil)]
    }

    static func paragraph(_ line: EditorLineFfi?) -> NSParagraphStyle {
        let style = NSMutableParagraphStyle()
        let scale = line.map { $0.heading > 0 ? headingScale[Int($0.heading) - 1] : 1 } ?? 1
        style.minimumLineHeight = leading * scale
        style.maximumLineHeight = leading * scale
        guard let line else { return style }
        if line.listDepth > 0 {
            style.firstLineHeadIndent = indent * CGFloat(line.listDepth - 1)
            style.headIndent = indent * CGFloat(line.listDepth)
        } else if line.quoteDepth > 0 {
            style.firstLineHeadIndent = indent * CGFloat(line.quoteDepth)
            style.headIndent = indent * CGFloat(line.quoteDepth)
        }
        if line.heading > 0 { style.paragraphSpacingBefore = 8 }
        if line.endsBlock { style.paragraphSpacing = blockGap }
        return style
    }

    static let tableGrid = NSAttributedString.Key("PostioTableGrid")
    static let cellPad: CGFloat = 10
    static let rowPad: CGFloat = 4
    static let narrowestColumn: CGFloat = 48

    /// A table's columns are as wide as their widest words, so its tab stops are measured per
    /// table, header in bold, and the widths ride on its range for `drawBackground`.
    static func tables(_ lines: [EditorLineFfi], in storage: NSTextStorage) {
        let cells = lines.filter { $0.cell != nil }
        for table in Set(cells.compactMap { $0.cell?.tableUtf16 }) {
            let rows = cells.filter { $0.cell?.tableUtf16 == table }
            var columns: [CGFloat] = []
            var alignments: [CellAlignmentFfi] = []
            for line in rows {
                guard let cell = line.cell else { continue }
                let words = cellWords(line, in: storage)
                if cell.row == 0, words.length > 0 {
                    storage.addAttribute(
                        .font, value: NSFont.systemFont(ofSize: size, weight: .semibold), range: words)
                }
                let width = words.length > 0 ? ceil(storage.attributedSubstring(from: words).size().width) : 0
                let column = Int(cell.column)
                while columns.count <= column {
                    columns.append(narrowestColumn)
                    alignments.append(.none)
                }
                columns[column] = max(columns[column], width + 2 * cellPad)
                alignments[column] = cell.alignment
            }
            var stops: [NSTextTab] = []
            var left: CGFloat = 0
            for (width, alignment) in zip(columns, alignments) {
                switch alignment {
                case .right: stops.append(NSTextTab(textAlignment: .right, location: left + width - cellPad))
                case .center: stops.append(NSTextTab(textAlignment: .center, location: left + width / 2))
                case .left, .none: stops.append(NSTextTab(textAlignment: .left, location: left + cellPad))
                }
                left += width
            }
            let grid = TableGrid(columns: columns)
            for line in rows {
                let start = Int(line.startUtf16)
                let end = min(Int(line.endUtf16) + 1, storage.length)
                guard start < end else { continue }
                let style = paragraph(line).mutableCopy() as! NSMutableParagraphStyle
                style.tabStops = stops
                style.defaultTabInterval = 0
                style.lineBreakMode = .byClipping
                style.paragraphSpacingBefore = rowPad
                style.paragraphSpacing = line.endsBlock ? blockGap : rowPad
                let paragraph = NSRange(location: start, length: end - start)
                storage.addAttributes([.paragraphStyle: style, tableGrid: grid], range: paragraph)
            }
        }
    }

    private static func cellWords(_ line: EditorLineFfi, in storage: NSTextStorage) -> NSRange {
        var start = Int(line.startUtf16)
        let end = min(Int(line.endUtf16), storage.length)
        let text = storage.string as NSString
        while start < end, text.character(at: start) == 0x09 { start += 1 }
        return NSRange(location: start, length: max(end - start, 0))
    }

    static func draw(_ line: EditorLineFfi, in storage: NSTextStorage) {
        let start = Int(line.startUtf16)
        let end = min(Int(line.endUtf16) + 1, storage.length)
        guard start < end else { return }
        let paragraph = NSRange(location: start, length: end - start)
        storage.addAttribute(.paragraphStyle, value: Self.paragraph(line), range: paragraph)
        let words = NSRange(location: start, length: min(Int(line.endUtf16), storage.length) - start)
        if line.heading > 0 {
            let font = NSFont.systemFont(
                ofSize: size * headingScale[Int(line.heading) - 1], weight: .semibold)
            storage.addAttribute(.font, value: font, range: words)
        }
        if line.code {
            storage.addAttributes(
                [.font: NSFont.monospacedSystemFont(ofSize: size - 1, weight: .regular),
                 .backgroundColor: ground],
                range: words)
        }
    }

    static func draw(
        _ run: EditorRunFfi, in storage: NSTextStorage, image: ((String) -> NSImage?)?
    ) {
        let start = Int(run.startUtf16)
        let end = min(Int(run.endUtf16), storage.length)
        guard start < end else { return }
        let range = NSRange(location: start, length: end - start)
        switch run.kind {
        case .text(let strong, let emphasis, let strikethrough, let code, let link):
            var traits: NSFontTraitMask = []
            if strong { traits.insert(.boldFontMask) }
            if emphasis { traits.insert(.italicFontMask) }
            if code {
                storage.addAttributes(
                    [.font: NSFont.monospacedSystemFont(ofSize: size - 1, weight: .regular),
                     .backgroundColor: ground],
                    range: range)
            }
            if !traits.isEmpty {
                storage.enumerateAttribute(.font, in: range) { value, part, _ in
                    guard let font = value as? NSFont else { return }
                    storage.addAttribute(
                        .font, value: NSFontManager.shared.convert(font, toHaveTrait: traits),
                        range: part)
                }
            }
            if strikethrough {
                storage.addAttributes(
                    [.strikethroughStyle: NSUnderlineStyle.single.rawValue,
                     .foregroundColor: NSColor.secondaryLabelColor],
                    range: range)
            }
            if let link {
                storage.addAttributes(
                    [.underlineStyle: NSUnderlineStyle.single.rawValue,
                     .foregroundColor: NSColor.linkColor, .toolTip: link],
                    range: range)
            }
        case .prefix:
            storage.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: range)
        case .taskBox(let done):
            let box = NSRange(location: start, length: 1)
            storage.addAttributes(
                attachment(NSImage(
                    systemSymbolName: done ? "checkmark.square" : "square",
                    accessibilityDescription: done ? "Done" : "To do"), alt: ""),
                range: box)
        case .image(let contentId, let alt):
            var attributes = attachment(image?(contentId), alt: alt)
            attributes[inlineImageContentId] = contentId
            storage.addAttributes(attributes, range: range)
        case .remoteImage(let href, let alt):
            var attributes = attachment(
                NSImage(systemSymbolName: "photo", accessibilityDescription: alt), alt: alt)
            attributes[.toolTip] = href
            storage.addAttributes(attributes, range: range)
        case .quoted(let foldedFrom):
            storage.addAttributes(
                [.foregroundColor: NSColor.secondaryLabelColor, .backgroundColor: ground,
                 quote: true],
                range: range)
            if let foldedFrom, Int(foldedFrom) + 1 < end {
                let hidden = NSRange(location: Int(foldedFrom) + 1, length: end - Int(foldedFrom) - 1)
                storage.addAttributes(
                    [.font: NSFont.systemFont(ofSize: 0.01), .foregroundColor: NSColor.clear,
                     .paragraphStyle: folded],
                    range: hidden)
            }
        case .rule:
            storage.addAttributes(attachment(rule, alt: ""), range: range)
        case .lineBreak, .separator, .table:
            break
        }
    }

    static func attachment(_ image: NSImage?, alt: String) -> [NSAttributedString.Key: Any] {
        let attachment = NSTextAttachment()
        attachment.image = image
        if let image {
            let width = min(image.size.width, 480)
            let height = image.size.width > 0 ? image.size.height * width / image.size.width : 0
            attachment.bounds = CGRect(x: 0, y: 0, width: width, height: height)
        }
        return [.attachment: attachment, .toolTip: alt]
    }

    private static let folded: NSParagraphStyle = {
        let style = NSMutableParagraphStyle()
        style.minimumLineHeight = 0.01
        style.maximumLineHeight = 0.01
        return style
    }()

    private static let rule: NSImage = NSImage(size: NSSize(width: 480, height: 13), flipped: false) {
        rect in
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: rect.midY, width: rect.width, height: 1).fill()
        return true
    }
}

/// Resolves draft inline images off `@MainActor`, caching decoded images per draft so synchronous
/// AppKit restyling never blocks on SQLite or blob reads.
@MainActor
final class InlineImageLoader {
    private let resolve: @Sendable (Int64, String) -> Data?
    private let onLoaded: (String, NSImage) -> Void
    private var draftId: Int64?
    private var images: [String: NSImage] = [:]
    private var loading: Set<String> = []
    private var missing: Set<String> = []
    private var generation = 0

    init(
        resolve: @escaping @Sendable (Int64, String) -> Data?,
        onLoaded: @escaping (String, NSImage) -> Void
    ) {
        self.resolve = resolve
        self.onLoaded = onLoaded
    }

    func reset(for draftId: Int64) {
        guard self.draftId != draftId else { return }
        self.draftId = draftId
        generation += 1
        images = [:]
        loading = []
        missing = []
    }

    func seed(_ image: NSImage, for contentId: String, draft draftId: Int64) {
        if self.draftId != draftId {
            // Preserve newly inserted images when an unsaved draft (`0`) acquires its store id.
            self.draftId = draftId
        }
        images[contentId] = image
        missing.remove(contentId)
    }

    func image(_ contentId: String, draft draftId: Int64) -> NSImage? {
        if self.draftId != draftId {
            reset(for: draftId)
        }
        if let cached = images[contentId] { return cached }
        guard !loading.contains(contentId), !missing.contains(contentId) else { return nil }
        loading.insert(contentId)
        let gen = generation
        let resolve = self.resolve
        Task { @MainActor [weak self] in
            let bytes = await Task.detached(priority: .userInitiated) {
                resolve(draftId, contentId)
            }.value
            guard let self, self.generation == gen, self.draftId == draftId else { return }
            self.loading.remove(contentId)
            if let bytes, let image = NSImage(data: bytes) {
                self.images[contentId] = image
                self.onLoaded(contentId, image)
            } else {
                self.missing.insert(contentId)
            }
        }
        return nil
    }
}

/// The column widths of one table, left on its range by `ComposeTextStyle.tables`.
final class TableGrid: NSObject {
    let columns: [CGFloat]

    init(columns: [CGFloat]) {
        self.columns = columns
    }

    override func isEqual(_ object: Any?) -> Bool {
        (object as? TableGrid)?.columns == columns
    }

    override var hash: Int { columns.hashValue }
}
