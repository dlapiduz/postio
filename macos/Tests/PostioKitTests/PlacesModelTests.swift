import Foundation
import PostioFFI
import Testing

@testable import PostioKit

@MainActor
struct PlacesModelTests {
    final class Engine: PlacesEngine {
        var places: [PlaceEntryFfi] = PlacesModelTests.screen10
        var asked: [String] = []
        var opened: [UInt64] = []
        var shown: [Bool] = []
        var bindings: [String: String] = ["go_to_inbox": "g i", "go_to_drafts": "g d"]

        func focusPlaces(_ filter: String) -> [PlaceEntryFfi] {
            asked.append(filter)
            guard !filter.isEmpty else { return places }
            return places.filter { $0.name.localizedCaseInsensitiveContains(filter) }
        }
        func focusOpenPlace(_ token: UInt64) { opened.append(token) }
        func focusPlacesShown(_ shown: Bool) { self.shown.append(shown) }
        func focusPlacesPlaceholder() -> String { "Go to folder or label" }
        func focusPlaceVerb(_ token: UInt64, _ verb: String) { verbs.append((token, verb)) }
        func focusRenameFolderTo(_ token: UInt64, name: String) { renamed.append((token, name)) }
        func focusPlacesRenamingFooter() -> String { "↵ rename · Esc keep the name" }
        func binding(for command: String) -> String? { bindings[command] }

        var verbs: [(UInt64, String)] = []
        var renamed: [(UInt64, String)] = []
    }

    nonisolated static func entry(
        _ token: UInt64, _ section: String, _ name: String, count: String? = nil,
        mark: PlaceMarkFfi, command: String? = nil, failure: String? = nil,
        verbs: [String] = []
    ) -> PlaceEntryFfi {
        PlaceEntryFfi(
            token: token, section: section, name: name, count: count, mark: mark, command: command,
            footer: "↵ open \(name) · Esc close", failure: failure,
            failureLabel: failure.map { _ in "\(name) can't sync" }, verbs: verbs)
    }

    nonisolated static let screen10: [PlaceEntryFfi] = [
        entry(1, "Mailboxes", "Inbox", count: "312", mark: .role(role: .inbox), command: "go_to_inbox"),
        entry(2, "Mailboxes", "Drafts", count: "2", mark: .role(role: .drafts), command: "go_to_drafts"),
        entry(
            3, "Folders", "Receipts", count: "214", mark: .role(role: .regular),
            verbs: [PlaceVerb.rename]),
        entry(
            4, "Folders", "Reading list", count: "37", mark: .role(role: .regular),
            verbs: [PlaceVerb.rename]),
        entry(5, "Labels", "Harbor", count: "71", mark: .dot(color: "#2a9d8f")),
        entry(6, "Labels", "Kids", mark: .dot(color: nil)),
    ]

    static func model() -> (PlacesModel, Engine) {
        let engine = Engine()
        return (PlacesModel(engine: engine), engine)
    }

    @Test func openingListsThePlacesBySectionWithTheirCountsAndKeys() {
        let (model, _) = Self.model()
        #expect(model.apply(.focusOpenPlaces) == .open)
        #expect(model.isOpen)
        #expect(model.entries.map(\.name) == ["Inbox", "Drafts", "Receipts", "Reading list", "Harbor", "Kids"])
        #expect(model.entries.map(\.count) == ["312", "2", "214", "37", "71", nil])
        #expect(model.entries.map(\.cap) == ["g i", "g d", nil, nil, nil, nil])
        #expect(model.entries.map(\.heading) == ["Mailboxes", nil, "Folders", nil, "Labels", nil])
        #expect(model.placeholder == "Go to folder or label")
    }

    @Test func theEngineHearsThePopoverGoUpAndDownSoItsCountsFollowTheMail() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        #expect(engine.shown == [true])
        model.close()
        model.close()
        #expect(engine.shown == [true, false], "down once, however often it is closed")
        model.apply(.focusOpenPlaces)
        model.open(3)
        #expect(engine.shown == [true, false, true, false], "opening a place takes it down")
    }

    @Test func aFolderWhoseSyncFailedCarriesItsReasonAndWhatIsSaid() {
        let (model, engine) = Self.model()
        engine.places = [
            Self.entry(1, "Mailboxes", "Inbox", mark: .role(role: .inbox)),
            Self.entry(
                2, "Folders", "Receipts", mark: .role(role: .regular),
                failure: "The server refused the folder: quota exceeded"),
        ]
        model.apply(.focusOpenPlaces)
        #expect(model.entries.map(\.failure) == [nil, "The server refused the folder: quota exceeded"])
        #expect(model.entries.map(\.failureLabel) == [nil, "Receipts can't sync"])
    }

    @Test func aMailboxShowsItsRolesSymbolAndALabelItsDot() {
        let (model, _) = Self.model()
        model.apply(.focusOpenPlaces)
        #expect(model.entries[0].mark == .symbol("tray"))
        #expect(model.entries[1].mark == .symbol("doc"))
        #expect(model.entries[2].mark == .symbol("folder"))
        #expect(model.entries[4].mark == .dot(LabelColour(hex: "#2a9d8f")))
        #expect(
            model.entries[5].mark == .dot(LabelColour.of(name: model.entries[5].name, stored: nil)),
            "no colour of its own: one from its name, as GTK's")
        #expect(model.entries[5].mark != .dot(nil))
    }

    @Test func typingFiltersAndPutsTheHighlightOnTheFirst() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.move(by: 2)
        model.filterChanged("re")
        #expect(engine.asked.last == "re")
        #expect(model.entries.map(\.name) == ["Receipts", "Reading list"])
        #expect(model.highlighted == 0)
        #expect(model.entries.first?.heading == "Folders")
    }

    @Test func theArrowsMoveTheHighlightAndTheFooterFollowsIt() {
        let (model, _) = Self.model()
        model.apply(.focusOpenPlaces)
        #expect(model.footer == "↵ open Inbox · Esc close")
        model.move(by: 2)
        #expect(model.highlighted == 2)
        #expect(model.footer == "↵ open Receipts · Esc close")
        model.move(by: 10)
        #expect(model.highlighted == 5)
        model.move(by: -10)
        #expect(model.highlighted == 0)
    }

    @Test func nothingMatchingSaysOnlyEscape() {
        let (model, _) = Self.model()
        model.apply(.focusOpenPlaces)
        model.filterChanged("zzz")
        #expect(model.entries.isEmpty)
        #expect(model.highlighted == nil)
        #expect(model.footer == "Esc close")
    }

    @Test func returnOpensTheHighlightedPlaceAndClosesThePopover() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.move(by: 2)
        #expect(model.openHighlighted())
        #expect(engine.opened == [3])
        #expect(!model.isOpen)
        #expect(!model.openHighlighted(), "closed, nothing to open")
        #expect(engine.opened == [3])
    }

    @Test func aClickOpensItsOwnRow() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.open(5)
        #expect(engine.opened == [5])
        #expect(!model.isOpen)
    }

    @Test func aNewReadIsAskedForAgainKeepingTheFilterAndTheRow() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.filterChanged("r")
        model.move(by: 1)
        let highlighted = model.entries[model.highlighted ?? 0].name
        engine.places = engine.places.map { place in
            var place = place
            place.token += 100
            return place
        }
        #expect(model.apply(.focusPlacesChanged) == .entries)
        #expect(engine.asked.last == "r")
        #expect(model.entries[model.highlighted ?? 0].name == highlighted)
        #expect(model.entries.allSatisfy { $0.id > 100 })
    }

    @Test func aReadWhileClosedIsNotAsked() {
        let (model, engine) = Self.model()
        #expect(model.apply(.focusPlacesChanged) == nil)
        #expect(engine.asked.isEmpty)
    }

    @Test func thePlaceNameFollowsTheList() {
        let (model, _) = Self.model()
        #expect(model.placeName == "Inbox")
        #expect(model.apply(.focusPlace(name: "Receipts")) == .place)
        #expect(model.placeName == "Receipts")
    }

    @Test func closingForgetsTheFilter() {
        let (model, _) = Self.model()
        model.apply(.focusOpenPlaces)
        model.filterChanged("rec")
        #expect(model.close())
        #expect(!model.close(), "once")
        model.apply(.focusOpenPlaces)
        #expect(model.filter.isEmpty)
        #expect(model.entries.count == Self.screen10.count)
    }

    @Test func theFirstReadLandingPutsTheHighlightOnTheFirstPlace() {
        let (model, engine) = Self.model()
        let snoozed = Self.entry(9, "Mailboxes", "Snoozed", mark: .role(role: .snoozed))
        var full = engine.places
        full.insert(snoozed, at: 2)
        engine.places = [snoozed]
        model.apply(.focusOpenPlaces)
        #expect(model.entries.first?.name == "Snoozed")
        engine.places = full
        model.apply(.focusPlacesChanged)
        #expect(model.highlighted == 0)
        #expect(model.entries.first?.name == "Inbox")
    }

    @Test func filteredAndArchiveAreDrawnApart() {
        let archive = PlacesModel.mark(.role(role: .archive))
        let filtered = PlacesModel.mark(.filtered)
        #expect(archive != filtered)
        #expect(filtered == .symbol(PlacesModel.filteredSymbol))
    }

    @Test func renamingTurnsTheHighlightedRowIntoAFieldAndReturnRenamesIt() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.move(by: 2)

        #expect(model.verb(PlaceVerb.rename))
        #expect(engine.verbs.map(\.0) == [3], "the verb acts on the highlighted row")
        #expect(engine.verbs.map(\.1) == [PlaceVerb.rename])
        #expect(model.renaming == nil, "the field opens when the controller says so")

        #expect(model.apply(.focusRenameFolder(token: 3, name: "Receipts")) == .renaming)
        #expect(model.renaming?.name == "Receipts")
        #expect(model.footer == "↵ rename · Esc keep the name", "the footer is the engine's")
        model.renameTyped("Receipts 2026")
        #expect(model.renameSubmit())
        #expect(engine.renamed.map(\.0) == [3])
        #expect(engine.renamed.map(\.1) == ["Receipts 2026"])
        #expect(model.renaming == nil)
    }

    @Test func escapeWhileRenamingKeepsTheNameAndThePopover() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.move(by: 2)
        model.verb(PlaceVerb.rename)
        model.apply(.focusRenameFolder(token: 3, name: "Receipts"))
        model.renameTyped("Rece")

        #expect(model.renameCancelled())
        #expect(model.renaming == nil)
        #expect(engine.renamed.isEmpty, "nothing was renamed")
        #expect(model.isOpen, "and the popover is still up")
        #expect(!model.renameCancelled(), "once")
        #expect(model.footer == "↵ open Receipts · Esc close")
    }

    @Test func nothingElseHappensWhileARowIsAField() {
        let (model, engine) = Self.model()
        model.apply(.focusOpenPlaces)
        model.move(by: 2)
        model.verb(PlaceVerb.rename)
        model.apply(.focusRenameFolder(token: 3, name: "Receipts"))

        model.move(by: 1)
        #expect(model.highlighted == 2, "the arrows do not leave the field")
        model.filterChanged("re")
        #expect(model.filter.isEmpty, "nor does typing filter")
        #expect(!model.openHighlighted())
        #expect(!model.verb(PlaceVerb.rename), "nor does a second rename start")
        #expect(engine.opened.isEmpty)
        #expect(engine.verbs.count == 1)
    }

    @Test func deleteIsOfferedOnAnEmptyFolderAndTheRefusalIsTheControllers() {
        let (model, engine) = Self.model()
        engine.places = [
            Self.entry(1, "Mailboxes", "Inbox", count: "312", mark: .role(role: .inbox)),
            Self.entry(
                2, "Folders", "Receipts", count: "214", mark: .role(role: .regular),
                verbs: [PlaceVerb.rename]),
            Self.entry(
                3, "Folders", "Old receipts", count: nil, mark: .role(role: .regular),
                verbs: [PlaceVerb.rename, PlaceVerb.delete]),
        ]
        model.apply(.focusOpenPlaces)

        #expect(model.entries.map(\.verbs) == [[], [PlaceVerb.rename], PlaceVerb.all])
        model.move(by: 2)
        #expect(model.verb(PlaceVerb.delete))
        #expect(engine.verbs.map(\.0) == [3])

        model.move(by: -1)
        #expect(
            model.verb(PlaceVerb.delete),
            "a folder with mail is refused in the controller's words, not silently here")
        #expect(engine.verbs.map(\.0) == [3, 2])
    }

    @Test func aVerbNoPlaceAnswersIsNotThePopovers() {
        let (model, engine) = Self.model()
        #expect(!model.verb(PlaceVerb.rename), "closed, there is no row")
        model.apply(.focusOpenPlaces)
        #expect(!model.verb("archive"), "and the list's verbs are not the popover's")
        #expect(engine.verbs.isEmpty)
    }

    @Test func theFolderVerbsNameRealCommands() {
        let known = Set(PostioRegistry.commands.map(\.id))
        for verb in PlaceVerb.all {
            #expect(known.contains(verb), "`\(verb)` is not a command")
        }
    }

    @Test func thePopoverHangsRightwardFromTheButtonsLeftEdge() {
        let button = CGRect(x: 0, y: 0, width: 70, height: 24)
        let rect = PlacesView.Metrics.positioningRect(button: button)
        #expect(rect.midX - PlacesView.Metrics.width / 2 >= -PlacesView.Metrics.leadIn)
        #expect(rect.minX == button.minX - PlacesView.Metrics.leadIn)
        #expect(rect.height == button.height)
    }
}
