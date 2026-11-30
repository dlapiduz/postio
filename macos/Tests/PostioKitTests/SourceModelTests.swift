import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct SourceModelTests {
    final class Engine: SourceEngine, @unchecked Sendable {
        private let lock = NSLock()
        private var _saved: [(Int64, String)] = []
        private var _imported: [String] = []
        var attached = SourceImportedFfi(line: "Imported 1 key for ada@example.com.", needsFile: false)
        var saved: [(Int64, String)] { lock.withLock { _saved } }
        var imported: [String] { lock.withLock { _imported } }

        func focusSourceView(message: Int64) throws -> SourceViewFfi {
            SourceModelTests.view(message)
        }

        func focusSourceSave(message: Int64, path: String) throws -> String {
            lock.withLock { _saved.append((message, path)) }
            return "Saved Notes.eml"
        }

        func focusSourceImportAttached(message: Int64) throws -> SourceImportedFfi { attached }

        func focusSourceImportFile(path: String) throws -> String {
            lock.withLock { _imported.append(path) }
            return "Imported 1 key for ada@example.com."
        }
    }

    final class Host: SourceHost {
        var copied: [String] = []
        var saveAsked: [String] = []
        var keyAsked: [String] = []
        var found = 0
        var saveTo: String? = "/tmp/postio-test/Notes.eml"
        var keyFrom: String? = "/tmp/postio-test/ada.asc"

        func copy(_ text: String) { copied.append(text) }

        func chooseSaveLocation(suggested: String, completion: @escaping @MainActor (String?) -> Void) {
            saveAsked.append(suggested)
            completion(saveTo)
        }

        func chooseKeyFile(prompt: String, completion: @escaping @MainActor (String?) -> Void) {
            keyAsked.append(prompt)
            completion(keyFrom)
        }

        func findInText() { found += 1 }
    }

    nonisolated static func button(_ command: String, _ title: String, _ key: String?) -> SourceButtonFfi {
        SourceButtonFfi(command: command, title: title, key: key)
    }

    nonisolated static func view(_ message: Int64, bytes: String = "Subject: Notes\r\n\r\nHello world\r\n") -> SourceViewFfi {
        let data = Data(bytes.utf8)
        return SourceViewFfi(
            message: message, title: "Source · Notes", saveName: "Notes.eml",
            tabs: [
                SourceTabWordsFfi(tab: .verification, button: button("source_tab_verification", "Verification", "1")),
                SourceTabWordsFfi(tab: .headers, button: button("source_tab_headers", "Headers", "2")),
                SourceTabWordsFfi(tab: .raw, button: button("source_tab_raw", "Raw", "3")),
            ],
            close: button("back", "Close", "Escape"),
            copy: button("copy_source", "Copy all", "cmd+c"), save: button("save_source", "Save as .eml…", "cmd+s"),
            findPlaceholder: "Find in this tab", importKey: button("import_key", "Import key…", "i"),
            importTitle: "Import key",
            verification: [],
            headers: SourceHeadersFfi(note: nil, hopsTitle: "Received, newest first", hops: [], rows: []),
            raw: SourceRawFfi(
                stateLine: nil,
                segments: [
                    SourceSegmentFfi(text: "Subject: Notes\r\n\r\n", fold: nil),
                    SourceSegmentFfi(text: "attachment.pdf — Show", fold: SourceFoldFfi(start: 18, end: 29)),
                    SourceSegmentFfi(text: "\r\n", fold: nil),
                    SourceSegmentFfi(text: "photo.png — Show", fold: SourceFoldFfi(start: 29, end: 30)),
                ],
                bytes: data))
    }

    private func opened(
        _ engine: Engine = Engine(), _ host: Host = Host()
    ) async -> (SourceModel, Engine, Host) {
        let model = SourceModel(engine: engine, invoke: { _ in })
        model.host = host
        model.apply(.focusOpenSource(message: 7, over: .list))
        await model.settled()
        return (model, engine, host)
    }

    @Test func theSurfaceOpensOnVerificationAndReadsTheMessageItWasToldAbout() async {
        let (model, _, _) = await opened()
        #expect(model.isOpen)
        #expect(model.over == .list)
        #expect(model.tab == .verification)
        #expect(model.view?.message == 7)
        #expect(model.view?.title == "Source · Notes")
    }

    @Test func aTabTheControllerPicksIsTheTabShownAndTheCloseTakesTheSurfaceAway() async {
        let (model, _, _) = await opened()
        #expect(model.apply(.focusSource(verb: .tab(tab: .raw))) == .redraw)
        #expect(model.tab == .raw)
        #expect(model.apply(.focusCloseSurface(kind: .source)) == .close)
        #expect(!model.isOpen)
        #expect(model.apply(.focusCloseSurface(kind: .source)) == nil, "nothing to close twice")
    }

    @Test func aVerbForASurfaceThatIsNotUpIsIgnored() {
        let model = SourceModel(engine: Engine(), invoke: { _ in })
        #expect(model.apply(.focusSource(verb: .copy)) == nil)
    }

    @Test func aFoldInTheRawTabIsNamedByWhatPressingItDoes() async throws {
        let (model, _, _) = await opened()
        let layout = try #require(model.rawLayout)
        #expect(layout.text == "Subject: Notes\r\n\r\nattachment.pdf — Show\r\nphoto.png — Show")
        #expect(layout.folds.count == 2)
    }

    @Test func returnOnAFoldUnfoldsTheOneTheCaretIsInAndEscDoesNotRefoldIt() async throws {
        let (model, _, _) = await opened()
        model.apply(.focusSource(verb: .tab(tab: .raw)))
        let layout = try #require(model.rawLayout)
        let inside = layout.folds[0].range.location + 3
        model.caretMoved(to: inside, selected: nil)
        model.apply(.focusSource(verb: .unfold))
        #expect(model.rawLayout?.folds.count == 1)
        #expect(model.rawLayout?.text.contains("attachment.pdf") == false, "the bytes replace the label")
        model.apply(.focusSource(verb: .unfold))
        #expect(model.rawLayout?.folds.isEmpty == true, "the next fold along goes the same way")
    }

    @Test func aClickOnAFoldUnfoldsThatOneAndNoOther() async throws {
        let (model, _, _) = await opened()
        let layout = try #require(model.rawLayout)
        let second = layout.folds[1].range.location + 1
        model.unfold(clickedAt: second)
        #expect(model.rawLayout?.folds.count == 1)
        model.unfold(clickedAt: 2)
        #expect(model.rawLayout?.folds.count == 1, "plain text is not a fold")
    }

    @Test func aFoldCannotReachPastTheBytesItWasGiven() {
        let layout = RawLayout(
            segments: [SourceSegmentFfi(text: "x — Show", fold: SourceFoldFfi(start: 2, end: 99))],
            bytes: Data("abcd".utf8), unfolded: [0])
        #expect(layout.text == "cd")
    }

    @Test func copyPutsTheSelectionOnThePasteboardAndWithNoneEveryByte() async {
        let (model, _, host) = await opened()
        model.apply(.focusSource(verb: .tab(tab: .raw)))
        model.apply(.focusSource(verb: .copy))
        #expect(host.copied == ["Subject: Notes\r\n\r\nHello world\r\n"])
        model.caretMoved(to: 9, selected: "Notes")
        model.apply(.focusSource(verb: .copy))
        #expect(host.copied.last == "Notes")
        model.apply(.focusSource(verb: .tab(tab: .headers)))
        model.apply(.focusSource(verb: .copy))
        #expect(host.copied.last == "Subject: Notes\r\n\r\nHello world\r\n", "a tab keeps no selection of the last")
    }

    @Test func saveAsksForAPlaceWithTheNameItWasGivenAndSaysWhatWasSaved() async {
        let (model, engine, host) = await opened()
        model.apply(.focusSource(verb: .save))
        await model.settled()
        #expect(host.saveAsked == ["Notes.eml"])
        #expect(engine.saved.map(\.1) == ["/tmp/postio-test/Notes.eml"])
        #expect(model.notice == "Saved Notes.eml")
    }

    @Test func cancellingTheSavePanelWritesNothing() async {
        let host = Host()
        host.saveTo = nil
        let (model, engine, _) = await opened(Engine(), host)
        model.apply(.focusSource(verb: .save))
        await model.settled()
        #expect(engine.saved.isEmpty)
        #expect(model.notice == nil)
    }

    @Test func importKeepsTheKeysAttachedToTheMessageWithoutAskingForAFile() async {
        let (model, engine, host) = await opened()
        model.apply(.focusSource(verb: .import))
        await model.settled()
        #expect(host.keyAsked.isEmpty)
        #expect(engine.imported.isEmpty)
        #expect(model.notice == "Imported 1 key for ada@example.com.")
    }

    @Test func importWithNoKeyAttachedAsksForAFileAndImportsIt() async {
        let engine = Engine()
        engine.attached = SourceImportedFfi(line: "There's no public key in that file.", needsFile: true)
        let (model, _, host) = await opened(engine)
        model.apply(.focusSource(verb: .import))
        await model.settled()
        #expect(host.keyAsked == ["Import key"])
        #expect(engine.imported == ["/tmp/postio-test/ada.asc"])
        #expect(model.notice == "Imported 1 key for ada@example.com.")
    }

    @Test func findIsTheTextViewsOwn() async {
        let (model, _, host) = await opened()
        model.apply(.focusSource(verb: .tab(tab: .headers)))
        model.apply(.focusSource(verb: .find))
        #expect(host.found == 1)
    }

    @Test func aButtonOnTheSurfaceRunsTheCommandTheKeyWould() {
        var ran: [String] = []
        let model = SourceModel(engine: Engine(), invoke: { ran.append($0) })
        model.press("accept_key")
        #expect(ran == ["accept_key"])
    }

    @Test func aStaleReadIsNotDrawnOverTheMessageThatCameAfterIt() async {
        let model = SourceModel(engine: Engine(), invoke: { _ in })
        model.apply(.focusOpenSource(message: 7, over: .list))
        model.apply(.focusOpenSource(message: 8, over: .message))
        await model.settled()
        #expect(model.view?.message == 8)
        #expect(model.over == .message)
    }

    @Test func vOnTheSignedRowOpensTheSurfaceTheDigitsPickItsTabsAndEscapeClosesIt() async throws {
        let session = try PostioSession.openDemo("signed")
        defer { session.shutdown() }
        let heard = ThreadBarTests.Heard(session)
        let model = SourceModel(engine: session, invoke: { session.invoke($0) })
        func until(_ what: String, _ done: () -> Bool) async throws {
            for _ in 0..<500 {
                for event in heard.drain() { model.apply(event) }
                if done() { return }
                try await Task.sleep(for: .milliseconds(20))
            }
            Issue.record("never saw: \(what)")
        }
        func press(_ keys: String) {
            for key in DemoMode.keys(in: ["POSTIO_DEMO": "signed", "POSTIO_DEMO_KEYS": keys]) {
                if case let .command(id) = session.key(key, in: .list, typing: false) {
                    session.invoke(id)
                }
            }
        }
        session.openFocus(.inbox)
        var row: UInt32?
        try await until("the signed row") {
            row = (0..<session.focusRowCount).first {
                session.focusRow(at: $0)?.subject.contains("lock-keeper rota") == true
            }
            return row != nil
        }
        session.focusPoint(Int(try #require(row)))

        press("V")
        try await until("V opens the surface and it is read") { model.view != nil }
        #expect(model.over == .list)
        #expect(model.tab == .verification)
        #expect(model.view?.verification.contains { $0.title == "Signature" } == true)

        press("3")
        try await until("3 picks Raw") { model.tab == .raw }
        press("2")
        try await until("2 picks Headers") { model.tab == .headers }

        press("⎋")
        try await until("Esc closes it") { !model.isOpen }
    }
}
