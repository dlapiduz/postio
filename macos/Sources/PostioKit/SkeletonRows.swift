import Foundation
import SwiftUI

public enum SkeletonMetrics {
    public static var dayHeadingBandAboveTheFirstRow: Double {
        FocusRowMetrics.height(.oneLine, headed: true)
            - FocusRowMetrics.height(.oneLine, headed: false)
    }

    public static var row: Double { FocusRowMetrics.height(.oneLine, headed: false) }

    public static let bar: Double = 10

    public static func count(height: Double) -> Int {
        max(Int(((height - dayHeadingBandAboveTheFirstRow) / row).rounded(.up)), 1)
    }
}

/// Rows on their way, where they land. Nothing moves: a sync runs minutes, and a pulse would lie.
public struct SkeletonRows: View {
    public init() {}

    public var body: some View {
        GeometryReader { frame in
            VStack(alignment: .leading, spacing: 0) {
                Color.clear.frame(height: SkeletonMetrics.dayHeadingBandAboveTheFirstRow)
                ForEach(0..<SkeletonMetrics.count(height: frame.size.height), id: \.self) { _ in
                    SkeletonRow(width: frame.size.width)
                }
                Spacer(minLength: 0)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

private struct SkeletonRow: View {
    let width: Double

    var body: some View {
        let columns = FocusRowMetrics.columns(width: width)
        HStack(spacing: 0) {
            bar(width: columns.senderWidth * 0.55, style: AnyShapeStyle(.tertiary))
                .padding(.leading, FocusRowMetrics.senderX)
            bar(width: FocusRowMetrics.subjectRoom * 0.8, style: AnyShapeStyle(.quaternary))
                .padding(.leading, columns.subjectX - FocusRowMetrics.senderX - columns.senderWidth * 0.55)
            Spacer(minLength: 0)
        }
        .frame(height: SkeletonMetrics.row)
    }

    private func bar(width: Double, style: AnyShapeStyle) -> some View {
        RoundedRectangle(cornerRadius: SkeletonMetrics.bar / 2)
            .fill(style)
            .frame(width: width, height: SkeletonMetrics.bar)
    }
}
