import Foundation
import Observation
import PostioFFI

/// Every call blocks on the store, and the raw tab may reach the server, so none runs on the main
/// actor.
public protocol SourceEngine: AnyObject, Sendable {
    func focusSourceView(message: Int64) throws -> SourceViewFfi
    func focusSourceSave(message: Int64, path: String) throws -> String
    func focusSourceImportAttached(message: Int64) throws -> SourceImportedFfi
    func focusSourceImportFile(path: String) throws -> String
}

extension PostioSession: SourceEngine {}

/// What only a window can do: put text on the pasteboard, ask for a place, find in a text view.
@MainActor
public protocol SourceHost: AnyObject {
    func copy(_ text: String)
    func chooseSaveLocation(suggested: String, completion: @escaping @MainActor (String?) -> Void)
    func chooseKeyFile(prompt: String, completion: @escaping @MainActor (String?) -> Void)
    func findInText()
}

/// The raw tab as one string, with where each fold stands in it.
public struct RawLayout: Equatable, Sendable {
    public struct Fold: Equatable, Sendable {
        public let segment: Int
        public let range: NSRange
    }

    public let text: String
    public let folds: [Fold]

    public init(segments: [SourceSegmentFfi], bytes: Data, unfolded: Set<Int>) {
        var text = ""
        var folds: [Fold] = []
        for (index, segment) in segments.enumerated() {
            var shown = segment.text
            if let fold = segment.fold {
                if unfolded.contains(index) {
                    let end = min(Int(fold.end), bytes.count)
                    let start = min(Int(fold.start), end)
                    // Server bytes are not promised UTF-8; a lossy view is still the source.
                    shown = String(decoding: bytes[start..<end], as: UTF8.self)
                } else {
                    let start = (text as NSString).length
                    folds.append(Fold(segment: index, range: NSRange(location: start, length: (shown as NSString).length)))
                }
            }
            text += shown
        }
        self.text = text
        self.folds = folds
    }

    /// The fold the caret is in or the next one after it, else the first: the same choice a click
    /// and Return both make.
    public func fold(at caret: Int) -> Fold? {
        folds.first { $0.range.location + $0.range.length >= caret } ?? folds.first
    }

    public func fold(clickedAt offset: Int) -> Fold? {
        folds.first { NSLocationInRange(offset, $0.range) }
    }
}

/// The controller owns whether the surface is up, its tab and what Esc closes; this holds what was
/// read for it and what only a window knows (the caret, the selection). No AppKit (#1264).
@MainActor
@Observable
public final class SourceModel {
    public enum Change: Equatable, Sendable {
        case open
        case redraw
        case close
    }

    public enum Phase: Equatable, Sendable {
        case loading
        case ready(SourceViewFfi)
        case failed(String)
    }

    public private(set) var message: Int64?
    public private(set) var over: SourceOverFfi = .list
    public private(set) var phase: Phase = .loading
    public private(set) var tab: SourceTabFfi = .verification
    public private(set) var unfolded: Set<Int> = []
    public private(set) var notice: String?
    /// Moves the caret and the selection off the controller's books: they are the text view's.
    public private(set) var caret = 0
    public private(set) var selected: String?
    /// Bumped on every tab change, so the window can put the keyboard in the page that came up.
    public private(set) var tabToken = 0

    public var isOpen: Bool { message != nil }

    public var view: SourceViewFfi? {
        if case let .ready(view) = phase { return view }
        return nil
    }

    @ObservationIgnored private let engine: any SourceEngine
    @ObservationIgnored private let invoke: (String) -> Void
    @ObservationIgnored public weak var host: (any SourceHost)?
    @ObservationIgnored private let gate = RenderGate()
    @ObservationIgnored private var pending: [Task<Void, Never>] = []
    @ObservationIgnored private var noticeTask: Task<Void, Never>?

    public init(engine: any SourceEngine, invoke: @escaping (String) -> Void) {
        self.engine = engine
        self.invoke = invoke
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Change? {
        switch event {
        case let .focusOpenSource(message, over):
            let change: Change = self.message == nil ? .open : .redraw
            self.message = message
            self.over = over
            tab = .verification
            unfolded = []
            caret = 0
            selected = nil
            notice = nil
            phase = .loading
            load(message)
            return change
        case let .focusSource(verb):
            guard message != nil else { return nil }
            verbed(verb)
            return .redraw
        case .focusCloseSurface(.source):
            guard message != nil else { return nil }
            reset()
            return .close
        default:
            return nil
        }
    }

    /// A body or the raw source landed, or a key was accepted: read it again in place.
    public func refresh() {
        guard let message else { return }
        load(message)
    }

    /// `true` when it was up: the controller is told by whoever presented it.
    public func closedByToolkit() -> Bool {
        guard message != nil else { return false }
        reset()
        return true
    }

    /// A button on the surface: the controller runs it, as it runs the key.
    public func press(_ command: String) { invoke(command) }

    public func caretMoved(to caret: Int, selected: String?) {
        self.caret = caret
        self.selected = selected?.isEmpty == true ? nil : selected
    }

    public var rawLayout: RawLayout? {
        guard let view, view.raw.stateLine == nil else { return nil }
        return RawLayout(
            segments: view.raw.segments, bytes: Data(view.raw.bytes), unfolded: unfolded)
    }

    /// What `copy_source` puts on the pasteboard: the selection, else the whole message.
    public var copyText: String? {
        if let selected { return selected }
        guard let view, !view.raw.bytes.isEmpty else { return nil }
        return String(decoding: view.raw.bytes, as: UTF8.self)
    }

    public func unfold(clickedAt offset: Int) {
        guard let fold = rawLayout?.fold(clickedAt: offset) else { return }
        unfolded.insert(fold.segment)
    }

    public func settled() async {
        while let next = pending.first {
            await next.value
            pending.removeFirst()
        }
    }

    private func reset() {
        message = nil
        phase = .loading
        unfolded = []
        notice = nil
        selected = nil
        _ = gate.begin()
    }

    private func verbed(_ verb: SourceVerbFfi) {
        switch verb {
        case let .tab(next):
            tab = next
            selected = nil
            tabToken += 1
        case .copy:
            if let text = copyText { host?.copy(text) }
        case .save:
            save()
        case .unfold:
            guard tab == .raw, let fold = rawLayout?.fold(at: caret) else { return }
            unfolded.insert(fold.segment)
        case .find:
            host?.findInText()
        case .import:
            importKey()
        }
    }

    private func load(_ message: Int64) {
        let token = gate.begin()
        let engine = engine
        pending.append(
            Task { [weak self] in
                let answer = await Task.detached { () -> Phase in
                    do {
                        return .ready(try engine.focusSourceView(message: message))
                    } catch let error as SessionError {
                        return .failed(MessageWindowModel.sentence(error))
                    } catch {
                        return .failed(String(describing: error))
                    }
                }.value
                guard let self, self.gate.isCurrent(token), self.message == message else { return }
                self.phase = answer
            })
    }

    private func save() {
        guard let message, let view else { return }
        let engine = engine
        host?.chooseSaveLocation(suggested: view.saveName) { [weak self] path in
            guard let path else { return }
            self?.say { try engine.focusSourceSave(message: message, path: path) }
        }
    }

    private func importKey() {
        guard let message, let view else { return }
        let engine = engine
        pending.append(
            Task { [weak self] in
                let attached = await Task.detached { () -> Result<SourceImportedFfi, Error> in
                    Result { try engine.focusSourceImportAttached(message: message) }
                }.value
                guard let self, self.message == message else { return }
                switch attached {
                case let .success(imported) where !imported.needsFile:
                    self.tell(imported.line)
                    self.refresh()
                case .success:
                    self.host?.chooseKeyFile(prompt: view.importTitle) { [weak self] path in
                        guard let path else { return }
                        self?.say { try engine.focusSourceImportFile(path: path) }
                    }
                case let .failure(error):
                    self.tell(Self.words(error))
                }
            })
    }

    /// Runs `work` off the main actor and shows what it says, or why it could not.
    private func say(_ work: @escaping @Sendable () throws -> String) {
        pending.append(
            Task { [weak self] in
                let said = await Task.detached { () -> String in
                    do { return try work() } catch { return Self.words(error) }
                }.value
                self?.tell(said)
                self?.refresh()
            })
    }

    private func tell(_ text: String) {
        notice = text
        noticeTask?.cancel()
        noticeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard !Task.isCancelled else { return }
            self?.notice = nil
        }
    }

    nonisolated static func words(_ error: Error) -> String {
        if let error = error as? SessionError { return MessageWindowModel.sentence(error) }
        return String(describing: error)
    }
}
