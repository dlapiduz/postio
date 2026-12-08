import Foundation
import NaturalLanguage

#if canImport(Translation)
import Translation
#endif

/// Translation on this Mac, between languages already installed. It never starts a download:
/// that is macOS's own sheet, on the person's gesture.
public enum SystemTranslation {
    /// `nil` when the text is too short or mixed to tell.
    public static func language(of text: String) -> Locale.Language? {
        let recognizer = NLLanguageRecognizer()
        recognizer.processString(text)
        guard let language = recognizer.dominantLanguage, language != .undetermined else {
            return nil
        }
        return Locale.Language(identifier: language.rawValue)
    }

    /// `nil` unless both languages are installed and the text translated here, on macOS 26 and
    /// later.
    public static func translate(
        _ text: String, from source: Locale.Language, to target: Locale.Language
    ) async -> String? {
        #if canImport(Translation)
        if #available(macOS 26.0, *) {
            guard await isInstalled(from: source, to: target) else {
                return nil
            }
            let session = TranslationSession(installedSource: source, target: target)
            return try? await session.translate(text).targetText
        }
        #endif
        return nil
    }

    public static func personLanguage(_ preferred: [String] = Locale.preferredLanguages) -> String {
        preferred.first { !$0.isEmpty } ?? "en"
    }

    public static func isInstalled(from source: Locale.Language, to target: Locale.Language) async
        -> Bool
    {
        #if canImport(Translation)
        if #available(macOS 26.0, *) {
            return await LanguageAvailability().status(from: source, to: target) == .installed
        }
        #endif
        return false
    }
}
