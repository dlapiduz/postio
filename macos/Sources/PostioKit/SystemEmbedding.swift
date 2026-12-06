import Foundation
import NaturalLanguage

/// A text's meaning as numbers, by the sentence embedding macOS has for its language. Vectors are
/// comparable only within one `model`: each language has its own.
public enum SystemEmbedding {
    public struct Vector: Equatable, Sendable {
        public let values: [Float]
        /// `macos<major>-sentence-<language>`: a new macOS recomputes what an older one wrote, and
        /// vectors are compared only within one language.
        public let model: String
    }

    /// `nil` when the text is empty, its language cannot be told, or macOS has no sentence
    /// embedding for it. Nothing is downloaded.
    public static func embed(_ text: String) -> Vector? {
        guard let language = NLLanguageRecognizer.dominantLanguage(for: text),
            let embedding = NLEmbedding.sentenceEmbedding(for: language),
            let vector = embedding.vector(for: text)
        else {
            return nil
        }
        let major = ProcessInfo.processInfo.operatingSystemVersion.majorVersion
        return Vector(
            values: vector.map(Float.init), model: "macos\(major)-sentence-\(language.rawValue)")
    }
}
