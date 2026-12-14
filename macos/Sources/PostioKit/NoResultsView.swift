import Observation
import PostioFFI
import SwiftUI

public protocol NoResultsEngine: AnyObject {
    func invoke(_ id: String)
}

extension PostioSession: NoResultsEngine {}

/// The controller decides everything; a click on a way out runs it as its number key would. No
/// AppKit (#1264).
@MainActor
@Observable
public final class NoResultsModel {
    public enum Change: Equatable {
        case open
        case redraw
        case close
    }

    public private(set) var view: NoResultsViewFfi?

    @ObservationIgnored private let engine: NoResultsEngine

    public init(engine: NoResultsEngine) {
        self.engine = engine
    }

    public var isOpen: Bool { view != nil }

    @discardableResult
    public func apply(_ event: UiEvent) -> Change? {
        switch event {
        case let .focusRelaxations(next):
            guard let next else {
                guard view != nil else { return nil }
                view = nil
                return .close
            }
            let was = view != nil
            view = next
            return was ? .redraw : .open
        case .focusLeaveResults:
            guard view != nil else { return nil }
            view = nil
            return .close
        default:
            return nil
        }
    }

    public func pick(_ number: UInt32) {
        guard let view, view.relaxations.contains(where: { $0.number == number }) else { return }
        engine.invoke(NoResultsView.command(number))
    }
}

public struct NoResultsView: View {
    @Environment(\.colorScheme) private var scheme
    let model: NoResultsModel
    let query: SearchQueryModel

    public init(model: NoResultsModel, query: SearchQueryModel) {
        self.model = model
        self.query = query
    }

    public static let width: CGFloat = 560
    public static let top: CGFloat = 40

    public static func command(_ number: UInt32) -> String { "pick_relaxation_\(number)" }

    public static func cap(for way: RelaxationFfi) -> String {
        KeyCapSpelling.cap(way.key) ?? String(way.number)
    }

    public var body: some View {
        if let view = model.view {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 30))
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text(view.title)
                        .font(.system(size: 21, weight: .semibold))
                        .accessibilityAddTraits(.isHeader)
                    Text(view.body)
                        .font(.system(size: 14))
                        .lineSpacing(3)
                        .fixedSize(horizontal: false, vertical: true)
                    if !view.relaxations.isEmpty || view.counting != nil {
                        ways(view)
                    }
                    if !query.chips.isEmpty, let title = commandTitle(id: "back_to_words", context: .results) {
                        Button(title, action: query.clearFilters)
                            .buttonStyle(.bordered)
                    }
                    Text(view.searched)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.vertical, Self.top)
                .frame(maxWidth: Self.width, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .accessibilityElement(children: .contain)
        }
    }

    private func ways(_ view: NoResultsViewFfi) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(view.relaxations.enumerated()), id: \.element.number) { at, way in
                row(way)
                if at + 1 < view.relaxations.count || view.counting != nil {
                    Divider()
                }
            }
            if let counting = view.counting {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(counting).font(.system(size: 13)).foregroundStyle(.secondary)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 14)
                .frame(minHeight: 50)
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator, lineWidth: 1))
    }

    private func row(_ way: RelaxationFfi) -> some View {
        Button {
            model.pick(way.number)
        } label: {
            HStack(spacing: 12) {
                KeyCap(Self.cap(for: way)).frame(width: 24)
                VStack(alignment: .leading, spacing: 2) {
                    Text(way.label).font(.system(size: 13.5)).foregroundStyle(.primary)
                    Text(way.query)
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(.secondary)
                        // One line so every way out is 50 tall; a long query tightens, then gives
                        // up its middle, and the whole query is the tooltip and what a screen
                        // reader hears.
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .allowsTightening(true)
                        .truncationMode(.middle)
                        .help(way.query)
                }
                .layoutPriority(1)
                Spacer(minLength: 8)
                Text(way.count)
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(.primary)
                    .fixedSize()
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .frame(minHeight: 50)
            .contentShape(Rectangle())
            .background(way.focused ? AnyShapeStyle(Color.accentColor.opacity(SearchRuns.focusFill(scheme))) : AnyShapeStyle(.clear))
            .overlay {
                if way.focused {
                    RoundedRectangle(cornerRadius: 10).strokeBorder(Color.accentColor, lineWidth: 2)
                }
            }
        }
        .buttonStyle(ChromeButtonStyle())
        .accessibilityLabel("\(way.number), \(way.label), \(way.query), \(way.count)")
    }
}
