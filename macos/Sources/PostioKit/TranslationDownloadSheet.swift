import SwiftUI

#if canImport(Translation)
import Translation
#endif

struct TranslationDownloadSheet: ViewModifier {
    let download: MessageWindowModel.Download?
    let answered: @MainActor (Bool) -> Void

    func body(content: Content) -> some View {
        #if canImport(Translation)
        if #available(macOS 26.0, iOS 26.0, *) {
            content.translationTask(configuration) { @Sendable [download, answered] session in
                try? await session.prepareTranslation()
                guard let download else { return }
                let installed = await SystemTranslation.isInstalled(
                    from: .init(identifier: download.from), to: .init(identifier: download.to))
                await answered(installed)
            }
        } else {
            unsupported(content)
        }
        #else
        unsupported(content)
        #endif
    }

    private func unsupported(_ content: Content) -> some View {
        content.onChange(of: download) { _, asked in
            if asked != nil { answered(false) }
        }
    }

    #if canImport(Translation)
    @available(macOS 26.0, iOS 26.0, *)
    private var configuration: TranslationSession.Configuration? {
        download.map {
            .init(source: .init(identifier: $0.from), target: .init(identifier: $0.to))
        }
    }
    #endif
}
